use crate::events::{EventRegistry, HostEventKind};
use crate::state::{AppState, HostStatus};
use exo_kit::{OtpKind, OtpState};
use exo_rpc::{
    AccountsProgressEvent, ActionResult, BackupActionReply, BackupStatus, BackupStoppedEvent,
    ClientsStatus, ComponentsFailedEvent, HostEvent, LauncherSettings, METHOD_ACCOUNTS_EPIC_REMOVE,
    METHOD_ACCOUNTS_LIST, METHOD_ACHIEVEMENTS_PREVIEW, METHOD_APP_INSTALL_UPDATE,
    METHOD_APP_OPEN_LOGS, METHOD_APP_REPAIR_CACHE, METHOD_AUTH_NATIVE_PROVIDERS,
    METHOD_BACKUP_DECLINE, METHOD_BACKUP_EXPORT, METHOD_BACKUP_IMPORT, METHOD_BACKUP_NOW,
    METHOD_BACKUP_RESTORE, METHOD_BACKUP_STATUS, METHOD_CLIENTS_FIX, METHOD_CLIENTS_STATUS,
    METHOD_REPORT_PREVIEW, METHOD_REPORT_SEND, METHOD_SETTINGS_GET, METHOD_SETTINGS_SET,
    METHOD_SHELL_OPEN_URL, METHOD_SHELL_PICK_FOLDER, METHOD_SHELL_SHOW_STORE,
    METHOD_SHELL_WINDOW_FOCUS, METHOD_STEAM_ACCOUNT, METHOD_STEAM_SET_OFFLINE,
    METHOD_STEAM_SIGN_IN_CANCEL, METHOD_STEAM_SIGN_IN_GUARD, METHOD_STEAM_SIGN_IN_PASSWORD,
    METHOD_STEAM_SIGN_IN_POLL, METHOD_STEAM_SIGN_IN_QR, METHOD_STEAM_SIGN_OUT, METHOD_STORES_AUTH,
    METHOD_STORES_CHECK, METHOD_STORES_MATRIX, METHOD_TELEMETRY_DELETE, METHOD_TELEMETRY_SENT,
    METHOD_WEB_PREFERENCES_GET, METHOD_WEB_PREFERENCES_SET, NativeAuthProviderStatus,
    NativeAuthProvidersReply, PickFolderReply, ReportPreviewReply, ReportSendReply,
    SteamAccountReply, SteamSignInStep, StoreAccounts, StoreLocalCheck, StoreStatus,
    StoresAuthReply, TelemetrySentReply, UpdateCheckReply, UpdateProgress, WebClientOptions,
};
use rune::TextEdit;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

mod preferences;
mod stores;

pub const PRIVACY_URL: &str = "https://getexo.app/privacy";
pub const SUPPORT_URL: &str = "https://www.buymeacoffee.com/UhhErix";
pub const MAX_REPORT_MESSAGE: usize = 4000;
pub const MAX_REPORT_CONTACT: usize = 200;
pub const MAX_URL_REPORT_MESSAGE: usize = 1500;
pub const INSTALLER_WAIT_SECS: f64 = 30.0;
pub const CLIENTS_POLL_INTERVAL_SECS: f64 = 3.0;
pub const ACHIEVEMENT_TIERS: [&str; 5] = ["common", "rare", "epic", "legendary", "completion"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Library,
    Downloads,
    InGame,
    Capture,
    About,
}

impl SettingsSection {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Library,
        Self::Downloads,
        Self::InGame,
        Self::Capture,
        Self::About,
    ];

    pub const TABS: [Self; 4] = [Self::General, Self::Library, Self::InGame, Self::About];

    pub fn tab(self) -> Self {
        match self {
            Self::Downloads => Self::Library,
            Self::Capture => Self::InGame,
            other => other,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::General => "set-sec-general",
            Self::Library => "set-sec-library",
            Self::Downloads => "set-sec-downloads",
            Self::InGame => "set-sec-ingame",
            Self::Capture => "set-sec-capture",
            Self::About => "set-sec-about",
        }
    }
}

pub struct SettingsHostState {
    pub settings_section: SettingsSection,
    pub settings_query: TextEdit,
    pub update_check: Option<UpdateCheckReply>,
    pub update_progress: Option<UpdateProgress>,
    pub checking_update: bool,
    pub installing_update: bool,
    pub backup: Option<BackupStatus>,
    pub clients: Option<ClientsStatus>,
    pub web_preferences: Option<WebClientOptions>,
    pub owner_hwnd: u64,
}

impl SettingsHostState {
    #[cfg(any(test, feature = "dev-preview"))]
    pub fn demo() -> Self {
        Self {
            settings_section: SettingsSection::General,
            settings_query: TextEdit::default(),
            update_check: Some(UpdateCheckReply {
                ok: true,
                already_latest: true,
                update_available: false,
                latest: Some(env!("CARGO_PKG_VERSION").into()),
                current: Some(env!("CARGO_PKG_VERSION").into()),
                message: Some("Exo Launcher is up to date.".into()),
                state: Some("idle".into()),
                staged: None,
            }),
            update_progress: None,
            checking_update: false,
            installing_update: false,
            backup: None,
            clients: None,
            web_preferences: None,
            owner_hwnd: 0,
        }
    }

    pub fn empty_for_host() -> Self {
        Self {
            settings_section: SettingsSection::General,
            settings_query: TextEdit::default(),
            update_check: None,
            update_progress: None,
            checking_update: false,
            installing_update: false,
            backup: None,
            clients: None,
            web_preferences: None,
            owner_hwnd: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadHoursPreset {
    pub value: &'static str,
    pub label: &'static str,
    pub start: Option<i32>,
    pub end: Option<i32>,
}

pub const DOWNLOAD_HOURS: [DownloadHoursPreset; 4] = [
    DownloadHoursPreset {
        value: "any",
        label: "Any time",
        start: None,
        end: None,
    },
    DownloadHoursPreset {
        value: "0-8",
        label: "12–8 AM",
        start: Some(0),
        end: Some(8),
    },
    DownloadHoursPreset {
        value: "1-7",
        label: "1–7 AM",
        start: Some(1),
        end: Some(7),
    },
    DownloadHoursPreset {
        value: "9-17",
        label: "9 AM–5 PM",
        start: Some(9),
        end: Some(17),
    },
];

pub fn download_hours_label(start: Option<i32>, end: Option<i32>) -> &'static str {
    DOWNLOAD_HOURS
        .iter()
        .find(|p| p.start == start && p.end == end)
        .map_or("Set elsewhere", |p| p.label)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsIndexEntry {
    pub id: &'static str,
    pub label: &'static str,
    pub section: SettingsSection,
    pub page_label: &'static str,
    pub scroll_key: Option<&'static str>,
    pub keywords: &'static [&'static str],
}

impl SettingsIndexEntry {
    pub fn reveal_key(&self) -> String {
        self.scroll_key.map(str::to_string).unwrap_or_else(|| {
            if SETTINGS_KEYED_ROWS.contains(&self.id) {
                format!("{}-label", self.id)
            } else {
                format!("set-label-{}", self.label)
            }
        })
    }
}

pub const SETTINGS_KEYED_ROWS: &[&str] = &[
    "about-updates",
    "general-last-backup",
    "general-backup-file",
    "about-privacy-sent",
    "about-privacy-delete",
    "about-privacy-usage",
    "about-privacy-crash",
    "about-privacy-logs",
    "library-get-store",
    "library-steam-offline",
    "library-free-games",
];

const fn setting_page_label(section: SettingsSection) -> &'static str {
    match section {
        SettingsSection::General => "General",
        SettingsSection::Library | SettingsSection::Downloads => "Library and downloads",
        SettingsSection::InGame | SettingsSection::Capture => "In game and capture",
        SettingsSection::About => "About and privacy",
    }
}

const fn sidx(
    id: &'static str,
    label: &'static str,
    section: SettingsSection,
    scroll_key: Option<&'static str>,
    keywords: &'static [&'static str],
) -> SettingsIndexEntry {
    SettingsIndexEntry {
        id,
        label,
        section,
        page_label: setting_page_label(section),
        scroll_key,
        keywords,
    }
}

pub const MONITOR: SettingsIndexEntry = sidx(
    "ingame-monitor",
    "Overlay monitor",
    SettingsSection::InGame,
    Some("set-fps"),
    &[
        "fps",
        "frames per second",
        "gpu",
        "cpu",
        "vram",
        "ram",
        "frame time",
        "frame pacing",
        "upscaler",
        "frame generation",
        "dlss",
        "fsr",
        "hud",
        "counter",
        "performance",
        "battery",
    ],
);

pub const SETTINGS_INDEX: &[SettingsIndexEntry] = &[
    sidx(
        "general-text-size",
        "Text size",
        SettingsSection::General,
        None,
        &["small", "normal", "large", "scale", "font"],
    ),
    sidx(
        "general-startup",
        "Open Exo when Windows starts",
        SettingsSection::General,
        None,
        &["startup", "windows", "autostart", "boot"],
    ),
    sidx(
        "general-close-tray",
        "Keep Exo in the tray",
        SettingsSection::General,
        None,
        &["tray", "close", "background", "minimize", "keep running"],
    ),
    sidx(
        "general-last-backup",
        "Last backup",
        SettingsSection::General,
        None,
        &["backup", "back up now", "daily"],
    ),
    sidx(
        "general-backup-file",
        "Backup file",
        SettingsSection::General,
        None,
        &["export", "import", "restore", "backup"],
    ),
    sidx(
        "library-stores",
        "Game stores",
        SettingsSection::Library,
        Some("set-sec-head-Game stores"),
        &[
            "steam",
            "epic",
            "gog",
            "riot",
            "xbox",
            "ea",
            "ubisoft",
            "battle.net",
            "sign in",
            "check again",
        ],
    ),
    sidx(
        "library-steam-offline",
        "Offline mode",
        SettingsSection::Library,
        None,
        &["steam offline", "go offline", "go online"],
    ),
    sidx(
        "library-get-store",
        "Get another store",
        SettingsSection::Library,
        None,
        &[
            "install store",
            "epic",
            "gog",
            "ea",
            "ubisoft",
            "battle.net",
        ],
    ),
    sidx(
        "library-free-games",
        "Free game notices",
        SettingsSection::Library,
        None,
        &[
            "free games",
            "giveaway",
            "epic free",
            "claim",
            "mystery game",
        ],
    ),
    sidx(
        "library-tools",
        "Show tools and soundtracks",
        SettingsSection::Library,
        None,
        &["tools", "soundtracks", "sdks", "servers"],
    ),
    sidx(
        "downloads-folder",
        "Install folder",
        SettingsSection::Downloads,
        None,
        &["default", "games folder", "directory", "location", "path"],
    ),
    sidx(
        "downloads-hours",
        "Download hours",
        SettingsSection::Downloads,
        None,
        &["schedule", "window", "overnight", "any time"],
    ),
    sidx(
        "downloads-pause-playing",
        "Pause downloads while playing",
        SettingsSection::Downloads,
        None,
        &["pause", "game running", "bandwidth", "lag"],
    ),
    sidx(
        "downloads-keep-awake",
        "Keep this PC awake while downloading",
        SettingsSection::Downloads,
        None,
        &["sleep", "awake", "overnight"],
    ),
    sidx(
        "downloads-auto-update",
        "Update games automatically",
        SettingsSection::Downloads,
        None,
        &["automatic updates", "auto update"],
    ),
    MONITOR,
    sidx(
        "ingame-achievements",
        "Show achievement pop-ups",
        SettingsSection::InGame,
        None,
        &[
            "achievements",
            "banners",
            "unlock",
            "trophy",
            "popups",
            "quieter",
            "notifications",
        ],
    ),
    sidx(
        "ingame-clips",
        "Show pop-ups in my clips",
        SettingsSection::InGame,
        None,
        &[
            "achievement",
            "recording",
            "stream",
            "screenshot",
            "capture",
        ],
    ),
    sidx(
        "ingame-sound",
        "Pop-up sound",
        SettingsSection::InGame,
        None,
        &[
            "volume",
            "achievement sound",
            "audio",
            "quieter",
            "silent",
            "mute",
        ],
    ),
    sidx(
        "ingame-test",
        "Test pop-up",
        SettingsSection::InGame,
        None,
        &["preview", "banner", "achievement"],
    ),
    sidx(
        "capture-missing",
        "Exo Capture",
        SettingsSection::Capture,
        None,
        &["capture", "reinstall", "repair", "missing"],
    ),
    sidx(
        "capture-replay-mode",
        "Instant replay",
        SettingsSection::Capture,
        None,
        &[
            "capture",
            "replay",
            "instant replay",
            "recording",
            "buffer",
            "clip",
            "while playing",
        ],
    ),
    sidx(
        "capture-replay-length",
        "Replay length",
        SettingsSection::Capture,
        None,
        &[
            "capture", "replay", "duration", "seconds", "minutes", "buffer", "clip",
        ],
    ),
    sidx(
        "capture-voice-chat",
        "Record voice chat",
        SettingsSection::Capture,
        None,
        &[
            "capture",
            "voice",
            "discord",
            "call",
            "audio",
            "mic",
            "recording",
        ],
    ),
    sidx(
        "capture-microphone",
        "Microphone",
        SettingsSection::Capture,
        None,
        &["capture", "mic", "input device", "audio", "recording"],
    ),
    sidx(
        "capture-hk-save-replay",
        "Save replay",
        SettingsSection::Capture,
        None,
        &["capture", "replay", "hotkey", "shortcut", "keybind", "clip"],
    ),
    sidx(
        "capture-hk-record",
        "Record",
        SettingsSection::Capture,
        None,
        &[
            "capture",
            "recording",
            "video",
            "hotkey",
            "shortcut",
            "keybind",
        ],
    ),
    sidx(
        "capture-hk-snip",
        "Screenshot",
        SettingsSection::Capture,
        None,
        &[
            "capture",
            "screenshot",
            "snip",
            "hotkey",
            "shortcut",
            "keybind",
        ],
    ),
    sidx(
        "capture-print-screen",
        "Print Screen snips",
        SettingsSection::Capture,
        None,
        &[
            "capture",
            "print screen",
            "prtsc",
            "screenshot",
            "snip",
            "hotkey",
        ],
    ),
    sidx(
        "capture-folder",
        "Save to",
        SettingsSection::Capture,
        None,
        &[
            "capture",
            "folder",
            "location",
            "directory",
            "path",
            "storage",
            "clips",
            "screenshots",
        ],
    ),
    sidx(
        "capture-max-storage",
        "Max storage",
        SettingsSection::Capture,
        None,
        &["capture", "storage", "limit", "gb", "disk", "space"],
    ),
    sidx(
        "capture-auto-delete",
        "Auto-delete after",
        SettingsSection::Capture,
        None,
        &[
            "capture",
            "delete",
            "retention",
            "days",
            "expire",
            "storage",
            "cleanup",
        ],
    ),
    sidx(
        "music-service",
        "Music service",
        SettingsSection::General,
        None,
        &["spotify", "apple music", "youtube music", "player"],
    ),
    sidx(
        "music-apple-lyrics",
        "Use LRCLIB",
        SettingsSection::General,
        None,
        &["apple music", "lyrics", "timed", "synced"],
    ),
    sidx(
        "music-yt-notifications",
        "YouTube Music notifications",
        SettingsSection::General,
        None,
        &["youtube music", "permissions", "alerts"],
    ),
    sidx(
        "about-updates",
        "Exo",
        SettingsSection::About,
        Some("about-updates"),
        &[
            "exo launcher",
            "version",
            "check for updates",
            "install update",
            "report a problem",
            "licenses",
            "support exo",
        ],
    ),
    sidx(
        "about-tour",
        "Guided tour",
        SettingsSection::About,
        None,
        &["take the tour", "walkthrough", "help"],
    ),
    sidx(
        "about-details",
        "Version details",
        SettingsSection::About,
        None,
        &["copy details", "windows", "graphics"],
    ),
    sidx(
        "about-support",
        "Support Exo",
        SettingsSection::About,
        None,
        &["donate", "coffee"],
    ),
    sidx(
        "about-privacy-policy",
        "Privacy policy",
        SettingsSection::About,
        None,
        &["data", "terms"],
    ),
    sidx(
        "about-licences",
        "Licenses and source",
        SettingsSection::About,
        None,
        &["licences", "open source", "notices", "code"],
    ),
    sidx(
        "about-freetogame",
        "Game descriptions",
        SettingsSection::About,
        None,
        &["freetogame", "credits", "attribution", "about text"],
    ),
    sidx(
        "about-caches",
        "Clear caches",
        SettingsSection::About,
        None,
        &["repair cache", "sizes", "storage"],
    ),
    sidx(
        "about-report",
        "Report a problem",
        SettingsSection::About,
        None,
        &[
            "bug", "feedback", "issue", "report", "problem", "logs", "help",
        ],
    ),
    sidx(
        "about-privacy-usage",
        "Usage data",
        SettingsSection::About,
        None,
        &["telemetry", "app data", "privacy"],
    ),
    sidx(
        "about-privacy-crash",
        "Crash reports",
        SettingsSection::About,
        None,
        &["crash", "freeze", "reports", "privacy"],
    ),
    sidx(
        "about-privacy-logs",
        "Diagnostic logs",
        SettingsSection::About,
        None,
        &["logs", "diagnostics", "privacy"],
    ),
    sidx(
        "about-privacy-sent",
        "What's sent",
        SettingsSection::About,
        None,
        &["telemetry", "crash reports", "app data", "privacy"],
    ),
    sidx(
        "about-privacy-delete",
        "Delete my data",
        SettingsSection::About,
        None,
        &["telemetry", "privacy", "install id"],
    ),
];

pub fn search_settings(query: &str) -> Vec<&'static SettingsIndexEntry> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let joined = tokens.join(" ");
    let mut matches: Vec<&'static SettingsIndexEntry> = SETTINGS_INDEX
        .iter()
        .filter(|entry| {
            let mut hay = format!("{} {}", entry.label, entry.page_label).to_lowercase();
            for kw in entry.keywords {
                hay.push(' ');
                hay.push_str(&kw.to_lowercase());
            }
            tokens.iter().all(|tok| hay.contains(tok))
        })
        .collect();
    matches.sort_by_key(|entry| {
        let lower = entry.label.to_lowercase();
        if lower.starts_with(&joined) {
            0u8
        } else if lower.contains(&joined) {
            1u8
        } else {
            2u8
        }
    });
    matches
}

pub fn today_utc_ymd() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    unix_days_to_ymd(secs.div_euclid(86_400))
}

fn unix_days_to_ymd(z: i64) -> String {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn backup_day_label(day: &str, today_ymd: &str) -> String {
    let parts: Vec<&str> = day.split('-').collect();
    if parts.len() != 3 {
        return day.to_string();
    }
    let (Ok(year), Ok(month), Ok(date)) = (
        parts[0].parse::<i32>(),
        parts[1].parse::<u32>(),
        parts[2].parse::<u32>(),
    ) else {
        return day.to_string();
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&date) {
        return day.to_string();
    }
    if day == today_ymd {
        return "Today".into();
    }
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{} {}, {}", MONTHS[(month - 1) as usize], date, year)
}

pub fn clients_heading(status: &ClientsStatus) -> &'static str {
    if status.problem.is_some() && !status.needs_fix {
        return "Exo couldn’t check your stores";
    }
    let epic = status.epic.layout == "old";
    let steam = status.steam.channel == "stable";
    match (epic, steam) {
        (true, true) => "Exo needs the new Epic launcher and Steam Beta",
        (true, false) => "Exo needs the new Epic launcher",
        (false, true) => "Exo needs Steam Beta",
        (false, false) => "Your stores are ready",
    }
}

pub fn clients_gate_shows(status: Option<&ClientsStatus>, deferred: bool) -> bool {
    !deferred && status.is_some_and(|s| s.needs_fix)
}

pub fn clients_fix_copy(status: &ClientsStatus) -> String {
    let mut parts = Vec::new();
    if status.steam.channel == "stable" {
        parts.push("closes Steam and restarts it on Steam Beta");
    }
    if status.epic.layout == "old" {
        parts.push("downloads Epic's new launcher and opens its installer");
    }
    if parts.is_empty() {
        "Nothing changes while a game plays.".into()
    } else {
        format!(
            "Fix {}. Nothing changes while a game plays.",
            parts.join(", and ")
        )
    }
}

const ALL_LAUNCHER_STORES: &[(&str, &str)] = &[
    ("steam", "Steam"),
    ("epic", "Epic"),
    ("gog", "GOG"),
    ("riot", "Riot"),
    ("xbox", "Xbox"),
    ("microsoft-store", "Microsoft Store"),
    ("ea", "EA"),
    ("ubisoft", "Ubisoft"),
    ("battlenet", "Battle.net"),
    ("amazon", "Amazon"),
    ("rockstar", "Rockstar"),
    ("itch", "itch.io"),
    ("paradox", "Paradox"),
    ("wargaming", "Wargaming"),
];

fn is_first_class_store(store: &str) -> bool {
    matches!(store, "steam" | "epic" | "gog" | "riot")
}

fn is_agent_backed_store(store: &str) -> bool {
    matches!(store, "epic" | "gog" | "amazon")
}

fn is_present_store(store: &StoreStatus) -> bool {
    if store.store == "local" {
        return false;
    }
    if store.signed_in {
        return true;
    }
    if store.client_present == Some(true) {
        return true;
    }
    store.client_present.is_none() && store.agent_present
}

fn placeholder_store(store: &str, display_name: &str) -> StoreStatus {
    StoreStatus {
        store: store.to_string(),
        display_name: display_name.to_string(),
        signed_in: false,
        client_present: Some(false),
        agent_present: false,
        detail: Some("Not installed".into()),
        ..Default::default()
    }
}

fn find_store<'a>(stores: &'a [StoreStatus], id: &str) -> Option<&'a StoreStatus> {
    stores.iter().find(|s| s.store == id)
}

pub fn settings_store_rows(stores: &[StoreStatus]) -> Vec<StoreStatus> {
    let mut out = Vec::with_capacity(stores.len());
    for &(id, _) in ALL_LAUNCHER_STORES {
        if is_first_class_store(id)
            && let Some(s) = find_store(stores, id)
            && is_present_store(s)
        {
            out.push(s.clone());
        }
    }
    for &(id, _) in ALL_LAUNCHER_STORES {
        if !is_first_class_store(id)
            && let Some(s) = find_store(stores, id)
            && is_present_store(s)
        {
            out.push(s.clone());
        }
    }
    for s in stores {
        let is_excluded = matches!(s.store.as_str(), "local" | "minecraft" | "roblox");
        let is_known = ALL_LAUNCHER_STORES.iter().any(|(id, _)| *id == s.store);
        if !is_excluded && !is_known && is_present_store(s) {
            out.push(s.clone());
        }
    }
    out
}

pub fn first_available_store_id(stores: &[StoreStatus]) -> Option<&'static str> {
    ALL_LAUNCHER_STORES.iter().find_map(|&(id, _)| {
        let present = find_store(stores, id).is_some_and(is_present_store);
        (!present && store_client_download_url(id).is_some()).then_some(id)
    })
}

pub fn available_store_rows(stores: &[StoreStatus]) -> Vec<StoreStatus> {
    ALL_LAUNCHER_STORES
        .iter()
        .filter_map(|&(id, name)| {
            store_client_download_url(id)?;
            match find_store(stores, id) {
                Some(s) if is_present_store(s) => None,
                Some(s) => Some(s.clone()),
                None => Some(placeholder_store(id, name)),
            }
        })
        .collect()
}

pub fn store_client_download_url(store: &str) -> Option<&'static str> {
    match store {
        "microsoft-store" => Some("ms-windows-store://home"),
        "steam" => Some("https://store.steampowered.com/about/"),
        "epic" => Some("https://store.epicgames.com/download"),
        "gog" => Some("https://www.gog.com/galaxy"),
        "riot" => Some("https://www.riotgames.com/en/download"),
        "xbox" => Some("ms-windows-store://pdp/?ProductId=9MV0B5HZVK9Z"),
        "ea" => Some("https://www.ea.com/ea-app"),
        "ubisoft" => Some("https://ubisoftconnect.com/"),
        "battlenet" => Some("https://www.battle.net/download"),
        "amazon" => Some("https://download.amazongames.com/AmazonGamesSetup.exe"),
        "rockstar" => Some("https://socialclub.rockstargames.com/rockstar-games-launcher"),
        "itch" => Some("https://itch.io/app"),
        "paradox" => Some("https://play.paradoxplaza.com/"),
        "wargaming" => Some("https://wargaming.com/en/game-center/"),
        _ => None,
    }
}

pub fn can_connect_store(store: &StoreStatus) -> bool {
    is_first_class_store(&store.store) && !store.signed_in && is_agent_backed_store(&store.store)
}

pub fn can_open_store_client(store: &StoreStatus) -> bool {
    store.client_present == Some(true) || (store.client_present.is_none() && store.agent_present)
}

pub fn signs_in_in_own_app(store: &StoreStatus) -> bool {
    if !is_first_class_store(&store.store) || store.signed_in || is_agent_backed_store(&store.store)
    {
        return false;
    }
    can_open_store_client(store)
}

pub fn store_state(store: &StoreStatus) -> (&'static str, bool) {
    if store.signed_in {
        return ("Connected", true);
    }
    if can_connect_store(store) || signs_in_in_own_app(store) {
        return ("Not signed in", false);
    }
    if store.client_present == Some(true) || store.agent_present {
        return ("Found", false);
    }
    ("Not installed", false)
}

pub fn store_layout_note(store: &StoreStatus) -> Option<&'static str> {
    if store.check_code.as_deref() == Some("layout_unrecognized") {
        Some("Installed, but Exo found no games. Open the store and sign in, then check again.")
    } else {
        None
    }
}

pub fn account_name(store: &str, accounts: Option<&StoreAccounts>) -> Option<String> {
    let accounts = accounts?;
    match store {
        "steam" => accounts.steam.as_ref().and_then(|s| s.current.clone()),
        "riot" => accounts.riot.as_ref().and_then(|r| r.current.clone()),
        "epic" => accounts.epic.signed_in.then(|| {
            accounts
                .epic
                .name
                .clone()
                .unwrap_or_else(|| "Signed in".into())
        }),
        "gog" => accounts.gog.signed_in.then(|| "Signed in".into()),
        "amazon" => accounts.amazon.signed_in.then(|| {
            accounts
                .amazon
                .name
                .clone()
                .unwrap_or_else(|| "Signed in".into())
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportPayload {
    pub message: String,
    pub excerpt: Option<String>,
    pub contact: Option<String>,
}

pub fn build_report_payload(
    message: &str,
    attach_logs: bool,
    contact: &str,
    excerpt: Option<&str>,
) -> Option<ReportPayload> {
    let normalized = message.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return None;
    }
    let msg: String = trimmed.chars().take(MAX_REPORT_MESSAGE).collect();
    let contact_clean: String = contact
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_REPORT_CONTACT)
        .collect();
    let excerpt_opt = if attach_logs {
        excerpt.filter(|e| !e.is_empty()).map(str::to_string)
    } else {
        None
    };
    Some(ReportPayload {
        message: msg,
        excerpt: excerpt_opt,
        contact: (!contact_clean.is_empty()).then_some(contact_clean),
    })
}

pub fn report_sent_words(reply: &ReportSendReply) -> String {
    if let Some(issue) = reply.issue
        && issue > 0
    {
        return format!("Report sent. Issue #{issue}.");
    }
    if let Some(ref reference) = reply.r#ref
        && !reference.is_empty()
    {
        return format!("Report sent. Reference {reference}.");
    }
    "Report sent.".into()
}

pub fn scrub_for_url(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for line in input.split('\n') {
        if !out.is_empty() {
            out.push('\n');
        }
        let mut first_word = true;
        for token in line.split(' ') {
            if !first_word {
                out.push(' ');
            }
            first_word = false;
            out.push_str(&scrub_token(token));
        }
    }
    out
}

fn scrub_token(tok: &str) -> String {
    if tok.is_empty() {
        return String::new();
    }
    let lower = tok.to_ascii_lowercase();
    if lower.contains("://")
        && lower
            .split("://")
            .next()
            .is_some_and(|s| !s.is_empty() && s.len() <= 16)
    {
        return "<url>".into();
    }
    if tok.starts_with("\\\\") && tok.len() > 2 {
        return "<path>".into();
    }
    let bytes = tok.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return "<path>".into();
    }
    if tok.starts_with("/home/") || tok.starts_with("/Users/") {
        return "<path>".into();
    }
    if let Some((local, domain)) = tok.split_once('@')
        && !local.is_empty()
        && domain.contains('.')
        && domain.len() >= 4
    {
        return "<email>".into();
    }
    if tok.len() >= 9 && tok.bytes().all(|b| b.is_ascii_digit()) {
        return "<id>".into();
    }
    tok.to_string()
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

pub fn bug_report_url(version: Option<&str>, message: &str) -> String {
    let mut params = vec![("template", "bug_report.yml".to_string())];
    let normalized = message.replace("\r\n", "\n").replace('\r', "\n");
    let scrubbed: String = scrub_for_url(normalized.trim())
        .chars()
        .take(MAX_URL_REPORT_MESSAGE)
        .collect();
    if !scrubbed.is_empty() {
        let first_line = scrubbed.split('\n').next().unwrap_or("");
        let title = if first_line.chars().count() > 80 {
            let prefix: String = first_line.chars().take(79).collect();
            format!("{prefix}…")
        } else {
            first_line.to_string()
        };
        params.push(("title", title));
        params.push(("what-happened", scrubbed));
    }
    if let Some(v) = version.map(str::trim).filter(|v| !v.is_empty()) {
        params.push(("version", v.to_string()));
    }
    let query = params
        .into_iter()
        .map(|(k, v)| format!("{k}={}", percent_encode_query(&v)))
        .collect::<Vec<_>>()
        .join("&");
    format!("https://github.com/UhhErix/Exo-Launcher/issues/new?{query}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreActionKind {
    Connect,
    Open,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreNote {
    pub text: String,
    pub error: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupOp {
    Now,
    Export,
    Import,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupOutcome {
    pub kind: BackupOp,
    pub ok: bool,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SteamSignInMode {
    #[default]
    Qr,
    Password,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ReportPhase {
    #[default]
    Editing,
    Sending,
    Sent(String),
}

pub struct SettingsUiState {
    pub highlight_row: Option<(&'static str, f64)>,
    pub reveal: Option<String>,
    pub reveal_focus: Option<&'static str>,

    pub picking_folder: bool,
    pub folder_error: Option<String>,
    pub download_hours_open: bool,

    pub monitor: crate::settings_monitor::Monitor,
    pub achievement_volume_error: Option<String>,
    pub achievement_preview_error: Option<String>,
    pub achievement_preview_index: usize,
    pub achievement_slider_dragging: bool,
    achievement_drag_start: Option<i32>,
    writes: Vec<preferences::Pending>,
    pub about_details_copied_until: Option<f64>,

    pub backup_busy: Option<BackupOp>,
    pub backup_outcome: Option<BackupOutcome>,
    pub backup_held: Option<String>,
    pub backup_note: Option<String>,
    pub backup_confirm_import: bool,

    store_read: u64,
    account_read: u64,
    steam_read: u64,
    steam_sign_in_request: u64,
    pub store_list_loading: bool,
    pub store_list_error: Option<String>,
    pub store_accounts_failed: bool,
    pub steam_account_failed: bool,
    pub stores: Vec<StoreStatus>,
    pub store_accounts: Option<StoreAccounts>,
    pub store_check_busy: bool,
    pending_store_check: u64,
    pub store_check_copy: Option<String>,
    pub store_busy: HashMap<String, StoreActionKind>,
    pub store_notes: HashMap<String, StoreNote>,
    pub store_get_error: Option<String>,
    pub get_store_menu_open: bool,
    pub account_menu_store: Option<String>,
    pub account_menu_confirm_id: Option<String>,
    pub account_busy_store: Option<String>,
    pub account_line: HashMap<String, String>,
    pub account_error: HashMap<String, String>,
    pub epic_removing_key: Option<String>,
    pub epic_confirm_remove: Option<String>,
    pub epic_remove_error: Option<(String, String)>,

    pub steam_account: Option<SteamAccountReply>,
    pub steam_panel_open: bool,
    pub steam_mode: SteamSignInMode,
    pub steam_step: Option<SteamSignInStep>,
    pub steam_busy: bool,
    pub steam_poll_at: Option<f64>,
    pub steam_user: TextEdit,
    pub steam_pass: TextEdit,
    pub steam_guard: OtpState,
    pub steam_offline_pending: Option<bool>,
    pub steam_offline_line: Option<String>,
    pub steam_offline_error: Option<String>,

    pub caches_busy: bool,
    pub caches_done: bool,
    pub caches_error: Option<String>,
    pub update_note: Option<StoreNote>,

    pub native_auth_providers: Option<Vec<NativeAuthProviderStatus>>,

    pub privacy_viewing: bool,
    pub privacy_payloads: Option<Vec<String>>,
    pub privacy_failed: bool,
    pub privacy_confirming: bool,
    pub privacy_message: Option<String>,

    pub report_open: bool,
    pub report_message: TextEdit,
    pub report_attach_logs: bool,
    pub report_contact: TextEdit,
    pub report_excerpt: Option<String>,
    pub report_showing_excerpt: bool,
    pub report_phase: ReportPhase,
    pub report_error: Option<String>,

    pub web_prefs: Option<WebClientOptions>,
    pub web_prefs_saving: bool,
    pub web_prefs_revision: u64,
    pub web_prefs_error: Option<String>,

    pub restore_busy: bool,
    pub restore_held: bool,
    pub restore_message: Option<StoreNote>,

    pub clients_failed: bool,
    pub clients_failures: u32,
    pub clients_checking: bool,
    pub clients_busy: bool,
    pub clients_deferred: bool,
    pub clients_note: Option<StoreNote>,
    pub clients_installer_started_at: Option<f64>,
    pub clients_installer_long: bool,
    pub clients_next_poll_at: Option<f64>,
    pub settings_write_seq: u64,
}

impl Default for SettingsUiState {
    fn default() -> Self {
        Self {
            highlight_row: None,
            reveal: None,
            reveal_focus: None,
            picking_folder: false,
            folder_error: None,
            download_hours_open: false,
            monitor: Default::default(),
            achievement_volume_error: None,
            achievement_preview_error: None,
            achievement_preview_index: 0,
            achievement_slider_dragging: false,
            achievement_drag_start: None,
            writes: Vec::new(),
            about_details_copied_until: None,
            backup_busy: None,
            backup_outcome: None,
            backup_held: None,
            backup_note: None,
            backup_confirm_import: false,
            store_read: 0,
            account_read: 0,
            steam_read: 0,
            steam_sign_in_request: 0,
            store_list_loading: false,
            store_list_error: None,
            store_accounts_failed: false,
            steam_account_failed: false,
            stores: Vec::new(),
            store_accounts: None,
            store_check_busy: false,
            pending_store_check: 0,
            store_check_copy: None,
            store_busy: HashMap::new(),
            store_notes: HashMap::new(),
            store_get_error: None,
            get_store_menu_open: false,
            account_menu_store: None,
            account_menu_confirm_id: None,
            account_busy_store: None,
            account_line: HashMap::new(),
            account_error: HashMap::new(),
            epic_removing_key: None,
            epic_confirm_remove: None,
            epic_remove_error: None,
            steam_account: None,
            steam_panel_open: false,
            steam_mode: SteamSignInMode::Qr,
            steam_step: None,
            steam_busy: false,
            steam_poll_at: None,
            steam_user: TextEdit::new(""),
            steam_pass: TextEdit::new("").secure(),
            steam_guard: OtpState::new(5).kind(OtpKind::AlphanumericUpper),
            steam_offline_pending: None,
            steam_offline_line: None,
            steam_offline_error: None,
            caches_busy: false,
            caches_done: false,
            caches_error: None,
            update_note: None,
            native_auth_providers: None,

            privacy_viewing: false,
            privacy_payloads: None,
            privacy_failed: false,
            privacy_confirming: false,
            privacy_message: None,

            report_open: false,
            report_message: TextEdit::new(""),
            report_attach_logs: true,
            report_contact: TextEdit::new(""),
            report_excerpt: None,
            report_showing_excerpt: false,
            report_phase: ReportPhase::Editing,
            report_error: None,

            web_prefs: None,
            web_prefs_saving: false,
            web_prefs_revision: 0,
            web_prefs_error: None,
            restore_busy: false,
            restore_held: false,
            restore_message: None,
            clients_failed: false,
            clients_failures: 0,
            clients_checking: false,
            clients_busy: false,
            clients_deferred: false,
            clients_note: None,
            clients_installer_started_at: None,
            clients_installer_long: false,
            clients_next_poll_at: None,
            settings_write_seq: 0,
        }
    }
}

pub fn register_wp4_events(reg: &mut EventRegistry) {
    reg.on(HostEventKind::AccountsProgress, on_accounts_progress);
    reg.on(HostEventKind::BackupStopped, on_backup_stopped);
    reg.on(HostEventKind::ComponentsFailed, on_components_failed);
}

fn on_accounts_progress(s: &mut AppState, ev: HostEvent) -> bool {
    let HostEvent::AccountsProgress(AccountsProgressEvent { store, line }) = ev else {
        return false;
    };
    if store == "steam" && s.wp4.steam_offline_pending.is_some() {
        s.wp4.steam_offline_line = Some(line);
        return true;
    }
    if s.wp4.account_busy_store.as_deref() == Some(store.as_str()) {
        s.wp4.account_line.insert(store, line);
        return true;
    }
    false
}

fn on_backup_stopped(s: &mut AppState, ev: HostEvent) -> bool {
    let HostEvent::BackupStopped(BackupStoppedEvent { sentence, .. }) = ev else {
        return false;
    };
    if !sentence.is_empty() {
        s.feedback.backup_stopped = true;
        s.wp4.backup_note = Some(sentence);
        return true;
    }
    false
}

fn on_components_failed(s: &mut AppState, ev: HostEvent) -> bool {
    let HostEvent::ComponentsFailed(ComponentsFailedEvent { feature }) = ev else {
        return false;
    };
    let msg = if feature.is_empty() {
        "A required Exo component failed to start. Check your stores and try again.".to_string()
    } else {
        format!("{feature} couldn’t start. Check your stores and try again.")
    };
    s.feedback.component = Some(msg);
    true
}

impl AppState {
    pub fn wp4_now_secs(&self) -> f64 {
        self.clock_secs()
    }

    pub fn wp4_is_clients_gate_open(&self) -> bool {
        if self.status == HostStatus::Standalone {
            return false;
        }
        let done = self.settings.onboarding_complete == Some(true);
        done && clients_gate_shows(self.pc.clients.as_ref(), self.wp4.clients_deferred)
    }

    pub fn wp4_tick_with_tx(&mut self, now: f64, tx: Option<&mut rune::Tx>) -> bool {
        let mut redraw = false;
        let mut next_wake: Option<f64> = None;
        let mut schedule = |due: f64| {
            if due > now && next_wake.is_none_or(|cur| due < cur) {
                next_wake = Some(due);
            }
        };

        if let Some((_, expires)) = self.wp4.highlight_row {
            if now >= expires {
                self.wp4.highlight_row = None;
                redraw = true;
            } else {
                schedule(expires);
            }
        }

        if let Some((_, until)) = self.media.captures_ui.saved_hotkey {
            if now >= until {
                self.media.captures_ui.saved_hotkey = None;
                redraw = true;
            } else {
                schedule(until);
            }
        }

        if let Some(until) = self.wp4.about_details_copied_until {
            if now >= until {
                self.wp4.about_details_copied_until = None;
                redraw = true;
            } else {
                schedule(until);
            }
        }

        if self.wp4.steam_panel_open
            && (!self.settings_open
                || self.pc.settings_section.tab() != SettingsSection::Library
                || !self.pc.settings_query.text.trim().is_empty())
        {
            self.wp4_steam_close_panel();
            redraw = true;
        }
        if let Some(at) = self.wp4.steam_poll_at
            && self.wp4.steam_panel_open
        {
            if now >= at {
                self.wp4.steam_poll_at = None;
                self.wp4_steam_poll();
                redraw = true;
            } else {
                schedule(at);
            }
        }

        let installing = self.pc.clients.as_ref().is_some_and(|c| c.epic.installing);
        if installing {
            let started = *self.wp4.clients_installer_started_at.get_or_insert(now);
            if !self.wp4.clients_installer_long {
                if now - started >= INSTALLER_WAIT_SECS {
                    self.wp4.clients_installer_long = true;
                    redraw = true;
                } else {
                    schedule(started + INSTALLER_WAIT_SECS);
                }
            }
            if self.wp4.clients_next_poll_at.is_none_or(|t| now >= t) {
                let next = now + CLIENTS_POLL_INTERVAL_SECS;
                self.wp4.clients_next_poll_at = Some(next);
                self.wp4_load_clients_status(false);
                schedule(next);
            } else if let Some(next) = self.wp4.clients_next_poll_at {
                schedule(next);
            }
        } else if self.wp4.clients_installer_started_at.is_some() {
            self.wp4.clients_installer_started_at = None;
            self.wp4.clients_installer_long = false;
            self.wp4.clients_next_poll_at = None;
            redraw = true;
        }

        if let (Some(due), Some(t)) = (next_wake, tx) {
            t.wake_at(due);
        }
        redraw
    }

    pub fn wp4_warm_startup(&mut self) {
        self.wp4_reload_settings();
        self.wp4_load_clients_status(false);
        self.wp4_load_backup_status();
        self.wp4_load_stores_matrix();
        self.wp4_load_store_accounts();
        self.wp4_load_steam_account();
        self.wp4_load_web_prefs();
    }

    pub fn wp4_load_settings_all(&mut self) {
        self.load_monitor();
        self.wp4_load_backup_status();
        self.wp4_load_stores_matrix();
        self.wp4_load_store_accounts();
        self.wp4_load_steam_account();
        self.wp4_load_native_auth_providers();
        self.wp4_load_web_prefs();
    }

    pub fn wp4_jump_to_setting(&mut self, entry: &'static SettingsIndexEntry) {
        self.pc.settings_section = entry.section.tab();
        self.pc.settings_query.text.clear();
        self.pc.settings_query.sync_invariants();
        self.wp4.highlight_row = Some((entry.id, self.wp4_now_secs() + 1.8));
        self.wp4.reveal = Some(entry.reveal_key());
        self.wp4.reveal_focus = Some(entry.id);
    }

    pub fn wp4_open_url(&self, url: &str) {
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(METHOD_SHELL_OPEN_URL, &json!({ "url": url }), |_| {});
        }
        #[cfg(not(windows))]
        let _ = url;
    }

    pub(crate) fn next_settings_write_seq(&mut self) -> u64 {
        self.wp4.settings_write_seq = self.wp4.settings_write_seq.wrapping_add(1);
        self.wp4.settings_write_seq
    }

    pub(crate) fn apply_settings_reply(&mut self, seq: u64, set: LauncherSettings) -> bool {
        if seq == self.wp4.settings_write_seq {
            let before = self.current_open_game_id();
            self.apply_settings_snapshot(set);
            self.reload_changed_copy(before);
            true
        } else {
            false
        }
    }

    pub fn wp4_reload_settings(&mut self) {
        let start_seq = self.wp4.settings_write_seq;
        #[cfg(windows)]
        if self.rpc.is_some() {
            self.call_current_host(
                METHOD_SETTINGS_GET,
                json!({}),
                move |s, result: Result<LauncherSettings, String>| {
                    if let Ok(set) = result {
                        s.apply_settings_reply(start_seq, set);
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = start_seq;
    }

    pub fn wp4_pick_install_folder(&mut self) {
        if self.wp4.picking_folder {
            return;
        }
        if self.reconnecting || matches!(self.status, HostStatus::Error(_)) {
            self.answers.stage(
                "set-install-root-change",
                exo_kit::Answer::failed(
                    "Couldn't choose folder",
                    "Reconnect to Exo to choose a folder.",
                ),
            );
            self.wp4.folder_error = Some("Reconnect to Exo to choose a folder.".into());
            return;
        }
        self.wp4.picking_folder = true;
        self.wp4.folder_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let generation = self.rpc_generation;
            rpc.call::<_, PickFolderReply>(
                METHOD_SHELL_PICK_FOLDER,
                &json!({ "title": "Choose where new games install" }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.rpc_generation != generation || s.reconnecting {
                            return;
                        }
                        s.wp4.picking_folder = false;
                        match res {
                            Ok(reply) if reply.ok => {
                                if let Some(path) = reply.path.filter(|p| !p.trim().is_empty()) {
                                    s.save_install_root(Some(path));
                                }
                            }
                            Ok(reply) if reply.cancelled => {}
                            Ok(reply) => {
                                s.wp4.folder_error = Some(reply.message.unwrap_or_else(|| {
                                    "Couldn’t open the folder picker. Try again.".into()
                                }));
                                s.answers.stage(
                                    "set-install-root-change",
                                    exo_kit::Answer::failed(
                                        "Couldn't open picker",
                                        s.wp4.folder_error.clone().unwrap_or_default(),
                                    ),
                                );
                            }
                            Err(err) => {
                                eprintln!("exo-ui: pick install folder failed: {err}");
                                s.wp4.folder_error =
                                    Some("Couldn’t open the folder picker. Try again.".into());
                                s.answers.stage(
                                    "set-install-root-change",
                                    exo_kit::Answer::failed(
                                        "Couldn't open picker",
                                        "Couldn’t open the folder picker. Try again.",
                                    ),
                                );
                            }
                        }
                    });
                },
            );
            return;
        }
        self.wp4.picking_folder = false;
    }

    pub(crate) fn cancel_achievement_volume_drag(&mut self) {
        self.wp4.achievement_slider_dragging = false;
        if let Some(volume) = self.wp4.achievement_drag_start.take() {
            self.settings.achievement_volume = Some(volume);
        }
    }

    pub fn wp4_preview_achievement(&mut self) {
        self.wp4.achievement_preview_error = None;
        let tier = ACHIEVEMENT_TIERS[self.wp4.achievement_preview_index % ACHIEVEMENT_TIERS.len()];
        self.wp4.achievement_preview_index = self.wp4.achievement_preview_index.wrapping_add(1);
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(
                METHOD_ACHIEVEMENTS_PREVIEW,
                &json!({ "tier": tier }),
                move |res| {
                    if let Err(err) = res {
                        eprintln!("exo-ui: achievement preview failed: {err}");
                        handle.update(move |s, _| {
                            s.wp4.achievement_preview_error =
                                Some("Couldn’t show the test pop-up. Try again.".into());
                        });
                    }
                },
            );
        }
    }

    pub fn wp4_load_backup_status(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, BackupStatus>(METHOD_BACKUP_STATUS, &json!({}), move |res| {
                if let Ok(status) = res {
                    handle.update(move |s, _| {
                        if let Some(ref note) = status.note
                            && !note.sentence.is_empty()
                        {
                            s.feedback.backup_stopped = true;
                            s.wp4.backup_note = Some(note.sentence.clone());
                        }
                        s.pc.backup = Some(status);
                    });
                }
            });
        }
    }

    pub fn wp4_run_backup(&mut self, kind: BackupOp) {
        if self.wp4.backup_busy.is_some() || self.wp4.backup_held.is_some() {
            return;
        }
        self.wp4.backup_confirm_import = false;
        self.wp4.backup_busy = Some(kind);
        self.wp4.backup_outcome = None;
        let method = match kind {
            BackupOp::Now => METHOD_BACKUP_NOW,
            BackupOp::Export => METHOD_BACKUP_EXPORT,
            BackupOp::Import => METHOD_BACKUP_IMPORT,
        };
        let fallback = match kind {
            BackupOp::Now => "The backup was not made. Try again.",
            BackupOp::Export => "The backup file was not saved. Try again.",
            BackupOp::Import => "The backup was not restored. Try again.",
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, BackupActionReply>(method, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.wp4.backup_busy = None;
                    match res {
                        Ok(done) if done.cancelled => {}
                        Ok(done) if done.restored => {
                            s.wp4.backup_held = Some(done.message.unwrap_or_else(|| {
                                "Restored. Close and reopen Exo to finish.".into()
                            }));
                        }
                        Ok(done) if done.ok => {
                            let text = if done.restarting {
                                "Restored. Exo is restarting to load your data.".into()
                            } else {
                                done.message.unwrap_or_else(|| "Done.".into())
                            };
                            s.wp4.backup_outcome = Some(BackupOutcome {
                                kind,
                                ok: true,
                                text,
                            });
                            if kind == BackupOp::Now {
                                s.feedback.backup_stopped = false;
                                s.wp4.backup_note = None;
                                s.wp4_load_backup_status();
                            }
                        }
                        Ok(done) => {
                            s.wp4.backup_outcome = Some(BackupOutcome {
                                kind,
                                ok: false,
                                text: done.message.unwrap_or_else(|| fallback.into()),
                            });
                        }
                        Err(err) => {
                            eprintln!("exo-ui: backup {kind:?} failed: {err}");
                            s.wp4.backup_outcome = Some(BackupOutcome {
                                kind,
                                ok: false,
                                text: fallback.into(),
                            });
                        }
                    }
                });
            });
            return;
        }
        let _ = (method, fallback);
        self.wp4.backup_busy = None;
    }

    pub fn wp4_clear_caches(&mut self) {
        if self.wp4.caches_busy {
            return;
        }
        self.wp4.caches_busy = true;
        self.wp4.caches_done = false;
        self.wp4.caches_error = None;
        if let Some(dir) = self.remote_cache_dir.clone() {
            std::thread::Builder::new()
                .name("exo-art-cache-clear".into())
                .spawn(move || {
                    exo_rpc::remote_art::clear_cache_dir(&dir);
                })
                .ok();
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(
                METHOD_APP_REPAIR_CACHE,
                &json!({ "scope": "sizes" }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.caches_busy = false;
                        match res {
                            Ok(r) if r.ok => s.wp4.caches_done = true,
                            Ok(r) => {
                                s.wp4.caches_error = Some(r.message.unwrap_or_else(|| {
                                    "Caches couldn’t be cleared. Try again.".into()
                                }));
                            }
                            Err(err) => {
                                eprintln!("exo-ui: clear caches (sizes) failed: {err}");
                                s.wp4.caches_error =
                                    Some("Caches couldn’t be cleared. Try again.".into());
                            }
                        }
                    });
                },
            );
            return;
        }
        self.wp4.caches_busy = false;
        self.wp4.caches_done = true;
    }

    pub fn wp4_load_native_auth_providers(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, NativeAuthProvidersReply>(
                METHOD_AUTH_NATIVE_PROVIDERS,
                &json!({}),
                move |res| {
                    if let Ok(reply) = res {
                        handle.update(move |s, _| {
                            s.wp4.native_auth_providers = Some(reply.providers);
                        });
                    }
                },
            );
        }
    }

    pub fn wp4_toggle_privacy_sent(&mut self) {
        self.wp4.privacy_viewing = !self.wp4.privacy_viewing;
        if self.wp4.privacy_viewing {
            self.wp4.privacy_payloads = None;
            self.wp4.privacy_failed = false;
            #[cfg(windows)]
            if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
                rpc.call::<_, TelemetrySentReply>(METHOD_TELEMETRY_SENT, &json!({}), move |res| {
                    handle.update(move |s, _| match res {
                        Ok(reply) => s.wp4.privacy_payloads = Some(reply.payloads),
                        Err(_) => s.wp4.privacy_failed = true,
                    });
                });
                return;
            }
            self.wp4.privacy_payloads = Some(Vec::new());
        }
    }

    pub fn wp4_delete_telemetry_data(&mut self) {
        self.wp4.privacy_confirming = false;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(METHOD_TELEMETRY_DELETE, &json!({}), move |res| {
                handle.update(move |s, _| match res {
                    Ok(done) if done.ok => {
                        s.wp4.privacy_viewing = false;
                        s.wp4.privacy_payloads = None;
                        s.wp4.privacy_message = Some("Your data was deleted.".into());
                    }
                    Ok(done) => {
                        s.wp4.privacy_message = Some(
                            done.message
                                .unwrap_or_else(|| "Your data was not deleted. Try again.".into()),
                        );
                    }
                    Err(_) => {
                        s.wp4.privacy_message =
                            Some("Your data was not deleted. Try again.".into());
                    }
                });
            });
            return;
        }
        self.wp4.privacy_message = Some("Your data was deleted.".into());
    }

    pub fn wp4_open_report(&mut self) {
        self.palette_open = false;
        self.wp4.report_open = true;
        self.wp4.report_message = TextEdit::new("");
        self.wp4.report_attach_logs = true;
        self.wp4.report_contact = TextEdit::new("");
        self.wp4.report_excerpt = None;
        self.wp4.report_showing_excerpt = false;
        self.wp4.report_phase = ReportPhase::Editing;
        self.wp4.report_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ReportPreviewReply>(METHOD_REPORT_PREVIEW, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.wp4.report_excerpt = Some(match res {
                        Ok(r) if r.ok => r.excerpt.unwrap_or_default(),
                        _ => String::new(),
                    });
                });
            });
            return;
        }
        self.wp4.report_excerpt = Some(String::new());
    }

    pub fn wp4_close_report(&mut self) {
        self.wp4.report_open = false;
    }

    pub fn wp4_send_report(&mut self) {
        if self.wp4.report_phase != ReportPhase::Editing {
            return;
        }
        if self.wp4.report_attach_logs && self.wp4.report_excerpt.is_none() {
            return;
        }
        let Some(payload) = build_report_payload(
            &self.wp4.report_message.text,
            self.wp4.report_attach_logs,
            &self.wp4.report_contact.text,
            self.wp4.report_excerpt.as_deref(),
        ) else {
            return;
        };
        self.wp4.report_phase = ReportPhase::Sending;
        self.wp4.report_error = None;
        let mut body = Map::new();
        body.insert("message".into(), Value::String(payload.message));
        if let Some(ex) = payload.excerpt {
            body.insert("excerpt".into(), Value::String(ex));
        }
        if let Some(c) = payload.contact {
            body.insert("contact".into(), Value::String(c));
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ReportSendReply>(METHOD_REPORT_SEND, &Value::Object(body), move |res| {
                handle.update(move |s, _| match res {
                    Ok(reply) if reply.ok => {
                        s.wp4.report_phase = ReportPhase::Sent(report_sent_words(&reply));
                    }
                    Ok(reply) => {
                        s.wp4.report_phase = ReportPhase::Editing;
                        s.wp4.report_error = Some(reply.message.unwrap_or_else(|| {
                            "Couldn’t send the report. Try again, or use Open on GitHub.".into()
                        }));
                    }
                    Err(err) => {
                        eprintln!("exo-ui: send report failed: {err}");
                        s.wp4.report_phase = ReportPhase::Editing;
                        s.wp4.report_error = Some(
                            "Couldn’t send the report. Try again, or use Open on GitHub.".into(),
                        );
                    }
                });
            });
            return;
        }
        self.wp4.report_phase = ReportPhase::Sent("Sent".into());
    }

    fn activate_music_service(&mut self, id: &str) {
        let previous = self.media.music_service;
        self.settings
            .ui_prefs
            .insert("exo.musicWebService".into(), json!(id));
        self.sync_music_service_from_settings();
        if self.room == crate::state::Room::Music && self.media.music_service != previous {
            self.load_music_room();
        }
    }

    pub(crate) fn show_pending_music_service(&mut self) {
        if self.wp4.web_prefs_saving
            && self.room == crate::state::Room::Music
            && let Some(id) = self
                .wp4
                .web_prefs
                .as_ref()
                .and_then(|o| o.music_service.clone())
            && id != self.media.music_service.id()
        {
            self.activate_music_service(&id);
        }
    }

    fn apply_web_preferences(&mut self, options: WebClientOptions) {
        if let Some(id) = options.music_service.as_deref() {
            self.activate_music_service(id);
        }
        let changed = self.apple_lyrics_allowed() != (options.apple_lyrics != "block");
        self.pc.web_preferences = Some(options.clone());
        self.wp4.web_prefs = Some(options);
        self.wp4.web_prefs_error = None;
        if changed && self.media.music_service == crate::media_state::MusicService::Apple {
            self.invalidate_lyrics();
            self.refresh_visible_lyrics();
        }
    }

    pub fn wp4_load_web_prefs(&mut self) {
        #[cfg(windows)]
        if self.rpc.is_some() && !self.wp4.web_prefs_saving {
            let revision = self.next_web_prefs_revision();
            self.call_current_host(
                METHOD_WEB_PREFERENCES_GET,
                json!({}),
                move |s, result: Result<WebClientOptions, String>| {
                    if revision == s.wp4.web_prefs_revision
                        && let Ok(options) = result
                    {
                        s.apply_web_preferences(options);
                    }
                },
            );
        }
    }

    fn next_web_prefs_revision(&mut self) -> u64 {
        self.wp4.web_prefs_revision = self.wp4.web_prefs_revision.wrapping_add(1);
        self.wp4.web_prefs_revision
    }

    pub fn set_music_service(&mut self, id: &str) {
        let id = crate::media_state::MusicService::from_pref(Some(id)).id();
        self.save_web_preference(json!({ "musicService": id }), |next| {
            next.music_service = Some(id.to_owned());
        });
    }

    pub(crate) fn set_apple_lyrics(&mut self, allowed: bool) {
        let choice = if allowed { "allow" } else { "block" };
        self.save_web_preference(json!({ "appleLyrics": choice }), |next| {
            next.apple_lyrics = choice.to_owned();
        });
    }

    pub fn wp4_set_web_notifications(&mut self, notifications: &'static str) {
        self.save_web_preference(json!({ "notifications": notifications }), |next| {
            next.notifications = notifications.to_owned();
        });
    }

    fn save_web_preference(&mut self, patch: Value, edit: impl FnOnce(&mut WebClientOptions)) {
        if self.wp4.web_prefs_saving {
            return;
        }
        let control = if patch.get("musicService").is_some() {
            "set-music-service-select"
        } else if patch.get("appleLyrics").is_some() {
            "set-apple-lyrics"
        } else {
            "set-yt-notifications"
        };
        self.answers.clear(control);
        let mut next = self
            .wp4
            .web_prefs
            .as_ref()
            .or(self.pc.web_preferences.as_ref())
            .cloned()
            .unwrap_or_default();
        edit(&mut next);
        self.wp4.web_prefs_error = None;
        #[cfg(windows)]
        if self.rpc.is_some() {
            let revision = self.next_web_prefs_revision();
            let previous = self.wp4.web_prefs.replace(next);
            let previous_service = self.media.music_service;
            let switching = patch.get("musicService").is_some();
            self.wp4.web_prefs_saving = true;
            self.call_current_host(
                METHOD_WEB_PREFERENCES_SET,
                patch,
                move |s, result: Result<WebClientOptions, String>| {
                    if revision != s.wp4.web_prefs_revision {
                        return;
                    }
                    s.wp4.web_prefs_saving = false;
                    match result {
                        Ok(saved) => s.apply_web_preferences(saved),
                        Err(_) => {
                            s.wp4.web_prefs = previous;
                            if switching {
                                s.activate_music_service(previous_service.id());
                            }
                            s.answers.stage(
                                control,
                                exo_kit::Answer::failed(
                                    "Couldn't save",
                                    "Couldn’t save this setting. Try again.",
                                ),
                            );
                            s.wp4.web_prefs_error =
                                Some("Couldn’t save this setting. Try again.".into());
                        }
                    }
                },
            );
            return;
        }
        #[cfg(not(windows))]
        let _ = patch;
        if !self.reconnecting {
            self.apply_web_preferences(next);
        } else {
            self.answers.stage(
                control,
                exo_kit::Answer::failed("Couldn't save", "Reconnect to Exo to save this setting."),
            );
            self.wp4.web_prefs_error = Some("Reconnect to Exo to save this setting.".into());
        }
    }

    pub fn wp4_restore_backup_offer(&mut self) {
        if self.wp4.restore_busy {
            return;
        }
        let Some(offer) = self.pc.backup.as_ref().and_then(|b| b.offer.clone()) else {
            return;
        };
        self.wp4.restore_busy = true;
        self.wp4.restore_message = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, BackupActionReply>(
                METHOD_BACKUP_RESTORE,
                &json!({ "day": offer.day, "device": offer.device }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(done) if done.ok => {
                            s.wp4.restore_message = Some(StoreNote {
                                text: "Restored. Exo is restarting to load your data.".into(),
                                error: false,
                            });
                        }
                        Ok(done) if done.restored => {
                            s.wp4.restore_held = true;
                            s.wp4.restore_message = Some(StoreNote {
                                text: done.message.unwrap_or_else(|| {
                                    "Restored. Close and reopen Exo to finish.".into()
                                }),
                                error: false,
                            });
                        }
                        Ok(done) => {
                            s.wp4.restore_busy = false;
                            s.wp4.restore_message = Some(StoreNote {
                                text: done.message.unwrap_or_else(|| {
                                    "Your data could not be restored. Start fresh, or try again."
                                        .into()
                                }),
                                error: true,
                            });
                        }
                        Err(_) => {
                            s.wp4.restore_busy = false;
                            s.wp4.restore_message = Some(StoreNote {
                                text: "Your data could not be restored. Start fresh, or try again."
                                    .into(),
                                error: true,
                            });
                        }
                    });
                },
            );
            return;
        }
        self.wp4.restore_busy = false;
    }

    pub fn wp4_decline_backup_offer(&mut self) {
        if let Some(ref mut b) = self.pc.backup {
            b.offer = None;
        }
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(METHOD_BACKUP_DECLINE, &json!({}), |_| {});
        }
    }

    pub fn wp4_load_clients_status(&mut self, again: bool) {
        self.wp4.clients_checking = true;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ClientsStatus>(METHOD_CLIENTS_STATUS, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.wp4.clients_checking = false;
                    match res {
                        Ok(next) => {
                            s.pc.clients = Some(next);
                            s.wp4.clients_failed = false;
                            s.wp4.clients_failures = 0;
                        }
                        Err(_) => {
                            s.wp4.clients_failed = true;
                            s.wp4.clients_failures = if again {
                                s.wp4.clients_failures + 1
                            } else {
                                s.wp4.clients_failures.max(1)
                            };
                        }
                    }
                });
            });
            return;
        }
        let _ = again;
        self.wp4.clients_checking = false;
    }

    pub fn wp4_fix_clients(&mut self) {
        if self.wp4.clients_busy {
            return;
        }
        self.wp4.clients_busy = true;
        self.wp4.clients_note = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(METHOD_CLIENTS_FIX, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.wp4.clients_busy = false;
                    match res {
                        Ok(reply) => {
                            if let Some(msg) = reply.message {
                                s.wp4.clients_note = Some(StoreNote {
                                    text: if reply.ok {
                                        msg
                                    } else if msg.is_empty() {
                                        "Exo couldn’t update your stores. Try again.".into()
                                    } else {
                                        msg
                                    },
                                    error: !reply.ok,
                                });
                            } else if !reply.ok {
                                s.wp4.clients_note = Some(StoreNote {
                                    text: "Exo couldn’t update your stores. Try again.".into(),
                                    error: true,
                                });
                            }
                            s.wp4_load_clients_status(false);
                        }
                        Err(err) => {
                            eprintln!("exo-ui: fix stores failed: {err}");
                            s.wp4.clients_note = Some(StoreNote {
                                text: "Exo couldn’t update your stores. Try again.".into(),
                                error: true,
                            });
                        }
                    }
                });
            });
            return;
        }
        self.wp4.clients_busy = false;
    }

    pub fn open_app_logs(&mut self) {
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(METHOD_APP_OPEN_LOGS, &json!({}), |_| {});
        }
    }

    pub fn set_owner_hwnd(&mut self, hwnd: u64) {
        if hwnd == 0 || self.pc.owner_hwnd == hwnd {
            return;
        }
        self.pc.owner_hwnd = hwnd;
        #[cfg(windows)]
        self.update_music_taskbar();
        self.notify_host_window_state();
        let mut hosted = std::mem::take(&mut self.discord_host);
        hosted.window_changed(self);
        self.discord_host = hosted;
    }

    pub fn notify_host_window_state(&self) {
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(
                METHOD_SHELL_WINDOW_FOCUS,
                &json!({
                    "hwnd": self.pc.owner_hwnd,
                    "active": self.chrome.window_focused,
                }),
                |_| {},
            );
        }
    }

    pub(crate) fn apply_app_update_check_reply(&mut self, reply: UpdateCheckReply) {
        let suppress = reply.already_latest
            && crate::whats_new::running_version_is_newer(
                reply.current.as_deref(),
                reply.latest.as_deref(),
            );
        if !suppress && !reply.ok {
            self.whats_new.host_state = "failed".into();
            self.whats_new.message = reply.message.clone();
        } else if reply.already_latest && !suppress {
            self.answers
                .stage("set-check-upd", exo_kit::Answer::done("Up to date"));
        }
        self.pc.update_check = Some(reply);
    }

    pub fn check_app_update(&mut self) {
        if self.status == HostStatus::Standalone {
            self.answers
                .stage("set-check-upd", exo_kit::Answer::done("Up to date"));
            return;
        }
        self.manual_check_update();
    }

    pub fn install_app_update(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            self.pc.installing_update = true;
            rpc.call::<_, UpdateCheckReply>(METHOD_APP_INSTALL_UPDATE, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.pc.installing_update = false;
                    match res {
                        Ok(reply) => s.apply_app_update_check_reply(reply),
                        Err(e) => {
                            eprintln!("exo-ui: app update install failed: {e}");
                            s.whats_new.host_state = "failed".into();
                            s.whats_new.message = Some("The update failed. Try again.".into());
                        }
                    }
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_index_covers_all_sections_and_ranks_exact_prefixes() {
        assert!(SETTINGS_INDEX.len() >= 38);
        let steam = search_settings("steam offline");
        assert_eq!(steam[0].id, "library-steam-offline");
        let empty = search_settings("   ");
        assert!(empty.is_empty());
    }

    #[test]
    fn backup_day_label_formats_today_and_past_dates() {
        assert_eq!(backup_day_label("2026-11-23", "2026-11-23"), "Today");
        assert_eq!(backup_day_label("2026-11-08", "2026-11-23"), "Nov 8, 2026");
        assert_eq!(backup_day_label("invalid", "2026-11-23"), "invalid");
    }

    #[test]
    fn bug_report_scrubs_pii_and_builds_github_url() {
        let scrubbed = scrub_for_url(
            "Contact me at user@example.com about C:\\Users\\Alice\\file.txt and https://foo.bar/x id 1234567890",
        );
        assert!(scrubbed.contains("<email>"));
        assert!(scrubbed.contains("<path>"));
        assert!(scrubbed.contains("<url>"));
        assert!(scrubbed.contains("<id>"));
        let url = bug_report_url(Some("3.29.0"), "Crash on launch\nMore info");
        assert!(url.contains("template=bug_report.yml"));
        assert!(url.contains("version=3.29.0"));
        assert!(url.contains("title=Crash+on+launch"));
    }

    #[test]
    fn clients_copy_and_heading_match_react() {
        let mut st = ClientsStatus {
            ok: true,
            needs_fix: true,
            ..Default::default()
        };
        st.steam.channel = "stable".into();
        st.epic.layout = "old".into();
        assert_eq!(
            clients_heading(&st),
            "Exo needs the new Epic launcher and Steam Beta"
        );
        assert!(clients_fix_copy(&st).contains("Steam Beta"));
        assert!(clients_fix_copy(&st).contains("Epic's new launcher"));
    }

    #[test]
    fn steam_guard_otp_state_normalizes_upper_alphanumeric_five_boxes() {
        let mut wp4 = SettingsUiState::default();
        assert_eq!(wp4.steam_guard.len(), 5);
        assert!(wp4.steam_guard.is_empty());
        wp4.steam_guard.paste_at(0, "a2-b9z");
        assert!(wp4.steam_guard.is_complete());
        assert_eq!(wp4.steam_guard.value(), "A2B9Z");
        wp4.steam_guard.clear();
        assert!(wp4.steam_guard.is_empty());
    }

    #[test]
    fn exhaustive_settings_sections_map_to_valid_tabs_and_index_labels() {
        for sec in SettingsSection::ALL {
            let tab = sec.tab();
            assert!(
                SettingsSection::TABS.contains(&tab),
                "{sec:?} mapped to non-tab {tab:?}"
            );
        }
        for entry in SETTINGS_INDEX {
            assert!(!entry.id.is_empty());
            assert!(!entry.label.is_empty());
            assert_eq!(
                entry.page_label,
                crate::settings::nav_label(entry.section),
                "index entry {} page_label drifted from nav_label",
                entry.id
            );
        }
    }

    proptest::proptest! {
        #[test]
        fn prop_shell02_out_of_order_settings_replies_never_revert_latest_write_commit_602754c2(
            ops in proptest::collection::vec((0u8..4u8, proptest::bool::ANY), 1..40),
        ) {
            let mut s = AppState::default();
            let mut pending: Vec<(u64, LauncherSettings)> = Vec::new();
            let mut expected_start_win = s.settings.start_with_windows;
            for (kind, flag) in ops {
                match kind {
                    0 => {
                        s.set_bool_setting("startWithWindows", flag);
                        expected_start_win = flag;
                        let mut snap = s.settings.clone();
                        snap.start_with_windows = flag;
                        pending.push((s.wp4.settings_write_seq, snap));
                    }
                    1 => {
                        let start_seq = s.wp4.settings_write_seq;
                        let mut snap = s.settings.clone();
                        snap.start_with_windows = !expected_start_win;
                        pending.push((start_seq, snap));
                    }
                    2 if !pending.is_empty() => {
                        let (seq, snap) = pending.remove(0);
                        let expected_if_applied = snap.start_with_windows;
                        let applied = s.apply_settings_reply(seq, snap);
                        if seq < s.wp4.settings_write_seq {
                            proptest::prop_assert!(!applied, "SHELL-02 stale seq={seq} applied over {}", s.wp4.settings_write_seq);
                        } else {
                            proptest::prop_assert!(applied);
                            expected_start_win = expected_if_applied;
                        }
                    }
                    _ if !pending.is_empty() => {
                        let (seq, snap) = pending.pop().unwrap();
                        let expected_if_applied = snap.start_with_windows;
                        let applied = s.apply_settings_reply(seq, snap);
                        if seq < s.wp4.settings_write_seq {
                            proptest::prop_assert!(!applied, "SHELL-02 stale seq={seq} applied over {}", s.wp4.settings_write_seq);
                        } else {
                            proptest::prop_assert!(applied);
                            expected_start_win = expected_if_applied;
                        }
                    }
                    _ => {}
                }
                proptest::prop_assert_eq!(
                    s.settings.start_with_windows,
                    expected_start_win,
                    "SHELL-02 stale reply reverted newer startWithWindows choice"
                );
            }
        }
    }
}
