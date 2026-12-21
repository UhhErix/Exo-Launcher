use crate::state::{AppState, HostStatus};
use exo_rpc::{
    ActionResult, ArtworkMutationResponse, DequeueReply, Game, GameAchievementsEvent, GameDetails,
    GameDetailsEvent, GameExtras, GameGetReply, GameProperties, GamePropertySetReply,
    InstallProgress, InstallResponse, METHOD_ART_REFETCH, METHOD_ART_REPLACE, METHOD_ART_RESET,
    METHOD_GAME_DEQUEUE, METHOD_GAME_DETAILS, METHOD_GAME_EXTRAS, METHOD_GAME_GET,
    METHOD_GAME_OPEN_FOLDER, METHOD_GAME_PROGRESS, METHOD_GAME_PROPERTIES,
    METHOD_GAME_PROPERTIES_SET, METHOD_GAME_REPAIR, METHOD_GAME_RESUME_DOWNLOAD, METHOD_GAME_STOP,
    METHOD_GAME_UNINSTALL, METHOD_PLAYTIME_SET_SEED, METHOD_SHELL_OPEN_URL, OpenUrlReply,
    PlaytimeKind, PlaytimeSeedReply, UninstallResponse,
};
#[cfg(any(test, feature = "dev-preview"))]
use exo_rpc::{GameContent, GameDetailNews, PropertyChoice};
use rune::{TextEdit, Tx};
use serde_json::json;
use std::borrow::Cow;
use std::collections::HashMap;
use std::time::Duration;

mod properties;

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

pub const GAME_STATUS_TTL_SECS: f64 = 4.5;

#[derive(Clone, Debug, PartialEq)]
pub struct GameStatusMsg {
    pub game_id: String,
    pub text: String,
    pub expires_at_s: f64,
}

#[derive(Clone, Debug)]
struct ConfirmedAwards {
    id: String,
    unlocked: u32,
    total: u32,
    pending: Option<PendingHighlights>,
}

#[derive(Clone, Debug)]
struct PendingHighlights {
    unlocked: u32,
    total: u32,
    rows: Vec<exo_rpc::GameDetailAchievement>,
}

#[derive(Clone, Debug, Default)]
pub struct GamePageState {
    pub generation: u64,
    pub extras_loading: bool,
    extras_request: u64,
    pub achievements_cache: HashMap<String, (u32, u32)>,
    confirmed_awards: Option<ConfirmedAwards>,
    coverage_revisions: HashMap<String, u64>,
    pub props_cache: HashMap<String, GameProperties>,
    #[cfg(any(windows, test))]
    property_requests: properties::Requests,
    pub details_cache: HashMap<String, GameDetails>,
    pub details_busy: Option<String>,
    #[cfg(windows)]
    details_request: u64,
    #[cfg(windows)]
    auto_update_revision: u64,
    #[cfg(windows)]
    auto_update_writes: HashMap<String, (bool, bool)>,
    pub auto_update: Option<bool>,
    pub auto_update_cache: HashMap<String, bool>,
    pub auto_update_busy: bool,
    pub props_load_error: Option<String>,
    pub(crate) pending_tasks: HashMap<String, &'static str>,
    pub(crate) uninstall_target: Option<String>,
    pub props_notes: HashMap<String, RowNote>,
    pub beta_code: TextEdit,
    pub beta_code_changed_since_submit: bool,
    pub starting_hours: TextEdit,
    pub(crate) saved_seed_minutes: Option<u64>,
    pub art_action: Option<ArtAction>,
    pub pending_choice: Option<PendingChoice>,
    pub launch_opts_editing: bool,
    pub primary_busy: bool,
    pub pending_actions: HashMap<String, PrimaryActionKind>,
    pub status_msg: Option<GameStatusMsg>,
    pub selected_variant_id: Option<String>,
    pub(crate) draft_variant_id: Option<String>,
    pub move_poll_due: Option<f64>,
    pub move_poll_interval: f64,
    pub move_last_done: Option<u64>,
    pub upscalers: crate::game_upscalers::GameUpscalersState,
    pub description_open: bool,
    pub achievements_open: bool,
    extras_key: Option<String>,
    pub manage_open: bool,
}

impl GamePageState {
    pub fn new() -> Self {
        Self {
            beta_code: TextEdit::default(),
            move_poll_interval: MOVE_POLL_BASE_SECS,
            ..Self::default()
        }
    }

    #[cfg(any(test, feature = "dev-preview"))]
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

    pub fn set_status(&mut self, game_id: impl Into<String>, text: impl Into<String>, now_s: f64) {
        let text = text.into();
        if text.trim().is_empty() {
            self.status_msg = None;
        } else {
            self.status_msg = Some(GameStatusMsg {
                game_id: game_id.into(),
                text,
                expires_at_s: now_s + GAME_STATUS_TTL_SECS,
            });
        }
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
        self.auto_update = None;
        self.auto_update_busy = false;
        self.props_load_error = None;
        self.uninstall_target = None;
        self.props_notes.clear();
        #[cfg(any(windows, test))]
        {
            self.props_notes = self.property_requests.enter(id);
        }
        self.beta_code = TextEdit::default();
        self.beta_code_changed_since_submit = false;
        self.starting_hours = TextEdit::default();
        self.art_action = None;
        self.pending_choice = None;
        self.launch_opts_editing = false;
        self.primary_busy = false;
        self.status_msg = None;
        self.move_poll_due = None;
        self.move_poll_interval = MOVE_POLL_BASE_SECS;
        self.move_last_done = None;
        self.description_open = false;
        self.achievements_open = false;
        self.confirmed_awards = None;
        self.extras_loading = false;
        self.manage_open = false;
        self.details_busy = None;
        self.upscalers.clear_for_game(id);
    }
}

#[cfg(any(test, feature = "dev-preview"))]
pub fn demo_game_details() -> GameDetails {
    GameDetails {
        ok: true,
        id: "demo:elden".into(),
        description: Some("A Tarnished journeys through the Lands Between.".into()),
        developer: Some("FromSoftware, Inc.".into()),
        publisher: Some("Bandai Namco Entertainment".into()),
        release_date: Some("2022-02-25".into()),
        genres: vec!["Action".into(), "RPG".into()],
        modes: vec!["single-player".into(), "multiplayer".into(), "co-op".into()],
        metacritic_score: Some(96),
        rating_source: Some("Metacritic".into()),
        rating_summary: Some("96 on Metacritic".into()),
        controller_support: Some("full".into()),
        cloud_saves: Some(true),
        news: vec![GameDetailNews {
            title: "Update 1.16 out now".into(),
            date_utc: Some("2026-12-01T00:00:00Z".into()),
            url: "https://example.invalid/news".into(),
        }],
        source: Some("Steam store".into()),
        ..Default::default()
    }
}

#[cfg(any(test, feature = "dev-preview"))]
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

pub use crate::library_state::is_installing_game;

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

pub(crate) fn is_queued_game(s: &AppState, game: &Game) -> bool {
    s.install_queue.as_ref().is_some_and(|q| {
        q.queued_game_ids
            .iter()
            .any(|id| is_installing_game(game, Some(id.as_str())))
    })
}

pub(crate) fn paused_for_game<'a>(
    s: &'a AppState,
    game: &Game,
) -> Option<&'a exo_rpc::events::PausedDownloadItem> {
    s.install_queue
        .as_ref()?
        .paused_downloads
        .iter()
        .find(|p| is_installing_game(game, Some(&p.game_id)))
}

impl AppState {
    /// True when the Library's game pane is on screen and its only active
    /// transfer is that page's own game. The page draws the progress itself,
    /// so the top bar can use its ring without a second percentage label.
    pub fn game_page_shows_active_transfer(&self) -> bool {
        if self.room != crate::state::Room::Library
            || self.library_all_games
            || self.settings_open
            || self.media.captures_ui.open
        {
            return false;
        }
        if !crate::library::preview_shown(crate::library::viewport(self).0) {
            return false;
        }
        let Some(base) = self.selected_game() else {
            return false;
        };
        let active = self.active_game_view(base);
        transfer_for_game(self.install_progress.as_ref(), &active).is_some()
    }

    /// Every transfer the top bar counts: the active one, queued games and
    /// paused downloads, with the active transfer's overall percent.
    pub fn transfer_indicator(&self) -> (u32, Option<u32>) {
        let active = self.install_progress.as_ref().filter(|p| p.is_active);
        let mut count = u32::from(active.is_some());
        if let Some(queue) = self.install_queue.as_ref() {
            let active_id = active.and_then(|p| p.game_id.as_deref());
            let pending = |id: &str| active_id.is_none_or(|a| !a.eq_ignore_ascii_case(id));
            count += queue
                .queued_game_ids
                .iter()
                .filter(|id| {
                    pending(id)
                        && !queue
                            .paused_downloads
                            .iter()
                            .any(|p| p.game_id.eq_ignore_ascii_case(id))
                })
                .count() as u32;
            count += queue
                .paused_downloads
                .iter()
                .filter(|p| pending(&p.game_id))
                .count() as u32;
        }
        let pct = active.and_then(transfer_percent).map(|p| p.round() as u32);
        (count, pct)
    }
}

pub fn transfer_percent(progress: &InstallProgress) -> Option<f64> {
    if progress.percent.is_finite() && progress.percent > 0.0 && progress.percent <= 100.0 {
        return Some(progress.percent);
    }
    let phase = progress.phase.to_ascii_lowercase();
    if !matches!(
        phase.as_str(),
        "" | "downloading" | "installing" | "verifying" | "staging" | "patching" | "allocating"
    ) {
        return None;
    }
    if progress.bytes_to_download > 0 && progress.bytes_downloaded <= progress.bytes_to_download {
        let pct = (100.0 * progress.bytes_downloaded as f64) / progress.bytes_to_download as f64;
        if pct.is_finite() && (0.0..=100.0).contains(&pct) {
            return Some(pct);
        }
    }
    None
}

pub(crate) fn verifying_files(progress: &InstallProgress) -> bool {
    progress.phase.eq_ignore_ascii_case("verifying")
        || progress.status.as_deref().is_some_and(|status| {
            status
                .split_whitespace()
                .any(|word| word.eq_ignore_ascii_case("verifying"))
        })
}

pub(crate) fn transfer_phase(progress: &InstallProgress) -> &'static str {
    if verifying_files(progress) {
        return "Verifying";
    }
    match progress.phase.as_str() {
        "allocating" | "preparing" => "Preparing",
        "patching" => "Patching",
        "installing" | "staging" => "Installing",
        "finalizing" => "Finalizing",
        "downloading" => "Downloading",
        "completed" => "Finalizing",
        // Nothing names the stage: a transfer that is moving bytes is downloading, one that isn't yet is preparing.
        _ => status_stage(progress).unwrap_or(
            if progress.percent > 0.0 || progress.bytes_to_download > 0 {
                "Downloading"
            } else {
                "Preparing"
            },
        ),
    }
}

/// The stage a transfer's status names when its phase doesn't ("" or a store's own word): the
/// status's first word, so "Installing…" reads as installing rather than as a vague catch-all.
fn status_stage(progress: &InstallProgress) -> Option<&'static str> {
    let status = progress
        .status
        .as_deref()?
        .trim_start()
        .to_ascii_lowercase();
    let first = status.split(|c: char| !c.is_ascii_alphabetic()).next()?;
    Some(match first {
        "downloading" => "Downloading",
        "installing" | "staging" => "Installing",
        "updating" => "Updating",
        "patching" => "Patching",
        "preparing" | "allocating" | "starting" => "Preparing",
        "finalizing" => "Finalizing",
        _ => return None,
    })
}

pub fn install_verb(progress: &InstallProgress, action: PrimaryActionKind) -> &'static str {
    let phase = progress.phase.to_ascii_lowercase();
    let status = progress
        .status
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    if verifying_files(progress) {
        return "Verifying";
    }
    if matches!(
        phase.as_str(),
        "finalizing" | "patching" | "allocating" | "preparing"
    ) {
        return transfer_phase(progress);
    }
    if phase == "installing" {
        return if action == PrimaryActionKind::Update {
            "Updating"
        } else {
            "Installing"
        };
    }
    if progress.bytes_to_download == 0
        && (status.contains("starting")
            || status.contains("waiting")
            || status.contains("requesting")
            || status.contains("queued")
            || status.contains("preparing"))
    {
        return "Waiting";
    }
    if action == PrimaryActionKind::Update {
        "Updating"
    } else {
        "Downloading"
    }
}

pub(crate) fn game_disk_size(game: &Game, props: Option<&GameProperties>) -> Option<(u64, bool)> {
    let measured = game.size_bytes.filter(|&size| size > 0);
    let reported = props
        .filter(|p| p.ok && (p.store.is_empty() || p.store.eq_ignore_ascii_case(&game.store)))
        .and_then(|p| p.size_bytes)
        .filter(|&size| size > 0);
    let bytes = reported.or(measured)?;
    Some((bytes, game.size_approximate && measured == Some(bytes)))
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

/// A size from a folder walk that could not read every file is a floor.
pub fn format_game_size(bytes: u64, approximate: bool) -> String {
    let size = format_size(bytes);
    if approximate {
        format!("{size}+")
    } else {
        size
    }
}

fn parse_iso_unix_secs(raw: &str) -> Option<i64> {
    crate::state::parse_iso_utc_ms(raw).map(|ms| ms.div_euclid(1000))
}

pub fn format_relative_last_played(raw: Option<&str>) -> Option<String> {
    let s = raw.filter(|v| !v.trim().is_empty())?;
    let ts = parse_iso_unix_secs(s)?;
    let now = crate::state::now_unix_secs();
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
        _ => return Some(s.chars().take(10).collect()),
    };
    let day = s
        .get(8..10)
        .and_then(|d| d.parse::<u32>().ok())
        .unwrap_or(1);
    Some(format!("{month} {day}"))
}

pub fn download_question(name: &str, bytes: Option<u64>) -> String {
    match bytes.filter(|&b| b > 0) {
        Some(b) => format!("Download {name} ({})?", format_size(b)),
        None => format!("Download {name}?"),
    }
}

pub fn format_seed_hours(minutes: Option<u64>) -> String {
    let Some(m) = minutes.filter(|&m| m > 0) else {
        return String::new();
    };
    match (m / 60, m % 60) {
        (hours, 0) => hours.to_string(),
        (0, mins) => format!("{mins}m"),
        (hours, mins) => format!("{hours}h {mins}m"),
    }
}

pub fn parse_starting_hours_minutes(raw: &str) -> Result<Option<u64>, &'static str> {
    const HELP: &str = "Enter hours, like 120 or 240h 15m.";
    fn number(token: &str) -> Option<f64> {
        let (whole, fraction) = token.split_once('.').unwrap_or((token, ""));
        let mut groups = whole.split(',');
        let first = groups.next()?;
        let grouped = whole.contains(',');
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if !digits(first) || (grouped && first.len() > 3) {
            return None;
        }
        if !groups.all(|g| g.len() == 3 && digits(g)) {
            return None;
        }
        if token.contains('.') && !digits(fraction) {
            return None;
        }
        token.replace(',', "").parse().ok()
    }
    let text = raw.trim().to_ascii_lowercase();
    if text.is_empty() {
        return Ok(None);
    }
    let hours = if let Some(hours) = number(&text) {
        hours
    } else {
        let (mut hours, mut minutes) = (None, None);
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let end = rest
                .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
                .ok_or(HELP)?;
            let value = number(rest[..end].trim_end_matches(',')).ok_or(HELP)?;
            let tail = rest[end..].trim_start();
            let word = tail
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(tail.len());
            let slot = match &tail[..word] {
                "h" | "hr" | "hrs" | "hour" | "hours" => &mut hours,
                "m" | "min" | "mins" | "minute" | "minutes" => &mut minutes,
                _ => return Err(HELP),
            };
            if slot.replace(value).is_some() {
                return Err(HELP);
            }
            rest = tail[word..].trim_start_matches([' ', ',']);
        }
        hours.unwrap_or(0.0) + minutes.unwrap_or(0.0) / 60.0
    };
    if !hours.is_finite() || !(0.0..=166_666.0).contains(&hours) {
        return Err(HELP);
    }
    let minutes = (hours * 60.0).round() as u64;
    if minutes == 0 {
        Ok(None)
    } else {
        Ok(Some(minutes))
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
    pub fn pending_primary(&self, game: &Game) -> Option<PrimaryActionKind> {
        let pending = &self.game_page.pending_actions;
        pending
            .get(&game.id)
            .or_else(|| game.variants.iter().find_map(|v| pending.get(&v.id)))
            .copied()
    }

    pub(crate) fn uninstalling(&self, id: &str) -> bool {
        self.game_page.pending_tasks.get(id) == Some(&"uninstall")
    }

    pub fn primary_blocked(&self, id: &str) -> bool {
        let pending = &self.game_page.pending_actions;
        self.uninstalling(id)
            || pending.contains_key(id)
            || self.feedback.installing.as_deref() == Some(id)
            || (!pending.is_empty()
                && self.games.iter().any(|game| {
                    (game.id == id || game.variants.iter().any(|v| v.id == id))
                        && self.pending_primary(game).is_some()
                }))
    }

    pub fn apply_action_queue(&mut self, id: &str, r: &mut ActionResult) {
        if r.queued || r.queued_game_ids.is_some() || r.paused_downloads.is_some() {
            let queue = self.install_queue.get_or_insert_with(Default::default);
            if let Some(ids) = r.queued_game_ids.take() {
                queue.queued_game_ids = ids;
            } else if r.queued
                && !queue
                    .queued_game_ids
                    .iter()
                    .any(|gid| gid.eq_ignore_ascii_case(id))
            {
                queue.queued_game_ids.push(id.to_string());
            }
            if let Some(paused) = r.paused_downloads.take() {
                queue.paused_downloads = paused;
            }
        }
        if let Some(p) = r.progress.take().filter(|p| p.is_active) {
            self.install_progress = Some(p);
        }
    }

    pub(crate) fn selected_variant<'a>(&self, base: &'a Game) -> Option<&'a exo_rpc::GameVariant> {
        if base.variants.is_empty() {
            return None;
        }
        if let Some(id) = self
            .game_page
            .selected_variant_id
            .as_deref()
            .or(self.game_page.draft_variant_id.as_deref())
        {
            if id == base.id {
                return None;
            }
            if let Some(source) = base.variants.iter().find(|v| v.id == id) {
                return Some(source);
            }
        }
        if base.variants.len() < 2 {
            return None;
        }
        let key = base.canonical_title_key.as_ref()?;
        let preferred = self.settings.preferred_game_sources.get(key)?;
        base.variants.iter().find(|v| {
            v.installed
                && !v.id.eq_ignore_ascii_case(&base.id)
                && v.id.eq_ignore_ascii_case(preferred)
        })
    }

    pub(crate) fn active_card(&self, id: &str) -> Option<Cow<'_, Game>> {
        self.games
            .iter()
            .find(|g| g.id == id)
            .map(|g| self.active_game_view(g))
    }

    pub fn active_game_view<'a>(&self, base: &'a Game) -> Cow<'a, Game> {
        let selected = self.selected_variant(base).or_else(|| {
            base.variants
                .iter()
                .find(|copy| copy.id == base.id && copy.store.eq_ignore_ascii_case(&base.store))
        });
        match selected {
            Some(copy) => Cow::Owned(base.for_copy(copy)),
            None => Cow::Borrowed(base),
        }
    }

    pub fn load_game_page_data(&mut self, id: &str) {
        let active_game = self
            .games
            .iter()
            .find(|g| g.id == id)
            .map(|g| self.active_game_view(g));
        let effective_id = active_game
            .as_ref()
            .map(|g| g.id.clone())
            .unwrap_or_else(|| id.to_string());
        let store = active_game
            .as_ref()
            .map(|g| g.store.clone())
            .unwrap_or_default();
        let installed = active_game.as_ref().is_some_and(|g| g.installed);
        let owned = active_game.as_ref().is_some_and(|g| g.owned);
        let portable = active_game.as_ref().is_some_and(|g| g.is_add_portable);
        let seed_minutes = active_game.as_ref().and_then(|g| g.playtime_seed_minutes);
        self.game_page.saved_seed_minutes = seed_minutes;
        let can_auto_update =
            !portable && !store.eq_ignore_ascii_case("local") && (installed || owned);

        if self.status == HostStatus::Standalone {
            self.game_page.starting_hours.text = format_seed_hours(seed_minutes);
            self.game_page.starting_hours.sync_invariants();
            #[cfg(any(test, feature = "dev-preview"))]
            if self.game_props.is_none() {
                self.game_props = Some(demo_game_properties());
            }
            #[cfg(any(test, feature = "dev-preview"))]
            if self.game_details.is_none() {
                self.game_details = Some(demo_game_details());
            }
            if let Some(opts) = self
                .game_props
                .as_ref()
                .and_then(|p| p.launch_options.as_deref())
            {
                self.props_launch_opts.text = opts.to_string();
                self.props_launch_opts.sync_invariants();
            }
            self.game_page.auto_update = can_auto_update.then(|| {
                self.game_page
                    .auto_update_cache
                    .get(&effective_id)
                    .copied()
                    .or_else(|| {
                        self.downloads
                            .list
                            .as_ref()
                            .and_then(|l| {
                                l.lines
                                    .iter()
                                    .find(|x| x.game_id.eq_ignore_ascii_case(&effective_id))
                            })
                            .map(|x| x.auto_update)
                    })
                    .unwrap_or(true)
            });
            return;
        }

        let sel_key = selection_key_for(&effective_id, &store);
        let refresh = self.game_page.extras_key.as_ref() == Some(&sel_key);
        let keep_sheet = refresh && self.game_page.achievements_open;
        self.game_page.clear_for_game(&effective_id, &store);
        self.game_page.achievements_open = keep_sheet;
        self.game_page.extras_key = Some(sel_key.clone());
        self.game_page.starting_hours.text = format_seed_hours(seed_minutes);
        self.game_page.starting_hours.sync_invariants();
        let stage_only = crate::typecast::active(self);
        if !stage_only && store.eq_ignore_ascii_case("riot") {
            self.load_riot_accounts();
        }
        let epoch = self.game_page.generation;
        if can_auto_update {
            self.game_page.auto_update =
                self.game_page.auto_update_cache.get(&effective_id).copied();
            #[cfg(windows)]
            if let Some(&(_, on)) = self.game_page.auto_update_writes.get(&effective_id) {
                self.game_page.auto_update_busy = true;
                self.game_page.auto_update = Some(on);
            }
        }
        if !refresh || self.game_extras.is_none() {
            if let Some(&(unlocked, total)) = self.game_page.achievements_cache.get(&sel_key) {
                self.game_extras = Some(GameExtras {
                    account_revision: self.lib.account_revision,
                    coverage_revision: self
                        .game_page
                        .coverage_revisions
                        .get(&effective_id)
                        .copied()
                        .unwrap_or_default(),
                    ok: true,
                    achievements_unlocked: Some(unlocked),
                    achievements_total: Some(total),
                    message: None,
                    achievements: Vec::new(),
                    download_bytes: None,
                    install_location: None,
                });
            } else {
                self.game_extras = None;
            }
        }
        self.game_details = self.game_page.details_cache.get(&effective_id).cloned();
        self.game_page.details_busy = self
            .game_details
            .as_ref()
            .filter(|d| d.pending)
            .map(|_| effective_id.clone());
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
        self.fetch_game_page_rpcs(
            &effective_id,
            &sel_key,
            installed && !portable,
            can_auto_update,
            epoch,
            stage_only,
        );
    }

    #[cfg(windows)]
    fn refresh_open_copy(&self, game_id: &str, epoch: u64) {
        let id = game_id.to_string();
        let revision = self.library_revision;
        self.call_current_host::<GameGetReply, _>(
            METHOD_GAME_GET,
            json!({"id": id}),
            move |s, reply| {
                if s.library_revision == revision
                    && s.game_page.generation == epoch
                    && s.current_open_game_id().as_deref() == Some(id.as_str())
                    && let Ok(reply) = reply
                    && reply.ok
                    && reply.account_revision == s.lib.account_revision
                    && let Some(game) = reply.game
                    && game.id == id
                {
                    s.apply_game_refresh(game);
                }
            },
        );
    }

    #[cfg(windows)]
    fn fetch_game_page_rpcs(
        &mut self,
        game_id: &str,
        sel_key: &str,
        installed_actions: bool,
        can_auto_update: bool,
        epoch: u64,
        stage_only: bool,
    ) {
        if self.rpc.is_none() || self.handle.is_none() {
            return;
        }

        let details_cached = self
            .game_details
            .as_ref()
            .is_some_and(|d| d.id == game_id && !d.pending);
        if !details_cached {
            let gid = game_id.to_string();
            let detail_request = self.game_page.details_request;
            self.call_current_host::<GameDetails, _>(
                METHOD_GAME_DETAILS,
                json!({"id": gid}),
                move |s, reply| {
                    if s.game_page.generation == epoch
                        && s.game_page.details_request == detail_request
                        && s.current_open_game_id().as_deref() == Some(gid.as_str())
                        && let Ok(details) = reply
                        && details.id == gid
                    {
                        s.apply_game_details(details);
                    }
                },
            );
        }
        if stage_only {
            return;
        }

        self.refresh_open_copy(game_id, epoch);
        self.fetch_game_extras(game_id, sel_key.into());

        let gid = game_id.to_string();
        self.call_current_host::<InstallProgress, _>(
            METHOD_GAME_PROGRESS,
            json!({"id": gid}),
            move |s, reply| {
                if s.game_page.generation == epoch
                    && s.current_open_game_id().as_deref() == Some(gid.as_str())
                    && let Ok(progress) = reply
                    && progress.is_active
                    && progress.game_id.as_deref() == Some(gid.as_str())
                {
                    s.install_progress = Some(progress);
                }
            },
        );

        if can_auto_update && !self.game_page.auto_update_busy {
            let gid = game_id.to_string();
            let request = self.game_page.auto_update_revision;
            self.call_current_host::<serde_json::Value, _>(
                "game.autoUpdate",
                json!({"id": gid}),
                move |s, res| {
                    if s.game_page.generation == epoch
                        && s.game_page.auto_update_revision == request
                        && s.current_open_game_id().as_deref() == Some(gid.as_str())
                        && let Ok(reply) = res
                        && reply.get("ok").and_then(|v| v.as_bool()) == Some(true)
                        && let Some(on) = reply.get("on").and_then(|v| v.as_bool())
                    {
                        s.reflect_auto_update(&gid, on);
                        s.game_page.auto_update = Some(on);
                    }
                },
            );
        }

        if !installed_actions {
            return;
        }

        self.fetch_game_properties_rpc(game_id, epoch);
        self.fetch_game_upscalers_rpc(game_id, epoch);
    }

    fn reflect_auto_update(&mut self, id: &str, on: bool) {
        GamePageState::cache_put(&mut self.game_page.auto_update_cache, id.to_string(), on);
        if let Some(list) = self.downloads.list.as_mut() {
            for line in &mut list.lines {
                if line.game_id.eq_ignore_ascii_case(id) {
                    line.auto_update = on;
                }
            }
        }
    }

    pub fn set_game_auto_update(&mut self, id: &str, on: bool) {
        if self.game_page.auto_update_busy || self.current_open_game_id().as_deref() != Some(id) {
            return;
        }
        self.game_page.set_note("autoUpdate", "", false);
        if self.status == HostStatus::Standalone {
            self.game_page.auto_update = Some(on);
            self.reflect_auto_update(id, on);
            return;
        }
        #[cfg(windows)]
        if self.status == HostStatus::Connected && self.rpc.is_some() && self.handle.is_some() {
            let prev = self.game_page.auto_update.unwrap_or(!on);
            let gid = id.to_string();
            self.game_page.auto_update_revision =
                self.game_page.auto_update_revision.wrapping_add(1);
            self.game_page
                .auto_update_writes
                .insert(gid.clone(), (prev, on));
            self.game_page.auto_update_busy = true;
            self.game_page.auto_update = Some(on);
            self.reflect_auto_update(id, on);
            self.call_current_host::<serde_json::Value, _>(
                "game.autoUpdate",
                json!({"id": gid, "on": on}),
                move |s, reply| {
                    s.game_page.auto_update_writes.remove(&gid);
                    let result = reply.as_ref().ok();
                    let saved = result.and_then(|r| r["ok"].as_bool()) == Some(true);
                    let value = if saved {
                        result.and_then(|r| r["on"].as_bool()).unwrap_or(on)
                    } else {
                        prev
                    };
                    s.reflect_auto_update(&gid, value);
                    if s.current_open_game_id().as_deref() == Some(gid.as_str()) {
                        s.game_page.auto_update_busy = false;
                        s.game_page.auto_update = Some(value);
                        if !saved {
                            let msg = result
                                .and_then(|r| r["message"].as_str())
                                .map(str::trim)
                                .filter(|m| !m.is_empty())
                                .unwrap_or("Exo couldn't save that change. Try again.");
                            s.game_page.set_note("autoUpdate", msg, true);
                        }
                    }
                },
            );
            return;
        }
        self.game_page
            .set_note("autoUpdate", "Reconnect to Exo to save changes.", true);
    }

    /// Cache one game's details and show it when that game is the open one.
    /// Returns true when it became the shown record. A refresh that lands after
    /// the player moved to another game is cached but never shown over it.
    pub fn apply_game_details(&mut self, mut details: GameDetails) -> bool {
        if details.account_revision != self.lib.account_revision || details.id.is_empty() {
            return false;
        }
        let current = self.accept_award_coverage(&details.id, details.coverage_revision);
        if !current {
            let previous = self.game_page.details_cache.get(&details.id);
            if !details.ok
                || details.pending
                || previous.is_some_and(|old| old.ok && !old.pending && !old.stale)
            {
                return false;
            }
            details.coverage_revision = self.game_page.coverage_revisions[&details.id];
            details.recent_achievements.clear();
            details.achievements_unlocked = previous.and_then(|page| page.achievements_unlocked);
            details.achievements_total = previous.and_then(|page| page.achievements_total);
            if let Some(page) = previous {
                details
                    .recent_achievements
                    .clone_from(&page.recent_achievements);
            }
        }
        let is_open = self.current_open_game_id().as_deref() == Some(details.id.as_str());
        if details.pending {
            if is_open {
                self.game_page.details_busy = Some(details.id.clone());
            }
            if self
                .game_page
                .details_cache
                .get(&details.id)
                .is_some_and(|old| old.ok && !old.pending)
            {
                return is_open;
            }
        } else if self.game_page.details_busy.as_deref() == Some(details.id.as_str()) {
            self.game_page.details_busy = None;
        }
        if is_open
            && let Some(known) = self
                .game_page
                .confirmed_awards
                .as_mut()
                .filter(|known| known.id == details.id)
        {
            if current {
                known.pending = details
                    .achievements_unlocked
                    .zip(details.achievements_total)
                    .filter(|&(unlocked, total)| {
                        total != 0
                            && unlocked <= total
                            && (total != known.total || unlocked > known.unlocked)
                            && !details.recent_achievements.is_empty()
                            && details.recent_achievements.len() <= unlocked as usize
                    })
                    .map(|(unlocked, total)| PendingHighlights {
                        unlocked,
                        total,
                        rows: std::mem::take(&mut details.recent_achievements),
                    });
            }
            Self::reconcile_highlights(&mut details, known.unlocked, known.total);
        }
        GamePageState::cache_put(
            &mut self.game_page.details_cache,
            details.id.clone(),
            details.clone(),
        );
        if is_open {
            self.game_details = Some(details);
        }
        is_open
    }

    /// The open game's details, for the layout code.
    pub fn selected_game_details(&self) -> Option<&GameDetails> {
        self.game_details.as_ref()
    }

    /// A host refresh landed (game.detailsUpdated): cache it, and show it if its
    /// game is still the open one.
    pub fn handle_game_details_updated(&mut self, ev: GameDetailsEvent) -> bool {
        let details = if ev.details.id.is_empty() {
            GameDetails {
                id: ev.id.clone(),
                ..ev.details
            }
        } else {
            ev.details
        };
        if details.account_revision != self.lib.account_revision
            || (!ev.id.is_empty() && details.id != ev.id)
        {
            return false;
        }
        #[cfg(windows)]
        let completed = !details.pending
            && self
                .game_page
                .coverage_revisions
                .get(&details.id)
                .is_none_or(|&previous| details.coverage_revision >= previous);
        let shown = self.apply_game_details(details);
        #[cfg(windows)]
        if shown && completed {
            self.game_page.details_request = self.game_page.details_request.wrapping_add(1);
        }
        shown
    }

    pub fn current_open_game_id(&self) -> Option<String> {
        let id = self.selected_game_id.as_ref()?;
        let variant = self
            .games
            .iter()
            .find(|g| g.id == *id)
            .and_then(|g| self.selected_variant(g));
        Some(variant.map_or(id, |v| &v.id).clone())
    }

    pub fn save_starting_hours(&mut self, id: &str) {
        if self.game_page.busy_property(id).is_some() {
            return;
        }
        let raw = self.game_page.starting_hours.text.clone();
        match parse_starting_hours_minutes(&raw) {
            Ok(minutes) => self.apply_starting_hours(id, minutes),
            Err(msg) => self.game_page.set_note("startingHours", msg, true),
        }
    }

    pub fn clear_starting_hours(&mut self, id: &str) {
        self.apply_starting_hours(id, None);
    }

    fn apply_starting_hours(&mut self, id: &str, minutes: Option<u64>) {
        if self.game_page.busy_property(id).is_some() {
            return;
        }
        self.game_page.set_note("startingHours", "", false);
        if self.status == HostStatus::Standalone {
            self.edit_source_playtime(id, |store, total, previous| {
                let tracked = total.saturating_sub(previous.unwrap_or_default());
                let kind = if minutes.is_some() {
                    PlaytimeKind::Estimated
                } else if tracked > 0 && store.eq_ignore_ascii_case("riot") {
                    PlaytimeKind::Tracked
                } else {
                    PlaytimeKind::Exact
                };
                (
                    tracked.saturating_add(minutes.unwrap_or_default()),
                    kind,
                    minutes,
                )
            });
            self.game_page.saved_seed_minutes = minutes;
            self.game_page.starting_hours.text = format_seed_hours(minutes);
            self.game_page.starting_hours.sync_invariants();
            self.game_page.set_note(
                "startingHours",
                if minutes.is_some() {
                    "Saved."
                } else {
                    "Cleared."
                },
                false,
            );
            self.finish_copy_draft();
            return;
        }

        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.game_page
                .pending_tasks
                .insert(id.to_owned(), "startingHours");
            let gid = id.to_string();
            let account = self.lib.account_revision;
            let submitted = self.game_page.starting_hours.text.clone();
            self.call_current_host::<PlaytimeSeedReply, _>(
                METHOD_PLAYTIME_SET_SEED,
                json!({ "gameId": gid, "minutes": minutes }),
                move |s, res| {
                    s.game_page.pending_tasks.remove(&gid);
                    if s.lib.account_revision != account {
                        return;
                    }
                    if let Ok(r) = &res
                        && r.ok
                    {
                        s.edit_source_playtime(&gid, |_, _, _| {
                            (r.playtime_minutes, r.playtime_kind, r.seed_minutes)
                        });
                    }
                    if s.game_page.generation != epoch
                        || s.current_open_game_id().as_deref() != Some(gid.as_str())
                    {
                        return;
                    }
                    match res {
                        Ok(r) if r.ok => {
                            s.game_page.saved_seed_minutes = r.seed_minutes;
                            if s.game_page.starting_hours.text != submitted {
                                s.finish_copy_draft();
                                return;
                            }
                            s.game_page.starting_hours.text = format_seed_hours(r.seed_minutes);
                            s.game_page.starting_hours.sync_invariants();
                            let done = if r.seed_minutes.is_some() {
                                "Saved"
                            } else {
                                "Cleared"
                            };
                            let note = match r.account.as_deref() {
                                Some(account) => format!("{done} for {account}."),
                                None => format!("{done}."),
                            };
                            if r.account.is_some() {
                                s.lib.riot_current_account = r.account.clone();
                            }
                            s.game_page.set_note("startingHours", note, false);
                            s.finish_copy_draft();
                        }
                        Ok(r) => s.game_page.set_note(
                            "startingHours",
                            r.message
                                .unwrap_or_else(|| "Couldn’t save starting hours.".into()),
                            true,
                        ),
                        Err(e) => s.game_page.set_note(
                            "startingHours",
                            format!("Couldn’t save starting hours: {e}"),
                            true,
                        ),
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = epoch;
    }

    pub fn repair_game_props(&mut self, id: &str) {
        if self.game_page.busy_property(id).is_some() || self.game_page.move_in_progress(id) {
            return;
        }
        self.game_page.set_note("verify", "", false);
        if self.status == HostStatus::Standalone {
            self.game_page.set_note("verify", "Files verified.", false);
            return;
        }
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.game_page.pending_tasks.insert(id.to_owned(), "verify");
            let gid = id.to_string();
            self.call_current_host::<InstallResponse, _>(
                METHOD_GAME_REPAIR,
                json!({ "id": gid }),
                move |s, res| {
                    s.game_page.pending_tasks.remove(&gid);
                    if s.game_page.generation != epoch {
                        return;
                    }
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
                },
            );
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
        if self.game_page.primary_busy
            || self
                .game_props
                .as_ref()
                .is_some_and(|p| p.running || p.moving.is_some())
        {
            return;
        }
        let Some(card) = self.selected_game() else {
            return;
        };
        let Some(target) = self.removal_target(card).filter(|t| t.id == id && !t.busy) else {
            return;
        };
        let added_here = target.local;
        if self.status == HostStatus::Standalone {
            #[cfg(test)]
            {
                self.feedback.invoked = Some(format!("uninstall:{id}"));
            }
            return;
        }
        let fallback = if added_here {
            "Exo couldn’t remove the game. Try again."
        } else {
            "Exo couldn’t uninstall the game. Try again."
        };
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.answers.clear(&format!("uninstall:{id}"));
            self.game_page
                .pending_tasks
                .insert(id.to_owned(), "uninstall");
            let gid = id.to_string();
            self.call_current_host::<UninstallResponse, _>(
                METHOD_GAME_UNINSTALL,
                json!({ "id": gid }),
                move |s, res| {
                    s.game_page.pending_tasks.remove(&gid);
                    match res {
                        Ok(r) if r.ok || r.handoff_only => {
                            if r.handoff_only || r.queued {
                                let msg =
                                    r.message.filter(|m| !m.trim().is_empty()).unwrap_or_else(
                                        || "Finish uninstalling it in the store app.".into(),
                                    );
                                if s.game_page.generation == epoch {
                                    s.game_page
                                        .set_status(&gid, msg.clone(), s.lib.last_tick_secs);
                                }
                                s.answers.stage(
                                    format!("uninstall:{gid}"),
                                    exo_kit::Answer::done(if r.handoff_only {
                                        "Finish in the store"
                                    } else {
                                        "Uninstall queued"
                                    }),
                                );
                            } else {
                                if s.game_page.generation == epoch
                                    && s.current_open_game_id().as_deref() == Some(gid.as_str())
                                {
                                    s.props_open = false;
                                    s.disarm_confirm();
                                }
                                s.refresh_library();
                            }
                        }
                        Ok(r) => {
                            let msg = r
                                .message
                                .filter(|m| !m.trim().is_empty())
                                .unwrap_or_else(|| fallback.into());
                            if s.game_page.generation == epoch {
                                s.game_page
                                    .set_status(&gid, msg.clone(), s.lib.last_tick_secs);
                            }
                            s.answers.stage(
                                format!("uninstall:{gid}"),
                                exo_kit::Answer::failed("Couldn't uninstall", msg),
                            );
                        }
                        Err(_) => {
                            if s.game_page.generation == epoch {
                                s.game_page.set_status(&gid, fallback, s.lib.last_tick_secs);
                            }
                            s.answers.stage(
                                format!("uninstall:{gid}"),
                                exo_kit::Answer::failed("Couldn't uninstall", fallback),
                            );
                        }
                    }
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
            self.edit_game(
                |g| g.id == id,
                |slot| {
                    slot.art_revision = Some(slot.art_revision.unwrap_or(0) + 1);
                    match action {
                        ArtAction::Replace => slot.cover_source = Some("custom".into()),
                        ArtAction::Reset => slot.cover_source = Some("store".into()),
                        ArtAction::Refetch => {}
                    }
                },
            );
            return;
        }
        let method = match action {
            ArtAction::Replace => METHOD_ART_REPLACE,
            ArtAction::Reset => METHOD_ART_RESET,
            ArtAction::Refetch => METHOD_ART_REFETCH,
        };
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.game_page.art_action = Some(action);
            let gid = id.to_string();
            self.call_current_host::<ArtworkMutationResponse, _>(
                method,
                json!({ "id": gid }),
                move |s, res| {
                    if s.game_page.generation != epoch {
                        return;
                    }
                    s.game_page.art_action = None;
                    s.game_page.status_msg = None;
                    let msg = match res {
                        Ok(r) if r.cancelled => return,
                        Ok(r) if r.ok => {
                            if let Some(updated) = r.game {
                                s.edit_game(
                                    |g| {
                                        g.id == updated.id
                                            && (g.id == gid
                                                || g.variants.iter().any(|v| v.id == gid))
                                            && g.art_revision <= updated.art_revision
                                    },
                                    |slot| {
                                        slot.cover_url = updated.cover_url;
                                        slot.cover_source = updated.cover_source;
                                        slot.art_revision = updated.art_revision;
                                    },
                                );
                            } else if let Some(rev) = r.art_revision {
                                s.edit_game(
                                    |g| g.id == gid && g.art_revision < Some(rev),
                                    |slot| slot.art_revision = Some(rev),
                                );
                            }
                            return;
                        }
                        Ok(r) => r.message.filter(|m| !m.trim().is_empty()),
                        Err(_) => None,
                    }
                    .unwrap_or_else(|| "Exo couldn’t update the cover. Try again.".into());
                    s.game_page
                        .set_status(&gid, msg.clone(), s.lib.last_tick_secs);
                    s.game_failed(&gid, "Couldn't save art", msg);
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (id, method, epoch);
    }

    pub fn dequeue_game(&mut self, id: &str) {
        self.disarm_confirm();
        if self.status == HostStatus::Standalone {
            if let Some(ref mut q) = self.install_queue {
                q.queued_game_ids.retain(|x| !x.eq_ignore_ascii_case(id));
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
                            s.game_page
                                .set_status(&gid, msg.clone(), s.lib.last_tick_secs);
                            s.game_failed(&gid, "Couldn't dequeue", msg);
                        }
                    }
                    Err(_) => {
                        let msg = "Could not remove this game from the queue. Try again.";
                        s.game_page.set_status(&gid, msg, s.lib.last_tick_secs);
                        s.game_failed(&gid, "Couldn't dequeue", msg);
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = id;
    }

    pub fn resume_download_game(&mut self, id: &str) {
        if self.status == HostStatus::Standalone || self.primary_blocked(id) {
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
                                s.game_page.set_status(
                                    &gid,
                                    r.message.clone(),
                                    s.lib.last_tick_secs,
                                );
                                s.game_failed(&gid, "Couldn't resume", r.message);
                            }
                        }
                        Err(e) => {
                            eprintln!("game.resumeDownload failed: {e}");
                            s.game_failed(
                                &gid,
                                "Couldn't resume",
                                "Could not resume the download. Try again from Downloads.",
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
        if self.primary_blocked(id) || self.game_page.primary_busy {
            return;
        }
        self.game_page.primary_busy = true;
        let epoch = self.game_page.generation;
        if self.status == HostStatus::Standalone {
            self.game_page.primary_busy = false;
            self.mark_game_stopped(id);
            return;
        }
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            let gid = id.to_string();
            self.call_current_host::<ActionResult, _>(
                METHOD_GAME_STOP,
                json!({ "id": gid }),
                move |s, res| {
                    let current = s.game_page.generation == epoch
                        && s.current_open_game_id().as_deref() == Some(gid.as_str());
                    if current {
                        s.game_page.primary_busy = false;
                    }
                    match res {
                        Ok(r) if r.ok => {
                            s.mark_game_stopped(&gid);
                            if current {
                                if let Some(msg) = r.message.filter(|m| !m.trim().is_empty()) {
                                    s.game_page.set_status(&gid, msg, s.lib.last_tick_secs);
                                }
                                s.refresh_open_copy(&gid, epoch);
                            }
                        }
                        result => {
                            let msg = result
                                .ok()
                                .and_then(|r| r.message)
                                .filter(|m| !m.trim().is_empty())
                                .unwrap_or_else(|| "Could not close the game. Try again.".into());
                            if current {
                                s.game_page
                                    .set_status(&gid, msg.clone(), s.lib.last_tick_secs);
                            }
                            s.game_failed(&gid, "Couldn't stop", msg);
                        }
                    }
                },
            );
        } else {
            self.game_page.primary_busy = false;
            self.game_failed(id, "Couldn't stop", "Reconnect to Exo and try again.");
        }
        #[cfg(not(windows))]
        let _ = (id, epoch);
    }

    pub fn open_external_url(&mut self, url: &str) {
        if self.status == HostStatus::Standalone {
            #[cfg(test)]
            {
                self.feedback.invoked = Some(url.to_owned());
            }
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
                            s.answers.stage(
                                "gp-buy",
                                exo_kit::Answer::failed(
                                    "Couldn't open",
                                    "Could not open the link. Try again.",
                                ),
                            );
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = url;
    }

    pub fn select_game_source(&mut self, variant_id: &str) {
        let Some(base_id) = self.selected_game_id.clone() else {
            return;
        };
        let Some(card) = self.games.iter().find(|g| g.id == base_id) else {
            return;
        };
        if !card.variants.iter().any(|v| v.id == variant_id) {
            return;
        }
        let key = card.canonical_title_key.clone();
        self.game_page.draft_variant_id = None;
        self.game_page.selected_variant_id = Some(variant_id.to_string());
        self.disarm_confirm();
        self.game_page.status_msg = None;
        self.load_game_page_data(&base_id);
        if let Some(key) = key {
            self.save_game_source(key, variant_id.to_owned());
        }
    }

    pub(crate) fn clear_player_page_data(&mut self) {
        self.disarm_confirm();
        self.cancel_removal_confirmation();
        self.game_details = None;
        self.game_extras = None;
        self.game_props = None;
        self.props_launch_opts = TextEdit::default();
        let page = &mut self.game_page;
        page.generation = page.generation.wrapping_add(1);
        page.achievements_cache.clear();
        page.confirmed_awards = None;
        page.coverage_revisions.clear();
        page.details_cache.clear();
        page.props_cache.clear();
        page.props_notes.clear();
        page.details_busy = None;
        page.extras_key = None;
        page.draft_variant_id = None;
        page.extras_loading = false;
        page.art_action = None;
        page.achievements_open = false;
        page.beta_code = TextEdit::default();
        page.starting_hours = TextEdit::default();
        page.saved_seed_minutes = None;
        page.launch_opts_editing = false;
        page.pending_choice = None;
        page.uninstall_target = None;
        page.status_msg = None;
        #[cfg(any(windows, test))]
        page.property_requests.clear_player();
    }

    #[cfg(windows)]
    pub(crate) fn retire_game_page_requests(&mut self) {
        self.clear_player_page_data();
        self.cancel_property_requests();
        for (id, (before, _)) in std::mem::take(&mut self.game_page.auto_update_writes) {
            self.reflect_auto_update(&id, before);
        }
        self.game_page.auto_update = None;
        self.game_page.auto_update_cache.clear();
        self.game_page.auto_update_busy = false;
        self.game_page.details_request = self.game_page.details_request.wrapping_add(1);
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

    pub fn reload_achievements(&mut self) {
        if let Some(base) = self.selected_game() {
            let game = self.active_game_view(base);
            let key = selection_key_for(&game.id, &game.store);
            let id = game.id.clone();
            self.fetch_game_extras(&id, key);
        }
    }

    fn fetch_game_extras(&mut self, id: &str, sk: String) {
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.game_page.extras_loading = true;
            self.game_page.extras_request = self.game_page.extras_request.wrapping_add(1);
            let request = self.game_page.extras_request;
            let source = id.to_owned();
            let epoch = self.game_page.generation;
            self.call_current_host(
                METHOD_GAME_EXTRAS,
                json!({"id":id}),
                move |s, res: Result<GameExtras, String>| {
                    if s.game_page.generation != epoch || request != s.game_page.extras_request {
                        return;
                    }
                    s.game_page.extras_loading = false;
                    if let Ok(extras) = res
                        && extras.ok
                        && s.current_open_game_id().as_deref() == Some(&source)
                    {
                        s.apply_game_extras(sk, extras);
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (id, sk);
    }

    fn accept_award_coverage(&mut self, id: &str, revision: u64) -> bool {
        let previous = self
            .game_page
            .coverage_revisions
            .get(id)
            .copied()
            .unwrap_or_default();
        if revision <= previous {
            return revision == previous;
        }
        self.game_page
            .coverage_revisions
            .insert(id.to_owned(), revision);
        self.game_page.achievements_cache.retain(|key, _| {
            key.split_once('\u{001f}')
                .is_none_or(|(game, _)| game != id)
        });
        if let Some(detail) = self.game_page.details_cache.get_mut(id) {
            Self::reconcile_highlights(detail, 0, 0);
            detail.coverage_revision = revision;
        }
        if self
            .game_page
            .confirmed_awards
            .as_ref()
            .is_some_and(|known| known.id == id)
        {
            self.game_page.confirmed_awards = None;
        }
        if let Some(detail) = self.game_details.as_mut().filter(|d| d.id == id) {
            Self::reconcile_highlights(detail, 0, 0);
            detail.coverage_revision = revision;
        }
        if self.current_open_game_id().as_deref() == Some(id)
            && let Some(extras) = &mut self.game_extras
        {
            extras.coverage_revision = revision;
            extras.achievements_total = None;
            extras.achievements_unlocked = None;
            extras.achievements.clear();
        }
        true
    }

    fn reconcile_highlights(details: &mut GameDetails, unlocked: u32, total: u32) {
        if total == 0
            || details.achievements_total != Some(total)
            || details
                .achievements_unlocked
                .is_some_and(|old| old > unlocked)
            || details.recent_achievements.len() > unlocked as usize
        {
            details.recent_achievements.clear();
        }
        details.achievements_total = (total != 0).then_some(total);
        details.achievements_unlocked = (total != 0).then_some(unlocked);
    }

    fn confirm_game_awards(&mut self, key: &str, id: &str, unlocked: u32, total: u32) {
        if total == 0 {
            self.game_page.achievements_cache.remove(key);
        } else {
            GamePageState::cache_put(
                &mut self.game_page.achievements_cache,
                key.to_owned(),
                (unlocked, total),
            );
        }
        let opened = self.current_open_game_id().as_deref() == Some(id);
        let known = self
            .game_page
            .confirmed_awards
            .as_mut()
            .filter(|known| known.id == id);
        let pending = if let Some(known) = known {
            known.pending.take()
        } else if opened && total > 0 {
            self.game_details
                .as_ref()
                .filter(|page| page.id == id)
                .and_then(|page| {
                    let count = page.achievements_unlocked?;
                    let size = page.achievements_total?;
                    (count <= size
                        && !page.recent_achievements.is_empty()
                        && page.recent_achievements.len() <= count as usize
                        && (count > unlocked || size != total))
                        .then(|| PendingHighlights {
                            unlocked: count,
                            total: size,
                            rows: page.recent_achievements.clone(),
                        })
                })
        } else {
            None
        };
        let (pending, later) = match pending {
            Some(ahead) if ahead.unlocked == unlocked && ahead.total == total => {
                (Some(ahead), None)
            }
            Some(ahead) if total != 0 && (ahead.total != total || ahead.unlocked > unlocked) => {
                (None, Some(ahead))
            }
            _ => (None, None),
        };
        let reconcile = |detail: &mut GameDetails| {
            Self::reconcile_highlights(detail, unlocked, total);
            if let Some(ahead) = &pending {
                detail.recent_achievements.clone_from(&ahead.rows);
            }
        };
        if let Some(detail) = self.game_page.details_cache.get_mut(id) {
            reconcile(detail);
        }
        if !opened {
            return;
        }
        if self
            .game_page
            .extras_key
            .as_deref()
            .is_some_and(|previous| previous != key)
        {
            self.game_extras = None;
            self.game_page.extras_key = Some(key.to_owned());
        }
        self.game_page.confirmed_awards = Some(ConfirmedAwards {
            id: id.to_owned(),
            unlocked,
            total,
            pending: later,
        });
        if total == 0 {
            self.game_page.achievements_open = false;
        }
        if let Some(detail) = self.game_details.as_mut().filter(|d| d.id == id) {
            reconcile(detail);
        }
        if let Some(extras) = &mut self.game_extras {
            if total == 0
                || extras.achievements_total != Some(total)
                || extras
                    .achievements_unlocked
                    .is_some_and(|old| old > unlocked)
                || extras
                    .achievements
                    .iter()
                    .filter(|row| row.unlocked)
                    .count()
                    > unlocked as usize
            {
                extras.achievements.clear();
            }
            extras.achievements_unlocked = (total != 0).then_some(unlocked);
            extras.achievements_total = (total != 0).then_some(total);
        }
    }

    pub(crate) fn apply_game_extras(&mut self, sk: String, mut extras: GameExtras) {
        if extras.account_revision != self.lib.account_revision
            || self
                .current_open_game_id()
                .is_some_and(|id| !self.accept_award_coverage(&id, extras.coverage_revision))
        {
            return;
        }
        if let Some((unlocked, total)) = extras.achievements_unlocked.zip(extras.achievements_total)
            && total > 0
            && unlocked <= total
        {
            if let Some(id) = self.current_open_game_id() {
                self.confirm_game_awards(&sk, &id, unlocked, total);
            }
            if extras.achievements.is_empty()
                && let Some(previous) = self.game_extras.take()
                && previous.account_revision == extras.account_revision
                && previous.coverage_revision == extras.coverage_revision
                && previous.achievements_total == Some(total)
            {
                extras.achievements = previous.achievements;
            }
        } else {
            if let Some(id) = self.current_open_game_id() {
                self.confirm_game_awards(&sk, &id, 0, 0);
            }
            extras.achievements.clear();
            extras.achievements_unlocked = None;
            extras.achievements_total = None;
        }
        if !extras.achievements.is_empty() {
            extras.achievements.sort_by_cached_key(|row| {
                let date = row
                    .unlocked_at_utc
                    .as_deref()
                    .filter(|_| row.unlocked)
                    .and_then(crate::state::parse_iso_utc_ms);
                let rarity = row
                    .global_unlock_percent
                    .filter(|p| !row.unlocked && (0.0..=100.0).contains(p))
                    .unwrap_or(f64::INFINITY);
                (!row.unlocked, std::cmp::Reverse(date), rarity.to_bits())
            });
        }
        self.game_extras = Some(extras);
    }

    pub fn handle_game_achievements(&mut self, ev: GameAchievementsEvent) -> bool {
        if ev.account_revision != self.lib.account_revision || ev.unlocked > ev.total {
            return false;
        }
        let Some(store) = self.games.iter().find_map(|g| {
            if g.id == ev.id {
                Some(g.store.as_str())
            } else {
                g.variants
                    .iter()
                    .find(|v| v.id == ev.id)
                    .map(|v| v.store.as_str())
            }
        }) else {
            return false;
        };
        let sk = selection_key_for(&ev.id, store);
        if !self.accept_award_coverage(&ev.id, ev.coverage_revision) {
            return false;
        }
        if ev.total == 0 {
            self.confirm_game_awards(&sk, &ev.id, 0, 0);
            if self.current_open_game_id().as_deref() == Some(&ev.id) {
                self.game_page.extras_request = self.game_page.extras_request.wrapping_add(1);
                self.game_page.extras_loading = false;
                return true;
            }
            return false;
        }
        self.confirm_game_awards(&sk, &ev.id, ev.unlocked, ev.total);
        let is_open = self.current_open_game_id().as_deref() == Some(&ev.id);
        if is_open {
            let extras = self.game_extras.get_or_insert_with(GameExtras::default);
            extras.account_revision = ev.account_revision;
            extras.coverage_revision = ev.coverage_revision;
            extras.ok = true;
            extras.achievements_unlocked = Some(ev.unlocked);
            extras.achievements_total = Some(ev.total);
            self.fetch_game_extras(&ev.id, sk);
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
        if self.game_page.move_poll_due.is_some() && self.game_overview_visible() {
            self.poll_game_move_if_due(now);
            if let Some(due) = self.game_page.move_poll_due {
                tx.wake_at(due);
            }
        }
        #[cfg(windows)]
        self.poll_picked_moves(now, tx);
    }
}
