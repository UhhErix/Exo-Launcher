use crate::events::{EventRegistry, HostEventKind};
use crate::state::{AppState, HostStatus};
use exo_rpc::{
    AccountsProgressEvent, ActionResult, BackupActionReply, BackupStatus, BackupStoppedEvent,
    ClientsStatus, ComponentsFailedEvent, HostEvent, LauncherSettings, METHOD_ACCOUNTS_EPIC_REMOVE,
    METHOD_ACCOUNTS_LIST, METHOD_ACHIEVEMENTS_PREVIEW, METHOD_APP_CHECK_UPDATE,
    METHOD_APP_INSTALL_UPDATE, METHOD_APP_OPEN_LOGS, METHOD_APP_REPAIR_CACHE,
    METHOD_AUTH_NATIVE_PROVIDERS, METHOD_BACKUP_DECLINE, METHOD_BACKUP_EXPORT,
    METHOD_BACKUP_IMPORT, METHOD_BACKUP_NOW, METHOD_BACKUP_RESTORE, METHOD_BACKUP_STATUS,
    METHOD_CLIENTS_FIX, METHOD_CLIENTS_STATUS, METHOD_PLAYTIME_IMPORT_RIOT_EXPORT,
    METHOD_PLAYTIME_RIOT_REFRESH, METHOD_PLAYTIME_SET_RIOT_BASELINE, METHOD_REPORT_PREVIEW,
    METHOD_REPORT_SEND, METHOD_SETTINGS_GET, METHOD_SETTINGS_SET, METHOD_SHELL_OPEN_URL,
    METHOD_SHELL_PICK_FOLDER, METHOD_SHELL_SHOW_STORE, METHOD_SHELL_WINDOW_FOCUS,
    METHOD_STEAM_ACCOUNT, METHOD_STEAM_SET_OFFLINE, METHOD_STEAM_SIGN_IN_CANCEL,
    METHOD_STEAM_SIGN_IN_GUARD, METHOD_STEAM_SIGN_IN_PASSWORD, METHOD_STEAM_SIGN_IN_POLL,
    METHOD_STEAM_SIGN_IN_QR, METHOD_STEAM_SIGN_OUT, METHOD_STORES_AUTH, METHOD_STORES_CHECK,
    METHOD_STORES_MATRIX, METHOD_TELEMETRY_DELETE, METHOD_TELEMETRY_SENT,
    METHOD_WEB_PREFERENCES_GET, METHOD_WEB_PREFERENCES_SET, NativeAuthProviderStatus,
    NativeAuthProvidersReply, PickFolderReply, ReportPreviewReply, ReportSendReply, RiotBaseline,
    RiotBaselineReply, RiotExportImport, RiotHoursRefresh, SteamAccountReply, SteamSignInStep,
    StoreAccounts, StoreLocalCheck, StoreStatus, StoresAuthReply, TelemetrySentReply,
    UpdateCheckReply, UpdateProgress, WebClientOptions,
};
use rune::{OtpKind, OtpState, TextEdit};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

pub const OBS_OVERLAY_URL: &str = "http://127.0.0.1:9364/achievements";
pub const RIOT_PRIVACY_URL: &str = "https://privacy.riotgames.com";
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
    pub fn demo() -> Self {
        Self {
            settings_section: SettingsSection::General,
            settings_query: TextEdit::default(),
            update_check: Some(UpdateCheckReply {
                ok: true,
                already_latest: true,
                update_available: false,
                latest: Some("3.29.0".into()),
                current: Some("3.29.0".into()),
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
    "library-riot-id",
    "library-riot-hours",
    "library-get-store",
    "library-steam-offline",
];

pub const SETTINGS_INDEX: &[SettingsIndexEntry] = &[
    SettingsIndexEntry {
        id: "general-text-size",
        label: "Text size",
        section: SettingsSection::General,
        page_label: "General",
        scroll_key: None,
        keywords: &["small", "normal", "large", "scale", "font"],
    },
    SettingsIndexEntry {
        id: "general-startup",
        label: "Open Exo when Windows starts",
        section: SettingsSection::General,
        page_label: "General",
        scroll_key: None,
        keywords: &["startup", "windows", "autostart", "boot"],
    },
    SettingsIndexEntry {
        id: "general-last-backup",
        label: "Last backup",
        section: SettingsSection::General,
        page_label: "General",
        scroll_key: None,
        keywords: &["backup", "back up now", "daily"],
    },
    SettingsIndexEntry {
        id: "general-backup-file",
        label: "Backup file",
        section: SettingsSection::General,
        page_label: "General",
        scroll_key: None,
        keywords: &["export", "import", "restore", "backup"],
    },
    SettingsIndexEntry {
        id: "library-stores",
        label: "Game stores",
        section: SettingsSection::Library,
        page_label: "Library and downloads",
        scroll_key: Some("set-sec-head-Game stores"),
        keywords: &[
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
    },
    SettingsIndexEntry {
        id: "library-steam-offline",
        label: "Offline mode",
        section: SettingsSection::Library,
        page_label: "Library and downloads",
        scroll_key: None,
        keywords: &["steam offline", "go offline", "go online"],
    },
    SettingsIndexEntry {
        id: "library-riot-id",
        label: "Riot ID",
        section: SettingsSection::Library,
        page_label: "Library and downloads",
        scroll_key: None,
        keywords: &["valorant", "league", "tft", "riot", "name"],
    },
    SettingsIndexEntry {
        id: "library-riot-hours",
        label: "Riot hours",
        section: SettingsSection::Library,
        page_label: "Library and downloads",
        scroll_key: None,
        keywords: &[
            "valorant",
            "league of legends",
            "teamfight tactics",
            "playtime",
            "starting hours",
            "import",
        ],
    },
    SettingsIndexEntry {
        id: "library-get-store",
        label: "Get another store",
        section: SettingsSection::Library,
        page_label: "Library and downloads",
        scroll_key: None,
        keywords: &[
            "install store",
            "epic",
            "gog",
            "ea",
            "ubisoft",
            "battle.net",
        ],
    },
    SettingsIndexEntry {
        id: "library-tools",
        label: "Show tools and soundtracks",
        section: SettingsSection::Library,
        page_label: "Library and downloads",
        scroll_key: None,
        keywords: &["tools", "soundtracks", "sdks", "servers"],
    },
    SettingsIndexEntry {
        id: "downloads-folder",
        label: "Install folder",
        section: SettingsSection::Downloads,
        page_label: "Library and downloads",
        scroll_key: None,
        keywords: &["default", "games folder", "directory", "location", "path"],
    },
    SettingsIndexEntry {
        id: "downloads-hours",
        label: "Download hours",
        section: SettingsSection::Downloads,
        page_label: "Library and downloads",
        scroll_key: None,
        keywords: &["schedule", "window", "overnight", "any time"],
    },
    SettingsIndexEntry {
        id: "downloads-auto-update",
        label: "Update games automatically",
        section: SettingsSection::Downloads,
        page_label: "Library and downloads",
        scroll_key: None,
        keywords: &["automatic updates", "auto update"],
    },
    SettingsIndexEntry {
        id: "ingame-achievements",
        label: "Show achievement pop-ups",
        section: SettingsSection::InGame,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &["achievements", "banners", "unlock", "trophy", "popups"],
    },
    SettingsIndexEntry {
        id: "ingame-sound",
        label: "Pop-up sound",
        section: SettingsSection::InGame,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &["volume", "achievement sound", "audio"],
    },
    SettingsIndexEntry {
        id: "ingame-test",
        label: "Test pop-up",
        section: SettingsSection::InGame,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &["preview", "banner", "achievement"],
    },
    SettingsIndexEntry {
        id: "ingame-obs",
        label: "OBS overlay URL",
        section: SettingsSection::InGame,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &["obs", "browser source", "stream"],
    },
    SettingsIndexEntry {
        id: "capture-missing",
        label: "Exo Capture",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &["capture", "reinstall", "repair", "missing"],
    },
    SettingsIndexEntry {
        id: "capture-replay-mode",
        label: "Instant replay",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &[
            "capture",
            "replay",
            "instant replay",
            "recording",
            "buffer",
            "clip",
            "while playing",
        ],
    },
    SettingsIndexEntry {
        id: "capture-replay-length",
        label: "Replay length",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &[
            "capture", "replay", "duration", "seconds", "minutes", "buffer", "clip",
        ],
    },
    SettingsIndexEntry {
        id: "capture-voice-chat",
        label: "Record voice chat",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &[
            "capture",
            "voice",
            "discord",
            "call",
            "audio",
            "mic",
            "recording",
        ],
    },
    SettingsIndexEntry {
        id: "capture-hk-save-replay",
        label: "Save replay",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &["capture", "replay", "hotkey", "shortcut", "keybind", "clip"],
    },
    SettingsIndexEntry {
        id: "capture-hk-record",
        label: "Record",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &[
            "capture",
            "recording",
            "video",
            "hotkey",
            "shortcut",
            "keybind",
        ],
    },
    SettingsIndexEntry {
        id: "capture-hk-snip",
        label: "Snip",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &["capture", "screenshot", "hotkey", "shortcut", "keybind"],
    },
    SettingsIndexEntry {
        id: "capture-print-screen",
        label: "Print Screen snips",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &[
            "capture",
            "print screen",
            "prtsc",
            "screenshot",
            "snip",
            "hotkey",
        ],
    },
    SettingsIndexEntry {
        id: "capture-folder",
        label: "Save to",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &[
            "capture",
            "folder",
            "location",
            "directory",
            "path",
            "storage",
            "clips",
            "screenshots",
        ],
    },
    SettingsIndexEntry {
        id: "capture-max-storage",
        label: "Max storage",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &["capture", "storage", "limit", "gb", "disk", "space"],
    },
    SettingsIndexEntry {
        id: "capture-auto-delete",
        label: "Auto-delete after",
        section: SettingsSection::Capture,
        page_label: "In game and capture",
        scroll_key: None,
        keywords: &[
            "capture",
            "delete",
            "retention",
            "days",
            "expire",
            "storage",
            "cleanup",
        ],
    },
    SettingsIndexEntry {
        id: "music-service",
        label: "Music service",
        section: SettingsSection::General,
        page_label: "General",
        scroll_key: None,
        keywords: &["spotify", "apple music", "youtube music", "player"],
    },
    SettingsIndexEntry {
        id: "music-yt-notifications",
        label: "YouTube Music notifications",
        section: SettingsSection::General,
        page_label: "General",
        scroll_key: None,
        keywords: &["youtube music", "permissions", "alerts"],
    },
    SettingsIndexEntry {
        id: "about-updates",
        label: "Exo Launcher",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: Some("about-updates"),
        keywords: &[
            "version",
            "check for updates",
            "install update",
            "changelog",
            "what's new",
            "report a problem",
            "licenses",
            "support exo",
        ],
    },
    SettingsIndexEntry {
        id: "about-changelog",
        label: "Changelog",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["what's new", "release notes", "versions"],
    },
    SettingsIndexEntry {
        id: "about-tour",
        label: "Guided tour",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["take the tour", "walkthrough", "help"],
    },
    SettingsIndexEntry {
        id: "about-details",
        label: "Version details",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["copy details", "windows", "graphics"],
    },
    SettingsIndexEntry {
        id: "about-support",
        label: "Support Exo",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["donate", "coffee"],
    },
    SettingsIndexEntry {
        id: "about-privacy-policy",
        label: "Privacy policy",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["data", "terms"],
    },
    SettingsIndexEntry {
        id: "about-licences",
        label: "Licenses and source",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["licences", "open source", "notices", "code"],
    },
    SettingsIndexEntry {
        id: "about-caches",
        label: "Clear caches",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["repair cache", "sizes", "storage"],
    },
    SettingsIndexEntry {
        id: "about-report",
        label: "Report a problem",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &[
            "bug", "feedback", "issue", "report", "problem", "logs", "help",
        ],
    },
    SettingsIndexEntry {
        id: "about-privacy-usage",
        label: "Usage data",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["telemetry", "app data", "privacy"],
    },
    SettingsIndexEntry {
        id: "about-privacy-crash",
        label: "Crash reports",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["crash", "freeze", "reports", "privacy"],
    },
    SettingsIndexEntry {
        id: "about-privacy-logs",
        label: "Diagnostic logs",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["logs", "diagnostics", "privacy"],
    },
    SettingsIndexEntry {
        id: "about-privacy-sent",
        label: "What's sent",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["telemetry", "crash reports", "app data", "privacy"],
    },
    SettingsIndexEntry {
        id: "about-privacy-delete",
        label: "Delete my data",
        section: SettingsSection::About,
        page_label: "About and privacy",
        scroll_key: None,
        keywords: &["telemetry", "privacy", "install id"],
    },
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

pub enum SettingsSearchHit {
    Exo(&'static SettingsIndexEntry),
    Discord {
        idx: usize,
        label: &'static str,
        page: crate::discord_state::DiscordSettingsPage,
        page_label: &'static str,
    },
}

pub fn search_all_settings(query: &str) -> Vec<SettingsSearchHit> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let joined = tokens.join(" ");
    let mut hits: Vec<(u8, SettingsSearchHit)> = search_settings(query)
        .into_iter()
        .map(|entry| {
            let lower = entry.label.to_lowercase();
            let rank = if lower.starts_with(&joined) {
                0u8
            } else if lower.contains(&joined) {
                1u8
            } else {
                2u8
            };
            (rank, SettingsSearchHit::Exo(entry))
        })
        .collect();

    for (idx, &(label, page)) in crate::discord_settings::DISCORD_SETTINGS_INDEX
        .iter()
        .enumerate()
    {
        let hay = format!("discord {} {}", label, page.label()).to_lowercase();
        if tokens.iter().all(|tok| hay.contains(tok)) {
            let lower = label.to_lowercase();
            let rank = if lower.starts_with(&joined) {
                0u8
            } else if lower.contains(&joined) {
                1u8
            } else {
                2u8
            };
            hits.push((
                rank,
                SettingsSearchHit::Discord {
                    idx,
                    label,
                    page,
                    page_label: crate::discord_settings::discord_settings_page_badge(page),
                },
            ));
        }
    }

    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter().map(|(_, hit)| hit).collect()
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

pub fn clients_offered(status: Option<&ClientsStatus>, check_failed: bool) -> bool {
    if check_failed {
        return true;
    }
    status.is_some_and(|s| s.epic.layout != "none" || s.steam.channel != "none")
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

fn is_session_backed_store(store: &str) -> bool {
    matches!(
        store,
        "riot" | "battlenet" | "ea" | "ubisoft" | "xbox" | "minecraft" | "paradox" | "rockstar"
    )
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

pub fn settings_store_rows(stores: &[StoreStatus]) -> Vec<StoreStatus> {
    let by_id: HashMap<&str, &StoreStatus> = stores
        .iter()
        .filter(|s| s.store != "local")
        .map(|s| (s.store.as_str(), s))
        .collect();
    let known: Vec<StoreStatus> = ALL_LAUNCHER_STORES
        .iter()
        .map(|(id, name)| {
            by_id
                .get(*id)
                .map(|s| (*s).clone())
                .unwrap_or_else(|| placeholder_store(id, name))
        })
        .collect();
    let mut out = Vec::new();
    for s in &known {
        if is_first_class_store(&s.store) && is_present_store(s) {
            out.push(s.clone());
        }
    }
    for s in &known {
        if !is_first_class_store(&s.store) && is_present_store(s) {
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

pub fn available_store_rows(stores: &[StoreStatus]) -> Vec<StoreStatus> {
    let visible: HashSet<String> = settings_store_rows(stores)
        .into_iter()
        .map(|s| s.store)
        .collect();
    let by_id: HashMap<&str, &StoreStatus> = stores.iter().map(|s| (s.store.as_str(), s)).collect();
    ALL_LAUNCHER_STORES
        .iter()
        .filter(|(id, _)| !visible.contains(*id) && store_client_download_url(id).is_some())
        .map(|(id, name)| {
            by_id
                .get(*id)
                .map(|s| (*s).clone())
                .unwrap_or_else(|| placeholder_store(id, name))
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
        "minecraft" => Some("https://www.minecraft.net/en-us/download"),
        "roblox" => Some("ms-windows-store://pdp/?ProductId=9PMF91N3LZ3M"),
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
    if store.store == "steam" || is_session_backed_store(&store.store) {
        can_open_store_client(store)
    } else {
        false
    }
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

pub fn is_valid_riot_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some((name, tag)) = trimmed.split_once('#') else {
        return false;
    };
    !name.is_empty() && tag.len() >= 2 && !tag.contains('#')
}

pub fn format_baseline_hours(minutes: Option<f64>) -> String {
    let Some(m) = minutes else {
        return String::new();
    };
    if m <= 0.0 || !m.is_finite() {
        return String::new();
    }
    let hours = m / 60.0;
    if (hours - hours.round()).abs() < 1e-6 {
        format!("{}", hours.round() as i64)
    } else {
        format!("{hours:.1}")
    }
}

pub fn parse_hours_input(raw: &str) -> Result<Option<f64>, ()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let parsed: f64 = trimmed.parse().map_err(|_| ())?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return Err(());
    }
    Ok(Some(parsed))
}

pub fn baseline_summary_parts(baseline: Option<&RiotBaseline>) -> Vec<String> {
    let Some(b) = baseline else {
        return Vec::new();
    };
    let entries = [
        ("VALORANT", b.valorant_minutes),
        ("League", b.league_minutes),
        ("TFT", b.tft_minutes),
        ("LoR", b.lor_minutes),
        ("2XKO", b.two_xko_minutes),
    ];
    entries
        .into_iter()
        .filter_map(|(name, mins)| {
            let h = format_baseline_hours(mins);
            (!h.is_empty()).then(|| format!("{name} {h} h"))
        })
        .collect()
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

    pub achievement_volume_error: Option<String>,
    pub achievement_preview_error: Option<String>,
    pub achievement_preview_index: usize,
    pub achievement_slider_dragging: bool,
    pub obs_copied_until: Option<f64>,
    pub about_details_copied_until: Option<f64>,

    pub backup_busy: Option<BackupOp>,
    pub backup_outcome: Option<BackupOutcome>,
    pub backup_held: Option<String>,
    pub backup_note: Option<String>,
    pub backup_confirm_import: bool,

    pub stores: Vec<StoreStatus>,
    pub store_accounts: Option<StoreAccounts>,
    pub store_check_busy: bool,
    pub store_check_copy: Option<String>,
    pub store_busy: HashMap<String, StoreActionKind>,
    pub store_notes: HashMap<String, StoreNote>,
    pub store_get_error: Option<String>,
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

    pub riot_editing: bool,
    pub riot_draft: TextEdit,
    pub riot_busy: bool,
    pub riot_note: Option<StoreNote>,
    pub riot_hours_editing: bool,
    pub riot_val_input: TextEdit,
    pub riot_lol_input: TextEdit,
    pub riot_tft_input: TextEdit,
    pub riot_hours_busy: bool,
    pub riot_hours_note: Option<StoreNote>,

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
            achievement_volume_error: None,
            achievement_preview_error: None,
            achievement_preview_index: 0,
            achievement_slider_dragging: false,
            obs_copied_until: None,
            about_details_copied_until: None,
            backup_busy: None,
            backup_outcome: None,
            backup_held: None,
            backup_note: None,
            backup_confirm_import: false,
            stores: Vec::new(),
            store_accounts: None,
            store_check_busy: false,
            store_check_copy: None,
            store_busy: HashMap::new(),
            store_notes: HashMap::new(),
            store_get_error: None,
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
            riot_editing: false,
            riot_draft: TextEdit::new(""),
            riot_busy: false,
            riot_note: None,
            riot_hours_editing: false,
            riot_val_input: TextEdit::new(""),
            riot_lol_input: TextEdit::new(""),
            riot_tft_input: TextEdit::new(""),
            riot_hours_busy: false,
            riot_hours_note: None,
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
    s.push_notice(msg, crate::state::NoticeTone::Bad);
    true
}

impl AppState {
    pub fn wp4_now_secs(&self) -> f64 {
        self.notice_clock()
    }

    pub fn wp4_is_clients_gate_open(&self) -> bool {
        if self.setup.open || self.status == HostStatus::Standalone {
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

        if let Some(until) = self.wp4.obs_copied_until {
            if now >= until {
                self.wp4.obs_copied_until = None;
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
        self.wp4_load_backup_status();
        self.wp4_load_stores_matrix();
        self.wp4_load_store_accounts();
        self.wp4_load_steam_account();
        self.wp4_load_native_auth_providers();
        self.wp4_load_web_prefs();
        if self.wp4.riot_draft.text.is_empty()
            && let Some(ref id) = self.settings.riot_id
            && !id.trim().is_empty()
        {
            self.wp4.riot_draft = TextEdit::new(id.trim());
            self.wp4.riot_editing = false;
        } else if self
            .settings
            .riot_id
            .as_deref()
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            self.wp4.riot_editing = true;
        }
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

    pub fn wp4_save_settings_patch(
        &mut self,
        patch: Map<String, Value>,
        on_done: impl FnOnce(&mut AppState, Result<(), String>) + Send + 'static,
    ) {
        #[cfg(windows)]
        {
            if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
                rpc.call::<_, LauncherSettings>(
                    METHOD_SETTINGS_SET,
                    &Value::Object(patch),
                    move |res| {
                        handle.update(move |s, _| match res {
                            Ok(set) => {
                                s.settings = set;
                                on_done(s, Ok(()));
                            }
                            Err(e) => {
                                eprintln!("exo-ui: settings save failed: {e}");
                                on_done(s, Err("Couldn’t save this setting. Try again.".into()));
                            }
                        });
                    },
                );
                return;
            }
        }
        let _ = patch;
        on_done(self, Ok(()));
    }

    pub fn wp4_reload_settings(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, LauncherSettings>(METHOD_SETTINGS_GET, &json!({}), move |res| {
                if let Ok(set) = res {
                    handle.update(move |s, _| s.settings = set);
                }
            });
        }
    }

    pub fn wp4_pick_install_folder(&mut self) {
        if self.wp4.picking_folder {
            return;
        }
        self.wp4.picking_folder = true;
        self.wp4.folder_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, PickFolderReply>(
                METHOD_SHELL_PICK_FOLDER,
                &json!({ "title": "Choose where new games install" }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.picking_folder = false;
                        match res {
                            Ok(reply) if reply.ok => {
                                if let Some(path) = reply.path.filter(|p| !p.trim().is_empty()) {
                                    s.settings.default_install_root = Some(path.clone());
                                    let mut map = Map::new();
                                    map.insert("defaultInstallRoot".into(), Value::String(path));
                                    s.wp4_save_settings_patch(map, |s, r| {
                                        if let Err(err) = r {
                                            s.wp4.folder_error = Some(err);
                                        }
                                    });
                                }
                            }
                            Ok(reply) if reply.cancelled => {}
                            Ok(reply) => {
                                s.wp4.folder_error = Some(reply.message.unwrap_or_else(|| {
                                    "Couldn’t open the folder picker. Try again.".into()
                                }));
                            }
                            Err(err) => {
                                eprintln!("exo-ui: pick install folder failed: {err}");
                                s.wp4.folder_error =
                                    Some("Couldn’t open the folder picker. Try again.".into());
                            }
                        }
                    });
                },
            );
            return;
        }
        self.wp4.picking_folder = false;
    }

    pub fn wp4_reset_install_folder(&mut self) {
        self.wp4.folder_error = None;
        self.settings.default_install_root = None;
        let mut map = Map::new();
        map.insert("defaultInstallRoot".into(), Value::Null);
        self.wp4_save_settings_patch(map, |s, r| {
            if let Err(err) = r {
                s.wp4.folder_error = Some(err);
            }
        });
    }

    pub fn wp4_set_download_hours(&mut self, start: Option<i32>, end: Option<i32>) {
        self.wp4.download_hours_open = false;
        self.settings.download_hours_start = start;
        self.settings.download_hours_end = end;
        let mut map = Map::new();
        map.insert(
            "downloadHoursStart".into(),
            start.map_or(Value::Null, Value::from),
        );
        map.insert(
            "downloadHoursEnd".into(),
            end.map_or(Value::Null, Value::from),
        );
        self.wp4_save_settings_patch(map, |_, _| {});
    }

    pub fn wp4_set_achievement_volume(&mut self, volume: i32, commit: bool) {
        let clamped = (volume.clamp(0, 100) / 5) * 5;
        self.settings.achievement_volume = Some(clamped);
        if !commit {
            return;
        }
        self.wp4.achievement_volume_error = None;
        let mut map = Map::new();
        map.insert("achievementVolume".into(), Value::from(clamped));
        self.wp4_save_settings_patch(map, |s, r| {
            if let Err(err) = r {
                s.wp4.achievement_volume_error = Some(err);
            }
        });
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

    pub fn wp4_load_stores_matrix(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, Vec<StoreStatus>>(METHOD_STORES_MATRIX, &json!({}), move |res| {
                if let Ok(list) = res {
                    handle.update(move |s, _| s.wp4.stores = list);
                }
            });
        }
    }

    pub fn wp4_check_stores(&mut self) {
        if self.wp4.store_check_busy {
            return;
        }
        self.wp4.store_check_busy = true;
        self.wp4.store_check_copy = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, StoreLocalCheck>(METHOD_STORES_CHECK, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.wp4.store_check_busy = false;
                    match res {
                        Ok(check) if check.state == "failed" => {
                            s.wp4.store_check_copy =
                                Some("Could not check the stores. Try again.".into());
                        }
                        Ok(_) => {
                            s.wp4_load_stores_matrix();
                            s.wp4_load_store_accounts();
                        }
                        Err(_) => {
                            s.wp4.store_check_copy =
                                Some("Could not check the stores. Try again.".into());
                        }
                    }
                });
            });
            return;
        }
        self.wp4.store_check_busy = false;
    }

    pub fn wp4_connect_store(&mut self, store: String, display_name: String) {
        if self.wp4.store_busy.contains_key(&store) {
            return;
        }
        if store == "gog" && self.status == HostStatus::Standalone {
            self.open_web_surface(crate::web_host::WebSurfaceKind::GogSignIn);
            return;
        }
        self.wp4
            .store_busy
            .insert(store.clone(), StoreActionKind::Connect);
        self.wp4.store_notes.remove(&store);
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let st = store.clone();
            rpc.call::<_, StoresAuthReply>(
                METHOD_STORES_AUTH,
                &json!({ "store": store }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.store_busy.remove(&st);
                        match res {
                            Ok(reply) => {
                                if !reply.ok && st == "gog" {
                                    s.open_web_surface(crate::web_host::WebSurfaceKind::GogSignIn);
                                }
                                if reply.message.is_some() || !reply.ok {
                                    let text = reply.message.unwrap_or_else(|| {
                                        format!("Could not sign in to {display_name}. Try again.")
                                    });
                                    s.wp4.store_notes.insert(
                                        st.clone(),
                                        StoreNote {
                                            text,
                                            error: !reply.ok,
                                        },
                                    );
                                }
                                if reply.ok {
                                    s.wp4_load_stores_matrix();
                                    s.wp4_load_store_accounts();
                                }
                            }
                            Err(err) => {
                                eprintln!("exo-ui: connect store {st} failed: {err}");
                                s.wp4.store_notes.insert(
                                    st,
                                    StoreNote {
                                        text: format!(
                                            "Exo couldn’t sign in to {display_name}. Try again."
                                        ),
                                        error: true,
                                    },
                                );
                            }
                        }
                    });
                },
            );
            return;
        }
        self.wp4.store_busy.remove(&store);
    }

    pub fn wp4_open_store(&mut self, store: String, display_name: String) {
        if self.wp4.store_busy.contains_key(&store) {
            return;
        }
        if store == "microsoft-store" {
            self.wp4_open_url("ms-windows-store://home");
            return;
        }
        self.wp4
            .store_busy
            .insert(store.clone(), StoreActionKind::Open);
        self.wp4.store_notes.remove(&store);
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let st = store.clone();
            rpc.call::<_, ActionResult>(
                METHOD_SHELL_SHOW_STORE,
                &json!({ "store": store }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.store_busy.remove(&st);
                        match res {
                            Ok(reply) if !reply.ok => {
                                s.wp4.store_notes.insert(
                                    st,
                                    StoreNote {
                                        text: reply.message.unwrap_or_else(|| {
                                            format!("Exo couldn’t open {display_name}. Try again.")
                                        }),
                                        error: true,
                                    },
                                );
                            }
                            Err(err) => {
                                eprintln!("exo-ui: open store {st} failed: {err}");
                                s.wp4.store_notes.insert(
                                    st,
                                    StoreNote {
                                        text: format!(
                                            "Exo couldn’t open {display_name}. Try again."
                                        ),
                                        error: true,
                                    },
                                );
                            }
                            Ok(_) => {}
                        }
                    });
                },
            );
            return;
        }
        self.wp4.store_busy.remove(&store);
    }

    pub fn wp4_load_store_accounts(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, StoreAccounts>(METHOD_ACCOUNTS_LIST, &json!({}), move |res| {
                if let Ok(accounts) = res {
                    handle.update(move |s, _| s.wp4.store_accounts = Some(accounts));
                }
            });
        }
    }

    pub fn wp4_run_store_account_action(
        &mut self,
        store: String,
        method: &'static str,
        params: Value,
        progress_line: Option<String>,
    ) {
        if self.wp4.account_busy_store.is_some() {
            return;
        }
        self.wp4.account_menu_store = None;
        self.wp4.account_menu_confirm_id = None;
        self.wp4.account_busy_store = Some(store.clone());
        self.wp4.account_error.remove(&store);
        if let Some(line) = progress_line {
            self.wp4.account_line.insert(store.clone(), line);
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let st = store.clone();
            rpc.call::<_, ActionResult>(method, &params, move |res| {
                handle.update(move |s, _| {
                    s.wp4.account_busy_store = None;
                    match res {
                        Ok(reply) if reply.ok => {
                            if let Some(msg) = reply.message {
                                s.wp4.account_line.insert(st.clone(), msg);
                            } else {
                                s.wp4.account_line.remove(&st);
                            }
                        }
                        Ok(reply) => {
                            s.wp4.account_line.remove(&st);
                            s.wp4.account_error.insert(
                                st.clone(),
                                reply.message.unwrap_or_else(|| {
                                    format!("Could not change the {st} account. Try again.")
                                }),
                            );
                        }
                        Err(err) => {
                            eprintln!(
                                "exo-ui: store account action {method} on {st} failed: {err}"
                            );
                            s.wp4.account_line.remove(&st);
                            s.wp4.account_error.insert(
                                st.clone(),
                                format!("Couldn’t change the {st} account. Try again."),
                            );
                        }
                    }
                    s.wp4_load_store_accounts();
                    s.wp4_load_stores_matrix();
                });
            });
            return;
        }
        let _ = (method, params);
        self.wp4.account_busy_store = None;
    }

    pub fn wp4_epic_remove_added(&mut self, key: String) {
        self.wp4.epic_confirm_remove = None;
        self.wp4.epic_removing_key = Some(key.clone());
        self.wp4.epic_remove_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let k = key.clone();
            rpc.call::<_, ActionResult>(
                METHOD_ACCOUNTS_EPIC_REMOVE,
                &json!({ "key": key }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.epic_removing_key = None;
                        match res {
                            Ok(r) if !r.ok => {
                                s.wp4.epic_remove_error = Some((
                                    k,
                                    r.message.unwrap_or_else(|| {
                                        "Could not remove that account. Try again.".into()
                                    }),
                                ));
                            }
                            Err(err) => {
                                eprintln!("exo-ui: remove epic account failed: {err}");
                                s.wp4.epic_remove_error =
                                    Some((k, "Couldn’t remove that account. Try again.".into()));
                            }
                            Ok(_) => {}
                        }
                        s.wp4_load_store_accounts();
                    });
                },
            );
            return;
        }
        self.wp4.epic_removing_key = None;
    }

    pub fn wp4_load_steam_account(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, SteamAccountReply>(METHOD_STEAM_ACCOUNT, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.wp4.steam_account = Some(res.unwrap_or_default());
                });
            });
        }
    }

    pub fn wp4_steam_begin_sign_in(&mut self) {
        self.wp4.account_menu_store = None;
        self.wp4.account_menu_confirm_id = None;
        self.wp4.steam_panel_open = true;
        self.wp4.steam_mode = SteamSignInMode::Qr;
        self.wp4.steam_step = None;
        self.wp4_steam_start_qr();
    }

    pub fn wp4_steam_close_panel(&mut self) {
        self.wp4.steam_panel_open = false;
        self.wp4.steam_step = None;
        self.wp4.steam_poll_at = None;
        self.wp4.steam_busy = false;
        self.wp4.steam_pass = TextEdit::new("").secure();
        self.wp4.steam_guard.clear();
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(METHOD_STEAM_SIGN_IN_CANCEL, &json!({}), |_| {});
        }
    }

    pub fn wp4_steam_switch_mode(&mut self, mode: SteamSignInMode) {
        self.wp4.steam_mode = mode;
        self.wp4.steam_step = None;
        self.wp4.steam_poll_at = None;
        match mode {
            SteamSignInMode::Password =>
            {
                #[cfg(windows)]
                if let Some(rpc) = self.rpc.clone() {
                    rpc.call_raw(METHOD_STEAM_SIGN_IN_CANCEL, &json!({}), |_| {});
                }
            }
            SteamSignInMode::Qr => self.wp4_steam_start_qr(),
        }
    }

    pub fn wp4_steam_start_qr(&mut self) {
        self.wp4.steam_busy = true;
        self.wp4.steam_step = None;
        self.wp4.steam_poll_at = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, SteamSignInStep>(METHOD_STEAM_SIGN_IN_QR, &json!({}), move |res| {
                handle.update(move |s, _| s.wp4_steam_settle(res));
            });
            return;
        }
        self.wp4.steam_busy = false;
    }

    pub fn wp4_steam_poll(&mut self) {
        if !self.wp4.steam_panel_open {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, SteamSignInStep>(METHOD_STEAM_SIGN_IN_POLL, &json!({}), move |res| {
                handle.update(move |s, _| s.wp4_steam_settle(res));
            });
        }
    }

    pub fn wp4_steam_submit_password(&mut self) {
        let account = self.wp4.steam_user.text.trim().to_string();
        let password = std::mem::take(&mut self.wp4.steam_pass.text);
        self.wp4.steam_pass.sync_invariants();
        if account.is_empty() || password.is_empty() || self.wp4.steam_busy {
            return;
        }
        self.wp4.steam_busy = true;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, SteamSignInStep>(
                METHOD_STEAM_SIGN_IN_PASSWORD,
                &json!({ "account": account, "password": password }),
                move |res| {
                    handle.update(move |s, _| s.wp4_steam_settle(res));
                },
            );
            return;
        }
        self.wp4.steam_busy = false;
    }

    pub fn wp4_steam_submit_guard(&mut self) {
        let code = self.wp4.steam_guard.value();
        self.wp4.steam_guard.clear();
        if code.is_empty() || self.wp4.steam_busy {
            return;
        }
        self.wp4.steam_busy = true;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, SteamSignInStep>(
                METHOD_STEAM_SIGN_IN_GUARD,
                &json!({ "code": code }),
                move |res| {
                    handle.update(move |s, _| s.wp4_steam_settle(res));
                },
            );
            return;
        }
        self.wp4.steam_busy = false;
    }

    pub fn wp4_steam_sign_out(&mut self) {
        self.wp4.account_menu_store = None;
        self.wp4.account_menu_confirm_id = None;
        self.wp4.account_busy_store = Some("steam".into());
        self.wp4
            .account_line
            .insert("steam".into(), "Exo signs out of the Steam library".into());
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(METHOD_STEAM_SIGN_OUT, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.wp4.account_busy_store = None;
                    s.wp4.account_line.remove("steam");
                    if let Err(err) = res {
                        eprintln!("exo-ui: steam sign out failed: {err}");
                        s.wp4.account_error.insert(
                            "steam".into(),
                            "Couldn’t sign out of the Steam library. Try again.".into(),
                        );
                    }
                    s.wp4_load_steam_account();
                });
            });
            return;
        }
        self.wp4.account_busy_store = None;
    }

    fn wp4_steam_settle(&mut self, res: Result<SteamSignInStep, exo_rpc::RpcError>) {
        self.wp4.steam_busy = false;
        match res {
            Ok(step) if step.state == "done" => {
                self.wp4.steam_panel_open = false;
                self.wp4.steam_step = None;
                self.wp4.steam_poll_at = None;
                self.wp4_load_steam_account();
                self.wp4_load_store_accounts();
                self.wp4_load_stores_matrix();
            }
            Ok(mut step) => {
                if step.state == "waiting" && step.challenge_url.is_none() {
                    step.challenge_url = self
                        .wp4
                        .steam_step
                        .as_ref()
                        .and_then(|prev| prev.challenge_url.clone());
                }
                if step.state == "waiting" || step.state == "approve" {
                    let interval = step.interval_seconds.unwrap_or(5).max(1) as f64;
                    self.wp4.steam_poll_at = Some(self.wp4_now_secs() + interval);
                } else {
                    self.wp4.steam_poll_at = None;
                }
                self.wp4.steam_step = Some(step);
            }
            Err(_) => {
                self.wp4.steam_poll_at = None;
                self.wp4.steam_step = Some(SteamSignInStep {
                    state: "failed".into(),
                    message: Some("Could not start the sign-in. Try again.".into()),
                    ..Default::default()
                });
            }
        }
    }

    pub fn wp4_steam_set_offline(&mut self, offline: bool) {
        if self.wp4.steam_offline_pending.is_some() {
            return;
        }
        self.wp4.steam_offline_pending = Some(offline);
        self.wp4.steam_offline_line = None;
        self.wp4.steam_offline_error = None;
        let fallback = if offline {
            "Could not turn on offline mode. Try again."
        } else {
            "Could not turn off offline mode. Try again."
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(
                METHOD_STEAM_SET_OFFLINE,
                &json!({ "offline": offline }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.steam_offline_pending = None;
                        match res {
                            Ok(reply) if reply.ok => {
                                s.wp4.steam_offline_line = reply.message;
                            }
                            Ok(reply) => {
                                s.wp4.steam_offline_line = None;
                                s.wp4.steam_offline_error =
                                    Some(reply.message.unwrap_or_else(|| fallback.into()));
                            }
                            Err(err) => {
                                eprintln!("exo-ui: steam offline toggle failed: {err}");
                                s.wp4.steam_offline_line = None;
                                s.wp4.steam_offline_error = Some(fallback.into());
                            }
                        }
                        s.wp4_load_store_accounts();
                        s.wp4_load_stores_matrix();
                    });
                },
            );
            return;
        }
        self.wp4.steam_offline_pending = None;
    }

    pub fn wp4_save_riot_id(&mut self, next: String) {
        if self.wp4.riot_busy {
            return;
        }
        self.wp4.riot_busy = true;
        self.wp4.riot_note = None;
        let mut map = Map::new();
        map.insert("riotId".into(), Value::String(next.clone()));
        self.wp4_save_settings_patch(map, move |s, res| {
            s.wp4.riot_busy = false;
            match res {
                Ok(()) => {
                    s.wp4.riot_editing = next.is_empty();
                    s.wp4.riot_draft = TextEdit::new(&next);
                    s.wp4_reload_settings();
                }
                Err(_) => {
                    s.wp4.riot_note = Some(StoreNote {
                        text: "Riot ID couldn’t be saved. Try again.".into(),
                        error: true,
                    });
                }
            }
        });
    }

    pub fn wp4_sync_riot_hours(&mut self) {
        if self.wp4.riot_hours_busy {
            return;
        }
        let riot_id = self.settings.riot_id.clone().unwrap_or_default();
        self.wp4.riot_hours_busy = true;
        self.wp4.riot_hours_note = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, RiotHoursRefresh>(
                METHOD_PLAYTIME_RIOT_REFRESH,
                &json!({ "riotId": riot_id }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.riot_hours_busy = false;
                        s.wp4_reload_settings();
                        match res {
                            Ok(reply) => {
                                let neutral = reply.unconfigured || reply.client_needed;
                                let text = reply.message.unwrap_or_else(|| {
                                    if reply.ok {
                                        "Riot hours synced.".into()
                                    } else {
                                        "Riot hours couldn’t sync. Try again.".into()
                                    }
                                });
                                s.wp4.riot_hours_note = Some(StoreNote {
                                    text,
                                    error: !reply.ok && !neutral,
                                });
                            }
                            Err(err) => {
                                eprintln!("exo-ui: riot hours sync failed: {err}");
                                s.wp4.riot_hours_note = Some(StoreNote {
                                    text: "Riot hours couldn’t sync. Try again.".into(),
                                    error: true,
                                });
                            }
                        }
                    });
                },
            );
            return;
        }
        let _ = riot_id;
        self.wp4.riot_hours_busy = false;
    }

    pub fn wp4_import_riot_export(&mut self) {
        if self.wp4.riot_hours_busy {
            return;
        }
        let riot_id = self.settings.riot_id.clone().unwrap_or_default();
        self.wp4.riot_hours_busy = true;
        self.wp4.riot_hours_note = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, RiotExportImport>(
                METHOD_PLAYTIME_IMPORT_RIOT_EXPORT,
                &json!({ "riotId": riot_id }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.riot_hours_busy = false;
                        match res {
                            Ok(reply) if reply.cancelled => {}
                            Ok(reply) => {
                                s.wp4_reload_settings();
                                let text = reply.message.unwrap_or_else(|| {
                                    if reply.ok {
                                        "Riot data export imported.".into()
                                    } else {
                                        "The Riot data export couldn’t be imported. Try again."
                                            .into()
                                    }
                                });
                                s.wp4.riot_hours_note = Some(StoreNote {
                                    text,
                                    error: !reply.ok,
                                });
                            }
                            Err(err) => {
                                eprintln!("exo-ui: riot export import failed: {err}");
                                s.wp4.riot_hours_note = Some(StoreNote {
                                    text: "The Riot data export couldn’t be imported. Try again."
                                        .into(),
                                    error: true,
                                });
                            }
                        }
                    });
                },
            );
            return;
        }
        let _ = riot_id;
        self.wp4.riot_hours_busy = false;
    }

    pub fn wp4_begin_riot_hours_edit(&mut self) {
        let base = self.settings.riot_baseline.as_ref();
        self.wp4.riot_val_input =
            TextEdit::new(format_baseline_hours(base.and_then(|b| b.valorant_minutes)));
        self.wp4.riot_lol_input =
            TextEdit::new(format_baseline_hours(base.and_then(|b| b.league_minutes)));
        self.wp4.riot_tft_input =
            TextEdit::new(format_baseline_hours(base.and_then(|b| b.tft_minutes)));
        self.wp4.riot_hours_note = None;
        self.wp4.riot_hours_editing = true;
    }

    pub fn wp4_save_riot_baseline(&mut self) {
        if self.wp4.riot_hours_busy {
            return;
        }
        let val = parse_hours_input(&self.wp4.riot_val_input.text);
        let lol = parse_hours_input(&self.wp4.riot_lol_input.text);
        let tft = parse_hours_input(&self.wp4.riot_tft_input.text);
        let (Ok(v), Ok(l), Ok(t)) = (val, lol, tft) else {
            self.wp4.riot_hours_note = Some(StoreNote {
                text: "Enter starting hours greater than zero.".into(),
                error: true,
            });
            return;
        };
        if v.is_none() && l.is_none() && t.is_none() {
            self.wp4.riot_hours_note = Some(StoreNote {
                text: "Enter starting hours greater than zero.".into(),
                error: true,
            });
            return;
        }
        let mut payload = Map::new();
        if let Some(ref id) = self.settings.riot_id
            && !id.trim().is_empty()
        {
            payload.insert("riotId".into(), Value::String(id.trim().to_string()));
        }
        if let Some(h) = v {
            payload.insert("valorantHours".into(), Value::from(h));
        }
        if let Some(h) = l {
            payload.insert("leagueHours".into(), Value::from(h));
        }
        if let Some(h) = t {
            payload.insert("tftHours".into(), Value::from(h));
        }
        self.wp4.riot_hours_busy = true;
        self.wp4.riot_hours_note = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, RiotBaselineReply>(
                METHOD_PLAYTIME_SET_RIOT_BASELINE,
                &Value::Object(payload),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.riot_hours_busy = false;
                        s.wp4_reload_settings();
                        match res {
                            Ok(reply) if reply.ok => {
                                s.wp4.riot_hours_editing = false;
                                s.wp4.riot_hours_note = Some(StoreNote {
                                    text: reply
                                        .message
                                        .unwrap_or_else(|| "Starting hours saved.".into()),
                                    error: false,
                                });
                            }
                            Ok(reply) => {
                                s.wp4.riot_hours_note = Some(StoreNote {
                                    text: reply.message.unwrap_or_else(|| {
                                        "Starting hours could not be saved. Try again.".into()
                                    }),
                                    error: true,
                                });
                            }
                            Err(err) => {
                                eprintln!("exo-ui: riot baseline save failed: {err}");
                                s.wp4.riot_hours_note = Some(StoreNote {
                                    text: "Starting hours couldn’t be saved. Try again.".into(),
                                    error: true,
                                });
                            }
                        }
                    });
                },
            );
            return;
        }
        self.wp4.riot_hours_busy = false;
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

    pub fn wp4_load_web_prefs(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, WebClientOptions>(METHOD_WEB_PREFERENCES_GET, &json!({}), move |res| {
                if let Ok(opts) = res {
                    handle.update(move |s, _| {
                        if let Some(ref svc) = opts.music_service {
                            s.media.music_service =
                                crate::media_state::MusicService::from_pref(Some(svc));
                        }
                        s.wp4.web_prefs = Some(opts);
                    });
                }
            });
        }
    }

    pub fn wp4_set_web_music_service(&mut self, service: &'static str) {
        if self.wp4.web_prefs_saving {
            return;
        }
        let previous = self.media.music_service;
        self.media.music_service = crate::media_state::MusicService::from_pref(Some(service));
        self.wp4.web_prefs_saving = true;
        self.wp4.web_prefs_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, WebClientOptions>(
                METHOD_WEB_PREFERENCES_SET,
                &json!({ "musicService": service }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.web_prefs_saving = false;
                        match res {
                            Ok(saved) => {
                                if let Some(ref svc) = saved.music_service {
                                    s.media.music_service =
                                        crate::media_state::MusicService::from_pref(Some(svc));
                                }
                                s.wp4.web_prefs = Some(saved);
                            }
                            Err(_) => {
                                s.media.music_service = previous;
                                s.wp4.web_prefs_error =
                                    Some("Exo couldn’t save the music service. Try again.".into());
                            }
                        }
                    });
                },
            );
            return;
        }
        self.wp4.web_prefs_saving = false;
    }

    pub fn wp4_set_web_notifications(&mut self, notifications: &'static str) {
        if self.wp4.web_prefs_saving {
            return;
        }
        self.wp4.web_prefs_saving = true;
        self.wp4.web_prefs_error = None;
        let next_wp = match self.wp4.web_prefs.as_mut() {
            Some(prefs) => {
                prefs.notifications = notifications.to_string();
                prefs.clone()
            }
            None => {
                let mut prefs = self.pc.web_preferences.clone().unwrap_or_default();
                prefs.notifications = notifications.to_string();
                self.wp4.web_prefs = Some(prefs.clone());
                prefs
            }
        };
        if let Some(ref mut pc_prefs) = self.pc.web_preferences {
            pc_prefs.notifications = notifications.to_string();
        } else {
            self.pc.web_preferences = Some(next_wp);
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, WebClientOptions>(
                METHOD_WEB_PREFERENCES_SET,
                &json!({ "notifications": notifications }),
                move |res| {
                    handle.update(move |s, _| {
                        s.wp4.web_prefs_saving = false;
                        match res {
                            Ok(saved) => {
                                s.pc.web_preferences = Some(saved.clone());
                                s.wp4.web_prefs = Some(saved);
                            }
                            Err(_) => {
                                s.wp4.web_prefs_error =
                                    Some("The change could not be saved. Try again.".into());
                            }
                        }
                    });
                },
            );
            return;
        }
        self.wp4.web_prefs_saving = false;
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
        self.notify_host_window_state();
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

    pub fn check_app_update(&mut self) {
        if self.status == HostStatus::Standalone {
            self.notice = Some("Exo Launcher is up to date.".into());
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            self.pc.checking_update = true;
            rpc.call::<_, UpdateCheckReply>(
                METHOD_APP_CHECK_UPDATE,
                &json!({ "manual": true }),
                move |res| {
                    handle.update(move |s, _| {
                        s.pc.checking_update = false;
                        match res {
                            Ok(reply) => {
                                s.notice = reply.message.clone();
                                s.pc.update_check = Some(reply);
                            }
                            Err(e) => {
                                eprintln!("exo-ui: app update check failed: {e}");
                                s.notice = Some("Could not check for updates. Try again.".into());
                            }
                        }
                    });
                },
            );
        }
    }

    pub fn install_app_update(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            self.pc.installing_update = true;
            rpc.call::<_, UpdateCheckReply>(METHOD_APP_INSTALL_UPDATE, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.pc.installing_update = false;
                    match res {
                        Ok(reply) => {
                            s.notice = reply.message.clone();
                            s.pc.update_check = Some(reply);
                        }
                        Err(e) => {
                            eprintln!("exo-ui: app update install failed: {e}");
                            s.notice = Some("The update failed. Try again.".into());
                        }
                    }
                });
            });
        }
    }

    pub fn set_bool_setting(&mut self, key: &str, value: bool) {
        match key {
            "startWithWindows" => self.settings.start_with_windows = value,
            "startMaximized" => self.settings.start_maximized = value,
            "showLibraryTools" => self.settings.show_library_tools = value,
            "pauseDownloadsWhilePlaying" => self.settings.pause_downloads_while_playing = value,
            "keepAwakeDownloads" => self.settings.keep_awake_downloads = value,
            "autoUpdateGames" => self.settings.auto_update_games = value,
            "achievementBanners" => self.settings.achievement_banners = value,
            "sendUsageData" => self.settings.send_usage_data = value,
            "sendCrashReports" => self.settings.send_crash_reports = value,
            "sendDiagnosticLogs" => self.settings.send_diagnostic_logs = value,
            "privacyChoiceMade" => self.settings.privacy_choice_made = value,
            _ => {}
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let mut map = Map::new();
            map.insert(key.to_string(), Value::Bool(value));
            rpc.call::<_, LauncherSettings>(METHOD_SETTINGS_SET, &Value::Object(map), move |res| {
                if let Ok(set) = res {
                    handle.update(move |s, _| s.settings = set);
                }
            });
        }
    }

    pub fn load_settings_room(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        if self.pc.update_check.is_none() && !self.pc.checking_update {
            self.check_app_update();
        }
        self.load_web_preferences();
    }

    pub fn load_web_preferences(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, WebClientOptions>(METHOD_WEB_PREFERENCES_GET, &json!({}), move |res| {
                if let Ok(opts) = res {
                    handle.update(move |s, _| {
                        let missing_svc = opts.music_service.is_none();
                        s.pc.web_preferences = Some(opts);
                        if missing_svc {
                            let svc = s.media.music_service.id();
                            s.save_web_preferences(json!({ "musicService": svc }));
                        }
                    });
                }
            });
        }
    }

    pub fn save_web_preferences(&mut self, patch: Value) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, WebClientOptions>(METHOD_WEB_PREFERENCES_SET, &patch, move |res| {
                handle.update(move |s, _| match res {
                    Ok(opts) => s.pc.web_preferences = Some(opts),
                    Err(_) => s.notice = Some("The change could not be saved. Try again.".into()),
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
        let hits = search_settings("obs");
        assert_eq!(hits[0].id, "ingame-obs");
        assert_eq!(hits[0].section, SettingsSection::InGame);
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
    fn riot_id_and_baseline_helpers_validate_properly() {
        assert!(is_valid_riot_id("TenZ#NA1"));
        assert!(!is_valid_riot_id("TenZ"));
        assert!(!is_valid_riot_id("TenZ#1"));
        assert_eq!(format_baseline_hours(Some(120.0)), "2");
        assert_eq!(format_baseline_hours(Some(90.0)), "1.5");
        assert!(parse_hours_input("0").is_err());
        assert_eq!(parse_hours_input(""), Ok(None));
        assert_eq!(parse_hours_input("12.5"), Ok(Some(12.5)));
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
}
