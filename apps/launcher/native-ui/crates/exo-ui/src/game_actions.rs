use crate::state::{AppState, HostStatus};
use exo_rpc::{
    ActionResult, ArtworkMutationResponse, DequeueReply, Game, GameAchievementsEvent, GameContent,
    GameExtras, GameGetReply, GameProperties, GamePropertySetReply, InstallProgress,
    InstallResponse, LauncherSettings, METHOD_ART_REFETCH, METHOD_ART_REPLACE, METHOD_ART_RESET,
    METHOD_GAME_DEQUEUE, METHOD_GAME_EXTRAS, METHOD_GAME_GET, METHOD_GAME_OPEN_FOLDER,
    METHOD_GAME_PROGRESS, METHOD_GAME_PROPERTIES, METHOD_GAME_PROPERTIES_SET, METHOD_GAME_REPAIR,
    METHOD_GAME_RESUME_DOWNLOAD, METHOD_GAME_STOP, METHOD_GAME_UNINSTALL, METHOD_SETTINGS_SET,
    METHOD_SHELL_OPEN_URL, OpenUrlReply, PropertyChoice, UninstallResponse,
};
use rune::{TextEdit, Tx};
use serde_json::json;
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SHEET_CACHE_CAP: usize = 64;
const MOVE_POLL_BASE_SECS: f64 = 2.0;
const MOVE_POLL_MAX_SECS: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryActionKind {
    Play,
    Install,
    Update,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtAction {
    Replace,
    Reset,
    Refetch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropsSectionId {
    General,
    Files,
    Betas,
    Content,
    Artwork,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowNote {
    pub text: String,
    pub bad: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingChoice {
    pub row: String,
    pub key: String,
    pub value: String,
    pub question: String,
    pub danger: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GamePageState {
    pub generation: u64,
    pub achievements_cache: HashMap<String, (u32, u32)>,
    pub props_cache: HashMap<String, GameProperties>,
    pub props_load_error: Option<String>,
    pub props_busy: Option<String>,
    pub props_notes: HashMap<String, RowNote>,
    pub props_tab_id: Option<PropsSectionId>,
    pub beta_code: TextEdit,
    pub art_action: Option<ArtAction>,
    pub pending_choice: Option<PendingChoice>,
    pub primary_busy: bool,
    pub status_msg: Option<String>,
    pub selected_variant_id: Option<String>,
    pub move_poll_due: Option<f64>,
    pub move_poll_interval: f64,
    pub move_last_done: Option<u64>,
}

impl GamePageState {
    pub fn new() -> Self {
        Self {
            beta_code: TextEdit::default().secure(),
            move_poll_interval: MOVE_POLL_BASE_SECS,
            ..Self::default()
        }
    }

    pub fn demo() -> Self {
        Self::new()
    }

    pub fn cache_put<T>(map: &mut HashMap<String, T>, key: String, value: T) {
        if map.len() >= SHEET_CACHE_CAP
            && !map.contains_key(&key)
            && let Some(evict) = map.keys().next().cloned()
        {
            map.remove(&evict);
        }
        map.insert(key, value);
    }

    pub fn set_note(&mut self, row: &str, text: impl Into<String>, bad: bool) {
        let t = text.into();
        if t.is_empty() {
            self.props_notes.remove(row);
        } else {
            self.props_notes
                .insert(row.to_string(), RowNote { text: t, bad });
        }
    }

    pub fn clear_for_game(&mut self, id: &str, store: &str) {
        self.generation = self.generation.wrapping_add(1);
        let _ = (id, store);
        self.props_load_error = None;
        self.props_busy = None;
        self.props_notes.clear();
        self.props_tab_id = None;
        self.beta_code = TextEdit::default().secure();
        self.art_action = None;
        self.pending_choice = None;
        self.primary_busy = false;
        self.status_msg = None;
        self.move_poll_due = None;
        self.move_poll_interval = MOVE_POLL_BASE_SECS;
        self.move_last_done = None;
    }
}

pub fn demo_game_properties() -> GameProperties {
    GameProperties {
        ok: true,
        store: "steam".into(),
        launch_options: Some("-skipStartScreen".into()),
        size_bytes: Some(68_719_476_736),
        verify_label: Some("Verify files".into()),
        can_browse: true,
        running: false,
        steam_overlay: Some(false),
        cloud_sync: Some(true),
        language: Some("english".into()),
        language_choices: vec![
            PropertyChoice {
                value: "english".into(),
                label: "English".into(),
                detail: None,
                size_bytes: None,
            },
            PropertyChoice {
                value: "spanish".into(),
                label: "Spanish".into(),
                detail: None,
                size_bytes: None,
            },
            PropertyChoice {
                value: "french".into(),
                label: "French".into(),
                detail: None,
                size_bytes: None,
            },
            PropertyChoice {
                value: "german".into(),
                label: "German".into(),
                detail: None,
                size_bytes: None,
            },
            PropertyChoice {
                value: "japanese".into(),
                label: "Japanese".into(),
                detail: None,
                size_bytes: None,
            },
        ],
        beta: Some("".into()),
        beta_choices: vec![
            PropertyChoice {
                value: "".into(),
                label: "None".into(),
                detail: None,
                size_bytes: None,
            },
            PropertyChoice {
                value: "beta_2_1".into(),
                label: "2.1 legacy".into(),
                detail: None,
                size_bytes: None,
            },
        ],
        beta_code: true,
        content_label: "DLC".into(),
        content: Some(vec![GameContent {
            id: "2138330".into(),
            name: "Phantom Liberty".into(),
            enabled: true,
            size_bytes: Some(24_696_061_952),
            toggle: true,
            state: Some("Owned".into()),
        }]),
        folder: Some("C:\\Program Files (x86)\\Steam\\steamapps".into()),
        folder_choices: vec![
            PropertyChoice {
                value: "C:\\Program Files (x86)\\Steam\\steamapps".into(),
                label: "C: Drive".into(),
                detail: Some("180 GB free".into()),
                size_bytes: None,
            },
            PropertyChoice {
                value: "D:\\SteamLibrary\\steamapps".into(),
                label: "D: Games".into(),
                detail: Some("640 GB free".into()),
                size_bytes: None,
            },
        ],
        ..Default::default()
    }
}

pub fn selection_key_for(id: &str, store: &str) -> String {
    format!("{id}\u{001f}{store}")
}

pub fn materialize_game(game: &Game, selected_variant_id: Option<&str>) -> Game {
    let Some(vid) = selected_variant_id else {
        return game.clone();
    };
    if game.id == vid {
        return game.clone();
    }
    let Some(v) = game.variants.iter().find(|v| v.id == vid) else {
        return game.clone();
    };
    let mut out = game.clone();
    out.id = v.id.clone();
    if !v.store.is_empty() {
        out.store = v.store.clone();
    }
    out.installed = v.installed;
    out.owned = v.owned;
    out.entitlement_state = v.entitlement_state.clone();
    out.update_available = v.update_available;
    out.can_install = v.can_install;
    out.primary_action = v.primary_action.clone();
    out.launch_target = v.launch_target.clone();
    if let Some(m) = v.playtime_minutes {
        out.playtime_minutes = m;
    }
    if v.last_played_utc.is_some() {
        out.last_played_utc = v.last_played_utc.clone();
    }
    if !v.status.is_empty() {
        out.status = Some(v.status.clone());
    }
    out.is_running = v.is_running;
    out.can_stop = v.can_stop;
    out.selected_variant_id = Some(v.id.clone());
    out
}

pub fn resolve_primary_action(game: &Game) -> PrimaryActionKind {
    if game.entitlement_state.as_deref() == Some("notOwned") {
        return PrimaryActionKind::None;
    }
    if game.entitlement_state.as_deref() == Some("unverified") && !game.installed {
        return PrimaryActionKind::None;
    }
    if game.installed && game.update_available {
        return PrimaryActionKind::Update;
    }
    if game.installed
        && game.selected_variant_id.is_none()
        && game.variants.iter().any(|v| v.update_available)
    {
        return PrimaryActionKind::Update;
    }
    if game.installed {
        return PrimaryActionKind::Play;
    }
    if game.can_install && (game.owned || game.primary_action.as_deref() == Some("install")) {
        return PrimaryActionKind::Install;
    }
    match game.primary_action.as_deref() {
        Some("play") => PrimaryActionKind::Play,
        Some("update") => PrimaryActionKind::Update,
        Some("none") => PrimaryActionKind::None,
        _ => PrimaryActionKind::None,
    }
}

pub fn can_expose_buy_url(game: &Game) -> bool {
    if game.entitlement_state.as_deref() == Some("unverified") {
        return false;
    }
    if game.entitlement_state.as_deref() == Some("notOwned") {
        return true;
    }
    !game.installed && !game.owned
}

pub fn hosted_buy_url(game: &Game) -> Option<&str> {
    if !can_expose_buy_url(game) {
        return None;
    }
    game.buy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub fn buy_label(store: &str) -> &'static str {
    match store.to_ascii_lowercase().as_str() {
        "steam" => "Buy on Steam",
        "gog" => "Buy on GOG",
        _ => "Buy in browser",
    }
}

pub fn blocked_entitlement_label(game: &Game, action: PrimaryActionKind) -> Option<&'static str> {
    if action != PrimaryActionKind::None {
        return None;
    }
    match game.entitlement_state.as_deref() {
        Some("notOwned") => Some("Buy again"),
        Some("unverified") => Some("Unavailable"),
        _ => None,
    }
}

pub fn primary_cta_label(game: &Game, action: PrimaryActionKind, buy_url: Option<&str>) -> String {
    if action == PrimaryActionKind::None && buy_url.is_some() {
        return if game.entitlement_state.as_deref() == Some("notOwned") {
            "Buy again".into()
        } else {
            buy_label(&game.store).into()
        };
    }
    if game.can_stop {
        return "Close game".into();
    }
    if let Some(blocked) = blocked_entitlement_label(game, action) {
        return blocked.into();
    }
    if game.store.eq_ignore_ascii_case("ea")
        && matches!(
            action,
            PrimaryActionKind::Install | PrimaryActionKind::Update
        )
    {
        return "Open EA app".into();
    }
    match action {
        PrimaryActionKind::Update => "Update".into(),
        PrimaryActionKind::Play => "Play".into(),
        PrimaryActionKind::Install => "Install".into(),
        PrimaryActionKind::None => {
            if game.installed {
                "Unavailable".into()
            } else if game.is_preloaded() {
                "Preloaded".into()
            } else {
                "Not installed".into()
            }
        }
    }
}

pub fn unavailable_reason(
    game: &Game,
    action: PrimaryActionKind,
    buy_url: Option<&str>,
) -> Option<&'static str> {
    if game.can_stop || action != PrimaryActionKind::None || buy_url.is_some() {
        return None;
    }
    if game.entitlement_state.as_deref() == Some("unverified") {
        return Some("Exo could not confirm you own this game. Open it from its store app.");
    }
    if game.installed {
        return Some("Exo cannot launch this copy. Open it from its store app.");
    }
    Some("Exo cannot install this game yet. Install it from its store app.")
}

pub fn is_installing_game(game: &Game, target_id: Option<&str>) -> bool {
    let Some(tid) = target_id else {
        return false;
    };
    if game.id == tid {
        return true;
    }
    game.variants.iter().any(|v| v.id == tid)
}

pub fn transfer_for_game<'a>(
    progress: Option<&'a InstallProgress>,
    game: &Game,
) -> Option<&'a InstallProgress> {
    let p = progress?;
    if !p.is_active {
        return None;
    }
    is_installing_game(game, p.game_id.as_deref()).then_some(p)
}

pub fn transfer_percent(progress: &InstallProgress) -> Option<f64> {
    if progress.percent.is_finite() && progress.percent > 0.0 && progress.percent <= 100.0 {
        return Some(progress.percent);
    }
    let phase = progress.phase.to_ascii_lowercase();
    if !phase.is_empty() && phase != "downloading" {
        return None;
    }
    if progress.bytes_to_download > 0 && progress.bytes_downloaded <= progress.bytes_to_download {
        let pct = (100.0 * progress.bytes_downloaded as f64) / progress.bytes_to_download as f64;
        if pct.is_finite() && (0.0..=100.0).contains(&pct) {
            return Some(pct);
        }
    }
    if progress.percent.is_finite() && progress.percent == 0.0 && phase == "downloading" {
        return Some(0.0);
    }
    None
}

pub fn transfer_share(progress: &InstallProgress) -> Option<f64> {
    transfer_percent(progress).map(|p| (p / 100.0).clamp(0.0, 1.0))
}

pub fn install_verb(progress: &InstallProgress, action: PrimaryActionKind) -> &'static str {
    let phase = progress.phase.to_ascii_lowercase();
    let status = progress
        .status
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    if phase == "finalizing" {
        return "Finalizing";
    }
    if phase == "installing" {
        return if action == PrimaryActionKind::Update {
            "Updating"
        } else {
            "Installing"
        };
    }
    if progress.bytes_to_download == 0 {
        if status.contains("starting")
            || status.contains("waiting")
            || status.contains("requesting")
            || status.contains("queued")
            || status.contains("preparing")
        {
            return "Waiting";
        }
        if phase == "preparing" {
            return "Starting";
        }
    }
    if action == PrimaryActionKind::Update {
        "Updating"
    } else {
        "Downloading"
    }
}

pub fn format_size(bytes: u64) -> String {
    if bytes == 0 {
        return "—".into();
    }
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1.0 {
        if gb < 10.0 {
            return format!("{gb:.1} GB");
        }
        return format!("{} GB", gb.round() as u64);
    }
    let mb = bytes as f64 / (1024.0 * 1024.0);
    format!("{} MB", mb.round().max(1.0) as u64)
}

pub fn format_speed(bps: u64) -> Option<String> {
    if bps == 0 {
        return None;
    }
    let mb = bps as f64 / (1024.0 * 1024.0);
    if mb >= 1.0 {
        return Some(format!("{mb:.1} MB/s"));
    }
    let kb = bps as f64 / 1024.0;
    Some(format!("{} KB/s", kb.round() as u64))
}

pub fn format_eta(progress: &InstallProgress) -> Option<String> {
    if progress.bytes_per_second == 0 || progress.bytes_to_download <= progress.bytes_downloaded {
        return None;
    }
    let rem = progress.bytes_to_download - progress.bytes_downloaded;
    let secs = rem / progress.bytes_per_second;
    if secs < 60 {
        return Some(format!("{}s left", secs.max(1)));
    }
    let mins = (secs + 30) / 60;
    if mins < 60 {
        return Some(format!("{mins}m left"));
    }
    let hrs = mins / 60;
    let rem_m = mins % 60;
    if rem_m == 0 {
        Some(format!("{hrs}h left"))
    } else {
        Some(format!("{hrs}h {rem_m}m left"))
    }
}

pub fn transfer_meta_line(progress: &InstallProgress, include_bytes: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if include_bytes && progress.bytes_to_download > 0 {
        if progress.bytes_downloaded > 0 {
            parts.push(format!(
                "{} / {}",
                format_size(progress.bytes_downloaded),
                format_size(progress.bytes_to_download)
            ));
        } else {
            parts.push(format_size(progress.bytes_to_download));
        }
    } else if progress.bytes_to_download == 0
        && let Some(st) = progress.status.as_deref()
    {
        let low = st.to_ascii_lowercase();
        if !st.is_empty()
            && !low.contains("waiting")
            && !low.contains("starting")
            && !low.contains("requesting")
        {
            parts.push(st.to_string());
        }
    }
    if let Some(speed) = format_speed(progress.bytes_per_second) {
        parts.push(speed);
    }
    if let Some(eta) = format_eta(progress) {
        parts.push(eta);
    }
    parts.join(" · ")
}

pub fn format_played_opt(minutes: u64) -> Option<String> {
    if minutes == 0 {
        return None;
    }
    let hrs = minutes / 60;
    let mins = minutes % 60;
    if hrs == 0 {
        Some(format!("{mins} min"))
    } else if mins == 0 {
        Some(format!("{hrs} hr"))
    } else {
        Some(format!("{hrs} hr {mins} min"))
    }
}

fn parse_iso_unix_secs(raw: &str) -> Option<i64> {
    if raw.len() < 10 {
        return None;
    }
    let y: i64 = raw.get(0..4)?.parse().ok()?;
    let m: i64 = raw.get(5..7)?.parse().ok()?;
    let d: i64 = raw.get(8..10)?.parse().ok()?;
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let mut secs = days * 86_400;
    if raw.len() >= 19
        && matches!(raw.as_bytes()[10], b'T' | b' ')
        && let (Ok(hh), Ok(mm), Ok(ss)) = (
            raw[11..13].parse::<i64>(),
            raw[14..16].parse::<i64>(),
            raw[17..19].parse::<i64>(),
        )
    {
        secs += hh * 3600 + mm * 60 + ss;
    }
    Some(secs)
}

pub fn format_relative_last_played(raw: Option<&str>) -> Option<String> {
    let s = raw.filter(|v| !v.trim().is_empty())?;
    let ts = parse_iso_unix_secs(s)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    let diff = (now - ts).max(0);
    let mins = (diff + 30) / 60;
    if mins < 1 {
        return Some("Just now".into());
    }
    if mins < 60 {
        return Some(format!("{mins} min ago"));
    }
    let hours = (mins + 30) / 60;
    if hours < 24 {
        return Some(format!("{hours} hr ago"));
    }
    let days = (hours + 12) / 24;
    if days < 14 {
        return Some(if days == 1 {
            "Yesterday".into()
        } else {
            format!("{days} days ago")
        });
    }
    let month = match s.get(5..7) {
        Some("01") => "Jan",
        Some("02") => "Feb",
        Some("03") => "Mar",
        Some("04") => "Apr",
        Some("05") => "May",
        Some("06") => "Jun",
        Some("07") => "Jul",
        Some("08") => "Aug",
        Some("09") => "Sep",
        Some("10") => "Oct",
        Some("11") => "Nov",
        Some("12") => "Dec",
        _ => return Some(s[..10.min(s.len())].to_string()),
    };
    let day = s
        .get(8..10)
        .and_then(|d| d.parse::<u32>().ok())
        .unwrap_or(1);
    Some(format!("{month} {day}"))
}

pub fn is_noise_status(message: &str) -> bool {
    let t = message.trim().to_ascii_lowercase();
    let base = t.trim_end_matches('.');
    matches!(
        base,
        "canceled" | "uninstalled" | "removed" | "installed" | "up to date" | "running"
    ) || ((t.starts_with("removing ") || t.starts_with("uninstalling ")) && t.ends_with('…'))
}

pub fn sections_for(props: &GameProperties) -> Vec<(PropsSectionId, String)> {
    let mut out = Vec::new();
    let has_general = props.launch_options.is_some()
        || props
            .launch_options_note
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        || props.language.is_some()
        || props.cloud_sync == Some(true)
        || props
            .store_properties
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        || props.through_steam.is_some()
        || props.steam_overlay.is_some()
        || props.anti_cheat_launch.is_some();
    if has_general {
        out.push((PropsSectionId::General, "General".into()));
    }
    out.push((PropsSectionId::Files, "Installed files".into()));
    if props.beta.is_some() && !props.beta_choices.is_empty() {
        out.push((PropsSectionId::Betas, "Betas".into()));
    }
    if props.content.as_ref().is_some_and(|c| !c.is_empty()) {
        let label = if props.content_label.is_empty() {
            "DLC".to_string()
        } else {
            props.content_label.clone()
        };
        out.push((PropsSectionId::Content, label));
    }
    out.push((PropsSectionId::Artwork, "Artwork".into()));
    out
}

pub fn default_section_id(sections: &[(PropsSectionId, String)]) -> PropsSectionId {
    if sections
        .iter()
        .any(|(id, _)| *id == PropsSectionId::General)
    {
        return PropsSectionId::General;
    }
    if sections.iter().any(|(id, _)| *id == PropsSectionId::Files) {
        return PropsSectionId::Files;
    }
    sections
        .first()
        .map(|(id, _)| *id)
        .unwrap_or(PropsSectionId::Files)
}

pub fn download_question(name: &str, bytes: Option<u64>) -> String {
    match bytes.filter(|&b| b > 0) {
        Some(b) => format!("Download {name} ({})?", format_size(b)),
        None => format!("Download {name}?"),
    }
}

pub fn moved_share(done: u64, total: u64) -> Option<f64> {
    if total > 0 {
        Some((done as f64 / total as f64).clamp(0.0, 1.0))
    } else {
        None
    }
}

impl AppState {
    pub fn active_game_view(&self, base: &Game) -> Game {
        materialize_game(base, self.game_page.selected_variant_id.as_deref())
    }

    pub fn load_game_page_data(&mut self, id: &str) {
        let base_game = self.games.iter().find(|g| g.id == id).cloned();
        let active_game = base_game.as_ref().map(|g| self.active_game_view(g));
        let effective_id = active_game
            .as_ref()
            .map(|g| g.id.clone())
            .unwrap_or_else(|| id.to_string());
        let store = active_game
            .as_ref()
            .map(|g| g.store.clone())
            .unwrap_or_default();
        let installed = active_game.as_ref().is_some_and(|g| g.installed);
        let portable = active_game.as_ref().is_some_and(|g| g.is_add_portable);

        if self.status == HostStatus::Standalone {
            if self.game_props.is_none() {
                self.game_props = Some(demo_game_properties());
            }
            if let Some(opts) = self
                .game_props
                .as_ref()
                .and_then(|p| p.launch_options.as_deref())
            {
                self.props_launch_opts.text = opts.to_string();
                self.props_launch_opts.sync_invariants();
            }
            return;
        }

        self.game_page.clear_for_game(&effective_id, &store);
        let epoch = self.game_page.generation;
        let sel_key = selection_key_for(&effective_id, &store);
        if let Some(&(unlocked, total)) = self.game_page.achievements_cache.get(&sel_key) {
            self.game_extras = Some(GameExtras {
                ok: true,
                achievements_unlocked: Some(unlocked),
                achievements_total: Some(total),
                message: None,
            });
        } else {
            self.game_extras = None;
        }
        if let Some(cached_props) = self.game_page.props_cache.get(&effective_id).cloned() {
            self.props_launch_opts.text = cached_props.launch_options.clone().unwrap_or_default();
            self.props_launch_opts.sync_invariants();
            self.game_props = Some(cached_props);
        } else {
            self.game_props = None;
            self.props_launch_opts.text.clear();
            self.props_launch_opts.sync_invariants();
        }

        #[cfg(windows)]
        self.fetch_game_page_rpcs(&effective_id, &sel_key, installed && !portable, epoch);
    }

    #[cfg(windows)]
    fn fetch_game_page_rpcs(
        &mut self,
        game_id: &str,
        sel_key: &str,
        installed_actions: bool,
        epoch: u64,
    ) {
        let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) else {
            return;
        };

        {
            let gid = game_id.to_string();
            let h = handle.clone();
            rpc.call::<_, GameGetReply>(METHOD_GAME_GET, &json!({ "id": gid }), move |res| {
                if let Ok(reply) = res
                    && let Some(fresh) = reply.game
                {
                    h.update(move |s, _| {
                        if let Some(slot) = s.games.iter_mut().find(|g| g.id == fresh.id) {
                            *slot = fresh;
                        }
                    });
                }
            });
        }

        {
            let gid = game_id.to_string();
            let sk = sel_key.to_string();
            let h = handle.clone();
            rpc.call::<_, GameExtras>(METHOD_GAME_EXTRAS, &json!({ "id": gid }), move |res| {
                if let Ok(ex) = res {
                    h.update(move |s, _| {
                        if s.game_page.generation != epoch {
                            return;
                        }
                        if let (Some(u), Some(t)) =
                            (ex.achievements_unlocked, ex.achievements_total)
                            && t > 0
                        {
                            GamePageState::cache_put(
                                &mut s.game_page.achievements_cache,
                                sk,
                                (u, t),
                            );
                        }
                        s.game_extras = Some(ex);
                    });
                }
            });
        }

        {
            let gid = game_id.to_string();
            let h = handle.clone();
            rpc.call::<_, InstallProgress>(
                METHOD_GAME_PROGRESS,
                &json!({ "id": gid }),
                move |res| {
                    if let Ok(prog) = res {
                        h.update(move |s, _| {
                            if prog.is_active {
                                s.install_progress = Some(prog);
                            }
                        });
                    }
                },
            );
        }

        if !installed_actions {
            return;
        }

        self.fetch_game_properties_rpc(game_id, epoch);
    }

    #[cfg(windows)]
    pub fn fetch_game_properties_rpc(&self, game_id: &str, epoch: u64) {
        let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) else {
            return;
        };
        let gid = game_id.to_string();
        rpc.call::<_, GameProperties>(METHOD_GAME_PROPERTIES, &json!({ "id": gid }), move |res| {
            handle.update(move |s, _| {
                if s.game_page.generation != epoch {
                    return;
                }
                match res {
                    Ok(props) if props.ok => {
                        s.game_page.props_load_error = None;
                        s.props_launch_opts.text = props.launch_options.clone().unwrap_or_default();
                        s.props_launch_opts.sync_invariants();
                        let moving_done = props.moving.as_ref().map(|m| m.done);
                        if props.moving.is_some() {
                            if s.game_page.move_last_done != moving_done {
                                s.game_page.move_poll_interval = MOVE_POLL_BASE_SECS;
                            } else {
                                s.game_page.move_poll_interval =
                                    (s.game_page.move_poll_interval * 2.0).min(MOVE_POLL_MAX_SECS);
                            }
                            s.game_page.move_last_done = moving_done;
                            s.game_page.move_poll_due =
                                Some(s.now_secs() + s.game_page.move_poll_interval);
                        } else {
                            s.game_page.move_poll_due = None;
                            s.game_page.move_last_done = None;
                            s.game_page.move_poll_interval = MOVE_POLL_BASE_SECS;
                        }
                        GamePageState::cache_put(
                            &mut s.game_page.props_cache,
                            gid.clone(),
                            props.clone(),
                        );
                        s.game_props = Some(props);
                    }
                    Ok(props) => {
                        let msg = props
                            .message
                            .filter(|m| !m.trim().is_empty())
                            .unwrap_or_else(|| {
                                "Exo couldn’t read this game’s properties. Try again.".into()
                            });
                        s.game_page.props_load_error = Some(msg);
                    }
                    Err(e) => {
                        eprintln!("game.properties failed: {e}");
                        s.game_page.props_load_error =
                            Some("Exo couldn’t read this game’s properties. Try again.".into());
                    }
                }
            });
        });
    }

    pub fn reload_game_properties(&mut self) {
        let Some(gid) = self.current_open_game_id() else {
            return;
        };
        self.game_page.props_load_error = None;
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        self.fetch_game_properties_rpc(&gid, epoch);
        #[cfg(not(windows))]
        let _ = (gid, epoch);
    }

    pub fn current_open_game_id(&self) -> Option<String> {
        let base_id = self.open_game_id.as_deref()?;
        if let Some(base) = self.games.iter().find(|g| g.id == base_id) {
            Some(self.active_game_view(base).id)
        } else {
            Some(base_id.to_string())
        }
    }

    pub fn set_game_property_ex(
        &mut self,
        id: &str,
        key: &str,
        value: &str,
        secret: Option<&str>,
        row: &str,
    ) {
        self.game_page.pending_choice = None;
        self.game_page.set_note(row, "", false);
        if self.status == HostStatus::Standalone {
            if let Some(ref mut p) = self.game_props {
                match key {
                    "launchOptions" => p.launch_options = Some(value.to_string()),
                    "steamOverlay" => p.steam_overlay = Some(value == "on" || value == "true"),
                    "throughSteam" => p.through_steam = Some(value == "on" || value == "true"),
                    "language" => p.language = Some(value.to_string()),
                    "beta" => p.beta = Some(value.to_string()),
                    "folder" => p.folder = Some(value.to_string()),
                    "antiCheatLaunch" => {
                        if let Some(ref mut ac) = p.anti_cheat_launch {
                            ac.value = value.to_string();
                        }
                    }
                    "content" => {
                        if let Some((cid, state)) = value.rsplit_once(':')
                            && let Some(ref mut list) = p.content
                            && let Some(item) = list.iter_mut().find(|i| i.id == cid)
                        {
                            item.enabled = state == "on";
                        }
                    }
                    "shaders" => p.shader_cache_bytes = Some(0),
                    "betaCode" => {
                        self.game_page.beta_code = TextEdit::default().secure();
                    }
                    _ => {}
                }
            }
            self.game_page.set_note(row, "Saved.", false);
            return;
        }
        self.game_page.props_busy = Some(row.to_string());
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            let k = key.to_string();
            let row_key = row.to_string();
            let params = match secret {
                Some(sec) if !sec.is_empty() => {
                    json!({ "id": gid, "key": k, "value": value, "secret": sec })
                }
                _ => json!({ "id": gid, "key": k, "value": value }),
            };
            rpc.call::<_, GamePropertySetReply>(METHOD_GAME_PROPERTIES_SET, &params, move |res| {
                handle.update(move |s, _| {
                    if s.game_page.generation != epoch {
                        return;
                    }
                    s.game_page.props_busy = None;
                    match res {
                        Ok(r) => {
                            if let Some(props) = r.properties.filter(|p| p.ok) {
                                s.props_launch_opts.text =
                                    props.launch_options.clone().unwrap_or_default();
                                s.props_launch_opts.sync_invariants();
                                if props.moving.is_some() {
                                    s.game_page.move_poll_interval = MOVE_POLL_BASE_SECS;
                                    s.game_page.move_poll_due =
                                        Some(s.now_secs() + MOVE_POLL_BASE_SECS);
                                }
                                GamePageState::cache_put(
                                    &mut s.game_page.props_cache,
                                    gid.clone(),
                                    props.clone(),
                                );
                                s.game_props = Some(props);
                            }
                            if r.ok && k == "betaCode" {
                                s.game_page.beta_code = TextEdit::default().secure();
                            }
                            if r.ok {
                                if let Some(msg) = r.message.filter(|m| !m.trim().is_empty()) {
                                    s.game_page.set_note(&row_key, msg, false);
                                }
                            } else {
                                let msg =
                                    r.message.filter(|m| !m.trim().is_empty()).unwrap_or_else(
                                        || "Exo couldn’t make that change. Try again.".into(),
                                    );
                                s.game_page.set_note(&row_key, msg, true);
                            }
                        }
                        Err(_) => {
                            s.game_page.set_note(
                                &row_key,
                                "Exo couldn’t make that change. Try again.",
                                true,
                            );
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (id, key, value, secret, row, epoch);
    }

    pub fn repair_game_props(&mut self, id: &str) {
        self.game_page.set_note("verify", "", false);
        if self.status == HostStatus::Standalone {
            self.game_page.set_note("verify", "Files verified.", false);
            return;
        }
        self.game_page.props_busy = Some("verify".into());
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            rpc.call::<_, InstallResponse>(METHOD_GAME_REPAIR, &json!({ "id": gid }), move |res| {
                handle.update(move |s, _| {
                    if s.game_page.generation != epoch {
                        return;
                    }
                    s.game_page.props_busy = None;
                    match res {
                        Ok(r) if r.ok => {
                            let msg = if r.message.trim().is_empty() {
                                "Files verified.".into()
                            } else {
                                r.message
                            };
                            s.game_page.set_note("verify", msg, false);
                        }
                        Ok(r) => {
                            let msg = if r.message.trim().is_empty() {
                                "Exo couldn’t check the files. Try again.".into()
                            } else {
                                r.message
                            };
                            s.game_page.set_note("verify", msg, true);
                        }
                        Err(_) => {
                            s.game_page.set_note(
                                "verify",
                                "Exo couldn’t check the files. Try again.",
                                true,
                            );
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (id, epoch);
    }

    pub fn open_game_folder_props(&mut self, id: &str) {
        self.game_page.set_note("openFolder", "", false);
        if self.status == HostStatus::Standalone {
            return;
        }
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            rpc.call::<_, ActionResult>(
                METHOD_GAME_OPEN_FOLDER,
                &json!({ "id": gid }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.game_page.generation != epoch {
                            return;
                        }
                        match res {
                            Ok(r) if r.ok => {}
                            Ok(r) => {
                                let msg =
                                    r.message.filter(|m| !m.trim().is_empty()).unwrap_or_else(
                                        || "Exo couldn’t open the folder. Try again.".into(),
                                    );
                                s.game_page.set_note("openFolder", msg, true);
                            }
                            Err(_) => {
                                s.game_page.set_note(
                                    "openFolder",
                                    "Exo couldn’t open the folder. Try again.",
                                    true,
                                );
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (id, epoch);
    }

    pub fn uninstall_game_page(&mut self, id: &str) {
        self.disarm_confirm();
        if self.status == HostStatus::Standalone {
            self.notice = Some("Uninstall started.".into());
            return;
        }
        let added_here = self
            .games
            .iter()
            .find(|g| g.id == id)
            .is_some_and(|g| g.store == "local");
        let fallback = if added_here {
            "Exo couldn’t remove the game. Try again."
        } else {
            "Exo couldn’t uninstall the game. Try again."
        };
        self.game_page.props_busy = Some("uninstall".into());
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            rpc.call::<_, UninstallResponse>(
                METHOD_GAME_UNINSTALL,
                &json!({ "id": gid }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.game_page.generation == epoch {
                            s.game_page.props_busy = None;
                        }
                        match res {
                            Ok(r) if r.ok || r.handoff_only => {
                                if r.handoff_only || r.queued {
                                    let msg =
                                        r.message.filter(|m| !m.trim().is_empty()).unwrap_or_else(
                                            || "Finish uninstalling it in the store app.".into(),
                                        );
                                    s.game_page.status_msg = Some(msg.clone());
                                    s.notice = Some(msg);
                                } else {
                                    s.close_game_page();
                                    s.refresh_library();
                                }
                            }
                            Ok(r) => {
                                let msg = r
                                    .message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| fallback.into());
                                s.game_page.status_msg = Some(msg.clone());
                                s.notice = Some(msg);
                            }
                            Err(_) => {
                                s.game_page.status_msg = Some(fallback.into());
                                s.notice = Some(fallback.into());
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (id, fallback, epoch);
    }

    pub fn art_action_game(&mut self, id: &str, action: ArtAction) {
        if self.game_page.art_action.is_some() {
            return;
        }
        if self.status == HostStatus::Standalone {
            if let Some(slot) = self.games.iter_mut().find(|g| g.id == id) {
                slot.art_revision = Some(slot.art_revision.unwrap_or(0) + 1);
                match action {
                    ArtAction::Replace => slot.cover_source = Some("custom".into()),
                    ArtAction::Reset => slot.cover_source = Some("store".into()),
                    ArtAction::Refetch => {}
                }
            }
            return;
        }
        self.game_page.art_action = Some(action);
        let method = match action {
            ArtAction::Replace => METHOD_ART_REPLACE,
            ArtAction::Reset => METHOD_ART_RESET,
            ArtAction::Refetch => METHOD_ART_REFETCH,
        };
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            rpc.call::<_, ArtworkMutationResponse>(method, &json!({ "id": gid }), move |res| {
                handle.update(move |s, _| {
                    if s.game_page.generation == epoch {
                        s.game_page.art_action = None;
                    }
                    match res {
                        Ok(r) if r.cancelled => {
                            if s.game_page.generation == epoch {
                                s.game_page.status_msg = None;
                            }
                        }
                        Ok(r) if r.ok => {
                            if let Some(updated) = r.game {
                                if let Some(slot) = s.games.iter_mut().find(|g| g.id == updated.id)
                                {
                                    slot.cover_url = updated.cover_url;
                                    slot.cover_source = updated.cover_source;
                                    slot.art_revision = updated.art_revision;
                                }
                            } else if let Some(rev) = r.art_revision
                                && let Some(slot) = s.games.iter_mut().find(|g| g.id == gid)
                            {
                                slot.art_revision = Some(rev);
                            }
                            if s.game_page.generation == epoch {
                                s.game_page.status_msg = None;
                            }
                        }
                        Ok(r) => {
                            let msg =
                                r.message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| {
                                        "Exo couldn’t update the cover. Try again.".into()
                                    });
                            if s.game_page.generation == epoch {
                                s.game_page.status_msg = Some(msg.clone());
                            }
                            s.notice = Some(msg);
                        }
                        Err(_) => {
                            let msg = "Exo couldn’t update the cover. Try again.";
                            if s.game_page.generation == epoch {
                                s.game_page.status_msg = Some(msg.into());
                            }
                            s.notice = Some(msg.into());
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (id, method, epoch);
    }

    pub fn dequeue_game(&mut self, id: &str) {
        self.disarm_confirm();
        if self.status == HostStatus::Standalone {
            if let Some(ref mut q) = self.install_queue {
                q.queued_game_ids.retain(|x| x != id);
            }
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            rpc.call::<_, DequeueReply>(METHOD_GAME_DEQUEUE, &json!({ "id": gid }), move |res| {
                handle.update(move |s, _| match res {
                    Ok(r) => {
                        if let Some(ref mut q) = s.install_queue {
                            q.queued_game_ids = r.queued_game_ids;
                            q.paused_downloads = r.paused_downloads;
                        }
                        if !r.ok {
                            let msg =
                                r.message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| {
                                        "Could not remove this game from the queue. Try again."
                                            .into()
                                    });
                            s.game_page.status_msg = Some(msg.clone());
                            s.notice = Some(msg);
                        }
                    }
                    Err(_) => {
                        let msg = "Could not remove this game from the queue. Try again.";
                        s.game_page.status_msg = Some(msg.into());
                        s.notice = Some(msg.into());
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = id;
    }

    pub fn resume_download_game(&mut self, id: &str) {
        if self.status == HostStatus::Standalone {
            self.notice = Some("Resuming download…".into());
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            rpc.call::<_, InstallResponse>(
                METHOD_GAME_RESUME_DOWNLOAD,
                &json!({ "id": gid }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(r) => {
                            if let Some(prog) = r.progress.filter(|p| p.is_active) {
                                s.install_progress = Some(prog);
                            }
                            if let Some(ids) = r.queued_game_ids
                                && let Some(ref mut q) = s.install_queue
                            {
                                q.queued_game_ids = ids;
                            }
                            if !r.ok && !r.message.trim().is_empty() {
                                s.game_page.status_msg = Some(r.message.clone());
                                s.notice = Some(r.message);
                            }
                        }
                        Err(e) => {
                            eprintln!("game.resumeDownload failed: {e}");
                            s.notice = Some(
                                "Could not resume the download. Try again from Downloads.".into(),
                            );
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = id;
    }

    pub fn stop_game_page(&mut self, id: &str) {
        self.game_page.primary_busy = true;
        let epoch = self.game_page.generation;
        if self.status == HostStatus::Standalone {
            self.game_page.primary_busy = false;
            if let Some(g) = self.games.iter_mut().find(|g| g.id == id) {
                g.is_running = false;
                g.can_stop = false;
            }
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            let rpc2 = rpc.clone();
            rpc.call::<_, ActionResult>(METHOD_GAME_STOP, &json!({ "id": gid }), move |res| {
                handle.update(move |s, _| {
                    if s.game_page.generation == epoch {
                        s.game_page.primary_busy = false;
                    }
                    match res {
                        Ok(r) if r.ok => {
                            if let Some(g) = s.games.iter_mut().find(|g| g.id == gid) {
                                g.is_running = false;
                                g.can_stop = false;
                            }
                            if let Some(msg) = r.message.filter(|m| !m.trim().is_empty()) {
                                s.game_page.status_msg = Some(msg);
                            }
                            let h2 = s.handle.clone();
                            let gid2 = gid.clone();
                            rpc2.call::<_, GameGetReply>(
                                METHOD_GAME_GET,
                                &json!({ "id": gid2 }),
                                move |gr| {
                                    if let Ok(reply) = gr
                                        && let Some(fresh) = reply.game
                                        && let Some(h) = h2
                                    {
                                        h.update(move |st, _| {
                                            if let Some(slot) =
                                                st.games.iter_mut().find(|g| g.id == fresh.id)
                                            {
                                                *slot = fresh;
                                            }
                                        });
                                    }
                                },
                            );
                        }
                        Ok(r) => {
                            let msg = r
                                .message
                                .filter(|m| !m.trim().is_empty())
                                .unwrap_or_else(|| "Could not close the game. Try again.".into());
                            s.game_page.status_msg = Some(msg.clone());
                            s.notice = Some(msg);
                        }
                        Err(_) => {
                            let msg = "Exo couldn’t close the game. Try again.";
                            s.game_page.status_msg = Some(msg.into());
                            s.notice = Some(msg.into());
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (id, epoch);
    }

    pub fn open_external_url(&mut self, url: &str) {
        if self.status == HostStatus::Standalone {
            self.notice = Some(format!("Open {url}"));
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let target = url.to_string();
            rpc.call::<_, OpenUrlReply>(
                METHOD_SHELL_OPEN_URL,
                &json!({ "url": target }),
                move |res| {
                    if let Err(e) = res {
                        eprintln!("shell.openUrl failed: {e}");
                        handle.update(move |s, _| {
                            s.notice = Some("Could not open the link. Try again.".into());
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = url;
    }

    pub fn open_message_link(&mut self, url: &str) {
        if let Some(uid) = url.strip_prefix("exo-user:") {
            let uid = uid.to_string();
            let known = self
                .discord
                .home
                .me
                .iter()
                .map(|m| {
                    let handle = m.name.split(' ').next().unwrap_or_default().to_lowercase();
                    (m.id.clone(), m.name.clone(), handle, m.avatar.clone())
                })
                .chain(self.discord.friends.iter().map(|f| {
                    (
                        f.id.clone(),
                        f.name.clone(),
                        f.username.clone().unwrap_or_default(),
                        f.avatar.clone(),
                    )
                }))
                .find(|(id, ..)| *id == uid)
                .or_else(|| {
                    self.discord
                        .chat
                        .messages_by_channel
                        .values()
                        .flatten()
                        .find_map(|m| {
                            (m.author.id == uid).then(|| {
                                (
                                    m.author.id.clone(),
                                    m.author
                                        .global_name
                                        .clone()
                                        .filter(|g| !g.is_empty())
                                        .unwrap_or_else(|| m.author.username.clone()),
                                    m.author.username.clone(),
                                    m.author.avatar_url(),
                                )
                            })
                        })
                });
            let (name, handle, avatar) = known.map(|(_, n, h, a)| (n, h, a)).unwrap_or_default();
            crate::discord_profile::open_profile(self, &uid, &name, &handle, avatar.as_deref());
            return;
        }
        let confirmed = self.discord.link_confirm.as_deref() == Some(url);
        self.discord.link_confirm = None;
        if self.status == HostStatus::Standalone {
            self.notice = Some(format!("Open {url}"));
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let target = url.to_string();
            rpc.call::<_, OpenUrlReply>(
                METHOD_SHELL_OPEN_URL,
                &json!({ "url": target, "guard": true, "confirmed": confirmed }),
                move |res| match res {
                    Ok(reply) if !reply.ok => handle.update(move |s, _| {
                        if let Some(brand) = reply.lookalike {
                            s.notice = Some(crate::discord_md::lookalike_question(&brand));
                            s.discord.link_confirm = Some(target);
                        } else {
                            s.notice =
                                Some(reply.message.unwrap_or_else(|| {
                                    "Could not open the link. Try again.".into()
                                }));
                        }
                    }),
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("shell.openUrl guarded failed: {e}");
                        handle.update(move |s, _| {
                            s.notice = Some("Could not open the link. Try again.".into());
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = confirmed;
    }

    pub fn select_game_source(&mut self, variant_id: &str) {
        let Some(base_id) = self.open_game_id.clone() else {
            return;
        };
        let Some(card) = self.games.iter().find(|g| g.id == base_id).cloned() else {
            return;
        };
        if !card.variants.iter().any(|v| v.id == variant_id) {
            return;
        }
        self.game_page.selected_variant_id = Some(variant_id.to_string());
        self.game_page.status_msg = None;
        if let Some(canon) = card.canonical_title_key.clone() {
            self.settings
                .preferred_game_sources
                .insert(canon.clone(), variant_id.to_string());
            #[cfg(windows)]
            if self.status == HostStatus::Connected
                && let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone())
            {
                let vid = variant_id.to_string();
                rpc.call::<_, LauncherSettings>(
                    METHOD_SETTINGS_SET,
                    &json!({ "preferredGameSources": { canon: vid } }),
                    move |res| {
                        if let Ok(saved) = res {
                            handle.update(move |s, _| {
                                s.settings = saved;
                            });
                        }
                    },
                );
            }
        }
        self.load_game_page_data(&base_id);
    }

    pub fn arm_game_confirm(&mut self, key: &str, tx: &mut Tx) -> bool {
        const ARMED_SECS: f64 = 4.0;
        if self.is_confirm_armed(key) {
            self.disarm_confirm();
            true
        } else {
            let deadline = self.now_secs() + ARMED_SECS;
            self.armed_confirm = Some((key.to_string(), deadline));
            tx.wake_after(Duration::from_secs_f64(ARMED_SECS));
            false
        }
    }

    pub fn handle_game_achievements(&mut self, ev: GameAchievementsEvent) -> bool {
        if ev.total == 0 {
            return false;
        }
        let store = self
            .games
            .iter()
            .find(|g| g.id == ev.id)
            .map(|g| g.store.as_str())
            .unwrap_or("");
        let sk = selection_key_for(&ev.id, store);
        GamePageState::cache_put(
            &mut self.game_page.achievements_cache,
            sk,
            (ev.unlocked, ev.total),
        );
        let is_open = self.current_open_game_id().as_deref() == Some(ev.id.as_str());
        if is_open {
            self.game_extras = Some(GameExtras {
                ok: true,
                achievements_unlocked: Some(ev.unlocked),
                achievements_total: Some(ev.total),
                message: None,
            });
        }
        is_open
    }

    pub fn on_game_run_state(&mut self, game_id: &str) {
        if self.current_open_game_id().as_deref() != Some(game_id) {
            return;
        }
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        self.fetch_game_properties_rpc(game_id, epoch);
        #[cfg(not(windows))]
        let _ = epoch;
    }

    pub fn poll_game_move_if_due(&mut self, now: f64) {
        let Some(due) = self.game_page.move_poll_due else {
            return;
        };
        if now < due {
            return;
        }
        self.game_page.move_poll_due = None;
        if let Some(gid) = self.current_open_game_id() {
            let epoch = self.game_page.generation;
            #[cfg(windows)]
            self.fetch_game_properties_rpc(&gid, epoch);
            #[cfg(not(windows))]
            let _ = (gid, epoch);
        }
    }

    pub fn tick_game_page_timers(&mut self, now: f64, tx: &mut Tx) {
        self.poll_game_move_if_due(now);
        if let Some(due) = self.game_page.move_poll_due {
            tx.wake_at(due);
        }
    }

    pub fn select_props_section(&mut self, section: PropsSectionId, idx: usize) {
        self.game_page.props_tab_id = Some(section);
        self.game_props_tab = idx;
    }
}
