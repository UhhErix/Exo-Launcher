use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameInclude {
    #[serde(default)]
    pub app_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaytimeKind {
    #[default]
    Exact,
    LowerBound,
    Estimated,
    Tracked,
}

impl PlaytimeKind {
    pub fn from_bits(bits: u8) -> Self {
        match bits & 0x3 {
            1 => Self::LowerBound,
            2 => Self::Estimated,
            3 => Self::Tracked,
            _ => Self::Exact,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaytimeSeedReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub playtime_minutes: u64,
    #[serde(default)]
    pub playtime_kind: PlaytimeKind,
    #[serde(default)]
    pub seed_minutes: Option<u64>,
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameVariant {
    #[serde(default, deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub store: String,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub owned: bool,
    #[serde(default)]
    pub entitlement_state: Option<String>,
    #[serde(default)]
    pub update_available: bool,
    #[serde(default)]
    pub can_install: bool,
    #[serde(default)]
    pub primary_action: Option<String>,
    #[serde(default)]
    pub launch_target: Option<String>,
    #[serde(default)]
    pub playtime_minutes: Option<u64>,
    #[serde(default)]
    pub playtime_kind: PlaytimeKind,
    #[serde(default)]
    pub last_played_utc: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub status: String,
    #[serde(default)]
    pub is_running: bool,
    #[serde(default)]
    pub can_stop: bool,
    #[serde(default)]
    pub playtime_seed_minutes: Option<u64>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub size_approximate: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deps: Vec<String>,
    #[serde(default)]
    pub launch_note: Option<String>,
    #[serde(default)]
    pub family_shared: bool,
    #[serde(default)]
    pub shared_by: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub includes: Vec<GameInclude>,
    #[serde(default)]
    pub buy_url: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tags: Vec<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub anti_cheat_class: crate::anticheat::AntiCheatClass,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub id: String,
    pub title: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub store: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub stores: Vec<String>,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub owned: bool,
    #[serde(default)]
    pub entitlement_state: Option<String>,
    #[serde(default)]
    pub update_available: bool,
    #[serde(default)]
    pub can_install: bool,
    #[serde(default)]
    pub primary_action: Option<String>,
    #[serde(default)]
    pub canonical_title_key: Option<String>,
    #[serde(default)]
    pub selected_variant_id: Option<String>,
    #[serde(default)]
    pub buy_url: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub cover_source: Option<String>,
    #[serde(default)]
    pub hero_url: Option<String>,
    #[serde(default)]
    pub launch_target: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub includes: Vec<GameInclude>,
    #[serde(default)]
    pub anti_cheat_class: crate::anticheat::AntiCheatClass,
    #[serde(default, deserialize_with = "null_as_default")]
    pub variants: Vec<GameVariant>,
    #[serde(default)]
    pub art_revision: Option<u64>,
    #[serde(default)]
    pub playtime_minutes: u64,
    #[serde(default)]
    pub playtime_kind: PlaytimeKind,
    #[serde(default)]
    pub playtime_seed_minutes: Option<u64>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub size_approximate: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deps: Vec<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub launch_note: Option<String>,
    #[serde(default)]
    pub family_shared: bool,
    #[serde(default)]
    pub shared_by: Option<String>,
    #[serde(default)]
    pub last_played_utc: Option<String>,
    #[serde(default)]
    pub is_running: bool,
    #[serde(default)]
    pub can_stop: bool,
    #[serde(default)]
    pub is_add_portable: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tags: Vec<String>,
}

impl From<Game> for GameVariant {
    fn from(game: Game) -> Self {
        Self {
            id: game.id,
            store: game.store,
            installed: game.installed,
            owned: game.owned,
            entitlement_state: game.entitlement_state,
            update_available: game.update_available,
            can_install: game.can_install,
            primary_action: game.primary_action,
            launch_target: game.launch_target,
            playtime_minutes: Some(game.playtime_minutes),
            playtime_kind: game.playtime_kind,
            last_played_utc: game.last_played_utc,
            status: game.status.unwrap_or_default(),
            is_running: game.is_running,
            can_stop: game.can_stop,
            playtime_seed_minutes: game.playtime_seed_minutes,
            size_bytes: game.size_bytes,
            size_approximate: game.size_approximate,
            deps: game.deps,
            launch_note: game.launch_note,
            family_shared: game.family_shared,
            shared_by: game.shared_by,
            includes: game.includes,
            buy_url: game.buy_url,
            tags: game.tags,
            anti_cheat_class: game.anti_cheat_class,
        }
    }
}

impl Game {
    pub fn for_copy(&self, copy: &GameVariant) -> Self {
        Self {
            id: copy.id.clone(),
            title: self.title.clone(),
            store: copy.store.clone(),
            stores: self.stores.clone(),
            installed: copy.installed,
            owned: copy.owned,
            entitlement_state: copy.entitlement_state.clone(),
            update_available: copy.update_available,
            can_install: copy.can_install,
            primary_action: copy.primary_action.clone(),
            canonical_title_key: self.canonical_title_key.clone(),
            selected_variant_id: Some(copy.id.clone()),
            buy_url: copy.buy_url.clone(),
            cover_url: self.cover_url.clone(),
            cover_source: self.cover_source.clone(),
            hero_url: self.hero_url.clone(),
            launch_target: copy.launch_target.clone(),
            includes: copy.includes.clone(),
            anti_cheat_class: copy.anti_cheat_class,
            variants: self.variants.clone(),
            art_revision: self.art_revision,
            playtime_minutes: copy.playtime_minutes.unwrap_or_default(),
            playtime_kind: copy.playtime_kind,
            playtime_seed_minutes: copy.playtime_seed_minutes,
            size_bytes: copy.size_bytes,
            size_approximate: copy.size_approximate,
            deps: copy.deps.clone(),
            status: (!copy.status.is_empty()).then(|| copy.status.clone()),
            launch_note: copy.launch_note.clone().filter(|note| !note.is_empty()),
            family_shared: copy.family_shared,
            shared_by: copy.shared_by.clone().filter(|_| copy.family_shared),
            last_played_utc: copy.last_played_utc.clone(),
            is_running: copy.is_running,
            can_stop: copy.can_stop,
            is_add_portable: copy.id.eq_ignore_ascii_case("local:add"),
            tags: copy.tags.clone(),
        }
    }
}

fn steam_app_id_from_text(value: &str) -> Option<&str> {
    fn digits(rest: &str) -> Option<&str> {
        let n = rest.bytes().take_while(u8::is_ascii_digit).count();
        (n > 0).then(|| &rest[..n])
    }

    if let Some(id) = value
        .strip_prefix("steam:")
        .or_else(|| value.strip_prefix("STEAM:"))
        .and_then(digits)
    {
        return Some(id);
    }
    if let Some((_, rest)) = value.split_once("/apps/")
        && let Some(id) = digits(rest)
    {
        return Some(id);
    }
    if value.contains("://") {
        for prefix in ["steam://rungameid/", "steam://launch/", "steam://install/"] {
            if let Some(idx) = value
                .as_bytes()
                .windows(prefix.len())
                .position(|w| w.eq_ignore_ascii_case(prefix.as_bytes()))
                && let Some(id) = digits(&value[idx + prefix.len()..])
            {
                return Some(id);
            }
        }
    }
    None
}

pub fn sanitize_cache_id(game_id: &str) -> String {
    game_id
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect()
}

impl Game {
    pub fn art_steam_app_id(&self) -> Option<&str> {
        if let Some(id) = self.includes.first().and_then(|inc| inc.app_id.as_deref())
            && !id.is_empty()
        {
            return Some(id);
        }
        if let Some(id) = steam_app_id_from_text(&self.id) {
            return Some(id);
        }
        if let Some(url) = self.cover_url.as_deref()
            && let Some(id) = steam_app_id_from_text(url)
        {
            return Some(id);
        }
        if let Some(target) = self.launch_target.as_deref()
            && let Some(id) = steam_app_id_from_text(target)
        {
            return Some(id);
        }
        for v in &self.variants {
            if let Some(id) = steam_app_id_from_text(&v.id) {
                return Some(id);
            }
            if let Some(target) = v.launch_target.as_deref()
                && let Some(id) = steam_app_id_from_text(target)
            {
                return Some(id);
            }
        }
        None
    }

    pub fn hero_cache_target(&self) -> String {
        if let Some(id) = self.includes.first().and_then(|inc| inc.app_id.as_deref())
            && !id.is_empty()
        {
            return format!("steam:{id}");
        }
        self.id.clone()
    }

    pub fn steam_hero_url(&self) -> Option<String> {
        let app_id = self.art_steam_app_id()?;
        Some(format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_hero.jpg"
        ))
    }

    /// Steam's double-size hero (3840 × 1240), which most games have; the plain one is the fallback.
    pub fn steam_hero_2x_url(&self) -> Option<String> {
        let app_id = self.art_steam_app_id()?;
        Some(format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_hero_2x.jpg"
        ))
    }

    pub fn steam_logo_url(&self) -> Option<String> {
        let app_id = self.art_steam_app_id()?;
        Some(format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app_id}/logo.png"
        ))
    }

    pub fn steam_portrait_url(&self) -> Option<String> {
        let app_id = self.art_steam_app_id()?;
        Some(format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_600x900.jpg"
        ))
    }

    pub fn portrait_art_candidates(&self) -> Vec<ArtCandidate> {
        let app_id = self.art_steam_app_id();
        let steam_cache_urls: Vec<String> = match app_id {
            Some(id) => [
                format!("{COVER_CACHE_ORIGIN}/{id}_2x.jpg"),
                format!("{COVER_CACHE_ORIGIN}/{id}.jpg"),
                format!("{COVER_CACHE_ORIGIN}/steam_{id}.jpg"),
            ]
            .into_iter()
            .map(|u| with_art_revision(&u, self.art_revision))
            .collect(),
            None => Vec::new(),
        };
        build_portrait_art_candidates(
            self.cover_url.as_deref(),
            self.art_revision,
            app_id,
            &steam_cache_urls,
        )
    }

    pub fn is_preloaded(&self) -> bool {
        self.status
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("preloaded"))
    }
}

pub const COVER_CACHE_ORIGIN: &str = "https://covers.exo-launcher.local";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtCandidate {
    pub url: String,
    pub derived: bool,
}

pub fn with_art_revision(url: &str, art_revision: Option<u64>) -> String {
    match art_revision {
        Some(rev)
            if rev > 0
                && url
                    .strip_prefix(COVER_CACHE_ORIGIN)
                    .is_some_and(|rest| rest.starts_with('/')) =>
        {
            let sep = if url.contains('?') { '&' } else { '?' };
            format!("{url}{sep}rev={rev}")
        }
        _ => url.to_string(),
    }
}

const SAFE_COVER_HOSTS: &[&str] = &[
    "gog-statics.com",
    "ddragon.leagueoflegends.com",
    "riotgames.com",
    "playvalorant.com",
    "leagueoflegends.com",
    "store-images.s-microsoft.com",
    "images-eds-ssl.xboxlive.com",
    "ubisoft.com",
    "ubi.com",
    "ea.com",
    "origin.com",
    "blizzard.com",
    "battle.net",
    "cdn.akamai.steamstatic.com",
];

fn https_authority(url: &str) -> Option<(&str, Option<&str>)> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    if let Some((host, port)) = authority.rsplit_once(':') {
        if host.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        Some((host, Some(port)))
    } else {
        Some((authority, None))
    }
}

fn https_host_is(url: &str, host: &str) -> bool {
    let Some((hostname, port)) = https_authority(url) else {
        return false;
    };
    if !matches!(port, None | Some("") | Some("443")) {
        return false;
    }
    if hostname.eq_ignore_ascii_case(host) {
        return true;
    }
    let hb = hostname.as_bytes();
    let tb = host.as_bytes();
    hb.len() > tb.len()
        && hb[hb.len() - tb.len() - 1] == b'.'
        && hb[hb.len() - tb.len()..].eq_ignore_ascii_case(tb)
}

fn is_official_epic_portrait_cdn(url: &str) -> bool {
    let Some((hostname, _)) = https_authority(url) else {
        return false;
    };
    hostname.eq_ignore_ascii_case("cdn1.epicgames.com")
        || hostname.eq_ignore_ascii_case("cdn2.unrealengine.com")
}

fn is_official_steam_portrait_cdn(url: &str) -> bool {
    let host_ok =
        https_host_is(url, "steamstatic.com") || https_host_is(url, "steamcdn-a.akamaihd.net");
    if !host_ok {
        return false;
    }
    if url.contains("library_hero")
        || url.contains("header.jpg")
        || url.contains("capsule_231")
        || url.contains("capsule_184")
        || url.contains("capsule_616")
        || url.contains("capsule_sm")
    {
        return false;
    }
    url.contains("library_600x900")
        || url.contains("library_capsule")
        || url.contains("portrait.png")
        || url.contains("library_600x900_schinese")
}

fn is_official_steam_hero_cdn(url: &str) -> bool {
    let host_ok =
        https_host_is(url, "steamstatic.com") || https_host_is(url, "steamcdn-a.akamaihd.net");
    host_ok
        && (url.contains("library_hero")
            || url.contains("page_bg_raw")
            || url.contains("page_bg_generated"))
}

fn is_official_steam_header_cdn(url: &str) -> bool {
    let host_ok =
        https_host_is(url, "steamstatic.com") || https_host_is(url, "steamcdn-a.akamaihd.net");
    host_ok
        && (url.contains("/header.jpg")
            || url.contains("/header_2x.jpg")
            || url.contains("capsule_616x353"))
}

pub fn is_safe_cover_url(url: &str, allow_hero: bool) -> bool {
    if url.is_empty() {
        return false;
    }
    if url.starts_with("data:image/")
        || url
            .strip_prefix(COVER_CACHE_ORIGIN)
            .is_some_and(|rest| rest.starts_with('/'))
    {
        return true;
    }
    if is_official_steam_portrait_cdn(url) || is_official_epic_portrait_cdn(url) {
        return true;
    }
    if allow_hero && (is_official_steam_hero_cdn(url) || is_official_steam_header_cdn(url)) {
        return true;
    }
    SAFE_COVER_HOSTS.iter().any(|host| https_host_is(url, host))
}

fn has_prefixed_token_suffix(lower: &str, token: &str, suffixes: &[u8]) -> bool {
    let bytes = lower.as_bytes();
    let tbytes = token.as_bytes();
    if bytes.len() < tbytes.len() + 1 {
        return false;
    }
    for i in 0..=bytes.len() - tbytes.len() {
        if &bytes[i..i + tbytes.len()] == tbytes {
            let start_ok = i == 0 || matches!(bytes[i - 1], b'/' | b'_');
            let end = i + tbytes.len();
            let end_ok = end < bytes.len() && suffixes.contains(&bytes[end]);
            if start_ok && end_ok {
                return true;
            }
        }
    }
    false
}

fn has_header_segment(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    let token = b"header";
    if bytes.len() < token.len() {
        return false;
    }
    for i in 0..=bytes.len() - token.len() {
        if &bytes[i..i + token.len()] == token {
            let start_ok = i == 0 || matches!(bytes[i - 1], b'/' | b'_');
            if !start_ok {
                continue;
            }
            let end = i + token.len();
            if end == bytes.len() {
                return true;
            }
            if bytes[end] == b'.' && end + 1 < bytes.len() && bytes[end + 1].is_ascii_alphanumeric()
            {
                return true;
            }
        }
    }
    false
}

fn has_product_tile_256(url: &str) -> bool {
    let bytes = url.as_bytes();
    let needle = b"product_tile_256";
    if bytes.len() < needle.len() {
        return false;
    }
    for i in 0..=bytes.len() - needle.len() {
        if &bytes[i..i + needle.len()] == needle {
            let next = i + needle.len();
            if next == bytes.len() || bytes[next] != b'0' {
                return true;
            }
        }
    }
    false
}

pub fn is_rejected_cover_url(url: &str, allow_hero: bool) -> bool {
    let lower = url.to_ascii_lowercase();
    let has_hero = has_prefixed_token_suffix(&lower, "hero", b"_./-");
    if allow_hero && has_hero {
        return false;
    }
    if allow_hero && is_official_steam_header_cdn(url) {
        return false;
    }
    has_hero
        || has_prefixed_token_suffix(&lower, "banner", b"_./-")
        || has_header_segment(&lower)
        || url.contains("capsule_231")
        || url.contains("capsule_184")
        || url.contains("capsule_sm")
        || url.contains("capsule_616")
        || url.contains("library_hero")
        || url.contains("product_card")
        || (url.contains("product_tile") && !has_product_tile_256(url))
}

fn push_unique_portrait(list: &mut Vec<ArtCandidate>, url: Option<&str>) {
    let Some(url) = url else {
        return;
    };
    if url.is_empty() || list.iter().any(|c| c.url == url) {
        return;
    }
    if !is_safe_cover_url(url, false) || is_rejected_cover_url(url, false) {
        return;
    }
    list.push(ArtCandidate {
        url: url.to_string(),
        derived: false,
    });
}

pub fn build_portrait_art_candidates(
    cover_url: Option<&str>,
    art_revision: Option<u64>,
    app_id: Option<&str>,
    steam_cache_urls: &[String],
) -> Vec<ArtCandidate> {
    let mut list = Vec::new();
    let raw = cover_url
        .filter(|u| !u.is_empty())
        .map(|u| with_art_revision(u, art_revision));
    let raw_is_hi_res = raw
        .as_deref()
        .is_some_and(|r| r.contains("custom_") || r.contains("_2x"));
    if raw_is_hi_res && let Some(ref raw_url) = raw {
        push_unique_portrait(&mut list, Some(raw_url.as_str()));
        if raw_url.contains("library_600x900_2x") {
            let fallback = raw_url.replace("library_600x900_2x", "library_600x900");
            push_unique_portrait(&mut list, Some(fallback.as_str()));
        }
    }
    if let Some(id) = app_id {
        let fastly =
            format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}");
        let base = format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{id}");
        for url in steam_cache_urls {
            if url.contains("_2x") {
                push_unique_portrait(&mut list, Some(url.as_str()));
            }
        }
        if !raw_is_hi_res {
            let fastly_2x = format!("{fastly}/library_600x900_2x.jpg");
            let base_2x = format!("{base}/library_600x900_2x.jpg");
            push_unique_portrait(&mut list, Some(fastly_2x.as_str()));
            push_unique_portrait(&mut list, Some(base_2x.as_str()));
            push_unique_portrait(&mut list, raw.as_deref());
        }
        for url in steam_cache_urls {
            push_unique_portrait(&mut list, Some(url.as_str()));
        }
        for url in [
            format!("{fastly}/library_600x900_2x.jpg"),
            format!("{fastly}/library_600x900.jpg"),
            format!("{fastly}/library_capsule.jpg"),
            format!("{base}/library_600x900_2x.jpg"),
            format!("{base}/library_600x900.jpg"),
            format!("{base}/library_capsule.jpg"),
        ] {
            push_unique_portrait(&mut list, Some(url.as_str()));
        }
        for store_url in [
            format!("{fastly}/header.jpg"),
            format!("{base}/header.jpg"),
            format!("{base}/capsule_616x353.jpg"),
        ] {
            if !list.iter().any(|c| c.url == store_url) {
                list.push(ArtCandidate {
                    url: store_url,
                    derived: true,
                });
            }
        }
    } else if !raw_is_hi_res {
        push_unique_portrait(&mut list, raw.as_deref());
    }
    list
}

impl Game {
    pub fn hours_label(&self) -> String {
        if self.playtime_minutes == 0 {
            return String::new();
        }
        if self.playtime_minutes < 60 {
            return format!("{}m played", self.playtime_minutes);
        }
        let hours = self.playtime_minutes as f64 / 60.0;
        if hours >= 10.0 {
            format!("{}h played", hours.round() as u64)
        } else {
            format!("{hours:.1}h played")
        }
    }

    pub fn size_label(&self) -> Option<String> {
        let bytes = self.size_bytes?;
        if bytes == 0 {
            return None;
        }
        const GB: f64 = 1024.0 * 1024.0 * 1024.0;
        const MB: f64 = 1024.0 * 1024.0;
        if (bytes as f64) >= GB {
            Some(format!("{:.1} GB", bytes as f64 / GB))
        } else {
            Some(format!("{} MB", (bytes as f64 / MB).round() as u64))
        }
    }

    pub fn store_display(&self) -> &'static str {
        store_label(&self.store)
    }
}

pub fn store_label(store: &str) -> &'static str {
    let mut buf = [0; 32];
    let Some(name) = buf.get_mut(..store.len()) else {
        return "Store";
    };
    name.copy_from_slice(store.as_bytes());
    name.make_ascii_lowercase();
    match &*name {
        b"steam" => "Steam",
        b"epic" | b"epic games store" => "Epic",
        b"gog" => "GOG",
        b"riot" => "Riot",
        b"xbox" => "Xbox",
        b"ea" => "EA",
        b"ubisoft" | b"ubisoft store" => "Ubisoft",
        b"battlenet" => "Battle.net",
        b"amazon" => "Amazon",
        b"rockstar" => "Rockstar",
        b"itch" => "itch.io",
        b"minecraft" => "Minecraft",
        b"roblox" => "Roblox",
        b"local" => "Local",
        _ => "Store",
    }
}

/// What the page's progress control can do with the transfer it shows. The
/// host answers for the live job, so the page never guesses a store from an id.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransferControl {
    /// Neither Pause nor a store page can manage this job (a Riot install, a
    /// local copy, any other store's own app).
    #[default]
    None,
    /// Exo runs the job: Pause stops it and Resume continues it.
    Pause,
    /// The store's own app runs it: the control opens `store_url`.
    OpenStore,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    #[serde(default)]
    pub game_id: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub phase: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub percent: f64,
    #[serde(default, deserialize_with = "null_as_default")]
    pub bytes_downloaded: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    pub bytes_to_download: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    pub bytes_per_second: u64,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub can_cancel: bool,
    /// True when Pause can stop this transfer: the jobs Exo runs itself. A
    /// store's own app (Steam) runs its download, so the page offers the way to
    /// that app instead of a Pause that would be refused.
    #[serde(default, deserialize_with = "null_as_default")]
    pub can_pause: bool,
    /// The host's route for this transfer: pause, open the store's page, or none.
    #[serde(default)]
    pub control: TransferControl,
    /// Where the store's own download page is, when `control` is OpenStore.
    #[serde(default)]
    pub store_url: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub is_active: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPayload {
    #[serde(default)]
    pub account_revision: u64,
    #[serde(default)]
    pub sequence: u64,
    #[serde(default)]
    pub queued_game_ids: Option<Vec<String>>,
    #[serde(default)]
    pub paused_downloads: Option<Vec<crate::events::PausedDownloadItem>>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub stores: Vec<crate::StoreStatus>,
    #[serde(default)]
    pub games: Vec<Game>,
    #[serde(default)]
    pub count: usize,
    #[serde(default)]
    pub sort_mode: Option<String>,
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default)]
    pub progress: Option<InstallProgress>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameGetReply {
    #[serde(default)]
    pub account_revision: u64,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub game: Option<Game>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameAchievementRow {
    #[serde(default)]
    pub unlocked_at_utc: Option<String>,
    #[serde(default)]
    pub global_unlock_percent: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub name: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub description: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub unlocked: bool,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameExtras {
    #[serde(default)]
    pub account_revision: u64,
    #[serde(default)]
    pub coverage_revision: u64,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub achievements_unlocked: Option<u32>,
    #[serde(default)]
    pub achievements_total: Option<u32>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub achievements: Vec<GameAchievementRow>,
    #[serde(default)]
    pub download_bytes: Option<u64>,
    #[serde(default)]
    pub install_location: Option<String>,
}

/// One Steam news or patch-note headline on the game page: title, date and link.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetailNews {
    #[serde(default, deserialize_with = "null_as_default")]
    pub title: String,
    #[serde(default)]
    pub date_utc: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub url: String,
}

/// One recently unlocked achievement with its rarity and unlock date, when the
/// store reports them.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetailAchievement {
    #[serde(default, deserialize_with = "null_as_default")]
    pub name: String,
    #[serde(default)]
    pub global_unlock_percent: Option<f64>,
    #[serde(default)]
    pub unlocked_at_utc: Option<String>,
}

/// The game page details record (game.details / game.detailsUpdated): store facts
/// fetched lazily and cached host-side, the player own facts merged fresh. Every
/// field optional; lists empty when no source had them. Dates are ISO-8601 UTC
/// strings except release_date (yyyy-MM-dd when the source gave a day, else its own
/// words). controller_support is full, partial or none.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetails {
    #[serde(default)]
    pub account_revision: u64,
    #[serde(default)]
    pub coverage_revision: u64,
    #[serde(default)]
    pub ok: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(default)]
    pub pending: bool,
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub fetched_at_utc: Option<String>,
    #[serde(default)]
    pub news_fetched_at_utc: Option<String>,
    #[serde(default)]
    pub first_seen_utc: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub developer: Option<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub store_url: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub genres: Vec<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tags: Vec<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub modes: Vec<String>,
    #[serde(default)]
    pub metacritic_score: Option<u32>,
    #[serde(default)]
    pub metacritic_url: Option<String>,
    #[serde(default)]
    pub steam_review_label: Option<String>,
    #[serde(default)]
    pub steam_review_positive: Option<u32>,
    #[serde(default)]
    pub steam_review_total: Option<u32>,
    #[serde(default)]
    pub rating_source: Option<String>,
    #[serde(default)]
    pub rating_summary: Option<String>,
    #[serde(default)]
    pub how_long_label: Option<String>,
    #[serde(default)]
    pub how_long_source: Option<String>,
    #[serde(default)]
    pub how_long_url: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub screenshots: Vec<String>,
    #[serde(default)]
    pub controller_support: Option<String>,
    #[serde(default)]
    pub cloud_saves: Option<bool>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub news: Vec<GameDetailNews>,
    #[serde(default)]
    pub achievements_unlocked: Option<u32>,
    #[serde(default)]
    pub achievements_total: Option<u32>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub recent_achievements: Vec<GameDetailAchievement>,
    #[serde(default)]
    pub added_to_library_utc: Option<String>,
    #[serde(default)]
    pub first_played_utc: Option<String>,
    #[serde(default)]
    pub last_played_utc: Option<String>,
    #[serde(default)]
    pub playtime_last_two_weeks_minutes: Option<u32>,
    /// Minutes played in each of the last eight weeks, oldest first, when the
    /// host keeps that history. Empty when it does not; the page then shows
    /// the hours alone instead of drawing an invented graph.
    #[serde(default, deserialize_with = "null_as_default")]
    pub playtime_weeks: Vec<u32>,
    #[serde(default)]
    pub install_folder: Option<String>,
    #[serde(default)]
    pub install_size_bytes: Option<u64>,
    #[serde(default)]
    pub install_last_updated_utc: Option<String>,
    #[serde(default)]
    pub build_id: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub friends_who_own: Vec<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub friends_recently_played: Vec<String>,
    #[serde(default)]
    pub source: Option<String>,
}

/// The game.detailsUpdated event payload: fresh details for one game id.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetailsEvent {
    #[serde(default, deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(default)]
    pub details: GameDetails,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameProperties {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub store: String,
    #[serde(default)]
    pub launch_options: Option<String>,
    #[serde(default)]
    pub launch_options_note: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub verify_label: Option<String>,
    #[serde(default)]
    pub can_browse: bool,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub steam_overlay: Option<bool>,
    #[serde(default)]
    pub steam_overlay_note: Option<String>,
    #[serde(default)]
    pub steam_pending_note: Option<String>,
    #[serde(default)]
    pub steam_pending_value: Option<bool>,
    #[serde(default)]
    pub through_steam: Option<bool>,
    #[serde(default)]
    pub store_properties: Option<String>,
    #[serde(default)]
    pub cloud_sync: Option<bool>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub language_choices: Vec<crate::game_types::PropertyChoice>,
    #[serde(default)]
    pub beta: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub beta_choices: Vec<crate::game_types::PropertyChoice>,
    #[serde(default)]
    pub beta_code: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub content_label: String,
    #[serde(default)]
    pub content: Option<Vec<crate::game_types::GameContent>>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub folder_choices: Vec<crate::game_types::PropertyChoice>,
    #[serde(default)]
    pub moving: Option<crate::game_types::MovingProgress>,
    #[serde(default)]
    pub move_checked: bool,
    #[serde(default)]
    pub shader_cache_bytes: Option<u64>,
    #[serde(default)]
    pub anti_cheat_launch: Option<crate::game_types::AntiCheatLaunch>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamePropertySetReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub pending: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub properties: Option<GameProperties>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyPreview {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub looks_like_key: bool,
    #[serde(default)]
    pub store: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRefreshAllReply {
    #[serde(default)]
    pub store_checks_after: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    pub stores: Vec<crate::StoreStatus>,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub achievements: u64,
    #[serde(default)]
    pub covers: u64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RiotSavedAccount {
    #[serde(default, deserialize_with = "null_as_default")]
    pub key: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub name: String,
    #[serde(default)]
    pub current: bool,
    #[serde(default)]
    pub saved: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub last_in: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RiotAccounts {
    #[serde(default)]
    pub current: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub accounts: Vec<RiotSavedAccount>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreAccountsReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub riot: Option<RiotAccounts>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickPathReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub queued: bool,
    #[serde(default)]
    pub handoff_only: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSettings {
    #[serde(default)]
    pub app_version: Option<String>,
    #[serde(default)]
    pub send_usage_data: bool,
    #[serde(default)]
    pub send_crash_reports: bool,
    #[serde(default)]
    pub send_diagnostic_logs: bool,
    #[serde(default)]
    pub privacy_choice_made: bool,
    #[serde(default)]
    pub reduce_motion: bool,
    #[serde(default)]
    pub start_with_windows: bool,
    #[serde(default)]
    pub close_to_tray: Option<bool>,
    #[serde(default)]
    pub show_library_tools: bool,
    #[serde(default)]
    pub pause_downloads_while_playing: bool,
    #[serde(default)]
    pub keep_awake_downloads: bool,
    #[serde(default)]
    pub auto_update_games: bool,
    #[serde(default)]
    pub achievement_banners: bool,
    #[serde(default)]
    pub achievement_volume: Option<i32>,
    #[serde(default)]
    pub achievement_in_clips: bool,
    #[serde(default)]
    pub default_install_root: Option<String>,
    #[serde(default)]
    pub download_hours_start: Option<i32>,
    #[serde(default)]
    pub download_hours_end: Option<i32>,
    #[serde(default)]
    pub text_size: Option<String>,
    #[serde(default)]
    pub onboarding_complete: Option<bool>,
    #[serde(default)]
    pub ui_prefs: HashMap<String, Value>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub hidden_games: Vec<String>,
    #[serde(default)]
    pub sort_mode: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub recent: Vec<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub preferred_game_sources: HashMap<String, String>,
}

use std::collections::HashMap;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtBase {
    #[serde(default)]
    pub covers: String,
    #[serde(default)]
    pub covers_dir: Option<String>,
}

impl ArtBase {
    pub fn local_cover_path(&self, cover_url: &str) -> Option<PathBuf> {
        let root = self.covers_dir.as_deref()?;
        let rest = cover_url
            .strip_prefix("https://covers.exo-launcher.local/")
            .or_else(|| cover_url.strip_prefix("https://thumbs.exo-launcher.local/"))?;
        let without_query = rest.split('?').next().unwrap_or(rest);
        let leaf = without_query.rsplit('/').next()?;
        if !is_safe_leaf(leaf) {
            return None;
        }
        let decoded = percent_decode_simple(leaf)?;
        if !is_safe_leaf(&decoded) {
            return None;
        }
        Some(Path::new(root).join(&decoded))
    }

    pub fn sanitized_portrait_paths(&self, game: &Game) -> Vec<PathBuf> {
        let Some(root) = self.covers_dir.as_deref() else {
            return Vec::new();
        };
        let sanitized = sanitize_cache_id(&game.id);
        ["jpg", "png", "webp"]
            .iter()
            .map(|ext| Path::new(root).join(format!("{sanitized}.{ext}")))
            .collect()
    }

    pub fn resolve_local_portrait(&self, game: &Game) -> Option<PathBuf> {
        first_file(
            game.portrait_art_candidates()
                .iter()
                .filter_map(|cand| self.local_cover_path(&cand.url))
                .chain(self.sanitized_portrait_paths(game)),
        )
    }

    pub fn hero_paths(&self, game: &Game) -> Vec<PathBuf> {
        let Some(root) = self.covers_dir.as_deref() else {
            return Vec::new();
        };
        let target = sanitize_cache_id(&game.hero_cache_target());
        let mut out = vec![Path::new(root).join(format!("hero_{target}.jpg"))];
        if let Some(app_id) = game.art_steam_app_id() {
            out.push(Path::new(root).join(format!("hero_steam_{app_id}.jpg")));
            out.push(Path::new(root).join(format!("{app_id}_hero.jpg")));
        }
        out
    }
}

fn first_file(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths.into_iter().find(|p| p.is_file())
}

fn is_safe_leaf(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains(':')
        && !name.bytes().any(|b| b < 0x20)
}

fn percent_decode_simple(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub store: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub needs_dependencies: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub missing_dependencies: Vec<crate::game_types::MissingRequirement>,
    #[serde(default)]
    pub queued: bool,
    #[serde(default)]
    pub queued_game_ids: Option<Vec<String>>,
    #[serde(default)]
    pub paused_downloads: Option<Vec<crate::events::PausedDownloadItem>>,
    #[serde(default)]
    pub handoff_only: bool,
    #[serde(default)]
    pub progress: Option<InstallProgress>,
}

#[derive(Debug, Clone)]
pub enum HostEvent {
    LibraryUpdated(LibraryPayload),
    InstallProgress(InstallProgress),
    UpdateProgress(crate::app_types::UpdateProgress),
    MusicPlayback(Option<crate::media_types::MusicPlayback>),
    ControllerState(crate::device_types::ControllerStateEvent),
    HidChanged,
    HidInput(crate::device_types::HidInputEvent),
    MusicVolume(crate::events::MusicVolumeEvent),
    MusicStatus(crate::media_types::MusicStatusEvent),
    CaptureState(crate::media_types::CaptureLiveState),
    CaptureSaved(Box<crate::events::CaptureSavedEvent>),
    CaptureFailed(crate::events::CaptureFailedEvent),
    CaptureLibraryChanged(crate::events::CaptureLibraryChangedEvent),
    InstallQueue(crate::events::InstallQueueEvent),
    GameRunState(crate::events::GameRunStateEvent),
    LaunchStatus(crate::events::LaunchStatusEvent),
    AppUpdateState(crate::events::AppUpdateStateEvent),
    AccountsProgress(crate::settings_types::AccountsProgressEvent),
    BackupStopped(crate::settings_types::BackupStoppedEvent),
    ComponentsFailed(crate::settings_types::ComponentsFailedEvent),
    StoreChanged(crate::events::StoreChangedEvent),
    AchievementUnlocked(crate::events::AchievementUnlockedEvent),
    GameAchievements(crate::game_types::GameAchievementsEvent),
    GameDetailsUpdated(Box<crate::types::GameDetailsEvent>),
    GameOptimizedAgain(crate::game_types::GameOptimizeEvent),
    GameOptimizeHeld(crate::game_types::GameOptimizeEvent),
    CompressProgress(crate::game_types::CompressProgressEvent),
    StoreSale(crate::events::StoreSaleEvent),
    Raw { event: String, data: Value },
    Disconnected(String),
}

#[cfg(test)]
mod cover_policy_tests {
    use super::*;

    #[test]
    fn store_names_accept_mixed_case_aliases_and_reject_unknown_labels() {
        assert_eq!(store_label("StEam"), "Steam");
        assert_eq!(store_label("EPIC GAMES STORE"), "Epic");
        assert_eq!(store_label("Ubisoft Store"), "Ubisoft");
        assert_eq!(store_label("战网"), "Store");
        assert_eq!(store_label(&"a".repeat(200)), "Store");
    }

    #[test]
    fn settings_saved_with_the_retired_discord_layout_still_load() {
        let s: LauncherSettings =
            serde_json::from_str(r#"{"discordLayout":"classic","textSize":"large"}"#)
                .expect("an old settings payload with discordLayout loads");
        assert_eq!(s.text_size.as_deref(), Some("large"));
    }

    fn rocket_league_game() -> Game {
        Game {
            id: "epic:Sugar".into(),
            title: "Rocket League".into(),
            store: "epic".into(),
            stores: vec!["epic".into(), "steam".into()],
            installed: true,
            owned: true,
            cover_url: Some("https://covers.exo-launcher.local/252950.jpg".into()),
            variants: vec![
                GameVariant {
                    id: "epic:Sugar".into(),
                    launch_target: None,
                    installed: true,
                    owned: true,
                    ..Default::default()
                },
                GameVariant {
                    id: "steam:252950".into(),
                    launch_target: None,
                    installed: false,
                    owned: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn rocket_league_candidates_match_react_order() {
        let game = rocket_league_game();
        let cands = game.portrait_art_candidates();
        let urls: Vec<&str> = cands.iter().map(|c| c.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://covers.exo-launcher.local/252950_2x.jpg",
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/252950/library_600x900_2x.jpg",
                "https://cdn.cloudflare.steamstatic.com/steam/apps/252950/library_600x900_2x.jpg",
                "https://covers.exo-launcher.local/252950.jpg",
                "https://covers.exo-launcher.local/steam_252950.jpg",
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/252950/library_600x900.jpg",
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/252950/library_capsule.jpg",
                "https://cdn.cloudflare.steamstatic.com/steam/apps/252950/library_600x900.jpg",
                "https://cdn.cloudflare.steamstatic.com/steam/apps/252950/library_capsule.jpg",
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/252950/header.jpg",
                "https://cdn.cloudflare.steamstatic.com/steam/apps/252950/header.jpg",
                "https://cdn.cloudflare.steamstatic.com/steam/apps/252950/capsule_616x353.jpg",
            ]
        );
        assert!(cands[..9].iter().all(|c| !c.derived));
        assert!(cands[9..].iter().all(|c| c.derived));
    }

    #[test]
    fn rocket_league_resolves_2x_cover_over_1x_raw_cover() {
        let game = rocket_league_game();
        let dir = std::env::temp_dir().join(format!("exo-rpc-cover-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file_1x = dir.join("252950.jpg");
        let file_2x = dir.join("252950_2x.jpg");
        std::fs::write(&file_1x, b"1x").unwrap();
        std::fs::write(&file_2x, b"2x").unwrap();

        let base = ArtBase {
            covers_dir: Some(dir.to_string_lossy().into_owned()),
            ..Default::default()
        };
        assert_eq!(base.resolve_local_portrait(&game), Some(file_2x.clone()));

        std::fs::remove_file(&file_2x).unwrap();
        assert_eq!(base.resolve_local_portrait(&game), Some(file_1x));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_hires_cover_beats_steam_2x_and_rejects_headers() {
        let mut game = rocket_league_game();
        game.cover_url = Some("https://covers.exo-launcher.local/custom_epic_Sugar.jpg".into());
        game.art_revision = Some(7);
        let cands = game.portrait_art_candidates();
        assert_eq!(
            cands[0].url,
            "https://covers.exo-launcher.local/custom_epic_Sugar.jpg?rev=7"
        );
        assert_eq!(
            cands[1].url,
            "https://covers.exo-launcher.local/252950_2x.jpg?rev=7"
        );
        assert!(is_rejected_cover_url(
            "https://cdn.cloudflare.steamstatic.com/steam/apps/252950/header.jpg",
            false
        ));
        assert!(!is_rejected_cover_url(
            "https://cdn.cloudflare.steamstatic.com/steam/apps/252950/header.jpg",
            true
        ));
        assert!(!is_safe_cover_url(
            "https://example.invalid/cover.jpg",
            false
        ));
        assert!(is_safe_cover_url(
            "https://cdn1.epicgames.com/offer/sugar/portrait.jpg",
            false
        ));
    }

    #[test]
    fn art_paths_list_every_local_candidate_in_fallback_order_without_the_files_existing() {
        let game = rocket_league_game();
        let root = std::env::temp_dir().join(format!("exo-rpc-no-such-dir-{}", std::process::id()));
        let base = ArtBase {
            covers_dir: Some(root.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let sanitized = sanitize_cache_id(&game.id);
        assert_eq!(
            base.sanitized_portrait_paths(&game),
            vec![
                root.join(format!("{sanitized}.jpg")),
                root.join(format!("{sanitized}.png")),
                root.join(format!("{sanitized}.webp")),
            ]
        );
        let app_id = game.art_steam_app_id().expect("steam app id");
        let target = sanitize_cache_id(&game.hero_cache_target());
        assert_eq!(
            base.hero_paths(&game),
            vec![
                root.join(format!("hero_{target}.jpg")),
                root.join(format!("hero_steam_{app_id}.jpg")),
                root.join(format!("{app_id}_hero.jpg")),
            ]
        );
        assert_eq!(
            base.local_cover_path("https://covers.exo-launcher.local/tok/252950_2x.jpg?rev=7"),
            Some(root.join("252950_2x.jpg"))
        );
    }
}
