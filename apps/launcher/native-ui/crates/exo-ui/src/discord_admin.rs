use crate::discord::DcFocus;
use crate::discord::avatar_box;
use crate::discord_chat;
use crate::discord_threads::{
    dc_finish_modal, dc_modal_footer, dc_modal_footer_row, dc_modal_header_bar, dc_modal_size,
    dc_scroll_fade,
};
use crate::image_cache::CacheRoom;
use crate::state::{AppState, ContextMenuTarget, HostStatus, Room};
use exo_kit::{
    BG, Btn, Chip, FG, GAP, IconBtn, MOTION_IN, MOTION_OUT, Material, PRIMARY_FG, RADIUS_COVER,
    RADIUS_PILL, RADIUS_RAISED, RADIUS_SMALL, ROW_PRESS_SCALE, SearchField, TRANSPARENT, Tone,
    avatar_fill, bad, chip_row, control_fill, discount_tag, fg_secondary, good, hairline, hex,
    hover_fill, icon_check, icon_chevron_right, icon_close, icon_eye, icon_pause, icon_play,
    icon_plus, icon_search, icon_settings, icon_sparkles, modal_host, placeholder_fill,
    pressed_fill, status_text, switch_pill_keyed, type_body, type_control, type_detail, type_label,
    type_section, type_title,
};
use exo_rpc::discord_types::{DiscordDecoration, DiscordLook, DiscordNameplate};
use exo_rpc::{
    ActionResult, DiscordAdminReply, DiscordChannel, DiscordChannels, DiscordEventEntry,
    DiscordForumTag, DiscordMessage, DiscordModeration, DiscordPaymentChoice, DiscordRailItem,
    DiscordReportMenu, DiscordReportNode, DiscordReportReply, DiscordServerReply,
    DiscordShopCatalog, DiscordShopEffectLayer, DiscordShopItem, DiscordShopPrice,
    DiscordShopProduct, DiscordShopReply, DiscordThread, DiscordThreadCreateReply,
    DiscordThreadsReply, METHOD_DISCORD_ACK, METHOD_DISCORD_ADMIN, METHOD_DISCORD_CHANNEL,
    METHOD_DISCORD_FRIEND, METHOD_DISCORD_REPORT, METHOD_DISCORD_SERVER, METHOD_DISCORD_SHOP,
    METHOD_DISCORD_THREAD, METHOD_DISCORD_THREADS, METHOD_DISCORD_USER_SETTINGS,
};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, Player, PlayerState, ScrollSpec, SurfaceFit,
    TextEdit, TextStyle, Tx, Waker, col, edit_access, el, row, text, text_input,
};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{LazyLock, Mutex};

pub const PAGE_GUIDE: &str = "page:guide";
pub const PAGE_BROWSE: &str = "page:browse";
pub const PAGE_MEMBERS: &str = "page:members";

pub const SLOWMODE_STOPS: [(i32, &str); 14] = [
    (0, "Off"),
    (5, "5s"),
    (10, "10s"),
    (15, "15s"),
    (30, "30s"),
    (60, "1m"),
    (120, "2m"),
    (300, "5m"),
    (600, "10m"),
    (900, "15m"),
    (1800, "30m"),
    (3600, "1h"),
    (7200, "2h"),
    (21600, "6h"),
];

pub const TIMEOUT_DURATIONS: [(i32, &str); 6] = [
    (60, "60 secs"),
    (300, "5 mins"),
    (600, "10 mins"),
    (3600, "1 hour"),
    (86400, "1 day"),
    (604800, "1 week"),
];

pub const CHANNEL_PERMISSIONS: [(&str, u32, &str); 16] = [
    ("General", 10, "View channel"),
    ("General", 4, "Manage channel"),
    ("General", 28, "Manage permissions"),
    ("General", 29, "Manage webhooks"),
    ("General", 0, "Create invite"),
    ("Text", 11, "Send messages"),
    ("Text", 14, "Embed links"),
    ("Text", 15, "Attach files"),
    ("Text", 6, "Add reactions"),
    ("Text", 17, "Mention @everyone"),
    ("Text", 13, "Manage messages"),
    ("Text", 16, "Read message history"),
    ("Voice", 20, "Connect"),
    ("Voice", 21, "Speak"),
    ("Voice", 9, "Video"),
    ("Voice", 22, "Mute members"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopTab {
    Featured,
    Decoration,
    Effect,
    Nameplate,
    Collection,
}

impl ShopTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Featured => "Featured",
            Self::Decoration => "Avatar decorations",
            Self::Effect => "Profile effects",
            Self::Nameplate => "Nameplates",
            Self::Collection => "Collection",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelSettingsTab {
    Overview,
    Permissions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberDialogKind {
    Nick,
    Kick,
    Ban,
    Transfer,
}

#[derive(Debug, Clone)]
pub struct MemberAdminDialog {
    pub kind: MemberDialogKind,
    pub guild_id: String,
    pub user_id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct CreateChannelDialog {
    pub guild_id: String,
    pub parent_id: Option<String>,
    pub as_category: bool,
    pub kind: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct InviteDialogState {
    pub guild_name: String,
    pub channel_id: String,
    pub channel_name: String,
    pub code: Option<String>,
    pub max_age: i32,
    pub max_uses: i32,
    pub temporary: bool,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VoiceStatusDialog {
    pub channel_id: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ReportTarget {
    pub kind: String,
    pub ids: HashMap<String, String>,
    pub preview_name: String,
    pub preview_text: Option<String>,
    pub user_id: Option<String>,
    pub can_delete: bool,
}

#[derive(Debug, Clone)]
pub struct ReportModalState {
    pub target: ReportTarget,
    pub menu: Option<DiscordReportMenu>,
    pub path: Vec<(i64, Option<String>)>,
    pub answers: HashMap<String, Vec<String>>,
    pub sending: bool,
    pub result_ok: Option<bool>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerSection {
    Profile,
    Tag,
    Engagement,
    Boost,
    Emoji,
    Stickers,
    Soundboard,
    Members,
    Roles,
    Invites,
    Access,
    Integrations,
    Directory,
    Safety,
    Audit,
    Bans,
    AutoMod,
    Community,
    Onboarding,
    Insights,
    Welcome,
    Subscriptions,
    Template,
}

impl ServerSection {
    pub const ALL: [Self; 23] = [
        Self::Profile,
        Self::Tag,
        Self::Engagement,
        Self::Boost,
        Self::Emoji,
        Self::Stickers,
        Self::Soundboard,
        Self::Members,
        Self::Roles,
        Self::Invites,
        Self::Access,
        Self::Integrations,
        Self::Directory,
        Self::Safety,
        Self::Audit,
        Self::Bans,
        Self::AutoMod,
        Self::Community,
        Self::Onboarding,
        Self::Insights,
        Self::Welcome,
        Self::Subscriptions,
        Self::Template,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::Tag => "tag",
            Self::Engagement => "engagement",
            Self::Boost => "boost",
            Self::Emoji => "emoji",
            Self::Stickers => "stickers",
            Self::Soundboard => "soundboard",
            Self::Members => "members",
            Self::Roles => "roles",
            Self::Invites => "invites",
            Self::Access => "access",
            Self::Integrations => "integrations",
            Self::Directory => "directory",
            Self::Safety => "safety",
            Self::Audit => "audit",
            Self::Bans => "bans",
            Self::AutoMod => "automod",
            Self::Community => "community",
            Self::Onboarding => "onboarding",
            Self::Insights => "insights",
            Self::Welcome => "welcome",
            Self::Subscriptions => "subscriptions",
            Self::Template => "template",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Profile => "Server profile",
            Self::Tag => "Server tag",
            Self::Engagement => "Engagement",
            Self::Boost => "Boost perks",
            Self::Emoji => "Emoji",
            Self::Stickers => "Stickers",
            Self::Soundboard => "Soundboard",
            Self::Members => "Members",
            Self::Roles => "Roles",
            Self::Invites => "Invites",
            Self::Access => "Access",
            Self::Integrations => "Integrations",
            Self::Directory => "App directory",
            Self::Safety => "Safety setup",
            Self::Audit => "Audit log",
            Self::Bans => "Bans",
            Self::AutoMod => "AutoMod",
            Self::Community => "Community",
            Self::Onboarding => "Onboarding",
            Self::Insights => "Server insights",
            Self::Welcome => "Welcome screen",
            Self::Subscriptions => "Server subscriptions",
            Self::Template => "Server template",
        }
    }

    pub fn shown(self, m: &DiscordModeration, features: &[String]) -> bool {
        let community = features.iter().any(|f| f == "COMMUNITY");
        let has_guide = features.iter().any(|f| f == "GUILD_SERVER_GUIDE");
        match self {
            Self::Profile | Self::Engagement | Self::Boost => true,
            Self::Tag
            | Self::Invites
            | Self::Access
            | Self::Directory
            | Self::Safety
            | Self::AutoMod
            | Self::Community
            | Self::Template => m.manage_guild,
            Self::Emoji | Self::Stickers | Self::Soundboard => m.manage_expressions,
            Self::Members => m.kick || m.ban || m.timeout || m.manage_roles || m.manage_guild,
            Self::Roles => m.manage_roles,
            Self::Integrations => m.manage_guild || m.manage_webhooks,
            Self::Audit => m.audit_log,
            Self::Bans => m.ban,
            Self::Onboarding => m.manage_guild && m.manage_roles && community,
            Self::Insights => (m.insights == Some(true) || m.manage_guild) && community,
            Self::Welcome => m.manage_guild && community && !has_guide,
            Self::Subscriptions => m.owner,
        }
    }
}

pub fn perm_bit_tri(allow: &str, deny: &str, bit: u32) -> i8 {
    let a = allow.parse::<u128>().unwrap_or(0);
    let d = deny.parse::<u128>().unwrap_or(0);
    let mask = 1u128 << bit;
    if (a & mask) != 0 {
        1
    } else if (d & mask) != 0 {
        -1
    } else {
        0
    }
}

pub fn with_perm_bit_tri(allow: &str, deny: &str, bit: u32, tri: i8) -> (String, String) {
    let mut a = allow.parse::<u128>().unwrap_or(0);
    let mut d = deny.parse::<u128>().unwrap_or(0);
    let mask = 1u128 << bit;
    a &= !mask;
    d &= !mask;
    if tri > 0 {
        a |= mask;
    } else if tri < 0 {
        d |= mask;
    }
    (a.to_string(), d.to_string())
}

pub(crate) fn discord_guild_folders_payload(next: &[DiscordRailItem]) -> Value {
    crate::discord_settings::discord_user_settings_payload(json!({ "guildFolders": next }))
}

pub fn move_server_in_rail(
    rail: &[DiscordRailItem],
    guild_id: &str,
    mode: &str,
) -> Option<Vec<DiscordRailItem>> {
    let mut next: Vec<DiscordRailItem> = rail.to_vec();
    let from_idx = next
        .iter()
        .position(|item| item.guild_ids.iter().any(|g| g == guild_id))?;
    let in_folder = next[from_idx].id.is_some();
    match mode {
        "folderFirst" if in_folder => {
            let ids = &mut next[from_idx].guild_ids;
            let pos = ids.iter().position(|g| g == guild_id)?;
            if pos == 0 {
                return None;
            }
            let id = ids.remove(pos);
            ids.insert(0, id);
            Some(next)
        }
        "folderLast" if in_folder => {
            let ids = &mut next[from_idx].guild_ids;
            let pos = ids.iter().position(|g| g == guild_id)?;
            if pos + 1 == ids.len() {
                return None;
            }
            let id = ids.remove(pos);
            ids.push(id);
            Some(next)
        }
        "noFolder" if in_folder => {
            let ids = &mut next[from_idx].guild_ids;
            let pos = ids.iter().position(|g| g == guild_id)?;
            let id = ids.remove(pos);
            let insert_at = if ids.is_empty() {
                next.remove(from_idx);
                from_idx
            } else {
                from_idx + 1
            };
            next.insert(
                insert_at,
                DiscordRailItem {
                    id: None,
                    name: None,
                    color: None,
                    guild_ids: vec![id],
                },
            );
            Some(next)
        }
        "listFirst" => {
            if !in_folder && from_idx == 0 {
                return None;
            }
            let ids = &mut next[from_idx].guild_ids;
            let pos = ids.iter().position(|g| g == guild_id)?;
            let id = ids.remove(pos);
            if ids.is_empty() {
                next.remove(from_idx);
            }
            next.insert(
                0,
                DiscordRailItem {
                    id: None,
                    name: None,
                    color: None,
                    guild_ids: vec![id],
                },
            );
            Some(next)
        }
        "listLast" => {
            if !in_folder && from_idx + 1 == next.len() {
                return None;
            }
            let ids = &mut next[from_idx].guild_ids;
            let pos = ids.iter().position(|g| g == guild_id)?;
            let id = ids.remove(pos);
            if ids.is_empty() {
                next.remove(from_idx);
            }
            next.push(DiscordRailItem {
                id: None,
                name: None,
                color: None,
                guild_ids: vec![id],
            });
            Some(next)
        }
        _ => None,
    }
}

pub fn format_shop_price(amount: i64, currency: &str, exponent: i32) -> String {
    let div = 10_f64.powi(exponent.clamp(0, 4));
    let val = (amount as f64) / div;
    let sym = match currency.to_lowercase().as_str() {
        "usd" => "$",
        "eur" => "€",
        "gbp" => "£",
        _ => "$",
    };
    format!("{sym}{val:.2}")
}

pub const MAX_SHOP_VIDEO_PLAYERS: usize = 2;
const MAX_SHOP_STILL_DECODES: usize = 2;
const MAX_SHOP_ANIM_DECODES: usize = 2;
const MAX_SHOP_ANIM_CACHE_ENTRIES: usize = 24;
const MAX_SHOP_ANIM_CACHE_BYTES: usize = 16 << 20;
const MAX_SHOP_ANIM_FRAMES: usize = 96;
const MAX_SHOP_ANIM_CLIP_BYTES: usize = 4 << 20;
const MAX_SHOP_DETAIL_CACHE: usize = 64;
const SHOP_TRY_ON_SECS: f64 = 8.0;
const SHOP_ANIM_MAX_FPS: f64 = 20.0;
pub(crate) const SHOP_ANIM_FRAME_STEP_SECS: f64 = 1.0 / SHOP_ANIM_MAX_FPS;

#[derive(Clone)]
pub enum ShopStillSlot {
    Loading,
    Ready(rune::Image),
    Failed,
}

#[derive(Clone)]
pub struct ShopAnimFrame {
    pub rgba: Vec<u8>,
    pub end_secs: f64,
}

#[derive(Clone)]
pub struct ShopAnimClip {
    pub width: u32,
    pub height: u32,
    pub natural_w: u32,
    pub natural_h: u32,
    pub pixels: rune::Pixels,
    pub frames: std::sync::Arc<Vec<ShopAnimFrame>>,
    pub period_secs: f64,
    pub plays: Option<u32>,
    pub decoded_bytes: usize,
}

impl ShopAnimClip {
    pub(crate) fn from_decoded(decoded: DecodedShopAnim) -> Self {
        let pixels = rune::Pixels::new();
        if let Some(first) = decoded.frames.first() {
            pixels.set(decoded.width, decoded.height, first.rgba.clone());
        }
        Self {
            width: decoded.width,
            height: decoded.height,
            natural_w: decoded.natural_w,
            natural_h: decoded.natural_h,
            pixels,
            frames: std::sync::Arc::new(decoded.frames),
            period_secs: decoded.period_secs,
            plays: decoded.plays,
            decoded_bytes: decoded.decoded_bytes,
        }
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1 && self.period_secs > 0.0
    }

    pub fn frame_index_at(&self, elapsed_secs: f64) -> Option<usize> {
        if self.frames.is_empty() {
            return None;
        }
        if !self.is_animated() {
            return Some(0);
        }
        let t = elapsed_secs.max(0.0);
        let play = (t / self.period_secs).floor();
        if self.plays.is_some_and(|n| play >= f64::from(n)) {
            return None;
        }
        let within = t - play * self.period_secs;
        let idx = self
            .frames
            .partition_point(|f| f.end_secs <= within)
            .min(self.frames.len() - 1);
        Some(idx)
    }

    pub fn next_change_after(&self, elapsed_secs: f64, shown_frame: usize) -> Option<f64> {
        if !self.is_animated() {
            return None;
        }
        let t = elapsed_secs.max(0.0);
        let play = (t / self.period_secs).floor();
        if self.plays.is_some_and(|n| play >= f64::from(n)) {
            return None;
        }
        let end = self
            .frames
            .get(shown_frame)
            .map_or(self.period_secs, |f| f.end_secs);
        if shown_frame + 1 >= self.frames.len()
            && self.plays.is_some_and(|n| play + 1.0 >= f64::from(n))
        {
            return None;
        }
        let mut next = play * self.period_secs + end;
        if next <= t + 1e-6 {
            next = (play + 1.0) * self.period_secs;
            if self.plays.is_some_and(|n| play + 1.0 >= f64::from(n)) {
                return None;
            }
        }
        Some(next)
    }
}

#[derive(Clone)]
pub enum ShopAnimSlot {
    Loading,
    Ready(ShopAnimClip),
    Failed,
}

pub(crate) struct DecodedShopAnim {
    pub width: u32,
    pub height: u32,
    pub natural_w: u32,
    pub natural_h: u32,
    pub frames: Vec<ShopAnimFrame>,
    pub period_secs: f64,
    pub plays: Option<u32>,
    pub decoded_bytes: usize,
}

#[cfg(windows)]
struct ShopAnimJob {
    cache_key: String,
    url: String,
    dir: std::path::PathBuf,
    max_w: u32,
    max_h: u32,
    handle: rune::AppHandle<AppState>,
}

#[cfg(windows)]
static SHOP_ANIM_QUEUE: LazyLock<Mutex<(VecDeque<ShopAnimJob>, usize)>> =
    LazyLock::new(|| Mutex::new((VecDeque::new(), 0)));

fn fit_within_box(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (1, 1);
    }
    let mw = max_w.max(1);
    let mh = max_h.max(1);
    if w <= mw && h <= mh {
        return (w, h);
    }
    let scale = (mw as f64 / w as f64).min(mh as f64 / h as f64);
    let nw = ((w as f64 * scale).round() as u32).clamp(1, mw);
    let nh = ((h as f64 * scale).round() as u32).clamp(1, mh);
    (nw, nh)
}

fn shop_anim_loop_plays(count: image::metadata::LoopCount, gif_style: bool) -> Option<u32> {
    match count {
        image::metadata::LoopCount::Infinite => None,
        image::metadata::LoopCount::Finite(n) => {
            let v = n.get();
            Some(if gif_style { v.saturating_add(1) } else { v })
        }
    }
}

fn decimate_shop_anim_frames(
    source_frames: image::Frames<'_>,
    src_w: u32,
    src_h: u32,
    max_w: u32,
    max_h: u32,
    plays: Option<u32>,
) -> Option<DecodedShopAnim> {
    if src_w == 0 || src_h == 0 || src_w > 8192 || src_h > 8192 {
        return None;
    }
    let (tw, th) = fit_within_box(src_w, src_h, max_w, max_h);
    let frame_bytes = (tw as usize).saturating_mul(th as usize).saturating_mul(4);
    if frame_bytes == 0 || frame_bytes > MAX_SHOP_ANIM_CLIP_BYTES {
        return None;
    }
    let mut kept: Vec<ShopAnimFrame> = Vec::new();
    let mut src_elapsed = 0.0_f64;
    let mut next_keep = 0.0_f64;
    let mut total_bytes = 0usize;
    for next in source_frames {
        let frame = match next {
            Ok(f) => f,
            Err(_) if !kept.is_empty() => break,
            Err(_) => return None,
        };
        let (numer, denom) = frame.delay().numer_denom_ms();
        let ms = f64::from(numer) / f64::from(denom.max(1));
        let dur = if ms <= 10.0 { 0.1 } else { ms / 1000.0 };
        let frame_start = src_elapsed;
        src_elapsed += dur;
        if !kept.is_empty() && frame_start + 1e-6 < next_keep {
            if let Some(last) = kept.last_mut() {
                last.end_secs = src_elapsed;
            }
            continue;
        }
        if kept.len() >= MAX_SHOP_ANIM_FRAMES
            || total_bytes.saturating_add(frame_bytes) > MAX_SHOP_ANIM_CLIP_BYTES
        {
            if let Some(last) = kept.last_mut() {
                last.end_secs = src_elapsed;
            }
            continue;
        }
        let buf = frame.into_buffer();
        let resized = if buf.width() != tw || buf.height() != th {
            image::imageops::resize(&buf, tw, th, image::imageops::FilterType::Triangle)
        } else {
            buf
        };
        let rgba = resized.into_raw();
        if let Some(last) = kept.last_mut()
            && last.rgba == rgba
        {
            last.end_secs = src_elapsed;
            while next_keep <= frame_start + 1e-6 {
                next_keep += SHOP_ANIM_FRAME_STEP_SECS;
            }
            continue;
        }
        total_bytes = total_bytes.saturating_add(rgba.len());
        kept.push(ShopAnimFrame {
            rgba,
            end_secs: src_elapsed,
        });
        while next_keep <= frame_start + 1e-6 {
            next_keep += SHOP_ANIM_FRAME_STEP_SECS;
        }
    }
    if kept.is_empty() {
        return None;
    }
    let period_secs = kept.last().map_or(0.0, |f| f.end_secs);
    Some(DecodedShopAnim {
        width: tw,
        height: th,
        natural_w: src_w,
        natural_h: src_h,
        frames: kept,
        period_secs,
        plays,
        decoded_bytes: total_bytes,
    })
}

pub(crate) fn decode_shop_anim_frames(
    bytes: &[u8],
    max_w: u32,
    max_h: u32,
) -> Option<DecodedShopAnim> {
    use image::{AnimationDecoder, ImageDecoder};
    let mw = max_w.max(32);
    let mh = max_h.max(32);
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && let Ok(dec) = image::codecs::png::PngDecoder::new(std::io::Cursor::new(bytes))
        && dec.is_apng().unwrap_or(false)
    {
        let (w, h) = dec.dimensions();
        if let Ok(apng) = dec.apng() {
            let plays = shop_anim_loop_plays(apng.loop_count(), false);
            return decimate_shop_anim_frames(apng.into_frames(), w, h, mw, mh, plays);
        }
    }
    if bytes.len() > 12
        && &bytes[..4] == b"RIFF"
        && &bytes[8..12] == b"WEBP"
        && let Ok(mut dec) = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(bytes))
        && dec.has_animation()
    {
        let _ = dec.set_background_color(image::Rgba([0, 0, 0, 0]));
        let (w, h) = dec.dimensions();
        let plays = shop_anim_loop_plays(dec.loop_count(), false);
        return decimate_shop_anim_frames(dec.into_frames(), w, h, mw, mh, plays);
    }
    if bytes.starts_with(b"GIF8")
        && let Ok(dec) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes))
    {
        let (w, h) = dec.dimensions();
        let plays = shop_anim_loop_plays(dec.loop_count(), true);
        return decimate_shop_anim_frames(dec.into_frames(), w, h, mw, mh, plays);
    }
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let (tw, th) = fit_within_box(w, h, mw, mh);
    let out = if w != tw || h != th {
        image::imageops::resize(&rgba, tw, th, image::imageops::FilterType::Triangle)
    } else {
        rgba
    };
    let raw = out.into_raw();
    let decoded_bytes = raw.len();
    Some(DecodedShopAnim {
        width: tw,
        height: th,
        natural_w: w,
        natural_h: h,
        frames: vec![ShopAnimFrame {
            rgba: raw,
            end_secs: 0.0,
        }],
        period_secs: 0.0,
        plays: None,
        decoded_bytes,
    })
}

fn insert_shop_anim_slot(ad: &DiscordAdminState, key: String, slot: ShopAnimSlot) {
    let mut map = ad.shop_anim_clips.borrow_mut();
    let mut order = ad.shop_anim_clip_order.borrow_mut();
    map.insert(key.clone(), slot);
    order.retain(|k| k != &key);
    order.push_back(key);
    let total_bytes = |m: &HashMap<String, ShopAnimSlot>| -> usize {
        m.values()
            .map(|s| match s {
                ShopAnimSlot::Ready(c) => c.decoded_bytes,
                _ => 0,
            })
            .sum()
    };
    while map.len() > MAX_SHOP_ANIM_CACHE_ENTRIES
        || (map.len() > 1 && total_bytes(&map) > MAX_SHOP_ANIM_CACHE_BYTES)
    {
        let Some(oldest) = order.pop_front() else {
            break;
        };
        map.remove(&oldest);
    }
}

#[cfg(windows)]
fn enqueue_shop_anim_decode(job: ShopAnimJob) {
    let mut guard = SHOP_ANIM_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    guard.0.push_back(job);
    if guard.1 >= MAX_SHOP_ANIM_DECODES {
        return;
    }
    guard.1 += 1;
    drop(guard);
    let _ = std::thread::Builder::new()
        .name("exo-shop-anim".into())
        .spawn(|| {
            loop {
                let job = {
                    let mut g = SHOP_ANIM_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(next) = g.0.pop_front() else {
                        g.1 = g.1.saturating_sub(1);
                        return;
                    };
                    next
                };
                let decoded = exo_rpc::remote_art::fetch_cached_image(&job.url, &job.dir)
                    .and_then(|path| std::fs::read(path).ok())
                    .and_then(|bytes| decode_shop_anim_frames(&bytes, job.max_w, job.max_h));
                let key = job.cache_key;
                job.handle.update_if(move |s, _| {
                    let slot = match decoded {
                        Some(d) => ShopAnimSlot::Ready(ShopAnimClip::from_decoded(d)),
                        None => ShopAnimSlot::Failed,
                    };
                    insert_shop_anim_slot(&s.discord.admin, key, slot);
                    s.room == Room::Discord
                        && s.discord.shop_open
                        && (s.discord.admin.shop_hovered_card.is_some()
                            || s.discord.admin.shop_focused_card.is_some()
                            || s.discord.admin.shop_selected.is_some())
                });
            }
        });
}

#[cfg(windows)]
struct ShopStillJob {
    cache_key: String,
    url: String,
    dir: std::path::PathBuf,
    max_side: u32,
    handle: rune::AppHandle<AppState>,
}

#[cfg(windows)]
static SHOP_STILL_QUEUE: LazyLock<Mutex<(VecDeque<ShopStillJob>, usize)>> =
    LazyLock::new(|| Mutex::new((VecDeque::new(), 0)));

#[cfg(windows)]
fn decode_shop_still_rgba(bytes: &[u8], max_side: u32) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let cap = max_side.max(32);
    let out = if w > cap || h > cap {
        let scale = (cap as f32 / w as f32).min(cap as f32 / h as f32);
        let tw = ((w as f32 * scale).round() as u32).max(1);
        let th = ((h as f32 * scale).round() as u32).max(1);
        image::imageops::resize(&rgba, tw, th, image::imageops::FilterType::Triangle)
    } else {
        rgba
    };
    let (ow, oh) = out.dimensions();
    Some((ow, oh, out.into_raw()))
}

#[cfg(windows)]
fn enqueue_shop_still_decode(job: ShopStillJob) {
    let mut guard = SHOP_STILL_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    guard.0.push_back(job);
    if guard.1 >= MAX_SHOP_STILL_DECODES {
        return;
    }
    guard.1 += 1;
    drop(guard);
    let _ = std::thread::Builder::new()
        .name("exo-shop-still".into())
        .spawn(|| {
            loop {
                let job = {
                    let mut g = SHOP_STILL_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(next) = g.0.pop_front() else {
                        g.1 = g.1.saturating_sub(1);
                        return;
                    };
                    next
                };
                let decoded = exo_rpc::remote_art::fetch_cached_image(&job.url, &job.dir)
                    .and_then(|path| std::fs::read(path).ok())
                    .and_then(|bytes| decode_shop_still_rgba(&bytes, job.max_side));
                let key = job.cache_key;
                job.handle.update_if(move |s, _| {
                    let slot = match (decoded, s.image_cache.as_ref()) {
                        (Some((w, h, rgba)), Some(cache)) => {
                            ShopStillSlot::Ready(cache.rgba(w, h, rgba))
                        }
                        _ => ShopStillSlot::Failed,
                    };
                    s.discord
                        .admin
                        .shop_still_images
                        .borrow_mut()
                        .insert(key, slot);
                    s.room == Room::Discord && s.discord.shop_open
                });
            }
        });
}

pub(crate) fn shop_image_is_multiframe(img: &rune::Image) -> bool {
    let Some([w, h]) = img.size() else {
        return false;
    };
    let single_cap = (w as usize)
        .saturating_mul(h as usize)
        .saturating_mul(6)
        .saturating_add(4096);
    img.decoded_bytes() > single_cap
}

fn shop_flatten_still(cache: &rune::ImageCache, img: &rune::Image) -> Option<rune::Image> {
    let (w, h, rgba) = img.pixels().to_rgba8();
    if w == 0 || h == 0 || rgba.is_empty() {
        return None;
    }
    Some(cache.rgba(w, h, rgba))
}

#[derive(Debug, Clone)]
pub struct ShopTryOn {
    pub sku_id: String,
    pub look: DiscordLook,
    pub expires_at: f64,
}

pub struct ShopVideoPlayerEntry {
    pub url: String,
    pub player: Player,
    pub last_used: u64,
    pub last_failed: bool,
    pub last_playing: bool,
}

pub struct ShopAnimPlayback {
    pub clip: ShopAnimClip,
    pub started_at: Option<f64>,
    pub shown_frame: usize,
    pub finished: bool,
}

#[derive(Default)]
pub struct ShopAnimPool {
    pub players: HashMap<String, ShopVideoPlayerEntry>,
    pub anims: HashMap<String, ShopAnimPlayback>,
    pub anim_epoch: Option<f64>,
    pub anim_next_tick: Option<f64>,
    pub seq: u64,
}

impl ShopAnimPool {
    pub fn active_count(&self) -> usize {
        self.players.len()
    }

    pub fn has_active_anims(&self) -> bool {
        self.anims
            .values()
            .any(|a| a.clip.is_animated() && !a.finished)
    }

    pub fn unbind_anim(&mut self, slot_key: &str) {
        self.anims.remove(slot_key);
        if self.anims.is_empty() {
            self.anim_epoch = None;
            self.anim_next_tick = None;
        }
    }

    pub fn bind_anim(&mut self, slot_key: &str, clip: &ShopAnimClip) {
        if let Some(existing) = self.anims.get(slot_key)
            && existing.clip.pixels.signature().0 == clip.pixels.signature().0
        {
            return;
        }
        if let Some(first) = clip.frames.first() {
            clip.pixels.set(clip.width, clip.height, first.rgba.clone());
        }
        self.anims.insert(
            slot_key.to_string(),
            ShopAnimPlayback {
                clip: clip.clone(),
                started_at: self.anim_epoch,
                shown_frame: 0,
                finished: !clip.is_animated(),
            },
        );
    }

    pub fn step_anims(&mut self, now: f64) -> Option<f64> {
        let mut any_running = false;
        let mut min_next_due: Option<f64> = None;
        let step_due = self.anim_next_tick.is_none_or(|due| now >= due);
        let epoch = *self.anim_epoch.get_or_insert(now);
        for entry in self.anims.values_mut() {
            if !entry.clip.is_animated() || entry.finished {
                continue;
            }
            let started = *entry.started_at.get_or_insert(epoch);
            let elapsed = (now - started).max(0.0);
            if step_due {
                match entry.clip.frame_index_at(elapsed) {
                    Some(idx) => {
                        if idx != entry.shown_frame {
                            entry.shown_frame = idx;
                            if let Some(frame) = entry.clip.frames.get(idx) {
                                entry.clip.pixels.set(
                                    entry.clip.width,
                                    entry.clip.height,
                                    frame.rgba.clone(),
                                );
                            }
                        }
                        if let Some(next_elapsed) =
                            entry.clip.next_change_after(elapsed, entry.shown_frame)
                        {
                            let due = (started + next_elapsed).max(now + SHOP_ANIM_FRAME_STEP_SECS);
                            min_next_due = Some(min_next_due.map_or(due, |cur| cur.min(due)));
                            any_running = true;
                        } else {
                            entry.finished = true;
                        }
                    }
                    None => {
                        entry.finished = true;
                    }
                }
            } else {
                any_running = true;
            }
        }
        if !any_running {
            self.anim_epoch = None;
            self.anim_next_tick = None;
            return None;
        }
        if step_due {
            let next = min_next_due.unwrap_or(now + SHOP_ANIM_FRAME_STEP_SECS);
            self.anim_next_tick = Some(next);
            Some(next)
        } else {
            self.anim_next_tick
        }
    }

    pub fn sync_video_wakers(&mut self, waker: Option<Waker>) {
        let driven_by_anims = self.has_active_anims();
        for entry in self.players.values() {
            let ready = matches!(
                entry.player.state(),
                PlayerState::Ready | PlayerState::Playing
            );
            if driven_by_anims && ready {
                entry.player.set_waker(std::sync::Arc::new(|| {}));
            } else if let Some(ref w) = waker {
                entry.player.set_waker(w.clone());
            }
        }
    }

    pub fn acquire_video(&mut self, key: &str, url: &str, waker: Option<Waker>) -> Option<Player> {
        exo_rpc::remote_art::parse_allowed_https(url)?;
        self.seq = self.seq.saturating_add(1);
        let seq = self.seq;
        if let Some(entry) = self.players.get_mut(key) {
            if entry.url == url {
                entry.last_used = seq;
                if !entry.player.muted() {
                    entry.player.set_muted(true);
                }
                if !entry.player.looping() {
                    entry.player.set_looping(true);
                }
                if !matches!(entry.player.state(), PlayerState::Failed(_))
                    && !entry.player.is_playing()
                {
                    entry.player.play();
                }
                return Some(entry.player.clone());
            }
            entry.player.pause();
            self.players.remove(key);
        }
        while self.players.len() >= MAX_SHOP_VIDEO_PLAYERS {
            let Some(oldest) = self
                .players
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(old) = self.players.remove(&oldest) {
                old.player.pause();
            }
        }
        let player = Player::url(url.to_string());
        player.set_muted(true);
        player.set_looping(true);
        if let Some(w) = waker {
            player.set_waker(w);
        }
        player.play();
        let init_state = player.state();
        let out = player.clone();
        self.players.insert(
            key.to_string(),
            ShopVideoPlayerEntry {
                url: url.to_string(),
                player,
                last_used: seq,
                last_failed: matches!(init_state, PlayerState::Failed(_)),
                last_playing: matches!(init_state, PlayerState::Playing | PlayerState::Ready),
            },
        );
        Some(out)
    }

    pub fn retain_prefix(&mut self, prefix: &str) -> bool {
        let stale: Vec<String> = self
            .players
            .keys()
            .filter(|k| !k.starts_with(prefix))
            .cloned()
            .collect();
        let mut changed = false;
        for k in stale {
            if let Some(entry) = self.players.remove(&k) {
                entry.player.pause();
                changed = true;
            }
        }
        self.anims.retain(|k, _| k.starts_with(prefix));
        if self.anims.is_empty() {
            self.anim_epoch = None;
            self.anim_next_tick = None;
        }
        changed
    }

    pub fn pause_all(&mut self) -> bool {
        let had_players = !self.players.is_empty();
        for (_, entry) in self.players.drain() {
            entry.player.pause();
        }
        self.anims.clear();
        self.anim_epoch = None;
        self.anim_next_tick = None;
        had_players
    }

    pub fn poll_state_changes(&mut self) -> bool {
        let mut changed = false;
        for entry in self.players.values_mut() {
            let state = entry.player.state();
            let failed = matches!(state, PlayerState::Failed(_));
            let playing = matches!(state, PlayerState::Playing | PlayerState::Ready);
            if failed != entry.last_failed || playing != entry.last_playing {
                entry.last_failed = failed;
                entry.last_playing = playing;
                changed = true;
            }
        }
        changed
    }
}

pub fn product_items(p: &DiscordShopProduct) -> &[DiscordShopItem] {
    if !p.items.is_empty() {
        &p.items
    } else if let Some(v) = p.variants.iter().find(|v| !v.items.is_empty()) {
        &v.items
    } else if let Some(b) = p.bundled_products.iter().find(|b| !b.items.is_empty()) {
        &b.items
    } else {
        &[]
    }
}

pub fn product_all_items<'a>(p: &'a DiscordShopProduct) -> Vec<&'a DiscordShopItem> {
    let mut out: Vec<&'a DiscordShopItem> = Vec::new();
    let mut push_unique = |item: &'a DiscordShopItem| {
        if !matches!(item.kind, 0..=2) {
            return;
        }
        if !out
            .iter()
            .any(|e| e.kind == item.kind && e.sku_id == item.sku_id)
        {
            out.push(item);
        }
    };
    for item in product_items(p) {
        push_unique(item);
    }
    for b in &p.bundled_products {
        for item in product_items(b) {
            push_unique(item);
        }
    }
    out
}

pub fn is_bundle_product(p: &DiscordShopProduct) -> bool {
    if p.kind == 1000 || p.bundled_products.len() > 1 {
        return true;
    }
    let mut kinds = HashSet::new();
    for item in product_all_items(p) {
        kinds.insert(item.kind);
    }
    kinds.len() > 1
}

pub fn product_kind(p: &DiscordShopProduct) -> Option<ShopTab> {
    let first = product_items(p).first()?;
    match first.kind {
        0 => Some(ShopTab::Decoration),
        1 => Some(ShopTab::Effect),
        2 => Some(ShopTab::Nameplate),
        _ => None,
    }
}

fn shop_item_kind_label(kind: i32) -> &'static str {
    match kind {
        0 => "Avatar decoration",
        1 => "Profile effect",
        2 => "Nameplate",
        _ => "Collectible",
    }
}

fn shop_item_equip_kind(kind: i32) -> Option<&'static str> {
    match kind {
        0 => Some("decoration"),
        1 => Some("effect"),
        2 => Some("nameplate"),
        _ => None,
    }
}

fn shop_product_kind_label(p: &DiscordShopProduct) -> &'static str {
    if is_bundle_product(p) {
        return "Bundle";
    }
    match product_kind(p) {
        Some(ShopTab::Decoration) => "Avatar decoration",
        Some(ShopTab::Effect) => "Profile effect",
        Some(ShopTab::Nameplate) => "Nameplate",
        _ => "Collectible",
    }
}

fn shop_bundle_contents_summary(p: &DiscordShopProduct) -> Option<String> {
    if !is_bundle_product(p) {
        return None;
    }
    let mut labels: Vec<&'static str> = Vec::new();
    for item in product_all_items(p) {
        let lbl = shop_item_kind_label(item.kind);
        if !labels.contains(&lbl) {
            labels.push(lbl);
        }
    }
    if labels.is_empty() {
        None
    } else {
        Some(format!("Includes {}", labels.join(" + ")))
    }
}

fn shop_product_description(p: &DiscordShopProduct) -> Option<String> {
    if let Some(s) = p
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(s.to_string());
    }
    for item in product_all_items(p) {
        if let Some(s) = item
            .accessibility_label
            .as_deref()
            .or(item.label.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(s.to_string());
        }
    }
    None
}

fn shop_nameplate_palette_rgb(palette: &str) -> Option<u32> {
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

fn shop_tnum(mut ts: TextStyle) -> TextStyle {
    ts.features = "'tnum' 1";
    ts
}

fn is_static_raster_shop_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || exo_rpc::remote_art::parse_allowed_https(trimmed).is_none()
        || exo_rpc::remote_art::is_video_url(trimmed)
    {
        return false;
    }
    let path = trimmed
        .split(['?', '#'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    !(path.ends_with(".m4v")
        || path.ends_with(".json")
        || path.ends_with(".lottie")
        || path.ends_with("/animated")
        || path.ends_with("/video")
        || path.contains("/video/"))
}

fn is_animated_image_shop_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || exo_rpc::remote_art::parse_allowed_https(trimmed).is_none()
        || exo_rpc::remote_art::is_video_url(trimmed)
    {
        return false;
    }
    let path = trimmed
        .split(['?', '#'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    !(path.ends_with(".m4v")
        || path.ends_with(".json")
        || path.ends_with(".lottie")
        || path.ends_with("/video")
        || path.contains("/video/"))
}

fn push_unique_shop_url(out: &mut Vec<String>, candidate: String) {
    if is_static_raster_shop_url(&candidate) && !out.iter().any(|existing| existing == &candidate) {
        out.push(candidate);
    }
}

fn push_unique_anim_url(out: &mut Vec<String>, candidate: String) {
    if is_animated_image_shop_url(&candidate) && !out.iter().any(|existing| existing == &candidate)
    {
        out.push(candidate);
    }
}

pub fn shop_item_static_candidates(item: &DiscordShopItem, prod_sku: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in [
        item.thumbnail_preview_src.as_deref(),
        item.static_frame_src.as_deref(),
        item.reduced_motion_src.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        push_unique_shop_url(&mut out, raw.trim().to_string());
    }
    let item_sku = item.sku_id.trim();
    if !item_sku.is_empty() && matches!(item.kind, 0..=2) {
        push_unique_shop_url(
            &mut out,
            format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{item_sku}/static"),
        );
    }
    if let Some(asset) = item
        .asset
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        if asset.starts_with("https://") {
            push_unique_shop_url(&mut out, asset.to_string());
        } else if item.kind == 0 {
            push_unique_shop_url(
                &mut out,
                format!(
                    "https://cdn.discordapp.com/avatar-decoration-presets/{asset}.png?size=160&passthrough=false"
                ),
            );
        } else if item.kind == 2 {
            let clean = asset.trim_matches('/');
            if !clean.is_empty() {
                push_unique_shop_url(
                    &mut out,
                    format!("https://cdn.discordapp.com/assets/collectibles/{clean}/static.png"),
                );
            }
        }
    }
    let prod_sku = prod_sku.trim();
    if !prod_sku.is_empty() && prod_sku != item_sku && matches!(item.kind, 0..=2) {
        push_unique_shop_url(
            &mut out,
            format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{prod_sku}/static"),
        );
    }
    out
}

pub fn shop_item_animated_image_candidates(item: &DiscordShopItem, prod_sku: &str) -> Vec<String> {
    let mut out = Vec::new();
    let item_sku = item.sku_id.trim();
    if !item_sku.is_empty() && matches!(item.kind, 0..=2) {
        push_unique_anim_url(
            &mut out,
            format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{item_sku}/animated"),
        );
    }
    if item.kind == 0
        && let Some(asset) = item
            .asset
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
        && !asset.starts_with("https://")
    {
        push_unique_anim_url(
            &mut out,
            format!(
                "https://cdn.discordapp.com/avatar-decoration-presets/{asset}.png?size=160&passthrough=true"
            ),
        );
    }
    let prod_sku = prod_sku.trim();
    if !prod_sku.is_empty() && prod_sku != item_sku && matches!(item.kind, 0..=2) {
        push_unique_anim_url(
            &mut out,
            format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{prod_sku}/animated"),
        );
    }
    out
}

pub fn shop_nameplate_video_url(item: &DiscordShopItem) -> Option<String> {
    let sku = item.sku_id.trim();
    if item.kind == 2 && !sku.is_empty() {
        Some(format!(
            "https://cdn.discordapp.com/media/v1/collectibles-shop/{sku}/video"
        ))
    } else {
        None
    }
}

pub fn shop_product_art_candidates(p: &DiscordShopProduct) -> Vec<String> {
    let mut out = Vec::new();
    let mut all_items: Vec<&DiscordShopItem> = product_items(p).iter().collect();
    for b in &p.bundled_products {
        for item in product_items(b) {
            if !all_items
                .iter()
                .any(|existing| std::ptr::eq(*existing, item))
            {
                all_items.push(item);
            }
        }
    }
    for item in &all_items {
        for url in shop_item_static_candidates(item, &p.sku_id) {
            push_unique_shop_url(&mut out, url);
        }
    }
    out
}

pub fn shop_product_art_url(p: &DiscordShopProduct) -> Option<String> {
    shop_product_art_candidates(p).into_iter().next()
}

struct ShopPricing {
    display: String,
    regular: Option<String>,
    discount_pct: Option<i32>,
}

fn shop_product_pricing(prod: &DiscordShopProduct, nitro: bool) -> ShopPricing {
    let price_for_tier = |tier: &str| {
        prod.prices.get(tier).and_then(|t| {
            t.country_prices
                .prices
                .iter()
                .find(|pe| !pe.currency.eq_ignore_ascii_case("discord_orb"))
                .or_else(|| t.country_prices.prices.first())
        })
    };
    let regular = price_for_tier("0");
    let member = price_for_tier("4").or_else(|| price_for_tier("2"));
    let cheaper = match (regular, member) {
        (Some(r), Some(m)) if m.amount > 0 && m.amount < r.amount => Some(m),
        _ => None,
    };
    let pay = if nitro {
        cheaper.or(regular).or(member)
    } else {
        regular.or(member)
    };
    let discount_pct = match (regular, cheaper) {
        (Some(r), Some(m)) if nitro && r.amount > 0 => {
            let pct = (((r.amount - m.amount) as f64 / r.amount as f64) * 100.0).round() as i32;
            (pct > 0).then_some(pct)
        }
        _ => None,
    };
    ShopPricing {
        display: pay
            .map(|pe| format_shop_price(pe.amount, &pe.currency, pe.exponent))
            .unwrap_or_else(|| "—".into()),
        regular: regular.map(|pe| format_shop_price(pe.amount, &pe.currency, pe.exponent)),
        discount_pct,
    }
}

struct ShopOwnerIdentity {
    name: String,
    handle: String,
    status: String,
    avatar_url: Option<String>,
    banner_url: Option<String>,
    accent_color: Option<u32>,
    bio: String,
    status_line: String,
}

impl ShopOwnerIdentity {
    fn from_state(s: &AppState) -> Self {
        let me = s.discord.home.me.as_ref();
        let acct = s.discord.settings_ext.account.as_ref();
        let name = me
            .map(|m| m.name.trim())
            .filter(|n| !n.is_empty())
            .or_else(|| {
                acct.and_then(|a| a.global_name.as_deref())
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
            })
            .or_else(|| {
                acct.and_then(|a| a.username.as_deref())
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
            })
            .unwrap_or("You")
            .to_string();
        let handle_raw = acct
            .and_then(|a| a.username.as_deref())
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| name.to_lowercase().replace(' ', ""));
        let handle = format!("@{handle_raw}");
        let status = me
            .and_then(|m| m.status.as_deref())
            .unwrap_or("online")
            .to_string();
        let avatar_url = me
            .and_then(|m| m.avatar.as_deref())
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(str::to_string)
            .or_else(|| {
                let a = acct?;
                let av = a
                    .avatar
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| !u.is_empty())?;
                if av.starts_with("https://") {
                    Some(av.to_string())
                } else if !a.id.is_empty() {
                    Some(format!(
                        "https://cdn.discordapp.com/avatars/{}/{av}.webp?size=160&quality=lossless",
                        a.id
                    ))
                } else {
                    None
                }
            });
        let banner_url = acct.and_then(|a| {
            let b = a
                .banner
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty())?;
            if b.starts_with("https://") {
                Some(b.to_string())
            } else if !a.id.is_empty() {
                Some(format!(
                    "https://cdn.discordapp.com/banners/{}/{b}.webp?size=600",
                    a.id
                ))
            } else {
                None
            }
        });
        let accent_color = acct.and_then(|a| a.accent_color);
        let fallback_status = match status.as_str() {
            "idle" => "Idle",
            "dnd" => "Do not disturb",
            "offline" | "invisible" => "Offline",
            _ => "Online",
        };
        let custom_status = s
            .discord
            .custom_status
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty());
        let account_bio = acct.map(|a| a.bio.trim()).filter(|b| !b.is_empty());
        let bio = account_bio
            .or(custom_status)
            .unwrap_or(fallback_status)
            .to_string();
        let status_line = custom_status
            .or(account_bio)
            .unwrap_or(fallback_status)
            .to_string();
        Self {
            name,
            handle,
            status,
            avatar_url,
            banner_url,
            accent_color,
            bio,
            status_line,
        }
    }
}

pub(crate) fn shop_try_on_active(s: &AppState) -> bool {
    s.discord
        .admin
        .shop_try_on
        .as_ref()
        .is_some_and(|t| s.clock_now() < t.expires_at)
}

pub(crate) fn effective_me_look(s: &AppState) -> Option<DiscordLook> {
    if let Some(ref try_on) = s.discord.admin.shop_try_on
        && s.clock_now() < try_on.expires_at
    {
        return Some(try_on.look.clone());
    }
    s.discord.home.me.as_ref().and_then(|m| m.look.clone())
}

fn shop_item_is_worn(s: &AppState, item: &DiscordShopItem) -> bool {
    let ad = &s.discord.admin;
    let me_look = s.discord.home.me.as_ref().and_then(|m| m.look.as_ref());
    match item.kind {
        0 => {
            ad.shop_worn_decoration
                .as_deref()
                .or_else(|| me_look.and_then(|l| l.decoration.as_ref()?.sku_id.as_deref()))
                == Some(item.sku_id.as_str())
        }
        1 => ad.shop_worn_effect.as_deref() == Some(item.sku_id.as_str()),
        2 => {
            ad.shop_worn_nameplate
                .as_deref()
                .or_else(|| me_look.and_then(|l| Some(l.nameplate.as_ref()?.sku_id.as_str())))
                == Some(item.sku_id.as_str())
        }
        _ => false,
    }
}

fn shop_product_is_worn(s: &AppState, prod: &DiscordShopProduct) -> bool {
    product_all_items(prod)
        .iter()
        .any(|item| shop_item_is_worn(s, item))
}

fn shop_resolved_effect_layers<'a>(
    s: &'a AppState,
    prod: &'a DiscordShopProduct,
    item: &'a DiscordShopItem,
) -> &'a [DiscordShopEffectLayer] {
    if !item.effects.is_empty() {
        return &item.effects;
    }
    if let Some(detail) = s.discord.admin.shop_product_details.get(&prod.sku_id)
        && let Some(found) = product_all_items(detail)
            .into_iter()
            .find(|i| i.kind == 1 && (i.sku_id == item.sku_id || !i.effects.is_empty()))
        && !found.effects.is_empty()
    {
        return &found.effects;
    }
    if let Some(detail) = s.discord.admin.shop_product_details.get(&item.sku_id)
        && let Some(found) = product_all_items(detail)
            .into_iter()
            .find(|i| i.kind == 1 && !i.effects.is_empty())
    {
        return &found.effects;
    }
    &[]
}

fn shop_product_stage_backdrop(
    prod: &DiscordShopProduct,
    item: Option<&DiscordShopItem>,
    mut node: El,
) -> El {
    let bg_colors = prod
        .styles
        .as_ref()
        .map(|st| st.background_colors.as_slice())
        .filter(|c| !c.is_empty())
        .or_else(|| {
            prod.variants
                .first()
                .and_then(|v| v.styles.as_ref())
                .map(|st| st.background_colors.as_slice())
                .filter(|c| !c.is_empty())
        });
    if let Some(colors) = bg_colors {
        let top = hex(colors[0], 0.42);
        let bot = hex(*colors.get(1).unwrap_or(&colors[0]), 0.24);
        node = node.linear_gradient(std::f32::consts::PI, [(0.0, top), (1.0, bot)]);
    } else if let Some(rgb) = item
        .and_then(|i| i.palette.as_deref())
        .and_then(shop_nameplate_palette_rgb)
    {
        let base = hex(rgb, 1.0);
        node = node.linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0.0, placeholder_fill()), (1.0, base.alpha(0.26))],
        );
    }
    node
}

fn shop_status_dot_color(status: &str) -> Color {
    match status {
        "online" => good(),
        "idle" => exo_kit::warn(),
        "dnd" => bad(),
        _ => fg_secondary(),
    }
}

fn shop_owner_avatar_base(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    size: f32,
    status_ring_bg: Option<Color>,
    scale: f32,
) -> El {
    let radius = size * 0.5;
    let mut inner = el()
        .size(size, size)
        .radius(radius)
        .clip_rounded(radius)
        .fill(avatar_fill(&owner.name))
        .center();
    let av_dim = if size <= 56.0 { 64.0 } else { 128.0 };
    if let Some(ref url) = owner.avatar_url
        && let Some(img) = s.discord_remote_image_sized(url, av_dim, scale)
        && img.is_ready()
        && img.error().is_none()
    {
        inner = inner.pixels_fit(img.pixels(), SurfaceFit::Fill);
    } else {
        let style = if size >= 64.0 {
            type_title()
        } else if size >= 40.0 {
            type_section()
        } else {
            type_control()
        };
        let initial = owner
            .name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "U".into());
        inner = inner.child(text(initial).font(style).color(FG));
    }

    let mut wrap = el().size(size, size).child(inner);
    if let Some(ring_bg) = status_ring_bg {
        let dot_sz = (size * 0.28).clamp(10.0, 18.0);
        let border_w = if size >= 56.0 { 3.0 } else { 2.0 };
        wrap = wrap.child(
            el().pin(None, None, Some(-1.0), Some(-1.0))
                .size(dot_sz, dot_sz)
                .radius(dot_sz * 0.5)
                .fill(shop_status_dot_color(&owner.status))
                .border(border_w, ring_bg),
        );
    }
    wrap
}

fn shop_load_still_chain(
    s: &AppState,
    urls: &[&str],
    dim: f32,
    scale: f32,
) -> (Option<rune::Image>, bool) {
    let Some(cache) = s.image_cache.as_ref() else {
        return (None, false);
    };
    let bucket = crate::image_cache::bucket_dim(dim);
    let max_side = (bucket * scale.clamp(1.0, 2.5)).ceil() as u32;
    for &url in urls {
        if !url.starts_with("https://")
            || url.contains(".exo-launcher.local")
            || exo_rpc::remote_art::parse_allowed_https(url).is_none()
        {
            continue;
        }
        let canonical = exo_rpc::remote_art::canonical_cache_key(url);
        let still_key = format!("shop-still:{canonical}@{bucket:.0}");
        let cached = s
            .discord
            .admin
            .shop_still_images
            .borrow()
            .get(&still_key)
            .cloned();
        match cached {
            Some(ShopStillSlot::Ready(img)) if img.error().is_none() => {
                return (Some(img), false);
            }
            Some(ShopStillSlot::Ready(_)) | Some(ShopStillSlot::Failed) => {
                continue;
            }
            Some(ShopStillSlot::Loading) => {
                return (None, false);
            }
            None => {}
        }

        let rem_key = format!("rem:{canonical}@{bucket:.0}");
        let existing_rem = s.images.borrow_mut().get(&rem_key, Some(cache));
        if let Some(Some(img)) = existing_rem {
            if img.error().is_some() {
                s.discord
                    .admin
                    .shop_still_images
                    .borrow_mut()
                    .insert(still_key, ShopStillSlot::Failed);
                continue;
            }
            if img.is_ready() {
                let still_img = if shop_image_is_multiframe(&img) {
                    shop_flatten_still(cache, &img).unwrap_or(img)
                } else {
                    img
                };
                s.discord
                    .admin
                    .shop_still_images
                    .borrow_mut()
                    .insert(still_key, ShopStillSlot::Ready(still_img.clone()));
                return (Some(still_img), false);
            }
            return (None, false);
        }

        #[cfg(windows)]
        if let (Some(dir), Some(handle)) = (s.remote_cache_dir.clone(), s.handle.clone()) {
            s.discord
                .admin
                .shop_still_images
                .borrow_mut()
                .insert(still_key.clone(), ShopStillSlot::Loading);
            enqueue_shop_still_decode(ShopStillJob {
                cache_key: still_key,
                url: url.to_string(),
                dir,
                max_side,
                handle,
            });
            return (None, false);
        }

        let _ = max_side;
        if let Some(img) = s.remote_image_in_room(url, bucket, scale, CacheRoom::Discord) {
            if img.error().is_some() {
                s.discord
                    .admin
                    .shop_still_images
                    .borrow_mut()
                    .insert(still_key, ShopStillSlot::Failed);
                continue;
            }
            if img.is_ready() {
                let still_img = if shop_image_is_multiframe(&img) {
                    shop_flatten_still(cache, &img).unwrap_or(img)
                } else {
                    img
                };
                s.discord
                    .admin
                    .shop_still_images
                    .borrow_mut()
                    .insert(still_key, ShopStillSlot::Ready(still_img.clone()));
                return (Some(still_img), false);
            }
            return (None, false);
        }
        let status = s.remote_image_status_in_room(url, bucket, scale, CacheRoom::Discord);
        if matches!(status, crate::state::RemoteImageStatus::Failed) {
            s.discord
                .admin
                .shop_still_images
                .borrow_mut()
                .insert(still_key, ShopStillSlot::Failed);
            continue;
        }
        return (None, false);
    }
    (None, true)
}

fn shop_load_anim_chain(
    s: &AppState,
    urls: &[&str],
    max_w: u32,
    max_h: u32,
) -> (Option<ShopAnimClip>, bool) {
    let mw = max_w.clamp(32, 384);
    let mh = max_h.clamp(32, 384);
    for &url in urls {
        if !url.starts_with("https://")
            || url.contains(".exo-launcher.local")
            || exo_rpc::remote_art::parse_allowed_https(url).is_none()
        {
            continue;
        }
        let canonical = exo_rpc::remote_art::canonical_cache_key(url);
        let anim_key = format!("shop-anim:{canonical}@{mw}x{mh}");
        let cached = s
            .discord
            .admin
            .shop_anim_clips
            .borrow()
            .get(&anim_key)
            .cloned();
        match cached {
            Some(ShopAnimSlot::Ready(clip)) => return (Some(clip), false),
            Some(ShopAnimSlot::Failed) => continue,
            Some(ShopAnimSlot::Loading) => return (None, false),
            None => {}
        }

        #[cfg(windows)]
        if let (Some(dir), Some(handle)) = (s.remote_cache_dir.clone(), s.handle.clone()) {
            insert_shop_anim_slot(&s.discord.admin, anim_key.clone(), ShopAnimSlot::Loading);
            enqueue_shop_anim_decode(ShopAnimJob {
                cache_key: anim_key,
                url: url.to_string(),
                dir,
                max_w: mw,
                max_h: mh,
                handle,
            });
            return (None, false);
        }

        if let Some(ref dir) = s.remote_cache_dir {
            let cached_path = exo_rpc::remote_art::cache_path_for(dir, url);
            #[cfg(test)]
            let path = if !cached_path.is_file()
                && let Some(fetcher) = s.test_remote_fetcher.as_ref()
                && let Some(fetched) = fetcher(url, dir)
            {
                fetched
            } else {
                cached_path
            };
            #[cfg(not(test))]
            let path = cached_path;
            if path.is_file()
                && let Ok(bytes) = std::fs::read(&path)
                && let Some(decoded) = decode_shop_anim_frames(&bytes, mw, mh)
            {
                let clip = ShopAnimClip::from_decoded(decoded);
                insert_shop_anim_slot(
                    &s.discord.admin,
                    anim_key,
                    ShopAnimSlot::Ready(clip.clone()),
                );
                return (Some(clip), false);
            }
        }
        insert_shop_anim_slot(&s.discord.admin, anim_key, ShopAnimSlot::Failed);
    }
    (None, true)
}

#[allow(clippy::too_many_arguments)]
fn shop_load_item_pixels(
    s: &AppState,
    item: &DiscordShopItem,
    prod_sku: &str,
    anim_slot_key: &str,
    display_w: f32,
    display_h: f32,
    animate: bool,
    detailed: bool,
    scale: f32,
) -> (Option<rune::Pixels>, bool, bool) {
    let sc = if detailed { scale.clamp(1.0, 2.0) } else { 1.0 };
    let cap_w = if detailed { 320.0 } else { 240.0 };
    let cap_h = if detailed { 320.0 } else { 192.0 };
    let mut anim_failed = false;
    if animate {
        let anim_cands = shop_item_animated_image_candidates(item, prod_sku);
        let anim_refs: Vec<&str> = anim_cands.iter().map(String::as_str).collect();
        let max_w = (display_w * sc).ceil().clamp(32.0, cap_w) as u32;
        let max_h = (display_h * sc).ceil().clamp(32.0, cap_h) as u32;
        let (clip_opt, failed) = shop_load_anim_chain(s, &anim_refs, max_w, max_h);
        anim_failed = failed;
        if let Some(clip) = clip_opt {
            s.discord
                .admin
                .shop_anim_pool
                .borrow_mut()
                .bind_anim(anim_slot_key, &clip);
            return (Some(clip.pixels), false, false);
        }
    }

    let still_dim = display_w.max(display_h).max(32.0);
    let static_cands = shop_item_static_candidates(item, prod_sku);
    let static_refs: Vec<&str> = static_cands.iter().map(String::as_str).collect();
    let (static_img, static_failed) = shop_load_still_chain(s, &static_refs, still_dim, scale);
    (
        static_img.map(|img| img.pixels().clone()),
        anim_failed,
        static_failed,
    )
}

#[allow(clippy::too_many_arguments)]
fn shop_avatar_with_decoration(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    prod_sku: &str,
    dec_item: &DiscordShopItem,
    anim_slot_key: &str,
    av_size: f32,
    status_ring_bg: Option<Color>,
    animate: bool,
    scale: f32,
) -> (El, bool) {
    let mut wrap = shop_owner_avatar_base(s, owner, av_size, status_ring_bg, scale);
    let dec_sz = (av_size * 1.2).round();
    let off = -((dec_sz - av_size) * 0.5);
    let detailed = av_size >= 74.0;
    let (pix, _, failed) = shop_load_item_pixels(
        s,
        dec_item,
        prod_sku,
        anim_slot_key,
        dec_sz,
        dec_sz,
        animate,
        detailed,
        scale,
    );
    if let Some(dec_pix) = pix {
        wrap = wrap.child(
            el().pin(Some(off), Some(off), None, None)
                .size(dec_sz, dec_sz)
                .inert()
                .pixels_fit(&dec_pix, SurfaceFit::Fit),
        );
    } else if failed {
        wrap = wrap.child(
            el().pin(Some(off), Some(off), None, None)
                .size(dec_sz, dec_sz)
                .radius(dec_sz * 0.5)
                .inert(),
        );
    }
    (wrap, failed)
}

#[allow(clippy::too_many_arguments)]
fn shop_decoration_stage(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    prod: &DiscordShopProduct,
    dec_item: &DiscordShopItem,
    slot_prefix: &str,
    stage_h: f32,
    av_size: f32,
    animate: bool,
    scale: f32,
) -> El {
    let mut stage = shop_product_stage_backdrop(
        prod,
        Some(dec_item),
        el().w_full().h(stage_h).fill(placeholder_fill()).center(),
    );
    let dec_slot = format!("{slot_prefix}:dec");
    let (av, failed) = shop_avatar_with_decoration(
        s,
        owner,
        &prod.sku_id,
        dec_item,
        &dec_slot,
        av_size,
        Some(BG),
        animate,
        scale,
    );
    stage = stage.child(av);
    if failed {
        stage = stage.child(
            el().pin(Some(10.0), Some(10.0), None, None)
                .px(8.0)
                .py(3.0)
                .radius(RADIUS_PILL)
                .fill(BG.alpha(0.72))
                .child(
                    text("Preview unavailable")
                        .font(type_label())
                        .color(fg_secondary()),
                ),
        );
    }
    stage
}

#[allow(clippy::too_many_arguments)]
fn shop_nameplate_row(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    prod_sku: &str,
    plate_item: &DiscordShopItem,
    player_slot_key: &str,
    row_h: f32,
    animate: bool,
    scale: f32,
) -> (El, bool) {
    let compact = row_h <= 56.0;
    let av_sz = ((row_h - 14.0).max(26.0) * 0.82).clamp(26.0, 44.0).round();
    let mut card = row()
        .w_full()
        .h(row_h)
        .px(if compact { 10.0 } else { 12.0 })
        .py(4.0)
        .gap(if compact { 8.0 } else { 10.0 })
        .center_y()
        .radius(RADIUS_COVER)
        .continuous_corners()
        .clip_rounded(RADIUS_COVER);

    if let Some(rgb) = plate_item
        .palette
        .as_deref()
        .and_then(shop_nameplate_palette_rgb)
    {
        let base = hex(rgb, 1.0);
        card = card.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .inert()
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [
                        (0.0, TRANSPARENT),
                        (0.22, base.alpha(0.09)),
                        (0.55, base.alpha(0.14)),
                        (1.0, base.alpha(0.28)),
                    ],
                ),
        );
    }

    let detailed = row_h >= 60.0;
    let display_w = if compact { 220.0 } else { 320.0 };
    let (pix, anim_failed, failed) = shop_load_item_pixels(
        s,
        plate_item,
        prod_sku,
        player_slot_key,
        display_w,
        row_h,
        animate,
        detailed,
        scale,
    );
    let mut video_playing = false;
    if animate
        && anim_failed
        && let Some(video_url) = shop_nameplate_video_url(plate_item)
    {
        let acquired = s.discord.admin.shop_anim_pool.borrow_mut().acquire_video(
            player_slot_key,
            &video_url,
            None,
        );
        if let Some(player) = acquired {
            if matches!(player.state(), PlayerState::Ready | PlayerState::Playing) {
                video_playing = true;
                s.discord
                    .admin
                    .shop_anim_pool
                    .borrow_mut()
                    .unbind_anim(player_slot_key);
                card = card.child(
                    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .opacity(0.68)
                        .clip_fade_linear(90.0, 0.0, 0.0, 0.0)
                        .inert()
                        .video(&player, SurfaceFit::Fill),
                );
            } else if !matches!(player.state(), PlayerState::Failed(_)) {
                player.preload();
            }
        }
    }
    if !video_playing && let Some(plate_pix) = pix {
        card = card.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .opacity(0.62)
                .clip_fade_linear(90.0, 0.0, 0.0, 0.0)
                .inert()
                .pixels_fit(&plate_pix, SurfaceFit::Fill),
        );
    }

    card = card.child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .linear_gradient(
                std::f32::consts::FRAC_PI_2,
                [
                    (0.0, BG.alpha(0.76)),
                    (0.55, BG.alpha(0.42)),
                    (1.0, BG.alpha(0.10)),
                ],
            ),
    );

    let sub = if failed {
        "Nameplate preview unavailable".to_string()
    } else {
        owner.status_line.clone()
    };

    card = card
        .child(shop_owner_avatar_base(s, owner, av_sz, Some(BG), scale))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .justify_center()
                .gap(2.0)
                .child(
                    text(owner.name.clone())
                        .font(type_control())
                        .color(FG)
                        .w_full()
                        .truncate(),
                )
                .child(
                    text(sub)
                        .font(type_label())
                        .color(fg_secondary())
                        .w_full()
                        .truncate(),
                ),
        );
    (card, failed)
}

#[allow(clippy::too_many_arguments)]
fn shop_nameplate_stage(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    prod: &DiscordShopProduct,
    plate_item: &DiscordShopItem,
    player_slot_key: &str,
    stage_h: f32,
    detail_context: bool,
    animate: bool,
    scale: f32,
) -> El {
    let (plate_row, _) = shop_nameplate_row(
        s,
        owner,
        &prod.sku_id,
        plate_item,
        player_slot_key,
        if detail_context { 64.0 } else { 58.0 },
        animate,
        scale,
    );
    let stage = shop_product_stage_backdrop(
        prod,
        Some(plate_item),
        col()
            .w_full()
            .h(stage_h)
            .px(14.0)
            .gap(8.0)
            .justify_center()
            .fill(placeholder_fill()),
    );
    if detail_context {
        let peer_row = |initial: &str, label: &str, dot: Color| {
            row()
                .w_full()
                .h(42.0)
                .px(12.0)
                .gap(10.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(BG.alpha(0.45))
                .child(
                    el().size(28.0, 28.0)
                        .radius(14.0)
                        .fill(avatar_fill(label))
                        .center()
                        .child(text(initial).font(type_label()).color(FG))
                        .child(
                            el().pin(None, None, Some(-1.0), Some(-1.0))
                                .size(9.0, 9.0)
                                .radius(4.5)
                                .fill(dot)
                                .border(2.0, BG),
                        ),
                )
                .child(text(label).font(type_detail()).color(fg_secondary()))
        };
        stage
            .child(
                text("Online — 3")
                    .font(type_label())
                    .color(fg_secondary())
                    .px(4.0),
            )
            .child(peer_row("A", "Alex", good()))
            .child(plate_row)
            .child(peer_row("S", "Sam", exo_kit::warn()))
    } else {
        stage.child(plate_row)
    }
}

fn shop_effect_active_layer_urls<'a>(
    layers: &'a [DiscordShopEffectLayer],
    clock_ms: f64,
) -> Vec<&'a DiscordShopEffectLayer> {
    let mut active: Vec<&'a DiscordShopEffectLayer> = layers
        .iter()
        .filter(|layer| {
            if layer.src.trim().is_empty() {
                return false;
            }
            if clock_ms < layer.start {
                return false;
            }
            if !layer.looping {
                return layer.duration <= 0.0 || clock_ms <= layer.start + layer.duration;
            }
            if layer.loop_delay > 0.0 && layer.duration > 0.0 {
                let span = layer.duration + layer.loop_delay;
                let elapsed = clock_ms - layer.start;
                let within = elapsed - (elapsed / span).floor() * span;
                return within <= layer.duration;
            }
            true
        })
        .collect();
    active.sort_by_key(|l| l.z_index);
    active
}

fn shop_effect_next_transition_ms(layers: &[DiscordShopEffectLayer], clock_ms: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    let mut consider = |t: f64| {
        if t.is_finite() && t > clock_ms + 0.5 {
            best = Some(best.map_or(t, |cur| cur.min(t)));
        }
    };
    for layer in layers {
        if layer.src.trim().is_empty() {
            continue;
        }
        if clock_ms < layer.start {
            consider(layer.start);
            continue;
        }
        if !layer.looping {
            if layer.duration > 0.0 && clock_ms <= layer.start + layer.duration {
                consider(layer.start + layer.duration + 1.0);
            }
            continue;
        }
        if layer.loop_delay > 0.0 && layer.duration > 0.0 {
            let span = layer.duration + layer.loop_delay;
            let elapsed = (clock_ms - layer.start).max(0.0);
            let cycle = (elapsed / span).floor();
            let within = elapsed - cycle * span;
            if within <= layer.duration {
                consider(layer.start + cycle * span + layer.duration + 1.0);
            } else {
                consider(layer.start + (cycle + 1.0) * span);
            }
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn shop_effect_profile_card(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    prod: &DiscordShopProduct,
    effect_item: &DiscordShopItem,
    dec_item: Option<&DiscordShopItem>,
    slot_prefix: &str,
    card_h: f32,
    av_sz: f32,
    detailed: bool,
    animate: bool,
    scale: f32,
) -> El {
    let banner_h = (card_h * 0.36).round();
    let accent = owner
        .accent_color
        .map(|rgb| hex(rgb, 0.72))
        .or_else(|| {
            prod.styles
                .as_ref()
                .and_then(|st| st.background_colors.first())
                .map(|&rgb| hex(rgb, 0.62))
        })
        .unwrap_or_else(|| hex(0x3a4270, 0.72));
    let mut banner = el().w_full().h(banner_h).fill(accent);
    if let Some(ref burl) = owner.banner_url
        && let Some(bimg) = s.remote_image_in_room(burl, 384.0, scale, CacheRoom::Discord)
        && bimg.is_ready()
        && bimg.error().is_none()
    {
        banner = banner.pixels_fit(bimg.pixels(), SurfaceFit::Fill);
    }

    let av_top = (banner_h - av_sz * 0.55).max(8.0);
    let av_node = if let Some(dec) = dec_item {
        let dec_slot = format!("{slot_prefix}:effdec");
        shop_avatar_with_decoration(
            s,
            owner,
            &prod.sku_id,
            dec,
            &dec_slot,
            av_sz,
            Some(placeholder_fill()),
            false,
            scale,
        )
        .0
    } else {
        shop_owner_avatar_base(s, owner, av_sz, Some(placeholder_fill()), scale)
    };

    let mut info = col()
        .w_full()
        .grow(1.0)
        .px(14.0)
        .pt((av_sz * 0.55).round() + 6.0)
        .pb(12.0)
        .gap(3.0)
        .child(
            text(owner.name.clone())
                .font(if detailed {
                    type_section()
                } else {
                    type_control()
                })
                .color(FG)
                .truncate(),
        )
        .child(
            text(owner.handle.clone())
                .font(type_label())
                .color(fg_secondary())
                .truncate(),
        );

    if detailed {
        info = info
            .child(el().w_full().h(1.0).my(6.0).fill(hairline()))
            .child(text("About me").font(type_label()).color(fg_secondary()))
            .child(
                text(owner.bio.clone())
                    .font(type_detail())
                    .color(FG)
                    .w_full()
                    .wrap(),
            );
    } else {
        info = info.child(
            text(owner.bio.clone())
                .font(type_label())
                .color(fg_secondary())
                .truncate(),
        );
    }

    let mut card = col()
        .w_full()
        .h(card_h)
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .clip_rounded(RADIUS_SMALL)
        .child(banner)
        .child(info)
        .child(
            el().pin(Some(14.0), Some(av_top), None, None)
                .size(av_sz + 6.0, av_sz + 6.0)
                .radius((av_sz + 6.0) * 0.5)
                .center()
                .child(av_node),
        );

    let layers = shop_resolved_effect_layers(s, prod, effect_item);
    let eff_sc = if detailed { scale.clamp(1.0, 2.0) } else { 1.0 };
    let eff_cap = if detailed { 320.0 } else { 192.0 };
    let eff_w = if detailed { 320.0 } else { 192.0 };
    let eff_max_w = (eff_w * eff_sc).ceil().clamp(64.0, eff_cap) as u32;
    let eff_max_h = (card_h * eff_sc).ceil().clamp(64.0, eff_cap) as u32;
    let mut painted_layer = false;
    if animate && !layers.is_empty() {
        let clock_ms = s.discord.admin.shop_effect_clock_ms;
        for (li, layer) in shop_effect_active_layer_urls(layers, clock_ms)
            .into_iter()
            .enumerate()
        {
            let src = layer.src.trim();
            if let (Some(clip), _) = shop_load_anim_chain(s, &[src], eff_max_w, eff_max_h) {
                let layer_slot = format!("{slot_prefix}:eff:{li}");
                s.discord
                    .admin
                    .shop_anim_pool
                    .borrow_mut()
                    .bind_anim(&layer_slot, &clip);
                painted_layer = true;
                let mut layer_el = el()
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .inert()
                    .pixels_fit(&clip.pixels, SurfaceFit::Fill);
                if let Some(ref pos) = layer.position
                    && (pos.x.abs() > 0.5 || pos.y.abs() > 0.5)
                {
                    let dx = (pos.x / 450.0) * 220.0;
                    let dy = (pos.y / 450.0) * card_h;
                    layer_el = el()
                        .pin(Some(dx), Some(dy), Some(0.0), Some(0.0))
                        .inert()
                        .pixels_fit(&clip.pixels, SurfaceFit::Fit);
                }
                card = card.child(layer_el);
            }
        }
    }

    let (fallback_pix, _, failed) = if painted_layer {
        (None, false, false)
    } else {
        let eff_slot = format!("{slot_prefix}:eff:fb");
        shop_load_item_pixels(
            s,
            effect_item,
            &prod.sku_id,
            &eff_slot,
            eff_w,
            card_h,
            animate,
            detailed,
            scale,
        )
    };
    if let Some(eff_pix) = fallback_pix {
        card = card.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .inert()
                .pixels_fit(&eff_pix, SurfaceFit::Fill),
        );
    } else if failed && !painted_layer {
        card = card.child(
            el().pin(None, None, Some(10.0), Some(10.0))
                .px(8.0)
                .py(3.0)
                .radius(RADIUS_PILL)
                .fill(BG.alpha(0.74))
                .child(
                    text("Effect preview unavailable")
                        .font(type_label())
                        .color(fg_secondary()),
                ),
        );
    }
    card
}

#[allow(clippy::too_many_arguments)]
fn shop_effect_stage(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    prod: &DiscordShopProduct,
    effect_item: &DiscordShopItem,
    slot_prefix: &str,
    stage_h: f32,
    av_sz: f32,
    detailed: bool,
    animate: bool,
    scale: f32,
) -> El {
    let pad = if detailed { 14.0 } else { 10.0 };
    let inner_h = (stage_h - pad * 2.0).max(120.0);
    shop_product_stage_backdrop(
        prod,
        Some(effect_item),
        el().w_full()
            .h(stage_h)
            .padding(pad)
            .fill(placeholder_fill())
            .child(shop_effect_profile_card(
                s,
                owner,
                prod,
                effect_item,
                None,
                slot_prefix,
                inner_h,
                av_sz,
                detailed,
                animate,
                scale,
            )),
    )
}

#[allow(clippy::too_many_arguments)]
fn shop_bundle_stage(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    prod: &DiscordShopProduct,
    player_slot_prefix: &str,
    stage_h: f32,
    detailed: bool,
    animate: bool,
    scale: f32,
) -> El {
    let items = product_all_items(prod);
    let dec = items.iter().copied().find(|i| i.kind == 0);
    let eff = items.iter().copied().find(|i| i.kind == 1);
    let plate = items.iter().copied().find(|i| i.kind == 2);

    let pad = if detailed { 14.0 } else { 12.0 };
    let inner_h = (stage_h - pad * 2.0).max(120.0);
    let mut split = row().w_full().h(inner_h).gap(12.0).center_y();

    if let Some(dec_item) = dec {
        let dec_slot = format!("{player_slot_prefix}:dec");
        let av_sz = if detailed {
            if plate.is_some() && eff.is_some() {
                78.0
            } else {
                86.0
            }
        } else if plate.is_some() && eff.is_some() {
            58.0
        } else {
            68.0
        };
        let (av, _) = shop_avatar_with_decoration(
            s,
            owner,
            &prod.sku_id,
            dec_item,
            &dec_slot,
            av_sz,
            Some(BG),
            animate,
            scale,
        );
        let mut left = col()
            .grow(if plate.is_some() && eff.is_some() {
                1.18
            } else {
                1.0
            })
            .min_w(0.0)
            .h_full()
            .gap(10.0)
            .justify_center()
            .items_center()
            .child(av);
        if let Some(plate_item) = plate
            && eff.is_some()
        {
            let slot_key = format!("{player_slot_prefix}:plate");
            let (plate_row, _) = shop_nameplate_row(
                s,
                owner,
                &prod.sku_id,
                plate_item,
                &slot_key,
                if detailed { 60.0 } else { 54.0 },
                animate,
                scale,
            );
            left = left.child(plate_row);
        }
        split = split.child(left);
    }

    if let Some(eff_item) = eff {
        split = split.child(
            el().grow(if plate.is_some() && dec.is_some() {
                1.22
            } else {
                1.35
            })
            .min_w(0.0)
            .h_full()
            .child(shop_effect_profile_card(
                s,
                owner,
                prod,
                eff_item,
                dec,
                player_slot_prefix,
                inner_h,
                if detailed { 50.0 } else { 40.0 },
                detailed,
                animate,
                scale,
            )),
        );
    } else if let Some(plate_item) = plate {
        let slot_key = format!("{player_slot_prefix}:plate");
        let (plate_row, _) = shop_nameplate_row(
            s,
            owner,
            &prod.sku_id,
            plate_item,
            &slot_key,
            if detailed { 62.0 } else { 56.0 },
            animate,
            scale,
        );
        split = split.child(
            col()
                .grow(1.35)
                .min_w(0.0)
                .h_full()
                .justify_center()
                .child(plate_row),
        );
    }

    shop_product_stage_backdrop(
        prod,
        items.first().copied(),
        el().w_full()
            .h(stage_h)
            .padding(pad)
            .fill(placeholder_fill())
            .child(split),
    )
}

fn shop_product_preview_stage(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    prod: &DiscordShopProduct,
    slot_key: &str,
    detailed: bool,
    animate: bool,
    scale: f32,
) -> El {
    let items = product_all_items(prod);
    if is_bundle_product(prod) {
        let stage_h = if detailed {
            286.0
        } else if items.len() >= 3 {
            212.0
        } else {
            196.0
        };
        return shop_bundle_stage(s, owner, prod, slot_key, stage_h, detailed, animate, scale);
    }
    match items.first().copied() {
        Some(item) if item.kind == 0 => shop_decoration_stage(
            s,
            owner,
            prod,
            item,
            slot_key,
            if detailed { 286.0 } else { 156.0 },
            if detailed { 120.0 } else { 82.0 },
            animate,
            scale,
        ),
        Some(item) if item.kind == 1 => shop_effect_stage(
            s,
            owner,
            prod,
            item,
            slot_key,
            if detailed { 286.0 } else { 196.0 },
            if detailed { 66.0 } else { 48.0 },
            detailed,
            animate,
            scale,
        ),
        Some(item) if item.kind == 2 => shop_nameplate_stage(
            s,
            owner,
            prod,
            item,
            slot_key,
            if detailed { 286.0 } else { 124.0 },
            detailed,
            animate,
            scale,
        ),
        _ => shop_product_stage_backdrop(
            prod,
            None,
            el().w_full()
                .h(if detailed { 286.0 } else { 156.0 })
                .fill(placeholder_fill())
                .center()
                .child(shop_owner_avatar_base(s, owner, 72.0, Some(BG), scale)),
        ),
    }
}

fn shop_grid_cols(s: &AppState) -> usize {
    let win_w = if s.chrome.top_bar_width > 1.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let sc: f32 = match s.settings.text_size.as_deref() {
        Some("small") => 0.9,
        Some("large") => 1.14,
        _ => 1.0,
    };
    let chrome = crate::discord::RAIL_W
        + crate::discord::LIST_W
        + crate::discord::MAIN_GAP
        + 1.0
        + 2.0 * exo_kit::PAGE_X;
    let inbox_w = if s.discord.inbox_open {
        (360.0 * sc).min(win_w * 0.48).max(280.0) + GAP
    } else {
        0.0
    };
    let avail = (win_w - chrome - inbox_w).max(240.0);
    ((avail + 12.0) / 268.0).floor().clamp(1.0, 4.0) as usize
}

fn shop_bundle_cols(single_cols: usize) -> usize {
    if single_cols >= 3 { 2 } else { 1 }
}

fn shop_product_matches_query(p: &DiscordShopProduct, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    if p.name.to_lowercase().contains(q) {
        return true;
    }
    if p.summary
        .as_deref()
        .is_some_and(|s| s.to_lowercase().contains(q))
    {
        return true;
    }
    if shop_product_kind_label(p).to_lowercase().contains(q) {
        return true;
    }
    p.bundled_products
        .iter()
        .any(|b| b.name.to_lowercase().contains(q))
}

enum ShopVirtualRow {
    Heading {
        key: String,
        title: String,
        subtitle: Option<String>,
        top_pad: f32,
    },
    Cards {
        key: String,
        slot_cols: usize,
        items: Vec<(String, DiscordShopProduct)>,
    },
}

impl ShopVirtualRow {
    fn key(&self) -> &str {
        match self {
            Self::Heading { key, .. } | Self::Cards { key, .. } => key,
        }
    }
}

fn build_shop_virtual_rows(
    ad: &DiscordAdminState,
    active_tab: ShopTab,
    q: &str,
    cols: usize,
) -> Vec<ShopVirtualRow> {
    let mut rows = Vec::new();
    let cols = cols.max(1);
    let b_cols = shop_bundle_cols(cols);
    let mut card_keys: HashSet<String> = HashSet::new();
    let mut make_card_key = |sku: &str, scope: &str, idx: usize| -> String {
        let primary = format!("dc-shop-card-{sku}");
        if card_keys.insert(primary.clone()) {
            primary
        } else {
            let scoped = format!("dc-shop-card-{scope}-{sku}-{idx}");
            card_keys.insert(scoped.clone());
            scoped
        }
    };

    if active_tab == ShopTab::Collection {
        let mut first_group = true;
        let owned_bundles: Vec<(String, DiscordShopProduct)> = ad
            .shop_owned
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                is_bundle_product(p)
                    && shop_product_art_url(p).is_some()
                    && shop_product_matches_query(p, q)
            })
            .map(|(i, p)| (make_card_key(&p.sku_id, "colb", i), p.clone()))
            .collect();
        if !owned_bundles.is_empty() {
            rows.push(ShopVirtualRow::Heading {
                key: "dc-shop-col-hdr-bundles".into(),
                title: "Bundles".into(),
                subtitle: None,
                top_pad: 0.0,
            });
            first_group = false;
            for (ri, chunk) in owned_bundles.chunks(b_cols).enumerate() {
                rows.push(ShopVirtualRow::Cards {
                    key: format!("dc-shop-row-col-b-{ri}"),
                    slot_cols: chunk.len().max(1),
                    items: chunk.to_vec(),
                });
            }
        }
        let groups: [(ShopTab, &str); 3] = [
            (ShopTab::Decoration, "Avatar decorations"),
            (ShopTab::Effect, "Profile effects"),
            (ShopTab::Nameplate, "Nameplates"),
        ];
        for (gi, (kind_tab, heading)) in groups.iter().enumerate() {
            let items: Vec<(String, DiscordShopProduct)> = ad
                .shop_owned
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    !is_bundle_product(p)
                        && product_kind(p) == Some(*kind_tab)
                        && shop_product_art_url(p).is_some()
                        && shop_product_matches_query(p, q)
                })
                .map(|(i, p)| (make_card_key(&p.sku_id, &format!("col{gi}"), i), p.clone()))
                .collect();
            if items.is_empty() {
                continue;
            }
            rows.push(ShopVirtualRow::Heading {
                key: format!("dc-shop-col-hdr-{gi}"),
                title: (*heading).to_string(),
                subtitle: None,
                top_pad: if first_group { 0.0 } else { 10.0 },
            });
            first_group = false;
            for (ri, chunk) in items.chunks(cols).enumerate() {
                rows.push(ShopVirtualRow::Cards {
                    key: format!("dc-shop-row-col-{gi}-{ri}"),
                    slot_cols: cols,
                    items: chunk.to_vec(),
                });
            }
        }
        return rows;
    }

    let Some(ref cat) = ad.shop_catalog else {
        return rows;
    };

    if active_tab == ShopTab::Featured {
        let mut first_cat = true;
        for (ci, category) in cat.categories.iter().enumerate() {
            let mut bundles: Vec<(String, DiscordShopProduct)> = Vec::new();
            let mut singles_by_kind: [Vec<(String, DiscordShopProduct)>; 3] =
                [Vec::new(), Vec::new(), Vec::new()];
            for (pi, p) in category.products.iter().enumerate() {
                if product_kind(p).is_none()
                    || shop_product_art_url(p).is_none()
                    || !shop_product_matches_query(p, q)
                {
                    continue;
                }
                let card_key = make_card_key(&p.sku_id, &format!("c{ci}"), pi);
                if is_bundle_product(p) {
                    bundles.push((card_key, p.clone()));
                } else {
                    let bucket = match product_kind(p) {
                        Some(ShopTab::Decoration) => 0,
                        Some(ShopTab::Effect) => 1,
                        _ => 2,
                    };
                    singles_by_kind[bucket].push((card_key, p.clone()));
                }
            }
            if bundles.is_empty() && singles_by_kind.iter().all(Vec::is_empty) {
                continue;
            }
            rows.push(ShopVirtualRow::Heading {
                key: format!("dc-shop-cat-{ci}-{}", category.sku_id),
                title: category.name.clone(),
                subtitle: category
                    .summary
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                top_pad: if first_cat { 0.0 } else { 12.0 },
            });
            first_cat = false;
            for (ri, chunk) in bundles.chunks(b_cols).enumerate() {
                rows.push(ShopVirtualRow::Cards {
                    key: format!("dc-shop-row-c{ci}-b{ri}"),
                    slot_cols: chunk.len().max(1),
                    items: chunk.to_vec(),
                });
            }
            for (ki, group) in singles_by_kind.into_iter().enumerate() {
                for (ri, chunk) in group.chunks(cols).enumerate() {
                    rows.push(ShopVirtualRow::Cards {
                        key: format!("dc-shop-row-c{ci}-k{ki}-{ri}"),
                        slot_cols: cols,
                        items: chunk.to_vec(),
                    });
                }
            }
        }
    } else {
        let mut seen = HashSet::new();
        let mut prods = Vec::new();
        for (ci, category) in cat.categories.iter().enumerate() {
            for (pi, p) in category.products.iter().enumerate() {
                if !is_bundle_product(p)
                    && product_kind(p) == Some(active_tab)
                    && shop_product_art_url(p).is_some()
                    && shop_product_matches_query(p, q)
                    && seen.insert(p.sku_id.as_str())
                {
                    prods.push((make_card_key(&p.sku_id, &format!("t{ci}"), pi), p.clone()));
                }
            }
        }
        for (ri, chunk) in prods.chunks(cols).enumerate() {
            rows.push(ShopVirtualRow::Cards {
                key: format!("dc-shop-row-tab-{ri}"),
                slot_cols: cols,
                items: chunk.to_vec(),
            });
        }
    }

    rows
}

fn shop_grid_nav_rows(s: &AppState) -> Vec<Vec<(String, DiscordShopProduct)>> {
    let ad = &s.discord.admin;
    let visible_tabs = visible_shop_tabs(ad);
    let active_tab = if visible_tabs.contains(&ad.shop_tab) {
        Some(ad.shop_tab)
    } else {
        visible_tabs.first().copied()
    };
    let Some(tab) = active_tab else {
        return Vec::new();
    };
    let q = ad.shop_query.text.trim().to_lowercase();
    let cols = shop_grid_cols(s);
    build_shop_virtual_rows(ad, tab, &q, cols)
        .into_iter()
        .filter_map(|row| match row {
            ShopVirtualRow::Cards { items, .. } if !items.is_empty() => Some(items),
            _ => None,
        })
        .collect()
}

pub(crate) fn visible_shop_tabs(ad: &DiscordAdminState) -> Vec<ShopTab> {
    let mut tabs = Vec::new();
    let has_cat_art = |pred: &dyn Fn(&DiscordShopProduct) -> bool| -> bool {
        ad.shop_catalog.as_ref().is_some_and(|cat| {
            cat.categories.iter().any(|c| {
                c.products
                    .iter()
                    .any(|p| pred(p) && shop_product_art_url(p).is_some())
            })
        })
    };
    if has_cat_art(&|p| product_kind(p).is_some()) {
        tabs.push(ShopTab::Featured);
    }
    if has_cat_art(&|p| !is_bundle_product(p) && product_kind(p) == Some(ShopTab::Decoration)) {
        tabs.push(ShopTab::Decoration);
    }
    if has_cat_art(&|p| !is_bundle_product(p) && product_kind(p) == Some(ShopTab::Effect)) {
        tabs.push(ShopTab::Effect);
    }
    if has_cat_art(&|p| !is_bundle_product(p) && product_kind(p) == Some(ShopTab::Nameplate)) {
        tabs.push(ShopTab::Nameplate);
    }
    if ad
        .shop_owned
        .iter()
        .any(|p| shop_product_art_url(p).is_some())
    {
        tabs.push(ShopTab::Collection);
    }
    tabs
}

pub struct DiscordAdminState {
    pub forum_channel_id: Option<String>,
    pub forum_threads: Vec<DiscordThread>,
    pub forum_first_messages: HashMap<String, DiscordMessage>,
    pub forum_tags: Vec<DiscordForumTag>,
    pub forum_has_more: bool,
    pub forum_archived_offset: usize,
    pub forum_loading: bool,
    pub forum_error: Option<String>,
    pub forum_query: TextEdit,
    pub forum_selected_tag: Option<String>,
    pub forum_new_post_open: bool,
    pub forum_post_title: TextEdit,
    pub forum_post_body: TextEdit,
    pub forum_post_tags: HashSet<String>,
    pub forum_post_busy: bool,
    pub active_server_page: Option<String>,
    pub guide_guild_id: Option<String>,
    pub guide_reply: Option<DiscordServerReply>,
    pub guide_loading: bool,
    pub guide_error: Option<String>,
    pub guide_open_resource: Option<String>,
    pub events_open: bool,
    pub events_guild_id: Option<String>,
    pub events_list: Vec<DiscordEventEntry>,
    pub events_loading: bool,
    pub events_create_open: bool,
    pub event_name: TextEdit,
    pub event_desc: TextEdit,
    pub event_location: TextEdit,
    pub event_start: TextEdit,
    pub event_error: Option<String>,
    pub members_guild_id: Option<String>,
    pub members_reply: Option<DiscordServerReply>,
    pub members_query: TextEdit,
    pub members_loading: bool,
    pub prune_days: i32,
    pub prune_count: Option<i32>,
    pub person_cache: HashMap<(String, String), Value>,
    pub member_dialog: Option<MemberAdminDialog>,
    pub member_input: TextEdit,
    pub member_reason: TextEdit,
    pub member_ban_delete_secs: i32,
    pub member_error: Option<String>,
    pub create_channel: Option<CreateChannelDialog>,
    pub create_channel_name: TextEdit,
    pub server_privacy_guild: Option<String>,
    pub invite_dialog: Option<InviteDialogState>,
    pub voice_status_dialog: Option<VoiceStatusDialog>,
    pub voice_status_input: TextEdit,
    pub channel_settings_id: Option<String>,
    pub channel_settings_tab: ChannelSettingsTab,
    pub channel_settings_data: Option<Value>,
    pub channel_settings_loading: bool,
    pub channel_settings_error: Option<String>,
    pub ch_name: TextEdit,
    pub ch_topic: TextEdit,
    pub ch_slowmode: i32,
    pub ch_nsfw: bool,
    pub ch_bitrate: i32,
    pub ch_user_limit: i32,
    pub ch_dirty: bool,
    pub ch_delete_confirm: bool,
    pub ch_perm_target_id: Option<String>,
    pub ch_perm_edits: HashMap<String, (i32, String, String)>,
    pub server_settings_guild_id: Option<String>,
    pub server_settings_name: String,
    pub server_settings_section: ServerSection,
    pub server_settings_guild: Option<Value>,
    pub server_settings_loading: bool,
    pub server_settings_error: Option<String>,
    pub server_section_data: HashMap<String, Value>,
    pub srv_name: TextEdit,
    pub srv_desc: TextEdit,
    pub srv_verification: i32,
    pub srv_notify: i32,
    pub srv_explicit: i32,
    pub srv_dirty: bool,
    pub srv_new_role_name: TextEdit,
    pub srv_delete_confirm: bool,
    pub srv_delete_name: TextEdit,
    pub shop_catalog: Option<DiscordShopCatalog>,
    pub shop_owned: Vec<DiscordShopProduct>,
    pub shop_loading: bool,
    pub shop_error: Option<String>,
    pub shop_tab: ShopTab,
    pub shop_query: TextEdit,
    pub shop_selected: Option<DiscordShopProduct>,
    pub shop_hovered_card: Option<String>,
    pub shop_hovered_product: Option<DiscordShopProduct>,
    pub shop_focused_card: Option<String>,
    pub shop_focused_product: Option<DiscordShopProduct>,
    pub shop_detail_playing: bool,
    pub shop_buy_confirm: bool,
    pub shop_try_on: Option<ShopTryOn>,
    pub shop_effect_active_sku: Option<String>,
    pub shop_effect_started_at: f64,
    pub shop_effect_clock_ms: f64,
    pub shop_product_details: HashMap<String, DiscordShopProduct>,
    pub shop_product_inflight: HashSet<String>,
    pub shop_anim_pool: RefCell<ShopAnimPool>,
    pub shop_anim_clips: RefCell<HashMap<String, ShopAnimSlot>>,
    pub shop_anim_clip_order: RefCell<VecDeque<String>>,
    pub shop_still_images: RefCell<HashMap<String, ShopStillSlot>>,
    pub shop_worn_decoration: Option<String>,
    pub shop_worn_effect: Option<String>,
    pub shop_worn_nameplate: Option<String>,
    pub shop_payments: Vec<DiscordPaymentChoice>,
    pub shop_selected_payment: Option<String>,
    pub shop_price: Option<DiscordShopPrice>,
    pub shop_buy_busy: bool,
    pub shop_status: Option<String>,
    pub report: Option<ReportModalState>,
    pub report_free_text: TextEdit,
}

impl DiscordAdminState {
    pub fn empty() -> Self {
        Self {
            forum_channel_id: None,
            forum_threads: Vec::new(),
            forum_first_messages: HashMap::new(),
            forum_tags: Vec::new(),
            forum_has_more: false,
            forum_archived_offset: 0,
            forum_loading: false,
            forum_error: None,
            forum_query: TextEdit::default(),
            forum_selected_tag: None,
            forum_new_post_open: false,
            forum_post_title: TextEdit::default(),
            forum_post_body: TextEdit::default(),
            forum_post_tags: HashSet::new(),
            forum_post_busy: false,
            active_server_page: None,
            guide_guild_id: None,
            guide_reply: None,
            guide_loading: false,
            guide_error: None,
            guide_open_resource: None,
            events_open: false,
            events_guild_id: None,
            events_list: Vec::new(),
            events_loading: false,
            events_create_open: false,
            event_name: TextEdit::default(),
            event_desc: TextEdit::default(),
            event_location: TextEdit::default(),
            event_start: TextEdit::default(),
            event_error: None,
            members_guild_id: None,
            members_reply: None,
            members_query: TextEdit::default(),
            members_loading: false,
            prune_days: 7,
            prune_count: None,
            person_cache: HashMap::new(),
            member_dialog: None,
            member_input: TextEdit::default(),
            member_reason: TextEdit::default(),
            member_ban_delete_secs: 0,
            member_error: None,
            create_channel: None,
            create_channel_name: TextEdit::default(),
            server_privacy_guild: None,
            invite_dialog: None,
            voice_status_dialog: None,
            voice_status_input: TextEdit::default(),
            channel_settings_id: None,
            channel_settings_tab: ChannelSettingsTab::Overview,
            channel_settings_data: None,
            channel_settings_loading: false,
            channel_settings_error: None,
            ch_name: TextEdit::default(),
            ch_topic: TextEdit::default(),
            ch_slowmode: 0,
            ch_nsfw: false,
            ch_bitrate: 64_000,
            ch_user_limit: 0,
            ch_dirty: false,
            ch_delete_confirm: false,
            ch_perm_target_id: None,
            ch_perm_edits: HashMap::new(),
            server_settings_guild_id: None,
            server_settings_name: String::new(),
            server_settings_section: ServerSection::Profile,
            server_settings_guild: None,
            server_settings_loading: false,
            server_settings_error: None,
            server_section_data: HashMap::new(),
            srv_name: TextEdit::default(),
            srv_desc: TextEdit::default(),
            srv_verification: 0,
            srv_notify: 0,
            srv_explicit: 0,
            srv_dirty: false,
            srv_new_role_name: TextEdit::default(),
            srv_delete_confirm: false,
            srv_delete_name: TextEdit::default(),
            shop_catalog: None,
            shop_owned: Vec::new(),
            shop_loading: false,
            shop_error: None,
            shop_tab: ShopTab::Featured,
            shop_query: TextEdit::default(),
            shop_selected: None,
            shop_hovered_card: None,
            shop_hovered_product: None,
            shop_focused_card: None,
            shop_focused_product: None,
            shop_detail_playing: false,
            shop_buy_confirm: false,
            shop_try_on: None,
            shop_effect_active_sku: None,
            shop_effect_started_at: 0.0,
            shop_effect_clock_ms: 0.0,
            shop_product_details: HashMap::new(),
            shop_product_inflight: HashSet::new(),
            shop_anim_pool: RefCell::new(ShopAnimPool::default()),
            shop_anim_clips: RefCell::new(HashMap::new()),
            shop_anim_clip_order: RefCell::new(VecDeque::new()),
            shop_still_images: RefCell::new(HashMap::new()),
            shop_worn_decoration: None,
            shop_worn_effect: None,
            shop_worn_nameplate: None,
            shop_payments: Vec::new(),
            shop_selected_payment: None,
            shop_price: None,
            shop_buy_busy: false,
            shop_status: None,
            report: None,
            report_free_text: TextEdit::default(),
        }
    }

    pub fn pause_shop_animations(&mut self) {
        self.shop_hovered_card = None;
        self.shop_hovered_product = None;
        self.shop_focused_card = None;
        self.shop_focused_product = None;
        self.shop_anim_pool.borrow_mut().pause_all();
        self.shop_effect_active_sku = None;
        self.shop_effect_clock_ms = 0.0;
    }

    pub fn has_active_shop_timers(&self) -> bool {
        let pool = self.shop_anim_pool.borrow();
        self.shop_try_on.is_some()
            || pool.active_count() > 0
            || pool.has_active_anims()
            || self.shop_effect_active_sku.is_some()
    }

    pub fn dismiss_top(&mut self) -> bool {
        if self.report.take().is_some() {
            return true;
        }
        if self.shop_selected.take().is_some() {
            self.shop_buy_confirm = false;
            self.shop_detail_playing = false;
            self.pause_shop_animations();
            return true;
        }
        if self.member_dialog.take().is_some() {
            return true;
        }
        if self.voice_status_dialog.take().is_some() {
            return true;
        }
        if self.invite_dialog.take().is_some() {
            return true;
        }
        if self.server_privacy_guild.take().is_some() {
            return true;
        }
        if self.create_channel.take().is_some() {
            return true;
        }
        if self.events_open {
            if self.events_create_open {
                self.events_create_open = false;
            } else {
                self.events_open = false;
            }
            return true;
        }
        if self.forum_new_post_open {
            self.forum_new_post_open = false;
            return true;
        }
        if self.guide_open_resource.take().is_some() {
            return true;
        }
        if self.channel_settings_id.take().is_some() {
            return true;
        }
        if self.server_settings_guild_id.take().is_some() {
            return true;
        }
        false
    }
}

impl AppState {
    pub fn load_discord_forum(&mut self, channel_id: &str, archived: bool) {
        let reset = !archived || self.discord.admin.forum_channel_id.as_deref() != Some(channel_id);
        if reset {
            self.discord.admin.forum_channel_id = Some(channel_id.to_string());
            self.discord.admin.forum_threads.clear();
            self.discord.admin.forum_first_messages.clear();
            self.discord.admin.forum_archived_offset = 0;
            self.discord.admin.forum_has_more = false;
            self.discord.admin.forum_error = None;
            self.discord.admin.forum_selected_tag = None;
            self.discord.admin.forum_new_post_open = false;
        }
        if self.status != HostStatus::Connected {
            return;
        }
        let cid = channel_id.to_string();
        let offset = if archived {
            self.discord.admin.forum_archived_offset
        } else {
            0
        };
        self.discord.admin.forum_loading = true;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_THREADS,
            json!({ "channelId": cid, "archived": archived, "offset": offset }),
            move |s, res: Result<DiscordThreadsReply, String>| {
                s.discord.admin.forum_loading = false;
                if s.discord.admin.forum_channel_id.as_deref() != Some(cid.as_str()) {
                    return;
                }
                match res {
                    Ok(rep) if rep.ok => {
                        if !rep.tags.is_empty() {
                            s.discord.admin.forum_tags = rep.tags;
                        }
                        for msg in rep.first_messages {
                            s.discord
                                .admin
                                .forum_first_messages
                                .insert(msg.channel_id.clone(), msg);
                        }
                        let added_len = rep.threads.len();
                        for th in rep.threads {
                            if !s.discord.admin.forum_threads.iter().any(|x| x.id == th.id) {
                                s.discord.admin.forum_threads.push(th);
                            }
                        }
                        if archived {
                            s.discord.admin.forum_archived_offset += added_len;
                            s.discord.admin.forum_has_more = rep.has_more;
                        } else {
                            if let Some(top) =
                                s.discord.admin.forum_threads.first().map(|t| t.id.clone())
                            {
                                let ack_cid = cid.clone();
                                s.call_host_async(
                                    METHOD_DISCORD_ACK,
                                    json!({ "channelId": ack_cid, "messageId": top }),
                                    |_s, _r: Result<ActionResult, String>| {},
                                );
                            }
                            s.load_discord_forum(&cid, true);
                        }
                    }
                    Ok(rep) => {
                        s.discord.admin.forum_error = rep
                            .message
                            .or_else(|| Some("Couldn’t load posts. Try again.".into()));
                    }
                    Err(_) => {
                        s.discord.admin.forum_error =
                            Some("Couldn’t load posts. Try again.".into());
                    }
                }
            },
        );
    }

    pub fn create_discord_forum_post(&mut self) {
        let Some(cid) = self.discord.admin.forum_channel_id.clone() else {
            return;
        };
        let name = self.discord.admin.forum_post_title.text.trim().to_string();
        let content = self.discord.admin.forum_post_body.text.trim().to_string();
        if name.is_empty() || content.is_empty() || self.discord.admin.forum_post_busy {
            return;
        }
        let tags: Vec<String> = self.discord.admin.forum_post_tags.iter().cloned().collect();
        self.discord.admin.forum_post_busy = true;
        if self.status != HostStatus::Connected {
            self.discord.admin.forum_post_busy = false;
            self.discord.admin.forum_new_post_open = false;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_THREAD,
            json!({ "channelId": cid, "name": name, "content": content, "tags": tags }),
            |s, res: Result<DiscordThreadCreateReply, String>| {
                s.discord.admin.forum_post_busy = false;
                match res {
                    Ok(rep) if rep.ok => {
                        s.discord.admin.forum_new_post_open = false;
                        s.discord.admin.forum_post_title = TextEdit::default();
                        s.discord.admin.forum_post_body = TextEdit::default();
                        s.discord.admin.forum_post_tags.clear();
                        if let Some(th) = rep.thread {
                            s.open_discord_thread(&th.id, &th.name, false);
                        }
                    }
                    Ok(rep) => {
                        s.discord.admin.forum_error = rep
                            .message
                            .or_else(|| Some("Couldn’t create this post. Try again.".into()));
                    }
                    Err(_) => {
                        s.discord.admin.forum_error =
                            Some("Couldn’t create this post. Try again.".into());
                    }
                }
            },
        );
    }

    pub fn open_discord_thread(&mut self, thread_id: &str, name: &str, locked: bool) {
        self.discord.admin.active_server_page = None;
        if let Some(gid) = self.discord.active_guild_id.clone()
            && let Some(chans) = self.discord.channels_by_guild.get_mut(&gid)
            && !chans.channels.iter().any(|c| c.id == thread_id)
        {
            chans.channels.push(DiscordChannel {
                id: thread_id.to_string(),
                name: name.to_string(),
                channel_type: 11,
                kind: "text".into(),
                can_read: Some(true),
                can_send: Some(!locked),
                ..Default::default()
            });
        }
        self.open_discord_channel(thread_id);
    }

    pub fn open_discord_server_page(&mut self, page_id: &str) {
        self.discord.admin.active_server_page = Some(page_id.to_string());
        self.discord.admin.guide_open_resource = None;
        let Some(gid) = self.discord.active_guild_id.clone() else {
            return;
        };
        match page_id {
            PAGE_GUIDE => self.load_discord_server_guide(&gid),
            PAGE_MEMBERS => self.load_discord_server_members(&gid),
            _ => {}
        }
    }

    pub fn load_discord_server_guide(&mut self, guild_id: &str) {
        self.discord.admin.guide_guild_id = Some(guild_id.to_string());
        self.discord.admin.guide_error = None;
        if self.status != HostStatus::Connected {
            return;
        }
        let gid = guild_id.to_string();
        self.discord.admin.guide_loading = true;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({ "action": "guide", "guildId": gid }),
            |s, res: Result<DiscordServerReply, String>| {
                s.discord.admin.guide_loading = false;
                match res {
                    Ok(rep) if rep.ok => s.discord.admin.guide_reply = Some(rep),
                    Ok(rep) => {
                        s.discord.admin.guide_error = rep
                            .message
                            .or_else(|| Some("Couldn’t load Server Guide. Try again.".into()));
                    }
                    Err(_) => {
                        s.discord.admin.guide_error =
                            Some("Couldn’t load Server Guide. Try again.".into());
                    }
                }
            },
        );
    }

    pub fn open_discord_events(&mut self, guild_id: &str, create: bool) {
        self.discord.admin.events_open = true;
        self.discord.admin.events_guild_id = Some(guild_id.to_string());
        self.discord.admin.events_create_open = create;
        self.discord.admin.event_error = None;
        if self.status != HostStatus::Connected {
            return;
        }
        let gid = guild_id.to_string();
        self.discord.admin.events_loading = true;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({ "action": "events", "guildId": gid }),
            |s, res: Result<DiscordServerReply, String>| {
                s.discord.admin.events_loading = false;
                if let Ok(rep) = res
                    && rep.ok
                    && let Some(evs) = rep.events
                {
                    s.discord.admin.events_list = evs;
                }
            },
        );
    }

    pub fn toggle_discord_event_rsvp(&mut self, event_id: &str, interested: bool) {
        let Some(gid) = self.discord.admin.events_guild_id.clone() else {
            return;
        };
        for item in &mut self.discord.admin.events_list {
            if item.event.id == event_id {
                item.interested = interested;
            }
        }
        if self.status != HostStatus::Connected {
            return;
        }
        let eid = event_id.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({ "action": "rsvp", "guildId": gid, "eventId": eid, "interested": interested }),
            |_s, _res: Result<DiscordServerReply, String>| {},
        );
    }

    pub fn set_discord_event_status(&mut self, event_id: &str, status: i32) {
        let Some(gid) = self.discord.admin.events_guild_id.clone() else {
            return;
        };
        if self.status != HostStatus::Connected {
            return;
        }
        let eid = event_id.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({ "action": "eventStatus", "guildId": gid, "eventId": eid, "status": status }),
            move |s, res: Result<DiscordServerReply, String>| {
                if let Ok(rep) = res {
                    if rep.ok {
                        s.open_discord_events(&gid, false);
                    } else {
                        s.discord.admin.event_error = rep.message;
                    }
                }
            },
        );
    }

    pub fn create_discord_event(&mut self) {
        let Some(gid) = self.discord.admin.events_guild_id.clone() else {
            return;
        };
        let name = self.discord.admin.event_name.text.trim().to_string();
        let location = self.discord.admin.event_location.text.trim().to_string();
        let desc = self.discord.admin.event_desc.text.trim().to_string();
        let start = self.discord.admin.event_start.text.trim().to_string();
        if name.is_empty() {
            self.discord.admin.event_error = Some("Enter an event name.".into());
            return;
        }
        if self.status != HostStatus::Connected {
            self.discord.admin.events_create_open = false;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({
                "action": "createEvent",
                "guildId": gid,
                "name": name,
                "description": if desc.is_empty() { Value::Null } else { json!(desc) },
                "location": if location.is_empty() { json!("Discord") } else { json!(location) },
                "start": if start.is_empty() { Value::Null } else { json!(start) },
            }),
            move |s, res: Result<DiscordServerReply, String>| {
                if let Ok(rep) = res {
                    if rep.ok {
                        s.discord.admin.events_create_open = false;
                        s.discord.admin.event_name = TextEdit::default();
                        s.discord.admin.event_desc = TextEdit::default();
                        s.discord.admin.event_location = TextEdit::default();
                        s.open_discord_events(&gid, false);
                    } else {
                        s.discord.admin.event_error = rep.message;
                    }
                }
            },
        );
    }

    pub fn load_discord_server_members(&mut self, guild_id: &str) {
        self.discord.admin.members_guild_id = Some(guild_id.to_string());
        if self.status != HostStatus::Connected {
            return;
        }
        let gid = guild_id.to_string();
        let query = self.discord.admin.members_query.text.trim().to_string();
        self.discord.admin.members_loading = true;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({
                "action": "members",
                "guildId": gid,
                "query": if query.is_empty() { Value::Null } else { json!(query) },
            }),
            |s, res: Result<DiscordServerReply, String>| {
                s.discord.admin.members_loading = false;
                if let Ok(rep) = res
                    && rep.ok
                {
                    s.discord.admin.members_reply = Some(rep);
                }
            },
        );
    }

    pub fn discord_prune_members(&mut self, guild_id: &str, count_only: bool) {
        if self.status != HostStatus::Connected {
            return;
        }
        let gid = guild_id.to_string();
        let days = self.discord.admin.prune_days;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({ "action": "prune", "guildId": gid, "days": days, "countOnly": count_only }),
            move |s, res: Result<DiscordServerReply, String>| {
                if let Ok(rep) = res
                    && rep.ok
                {
                    s.discord.admin.prune_count = rep.pruned;
                    if !count_only {
                        let count = rep.pruned.unwrap_or(0);
                        s.notice = Some(format!(
                            "Pruned {count} inactive {}",
                            if count == 1 { "member" } else { "members" }
                        ));
                        s.load_discord_server_members(&gid);
                    }
                }
            },
        );
    }

    pub fn fetch_discord_person(&mut self, guild_id: &str, user_id: &str) {
        if self.status != HostStatus::Connected {
            return;
        }
        let gid = guild_id.to_string();
        let uid = user_id.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ADMIN,
            json!({ "action": "person", "guildId": gid, "userId": uid }),
            move |s, res: Result<DiscordAdminReply, String>| {
                if let Ok(rep) = res
                    && rep.ok
                    && let Some(data) = rep.data
                {
                    s.discord.admin.person_cache.insert((gid, uid), data);
                }
            },
        );
    }

    pub fn open_member_admin_dialog(
        &mut self,
        kind: MemberDialogKind,
        guild_id: &str,
        user_id: &str,
        name: &str,
    ) {
        let initial_nick = self
            .discord
            .admin
            .person_cache
            .get(&(guild_id.to_string(), user_id.to_string()))
            .and_then(|v| v.get("nick").and_then(|n| n.as_str()))
            .unwrap_or(name)
            .to_string();
        self.discord.admin.member_dialog = Some(MemberAdminDialog {
            kind,
            guild_id: guild_id.to_string(),
            user_id: user_id.to_string(),
            name: name.to_string(),
        });
        self.discord.admin.member_input = TextEdit::new(if kind == MemberDialogKind::Nick {
            &initial_nick
        } else {
            ""
        });
        self.discord.admin.member_reason = TextEdit::default();
        self.discord.admin.member_ban_delete_secs = 0;
        self.discord.admin.member_error = None;
    }

    pub fn submit_member_admin_dialog(&mut self) {
        let Some(dlg) = self.discord.admin.member_dialog.clone() else {
            return;
        };
        let (action, params) = match dlg.kind {
            MemberDialogKind::Nick => {
                let nick = self.discord.admin.member_input.text.trim().to_string();
                (
                    "nick",
                    json!({
                        "guildId": dlg.guild_id,
                        "userId": dlg.user_id,
                        "nick": if nick.is_empty() { Value::Null } else { json!(nick) },
                    }),
                )
            }
            MemberDialogKind::Kick => (
                "kick",
                json!({
                    "guildId": dlg.guild_id,
                    "userId": dlg.user_id,
                    "reason": self.discord.admin.member_reason.text.trim(),
                }),
            ),
            MemberDialogKind::Ban => (
                "ban",
                json!({
                    "guildId": dlg.guild_id,
                    "userId": dlg.user_id,
                    "reason": self.discord.admin.member_reason.text.trim(),
                    "deleteSeconds": self.discord.admin.member_ban_delete_secs,
                }),
            ),
            MemberDialogKind::Transfer => (
                "transfer",
                json!({
                    "guildId": dlg.guild_id,
                    "userId": dlg.user_id,
                }),
            ),
        };
        if self.status != HostStatus::Connected {
            self.discord.admin.member_dialog = None;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ADMIN,
            json!({ "action": action, "params": params, "guildId": dlg.guild_id, "userId": dlg.user_id, "nick": params.get("nick"), "reason": params.get("reason"), "deleteSeconds": params.get("deleteSeconds") }),
            |s, res: Result<DiscordAdminReply, String>| match res {
                Ok(rep) if rep.ok => {
                    s.discord.admin.member_dialog = None;
                    s.notice = Some("Updated member".into());
                }
                Ok(rep) => {
                    s.discord.admin.member_error = rep
                        .message
                        .or_else(|| Some("Couldn’t update this member. Try again.".into()));
                }
                Err(_) => {
                    s.discord.admin.member_error =
                        Some("Couldn’t update this member. Try again.".into());
                }
            },
        );
    }

    pub fn run_discord_member_mod(
        &mut self,
        action: &str,
        guild_id: &str,
        user_id: &str,
        extra: Value,
    ) {
        if self.status != HostStatus::Connected {
            return;
        }
        let mut body = json!({
            "action": action,
            "guildId": guild_id,
            "userId": user_id,
        });
        if let (Some(dst), Some(src)) = (body.as_object_mut(), extra.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        let gid = guild_id.to_string();
        let uid = user_id.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ADMIN,
            body,
            move |s, res: Result<DiscordAdminReply, String>| {
                if let Ok(rep) = res {
                    if rep.ok {
                        s.fetch_discord_person(&gid, &uid);
                    } else if let Some(msg) = rep.message {
                        s.notice = Some(msg);
                    }
                }
            },
        );
    }

    pub fn open_create_channel_dialog(
        &mut self,
        guild_id: &str,
        parent_id: Option<String>,
        as_category: bool,
    ) {
        self.discord.admin.create_channel_name = TextEdit::default();
        self.discord.admin.create_channel = Some(CreateChannelDialog {
            guild_id: guild_id.to_string(),
            parent_id,
            as_category,
            kind: if as_category { "category" } else { "text" }.into(),
            error: None,
        });
    }

    pub fn submit_create_channel(&mut self) {
        let Some(dlg) = self.discord.admin.create_channel.clone() else {
            return;
        };
        let name = self
            .discord
            .admin
            .create_channel_name
            .text
            .trim()
            .to_string();
        if name.is_empty() {
            if let Some(ref mut d) = self.discord.admin.create_channel {
                d.error = Some("Enter a name.".into());
            }
            return;
        }
        if self.status != HostStatus::Connected {
            self.discord.admin.create_channel = None;
            return;
        }
        let gid = dlg.guild_id.clone();
        let as_cat = dlg.as_category;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({
                "action": "createChannel",
                "guildId": dlg.guild_id,
                "parentId": dlg.parent_id,
                "name": name,
                "kind": dlg.kind,
            }),
            move |s, res: Result<DiscordServerReply, String>| match res {
                Ok(rep) if rep.ok => {
                    s.discord.admin.create_channel = None;
                    s.load_discord_guild(&gid, false);
                    if !as_cat && let Some(cid) = rep.channel_id {
                        s.open_discord_channel(&cid);
                    }
                }
                Ok(rep) => {
                    if let Some(ref mut d) = s.discord.admin.create_channel {
                        d.error = rep
                            .message
                            .or_else(|| Some("Couldn’t create this channel. Try again.".into()));
                    }
                }
                Err(_) => {
                    if let Some(ref mut d) = s.discord.admin.create_channel {
                        d.error = Some("Couldn’t create this channel. Try again.".into());
                    }
                }
            },
        );
    }

    pub fn open_discord_invite_dialog(
        &mut self,
        guild_name: &str,
        channel_id: &str,
        channel_name: &str,
    ) {
        self.discord.admin.invite_dialog = Some(InviteDialogState {
            guild_name: guild_name.to_string(),
            channel_id: channel_id.to_string(),
            channel_name: channel_name.to_string(),
            code: None,
            max_age: 604_800,
            max_uses: 0,
            temporary: false,
            loading: true,
            error: None,
        });
        self.generate_discord_invite();
    }

    pub fn generate_discord_invite(&mut self) {
        let Some(dlg) = self.discord.admin.invite_dialog.clone() else {
            return;
        };
        if self.status != HostStatus::Connected {
            if let Some(ref mut d) = self.discord.admin.invite_dialog {
                d.loading = false;
                d.code = Some("https://discord.gg/exo-demo".into());
            }
            return;
        }
        if let Some(ref mut d) = self.discord.admin.invite_dialog {
            d.loading = true;
            d.error = None;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_CHANNEL,
            json!({
                "channelId": dlg.channel_id,
                "action": "invite",
                "maxAge": dlg.max_age,
                "maxUses": dlg.max_uses,
                "temporary": dlg.temporary,
            }),
            |s, res: Result<Value, String>| {
                if let Some(ref mut d) = s.discord.admin.invite_dialog {
                    d.loading = false;
                    match res {
                        Ok(v) if v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) => {
                            let url = v
                                .get("url")
                                .or_else(|| v.get("code"))
                                .and_then(|x| x.as_str())
                                .map(|c| {
                                    if c.starts_with("http") {
                                        c.to_string()
                                    } else {
                                        format!("https://discord.gg/{c}")
                                    }
                                });
                            d.code = url;
                        }
                        Ok(v) => {
                            d.error = v
                                .get("message")
                                .and_then(|x| x.as_str())
                                .map(str::to_string)
                                .or_else(|| Some("Couldn’t create an invite. Try again.".into()));
                        }
                        Err(_) => {
                            d.error = Some("Couldn’t create an invite. Try again.".into());
                        }
                    }
                }
            },
        );
    }

    pub fn open_voice_status_dialog(&mut self, channel_id: &str, current: Option<&str>) {
        self.discord.admin.voice_status_input = TextEdit::new(current.unwrap_or(""));
        self.discord.admin.voice_status_dialog = Some(VoiceStatusDialog {
            channel_id: channel_id.to_string(),
            error: None,
        });
    }

    pub fn save_discord_voice_status(&mut self, channel_id: &str, text: &str) {
        if self.status != HostStatus::Connected {
            self.discord.admin.voice_status_dialog = None;
            return;
        }
        let cid = channel_id.to_string();
        let body = text.trim().to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({ "action": "voiceStatus", "channelId": cid, "text": body }),
            |s, res: Result<DiscordServerReply, String>| {
                if let Ok(rep) = res {
                    if rep.ok {
                        s.discord.admin.voice_status_dialog = None;
                        if let Some(gid) = s.discord.active_guild_id.clone() {
                            s.load_discord_guild(&gid, false);
                        }
                    } else if let Some(ref mut d) = s.discord.admin.voice_status_dialog {
                        d.error = rep.message;
                    }
                }
            },
        );
    }

    pub fn discord_move_server(&mut self, guild_id: &str, mode: &str) {
        if let Some(next) = move_server_in_rail(&self.discord.home.rail, guild_id, mode) {
            self.discord.home.rail = next.clone();
            if self.status == HostStatus::Connected {
                #[cfg(windows)]
                self.call_host_async(
                    METHOD_DISCORD_USER_SETTINGS,
                    discord_guild_folders_payload(&next),
                    |_s, _res: Result<Value, String>| {},
                );
            }
        }
    }

    pub fn discord_show_all_channels(&mut self, guild_id: &str, on: bool) {
        if let Some(chans) = self.discord.channels_by_guild.get_mut(guild_id) {
            chans.opt_in = !on;
        }
        if self.status != HostStatus::Connected {
            return;
        }
        let gid = guild_id.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            json!({ "action": "showAll", "guildId": gid, "on": on }),
            move |s, _res: Result<DiscordServerReply, String>| {
                s.load_discord_guild(&gid, false);
            },
        );
    }

    pub fn discord_channel_optin(&mut self, channel_id: &str, on: bool) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_CHANNEL,
            json!({ "channelId": channel_id, "action": "optin", "value": on }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn open_channel_settings(&mut self, channel_id: &str) {
        self.discord.admin.channel_settings_id = Some(channel_id.to_string());
        self.discord.admin.channel_settings_tab = ChannelSettingsTab::Overview;
        self.discord.admin.channel_settings_data = None;
        self.discord.admin.channel_settings_error = None;
        self.discord.admin.ch_dirty = false;
        self.discord.admin.ch_delete_confirm = false;
        self.discord.admin.ch_perm_edits.clear();
        if self.status != HostStatus::Connected {
            return;
        }
        let cid = channel_id.to_string();
        self.discord.admin.channel_settings_loading = true;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ADMIN,
            json!({ "action": "channelSettings", "channelId": cid }),
            |s, res: Result<DiscordAdminReply, String>| {
                s.discord.admin.channel_settings_loading = false;
                match res {
                    Ok(rep) if rep.ok => {
                        if let Some(data) = rep.data {
                            let name = data.get("name").and_then(|x| x.as_str()).unwrap_or("");
                            let topic = data.get("topic").and_then(|x| x.as_str()).unwrap_or("");
                            s.discord.admin.ch_name = TextEdit::new(name);
                            s.discord.admin.ch_topic = TextEdit::new(topic);
                            s.discord.admin.ch_slowmode =
                                data.get("rateLimit").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                            s.discord.admin.ch_nsfw =
                                data.get("nsfw").and_then(|x| x.as_bool()).unwrap_or(false);
                            s.discord.admin.ch_bitrate =
                                data.get("bitrate")
                                    .and_then(|x| x.as_i64())
                                    .unwrap_or(64_000) as i32;
                            s.discord.admin.ch_user_limit =
                                data.get("userLimit").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                            s.discord.admin.ch_perm_target_id = data
                                .get("guildId")
                                .and_then(|x| x.as_str())
                                .map(str::to_string);
                            if !data
                                .get("canManage")
                                .and_then(|x| x.as_bool())
                                .unwrap_or(true)
                            {
                                s.discord.admin.channel_settings_tab =
                                    ChannelSettingsTab::Permissions;
                            }
                            s.discord.admin.channel_settings_data = Some(data);
                        }
                    }
                    Ok(rep) => {
                        s.discord.admin.channel_settings_error = rep
                            .message
                            .or_else(|| Some("Couldn’t load channel settings. Try again.".into()));
                    }
                    Err(_) => {
                        s.discord.admin.channel_settings_error =
                            Some("Couldn’t load channel settings. Try again.".into());
                    }
                }
            },
        );
    }

    pub fn save_channel_settings_overview(&mut self) {
        let Some(cid) = self.discord.admin.channel_settings_id.clone() else {
            return;
        };
        let changes = json!({
            "name": self.discord.admin.ch_name.text.trim(),
            "topic": self.discord.admin.ch_topic.text.trim(),
            "rate_limit_per_user": self.discord.admin.ch_slowmode,
            "nsfw": self.discord.admin.ch_nsfw,
            "bitrate": self.discord.admin.ch_bitrate,
            "user_limit": self.discord.admin.ch_user_limit,
        });
        if self.status != HostStatus::Connected {
            self.discord.admin.ch_dirty = false;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ADMIN,
            json!({ "action": "channelSave", "channelId": cid, "changes": changes }),
            move |s, res: Result<DiscordAdminReply, String>| match res {
                Ok(rep) if rep.ok => {
                    s.discord.admin.ch_dirty = false;
                    s.open_channel_settings(&cid);
                }
                Ok(rep) => {
                    s.discord.admin.channel_settings_error = rep
                        .message
                        .or_else(|| Some("Couldn’t save channel settings. Try again.".into()));
                }
                Err(_) => {
                    s.discord.admin.channel_settings_error =
                        Some("Couldn’t save channel settings. Try again.".into());
                }
            },
        );
    }

    pub fn save_channel_permission_edits(&mut self) {
        let Some(cid) = self.discord.admin.channel_settings_id.clone() else {
            return;
        };
        let edits: Vec<(String, i32, String, String)> = self
            .discord
            .admin
            .ch_perm_edits
            .drain()
            .map(|(id, (t, a, d))| (id, t, a, d))
            .collect();
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        for (target_id, kind, allow, deny) in edits {
            let cid_c = cid.clone();
            self.call_host_async(
                METHOD_DISCORD_ADMIN,
                json!({
                    "action": "channelOverwrite",
                    "channelId": cid_c,
                    "targetId": target_id,
                    "type": kind,
                    "allow": allow,
                    "deny": deny,
                }),
                |_s, _res: Result<DiscordAdminReply, String>| {},
            );
        }
    }

    pub fn open_server_settings(&mut self, guild_id: &str, name: &str, section: ServerSection) {
        self.discord.admin.server_settings_guild_id = Some(guild_id.to_string());
        self.discord.admin.server_settings_name = name.to_string();
        self.discord.admin.server_settings_section = section;
        self.discord.admin.server_settings_error = None;
        self.discord.admin.srv_dirty = false;
        self.discord.admin.srv_delete_confirm = false;
        self.discord.admin.srv_delete_name = TextEdit::default();
        if self.status != HostStatus::Connected {
            return;
        }
        let gid = guild_id.to_string();
        self.discord.admin.server_settings_loading = true;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ADMIN,
            json!({ "action": "guild", "guildId": gid }),
            move |s, res: Result<DiscordAdminReply, String>| {
                s.discord.admin.server_settings_loading = false;
                match res {
                    Ok(rep) if rep.ok => {
                        if let Some(data) = rep.data {
                            let n = data.get("name").and_then(|x| x.as_str()).unwrap_or("");
                            let desc = data
                                .get("description")
                                .and_then(|x| x.as_str())
                                .unwrap_or("");
                            s.discord.admin.srv_name = TextEdit::new(n);
                            s.discord.admin.srv_desc = TextEdit::new(desc);
                            s.discord.admin.srv_verification =
                                data.get("verification_level")
                                    .and_then(|x| x.as_i64())
                                    .unwrap_or(0) as i32;
                            s.discord.admin.srv_notify =
                                data.get("default_message_notifications")
                                    .and_then(|x| x.as_i64())
                                    .unwrap_or(0) as i32;
                            s.discord.admin.srv_explicit =
                                data.get("explicit_content_filter")
                                    .and_then(|x| x.as_i64())
                                    .unwrap_or(0) as i32;
                            s.discord.admin.server_settings_guild = Some(data);
                        }
                    }
                    Ok(rep) => {
                        s.discord.admin.server_settings_error = rep
                            .message
                            .or_else(|| Some("Couldn’t load server settings. Try again.".into()));
                    }
                    Err(_) => {
                        s.discord.admin.server_settings_error =
                            Some("Couldn’t load server settings. Try again.".into());
                    }
                }
            },
        );
        self.load_server_section_data(guild_id, section);
    }

    pub fn select_server_settings_section(&mut self, section: ServerSection) {
        self.discord.admin.server_settings_section = section;
        self.discord.admin.server_settings_error = None;
        if let Some(gid) = self.discord.admin.server_settings_guild_id.clone() {
            self.load_server_section_data(&gid, section);
        }
    }

    pub fn load_server_section_data(&mut self, guild_id: &str, section: ServerSection) {
        if self.status != HostStatus::Connected {
            return;
        }
        let action = match section {
            ServerSection::Roles => "roles",
            ServerSection::Emoji => "emojis",
            ServerSection::Stickers => "stickers",
            ServerSection::Soundboard => "soundboard",
            ServerSection::Invites => "invites",
            ServerSection::Integrations => "integrations",
            ServerSection::AutoMod => "automod",
            ServerSection::Audit => "auditLog",
            ServerSection::Bans => "bans",
            ServerSection::Onboarding => "onboarding",
            ServerSection::Welcome => "welcomeScreen",
            ServerSection::Template => "template",
            ServerSection::Insights => "insights",
            ServerSection::Access => "access",
            ServerSection::Tag => "tag",
            ServerSection::Members => {
                self.load_discord_server_members(guild_id);
                return;
            }
            _ => return,
        };
        let gid = guild_id.to_string();
        let key = section.id().to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ADMIN,
            json!({ "action": action, "guildId": gid }),
            move |s, res: Result<DiscordAdminReply, String>| {
                if let Ok(rep) = res
                    && rep.ok
                    && let Some(data) = rep.data
                {
                    s.discord.admin.server_section_data.insert(key, data);
                }
            },
        );
    }

    pub fn save_server_overview(&mut self) {
        let Some(gid) = self.discord.admin.server_settings_guild_id.clone() else {
            return;
        };
        let name = self.discord.admin.srv_name.text.trim().to_string();
        if name.len() < 2 || name.len() > 100 {
            self.discord.admin.server_settings_error =
                Some("Use a server name of 2 to 100 characters.".into());
            return;
        }
        let desc = self.discord.admin.srv_desc.text.trim().to_string();
        let changes = json!({
            "name": name,
            "description": if desc.is_empty() { Value::Null } else { json!(desc) },
            "verification_level": self.discord.admin.srv_verification,
            "default_message_notifications": self.discord.admin.srv_notify,
            "explicit_content_filter": self.discord.admin.srv_explicit,
        });
        if self.status != HostStatus::Connected {
            self.discord.admin.srv_dirty = false;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ADMIN,
            json!({ "action": "saveGuild", "guildId": gid, "changes": changes }),
            move |s, res: Result<DiscordAdminReply, String>| match res {
                Ok(rep) if rep.ok => {
                    s.discord.admin.srv_dirty = false;
                    s.notice = Some("Server settings saved".into());
                    let nm = s.discord.admin.server_settings_name.clone();
                    let sec = s.discord.admin.server_settings_section;
                    s.open_server_settings(&gid, &nm, sec);
                }
                Ok(rep) => {
                    s.discord.admin.server_settings_error = rep
                        .message
                        .or_else(|| Some("Couldn’t save server settings. Try again.".into()));
                }
                Err(_) => {
                    s.discord.admin.server_settings_error =
                        Some("Couldn’t save server settings. Try again.".into());
                }
            },
        );
    }

    pub fn run_server_admin_action(&mut self, action: &str, extra: Value) {
        let Some(gid) = self.discord.admin.server_settings_guild_id.clone() else {
            return;
        };
        if self.status != HostStatus::Connected {
            return;
        }
        let mut payload = json!({ "action": action, "guildId": gid });
        if let (Some(dst), Some(src)) = (payload.as_object_mut(), extra.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        let sec = self.discord.admin.server_settings_section;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ADMIN,
            payload,
            move |s, res: Result<DiscordAdminReply, String>| match res {
                Ok(rep) if rep.ok => s.load_server_section_data(&gid, sec),
                Ok(rep) => {
                    s.discord.admin.server_settings_error = rep
                        .message
                        .or_else(|| Some("Couldn’t save server settings. Try again.".into()));
                }
                Err(_) => {
                    s.discord.admin.server_settings_error =
                        Some("Couldn’t save server settings. Try again.".into());
                }
            },
        );
    }

    pub fn load_discord_shop(&mut self, force: bool) {
        if self.status == HostStatus::Connected {
            if !self.discord.settings_ext.user_loaded {
                self.load_discord_user_settings();
            }
            if self.discord.settings_ext.account.is_none()
                && !self.discord.settings_ext.account_loading
            {
                self.load_discord_account();
            }
        }
        if self.discord.admin.shop_catalog.is_some() && !force {
            return;
        }
        if self.status != HostStatus::Connected {
            return;
        }
        self.discord.admin.shop_loading = true;
        self.discord.admin.shop_error = None;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SHOP,
            json!({ "action": "catalog" }),
            |s, res: Result<DiscordShopReply, String>| {
                s.discord.admin.shop_loading = false;
                match res {
                    Ok(rep) if rep.ok => {
                        s.discord.admin.shop_catalog = rep.catalog;
                        s.discord.admin.shop_owned = rep.owned.unwrap_or_default();
                    }
                    Ok(rep) => {
                        s.discord.admin.shop_error = rep
                            .message
                            .or_else(|| Some("Couldn’t load the Shop. Try again.".into()));
                    }
                    Err(_) => {
                        s.discord.admin.shop_error =
                            Some("Couldn’t load the Shop. Try again.".into());
                    }
                }
            },
        );
    }

    pub fn fetch_shop_product_details(&mut self, sku_id: &str) {
        let sku = sku_id.trim();
        if sku.is_empty()
            || self.status != HostStatus::Connected
            || self.discord.admin.shop_product_details.contains_key(sku)
            || !self
                .discord
                .admin
                .shop_product_inflight
                .insert(sku.to_string())
        {
            return;
        }
        let sku_owned = sku.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SHOP,
            json!({ "action": "product", "skuId": sku_owned }),
            move |s, res: Result<DiscordShopReply, String>| {
                s.discord.admin.shop_product_inflight.remove(&sku_owned);
                if let Ok(rep) = res
                    && rep.ok
                    && let Some(prod) = rep.product
                {
                    if s.discord.admin.shop_product_details.len() >= MAX_SHOP_DETAIL_CACHE {
                        s.discord.admin.shop_product_details.clear();
                    }
                    s.discord.admin.shop_product_details.insert(sku_owned, prod);
                }
            },
        );
    }

    pub fn open_shop_product(&mut self, product: DiscordShopProduct) {
        let sku_id = product.sku_id.clone();
        let needs_effect_layers = product_all_items(&product)
            .iter()
            .find(|i| i.kind == 1 && i.effects.is_empty())
            .map(|i| i.sku_id.clone());
        self.discord.admin.shop_selected = Some(product);
        self.discord.admin.shop_price = None;
        self.discord.admin.shop_status = None;
        self.discord.admin.shop_buy_confirm = false;
        self.discord.admin.shop_detail_playing = false;
        self.discord.admin.shop_hovered_card = None;
        self.discord.admin.shop_hovered_product = None;
        self.discord.admin.shop_anim_pool.borrow_mut().pause_all();
        self.discord.admin.shop_effect_active_sku = None;
        self.discord.admin.shop_effect_clock_ms = 0.0;
        if self.status != HostStatus::Connected {
            return;
        }
        if let Some(eff_sku) = needs_effect_layers {
            self.fetch_shop_product_details(&eff_sku);
            if eff_sku != sku_id {
                self.fetch_shop_product_details(&sku_id);
            }
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SHOP,
            json!({ "action": "payment" }),
            move |s, res: Result<DiscordShopReply, String>| {
                if let Ok(rep) = res
                    && rep.ok
                {
                    let def = rep
                        .payment
                        .iter()
                        .find(|p| p.default && p.usable)
                        .or_else(|| rep.payment.iter().find(|p| p.usable))
                        .map(|p| p.id.clone());
                    s.discord.admin.shop_payments = rep.payment;
                    s.discord.admin.shop_selected_payment = def.clone();
                    if let Some(pid) = def {
                        s.preview_shop_price(&sku_id, &pid);
                    }
                }
            },
        );
    }

    pub fn close_shop_product(&mut self) {
        self.discord.admin.shop_selected = None;
        self.discord.admin.shop_buy_confirm = false;
        self.discord.admin.shop_detail_playing = false;
        self.discord.admin.shop_hovered_card = None;
        self.discord.admin.shop_hovered_product = None;
        self.discord.admin.shop_anim_pool.borrow_mut().pause_all();
        self.discord.admin.shop_effect_active_sku = None;
        self.discord.admin.shop_effect_clock_ms = 0.0;
    }

    pub fn try_on_shop_product(&mut self, product: &DiscordShopProduct, tx: &mut Tx) {
        let mut look = self
            .discord
            .home
            .me
            .as_ref()
            .and_then(|m| m.look.clone())
            .unwrap_or_default();
        for item in product_all_items(product) {
            if item.kind == 0 {
                look.decoration = Some(DiscordDecoration {
                    asset: item.asset.clone().unwrap_or_default(),
                    sku_id: (!item.sku_id.is_empty()).then(|| item.sku_id.clone()),
                });
            } else if item.kind == 2 {
                look.nameplate = Some(DiscordNameplate {
                    sku_id: item.sku_id.clone(),
                    asset: item.asset.clone(),
                    palette: item.palette.clone(),
                });
            }
        }
        let expires_at = self.clock_now() + SHOP_TRY_ON_SECS;
        self.discord.admin.shop_try_on = Some(ShopTryOn {
            sku_id: product.sku_id.clone(),
            look,
            expires_at,
        });
        self.discord.admin.shop_detail_playing = true;
        self.discord.admin.shop_status =
            Some("Preview active on your account panel for 8 seconds.".into());
        tx.wake_at(expires_at);
    }

    pub fn stop_shop_try_on(&mut self) {
        self.discord.admin.shop_try_on = None;
        if self
            .discord
            .admin
            .shop_status
            .as_deref()
            .is_some_and(|s| s.starts_with("Local preview"))
        {
            self.discord.admin.shop_status = None;
        }
    }

    pub fn set_shop_hovered_card(
        &mut self,
        card_key: &str,
        hovered: bool,
        prod: &DiscordShopProduct,
    ) {
        if hovered {
            self.discord.admin.shop_hovered_card = Some(card_key.to_string());
            self.discord.admin.shop_hovered_product = Some(prod.clone());
            if let Some(eff) = product_all_items(prod).into_iter().find(|i| i.kind == 1) {
                let eff_sku = eff.sku_id.clone();
                let has_layers = !shop_resolved_effect_layers(self, prod, eff).is_empty();
                let needs_fetch = eff.effects.is_empty();
                if has_layers {
                    if self.discord.admin.shop_effect_active_sku.as_deref()
                        != Some(eff_sku.as_str())
                    {
                        self.discord.admin.shop_effect_active_sku = Some(eff_sku.clone());
                        self.discord.admin.shop_effect_started_at = self.clock_now();
                        self.discord.admin.shop_effect_clock_ms = 0.0;
                    }
                } else {
                    self.discord.admin.shop_effect_active_sku = None;
                    self.discord.admin.shop_effect_clock_ms = 0.0;
                }
                if needs_fetch {
                    self.fetch_shop_product_details(&eff_sku);
                }
            } else {
                self.discord.admin.shop_effect_active_sku = None;
                self.discord.admin.shop_effect_clock_ms = 0.0;
            }
        } else if self.discord.admin.shop_hovered_card.as_deref() == Some(card_key) {
            self.discord.admin.shop_hovered_card = None;
            self.discord.admin.shop_hovered_product = None;
            if self.discord.admin.shop_focused_card.is_none()
                && self.discord.admin.shop_selected.is_none()
            {
                self.discord.admin.shop_anim_pool.borrow_mut().pause_all();
                self.discord.admin.shop_effect_active_sku = None;
                self.discord.admin.shop_effect_clock_ms = 0.0;
            }
        }
    }

    pub fn clear_shop_focused_card(&mut self) -> bool {
        if self.discord.admin.shop_focused_card.take().is_none() {
            return false;
        }
        self.discord.admin.shop_focused_product = None;
        if self.discord.admin.shop_hovered_card.is_none()
            && self.discord.admin.shop_selected.is_none()
        {
            self.discord.admin.shop_anim_pool.borrow_mut().pause_all();
            self.discord.admin.shop_effect_active_sku = None;
            self.discord.admin.shop_effect_clock_ms = 0.0;
        }
        true
    }

    pub fn step_shop_grid_focus(&mut self, dx: i32, dy: i32, tx: &mut Tx) -> bool {
        let nav = shop_grid_nav_rows(self);
        if nav.is_empty() {
            return false;
        }
        let cur_key = self.discord.admin.shop_focused_card.as_deref().or(self
            .discord
            .admin
            .shop_hovered_card
            .as_deref());
        let (mut r, mut c) = cur_key
            .and_then(|k| {
                nav.iter()
                    .enumerate()
                    .find_map(|(ri, row)| row.iter().position(|(ck, _)| ck == k).map(|ci| (ri, ci)))
            })
            .unwrap_or((0, 0));

        if cur_key.is_some() {
            if dy < 0 {
                r = r.saturating_sub(1);
                c = c.min(nav[r].len().saturating_sub(1));
            } else if dy > 0 {
                r = (r + 1).min(nav.len().saturating_sub(1));
                c = c.min(nav[r].len().saturating_sub(1));
            } else if dx < 0 {
                if c > 0 {
                    c -= 1;
                } else if r > 0 {
                    r -= 1;
                    c = nav[r].len().saturating_sub(1);
                }
            } else if dx > 0 {
                if c + 1 < nav[r].len() {
                    c += 1;
                } else if r + 1 < nav.len() {
                    r += 1;
                    c = 0;
                }
            }
        }

        let (next_key, next_prod) = nav[r][c].clone();
        self.discord.admin.shop_focused_card = Some(next_key.clone());
        self.discord.admin.shop_focused_product = Some(next_prod.clone());
        if let Some(eff) = product_all_items(&next_prod)
            .into_iter()
            .find(|i| i.kind == 1)
        {
            let eff_sku = eff.sku_id.clone();
            let has_layers = !shop_resolved_effect_layers(self, &next_prod, eff).is_empty();
            let needs_fetch = eff.effects.is_empty();
            if has_layers {
                if self.discord.admin.shop_effect_active_sku.as_deref() != Some(eff_sku.as_str()) {
                    self.discord.admin.shop_effect_active_sku = Some(eff_sku.clone());
                    self.discord.admin.shop_effect_started_at = self.clock_now();
                    self.discord.admin.shop_effect_clock_ms = 0.0;
                }
            } else {
                self.discord.admin.shop_effect_active_sku = None;
                self.discord.admin.shop_effect_clock_ms = 0.0;
            }
            if needs_fetch {
                self.fetch_shop_product_details(&eff_sku);
            }
        } else {
            self.discord.admin.shop_effect_active_sku = None;
            self.discord.admin.shop_effect_clock_ms = 0.0;
        }
        tx.focus(next_key.clone(), true);
        tx.scroll_into_view(next_key);
        true
    }

    pub fn open_focused_shop_card(&mut self) -> bool {
        let Some(key) = self.discord.admin.shop_focused_card.clone() else {
            return false;
        };
        let nav = shop_grid_nav_rows(self);
        for row in nav {
            for (ck, prod) in row {
                if ck == key {
                    self.open_shop_product(prod);
                    return true;
                }
            }
        }
        false
    }

    pub fn handle_shop_grid_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods.ctrl || ev.mods.alt || ev.mods.cmd {
            return false;
        }
        if self.discord.admin.shop_selected.is_some() {
            if ev.key == Key::Escape {
                self.close_shop_product();
                return true;
            }
            return false;
        }
        match ev.key {
            Key::Left => self.step_shop_grid_focus(-1, 0, tx),
            Key::Right => self.step_shop_grid_focus(1, 0, tx),
            Key::Up => self.step_shop_grid_focus(0, -1, tx),
            Key::Down => self.step_shop_grid_focus(0, 1, tx),
            Key::Enter => self.open_focused_shop_card(),
            Key::Tab => {
                self.clear_shop_focused_card();
                false
            }
            Key::Escape => self.clear_shop_focused_card(),
            _ => false,
        }
    }

    pub fn tick_discord_shop(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;

        if let Some(expires_at) = self
            .discord
            .admin
            .shop_try_on
            .as_ref()
            .map(|t| t.expires_at)
        {
            if now >= expires_at {
                self.stop_shop_try_on();
                changed = true;
            } else {
                tx.wake_at(expires_at);
            }
        }

        let in_shop = self.room == Room::Discord && self.discord.shop_open;
        let focused = self.chrome.window_focused;
        let reduced = self.discord_reduce_motion();

        if !in_shop || !focused {
            if self.discord.admin.shop_hovered_card.take().is_some() {
                self.discord.admin.shop_hovered_product = None;
                changed = true;
            }
            if self.discord.admin.shop_focused_card.take().is_some() {
                self.discord.admin.shop_focused_product = None;
                changed = true;
            }
            if self.discord.admin.shop_anim_pool.borrow_mut().pause_all() {
                changed = true;
            }
            if self.discord.admin.shop_effect_active_sku.take().is_some() {
                self.discord.admin.shop_effect_clock_ms = 0.0;
                changed = true;
            }
            return changed;
        }

        if let Some(ref fk) = self.discord.admin.shop_focused_card
            && tx.focused().is_some_and(|cur| cur != fk.as_str())
        {
            self.clear_shop_focused_card();
            changed = true;
        }

        if self.discord.admin.shop_hovered_card.is_some()
            && self.discord.admin.shop_hovered_product.is_none()
            && let Some(ref hk) = self.discord.admin.shop_hovered_card
        {
            let found = shop_grid_nav_rows(self)
                .into_iter()
                .flatten()
                .find_map(|(ck, p)| (ck == *hk).then_some(p));
            self.discord.admin.shop_hovered_product = found;
        }
        if self.discord.admin.shop_focused_card.is_some()
            && self.discord.admin.shop_focused_product.is_none()
            && let Some(ref fk) = self.discord.admin.shop_focused_card
        {
            let found = shop_grid_nav_rows(self)
                .into_iter()
                .flatten()
                .find_map(|(ck, p)| (ck == *fk).then_some(p));
            self.discord.admin.shop_focused_product = found;
        }

        let active_prefix: Option<String> = if let Some(ref sel) = self.discord.admin.shop_selected
        {
            let play = !reduced || self.discord.admin.shop_detail_playing;
            play.then(|| format!("dlg:{}", sel.sku_id))
        } else if !reduced {
            if let (Some(k), Some(_)) = (
                self.discord.admin.shop_hovered_card.as_deref(),
                self.discord.admin.shop_hovered_product.as_ref(),
            ) {
                Some(k.to_string())
            } else if let (Some(k), Some(_)) = (
                self.discord.admin.shop_focused_card.as_deref(),
                self.discord.admin.shop_focused_product.as_ref(),
            ) {
                Some(k.to_string())
            } else {
                None
            }
        } else {
            None
        };

        {
            let mut pool = self.discord.admin.shop_anim_pool.borrow_mut();
            if let Some(ref prefix) = active_prefix {
                if pool.retain_prefix(prefix) {
                    changed = true;
                }
                if pool.poll_state_changes() {
                    changed = true;
                }
                if let Some(next_anim_at) = pool.step_anims(now) {
                    tx.wake_at(next_anim_at);
                }
                pool.sync_video_wakers(None);
            } else if pool.pause_all() {
                changed = true;
            }
        }

        let prev_clock_ms = self.discord.admin.shop_effect_clock_ms;
        let next_clock_ms = ((now - self.discord.admin.shop_effect_started_at) * 1000.0).max(0.0);
        let effect_timing: Option<(String, bool, Option<f64>)> = {
            let prod_ref = if self.discord.admin.shop_selected.is_some() {
                let play = !reduced || self.discord.admin.shop_detail_playing;
                play.then_some(self.discord.admin.shop_selected.as_ref())
                    .flatten()
            } else if !reduced {
                self.discord.admin.shop_hovered_product.as_ref().or(self
                    .discord
                    .admin
                    .shop_focused_product
                    .as_ref())
            } else {
                None
            };
            prod_ref.and_then(|prod| {
                let eff = product_all_items(prod).into_iter().find(|i| i.kind == 1)?;
                let layers = shop_resolved_effect_layers(self, prod, eff);
                if layers.is_empty() {
                    return None;
                }
                let prev_active = shop_effect_active_layer_urls(layers, prev_clock_ms);
                let next_active = shop_effect_active_layer_urls(layers, next_clock_ms);
                let layers_changed = prev_active.len() != next_active.len()
                    || prev_active
                        .iter()
                        .zip(next_active.iter())
                        .any(|(a, b)| !std::ptr::eq(*a, *b));
                let next_transition = shop_effect_next_transition_ms(layers, next_clock_ms);
                Some((eff.sku_id.clone(), layers_changed, next_transition))
            })
        };

        if let Some((sku, layers_changed, next_transition_ms)) = effect_timing {
            if self.discord.admin.shop_effect_active_sku.as_deref() != Some(sku.as_str()) {
                self.discord.admin.shop_effect_active_sku = Some(sku);
                self.discord.admin.shop_effect_started_at = now;
                self.discord.admin.shop_effect_clock_ms = 0.0;
                changed = true;
                if let Some(next_ms) = next_transition_ms {
                    tx.wake_at(now + (next_ms / 1000.0).max(SHOP_ANIM_FRAME_STEP_SECS));
                }
            } else {
                self.discord.admin.shop_effect_clock_ms = next_clock_ms;
                if layers_changed {
                    changed = true;
                }
                if let Some(next_ms) = next_transition_ms {
                    let wake_at = self.discord.admin.shop_effect_started_at + (next_ms / 1000.0);
                    tx.wake_at(wake_at.max(now + SHOP_ANIM_FRAME_STEP_SECS));
                }
            }
        } else if self.discord.admin.shop_effect_active_sku.take().is_some() {
            self.discord.admin.shop_effect_clock_ms = 0.0;
            changed = true;
        }

        changed
    }

    pub fn preview_shop_price(&mut self, sku_id: &str, payment_id: &str) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SHOP,
            json!({ "action": "preview", "skuId": sku_id, "paymentSourceId": payment_id }),
            |s, res: Result<DiscordShopReply, String>| {
                if let Ok(rep) = res
                    && rep.ok
                {
                    s.discord.admin.shop_price = rep.price;
                }
            },
        );
    }

    pub fn equip_shop_item(&mut self, kind: &str, sku_id: Option<String>) {
        match kind {
            "decoration" => self.discord.admin.shop_worn_decoration = sku_id.clone(),
            "effect" => self.discord.admin.shop_worn_effect = sku_id.clone(),
            "nameplate" => self.discord.admin.shop_worn_nameplate = sku_id.clone(),
            _ => {}
        }
        if self.status != HostStatus::Connected {
            self.discord.admin.shop_status = Some(if sku_id.is_some() {
                "Equipped.".into()
            } else {
                "Removed.".into()
            });
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SHOP,
            json!({ "action": "equip", "kind": kind, "skuId": sku_id }),
            |s, res: Result<DiscordShopReply, String>| match res {
                Ok(rep) if rep.ok => s.discord.admin.shop_status = Some("Saved.".into()),
                Ok(rep) => {
                    s.discord.admin.shop_status = rep
                        .message
                        .or_else(|| Some("Couldn’t update that collectible. Try again.".into()));
                }
                Err(_) => {
                    s.discord.admin.shop_status =
                        Some("Couldn’t update that collectible. Try again.".into());
                }
            },
        );
    }

    pub fn buy_shop_selected(&mut self) {
        if self.discord.admin.shop_buy_busy {
            return;
        }
        let Some(prod) = self.discord.admin.shop_selected.clone() else {
            return;
        };
        let Some(pay_id) = self.discord.admin.shop_selected_payment.clone() else {
            self.discord.admin.shop_status =
                Some("Add a payment method in Discord to buy this.".into());
            return;
        };
        if self.status != HostStatus::Connected {
            return;
        }
        self.discord.admin.shop_buy_busy = true;
        self.discord.admin.shop_buy_confirm = false;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SHOP,
            json!({
                "action": "buy",
                "skuId": prod.sku_id,
                "paymentSourceId": pay_id,
                "amount": self.discord.admin.shop_price.as_ref().and_then(|p| p.amount),
                "currency": self.discord.admin.shop_price.as_ref().and_then(|p| p.currency.clone()),
            }),
            |s, res: Result<DiscordShopReply, String>| {
                s.discord.admin.shop_buy_busy = false;
                match res {
                    Ok(rep) if rep.ok => {
                        s.discord.admin.shop_status = Some("Added to your collection.".into());
                        s.load_discord_shop(true);
                    }
                    Ok(rep) if rep.declined => {}
                    Ok(rep) => {
                        s.discord.admin.shop_status = rep
                            .message
                            .or_else(|| Some("Purchase didn’t complete. Try again.".into()));
                    }
                    Err(_) => {
                        s.discord.admin.shop_status =
                            Some("Purchase didn’t complete. Try again.".into());
                    }
                }
            },
        );
    }

    pub fn open_discord_report(&mut self, target: ReportTarget) {
        let kind = target.kind.clone();
        self.discord.admin.report_free_text = TextEdit::default();
        self.discord.admin.report = Some(ReportModalState {
            target,
            menu: None,
            path: Vec::new(),
            answers: HashMap::new(),
            sending: false,
            result_ok: None,
            error: None,
        });
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_REPORT,
            json!({ "kind": kind, "action": "menu" }),
            |s, res: Result<DiscordReportReply, String>| {
                if let Some(ref mut st) = s.discord.admin.report {
                    match res {
                        Ok(rep) if rep.ok => {
                            if let Some(menu) = rep.menu {
                                let root = menu.root_node_id;
                                st.path = vec![(root, None)];
                                st.menu = Some(menu);
                            } else {
                                st.error = Some("Couldn’t load the report form. Try again.".into());
                            }
                        }
                        Ok(rep) => {
                            st.error = rep.message.or_else(|| {
                                Some("Couldn’t load the report form. Try again.".into())
                            });
                        }
                        Err(_) => {
                            st.error = Some("Couldn’t load the report form. Try again.".into());
                        }
                    }
                }
            },
        );
    }

    pub fn report_advance(&mut self, to_node: i64, picked: Option<String>) {
        let should_auto = {
            let Some(ref mut st) = self.discord.admin.report else {
                return;
            };
            let Some(ref menu) = st.menu else {
                return;
            };
            if !menu.nodes.contains_key(&to_node.to_string()) {
                return;
            }
            if let Some(last) = st.path.last_mut() {
                last.1 = picked;
            }
            st.path.push((to_node, None));
            menu.nodes
                .get(&to_node.to_string())
                .is_some_and(|n| n.is_auto_submit)
                && st.result_ok.is_none()
        };
        if should_auto {
            self.submit_discord_report();
        }
    }

    pub fn report_go_back(&mut self) {
        if let Some(ref mut st) = self.discord.admin.report
            && st.path.len() > 1
            && st.result_ok.is_none()
        {
            st.path.pop();
            if let Some(last) = st.path.last_mut() {
                last.1 = None;
            }
        }
    }

    pub fn submit_discord_report(&mut self) {
        let payload = {
            let free_txt = self.discord.admin.report_free_text.text.trim().to_string();
            let Some(ref mut st) = self.discord.admin.report else {
                return;
            };
            if st.sending || st.result_ok.is_some() {
                return;
            }
            let Some(ref menu) = st.menu else {
                return;
            };
            st.sending = true;
            st.error = None;
            let breadcrumbs: Vec<i64> = st.path.iter().map(|(id, _)| *id).collect();
            let mut elements = serde_json::Map::new();
            for (nid, _) in &st.path {
                if let Some(node) = menu.nodes.get(&nid.to_string()) {
                    for el_item in &node.elements {
                        if el_item.should_submit_data {
                            if el_item.kind == "free_text" {
                                if !free_txt.is_empty() {
                                    elements.insert(el_item.name.clone(), json!([free_txt]));
                                }
                            } else if let Some(vals) = st.answers.get(&el_item.name)
                                && !vals.is_empty()
                            {
                                elements.insert(el_item.name.clone(), json!(vals));
                            }
                        }
                    }
                }
            }
            json!({
                "kind": st.target.kind,
                "action": "send",
                "version": menu.version,
                "variant": menu.variant,
                "language": menu.language.clone().unwrap_or_else(|| "en".into()),
                "breadcrumbs": breadcrumbs,
                "elements": elements,
                "ids": st.target.ids,
            })
        };
        if self.status != HostStatus::Connected {
            if let Some(ref mut st) = self.discord.admin.report {
                st.sending = false;
                st.result_ok = Some(true);
            }
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_REPORT,
            payload,
            |s, res: Result<DiscordReportReply, String>| {
                if let Some(ref mut st) = s.discord.admin.report {
                    st.sending = false;
                    let ok = res.as_ref().is_ok_and(|r| r.ok);
                    if !ok {
                        st.error = res
                            .ok()
                            .and_then(|r| r.message)
                            .or_else(|| Some("Couldn’t send the report. Try again.".into()));
                    }
                    st.result_ok = Some(ok);
                    if let Some(ref menu) = st.menu {
                        let next = if ok {
                            menu.success_node_id
                        } else {
                            menu.fail_node_id
                        };
                        if menu.nodes.contains_key(&next.to_string()) {
                            st.path.push((next, None));
                        }
                    }
                }
            },
        );
    }
}

pub fn forum_view(s: &AppState, ch: &DiscordChannel, scale: f32) -> El {
    let ad = &s.discord.admin;
    let q = ad.forum_query.text.trim().to_lowercase();
    let active_tag = ad.forum_selected_tag.as_deref();
    let shown: Vec<&DiscordThread> = ad
        .forum_threads
        .iter()
        .filter(|t| {
            (q.is_empty() || t.name.to_lowercase().contains(&q))
                && active_tag.is_none_or(|tg| t.applied_tags.iter().any(|x| x == tg))
        })
        .collect();

    let header = row()
        .w_full()
        .h(52.0)
        .px(16.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .clip_rounded(0.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .child(text(ch.name.clone()).font(type_section()).color(FG))
                .children(
                    ch.topic
                        .as_deref()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(|t| {
                            let single_line = t.split_whitespace().collect::<Vec<_>>().join(" ");
                            text(single_line)
                                .font(type_detail())
                                .color(fg_secondary())
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate()
                                .help_when_truncated(t.to_string())
                        }),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .w(200.0)
                        .h(30.0)
                        .px(10.0)
                        .gap(6.0)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(BG)
                        .child(icon_search(16.0, fg_secondary()))
                        .child(
                            text_input(&ad.forum_query, type_body())
                                .key("dc-forum-search")
                                .label("Search posts")
                                .placeholder("Search posts", fg_secondary())
                                .grow(1.0)
                                .color(FG)
                                .single_line()
                                .on_edit(edit_access(|s: &mut AppState| {
                                    &mut s.discord.admin.forum_query
                                })),
                        ),
                )
                .children((ch.can_send != Some(false)).then(|| {
                    Btn::primary("dc-forum-new-btn", "New post")
                        .icon(icon_plus(16.0, PRIMARY_FG))
                        .on_press(|s: &mut AppState| {
                            s.discord.admin.forum_new_post_open =
                                !s.discord.admin.forum_new_post_open;
                        })
                })),
        );

    let mut body = col().w_full().padding(16.0).gap(10.0);

    if !ad.forum_tags.is_empty() {
        let mut tag_row = row().w_full().gap(6.0).flex_wrap();
        for tag in &ad.forum_tags {
            let selected = active_tag == Some(tag.id.as_str());
            let tid = tag.id.clone();
            let label = match &tag.emoji_name {
                Some(em) if !em.is_empty() => format!("{em} {}", tag.name),
                _ => tag.name.clone(),
            };
            tag_row = tag_row.child(
                Chip::new(format!("dc-ftag-{}", tag.id), label, selected)
                    .role("checkbox")
                    .on_press(move |s: &mut AppState| {
                        if s.discord.admin.forum_selected_tag.as_deref() == Some(tid.as_str()) {
                            s.discord.admin.forum_selected_tag = None;
                        } else {
                            s.discord.admin.forum_selected_tag = Some(tid.clone());
                        }
                    }),
            );
        }
        body = body.child(tag_row);
    }

    if let Some(ref err) = ad.forum_error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    if shown.is_empty() && !ad.forum_loading {
        body = body.child(
            text(if !q.is_empty() || active_tag.is_some() {
                "No posts match."
            } else {
                "No posts yet."
            })
            .font(type_body())
            .color(fg_secondary())
            .py(16.0),
        );
    } else {
        for th in shown {
            let first = ad.forum_first_messages.get(&th.id);
            let author = first
                .map(|m| m.display_name().to_string())
                .or_else(|| {
                    th.owner.as_ref().and_then(|o| {
                        o.nick
                            .clone()
                            .or_else(|| o.user.as_ref().and_then(|u| u.global_name.clone()))
                            .or_else(|| o.user.as_ref().map(|u| u.username.clone()))
                    })
                })
                .unwrap_or_default();
            let preview = first.map(|m| m.content.clone()).unwrap_or_default();
            let locked = th.thread_metadata.as_ref().is_some_and(|m| m.locked);
            let tid = th.id.clone();
            let tname = th.name.clone();
            let count = th.message_count.unwrap_or(0);
            let mut card = col()
                .key(format!("dc-fpost-{}", th.id))
                .role("button")
                .label(th.name.clone())
                .focusable(true)
                .dc_focus(RADIUS_COVER)
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .press_scale(ROW_PRESS_SCALE)
                .w_full()
                .padding(14.0)
                .gap(6.0)
                .radius(RADIUS_COVER)
                .fill(BG)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .on_press(move |s: &mut AppState| s.open_discord_thread(&tid, &tname, locked))
                .child(text(th.name.clone()).font(type_section()).color(FG));
            if !author.is_empty() || !preview.is_empty() {
                card = card.child(
                    text(if author.is_empty() {
                        preview
                    } else {
                        format!("{author}: {preview}")
                    })
                    .font(type_detail())
                    .color(fg_secondary())
                    .truncate(),
                );
            }
            card = card.child(
                row()
                    .gap(10.0)
                    .child(
                        text(format!(
                            "{count} {}",
                            if count == 1 { "reply" } else { "replies" }
                        ))
                        .font(type_label())
                        .color(fg_secondary()),
                    )
                    .children(
                        locked.then(|| text("Locked").font(type_label()).color(fg_secondary())),
                    ),
            );
            body = body.child(card);
        }
    }

    if ad.forum_has_more && !ad.forum_loading {
        let cid = ch.id.clone();
        body = body.child(
            Btn::quiet("dc-forum-more", "Load older posts")
                .on_press(move |s: &mut AppState| s.load_discord_forum(&cid, true)),
        );
    }

    let _ = scale;
    col()
        .key(format!("dc-forum-{}", ch.id))
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .radius(RADIUS_RAISED)
        .fill(BG)
        .child(header)
        .child(
            col()
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(body),
        )
}

pub fn server_page_view(
    s: &AppState,
    guild_id: &str,
    chans: Option<&DiscordChannels>,
    page_id: &str,
    scale: f32,
) -> El {
    let title = match page_id {
        PAGE_GUIDE => "Server Guide",
        PAGE_BROWSE => "Browse channels",
        PAGE_MEMBERS => "Members",
        _ => "Server",
    };
    let head = row()
        .w_full()
        .h(52.0)
        .px(16.0)
        .center_y()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
        .child(text(title).font(type_section()).color(FG));

    let content = match page_id {
        PAGE_GUIDE => server_guide_body(s, guild_id, chans, scale),
        PAGE_BROWSE => server_browse_body(guild_id, chans),
        PAGE_MEMBERS => server_members_body(s, guild_id, chans, scale),
        _ => el(),
    };

    col()
        .key(format!("dc-srvpage-{page_id}"))
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .radius(RADIUS_RAISED)
        .fill(BG)
        .child(head)
        .child(content)
}

fn server_guide_body(
    s: &AppState,
    guild_id: &str,
    chans: Option<&DiscordChannels>,
    scale: f32,
) -> El {
    let ad = &s.discord.admin;
    let me_name = s
        .discord
        .home
        .me
        .as_ref()
        .map(|m| m.name.as_str())
        .unwrap_or("you");
    let mut main_col = col().grow(1.0).padding(20.0).gap(12.0);
    if ad.guide_loading && ad.guide_reply.is_none() {
        main_col = main_col.child(
            text("Loading Server Guide…")
                .font(type_body())
                .color(fg_secondary()),
        );
    } else if let Some(ref err) = ad.guide_error {
        main_col = main_col.child(text(err.clone()).font(type_body()).color(bad()));
    } else if let Some(ref rep) = ad.guide_reply {
        main_col = main_col.child(
            text(
                chans
                    .and_then(|c| c.name.clone())
                    .unwrap_or_else(|| "Server".into()),
            )
            .font(type_title())
            .color(FG),
        );
        if let Some(msg) = rep
            .guide
            .as_ref()
            .and_then(|g| g.welcome_message.as_ref())
            .and_then(|w| w.message.as_ref())
            .filter(|m| !m.is_empty())
        {
            let formatted = msg.replace("[@username]", &format!("@{me_name}"));
            main_col = main_col.child(text(formatted).font(type_body()).color(fg_secondary()));
        }
        if let Some(guide) = &rep.guide
            && !guide.new_member_actions.is_empty()
        {
            main_col = main_col.child(text("Get started").font(type_section()).color(FG).pt(6.0));
            for act in &guide.new_member_actions {
                let cid = act.channel_id.clone();
                main_col = main_col.child(
                    col()
                        .key(format!("dc-guide-act-{}", act.channel_id))
                        .role("button")
                        .label(act.title.clone())
                        .focusable(true)
                        .dc_focus(RADIUS_COVER)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .press_scale(ROW_PRESS_SCALE)
                        .w_full()
                        .padding(12.0)
                        .gap(4.0)
                        .radius(RADIUS_COVER)
                        .fill(control_fill())
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .motion(MOTION_OUT)
                        .on_press(move |s: &mut AppState| {
                            s.discord.admin.active_server_page = None;
                            s.open_discord_channel(&cid);
                        })
                        .child(text(act.title.clone()).font(type_control()).color(FG))
                        .children(
                            act.description
                                .as_ref()
                                .filter(|d| !d.is_empty())
                                .map(|d| text(d.clone()).font(type_label()).color(fg_secondary())),
                        ),
                );
            }
        }
        if !rep.resources.is_empty() {
            main_col = main_col.child(text("Resources").font(type_section()).color(FG).pt(6.0));
            for res in &rep.resources {
                let cid = res.channel_id.clone();
                let title = res.title.clone().unwrap_or_else(|| "Resource".into());
                let desc = res
                    .description
                    .clone()
                    .or_else(|| res.preview.as_ref().map(|p| p.content.clone()))
                    .unwrap_or_default();
                main_col = main_col.child(
                    col()
                        .key(format!("dc-guide-res-{}", res.channel_id))
                        .role("button")
                        .label(title.clone())
                        .focusable(true)
                        .dc_focus(RADIUS_COVER)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .press_scale(ROW_PRESS_SCALE)
                        .w_full()
                        .padding(12.0)
                        .gap(4.0)
                        .radius(RADIUS_COVER)
                        .fill(control_fill())
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .motion(MOTION_OUT)
                        .on_press(move |s: &mut AppState| {
                            s.discord.admin.guide_open_resource = Some(cid.clone());
                            s.load_discord_messages(&cid, None);
                        })
                        .child(text(title).font(type_control()).color(FG))
                        .children((!desc.is_empty()).then(|| {
                            text(desc)
                                .font(type_label())
                                .color(fg_secondary())
                                .truncate()
                        })),
                );
            }
        }
        let online = rep.online.unwrap_or(0);
        let total = rep.total.unwrap_or(0);
        main_col = main_col.child(
            row()
                .pt(8.0)
                .gap(16.0)
                .child(
                    text(format!("{online} online"))
                        .font(type_detail())
                        .color(good()),
                )
                .child(
                    text(format!(
                        "{total} {}",
                        if total == 1 { "member" } else { "members" }
                    ))
                    .font(type_detail())
                    .color(fg_secondary()),
                ),
        );
    }

    let _ = (guild_id, scale);
    col()
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade())
        .child(main_col)
}

fn server_browse_body(guild_id: &str, chans: Option<&DiscordChannels>) -> El {
    let mut list = col().w_full().padding(18.0).gap(6.0);
    let Some(chans) = chans else {
        return list.child(
            text("No channels loaded.")
                .font(type_body())
                .color(fg_secondary()),
        );
    };
    for ch in &chans.channels {
        if ch.kind == "category" {
            list = list.child(
                text(ch.name.clone())
                    .font(type_label())
                    .color(fg_secondary())
                    .pt(10.0)
                    .pb(2.0),
            );
            continue;
        }
        let opted = ch.opted_in.unwrap_or(true);
        let cid = ch.id.clone();
        let gid = guild_id.to_string();
        list = list.child(
            row()
                .key(format!("dc-browse-{}", ch.id))
                .w_full()
                .py(8.0)
                .px(12.0)
                .radius(RADIUS_SMALL)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(2.0)
                        .child(text(format!("#{}", ch.name)).font(type_body()).color(FG))
                        .children(ch.topic.as_ref().filter(|t| !t.is_empty()).map(|t| {
                            text(t.clone())
                                .font(type_label())
                                .color(fg_secondary())
                                .truncate()
                        })),
                )
                .child(
                    Chip::new(
                        format!("dc-browse-opt-{}", ch.id),
                        if opted { "Following" } else { "Follow" },
                        opted,
                    )
                    .role("checkbox")
                    .on_press(move |s: &mut AppState| {
                        s.discord_channel_optin(&cid, !opted);
                        s.load_discord_guild(&gid, false);
                    }),
                ),
        );
    }
    col()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade())
        .child(list)
}

fn server_members_body(
    s: &AppState,
    guild_id: &str,
    chans: Option<&DiscordChannels>,
    scale: f32,
) -> El {
    let ad = &s.discord.admin;
    let can_prune = chans
        .and_then(|c| c.moderation.as_ref())
        .is_some_and(|m| m.prune);
    let gid_search = guild_id.to_string();
    let gid_prune = guild_id.to_string();
    let mut wrap = col().w_full().padding(18.0).gap(10.0).child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .justify_between()
            .child(
                row()
                    .w(280.0)
                    .h(32.0)
                    .px(10.0)
                    .gap(6.0)
                    .center_y()
                    .radius(RADIUS_PILL)
                    .fill(BG)
                    .child(icon_search(16.0, fg_secondary()))
                    .child(
                        text_input(&ad.members_query, type_body())
                            .key("dc-srvmem-search")
                            .label("Search members")
                            .placeholder("Search members", fg_secondary())
                            .grow(1.0)
                            .color(FG)
                            .single_line()
                            .on_edit(edit_access(|s: &mut AppState| {
                                &mut s.discord.admin.members_query
                            }))
                            .on_submit(move |s: &mut AppState, _| {
                                s.load_discord_server_members(&gid_search);
                            }),
                    ),
            )
            .children(can_prune.then(|| {
                let g1 = gid_prune.clone();
                let g2 = gid_prune.clone();
                row()
                    .gap(6.0)
                    .center_y()
                    .children(ad.prune_count.map(|n| {
                        text(format!("{n} inactive"))
                            .font(type_label())
                            .color(fg_secondary())
                    }))
                    .child(
                        Btn::quiet("dc-srvmem-prune-chk", "Check prune")
                            .compact()
                            .on_press(move |s: &mut AppState| s.discord_prune_members(&g1, true)),
                    )
                    .child(
                        Btn::destructive("dc-srvmem-prune-go", "Prune")
                            .compact()
                            .on_press(move |s: &mut AppState| s.discord_prune_members(&g2, false)),
                    )
            })),
    );

    if ad.members_loading && ad.members_reply.is_none() {
        wrap = wrap.child(
            text("Loading members…")
                .font(type_body())
                .color(fg_secondary()),
        );
    } else if let Some(ref rep) = ad.members_reply
        && let Some(ref search) = rep.members
    {
        for mrow in &search.members {
            let u = &mrow.member.user;
            let name = mrow
                .member
                .nick
                .clone()
                .or_else(|| u.global_name.clone())
                .unwrap_or_else(|| u.username.clone());
            let av = u.avatar_url();
            let role_names: Vec<&str> = mrow
                .member
                .roles
                .iter()
                .filter_map(|rid| rep.roles.get(rid).map(|r| r.name.as_str()))
                .take(4)
                .collect();
            let ctx = ContextMenuTarget::DiscordMember {
                guild_id: Some(guild_id.to_string()),
                user_id: u.id.clone(),
                name: name.clone(),
                username: Some(u.username.clone()),
                in_voice: false,
            };
            let ctx_press = ctx.clone();
            wrap = wrap.child(
                row()
                    .key(format!("dc-srvmem-{}", u.id))
                    .role("button")
                    .label(name.clone())
                    .focusable(true)
                    .dc_focus(RADIUS_SMALL)
                    .w_full()
                    .py(8.0)
                    .px(12.0)
                    .gap(10.0)
                    .center_y()
                    .justify_between()
                    .radius(RADIUS_SMALL)
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT)
                    .hit()
                    .press_on_down()
                    .press_scale(ROW_PRESS_SCALE)
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut AppState| {
                        s.open_context_menu(ctx_press.clone(), 0.0, 0.0);
                    })
                    .on_secondary_press(move |s: &mut AppState, p, _| {
                        s.open_context_menu(ctx.clone(), p.x, p.y);
                    })
                    .child(
                        row()
                            .gap(10.0)
                            .center_y()
                            .child(avatar_box(
                                s,
                                av.as_deref(),
                                &name,
                                32.0,
                                16.0,
                                None,
                                false,
                                scale,
                            ))
                            .child(
                                col()
                                    .gap(2.0)
                                    .child(text(name).font(type_body()).color(FG))
                                    .child(
                                        text(format!("@{}", u.username))
                                            .font(type_label())
                                            .color(fg_secondary()),
                                    ),
                            ),
                    )
                    .child(
                        text(role_names.join(" · "))
                            .font(type_label())
                            .color(fg_secondary()),
                    ),
            );
        }
    }

    col()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade())
        .child(wrap)
}

fn shop_skeleton_grid(cols: usize) -> El {
    let cols = cols.max(1);
    let mut wrap = col()
        .key("dc-shop-loading")
        .w_full()
        .padding(18.0)
        .gap(14.0);
    wrap = wrap.child(
        el().w(160.0)
            .h(18.0)
            .radius(RADIUS_SMALL)
            .fill(placeholder_fill()),
    );
    for ri in 0..2usize {
        let mut r = row().w_full().gap(12.0);
        for ci in 0..cols {
            let card = col()
                .key(format!("dc-shop-skel-{ri}-{ci}"))
                .grow(1.0)
                .min_w(0.0)
                .radius(RADIUS_COVER)
                .continuous_corners()
                .clip_rounded(RADIUS_COVER)
                .child(el().w_full().h(156.0).fill(placeholder_fill()))
                .child(
                    row()
                        .w_full()
                        .px(12.0)
                        .py(12.0)
                        .gap(10.0)
                        .center_y()
                        .justify_between()
                        .child(
                            el().w(112.0)
                                .h(12.0)
                                .radius(RADIUS_SMALL)
                                .fill(placeholder_fill()),
                        )
                        .child(
                            el().w(44.0)
                                .h(12.0)
                                .radius(RADIUS_SMALL)
                                .fill(placeholder_fill()),
                        ),
                );
            r = r.child(card);
        }
        wrap = wrap.child(r);
    }
    wrap
}

#[allow(clippy::too_many_arguments)]
fn render_shop_product_card(
    s: &AppState,
    owner: &ShopOwnerIdentity,
    card_key: &str,
    prod: &DiscordShopProduct,
    owned_skus: &HashSet<String>,
    nitro: bool,
    in_collection_tab: bool,
    active_anim_key: Option<&str>,
    scale: f32,
) -> El {
    let all_items = product_all_items(prod);
    let is_owned = owned_skus.contains(&prod.sku_id)
        || (!all_items.is_empty() && all_items.iter().all(|i| owned_skus.contains(&i.sku_id)));
    let is_worn = is_owned && shop_product_is_worn(s, prod);
    let pricing = shop_product_pricing(prod, nitro);
    let kind_label = shop_product_kind_label(prod);
    let bundle_summary = shop_bundle_contents_summary(prod);
    let animate = active_anim_key == Some(card_key);
    let is_focused = s.discord.admin.shop_focused_card.as_deref() == Some(card_key);

    let price_for_label = if is_worn {
        "Equipped".to_string()
    } else if is_owned {
        "Owned".to_string()
    } else {
        pricing.display.clone()
    };
    let a11y_label = format!("{}, {}, {}", prod.name, kind_label, price_for_label);

    let mut stage = shop_product_preview_stage(s, owner, prod, card_key, false, animate, scale);

    let badge = if is_worn {
        Some(status_text("Equipped".into(), Tone::Good))
    } else if is_owned {
        Some(status_text("Owned".into(), Tone::Good))
    } else if let Some(pct) = pricing.discount_pct {
        Some(discount_tag(pct))
    } else if is_bundle_product(prod) {
        Some(status_text("Bundle".into(), Tone::Neutral))
    } else {
        None
    };
    if let Some(b) = badge {
        stage = stage.child(
            el().pin(None, Some(10.0), Some(10.0), None)
                .radius(RADIUS_PILL)
                .fill(BG.alpha(0.68))
                .child(b),
        );
    }

    let price_text = if is_owned {
        String::new()
    } else {
        pricing.display.clone()
    };

    let mut title_price_row = row().w_full().gap(8.0).center_y().justify_between().child(
        text(prod.name.clone())
            .font(type_control())
            .color(FG)
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
    );
    if !price_text.is_empty() {
        title_price_row =
            title_price_row.child(text(price_text).font(shop_tnum(type_control())).color(FG));
    }

    let mut footer = col()
        .w_full()
        .px(12.0)
        .py(11.0)
        .gap(4.0)
        .child(title_price_row);

    if let Some(summary) = bundle_summary {
        footer = footer.child(
            text(summary)
                .font(type_label())
                .color(fg_secondary())
                .w_full()
                .truncate(),
        );
    }

    let col_action: Option<El> = if in_collection_tab
        && is_owned
        && !is_bundle_product(prod)
        && let Some(item) = product_all_items(prod).first().copied()
        && let Some(eq_kind) = shop_item_equip_kind(item.kind)
    {
        let sku_eq = item.sku_id.clone();
        let btn = if shop_item_is_worn(s, item) {
            Btn::quiet(format!("dc-shop-col-rm-{}", prod.sku_id), "Remove")
                .compact()
                .on_press(move |st: &mut AppState| st.equip_shop_item(eq_kind, None))
        } else {
            Btn::primary(format!("dc-shop-col-use-{}", prod.sku_id), "Use")
                .compact()
                .on_press(move |st: &mut AppState| {
                    st.equip_shop_item(eq_kind, Some(sku_eq.clone()));
                })
        };
        Some(
            row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], hairline())
                .justify_between()
                .center_y()
                .child(
                    text(if shop_item_is_worn(s, item) {
                        "Shown on your profile"
                    } else {
                        "Ready to use"
                    })
                    .font(type_label())
                    .color(fg_secondary())
                    .truncate(),
                )
                .child(btn),
        )
    } else {
        None
    };

    let p_open = prod.clone();
    let p_hover = prod.clone();
    let key_hover = card_key.to_string();

    if let Some(action_strip) = col_action {
        let trigger = col()
            .key(card_key.to_string())
            .role("button")
            .label(a11y_label)
            .focusable(true)
            .focus_selected(is_focused)
            .dc_focus(RADIUS_COVER)
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .w_full()
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press(move |st: &mut AppState| {
                st.open_shop_product(p_open.clone());
            })
            .child(stage)
            .child(footer);

        return col()
            .grow(1.0)
            .min_w(0.0)
            .radius(RADIUS_COVER)
            .continuous_corners()
            .clip_rounded(RADIUS_COVER)
            .on_hover_change(move |st: &mut AppState, on, _| {
                st.set_shop_hovered_card(&key_hover, on, &p_hover);
            })
            .child(trigger)
            .child(action_strip);
    }

    col()
        .key(card_key.to_string())
        .role("button")
        .label(a11y_label)
        .focusable(true)
        .focus_selected(is_focused)
        .dc_focus(RADIUS_COVER)
        .cursor(Cursor::Pointer)
        .hit()
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .grow(1.0)
        .min_w(0.0)
        .radius(RADIUS_COVER)
        .continuous_corners()
        .clip_rounded(RADIUS_COVER)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .on_hover_change(move |st: &mut AppState, on, tx| {
            st.set_shop_hovered_card(&key_hover, on, &p_hover);
            if on {
                tx.wake_at(st.clock_now() + SHOP_ANIM_FRAME_STEP_SECS);
            }
        })
        .on_press(move |st: &mut AppState| {
            st.open_shop_product(p_open.clone());
        })
        .child(stage)
        .child(footer)
}

pub fn shop_view(s: &AppState, scale: f32) -> El {
    let ad = &s.discord.admin;
    let nitro = s
        .discord
        .settings_ext
        .account
        .as_ref()
        .is_some_and(|a| a.premium);
    let owned_skus: Rc<HashSet<String>> = Rc::new(
        ad.shop_owned
            .iter()
            .flat_map(|p| {
                std::iter::once(p.sku_id.clone())
                    .chain(product_all_items(p).into_iter().map(|i| i.sku_id.clone()))
            })
            .collect(),
    );
    let q = ad.shop_query.text.trim().to_lowercase();
    let owner = Rc::new(ShopOwnerIdentity::from_state(s));

    let visible_tabs = visible_shop_tabs(ad);
    let active_tab = if visible_tabs.contains(&ad.shop_tab) {
        Some(ad.shop_tab)
    } else {
        visible_tabs.first().copied()
    };

    let tabs_el = (!visible_tabs.is_empty()).then(|| {
        chip_row(visible_tabs.iter().map(|&t| {
            Chip::new(
                format!("dc-shop-tab-{}", t.label()),
                t.label(),
                active_tab == Some(t),
            )
            .on_press(move |st: &mut AppState| {
                st.discord.admin.shop_tab = t;
                st.discord.admin.pause_shop_animations();
            })
        }))
    });

    let search = SearchField::new("dc-shop-search", &ad.shop_query, "Search the shop")
        .placeholder("Search the shop")
        .width(240.0)
        .on_edit(|st: &mut AppState| {
            st.discord.admin.pause_shop_animations();
            &mut st.discord.admin.shop_query
        });

    let top_row = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(text("Shop").font(type_section()).color(FG))
        .child(search);

    let mut head = col()
        .w_full()
        .px(18.0)
        .py(12.0)
        .gap(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
        .child(top_row);
    if let Some(tabs) = tabs_el {
        head = head.child(tabs);
    }

    let allow_card_anim = s.room == Room::Discord
        && s.discord.shop_open
        && s.chrome.window_focused
        && !s.discord_reduce_motion()
        && ad.shop_selected.is_none();
    let active_anim_key: Option<String> = if allow_card_anim {
        ad.shop_hovered_card
            .clone()
            .or_else(|| ad.shop_focused_card.clone())
    } else {
        None
    };

    let cols = shop_grid_cols(s);
    let content = if let Some(ref err) = ad.shop_error {
        col().w_full().padding(18.0).child(
            row()
                .gap(10.0)
                .center_y()
                .child(text(err.clone()).font(type_body()).color(bad()))
                .child(
                    Btn::quiet("dc-shop-retry", "Try again")
                        .on_press(|st: &mut AppState| st.load_discord_shop(true)),
                ),
        )
    } else if ad.shop_loading && ad.shop_catalog.is_none() {
        shop_skeleton_grid(cols)
    } else if let Some(tab) = active_tab {
        let rows = Rc::new(build_shop_virtual_rows(ad, tab, &q, cols));
        if rows.is_empty() {
            if !q.is_empty() {
                col()
                    .key("dc-shop-empty-search")
                    .w_full()
                    .py(48.0)
                    .px(18.0)
                    .gap(10.0)
                    .items_center()
                    .child(
                        text(format!(
                            "No collectibles match “{}”.",
                            ad.shop_query.text.trim()
                        ))
                        .font(type_body())
                        .color(fg_secondary()),
                    )
                    .child(Btn::quiet("dc-shop-clear-search", "Clear search").on_press(
                        |st: &mut AppState| {
                            st.discord.admin.shop_query.text.clear();
                            st.discord.admin.shop_query.sync_invariants();
                        },
                    ))
            } else {
                let empty_msg = if tab == ShopTab::Collection {
                    "Owned collectibles show here."
                } else {
                    "Nothing in this section right now."
                };
                col()
                    .w_full()
                    .padding(18.0)
                    .child(text(empty_msg).font(type_body()).color(fg_secondary()))
            }
        } else {
            let count = rows.len();
            let rows_for_keys = Rc::clone(&rows);
            let rows_for_build = Rc::clone(&rows);
            let owned_for_build = Rc::clone(&owned_skus);
            let owner_for_build = Rc::clone(&owner);
            let active_anim_rc = Rc::new(active_anim_key);
            let in_collection = tab == ShopTab::Collection;
            let est_row_h = match tab {
                ShopTab::Effect => 264.0,
                ShopTab::Nameplate => 188.0,
                _ => 228.0,
            };
            col()
                .key("dc-shop-vrows")
                .role("grid")
                .w_full()
                .px(18.0)
                .py(18.0)
                .gap(14.0)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    est_row_h,
                    move |_: &AppState, i| Cow::Owned(rows_for_keys[i].key().to_string()),
                    move |st: &AppState, i| match &rows_for_build[i] {
                        ShopVirtualRow::Heading {
                            title,
                            subtitle,
                            top_pad,
                            ..
                        } => {
                            let mut hdr = col()
                                .w_full()
                                .pt(*top_pad)
                                .pb(2.0)
                                .gap(2.0)
                                .child(text(title.clone()).font(type_section()).color(FG));
                            if let Some(sub) = subtitle {
                                hdr = hdr.child(
                                    text(sub.clone())
                                        .font(type_detail())
                                        .color(fg_secondary())
                                        .truncate(),
                                );
                            }
                            hdr
                        }
                        ShopVirtualRow::Cards {
                            slot_cols, items, ..
                        } => {
                            let mut r = row().w_full().gap(12.0);
                            for (card_key, prod) in items {
                                r = r.child(render_shop_product_card(
                                    st,
                                    &owner_for_build,
                                    card_key,
                                    prod,
                                    &owned_for_build,
                                    nitro,
                                    in_collection,
                                    active_anim_rc.as_deref(),
                                    scale,
                                ));
                            }
                            for _ in items.len()..*slot_cols {
                                r = r.child(el().grow(1.0).min_w(0.0));
                            }
                            r
                        }
                    },
                )
        }
    } else {
        col().w_full().padding(18.0).child(
            text("Shop previews aren’t available yet.")
                .font(type_body())
                .color(fg_secondary()),
        )
    };

    col()
        .key("dc-shop-view")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .radius(RADIUS_RAISED)
        .fill(BG)
        .on_visible(|st: &mut AppState, visible, _| {
            if !visible {
                st.discord.admin.pause_shop_animations();
            }
        })
        .on_window_focus(|st: &mut AppState, focused, _| {
            if !focused {
                st.discord.admin.pause_shop_animations();
            }
        })
        .on_hover_change(|st: &mut AppState, inside, _| {
            if !inside && st.discord.admin.shop_hovered_card.is_some() {
                st.discord.admin.shop_hovered_card = None;
                st.discord.admin.shop_hovered_product = None;
                if st.discord.admin.shop_focused_card.is_none()
                    && st.discord.admin.shop_selected.is_none()
                {
                    st.discord.admin.shop_anim_pool.borrow_mut().pause_all();
                    st.discord.admin.shop_effect_active_sku = None;
                    st.discord.admin.shop_effect_clock_ms = 0.0;
                }
            }
        })
        .on_key(|st: &mut AppState, ev, tx| st.handle_shop_grid_key(ev, tx))
        .child(head)
        .child(
            col()
                .key("dc-shop-scroll")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(content),
        )
}

pub fn overlay_layers(s: &AppState) -> Vec<El> {
    let ad = &s.discord.admin;
    let mut out = Vec::new();
    if ad.guide_open_resource.is_some()
        && let Some(modal) = guide_resource_modal(s)
    {
        out.push(modal);
    }
    if ad.forum_new_post_open {
        out.push(forum_new_post_modal(s));
    }
    if ad.events_open {
        out.push(events_modal(s));
    }
    if ad.create_channel.is_some() {
        out.push(create_channel_modal(s));
    }
    if ad.invite_dialog.is_some() {
        out.push(invite_modal(s));
    }
    if ad.server_privacy_guild.is_some() {
        out.push(server_privacy_modal(s));
    }
    if ad.voice_status_dialog.is_some() {
        out.push(voice_status_modal(s));
    }
    if ad.member_dialog.is_some() {
        out.push(member_dialog_modal(s));
    }
    if ad.channel_settings_id.is_some() {
        out.push(channel_settings_modal(s));
    }
    if ad.server_settings_guild_id.is_some() {
        out.push(server_settings_modal(s));
    }
    if ad.shop_selected.is_some() {
        out.push(shop_product_modal(s));
    }
    if ad.report.is_some() {
        out.push(report_modal(s));
    }
    out.into_iter().map(dc_finish_modal).collect()
}

fn forum_new_post_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let ad = &s.discord.admin;
    let mut body = col()
        .w_full()
        .gap(10.0)
        .child(
            text_input(&ad.forum_post_title, type_body())
                .key("dc-fnew-title")
                .label("Post title")
                .autofocus()
                .placeholder("Post title", fg_secondary())
                .w_full()
                .h(36.0)
                .px(12.0)
                .radius(RADIUS_SMALL)
                .fill(BG)
                .color(FG)
                .single_line()
                .on_edit(edit_access(|s: &mut AppState| {
                    &mut s.discord.admin.forum_post_title
                })),
        )
        .child(
            text_input(&ad.forum_post_body, type_body())
                .key("dc-fnew-body")
                .label("First message")
                .placeholder("Write the first message", fg_secondary())
                .w_full()
                .min_h(88.0)
                .px(12.0)
                .py(8.0)
                .radius(RADIUS_SMALL)
                .fill(BG)
                .color(FG)
                .on_edit(edit_access(|s: &mut AppState| {
                    &mut s.discord.admin.forum_post_body
                })),
        );

    if !ad.forum_tags.is_empty() {
        let mut post_tags = row().w_full().gap(6.0).flex_wrap();
        for tag in &ad.forum_tags {
            let picked = ad.forum_post_tags.contains(&tag.id);
            let tid = tag.id.clone();
            post_tags = post_tags.child(
                Chip::new(format!("dc-fnew-tag-{}", tag.id), tag.name.clone(), picked)
                    .role("checkbox")
                    .on_press(move |s: &mut AppState| {
                        if !s.discord.admin.forum_post_tags.remove(&tid) {
                            s.discord.admin.forum_post_tags.insert(tid.clone());
                        }
                    }),
            );
        }
        body = body.child(
            col()
                .w_full()
                .gap(6.0)
                .child(text("Tags").font(type_label()).color(fg_secondary()))
                .child(post_tags),
        );
    }

    if let Some(ref err) = ad.forum_error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let can_post =
        !ad.forum_post_title.text.trim().is_empty() && !ad.forum_post_body.text.trim().is_empty();
    let footer = dc_modal_footer([
        Btn::quiet("dc-fnew-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.admin.forum_new_post_open = false),
        Btn::primary(
            "dc-fnew-submit",
            if ad.forum_post_busy {
                "Posting…"
            } else {
                "Post"
            },
        )
        .busy(ad.forum_post_busy)
        .disabled(!can_post)
        .on_press(|s: &mut AppState| s.create_discord_forum_post()),
    ]);

    let (w, max_h) = dc_modal_size(s, 520.0, 480.0);
    modal_host("dc-forum-new-box", |s: &mut AppState| {
        s.discord.admin.forum_new_post_open = false;
    })
    .label("New forum post")
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(dc_modal_header_bar("New post", "dc-fnew-close", |s| {
        s.discord.admin.forum_new_post_open = false;
    }))
    .child(body)
    .footer(footer)
    .build()
}

fn guide_resource_modal(s: &AppState) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let ad = &s.discord.admin;
    let res_cid = ad.guide_open_resource.as_deref()?;
    let gid = ad
        .guide_guild_id
        .as_deref()
        .or(s.discord.active_guild_id.as_deref())?;
    let ch = s
        .discord
        .channels_by_guild
        .get(gid)?
        .channels
        .iter()
        .find(|x| x.id == res_cid)?;

    let (w, max_h) = dc_modal_size(s, 620.0, 620.0);
    let body_h = (max_h - 68.0).max(260.0);
    let header = col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(20.0)
                .py(14.0)
                .justify_between()
                .center_y()
                .child(
                    text(format!("#{}", ch.name))
                        .font(type_title())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    IconBtn::plain(
                        "dc-guide-res-close",
                        "Close resource",
                        icon_close(16.0, fg_secondary()),
                    )
                    .compact()
                    .on_press(|s: &mut AppState| s.discord.admin.guide_open_resource = None)
                    .autofocus(),
                ),
        )
        .child(el().w_full().h(1.0).fill(hairline()));

    Some(
        modal_host("dc-guide-res-modal", |s: &mut AppState| {
            s.discord.admin.guide_open_resource = None;
        })
        .label(format!("Resource: {}", ch.name))
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(header)
        .body_padding(0.0, 0.0)
        .body_gap(0.0)
        .child(
            col()
                .w_full()
                .h(body_h)
                .min_h(0.0)
                .child(discord_chat::timeline_and_composer(
                    s,
                    &ch.id,
                    format!("Message #{}", ch.name),
                    format!("#{}", ch.name),
                    ch.topic.clone().unwrap_or_default(),
                    ch.can_send != Some(false),
                    1.0,
                )),
        )
        .build(),
    )
}

fn close_events_modal(s: &mut AppState) {
    if s.discord.admin.events_create_open {
        s.discord.admin.events_create_open = false;
    } else {
        s.discord.admin.events_open = false;
    }
}

fn events_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let ad = &s.discord.admin;
    let gid = ad.events_guild_id.clone().unwrap_or_default();
    let can_manage = s
        .discord
        .channels_by_guild
        .get(&gid)
        .is_some_and(|c| c.can_manage_events);

    let (w, max_h) = dc_modal_size(s, 560.0, 560.0);
    let mut body = col().w_full().gap(10.0);

    if let Some(ref err) = ad.event_error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    if ad.events_create_open {
        body = body
            .child(
                text_input(&ad.event_name, type_body())
                    .key("dc-ev-name")
                    .label("Event topic")
                    .autofocus()
                    .placeholder("Event topic", fg_secondary())
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .radius(RADIUS_SMALL)
                    .fill(BG)
                    .color(FG)
                    .single_line()
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.discord.admin.event_name
                    })),
            )
            .child(
                text_input(&ad.event_location, type_body())
                    .key("dc-ev-loc")
                    .label("Location")
                    .placeholder("Location", fg_secondary())
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .radius(RADIUS_SMALL)
                    .fill(exo_kit::control_fill_raised())
                    .color(FG)
                    .single_line()
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.discord.admin.event_location
                    })),
            )
            .child(
                text_input(&ad.event_desc, type_body())
                    .key("dc-ev-desc")
                    .label("Description")
                    .placeholder("Description (optional)", fg_secondary())
                    .w_full()
                    .min_h(64.0)
                    .px(12.0)
                    .py(8.0)
                    .radius(RADIUS_SMALL)
                    .fill(BG)
                    .color(FG)
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.discord.admin.event_desc
                    })),
            );
        let footer = dc_modal_footer([
            Btn::quiet("dc-ev-cancel", "Back").on_press(|s: &mut AppState| {
                s.discord.admin.events_create_open = false;
            }),
            Btn::primary("dc-ev-create-go", "Create event")
                .disabled(ad.event_name.text.trim().is_empty())
                .on_press(|s: &mut AppState| s.create_discord_event()),
        ]);
        return modal_host("dc-events-modal", close_events_modal)
            .label("Create event")
            .material(Material::Raised)
            .width(w)
            .max_h(max_h)
            .header(dc_modal_header_bar("Create event", "dc-events-x", |s| {
                s.discord.admin.events_open = false;
            }))
            .child(body)
            .footer(footer)
            .build();
    }

    if can_manage {
        body = body.child(
            row().w_full().justify_end().child(
                Btn::primary("dc-ev-new", "Create event")
                    .icon(icon_plus(16.0, PRIMARY_FG))
                    .on_press(|s: &mut AppState| s.discord.admin.events_create_open = true),
            ),
        );
    }

    if ad.events_loading && ad.events_list.is_empty() {
        body = body.child(
            text("Loading events…")
                .font(type_body())
                .color(fg_secondary()),
        );
    } else if ad.events_list.is_empty() {
        body = body.child(
            text("No upcoming events.")
                .font(type_body())
                .color(fg_secondary()),
        );
    } else {
        for entry in &ad.events_list {
            let ev = &entry.event;
            let eid = ev.id.clone();
            let eid_start = ev.id.clone();
            let eid_end = ev.id.clone();
            let interested = entry.interested;
            let live = ev.status == 2;
            body = body.child(
                col()
                    .key(format!("dc-ev-card-{}", ev.id))
                    .w_full()
                    .padding(12.0)
                    .gap(6.0)
                    .radius(RADIUS_COVER)
                    .fill(BG)
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .center_y()
                            .child(text(ev.name.clone()).font(type_control()).color(FG))
                            .child(
                                text(if live { "Live" } else { "Scheduled" })
                                    .font(type_label())
                                    .color(if live { good() } else { fg_secondary() }),
                            ),
                    )
                    .children(
                        ev.description
                            .as_ref()
                            .filter(|d| !d.is_empty())
                            .map(|d| text(d.clone()).font(type_detail()).color(fg_secondary())),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(
                                Chip::new(
                                    format!("dc-ev-rsvp-{}", ev.id),
                                    if interested {
                                        "Interested"
                                    } else {
                                        "Mark interested"
                                    },
                                    interested,
                                )
                                .role("checkbox")
                                .on_press(
                                    move |s: &mut AppState| {
                                        s.toggle_discord_event_rsvp(&eid, !interested);
                                    },
                                ),
                            )
                            .children((can_manage && !live).then(|| {
                                Btn::quiet(format!("dc-ev-start-{}", ev.id), "Start")
                                    .compact()
                                    .on_press(move |s: &mut AppState| {
                                        s.set_discord_event_status(&eid_start, 2);
                                    })
                            }))
                            .children(can_manage.then(|| {
                                Btn::destructive(
                                    format!("dc-ev-end-{}", ev.id),
                                    if live { "End" } else { "Cancel" },
                                )
                                .compact()
                                .on_press(
                                    move |s: &mut AppState| {
                                        s.set_discord_event_status(
                                            &eid_end,
                                            if live { 3 } else { 4 },
                                        );
                                    },
                                )
                            })),
                    ),
            );
        }
    }

    modal_host("dc-events-modal", close_events_modal)
        .label("Events")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar("Events", "dc-events-x", |s| {
            s.discord.admin.events_open = false;
        }))
        .child(body)
        .build()
}

fn create_channel_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(dlg) = s.discord.admin.create_channel.as_ref() else {
        return el();
    };
    let title = if dlg.as_category {
        "Create category"
    } else {
        "Create channel"
    };
    let mut body = col().w_full().gap(12.0);
    if !dlg.as_category {
        body = body.child(
            row()
                .role("radiogroup")
                .focus_group()
                .w_full()
                .gap(8.0)
                .child(
                    Chip::new("dc-cch-text", "Text", dlg.kind == "text")
                        .role("radio")
                        .on_press(|s: &mut AppState| {
                            if let Some(ref mut d) = s.discord.admin.create_channel {
                                d.kind = "text".into();
                            }
                        }),
                )
                .child(
                    Chip::new("dc-cch-voice", "Voice", dlg.kind == "voice")
                        .role("radio")
                        .on_press(|s: &mut AppState| {
                            if let Some(ref mut d) = s.discord.admin.create_channel {
                                d.kind = "voice".into();
                            }
                        }),
                ),
        );
    }
    let name_label = if dlg.as_category {
        "Category name"
    } else {
        "Channel name"
    };
    body = body
        .child(
            text_input(&s.discord.admin.create_channel_name, type_body())
                .key("dc-cch-name")
                .label(name_label)
                .autofocus()
                .placeholder(
                    if dlg.as_category {
                        "Category name"
                    } else {
                        "New channel"
                    },
                    fg_secondary(),
                )
                .w_full()
                .h(36.0)
                .px(12.0)
                .radius(RADIUS_SMALL)
                .fill(BG)
                .color(FG)
                .single_line()
                .on_edit(edit_access(|s: &mut AppState| {
                    &mut s.discord.admin.create_channel_name
                }))
                .on_submit(|s: &mut AppState, _| s.submit_create_channel()),
        )
        .children(dlg.error.as_ref().map(|e| {
            text(e.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap()
        }));

    let footer = dc_modal_footer([
        Btn::quiet("dc-cch-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.admin.create_channel = None),
        Btn::primary("dc-cch-go", "Create")
            .disabled(s.discord.admin.create_channel_name.text.trim().is_empty())
            .on_press(|s: &mut AppState| s.submit_create_channel()),
    ]);

    let (w, max_h) = dc_modal_size(s, 420.0, 360.0);
    modal_host("dc-create-ch-modal", |s: &mut AppState| {
        s.discord.admin.create_channel = None;
    })
    .label(title)
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(dc_modal_header_bar(title, "dc-create-ch-x", |s| {
        s.discord.admin.create_channel = None;
    }))
    .child(body)
    .footer(footer)
    .build()
}

fn invite_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(dlg) = s.discord.admin.invite_dialog.as_ref() else {
        return el();
    };
    let hides = s.discord.settings_ext.streamer_hides();
    let link = dlg.code.clone().unwrap_or_default();
    let shown_link = if hides && !link.is_empty() {
        "Invite link hidden (Streamer Mode)".into()
    } else if dlg.loading {
        "Creating invite…".into()
    } else {
        link.clone()
    };
    let copy_url = link.clone();
    let title = format!("Invite people to {}", dlg.guild_name);

    let body = col()
        .w_full()
        .gap(12.0)
        .child(
            text(format!("Channel: #{}", dlg.channel_name))
                .font(type_label())
                .color(fg_secondary()),
        )
        .child(
            row()
                .w_full()
                .padding(10.0)
                .gap(8.0)
                .radius(RADIUS_SMALL)
                .fill(BG)
                .justify_between()
                .center_y()
                .child(
                    text(shown_link)
                        .font(type_body())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    Btn::primary("dc-invite-copy", "Copy")
                        .compact()
                        .busy(dlg.loading)
                        .disabled(link.is_empty())
                        .on_press_tx(move |s: &mut AppState, tx| {
                            tx.copy(copy_url.clone());
                            s.notice = Some("Invite link copied".into());
                        }),
                ),
        )
        .children(dlg.error.as_ref().map(|e| {
            text(e.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap()
        }));

    let footer = dc_modal_footer_row(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(
                Btn::quiet("dc-invite-new", "New link")
                    .busy(dlg.loading)
                    .on_press(|s: &mut AppState| s.generate_discord_invite()),
            )
            .child(
                Btn::quiet("dc-invite-done", "Done")
                    .on_press(|s: &mut AppState| s.discord.admin.invite_dialog = None),
            ),
    );

    let (w, max_h) = dc_modal_size(s, 440.0, 360.0);
    modal_host("dc-invite-modal", |s: &mut AppState| {
        s.discord.admin.invite_dialog = None;
    })
    .label(title.clone())
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(dc_modal_header_bar(title, "dc-invite-x", |s| {
        s.discord.admin.invite_dialog = None;
    }))
    .child(body)
    .footer(footer)
    .build()
}

fn server_privacy_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(gid) = s.discord.admin.server_privacy_guild.clone() else {
        return el();
    };
    let u = &s.discord.settings_ext.user;
    let dms_off = u.restricted_guild_ids.iter().any(|x| x == &gid);
    let req_off = u
        .message_request_restricted_guild_ids
        .iter()
        .any(|x| x == &gid);
    let act_off = u.activity_restricted_guild_ids.iter().any(|x| x == &gid);
    let join_off = u
        .activity_joining_restricted_guild_ids
        .iter()
        .any(|x| x == &gid);

    let toggle_in_vec =
        |field: &'static str, mut list: Vec<String>, g: String, remove: bool| -> Value {
            if remove {
                list.retain(|x| x != &g);
            } else if !list.iter().any(|x| x == &g) {
                list.push(g);
            }
            json!({ field: list })
        };

    let g1 = gid.clone();
    let g2 = gid.clone();
    let g3 = gid.clone();
    let g4 = gid.clone();

    let body = col()
        .w_full()
        .gap(4.0)
        .child(simple_switch_row(
            "dc-sp-dm",
            "Direct messages",
            !dms_off,
            move |s: &mut AppState| {
                let v = toggle_in_vec(
                    "restrictedGuildIds",
                    s.discord.settings_ext.user.restricted_guild_ids.clone(),
                    g1.clone(),
                    dms_off,
                );
                s.save_discord_user_settings(v);
            },
        ))
        .child(simple_switch_row(
            "dc-sp-req",
            "Message requests",
            !req_off,
            move |s: &mut AppState| {
                let v = toggle_in_vec(
                    "messageRequestRestrictedGuildIds",
                    s.discord
                        .settings_ext
                        .user
                        .message_request_restricted_guild_ids
                        .clone(),
                    g2.clone(),
                    req_off,
                );
                s.save_discord_user_settings(v);
            },
        ))
        .child(simple_switch_row(
            "dc-sp-act",
            "Activity status",
            !act_off,
            move |s: &mut AppState| {
                let v = toggle_in_vec(
                    "activityRestrictedGuildIds",
                    s.discord
                        .settings_ext
                        .user
                        .activity_restricted_guild_ids
                        .clone(),
                    g3.clone(),
                    act_off,
                );
                s.save_discord_user_settings(v);
            },
        ))
        .child(simple_switch_row(
            "dc-sp-join",
            "Allow others to join activities",
            !join_off,
            move |s: &mut AppState| {
                let v = toggle_in_vec(
                    "activityJoiningRestrictedGuildIds",
                    s.discord
                        .settings_ext
                        .user
                        .activity_joining_restricted_guild_ids
                        .clone(),
                    g4.clone(),
                    join_off,
                );
                s.save_discord_user_settings(v);
            },
        ));

    let footer = dc_modal_footer([Btn::primary("dc-sp-done", "Done")
        .on_press(|s: &mut AppState| s.discord.admin.server_privacy_guild = None)]);

    let (w, max_h) = dc_modal_size(s, 460.0, 420.0);
    modal_host("dc-srvpriv-modal", |s: &mut AppState| {
        s.discord.admin.server_privacy_guild = None;
    })
    .label("Privacy settings")
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(dc_modal_header_bar(
        "Privacy settings",
        "dc-srvpriv-x",
        |s| {
            s.discord.admin.server_privacy_guild = None;
        },
    ))
    .child(body)
    .footer(footer)
    .build()
}

fn simple_switch_row(
    key: &str,
    label: &str,
    on: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    row()
        .w_full()
        .min_h(40.0)
        .py(8.0)
        .gap(12.0)
        .justify_between()
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
        .child(text(label).font(type_body()).color(FG))
        .child(switch_pill_keyed(key, label, on).on_press(on_press))
}

fn voice_status_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(dlg) = s.discord.admin.voice_status_dialog.as_ref() else {
        return el();
    };
    let cid = dlg.channel_id.clone();
    let cid_clear = dlg.channel_id.clone();
    let cid_sub = dlg.channel_id.clone();

    let body = col()
        .w_full()
        .gap(10.0)
        .child(
            text_input(&s.discord.admin.voice_status_input, type_body())
                .key("dc-vstatus-input")
                .label("Channel status")
                .autofocus()
                .placeholder("What’s happening in this channel?", fg_secondary())
                .w_full()
                .h(36.0)
                .px(12.0)
                .radius(RADIUS_SMALL)
                .fill(BG)
                .color(FG)
                .single_line()
                .on_edit(edit_access(|s: &mut AppState| {
                    &mut s.discord.admin.voice_status_input
                }))
                .on_submit(move |s: &mut AppState, _| {
                    let txt = s.discord.admin.voice_status_input.text.to_string();
                    s.save_discord_voice_status(&cid_sub, &txt);
                }),
        )
        .children(dlg.error.as_ref().map(|e| {
            text(e.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap()
        }));

    let footer = dc_modal_footer([
        Btn::quiet("dc-vstatus-clear", "Clear").on_press(move |s: &mut AppState| {
            s.save_discord_voice_status(&cid_clear, "");
        }),
        Btn::primary("dc-vstatus-save", "Save").on_press(move |s: &mut AppState| {
            let txt = s.discord.admin.voice_status_input.text.to_string();
            s.save_discord_voice_status(&cid, &txt);
        }),
    ]);

    let (w, max_h) = dc_modal_size(s, 420.0, 320.0);
    modal_host("dc-vstatus-modal", |s: &mut AppState| {
        s.discord.admin.voice_status_dialog = None;
    })
    .label("Set channel status")
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(dc_modal_header_bar(
        "Set channel status",
        "dc-vstatus-x",
        |s| {
            s.discord.admin.voice_status_dialog = None;
        },
    ))
    .child(body)
    .footer(footer)
    .build()
}

fn member_dialog_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(dlg) = s.discord.admin.member_dialog.as_ref() else {
        return el();
    };
    let ad = &s.discord.admin;
    let title = match dlg.kind {
        MemberDialogKind::Nick => format!("Change nickname for {}", dlg.name),
        MemberDialogKind::Kick => format!("Kick {}", dlg.name),
        MemberDialogKind::Ban => format!("Ban {}", dlg.name),
        MemberDialogKind::Transfer => format!("Transfer ownership to {}", dlg.name),
    };
    let mut body = col().w_full().gap(10.0);

    match dlg.kind {
        MemberDialogKind::Nick => {
            body = body.child(
                text_input(&ad.member_input, type_body())
                    .key("dc-memdlg-nick")
                    .label("Nickname")
                    .autofocus()
                    .placeholder("Nickname (leave blank to reset)", fg_secondary())
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .radius(RADIUS_SMALL)
                    .fill(BG)
                    .color(FG)
                    .single_line()
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.discord.admin.member_input
                    }))
                    .on_submit(|s: &mut AppState, _| s.submit_member_admin_dialog()),
            );
        }
        MemberDialogKind::Kick | MemberDialogKind::Ban => {
            body = body.child(
                text_input(&ad.member_reason, type_body())
                    .key("dc-memdlg-reason")
                    .label("Reason")
                    .autofocus()
                    .placeholder("Reason (optional)", fg_secondary())
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .radius(RADIUS_SMALL)
                    .fill(BG)
                    .color(FG)
                    .single_line()
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.discord.admin.member_reason
                    })),
            );
            if dlg.kind == MemberDialogKind::Ban {
                let del_row = row()
                    .role("radiogroup")
                    .focus_group()
                    .w_full()
                    .gap(6.0)
                    .flex_wrap()
                    .children(
                        [
                            (0, "Don’t delete"),
                            (3600, "Previous hour"),
                            (86400, "Previous 24h"),
                            (604800, "Previous 7d"),
                        ]
                        .into_iter()
                        .map(|(secs, lbl)| {
                            Chip::new(
                                format!("dc-ban-del-{secs}"),
                                lbl,
                                ad.member_ban_delete_secs == secs,
                            )
                            .role("radio")
                            .on_press(move |s: &mut AppState| {
                                s.discord.admin.member_ban_delete_secs = secs;
                            })
                        }),
                    );
                body = body
                    .child(
                        text("Delete message history")
                            .font(type_label())
                            .color(fg_secondary()),
                    )
                    .child(del_row);
            }
        }
        MemberDialogKind::Transfer => {
            body = body.child(
                text("This transfers server ownership permanently.")
                    .font(type_body())
                    .color(fg_secondary())
                    .w_full()
                    .wrap(),
            );
        }
    }

    if let Some(ref err) = ad.member_error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let action_label = match dlg.kind {
        MemberDialogKind::Nick => "Save",
        MemberDialogKind::Kick => "Kick",
        MemberDialogKind::Ban => "Ban",
        MemberDialogKind::Transfer => "Transfer",
    };
    let ok_btn = match dlg.kind {
        MemberDialogKind::Nick => Btn::primary("dc-memdlg-ok", action_label)
            .on_press(|s: &mut AppState| s.submit_member_admin_dialog()),
        MemberDialogKind::Kick | MemberDialogKind::Ban | MemberDialogKind::Transfer => {
            Btn::destructive("dc-memdlg-ok", action_label)
                .on_press(|s: &mut AppState| s.submit_member_admin_dialog())
        }
    };

    let footer = dc_modal_footer([
        Btn::quiet("dc-memdlg-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.admin.member_dialog = None),
        ok_btn,
    ]);

    let (w, max_h) = dc_modal_size(s, 440.0, 440.0);
    modal_host("dc-memdlg-modal", |s: &mut AppState| {
        s.discord.admin.member_dialog = None;
    })
    .label(title.clone())
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(
        col()
            .w_full()
            .child(
                row()
                    .w_full()
                    .px(20.0)
                    .py(14.0)
                    .gap(10.0)
                    .justify_between()
                    .center_y()
                    .child(
                        text(title.clone())
                            .font(type_title())
                            .color(FG)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(
                        IconBtn::plain(
                            "dc-memdlg-x",
                            "Close dialog",
                            icon_close(16.0, fg_secondary()),
                        )
                        .compact()
                        .on_press(|s: &mut AppState| s.discord.admin.member_dialog = None),
                    ),
            )
            .child(el().w_full().h(1.0).fill(hairline())),
    )
    .body_padding(22.0, 18.0)
    .child(body)
    .footer(footer)
    .build()
}

fn channel_settings_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let ad = &s.discord.admin;
    let cid = ad.channel_settings_id.clone().unwrap_or_default();
    let data = ad.channel_settings_data.as_ref();
    let ch_type = data
        .and_then(|d| d.get("type").and_then(|x| x.as_i64()))
        .unwrap_or(0) as i32;
    let is_voice = ch_type == 2 || ch_type == 13;
    let is_cat = ch_type == 4;
    let can_manage = data
        .and_then(|d| d.get("canManage").and_then(|x| x.as_bool()))
        .unwrap_or(true);
    let can_perms = data
        .and_then(|d| d.get("canPermissions").and_then(|x| x.as_bool()))
        .unwrap_or(true);

    let mut nav = col()
        .key("dc-chset-nav")
        .role("tablist")
        .focus_group()
        .w(264.0)
        .h_full()
        .py(20.0)
        .px(20.0)
        .gap(4.0)
        .fill(dc_nav_ground())
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade());
    if can_manage {
        let active = ad.channel_settings_tab == ChannelSettingsTab::Overview;
        let tab = row()
            .key("dc-chset-tab-ov")
            .role("tab")
            .label_static("Overview")
            .checked(active)
            .focus_selected(active)
            .focusable(true)
            .dc_focus(DC_NAV_RADIUS)
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .w_full()
            .h(DC_NAV_ROW_H)
            .px(10.0)
            .center_y()
            .radius(DC_NAV_RADIUS)
            .fill(if active {
                dc_nav_selected()
            } else {
                TRANSPARENT
            })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press(|s: &mut AppState| {
                s.discord.admin.channel_settings_tab = ChannelSettingsTab::Overview;
            })
            .child(text("Overview").font(type_control()).color(FG));
        nav = nav.child(if active { tab.autofocus() } else { tab });
    }
    if can_perms {
        let active = ad.channel_settings_tab == ChannelSettingsTab::Permissions;
        let tab = row()
            .key("dc-chset-tab-perm")
            .role("tab")
            .label_static("Permissions")
            .checked(active)
            .focus_selected(active)
            .focusable(true)
            .dc_focus(DC_NAV_RADIUS)
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .w_full()
            .h(DC_NAV_ROW_H)
            .px(10.0)
            .center_y()
            .radius(DC_NAV_RADIUS)
            .fill(if active {
                dc_nav_selected()
            } else {
                TRANSPARENT
            })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press(|s: &mut AppState| {
                s.discord.admin.channel_settings_tab = ChannelSettingsTab::Permissions;
            })
            .child(text("Permissions").font(type_control()).color(FG));
        nav = nav.child(if active { tab.autofocus() } else { tab });
    }

    let mut body = col().w_full().gap(10.0);
    if ad.channel_settings_loading && data.is_none() {
        body = body.child(
            text("Loading channel…")
                .font(type_body())
                .color(fg_secondary()),
        );
    } else if ad.channel_settings_tab == ChannelSettingsTab::Overview {
        let name_label = if is_cat {
            "Category name"
        } else {
            "Channel name"
        };
        body = body
            .child(text("Overview").font(type_title()).color(FG))
            .child(text(name_label).font(type_label()).color(fg_secondary()))
            .child(
                text_input(&ad.ch_name, type_body())
                    .key("dc-chset-name")
                    .label(name_label)
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .radius(RADIUS_SMALL)
                    .fill(exo_kit::control_fill_raised())
                    .color(FG)
                    .single_line()
                    .on_edit(edit_access(|s: &mut AppState| {
                        s.discord.admin.ch_dirty = true;
                        &mut s.discord.admin.ch_name
                    })),
            );
        if !is_cat {
            if !is_voice {
                body = body
                    .child(
                        text("Channel topic")
                            .font(type_label())
                            .color(fg_secondary()),
                    )
                    .child(
                        text_input(&ad.ch_topic, type_body())
                            .key("dc-chset-topic")
                            .label("Channel topic")
                            .w_full()
                            .min_h(64.0)
                            .px(12.0)
                            .py(8.0)
                            .radius(RADIUS_SMALL)
                            .fill(exo_kit::control_fill_raised())
                            .color(FG)
                            .on_edit(edit_access(|s: &mut AppState| {
                                s.discord.admin.ch_dirty = true;
                                &mut s.discord.admin.ch_topic
                            })),
                    );
            }
            let slow_row = row()
                .role("radiogroup")
                .focus_group()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .children(SLOWMODE_STOPS.into_iter().map(|(secs, lbl)| {
                    Chip::new(format!("dc-ch-slow-{secs}"), lbl, ad.ch_slowmode == secs)
                        .role("radio")
                        .on_press(move |s: &mut AppState| {
                            s.discord.admin.ch_slowmode = secs;
                            s.discord.admin.ch_dirty = true;
                        })
                }));
            body = body
                .child(text("Slowmode").font(type_label()).color(fg_secondary()))
                .child(slow_row)
                .child(simple_switch_row(
                    "dc-ch-nsfw",
                    "Age-restricted channel",
                    ad.ch_nsfw,
                    |s: &mut AppState| {
                        s.discord.admin.ch_nsfw = !s.discord.admin.ch_nsfw;
                        s.discord.admin.ch_dirty = true;
                    },
                ));
            if is_voice {
                let kbps = ad.ch_bitrate / 1000;
                let max_br = data
                    .and_then(|d| d.get("maxBitrate").and_then(|x| x.as_i64()))
                    .unwrap_or(96_000) as i32;
                let ulim = ad.ch_user_limit;
                body = body
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .center_y()
                            .child(
                                text(format!("Bitrate: {kbps} kbps"))
                                    .font(type_body())
                                    .color(FG),
                            )
                            .child(
                                row()
                                    .gap(6.0)
                                    .child(
                                        Btn::quiet("dc-ch-br-dn", "−8k")
                                            .compact()
                                            .disabled(ad.ch_bitrate <= 8000)
                                            .on_press(|s: &mut AppState| {
                                                s.discord.admin.ch_bitrate =
                                                    (s.discord.admin.ch_bitrate - 8000).max(8000);
                                                s.discord.admin.ch_dirty = true;
                                            }),
                                    )
                                    .child(
                                        Btn::quiet("dc-ch-br-up", "+8k")
                                            .compact()
                                            .disabled(ad.ch_bitrate >= max_br)
                                            .on_press(move |s: &mut AppState| {
                                                s.discord.admin.ch_bitrate =
                                                    (s.discord.admin.ch_bitrate + 8000).min(max_br);
                                                s.discord.admin.ch_dirty = true;
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .center_y()
                            .child(
                                text(if ulim == 0 {
                                    "User limit: No limit".into()
                                } else {
                                    format!("User limit: {ulim}")
                                })
                                .font(type_body())
                                .color(FG),
                            )
                            .child(
                                row()
                                    .gap(6.0)
                                    .child(
                                        Btn::quiet("dc-ch-ul-dn", "−1")
                                            .compact()
                                            .disabled(ulim <= 0)
                                            .on_press(|s: &mut AppState| {
                                                s.discord.admin.ch_user_limit =
                                                    (s.discord.admin.ch_user_limit - 1).max(0);
                                                s.discord.admin.ch_dirty = true;
                                            }),
                                    )
                                    .child(
                                        Btn::quiet("dc-ch-ul-up", "+1")
                                            .compact()
                                            .disabled(ulim >= 99)
                                            .on_press(|s: &mut AppState| {
                                                s.discord.admin.ch_user_limit =
                                                    (s.discord.admin.ch_user_limit + 1).min(99);
                                                s.discord.admin.ch_dirty = true;
                                            }),
                                    ),
                            ),
                    );
            }
        }
        if ad.ch_dirty {
            body = body.child(
                row().pt(6.0).gap(8.0).justify_end().child(
                    Btn::primary("dc-chset-save", "Save changes")
                        .on_press(|s: &mut AppState| s.save_channel_settings_overview()),
                ),
            );
        }
        let cid_del = cid.clone();
        body = body.child(
            row()
                .pt(12.0)
                .w_full()
                .justify_between()
                .center_y()
                .border_sides([1.0, 0.0, 0.0, 0.0], hairline())
                .child(text("Delete channel").font(type_body()).color(bad()))
                .child(if ad.ch_delete_confirm {
                    row()
                        .gap(6.0)
                        .child(
                            Btn::quiet("dc-chdel-no", "Cancel").on_press(|s: &mut AppState| {
                                s.discord.admin.ch_delete_confirm = false;
                            }),
                        )
                        .child(Btn::destructive("dc-chdel-yes", "Confirm delete").on_press(
                            move |s: &mut AppState| {
                                s.discord_channel_action(&cid_del, "delete");
                                s.discord.admin.channel_settings_id = None;
                            },
                        ))
                } else {
                    Btn::destructive("dc-chdel-ask", "Delete channel").on_press(
                        |s: &mut AppState| {
                            s.discord.admin.ch_delete_confirm = true;
                        },
                    )
                }),
        );
    } else if let Some(d) = data {
        body = body.child(text("Permissions").font(type_title()).color(FG));
        let guild_id = d.get("guildId").and_then(|x| x.as_str()).unwrap_or("");
        let picked_id = ad
            .ch_perm_target_id
            .as_deref()
            .unwrap_or(guild_id)
            .to_string();
        if let Some(roles) = d.get("roles").and_then(|x| x.as_array()) {
            let target_row = row()
                .role("radiogroup")
                .focus_group()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .children(roles.iter().take(12).map(|r| {
                    let rid = r
                        .get("id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let rname = r
                        .get("name")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Role")
                        .to_string();
                    let active = rid == picked_id;
                    let rid_c = rid.clone();
                    Chip::new(format!("dc-chp-role-{rid}"), rname, active)
                        .role("radio")
                        .on_press(move |s: &mut AppState| {
                            s.discord.admin.ch_perm_target_id = Some(rid_c.clone());
                        })
                }));
            body = body.child(target_row);
        }
        let (allow, deny) = if let Some((_, a, dn)) = ad.ch_perm_edits.get(&picked_id) {
            (a.clone(), dn.clone())
        } else {
            d.get("overwrites")
                .and_then(|x| x.as_array())
                .and_then(|arr| {
                    arr.iter()
                        .find(|o| o.get("id").and_then(|x| x.as_str()) == Some(picked_id.as_str()))
                })
                .map(|o| {
                    (
                        o.get("allow")
                            .and_then(|x| x.as_str())
                            .unwrap_or("0")
                            .to_string(),
                        o.get("deny")
                            .and_then(|x| x.as_str())
                            .unwrap_or("0")
                            .to_string(),
                    )
                })
                .unwrap_or_else(|| ("0".into(), "0".into()))
        };
        for (_, bit, lbl) in CHANNEL_PERMISSIONS {
            let tri = perm_bit_tri(&allow, &deny, bit);
            let tid_c = picked_id.clone();
            let a_c = allow.clone();
            let d_c = deny.clone();
            body = body.child(
                row()
                    .w_full()
                    .py(6.0)
                    .justify_between()
                    .center_y()
                    .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
                    .child(text(lbl).font(type_body()).color(FG))
                    .child(
                        row()
                            .role("radiogroup")
                            .focus_group()
                            .gap(4.0)
                            .child(
                                Chip::new(format!("dc-p-{bit}-d"), "Deny", tri < 0)
                                    .role("radio")
                                    .on_press({
                                        let (t, a, dn) = (tid_c.clone(), a_c.clone(), d_c.clone());
                                        move |s: &mut AppState| {
                                            let (na, nd) = with_perm_bit_tri(&a, &dn, bit, -1);
                                            s.discord
                                                .admin
                                                .ch_perm_edits
                                                .insert(t.clone(), (0, na, nd));
                                        }
                                    }),
                            )
                            .child(
                                Chip::new(format!("dc-p-{bit}-i"), "Inherit", tri == 0)
                                    .role("radio")
                                    .on_press({
                                        let (t, a, dn) = (tid_c.clone(), a_c.clone(), d_c.clone());
                                        move |s: &mut AppState| {
                                            let (na, nd) = with_perm_bit_tri(&a, &dn, bit, 0);
                                            s.discord
                                                .admin
                                                .ch_perm_edits
                                                .insert(t.clone(), (0, na, nd));
                                        }
                                    }),
                            )
                            .child(
                                Chip::new(format!("dc-p-{bit}-a"), "Allow", tri > 0)
                                    .role("radio")
                                    .on_press(move |s: &mut AppState| {
                                        let (na, nd) = with_perm_bit_tri(&a_c, &d_c, bit, 1);
                                        s.discord
                                            .admin
                                            .ch_perm_edits
                                            .insert(tid_c.clone(), (0, na, nd));
                                    }),
                            ),
                    ),
            );
        }
        if !ad.ch_perm_edits.is_empty() {
            body = body.child(
                row().pt(8.0).justify_end().child(
                    Btn::primary("dc-chperm-save", "Save permissions")
                        .on_press(|s: &mut AppState| s.save_channel_permission_edits()),
                ),
            );
        }
    }

    if let Some(ref err) = ad.channel_settings_error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let (w, max_h) = dc_modal_size(s, 820.0, 600.0);
    let body_h = (max_h - 68.0).max(260.0);
    let split = row().w_full().h(body_h).min_h(0.0).child(nav).child(
        col()
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .padding(22.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(dc_scroll_fade())
            .child(body),
    );

    modal_host("dc-chset-modal", |s: &mut AppState| {
        s.discord.admin.channel_settings_id = None;
    })
    .label("Edit channel")
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(dc_modal_header_bar("Edit channel", "dc-chset-x", |s| {
        s.discord.admin.channel_settings_id = None;
    }))
    .body_padding(0.0, 0.0)
    .body_gap(0.0)
    .child(split)
    .build()
}

const DC_SERVER_SHEET_W: f32 = 1400.0;
const DC_SERVER_SHEET_H: f32 = 1296.0;
const DC_NAV_ROW_H: f32 = 36.0;
const DC_NAV_RADIUS: f32 = 6.0;

fn dc_nav_ground() -> rune::Color {
    hex(0x161616, 1.0)
}

fn dc_nav_selected() -> rune::Color {
    hex(0x232325, 1.0)
}

fn server_settings_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let ad = &s.discord.admin;
    let gid = ad.server_settings_guild_id.clone().unwrap_or_default();
    let chans = s.discord.channels_by_guild.get(&gid);
    let mod_flags = chans.and_then(|c| c.moderation.clone()).unwrap_or_default();
    let features = chans.map(|c| c.features.as_slice()).unwrap_or(&[]);

    let mut nav = col()
        .role("tablist")
        .focus_group()
        .w(264.0)
        .h_full()
        .py(20.0)
        .px(20.0)
        .gap(4.0)
        .fill(dc_nav_ground())
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade());

    for sec in ServerSection::ALL {
        if !sec.shown(&mod_flags, features) {
            continue;
        }
        let active = ad.server_settings_section == sec;
        let tab = row()
            .key(format!("dc-srvset-nav-{}", sec.id()))
            .role("tab")
            .label(sec.label())
            .checked(active)
            .focus_selected(active)
            .focusable(true)
            .dc_focus(RADIUS_SMALL)
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .w_full()
            .h(DC_NAV_ROW_H)
            .px(10.0)
            .center_y()
            .radius(DC_NAV_RADIUS)
            .fill(if active {
                dc_nav_selected()
            } else {
                TRANSPARENT
            })
            .hover(if active {
                dc_nav_selected()
            } else {
                hover_fill()
            })
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press(move |s: &mut AppState| s.select_server_settings_section(sec))
            .child(text(sec.label()).font(type_control()).color(if active {
                FG
            } else {
                fg_secondary()
            }));
        nav = nav.child(if active { tab.autofocus() } else { tab });
    }

    let sec = ad.server_settings_section;
    let mut body = col()
        .w_full()
        .gap(10.0)
        .child(text(sec.label()).font(type_title()).color(FG));

    if let Some(ref err) = ad.server_settings_error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    match sec {
        ServerSection::Profile | ServerSection::Engagement | ServerSection::Safety => {
            body = body
                .child(text("Server name").font(type_label()).color(fg_secondary()))
                .child(
                    text_input(&ad.srv_name, type_body())
                        .key("dc-srv-name")
                        .label("Server name")
                        .w_full()
                        .h(36.0)
                        .px(12.0)
                        .radius(RADIUS_SMALL)
                        .fill(exo_kit::control_fill_raised())
                        .color(FG)
                        .single_line()
                        .on_edit(edit_access(|s: &mut AppState| {
                            s.discord.admin.srv_dirty = true;
                            &mut s.discord.admin.srv_name
                        })),
                )
                .child(text("Description").font(type_label()).color(fg_secondary()))
                .child(
                    text_input(&ad.srv_desc, type_body())
                        .key("dc-srv-desc")
                        .label("Server description")
                        .w_full()
                        .min_h(64.0)
                        .px(12.0)
                        .py(8.0)
                        .radius(RADIUS_SMALL)
                        .fill(exo_kit::control_fill_raised())
                        .color(FG)
                        .on_edit(edit_access(|s: &mut AppState| {
                            s.discord.admin.srv_dirty = true;
                            &mut s.discord.admin.srv_desc
                        })),
                )
                .child(
                    text("Verification level")
                        .font(type_label())
                        .color(fg_secondary()),
                )
                .child(
                    row()
                        .role("radiogroup")
                        .focus_group()
                        .w_full()
                        .gap(6.0)
                        .flex_wrap()
                        .children(
                            [
                                (0, "None"),
                                (1, "Low"),
                                (2, "Medium"),
                                (3, "High"),
                                (4, "Highest"),
                            ]
                            .into_iter()
                            .map(|(v, lbl)| {
                                Chip::new(format!("dc-srv-ver-{v}"), lbl, ad.srv_verification == v)
                                    .role("radio")
                                    .on_press(move |s: &mut AppState| {
                                        s.discord.admin.srv_verification = v;
                                        s.discord.admin.srv_dirty = true;
                                    })
                            }),
                        ),
                )
                .child(
                    text("Default notification settings")
                        .font(type_label())
                        .color(fg_secondary()),
                )
                .child(
                    row()
                        .role("radiogroup")
                        .focus_group()
                        .w_full()
                        .gap(6.0)
                        .flex_wrap()
                        .child(
                            Chip::new("dc-srv-not-0", "All messages", ad.srv_notify == 0)
                                .role("radio")
                                .on_press(|s: &mut AppState| {
                                    s.discord.admin.srv_notify = 0;
                                    s.discord.admin.srv_dirty = true;
                                }),
                        )
                        .child(
                            Chip::new("dc-srv-not-1", "Only @mentions", ad.srv_notify == 1)
                                .role("radio")
                                .on_press(|s: &mut AppState| {
                                    s.discord.admin.srv_notify = 1;
                                    s.discord.admin.srv_dirty = true;
                                }),
                        ),
                );
            if ad.srv_dirty {
                body = body.child(
                    row().pt(8.0).justify_end().child(
                        Btn::primary("dc-srv-save", "Save changes")
                            .on_press(|s: &mut AppState| s.save_server_overview()),
                    ),
                );
            }
            if sec == ServerSection::Profile && mod_flags.owner {
                body = body.child(
                    col()
                        .pt(12.0)
                        .gap(8.0)
                        .border_sides([1.0, 0.0, 0.0, 0.0], hairline())
                        .child(text("Delete server").font(type_body()).color(bad()))
                        .child(if ad.srv_delete_confirm {
                            row()
                                .gap(8.0)
                                .child(Btn::quiet("dc-srv-del-no", "Cancel").on_press(
                                    |s: &mut AppState| {
                                        s.discord.admin.srv_delete_confirm = false;
                                    },
                                ))
                                .child(
                                    Btn::destructive("dc-srv-del-yes", "Confirm delete").on_press(
                                        |s: &mut AppState| {
                                            s.run_server_admin_action("deleteGuild", json!({}));
                                            s.discord.admin.server_settings_guild_id = None;
                                        },
                                    ),
                                )
                        } else {
                            Btn::destructive("dc-srv-del-ask", "Delete server").on_press(
                                |s: &mut AppState| {
                                    s.discord.admin.srv_delete_confirm = true;
                                },
                            )
                        }),
                );
            }
        }
        ServerSection::Roles => {
            body = body.child(
                row()
                    .gap(8.0)
                    .child(
                        text_input(&ad.srv_new_role_name, type_body())
                            .key("dc-srv-new-role")
                            .label("New role name")
                            .placeholder("New role name", fg_secondary())
                            .grow(1.0)
                            .h(34.0)
                            .px(10.0)
                            .radius(RADIUS_SMALL)
                            .fill(exo_kit::control_fill_raised())
                            .color(FG)
                            .single_line()
                            .on_edit(edit_access(|s: &mut AppState| {
                                &mut s.discord.admin.srv_new_role_name
                            })),
                    )
                    .child(
                        Btn::primary("dc-srv-role-add", "Create role")
                            .disabled(ad.srv_new_role_name.text.trim().is_empty())
                            .on_press(|s: &mut AppState| {
                                let nm = s.discord.admin.srv_new_role_name.text.trim().to_string();
                                if !nm.is_empty() {
                                    s.discord.admin.srv_new_role_name = TextEdit::default();
                                    s.run_server_admin_action("roleCreate", json!({ "name": nm }));
                                }
                            }),
                    ),
            );
            if let Some(arr) = ad
                .server_section_data
                .get("roles")
                .and_then(|v| v.as_array())
            {
                for r in arr {
                    let rid = r
                        .get("id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let rname = r
                        .get("name")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Role")
                        .to_string();
                    let is_ev = rid == gid;
                    let rid_del = rid.clone();
                    body = body.child(
                        row()
                            .key(format!("dc-role-{rid}"))
                            .w_full()
                            .py(8.0)
                            .justify_between()
                            .center_y()
                            .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
                            .child(text(rname).font(type_body()).color(FG))
                            .children((!is_ev).then(|| {
                                Btn::destructive(format!("dc-role-del-{rid}"), "Delete")
                                    .compact()
                                    .on_press(move |s: &mut AppState| {
                                        s.run_server_admin_action(
                                            "roleDelete",
                                            json!({ "roleId": rid_del }),
                                        );
                                    })
                            })),
                    );
                }
            }
        }
        ServerSection::Members => {
            body = body.child(server_members_body(s, &gid, chans, 1.0));
        }
        _ => {
            if let Some(val) = ad.server_section_data.get(sec.id()) {
                if let Some(arr) = val.as_array() {
                    if arr.is_empty() {
                        body = body.child(
                            text("Nothing here yet.")
                                .font(type_body())
                                .color(fg_secondary()),
                        );
                    } else {
                        for (idx, item) in arr.iter().take(40).enumerate() {
                            let label = item
                                .get("name")
                                .or_else(|| item.get("code"))
                                .or_else(|| item.pointer("/user/username"))
                                .or_else(|| item.get("action_type"))
                                .map(|v| {
                                    v.as_str()
                                        .map(str::to_string)
                                        .unwrap_or_else(|| v.to_string())
                                })
                                .unwrap_or_else(|| format!("Item {}", idx + 1));
                            let id = item
                                .get("id")
                                .or_else(|| item.get("code"))
                                .or_else(|| item.pointer("/user/id"))
                                .and_then(|v| v.as_str())
                                .map(str::to_string);
                            let del_action = match sec {
                                ServerSection::Emoji => Some(("emojiDelete", "emojiId")),
                                ServerSection::Stickers => Some(("stickerDelete", "stickerId")),
                                ServerSection::Invites => Some(("inviteDelete", "code")),
                                ServerSection::Bans => Some(("unban", "userId")),
                                ServerSection::AutoMod => Some(("automodDelete", "ruleId")),
                                _ => None,
                            };
                            body = body.child(
                                row()
                                    .key(format!("dc-sec-item-{}-{idx}", sec.id()))
                                    .w_full()
                                    .py(8.0)
                                    .justify_between()
                                    .center_y()
                                    .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
                                    .child(text(label).font(type_body()).color(FG))
                                    .children(del_action.zip(id).map(|((act, field), val_id)| {
                                        Btn::destructive(
                                            format!("dc-sec-del-{idx}"),
                                            if sec == ServerSection::Bans {
                                                "Unban"
                                            } else {
                                                "Delete"
                                            },
                                        )
                                        .compact()
                                        .on_press(
                                            move |s: &mut AppState| {
                                                s.run_server_admin_action(
                                                    act,
                                                    json!({ field: val_id }),
                                                );
                                            },
                                        )
                                    })),
                            );
                        }
                    }
                } else {
                    let summary = serde_json::to_string_pretty(val).unwrap_or_default();
                    let clipped: String = summary.chars().take(1200).collect();
                    body = body.child(text(clipped).font(type_detail()).color(fg_secondary()));
                }
            } else {
                body = body.child(
                    text("Loading section…")
                        .font(type_body())
                        .color(fg_secondary()),
                );
            }
        }
    }

    let (w, max_h) = dc_modal_size(s, DC_SERVER_SHEET_W, DC_SERVER_SHEET_H);
    let body_h = (max_h - 68.0).max(260.0);
    let header = col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(20.0)
                .py(14.0)
                .gap(10.0)
                .justify_between()
                .center_y()
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(icon_settings(16.0, FG))
                        .child(
                            text(ad.server_settings_name.clone())
                                .font(type_title())
                                .color(FG)
                                .truncate(),
                        ),
                )
                .child(
                    IconBtn::plain(
                        "dc-srvset-x",
                        "Close server settings",
                        icon_close(16.0, fg_secondary()),
                    )
                    .compact()
                    .on_press(|s: &mut AppState| {
                        s.discord.admin.server_settings_guild_id = None;
                    }),
                ),
        )
        .child(el().w_full().h(1.0).fill(hairline()));

    let split = row().w_full().h(body_h).min_h(0.0).child(nav).child(
        col()
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .padding(22.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(dc_scroll_fade())
            .child(body),
    );

    modal_host("dc-srvset-modal", |s: &mut AppState| {
        s.discord.admin.server_settings_guild_id = None;
    })
    .label(format!("Server settings: {}", ad.server_settings_name))
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(header)
    .body_padding(0.0, 0.0)
    .body_gap(0.0)
    .child(split)
    .build()
}

fn shop_product_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let ad = &s.discord.admin;
    let Some(prod) = ad.shop_selected.as_ref() else {
        return el();
    };
    let nitro = s
        .discord
        .settings_ext
        .account
        .as_ref()
        .is_some_and(|a| a.premium);
    let items = product_all_items(prod);
    let is_owned = ad.shop_owned.iter().any(|p| p.sku_id == prod.sku_id)
        || (!items.is_empty()
            && items.iter().all(|it| {
                ad.shop_owned.iter().any(|p| {
                    p.sku_id == it.sku_id
                        || product_all_items(p).iter().any(|oi| oi.sku_id == it.sku_id)
                })
            }));
    let is_worn = is_owned && shop_product_is_worn(s, prod);
    let pricing = shop_product_pricing(prod, nitro);
    let owner = ShopOwnerIdentity::from_state(s);
    let scale = s.effective_scale();
    let reduced = s.discord_reduce_motion();
    let playing = s.chrome.window_focused && (!reduced || ad.shop_detail_playing);
    let trying_this = ad
        .shop_try_on
        .as_ref()
        .is_some_and(|t| t.sku_id == prod.sku_id && s.clock_now() < t.expires_at);

    let slot_key = format!("dlg:{}", prod.sku_id);
    let mut preview_stage =
        shop_product_preview_stage(s, &owner, prod, &slot_key, true, playing, scale)
            .radius(RADIUS_COVER)
            .continuous_corners()
            .clip_rounded(RADIUS_COVER);

    if reduced {
        preview_stage = preview_stage.child(
            el().pin(None, None, Some(10.0), Some(10.0)).child(
                Btn::quiet(
                    "dc-shop-dlg-play",
                    if ad.shop_detail_playing {
                        "Pause"
                    } else {
                        "Play"
                    },
                )
                .compact()
                .icon(if ad.shop_detail_playing {
                    icon_pause(16.0, FG)
                } else {
                    icon_play(16.0, FG)
                })
                .on_press(|st: &mut AppState| {
                    st.discord.admin.shop_detail_playing = !st.discord.admin.shop_detail_playing;
                }),
            ),
        );
    }

    let mut badges = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .child(status_text(
            shop_product_kind_label(prod).into(),
            Tone::Neutral,
        ));
    if is_owned {
        badges = badges.child(status_text("Owned".into(), Tone::Good));
    }
    if is_worn {
        badges = badges.child(status_text("Equipped".into(), Tone::Good));
    }
    if trying_this {
        badges = badges.child(status_text("Previewing".into(), Tone::Good));
    }
    if !is_owned && let Some(pct) = pricing.discount_pct {
        badges = badges.child(discount_tag(pct));
    }

    let mut info = col().grow(1.0).min_w(0.0).gap(12.0).child(badges);

    if let Some(desc) = shop_product_description(prod) {
        info = info.child(
            text(desc)
                .font(type_body())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    }

    if is_bundle_product(prod) {
        let mut inc = col()
            .w_full()
            .padding(10.0)
            .gap(6.0)
            .radius(RADIUS_SMALL)
            .fill(placeholder_fill())
            .child(text("Includes").font(type_label()).color(fg_secondary()));
        if !prod.bundled_products.is_empty() {
            for bp in &prod.bundled_products {
                inc = inc.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .justify_between()
                        .child(
                            text(bp.name.clone())
                                .font(type_detail())
                                .color(FG)
                                .truncate(),
                        )
                        .child(
                            text(shop_product_kind_label(bp))
                                .font(type_label())
                                .color(fg_secondary()),
                        ),
                );
            }
        } else {
            for item in &items {
                inc = inc.child(
                    text(shop_item_kind_label(item.kind))
                        .font(type_detail())
                        .color(FG),
                );
            }
        }
        info = info.child(inc);
    }

    if !is_owned {
        let mut price_row = row().w_full().gap(8.0).center_y().child(
            text(pricing.display.clone())
                .font(shop_tnum(type_title()))
                .color(FG),
        );
        if let Some(ref reg) = pricing.regular
            && reg != &pricing.display
        {
            price_row = price_row.child(
                text(format!("Regular {reg}"))
                    .font(type_detail())
                    .color(fg_secondary()),
            );
        }
        info = info.child(price_row);
    }

    let mut footer_actions: Vec<El> = Vec::new();
    let p_try = prod.clone();
    if trying_this {
        footer_actions.push(
            Btn::quiet("dc-shop-try-on", "Stop preview")
                .icon(icon_eye(16.0, FG))
                .on_press(|st: &mut AppState| st.stop_shop_try_on()),
        );
    } else {
        footer_actions.push(
            Btn::quiet("dc-shop-try-on", "Try it on")
                .icon(icon_sparkles(16.0, FG))
                .on_press_tx(move |st: &mut AppState, tx| st.try_on_shop_product(&p_try, tx)),
        );
    }

    if is_owned {
        for item in &items {
            if let Some(eq_kind) = shop_item_equip_kind(item.kind) {
                let sku_eq = item.sku_id.clone();
                let multi = items.len() > 1;
                let suffix = if multi {
                    format!(" {}", shop_item_kind_label(item.kind).to_lowercase())
                } else {
                    String::new()
                };
                if shop_item_is_worn(s, item) {
                    footer_actions.push(
                        Btn::quiet(
                            if multi {
                                format!("dc-shop-unequip-{eq_kind}")
                            } else {
                                "dc-shop-unequip".into()
                            },
                            format!("Remove{suffix}"),
                        )
                        .on_press(move |st: &mut AppState| st.equip_shop_item(eq_kind, None)),
                    );
                } else {
                    footer_actions.push(
                        Btn::primary(
                            if multi {
                                format!("dc-shop-equip-{eq_kind}")
                            } else {
                                "dc-shop-equip".into()
                            },
                            format!("Use{suffix}"),
                        )
                        .icon(icon_check(16.0, PRIMARY_FG))
                        .on_press(move |st: &mut AppState| {
                            st.equip_shop_item(eq_kind, Some(sku_eq.clone()));
                        }),
                    );
                }
            }
        }
    } else {
        if !ad.shop_payments.is_empty() {
            let pay_row = row()
                .role("radiogroup")
                .focus_group()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .children(ad.shop_payments.iter().map(|p| {
                    let active = ad.shop_selected_payment.as_deref() == Some(p.id.as_str());
                    let pid = p.id.clone();
                    let psku = prod.sku_id.clone();
                    Chip::new(format!("dc-pay-{}", p.id), p.label.clone(), active)
                        .role("radio")
                        .on_press(move |st: &mut AppState| {
                            st.discord.admin.shop_selected_payment = Some(pid.clone());
                            st.discord.admin.shop_buy_confirm = false;
                            st.preview_shop_price(&psku, &pid);
                        })
                }));
            info = info
                .child(
                    text("Payment method")
                        .font(type_label())
                        .color(fg_secondary()),
                )
                .child(pay_row);
        }
        if let Some(ref price) = ad.shop_price
            && let (Some(amt), Some(cur)) = (price.amount, price.currency.as_deref())
        {
            info = info.child(
                text(format!("Total: {}", format_shop_price(amt, cur, 2)))
                    .font(shop_tnum(type_section()))
                    .color(FG),
            );
        }
        if ad.shop_buy_confirm && !ad.shop_buy_busy {
            footer_actions.push(
                Btn::quiet("dc-shop-buy-cancel", "Cancel")
                    .on_press(|st: &mut AppState| st.discord.admin.shop_buy_confirm = false),
            );
            footer_actions.push(
                Btn::primary("dc-shop-buy", "Confirm purchase")
                    .disabled(ad.shop_selected_payment.is_none())
                    .on_press(|st: &mut AppState| st.buy_shop_selected()),
            );
        } else {
            footer_actions.push(
                Btn::primary(
                    "dc-shop-buy",
                    if ad.shop_buy_busy { "Buying…" } else { "Buy" },
                )
                .busy(ad.shop_buy_busy)
                .disabled(ad.shop_selected_payment.is_none() || ad.shop_buy_busy)
                .on_press(|st: &mut AppState| st.discord.admin.shop_buy_confirm = true),
            );
        }
    }

    if let Some(ref st) = ad.shop_status {
        info = info.child(
            text(st.clone())
                .font(type_detail())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    }

    let is_bundle = is_bundle_product(prod);
    let (w, max_h) = dc_modal_size(s, if is_bundle { 780.0 } else { 720.0 }, 560.0);
    let preview_w = if is_bundle {
        (w * 0.52).clamp(320.0, 404.0)
    } else {
        (w * 0.44).clamp(240.0, 310.0)
    };
    let body = row()
        .w_full()
        .gap(18.0)
        .child(el().w(preview_w).child(preview_stage))
        .child(info);

    let mut host = modal_host("dc-shop-dlg", |st: &mut AppState| {
        st.close_shop_product();
    })
    .label(prod.name.clone())
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(dc_modal_header_bar(
        prod.name.clone(),
        "dc-shop-dlg-x",
        |st| {
            st.close_shop_product();
        },
    ))
    .child(body);
    if !footer_actions.is_empty() {
        host = host.footer(dc_modal_footer(footer_actions));
    }
    host.build()
}

fn report_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(st) = s.discord.admin.report.as_ref() else {
        return el();
    };
    let current_node: Option<&DiscordReportNode> = st.menu.as_ref().and_then(|m| {
        st.path
            .last()
            .and_then(|(id, _)| m.nodes.get(&id.to_string()))
    });

    let header_title = current_node.map(|n| n.header.as_str()).unwrap_or("Report");
    let mut body = col().w_full().gap(12.0);
    let mut footer: Option<El> = None;

    if st.menu.is_none() {
        if let Some(ref err) = st.error {
            body = body.child(
                text(err.clone())
                    .font(type_body())
                    .color(bad())
                    .w_full()
                    .wrap(),
            );
        } else {
            body = body.child(
                text("Loading report options…")
                    .font(type_body())
                    .color(fg_secondary()),
            );
        }
    } else if let Some(node) = current_node {
        if let Some(ref sub) = node.subheader
            && !sub.is_empty()
        {
            body = body.child(
                text(sub.clone())
                    .font(type_detail())
                    .color(fg_secondary())
                    .w_full()
                    .wrap(),
            );
        }
        if let Some(ref info) = node.info
            && !info.is_empty()
        {
            body = body.child(
                text(info.clone())
                    .font(type_body())
                    .color(fg_secondary())
                    .w_full()
                    .wrap(),
            );
        }

        body = body.child(
            col()
                .w_full()
                .padding(10.0)
                .gap(4.0)
                .radius(RADIUS_SMALL)
                .fill(BG)
                .child(
                    text(st.target.preview_name.clone())
                        .font(type_control())
                        .color(FG),
                )
                .children(
                    st.target
                        .preview_text
                        .as_ref()
                        .filter(|t| !t.is_empty())
                        .map(|t| {
                            text(t.clone())
                                .font(type_detail())
                                .color(fg_secondary())
                                .truncate()
                        }),
                ),
        );

        for elem in &node.elements {
            match elem.kind.as_str() {
                "free_text" => {
                    body = body.child(
                        text_input(&s.discord.admin.report_free_text, type_body())
                            .key("dc-report-free")
                            .label("Additional details")
                            .placeholder("Add details", fg_secondary())
                            .w_full()
                            .min_h(64.0)
                            .px(12.0)
                            .py(8.0)
                            .radius(RADIUS_SMALL)
                            .fill(BG)
                            .color(FG)
                            .on_edit(edit_access(|s: &mut AppState| {
                                &mut s.discord.admin.report_free_text
                            })),
                    );
                }
                "block_users" => {
                    if let Some(uid) = st.target.user_id.clone() {
                        body =
                            body.child(Btn::destructive("dc-report-block", "Block user").on_press(
                                move |s: &mut AppState| {
                                    if s.status == HostStatus::Connected {
                                        #[cfg(windows)]
                                        s.call_host_async(
                                            METHOD_DISCORD_FRIEND,
                                            json!({ "action": "block", "userId": uid }),
                                            |_s, _r: Result<ActionResult, String>| {},
                                        );
                                    }
                                },
                            ));
                    }
                }
                "ignore_users" => {
                    if let Some(uid) = st.target.user_id.clone() {
                        body = body.child(Btn::quiet("dc-report-ignore", "Ignore user").on_press(
                            move |s: &mut AppState| {
                                s.toggle_ignore_user(&uid);
                            },
                        ));
                    }
                }
                "delete_message" => {
                    if st.target.can_delete
                        && let (Some(cid), Some(mid)) = (
                            st.target.ids.get("channelId").cloned(),
                            st.target.ids.get("messageId").cloned(),
                        )
                    {
                        body = body.child(
                            Btn::destructive("dc-report-delmsg", "Delete message").on_press(
                                move |s: &mut AppState| {
                                    s.delete_discord_message(&cid, &mid);
                                },
                            ),
                        );
                    }
                }
                _ => {}
            }
        }

        if !node.children.is_empty() {
            let mut choices = col().w_full().gap(6.0);
            for (idx, (label, target_id)) in node.children.iter().enumerate() {
                let lbl = label.clone();
                let to = *target_id;
                choices = choices.child(
                    row()
                        .key(format!("dc-rep-opt-{idx}"))
                        .role("button")
                        .label(lbl.clone())
                        .focusable(true)
                        .dc_focus(RADIUS_SMALL)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .press_scale(ROW_PRESS_SCALE)
                        .w_full()
                        .h(38.0)
                        .px(12.0)
                        .justify_between()
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .fill(BG)
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .motion(MOTION_OUT)
                        .on_press(move |s: &mut AppState| s.report_advance(to, Some(lbl.clone())))
                        .child(text(label.clone()).font(type_body()).color(FG))
                        .child(icon_chevron_right(16.0, fg_secondary())),
                );
            }
            body = body.child(choices);
        }

        if let Some(ref err) = st.error {
            body = body.child(
                text(err.clone())
                    .font(type_detail())
                    .color(bad())
                    .w_full()
                    .wrap(),
            );
        }

        let ended = st.result_ok.is_some();
        let can_back = st.path.len() > 1 && !ended && !st.sending;
        let btn_kind = node.button.as_ref().map(|b| b.kind.as_str());
        let btn_target = node.button.as_ref().and_then(|b| b.target);
        let mut actions = Vec::new();
        if can_back {
            actions.push(
                Btn::quiet("dc-rep-back", "Back").on_press(|s: &mut AppState| s.report_go_back()),
            );
        }
        actions.push(
            Btn::quiet(
                "dc-rep-close",
                if ended || btn_kind == Some("done") {
                    "Done"
                } else {
                    "Cancel"
                },
            )
            .on_press(|s: &mut AppState| s.discord.admin.report = None),
        );
        if !ended
            && btn_kind == Some("next")
            && let Some(to) = btn_target
        {
            actions.push(
                Btn::primary("dc-rep-next", "Next")
                    .on_press(move |s: &mut AppState| s.report_advance(to, None)),
            );
        }
        if !ended && btn_kind == Some("submit") {
            actions.push(
                Btn::destructive(
                    "dc-rep-submit",
                    if st.sending { "Sending…" } else { "Report" },
                )
                .busy(st.sending)
                .on_press(|s: &mut AppState| s.submit_discord_report()),
            );
        }
        footer = Some(dc_modal_footer(actions));
    }

    let (w, max_h) = dc_modal_size(s, 480.0, 560.0);
    let mut host = modal_host("dc-report-modal", |s: &mut AppState| {
        s.discord.admin.report = None;
    })
    .label(header_title)
    .material(Material::Raised)
    .width(w)
    .max_h(max_h)
    .header(dc_modal_header_bar(header_title, "dc-report-x", |s| {
        s.discord.admin.report = None;
    }))
    .child(body);
    if let Some(f) = footer {
        host = host.footer(f);
    }
    host.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perm_tri_state_round_trips_allow_inherit_deny() {
        let (a, d) = with_perm_bit_tri("0", "0", 11, 1);
        assert_eq!(perm_bit_tri(&a, &d, 11), 1);
        let (a2, d2) = with_perm_bit_tri(&a, &d, 11, -1);
        assert_eq!(perm_bit_tri(&a2, &d2, 11), -1);
        let (a3, d3) = with_perm_bit_tri(&a2, &d2, 11, 0);
        assert_eq!(perm_bit_tri(&a3, &d3, 11), 0);
    }

    #[test]
    fn move_server_in_rail_handles_list_and_folder_moves() {
        let rail = vec![
            DiscordRailItem {
                id: Some("f1".into()),
                name: Some("Games".into()),
                color: None,
                guild_ids: vec!["g1".into(), "g2".into()],
            },
            DiscordRailItem {
                id: None,
                name: None,
                color: None,
                guild_ids: vec!["g3".into()],
            },
        ];
        let moved = move_server_in_rail(&rail, "g2", "folderFirst").expect("moved");
        assert_eq!(moved[0].guild_ids, vec!["g2", "g1"]);

        let unfoldered = move_server_in_rail(&rail, "g1", "noFolder").expect("unfoldered");
        assert_eq!(unfoldered.len(), 3);
        assert_eq!(unfoldered[1].guild_ids, vec!["g1"]);

        let first = move_server_in_rail(&rail, "g3", "listFirst").expect("first");
        assert_eq!(first[0].guild_ids, vec!["g3"]);

        let payload = discord_guild_folders_payload(&moved);
        assert!(payload.get("guildFolders").is_none());
        let wrapped = payload
            .get("changes")
            .and_then(|c| c.get("guildFolders"))
            .and_then(|v| v.as_array())
            .expect("guildFolders wrapped in changes");
        assert_eq!(wrapped.len(), 2);
        assert_eq!(wrapped[0]["guildIds"], json!(["g2", "g1"]));
    }

    #[test]
    fn server_section_visibility_respects_permissions_and_community() {
        let mut m = DiscordModeration::default();
        assert!(ServerSection::Profile.shown(&m, &[]));
        assert!(!ServerSection::Roles.shown(&m, &[]));
        m.manage_guild = true;
        m.manage_roles = true;
        assert!(ServerSection::Roles.shown(&m, &[]));
        assert!(!ServerSection::Onboarding.shown(&m, &[]));
        assert!(ServerSection::Onboarding.shown(&m, &["COMMUNITY".into()]));
        assert!(ServerSection::Welcome.shown(&m, &["COMMUNITY".into()]));
        assert!(
            !ServerSection::Welcome.shown(&m, &["COMMUNITY".into(), "GUILD_SERVER_GUIDE".into()])
        );
    }

    #[test]
    fn format_shop_price_formats_currency_and_exponent() {
        assert_eq!(format_shop_price(499, "usd", 2), "$4.99");
        assert_eq!(format_shop_price(999, "eur", 2), "€9.99");
    }

    #[test]
    fn buy_shop_selected_ignores_second_call_while_busy() {
        let mut s = AppState::default();
        s.discord.admin.shop_selected = Some(DiscordShopProduct {
            sku_id: "sku-1".into(),
            name: "Aurora Ring".into(),
            ..Default::default()
        });
        s.discord.admin.shop_selected_payment = None;
        s.discord.admin.shop_buy_busy = true;
        s.discord.admin.shop_status = Some("Processing…".into());

        s.buy_shop_selected();
        assert!(s.discord.admin.shop_buy_busy);
        assert_eq!(s.discord.admin.shop_status.as_deref(), Some("Processing…"));

        s.discord.admin.shop_buy_busy = false;
        s.buy_shop_selected();
        assert_eq!(
            s.discord.admin.shop_status.as_deref(),
            Some("Add a payment method in Discord to buy this.")
        );
    }

    #[test]
    fn dismiss_top_closes_innermost_admin_layers_first() {
        let mut ad = DiscordAdminState::empty();
        ad.events_open = true;
        ad.events_create_open = true;
        assert!(ad.dismiss_top());
        assert!(!ad.events_create_open);
        assert!(ad.events_open);
        assert!(ad.dismiss_top());
        assert!(!ad.events_open);

        ad.forum_new_post_open = true;
        ad.guide_open_resource = Some("res-1".into());
        assert!(ad.dismiss_top());
        assert!(!ad.forum_new_post_open);
        assert_eq!(ad.guide_open_resource.as_deref(), Some("res-1"));
        assert!(ad.dismiss_top());
        assert!(ad.guide_open_resource.is_none());
    }

    #[test]
    fn visible_shop_tabs_hides_placeholder_only_tabs() {
        let mut ad = DiscordAdminState::empty();
        assert!(visible_shop_tabs(&ad).is_empty());

        ad.shop_catalog = Some(DiscordShopCatalog {
            categories: vec![exo_rpc::DiscordShopCategory {
                sku_id: "cat-1".into(),
                name: "Featured".into(),
                summary: None,
                banner: None,
                logo: None,
                products: vec![DiscordShopProduct {
                    sku_id: "sku-dec".into(),
                    name: "Prism Ring".into(),
                    kind: 0,
                    items: vec![DiscordShopItem {
                        kind: 0,
                        sku_id: "item-1".into(),
                        asset: Some("a_123456".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
            }],
        });
        assert_eq!(
            visible_shop_tabs(&ad),
            vec![ShopTab::Featured, ShopTab::Decoration]
        );
    }

    #[test]
    fn shop_product_art_url_resolves_collectibles_sku_and_reduced_motion_src() {
        let dec = DiscordShopProduct {
            sku_id: "sku-dec-1".into(),
            name: "Aurora".into(),
            kind: 0,
            items: vec![DiscordShopItem {
                kind: 0,
                sku_id: "123456789".into(),
                asset: Some("v2_abc".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            shop_product_art_url(&dec).as_deref(),
            Some("https://cdn.discordapp.com/media/v1/collectibles-shop/123456789/static")
        );

        let plate = DiscordShopProduct {
            sku_id: "sku-plate-1".into(),
            name: "Sky".into(),
            kind: 2,
            items: vec![DiscordShopItem {
                kind: 2,
                sku_id: "987654321".into(),
                asset: Some("nameplates/sky/".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            shop_product_art_url(&plate).as_deref(),
            Some("https://cdn.discordapp.com/media/v1/collectibles-shop/987654321/static")
        );

        let eff = DiscordShopProduct {
            sku_id: "sku-eff-1".into(),
            name: "Sparkle".into(),
            kind: 1,
            items: vec![DiscordShopItem {
                kind: 1,
                sku_id: "555".into(),
                reduced_motion_src: Some(
                    "https://cdn.discordapp.com/assets/profile_effects/eff.png".into(),
                ),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            shop_product_art_url(&eff).as_deref(),
            Some("https://cdn.discordapp.com/assets/profile_effects/eff.png")
        );
    }

    #[test]
    fn shop_art_candidates_filter_video_and_include_static_fallbacks() {
        let dec = DiscordShopProduct {
            sku_id: "prod-dec".into(),
            name: "Aurora".into(),
            kind: 0,
            items: vec![DiscordShopItem {
                kind: 0,
                sku_id: "123456789".into(),
                asset: Some("v2_abc".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let dec_cands = shop_product_art_candidates(&dec);
        assert_eq!(
            dec_cands,
            vec![
                "https://cdn.discordapp.com/media/v1/collectibles-shop/123456789/static",
                "https://cdn.discordapp.com/avatar-decoration-presets/v2_abc.png?size=160&passthrough=false",
                "https://cdn.discordapp.com/media/v1/collectibles-shop/prod-dec/static",
            ]
        );

        let plate = DiscordShopProduct {
            sku_id: "prod-plate".into(),
            name: "Sky".into(),
            kind: 2,
            items: vec![DiscordShopItem {
                kind: 2,
                sku_id: "987654321".into(),
                asset: Some("nameplates/sky".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let plate_cands = shop_product_art_candidates(&plate);
        assert_eq!(
            plate_cands,
            vec![
                "https://cdn.discordapp.com/media/v1/collectibles-shop/987654321/static",
                "https://cdn.discordapp.com/assets/collectibles/nameplates/sky/static.png",
                "https://cdn.discordapp.com/media/v1/collectibles-shop/prod-plate/static",
            ]
        );

        let eff = DiscordShopProduct {
            sku_id: "prod-eff".into(),
            name: "Nebula".into(),
            kind: 1,
            items: vec![DiscordShopItem {
                kind: 1,
                sku_id: "555".into(),
                thumbnail_preview_src: Some(
                    "https://cdn.discordapp.com/assets/profile_effects/nebula.webm".into(),
                ),
                static_frame_src: Some(
                    "https://cdn.discordapp.com/assets/profile_effects/nebula.json".into(),
                ),
                reduced_motion_src: Some(
                    "https://cdn.discordapp.com/assets/profile_effects/nebula_still.png".into(),
                ),
                ..Default::default()
            }],
            ..Default::default()
        };
        let eff_cands = shop_product_art_candidates(&eff);
        assert_eq!(
            eff_cands,
            vec![
                "https://cdn.discordapp.com/assets/profile_effects/nebula_still.png",
                "https://cdn.discordapp.com/media/v1/collectibles-shop/555/static",
                "https://cdn.discordapp.com/media/v1/collectibles-shop/prod-eff/static",
            ]
        );

        let bundle = DiscordShopProduct {
            sku_id: "prod-bundle".into(),
            name: "Cosmic Bundle".into(),
            kind: 1000,
            bundled_products: vec![dec.clone()],
            ..Default::default()
        };
        assert_eq!(product_kind(&bundle), Some(ShopTab::Decoration));
        assert_eq!(
            shop_product_art_url(&bundle).as_deref(),
            Some("https://cdn.discordapp.com/media/v1/collectibles-shop/123456789/static")
        );
    }

    #[test]
    fn shop_view_virtualizes_large_catalog() {
        let mut products = Vec::new();
        for i in 0..300usize {
            products.push(DiscordShopProduct {
                sku_id: format!("sku-{i:04}"),
                name: format!("Item {i:04}"),
                kind: 0,
                items: vec![DiscordShopItem {
                    kind: 0,
                    sku_id: format!("item-{i:04}"),
                    asset: Some(format!("a_ring_{i:04}")),
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.admin.shop_catalog = Some(DiscordShopCatalog {
            categories: vec![exo_rpc::DiscordShopCategory {
                sku_id: "cat-1".into(),
                name: "Featured".into(),
                products,
                ..Default::default()
            }],
        });

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| el().w_full().h_full().child(shop_view(st, 1.0)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let mounted = (0..300usize)
            .filter(|i| rt.find(&format!("dc-shop-card-sku-{i:04}")).is_some())
            .count();
        assert!(mounted > 0, "visible Shop cards must mount");
        assert!(
            mounted < 60,
            "Shop grid must virtualize large catalogs instead of mounting all 300 cards (mounted={mounted})"
        );
    }

    #[test]
    fn shop_bundle_pricing_description_and_animated_urls() {
        use exo_rpc::{
            DiscordShopCountryPrices, DiscordShopEffectLayer, DiscordShopPriceEntry,
            DiscordShopTierPrices,
        };
        let dec = DiscordShopProduct {
            sku_id: "prod-dec-a".into(),
            name: "Aurora Ring".into(),
            summary: Some("A luminous aurora halo for your avatar.".into()),
            kind: 0,
            items: vec![DiscordShopItem {
                kind: 0,
                sku_id: "dec-101".into(),
                asset: Some("a_aurora_101".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let eff = DiscordShopProduct {
            sku_id: "prod-eff-a".into(),
            name: "Starlight Veil".into(),
            kind: 1,
            items: vec![DiscordShopItem {
                kind: 1,
                sku_id: "eff-202".into(),
                accessibility_label: Some("Drifting violet stars across your profile.".into()),
                reduced_motion_src: Some(
                    "https://cdn.discordapp.com/assets/profile_effects/202.png".into(),
                ),
                effects: vec![
                    DiscordShopEffectLayer {
                        src: "https://cdn.discordapp.com/assets/profile_effects/202_l0.png".into(),
                        looping: true,
                        start: 0.0,
                        duration: 2000.0,
                        z_index: 2,
                        ..Default::default()
                    },
                    DiscordShopEffectLayer {
                        src: "https://cdn.discordapp.com/assets/profile_effects/202_l1.png".into(),
                        looping: true,
                        start: 200.0,
                        duration: 1800.0,
                        z_index: 1,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        let plate = DiscordShopItem {
            kind: 2,
            sku_id: "plate-303".into(),
            asset: Some("nameplates/sky/".into()),
            palette: Some("sky".into()),
            ..Default::default()
        };

        let mut prices = HashMap::new();
        prices.insert(
            "0".into(),
            DiscordShopTierPrices {
                country_prices: DiscordShopCountryPrices {
                    country_code: "US".into(),
                    prices: vec![DiscordShopPriceEntry {
                        amount: 1200,
                        currency: "usd".into(),
                        exponent: 2,
                    }],
                },
            },
        );
        prices.insert(
            "2".into(),
            DiscordShopTierPrices {
                country_prices: DiscordShopCountryPrices {
                    country_code: "US".into(),
                    prices: vec![DiscordShopPriceEntry {
                        amount: 900,
                        currency: "usd".into(),
                        exponent: 2,
                    }],
                },
            },
        );
        let bundle = DiscordShopProduct {
            sku_id: "prod-bundle-1".into(),
            name: "Celestial Set".into(),
            kind: 1000,
            prices,
            bundled_products: vec![dec.clone(), eff.clone()],
            ..Default::default()
        };

        assert!(is_bundle_product(&bundle));
        assert!(!is_bundle_product(&dec));
        assert_eq!(shop_product_kind_label(&bundle), "Bundle");
        assert_eq!(
            shop_bundle_contents_summary(&bundle).as_deref(),
            Some("Includes Avatar decoration + Profile effect")
        );
        assert_eq!(
            shop_product_description(&dec).as_deref(),
            Some("A luminous aurora halo for your avatar.")
        );
        assert_eq!(
            shop_product_description(&eff).as_deref(),
            Some("Drifting violet stars across your profile.")
        );

        let reg = shop_product_pricing(&bundle, false);
        assert_eq!(reg.display, "$12.00");
        assert_eq!(reg.discount_pct, None);
        let disc = shop_product_pricing(&bundle, true);
        assert_eq!(disc.display, "$9.00");
        assert_eq!(disc.regular.as_deref(), Some("$12.00"));
        assert_eq!(disc.discount_pct, Some(25));

        let dec_anim = shop_item_animated_image_candidates(&dec.items[0], &dec.sku_id);
        assert_eq!(
            dec_anim[0],
            "https://cdn.discordapp.com/media/v1/collectibles-shop/dec-101/animated"
        );
        assert_eq!(
            dec_anim[1],
            "https://cdn.discordapp.com/avatar-decoration-presets/a_aurora_101.png?size=160&passthrough=true"
        );
        assert_eq!(
            shop_nameplate_video_url(&plate).as_deref(),
            Some("https://cdn.discordapp.com/media/v1/collectibles-shop/plate-303/video")
        );

        let at_50 = shop_effect_active_layer_urls(&eff.items[0].effects, 50.0);
        assert_eq!(at_50.len(), 1);
        assert_eq!(at_50[0].z_index, 2);
        let at_300 = shop_effect_active_layer_urls(&eff.items[0].effects, 300.0);
        assert_eq!(at_300.len(), 2);
        assert_eq!(at_300[0].z_index, 1);
        assert_eq!(at_300[1].z_index, 2);
    }

    #[test]
    fn shop_grid_keyboard_gamepad_navigation_and_card_labels() {
        use exo_rpc::{
            DiscordShopCategory, DiscordShopCountryPrices, DiscordShopPriceEntry,
            DiscordShopTierPrices,
        };
        let price = |amount: i64| {
            let mut m = HashMap::new();
            m.insert(
                "0".into(),
                DiscordShopTierPrices {
                    country_prices: DiscordShopCountryPrices {
                        country_code: "US".into(),
                        prices: vec![DiscordShopPriceEntry {
                            amount,
                            currency: "usd".into(),
                            exponent: 2,
                        }],
                    },
                },
            );
            m
        };
        let mk_dec = |sku: &str, name: &str, amt: i64| DiscordShopProduct {
            sku_id: sku.into(),
            name: name.into(),
            kind: 0,
            prices: price(amt),
            items: vec![DiscordShopItem {
                kind: 0,
                sku_id: format!("i-{sku}"),
                asset: Some(format!("a_{sku}")),
                ..Default::default()
            }],
            ..Default::default()
        };
        let d1 = mk_dec("d1", "Aurora Ring", 599);
        let d2 = mk_dec("d2", "Solar Halo", 699);
        let eff = DiscordShopProduct {
            sku_id: "e1".into(),
            name: "Starlight Veil".into(),
            kind: 1,
            prices: price(999),
            items: vec![DiscordShopItem {
                kind: 1,
                sku_id: "ie1".into(),
                reduced_motion_src: Some(
                    "https://cdn.discordapp.com/assets/profile_effects/e1.png".into(),
                ),
                ..Default::default()
            }],
            ..Default::default()
        };
        let bundle = DiscordShopProduct {
            sku_id: "b1".into(),
            name: "Celestial Set".into(),
            kind: 1000,
            prices: price(1199),
            bundled_products: vec![d1.clone(), eff.clone()],
            ..Default::default()
        };

        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.room = crate::state::Room::Discord;
        s.discord.shop_open = true;
        s.discord.admin.shop_catalog = Some(DiscordShopCatalog {
            categories: vec![DiscordShopCategory {
                sku_id: "cat-1".into(),
                name: "Celestial".into(),
                products: vec![bundle, d1, d2, eff],
                ..Default::default()
            }],
        });

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| el().w_full().h_full().child(shop_view(st, 1.0)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let bundle_lbl = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dc-shop-card-b1"))
            .and_then(|e| e.label)
            .expect("bundle card label");
        assert!(bundle_lbl.contains("Celestial Set"));
        assert!(bundle_lbl.contains("Bundle"));
        assert!(bundle_lbl.contains("$11.99"));

        let dec_lbl = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dc-shop-card-d1"))
            .and_then(|e| e.label)
            .expect("decoration card label");
        assert!(dec_lbl.contains("Aurora Ring"));
        assert!(dec_lbl.contains("Avatar decoration"));
        assert!(dec_lbl.contains("$5.99"));

        let mut tx = rune::Tx::default();
        assert!(rt.state.handle_shop_grid_key(
            &rune::KeyEvent {
                key: rune::Key::Right,
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert_eq!(
            rt.state.discord.admin.shop_focused_card.as_deref(),
            Some("dc-shop-card-b1")
        );

        assert!(rt.state.handle_shop_grid_key(
            &rune::KeyEvent {
                key: rune::Key::Down,
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert_eq!(
            rt.state.discord.admin.shop_focused_card.as_deref(),
            Some("dc-shop-card-d1")
        );

        assert!(rt.state.handle_shop_grid_key(
            &rune::KeyEvent {
                key: rune::Key::Right,
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert_eq!(
            rt.state.discord.admin.shop_focused_card.as_deref(),
            Some("dc-shop-card-d2")
        );

        assert!(rt.state.handle_shop_grid_key(
            &rune::KeyEvent {
                key: rune::Key::Enter,
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert_eq!(
            rt.state
                .discord
                .admin
                .shop_selected
                .as_ref()
                .map(|p| p.sku_id.as_str()),
            Some("d2")
        );

        assert!(rt.state.handle_shop_grid_key(
            &rune::KeyEvent {
                key: rune::Key::Escape,
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert!(rt.state.discord.admin.shop_selected.is_none());

        rt.state
            .apply_gamepad_action(crate::gamepad::GamepadAction::Left, &mut tx);
        assert_eq!(
            rt.state.discord.admin.shop_focused_card.as_deref(),
            Some("dc-shop-card-d1")
        );
        rt.state
            .apply_gamepad_action(crate::gamepad::GamepadAction::Confirm, &mut tx);
        assert_eq!(
            rt.state
                .discord
                .admin
                .shop_selected
                .as_ref()
                .map(|p| p.sku_id.as_str()),
            Some("d1")
        );
    }

    #[test]
    fn shop_reduce_motion_window_focus_try_on_and_video_cap() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.chrome.window_focused = true;
        s.room = crate::state::Room::Discord;
        s.discord.shop_open = true;
        s.discord.home.me = Some(exo_rpc::DiscordMe {
            id: "me-1".into(),
            name: "Nova".into(),
            status: Some("online".into()),
            ..Default::default()
        });

        let dec = DiscordShopProduct {
            sku_id: "prod-dec".into(),
            name: "Aurora Ring".into(),
            kind: 0,
            items: vec![DiscordShopItem {
                kind: 0,
                sku_id: "item-dec".into(),
                asset: Some("a_aurora".into()),
                ..Default::default()
            }],
            ..Default::default()
        };

        let mut tx = rune::Tx::default();
        s.open_shop_product(dec.clone());
        s.try_on_shop_product(&dec, &mut tx);
        assert!(shop_try_on_active(&s));
        let look = effective_me_look(&s).expect("try-on look");
        assert_eq!(
            look.decoration.as_ref().map(|d| d.asset.as_str()),
            Some("a_aurora")
        );
        assert!(
            s.discord
                .home
                .me
                .as_ref()
                .and_then(|m| m.look.as_ref())
                .is_none(),
            "try-on must never mutate account me.look"
        );
        assert!(s.discord.admin.has_active_shop_timers());

        let expires = s
            .discord
            .admin
            .shop_try_on
            .as_ref()
            .expect("try-on")
            .expires_at;
        assert!(s.tick_discord_shop(expires + 0.1, &mut tx));
        assert!(!shop_try_on_active(&s));
        assert!(effective_me_look(&s).is_none());

        s.discord.settings_ext.reduce_motion = true;
        s.open_shop_product(dec.clone());
        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| el().w_full().h_full().child(shop_product_modal(st)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.find("dc-shop-dlg-play").is_some(),
            "Reduce motion must show explicit Play button in detail sheet"
        );
        assert!(!rt.state.discord.admin.shop_detail_playing);

        rt.state.discord.admin.shop_effect_active_sku = Some("eff-1".into());
        rt.state.discord.admin.shop_effect_clock_ms = 540.0;
        rt.state.set_window_focused(false);
        assert!(rt.state.discord.admin.shop_effect_active_sku.is_none());
        assert_eq!(rt.state.discord.admin.shop_effect_clock_ms, 0.0);

        let mut pool = ShopAnimPool::default();
        for i in 0..5usize {
            let _ = pool.acquire_video(
                &format!("slot-{i}"),
                &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{i}/video"),
                None,
            );
            assert!(
                pool.players.len() <= MAX_SHOP_VIDEO_PLAYERS,
                "video pool must stay capped at MAX_SHOP_VIDEO_PLAYERS"
            );
        }
        assert!(pool.pause_all());
        assert_eq!(pool.active_count(), 0);
    }

    #[test]
    fn shop_loading_skeleton_empty_search_failed_art_and_collection_actions() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.room = crate::state::Room::Discord;
        s.discord.shop_open = true;
        s.discord.admin.shop_loading = true;

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| el().w_full().h_full().child(shop_view(st, 1.0)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dc-shop-loading").is_some());
        assert!(rt.find("dc-shop-skel-0-0").is_some());

        let owned_dec = DiscordShopProduct {
            sku_id: "owned-1".into(),
            name: "Solar Halo".into(),
            kind: 0,
            items: vec![DiscordShopItem {
                kind: 0,
                sku_id: "item-owned-1".into(),
                asset: Some("a_solar".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        rt.state.discord.admin.shop_loading = false;
        rt.state.discord.admin.shop_owned = vec![owned_dec.clone()];
        rt.state.discord.admin.shop_catalog = Some(DiscordShopCatalog {
            categories: vec![exo_rpc::DiscordShopCategory {
                sku_id: "cat-1".into(),
                name: "Featured".into(),
                products: vec![owned_dec],
                ..Default::default()
            }],
        });
        rt.state.discord.admin.shop_query = TextEdit::new("zzzz-no-match");
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dc-shop-empty-search").is_some());
        assert!(rt.find("dc-shop-clear-search").is_some());

        rt.state.discord.admin.shop_query = TextEdit::default();
        rt.state.discord.admin.shop_tab = ShopTab::Collection;
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dc-shop-col-use-owned-1").is_some());

        rt.state
            .equip_shop_item("decoration", Some("item-owned-1".into()));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dc-shop-col-rm-owned-1").is_some());
        assert!(rt.state.discord.admin.shop_selected.is_none());
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_shop_proof() {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(render_shop_proof_inner)
            .expect("proof thread")
            .join()
            .expect("proof render");
    }

    fn encode_rgba_png(w: u32, h: u32, rgba: Vec<u8>) -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbaImage::from_raw(w, h, rgba).expect("rgba");
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("encode png");
        out
    }

    fn make_demo_avatar_png() -> Vec<u8> {
        let (w, h) = (128u32, 128u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;
        for y in 0..h {
            for x in 0..w {
                let fx = (x as f32 - cx) / cx;
                let fy = (y as f32 - cy) / cy;
                let grad = ((fx * 0.4 + fy * 0.6 + 1.0) * 0.5).clamp(0.0, 1.0);
                let mut r = (28.0 + grad * 46.0) as u8;
                let mut g = (38.0 + grad * 64.0) as u8;
                let mut b = (78.0 + grad * 92.0) as u8;

                let head_d = ((fx).hypot((fy + 0.10) * 1.05)) / 0.42;
                let body_d = ((fx * 0.85).hypot((fy - 0.85) * 1.15)) / 0.62;
                if body_d < 1.0 {
                    r = 46;
                    g = 62;
                    b = 112;
                }
                if head_d < 1.0 {
                    let shade = (1.0 - head_d * 0.22).clamp(0.6, 1.0);
                    r = (232.0 * shade) as u8;
                    g = (202.0 * shade) as u8;
                    b = (188.0 * shade) as u8;
                }
                if fy < -0.14 && head_d < 1.08 {
                    r = 42;
                    g = 50;
                    b = 88;
                }
                if (-0.28..=0.28).contains(&fx) && (-0.18..=-0.02).contains(&fy) {
                    let v = ((fx + 0.28) / 0.56).clamp(0.0, 1.0);
                    r = (76.0 + v * 92.0) as u8;
                    g = (212.0 + v * 36.0) as u8;
                    b = 255;
                }
                let band_d = (fx.hypot(fy + 0.14) - 0.46).abs();
                if band_d < 0.055 && fy < -0.05 {
                    r = 96;
                    g = 128;
                    b = 228;
                }
                let idx = ((y * w + x) * 4) as usize;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            }
        }
        encode_rgba_png(w, h, rgba)
    }

    fn make_demo_banner_png() -> Vec<u8> {
        let (w, h) = (384u32, 160u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let fx = x as f32 / w as f32;
                let fy = y as f32 / h as f32;
                let wave = ((fx * 6.5).sin() * 0.12 + 0.38 - fy).abs();
                let aurora = (1.0 - (wave / 0.24).clamp(0.0, 1.0)).powf(2.0);
                let mut r = (24.0 + fx * 34.0 + aurora * 62.0).min(255.0) as u8;
                let mut g = (30.0 + fy * 28.0 + aurora * 145.0).min(255.0) as u8;
                let mut b = (68.0 + (1.0 - fy) * 58.0 + aurora * 110.0).min(255.0) as u8;
                let ridge = 0.72 + (fx * 9.0).sin() * 0.08 + (fx * 21.0).cos() * 0.04;
                if fy > ridge {
                    r = 16;
                    g = 20;
                    b = 36;
                }
                let idx = ((y * w + x) * 4) as usize;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            }
        }
        encode_rgba_png(w, h, rgba)
    }

    fn draw_decoration_rgba(
        w: u32,
        h: u32,
        c0: [u8; 3],
        c1: [u8; 3],
        phase_rad: f32,
        pulse: f32,
    ) -> Vec<u8> {
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;
        let max_r = w as f32 * 0.48;
        for y in 0..h {
            for x in 0..w {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let d = dx.hypot(dy) / max_r;
                let ang = dy.atan2(dx) + phase_rad;
                let t = (0.5 + 0.5 * ang.sin()).clamp(0.0, 1.0);
                let mut r = (c0[0] as f32 * (1.0 - t) + c1[0] as f32 * t).min(255.0);
                let mut g = (c0[1] as f32 * (1.0 - t) + c1[1] as f32 * t).min(255.0);
                let mut b = (c0[2] as f32 * (1.0 - t) + c1[2] as f32 * t).min(255.0);
                let mut alpha = 0.0_f32;

                let ring_dist = (d - 0.85).abs();
                if ring_dist < 0.095 {
                    let core = (1.0 - ring_dist / 0.095).powf(0.75);
                    alpha = alpha.max(core * 255.0);
                }
                let shimmer = ((ang * 4.0).cos() * 0.5 + 0.5).powf(5.0);
                if (0.76..=0.98).contains(&d) && shimmer > 0.25 {
                    let boost = shimmer * (0.65 + 0.35 * pulse);
                    r = (r + 120.0 * boost).min(255.0);
                    g = (g + 120.0 * boost).min(255.0);
                    b = (b + 120.0 * boost).min(255.0);
                    alpha = alpha.max((boost * 255.0).min(255.0));
                }
                for gi in 0..4 {
                    let ga = phase_rad + gi as f32 * std::f32::consts::FRAC_PI_2 + 0.35;
                    let gx = cx + ga.cos() * max_r * 0.86;
                    let gy = cy + ga.sin() * max_r * 0.86;
                    let gd = (x as f32 - gx).hypot(y as f32 - gy) / (w as f32 * 0.075);
                    if gd < 1.0 {
                        let k = 1.0 - gd;
                        r = (r * (1.0 - k) + 255.0 * k).min(255.0);
                        g = (g * (1.0 - k) + 250.0 * k).min(255.0);
                        b = (b * (1.0 - k) + 235.0 * k).min(255.0);
                        alpha = 255.0;
                    }
                }
                let idx = ((y * w + x) * 4) as usize;
                rgba[idx] = r as u8;
                rgba[idx + 1] = g as u8;
                rgba[idx + 2] = b as u8;
                rgba[idx + 3] = alpha.clamp(0.0, 255.0) as u8;
            }
        }
        rgba
    }

    fn make_animated_decoration_gif(c0: [u8; 3], c1: [u8; 3]) -> Vec<u8> {
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::{Delay, Frame, RgbaImage};
        let mut out = Vec::new();
        {
            let mut enc = GifEncoder::new_with_speed(&mut out, 10);
            enc.set_repeat(Repeat::Infinite).expect("gif repeat");
            for i in 0..6u32 {
                let phase = i as f32 * (std::f32::consts::TAU / 6.0);
                let pulse = if i % 2 == 0 { 0.3 } else { 1.0 };
                let mut rgba = draw_decoration_rgba(240, 240, c0, c1, phase, pulse);
                for px in rgba.as_chunks_mut::<4>().0 {
                    px[3] = if px[3] >= 96 { 255 } else { 0 };
                }
                let img = RgbaImage::from_raw(240, 240, rgba).expect("gif frame");
                let frame = Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(110, 1));
                enc.encode_frame(frame).expect("encode gif frame");
            }
        }
        out
    }

    fn make_shop_proof_png(kind: i32, c0: [u8; 3], c1: [u8; 3]) -> Vec<u8> {
        match kind {
            0 => encode_rgba_png(160, 160, draw_decoration_rgba(160, 160, c0, c1, 0.0, 0.2)),
            1 => {
                let (w, h) = (256u32, 320u32);
                let mut rgba = vec![0u8; (w * h * 4) as usize];
                for y in 0..h {
                    for x in 0..w {
                        let fx = x as f32 / w as f32;
                        let fy = y as f32 / h as f32;
                        let edge = (fx.min(1.0 - fx)).min(fy.min(1.0 - fy));
                        let border_glow = (1.0 - (edge / 0.22).clamp(0.0, 1.0)).powf(1.8);
                        let top_veil = (1.0 - (fy / 0.42).clamp(0.0, 1.0)).powf(2.0) * 0.55;
                        let streak = if (fx * 3.0 + fy * 2.2 - 1.15).abs() < 0.045 {
                            0.45_f32
                        } else {
                            0.0
                        };
                        let t = (fx * 0.55 + fy * 0.45).clamp(0.0, 1.0);
                        let r = (c0[0] as f32 * (1.0 - t) + c1[0] as f32 * t) as u8;
                        let g = (c0[1] as f32 * (1.0 - t) + c1[1] as f32 * t) as u8;
                        let b = (c0[2] as f32 * (1.0 - t) + c1[2] as f32 * t) as u8;
                        let a = ((border_glow * 0.85 + top_veil + streak).clamp(0.0, 0.92) * 255.0)
                            as u8;
                        let idx = ((y * w + x) * 4) as usize;
                        rgba[idx] = r;
                        rgba[idx + 1] = g;
                        rgba[idx + 2] = b;
                        rgba[idx + 3] = a;
                    }
                }
                encode_rgba_png(w, h, rgba)
            }
            _ => {
                let (w, h) = (320u32, 96u32);
                let mut rgba = vec![0u8; (w * h * 4) as usize];
                for y in 0..h {
                    for x in 0..w {
                        let fx = x as f32 / w as f32;
                        let fy = y as f32 / h as f32;
                        let wave1 = ((fx * 7.0 + 0.6).sin() * 0.24 + 0.42 - fy).abs();
                        let wave2 = ((fx * 11.0 - 0.8).cos() * 0.20 + 0.62 - fy).abs();
                        let ribbon = ((1.0 - (wave1 / 0.20).clamp(0.0, 1.0)).powf(1.5)
                            + (1.0 - (wave2 / 0.16).clamp(0.0, 1.0)).powf(1.8))
                        .min(1.0);
                        let right_bias = ((fx - 0.15) / 0.85).clamp(0.0, 1.0);
                        let t = (fx * 0.7 + fy * 0.3).clamp(0.0, 1.0);
                        let r = (c0[0] as f32 * (1.0 - t) + c1[0] as f32 * t) as u8;
                        let g = (c0[1] as f32 * (1.0 - t) + c1[1] as f32 * t) as u8;
                        let b = (c0[2] as f32 * (1.0 - t) + c1[2] as f32 * t) as u8;
                        let a =
                            ((right_bias * (0.45 + 0.55 * ribbon)).clamp(0.0, 0.95) * 255.0) as u8;
                        let idx = ((y * w + x) * 4) as usize;
                        rgba[idx] = r;
                        rgba[idx + 1] = g;
                        rgba[idx + 2] = b;
                        rgba[idx + 3] = a;
                    }
                }
                encode_rgba_png(w, h, rgba)
            }
        }
    }

    fn make_effect_sparkle_layer_png(c0: [u8; 3], c1: [u8; 3]) -> Vec<u8> {
        let (w, h) = (256u32, 320u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let stars: &[(f32, f32, f32)] = &[
            (0.22, 0.18, 0.085),
            (0.78, 0.14, 0.10),
            (0.84, 0.42, 0.075),
            (0.74, 0.76, 0.095),
            (0.28, 0.82, 0.07),
            (0.56, 0.28, 0.065),
        ];
        for y in 0..h {
            for x in 0..w {
                let fx = x as f32 / w as f32;
                let fy = y as f32 / h as f32;
                let mut glow = 0.0_f32;
                for &(sx, sy, sr) in stars {
                    let dx = (fx - sx).abs();
                    let dy = (fy - sy).abs();
                    let cross = ((1.0 - dx / sr).max(0.0) * (1.0 - dy / (sr * 0.22)).max(0.0))
                        .max((1.0 - dy / sr).max(0.0) * (1.0 - dx / (sr * 0.22)).max(0.0));
                    let halo = (1.0 - dx.hypot(dy) / (sr * 0.7)).max(0.0).powf(2.0);
                    glow = glow.max(cross).max(halo);
                }
                let meteor = (1.0 - ((fx * 0.9 - fy * 0.7 + 0.12).abs() / 0.025).clamp(0.0, 1.0))
                    .powf(2.0)
                    * (1.0 - (fy / 0.55).clamp(0.0, 1.0));
                let intensity = (glow + meteor * 0.95).clamp(0.0, 1.0);
                if intensity > 0.02 {
                    let t = (fx * 0.6 + fy * 0.4).clamp(0.0, 1.0);
                    let r = (c0[0] as f32 * (1.0 - t) + c1[0] as f32 * t + 110.0 * intensity)
                        .min(255.0) as u8;
                    let g = (c0[1] as f32 * (1.0 - t) + c1[1] as f32 * t + 110.0 * intensity)
                        .min(255.0) as u8;
                    let b = (c0[2] as f32 * (1.0 - t) + c1[2] as f32 * t + 110.0 * intensity)
                        .min(255.0) as u8;
                    let idx = ((y * w + x) * 4) as usize;
                    rgba[idx] = r;
                    rgba[idx + 1] = g;
                    rgba[idx + 2] = b;
                    rgba[idx + 3] = (intensity * 255.0) as u8;
                }
            }
        }
        encode_rgba_png(w, h, rgba)
    }

    fn render_shop_proof_inner() {
        use exo_rpc::{
            DiscordAccount, DiscordPaymentChoice, DiscordShopCategory, DiscordShopCountryPrices,
            DiscordShopEffectLayer, DiscordShopPrice, DiscordShopPriceEntry, DiscordShopStyles,
            DiscordShopTierPrices,
        };
        use rune::render::{Gpu, Offscreen, Renderer};
        use std::sync::Arc;

        let out_dir =
            std::path::PathBuf::from(std::env::var("EXO_PROOF_DIR").unwrap_or_else(|_| {
                std::env::temp_dir()
                    .join("exo-ui-review")
                    .join("proof-shop-d")
                    .to_string_lossy()
                    .into_owned()
            }));
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let cache_dir =
            std::env::temp_dir().join(format!("exo-ui-shop-proof-d-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let make_price = |reg: i64, nitro: Option<i64>| {
            let mut prices = HashMap::new();
            prices.insert(
                "0".into(),
                DiscordShopTierPrices {
                    country_prices: DiscordShopCountryPrices {
                        country_code: "US".into(),
                        prices: vec![DiscordShopPriceEntry {
                            amount: reg,
                            currency: "usd".into(),
                            exponent: 2,
                        }],
                    },
                },
            );
            if let Some(n) = nitro {
                prices.insert(
                    "2".into(),
                    DiscordShopTierPrices {
                        country_prices: DiscordShopCountryPrices {
                            country_code: "US".into(),
                            prices: vec![DiscordShopPriceEntry {
                                amount: n,
                                currency: "usd".into(),
                                exponent: 2,
                            }],
                        },
                    },
                );
            }
            prices
        };

        let demo_avatar_url = "https://cdn.discordapp.com/avatars/demo-me/avatar.png";
        let demo_banner_url = "https://cdn.discordapp.com/banners/demo-me/banner.png";
        let mut art_map: HashMap<String, Vec<u8>> = HashMap::new();
        art_map.insert(demo_avatar_url.into(), make_demo_avatar_png());
        art_map.insert(demo_banner_url.into(), make_demo_banner_png());

        let eff_l0_url = "https://cdn.discordapp.com/assets/profile_effects/2001_layer0.png";
        let eff_l1_url = "https://cdn.discordapp.com/assets/profile_effects/2001_layer1.png";
        art_map.insert(
            eff_l0_url.into(),
            make_shop_proof_png(1, [132, 120, 255], [244, 130, 224]),
        );
        art_map.insert(
            eff_l1_url.into(),
            make_effect_sparkle_layer_png([160, 214, 255], [255, 176, 244]),
        );

        type StyledItemSpec<'a> = (
            &'a str,
            &'a str,
            &'a str,
            i64,
            Option<i64>,
            [u8; 3],
            [u8; 3],
            Vec<u32>,
            bool,
        );
        type PlateSpec<'a> = (
            &'a str,
            &'a str,
            &'a str,
            &'a str,
            i64,
            Option<i64>,
            [u8; 3],
            [u8; 3],
            bool,
        );

        let dec_specs: &[StyledItemSpec<'_>] = &[
            (
                "1001",
                "Aurora Ring",
                "A swirling aurora halo that frames your avatar.",
                599,
                Some(499),
                [96, 210, 255],
                [172, 112, 255],
                vec![0x1c2c5c, 0x3b1f5b],
                true,
            ),
            (
                "1002",
                "Solar Halo",
                "Warm golden flares orbiting your profile picture.",
                699,
                None,
                [255, 198, 86],
                [244, 96, 128],
                vec![0x4a2614, 0x621c30],
                true,
            ),
            (
                "1003",
                "Cyber Prism",
                "Neon cyan edges with crystalline shimmer.",
                499,
                Some(399),
                [78, 240, 200],
                [72, 136, 255],
                vec![0x12383e, 0x182552],
                true,
            ),
            (
                "1004",
                "Crimson Crest",
                "A crimson crest that lights up on hover.",
                799,
                None,
                [240, 88, 104],
                [255, 168, 92],
                vec![0x4a1624, 0x3e2414],
                false,
            ),
        ];

        let mut dec_prods = Vec::new();
        for &(sku, name, summary, reg, nitro, c0, c1, ref bg, has_art) in dec_specs {
            let prod = DiscordShopProduct {
                sku_id: format!("prod-{sku}"),
                name: name.into(),
                summary: Some(summary.into()),
                kind: 0,
                prices: make_price(reg, nitro),
                items: vec![DiscordShopItem {
                    kind: 0,
                    sku_id: sku.into(),
                    asset: Some(format!("a_{sku}")),
                    ..Default::default()
                }],
                styles: Some(DiscordShopStyles {
                    background_colors: bg.clone(),
                }),
                ..Default::default()
            };
            if has_art {
                let still_png = make_shop_proof_png(0, c0, c1);
                let anim_gif = make_animated_decoration_gif(c0, c1);
                for u in shop_item_static_candidates(&prod.items[0], &prod.sku_id) {
                    art_map.insert(u, still_png.clone());
                }
                for u in shop_item_animated_image_candidates(&prod.items[0], &prod.sku_id) {
                    art_map.insert(u, anim_gif.clone());
                }
            }
            dec_prods.push(prod);
        }

        let eff_specs: &[StyledItemSpec<'_>] = &[
            (
                "2001",
                "Starlight Veil",
                "Drifting constellations and shooting stars across your profile card.",
                999,
                Some(799),
                [132, 120, 255],
                [244, 130, 224],
                vec![0x241a52, 0x4b1d4a],
                true,
            ),
            (
                "2002",
                "Emerald Drift",
                "Northern lights cascading softly over your banner.",
                899,
                None,
                [64, 214, 152],
                [44, 152, 232],
                vec![0x123b2c, 0x162f4a],
                true,
            ),
            (
                "2003",
                "Ember Spark",
                "Rising warm embers along your profile edges.",
                799,
                Some(649),
                [255, 136, 68],
                [230, 68, 110],
                vec![0x481e12, 0x481428],
                true,
            ),
            (
                "2004",
                "Frost Shimmer",
                "Delicate winter frost along the card frame.",
                699,
                None,
                [142, 218, 255],
                [116, 146, 255],
                vec![0x16304a, 0x1f2252],
                false,
            ),
        ];

        let mut eff_prods = Vec::new();
        for &(sku, name, summary, reg, nitro, c0, c1, ref bg, has_art) in eff_specs {
            let layers = if sku == "2001" {
                vec![
                    DiscordShopEffectLayer {
                        src: eff_l0_url.into(),
                        looping: true,
                        start: 0.0,
                        duration: 3000.0,
                        z_index: 1,
                        ..Default::default()
                    },
                    DiscordShopEffectLayer {
                        src: eff_l1_url.into(),
                        looping: true,
                        start: 120.0,
                        duration: 2400.0,
                        z_index: 2,
                        ..Default::default()
                    },
                ]
            } else {
                Vec::new()
            };
            let prod = DiscordShopProduct {
                sku_id: format!("prod-{sku}"),
                name: name.into(),
                summary: Some(summary.into()),
                kind: 1,
                prices: make_price(reg, nitro),
                items: vec![DiscordShopItem {
                    kind: 1,
                    sku_id: sku.into(),
                    reduced_motion_src: Some(format!(
                        "https://cdn.discordapp.com/assets/profile_effects/{sku}.png"
                    )),
                    effects: layers,
                    ..Default::default()
                }],
                styles: Some(DiscordShopStyles {
                    background_colors: bg.clone(),
                }),
                ..Default::default()
            };
            if has_art {
                let png = make_shop_proof_png(1, c0, c1);
                for u in shop_item_static_candidates(&prod.items[0], &prod.sku_id) {
                    art_map.insert(u, png.clone());
                }
            }
            eff_prods.push(prod);
        }

        let plate_specs: &[PlateSpec<'_>] = &[
            (
                "3001",
                "Ocean Horizon",
                "Cool ocean waves behind your name in member lists.",
                "sky",
                499,
                None,
                [48, 168, 240],
                [92, 226, 210],
                true,
            ),
            (
                "3002",
                "Velvet Berry",
                "Plum ribbons sweeping smoothly behind your row.",
                "berry",
                599,
                Some(479),
                [196, 86, 224],
                [240, 108, 164],
                true,
            ),
            (
                "3003",
                "Forest Canopy",
                "Sunlit emerald foliage along your member row.",
                "forest",
                499,
                None,
                [76, 196, 112],
                [164, 218, 86],
                true,
            ),
            (
                "3004",
                "Mist Drift",
                "Soft indigo mist along your member row.",
                "cobalt",
                599,
                None,
                [64, 114, 255],
                [136, 98, 255],
                false,
            ),
        ];

        let mut plate_prods = Vec::new();
        for &(sku, name, summary, pal, reg, nitro, c0, c1, has_art) in plate_specs {
            let prod = DiscordShopProduct {
                sku_id: format!("prod-{sku}"),
                name: name.into(),
                summary: Some(summary.into()),
                kind: 2,
                prices: make_price(reg, nitro),
                items: vec![DiscordShopItem {
                    kind: 2,
                    sku_id: sku.into(),
                    asset: Some(format!("nameplates/{sku}/")),
                    palette: Some(pal.into()),
                    ..Default::default()
                }],
                ..Default::default()
            };
            if has_art {
                let png = make_shop_proof_png(2, c0, c1);
                for u in shop_item_static_candidates(&prod.items[0], &prod.sku_id) {
                    art_map.insert(u, png.clone());
                }
            }
            plate_prods.push(prod);
        }

        let bundle_celestial = DiscordShopProduct {
            sku_id: "prod-bundle-celestial".into(),
            name: "Celestial Set".into(),
            summary: Some(
                "Pair the Aurora Ring decoration with the Starlight Veil profile effect.".into(),
            ),
            kind: 1000,
            prices: make_price(1199, Some(999)),
            bundled_products: vec![dec_prods[0].clone(), eff_prods[0].clone()],
            styles: Some(DiscordShopStyles {
                background_colors: vec![0x201d54, 0x451c52],
            }),
            ..Default::default()
        };
        let bundle_horizon = DiscordShopProduct {
            sku_id: "prod-bundle-horizon".into(),
            name: "Horizon Duo".into(),
            summary: Some(
                "Match the Cyber Prism decoration with the Ocean Horizon nameplate.".into(),
            ),
            kind: 1000,
            prices: make_price(899, Some(749)),
            bundled_products: vec![dec_prods[2].clone(), plate_prods[0].clone()],
            styles: Some(DiscordShopStyles {
                background_colors: vec![0x133344, 0x1a2850],
            }),
            ..Default::default()
        };

        let art_map = Arc::new(art_map);
        let featured_cat = DiscordShopCategory {
            sku_id: "cat-celestial".into(),
            name: "Celestial collection".into(),
            summary: Some(
                "Preview every decoration, effect, and nameplate live on your profile.".into(),
            ),
            products: vec![
                bundle_celestial.clone(),
                bundle_horizon.clone(),
                dec_prods[0].clone(),
                dec_prods[1].clone(),
                dec_prods[2].clone(),
                dec_prods[3].clone(),
                eff_prods[0].clone(),
                eff_prods[1].clone(),
                eff_prods[2].clone(),
                eff_prods[3].clone(),
                plate_prods[0].clone(),
                plate_prods[1].clone(),
                plate_prods[2].clone(),
                plate_prods[3].clone(),
            ],
            ..Default::default()
        };
        let failed_only_cat = DiscordShopCategory {
            sku_id: "cat-failed".into(),
            name: "Art unavailable preview".into(),
            summary: Some(
                "Each item falls back cleanly onto your identity when art fails to load.".into(),
            ),
            products: vec![
                dec_prods[3].clone(),
                eff_prods[3].clone(),
                plate_prods[3].clone(),
            ],
            ..Default::default()
        };

        let base_state = |w: f32, h: f32| {
            let mut s = AppState::with_demo_games();
            s.remote_cache_dir = Some(cache_dir.clone());
            s.install_waker(Arc::new(|| {}));
            s.chrome.top_bar_width = w;
            s.chrome.window_height = h;
            s.chrome.window_focused = true;
            s.room = crate::state::Room::Discord;
            s.discord.status.signed_in = true;
            s.discord.status.state = "connected".into();
            s.discord.shop_open = true;
            s.discord.home.me = Some(exo_rpc::DiscordMe {
                id: "demo-me".into(),
                name: "Nova".into(),
                avatar: Some(demo_avatar_url.into()),
                status: Some("online".into()),
                ..Default::default()
            });
            s.discord.settings_ext.account = Some(DiscordAccount {
                id: "demo-me".into(),
                username: Some("novaplay".into()),
                global_name: Some("Nova".into()),
                avatar: Some(demo_avatar_url.into()),
                bio: "Building shaders & playing co-op".into(),
                accent_color: Some(0x3a4d8f),
                banner: Some(demo_banner_url.into()),
                premium: true,
                ..Default::default()
            });
            s.discord.admin.shop_owned = vec![
                dec_prods[1].clone(),
                eff_prods[1].clone(),
                plate_prods[0].clone(),
            ];
            s.discord.admin.shop_worn_decoration = Some("1002".into());
            s.discord.admin.shop_payments = vec![DiscordPaymentChoice {
                id: "pay-1".into(),
                label: "Visa •••• 4242".into(),
                default: true,
                usable: true,
                ..Default::default()
            }];
            s.discord.admin.shop_selected_payment = Some("pay-1".into());
            s.discord.admin.shop_catalog = Some(DiscordShopCatalog {
                categories: vec![featured_cat.clone()],
            });
            let map_cb = Arc::clone(&art_map);
            s.test_remote_fetcher = Some(Arc::new(move |url, dir| {
                let bytes = map_cb.get(url)?;
                let path = exo_rpc::remote_art::cache_path_for(dir, url);
                std::fs::write(&path, bytes).ok()?;
                Some(path)
            }));
            s
        };

        let render_shot = |renderer: &mut Renderer,
                           state: AppState,
                           w: u32,
                           h: u32,
                           frames: usize,
                           filename: &str|
         -> Vec<u8> {
            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = rune::Runtime::with_text(
                state,
                crate::shell::view,
                (w as f32, h as f32),
                rune::Env::new(true, 1.0),
                text_sys,
            );
            rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| {
                let notices = st.sync_and_tick_notices(now, tx);
                let art = st.tick_art(now, tx);
                notices || art
            });
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            for _ in 0..frames {
                rt.frame(1.0 / 60.0);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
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
            let path = out_dir.join(filename);
            image::save_buffer(&path, &pixels, w, h, image::ColorType::Rgba8)
                .expect("save shop proof png");
            eprintln!("SHOP_PROOF {}", path.display());
            pixels
        };

        for (tag, (w, h)) in [
            ("1920x1080", (1920u32, 1080u32)),
            ("1280x800", (1280u32, 800u32)),
        ] {
            let wf = w as f32;
            let hf = h as f32;

            render_shot(
                &mut renderer,
                base_state(wf, hf),
                w,
                h,
                32,
                &format!("shop-featured-{tag}.png"),
            );

            let mut s_dec = base_state(wf, hf);
            s_dec.discord.admin.shop_tab = ShopTab::Decoration;
            render_shot(
                &mut renderer,
                s_dec,
                w,
                h,
                32,
                &format!("shop-tab-decorations-{tag}.png"),
            );

            let mut s_eff = base_state(wf, hf);
            s_eff.discord.admin.shop_tab = ShopTab::Effect;
            let eff_rest_px = render_shot(
                &mut renderer,
                s_eff,
                w,
                h,
                32,
                &format!("shop-tab-effects-{tag}.png"),
            );

            let mut s_plate = base_state(wf, hf);
            s_plate.discord.admin.shop_tab = ShopTab::Nameplate;
            render_shot(
                &mut renderer,
                s_plate,
                w,
                h,
                32,
                &format!("shop-tab-nameplates-{tag}.png"),
            );

            let mut s_col = base_state(wf, hf);
            s_col.discord.admin.shop_tab = ShopTab::Collection;
            render_shot(
                &mut renderer,
                s_col,
                w,
                h,
                32,
                &format!("shop-tab-collection-{tag}.png"),
            );

            let mut s_hover = base_state(wf, hf);
            s_hover.discord.admin.shop_tab = ShopTab::Effect;
            s_hover.discord.admin.shop_hovered_card = Some("dc-shop-card-prod-2001".into());
            let eff_anim_px = render_shot(
                &mut renderer,
                s_hover,
                w,
                h,
                40,
                &format!("shop-hovered-anim-{tag}.png"),
            );
            assert_ne!(
                eff_rest_px, eff_anim_px,
                "hovered effect card must render distinct mid-animation pixels ({tag})"
            );

            let mut s_dlg_dec = base_state(wf, hf);
            s_dlg_dec.open_shop_product(dec_prods[0].clone());
            s_dlg_dec.discord.admin.shop_price = Some(DiscordShopPrice {
                amount: Some(499),
                currency: Some("usd".into()),
                ..Default::default()
            });
            let mut tx = rune::Tx::default();
            s_dlg_dec.try_on_shop_product(&dec_prods[0], &mut tx);
            render_shot(
                &mut renderer,
                s_dlg_dec,
                w,
                h,
                36,
                &format!("shop-sheet-decoration-{tag}.png"),
            );

            let mut s_dlg_eff = base_state(wf, hf);
            s_dlg_eff.open_shop_product(eff_prods[0].clone());
            s_dlg_eff.discord.admin.shop_price = Some(DiscordShopPrice {
                amount: Some(799),
                currency: Some("usd".into()),
                ..Default::default()
            });
            render_shot(
                &mut renderer,
                s_dlg_eff,
                w,
                h,
                40,
                &format!("shop-sheet-effect-{tag}.png"),
            );

            let mut s_dlg_plate = base_state(wf, hf);
            s_dlg_plate.open_shop_product(plate_prods[1].clone());
            s_dlg_plate.discord.admin.shop_price = Some(DiscordShopPrice {
                amount: Some(479),
                currency: Some("usd".into()),
                ..Default::default()
            });
            render_shot(
                &mut renderer,
                s_dlg_plate,
                w,
                h,
                32,
                &format!("shop-sheet-nameplate-{tag}.png"),
            );

            let mut s_dlg_bundle = base_state(wf, hf);
            s_dlg_bundle.open_shop_product(bundle_celestial.clone());
            s_dlg_bundle.discord.admin.shop_price = Some(DiscordShopPrice {
                amount: Some(999),
                currency: Some("usd".into()),
                ..Default::default()
            });
            render_shot(
                &mut renderer,
                s_dlg_bundle,
                w,
                h,
                40,
                &format!("shop-sheet-bundle-{tag}.png"),
            );

            let mut s_load = base_state(wf, hf);
            s_load.discord.admin.shop_catalog = None;
            s_load.discord.admin.shop_owned.clear();
            s_load.discord.admin.shop_loading = true;
            render_shot(
                &mut renderer,
                s_load,
                w,
                h,
                16,
                &format!("shop-loading-{tag}.png"),
            );

            let mut s_fail = base_state(wf, hf);
            s_fail.discord.admin.shop_catalog = Some(DiscordShopCatalog {
                categories: vec![failed_only_cat.clone()],
            });
            s_fail.discord.admin.shop_owned.clear();
            render_shot(
                &mut renderer,
                s_fail,
                w,
                h,
                32,
                &format!("shop-failed-art-{tag}.png"),
            );
        }
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn channel_settings_nav_matches_the_server_sheet() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.admin.channel_settings_id = Some("ch-1".into());
        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| el().w_full().h_full().child(channel_settings_modal(st)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (nav, _) = rt.presented("dc-chset-nav").expect("channel settings nav");
        assert!(
            (nav[2] - 264.0).abs() <= 1.0,
            "the channel settings nav takes the server sheet's 264 px column: {nav:?}"
        );
        let (tab, _) = rt.presented("dc-chset-tab-ov").expect("overview tab");
        assert!(
            (tab[3] - DC_NAV_ROW_H).abs() <= 1.0,
            "nav rows keep the sheet's 36 px height: {tab:?}"
        );
    }

    #[test]
    fn delete_confirmations_mount_danger_buttons() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.admin.channel_settings_id = Some("ch-1".into());
        s.discord.admin.ch_name = TextEdit::new("general");
        s.discord.admin.ch_delete_confirm = true;

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| el().w_full().h_full().child(channel_settings_modal(st)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dc-chdel-yes").is_some());

        let mut s2 = AppState::default();
        s2.chrome.top_bar_width = 1280.0;
        s2.chrome.window_height = 800.0;
        s2.discord.admin.server_settings_guild_id = Some("g-1".into());
        s2.discord.admin.server_settings_name = "Demo Guild".into();
        s2.discord.admin.server_settings_section = ServerSection::Profile;
        s2.discord.admin.srv_delete_confirm = true;
        s2.discord.channels_by_guild.insert(
            "g-1".into(),
            DiscordChannels {
                moderation: Some(DiscordModeration {
                    owner: true,
                    manage_guild: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        let mut rt2 = rune::Runtime::new(
            s2,
            |st: &AppState, _cx| el().w_full().h_full().child(server_settings_modal(st)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt2.frame(0.0);
        rt2.settle_all();
        rt2.frame(1.0 / 60.0);
        assert!(rt2.find("dc-srv-del-yes").is_some());
    }

    #[test]
    fn shop_hover_animation_stops_on_leave_and_reenter_with_zero_idle_commits() {
        let dir = std::env::temp_dir().join(format!("exo-dc-n2-shop-idle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp shop cache dir");

        let mut gif_bytes = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut gif_bytes);
            let f1 = image::Frame::from_parts(
                image::RgbaImage::from_pixel(32, 32, image::Rgba([220, 60, 80, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(80, 1),
            );
            let f2 = image::Frame::from_parts(
                image::RgbaImage::from_pixel(32, 32, image::Rgba([60, 140, 240, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(80, 1),
            );
            enc.encode_frame(f1).expect("encode gif frame 1");
            enc.encode_frame(f2).expect("encode gif frame 2");
        }

        let static_url = "https://cdn.discordapp.com/avatar-decoration-presets/a_n2ring.png?size=240&passthrough=false";
        let anim_url = "https://cdn.discordapp.com/avatar-decoration-presets/a_n2ring.png?size=240&passthrough=true";
        let eff_layer_url = "https://cdn.discordapp.com/assets/profile_effects/n2_layer.png";
        for u in [static_url, anim_url, eff_layer_url] {
            let p = exo_rpc::remote_art::cache_path_for(&dir, u);
            std::fs::write(&p, &gif_bytes).expect("write cached gif");
        }

        let prod_dec = DiscordShopProduct {
            sku_id: "prod-n2-dec".into(),
            name: "Pulse Ring".into(),
            kind: 0,
            items: vec![DiscordShopItem {
                kind: 0,
                sku_id: "item-n2-dec".into(),
                asset: Some("a_n2ring".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let prod_eff = DiscordShopProduct {
            sku_id: "prod-n2-eff".into(),
            name: "Pulse Veil".into(),
            kind: 1,
            items: vec![DiscordShopItem {
                kind: 1,
                sku_id: "item-n2-eff".into(),
                reduced_motion_src: Some(eff_layer_url.into()),
                effects: vec![DiscordShopEffectLayer {
                    src: eff_layer_url.into(),
                    looping: true,
                    start: 0.0,
                    duration: 1200.0,
                    z_index: 1,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = false;
        s.chrome.window_focused = true;
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.remote_cache_dir = Some(dir.clone());
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.switch_room(Room::Discord);
        s.discord.shop_open = true;
        s.discord.admin.shop_tab = ShopTab::Featured;
        s.discord.admin.shop_catalog = Some(DiscordShopCatalog {
            categories: vec![exo_rpc::DiscordShopCategory {
                name: "Featured".into(),
                products: vec![prod_dec.clone(), prod_eff.clone()],
                ..Default::default()
            }],
        });

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(false);
        let mut clock = 0.0;
        for _ in 0..8 {
            clock += 1.0 / 60.0;
            rt.update_if(|st, tx| st.tick_discord_shop(clock, tx));
            rt.frame(1.0 / 60.0);
        }

        let anim_canonical = exo_rpc::remote_art::canonical_cache_key(anim_url);
        let anim_key = format!("rem:{anim_canonical}@256");
        assert!(
            rt.state
                .images
                .borrow_mut()
                .get(&anim_key, rt.state.image_cache.as_ref())
                .is_none(),
            "at rest Shop must never decode animated asset"
        );

        let (ex, ey) = rt
            .find("dc-shop-card-prod-n2-eff")
            .expect("mounted effect card");
        rt.pointer_move(ex, ey);
        for _ in 0..6 {
            clock += 1.0 / 60.0;
            rt.update_if(|st, tx| st.tick_discord_shop(clock, tx));
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            rt.state.discord.admin.shop_hovered_card.as_deref(),
            Some("dc-shop-card-prod-n2-eff")
        );
        assert!(
            rt.state.discord.admin.shop_effect_active_sku.is_some(),
            "hovering effect card must start effect animation"
        );

        rt.pointer_move(8.0, 8.0);
        let mut last_sec_commits = 0usize;
        for step in 0..300 {
            clock += 1.0 / 60.0;
            let ticked = rt.update_if(|st, tx| st.tick_discord_shop(clock, tx));
            let committed = rt.frame(1.0 / 60.0);
            if step >= 240 && (ticked || committed) {
                last_sec_commits += 1;
            }
        }
        assert!(rt.state.discord.admin.shop_hovered_card.is_none());
        assert!(rt.state.discord.admin.shop_effect_active_sku.is_none());
        assert_eq!(
            rt.state
                .discord
                .admin
                .shop_anim_pool
                .borrow()
                .active_count(),
            0
        );
        assert_eq!(
            last_sec_commits, 0,
            "after pointer leaves shop card, last second of 5s idle must have zero commits"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "after pointer leaves shop card, no pending wake may remain: {:?}",
            rt.wake_deadline()
        );

        rt.pointer_move(ex, ey);
        for _ in 0..4 {
            clock += 1.0 / 60.0;
            rt.update_if(|st, tx| st.tick_discord_shop(clock, tx));
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.discord.admin.shop_hovered_card.is_some());

        rt.pointer_move(8.0, 8.0);
        rt.update(|st, _| st.open_discord_place(crate::discord_state::DiscordPlace::Home));
        rt.frame(1.0 / 60.0);
        rt.update(|st, _| {
            st.discord.shop_open = true;
            st.discord.place = crate::discord_state::DiscordPlace::Home;
        });
        let mut reenter_last_sec_commits = 0usize;
        for step in 0..300 {
            clock += 1.0 / 60.0;
            let ticked = rt.update_if(|st, tx| st.tick_discord_shop(clock, tx));
            let committed = rt.frame(1.0 / 60.0);
            if step >= 240 && (ticked || committed) {
                reenter_last_sec_commits += 1;
            }
        }
        assert!(rt.state.discord.admin.shop_hovered_card.is_none());
        assert!(rt.state.discord.admin.shop_focused_card.is_none());
        assert_eq!(
            reenter_last_sec_commits, 0,
            "after leaving and re-entering Shop, last second of 5s idle must have zero commits"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "after leaving and re-entering Shop, no pending wake may remain"
        );

        let (dx, dy) = rt
            .find("dc-shop-card-prod-n2-dec")
            .expect("mounted dec card");
        rt.pointer_move(dx, dy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.discord.admin.shop_hovered_card.is_some());
        rt.window_focus(false);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.discord.admin.shop_hovered_card.is_none());

        rt.window_focus(true);
        rt.pointer_move(dx, dy);
        rt.frame(1.0 / 60.0);
        rt.update(|st, _| st.open_shop_product(prod_dec.clone()));
        assert!(rt.state.discord.admin.shop_hovered_card.is_none());
        assert!(rt.state.discord.admin.shop_focused_card.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shop_bundle_nameplate_fits_bounds_and_lone_bundle_spans_row() {
        let bundle = DiscordShopProduct {
            sku_id: "prod-lone-bundle".into(),
            name: "Celestial Complete Bundle".into(),
            kind: 1000,
            bundled_products: vec![
                DiscordShopProduct {
                    sku_id: "sub-dec".into(),
                    name: "Aurora Ring".into(),
                    kind: 0,
                    items: vec![DiscordShopItem {
                        kind: 0,
                        sku_id: "sub-dec-i".into(),
                        asset: Some("a_aurora".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                DiscordShopProduct {
                    sku_id: "sub-plate".into(),
                    name: "Ocean Horizon Nameplate".into(),
                    kind: 2,
                    items: vec![DiscordShopItem {
                        kind: 2,
                        sku_id: "sub-plate-i".into(),
                        asset: Some("nameplates/3001/".into()),
                        palette: Some("sky".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                DiscordShopProduct {
                    sku_id: "sub-eff".into(),
                    name: "Starlight Veil".into(),
                    kind: 1,
                    items: vec![DiscordShopItem {
                        kind: 1,
                        sku_id: "sub-eff-i".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.switch_room(Room::Discord);
        s.discord.shop_open = true;
        s.discord.admin.shop_tab = ShopTab::Featured;
        s.discord.admin.shop_catalog = Some(DiscordShopCatalog {
            categories: vec![exo_rpc::DiscordShopCategory {
                name: "Featured".into(),
                products: vec![bundle],
                ..Default::default()
            }],
        });

        let rows = build_shop_virtual_rows(&s.discord.admin, ShopTab::Featured, "", 3);
        let bundle_row = rows.iter().find(|r| {
            matches!(
                r,
                ShopVirtualRow::Cards { items, .. }
                    if items.iter().any(|(_, p)| p.sku_id == "prod-lone-bundle")
            )
        });
        match bundle_row {
            Some(ShopVirtualRow::Cards {
                slot_cols, items, ..
            }) => {
                assert_eq!(items.len(), 1);
                assert_eq!(
                    *slot_cols, 1,
                    "a lone bundle card must span the row (slot_cols=1), not leave an empty half row"
                );
            }
            _ => panic!("expected bundle row"),
        }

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
        let (scroll_r, _) = rt.presented("dc-shop-scroll").expect("shop scroll rect");
        let (card_r, _) = rt
            .presented("dc-shop-card-prod-lone-bundle")
            .expect("lone bundle card rect");
        assert!(
            card_r[2] > scroll_r[2] * 0.85,
            "lone bundle card must span row width: card_w={} scroll_w={}",
            card_r[2],
            scroll_r[2]
        );
    }

    fn test_crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    fn push_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(payload);
        let mut crc_buf = Vec::with_capacity(4 + payload.len());
        crc_buf.extend_from_slice(tag);
        crc_buf.extend_from_slice(payload);
        out.extend_from_slice(&test_crc32(&crc_buf).to_be_bytes());
    }

    fn encode_test_apng(
        w: u32,
        h: u32,
        frames: u32,
        delay_num: u16,
        delay_den: u16,
        seed: u8,
    ) -> Vec<u8> {
        use flate2::{Compression, write::ZlibEncoder};
        use std::io::Write;

        let mut out = Vec::new();
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        push_png_chunk(&mut out, b"IHDR", &ihdr);

        let mut actl = Vec::with_capacity(8);
        actl.extend_from_slice(&frames.to_be_bytes());
        actl.extend_from_slice(&0u32.to_be_bytes());
        push_png_chunk(&mut out, b"acTL", &actl);

        let stride = 1 + (w as usize) * 4;
        let mut raw = vec![0u8; stride * (h as usize)];
        let mut seq = 0u32;
        for f in 0..frames {
            let r = seed.wrapping_add((f * 7) as u8);
            let g = seed.wrapping_mul(3).wrapping_add((f * 11) as u8);
            let b = 200u8.wrapping_sub((f * 5) as u8);
            for y in 0..h as usize {
                let row = y * stride;
                raw[row] = 0;
                for x in 0..w as usize {
                    let off = row + 1 + x * 4;
                    raw[off] = r.wrapping_add((x & 0x1f) as u8);
                    raw[off + 1] = g.wrapping_add((y & 0x1f) as u8);
                    raw[off + 2] = b;
                    raw[off + 3] = 220;
                }
            }
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
            enc.write_all(&raw).expect("zlib write");
            let compressed = enc.finish().expect("zlib finish");

            let mut fctl = Vec::with_capacity(26);
            fctl.extend_from_slice(&seq.to_be_bytes());
            seq += 1;
            fctl.extend_from_slice(&w.to_be_bytes());
            fctl.extend_from_slice(&h.to_be_bytes());
            fctl.extend_from_slice(&0u32.to_be_bytes());
            fctl.extend_from_slice(&0u32.to_be_bytes());
            fctl.extend_from_slice(&delay_num.to_be_bytes());
            fctl.extend_from_slice(&delay_den.to_be_bytes());
            fctl.push(0);
            fctl.push(0);
            push_png_chunk(&mut out, b"fcTL", &fctl);

            if f == 0 {
                push_png_chunk(&mut out, b"IDAT", &compressed);
            } else {
                let mut fdat = Vec::with_capacity(4 + compressed.len());
                fdat.extend_from_slice(&seq.to_be_bytes());
                seq += 1;
                fdat.extend_from_slice(&compressed);
                push_png_chunk(&mut out, b"fdAT", &fdat);
            }
        }
        push_png_chunk(&mut out, b"IEND", &[]);
        out
    }

    #[cfg(windows)]
    fn bench_process_cpu_secs() -> f64 {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut create = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe {
            let _ = GetProcessTimes(
                GetCurrentProcess(),
                &mut create,
                &mut exit,
                &mut kernel,
                &mut user,
            );
        }
        let k = (u64::from(kernel.dwHighDateTime) << 32) | u64::from(kernel.dwLowDateTime);
        let u = (u64::from(user.dwHighDateTime) << 32) | u64::from(user.dwLowDateTime);
        (k.saturating_add(u)) as f64 * 1e-7
    }

    #[cfg(not(windows))]
    fn bench_process_cpu_secs() -> f64 {
        0.0
    }

    #[test]
    #[ignore]
    fn bench_shop_hover_playback_cpu() {
        let dir = std::env::temp_dir().join(format!("exo-dc-shop-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create bench dir");

        let dec_apng = encode_test_apng(320, 320, 60, 1, 60, 40);
        let plate_apng = encode_test_apng(600, 120, 60, 1, 60, 90);
        let eff_layer_1 = encode_test_apng(450, 450, 60, 1, 60, 140);
        let eff_layer_2 = encode_test_apng(450, 450, 60, 1, 60, 190);
        let still_png = encode_test_apng(160, 160, 1, 1, 1, 20);

        let hold_dec_sku = "bench-hold-dec";
        let hold_plate_sku = "bench-hold-plate";
        let bunny_dec_sku = "bench-bunny-dec";
        let bunny_plate_sku = "bench-bunny-plate";
        let bunny_eff_sku = "bench-bunny-eff";
        let eff_url_1 = "https://cdn.discordapp.com/assets/profile_effects/bench_bunny_l1.png";
        let eff_url_2 = "https://cdn.discordapp.com/assets/profile_effects/bench_bunny_l2.png";

        let write_cached = |url: &str, bytes: &[u8]| {
            let p = exo_rpc::remote_art::cache_path_for(&dir, url);
            std::fs::write(&p, bytes).expect("write cached art");
        };
        for sku in [hold_dec_sku, bunny_dec_sku] {
            write_cached(
                &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{sku}/static"),
                &still_png,
            );
            write_cached(
                &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{sku}/animated"),
                &dec_apng,
            );
        }
        for sku in [hold_plate_sku, bunny_plate_sku] {
            write_cached(
                &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{sku}/static"),
                &still_png,
            );
            write_cached(
                &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{sku}/animated"),
                &plate_apng,
            );
        }
        write_cached(
            &format!(
                "https://cdn.discordapp.com/media/v1/collectibles-shop/{bunny_eff_sku}/static"
            ),
            &still_png,
        );
        write_cached(
            &format!(
                "https://cdn.discordapp.com/media/v1/collectibles-shop/{bunny_eff_sku}/animated"
            ),
            &eff_layer_1,
        );
        write_cached(eff_url_1, &eff_layer_1);
        write_cached(eff_url_2, &eff_layer_2);

        let hold_bundle = DiscordShopProduct {
            sku_id: "bench-hold-me".into(),
            name: "Hold Me <3 Bundle".into(),
            kind: 1000,
            bundled_products: vec![
                DiscordShopProduct {
                    sku_id: "bench-hold-dec-p".into(),
                    name: "Hold Me Dec".into(),
                    kind: 0,
                    items: vec![DiscordShopItem {
                        kind: 0,
                        sku_id: hold_dec_sku.into(),
                        asset: Some("a_hold_dec".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                DiscordShopProduct {
                    sku_id: "bench-hold-plate-p".into(),
                    name: "Hold Me Plate".into(),
                    kind: 2,
                    items: vec![DiscordShopItem {
                        kind: 2,
                        sku_id: hold_plate_sku.into(),
                        asset: Some("nameplates/hold/".into()),
                        palette: Some("crimson".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let bunny_bundle = DiscordShopProduct {
            sku_id: "bench-bunny-rawr".into(),
            name: "Bunny Rawr Bundle".into(),
            kind: 1000,
            bundled_products: vec![
                DiscordShopProduct {
                    sku_id: "bench-bunny-dec-p".into(),
                    name: "Bunny Dec".into(),
                    kind: 0,
                    items: vec![DiscordShopItem {
                        kind: 0,
                        sku_id: bunny_dec_sku.into(),
                        asset: Some("a_bunny_dec".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                DiscordShopProduct {
                    sku_id: "bench-bunny-plate-p".into(),
                    name: "Bunny Plate".into(),
                    kind: 2,
                    items: vec![DiscordShopItem {
                        kind: 2,
                        sku_id: bunny_plate_sku.into(),
                        asset: Some("nameplates/bunny/".into()),
                        palette: Some("sky".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                DiscordShopProduct {
                    sku_id: "bench-bunny-eff-p".into(),
                    name: "Bunny Eff".into(),
                    kind: 1,
                    items: vec![DiscordShopItem {
                        kind: 1,
                        sku_id: bunny_eff_sku.into(),
                        effects: vec![
                            DiscordShopEffectLayer {
                                src: eff_url_1.into(),
                                looping: true,
                                start: 0.0,
                                duration: 2000.0,
                                z_index: 1,
                                ..Default::default()
                            },
                            DiscordShopEffectLayer {
                                src: eff_url_2.into(),
                                looping: true,
                                start: 0.0,
                                duration: 2000.0,
                                z_index: 2,
                                ..Default::default()
                            },
                        ],
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let mut categories = Vec::new();
        let mut first_products = vec![hold_bundle, bunny_bundle];
        for i in 0..18 {
            first_products.push(DiscordShopProduct {
                sku_id: format!("bench-cat0-p{i}"),
                name: format!("Catalog Item {i}"),
                kind: 0,
                items: vec![DiscordShopItem {
                    kind: 0,
                    sku_id: format!("bench-cat0-i{i}"),
                    asset: Some(format!("a_cat0_{i}")),
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
        categories.push(exo_rpc::DiscordShopCategory {
            sku_id: "bench-cat-0".into(),
            name: "Featured".into(),
            products: first_products,
            ..Default::default()
        });
        for c in 1..12 {
            let mut prods = Vec::new();
            for i in 0..20 {
                let k = i % 3;
                prods.push(DiscordShopProduct {
                    sku_id: format!("bench-cat{c}-p{i}"),
                    name: format!("Collection {c} Item {i}"),
                    kind: k,
                    items: vec![DiscordShopItem {
                        kind: k,
                        sku_id: format!("bench-cat{c}-i{i}"),
                        asset: Some(format!("a_c{c}_{i}")),
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            }
            categories.push(exo_rpc::DiscordShopCategory {
                sku_id: format!("bench-cat-{c}"),
                name: format!("Category {c}"),
                products: prods,
                ..Default::default()
            });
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
        s.switch_room(Room::Discord);
        s.discord.shop_open = true;
        s.discord.admin.shop_tab = ShopTab::Featured;
        s.discord.admin.shop_catalog = Some(DiscordShopCatalog { categories });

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
        std::thread::sleep(std::time::Duration::from_millis(40));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let _ = draw_gpu(&mut rt, &mut renderer);

        for (label, card_key) in [
            ("Hold Me <3 Bundle", "dc-shop-card-bench-hold-me"),
            ("Bunny Rawr Bundle", "dc-shop-card-bench-bunny-rawr"),
        ] {
            let (cx, cy) = rt.find(card_key).expect("find bundle card");
            let hover_wall_0 = std::time::Instant::now();
            let hover_cpu_0 = bench_process_cpu_secs();
            rt.pointer_move(cx, cy);
            for _ in 0..16 {
                rt.frame(1.0 / 60.0);
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            for _ in 0..20 {
                rt.frame(1.0 / 60.0);
            }
            let _ = draw_gpu(&mut rt, &mut renderer);
            let hover_wall_ms = hover_wall_0.elapsed().as_secs_f64() * 1000.0;
            let hover_cpu_ms = (bench_process_cpu_secs() - hover_cpu_0) * 1000.0;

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
            let cpu_0 = bench_process_cpu_secs();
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
            let mut sync_enc = gpu.device.create_command_encoder(&Default::default());
            target.copy(&mut sync_enc);
            gpu.queue.submit([sync_enc.finish()]);
            let _ = target.read(&gpu.device);
            let wall_ms = wall_0.elapsed().as_secs_f64() * 1000.0;
            let cpu_ms = (bench_process_cpu_secs() - cpu_0) * 1000.0;
            let commits_delta = rt.stats.commits.saturating_sub(commits_before);
            let fps = frames as f64 / 5.0;
            let drawn_fps = drawn_frames as f64 / 5.0;
            let atlas_fps = dirty_atlas_frames as f64 / 5.0;
            let anim_decoded_bytes: usize = rt
                .state
                .discord
                .admin
                .shop_anim_clips
                .borrow()
                .values()
                .map(|slot| match slot {
                    ShopAnimSlot::Ready(c) => c.decoded_bytes,
                    _ => 0,
                })
                .sum();
            let decoded_kib =
                (rt.state.images.borrow().total_bytes() + anim_decoded_bytes) as f64 / 1024.0;
            let upload_mib = (dirty_rows_total as f64 * 1024.0 * 4.0) / (1024.0 * 1024.0);
            println!(
                "BENCH_SHOP [{label}] hover_decode_wall={hover_wall_ms:.2}ms hover_decode_cpu={hover_cpu_ms:.2}ms decoded={decoded_kib:.0}KiB | 5s: wakes={frames} ({fps:.1} fps) drawn={drawn_frames} ({drawn_fps:.1} fps) atlas_uploads={dirty_atlas_frames} ({atlas_fps:.1} fps, {upload_mib:.1}MiB) commits={commits_delta} wall={wall_ms:.2}ms cpu={cpu_ms:.2}ms (rt={rt_ms:.1}ms upload={upload_ms:.1}ms prep={prep_ms:.1}ms draw={draw_ms:.1}ms)"
            );
            rt.pointer_move(8.0, 8.0);
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shop_hover_bundle_with_nameplate_video_and_effect_has_zero_commits_after_first() {
        let dir = std::env::temp_dir().join(format!(
            "exo-dc-shop-hover-zero-commit-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let dec_apng = encode_test_apng(320, 320, 60, 1, 60, 33);
        let plate_apng = encode_test_apng(600, 120, 60, 1, 60, 77);
        let eff_apng = encode_test_apng(450, 450, 60, 1, 60, 121);
        let still_png = encode_test_apng(160, 160, 1, 1, 1, 15);

        let dec_sku = "zc-dec-1";
        let plate_sku = "zc-plate-1";
        let eff_sku = "zc-eff-1";
        let eff_layer_url = "https://cdn.discordapp.com/assets/profile_effects/zc_layer.png";

        let write_cached = |url: &str, bytes: &[u8]| {
            let p = exo_rpc::remote_art::cache_path_for(&dir, url);
            std::fs::write(&p, bytes).expect("write cached art");
        };
        write_cached(
            &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{dec_sku}/static"),
            &still_png,
        );
        write_cached(
            &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{dec_sku}/animated"),
            &dec_apng,
        );
        write_cached(
            &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{plate_sku}/static"),
            &still_png,
        );
        write_cached(
            &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{plate_sku}/animated"),
            &plate_apng,
        );
        write_cached(
            &format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{eff_sku}/static"),
            &still_png,
        );
        write_cached(eff_layer_url, &eff_apng);

        let bundle = DiscordShopProduct {
            sku_id: "zc-bundle-1".into(),
            name: "Bunny Rawr Bundle".into(),
            kind: 1000,
            bundled_products: vec![
                DiscordShopProduct {
                    sku_id: "zc-dec-p".into(),
                    name: "Bunny Dec".into(),
                    kind: 0,
                    items: vec![DiscordShopItem {
                        kind: 0,
                        sku_id: dec_sku.into(),
                        asset: Some("a_zc_dec".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                DiscordShopProduct {
                    sku_id: "zc-plate-p".into(),
                    name: "Bunny Nameplate".into(),
                    kind: 2,
                    items: vec![DiscordShopItem {
                        kind: 2,
                        sku_id: plate_sku.into(),
                        asset: Some("nameplates/zc/".into()),
                        palette: Some("sky".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                DiscordShopProduct {
                    sku_id: "zc-eff-p".into(),
                    name: "Bunny Effect".into(),
                    kind: 1,
                    items: vec![DiscordShopItem {
                        kind: 1,
                        sku_id: eff_sku.into(),
                        effects: vec![DiscordShopEffectLayer {
                            src: eff_layer_url.into(),
                            looping: true,
                            start: 0.0,
                            duration: 2000.0,
                            z_index: 1,
                            ..Default::default()
                        }],
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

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
        s.switch_room(Room::Discord);
        s.discord.shop_open = true;
        s.discord.admin.shop_tab = ShopTab::Featured;
        s.discord.admin.shop_catalog = Some(DiscordShopCatalog {
            categories: vec![exo_rpc::DiscordShopCategory {
                sku_id: "zc-cat".into(),
                name: "Featured".into(),
                products: vec![bundle],
                ..Default::default()
            }],
        });

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1296.0, 808.0),
            rune::Env::new(true, 1.5),
        );
        rt.poll = Some(|st, now, tx| st.tick_art(now, tx));
        rt.set_system_reduced_motion(false);
        for _ in 0..32 {
            rt.frame(1.0 / 60.0);
            rt.state.wait_pending_art();
            rt.frame(0.15);
            if rt.state.art_is_settled() {
                break;
            }
        }
        assert!(
            rt.state.art_is_settled(),
            "pre-hover still images must finish decoding and settling before hover"
        );

        let (cx, cy) = rt
            .find("dc-shop-card-zc-bundle-1")
            .expect("mounted bundle card");
        let commits_before_hover = rt.stats.commits;
        rt.pointer_move(cx, cy);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.stats.commits > commits_before_hover,
            "hovering bundle card must perform the initial commit"
        );
        assert_eq!(
            rt.state.discord.admin.shop_hovered_card.as_deref(),
            Some("dc-shop-card-zc-bundle-1")
        );
        assert_eq!(
            rt.state
                .discord
                .admin
                .shop_anim_pool
                .borrow()
                .active_count(),
            0,
            "nameplate with animated image must stay on ShopAnimPool instead of spawning a video decoder"
        );
        assert!(
            rt.state
                .discord
                .admin
                .shop_anim_pool
                .borrow()
                .has_active_anims(),
            "animated clips must be bound on hover"
        );
        assert_eq!(
            rt.state.discord.admin.shop_effect_active_sku.as_deref(),
            Some(eff_sku)
        );

        let commits_after_first = rt.stats.commits;
        let sim_start = rt.clock;
        let sim_end = sim_start + 5.0;
        let mut frames = 0usize;
        let mut atlas_uploads = 0usize;
        while rt.clock < sim_end {
            let next = rt
                .wake_deadline()
                .map(|d| (d + 1e-6).max(rt.clock + 1.0 / 120.0))
                .unwrap_or(sim_end)
                .min(sim_end);
            let dt = (next - rt.clock).max(1.0 / 120.0);
            let _ = rt.frame(dt);
            if rt.images.pages.iter().any(|p| p.dirty.is_some()) {
                atlas_uploads += 1;
                for p in &mut rt.images.pages {
                    p.dirty = None;
                }
            }
            frames += 1;
            if frames > 1000 {
                break;
            }
        }

        let commits_during_5s = rt.stats.commits.saturating_sub(commits_after_first);
        assert_eq!(
            commits_during_5s, 0,
            "5s of hovered bundle playback with nameplate + profile effect must produce zero view commits after the first"
        );
        assert!(
            frames <= 105,
            "5s playback must be capped at <=20 fps (got {frames} frames = {:.1} fps)",
            frames as f64 / 5.0
        );
        assert!(
            atlas_uploads >= 50 && atlas_uploads <= 105,
            "animated frames must advance cleanly at <=20 fps (got {atlas_uploads} atlas uploads in 5s)"
        );

        {
            let clips = rt.state.discord.admin.shop_anim_clips.borrow();
            assert!(!clips.is_empty());
            for (k, slot) in clips.iter() {
                if let ShopAnimSlot::Ready(clip) = slot {
                    assert!(
                        clip.width <= 240 && clip.height <= 192,
                        "grid hover clip {k} decoded larger than display size: {}x{}",
                        clip.width,
                        clip.height
                    );
                    assert!(
                        clip.frames.len() <= 21,
                        "60fps 1s source clip {k} must be decimated to <=20fps (got {} frames)",
                        clip.frames.len()
                    );
                }
            }
        }

        rt.pointer_move(8.0, 8.0);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.discord.admin.shop_hovered_card.is_none());
        assert!(
            !rt.state
                .discord
                .admin
                .shop_anim_pool
                .borrow()
                .has_active_anims()
        );
        assert!(rt.wake_deadline().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shop_nameplate_falls_back_to_video_only_when_animated_image_fails_and_dedups_static_frames()
    {
        let dir =
            std::env::temp_dir().join(format!("exo-dc-shop-plate-fallback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let still_png = encode_test_apng(160, 160, 1, 1, 1, 15);
        let plate_sku = "fb-plate-1";
        let static_url =
            format!("https://cdn.discordapp.com/media/v1/collectibles-shop/{plate_sku}/static");
        let p = exo_rpc::remote_art::cache_path_for(&dir, &static_url);
        std::fs::write(&p, &still_png).expect("write static png");

        let prod = DiscordShopProduct {
            sku_id: "fb-prod-1".into(),
            name: "Video-Only Nameplate".into(),
            kind: 2,
            items: vec![DiscordShopItem {
                kind: 2,
                sku_id: plate_sku.into(),
                asset: Some("nameplates/fb/".into()),
                palette: Some("sky".into()),
                ..Default::default()
            }],
            ..Default::default()
        };

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = false;
        s.chrome.window_focused = true;
        s.remote_cache_dir = Some(dir.clone());
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.switch_room(Room::Discord);
        s.discord.shop_open = true;
        s.discord.admin.shop_tab = ShopTab::Nameplate;
        s.discord.admin.shop_catalog = Some(DiscordShopCatalog {
            categories: vec![exo_rpc::DiscordShopCategory {
                sku_id: "fb-cat".into(),
                name: "Nameplates".into(),
                products: vec![prod],
                ..Default::default()
            }],
        });

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1296.0, 808.0),
            rune::Env::new(true, 1.5),
        );
        rt.poll = Some(|st, now, tx| st.tick_art(now, tx));
        rt.set_system_reduced_motion(false);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        let (cx, cy) = rt
            .find("dc-shop-card-fb-prod-1")
            .expect("mounted nameplate card");
        rt.pointer_move(cx, cy);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            rt.state
                .discord
                .admin
                .shop_anim_pool
                .borrow()
                .active_count(),
            1,
            "video-only nameplate must fall back to video player when animated image is unavailable"
        );

        let mut dup_bytes = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut dup_bytes);
            enc.set_repeat(image::codecs::gif::Repeat::Infinite)
                .expect("repeat");
            let frame_a = image::RgbaImage::from_pixel(32, 32, image::Rgba([10, 20, 30, 255]));
            let frame_b = image::RgbaImage::from_pixel(32, 32, image::Rgba([200, 180, 40, 255]));
            let delay = image::Delay::from_numer_denom_ms(50, 1);
            for i in 0..6 {
                let buf = if i < 4 {
                    frame_a.clone()
                } else {
                    frame_b.clone()
                };
                enc.encode_frame(image::Frame::from_parts(buf, 0, 0, delay))
                    .expect("encode gif frame");
            }
        }
        let decoded = decode_shop_anim_frames(&dup_bytes, 64, 64).expect("decode dedup gif");
        assert_eq!(
            decoded.frames.len(),
            2,
            "consecutive identical frames must merge into 2 distinct frames"
        );
        assert!(
            (decoded.frames[0].end_secs - 0.20).abs() < 0.02,
            "merged static hold must preserve full duration (got {})",
            decoded.frames[0].end_secs
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shop_classic_layout_shows_owner_avatar_and_custom_status_without_layout_switch() {
        let dir = std::env::temp_dir().join(format!(
            "exo-shop-classic-owner-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let avatar_url =
            "https://cdn.discordapp.com/avatars/77/owner.webp?size=256&quality=lossless"
                .to_string();
        let disk_path = exo_rpc::remote_art::cache_path_for(&dir, &avatar_url);
        let mut png_bytes = Vec::new();
        {
            let img = image::RgbaImage::from_pixel(128, 128, image::Rgba([64, 180, 220, 255]));
            let mut cur = std::io::Cursor::new(&mut png_bytes);
            img.write_to(&mut cur, image::ImageFormat::Png)
                .expect("encode png");
        }
        std::fs::write(&disk_path, &png_bytes).expect("write avatar png");

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.remote_cache_dir = Some(dir.clone());
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.switch_room(Room::Discord);
        s.discord.shop_open = true;
        s.discord.custom_status = Some("Testing Shop status".into());
        s.discord.home.me = Some(exo_rpc::DiscordMe {
            id: "77".into(),
            name: "Erix".into(),
            avatar: Some(avatar_url.clone()),
            status: Some("online".into()),
            look: None,
        });

        let owner = ShopOwnerIdentity::from_state(&s);
        assert_eq!(owner.status_line, "Testing Shop status");
        assert_eq!(owner.avatar_url.as_deref(), Some(avatar_url.as_str()));

        let canonical = exo_rpc::remote_art::canonical_cache_key(&avatar_url);
        s.images
            .borrow_mut()
            .mark_failed(format!("rem-url:{canonical}"), CacheRoom::Discord);

        let av64 = s
            .discord_remote_image_sized(&avatar_url, 64.0, 1.0)
            .expect("64px owner avatar recovers");
        av64.wait().expect("decode 64px");
        let av128 = s
            .discord_remote_image_sized(&avatar_url, 128.0, 1.0)
            .expect("128px owner avatar recovers");
        av128.wait().expect("decode 128px");

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        for step in 0..4 {
            rt.frame(step as f64 / 60.0);
            rt.settle_all();
        }
        assert!(
            rt.state
                .discord_remote_image_sized(&avatar_url, 64.0, 1.0)
                .is_some()
        );
        assert!(
            rt.state
                .discord_remote_image_sized(&avatar_url, 128.0, 1.0)
                .is_some()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
