use crate::state::{AppState, HostStatus, InputMode, NoticeTone, Room};
use crate::store::{
    Price, PriceSize, ShelfKind, ShelfMetrics, ShelfSection, ambient_stage, buy_verb,
    control_ground, cut_to_lines, dedupe_tiles, hero_art, hero_stage, hero_when, identity,
    on_art_notice, shelf_section, text_lines, wishlist_button,
};
use crate::store_engine::ExternalUrlDecision;
use crate::store_media::{
    RemoteImageStatus, ShownMedia, media_strip, media_wait, remote_image_status, trailer_stage,
};
use exo_kit::{
    AmbientHero, BACK_PILL_TOP, Btn, COLUMN_GAP, CONTROL_GAP, FG, Ground, GroundScope, IconBtn,
    MOTION_FLIGHT, MOTION_IN, MOTION_OUT, NAV_PILL_H, PAGE_X, PRIMARY_STORE_PAD_X, RADIUS_SMALL,
    RADIUS_TAG, READ_MAX_W, ROW_GAP, SECTION_GAP, STRIP_GAP, Tone, back_icon_tx, bad, divider,
    fact_row, fg_on_art, fg_on_art_body, fg_secondary, fg_tertiary, good, icon_check,
    icon_chevron_down, icon_chevron_up, icon_close, icon_external, info_chip, meta_spans,
    placeholder_fill, scaled, section, status_dot, type_body, type_control, type_detail,
    type_hero_meta, type_read, type_section, type_title,
};
#[cfg(windows)]
use exo_rpc::{
    ActionResult, METHOD_SHELL_OPEN_URL, METHOD_STORE_GAME, METHOD_STORE_GAME_OFFERS,
    METHOD_STORE_GAME_REVIEWS, METHOD_STORE_OPEN, METHOD_STORE_SEARCH, METHOD_STORE_WISHLIST,
    StoreSearchReply, StoreWishlistReply,
};
use exo_rpc::{
    Game, StoreArt, StoreGame, StoreHome, StoreOffer, StoreOtherOffers, StoreRecentReviews,
    StoreSaleEvent, StoreSpec, StoreTile, remote_art, types::format_cents,
};
use rune::{
    El, Key, Live, LiveText, ScrollPos, SpringPair, SurfaceFit, Transition, Tx, Waker, col, el,
    row, text,
};
#[cfg(windows)]
use serde_json::json;
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

const SEARCH_DEBOUNCE_SECS: f64 = 0.25;
const DONE_FLASH_SECS: f64 = 1.6;
const GAME_KEEP_SECS: f64 = 600.0;
const KEEP_MAX_ENTRIES: usize = 96;
const WARMED_MAX_ENTRIES: usize = 1024;
const WARM_DWELL_SECS: f64 = 0.5;
const HOVER_WARM_SECS: f64 = 0.06;
const WARM_CONCURRENCY: usize = 3;
const VISIBLE_WARM_COUNT: usize = 10;

#[derive(Clone)]
pub struct CachedStoreGame {
    pub at: f64,
    pub game: StoreGame,
}

const SPEC_PARTS: [(&str, &str); 7] = [
    ("OS", "Operating system"),
    ("Processor", "Processor"),
    ("Graphics", "Graphics"),
    ("Memory", "Memory"),
    ("Storage", "Storage"),
    ("DirectX", "DirectX"),
    ("Network", "Network"),
];

#[derive(Clone, Debug)]
pub struct TrailerResume {
    pub app_id: String,
    pub index: usize,
    pub position: f64,
    pub duration: f64,
}

#[derive(Clone, Debug)]
pub struct WishlistToggleError {
    pub tile: StoreTile,
    pub on: bool,
    pub from_page: bool,
    pub message: String,
}

pub(crate) struct WishlistAttempt {
    pub tile: StoreTile,
    pub on: bool,
    pub from_page: bool,
    pub before: Vec<StoreTile>,
    pub was_loaded: bool,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AboutBlock {
    Heading(String),
    Text(String),
    Image(String),
}

pub struct StoreExtraState {
    pub waker: Option<Waker>,
    pub seed: Option<StoreTile>,
    pub from_shelf: Option<String>,
    pub game_error: Option<String>,
    pub game_loading: bool,
    pub recent_reviews: Option<StoreRecentReviews>,
    pub reviews_loading: bool,
    pub reviews_failed: bool,
    pub offers_loading: bool,
    pub offers_failed: bool,
    pub shown_media: Option<ShownMedia>,
    pub trailer_player: Option<rune_media::Player>,
    pub trailer_mf: Option<Box<crate::native_media::NativeMediaSession>>,
    pub trailer_playing: bool,
    pub trailer_muted: bool,
    pub trailer_using_hls_fallback: bool,
    pub trailer_seen_frame: bool,
    pub trailer_known_dur: f64,
    pub trailer_resume: Option<TrailerResume>,
    pub trailer_a11y_sec: Cell<Option<u64>>,
    pub trailer_a11y_last_commit: Cell<f64>,
    pub trailer_time_live: LiveText,
    pub trailer_progress_live: Live<[f32; 4]>,
    pub trailer_track_width: Cell<f32>,
    pub trailer_retry_seq: u64,
    pub lightbox_index: Option<usize>,
    pub lightbox_return_key: Option<String>,
    pub page_needs_focus: bool,
    pub screenshot_retry_seq: u64,
    pub wishlist: Vec<StoreTile>,
    pub wishlist_loaded: bool,
    pub wishlist_busy: bool,
    pub wishlist_load_error: Option<String>,
    pub wishlist_prices_error: Option<String>,
    pub wishlist_toggle_error: Option<WishlistToggleError>,
    pub wishlist_checking: bool,
    pub wishlist_checked_until: f64,
    pub wishlist_seq: u64,
    pub home_error: Option<String>,
    pub home_refreshing: bool,
    pub search_query_sent: String,
    pub search_observed_query: String,
    pub search_pending_query: String,
    pub search_due_at: Option<f64>,
    pub search_error: Option<String>,
    pub search_pending: bool,
    pub see_all: Option<String>,
    pub about_expanded: bool,
    pub media_scroll: Rc<Cell<ScrollPos>>,
    pub media_x: f32,
    pub offer_busy: HashSet<String>,
    pub offer_errors: HashMap<String, String>,
    pub gg_opening: bool,
    pub gg_error: Option<String>,
    pub viewport_width: f32,
    pub last_scale: Cell<f32>,
    pub more_scroll: Rc<Cell<ScrollPos>>,
    pub more_scroll_x: f32,
    pub extra_shelf_scrolls: Vec<Rc<Cell<ScrollPos>>>,
    pub extra_shelf_x: Vec<f32>,
    pub game_cache: HashMap<String, CachedStoreGame>,
    pub game_cache_order: VecDeque<String>,
    pub warmed_ids: HashSet<String>,
    pub warmed_order: VecDeque<String>,
    pub warm_queue: VecDeque<String>,
    pub warm_inflight: HashSet<String>,
    pub room_visible_since: Option<f64>,
    pub hover_warm: Option<(String, f64)>,
    pub native_engine: crate::store_engine::NativeStoreEngineBridge,
}

impl Default for StoreExtraState {
    fn default() -> Self {
        Self {
            waker: None,
            seed: None,
            from_shelf: None,
            game_error: None,
            game_loading: false,
            recent_reviews: None,
            reviews_loading: false,
            reviews_failed: false,
            offers_loading: false,
            offers_failed: false,
            shown_media: None,
            trailer_player: None,
            trailer_mf: None,
            trailer_playing: false,
            trailer_muted: true,
            trailer_using_hls_fallback: false,
            trailer_seen_frame: false,
            trailer_known_dur: 0.0,
            trailer_resume: None,
            trailer_a11y_sec: Cell::new(None),
            trailer_a11y_last_commit: Cell::new(0.0),
            trailer_time_live: LiveText::new("0:00"),
            trailer_progress_live: Live::new([0.0, 0.0, 0.0, 4.0]),
            trailer_track_width: Cell::new(0.0),
            trailer_retry_seq: 0,
            lightbox_index: None,
            lightbox_return_key: None,
            page_needs_focus: false,
            screenshot_retry_seq: 0,
            wishlist: Vec::new(),
            wishlist_loaded: false,
            wishlist_busy: false,
            wishlist_load_error: None,
            wishlist_prices_error: None,
            wishlist_toggle_error: None,
            wishlist_checking: false,
            wishlist_checked_until: 0.0,
            wishlist_seq: 0,
            home_error: None,
            home_refreshing: false,
            search_query_sent: String::new(),
            search_observed_query: String::new(),
            search_pending_query: String::new(),
            search_due_at: None,
            search_error: None,
            search_pending: false,
            see_all: None,
            about_expanded: false,
            media_scroll: Rc::new(Cell::new(ScrollPos::default())),
            media_x: 0.0,
            offer_busy: HashSet::new(),
            offer_errors: HashMap::new(),
            gg_opening: false,
            gg_error: None,
            viewport_width: 0.0,
            last_scale: Cell::new(1.0),
            more_scroll: Rc::new(Cell::new(ScrollPos::default())),
            more_scroll_x: 0.0,
            extra_shelf_scrolls: Vec::new(),
            extra_shelf_x: Vec::new(),
            game_cache: HashMap::new(),
            game_cache_order: VecDeque::new(),
            warmed_ids: HashSet::new(),
            warmed_order: VecDeque::new(),
            warm_queue: VecDeque::new(),
            warm_inflight: HashSet::new(),
            room_visible_since: None,
            hover_warm: None,
            native_engine: crate::store_engine::NativeStoreEngineBridge::default(),
        }
    }
}

pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let max_end = (i + 16).min(bytes.len());
            if let Some(rel) = bytes[i + 1..max_end].iter().position(|&b| b == b';') {
                let entity = &input[i + 1..i + 1 + rel];
                if let Some(decoded) = decode_single_entity(entity) {
                    out.push(decoded);
                    i += rel + 2;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_single_entity(entity: &str) -> Option<char> {
    if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        if hex.is_empty() || hex.len() > 6 {
            return None;
        }
        let cp = u32::from_str_radix(hex, 16).ok()?;
        return (cp > 0).then(|| char::from_u32(cp)).flatten();
    }
    if let Some(dec) = entity.strip_prefix('#') {
        if dec.is_empty() || dec.len() > 7 {
            return None;
        }
        let cp = dec.parse::<u32>().ok()?;
        return (cp > 0).then(|| char::from_u32(cp)).flatten();
    }
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "shy" => Some('\u{00AD}'),
        "ndash" => Some('–'),
        "mdash" => Some('—'),
        "hellip" => Some('…'),
        "trade" => Some('™'),
        "reg" => Some('®'),
        "copy" => Some('©'),
        "lsquo" => Some('‘'),
        "rsquo" => Some('’'),
        "ldquo" => Some('“'),
        "rdquo" => Some('”'),
        _ => None,
    }
}

fn decode_in_place(s: &mut String) {
    if s.contains('&') {
        *s = decode_html_entities(s);
    }
}

fn decode_opt_in_place(opt: &mut Option<String>) {
    if let Some(s) = opt {
        decode_in_place(s);
    }
}

fn decode_vec_in_place(list: &mut [String]) {
    for item in list {
        decode_in_place(item);
    }
}

pub fn sanitize_store_tile(tile: &mut StoreTile) {
    decode_in_place(&mut tile.name);
    decode_opt_in_place(&mut tile.price_text);
    decode_opt_in_place(&mut tile.was_text);
    decode_opt_in_place(&mut tile.review);
    decode_opt_in_place(&mut tile.when);
    decode_vec_in_place(&mut tile.similar_to);
}

pub fn sanitize_store_home(home: &mut StoreHome) {
    for tile in &mut home.hero {
        sanitize_store_tile(tile);
    }
    for shelf in &mut home.shelves {
        decode_in_place(&mut shelf.title);
        for tile in &mut shelf.items {
            sanitize_store_tile(tile);
        }
    }
}

pub fn sanitize_store_offer(offer: &mut StoreOffer) {
    decode_in_place(&mut offer.name);
    decode_opt_in_place(&mut offer.price_text);
    decode_opt_in_place(&mut offer.was_text);
}

pub fn sanitize_store_game(game: &mut StoreGame) {
    decode_in_place(&mut game.name);
    decode_opt_in_place(&mut game.description);
    if let Some(ref mut desc) = game.description {
        *desc = normalize_about_description(desc);
    }
    decode_opt_in_place(&mut game.released);
    decode_vec_in_place(&mut game.developers);
    decode_vec_in_place(&mut game.publishers);
    decode_vec_in_place(&mut game.genres);
    decode_opt_in_place(&mut game.review_word);
    decode_opt_in_place(&mut game.price_text);
    decode_opt_in_place(&mut game.was_text);
    decode_vec_in_place(&mut game.tags);
    decode_opt_in_place(&mut game.drm);
    decode_opt_in_place(&mut game.account);
    decode_vec_in_place(&mut game.languages);
    for offer in &mut game.offers {
        sanitize_store_offer(offer);
    }
    for spec in &mut game.specs {
        decode_in_place(&mut spec.label);
        decode_opt_in_place(&mut spec.minimum);
        decode_opt_in_place(&mut spec.recommended);
        decode_opt_in_place(&mut spec.mine);
    }
}

pub fn sanitize_store_other_offers(offers: &mut StoreOtherOffers) {
    for offer in &mut offers.offers {
        sanitize_store_offer(offer);
    }
}

pub fn sanitize_store_recent_reviews(rev: &mut StoreRecentReviews) {
    decode_opt_in_place(&mut rev.word);
}

pub fn sanitize_store_sale_event(ev: &mut StoreSaleEvent) {
    decode_in_place(&mut ev.name);
    decode_opt_in_place(&mut ev.price);
}

pub fn friendly_store_error(raw: Option<&str>, fallback: &'static str) -> String {
    let Some(msg) = raw.map(str::trim).filter(|m| !m.is_empty()) else {
        return fallback.to_string();
    };
    let lower = msg.to_ascii_lowercase();
    let looks_technical = msg.len() > 140
        || lower.contains("http")
        || lower.contains("0x")
        || lower.contains("json")
        || lower.contains("rpc")
        || lower.contains("pipe")
        || lower.contains("exception")
        || lower.contains("timeout")
        || lower.contains("status ")
        || lower.contains("error:")
        || lower.contains("dns")
        || lower.contains("socket")
        || lower.contains("tls")
        || lower.contains("ssl");
    if looks_technical {
        eprintln!("[exo-ui:store] {msg}");
        fallback.to_string()
    } else {
        msg.replace('\'', "’")
    }
}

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

pub fn title_identity(value: &str) -> String {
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

#[derive(Default)]
pub struct OwnedGameLookup {
    by_steam_id: HashMap<String, usize>,
    by_title: HashMap<String, usize>,
}

impl OwnedGameLookup {
    pub fn build(games: &[Game]) -> Self {
        let mut by_steam_id = HashMap::with_capacity(games.len());
        let mut by_title = HashMap::new();
        for (idx, g) in games.iter().enumerate() {
            if g.is_add_portable {
                continue;
            }
            for inc in &g.includes {
                if let Some(aid) = inc.app_id.as_deref().filter(|s| !s.is_empty()) {
                    by_steam_id.entry(aid.to_string()).or_insert(idx);
                }
            }
            if g.variants.is_empty() {
                if !g.owned && !g.installed {
                    continue;
                }
                if let Some(sid) = g.id.strip_prefix("steam:") {
                    by_steam_id.entry(sid.to_string()).or_insert(idx);
                } else {
                    let key = title_identity(&g.title);
                    if !key.is_empty() {
                        by_title.insert(key, idx);
                    }
                }
            } else {
                for v in &g.variants {
                    if !v.owned && !v.installed && !g.owned && !g.installed {
                        continue;
                    }
                    if let Some(sid) = v.id.strip_prefix("steam:") {
                        by_steam_id.entry(sid.to_string()).or_insert(idx);
                    } else {
                        let key = title_identity(&g.title);
                        if !key.is_empty() {
                            by_title.insert(key, idx);
                        }
                    }
                }
            }
        }
        Self {
            by_steam_id,
            by_title,
        }
    }

    pub fn find<'a>(&self, games: &'a [Game], app_id: &str, title: &str) -> Option<&'a Game> {
        if let Some(&idx) = self.by_steam_id.get(app_id) {
            return games.get(idx);
        }
        if !self.by_title.is_empty() {
            let want = title_identity(title);
            if !want.is_empty()
                && let Some(&idx) = self.by_title.get(&want)
            {
                return games.get(idx);
            }
        }
        None
    }
}

#[cfg(test)]
pub fn find_owned_game<'a>(games: &'a [Game], app_id: &str, title: &str) -> Option<&'a Game> {
    let want_title = title_identity(title);
    let mut title_match: Option<&'a Game> = None;
    for g in games {
        if g.is_add_portable {
            continue;
        }
        if g.includes
            .iter()
            .any(|inc| inc.app_id.as_deref() == Some(app_id))
        {
            return Some(g);
        }
        if g.variants.is_empty() {
            if !g.owned && !g.installed {
                continue;
            }
            if let Some(sid) = g.id.strip_prefix("steam:") {
                if sid == app_id {
                    return Some(g);
                }
            } else if !want_title.is_empty() && title_identity(&g.title) == want_title {
                title_match = Some(g);
            }
        } else {
            for v in &g.variants {
                if !v.owned && !v.installed && !g.owned && !g.installed {
                    continue;
                }
                if let Some(sid) = v.id.strip_prefix("steam:") {
                    if sid == app_id {
                        return Some(g);
                    }
                } else if !want_title.is_empty() && title_identity(&g.title) == want_title {
                    title_match = Some(g);
                }
            }
        }
    }
    title_match
}

pub fn gg_deals_url(title: &str) -> String {
    let clean: String = title
        .chars()
        .filter(|&c| !matches!(c, '™' | '®' | '©'))
        .collect();
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in clean.chars() {
        if matches!(ch, '\'' | '’') {
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        let mut encoded = String::new();
        for b in clean.trim().bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                encoded.push(b as char);
            } else {
                encoded.push_str(&format!("%{b:02X}"));
            }
        }
        format!("https://gg.deals/search/?title={encoded}")
    } else {
        format!("https://gg.deals/game/{slug}/")
    }
}

pub fn format_commas(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

pub fn score_text(word: Option<&str>, percent: Option<i32>, count: u64) -> String {
    let Some(w) = word.filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let base = match percent {
        Some(p) => format!("{w} · {p}%"),
        None => w.to_string(),
    };
    if count > 0 {
        format!("{base} of {}", format_commas(count))
    } else {
        base
    }
}

pub fn controller_text(game: &StoreGame) -> String {
    let support = match game.controller.as_deref() {
        Some("full") => Some("Full"),
        Some("partial") => Some("Partial"),
        _ => None,
    };
    match support {
        None => {
            if game.play_station {
                "PlayStation".into()
            } else {
                String::new()
            }
        }
        Some(sup) => {
            if game.play_station {
                format!("{sup} · Xbox and PlayStation")
            } else {
                format!("{sup} · Xbox")
            }
        }
    }
}

pub fn languages_text(languages: &[String]) -> String {
    if languages.is_empty() {
        return String::new();
    }
    if languages.len() <= 3 {
        languages.join(", ")
    } else {
        format!("{} languages", languages.len())
    }
}

pub fn is_allowed_about_image_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || remote_art::parse_allowed_https(trimmed).is_none()
        || remote_art::is_video_url(trimmed)
    {
        return false;
    }
    let base = trimmed
        .split('?')
        .next()
        .unwrap_or(trimmed)
        .split('#')
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    !base.ends_with(".avif")
}

fn parse_markdown_image_line(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("![")?;
    let (_, after) = rest.split_once("](")?;
    let url = after.strip_suffix(')')?.trim();
    (!url.is_empty()).then_some(url)
}

fn is_short_colon_caption(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && !trimmed.contains('\n')
        && !trimmed.starts_with("• ")
        && trimmed.ends_with(':')
        && trimmed.chars().count() <= 80
}

fn strip_trailing_short_caption(para: &mut String) -> bool {
    if is_short_colon_caption(para) {
        para.clear();
        return true;
    }
    if let Some((head, tail)) = para.rsplit_once('\n')
        && is_short_colon_caption(tail)
    {
        *para = head.trim_end().to_string();
        return true;
    }
    false
}

fn normalize_about_hyphens(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\u{2011}' | '\u{2010}' => out.push('-'),
            '\u{00AD}' => {}
            _ => out.push(ch),
        }
    }
    out
}

pub fn parse_about_blocks(raw: &str) -> Vec<AboutBlock> {
    enum RawItem {
        Heading(String),
        Text(String),
        Image(String),
        DroppedMedia,
    }

    let normalized = normalize_about_hyphens(raw);
    let mut items: Vec<RawItem> = Vec::new();
    let mut para_lines: Vec<String> = Vec::new();
    let mut pending_bullet = false;

    let flush_para = |lines: &mut Vec<String>, out: &mut Vec<RawItem>| {
        if !lines.is_empty() {
            out.push(RawItem::Text(lines.join("\n")));
            lines.clear();
        }
    };

    for raw_line in normalized.replace('\r', "").split('\n') {
        let line = raw_line.trim();
        if line.is_empty() {
            if !pending_bullet {
                flush_para(&mut para_lines, &mut items);
            }
            continue;
        }
        if line == "•" {
            pending_bullet = true;
            continue;
        }
        if let Some(heading) = line.strip_prefix("## ") {
            let trimmed = heading.trim();
            pending_bullet = false;
            flush_para(&mut para_lines, &mut items);
            if !trimmed.is_empty() {
                items.push(RawItem::Heading(trimmed.to_string()));
            }
            continue;
        }
        if let Some(url) = parse_markdown_image_line(line) {
            pending_bullet = false;
            flush_para(&mut para_lines, &mut items);
            if is_allowed_about_image_url(url) {
                items.push(RawItem::Image(url.to_string()));
            } else {
                items.push(RawItem::DroppedMedia);
            }
            continue;
        }
        if pending_bullet {
            pending_bullet = false;
            if let Some(stripped) = line.strip_prefix("• ").or_else(|| line.strip_prefix('•')) {
                para_lines.push(format!("• {}", stripped.trim_start()));
            } else {
                para_lines.push(format!("• {line}"));
            }
            continue;
        }
        if let Some(stripped) = line.strip_prefix('•')
            && !line.starts_with("• ")
        {
            let rest = stripped.trim_start();
            if rest.is_empty() {
                pending_bullet = true;
            } else {
                para_lines.push(format!("• {rest}"));
            }
            continue;
        }
        para_lines.push(line.to_string());
    }
    flush_para(&mut para_lines, &mut items);

    let mut cleaned: Vec<AboutBlock> = Vec::with_capacity(items.len());
    for item in items {
        match item {
            RawItem::Heading(h) => cleaned.push(AboutBlock::Heading(h)),
            RawItem::Text(t) => {
                if t.starts_with("• ")
                    && let Some(AboutBlock::Text(prev)) = cleaned.last_mut()
                    && prev
                        .lines()
                        .last()
                        .is_some_and(|last| last.starts_with("• "))
                {
                    prev.push('\n');
                    prev.push_str(&t);
                } else {
                    cleaned.push(AboutBlock::Text(t));
                }
            }
            RawItem::Image(url) => cleaned.push(AboutBlock::Image(url)),
            RawItem::DroppedMedia => match cleaned.last_mut() {
                Some(AboutBlock::Text(prev)) => {
                    strip_trailing_short_caption(prev);
                    if prev.is_empty() {
                        cleaned.pop();
                    }
                }
                Some(AboutBlock::Heading(prev)) if is_short_colon_caption(prev) => {
                    cleaned.pop();
                }
                _ => {}
            },
        }
    }

    let mut i = cleaned.len();
    while i > 0 {
        i -= 1;
        let caption_text = match cleaned.get(i) {
            Some(AboutBlock::Text(t)) if is_short_colon_caption(t) => Some(t.as_str()),
            Some(AboutBlock::Heading(h)) if is_short_colon_caption(h) => Some(h.as_str()),
            _ => None,
        };
        let drop_caption = if caption_text.is_some() {
            match cleaned.get(i + 1) {
                None => true,
                Some(AboutBlock::Text(next)) => is_short_colon_caption(next),
                Some(AboutBlock::Heading(next)) => is_short_colon_caption(next),
                Some(AboutBlock::Image(_)) => false,
            }
        } else {
            false
        };
        if drop_caption {
            cleaned.remove(i);
        }
    }

    cleaned
}

pub fn normalize_about_description(raw: &str) -> String {
    let blocks = parse_about_blocks(raw);
    let mut parts: Vec<String> = Vec::with_capacity(blocks.len());
    for block in blocks {
        match block {
            AboutBlock::Heading(h) => parts.push(format!("## {h}")),
            AboutBlock::Text(t) => parts.push(t),
            AboutBlock::Image(u) => parts.push(format!("![image]({u})")),
        }
    }
    parts.join("\n\n")
}

pub fn format_sale_notice(ev: &StoreSaleEvent) -> String {
    let price = ev
        .price
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            ev.final_cents
                .filter(|_| ev.currency.as_deref().unwrap_or("USD") == "USD")
                .map(|c| format_cents(c, Some("USD")))
        })
        .unwrap_or_else(|| "a lower price".into());
    format!(
        "{} is on sale on Steam: {price} (-{}%).",
        ev.name, ev.discount
    )
}

pub fn seed_offer(seed: &StoreTile) -> StoreOffer {
    StoreOffer {
        store: "1".into(),
        name: "Steam".into(),
        final_cents: seed.final_cents.or(seed.final_price),
        initial: seed.initial,
        discount: seed.discount,
        currency: seed.currency.clone(),
        price_text: seed.price_text.clone(),
        was_text: seed.was_text.clone(),
        url: format!("https://store.steampowered.com/app/{}", seed.app_id),
    }
}

pub fn more_like_this_items(s: &AppState, active_app_id: &str) -> Vec<StoreTile> {
    let Some(ref home) = s.store_home else {
        return Vec::new();
    };
    if home.shelves.is_empty() {
        return Vec::new();
    }
    let from = s.store_ext.from_shelf.as_deref();
    let mut ordered = Vec::with_capacity(home.shelves.len());
    if let Some(fid) = from
        && let Some(primary) = home.shelves.iter().find(|sh| sh.id == fid)
    {
        ordered.push(primary);
    }
    for sh in &home.shelves {
        if from.is_some_and(|fid| sh.id == fid) {
            continue;
        }
        ordered.push(sh);
    }
    let mut seen = HashSet::new();
    seen.insert(active_app_id.to_string());
    let mut out = Vec::with_capacity(12);
    for sh in ordered {
        for item in &sh.items {
            if !seen.insert(item.app_id.clone()) {
                continue;
            }
            out.push(item.clone());
            if out.len() >= 12 {
                return out;
            }
        }
    }
    out
}

pub fn demo_store_game(
    app_id: &str,
    tile: Option<StoreTile>,
) -> (StoreGame, StoreOtherOffers, StoreRecentReviews) {
    let seed = tile.unwrap_or_else(|| StoreTile {
        app_id: app_id.into(),
        name: format!("Game {app_id}"),
        ..Default::default()
    });
    let price_text = {
        let p = seed.display_price();
        (!p.is_empty()).then_some(p)
    };
    let game = StoreGame {
        ok: true,
        app_id: app_id.into(),
        name: seed.name.clone(),
        description: None,
        header: seed
            .art
            .as_ref()
            .and_then(|a| a.header.clone())
            .or_else(|| Some(StoreArt::steam_url(app_id, "header"))),
        coming_soon: seed.soon,
        released: seed.when.clone(),
        review_word: seed.review.clone(),
        review_percent: seed.review_percent,
        review_count: 0,
        price_text,
        was_text: seed.was_text.clone(),
        discount: seed.discount,
        free: seed.free,
        offers: vec![seed_offer(&seed)],
        media: Vec::new(),
        screenshots: vec![
            StoreArt::steam_url(app_id, "hero"),
            StoreArt::steam_url(app_id, "header"),
        ],
        art: seed.art.clone(),
        ..Default::default()
    };
    (
        game,
        StoreOtherOffers {
            ok: true,
            ..Default::default()
        },
        StoreRecentReviews::default(),
    )
}

fn shelf_can_page_from(
    pos: ScrollPos,
    fallback_x: f32,
    count: usize,
    metrics: ShelfMetrics,
) -> (bool, bool) {
    let current = if pos.max[0] > 0.0 {
        pos.offset[0]
    } else {
        fallback_x
    };
    let can_prev = current > 2.0;
    let can_next = if pos.max[0] > 0.0 {
        current + 2.0 < pos.max[0]
    } else {
        let approx_track = metrics.track_w(count);
        let approx_view = metrics.width.max(320.0);
        approx_track > approx_view + 2.0 && current + 2.0 < approx_track - approx_view
    };
    (can_prev, can_next)
}

fn shelf_next_offset(
    pos: ScrollPos,
    fallback_x: f32,
    dir: f32,
    count: usize,
    metrics: ShelfMetrics,
) -> f32 {
    let viewport = if pos.viewport[0] > 1.0 {
        pos.viewport[0]
    } else {
        metrics.width.max(320.0)
    };
    let max_x = if pos.max[0] > 0.0 {
        pos.max[0]
    } else {
        (metrics.track_w(count) - viewport).max(0.0)
    };
    let cur = if pos.max[0] > 0.0 {
        pos.offset[0]
    } else {
        fallback_x
    };
    (cur + dir * metrics.step()).clamp(0.0, max_x)
}

impl AppState {
    pub fn store_viewport_width(&self) -> f32 {
        if self.store_ext.viewport_width > 1.0 {
            self.store_ext.viewport_width
        } else if self.chrome.top_bar_width > 1.0 {
            self.chrome.top_bar_width
        } else {
            1280.0
        }
    }

    pub fn store_is_wished(&self, app_id: &str, tile_wished: bool) -> bool {
        if self.store_ext.wishlist_loaded {
            self.store_ext.wishlist.iter().any(|w| w.app_id == app_id)
        } else {
            tile_wished
        }
    }

    pub fn store_has_page_open(&self) -> bool {
        self.store_game.is_some() || self.store_ext.seed.is_some()
    }

    pub fn store_shelf_slot(&self, idx: usize) -> Rc<Cell<ScrollPos>> {
        if idx < self.store_shelf_scrolls.len() {
            self.store_shelf_scrolls[idx].clone()
        } else if let Some(slot) = self.store_ext.extra_shelf_scrolls.get(idx - 4) {
            slot.clone()
        } else {
            Rc::new(Cell::new(ScrollPos::default()))
        }
    }

    pub fn store_ensure_shelf_slots(&mut self, count: usize) {
        let extra_needed = count.saturating_sub(4);
        while self.store_ext.extra_shelf_scrolls.len() < extra_needed {
            self.store_ext
                .extra_shelf_scrolls
                .push(Rc::new(Cell::new(ScrollPos::default())));
            self.store_ext.extra_shelf_x.push(0.0);
        }
    }

    pub fn store_any_shelf_can_page(&self, idx: usize, count: usize) -> (bool, bool) {
        let (pos, fallback_x) = if idx < self.store_shelf_scrolls.len() {
            (self.store_shelf_scrolls[idx].get(), self.store_shelf_x[idx])
        } else {
            let extra = idx - 4;
            (
                self.store_ext
                    .extra_shelf_scrolls
                    .get(extra)
                    .map(|c| c.get())
                    .unwrap_or_default(),
                self.store_ext
                    .extra_shelf_x
                    .get(extra)
                    .copied()
                    .unwrap_or(0.0),
            )
        };
        shelf_can_page_from(pos, fallback_x, count, self.store_shelf_metrics(Some(idx)))
    }

    pub fn store_page_any_shelf(&mut self, idx: usize, dir: f32, count: usize, tx: &mut Tx) {
        let metrics = self.store_shelf_metrics(Some(idx));
        let next = if idx < self.store_shelf_scrolls.len() {
            let pos = self.store_shelf_scrolls[idx].get();
            let target = shelf_next_offset(pos, self.store_shelf_x[idx], dir, count, metrics);
            self.store_shelf_x[idx] = target;
            target
        } else {
            self.store_ensure_shelf_slots(idx + 1);
            let slot_idx = idx - 4;
            let pos = self.store_ext.extra_shelf_scrolls[slot_idx].get();
            let target = shelf_next_offset(
                pos,
                self.store_ext.extra_shelf_x[slot_idx],
                dir,
                count,
                metrics,
            );
            self.store_ext.extra_shelf_x[slot_idx] = target;
            target
        };
        let key = format!("store-shelf-track-{idx}");
        if self.settings.reduce_motion {
            tx.scroll_to_instant(key, next, 0.0);
        } else {
            tx.scroll_to_with(key, next, 0.0, MOTION_IN);
        }
    }

    pub fn store_more_can_page(&self, count: usize) -> (bool, bool) {
        shelf_can_page_from(
            self.store_ext.more_scroll.get(),
            self.store_ext.more_scroll_x,
            count,
            self.store_shelf_metrics(None),
        )
    }

    pub fn store_page_more(&mut self, dir: f32, count: usize, tx: &mut Tx) {
        let next = shelf_next_offset(
            self.store_ext.more_scroll.get(),
            self.store_ext.more_scroll_x,
            dir,
            count,
            self.store_shelf_metrics(None),
        );
        self.store_ext.more_scroll_x = next;
        if self.settings.reduce_motion {
            tx.scroll_to_instant("store-shelf-track-more", next, 0.0);
        } else {
            tx.scroll_to_with("store-shelf-track-more", next, 0.0, MOTION_IN);
        }
    }

    pub fn store_media_can_page(&self, count: usize, metrics: ShelfMetrics) -> (bool, bool) {
        shelf_can_page_from(
            self.store_ext.media_scroll.get(),
            self.store_ext.media_x,
            count,
            metrics,
        )
    }

    pub fn store_reveal_media(
        &mut self,
        position: usize,
        count: usize,
        metrics: ShelfMetrics,
        tx: &mut Tx,
    ) {
        let pos = self.store_ext.media_scroll.get();
        let viewport = if pos.viewport[0] > 1.0 {
            pos.viewport[0]
        } else {
            metrics.width
        };
        let current = if pos.max[0] > 0.0 {
            pos.offset[0]
        } else {
            self.store_ext.media_x
        };
        let left = position as f32 * metrics.stride();
        if left >= current - 0.5 && left + metrics.card_w <= current + viewport + 0.5 {
            return;
        }
        let next = left.min((metrics.track_w(count) - metrics.width).max(0.0));
        self.store_ext.media_x = next;
        tx.scroll_to_instant("sg-media-strip", next, 0.0);
    }

    pub fn store_page_media(&mut self, dir: f32, count: usize, metrics: ShelfMetrics, tx: &mut Tx) {
        let next = shelf_next_offset(
            self.store_ext.media_scroll.get(),
            self.store_ext.media_x,
            dir,
            count,
            metrics,
        );
        self.store_ext.media_x = next;
        if self.settings.reduce_motion {
            tx.scroll_to_instant("sg-media-strip", next, 0.0);
        } else {
            tx.scroll_to_with("sg-media-strip", next, 0.0, MOTION_IN);
        }
    }

    pub fn load_store_wishlist(&mut self) {
        if self.status == HostStatus::Standalone {
            if !self.store_ext.wishlist_loaded {
                let items: Vec<StoreTile> = self
                    .store_home
                    .as_ref()
                    .map(|h| {
                        h.shelves
                            .iter()
                            .flat_map(|sh| sh.items.iter())
                            .filter(|t| t.wished)
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                self.store_ext.wishlist = items;
                self.store_ext.wishlist_loaded = true;
                self.store_ext.wishlist_load_error = None;
            }
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, StoreWishlistReply>(
                METHOD_STORE_WISHLIST,
                &json!({ "action": "get" }),
                move |res| {
                    handle.update(move |s, _| s.store_wishlist_reply(res));
                },
            );
        }
    }

    pub fn store_toggle_wishlist(&mut self, tile: StoreTile, on: bool) {
        if self.store_ext.wishlist_busy {
            return;
        }
        let (app_id, name) = (tile.app_id.clone(), tile.name.clone());
        let attempt = self.store_begin_wishlist_toggle(tile, on);

        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            self.store_ext.wishlist_busy = true;
            let action = if on { "add" } else { "remove" };
            rpc.call::<_, StoreWishlistReply>(
                METHOD_STORE_WISHLIST,
                &json!({ "action": action, "appId": app_id, "name": name }),
                move |res| {
                    handle.update(move |s, _| s.store_wishlist_toggle_reply(attempt, res));
                },
            );
        }
    }

    pub(crate) fn store_begin_wishlist_toggle(
        &mut self,
        tile: StoreTile,
        on: bool,
    ) -> WishlistAttempt {
        self.store_ext.wishlist_seq = self.store_ext.wishlist_seq.wrapping_add(1);
        let attempt = WishlistAttempt {
            tile: tile.clone(),
            on,
            from_page: self.store_has_page_open(),
            before: self.store_ext.wishlist.clone(),
            was_loaded: self.store_ext.wishlist_loaded,
            seq: self.store_ext.wishlist_seq,
        };
        let before = &attempt.before;
        if on {
            let mut next = Vec::with_capacity(before.len() + 1);
            let mut added = tile.clone();
            added.wished = true;
            next.push(added);
            for w in before {
                if w.app_id != tile.app_id {
                    next.push(w.clone());
                }
            }
            self.store_ext.wishlist = next;
        } else {
            self.store_ext.wishlist.retain(|w| w.app_id != tile.app_id);
        }
        self.store_ext.wishlist_loaded = true;
        self.store_clear_toggle_error(&tile.app_id);
        attempt
    }

    pub fn store_check_wishlist_prices(&mut self) {
        if self.store_ext.wishlist_checking {
            return;
        }
        if self.status == HostStatus::Standalone {
            self.store_ext.wishlist_checked_until = self.clock_now() + DONE_FLASH_SECS;
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            self.store_ext.wishlist_checking = true;
            rpc.call::<_, StoreWishlistReply>(
                METHOD_STORE_WISHLIST,
                &json!({ "action": "check" }),
                move |res| {
                    handle.update(move |s, _| s.store_price_check_reply(res));
                },
            );
        }
    }

    pub(crate) fn store_wishlist_reply<E>(&mut self, res: Result<StoreWishlistReply, E>) {
        const FAILED: &str = "Unable to load the wishlist. Try again.";
        match res {
            Ok(mut reply) if reply.message.is_none() => {
                for item in &mut reply.items {
                    sanitize_store_tile(item);
                }
                self.store_ext.wishlist = reply.items;
                self.store_ext.wishlist_loaded = true;
                self.store_ext.wishlist_load_error = None;
            }
            Ok(reply) => {
                self.store_ext.wishlist_load_error =
                    Some(friendly_store_error(reply.message.as_deref(), FAILED));
            }
            Err(_) => self.store_ext.wishlist_load_error = Some(FAILED.into()),
        }
    }

    pub(crate) fn store_price_check_reply<E>(&mut self, res: Result<StoreWishlistReply, E>) {
        const FAILED: &str = "Prices couldn’t be checked. Try again.";
        self.store_ext.wishlist_checking = false;
        match res {
            Ok(mut reply) => {
                if let Some(msg) = reply.message {
                    self.store_ext.wishlist_prices_error =
                        Some(friendly_store_error(Some(&msg), FAILED));
                    return;
                }
                for item in &mut reply.items {
                    sanitize_store_tile(item);
                }
                self.store_ext.wishlist = reply.items;
                self.store_ext.wishlist_loaded = true;
                self.store_ext.wishlist_load_error = None;
                if reply.ok {
                    self.store_ext.wishlist_prices_error = None;
                    self.store_ext.wishlist_checked_until = self.clock_now() + DONE_FLASH_SECS;
                } else {
                    self.store_ext.wishlist_prices_error = Some(FAILED.into());
                }
            }
            Err(_) => self.store_ext.wishlist_prices_error = Some(FAILED.into()),
        }
    }

    pub(crate) fn store_wishlist_toggle_reply<E>(
        &mut self,
        attempt: WishlistAttempt,
        res: Result<StoreWishlistReply, E>,
    ) {
        const FAILED: &str = "Unable to update the wishlist. Try again.";
        let latest = attempt.seq == self.store_ext.wishlist_seq;
        if latest {
            self.store_ext.wishlist_busy = false;
        }
        let message = match res {
            Ok(mut reply) => match reply.message {
                Some(msg) => friendly_store_error(Some(&msg), FAILED),
                None => {
                    if latest {
                        for item in &mut reply.items {
                            sanitize_store_tile(item);
                        }
                        self.store_ext.wishlist = reply.items;
                        self.store_ext.wishlist_loaded = true;
                        self.store_ext.wishlist_load_error = None;
                        self.store_clear_toggle_error(&attempt.tile.app_id);
                    }
                    return;
                }
            },
            Err(_) => FAILED.into(),
        };
        let app_id = &attempt.tile.app_id;
        let was = attempt.before.iter().position(|w| &w.app_id == app_id);
        self.store_ext.wishlist.retain(|w| &w.app_id != app_id);
        if let Some(pos) = was {
            let at = pos.min(self.store_ext.wishlist.len());
            self.store_ext
                .wishlist
                .insert(at, attempt.before[pos].clone());
        }
        self.store_ext.wishlist_loaded = attempt.was_loaded;
        self.store_ext.wishlist_toggle_error = Some(WishlistToggleError {
            tile: attempt.tile,
            on: attempt.on,
            from_page: attempt.from_page,
            message,
        });
    }

    fn store_clear_toggle_error(&mut self, app_id: &str) {
        if self
            .store_ext
            .wishlist_toggle_error
            .as_ref()
            .is_some_and(|error| error.tile.app_id == app_id)
        {
            self.store_ext.wishlist_toggle_error = None;
        }
    }

    pub fn store_toggle_error(
        &self,
        app_id: &str,
        from_page: bool,
    ) -> Option<&WishlistToggleError> {
        self.store_ext
            .wishlist_toggle_error
            .as_ref()
            .filter(|error| error.from_page == from_page && error.tile.app_id == app_id)
    }

    pub fn store_open_tile_from(
        &mut self,
        mut tile: StoreTile,
        from_shelf: Option<String>,
        flight_id: Option<String>,
        tx: &mut Tx,
    ) {
        sanitize_store_tile(&mut tile);
        self.cover_flight_id = flight_id;
        tx.unclipped_flights();
        self.store_ext.seed = Some(tile.clone());
        self.store_ext.from_shelf = from_shelf;
        self.store_ext.more_scroll_x = 0.0;
        self.store_ext.more_scroll.set(ScrollPos::default());
        self.store_ext.media_x = 0.0;
        self.store_ext.media_scroll.set(ScrollPos::default());
        self.store_ext.offer_busy.clear();
        self.store_ext.offer_errors.clear();
        self.store_ext.gg_opening = false;
        self.store_ext.gg_error = None;
        if self.store_toggle_error(&tile.app_id, true).is_some() {
            self.store_ext.wishlist_toggle_error = None;
        }
        self.open_store_game(&tile.app_id);
        tx.scroll_to("room-store-scroll", 0.0, 0.0);
    }

    pub fn store_load_game_full(&mut self, app_id: &str) {
        self.store_ext.trailer_resume = None;
        self.store_stop_trailer();
        self.store_offers = None;
        self.store_ext.recent_reviews = None;
        self.store_ext.game_error = None;
        self.store_ext.reviews_failed = false;
        self.store_ext.offers_failed = false;
        self.store_ext.about_expanded = false;
        self.store_ext.shown_media = None;
        self.store_ext.lightbox_index = None;
        self.store_ext.lightbox_return_key = None;
        self.store_ext.page_needs_focus = true;
        self.store_ext.offer_busy.clear();
        self.store_ext.offer_errors.clear();
        self.store_ext.gg_opening = false;
        self.store_ext.gg_error = None;
        if self.store_ext.seed.as_ref().map(|t| t.app_id.as_str()) != Some(app_id) {
            let found = self
                .store_home
                .as_ref()
                .and_then(|h| {
                    h.hero
                        .iter()
                        .chain(h.shelves.iter().flat_map(|sh| sh.items.iter()))
                        .find(|t| t.app_id == app_id)
                        .cloned()
                })
                .or_else(|| {
                    self.store_ext
                        .wishlist
                        .iter()
                        .find(|t| t.app_id == app_id)
                        .cloned()
                })
                .or_else(|| {
                    self.store_search_results
                        .as_ref()
                        .and_then(|list| list.iter().find(|t| t.app_id == app_id).cloned())
                });
            self.store_ext.seed = found.or_else(|| {
                Some(StoreTile {
                    app_id: app_id.into(),
                    name: app_id.into(),
                    ..Default::default()
                })
            });
        }

        if self.status == HostStatus::Standalone {
            let seed = self.store_ext.seed.clone();
            let (g, offers, reviews) = demo_store_game(app_id, seed);
            self.store_game = Some(g);
            self.store_offers = Some(offers);
            self.store_ext.recent_reviews = Some(reviews);
            self.store_ext.game_loading = false;
            self.store_ext.offers_loading = false;
            self.store_ext.reviews_loading = false;
            self.store_sync_trailer_for_game();
            return;
        }

        let now = self.clock_now();
        let cached = self.store_peek_cached_game(app_id, now);
        self.store_game = cached.clone();
        self.store_ext.game_loading = cached.is_none();
        self.store_ext.offers_loading = true;
        self.store_ext.reviews_loading = true;
        if cached.is_some() {
            self.store_sync_trailer_for_game();
        }

        #[cfg(windows)]
        {
            if cached.is_none() {
                self.call_host_replaceable(
                    "store.game",
                    METHOD_STORE_GAME,
                    json!({ "appId": app_id }),
                    |s, res: Result<StoreGame, String>| {
                        s.store_ext.game_loading = false;
                        match res {
                            Ok(mut g) if g.ok => {
                                sanitize_store_game(&mut g);
                                let now = s.clock_now();
                                s.store_keep_cached_game(g.clone(), now);
                                s.store_game = Some(g);
                                s.store_ext.game_error = None;
                                s.store_sync_trailer_for_game();
                            }
                            Ok(g) => {
                                s.store_game = None;
                                s.store_ext.game_error = Some(friendly_store_error(
                                    g.message.as_deref(),
                                    "Exo couldn’t reach the store. Try again.",
                                ));
                            }
                            Err(err) => {
                                eprintln!("[exo-ui:store.game] {err}");
                                s.store_game = None;
                                s.store_ext.game_error =
                                    Some("Exo couldn’t reach the store. Try again.".into());
                            }
                        }
                    },
                );
            }

            self.call_host_replaceable(
                "store.gameOffers",
                METHOD_STORE_GAME_OFFERS,
                json!({ "appId": app_id }),
                |s, res: Result<StoreOtherOffers, String>| {
                    s.store_ext.offers_loading = false;
                    if let Ok(mut offers) = res
                        && offers.ok
                    {
                        sanitize_store_other_offers(&mut offers);
                        s.store_ext.offers_failed = false;
                        s.store_offers = Some(offers);
                    } else {
                        s.store_ext.offers_failed = true;
                        s.store_offers = Some(StoreOtherOffers::default());
                    }
                },
            );

            self.call_host_replaceable(
                "store.gameReviews",
                METHOD_STORE_GAME_REVIEWS,
                json!({ "appId": app_id }),
                |s, res: Result<StoreRecentReviews, String>| {
                    s.store_ext.reviews_loading = false;
                    if let Ok(mut rev) = res
                        && rev.ok
                    {
                        sanitize_store_recent_reviews(&mut rev);
                        s.store_ext.reviews_failed = false;
                        s.store_ext.recent_reviews = Some(rev);
                    } else {
                        s.store_ext.reviews_failed = true;
                        s.store_ext.recent_reviews = None;
                    }
                },
            );
        }
    }

    pub fn store_close_game_full(&mut self) {
        #[cfg(windows)]
        {
            self.cancel_inflight("store.game");
            self.cancel_inflight("store.gameOffers");
            self.cancel_inflight("store.gameReviews");
        }
        self.store_ext.trailer_resume = None;
        self.store_stop_trailer();
        self.store_game = None;
        self.store_offers = None;
        self.store_ext.seed = None;
        self.store_ext.from_shelf = None;
        self.store_ext.game_error = None;
        self.store_ext.game_loading = false;
        self.store_ext.recent_reviews = None;
        self.store_ext.reviews_loading = false;
        self.store_ext.reviews_failed = false;
        self.store_ext.offers_loading = false;
        self.store_ext.offers_failed = false;
        self.store_ext.shown_media = None;
        self.store_ext.lightbox_index = None;
        self.store_ext.lightbox_return_key = None;
        self.store_ext.page_needs_focus = false;
        self.store_ext.offer_busy.clear();
        self.store_ext.offer_errors.clear();
        self.store_ext.gg_opening = false;
        self.store_ext.gg_error = None;
    }

    pub fn store_open_offer(&mut self, store_key: String, store_name: String, url: String) {
        if self.store_ext.offer_busy.contains(&store_key) {
            return;
        }
        self.store_ext.offer_errors.remove(&store_key);
        if url.trim().is_empty() {
            return;
        }
        let failed = format!("{store_name}’s page couldn’t be opened. Try again.");
        let decision = match self
            .store_ext
            .native_engine
            .route_offer_url(&store_name, &url)
        {
            Ok(d) => d,
            Err(_) => {
                eprintln!("[exo-ui:store_open_offer] refused: not an allowed https URL");
                self.store_ext.offer_errors.insert(store_key, failed);
                return;
            }
        };
        if self.status == HostStatus::Standalone {
            self.notice = Some(format!("Opening {store_name}…"));
            return;
        }
        match decision {
            ExternalUrlDecision::OpenWebSurface { title, url } => {
                self.open_web_surface(crate::web_host::WebSurfaceKind::StorePage { title, url });
            }
            ExternalUrlDecision::OpenBrowser(target_url) => {
                #[cfg(windows)]
                if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
                    self.store_ext.offer_busy.insert(store_key.clone());
                    rpc.call::<_, ActionResult>(
                        METHOD_STORE_OPEN,
                        &json!({ "url": target_url }),
                        move |res| {
                            handle.update(move |s, _| {
                                s.store_ext.offer_busy.remove(&store_key);
                                match res {
                                    Ok(r) if r.ok => {}
                                    Ok(r) => {
                                        let msg = friendly_store_error(
                                            r.message.as_deref(),
                                            "That store page couldn’t be opened. Try again.",
                                        );
                                        s.store_ext.offer_errors.insert(store_key, msg);
                                    }
                                    Err(err) => {
                                        eprintln!("[exo-ui:store.open] {err}");
                                        s.store_ext.offer_errors.insert(store_key, failed);
                                    }
                                }
                            });
                        },
                    );
                }
                #[cfg(not(windows))]
                let _ = (target_url, failed);
            }
        }
    }

    pub fn store_open_external_url(&mut self, url: String) {
        if self.store_ext.gg_opening {
            return;
        }
        self.store_ext.gg_error = None;
        let valid_url = match self.store_ext.native_engine.validate_external_url(&url) {
            Ok(u) => u,
            Err(_) => {
                eprintln!("[exo-ui:store_open_external_url] refused: not an allowed https URL");
                let msg = "Unable to open that link. Try again.".to_string();
                self.store_ext.gg_error = Some(msg.clone());
                self.notice = Some(msg);
                return;
            }
        };
        if self.status == HostStatus::Standalone {
            self.notice = Some(
                if valid_url.contains("gg.deals") {
                    "Opening GG.deals…"
                } else {
                    "Opening store page…"
                }
                .into(),
            );
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            self.store_ext.gg_opening = true;
            rpc.call::<_, ActionResult>(
                METHOD_SHELL_OPEN_URL,
                &json!({ "url": valid_url }),
                move |res| {
                    handle.update(move |s, _| {
                        s.store_ext.gg_opening = false;
                        match res {
                            Ok(r) if r.ok => {
                                s.store_ext.gg_error = None;
                            }
                            Ok(r) => {
                                let msg = friendly_store_error(
                                    r.message.as_deref(),
                                    "Unable to open that page. Try again.",
                                );
                                s.store_ext.gg_error = Some(msg.clone());
                                s.notice = Some(msg);
                            }
                            Err(err) => {
                                eprintln!("[exo-ui:shell.openUrl] {err}");
                                let msg = "Unable to open that page. Try again.".to_string();
                                s.store_ext.gg_error = Some(msg.clone());
                                s.notice = Some(msg);
                            }
                        }
                    });
                },
            );
        }
    }

    pub fn store_open_owned_in_library(&mut self, game_id: &str, tx: &mut Tx) {
        self.store_close_game_full();
        self.switch_room(Room::Library);
        self.open_game_page_from(game_id, None, tx);
    }

    pub fn store_on_query_edited(&mut self) {
        let q = self.store_query.text.trim().to_string();
        self.store_ext.search_error = None;
        if q.len() < 2 {
            self.store_search_results = None;
            self.store_ext.search_query_sent.clear();
            self.store_ext.search_pending_query.clear();
            self.store_ext.search_due_at = None;
            self.store_ext.search_pending = false;
            return;
        }
        self.store_search_results = None;
        self.store_ext.search_pending_query = q;
        self.store_ext.search_due_at = Some(self.clock_now() + SEARCH_DEBOUNCE_SECS);
        self.store_ext.search_pending = true;
    }

    pub fn store_clear_search(&mut self) {
        self.store_query.text.clear();
        self.store_query.sync_invariants();
        self.store_search_results = None;
        self.store_ext.search_query_sent.clear();
        self.store_ext.search_observed_query.clear();
        self.store_ext.search_pending_query.clear();
        self.store_ext.search_due_at = None;
        self.store_ext.search_error = None;
        self.store_ext.search_pending = false;
    }

    pub fn store_run_search_now(&mut self, query: String) {
        let q = query.trim().to_string();
        if q.len() < 2 {
            self.store_clear_search();
            return;
        }
        self.store_search_results = None;
        self.store_ext.search_due_at = None;
        self.store_ext.search_pending_query = q.clone();
        self.store_ext.search_error = None;
        self.store_ext.search_pending = true;

        if self.status == HostStatus::Standalone {
            let lower = q.to_lowercase();
            let hits: Vec<StoreTile> = self
                .store_home
                .as_ref()
                .map(|h| {
                    h.hero
                        .iter()
                        .chain(h.shelves.iter().flat_map(|sh| sh.items.iter()))
                        .filter(|t| t.name.to_lowercase().contains(&lower))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            self.store_search_results = Some(hits);
            self.store_ext.search_query_sent = q;
            self.store_ext.search_pending = false;
            return;
        }

        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let req_q = q.clone();
            rpc.call::<_, StoreSearchReply>(
                METHOD_STORE_SEARCH,
                &json!({ "query": req_q, "typed": true }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.store_query.text.trim() != req_q {
                            return;
                        }
                        s.store_ext.search_pending = false;
                        match res {
                            Ok(mut reply) if reply.ok => {
                                for item in &mut reply.items {
                                    sanitize_store_tile(item);
                                }
                                s.store_search_results = Some(reply.items);
                                s.store_ext.search_query_sent = req_q;
                                s.store_ext.search_error = None;
                            }
                            Ok(reply) => {
                                s.store_search_results = None;
                                s.store_ext.search_error = Some(friendly_store_error(
                                    reply.message.as_deref(),
                                    "Unable to search the store. Try again.",
                                ));
                            }
                            Err(err) => {
                                eprintln!("[exo-ui:store.search] {err}");
                                s.store_search_results = None;
                                s.store_ext.search_error =
                                    Some("Search couldn’t reach the store. Try again.".into());
                            }
                        }
                    });
                },
            );
        }
    }

    pub fn apply_store_sale(&mut self, mut ev: StoreSaleEvent) {
        sanitize_store_sale_event(&mut ev);
        let msg = format_sale_notice(&ev);
        self.push_notice(msg, NoticeTone::Neutral);
    }

    pub fn store_hero_count(&self) -> usize {
        self.store_home
            .as_ref()
            .map_or(0, |h| dedupe_tiles(&h.hero).len())
    }

    pub fn store_select_hero(&mut self, idx: usize) {
        let count = self.store_hero_count();
        self.store_hero_index = if count > 0 { idx % count } else { idx };
        let app_id = self
            .store_home
            .as_ref()
            .and_then(|h| dedupe_tiles(&h.hero).into_iter().nth(self.store_hero_index))
            .map(|t| t.app_id);
        if let Some(app_id) = app_id {
            let now = self.clock_now();
            self.store_enqueue_warm(app_id, now);
            self.store_pump_warm();
        }
    }

    pub fn store_wake(&self) {
        if let Some(waker) = &self.store_ext.waker {
            waker();
        }
    }

    pub fn warm_store_on_startup(&mut self) {
        if !self.store_loading {
            self.load_store_home(false);
        }
        self.load_store_wishlist();
    }

    fn store_fetch_game_offers_only(&mut self, app_id: &str) {
        if self.status == HostStatus::Standalone {
            if self.store_offers.is_none() {
                self.store_offers = Some(StoreOtherOffers {
                    ok: true,
                    ..Default::default()
                });
            }
            self.store_ext.offers_loading = false;
            return;
        }
        self.store_ext.offers_loading = true;
        #[cfg(windows)]
        self.call_host_replaceable(
            "store.gameOffers",
            METHOD_STORE_GAME_OFFERS,
            json!({ "appId": app_id }),
            |s, res: Result<StoreOtherOffers, String>| {
                s.store_ext.offers_loading = false;
                if let Ok(mut offers) = res
                    && offers.ok
                {
                    sanitize_store_other_offers(&mut offers);
                    s.store_ext.offers_failed = false;
                    s.store_offers = Some(offers);
                } else {
                    s.store_ext.offers_failed = true;
                    s.store_offers = Some(StoreOtherOffers::default());
                }
            },
        );
        #[cfg(not(windows))]
        let _ = app_id;
    }

    fn store_reload_evicted_game(&mut self, app_id: &str) {
        self.store_ext.game_error = None;
        if self.status == HostStatus::Standalone {
            let seed = self.store_ext.seed.clone();
            let (g, offers, reviews) = demo_store_game(app_id, seed);
            self.store_game = Some(g);
            if self.store_offers.is_none() {
                self.store_offers = Some(offers);
            }
            if self.store_ext.recent_reviews.is_none() {
                self.store_ext.recent_reviews = Some(reviews);
            }
            self.store_ext.game_loading = false;
            self.store_ext.offers_loading = false;
            self.store_ext.reviews_loading = false;
            self.store_restore_or_sync_media();
            return;
        }

        let now = self.clock_now();
        let cached = self.store_peek_cached_game(app_id, now);
        self.store_game = cached.clone();
        self.store_ext.game_loading = cached.is_none();
        if cached.is_some() {
            self.store_restore_or_sync_media();
        }

        #[cfg(windows)]
        {
            if cached.is_none() {
                self.call_host_replaceable(
                    "store.game",
                    METHOD_STORE_GAME,
                    json!({ "appId": app_id }),
                    |s, res: Result<StoreGame, String>| {
                        s.store_ext.game_loading = false;
                        match res {
                            Ok(mut g) if g.ok => {
                                sanitize_store_game(&mut g);
                                let now = s.clock_now();
                                s.store_keep_cached_game(g.clone(), now);
                                s.store_game = Some(g);
                                s.store_ext.game_error = None;
                                s.store_restore_or_sync_media();
                            }
                            Ok(g) => {
                                s.store_game = None;
                                s.store_ext.game_error = Some(friendly_store_error(
                                    g.message.as_deref(),
                                    "Exo couldn’t reach the store. Try again.",
                                ));
                            }
                            Err(err) => {
                                eprintln!("[exo-ui:store.game] {err}");
                                s.store_game = None;
                                s.store_ext.game_error =
                                    Some("Exo couldn’t reach the store. Try again.".into());
                            }
                        }
                    },
                );
            }

            if self.store_offers.is_none()
                && !self.store_ext.offers_loading
                && !self.store_ext.offers_failed
            {
                self.store_fetch_game_offers_only(app_id);
            }

            if self.store_ext.recent_reviews.is_none()
                && !self.store_ext.reviews_loading
                && !self.store_ext.reviews_failed
            {
                self.store_ext.reviews_loading = true;
                self.call_host_replaceable(
                    "store.gameReviews",
                    METHOD_STORE_GAME_REVIEWS,
                    json!({ "appId": app_id }),
                    |s, res: Result<StoreRecentReviews, String>| {
                        s.store_ext.reviews_loading = false;
                        if let Ok(mut rev) = res
                            && rev.ok
                        {
                            sanitize_store_recent_reviews(&mut rev);
                            s.store_ext.reviews_failed = false;
                            s.store_ext.recent_reviews = Some(rev);
                        } else {
                            s.store_ext.reviews_failed = true;
                            s.store_ext.recent_reviews = None;
                        }
                    },
                );
            }
        }
    }

    pub fn store_recover_evicted_view(&mut self) -> bool {
        if let Some(app_id) = self.store_ext.seed.as_ref().map(|t| t.app_id.clone()) {
            if self.store_game.is_none()
                && !self.store_ext.game_loading
                && self.store_ext.game_error.is_none()
            {
                self.store_reload_evicted_game(&app_id);
                return true;
            }
            if self.store_game.is_some()
                && self.store_offers.is_none()
                && !self.store_ext.offers_loading
                && !self.store_ext.offers_failed
            {
                self.store_fetch_game_offers_only(&app_id);
                return true;
            }
            return false;
        }
        if self.store_has_page_open() {
            return false;
        }
        let q = self.store_query.text.trim().to_string();
        if q.len() >= 2
            && self.store_search_results.is_none()
            && !self.store_ext.search_pending
            && self.store_ext.search_error.is_none()
            && self.store_ext.search_due_at.is_none()
        {
            self.store_run_search_now(q);
            return true;
        }
        if self.store_home.is_none() && !self.store_loading && self.store_ext.home_error.is_none() {
            self.load_store_home(false);
            return true;
        }
        false
    }

    pub fn store_on_room_enter(&mut self) {
        self.store_ext.room_visible_since = Some(self.clock_now());
        self.store_ext.hover_warm = None;
        let _ = self.store_recover_evicted_view();
        self.store_restore_trailer_on_return();
        self.store_wake();
    }

    pub fn store_on_room_leave(&mut self) {
        if let Some(ref g) = self.store_game
            && let Some(ShownMedia::Trailer(idx)) = self.store_ext.shown_media
        {
            let (cur_time, dur, _, _) = self.store_trailer_snapshot();
            let saved_dur = if dur > 0.0 {
                dur
            } else {
                self.store_ext.trailer_known_dur
            };
            self.store_ext.trailer_resume = Some(TrailerResume {
                app_id: g.app_id.clone(),
                index: idx,
                position: cur_time.max(0.0),
                duration: saved_dur.max(0.0),
            });
        }
        self.store_stop_trailer();
        self.store_ext.room_visible_since = None;
        self.store_ext.hover_warm = None;
    }

    pub fn store_hover_tile(&mut self, app_id: Option<String>) {
        match app_id {
            Some(id) if !id.is_empty() => {
                self.store_ext.hover_warm = Some((id, self.clock_now() + HOVER_WARM_SECS));
                self.store_wake();
            }
            _ => {
                self.store_ext.hover_warm = None;
            }
        }
    }

    pub fn store_peek_cached_game(&self, app_id: &str, now: f64) -> Option<StoreGame> {
        let entry = self.store_ext.game_cache.get(app_id)?;
        if (now - entry.at) < GAME_KEEP_SECS {
            Some(entry.game.clone())
        } else {
            None
        }
    }

    pub fn store_keep_cached_game(&mut self, mut game: StoreGame, now: f64) {
        if !game.ok || game.app_id.is_empty() {
            return;
        }
        sanitize_store_game(&mut game);
        let app_id = game.app_id.clone();
        if !self.store_ext.game_cache.contains_key(&app_id) {
            while self.store_ext.game_cache.len() >= KEEP_MAX_ENTRIES {
                if let Some(oldest) = self.store_ext.game_cache_order.pop_front() {
                    self.store_ext.game_cache.remove(&oldest);
                } else {
                    break;
                }
            }
            self.store_ext.game_cache_order.push_back(app_id.clone());
        }
        self.store_ext
            .game_cache
            .insert(app_id, CachedStoreGame { at: now, game });
    }

    pub fn store_collect_visible_warm_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::with_capacity(VISIBLE_WARM_COUNT);
        let mut push_id = |id: &str| -> bool {
            if out.len() < VISIBLE_WARM_COUNT && !id.is_empty() && seen.insert(id.to_string()) {
                out.push(id.to_string());
            }
            out.len() >= VISIBLE_WARM_COUNT
        };
        let searching = self.store_query.text.trim().len() >= 2;
        if searching {
            if let Some(items) = &self.store_search_results {
                for tile in items {
                    if push_id(&tile.app_id) {
                        break;
                    }
                }
            }
            return out;
        }
        if self.store_tab == 1 {
            for tile in &self.store_ext.wishlist {
                if push_id(&tile.app_id) {
                    break;
                }
            }
            return out;
        }
        if let Some(home) = &self.store_home {
            let hero_items = dedupe_tiles(&home.hero);
            if let Some(hero) = hero_items
                .get(self.store_hero_index)
                .or_else(|| hero_items.first())
            {
                let _ = push_id(&hero.app_id);
            }
            for shelf in &home.shelves {
                for tile in &shelf.items {
                    if push_id(&tile.app_id) {
                        return out;
                    }
                }
            }
            for hero in &home.hero {
                if push_id(&hero.app_id) {
                    break;
                }
            }
        }
        out
    }

    pub fn store_enqueue_warm(&mut self, app_id: String, now: f64) {
        if app_id.is_empty()
            || self.store_peek_cached_game(&app_id, now).is_some()
            || self.store_ext.warmed_ids.contains(&app_id)
            || self.store_ext.warm_inflight.contains(&app_id)
        {
            return;
        }
        if self.store_ext.warmed_ids.len() >= WARMED_MAX_ENTRIES
            && let Some(oldest) = self.store_ext.warmed_order.pop_front()
        {
            self.store_ext.warmed_ids.remove(&oldest);
        }
        self.store_ext.warmed_ids.insert(app_id.clone());
        self.store_ext.warmed_order.push_back(app_id.clone());
        self.store_ext.warm_queue.push_back(app_id);
    }

    pub fn store_pump_warm(&mut self) {
        while self.store_ext.warm_inflight.len() < WARM_CONCURRENCY {
            let Some(app_id) = self.store_ext.warm_queue.pop_front() else {
                break;
            };
            if self.status == HostStatus::Standalone {
                let now = self.clock_now();
                let seed = self.store_home.as_ref().and_then(|h| {
                    h.hero
                        .iter()
                        .chain(h.shelves.iter().flat_map(|sh| sh.items.iter()))
                        .find(|t| t.app_id == app_id)
                        .cloned()
                });
                let (game, _, _) = demo_store_game(&app_id, seed);
                self.store_keep_cached_game(game, now);
                continue;
            }
            #[cfg(windows)]
            if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
                let warm_scale = self.store_ext.last_scale.get().clamp(1.0, 3.0);
                let hero_url = StoreArt::steam_url(&app_id, "hero");
                let _ = self.remote_image_sized(&hero_url, 1440.0, warm_scale);
                self.store_ext.warm_inflight.insert(app_id.clone());
                let req_id = app_id.clone();
                rpc.call::<_, StoreGame>(
                    METHOD_STORE_GAME,
                    &json!({ "appId": req_id }),
                    move |res| {
                        handle.update(move |s, _| {
                            s.store_ext.warm_inflight.remove(&app_id);
                            if let Ok(mut g) = res
                                && g.ok
                            {
                                sanitize_store_game(&mut g);
                                let sc = s.store_ext.last_scale.get().clamp(1.0, 3.0);
                                if let Some(first_thumb) = g
                                    .media
                                    .first()
                                    .map(|m| m.thumb.as_str())
                                    .filter(|u| !u.is_empty())
                                    .or_else(|| {
                                        g.screenshots
                                            .first()
                                            .map(String::as_str)
                                            .filter(|u| !u.is_empty())
                                    })
                                {
                                    let _ = s.remote_image_sized(first_thumb, 600.0, sc);
                                }
                                let now = s.clock_now();
                                s.store_keep_cached_game(g.clone(), now);
                                if s.store_game.is_none()
                                    && s.store_ext.seed.as_ref().map(|t| t.app_id.as_str())
                                        == Some(app_id.as_str())
                                {
                                    s.store_game = Some(g);
                                    s.store_ext.game_loading = false;
                                    s.store_ext.game_error = None;
                                    s.store_sync_trailer_for_game();
                                }
                            }
                            s.store_pump_warm();
                        });
                    },
                );
            } else {
                break;
            }
        }
    }

    #[cfg(test)]
    pub fn store_tick(&mut self, now: f64) -> bool {
        self.store_tick_with_tx(now, None)
    }

    pub fn store_tick_with_tx(&mut self, now: f64, tx: Option<&mut rune::Tx>) -> bool {
        let mut changed = false;
        let mut next_wake: Option<f64> = None;
        let mut schedule = |due: f64| {
            if due > now && next_wake.is_none_or(|cur| due < cur) {
                next_wake = Some(due);
            }
        };

        self.store_ext.native_engine.sync_running_game_throttle(
            self.games
                .iter()
                .filter(|g| g.is_running)
                .map(|g| g.anti_cheat_class),
        );

        if self.room == Room::Store && self.store_recover_evicted_view() {
            changed = true;
        }

        if self.store_ext.trailer_player.is_some() || self.store_ext.trailer_mf.is_some() {
            if self.store_poll_trailer_state_at(now) {
                changed = true;
            }
            if self.store_trailer_wants_poll() {
                schedule(now + 0.1);
            }
        }

        if self.store_query.text.trim() != self.store_ext.search_observed_query.as_str() {
            self.store_ext.search_observed_query = self.store_query.text.trim().to_string();
            self.store_on_query_edited();
            changed = true;
        }

        if let Some(due) = self.store_ext.search_due_at {
            if now >= due {
                let q = self.store_ext.search_pending_query.clone();
                self.store_run_search_now(q);
                changed = true;
            } else {
                schedule(due);
            }
        }

        if let Some((_, due)) = self.store_ext.hover_warm {
            if now >= due {
                if let Some((app_id, _)) = self.store_ext.hover_warm.take() {
                    self.store_enqueue_warm(app_id, now);
                    self.store_pump_warm();
                }
            } else {
                schedule(due);
            }
        }

        if self.room == Room::Store
            && !self.store_has_page_open()
            && self.store_home.is_some()
            && let Some(since) = self.store_ext.room_visible_since
        {
            let due = since + WARM_DWELL_SECS;
            if now >= due {
                self.store_ext.room_visible_since = None;
                for app_id in self.store_collect_visible_warm_ids() {
                    self.store_enqueue_warm(app_id, now);
                }
                self.store_pump_warm();
            } else {
                schedule(due);
            }
        }

        let hero_count = self.store_hero_count();
        if hero_count > 0 && self.store_hero_index >= hero_count {
            self.store_hero_index %= hero_count;
            changed = true;
        }

        if self.store_ext.wishlist_checked_until > 0.0 {
            if now >= self.store_ext.wishlist_checked_until {
                self.store_ext.wishlist_checked_until = 0.0;
                changed = true;
            } else {
                schedule(self.store_ext.wishlist_checked_until);
            }
        }

        if let (Some(due), Some(t)) = (next_wake, tx) {
            t.wake_at(due);
        }
        changed
    }
}

fn offer_store_key(offer: &StoreOffer) -> String {
    if offer.store.is_empty() {
        offer.display_name()
    } else {
        offer.store.clone()
    }
}

fn error_line(key: &'static str, message: String, retry: Option<El>) -> El {
    row()
        .key(key)
        .role("alert")
        .w_full()
        .max_w(scaled(READ_MAX_W))
        .gap(12.0)
        .center_y()
        .child(
            text(message)
                .font(type_detail())
                .color(bad())
                .shrink()
                .min_w(0.0)
                .wrap(),
        )
        .children(retry)
}

struct PageFacts<'a> {
    seed: &'a StoreTile,
    game: Option<&'a StoreGame>,
    owned: Option<&'a Game>,
    wished: bool,
    ground: Ground,
}

fn offer_button(s: &AppState, offer: &StoreOffer, soon: bool) -> El {
    let store_key = offer_store_key(offer);
    let name = offer.display_name();
    let busy = s.store_ext.offer_busy.contains(&store_key);
    let url = offer.url.clone();
    let spoken = if busy {
        format!("Opening {name}…")
    } else if soon {
        format!("Wishlist on {name}")
    } else {
        format!("Open on {name}")
    };
    IconBtn::quiet(
        format!("sg-offer-{store_key}"),
        spoken,
        icon_external(16.0, FG),
    )
    .compact()
    .busy(busy)
    .on_press(move |s: &mut AppState| {
        s.store_open_offer(store_key.clone(), name.clone(), url.clone());
    })
}

fn wire_offer(button: Btn, press: Option<(String, String, String)>) -> El {
    match press {
        Some((key, name, url)) => button.on_press(move |s: &mut AppState| {
            s.store_open_offer(key.clone(), name.clone(), url.clone());
        }),
        None => button.build(),
    }
}

fn primary_offer(s: &AppState, offer: &StoreOffer, free: bool, soon: bool) -> El {
    let verb = buy_verb(free, offer.final_cents);
    let store_key = offer_store_key(offer);
    let name = offer.display_name();
    let busy = s.store_ext.offer_busy.contains(&store_key);
    let url = offer.url.clone();
    let (label, spoken) = if busy {
        (format!("Opening {name}…"), format!("Opening {name}…"))
    } else if soon {
        (format!("Wishlist on {name}"), format!("Wishlist on {name}"))
    } else {
        (verb.to_string(), format!("{verb} on {name}"))
    };
    let button = Btn::primary(format!("sg-offer-{store_key}"), label)
        .hero()
        .pad_x(PRIMARY_STORE_PAD_X)
        .aria_label(spoken)
        .busy(busy);
    wire_offer(button, (!busy).then_some((store_key, name, url)))
}

fn offer_is_free(facts: &PageFacts<'_>) -> bool {
    facts.game.is_some_and(|g| g.free) || (facts.game.is_none() && facts.seed.free)
}

fn buy_row_shows_date(facts: &PageFacts<'_>, offers: &[StoreOffer]) -> bool {
    let soon = facts.game.map_or(facts.seed.soon, |g| g.coming_soon);
    soon && facts.owned.is_none()
        && offers
            .first()
            .is_some_and(|offer| Price::of_offer(offer, offer_is_free(facts)).now.is_none())
}

fn wishlist_action(s: &AppState, facts: &PageFacts<'_>) -> El {
    wishlist_button(
        "sg-wishlist",
        facts.wished,
        s.store_ext.wishlist_busy,
        facts.ground,
        facts.seed.clone(),
    )
}

fn buy_row(s: &AppState, facts: &PageFacts<'_>, offers: &[StoreOffer]) -> Vec<El> {
    let mut actions: Vec<El> = Vec::new();
    let soon = facts.game.map_or(facts.seed.soon, |g| g.coming_soon);
    if let Some(lib_game) = facts.owned {
        let gid = lib_game.id.clone();
        actions.push(
            Btn::primary("sg-open-library", "Open in Library")
                .hero()
                .pad_x(PRIMARY_STORE_PAD_X)
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.store_open_owned_in_library(&gid, tx);
                }),
        );
        if facts.wished {
            actions.push(wishlist_action(s, facts));
        }
        actions.push(
            el().key("sg-owned").ml(12.0).child(
                text(if lib_game.installed {
                    "Installed on this PC"
                } else {
                    "In your library"
                })
                .font(type_detail())
                .color(fg_on_art()),
            ),
        );
        return actions;
    }
    let free = offer_is_free(facts);
    if let Some(offer) = offers.first() {
        let price = Price::of_offer(offer, free);
        if buy_row_shows_date(facts, offers) {
            let when = facts
                .game
                .and_then(|g| g.released.clone())
                .or_else(|| facts.seed.when.clone());
            actions.push(
                el().key("sg-price").mr(16.0).child(
                    text(hero_when(when.as_deref()))
                        .font(type_title())
                        .color(FG),
                ),
            );
        } else if let Some(price) = price.row(PriceSize::Page) {
            actions.push(el().key("sg-price").mr(16.0).child(price));
        }
        if !offer.url.is_empty() {
            actions.push(primary_offer(s, offer, free, soon));
        }
    }
    actions.push(wishlist_action(s, facts));
    actions
}

fn hero_errors(s: &AppState, facts: &PageFacts<'_>, offers: &[StoreOffer]) -> Vec<El> {
    let mut errors = Vec::new();
    if let Some(msg) = offers
        .first()
        .and_then(|o| s.store_ext.offer_errors.get(&offer_store_key(o)))
    {
        errors.push(error_line("sg-offer-error", msg.clone(), None));
    }
    if let Some(error) = s.store_toggle_error(&facts.seed.app_id, true) {
        let tile = error.tile.clone();
        let on = error.on;
        errors.push(error_line(
            "sg-wishlist-error",
            error.message.clone(),
            Some(
                Btn::quiet("sg-wishlist-retry", "Try again")
                    .compact()
                    .ground(Ground::Void)
                    .busy(s.store_ext.wishlist_busy)
                    .on_press(move |s: &mut AppState| {
                        s.store_toggle_wishlist(tile.clone(), on);
                    }),
            ),
        ));
    }
    errors
}

fn release_year(released: &str) -> Option<String> {
    released
        .split(|c: char| !c.is_ascii_digit())
        .find(|part| part.len() == 4)
        .map(ToString::to_string)
}

fn hero_meta(seed: &StoreTile, game: Option<&StoreGame>, date_below: bool) -> Option<El> {
    let mut parts: Vec<Vec<(String, bool)>> = Vec::new();
    if let Some(g) = game {
        for fact in [g.developers.first(), g.genres.first()]
            .into_iter()
            .flatten()
        {
            parts.push(vec![(fact.clone(), false)]);
        }
        if let Some(released) = g
            .released
            .as_deref()
            .filter(|r| !r.is_empty() && !(g.coming_soon && date_below))
        {
            let when = if g.coming_soon {
                hero_when(Some(released))
            } else {
                release_year(released).unwrap_or_else(|| released.to_string())
            };
            parts.push(vec![(when, false)]);
        }
    }
    let (word, percent, count) = match game {
        Some(g) => (g.review_word.as_deref(), g.review_percent, g.review_count),
        None => (seed.review.as_deref(), seed.review_percent, 0),
    };
    match (percent, word.filter(|w| !w.is_empty())) {
        (Some(percent), _) if count > 0 => parts.push(vec![
            (format!("{percent}%"), true),
            (
                format!(" positive of {} reviews", format_commas(count)),
                false,
            ),
        ]),
        (Some(percent), _) => parts.push(vec![
            (format!("{percent}%"), true),
            (" positive reviews".into(), false),
        ]),
        (None, Some(word)) => parts.push(vec![(word.to_string(), false)]),
        _ => {}
    }
    if parts.is_empty() {
        return None;
    }
    Some(meta_spans(&parts).key("sg-meta"))
}

fn shows_recommended(specs: &[StoreSpec]) -> bool {
    specs.iter().any(|s| {
        s.recommended
            .as_deref()
            .map(str::trim)
            .is_some_and(|v| !v.is_empty())
    })
}

fn fit_words(game: &StoreGame) -> Option<(&'static str, Tone)> {
    let specs = game.specs.as_slice();
    let show_recommended = shows_recommended(specs);
    reconcile_spec_fit(game.fit.as_deref(), Some(specs), show_recommended).map(|fit| match fit {
        "recommended" => ("Runs at recommended", Tone::Good),
        "minimum" => ("Meets minimum", Tone::Warn),
        _ => ("Below minimum", Tone::Bad),
    })
}

fn find_spec<'a>(game: &'a StoreGame, part: &str) -> Option<&'a StoreSpec> {
    game.specs
        .iter()
        .find(|s| s.label.eq_ignore_ascii_case(part))
}

fn this_pc(game: &StoreGame) -> String {
    ["Graphics", "Processor", "Memory"]
        .iter()
        .filter_map(|part| find_spec(game, part)?.mine.as_deref())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn fit_line(game: &StoreGame) -> Option<El> {
    let (words, tone) = fit_words(game)?;
    let parts = this_pc(game);
    Some(
        row()
            .key("sg-fit")
            .max_w(scaled(READ_MAX_W))
            .center_y()
            .child(status_dot(tone, 8.0, None))
            .child(text(words).font(type_control()).color(FG).ml(10.0))
            .children((!parts.is_empty()).then(|| {
                text(parts)
                    .font(type_hero_meta())
                    .color(fg_on_art())
                    .ml(8.0)
                    .min_w(0.0)
                    .truncate()
            })),
    )
}

const ABOUT_LINES: usize = 12;
const ABOUT_SLACK: usize = 2;

fn about_card(s: &AppState, game: Option<&StoreGame>, name: &str, width: f32, scale: f32) -> El {
    let mut card = section(Some("About"), None)
        .key("sg-about")
        .transition(Transition::opacity().springs(SpringPair::new(MOTION_OUT, MOTION_OUT)))
        .child(el().h(12.0));
    match game {
        None => {
            card = card.child(
                col()
                    .role("status")
                    .label("Loading description")
                    .w_full()
                    .gap(11.0)
                    .children([1.0_f32, 0.94, 0.72].into_iter().map(|share| {
                        el().w_frac(share)
                            .h(scaled(12.0))
                            .radius(RADIUS_TAG)
                            .fill(placeholder_fill())
                    })),
            );
        }
        Some(g) => {
            let desc = g.description.as_deref().unwrap_or("").trim();
            let blocks = parse_about_blocks(desc);
            enum ResolvedAbout {
                Heading(usize, String),
                Text(String),
                ImageReady(usize, rune::Image),
                ImageLoading(usize),
            }
            let mut resolved: Vec<ResolvedAbout> = Vec::with_capacity(blocks.len());
            for (idx, block) in blocks.into_iter().enumerate() {
                match block {
                    AboutBlock::Heading(h) => resolved.push(ResolvedAbout::Heading(idx, h)),
                    AboutBlock::Text(t) => resolved.push(ResolvedAbout::Text(t)),
                    AboutBlock::Image(url) => match remote_image_status(s, &url, 600.0, scale) {
                        RemoteImageStatus::Ready(img) => {
                            resolved.push(ResolvedAbout::ImageReady(idx, img));
                        }
                        RemoteImageStatus::Loading => {
                            resolved.push(ResolvedAbout::ImageLoading(idx));
                        }
                        RemoteImageStatus::Failed => match resolved.last_mut() {
                            Some(ResolvedAbout::Text(prev)) => {
                                strip_trailing_short_caption(prev);
                                if prev.is_empty() {
                                    resolved.pop();
                                }
                            }
                            Some(ResolvedAbout::Heading(_, prev))
                                if is_short_colon_caption(prev) =>
                            {
                                resolved.pop();
                            }
                            _ => {}
                        },
                    },
                }
            }
            if resolved.is_empty() {
                card = card.child(
                    text("No description is available.")
                        .font(type_read())
                        .color(fg_on_art_body())
                        .w_full()
                        .wrap(),
                );
            } else {
                let measure = width.min(scaled(READ_MAX_W));
                let heading_type = type_section().lh(scaled(18.0));
                let total: usize = resolved
                    .iter()
                    .map(|item| match item {
                        ResolvedAbout::Heading(_, h) => text_lines(h, heading_type, measure),
                        ResolvedAbout::Text(t) => text_lines(t, type_read(), measure),
                        ResolvedAbout::ImageReady(..) | ResolvedAbout::ImageLoading(_) => 0,
                    })
                    .sum();
                let long = total > ABOUT_LINES + ABOUT_SLACK;
                let expanded = s.store_ext.about_expanded;
                let folded = long && !expanded;
                let mut left = if folded { ABOUT_LINES } else { usize::MAX };
                let mut body = col().w_full().max_w(scaled(READ_MAX_W)).gap(14.0);
                for (pos, item) in resolved.into_iter().enumerate() {
                    if left == 0 {
                        break;
                    }
                    match item {
                        ResolvedAbout::Heading(idx, h) => {
                            if folded {
                                let used = text_lines(&h, heading_type, measure);
                                if used >= left {
                                    break;
                                }
                                left -= used;
                            }
                            let heading_el = text(h)
                                .key(format!("sg-about-heading-{idx}"))
                                .font(heading_type)
                                .color(FG)
                                .w_full()
                                .wrap();
                            body = body.child(if pos == 0 {
                                heading_el
                            } else {
                                el().w_full().pt(6.0).child(heading_el)
                            });
                        }
                        ResolvedAbout::Text(t) => {
                            let used = if folded {
                                text_lines(&t, type_read(), measure)
                            } else {
                                0
                            };
                            let shown = if used > left {
                                cut_to_lines(&t, type_read(), measure, left)
                            } else {
                                t
                            };
                            if folded {
                                left = left.saturating_sub(used);
                            }
                            body = body.child(
                                text(shown)
                                    .font(type_read())
                                    .color(fg_on_art_body())
                                    .w_full()
                                    .max_lines(if folded { ABOUT_LINES } else { 0 }),
                            );
                        }
                        ResolvedAbout::ImageReady(..) | ResolvedAbout::ImageLoading(_)
                            if folded => {}
                        ResolvedAbout::ImageReady(idx, img) => {
                            let aspect = img
                                .size()
                                .filter(|&[w, h]| w > 0 && h > 0)
                                .map(|[w, h]| (w as f32 / h as f32).clamp(0.75, 4.0))
                                .unwrap_or(16.0 / 9.0);
                            body = body.child(
                                el().key(format!("sg-about-img-{idx}"))
                                    .w_full()
                                    .aspect_ratio(aspect)
                                    .max_h(220.0)
                                    .radius(RADIUS_SMALL)
                                    .continuous_corners()
                                    .clip_rounded(RADIUS_SMALL)
                                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
                            );
                        }
                        ResolvedAbout::ImageLoading(idx) => {
                            body = body.child(
                                el().key(format!("sg-about-img-wait-{idx}"))
                                    .role("status")
                                    .label("Loading image")
                                    .w_full()
                                    .h(120.0)
                                    .radius(RADIUS_SMALL)
                                    .fill(placeholder_fill()),
                            );
                        }
                    }
                }
                card = card.child(body);
                if long {
                    card = card.child(about_toggle(name, expanded));
                }
            }
            if !g.tags.is_empty() {
                card = card.child(
                    row()
                        .key("sg-tags")
                        .w_full()
                        .mt(18.0)
                        .gap(CONTROL_GAP)
                        .flex_wrap()
                        .children(g.tags.iter().take(8).map(|tag| info_chip(tag.clone()))),
                );
            }
        }
    }
    card
}

fn about_toggle(name: &str, expanded: bool) -> El {
    let (words, chevron) = if expanded {
        ("Show less", icon_chevron_up(16.0, FG))
    } else {
        ("Read more", icon_chevron_down(16.0, FG))
    };
    IconBtn::quiet("sg-about-more", format!("{words} about {name}"), chevron)
        .expanded(expanded)
        .on_press_tx(move |s: &mut AppState, tx| {
            s.store_ext.about_expanded = !expanded;
            if expanded {
                tx.scroll_into_view("sg-about-more");
            }
        })
        .self_start()
        .mt(10.0)
}

fn languages_row(languages: &[String]) -> String {
    if languages.len() > 3 && languages.iter().any(|name| name == "English") {
        format!("English and {} more", languages.len() - 1)
    } else {
        languages_text(languages)
    }
}

fn filled(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn skeleton_value(label: &str) -> El {
    el().role("status")
        .label(format!("Loading {label}"))
        .w(scaled(112.0))
        .h(scaled(14.0))
        .radius(RADIUS_TAG)
        .fill(placeholder_fill())
}

fn waiting_row(key: &str, label: &str) -> El {
    col()
        .key(format!("sg-fact-{key}"))
        .w_full()
        .child(
            row()
                .w_full()
                .py(14.0)
                .gap(ROW_GAP)
                .justify_between()
                .center_y()
                .child(
                    text(label.to_string())
                        .font(type_body())
                        .color(fg_secondary()),
                )
                .child(skeleton_value(label)),
        )
        .child(divider())
}

fn details_card(game: Option<&StoreGame>, recent: Option<&StoreRecentReviews>) -> El {
    let mut card = section(Some("Details"), None)
        .key("sg-facts")
        .transition(Transition::opacity().springs(SpringPair::new(MOTION_OUT, MOTION_OUT)));
    let Some(g) = game else {
        for (key, label) in [
            ("requirements", "Requirements"),
            ("storage", "Storage"),
            ("publisher", "Publisher"),
            ("released", "Released"),
            ("languages", "Languages"),
        ] {
            card = card.child(waiting_row(key, label));
        }
        return card;
    };

    if let Some((words, tone)) = fit_words(g) {
        let value = match tone {
            Tone::Good => "Your PC meets recommended",
            Tone::Bad => "Your PC is below minimum",
            _ => "Your PC meets minimum",
        };
        let parts = this_pc(g);
        card = card.child(
            fact_row(
                "sg-fact-requirements",
                "Requirements",
                value,
                (!parts.is_empty()).then(|| (parts, fg_tertiary())),
                None,
            )
            .a11y_value(words),
        );
    }
    if let Some(storage) = find_spec(g, "Storage") {
        let wanted =
            filled(storage.recommended.as_deref()).or_else(|| filled(storage.minimum.as_deref()));
        if let Some(wanted) = wanted {
            let short = storage.meets.as_deref() == Some("below");
            let free = storage
                .mine
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|free| {
                    if short {
                        (format!("Not enough room: {free}"), bad())
                    } else {
                        (format!("{free} on this PC"), fg_tertiary())
                    }
                });
            card = card.child(fact_row("sg-fact-storage", "Storage", wanted, free, None));
        }
    }
    let release_label = if g.coming_soon { "Release" } else { "Released" };
    let recent_words = recent
        .map(|r| score_text(r.word.as_deref(), r.percent, r.count))
        .unwrap_or_default();
    let rows: [(&str, &str, String); 10] = [
        ("publisher", "Publisher", g.publishers.join(", ")),
        (
            "released",
            release_label,
            g.released.clone().unwrap_or_default(),
        ),
        ("languages", "Languages", languages_row(&g.languages)),
        ("developer", "Developer", g.developers.join(", ")),
        (
            "genres",
            "Genres",
            g.genres
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
        ),
        (
            "reviews",
            "Reviews",
            score_text(g.review_word.as_deref(), g.review_percent, g.review_count),
        ),
        ("recent-reviews", "Recent reviews", recent_words),
        ("controller", "Controller", controller_text(g)),
        (
            "account",
            "Other account",
            g.account.clone().unwrap_or_default(),
        ),
        (
            "protection",
            "Copy protection",
            g.drm.clone().unwrap_or_default(),
        ),
    ];
    for (key, label, value) in rows {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        card = card.child(fact_row(format!("sg-fact-{key}"), label, value, None, None));
    }
    card
}

fn buying_card(s: &AppState, facts: &PageFacts<'_>, steam_offers: &[StoreOffer]) -> Option<El> {
    let soon = facts.game.map_or(facts.seed.soon, |g| g.coming_soon);
    let owned = facts.owned.is_some();
    let mut rows: Vec<El> = Vec::new();
    if !owned {
        let others = s
            .store_offers
            .as_ref()
            .map(|o| {
                o.offers
                    .iter()
                    .filter(|off| {
                        off.store != "1" && !off.display_name().eq_ignore_ascii_case("steam")
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for offer in steam_offers.iter().skip(1).chain(others) {
            let key = offer_store_key(offer);
            let error = s
                .store_ext
                .offer_errors
                .get(&key)
                .map(|msg| (msg.clone(), bad()));
            let price = Price::of_offer(offer, false);
            let value = price.now.clone().unwrap_or_default();
            rows.push(fact_row(
                format!("sg-buy-{key}"),
                offer.display_name(),
                value,
                error,
                (!offer.url.is_empty()).then(|| offer_button(s, offer, soon)),
            ));
        }
    }

    let free = facts.game.is_some_and(|g| g.free);
    let pending = s.store_offers.is_none() && !s.store_ext.offers_failed && !free;
    let currency = steam_offers
        .first()
        .and_then(|o| o.currency.as_deref())
        .or(facts.seed.currency.as_deref())
        .or(Some("USD"));
    let lowest = s
        .store_offers
        .as_ref()
        .and_then(|o| o.lowest.as_ref())
        .filter(|low| low.final_cents > 0)
        .map(|low| {
            (
                format_cents(low.final_cents, currency),
                low.formatted_date().map(|d| (d, fg_tertiary())),
            )
        });
    let app_id = facts
        .game
        .map_or(facts.seed.app_id.as_str(), |g| g.app_id.as_str());
    let name = facts
        .game
        .map_or(facts.seed.name.as_str(), |g| g.name.as_str());
    let gg_valid = !name.trim().is_empty() && !(facts.game.is_none() && name.trim() == app_id);
    let gg_url = gg_deals_url(name);
    let gg_button = (!owned && gg_valid).then(|| {
        let url = gg_url.clone();
        Btn::quiet(
            "sg-ggdeals",
            if s.store_ext.gg_opening {
                "Opening GG.deals…"
            } else {
                "Open GG.deals"
            },
        )
        .compact()
        .icon(icon_external(16.0, FG))
        .busy(s.store_ext.gg_opening)
        .on_press(move |s: &mut AppState| s.store_open_external_url(url.clone()))
    });
    if lowest.is_some() || gg_button.is_some() {
        let (value, date) = match lowest {
            Some(found) => found,
            None if pending => ("Checking…".to_string(), None),
            None => ("Not known".to_string(), None),
        };
        rows.push(fact_row(
            "sg-fact-lowest",
            "Lowest price",
            value,
            date,
            gg_button,
        ));
    }
    let gg_error = s.store_ext.gg_error.as_ref().map(|msg| {
        let url = gg_url.clone();
        error_line(
            "sg-ggdeals-error",
            msg.clone(),
            gg_valid.then(|| {
                Btn::quiet("sg-ggdeals-retry", "Try again")
                    .compact()
                    .busy(s.store_ext.gg_opening)
                    .on_press(move |s: &mut AppState| {
                        s.store_open_external_url(url.clone());
                    })
            }),
        )
    });
    if rows.is_empty() {
        return None;
    }
    Some(
        section(Some(if owned { "Price" } else { "Where to buy" }), None)
            .key("sg-other-offers")
            .children(rows)
            .children(gg_error.map(|e| e.mt(10.0))),
    )
}

fn reconcile_spec_fit(
    fit: Option<&str>,
    specs: Option<&[StoreSpec]>,
    show_recommended: bool,
) -> Option<&'static str> {
    let raw = fit?;
    let Some(list) = specs else {
        return match raw {
            "recommended" if show_recommended => Some("recommended"),
            "recommended" | "minimum" => Some("minimum"),
            "below" => Some("below"),
            _ => None,
        };
    };
    let mut any_below = false;
    let mut core_unjudged = false;
    let mut core_only_minimum = false;
    for s in list {
        let is_core = s.label.eq_ignore_ascii_case("OS")
            || s.label.eq_ignore_ascii_case("Processor")
            || s.label.eq_ignore_ascii_case("Graphics")
            || s.label.eq_ignore_ascii_case("Memory");
        if !is_core {
            continue;
        }
        let has_min = s
            .minimum
            .as_deref()
            .map(str::trim)
            .is_some_and(|v| !v.is_empty());
        let has_rec = show_recommended
            && s.recommended
                .as_deref()
                .map(str::trim)
                .is_some_and(|v| !v.is_empty());
        if !has_min && !has_rec {
            continue;
        }
        match s.meets.as_deref() {
            Some("below") => any_below = true,
            Some("minimum") if has_rec => core_only_minimum = true,
            Some("recommended") | Some("minimum") => {}
            _ => core_unjudged = true,
        }
    }
    if any_below || raw == "below" {
        return Some("below");
    }
    if core_unjudged {
        return None;
    }
    match raw {
        "recommended" if show_recommended && !core_only_minimum => Some("recommended"),
        "recommended" | "minimum" => Some("minimum"),
        _ => None,
    }
}

fn specs_card(game: Option<&StoreGame>, narrow: bool) -> El {
    let specs = game.map(|g| g.specs.as_slice());
    let show_recommended = specs.is_none_or(|list| {
        list.iter().any(|s| {
            s.recommended
                .as_deref()
                .map(str::trim)
                .is_some_and(|v| !v.is_empty())
        })
    });

    let part_w = if narrow { 80.0 } else { 140.0 };
    let col_gap = if narrow { 10.0 } else { 20.0 };

    let mut header_row = row()
        .w_full()
        .gap(col_gap)
        .pb(4.0)
        .items_start()
        .child(
            text("Part")
                .font(type_detail())
                .color(fg_secondary())
                .w(part_w),
        )
        .child(
            col().grow(1.0).min_w(0.0).child(
                text("Minimum")
                    .font(type_detail())
                    .color(fg_secondary())
                    .w_full()
                    .wrap(),
            ),
        );
    if show_recommended {
        header_row = header_row.child(
            col()
                .key("sg-spec-col-recommended")
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text("Recommended")
                        .font(type_detail())
                        .color(fg_secondary())
                        .w_full()
                        .wrap(),
                ),
        );
    }
    header_row = header_row.child(
        col().grow(1.0).min_w(0.0).child(
            text("This PC")
                .font(type_detail())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        ),
    );

    let mut rows = col().w_full().child(header_row);
    let mut visible_rows = 0usize;
    for (row_idx, (raw_part, display_part)) in SPEC_PARTS.iter().enumerate() {
        let found = specs.and_then(|list| {
            list.iter().find(|s| {
                s.label.eq_ignore_ascii_case(raw_part) || s.label.eq_ignore_ascii_case(display_part)
            })
        });

        let row_el = if specs.is_none() {
            let bone = |label: String| {
                col().grow(1.0).min_w(0.0).child(
                    el().role("status")
                        .label(label)
                        .w_full()
                        .max_w(88.0)
                        .h(scaled(14.0))
                        .radius(RADIUS_SMALL)
                        .fill(placeholder_fill()),
                )
            };
            let mut r = row()
                .key(format!("sg-spec-row-{row_idx}"))
                .w_full()
                .py(8.0)
                .gap(col_gap)
                .items_start()
                .child(
                    text(*display_part)
                        .font(type_detail())
                        .color(fg_secondary())
                        .w(part_w)
                        .wrap(),
                )
                .child(bone(format!("Loading {display_part} minimum")));
            if show_recommended {
                r = r.child(bone(format!("Loading {display_part} recommended")));
            }
            r.child(bone(format!("Loading {display_part} on this PC")))
        } else {
            let min_val = found
                .and_then(|s| s.minimum.as_deref())
                .map(str::trim)
                .filter(|v| !v.is_empty());
            let rec_val = if show_recommended {
                found
                    .and_then(|s| s.recommended.as_deref())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
            } else {
                None
            };
            let mine_val = found
                .and_then(|s| s.mine.as_deref())
                .map(str::trim)
                .filter(|v| !v.is_empty());
            if min_val.is_none() && rec_val.is_none() && mine_val.is_none() {
                continue;
            }
            let meets = found.and_then(|s| s.meets.as_deref());

            let mine_color = match meets {
                Some("recommended") => good(),
                Some("minimum") if !show_recommended => good(),
                Some("below") => bad(),
                _ => FG,
            };
            let mark = match meets {
                Some("below") => Some(icon_close(12.0, bad())),
                Some("recommended") | Some("minimum") => Some(icon_check(12.0, good())),
                _ => None,
            };

            let cell_text = |val: Option<&str>| -> El {
                col().grow(1.0).min_w(0.0).child(match val {
                    Some(v) => text(v.to_string())
                        .font(type_body())
                        .color(FG)
                        .w_full()
                        .wrap(),
                    None => text("—").font(type_body()).color(fg_secondary()),
                })
            };

            let mine_cell = match mine_val {
                Some(m) => row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(5.0)
                    .items_start()
                    .children(mark.map(|ic| el().pt(2.0).child(ic)))
                    .child(
                        col().grow(1.0).min_w(0.0).child(
                            text(m.to_string())
                                .font(if meets.is_some() {
                                    type_control()
                                } else {
                                    type_body()
                                })
                                .color(mine_color)
                                .w_full()
                                .wrap(),
                        ),
                    ),
                None => col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text("—").font(type_body()).color(fg_secondary())),
            };

            let mut r = row()
                .key(format!("sg-spec-row-{row_idx}"))
                .w_full()
                .py(8.0)
                .gap(col_gap)
                .items_start()
                .child(
                    text(*display_part)
                        .font(type_detail())
                        .color(fg_secondary())
                        .w(part_w)
                        .wrap(),
                )
                .child(cell_text(min_val));
            if show_recommended {
                r = r.child(cell_text(rec_val));
            }
            r.child(mine_cell)
        };

        rows = rows.child(divider()).child(row_el);
        visible_rows += 1;
    }

    let body = if specs.is_some() && visible_rows == 0 {
        text("No system requirements listed.")
            .font(type_body())
            .color(fg_secondary())
    } else {
        rows
    };

    section(Some("System requirements"), None)
        .key("sg-specs")
        .transition(Transition::opacity().springs(SpringPair::new(MOTION_OUT, MOTION_OUT)))
        .child(body)
}

pub fn view(s: &AppState, scale: f32) -> El {
    s.store_ext.last_scale.set(scale);
    let game = s.store_game.as_ref();

    let fallback_seed = game.map(|g| StoreTile {
        app_id: g.app_id.clone(),
        name: g.name.clone(),
        price_text: g.price_text.clone(),
        was_text: g.was_text.clone(),
        discount: g.discount,
        free: g.free,
        soon: g.coming_soon,
        art: g.art.clone(),
        ..Default::default()
    });
    let seed = s
        .store_ext
        .seed
        .as_ref()
        .or(fallback_seed.as_ref())
        .cloned()
        .unwrap_or_default();

    let app_id = game.map_or(seed.app_id.as_str(), |g| g.app_id.as_str());
    let name = game.map_or(seed.name.as_str(), |g| g.name.as_str());
    let owned_lookup = Rc::new(OwnedGameLookup::build(&s.games));
    let owned = owned_lookup.find(&s.games, app_id, name);
    let wished = s.store_is_wished(app_id, seed.wished);
    let loading = game.is_none() && s.store_ext.game_error.is_none();
    let terminal_error = game.is_none() && s.store_ext.game_error.is_some();

    let steam_offers: Vec<StoreOffer> = if let Some(g) = game {
        g.offers.clone()
    } else if loading {
        vec![seed_offer(&seed)]
    } else {
        Vec::new()
    };

    let primary_offer_focus = steam_offers.first().and_then(|off| {
        let sk = offer_store_key(off);
        let interactive = !off.url.is_empty() && !s.store_ext.offer_busy.contains(&sk);
        interactive.then(|| format!("sg-offer-{sk}"))
    });
    let initial_focus_key = if owned.is_some() {
        "sg-open-library".to_string()
    } else if let Some(offer_key) = primary_offer_focus {
        offer_key
    } else {
        "sg-back".to_string()
    };

    let ground = control_ground(s);
    let stage = hero_stage(s);
    let page_w = s.store_viewport_width();
    let content_w = s.store_content_width();
    let stack_cols = page_w < 860.0;
    let facts = PageFacts {
        seed: &seed,
        game,
        owned,
        wished,
        ground,
    };

    let logo = identity(s, app_id, name, "sg", stage, scale)
        .matched(format!("store:hero:{app_id}"))
        .motion(MOTION_FLIGHT);
    let art = hero_art(s, scale);
    let mut hero = AmbientHero::new("sg-hero", name.to_string())
        .logo(logo)
        .gaps(18.0, 25.0)
        .over(art.as_ref().map(rune::Image::pixels));
    let date_below = buy_row_shows_date(&facts, &steam_offers);
    if let Some(meta) = hero_meta(&seed, game, date_below) {
        hero = hero.meta(meta);
    }
    for action in buy_row(s, &facts, &steam_offers) {
        hero = hero.action(action);
    }
    let errors = hero_errors(s, &facts, &steam_offers);
    let failure = s
        .store_ext
        .game_error
        .as_ref()
        .filter(|_| game.is_none())
        .map(|err| {
            let retry_id = app_id.to_string();
            col()
                .key("sg-error")
                .role("alert")
                .mt(28.0)
                .gap(8.0)
                .items_start()
                .child(text("This page didn’t load").font(type_title()).color(FG))
                .child(
                    text(err.clone())
                        .font(type_body())
                        .color(fg_on_art_body())
                        .max_w(scaled(480.0))
                        .wrap(),
                )
                .child(
                    Btn::quiet("sg-retry", "Try again")
                        .ground(ground)
                        .on_press(move |s: &mut AppState| s.store_load_game_full(&retry_id)),
                )
        });
    if !errors.is_empty() {
        hero = hero.footer(
            col()
                .mt(14.0)
                .gap(8.0)
                .items_start()
                .children(errors.into_iter().map(on_art_notice)),
        );
    }
    if let Some(line) = game.and_then(fit_line) {
        hero = hero.footer(line.mt(19.0));
    }
    if let Some(failure) = failure {
        hero = hero.footer(failure);
    }
    let hero_block = col()
        .key("sg-hero-block")
        .w_full()
        .px(PAGE_X)
        .min_h(stage.block_h)
        .justify_end()
        .items_start()
        .pt(BACK_PILL_TOP + NAV_PILL_H + 16.0)
        .child(hero.build());

    let mut media = col().w_full().px(PAGE_X).mt(44.0).gap(STRIP_GAP);
    let mut has_media = false;
    if loading {
        has_media = true;
        media = media.child(media_wait(s));
    } else if let Some(g) = game {
        if let Some(player) = trailer_stage(s, g, scale) {
            has_media = true;
            media = media.child(player);
        }
        if let Some(strip) = media_strip(s, g, scale) {
            has_media = true;
            media = media.child(strip);
        }
    }

    let (left_w, right_w) = if stack_cols {
        (content_w, content_w)
    } else {
        let left = ((content_w - COLUMN_GAP) * 1.3 / 2.3).floor();
        (left, content_w - COLUMN_GAP - left)
    };
    let buying = buying_card(s, &facts, &steam_offers);
    let columns = if terminal_error {
        col()
            .w_full()
            .px(PAGE_X)
            .mt(SECTION_GAP)
            .children(buying.map(|b| col().w(right_w).child(b)))
    } else {
        let about = col()
            .w(left_w)
            .child(about_card(s, game, name, left_w, scale));
        let right = col()
            .key("sg-side")
            .w(right_w)
            .gap(SECTION_GAP)
            .child(details_card(game, s.store_ext.recent_reviews.as_ref()))
            .children(buying);
        let pair = if stack_cols {
            col().gap(SECTION_GAP)
        } else {
            row().gap(COLUMN_GAP).items_start()
        };
        col()
            .w_full()
            .px(PAGE_X)
            .mt(SECTION_GAP)
            .child(pair.child(about).child(right))
    };

    let mut page = col()
        .key(format!("store-game-page-{app_id}"))
        .w_full()
        .min_h(s.chrome.window_height)
        .pb(56.0)
        .on_key(|s: &mut AppState, ev, tx| {
            if ev.key == Key::Escape
                && s.store_ext.lightbox_index.is_none()
                && !s.palette_open
                && !s.settings_open
                && !s.key_modal_open
                && !s.downloads.open
            {
                if matches!(s.store_ext.shown_media, Some(ShownMedia::Trailer(_))) {
                    s.store_close_trailer_tx(tx);
                } else {
                    s.close_store_game_tx(tx);
                }
                return true;
            }
            false
        })
        .on_layout_tx(move |s: &mut AppState, rect, tx| {
            let mut mutated = false;
            if rect[2] > 1.0 && (s.store_ext.viewport_width - rect[2]).abs() > 0.5 {
                s.store_ext.viewport_width = rect[2];
                mutated = true;
            }
            if s.store_ext.page_needs_focus && s.store_ext.lightbox_index.is_none() {
                s.store_ext.page_needs_focus = false;
                let show_ring = s.input_mode != InputMode::Pointer;
                tx.focus(initial_focus_key.clone(), show_ring);
                mutated = true;
            }
            if !mutated {
                tx.live_only();
            }
        })
        .children(ambient_stage(s, scale))
        .child(
            el().pin(Some(PAGE_X), Some(BACK_PILL_TOP), None, None)
                .paint_order(1)
                .child({
                    let _ground = GroundScope::enter(ground);
                    back_icon_tx("sg-back", "Back to the store", |s: &mut AppState, tx| {
                        s.close_store_game_tx(tx);
                    })
                }),
        )
        .child(hero_block);
    if has_media {
        page = page.child(media);
    }
    page = page.child(columns);

    if !terminal_error {
        page = page.child(
            col()
                .w_full()
                .px(PAGE_X)
                .mt(SECTION_GAP)
                .child(specs_card(game, page_w < 760.0)),
        );
    }

    let more_items = dedupe_tiles(&more_like_this_items(s, app_id));
    if !more_items.is_empty() {
        let (can_prev, can_next) = s.store_more_can_page(more_items.len());
        let more_row = shelf_section(
            ShelfSection {
                id: "more",
                title: "More like this".into(),
                items: more_items,
                from_shelf: s.store_ext.from_shelf.as_deref(),
                kind: ShelfKind::Covers,
                idx: None,
                metrics: s.store_shelf_metrics(None),
                can_prev,
                can_next,
                scroll_slot: s.store_ext.more_scroll.clone(),
                see_all: false,
            },
            Rc::clone(&owned_lookup),
            scale,
        );
        page = page.child(col().w_full().px(PAGE_X).mt(SECTION_GAP).child(more_row));
    }

    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_kit::TOP_BAR_H;
    use exo_rpc::StoreLowest;
    use exo_rpc::types::{GameInclude, GameVariant};

    #[test]
    fn gg_deals_slug_matches_react() {
        assert_eq!(
            gg_deals_url("Baldur's Gate 3"),
            "https://gg.deals/game/baldurs-gate-3/"
        );
        assert_eq!(
            gg_deals_url("Cyberpunk 2077™"),
            "https://gg.deals/game/cyberpunk-2077/"
        );
        assert_eq!(gg_deals_url("   "), "https://gg.deals/search/?title=");
    }

    #[test]
    fn owned_matching_uses_steam_id_and_non_steam_title() {
        let games = vec![
            Game {
                id: "steam:1091500".into(),
                title: "Cyberpunk 2077".into(),
                store: "steam".into(),
                owned: true,
                ..Default::default()
            },
            Game {
                id: "epic:Hades2".into(),
                title: "Hades II".into(),
                store: "epic".into(),
                installed: true,
                ..Default::default()
            },
            Game {
                id: "steam:999".into(),
                title: "Call of Duty HQ".into(),
                store: "steam".into(),
                owned: true,
                includes: vec![GameInclude {
                    app_id: Some("1938090".into()),
                    title: Some("MW3".into()),
                }],
                ..Default::default()
            },
            Game {
                id: "steam:254700".into(),
                title: "Resident Evil 4".into(),
                store: "steam".into(),
                owned: true,
                variants: vec![GameVariant {
                    id: "steam:254700".into(),
                    launch_target: None,
                    installed: false,
                    owned: true,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];

        assert!(find_owned_game(&games, "1091500", "Cyberpunk 2077").is_some());
        assert!(find_owned_game(&games, "1145350", "Hades II").is_some());
        assert!(find_owned_game(&games, "1938090", "MW3").is_some());
        assert!(find_owned_game(&games, "2050650", "Resident Evil 4").is_none());
    }

    #[test]
    fn offer_display_name_and_lowest_date_never_leak_raw_ids_or_iso() {
        let steam = StoreOffer {
            store: "1".into(),
            name: String::new(),
            ..Default::default()
        };
        let epic = StoreOffer {
            store: "25".into(),
            name: String::new(),
            ..Default::default()
        };
        let named = StoreOffer {
            store: "7".into(),
            name: "GOG".into(),
            ..Default::default()
        };
        assert_eq!(steam.display_name(), "Steam");
        assert_eq!(epic.display_name(), "Epic");
        assert_eq!(named.display_name(), "GOG");

        let low = StoreLowest {
            final_cents: 1999,
            at: "2026-11-19T20:55:23.0000000+00:00".into(),
        };
        assert_eq!(low.formatted_date().as_deref(), Some("Nov 2026"));
    }

    #[test]
    fn score_controller_languages_and_sale_formatting_match_react() {
        assert_eq!(
            score_text(Some("Very Positive"), Some(94), 1025),
            "Very Positive · 94% of 1,025"
        );
        assert_eq!(score_text(None, Some(90), 10), "");

        let g_full = StoreGame {
            controller: Some("full".into()),
            play_station: true,
            ..Default::default()
        };
        assert_eq!(controller_text(&g_full), "Full · Xbox and PlayStation");
        let g_ps = StoreGame {
            controller: None,
            play_station: true,
            ..Default::default()
        };
        assert_eq!(controller_text(&g_ps), "PlayStation");

        assert_eq!(
            languages_text(&["English".into(), "French".into()]),
            "English, French"
        );
        assert_eq!(
            languages_text(&["A".into(), "B".into(), "C".into(), "D".into()]),
            "4 languages"
        );

        let ev = StoreSaleEvent {
            app_id: "1091500".into(),
            name: "Cyberpunk 2077".into(),
            final_cents: Some(2999),
            discount: 50,
            currency: Some("USD".into()),
            price: Some("$29.99".into()),
        };
        assert_eq!(
            format_sale_notice(&ev),
            "Cyberpunk 2077 is on sale on Steam: $29.99 (-50%)."
        );
    }

    #[test]
    fn wishlist_optimistic_toggle_and_featured_pick_work() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        let tile = StoreTile {
            app_id: "1145350".into(),
            name: "Hades II".into(),
            discount: 20,
            ..Default::default()
        };
        assert!(!s.store_is_wished("1145350", false));
        s.store_toggle_wishlist(tile.clone(), true);
        assert!(s.store_is_wished("1145350", false));
        s.store_toggle_wishlist(tile, false);
        assert!(!s.store_is_wished("1145350", false));

        s.store_home = Some(StoreHome {
            ok: true,
            hero: ["10", "20"]
                .into_iter()
                .map(|id| StoreTile {
                    app_id: id.into(),
                    name: id.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        s.settings.reduce_motion = false;
        s.store_hero_index = 0;
        s.store_select_hero(1);
        assert_eq!(s.store_hero_index, 1);
        s.store_tick(600.0);
        assert_eq!(s.store_hero_index, 1);
        s.store_select_hero(5);
        assert_eq!(s.store_hero_index, 1);
    }

    #[test]
    fn store_game_cache_respects_ttl_and_lru_cap() {
        let mut s = AppState::with_demo_games();
        for i in 0..(KEEP_MAX_ENTRIES + 4) {
            let g = StoreGame {
                ok: true,
                app_id: format!("{i}"),
                name: format!("Game {i}"),
                ..Default::default()
            };
            s.store_keep_cached_game(g, 100.0);
        }
        assert_eq!(s.store_ext.game_cache.len(), KEEP_MAX_ENTRIES);
        assert!(s.store_peek_cached_game("0", 120.0).is_none());
        assert!(s.store_peek_cached_game("99", 120.0).is_some());
        assert!(
            s.store_peek_cached_game("99", 100.0 + GAME_KEEP_SECS + 1.0)
                .is_none()
        );
    }

    #[test]
    fn store_warm_dwell_enqueues_visible_cards_once_and_respects_hover() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        assert!(s.store_ext.room_visible_since.is_some());
        let start = s.store_ext.room_visible_since.unwrap();
        assert!(s.store_ext.warmed_ids.is_empty());

        s.store_tick(start + 0.2);
        assert!(s.store_ext.warmed_ids.is_empty());

        s.store_tick(start + WARM_DWELL_SECS + 0.05);
        assert!(!s.store_ext.warmed_ids.is_empty());
        assert!(s.store_ext.warmed_ids.len() <= VISIBLE_WARM_COUNT);
        assert!(s.store_ext.room_visible_since.is_none());

        s.store_hover_tile(Some("999001".into()));
        let due = s.store_ext.hover_warm.as_ref().unwrap().1;
        s.store_tick(due + 0.01);
        assert!(s.store_ext.warmed_ids.contains("999001"));
        assert!(s.store_peek_cached_game("999001", due + 1.0).is_some());
    }

    #[test]
    fn owned_game_lookup_matches_steam_ids_and_roman_numerals() {
        let games = vec![
            Game {
                id: "steam:1091500".into(),
                title: "Cyberpunk 2077".into(),
                store: "steam".into(),
                owned: true,
                ..Default::default()
            },
            Game {
                id: "epic:Hades2".into(),
                title: "Hades II".into(),
                store: "epic".into(),
                installed: true,
                ..Default::default()
            },
            Game {
                id: "steam:254700".into(),
                title: "Resident Evil 4".into(),
                store: "steam".into(),
                owned: true,
                ..Default::default()
            },
        ];
        let lookup = OwnedGameLookup::build(&games);
        assert!(lookup.find(&games, "1091500", "Cyberpunk 2077").is_some());
        assert!(lookup.find(&games, "1145350", "Hades 2").is_some());
        assert!(lookup.find(&games, "1145350", "Hades II").is_some());
        assert!(lookup.find(&games, "2050650", "Resident Evil 4").is_none());
    }

    #[test]
    fn demo_store_game_does_not_fabricate_cyberpunk_facts() {
        let seed = StoreTile {
            app_id: "1145350".into(),
            name: "Hades II".into(),
            price_text: Some("$29.99".into()),
            ..Default::default()
        };
        let (game, offers, reviews) = demo_store_game("1145350", Some(seed));
        assert_eq!(game.name, "Hades II");
        assert!(game.description.is_none());
        assert!(game.developers.is_empty());
        assert!(game.publishers.is_empty());
        assert!(game.tags.is_empty());
        assert!(offers.offers.is_empty());
        assert!(reviews.word.is_none());
    }

    #[test]
    fn store_open_offer_and_external_url_validate_and_clear_stale_errors() {
        let mut s = AppState::with_demo_games();
        s.store_ext
            .offer_errors
            .insert("1".into(), "Old error".into());
        s.store_open_offer("1".into(), "Steam".into(), String::new());
        assert!(!s.store_ext.offer_errors.contains_key("1"));

        s.store_open_offer("1".into(), "Steam".into(), "javascript:alert(1)".into());
        assert!(s.store_ext.offer_errors.contains_key("1"));

        s.store_open_offer(
            "1".into(),
            "Steam".into(),
            "https://store.steampowered.com/app/1091500".into(),
        );
        assert!(!s.store_ext.offer_errors.contains_key("1"));
        assert!(s.notice.as_deref().is_some_and(|n| !n.contains("https://")));

        s.store_open_external_url("http://evil.example/phish".into());
        assert!(s.store_ext.gg_error.is_some());
        assert!(!s.store_ext.gg_opening);
    }

    #[test]
    fn featured_game_never_advances_on_its_own() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.settings.reduce_motion = false;
        s.store_ext.room_visible_since = None;
        s.store_hero_index = 0;
        for now in [11.0, 25.0, 34.0, 600.0] {
            assert!(!s.store_tick(now), "a featured tick must not rebuild UI");
            assert_eq!(s.store_hero_index, 0);
        }
    }

    #[test]
    fn game_page_buy_first_no_similar_to_lowest_price_in_rows_and_focus() {
        use crate::gamepad::GamepadAction;
        use crate::shell;
        use exo_rpc::StoreSpec;
        use rune::{Env, Key, Runtime};

        let make_state = || {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Store);
            let tile = StoreTile {
                app_id: "555111".into(),
                name: "Starfall Odyssey".into(),
                price_text: Some("$39.99".into()),
                similar_to: vec!["Hades".into(), "Hollow Knight".into()],
                ..Default::default()
            };
            s.open_store_game("555111");
            s.store_ext.seed = Some(tile);
            s.store_game = Some(StoreGame {
                ok: true,
                app_id: "555111".into(),
                name: "Starfall Odyssey".into(),
                description: Some("Explore an uncharted cluster.".into()),
                released: Some("Oct 2026".into()),
                developers: vec!["Nova Studio".into()],
                publishers: vec!["Orbit Games".into()],
                tags: vec!["Action".into(), "RPG".into()],
                offers: vec![StoreOffer {
                    store: "1".into(),
                    name: "Steam".into(),
                    final_cents: Some(3999),
                    currency: Some("USD".into()),
                    price_text: Some("$39.99".into()),
                    url: "https://store.steampowered.com/app/555111".into(),
                    ..Default::default()
                }],
                screenshots: vec!["https://shared.fastly.steamstatic.com/s0.jpg".into()],
                fit: Some("minimum".into()),
                specs: vec![
                    StoreSpec {
                        label: "OS".into(),
                        minimum: Some("Windows 10 64-bit".into()),
                        recommended: Some("Windows 11 64-bit".into()),
                        mine: Some("Windows 11 Pro 24H2".into()),
                        meets: Some("recommended".into()),
                    },
                    StoreSpec {
                        label: "Processor".into(),
                        minimum: Some("Core i5-8400".into()),
                        recommended: Some("Core i7-12700K".into()),
                        mine: Some("AMD Ryzen 7 9800X3D 8-Core Processor".into()),
                        meets: Some("recommended".into()),
                    },
                    StoreSpec {
                        label: "Graphics".into(),
                        minimum: Some("GTX 1060".into()),
                        recommended: Some("RTX 3070".into()),
                        mine: Some("NVIDIA GeForce RTX 4080 SUPER Founders Edition".into()),
                        meets: Some("below".into()),
                    },
                    StoreSpec {
                        label: "Memory".into(),
                        minimum: Some("8 GB".into()),
                        recommended: Some("16 GB".into()),
                        mine: Some("32 GB DDR5".into()),
                        meets: Some("recommended".into()),
                    },
                    StoreSpec {
                        label: "Storage".into(),
                        minimum: Some("40 GB SSD".into()),
                        recommended: Some("40 GB NVMe".into()),
                        mine: Some("1.4 TB free NVMe".into()),
                        meets: Some("minimum".into()),
                    },
                    StoreSpec {
                        label: "DirectX".into(),
                        minimum: Some("Version 12".into()),
                        recommended: Some("Version 12".into()),
                        mine: None,
                        meets: None,
                    },
                ],
                ..Default::default()
            });
            s.store_offers = Some(StoreOtherOffers {
                ok: true,
                lowest: Some(StoreLowest {
                    final_cents: 1999,
                    at: "2026-08-12T00:00:00Z".into(),
                }),
                ..Default::default()
            });
            s
        };

        for (win_w, win_h) in [(1280.0_f32, 800.0_f32), (1920.0_f32, 1080.0_f32)] {
            let mut rt = Runtime::new(
                make_state(),
                shell::view,
                (win_w, win_h),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);

            assert!(
                rt.presented("sg-similar-to").is_none(),
                "Similar to line must not render at {win_w}x{win_h}"
            );
            assert!(
                rt.presented("sg-lowest-ever").is_none(),
                "Lowest ever grey note under buttons must not render at {win_w}x{win_h}"
            );
            let a11y = rt.a11y_json();
            assert!(
                !a11y.contains("Similar to"),
                "a11y tree must contain no 'Similar to' text at {win_w}x{win_h}"
            );
            assert!(
                a11y.contains("Lowest price") && a11y.contains("$19.99"),
                "the buying rows must contain the Lowest price fact at {win_w}x{win_h}"
            );

            for key in ["sg-title-555111", "sg-offer-1", "sg-wishlist", "sg-fit"] {
                let (rect, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{key} presented at {win_w}x{win_h}"));
                assert!(
                    rect[0] >= PAGE_X - 1.0
                        && rect[1] >= TOP_BAR_H
                        && rect[0] + rect[2] <= win_w - PAGE_X + 1.0
                        && rect[1] + rect[3] <= win_h,
                    "{key} must fit inside the window without scrolling at {win_w}x{win_h}: {rect:?}"
                );
            }
            let (strip_rect, _) = rt.presented("sg-media-strip").expect("media strip");
            let (fit_rect, _) = rt.presented("sg-fit").expect("fit line");
            assert!(
                strip_rect[1] > fit_rect[1] && strip_rect[1] < win_h,
                "the media strip must follow the hero and show without scrolling at {win_w}x{win_h}: {strip_rect:?}"
            );

            let mut focused_key = None;
            rt.update(|_, tx| {
                focused_key = tx.focused().map(ToString::to_string);
            });
            assert_eq!(
                focused_key.as_deref(),
                Some("sg-offer-1"),
                "focus must land on primary buy button on open at {win_w}x{win_h}"
            );

            for key in [
                "requirements",
                "storage",
                "publisher",
                "released",
                "developer",
                "lowest",
            ] {
                assert!(
                    rt.presented(&format!("sg-fact-{key}")).is_some(),
                    "fact row {key} must render at {win_w}x{win_h}"
                );
            }
            let (about, _) = rt.presented("sg-about").expect("about");
            let (facts, _) = rt.presented("sg-facts").expect("details");
            assert!((about[0] - PAGE_X).abs() <= 1.0, "about={about:?}");
            assert!(
                (facts[0] + facts[2] - (win_w - PAGE_X)).abs() <= 1.0
                    && (facts[1] - about[1]).abs() <= 1.0,
                "Details must sit beside About and end on the page edge: about={about:?} facts={facts:?}"
            );
            for i in 0..6 {
                assert!(
                    rt.presented(&format!("sg-spec-row-{i}")).is_some(),
                    "populated spec row {i} must render"
                );
            }
            assert!(
                rt.presented("sg-spec-row-6").is_none(),
                "empty Network spec row must stay hidden"
            );

            rt.key(rune::KeyEvent {
                key: Key::Escape,
                mods: rune::Mods::default(),
            });
            rt.frame(3.0 / 60.0);
            assert!(
                !rt.state.store_has_page_open(),
                "Escape must close the Store game page"
            );
        }

        let mut owned_state = make_state();
        owned_state.games.push(Game {
            id: "steam:555111".into(),
            title: "Starfall Odyssey".into(),
            store: "steam".into(),
            owned: true,
            ..Default::default()
        });
        let mut rt = Runtime::new(
            owned_state,
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        assert!(
            rt.presented("sg-open-library").is_some(),
            "owned games must render the In your library button"
        );
        let mut owned_focus = None;
        rt.update(|_, tx| {
            owned_focus = tx.focused().map(ToString::to_string);
        });
        assert_eq!(owned_focus.as_deref(), Some("sg-open-library"));

        rt.update(|s, tx| {
            s.apply_gamepad_action(GamepadAction::Back, tx);
        });
        rt.frame(3.0 / 60.0);
        assert!(
            !rt.state.store_has_page_open(),
            "Gamepad B must close the Store game page"
        );
    }

    #[test]
    fn game_page_terminal_error_replaces_skeletons_and_busy_buttons_ignore_taps() {
        use crate::shell;
        use rune::{Env, Runtime};

        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.open_store_game("555222");
        s.store_ext.seed.as_mut().expect("seed").name = "Busy Test".into();
        s.store_game = None;
        s.store_ext.game_loading = false;
        s.store_ext.game_error = Some("This store page couldn’t load.".into());
        s.store_ext.wishlist_toggle_error = Some(WishlistToggleError {
            tile: s.store_ext.seed.clone().expect("seed"),
            on: true,
            from_page: true,
            message: "Wishlist couldn’t update.".into(),
        });
        s.store_ext.gg_error = Some("Couldn’t open GG.deals.".into());

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.presented("sg-error").is_some());
        assert!(rt.presented("sg-retry").is_some());
        assert!(rt.presented("sg-about").is_none());
        assert!(rt.presented("sg-facts").is_none());
        assert!(rt.presented("sg-specs").is_none());
        assert!(rt.presented("sg-wishlist-error").is_some());
        assert!(rt.presented("sg-wishlist-retry").is_some());
        assert!(rt.presented("sg-ggdeals-error").is_some());
        assert!(rt.presented("sg-ggdeals-retry").is_some());

        rt.update(|s, _| {
            s.store_ext.game_error = None;
            s.store_game = Some(StoreGame {
                ok: true,
                app_id: "555222".into(),
                name: "Busy Test".into(),
                offers: vec![StoreOffer {
                    store: "1".into(),
                    name: "Steam".into(),
                    url: "https://store.steampowered.com/app/555222".into(),
                    ..Default::default()
                }],
                ..Default::default()
            });
            s.store_ext.offer_busy.insert("1".into());
            s.store_ext.gg_opening = true;
            s.notice = None;
        });
        rt.frame(2.0 / 60.0);

        let (ox, oy) = rt.find("sg-offer-1").expect("busy offer");
        rt.pointer_down(ox, oy);
        rt.pointer_up(ox, oy);
        let (gx, gy) = rt.find("sg-ggdeals").expect("busy ggdeals");
        rt.pointer_down(gx, gy);
        rt.pointer_up(gx, gy);
        rt.frame(3.0 / 60.0);
        assert!(
            rt.state.notice.is_none(),
            "busy offer and GG.deals buttons must not fire handlers"
        );
    }

    #[test]
    fn store_home_idle_has_zero_commits_and_never_rotates() {
        use crate::shell;
        use exo_rpc::StoreShelf;
        use rune::{Env, Runtime};

        let tiles: Vec<StoreTile> = (0..8)
            .map(|i| StoreTile {
                app_id: format!("{}", 1000 + i),
                name: format!("Featured Game {i}"),
                price_text: Some("$19.99".into()),
                ..Default::default()
            })
            .collect();
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.settings.reduce_motion = false;
        s.chrome.window_focused = true;
        s.pc.mouse_panel_window_visible = true;
        s.store_ext.room_visible_since = None;
        s.store_home = Some(StoreHome {
            ok: true,
            hero: tiles.iter().take(6).cloned().collect(),
            shelves: vec![
                StoreShelf {
                    id: "top-sellers".into(),
                    title: "Top sellers".into(),
                    items: tiles.clone(),
                },
                StoreShelf {
                    id: "most-wishlisted".into(),
                    title: "Most wishlisted".into(),
                    items: tiles.iter().rev().cloned().collect(),
                },
            ],
            ..Default::default()
        });
        s.store_ensure_shelf_slots(2);

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.check_live_only(false);
        rt.poll = Some(|st, now, tx| {
            let art = st.tick_art(now, tx);
            let store = st.store_tick_with_tx(now, Some(tx));
            art || store
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.016);
        assert!(rt.presented("hero-dot-5").is_some());
        assert!(rt.a11y_json().contains("1 of 6"));

        let before = rune::commit_generation();
        for _ in 0..50 {
            rt.frame(0.1);
        }
        rt.frame(30.0);
        assert_eq!(
            rune::commit_generation() - before,
            0,
            "an idle Store home must perform zero commits"
        );
        assert_eq!(rt.state.store_hero_index, 0);
        assert!(
            rt.wake_deadline().is_none(),
            "an idle Store home must schedule no wake, got {:?}",
            rt.wake_deadline()
        );
    }

    #[test]
    fn store_html_entities_decode_once_at_entry() {
        use crate::shell;
        use exo_rpc::{StoreShelf, StoreSpec};
        use rune::{Env, Runtime};

        assert_eq!(
            decode_html_entities("Hela: of Mice &amp; Magic"),
            "Hela: of Mice & Magic"
        );
        assert_eq!(
            decode_html_entities("Tom&#39;s &quot;Rock &amp; Roll&quot; &lt;2&gt; &#x27;99"),
            "Tom's \"Rock & Roll\" <2> '99"
        );
        assert_eq!(
            decode_html_entities("R&D &unknown; &amp;lt; &nbsp;&mdash;&trade;"),
            "R&D &unknown; &lt;  —™"
        );

        let mut home = StoreHome {
            ok: true,
            hero: vec![StoreTile {
                app_id: "3161310".into(),
                name: "Hela: of Mice &amp; Magic".into(),
                ..Default::default()
            }],
            shelves: vec![StoreShelf {
                id: "wishlisted".into(),
                title: "Most wishlisted &amp; anticipated".into(),
                items: vec![StoreTile {
                    app_id: "3161310".into(),
                    name: "Hela: of Mice &amp; Magic".into(),
                    ..Default::default()
                }],
            }],
            ..Default::default()
        };
        sanitize_store_home(&mut home);
        assert_eq!(home.hero[0].name, "Hela: of Mice & Magic");
        assert_eq!(home.shelves[0].title, "Most wishlisted & anticipated");
        assert_eq!(home.shelves[0].items[0].name, "Hela: of Mice & Magic");

        let mut game = StoreGame {
            ok: true,
            app_id: "3161310".into(),
            name: "Hela: of Mice &amp; Magic".into(),
            description: Some("A tale of mice &amp; magic&#39;s wonder.".into()),
            tags: vec!["Action &amp; Adventure".into(), "Co-op".into()],
            developers: vec!["Windup &amp; Friends".into()],
            specs: vec![StoreSpec {
                label: "OS".into(),
                minimum: Some("Windows 10 &amp; newer".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        sanitize_store_game(&mut game);
        assert_eq!(game.name, "Hela: of Mice & Magic");
        assert_eq!(
            game.description.as_deref(),
            Some("A tale of mice & magic's wonder.")
        );
        assert_eq!(game.tags[0], "Action & Adventure");
        assert_eq!(game.developers[0], "Windup & Friends");
        assert_eq!(game.specs[0].minimum.as_deref(), Some("Windows 10 & newer"));

        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.store_home = Some(home);
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let a11y = rt.a11y_json();
        assert!(a11y.contains("Hela: of Mice & Magic"));
        assert!(!a11y.contains("&amp;"));

        let mut sale_state = AppState::with_demo_games();
        sale_state.apply_store_sale(StoreSaleEvent {
            app_id: "3161310".into(),
            name: "Hela: of Mice &amp; Magic".into(),
            final_cents: Some(1999),
            discount: 20,
            currency: Some("USD".into()),
            price: Some("$19.99".into()),
        });
        assert!(
            sale_state
                .notice
                .as_deref()
                .is_some_and(|n| n.contains("Hela: of Mice & Magic") && !n.contains("&amp;"))
        );
    }

    #[test]
    fn game_page_tab_order_starts_at_back_then_buy_then_media() {
        use crate::shell;
        use rune::{Env, Key, Runtime};

        for (win_w, win_h) in [(1920.0_f32, 1080.0_f32), (1280.0_f32, 800.0_f32)] {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Store);
            s.open_store_game("976730");
            s.store_game = Some(StoreGame {
                ok: true,
                app_id: "976730".into(),
                name: "Halo: The Master Chief Collection".into(),
                offers: vec![StoreOffer {
                    store: "1".into(),
                    name: "Steam".into(),
                    final_cents: Some(999),
                    currency: Some("USD".into()),
                    price_text: Some("$9.99".into()),
                    url: "https://store.steampowered.com/app/976730".into(),
                    ..Default::default()
                }],
                screenshots: vec![
                    "https://shared.fastly.steamstatic.com/s0.jpg".into(),
                    "https://shared.fastly.steamstatic.com/s1.jpg".into(),
                ],
                ..Default::default()
            });
            s.store_ext.shown_media = Some(ShownMedia::Screenshot(0));

            let mut rt = Runtime::new(s, shell::view, (win_w, win_h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);

            let (buy_rect, _) = rt.presented("sg-offer-1").expect("buy");
            let (strip_rect, _) = rt.presented("sg-media-strip").expect("media strip");
            assert!(
                buy_rect[1] + buy_rect[3] < strip_rect[1],
                "the buy row must sit above the media strip at {win_w}x{win_h}: buy={buy_rect:?} strip={strip_rect:?}"
            );

            rt.update(|_, tx| {
                tx.focus("sg-back", true);
            });
            rt.frame(3.0 / 60.0);

            let mut order: Vec<String> = Vec::new();
            let mut cur_key = None;
            rt.update(|_, tx| cur_key = tx.focused().map(ToString::to_string));
            if let Some(k) = cur_key {
                order.push(k);
            }
            for step in 0..12 {
                rt.key(rune::KeyEvent {
                    key: Key::Tab,
                    mods: rune::Mods::default(),
                });
                rt.frame((4 + step) as f64 / 60.0);
                let mut k = None;
                rt.update(|_, tx| k = tx.focused().map(ToString::to_string));
                if let Some(key) = k {
                    order.push(key);
                }
            }

            let idx = |needle: &str| {
                order
                    .iter()
                    .position(|k| k == needle)
                    .unwrap_or_else(|| panic!("missing {needle} in tab order {order:?}"))
            };
            let back_i = idx("sg-back");
            let offer_i = idx("sg-offer-1");
            let wish_i = idx("sg-wishlist");
            let media_i = order
                .iter()
                .position(|k| k.starts_with("sg-thumb-"))
                .unwrap_or_else(|| panic!("missing media control in tab order {order:?}"));
            let gg_i = idx("sg-ggdeals");
            assert!(
                back_i < offer_i && offer_i < wish_i && wish_i < media_i && media_i < gg_i,
                "expected back -> buy buttons -> media -> price rows at {win_w}x{win_h}, got {order:?}"
            );
        }
    }

    #[test]
    fn media_strip_shows_whole_tiles_pages_through_the_rest_and_rings_are_not_clipped() {
        use crate::shell;
        use rune::{Env, Runtime};

        for (win_w, win_h) in [(1280.0_f32, 800.0_f32), (1920.0_f32, 1080.0_f32)] {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Store);
            s.open_store_game("976730");
            s.store_game = Some(StoreGame {
                ok: true,
                app_id: "976730".into(),
                name: "Halo".into(),
                screenshots: (0..12)
                    .map(|i| format!("https://shared.fastly.steamstatic.com/s{i}.jpg"))
                    .collect(),
                ..Default::default()
            });
            s.store_ext.page_needs_focus = false;
            let mut rt = Runtime::new(s, shell::view, (win_w, win_h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let metrics = crate::store_media::strip_metrics(&rt.state);
            let (strip, _) = rt.presented("sg-media-strip").expect("strip");
            assert!(
                strip[0] + strip[2] <= win_w - PAGE_X + exo_kit::SHELF_ROOM_X + 0.5,
                "the strip must stay inside the page: {strip:?}"
            );
            let (first, _) = rt.presented("sg-thumb-shot-0").expect("first");
            let (last, _) = rt
                .presented(&format!("sg-thumb-shot-{}", metrics.columns - 1))
                .expect("last whole tile");
            assert!((first[0] - PAGE_X).abs() <= 0.5, "{first:?}");
            assert!(
                (last[0] + last[2] - (win_w - PAGE_X)).abs() <= 0.5,
                "whole tiles must end on the page edge: {last:?}"
            );
            let ring = exo_kit::ART_RING_GAP
                + exo_kit::ART_RING_WIDTH
                + exo_kit::FOCUS_RING_OFFSET
                + exo_kit::FOCUS_RING_WIDTH;
            assert!(
                first[0] - ring >= strip[0] && first[1] - ring >= strip[1],
                "a selection and focus ring must have room: tile={first:?} strip={strip:?}"
            );
            assert!(rt.presented("sg-media-prev").is_none());

            let (nx, ny) = rt.find("sg-media-next").expect("next");
            rt.pointer_move(nx, ny);
            rt.pointer_down(nx, ny);
            rt.pointer_up(nx, ny);
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
            rt.settle_all();
            rt.frame(4.0 / 60.0);
            assert!(rt.state.store_ext.media_x >= metrics.stride());
            assert!(rt.presented("sg-media-prev").is_some());
        }
    }

    #[test]
    fn specs_card_hides_empty_recommended_column_and_empty_rows_and_caps_verdict() {
        use crate::shell;
        use exo_rpc::StoreSpec;
        use rune::{Env, Runtime};

        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.open_store_game("976730");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "976730".into(),
            name: "Halo: The Master Chief Collection".into(),
            fit: Some("recommended".into()),
            specs: vec![
                StoreSpec {
                    label: "OS".into(),
                    minimum: Some("Windows 7".into()),
                    recommended: None,
                    mine: Some("Windows 11".into()),
                    meets: Some("minimum".into()),
                },
                StoreSpec {
                    label: "Processor".into(),
                    minimum: Some("Phenom II · i3-550".into()),
                    recommended: None,
                    mine: Some("Ryzen 5 5600X".into()),
                    meets: Some("minimum".into()),
                },
                StoreSpec {
                    label: "Graphics".into(),
                    minimum: Some("HD 6850".into()),
                    recommended: None,
                    mine: Some("RTX 3070".into()),
                    meets: Some("minimum".into()),
                },
                StoreSpec {
                    label: "Memory".into(),
                    minimum: None,
                    recommended: None,
                    mine: None,
                    meets: None,
                },
                StoreSpec {
                    label: "Storage".into(),
                    minimum: Some("43 GB".into()),
                    recommended: None,
                    mine: Some("630 GB free".into()),
                    meets: Some("minimum".into()),
                },
                StoreSpec {
                    label: "DirectX".into(),
                    minimum: Some("DirectX 11".into()),
                    recommended: None,
                    mine: Some("DirectX 12".into()),
                    meets: Some("minimum".into()),
                },
                StoreSpec {
                    label: "Network".into(),
                    minimum: Some("Broadband".into()),
                    recommended: None,
                    mine: Some("Online".into()),
                    meets: Some("minimum".into()),
                },
            ],
            ..Default::default()
        });

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.presented("sg-spec-col-recommended").is_none(),
            "Recommended column must be hidden when no spec provides Recommended values"
        );
        assert!(
            rt.presented("sg-spec-row-3").is_none(),
            "Memory row with no values in any shown column must be hidden"
        );
        for row_idx in [0, 1, 2, 4, 5, 6] {
            assert!(
                rt.presented(&format!("sg-spec-row-{row_idx}")).is_some(),
                "populated spec row {row_idx} must render"
            );
        }
        let a11y = rt.a11y_json();
        assert!(!a11y.contains("Recommended"));
        assert!(a11y.contains("Meets minimum"));
        assert!(!a11y.contains("Runs at recommended"));
        assert!(!a11y.contains("Runs it well"));
    }

    #[test]
    fn evicted_store_game_page_recovers_on_return_and_never_stays_skeleton() {
        use crate::shell;
        use rune::{Env, Runtime};

        let mut s = AppState::with_demo_games();
        s.set_clock_secs(10.0);
        s.switch_room(Room::Store);
        s.open_store_game("4001890");
        s.store_ext.seed = Some(StoreTile {
            app_id: "4001890".into(),
            name: "How to Fish".into(),
            price_text: Some("$7.99".into()),
            ..Default::default()
        });
        s.store_ext.recent_reviews = Some(StoreRecentReviews {
            ok: true,
            word: Some("Overwhelmingly Positive".into()),
            percent: Some(98),
            count: 22600,
        });
        assert!(s.store_game.is_some());

        s.set_clock_secs(20.0);
        s.switch_room(Room::Devices);
        assert!(s.prune_inactive_rooms(1200.0, false));
        assert!(s.store_game.is_none());
        assert!(s.store_offers.is_none());
        assert!(s.store_ext.seed.is_some());

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (sx, sy) = rt.find("nav-store").expect("nav-store");
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        assert!(
            rt.state.store_game.is_some(),
            "returning to Store after room eviction must reload the open game page"
        );
        assert!(
            rt.presented("sg-media-wait-stage").is_none(),
            "evicted game page must not remain stuck on grey media skeleton"
        );
        assert!(!rt.a11y_json().contains("Loading description"));

        let mut s_conn = AppState::with_demo_games();
        s_conn.status = HostStatus::Connected;
        s_conn.set_clock_secs(10.0);
        s_conn.switch_room(Room::Store);
        s_conn.store_ext.seed = Some(StoreTile {
            app_id: "4001890".into(),
            name: "How to Fish".into(),
            price_text: Some("$7.99".into()),
            ..Default::default()
        });
        let full_game = StoreGame {
            ok: true,
            app_id: "4001890".into(),
            name: "How to Fish".into(),
            description: Some("Catch fish and fight bosses.".into()),
            ..Default::default()
        };
        s_conn.store_keep_cached_game(full_game.clone(), 10.0);
        s_conn.store_game = Some(full_game);
        s_conn.set_clock_secs(20.0);
        s_conn.switch_room(Room::Library);
        assert!(s_conn.prune_inactive_rooms(1200.0, false));
        assert!(s_conn.store_game.is_none());
        assert!(!s_conn.store_ext.game_loading);

        s_conn.set_clock_secs(1205.0);
        s_conn.switch_room(Room::Store);
        assert!(
            s_conn.store_ext.game_loading,
            "connected host return after 20 min must restart store.game fetch instead of staying idle on skeletons"
        );

        let mut s_search = AppState::with_demo_games();
        s_search.set_clock_secs(10.0);
        s_search.switch_room(Room::Store);
        s_search.store_query.text = "cyber".into();
        s_search.store_ext.search_observed_query = "cyber".into();
        s_search.store_run_search_now("cyber".into());
        assert!(s_search.store_search_results.is_some());
        s_search.set_clock_secs(20.0);
        s_search.switch_room(Room::Library);
        assert!(s_search.prune_inactive_rooms(1200.0, false));
        assert!(s_search.store_search_results.is_none());
        s_search.set_clock_secs(1205.0);
        s_search.switch_room(Room::Store);
        assert!(
            s_search.store_search_results.is_some(),
            "returning to Store after eviction must recover search results"
        );
    }

    #[test]
    fn about_card_inlines_bullets_renders_allowed_images_and_drops_orphan_captions() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::shell;
        use rune::{Env, ImageCache, Runtime};

        let raw_about = "A 1-4 player physics based fishing simulator.\n\nHere is a gif:\n\nWhat you do in the game:\n\n•\n\nFish fish, kill fish, sell fish\n\n•\n\nFight bosses\n\nCombat preview:\n\n![image](https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4001890/extras/preview.png)\n\nBroken preview:\n\n![image](https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4001890/extras/broken.png)\n\nDisallowed host:\n\n![image](https://evil.example/pic.png)\n\nAnother one:\n\nThree why not:\n\nOk four:";

        let blocks = parse_about_blocks(raw_about);
        assert!(
            blocks
                .iter()
                .any(|b| matches!(b, AboutBlock::Text(t) if t.contains("• Fish fish, kill fish, sell fish\n• Fight bosses"))),
            "bullets must sit inline with their item text: {blocks:?}"
        );
        assert!(
            blocks
                .iter()
                .any(|b| matches!(b, AboutBlock::Text(t) if t == "What you do in the game:")),
            "list heading before real bullets must stay: {blocks:?}"
        );
        for orphan in [
            "Here is a gif:",
            "Disallowed host:",
            "Another one:",
            "Three why not:",
            "Ok four:",
        ] {
            assert!(
                !blocks
                    .iter()
                    .any(|b| matches!(b, AboutBlock::Text(t) if t.contains(orphan))),
                "orphan caption {orphan:?} must be dropped: {blocks:?}"
            );
        }
        assert!(blocks.iter().any(|b| matches!(
            b,
            AboutBlock::Image(u) if u.ends_with("/preview.png")
        )));

        let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 32 << 20);
        let preview_img = cache.rgba(320, 180, vec![180u8; 320 * 180 * 4]);
        let _ = preview_img.wait();

        let mut s = AppState::with_demo_games();
        s.image_cache = Some(cache);
        let mut game = StoreGame {
            ok: true,
            app_id: "4001890".into(),
            name: "How to Fish".into(),
            description: Some(raw_about.into()),
            screenshots: vec!["https://shared.akamai.steamstatic.com/s0.jpg".into()],
            ..Default::default()
        };
        sanitize_store_game(&mut game);
        s.switch_room(Room::Store);
        s.open_store_game("4001890");
        s.store_game = Some(game);

        let dim = bucket_dim(600.0);
        let ok_url = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4001890/extras/preview.png";
        let ok_key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(ok_url));
        let bad_url = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4001890/extras/broken.png";
        let bad_key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(bad_url));
        {
            let mut imgs = s.images.borrow_mut();
            imgs.insert(ok_key, Some(preview_img), CacheRoom::Store, dim, 1.0);
            imgs.insert(bad_key, None, CacheRoom::Store, dim, 1.0);
        }

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y = rt.a11y_json();
        assert!(a11y.contains("• Fish fish, kill fish, sell fish"));
        assert!(a11y.contains("What you do in the game:"));
        assert!(a11y.contains("Combat preview:"));
        assert!(!a11y.contains("Here is a gif:"));
        assert!(!a11y.contains("Broken preview:"));
        assert!(!a11y.contains("Another one:"));
        assert!(!a11y.contains("Ok four:"));
        assert!(!a11y.contains("•\n"));

        let img_rect = (0..10)
            .find_map(|i| rt.presented(&format!("sg-about-img-{i}")))
            .map(|(r, _)| r)
            .expect("allowed description image must be presented");
        assert!(
            img_rect[2] > 100.0 && img_rect[3] > 50.0 && img_rect[3] <= 221.0,
            "description image must render at a sensible bounded size: {img_rect:?}"
        );
    }

    #[test]
    fn scrolled_store_page_turns_the_top_bar_to_glass_above_scrolled_content() {
        use crate::shell;
        use rune::{Env, Runtime};

        let long_about = (0..30)
            .map(|i| format!("Paragraph {i}: detailed gameplay text that scrolls beneath the top bar when reading."))
            .collect::<Vec<_>>()
            .join("\n\n");

        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.open_store_game("4001890");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "4001890".into(),
            name: "How to Fish".into(),
            description: Some(long_about),
            screenshots: vec!["https://shared.akamai.steamstatic.com/s0.jpg".into()],
            ..Default::default()
        });

        let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 32 << 20);
        let art = cache.rgba(64, 36, vec![140u8; 64 * 36 * 4]);
        let _ = art.wait();
        let dim = crate::image_cache::bucket_dim(1440.0);
        let key = format!(
            "rem:{}@{dim:.0}",
            remote_art::canonical_cache_key(&StoreArt::steam_url("4001890", "hero"))
        );
        s.images.borrow_mut().insert(
            key,
            Some(art),
            crate::image_cache::CacheRoom::Store,
            dim,
            1.0,
        );
        s.image_cache = Some(cache);

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("store-bar-glass")
                .is_none_or(|(_, op)| op < 0.01),
            "a Store page at rest must show its art with no band over it"
        );
        assert!(
            rt.presented("shell-top-fade").is_none(),
            "the solid top fade must not cover Store art"
        );

        rt.update(|_, tx| {
            tx.scroll_to_instant("room-store-scroll", 0.0, 640.0);
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        let (glass, opacity) = rt
            .presented("store-bar-glass")
            .expect("scrolled Store content needs a glass backing under the top bar");
        assert!(opacity > 0.99, "opacity={opacity}");
        assert!(glass[0].abs() <= 1.0 && glass[1].abs() <= 1.0);
        assert!(glass[2] >= 1295.0);
        assert!(
            (glass[3] - TOP_BAR_H).abs() <= 0.5,
            "top bar backing must cover the full titlebar height: {glass:?}"
        );
        let glass_idx = rt
            .instances
            .iter()
            .position(|inst| {
                inst.params[1] == rune::render::KIND_LIQUID_GLASS
                    && inst.rect[0] <= 1.0
                    && inst.rect[1] <= 1.0
                    && inst.rect[2] >= 1295.0
                    && (inst.rect[3] - TOP_BAR_H).abs() <= 5.0
            })
            .expect("glass backing draw instance");
        let (nav_rect, _) = rt.presented("nav-capsule").expect("nav-capsule presented");
        let nav_idx = rt
            .instances
            .iter()
            .rposition(|inst| {
                inst.rect[0] >= nav_rect[0] - 2.0
                    && inst.rect[0] + inst.rect[2] <= nav_rect[0] + nav_rect[2] + 2.0
                    && inst.rect[1] >= nav_rect[1] - 2.0
                    && inst.rect[1] + inst.rect[3] <= nav_rect[1] + nav_rect[3] + 2.0
            })
            .expect("nav-capsule child draw instance");
        assert!(
            rt.instances
                .iter()
                .take(glass_idx)
                .any(|inst| inst.rect[1] < TOP_BAR_H - 4.0 && inst.rect[0] > 40.0),
            "scrolled Store content must pass beneath the backing in this test"
        );
        assert!(
            glass_idx < nav_idx,
            "the backing must paint beneath top-bar controls: {glass_idx} {nav_idx}"
        );
    }

    #[test]
    fn about_card_normalizes_non_breaking_and_soft_hyphens_for_geist_and_a11y() {
        use crate::shell;
        use rune::{Env, Runtime};

        let _fonts = rune::text::with_fonts(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
        let raw_about = "Fan\u{2011}favorite squad returns in an all&#8209;new, close\u{2010}quarters, cover\u{2011}based battle re\u{00AD}imagined to dis&shy;cover.";

        let mut game = StoreGame {
            ok: true,
            app_id: "3010850".into(),
            name: "Gears of War: E-Day".into(),
            description: Some(raw_about.into()),
            screenshots: vec!["https://shared.akamai.steamstatic.com/s0.jpg".into()],
            ..Default::default()
        };
        sanitize_store_game(&mut game);
        let sanitized = game.description.as_deref().expect("description");
        assert_eq!(
            sanitized,
            "Fan-favorite squad returns in an all-new, close-quarters, cover-based battle reimagined to discover."
        );

        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.open_store_game("3010850");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "3010850".into(),
            name: "Gears of War: E-Day".into(),
            description: Some(
                "Fan\u{2011}favorite all\u{2011}new close\u{2010}quarters cover\u{2011}based re\u{00AD}imagined."
                    .into(),
            ),
            screenshots: vec!["https://shared.akamai.steamstatic.com/s0.jpg".into()],
            ..Default::default()
        });

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y = rt.a11y_json();
        for expected in [
            "Fan-favorite",
            "all-new",
            "close-quarters",
            "cover-based",
            "reimagined",
        ] {
            assert!(
                a11y.contains(expected),
                "a11y must contain normalized {expected:?}: {a11y}"
            );
        }
        for bad in [
            "\u{2011}",
            "\u{2010}",
            "\u{00AD}",
            "Fanfavorite",
            "allnew",
            "closequarters",
        ] {
            assert!(!a11y.contains(bad), "a11y must not contain {bad:?}: {a11y}");
        }
    }

    #[test]
    fn specs_card_does_not_claim_recommended_when_core_row_is_unjudged() {
        use crate::shell;
        use exo_rpc::StoreSpec;
        use rune::{Env, Runtime};

        let valheim_specs = |cpu_meets: Option<&str>, mem_meets: Option<&str>| {
            vec![
                StoreSpec {
                    label: "OS".into(),
                    minimum: Some("Windows 10".into()),
                    recommended: Some("Windows 10".into()),
                    mine: Some("Windows 11".into()),
                    meets: Some("recommended".into()),
                },
                StoreSpec {
                    label: "Processor".into(),
                    minimum: Some("2.6 GHz Quad Core".into()),
                    recommended: Some("i5 3GHz or Ryzen 5 3GHz".into()),
                    mine: Some("Ryzen 5 5600X".into()),
                    meets: cpu_meets.map(Into::into),
                },
                StoreSpec {
                    label: "Graphics".into(),
                    minimum: Some("GTX 950 · HD 7970".into()),
                    recommended: Some("GTX 1060 · RX 580".into()),
                    mine: Some("RTX 3070".into()),
                    meets: Some("recommended".into()),
                },
                StoreSpec {
                    label: "Memory".into(),
                    minimum: Some("8 GB".into()),
                    recommended: Some("16 GB".into()),
                    mine: Some("16 GB".into()),
                    meets: mem_meets.map(Into::into),
                },
                StoreSpec {
                    label: "Storage".into(),
                    minimum: Some("1 GB".into()),
                    recommended: Some("1 GB".into()),
                    mine: Some("625 GB free".into()),
                    meets: Some("recommended".into()),
                },
                StoreSpec {
                    label: "DirectX".into(),
                    minimum: Some("DirectX 11".into()),
                    recommended: Some("DirectX 11".into()),
                    mine: Some("DirectX 12".into()),
                    meets: Some("recommended".into()),
                },
                StoreSpec {
                    label: "Network".into(),
                    minimum: None,
                    recommended: Some("Broadband".into()),
                    mine: Some("Online".into()),
                    meets: Some("recommended".into()),
                },
            ]
        };

        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.open_store_game("892970");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "892970".into(),
            name: "Valheim".into(),
            fit: Some("recommended".into()),
            specs: valheim_specs(None, Some("recommended")),
            ..Default::default()
        });

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y_unjudged = rt.a11y_json();
        assert!(a11y_unjudged.contains("Ryzen 5 5600X"));
        assert!(
            !a11y_unjudged.contains("Runs at recommended"),
            "badge must not claim Runs at Recommended when Processor row is unjudged: {a11y_unjudged}"
        );
        assert!(!a11y_unjudged.contains("Meets minimum"));

        rt.update(|st, _| {
            if let Some(ref mut g) = st.store_game {
                g.specs = valheim_specs(Some("recommended"), Some("recommended"));
            }
        });
        rt.frame(2.0 / 60.0);
        assert!(rt.a11y_json().contains("Runs at recommended"));

        rt.update(|st, _| {
            if let Some(ref mut g) = st.store_game {
                g.fit = Some("below".into());
                g.specs = valheim_specs(None, Some("below"));
            }
        });
        rt.frame(3.0 / 60.0);
        assert!(rt.a11y_json().contains("Below minimum"));
    }

    #[test]
    fn about_card_renders_section_headings_with_section_style_and_spacing() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::shell;
        use rune::{Env, ImageCache, Runtime};

        let raw_about = "## Medieval Paris, Where the Tolling Bells Herald the End\n\n1499. Paris is engulfed in flames.\n\n## Satisfying Whip Action\n\nCastlevania's iconic whip action is more satisfying than ever!\n\n## Broken clip:\n\n![image](https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4231820/extras/broken.png)\n\n## Diverse Bosses and the Arcana System\n\nFace-off against legendary bosses.";
        let blocks = parse_about_blocks(raw_about);
        assert!(matches!(
            blocks.first(),
            Some(AboutBlock::Heading(h)) if h == "Medieval Paris, Where the Tolling Bells Herald the End"
        ));
        assert!(blocks.iter().any(|b| matches!(
            b,
            AboutBlock::Heading(h) if h == "Satisfying Whip Action"
        )));
        assert!(blocks.iter().any(|b| matches!(
            b,
            AboutBlock::Heading(h) if h == "Diverse Bosses and the Arcana System"
        )));

        let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 32 << 20);
        let mut s = AppState::with_demo_games();
        s.image_cache = Some(cache);
        let mut game = StoreGame {
            ok: true,
            app_id: "4231820".into(),
            name: "Castlevania: Belmont's Curse".into(),
            description: Some(raw_about.into()),
            screenshots: vec!["https://shared.akamai.steamstatic.com/s0.jpg".into()],
            ..Default::default()
        };
        sanitize_store_game(&mut game);
        s.switch_room(Room::Store);
        s.open_store_game("4231820");
        s.store_game = Some(game);

        let dim = bucket_dim(600.0);
        let bad_url = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4231820/extras/broken.png";
        let bad_key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(bad_url));
        s.images
            .borrow_mut()
            .insert(bad_key, None, CacheRoom::Store, dim, 1.0);

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (h0_rect, _) = rt
            .presented("sg-about-heading-0")
            .expect("first section heading must be presented");
        let (h2_rect, _) = rt
            .presented("sg-about-heading-2")
            .expect("second section heading must be presented");
        assert!(
            h2_rect[1] > h0_rect[1] + h0_rect[3] + 16.0,
            "subsequent section heading must sit below previous paragraph with spacing: h0={h0_rect:?} h2={h2_rect:?}"
        );
        let a11y = rt.a11y_json();
        assert!(a11y.contains("Satisfying Whip Action"));
        assert!(a11y.contains("Diverse Bosses and the Arcana System"));
        assert!(!a11y.contains("## "));
        assert!(!a11y.contains("Broken clip:"));
    }
}
