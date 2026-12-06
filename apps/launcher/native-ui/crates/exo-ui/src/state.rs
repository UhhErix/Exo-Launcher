use crate::boot::BootState;
use crate::discord_state::DiscordState;
use crate::downloads::DownloadsState;
use crate::events::EventRegistry;
use crate::gamepad::GamepadAction;
use crate::image_cache::{CacheRoom, ImageLruCache, bucket_dim, scale_bucket};
use crate::island::IslandState;
use crate::key_modal::KeyModalState;
use crate::media_state::MediaState;
use crate::notice::{NoticeActionSpec, NoticeOpenKind, NoticeRuntimeState};
use crate::palette::PaletteExtrasState;
use crate::pc_state::SettingsAndPcState;
use crate::setup::SetupFlow;
use crate::shell::ShellChromeState;
use crate::video_decoder::VideoFrameRouter;
use crate::whats_new::WhatsNewState;
use exo_kit::MOTION_IN;
use exo_rpc::types::COVER_CACHE_ORIGIN;
use exo_rpc::{
    ActionResult, AppUpdateStateEvent, ArtBase, AutopilotLive, AutopilotReportEvent,
    CaptureLiveState, CaptureSavedEvent, CaptureStatusReply, DiscordFriend, ExoAccountState,
    FrameGenRoute, Game, GameExtras, GameFrameGen, GameProperties, GameRunStateEvent, HostEvent,
    InstallProgress, InstallQueueEvent, KeyPreview, LaunchStatusEvent, LauncherSettings,
    LibraryPayload, METHOD_EXO_ACCOUNT_STATE, METHOD_GAME_CANCEL_INSTALL, METHOD_GAME_FRAME_GEN,
    METHOD_GAME_INSTALL, METHOD_GAME_LAUNCH, METHOD_GAME_OPEN_FOLDER, METHOD_GAME_PAUSE_INSTALL,
    METHOD_GAME_UPDATE, METHOD_LIBRARY_REFRESH, METHOD_SETTINGS_SET, METHOD_SHELL_BOOTSTRAP,
    METHOD_STORE_HOME, MusicPlayback, MusicVolumeEvent, ShellBootstrap, StoreArt,
    StoreChangedEvent, StoreGame, StoreHome, StoreOtherOffers, StoreShelf, StoreTile, remote_art,
};
use rune::{Image, ImageCache, ScrollPos, TextEdit, Tx, Waker};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(windows)]
use exo_rpc::{RequestId, RpcClient};

#[derive(Clone, Debug)]
pub enum RemoteImageStatus {
    Loaded(Image),
    Loading,
    Failed,
}

#[derive(Clone, Debug)]
pub enum LogoArt {
    Ready(Image),
    Pending,
    Missing,
}

#[cfg(test)]
pub(crate) type TestRemoteFetcher =
    Arc<dyn Fn(&str, &std::path::Path) -> Option<PathBuf> + Send + Sync>;

#[cfg(test)]
struct TestRemoteCompletion {
    url: String,
    inflight_key: String,
    key_owned: String,
    dim: f32,
    scale: f32,
    room: CacheRoom,
    fetched: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    Pointer,
    Gamepad,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Room {
    #[default]
    Library,
    Store,
    Discord,
    Music,
    Devices,
    ExoAi,
    Apps,
    Settings,
}

impl Room {
    pub const NAV_TABS: [Room; 7] = [
        Room::Library,
        Room::Store,
        Room::Discord,
        Room::Music,
        Room::Devices,
        Room::ExoAi,
        Room::Apps,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Room::Library => "Library",
            Room::Store => "Store",
            Room::Discord => "Discord",
            Room::Music => "Music",
            Room::Devices => "Devices",
            Room::ExoAi => "PC",
            Room::Apps => "Apps",
            Room::Settings => "Settings",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Room::Library => "nav-library",
            Room::Store => "nav-store",
            Room::Discord => "nav-discord",
            Room::Music => "nav-music",
            Room::Devices => "nav-devices",
            Room::ExoAi => "nav-exo-ai",
            Room::Apps => "nav-apps",
            Room::Settings => "nav-settings",
        }
    }

    pub const fn tab_index(self) -> usize {
        match self {
            Room::Library => 0,
            Room::Store => 1,
            Room::Discord => 2,
            Room::Music => 3,
            Room::Devices => 4,
            Room::ExoAi => 5,
            Room::Apps => 6,
            Room::Settings => 7,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryChip {
    Installed,
    NotInstalled,
    Update,
    PlayedLately,
    NotPlayed,
    FamilyShared,
    Store(String),
    Friends,
    Tag(String),
}

const PLAYED_LATELY_MS: i64 = 14 * 86_400_000;

pub fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn has_played(g: &Game) -> bool {
    g.playtime_minutes > 0 || g.last_played_utc.is_some()
}

impl LibraryChip {
    pub fn section(&self) -> &'static str {
        match self {
            Self::Store(_) => "Store",
            Self::Tag(tag) if is_genre(tag) => "Genre",
            Self::Tag(_) => "Mode",
            _ => "Show",
        }
    }

    /// Chips in one group stand in for each other; every group must match. Each genre or mode is its own group.
    fn group(&self) -> String {
        match self {
            Self::Installed | Self::NotInstalled => "install".into(),
            Self::PlayedLately => "recent".into(),
            Self::NotPlayed => "played".into(),
            Self::Update => "update".into(),
            Self::FamilyShared => "family".into(),
            Self::Store(_) => "store".into(),
            Self::Friends => "friends".into(),
            Self::Tag(tag) => format!("tag:{tag}"),
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::Installed => "installed".into(),
            Self::NotInstalled => "not-installed".into(),
            Self::Update => "update".into(),
            Self::PlayedLately => "played-lately".into(),
            Self::NotPlayed => "not-played".into(),
            Self::FamilyShared => "family-shared".into(),
            Self::Store(store) => format!("store-{store}"),
            Self::Friends => "friends".into(),
            Self::Tag(tag) => format!("tag-{tag}"),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Installed => "Installed".into(),
            Self::NotInstalled => "Not installed".into(),
            Self::Update => "Update ready".into(),
            Self::PlayedLately => "Played lately".into(),
            Self::NotPlayed => "Not played".into(),
            Self::FamilyShared => "Family shared".into(),
            Self::Store(store) => store_chip_label(store),
            Self::Friends => "Friends playing".into(),
            Self::Tag(tag) => tag_label(tag),
        }
    }

    fn matches(&self, g: &Game, now_ms: i64, playing: &HashSet<String>) -> bool {
        match self {
            Self::Friends => playing.contains(&g.id),
            Self::Tag(tag) => g.tags.iter().any(|t| t == tag),
            Self::Installed => g.installed,
            Self::NotInstalled => !g.installed,
            Self::Update => g.update_available,
            Self::PlayedLately => g
                .last_played_utc
                .as_deref()
                .and_then(parse_iso_utc_ms)
                .is_some_and(|t| now_ms - t < PLAYED_LATELY_MS),
            Self::NotPlayed => !has_played(g),
            Self::FamilyShared => g.family_shared,
            Self::Store(store) => g.store == *store,
        }
    }
}

fn store_chip_label(store: &str) -> String {
    match store {
        "steam" => "Steam".into(),
        "epic" => "Epic".into(),
        "gog" => "GOG".into(),
        "riot" => "Riot".into(),
        "xbox" => "Xbox".into(),
        "ea" => "EA".into(),
        "ubisoft" => "Ubisoft".into(),
        "battlenet" => "Battle.net".into(),
        "local" => "Local".into(),
        other => {
            let mut chars = other.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

pub fn chips_match(
    chips: &[LibraryChip],
    g: &Game,
    now_ms: i64,
    playing: &HashSet<String>,
) -> bool {
    chips.iter().all(|c| {
        chips
            .iter()
            .any(|o| o.group() == c.group() && o.matches(g, now_ms, playing))
    })
}

/// The genre and mode words Steam's tags reach the page as (ui/src/lib/librarySearch.ts LIBRARY_TAGS), in the Filter menu's order.
const LIBRARY_TAGS: [&str; 17] = [
    "action",
    "adventure",
    "rpg",
    "strategy",
    "simulation",
    "racing",
    "sports",
    "casual",
    "indie",
    "mmo",
    "free to play",
    "early access",
    "single-player",
    "multiplayer",
    "co-op",
    "local co-op",
    "controller",
];

/// Genres come before the first mode word; the Filter menu splits its Genre and Mode sections there.
fn is_genre(tag: &str) -> bool {
    LIBRARY_TAGS
        .iter()
        .take_while(|t| **t != "single-player")
        .any(|t| *t == tag)
}

fn tag_label(tag: &str) -> String {
    match tag {
        "rpg" => "RPG".into(),
        "mmo" => "MMO".into(),
        "co-op" => "Co-op".into(),
        "local co-op" => "Local co-op".into(),
        "single-player" => "Single-player".into(),
        "free to play" => "Free to play".into(),
        "early access" => "Early access".into(),
        other => {
            let mut chars = other.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

/// The key a title folds on (ui/src/lib/utils.ts titleIdentity): lower case, letters and digits only.
fn title_identity(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// A game a library search can name (ui/src/lib/library.ts isSearchableLibraryGame).
fn is_searchable(g: &Game) -> bool {
    !(g.is_add_portable || g.id == "local:add") && (g.installed || g.owned || g.can_install)
}

/// The library games a Discord friend is playing now (ui/src/lib/friendsPlaying.ts gamesFriendsPlay): an online
/// friend whose activity is Playing or Competing, matched to a game by its title or a part's.
#[allow(dead_code)]
pub fn friends_playing(games: &[Game], friends: &[DiscordFriend]) -> HashSet<String> {
    let mut ids = HashSet::new();
    for friend in friends {
        if friend.kind != "friend" || friend.status == "offline" {
            continue;
        }
        let (kind, name) = match &friend.rich {
            Some(rich) => (Some(rich.activity_type), rich.name.as_str()),
            None => (
                friend.activity_type,
                friend.activity.as_deref().unwrap_or(""),
            ),
        };
        if !matches!(kind, Some(0 | 5)) {
            continue;
        }
        let key = title_identity(name);
        if key.is_empty() {
            continue;
        }
        let found = games.iter().find(|g| {
            is_searchable(g)
                && (title_identity(&g.title) == key
                    || g.includes.iter().any(|p| {
                        p.title.as_deref().map(title_identity).as_deref() == Some(key.as_str())
                    }))
        });
        if let Some(game) = found {
            ids.insert(game.id.clone());
        }
    }
    ids
}

#[allow(dead_code)]
pub fn library_chip_options(games: &[Game], now_ms: i64) -> Vec<LibraryChip> {
    let show = [
        LibraryChip::Installed,
        LibraryChip::NotInstalled,
        LibraryChip::Update,
        LibraryChip::PlayedLately,
        LibraryChip::NotPlayed,
        LibraryChip::FamilyShared,
    ];
    let mut out: Vec<LibraryChip> = show
        .into_iter()
        .filter(|chip| {
            games
                .iter()
                .any(|g| chip.matches(g, now_ms, &HashSet::new()))
        })
        .collect();
    out.push(LibraryChip::Friends);
    let mut stores: Vec<String> = games
        .iter()
        .map(|g| g.store.clone())
        .filter(|s| !s.is_empty())
        .collect();
    stores.sort();
    stores.dedup();
    if stores.len() > 1 {
        out.extend(stores.into_iter().map(LibraryChip::Store));
    }
    out.extend(
        LIBRARY_TAGS
            .iter()
            .filter(|tag| games.iter().any(|g| g.tags.iter().any(|t| t == *tag)))
            .map(|tag| LibraryChip::Tag(tag.to_string())),
    );
    out
}

pub fn friends_playing_indices(
    games: &[Game],
    indices: &[usize],
    friends: &[DiscordFriend],
) -> HashSet<String> {
    let mut ids = HashSet::new();
    for friend in friends {
        if friend.kind != "friend" || friend.status == "offline" {
            continue;
        }
        let (kind, name) = match &friend.rich {
            Some(rich) => (Some(rich.activity_type), rich.name.as_str()),
            None => (
                friend.activity_type,
                friend.activity.as_deref().unwrap_or(""),
            ),
        };
        if !matches!(kind, Some(0 | 5)) {
            continue;
        }
        let key = title_identity(name);
        if key.is_empty() {
            continue;
        }
        let found = indices.iter().find_map(|&idx| {
            let g = &games[idx];
            (is_searchable(g)
                && (title_identity(&g.title) == key
                    || g.includes.iter().any(|p| {
                        p.title.as_deref().map(title_identity).as_deref() == Some(key.as_str())
                    })))
            .then_some(g)
        });
        if let Some(game) = found {
            ids.insert(game.id.clone());
        }
    }
    ids
}

fn library_chip_options_indices(
    games: &[Game],
    indices: &[usize],
    now_ms: i64,
) -> Vec<LibraryChip> {
    let show = [
        LibraryChip::Installed,
        LibraryChip::NotInstalled,
        LibraryChip::Update,
        LibraryChip::PlayedLately,
        LibraryChip::NotPlayed,
        LibraryChip::FamilyShared,
    ];
    let empty = HashSet::new();
    let mut out: Vec<LibraryChip> = show
        .into_iter()
        .filter(|chip| {
            indices
                .iter()
                .any(|&idx| chip.matches(&games[idx], now_ms, &empty))
        })
        .collect();
    out.push(LibraryChip::Friends);
    let mut stores: Vec<String> = Vec::new();
    for &idx in indices {
        let g = &games[idx];
        if !g.store.is_empty() {
            stores.push(g.store.clone());
        }
    }
    stores.sort();
    stores.dedup();
    if stores.len() > 1 {
        out.extend(stores.into_iter().map(LibraryChip::Store));
    }
    out.extend(
        LIBRARY_TAGS
            .iter()
            .filter(|tag| {
                indices
                    .iter()
                    .any(|&idx| games[idx].tags.iter().any(|t| t == *tag))
            })
            .map(|tag| LibraryChip::Tag(tag.to_string())),
    );
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibrarySort {
    #[default]
    LastLaunched,
    Installed,
    Playtime,
    Title,
    Size,
    Store,
}

impl LibrarySort {
    pub const ALL: [Self; 6] = [
        Self::Title,
        Self::Installed,
        Self::LastLaunched,
        Self::Playtime,
        Self::Size,
        Self::Store,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Installed => "installed",
            Self::LastLaunched => "last-launched",
            Self::Playtime => "playtime",
            Self::Size => "size",
            Self::Store => "store",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "installed" => Self::Installed,
            "playtime" => Self::Playtime,
            "title" | "name" => Self::Title,
            "size" => Self::Size,
            "store" => Self::Store,
            _ => Self::LastLaunched,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Title => "Name",
            Self::Installed => "Installed first",
            Self::LastLaunched => "Last launched",
            Self::Playtime => "Time played",
            Self::Size => "Size",
            Self::Store => "Store",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextMenuTarget {
    SearchCapsule,
    NavTab(Room),
    CaptureButton,
    SettingsButton,
    GameCard(String),
    FolderCard(String),
    DiscordStatusMenu,
    DiscordAudioQuick {
        input: bool,
    },
    DiscordDm {
        dm_id: String,
        user_id: Option<String>,
        name: String,
        username: Option<String>,
        unread: bool,
        muted: bool,
        group: bool,
    },
    DiscordChannel {
        guild_id: String,
        channel_id: String,
        name: String,
        kind: String,
        unread: bool,
        muted: bool,
        can_edit: bool,
        can_manage: bool,
    },
    DiscordCategory {
        guild_id: String,
        category_id: String,
        name: String,
    },
    DiscordServer {
        guild_id: String,
        name: String,
        muted: bool,
        owner: bool,
        icon: Option<String>,
    },
    DiscordMessage {
        channel_id: String,
        guild_id: Option<String>,
        message_id: String,
        author_id: String,
        author_name: String,
        content: String,
        mine: bool,
        pinned: bool,
    },
    DiscordMember {
        guild_id: Option<String>,
        user_id: String,
        name: String,
        username: Option<String>,
        in_voice: bool,
    },
    DiscordGoLiveMenu,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextMenuState {
    pub target: ContextMenuTarget,
    pub x: f32,
    pub y: f32,
    pub open_submenu: Option<usize>,
    pub anchor_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenDropdown {
    TextSize,
    FpsPosition,
    MusicService,
    LibrarySort,
    GameDisplayMode,
    GameLanguage,
    GameHdrMode,
    GameIntelFrameGen,
    GameBeta,
    GameFolder,
    GameAntiCheat,
    GameUpscalerStop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameGenPendingRisk {
    pub game_id: String,
    pub route_id: String,
    pub route_label: String,
    pub warning: String,
    pub anti_cheat: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostStatus {
    Standalone,
    Connecting,
    Connected,
    Error(String),
}

#[derive(Clone, Debug)]
pub enum PaletteTarget {
    Room(Room),
    SettingsSection(crate::pc_state::SettingsSection),
    PcSection(&'static str),
    OpenGame(String),
    AddGame,
    RefreshLibrary,
    ActivateKey,
    StartTour,
    CheckUpdates,
    MinimizeWindow,
    CloseWindow,
    ResumeSetup,
    ReportProblem,
    PlaySelected(String),
    InstallSelected(String),
    OpenDownloads,
    OpenWhatsNew,
    DiscordDm(String),
    DiscordServer(String),
    DiscordChannel {
        guild_id: String,
        channel_id: String,
    },
    MusicToggle,
    MusicNext,
    MusicPrevious,
    MusicOpen,
}

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub id: String,
    pub group: &'static str,
    pub title: String,
    pub detail: Option<String>,
    pub target: PaletteTarget,
}

pub const NOTICE_DURATION_SECS: f64 = 4.0;
pub const MAX_NOTICES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoticeTone {
    #[default]
    Neutral,
    Good,
    Bad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    DownloadNewerUpscalers,
}

#[derive(Clone, Debug)]
pub struct NoticeItem {
    pub id: u64,
    pub key_id: Option<String>,
    pub title: Option<String>,
    pub where_label: Option<String>,
    pub text: String,
    pub tone: NoticeTone,
    pub sticky: bool,
    pub lasting: bool,
    pub count: u32,
    pub progress: Option<Option<f32>>,
    pub action: Option<NoticeActionSpec>,
    pub on_open: Option<NoticeOpenKind>,
    pub avatar_url: Option<String>,
    pub avatar_initial: Option<String>,
    pub remaining_secs: f64,
    pub last_tick: Option<f64>,
    pub hovered: bool,
    pub dragging: bool,
    pub drag_x: f32,
    pub drag_prev_x: f32,
    pub drag_prev_t: f64,
    pub drag_vx: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MiniBarSlot {
    Inline,
    Medium,
    #[default]
    Compact,
    Hidden,
}

impl MiniBarSlot {
    pub fn from_width(w: f32) -> Self {
        if w >= 1880.0 {
            Self::Inline
        } else if w >= 1480.0 {
            Self::Medium
        } else if w >= 1180.0 {
            Self::Compact
        } else {
            Self::Hidden
        }
    }
}

const ART_SETTLE_POLL_SECS: f64 = 0.12;
const DECK_HOVER_HANDOFF_SECS: f64 = 0.12;
const CONTROLLER_COMMIT_INTERVAL: Duration = Duration::from_millis(33);
const LOGO_LIGHT_MAX: usize = 64;
const PRELOAD_COVER_CAP: usize = 60;
const LOGO_DARK_LUMA: f32 = 0.22;
const LOGO_DARK_SHARE: f32 = 0.85;
const LOGO_LIGHT_WIDTH: u32 = 640;
const MAX_MUSIC_HISTORY: usize = 64;
const MAX_MUSIC_QUEUE_HISTORY: usize = 200;
const MAX_MUSIC_MATCH_CACHE: usize = 200;
const MAX_DM_PROFILE_CACHE: usize = 64;
const MAX_PERSON_CACHE: usize = 128;
const MAX_APP_ICONS_ENTRIES: usize = 256;
const MAX_APP_ICONS_BYTES: usize = 4 << 20;
const MAX_DISCORD_CHANNELS_CACHED: usize = 12;
const MAX_DISCORD_MESSAGES_PER_CHANNEL: usize = 200;

#[derive(Clone, Debug)]
pub struct SnapshotFolderView {
    pub id: String,
    pub name: String,
    pub color: &'static str,
    pub sort: String,
    pub art: Option<String>,
    pub game_indices: Vec<usize>,
}

#[derive(Clone, Debug)]
pub enum SnapshotTile {
    Folder(SnapshotFolderView),
    Game(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LibrarySnapshotKey {
    revision: u64,
    games_len: usize,
    games_ptr: usize,
    games_hash: u64,
    sort: LibrarySort,
    show_tools: bool,
    show_hidden: bool,
    transfer_id: Option<String>,
    hidden_hash: u64,
    recent_hash: u64,
    folders_hash: u64,
    search_hash: u64,
    filters_hash: u64,
    friends_hash: u64,
    now_minute: i64,
}

#[derive(Clone, Debug)]
pub struct LibrarySnapshot {
    key: LibrarySnapshotKey,
    pub library_indices: Vec<usize>,
    pub playing_indices: Vec<usize>,
    pub hidden_indices: Vec<usize>,
    pub all_tiles: Vec<SnapshotTile>,
    pub home_deck_indices: Vec<usize>,
    pub view_heading: &'static str,
    pub view_tiles: Vec<SnapshotTile>,
    pub view_note: Option<&'static str>,
    pub view_found_count: Option<usize>,
    pub parsed_query: crate::library_state::ParsedLibraryQuery,
    pub title_lower: Vec<String>,
    pub filtered_indices: Vec<usize>,
    pub title_sorted_indices: Vec<usize>,
    pub chip_options: Vec<LibraryChip>,
}

fn fnv1a_new() -> u64 {
    0xcbf29ce484222325
}

fn fnv1a_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn fnv1a_u64(h: u64, v: u64) -> u64 {
    fnv1a_bytes(h, &v.to_le_bytes())
}

fn fnv1a_str(h: u64, s: &str) -> u64 {
    let h = fnv1a_u64(h, s.len() as u64);
    fnv1a_bytes(h, s.as_bytes())
}

fn hash_games_fingerprint(games: &[Game]) -> u64 {
    let mut h = fnv1a_u64(fnv1a_new(), games.len() as u64);
    for g in games {
        h = fnv1a_str(h, &g.id);
        h = fnv1a_str(h, &g.title);
        h = fnv1a_str(h, &g.store);
        let flags = u64::from(g.installed)
            | (u64::from(g.owned) << 1)
            | (u64::from(g.is_running) << 2)
            | (u64::from(g.update_available) << 3)
            | (u64::from(g.family_shared) << 4)
            | (u64::from(g.is_add_portable) << 5);
        h = fnv1a_u64(h, flags);
        h = fnv1a_u64(h, g.playtime_minutes);
        h = fnv1a_u64(h, g.size_bytes.unwrap_or(0));
        if let Some(ref lp) = g.last_played_utc {
            h = fnv1a_str(h, lp);
        }
    }
    h
}

fn hash_str_slice(items: &[String]) -> u64 {
    let mut h = fnv1a_u64(fnv1a_new(), items.len() as u64);
    for s in items {
        h = fnv1a_str(h, s);
    }
    h
}

fn hash_folders(folders: &[exo_rpc::LibraryFolder]) -> u64 {
    let mut h = fnv1a_u64(fnv1a_new(), folders.len() as u64);
    for f in folders {
        h = fnv1a_str(h, &f.id);
        h = fnv1a_str(h, &f.name);
        if let Some(ref c) = f.color {
            h = fnv1a_str(h, c);
        }
        if let Some(ref s) = f.sort {
            h = fnv1a_str(h, s);
        }
        if let Some(ref a) = f.art {
            h = fnv1a_str(h, a);
        }
        h = fnv1a_u64(h, f.games.len() as u64);
        for gid in &f.games {
            h = fnv1a_str(h, gid);
        }
    }
    h
}

fn hash_chips(chips: &[LibraryChip]) -> u64 {
    let mut h = fnv1a_u64(fnv1a_new(), chips.len() as u64);
    for chip in chips {
        h = fnv1a_str(h, &chip.key());
    }
    h
}

fn hash_friends_playing(friends: &[DiscordFriend]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    friends.len().hash(&mut hasher);
    for f in friends {
        if f.kind != "friend" || f.status == "offline" {
            continue;
        }
        f.id.hash(&mut hasher);
        f.activity_type.hash(&mut hasher);
        f.activity.hash(&mut hasher);
        if let Some(ref rich) = f.rich {
            rich.activity_type.hash(&mut hasher);
            rich.name.hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn controller_state_significant_change(
    prev: &exo_rpc::ControllerStateEvent,
    next: &exo_rpc::ControllerStateEvent,
) -> bool {
    prev.id != next.id
        || prev.extras != next.extras
        || prev.profile != next.profile
        || prev.stop_l != next.stop_l
        || prev.stop_r != next.stop_r
        || prev.battery != next.battery
        || prev.charging != next.charging
        || prev.lx.abs_diff(next.lx) >= 4
        || prev.ly.abs_diff(next.ly) >= 4
        || prev.rx.abs_diff(next.rx) >= 4
        || prev.ry.abs_diff(next.ry) >= 4
        || prev.l2.abs_diff(next.l2) >= 4
        || prev.r2.abs_diff(next.r2) >= 4
}

fn remote_url_fail_key(canonical: &str) -> String {
    format!("rem-url:{canonical}")
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn light_logo_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let small = if decoded.width() > LOGO_LIGHT_WIDTH {
        decoded.thumbnail(LOGO_LIGHT_WIDTH, u32::MAX)
    } else {
        decoded
    };
    let mut rgba = small.to_rgba8();
    let (w, h) = rgba.dimensions();
    let total = w.saturating_mul(h);
    let (mut solid, mut dark, mut transparent) = (0u32, 0u32, 0u32);
    for px in rgba.pixels() {
        if px[3] < 128 {
            transparent += 1;
            continue;
        }
        solid += 1;
        let luma = (0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32) / 255.0;
        if luma < LOGO_DARK_LUMA {
            dark += 1;
        }
    }
    if solid == 0
        || transparent.saturating_mul(10) < total
        || (dark as f32) < solid as f32 * LOGO_DARK_SHARE
    {
        return None;
    }
    for px in rgba.pixels_mut() {
        px[0] = 255;
        px[1] = 255;
        px[2] = 255;
    }
    Some((w, h, rgba.into_raw()))
}

pub struct AppState {
    pub room: Room,
    pub settings_open: bool,
    pub room_dir: f32,
    pub mini_bar_slot: MiniBarSlot,
    pub library_all_games: bool,
    pub library_search_open: bool,
    pub library_search: TextEdit,
    pub library_more_open: bool,
    pub library_add_open: bool,
    pub library_show_hidden: bool,
    pub capture_menu_open: bool,
    pub context_menu: Option<ContextMenuState>,
    pub open_dropdown: Option<OpenDropdown>,
    pub game_display_mode: String,
    pub deck_scroll: Rc<Cell<ScrollPos>>,
    pub deck_scroll_x: f32,
    pub store_shelf_scrolls: [Rc<Cell<ScrollPos>>; 4],
    pub store_shelf_x: [f32; 4],
    pub filters: Vec<LibraryChip>,
    pub library_filter_open: bool,
    pub lib: crate::library_state::LibraryExtraState,
    pub sort: LibrarySort,
    pub status: HostStatus,
    pub games: Vec<Game>,
    pub recent_ids: Vec<String>,
    pub selected_game_id: Option<String>,
    pub open_game_id: Option<String>,
    pub cover_flight_id: Option<String>,
    pub hovered_cover_key: Option<String>,
    pub game_extras: Option<GameExtras>,
    pub game_props: Option<GameProperties>,
    pub game_page: crate::game_actions::GamePageState,
    pub game_frame_gen: Option<GameFrameGen>,
    pub frame_gen_auto_tried: std::collections::HashSet<String>,
    pub frame_gen_busy: bool,
    pub frame_gen_pending_risk: Option<FrameGenPendingRisk>,
    pub frame_gen_error: Option<String>,
    pub props_open: bool,
    pub game_props_tab: usize,
    pub props_launch_opts: TextEdit,
    pub uninstall_confirm: bool,
    pub armed_confirm: Option<(String, f64)>,
    pub install_progress: Option<InstallProgress>,
    pub install_queue: Option<InstallQueueEvent>,
    pub app_update_state: String,
    pub key_modal_open: bool,
    pub key_input: TextEdit,
    pub key_preview: Option<KeyPreview>,
    pub key_submitting: bool,
    pub store_home: Option<StoreHome>,
    pub store_tab: usize,
    pub store_loading: bool,
    pub store_hero_index: usize,
    pub store_query: TextEdit,
    pub store_search_results: Option<Vec<StoreTile>>,
    pub store_game: Option<StoreGame>,
    pub store_offers: Option<StoreOtherOffers>,
    pub store_ext: crate::store_page::StoreExtraState,
    pub setup: SetupFlow,
    pub gamepad_connected: bool,
    pub input_mode: InputMode,
    pub settings: LauncherSettings,
    pub pc: SettingsAndPcState,
    pub wp4: crate::settings_state::SettingsUiState,
    pub media: MediaState,
    pub discord: DiscordState,
    pub art_base: ArtBase,
    pub notice: Option<String>,
    pub notices: VecDeque<NoticeItem>,
    next_notice_id: u64,
    notice_last_synced: Option<String>,
    clock_secs: f64,
    pub refreshing: bool,
    pub palette_open: bool,
    pub palette_needs_focus: bool,
    pub palette_query: TextEdit,
    pub palette_index: usize,
    pub visible_limit: usize,
    pub image_cache: Option<ImageCache>,
    pub remote_cache_dir: Option<PathBuf>,
    pub images: RefCell<ImageLruCache>,
    pub(crate) memory_sweep: crate::memory_reclaim::MemorySweep,
    last_scale_bucket: Cell<u8>,
    display_scale: Cell<f32>,
    art_settle_dirty: bool,
    last_art_commit: f64,
    pub room_left_at: HashMap<CacheRoom, f64>,
    pub discord_dirty_while_closed: bool,
    remote_inflight: RefCell<HashSet<String>>,
    remote_disk_ready: RefCell<HashSet<String>>,
    logo_tone_checked: RefCell<HashSet<String>>,
    pub(crate) startup_disk_art: Cell<bool>,
    pub any_game_running: bool,
    pub library_revision: u64,
    library_snapshot: RefCell<Option<Rc<LibrarySnapshot>>>,
    #[cfg(test)]
    pub library_snapshot_builds: Cell<usize>,
    #[cfg(test)]
    pub(crate) test_remote_fetcher: Option<TestRemoteFetcher>,
    #[cfg(test)]
    test_remote_completions: RefCell<VecDeque<TestRemoteCompletion>>,
    deck_hover_handoff: RefCell<Option<(String, f64)>>,
    tile_hover_lifts: RefCell<HashMap<String, rune::Live<[f32; 2]>>>,
    last_controller_commit: Option<Instant>,
    pub video_router: VideoFrameRouter,
    pub events: Rc<EventRegistry>,
    pub chrome: ShellChromeState,
    pub downloads: DownloadsState,
    pub island: IslandState,
    pub whats_new: WhatsNewState,
    pub boot: BootState,
    pub key_modal: KeyModalState,
    pub notice_runtime: NoticeRuntimeState,
    pub palette_extras: PaletteExtrasState,
    pub ui_discard_edit: TextEdit,
    pub ui_discard_canvas: rune::ImageCanvasState,
    pub web_host: Box<crate::web_host::LazyWebHostState>,
    #[cfg(windows)]
    pub rpc: Option<Arc<RpcClient>>,
    #[cfg(windows)]
    pub handle: Option<rune::AppHandle<AppState>>,
    #[cfg(windows)]
    inflight_requests: HashMap<&'static str, RequestId>,
    #[cfg(windows)]
    pub inflight_discord_channel: Option<String>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::with_demo_games()
    }
}

impl AppState {
    pub fn with_demo_games() -> Self {
        let games = demo_games();
        let selected_game_id = games.first().map(|g| g.id.clone());
        let mut s = Self {
            room: Room::Library,
            settings_open: false,
            room_dir: 1.0,
            mini_bar_slot: MiniBarSlot::Compact,
            library_all_games: false,
            library_search_open: false,
            library_search: TextEdit::default(),
            library_more_open: false,
            library_add_open: false,
            library_show_hidden: false,
            capture_menu_open: false,
            context_menu: None,
            open_dropdown: None,
            game_display_mode: "borderless".into(),
            deck_scroll: Rc::new(Cell::new(ScrollPos::default())),
            deck_scroll_x: 0.0,
            store_shelf_scrolls: std::array::from_fn(|_| Rc::new(Cell::new(ScrollPos::default()))),
            store_shelf_x: [0.0; 4],
            filters: Vec::new(),
            library_filter_open: false,
            lib: crate::library_state::LibraryExtraState::default(),
            sort: LibrarySort::LastLaunched,
            status: HostStatus::Standalone,
            games,
            recent_ids: vec![
                "demo:cyberpunk".into(),
                "demo:cs2".into(),
                "demo:elden".into(),
            ],
            selected_game_id,
            open_game_id: None,
            cover_flight_id: None,
            hovered_cover_key: None,
            game_extras: Some(GameExtras {
                ok: true,
                achievements_unlocked: Some(34),
                achievements_total: Some(57),
                drive_heat: None,
                message: None,
            }),
            game_props: Some(crate::game_actions::demo_game_properties()),
            game_page: crate::game_actions::GamePageState::demo(),
            game_frame_gen: Some(GameFrameGen {
                ok: true,
                best_route_id: "native_fsr".into(),
                selected_route_id: "native_fsr".into(),
                state: "native".into(),
                word: "Built into the game · FSR 3".into(),
                routes: vec![FrameGenRoute {
                    id: "native_fsr".into(),
                    tier: "native".into(),
                    kind: "native_fsr".into(),
                    label: "Built into the game (FSR 3)".into(),
                    status: "active".into(),
                    summary: "Built into the game · FSR 3".into(),
                    gpu_supported: true,
                    gpu_note: "Supported on this GPU.".into(),
                    anti_cheat_verdict: "safe".into(),
                    anti_cheat_note: "Safe: built into the game.".into(),
                    auto_enable: false,
                    latency_note: "Lowest latency: uses game motion vectors.".into(),
                    selectable: true,
                    active: true,
                    ..Default::default()
                }],
                ..Default::default()
            }),
            frame_gen_auto_tried: std::collections::HashSet::new(),
            frame_gen_busy: false,
            frame_gen_pending_risk: None,
            frame_gen_error: None,
            props_open: false,
            game_props_tab: 0,
            props_launch_opts: TextEdit::default(),
            uninstall_confirm: false,
            armed_confirm: None,
            install_progress: None,
            install_queue: None,
            app_update_state: "idle".into(),
            key_modal_open: false,
            key_input: TextEdit::default(),
            key_preview: None,
            key_submitting: false,
            store_home: Some(demo_store_home()),
            store_tab: 0,
            store_loading: false,
            store_hero_index: 0,
            store_query: TextEdit::default(),
            store_search_results: None,
            store_game: None,
            store_offers: None,
            store_ext: crate::store_page::StoreExtraState::default(),
            setup: SetupFlow::default(),
            gamepad_connected: false,
            input_mode: InputMode::Pointer,
            settings: LauncherSettings {
                start_with_windows: true,
                show_library_tools: true,
                pause_downloads_while_playing: true,
                keep_awake_downloads: true,
                achievement_banners: true,
                fps_counter: true,
                fps_counter_position: Some("right".into()),
                hdr_for_games: true,
                auto_update_upscalers: true,
                ..LauncherSettings::default()
            },
            pc: SettingsAndPcState::demo(),
            wp4: crate::settings_state::SettingsUiState::default(),
            media: MediaState::demo(),
            discord: DiscordState::demo(),
            art_base: ArtBase::default(),
            notice: None,
            notices: VecDeque::new(),
            next_notice_id: 1,
            notice_last_synced: None,
            clock_secs: 0.0,
            refreshing: false,
            palette_open: false,
            palette_needs_focus: false,
            palette_query: TextEdit::default(),
            palette_index: 0,
            visible_limit: 96,
            image_cache: None,
            remote_cache_dir: remote_art::default_cache_dir(),
            images: RefCell::new(ImageLruCache::default()),
            memory_sweep: crate::memory_reclaim::MemorySweep::new(),
            last_scale_bucket: Cell::new(0),
            display_scale: Cell::new(1.0),
            art_settle_dirty: false,
            last_art_commit: f64::NEG_INFINITY,
            room_left_at: HashMap::new(),
            discord_dirty_while_closed: false,
            remote_inflight: RefCell::new(HashSet::new()),
            remote_disk_ready: RefCell::new(HashSet::new()),
            logo_tone_checked: RefCell::new(HashSet::new()),
            startup_disk_art: Cell::new(false),
            any_game_running: false,
            library_revision: 1,
            library_snapshot: RefCell::new(None),
            #[cfg(test)]
            library_snapshot_builds: Cell::new(0),
            #[cfg(test)]
            test_remote_fetcher: None,
            #[cfg(test)]
            test_remote_completions: RefCell::new(VecDeque::new()),
            deck_hover_handoff: RefCell::new(None),
            tile_hover_lifts: RefCell::new(HashMap::new()),
            last_controller_commit: None,
            video_router: VideoFrameRouter::new(),
            events: Rc::new(EventRegistry::with_defaults()),
            chrome: ShellChromeState::default(),
            downloads: DownloadsState::default(),
            island: IslandState::default(),
            whats_new: WhatsNewState::default(),
            boot: BootState::default(),
            key_modal: KeyModalState::default(),
            notice_runtime: NoticeRuntimeState::default(),
            palette_extras: PaletteExtrasState::default(),
            ui_discard_edit: TextEdit::default(),
            ui_discard_canvas: rune::ImageCanvasState::new(1, 1),
            web_host: Box::default(),
            #[cfg(windows)]
            rpc: None,
            #[cfg(windows)]
            handle: None,
            #[cfg(windows)]
            inflight_requests: HashMap::new(),
            #[cfg(windows)]
            inflight_discord_channel: None,
        };
        crate::library_state::register_library_wp2_events(&mut s);
        crate::gpu_tuning::register_events(&mut s);
        crate::pc_hdr::register_events(&mut s);
        s.sync_any_game_running();
        s.selected_game_id = s.home_deck_games().first().map(|g| g.id.clone());
        s
    }

    pub fn for_host_pipe() -> Self {
        let mut s = Self {
            room: Room::Library,
            settings_open: false,
            room_dir: 1.0,
            mini_bar_slot: MiniBarSlot::Compact,
            library_all_games: false,
            library_search_open: false,
            library_search: TextEdit::default(),
            library_more_open: false,
            library_add_open: false,
            library_show_hidden: false,
            capture_menu_open: false,
            context_menu: None,
            open_dropdown: None,
            game_display_mode: "borderless".into(),
            deck_scroll: Rc::new(Cell::new(ScrollPos::default())),
            deck_scroll_x: 0.0,
            store_shelf_scrolls: std::array::from_fn(|_| Rc::new(Cell::new(ScrollPos::default()))),
            store_shelf_x: [0.0; 4],
            filters: Vec::new(),
            library_filter_open: false,
            lib: crate::library_state::LibraryExtraState::default(),
            sort: LibrarySort::LastLaunched,
            status: HostStatus::Connecting,
            games: Vec::new(),
            recent_ids: Vec::new(),
            selected_game_id: None,
            open_game_id: None,
            cover_flight_id: None,
            hovered_cover_key: None,
            game_extras: None,
            game_props: None,
            game_page: crate::game_actions::GamePageState::new(),
            game_frame_gen: None,
            frame_gen_auto_tried: std::collections::HashSet::new(),
            frame_gen_busy: false,
            frame_gen_pending_risk: None,
            frame_gen_error: None,
            props_open: false,
            game_props_tab: 0,
            props_launch_opts: TextEdit::default(),
            uninstall_confirm: false,
            armed_confirm: None,
            install_progress: None,
            install_queue: None,
            app_update_state: "idle".into(),
            key_modal_open: false,
            key_input: TextEdit::default(),
            key_preview: None,
            key_submitting: false,
            store_home: None,
            store_tab: 0,
            store_loading: false,
            store_hero_index: 0,
            store_query: TextEdit::default(),
            store_search_results: None,
            store_game: None,
            store_offers: None,
            store_ext: crate::store_page::StoreExtraState::default(),
            setup: SetupFlow::default(),
            gamepad_connected: false,
            input_mode: InputMode::Pointer,
            settings: LauncherSettings::default(),
            pc: SettingsAndPcState::empty_for_host(),
            wp4: crate::settings_state::SettingsUiState::default(),
            media: MediaState::empty_for_host(),
            discord: DiscordState::empty(),
            art_base: ArtBase::default(),
            notice: Some("Connecting to Exo host…".into()),
            notices: VecDeque::new(),
            next_notice_id: 1,
            notice_last_synced: Some("Connecting to Exo host…".into()),
            clock_secs: 0.0,
            refreshing: true,
            palette_open: false,
            palette_needs_focus: false,
            palette_query: TextEdit::default(),
            palette_index: 0,
            visible_limit: 96,
            image_cache: None,
            remote_cache_dir: remote_art::default_cache_dir(),
            images: RefCell::new(ImageLruCache::default()),
            memory_sweep: crate::memory_reclaim::MemorySweep::new(),
            last_scale_bucket: Cell::new(0),
            display_scale: Cell::new(1.0),
            art_settle_dirty: false,
            last_art_commit: f64::NEG_INFINITY,
            room_left_at: HashMap::new(),
            discord_dirty_while_closed: false,
            remote_inflight: RefCell::new(HashSet::new()),
            remote_disk_ready: RefCell::new(HashSet::new()),
            logo_tone_checked: RefCell::new(HashSet::new()),
            startup_disk_art: Cell::new(false),
            any_game_running: false,
            library_revision: 1,
            library_snapshot: RefCell::new(None),
            #[cfg(test)]
            library_snapshot_builds: Cell::new(0),
            #[cfg(test)]
            test_remote_fetcher: None,
            #[cfg(test)]
            test_remote_completions: RefCell::new(VecDeque::new()),
            deck_hover_handoff: RefCell::new(None),
            tile_hover_lifts: RefCell::new(HashMap::new()),
            last_controller_commit: None,
            video_router: VideoFrameRouter::new(),
            events: Rc::new(EventRegistry::with_defaults()),
            chrome: ShellChromeState::default(),
            downloads: DownloadsState::default(),
            island: IslandState::default(),
            whats_new: WhatsNewState::for_host_pipe(),
            boot: BootState::default(),
            key_modal: KeyModalState::default(),
            notice_runtime: NoticeRuntimeState::default(),
            palette_extras: PaletteExtrasState::default(),
            ui_discard_edit: TextEdit::default(),
            ui_discard_canvas: rune::ImageCanvasState::new(1, 1),
            web_host: Box::default(),
            #[cfg(windows)]
            rpc: None,
            #[cfg(windows)]
            handle: None,
            #[cfg(windows)]
            inflight_requests: HashMap::new(),
            #[cfg(windows)]
            inflight_discord_channel: None,
        };
        crate::library_state::register_library_wp2_events(&mut s);
        crate::gpu_tuning::register_events(&mut s);
        crate::pc_hdr::register_events(&mut s);
        s
    }

    pub fn clock_secs_now(&self) -> f64 {
        self.clock_secs
    }

    pub fn arm_confirm_key(&mut self, key: &str, tx: &mut Tx) {
        const ARMED_SECS: f64 = 4.0;
        let deadline = self.clock_secs + ARMED_SECS;
        self.armed_confirm = Some((key.to_string(), deadline));
        tx.wake_after(Duration::from_secs_f64(ARMED_SECS));
    }

    pub fn install_waker(&mut self, waker: Waker) {
        self.store_ext.waker = Some(waker.clone());
        self.web_host.set_waker(waker.clone());
        let budget = self.images.borrow().max_bytes();
        self.image_cache = Some(ImageCache::with_budget(waker, budget));
    }

    pub fn clock_now(&self) -> f64 {
        self.clock_secs
    }

    pub fn effective_scale(&self) -> f32 {
        self.display_scale.get().max(1.0)
    }

    pub fn sync_budget_for_scale(&self, scale: f32) {
        if scale.is_finite() && scale > self.display_scale.get() {
            self.display_scale.set(scale);
        }
        let bucket = scale_bucket(scale);
        if bucket > self.last_scale_bucket.get() {
            self.last_scale_bucket.set(bucket);
            let max_bytes = self.images.borrow_mut().set_budget_for_scale(scale);
            if let Some(ref ic) = self.image_cache {
                ic.set_budget(max_bytes);
            }
        }
    }

    pub fn cache_room_for(room: Room) -> CacheRoom {
        match room {
            Room::Library => CacheRoom::Library,
            Room::Store => CacheRoom::Store,
            Room::Discord => CacheRoom::Discord,
            Room::Music => CacheRoom::Music,
            Room::Devices | Room::ExoAi | Room::Apps => CacheRoom::Pc,
            Room::Settings => CacheRoom::Global,
        }
    }

    pub fn current_cache_room(&self) -> CacheRoom {
        Self::cache_room_for(self.room)
    }

    #[cfg(test)]
    pub fn cache_stats(&self) -> (usize, usize, usize, usize) {
        let mut images = self.images.borrow_mut();
        images.refresh_sizes_and_evict();
        let (retained_count, retained_bytes) = self
            .image_cache
            .as_ref()
            .map(|ic| (ic.retained_count(), ic.retained_bytes()))
            .unwrap_or((0, 0));
        (
            images.len(),
            images.total_bytes(),
            retained_count,
            retained_bytes,
        )
    }

    pub fn preload_visible_covers_sync(&self, scale: f32) {
        self.startup_disk_art.set(true);
        let mut images: Vec<Image> = Vec::new();
        if self.room == Room::Library
            && self.art_base.covers_dir.is_some()
            && !self.games.is_empty()
        {
            let mut seen: HashSet<&str> = HashSet::new();
            let mut preload_ids: Vec<&Game> = Vec::new();
            for g in self.filtered_games().into_iter().take(PRELOAD_COVER_CAP) {
                if seen.insert(g.id.as_str()) {
                    preload_ids.push(g);
                }
            }
            for g in self.games.iter().filter(|g| g.installed) {
                if preload_ids.len() >= PRELOAD_COVER_CAP {
                    break;
                }
                if seen.insert(g.id.as_str()) {
                    preload_ids.push(g);
                }
            }
            for folder in &self.settings.library_folders {
                for gid in folder.games.iter().take(4) {
                    if preload_ids.len() >= PRELOAD_COVER_CAP {
                        break;
                    }
                    if let Some(g) = self.games.iter().find(|g| g.id == *gid)
                        && seen.insert(g.id.as_str())
                    {
                        preload_ids.push(g);
                    }
                }
            }
            if let Some(sel) = self.open_game().or_else(|| self.selected_game()) {
                if let Some(img) = self.cover_image(sel, scale) {
                    images.push(img);
                }
                if let Some(img) = self.hero_image(sel, scale) {
                    images.push(img);
                }
                if let Some(img) = self.logo_image(sel, scale, CacheRoom::Library) {
                    images.push(img);
                }
            }
            for g in &preload_ids {
                let _ = self.cover_image(g, scale);
            }
            for img in &images {
                let _ = img.wait();
            }
        }
        if self.room == Room::Store {
            if let Some(ref home) = self.store_home {
                for (i, h) in home.hero.iter().take(6).enumerate() {
                    if i == 0 {
                        let logo = StoreArt::steam_url(&h.app_id, "logo");
                        if let Some(img) =
                            self.remote_image_in_room(&logo, 640.0, scale, CacheRoom::Store)
                        {
                            images.push(img);
                        }
                    }
                    if let Some(a) = h.art.as_ref() {
                        if i == 0
                            && let Some(u) = a.best_hero()
                            && let Some(img) =
                                self.remote_image_in_room(u, 1440.0, scale, CacheRoom::Store)
                        {
                            images.push(img);
                        }
                        if let Some(u) = a
                            .capsule
                            .as_deref()
                            .or(a.header.as_deref())
                            .or_else(|| a.best_hero())
                            && let Some(img) =
                                self.remote_image_in_room(u, 360.0, scale, CacheRoom::Store)
                        {
                            images.push(img);
                        }
                    }
                }
                for shelf in home.shelves.iter().take(2) {
                    for tile in shelf.items.iter().take(12) {
                        let u = tile
                            .art
                            .as_ref()
                            .and_then(|a| a.best_poster())
                            .map(ToString::to_string)
                            .unwrap_or_else(|| StoreArt::steam_url(&tile.app_id, "poster"));
                        if let Some(img) =
                            self.remote_image_in_room(&u, 360.0, scale, CacheRoom::Store)
                        {
                            images.push(img);
                        }
                    }
                }
            }
            for tile in self.store_ext.wishlist.iter().take(12) {
                let u = tile
                    .art
                    .as_ref()
                    .and_then(|a| a.best_poster())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| StoreArt::steam_url(&tile.app_id, "poster"));
                if let Some(img) = self.remote_image_in_room(&u, 360.0, scale, CacheRoom::Store) {
                    images.push(img);
                }
            }
            if let Some(ref hits) = self.store_search_results {
                for tile in hits.iter().take(12) {
                    let u = tile
                        .art
                        .as_ref()
                        .and_then(|a| a.best_poster())
                        .map(ToString::to_string)
                        .unwrap_or_else(|| StoreArt::steam_url(&tile.app_id, "poster"));
                    if let Some(img) = self.remote_image_in_room(&u, 360.0, scale, CacheRoom::Store)
                    {
                        images.push(img);
                    }
                }
            }
            if let Some(ref g) = self.store_game {
                let logo = StoreArt::steam_url(&g.app_id, "logo");
                if let Some(img) = self.remote_image_in_room(&logo, 640.0, scale, CacheRoom::Store)
                {
                    images.push(img);
                }
                for m in g.media.iter().take(4) {
                    if let Some(img) =
                        self.remote_image_in_room(&m.thumb, 1440.0, scale, CacheRoom::Store)
                    {
                        images.push(img);
                    }
                    if let Some(img) =
                        self.remote_image_in_room(&m.thumb, 320.0, scale, CacheRoom::Store)
                    {
                        images.push(img);
                    }
                }
                for (i, shot) in g.screenshots.iter().take(8).enumerate() {
                    if i == 0
                        && let Some(img) =
                            self.remote_image_in_room(shot, 1440.0, scale, CacheRoom::Store)
                    {
                        images.push(img);
                    }
                    let small = crate::store_media::thumb_of_screenshot(shot);
                    if let Some(img) =
                        self.remote_image_in_room(&small, 320.0, scale, CacheRoom::Store)
                    {
                        images.push(img);
                    }
                }
            }
        }
        if self.room == Room::Apps {
            for app_id in self.pc.app_icons.keys().take(48) {
                if let Some(img) = self.app_icon_image(app_id) {
                    images.push(img);
                }
            }
        }
        self.startup_disk_art.set(false);
        for img in images {
            let _ = img.wait();
        }
    }

    #[cfg(windows)]
    #[allow(dead_code)]
    pub fn call_host_quiet(&self, method: &str, params: serde_json::Value) {
        if let Some(ref rpc) = self.rpc {
            rpc.call_quiet(method, &params);
        }
    }

    #[cfg(windows)]
    pub fn call_host_async<R, F>(&self, method: &str, params: serde_json::Value, on_done: F)
    where
        R: exo_rpc::DeserializeOwned + Send + 'static,
        F: FnOnce(&mut AppState, Result<R, String>) + Send + 'static,
    {
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, R>(method, &params, move |res| {
                let mapped = res.map_err(|e| e.to_string());
                handle.update(move |s, _| on_done(s, mapped));
            });
        }
    }

    #[cfg(windows)]
    pub fn call_host_async_if<R, F>(&self, method: &str, params: serde_json::Value, on_done: F)
    where
        R: exo_rpc::DeserializeOwned + Send + 'static,
        F: FnOnce(&mut AppState, Result<R, String>) -> bool + Send + 'static,
    {
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, R>(method, &params, move |res| {
                let mapped = res.map_err(|e| e.to_string());
                handle.update_if(move |s, _| on_done(s, mapped));
            });
        }
    }

    #[cfg(windows)]
    pub fn cancel_inflight(&mut self, slot: &'static str) {
        if let Some(prev) = self.inflight_requests.remove(slot)
            && let Some(ref rpc) = self.rpc
        {
            rpc.cancel(&prev);
        }
    }

    #[cfg(windows)]
    pub fn call_host_replaceable<R, F>(
        &mut self,
        slot: &'static str,
        method: &str,
        params: serde_json::Value,
        on_done: F,
    ) where
        R: exo_rpc::DeserializeOwned + Send + 'static,
        F: FnOnce(&mut AppState, Result<R, String>) + Send + 'static,
    {
        self.call_host_replaceable_if(slot, method, params, move |s, res| {
            on_done(s, res);
            true
        });
    }

    #[cfg(windows)]
    pub fn call_host_replaceable_if<R, F>(
        &mut self,
        slot: &'static str,
        method: &str,
        params: serde_json::Value,
        on_done: F,
    ) where
        R: exo_rpc::DeserializeOwned + Send + 'static,
        F: FnOnce(&mut AppState, Result<R, String>) -> bool + Send + 'static,
    {
        self.cancel_inflight(slot);
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let slot_copy = slot;
            let req_id_cell = Arc::new(std::sync::Mutex::new(None::<RequestId>));
            let cell_for_cb = Arc::clone(&req_id_cell);
            let req_id = rpc.call::<_, R>(method, &params, move |res| {
                let expected = cell_for_cb.lock().ok().and_then(|g| g.clone());
                let mapped = res.map_err(|e| e.to_string());
                handle.update_if(move |s, _| {
                    if let Some(ref exp) = expected
                        && s.inflight_requests.get(slot_copy) != Some(exp)
                    {
                        return false;
                    }
                    s.inflight_requests.remove(slot_copy);
                    on_done(s, mapped)
                });
            });
            if let Ok(mut g) = req_id_cell.lock() {
                *g = Some(req_id.clone());
            }
            self.inflight_requests.insert(slot, req_id);
        }
    }

    pub fn notice_clock(&self) -> f64 {
        self.clock_secs
    }

    pub fn clock_secs(&self) -> f64 {
        self.clock_secs
    }

    #[cfg(test)]
    pub(crate) fn set_clock_secs(&mut self, now: f64) {
        self.clock_secs = now;
    }

    pub fn alloc_notice_id(&mut self) -> u64 {
        let id = self.next_notice_id;
        self.next_notice_id = self.next_notice_id.saturating_add(1);
        id
    }
    pub fn switch_room(&mut self, room: Room) {
        if room == Room::Settings {
            self.open_settings();
            return;
        }
        self.record_room_history(room);
        self.switch_room_without_history(room);
    }

    pub fn switch_room_without_history(&mut self, room: Room) {
        if room == Room::Settings {
            self.open_settings();
            return;
        }
        if self.settings_open {
            self.hide_settings();
        }
        self.pc.advice_for = None;
        let prev_room = self.room;
        let prev_cache_room = Self::cache_room_for(self.room);
        let next_cache_room = Self::cache_room_for(room);
        if prev_cache_room != next_cache_room {
            if prev_cache_room != CacheRoom::Global {
                self.room_left_at.insert(prev_cache_room, self.clock_secs);
            }
            self.room_left_at.remove(&next_cache_room);
            self.images
                .borrow_mut()
                .clear_failed_for_room(next_cache_room);
        }
        if room != self.room {
            self.room_dir = if room.tab_index() >= self.room.tab_index() {
                1.0
            } else {
                -1.0
            };
        }
        if room != self.room
            && self
                .web_host
                .active
                .as_ref()
                .is_some_and(|k| k.is_ephemeral_on_room_leave())
        {
            self.close_web_surface();
        }
        if self.room == Room::Devices && room != Room::Devices {
            if self.pc.mouse_panel_open {
                self.close_mouse_panel();
            }
            self.stop_controller_watch();
        }
        if self.room == Room::Discord && room != Room::Discord {
            self.pause_all_discord_gifs();
            if self.discord.signin.is_some() {
                self.cancel_discord_signin();
            }
            if self.discord.settings_ext.mic_test_active {
                self.set_discord_mic_test(false);
                self.set_discord_mic_monitor(false);
            }
        }
        if self.room == Room::Store && room != Room::Store {
            self.store_on_room_leave();
        }
        if self.room == Room::ExoAi && room != Room::ExoAi {
            self.notify_shaders_visibility(false);
        }
        self.room = room;
        self.open_game_id = None;
        self.props_open = false;
        self.disarm_confirm();
        self.pc.armed_confirm = None;
        self.capture_menu_open = false;
        self.library_more_open = false;
        self.library_add_open = false;
        self.lib.gifts_open = false;
        if room != Room::Library {
            self.exit_select_mode();
            self.close_folder_panel();
            self.lib.folder_sheet = None;
            self.lib.folder_cropper = None;
        }
        self.context_menu = None;
        self.open_dropdown = None;
        self.chrome.mini_volume_open = false;
        self.island.person_menu = None;
        if self.media.captures_open {
            self.close_captures();
        }
        match room {
            Room::Library => self.on_library_room_enter(),
            Room::Store => {
                if !self.store_loading {
                    self.load_store_home(false);
                }
                self.load_store_wishlist();
                self.store_on_room_enter();
            }
            Room::Discord => {
                if self.discord_dirty_while_closed {
                    self.discord_dirty_while_closed = false;
                    self.discord.loaded = false;
                }
                self.load_discord_room();
            }
            Room::Music => self.load_music_room(),
            Room::Settings => {}
            Room::Devices => self.load_pc_tab(crate::pc_state::PcTab::Devices),
            Room::ExoAi => self.load_pc_tab(crate::pc_state::PcTab::ExoAi),
            Room::Apps => self.load_pc_tab(crate::pc_state::PcTab::Apps),
        }
        self.on_room_switched(prev_room, room);
    }

    pub fn open_context_menu(&mut self, target: ContextMenuTarget, x: f32, y: f32) {
        self.open_context_menu_anchored(target, x, y, None);
    }

    pub fn open_context_menu_at_element(&mut self, target: ContextMenuTarget, key: &str) {
        self.open_context_menu_anchored(target, 0.0, 0.0, Some(key.to_string()));
    }

    fn open_context_menu_anchored(
        &mut self,
        target: ContextMenuTarget,
        x: f32,
        y: f32,
        anchor_key: Option<String>,
    ) {
        self.capture_menu_open = false;
        self.library_more_open = false;
        self.library_add_open = false;
        self.open_dropdown = None;
        self.discord.status_menu_open = matches!(target, ContextMenuTarget::DiscordStatusMenu);
        if let ContextMenuTarget::GameCard(ref gid) = target
            && self
                .games
                .iter()
                .any(|g| g.id == *gid && g.store == "riot" && g.installed && !g.is_running)
        {
            self.load_riot_accounts();
        }
        if let ContextMenuTarget::DiscordMember {
            ref user_id,
            guild_id: Some(ref gid),
            ..
        } = target
        {
            let uid = user_id.clone();
            let gid = gid.clone();
            self.fetch_discord_person(&gid, &uid);
        }
        self.context_menu = Some(ContextMenuState {
            target,
            x,
            y,
            open_submenu: None,
            anchor_key,
        });
    }

    pub fn close_context_menu(&mut self) {
        self.context_menu = None;
        self.discord.status_menu_open = false;
    }

    pub fn toggle_library_add(&mut self) {
        let next = !self.library_add_open;
        self.capture_menu_open = false;
        self.library_more_open = false;
        self.context_menu = None;
        self.open_dropdown = None;
        self.chrome.mini_volume_open = false;
        self.island.person_menu = None;
        self.library_add_open = next;
    }

    pub fn toggle_hide_game(&mut self, id: &str) {
        if let Some(pos) = self
            .settings
            .hidden_games
            .iter()
            .position(|g| g.eq_ignore_ascii_case(id))
        {
            self.settings.hidden_games.remove(pos);
            self.push_notice("Game unhidden", NoticeTone::Neutral);
        } else {
            self.settings.hidden_games.push(id.to_string());
            self.push_notice("Game hidden", NoticeTone::Neutral);
        }
        self.bump_library_revision();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let hidden = self.settings.hidden_games.clone();
            rpc.call::<_, LauncherSettings>(
                METHOD_SETTINGS_SET,
                &json!({ "hiddenGames": hidden }),
                move |res| {
                    if let Ok(set) = res {
                        handle.update(move |s, _| {
                            s.settings = set;
                            s.bump_library_revision();
                        });
                    }
                },
            );
        }
    }

    pub fn toggle_dropdown(&mut self, which: OpenDropdown) {
        self.capture_menu_open = false;
        self.library_more_open = false;
        self.library_add_open = false;
        self.context_menu = None;
        if self.open_dropdown == Some(which) {
            self.open_dropdown = None;
        } else {
            self.open_dropdown = Some(which);
        }
    }

    pub fn close_dropdown(&mut self) {
        self.open_dropdown = None;
    }

    pub fn set_text_size(&mut self, size: &str) {
        let normalized = match size {
            "small" | "large" => size,
            _ => "normal",
        };
        self.settings.text_size = Some(normalized.to_string());
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, LauncherSettings>(
                METHOD_SETTINGS_SET,
                &json!({ "textSize": normalized }),
                move |res| {
                    if let Ok(set) = res {
                        handle.update(move |s, _| s.settings = set);
                    }
                },
            );
        }
    }

    pub fn set_music_service(&mut self, id: &str) {
        let svc = crate::media_state::MusicService::from_pref(Some(id));
        self.media.music_service = svc;
        let svc_id = svc.id();
        self.settings
            .ui_prefs
            .insert("exo.musicWebService".into(), serde_json::json!(svc_id));
        if let Some(ref mut wp) = self.wp4.web_prefs {
            wp.music_service = Some(svc_id.to_string());
        }
        if let Some(ref mut pc_wp) = self.pc.web_preferences {
            pc_wp.music_service = Some(svc_id.to_string());
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, LauncherSettings>(
                METHOD_SETTINGS_SET,
                &json!({ "uiPrefs": { "exo.musicWebService": svc_id } }),
                move |res| {
                    if let Ok(set) = res {
                        handle.update(move |s, _| {
                            s.settings = set;
                            s.sync_music_service_from_settings();
                            let synced = s.media.music_service.id().to_string();
                            if let Some(ref mut wp) = s.wp4.web_prefs {
                                wp.music_service = Some(synced.clone());
                            }
                            if let Some(ref mut pc_wp) = s.pc.web_preferences {
                                pc_wp.music_service = Some(synced);
                            }
                        });
                    }
                },
            );
        }
    }

    pub fn now_secs(&self) -> f64 {
        self.clock_secs
    }

    pub fn open_settings(&mut self) {
        if self.settings_open {
            return;
        }
        if self.discord.settings_open {
            self.close_discord_settings_clean();
        }
        self.context_menu = None;
        self.open_dropdown = None;
        self.capture_menu_open = false;
        self.library_more_open = false;
        self.library_add_open = false;
        self.library_filter_open = false;
        self.pc.part_menu = None;
        self.chrome.mini_volume_open = false;
        self.island.person_menu = None;
        self.settings_open = true;
        self.load_settings_room();
        self.wp4_load_settings_all();
        self.on_settings_opened();
    }

    fn hide_settings(&mut self) {
        self.settings_open = false;
        self.open_dropdown = None;
        self.wp4.reveal = None;
        self.wp4.reveal_focus = None;
        self.dismiss_settings_dialog();
        self.wp4.download_hours_open = false;
        self.wp4.account_menu_store = None;
        self.wp4.account_menu_confirm_id = None;
        self.media.captures_ui.settings_open_choice = None;
        self.wp4_clear_typed_passwords();
        self.pc.settings_section = self.pc.settings_section.tab();
        self.pc.settings_query.text.clear();
        self.pc.settings_query.sync_invariants();
    }

    pub fn close_settings(&mut self) {
        if self.settings_open {
            self.hide_settings();
            self.track_room_telemetry(self.room);
        }
    }

    pub fn toggle_settings(&mut self) {
        if self.settings_open {
            self.close_settings();
        } else {
            self.pc.settings_section = match self.room {
                Room::Library => crate::pc_state::SettingsSection::Library,
                _ => crate::pc_state::SettingsSection::General,
            };
            self.open_settings();
        }
    }

    pub fn apply_library(&mut self, payload: LibraryPayload) {
        self.games = payload
            .games
            .into_iter()
            .filter(|g| !g.is_add_portable)
            .collect();
        self.recent_ids = payload.recent;
        if let Some(p) = payload.progress {
            self.install_progress = p.is_active.then_some(p);
        }
        self.sync_any_game_running();
        self.bump_library_revision();
        self.refreshing = false;
        self.status = HostStatus::Connected;
        if self
            .games
            .iter()
            .all(|g| Some(&g.id) != self.selected_game_id.as_ref())
        {
            self.selected_game_id = self
                .home_deck_games()
                .first()
                .map(|g| g.id.clone())
                .or_else(|| self.games.first().map(|g| g.id.clone()));
        }
        if self.notice.as_deref() == Some("Connecting to Exo host…") {
            self.notice = None;
        }
        if self.room == Room::Store && self.store_home.is_none() && !self.store_loading {
            self.load_store_home(false);
        }
        self.schedule_upscaler_startup_work();
    }

    pub fn apply_art_base(&mut self, base: ArtBase) {
        self.art_base = base;
        self.images.borrow_mut().clear();
        self.logo_tone_checked.borrow_mut().clear();
    }

    pub fn apply_settings(&mut self, settings: LauncherSettings) {
        let tour_seen = settings.onboarding_complete.unwrap_or(false)
            || settings
                .ui_prefs
                .get("tourSeen")
                .is_some_and(|v| v.as_bool().unwrap_or(false) || v.as_i64().unwrap_or(0) >= 1);
        let raw = settings
            .ui_prefs
            .get("setupProgress")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        self.settings = settings;
        if let Some(style) = self
            .settings
            .ui_prefs
            .get("exo.discordRoleStyle")
            .and_then(|v| v.as_str())
            && matches!(style, "username" | "dot" | "hidden")
        {
            self.discord.settings_ext.role_style = style.to_string();
        }
        if let Some(rm) = self
            .settings
            .ui_prefs
            .get("exo.discordReduceMotion")
            .and_then(|v| v.as_bool())
        {
            self.discord.settings_ext.reduce_motion = rm;
        }
        if let Some(mode) = self.settings.sort_mode.as_deref() {
            self.sort = LibrarySort::from_id(mode);
        }
        self.bump_library_revision();
        if !self.setup.loaded && self.status == HostStatus::Connected {
            self.setup.loaded = true;
            if raw.is_empty() && !tour_seen {
                self.setup = SetupFlow::first_run();
                self.setup_enter_stage();
            } else {
                self.setup.apply_pref(&raw);
            }
        }
    }

    pub fn bump_library_revision(&mut self) {
        self.library_revision = self.library_revision.wrapping_add(1);
        *self.library_snapshot.borrow_mut() = None;
    }

    pub fn sync_any_game_running(&mut self) -> bool {
        let running = self.games.iter().any(|g| g.is_running);
        self.any_game_running = running;
        running
    }

    pub fn schedule_deck_hover_handoff(&self, id: String, now: f64, tx: &mut Tx) {
        if self.selected_game_id.as_deref() == Some(id.as_str()) {
            *self.deck_hover_handoff.borrow_mut() = None;
            return;
        }
        let due = now + DECK_HOVER_HANDOFF_SECS;
        *self.deck_hover_handoff.borrow_mut() = Some((id, due));
        tx.wake_at(due);
    }

    pub fn cancel_deck_hover_handoff(&self, id: &str) {
        let mut slot = self.deck_hover_handoff.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|(pending_id, _)| pending_id == id)
        {
            *slot = None;
        }
    }

    pub fn clear_deck_hover_handoff(&self) {
        *self.deck_hover_handoff.borrow_mut() = None;
    }

    pub fn tile_hover_lift(&self, key: &str) -> rune::Live<[f32; 2]> {
        let mut map = self.tile_hover_lifts.borrow_mut();
        if let Some(existing) = map.get(key) {
            return existing.clone();
        }
        if map.len() >= 512 {
            map.clear();
        }
        let live = rune::Live::new([0.0, 0.0]);
        map.insert(key.to_string(), live.clone());
        live
    }

    pub fn tick_deck_hover_handoff(&mut self, now: f64, tx: &mut Tx) -> bool {
        let due_id = {
            let mut slot = self.deck_hover_handoff.borrow_mut();
            match slot.as_ref() {
                Some((_, due)) if now >= *due => slot.take().map(|(id, _)| id),
                Some((_, due)) => {
                    tx.wake_at(*due);
                    return false;
                }
                None => return false,
            }
        };
        let Some(id) = due_id else {
            return false;
        };
        if self.room != Room::Library
            || self.library_all_games
            || self.open_game_id.is_some()
            || self.selected_game_id.as_deref() == Some(id.as_str())
        {
            return false;
        }
        if !self.games.iter().any(|g| g.id == id) {
            return false;
        }
        if let Some(lift) = self.tile_hover_lifts.borrow().get(&format!("tile-{id}")) {
            lift.set([0.0, 0.0]);
        }
        self.selected_game_id = Some(id.clone());
        self.schedule_home_deck_extras(id);
        true
    }

    pub fn library_snapshot(&self) -> Rc<LibrarySnapshot> {
        let transfer_id = self
            .install_progress
            .as_ref()
            .filter(|p| p.is_active)
            .and_then(|p| p.game_id.as_deref());
        let show_tools = self.settings.show_library_tools;
        let recent: &[String] = if !self.recent_ids.is_empty() {
            &self.recent_ids
        } else {
            &self.settings.recent
        };
        let search_text = self.library_search.text.as_str();
        let need_friends_hint = self.filters.contains(&LibraryChip::Friends)
            || search_text.to_ascii_lowercase().contains("friend");
        let friends_hash = if need_friends_hint {
            hash_friends_playing(&self.discord.friends)
        } else {
            0
        };
        let now_ms = now_unix_ms();
        let key = LibrarySnapshotKey {
            revision: self.library_revision,
            games_len: self.games.len(),
            games_ptr: self.games.as_ptr() as usize,
            games_hash: hash_games_fingerprint(&self.games),
            sort: self.sort,
            show_tools,
            show_hidden: self.library_show_hidden,
            transfer_id: transfer_id.map(str::to_string),
            hidden_hash: hash_str_slice(&self.settings.hidden_games),
            recent_hash: hash_str_slice(recent),
            folders_hash: hash_folders(&self.settings.library_folders),
            search_hash: fnv1a_str(fnv1a_new(), search_text),
            filters_hash: hash_chips(&self.filters),
            friends_hash,
            now_minute: now_ms / 60_000,
        };
        if let Some(ref cached) = *self.library_snapshot.borrow()
            && cached.key == key
        {
            return Rc::clone(cached);
        }

        #[cfg(test)]
        self.library_snapshot_builds
            .set(self.library_snapshot_builds.get() + 1);

        let title_lower: Vec<String> = self.games.iter().map(|g| g.title.to_lowercase()).collect();
        let store_lower: Vec<String> = self.games.iter().map(|g| g.store.to_lowercase()).collect();
        let played_ms: Vec<i64> = self
            .games
            .iter()
            .map(|g| {
                g.last_played_utc
                    .as_deref()
                    .and_then(parse_iso_utc_ms)
                    .unwrap_or(0)
            })
            .collect();
        let mut recent_map: HashMap<String, usize> = HashMap::with_capacity(recent.len());
        for (i, r) in recent.iter().enumerate() {
            recent_map.entry(r.to_lowercase()).or_insert(i);
        }
        let recent_rank: Vec<usize> = self
            .games
            .iter()
            .map(|g| {
                recent_map
                    .get(&g.id.to_lowercase())
                    .copied()
                    .unwrap_or(9999)
            })
            .collect();
        let continue_recent_rank: Vec<usize> = self
            .games
            .iter()
            .map(|g| {
                recent_map
                    .get(&g.id.to_lowercase())
                    .copied()
                    .unwrap_or(usize::MAX)
            })
            .collect();

        let cmp_by_sort = |ia: usize, ib: usize, sort: LibrarySort, use_recent: bool| {
            let a = &self.games[ia];
            let b = &self.games[ib];
            let cmp_title = || {
                title_lower[ia]
                    .cmp(&title_lower[ib])
                    .then_with(|| a.title.cmp(&b.title))
            };
            match sort {
                LibrarySort::LastLaunched => {
                    let ra = if use_recent { recent_rank[ia] } else { 9999 };
                    let rb = if use_recent { recent_rank[ib] } else { 9999 };
                    played_ms[ib]
                        .cmp(&played_ms[ia])
                        .then_with(|| ra.cmp(&rb))
                        .then_with(cmp_title)
                }
                LibrarySort::Installed => b.installed.cmp(&a.installed).then_with(cmp_title),
                LibrarySort::Playtime => b
                    .playtime_minutes
                    .cmp(&a.playtime_minutes)
                    .then_with(cmp_title),
                LibrarySort::Title => cmp_title(),
                LibrarySort::Size => b
                    .size_bytes
                    .unwrap_or(0)
                    .cmp(&a.size_bytes.unwrap_or(0))
                    .then_with(cmp_title),
                LibrarySort::Store => store_lower[ia].cmp(&store_lower[ib]).then_with(cmp_title),
            }
        };

        let mut all_indices: Vec<usize> = (0..self.games.len())
            .filter(|&i| is_shelf_game(&self.games[i], transfer_id, show_tools))
            .collect();
        all_indices.sort_by(|&a, &b| cmp_by_sort(a, b, self.sort, true));

        let hidden_set: HashSet<String> = self
            .settings
            .hidden_games
            .iter()
            .map(|id| id.to_lowercase())
            .collect();
        let mut library_indices = Vec::with_capacity(all_indices.len());
        let mut hidden_indices = Vec::new();
        for idx in all_indices {
            if hidden_set.contains(&self.games[idx].id.to_lowercase()) {
                hidden_indices.push(idx);
            } else {
                library_indices.push(idx);
            }
        }

        let continue_rank = |idx: usize| -> u8 {
            let g = &self.games[idx];
            if g.is_running {
                0
            } else if crate::library_state::is_installing_game(g, transfer_id) {
                1
            } else if g.installed && (played_ms[idx] > 0 || continue_recent_rank[idx] != usize::MAX)
            {
                2
            } else if g.installed {
                3
            } else {
                4
            }
        };
        let cmp_continue = |&ia: &usize, &ib: &usize| {
            let a = &self.games[ia];
            let b = &self.games[ib];
            continue_rank(ia)
                .cmp(&continue_rank(ib))
                .then_with(|| played_ms[ib].cmp(&played_ms[ia]))
                .then_with(|| continue_recent_rank[ia].cmp(&continue_recent_rank[ib]))
                .then_with(|| b.playtime_minutes.cmp(&a.playtime_minutes))
                .then_with(|| title_lower[ia].cmp(&title_lower[ib]))
                .then_with(|| a.title.cmp(&b.title))
        };
        let mut playing_indices = library_indices.clone();
        if playing_indices.len() > crate::library_state::CONTINUE_MAX {
            playing_indices
                .select_nth_unstable_by(crate::library_state::CONTINUE_MAX, cmp_continue);
            playing_indices.truncate(crate::library_state::CONTINUE_MAX);
        }
        playing_indices.sort_by(cmp_continue);

        let all_tiles: Vec<SnapshotTile> = if self.settings.library_folders.is_empty() {
            library_indices
                .iter()
                .copied()
                .map(SnapshotTile::Game)
                .collect()
        } else {
            let by_id: HashMap<&str, usize> = library_indices
                .iter()
                .copied()
                .map(|i| (self.games[i].id.as_str(), i))
                .collect();
            let mut filed = vec![false; self.games.len()];
            let mut out =
                Vec::with_capacity(self.settings.library_folders.len() + library_indices.len());
            for folder in &self.settings.library_folders {
                let mut inside: Vec<usize> = folder
                    .games
                    .iter()
                    .filter_map(|id| by_id.get(id.as_str()).copied())
                    .collect();
                for &idx in &inside {
                    filed[idx] = true;
                }
                if inside.is_empty() {
                    continue;
                }
                let sort_key = folder.sort.clone().unwrap_or_else(|| "folder".into());
                if sort_key != "folder" {
                    let fsort = LibrarySort::from_id(&sort_key);
                    inside.sort_by(|&a, &b| cmp_by_sort(a, b, fsort, false));
                }
                out.push(SnapshotTile::Folder(SnapshotFolderView {
                    id: folder.id.clone(),
                    name: folder.name.clone(),
                    color: exo_kit::normalize_folder_color(folder.color.as_deref()),
                    sort: sort_key,
                    art: folder.art.clone(),
                    game_indices: inside,
                }));
            }
            for &idx in &library_indices {
                if !filed[idx] {
                    out.push(SnapshotTile::Game(idx));
                }
            }
            out
        };

        let mut title_sorted_indices: Vec<usize> = library_indices
            .iter()
            .chain(hidden_indices.iter())
            .copied()
            .filter(|&i| self.games[i].id != "local:add")
            .collect();
        title_sorted_indices.sort_by(|&a, &b| title_lower[a].cmp(&title_lower[b]));

        let parsed = crate::library_state::parse_library_query(search_text);
        let need_friends = self.filters.contains(&LibraryChip::Friends)
            || parsed.filters.contains(&LibraryChip::Friends);
        let playing_friends = if need_friends {
            friends_playing_indices(&self.games, &library_indices, &self.discord.friends)
        } else {
            HashSet::new()
        };

        let home_deck_indices: Vec<usize> = if !search_text.trim().is_empty() {
            library_indices
                .iter()
                .copied()
                .filter(|&i| {
                    crate::library_state::matches_parsed_query(
                        &self.games[i],
                        &parsed,
                        now_ms,
                        &playing_friends,
                    )
                })
                .collect()
        } else if !playing_indices.is_empty() {
            playing_indices.clone()
        } else {
            library_indices
                .iter()
                .copied()
                .take(crate::library_state::CONTINUE_MAX)
                .collect()
        };

        let (view_heading, view_tiles, view_note, view_found_count, parsed_query) =
            if self.library_show_hidden {
                let note = hidden_indices.is_empty().then_some("No hidden games");
                let tiles = hidden_indices
                    .iter()
                    .copied()
                    .map(SnapshotTile::Game)
                    .collect();
                (
                    "Hidden games",
                    tiles,
                    note,
                    None,
                    crate::library_state::ParsedLibraryQuery::default(),
                )
            } else if !self.filters.is_empty() || !parsed.is_empty() {
                let tiles: Vec<SnapshotTile> = library_indices
                    .iter()
                    .copied()
                    .filter(|&i| {
                        let g = &self.games[i];
                        chips_match(&self.filters, g, now_ms, &playing_friends)
                            && crate::library_state::matches_parsed_query(
                                g,
                                &parsed,
                                now_ms,
                                &playing_friends,
                            )
                    })
                    .map(SnapshotTile::Game)
                    .collect();
                let count = tiles.len();
                let note = (count == 0).then_some("No games match");
                ("Results", tiles, note, Some(count), parsed)
            } else {
                let note = (all_tiles.is_empty() && !hidden_indices.is_empty())
                    .then_some("All your games are hidden");
                (
                    "All games",
                    all_tiles.clone(),
                    note,
                    None,
                    crate::library_state::ParsedLibraryQuery::default(),
                )
            };

        let chip_options = library_chip_options_indices(&self.games, &library_indices, now_ms);

        let query_lower = search_text.trim().to_lowercase();
        let filtered_indices: Vec<usize> = if self.filters.is_empty() && query_lower.is_empty() {
            if self.library_show_hidden {
                hidden_indices.clone()
            } else {
                library_indices.clone()
            }
        } else {
            let base = if self.library_show_hidden {
                &hidden_indices
            } else {
                &library_indices
            };
            let has_filters = !self.filters.is_empty();
            let playing = if has_filters && self.filters.contains(&LibraryChip::Friends) {
                friends_playing_indices(&self.games, base, &self.discord.friends)
            } else {
                HashSet::new()
            };
            base.iter()
                .copied()
                .filter(|&idx| {
                    let g = &self.games[idx];
                    (!has_filters || chips_match(&self.filters, g, now_ms, &playing))
                        && (query_lower.is_empty() || title_lower[idx].contains(&query_lower))
                })
                .collect()
        };

        let snap = Rc::new(LibrarySnapshot {
            key,
            library_indices,
            playing_indices,
            hidden_indices,
            all_tiles,
            home_deck_indices,
            view_heading,
            view_tiles,
            view_note,
            view_found_count,
            parsed_query,
            title_lower,
            filtered_indices,
            title_sorted_indices,
            chip_options,
        });
        *self.library_snapshot.borrow_mut() = Some(Rc::clone(&snap));
        snap
    }

    pub fn text_scale(&self) -> f32 {
        match self.settings.text_size.as_deref() {
            Some("small") => 0.9,
            Some("large") => 1.14,
            _ => 1.0,
        }
    }

    pub fn filtered_games(&self) -> Vec<&Game> {
        let snap = self.library_snapshot();
        snap.filtered_indices
            .iter()
            .map(|&idx| &self.games[idx])
            .collect()
    }

    pub fn selected_game(&self) -> Option<&Game> {
        if let Some(id) = self.selected_game_id.as_deref()
            && let Some(found) = self.games.iter().find(|g| g.id == id)
        {
            return Some(found);
        }
        self.filtered_games().into_iter().next()
    }

    pub fn open_game(&self) -> Option<&Game> {
        let id = self.open_game_id.as_deref()?;
        self.games.iter().find(|g| g.id == id)
    }

    pub fn cover_image(&self, game: &Game, scale: f32) -> Option<Image> {
        self.cover_image_sized(game, 480.0, scale)
    }

    pub fn cover_image_sized(&self, game: &Game, max_dim: f32, scale: f32) -> Option<Image> {
        self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(max_dim);
        let mut waiting_remote = false;
        for cand in game.portrait_art_candidates() {
            if cand.url.starts_with(COVER_CACHE_ORIGIN) {
                let paths: Vec<PathBuf> = self
                    .art_base
                    .local_cover_path(&cand.url)
                    .into_iter()
                    .collect();
                let key = if (dim - 480.0).abs() < 0.5 {
                    format!("cov-url:{}", cand.url)
                } else {
                    format!("cov-url:{}@{dim:.0}", cand.url)
                };
                if let Some(ready) =
                    self.local_file_image(key, &paths, dim, scale, CacheRoom::Library)
                {
                    return Some(ready);
                }
            } else if cand.url.starts_with("https://") && !waiting_remote {
                if remote_art::parse_allowed_https(&cand.url).is_none() {
                    continue;
                }
                let canonical = remote_art::canonical_cache_key(&cand.url);
                let remote_key = format!("rem:{canonical}@{dim:.0}");
                let url_fail_key = remote_url_fail_key(&canonical);
                if self.images.borrow().is_failed(&remote_key)
                    || self.images.borrow().is_failed(&url_fail_key)
                {
                    continue;
                }
                if dim < 480.0 {
                    let larger_key = format!("rem:{canonical}@480");
                    if let Some(Some(existing)) = self
                        .images
                        .borrow_mut()
                        .get(&larger_key, self.image_cache.as_ref())
                        && existing.error().is_none()
                    {
                        return Some(existing);
                    }
                }
                if let Some(img) =
                    self.remote_image_in_room(&cand.url, dim, scale, CacheRoom::Library)
                    && img.error().is_none()
                {
                    return Some(img);
                }
                if self.images.borrow().is_failed(&remote_key)
                    || self.images.borrow().is_failed(&url_fail_key)
                {
                    continue;
                }
                waiting_remote = true;
            }
        }
        let san_key = if (dim - 480.0).abs() < 0.5 {
            format!("cov-san:{}#{}", game.id, game.art_revision.unwrap_or(0))
        } else {
            format!(
                "cov-san:{}#{}@{dim:.0}",
                game.id,
                game.art_revision.unwrap_or(0)
            )
        };
        if let Some(ok_img) = self.local_file_image(
            san_key,
            &self.art_base.sanitized_portrait_paths(game),
            dim,
            scale,
            CacheRoom::Library,
        ) {
            return Some(ok_img);
        }
        if waiting_remote {
            return None;
        }
        self.hero_image_direct(game, scale)
            .filter(|i| i.error().is_none())
    }

    pub fn remote_image_chain(
        &self,
        urls: &[&str],
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> Option<Image> {
        self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(max_dim);
        for &url in urls {
            if !url.starts_with("https://")
                || url.contains(".exo-launcher.local")
                || remote_art::parse_allowed_https(url).is_none()
            {
                continue;
            }
            let canonical = remote_art::canonical_cache_key(url);
            let key = format!("rem:{canonical}@{dim:.0}");
            let url_fail_key = remote_url_fail_key(&canonical);
            if self.images.borrow().is_failed(&key) || self.images.borrow().is_failed(&url_fail_key)
            {
                continue;
            }
            if let Some(img) = self.remote_image_in_room(url, dim, scale, room)
                && img.error().is_none()
            {
                return Some(img);
            }
            if self.images.borrow().is_failed(&key) || self.images.borrow().is_failed(&url_fail_key)
            {
                continue;
            }
            return None;
        }
        None
    }

    pub(crate) fn local_file_image(
        &self,
        key: String,
        paths: &[PathBuf],
        dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> Option<Image> {
        let cache = self.image_cache.as_ref()?;
        let mut images = self.images.borrow_mut();
        let mut stage = match images.get(&key, Some(cache)) {
            Some(Some(img)) if img.error().is_none() => return Some(img),
            Some(Some(_)) => images.stage(&key) + 1,
            Some(None) => return None,
            None => 0,
        };
        let check_exists = self.startup_disk_art.get() || paths.len() > 1;
        while let Some(path) = paths.get(stage) {
            if !check_exists || path.is_file() {
                let img = cache.file_capped(path, dim, scale);
                if img.error().is_none() {
                    images.insert_staged(key, Some(img.clone()), stage, room, dim, scale);
                    return Some(img);
                }
            }
            stage += 1;
        }
        images.insert_staged(key, None, stage, room, dim, scale);
        None
    }

    fn hero_image_direct(&self, game: &Game, scale: f32) -> Option<Image> {
        self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(1920.0);
        if let Some(ready) = self.local_file_image(
            format!("hero:{}#{}", game.id, game.art_revision.unwrap_or(0)),
            &self.art_base.hero_paths(game),
            dim,
            scale,
            CacheRoom::Library,
        ) {
            return Some(ready);
        }
        let steam_hero = game.steam_hero_url();
        let mut urls: Vec<&str> = Vec::with_capacity(2);
        if let Some(url) = game.hero_url.as_deref() {
            urls.push(url);
        }
        if let Some(url) = steam_hero.as_deref() {
            urls.push(url);
        }
        self.remote_image_chain(&urls, dim, scale, CacheRoom::Library)
    }

    pub fn hero_image(&self, game: &Game, scale: f32) -> Option<Image> {
        self.hero_image_direct(game, scale)
            .or_else(|| self.cover_image(game, scale))
    }

    pub fn game_art_urls(game: Option<&Game>, extra: Option<&str>, wide: bool) -> Vec<String> {
        let mut urls: Vec<String> = Vec::new();
        if let Some(g) = game {
            if wide {
                urls.extend(g.hero_url.clone());
                urls.extend(g.steam_hero_url());
            }
            urls.extend(g.cover_url.clone());
            urls.extend(g.steam_portrait_url());
        }
        urls.extend(extra.map(str::to_string));
        urls.dedup();
        urls
    }

    pub fn game_art_in(
        &self,
        game: Option<&Game>,
        extra: Option<&str>,
        wide: bool,
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> RemoteImageStatus {
        let owned = Self::game_art_urls(game, extra, wide);
        let has_local = game.is_some_and(|g| {
            (wide && !self.art_base.hero_paths(g).is_empty())
                || !self.art_base.sanitized_portrait_paths(g).is_empty()
        });
        if owned.is_empty() && !has_local {
            return RemoteImageStatus::Failed;
        }
        if self.image_cache.is_none() {
            return RemoteImageStatus::Loading;
        }
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(max_dim);
        if let Some(g) = game {
            let rev = g.art_revision.unwrap_or(0);
            let local = if wide {
                self.local_file_image(
                    format!("hero:{}#{rev}@{dim:.0}", g.id),
                    &self.art_base.hero_paths(g),
                    dim,
                    scale,
                    room,
                )
            } else {
                None
            };
            if let Some(img) = local.or_else(|| {
                self.local_file_image(
                    format!("cov-san:{}#{rev}@{dim:.0}", g.id),
                    &self.art_base.sanitized_portrait_paths(g),
                    dim,
                    scale,
                    room,
                )
            }) {
                return RemoteImageStatus::Loaded(img);
            }
        }
        let urls: Vec<&str> = owned.iter().map(String::as_str).collect();
        if let Some(img) = self.remote_image_chain(&urls, max_dim, scale, room) {
            return RemoteImageStatus::Loaded(img);
        }
        let images = self.images.borrow();
        let settled = urls.iter().all(|url| {
            if !url.starts_with("https://")
                || url.contains(".exo-launcher.local")
                || remote_art::parse_allowed_https(url).is_none()
            {
                return true;
            }
            let canonical = remote_art::canonical_cache_key(url);
            images.is_failed(&format!("rem:{canonical}@{dim:.0}"))
                || images.is_failed(&remote_url_fail_key(&canonical))
        });
        if settled {
            RemoteImageStatus::Failed
        } else {
            RemoteImageStatus::Loading
        }
    }

    pub fn logo_image(&self, game: &Game, scale: f32, room: CacheRoom) -> Option<Image> {
        let url = game.steam_logo_url()?;
        self.toned_logo(url, scale, room)
    }

    pub fn store_logo(&self, app_id: &str, scale: f32) -> LogoArt {
        let url = StoreArt::steam_url(app_id, "logo");
        if self.image_cache.is_none() {
            return LogoArt::Missing;
        }
        match self.remote_image_status_in_room(&url, 640.0, scale, CacheRoom::Store) {
            RemoteImageStatus::Loaded(img) if img.error().is_some() => LogoArt::Missing,
            RemoteImageStatus::Loaded(img)
                if img.is_ready() && img.size().is_some_and(|[w, h]| w > 0 && h > 0) =>
            {
                LogoArt::Ready(self.toned_logo(url, scale, CacheRoom::Store).unwrap_or(img))
            }
            RemoteImageStatus::Loaded(_) => LogoArt::Pending,
            RemoteImageStatus::Loading
                if self
                    .remote_inflight
                    .borrow()
                    .contains(&remote_art::canonical_cache_key(&url)) =>
            {
                LogoArt::Pending
            }
            _ => LogoArt::Missing,
        }
    }

    fn toned_logo(&self, url: String, scale: f32, room: CacheRoom) -> Option<Image> {
        let logo = self.remote_image_in_room(&url, 640.0, scale, room)?;
        let canonical = remote_art::canonical_cache_key(&url);
        let light_key = format!("logo-light:{canonical}");
        if let Some(Some(light)) = self
            .images
            .borrow_mut()
            .get(&light_key, self.image_cache.as_ref())
            && light.is_ready()
            && light.error().is_none()
        {
            return Some(light);
        }
        if !self.logo_tone_checked.borrow().contains(&canonical)
            && logo.is_ready()
            && logo.error().is_none()
        {
            self.check_logo_tone(url, canonical, scale, room);
        }
        Some(logo)
    }

    fn check_logo_tone(&self, url: String, canonical: String, scale: f32, room: CacheRoom) {
        let mut checked = self.logo_tone_checked.borrow_mut();
        if checked.len() >= LOGO_LIGHT_MAX {
            checked.clear();
        }
        checked.insert(canonical.clone());
        drop(checked);
        #[cfg(windows)]
        if let (Some(handle), Some(dir)) = (self.handle.clone(), self.remote_cache_dir.clone()) {
            let light_key = format!("logo-light:{canonical}");
            std::thread::Builder::new()
                .name("exo-logo-tone".into())
                .spawn(move || {
                    let path = remote_art::cache_path_for(&dir, &url);
                    let Some((w, h, rgba)) = std::fs::read(path)
                        .ok()
                        .and_then(|bytes| light_logo_rgba(&bytes))
                    else {
                        return;
                    };
                    handle.update_if(move |s, _| {
                        let Some(cache) = s.image_cache.as_ref() else {
                            return false;
                        };
                        let light = cache.rgba(w, h, rgba);
                        s.images
                            .borrow_mut()
                            .insert(light_key, Some(light), room, 640.0, scale);
                        room == CacheRoom::Global || s.current_cache_room() == room
                    });
                })
                .ok();
        }
        #[cfg(not(windows))]
        let _ = (url, canonical, scale, room);
    }

    pub fn device_image(&self, url: &str, scale: f32) -> Option<Image> {
        self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(720.0);
        let paths: Vec<PathBuf> = self.art_base.device_image_path(url).into_iter().collect();
        self.local_file_image(format!("dev:{url}"), &paths, dim, scale, CacheRoom::Pc)
    }

    pub fn app_icon_image(&self, app_id: &str) -> Option<Image> {
        let cache = self.image_cache.as_ref()?;
        let scale = self.effective_scale();
        let dim = bucket_dim(64.0);
        let key = format!("appicon:{app_id}");
        if let Some(existing) = self.images.borrow_mut().get(&key, Some(cache)) {
            return existing;
        }
        let data_url = self.pc.app_icons.get(app_id)?;
        let b64 = data_url.split_once("base64,").map(|(_, b)| b)?;
        let bytes = exo_rpc::base64::decode(b64)?;
        let loaded = Some(cache.load_capped(bytes, dim, scale));
        self.images
            .borrow_mut()
            .insert(key, loaded.clone(), CacheRoom::Pc, dim, scale);
        loaded
    }

    pub fn capture_thumb_image(&self, url: &str, scale: f32) -> Option<Image> {
        self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(320.0);
        self.local_file_image(
            format!("cap:{url}"),
            &self.art_base.capture_thumb_paths(url),
            dim,
            scale,
            CacheRoom::Global,
        )
    }

    pub fn capture_full_image(&self, url: &str, scale: f32) -> Option<Image> {
        self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(1280.0);
        let mut paths = self.art_base.capture_file_paths(url);
        for thumb in self.art_base.capture_thumb_paths(url) {
            if !paths.contains(&thumb) {
                paths.push(thumb);
            }
        }
        self.local_file_image(
            format!("cap-full:{url}"),
            &paths,
            dim,
            scale,
            CacheRoom::Global,
        )
    }

    pub fn remote_image_sized(&self, url: &str, max_dim: f32, scale: f32) -> Option<Image> {
        self.remote_image_in_room(url, max_dim, scale, self.current_cache_room())
    }

    pub fn remote_image_status(&self, url: &str, max_dim: f32, scale: f32) -> RemoteImageStatus {
        self.remote_image_status_in_room(url, max_dim, scale, self.current_cache_room())
    }

    pub fn remote_image_status_in_room(
        &self,
        url: &str,
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> RemoteImageStatus {
        if let Some(img) = self.remote_image_in_room(url, max_dim, scale, room) {
            return RemoteImageStatus::Loaded(img);
        }
        let Some(cache) = self.image_cache.as_ref() else {
            return RemoteImageStatus::Loading;
        };
        if remote_art::parse_allowed_https(url).is_none() {
            return RemoteImageStatus::Failed;
        }
        let dim = bucket_dim(max_dim);
        let canonical = remote_art::canonical_cache_key(url);
        if self.remote_inflight.borrow().contains(&canonical) {
            return RemoteImageStatus::Loading;
        }
        let cache_key = format!("rem:{canonical}@{dim:.0}");
        let url_fail_key = remote_url_fail_key(&canonical);
        if self.images.borrow().is_failed(&url_fail_key) {
            return RemoteImageStatus::Failed;
        }
        match self.images.borrow_mut().get(&cache_key, Some(cache)) {
            Some(Some(img)) if img.error().is_none() => RemoteImageStatus::Loaded(img),
            Some(_) => RemoteImageStatus::Failed,
            None => RemoteImageStatus::Loading,
        }
    }

    pub fn retry_remote_image(&mut self, url: &str, max_dim: f32) {
        let dim = bucket_dim(max_dim);
        let canonical = remote_art::canonical_cache_key(url);
        let cache_key = format!("rem:{canonical}@{dim:.0}");
        let url_fail_key = remote_url_fail_key(&canonical);
        {
            let mut images = self.images.borrow_mut();
            images.remove(&cache_key);
            images.remove(&url_fail_key);
        }
        self.remote_inflight.borrow_mut().remove(&canonical);
        self.remote_disk_ready.borrow_mut().remove(&canonical);
        if let Some(ref dir) = self.remote_cache_dir {
            let path = remote_art::cache_path_for(dir, url);
            if path.is_file() {
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    pub fn remote_image_in_room(
        &self,
        url: &str,
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> Option<Image> {
        let cache = self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(max_dim);
        let canonical = remote_art::canonical_cache_key(url);
        let cache_key = format!("rem:{canonical}@{dim:.0}");
        let url_fail_key = remote_url_fail_key(&canonical);
        let existing = self.images.borrow_mut().get(&cache_key, Some(cache));
        if let Some(existing) = existing {
            if let Some(ref img) = existing
                && img.error().is_some()
            {
                let mut images = self.images.borrow_mut();
                images.mark_failed(cache_key, room);
                images.mark_failed(url_fail_key, room);
                drop(images);
                self.remote_disk_ready.borrow_mut().remove(&canonical);
                if let Some(ref dir) = self.remote_cache_dir {
                    let path = remote_art::cache_path_for(dir, url);
                    if path.is_file() {
                        let _ = std::fs::remove_file(&path);
                    }
                }
                return None;
            }
            return existing;
        }
        if self.images.borrow().is_failed(&url_fail_key) {
            return None;
        }
        if self.images.borrow().is_hot_evicted(&cache_key) {
            return None;
        }
        let dir = self.remote_cache_dir.as_ref()?;
        remote_art::parse_allowed_https(url)?;
        if self.remote_disk_ready.borrow().contains(&canonical) {
            let path = remote_art::cache_path_for(dir, url);
            if path.is_file() {
                return self.land_remote_image(url, dim, scale, room, path);
            }
            self.remote_disk_ready.borrow_mut().remove(&canonical);
        }
        if self.startup_disk_art.get() {
            let path = remote_art::cache_path_for(dir, url);
            if path.is_file() {
                if remote_art::cached_file_is_valid_image(&path) {
                    return self.land_remote_image(url, dim, scale, room, path);
                }
                let _ = std::fs::remove_file(&path);
            }
        }
        #[cfg(test)]
        if let Some(fetcher) = self.test_remote_fetcher.as_ref().cloned() {
            let mut inflight = self.remote_inflight.borrow_mut();
            if inflight.len() < 16 && inflight.insert(canonical.clone()) {
                let fetched = fetcher(url, dir);
                self.test_remote_completions
                    .borrow_mut()
                    .push_back(TestRemoteCompletion {
                        url: url.to_string(),
                        inflight_key: canonical,
                        key_owned: cache_key,
                        dim,
                        scale,
                        room,
                        fetched,
                    });
            }
            return None;
        }
        #[cfg(windows)]
        if let Some(handle) = self.handle.clone() {
            let mut inflight = self.remote_inflight.borrow_mut();
            if inflight.len() < 16 && inflight.insert(canonical.clone()) {
                let url_owned = url.to_string();
                let inflight_key = canonical;
                let key_owned = cache_key;
                let dir_owned = dir.clone();
                std::thread::Builder::new()
                    .name("exo-art-fetch".into())
                    .spawn(move || {
                        let fetched = remote_art::fetch_cached_image(&url_owned, &dir_owned);
                        handle.update_if(move |s, _| {
                            s.finish_remote_image_fetch(
                                &url_owned,
                                &inflight_key,
                                key_owned,
                                dim,
                                scale,
                                room,
                                fetched,
                            )
                        });
                    })
                    .ok();
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_remote_image_fetch(
        &mut self,
        url: &str,
        inflight_key: &str,
        key_owned: String,
        dim: f32,
        scale: f32,
        room: CacheRoom,
        fetched: Option<PathBuf>,
    ) -> bool {
        self.remote_inflight.borrow_mut().remove(inflight_key);
        let room_active = room == CacheRoom::Global || self.current_cache_room() == room;
        if let Some(p) = fetched
            && self.image_cache.is_some()
        {
            if self.land_remote_image(url, dim, scale, room, p).is_some() {
                let mut ready = self.remote_disk_ready.borrow_mut();
                if ready.len() >= 2048 {
                    ready.clear();
                }
                ready.insert(inflight_key.to_string());
            }
            return room_active;
        }
        let url_fail_key = remote_url_fail_key(inflight_key);
        let mut images = self.images.borrow_mut();
        let newly_failed = images.mark_failed(key_owned, room);
        let newly_url_failed = images.mark_failed(url_fail_key, room);
        room_active && (newly_failed || newly_url_failed)
    }

    pub(crate) fn land_remote_image(
        &self,
        url: &str,
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
        path: PathBuf,
    ) -> Option<Image> {
        let cache = self.image_cache.as_ref()?;
        let dim = bucket_dim(max_dim);
        let canonical = remote_art::canonical_cache_key(url);
        let cache_key = format!("rem:{canonical}@{dim:.0}");
        let img = cache.file_capped(&path, dim, scale);
        if img.error().is_some() {
            let mut images = self.images.borrow_mut();
            images.mark_failed(cache_key, room);
            images.mark_failed(remote_url_fail_key(&canonical), room);
            drop(images);
            self.remote_disk_ready.borrow_mut().remove(&canonical);
            if self
                .remote_cache_dir
                .as_ref()
                .is_some_and(|dir| path.starts_with(dir))
            {
                let _ = std::fs::remove_file(&path);
            }
            return None;
        }
        self.images
            .borrow_mut()
            .insert(cache_key, Some(img.clone()), room, dim, scale);
        Some(img)
    }

    pub fn current_playback_art(&self, scale: f32) -> Option<Image> {
        if let Some(ref img) = self.media.current_art {
            return Some(img.clone());
        }
        let url = self
            .media
            .playback
            .as_ref()
            .and_then(|p| p.artwork_url.as_deref())
            .filter(|u| !u.is_empty())?;
        self.remote_image_in_room(url, 360.0, scale, CacheRoom::Global)
    }

    pub fn apply_music_playback(&mut self, pb: Option<MusicPlayback>) -> bool {
        let Some(mut next) = pb else {
            let had = self.media.playback.take().is_some();
            self.media.current_art_key = None;
            self.media.current_art = None;
            return had;
        };
        let inline_data = next.artwork_data_url.take();
        let allowed_url = next
            .artwork_url
            .as_deref()
            .filter(|u| !u.is_empty() && remote_art::parse_allowed_https(u).is_some())
            .map(remote_art::canonical_cache_key);
        let art_key = if let Some(ref u) = allowed_url {
            format!("url:{u}")
        } else if inline_data.as_deref().is_some_and(|d| !d.is_empty()) {
            format!("inline:{}|{}|{}", next.title, next.artist, next.album)
        } else {
            String::new()
        };
        let track_art_changed = self.media.current_art_key.as_deref() != Some(art_key.as_str());
        if track_art_changed {
            self.media.current_art_key = (!art_key.is_empty()).then_some(art_key);
            self.media.current_art = None;
            if allowed_url.is_none()
                && let Some(ref data_url) = inline_data
                && let Some(cache) = self.image_cache.as_ref()
                && let Some(b64) = data_url.split_once("base64,").map(|(_, b)| b)
                && let Some(bytes) = exo_rpc::base64::decode(b64)
            {
                let scale = self.effective_scale();
                self.media.current_art = Some(cache.load_capped(bytes, 360.0, scale));
            }
        }
        let redraw = match self.media.playback.as_ref() {
            None => true,
            Some(prev) => {
                let meta_changed = prev.provider != next.provider
                    || prev.source != next.source
                    || prev.status != next.status
                    || prev.title != next.title
                    || prev.artist != next.artist
                    || prev.album != next.album
                    || prev.duration_ms != next.duration_ms
                    || prev.can_play != next.can_play
                    || prev.can_pause != next.can_pause
                    || prev.can_next != next.can_next
                    || prev.can_prev != next.can_prev;
                let progress = |p: &MusicPlayback| match (p.position_ms, p.duration_ms) {
                    (Some(pos), Some(dur)) if dur > 0 => (pos as f32 / dur as f32).clamp(0.0, 1.0),
                    _ => 0.0,
                };
                if meta_changed || track_art_changed {
                    true
                } else if !next.is_playing() {
                    false
                } else if self.room == Room::Music {
                    let prev_sec = prev.position_ms.unwrap_or(0) / 1000;
                    let next_sec = next.position_ms.unwrap_or(0) / 1000;
                    let prev_bar = (progress(prev) * 300.0).round() as i32;
                    let next_bar = (progress(&next) * 300.0).round() as i32;
                    prev_sec != next_sec || prev_bar != next_bar
                } else {
                    let prev_bar = (progress(prev) * 164.0).round() as i32;
                    let next_bar = (progress(&next) * 164.0).round() as i32;
                    prev_bar != next_bar
                }
            }
        };
        self.media.playback = Some(next);
        redraw
    }

    pub fn apply_host_event_with_tx(&mut self, ev: HostEvent, tx: Option<&mut rune::Tx>) -> bool {
        if let HostEvent::ShadersEvent(se) = ev {
            return self.handle_shaders_event_with_tx(&se.name, &se.data, tx);
        }
        self.apply_host_event(ev)
    }

    pub fn apply_host_event(&mut self, ev: HostEvent) -> bool {
        let is_controller = matches!(ev, HostEvent::ControllerState(_));
        let prev_ctrl = if is_controller {
            Some((
                self.pc.controller_ui.live.clone(),
                self.pc.controller_ui.calibrate_dialog.swept_left.len(),
                self.pc.controller_ui.calibrate_dialog.swept_right.len(),
            ))
        } else {
            None
        };
        let registry = Rc::clone(&self.events);
        let redrew = registry.dispatch(self, ev);
        if is_controller {
            if !redrew {
                return false;
            }
            let (prev_live, prev_l, prev_r) = prev_ctrl.unwrap_or((None, 0, 0));
            let bins_grew = self.pc.controller_ui.calibrate_dialog.swept_left.len() != prev_l
                || self.pc.controller_ui.calibrate_dialog.swept_right.len() != prev_r;
            let significant = bins_grew
                || match (prev_live.as_ref(), self.pc.controller_ui.live.as_ref()) {
                    (Some(a), Some(b)) => controller_state_significant_change(a, b),
                    _ => true,
                };
            let due = self
                .last_controller_commit
                .is_none_or(|t| t.elapsed() >= CONTROLLER_COMMIT_INTERVAL);
            if significant || due {
                self.last_controller_commit = Some(Instant::now());
                return true;
            }
            return false;
        }
        self.enforce_cache_bounds();
        redrew
    }

    pub fn enforce_cache_bounds(&mut self) {
        if self.media.music_history.len() > MAX_MUSIC_HISTORY {
            let excess = self.media.music_history.len() - MAX_MUSIC_HISTORY;
            self.media.music_history.drain(..excess);
        }
        if self.media.music_queue_history.len() > MAX_MUSIC_QUEUE_HISTORY {
            let excess = self.media.music_queue_history.len() - MAX_MUSIC_QUEUE_HISTORY;
            self.media.music_queue_history.drain(..excess);
        }
        if self.media.music_match_cache.len() > MAX_MUSIC_MATCH_CACHE {
            let drop_count = self.media.music_match_cache.len() - MAX_MUSIC_MATCH_CACHE;
            let keys: Vec<String> = self
                .media
                .music_match_cache
                .keys()
                .take(drop_count)
                .cloned()
                .collect();
            for k in keys {
                self.media.music_match_cache.remove(&k);
            }
        }
        if self.discord.chat.dm_profile_cache.len() > MAX_DM_PROFILE_CACHE {
            let drop_count = self.discord.chat.dm_profile_cache.len() - MAX_DM_PROFILE_CACHE;
            let keys: Vec<String> = self
                .discord
                .chat
                .dm_profile_cache
                .keys()
                .take(drop_count)
                .cloned()
                .collect();
            for k in keys {
                self.discord.chat.dm_profile_cache.remove(&k);
            }
        }
        if self.discord.admin.person_cache.len() > MAX_PERSON_CACHE {
            let drop_count = self.discord.admin.person_cache.len() - MAX_PERSON_CACHE;
            let keys: Vec<(String, String)> = self
                .discord
                .admin
                .person_cache
                .keys()
                .take(drop_count)
                .cloned()
                .collect();
            for k in keys {
                self.discord.admin.person_cache.remove(&k);
            }
        }
        if !self.pc.app_icons.is_empty() {
            let mut total_bytes: usize = self.pc.app_icons.values().map(String::len).sum();
            while self.pc.app_icons.len() > MAX_APP_ICONS_ENTRIES
                || total_bytes > MAX_APP_ICONS_BYTES
            {
                let Some(key) = self.pc.app_icons.keys().next().cloned() else {
                    break;
                };
                if let Some(removed) = self.pc.app_icons.remove(&key) {
                    total_bytes = total_bytes.saturating_sub(removed.len());
                }
            }
        }
        for msgs in self.discord.chat.messages_by_channel.values_mut() {
            if msgs.len() > MAX_DISCORD_MESSAGES_PER_CHANNEL {
                let excess = msgs.len() - MAX_DISCORD_MESSAGES_PER_CHANNEL;
                msgs.drain(..excess);
            }
        }
        if self.discord.chat.messages_by_channel.len() > MAX_DISCORD_CHANNELS_CACHED {
            let active_ch = self.discord.active_channel_id.as_deref();
            let active_dm = self.discord.active_dm_id.as_deref();
            let evict_count =
                self.discord.chat.messages_by_channel.len() - MAX_DISCORD_CHANNELS_CACHED;
            let victims: Vec<String> = self
                .discord
                .chat
                .messages_by_channel
                .keys()
                .filter(|k| Some(k.as_str()) != active_ch && Some(k.as_str()) != active_dm)
                .take(evict_count)
                .cloned()
                .collect();
            for k in victims {
                self.discord.chat.messages_by_channel.remove(&k);
            }
        }
    }

    fn room_prune_ttl(room: CacheRoom, rest: bool) -> f64 {
        let base_ttl = if rest { 10.0 } else { 30.0 };
        match room {
            CacheRoom::Library => f64::INFINITY,
            CacheRoom::Store => base_ttl * 6.0,
            _ => base_ttl,
        }
    }

    pub fn prune_inactive_rooms(&mut self, now: f64, rest: bool) -> bool {
        let active = self.current_cache_room();
        let due: Vec<CacheRoom> = self
            .room_left_at
            .iter()
            .filter(|&(&room, &left_at)| {
                let ttl = Self::room_prune_ttl(room, rest);
                room != active && now - left_at >= ttl
            })
            .map(|(&room, _)| room)
            .collect();
        if due.is_empty() {
            return false;
        }
        let mut images = self.images.borrow_mut();
        for room in due {
            self.room_left_at.remove(&room);
            images.evict_room(room);
            match room {
                CacheRoom::Discord => {
                    self.discord.chat.messages_by_channel.clear();
                    self.discord.chat.pins.clear();
                    self.discord.chat.typing_by_channel.clear();
                    self.discord.chat.search_results.clear();
                    self.discord.chat.dm_profile_cache.clear();
                    self.discord.chat.apps.commands_by_channel.clear();
                    self.discord.chat.links.file_texts.clear();
                    self.discord.chat.links.guild_colors.clear();
                    self.discord.chat.links.guild_colors_requested.clear();
                    self.discord.profiles_by_user.clear();
                    self.discord.mutual_friends_by_user.clear();
                    self.discord.prefetched_urls.clear();
                    self.discord.admin.person_cache.clear();
                    self.discord.members_by_guild.clear();
                    self.discord.channels_by_guild.clear();
                    self.discord.loaded = false;
                    self.discord_dirty_while_closed = false;
                }
                CacheRoom::Music => {
                    self.media.music_page_data = None;
                    self.media.music_queue_data = None;
                    self.media.music_home_sections.clear();
                    self.media.music_recent.clear();
                    self.media.music_library.clear();
                }
                CacheRoom::Store => {
                    self.store_game = None;
                    self.store_offers = None;
                    self.store_search_results = None;
                    self.store_ext.game_loading = false;
                    self.store_ext.offers_loading = false;
                    self.store_ext.reviews_loading = false;
                    self.store_ext.search_pending = false;
                }
                CacheRoom::Pc => {
                    self.pc.app_icons.clear();
                }
                CacheRoom::Library | CacheRoom::Global => {}
            }
        }
        drop(images);
        if let Some(ref ic) = self.image_cache {
            ic.evict_all();
        }
        true
    }

    pub fn tick_art(&mut self, now: f64, tx: &mut Tx) -> bool {
        #[cfg(test)]
        let test_fetch_changed = {
            let completions: Vec<TestRemoteCompletion> = self
                .test_remote_completions
                .borrow_mut()
                .drain(..)
                .collect();
            let mut any_changed = false;
            for c in completions {
                if self.finish_remote_image_fetch(
                    &c.url,
                    &c.inflight_key,
                    c.key_owned,
                    c.dim,
                    c.scale,
                    c.room,
                    c.fetched,
                ) {
                    any_changed = true;
                }
            }
            any_changed
        };
        #[cfg(not(test))]
        let test_fetch_changed = false;
        let discord_changed = if self.room == Room::Discord {
            let media = self.tick_discord_media(now, tx);
            let shop = self.tick_discord_shop(now, tx);
            media || shop
        } else if self.discord.admin.has_active_shop_timers() {
            self.tick_discord_shop(now, tx)
        } else {
            false
        };
        let (settled, waiting) = self
            .images
            .borrow_mut()
            .settle_pending_for_room(self.current_cache_room());
        if settled {
            self.art_settle_dirty = true;
        }
        if self.art_settle_dirty {
            let cadence_ready = !waiting
                || now < self.last_art_commit
                || now - self.last_art_commit >= ART_SETTLE_POLL_SECS;
            if cadence_ready {
                self.art_settle_dirty = false;
                self.last_art_commit = now;
                if waiting {
                    tx.wake_at(now + ART_SETTLE_POLL_SECS);
                }
                return true;
            }
            tx.wake_at(self.last_art_commit + ART_SETTLE_POLL_SECS);
            return discord_changed || test_fetch_changed;
        }
        if waiting {
            tx.wake_at(now + ART_SETTLE_POLL_SECS);
        }
        discord_changed || test_fetch_changed
    }

    #[cfg(test)]
    pub fn wait_pending_art(&self) {
        self.images.borrow().wait_pending();
    }

    #[cfg(test)]
    pub fn art_is_settled(&self) -> bool {
        self.test_remote_completions.borrow().is_empty()
            && self.images.borrow().pending_len() == 0
            && !self.art_settle_dirty
    }

    pub fn tick_memory_sweep(&mut self, now: f64) {
        if self.memory_sweep.should_sweep_low_memory(now) {
            self.reclaim_memory_caches();
            self.memory_sweep.reclaim_process_memory();
        }
    }

    fn reclaim_memory_caches(&mut self) {
        self.prune_inactive_rooms(self.clock_secs, true);
        self.enforce_cache_bounds();
        self.discord
            .chat
            .typing_by_channel
            .retain(|_, (_, at)| at.elapsed() < Duration::from_secs(10));
        self.images.borrow_mut().refresh_sizes_and_evict();
        if let Some(ref ic) = self.image_cache {
            ic.evict_all();
        }
    }

    pub fn on_rest(&mut self, _tx: &mut Tx) -> bool {
        self.reclaim_memory_caches();
        self.memory_sweep.reclaim_process_memory();
        false
    }

    pub fn open_game_page_from(&mut self, id: &str, flight_id: Option<String>, tx: &mut Tx) {
        self.cover_flight_id = flight_id;
        tx.unclipped_flights();
        self.open_game_page(id);
    }

    pub fn open_game_page(&mut self, id: &str) {
        self.room = Room::Library;
        self.selected_game_id = Some(id.to_string());
        self.open_game_id = Some(id.to_string());
        self.props_open = false;
        self.frame_gen_busy = false;
        self.frame_gen_pending_risk = None;
        self.frame_gen_error = None;
        self.game_props_tab = 0;
        self.uninstall_confirm = false;
        self.armed_confirm = None;
        self.exit_select_mode();
        self.game_page.selected_variant_id = None;
        self.game_page.perf_sheet = None;
        if self.status != HostStatus::Standalone {
            self.game_frame_gen = None;
        }
        self.load_game_page_data(id);
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid3 = id.to_string();
            let h3 = handle.clone();
            rpc.call::<_, GameFrameGen>(
                METHOD_GAME_FRAME_GEN,
                &json!({ "id": gid3 }),
                move |res| {
                    let fg = res.unwrap_or_else(|_| GameFrameGen {
                        ok: false,
                        best_route_id: "unavailable".into(),
                        selected_route_id: "unavailable".into(),
                        state: "unread".into(),
                        word: "Could not check".into(),
                        bad: true,
                        ..Default::default()
                    });
                    h3.update_if(move |s, _| {
                        if s.open_game_id.as_deref() == Some(gid3.as_str()) {
                            s.game_frame_gen = Some(fg);
                            s.apply_best_frame_gen(&gid3);
                            return true;
                        }
                        false
                    });
                },
            );
        }
    }

    pub fn apply_best_frame_gen(&mut self, id: &str) {
        let Some(route) = self
            .game_frame_gen
            .as_ref()
            .and_then(crate::frame_gen_row::auto_route)
            .map(|r| r.id.clone())
        else {
            return;
        };
        if self.frame_gen_busy || !self.frame_gen_auto_tried.insert(format!("{id}:{route}")) {
            return;
        }
        self.set_game_frame_gen(id, &route);
    }

    pub fn request_game_frame_gen(&mut self, id: &str, route: &str) {
        if self.frame_gen_busy {
            return;
        }
        self.frame_gen_error = None;
        if route == "off" {
            self.frame_gen_pending_risk = None;
            self.set_game_frame_gen_with_risk(id, "off", false, None);
            return;
        }
        let chosen = self
            .game_frame_gen
            .as_ref()
            .and_then(|fg| fg.routes.iter().find(|r| r.id == route))
            .cloned();
        if let Some(target) = chosen
            && target.requires_risk_confirm
        {
            let game_title = self
                .games
                .iter()
                .find(|g| g.id == id)
                .map(|g| g.title.as_str())
                .filter(|t| !t.is_empty())
                .unwrap_or("This game");
            let ac = target
                .anti_cheat
                .as_deref()
                .filter(|a| !a.is_empty())
                .unwrap_or("anti-cheat");
            let route_label = crate::frame_gen_row::route_short_label(Some(&target));
            let warning = target
                .risk_warning
                .filter(|w| !w.is_empty())
                .unwrap_or_else(|| {
                    format!(
                        "{game_title} runs {ac}. It may object to modified files and your account could be actioned."
                    )
                });
            self.frame_gen_pending_risk = Some(FrameGenPendingRisk {
                game_id: id.to_string(),
                route_id: target.id,
                route_label,
                warning,
                anti_cheat: target.anti_cheat,
            });
            return;
        }
        self.frame_gen_pending_risk = None;
        self.set_game_frame_gen_with_risk(id, route, false, None);
    }

    pub fn confirm_game_frame_gen_risk(&mut self) {
        if self.frame_gen_busy {
            return;
        }
        let Some(pending) = self.frame_gen_pending_risk.take() else {
            return;
        };
        self.set_game_frame_gen_with_risk(
            &pending.game_id,
            &pending.route_id,
            true,
            pending.anti_cheat.as_deref(),
        );
    }

    pub fn cancel_game_frame_gen_risk(&mut self) {
        self.frame_gen_pending_risk = None;
        self.frame_gen_error = None;
    }

    pub fn set_game_frame_gen(&mut self, id: &str, route: &str) {
        self.set_game_frame_gen_with_risk(id, route, false, None);
    }

    pub fn set_game_frame_gen_with_risk(
        &mut self,
        id: &str,
        route: &str,
        accept_risk: bool,
        anti_cheat: Option<&str>,
    ) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            self.frame_gen_busy = true;
            self.frame_gen_error = None;
            let gid = id.to_string();
            let mut payload = json!({ "id": gid, "route": route });
            if accept_risk {
                payload["acceptRisk"] = json!(true);
                if let Some(ac) = anti_cheat.filter(|s| !s.is_empty()) {
                    payload["antiCheat"] = json!(ac);
                }
            }
            rpc.call::<_, GameFrameGen>(METHOD_GAME_FRAME_GEN, &payload, move |res| {
                handle.update_if(move |s, _| {
                    let was_busy = s.frame_gen_busy;
                    s.frame_gen_busy = false;
                    if s.open_game_id.as_deref() == Some(gid.as_str()) {
                        match res {
                            Ok(fg) => {
                                let ok = fg.ok;
                                let msg = fg.message.clone();
                                if !fg.routes.is_empty() {
                                    s.game_frame_gen = Some(fg);
                                }
                                s.frame_gen_error = if ok {
                                    None
                                } else {
                                    Some(msg.filter(|m| !m.is_empty()).unwrap_or_else(|| {
                                        "Could not change frame generation. Try again.".into()
                                    }))
                                };
                                return true;
                            }
                            Err(_) => {
                                s.frame_gen_error =
                                    Some("Could not change frame generation. Try again.".into());
                                return true;
                            }
                        }
                    }
                    was_busy
                });
            });
            return;
        }
        if let Some(ref mut fg) = self.game_frame_gen {
            if route == "off" {
                for rt in &mut fg.routes {
                    if rt.tier != "native" {
                        rt.active = false;
                        if rt.tier == "mod" {
                            rt.status = "off".into();
                        }
                    }
                }
                fg.selected_route_id = "off".into();
                fg.state = "off".into();
                fg.word = "Off".into();
                fg.good = false;
                fg.bad = false;
                return;
            }
            if accept_risk {
                for rt in &mut fg.routes {
                    if rt.requires_risk_confirm
                        && (anti_cheat.is_none() || rt.anti_cheat.as_deref() == anti_cheat)
                    {
                        rt.requires_risk_confirm = false;
                    }
                }
            }
            let mut next_state = None;
            let mut next_word = None;
            let mut next_good = false;
            for rt in &mut fg.routes {
                let matched = rt.id == route;
                rt.active = matched;
                if matched {
                    rt.status = "active".into();
                    next_state = Some(match rt.tier.as_str() {
                        "mod" => "on",
                        "driver" => "driver",
                        "external" => "external",
                        _ => "native",
                    });
                    next_word = Some(if rt.tier == "mod" {
                        rt.label.clone()
                    } else {
                        rt.summary.clone()
                    });
                    next_good = rt.tier == "mod" || rt.tier == "driver" || rt.tier == "external";
                } else if rt.tier == "mod" {
                    rt.status = "off".into();
                }
            }
            if let (Some(st), Some(word)) = (next_state, next_word) {
                fg.selected_route_id = route.to_string();
                fg.state = st.into();
                fg.word = word;
                fg.good = next_good;
                fg.bad = false;
            }
        }
    }

    pub fn close_game_page_tx(&mut self, tx: &mut Tx) {
        tx.unclipped_flights();
        self.close_game_page();
    }

    pub fn close_game_page(&mut self) {
        self.open_game_id = None;
        self.props_open = false;
        self.frame_gen_busy = false;
        self.frame_gen_pending_risk = None;
        self.frame_gen_error = None;
        self.uninstall_confirm = false;
        self.armed_confirm = None;
        self.game_page.pending_choice = None;
        self.game_page.selected_variant_id = None;
        self.game_page.perf_sheet = None;
        self.game_page.move_poll_due = None;
    }

    pub fn close_store_game_tx(&mut self, tx: &mut Tx) {
        tx.unclipped_flights();
        self.store_close_game_full();
        tx.scroll_to("room-store-scroll", 0.0, 0.0);
    }

    pub fn is_confirm_armed(&self, key: &str) -> bool {
        self.armed_confirm.as_ref().is_some_and(|(k, _)| k == key)
    }

    pub fn disarm_confirm(&mut self) -> bool {
        let was_armed = self.armed_confirm.take().is_some() || self.uninstall_confirm;
        self.uninstall_confirm = false;
        was_armed
    }

    #[cfg(test)]
    pub fn arm_or_confirm_game_uninstall(&mut self, id: &str, tx: &mut Tx) {
        const KEY: &str = "gp-uninstall";
        const ARMED_SECS: f64 = 4.0;
        if self.is_confirm_armed(KEY) {
            self.disarm_confirm();
            self.uninstall_game(id);
        } else {
            let deadline = self.clock_secs + ARMED_SECS;
            self.armed_confirm = Some((KEY.to_string(), deadline));
            self.uninstall_confirm = true;
            tx.wake_after(Duration::from_secs_f64(ARMED_SECS));
        }
    }

    pub fn deck_can_page(&self, total: usize) -> (bool, bool) {
        let pos = self.deck_scroll.get();
        let current = if pos.max[0] > 0.0 {
            pos.offset[0]
        } else {
            self.deck_scroll_x
        };
        let can_prev = current > 2.0;
        let can_next = if pos.max[0] > 0.0 {
            current + 2.0 < pos.max[0]
        } else {
            let approx_track = (total as f32 * 238.0 - 14.0).max(0.0);
            let approx_view = (1920.0_f32 - 64.0).max(320.0);
            approx_track > approx_view + 2.0 && current + 2.0 < approx_track - approx_view
        };
        (can_prev, can_next)
    }

    pub fn page_deck(&mut self, dir: f32, total: usize, tx: &mut Tx) {
        let pos = self.deck_scroll.get();
        let viewport = if pos.viewport[0] > 1.0 {
            pos.viewport[0]
        } else {
            (1920.0_f32 - 64.0).max(320.0)
        };
        let max_x = if pos.max[0] > 0.0 {
            pos.max[0]
        } else {
            ((total as f32 * 238.0 - 14.0) - viewport).max(0.0)
        };
        let current = if pos.max[0] > 0.0 {
            pos.offset[0]
        } else {
            self.deck_scroll_x
        };
        let step = (viewport * 0.8).max(320.0);
        let target = (current + dir * step).clamp(0.0, max_x);
        self.deck_scroll_x = target;
        if self.settings.reduce_motion {
            tx.scroll_to_instant("home-deck-track", target, 0.0);
        } else {
            tx.scroll_to_with("home-deck-track", target, 0.0, MOTION_IN);
        }
    }

    pub fn open_key_modal(&mut self, tx: &mut Tx) {
        self.key_modal_open = true;
        self.key_submitting = false;
        self.key_input.text.clear();
        self.key_input.sync_invariants();
        self.key_preview = None;
        self.reset_key_modal_fields();
        tx.focus("activate-key-input", false);
        self.preview_clipboard_key();
    }

    pub fn close_key_modal(&mut self) {
        self.key_modal_open = false;
        self.key_submitting = false;
    }

    pub fn load_store_home(&mut self, refresh: bool) {
        if self.status == HostStatus::Standalone {
            let mut home = demo_store_home();
            crate::store_page::sanitize_store_home(&mut home);
            self.store_ensure_shelf_slots(home.shelves.len());
            self.store_home = Some(home);
            self.store_ext.home_error = None;
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            self.store_loading = true;
            if refresh {
                self.store_ext.home_refreshing = true;
            }
            let params = if refresh {
                json!({ "refresh": true })
            } else {
                json!({})
            };
            rpc.call::<_, StoreHome>(METHOD_STORE_HOME, &params, move |res| {
                handle.update_if(move |s, _| {
                    let was_loading = s.store_loading;
                    let was_refreshing = refresh && s.store_ext.home_refreshing;
                    s.store_loading = false;
                    if refresh {
                        s.store_ext.home_refreshing = false;
                    }
                    match res {
                        Ok(mut home) if home.ok => {
                            let had_error = s.store_ext.home_error.is_some();
                            let same_at = home.at.is_some()
                                && s.store_home.as_ref().and_then(|h| h.at.as_deref())
                                    == home.at.as_deref();
                            if !same_at {
                                crate::store_page::sanitize_store_home(&mut home);
                                s.store_ensure_shelf_slots(home.shelves.len());
                                s.store_home = Some(home);
                            }
                            s.store_ext.home_error = None;
                            if s.room == Room::Store && !s.store_has_page_open() {
                                if s.store_ext.room_visible_since.is_none() {
                                    s.store_ext.room_visible_since = Some(s.clock_now());
                                }
                                s.store_wake();
                            }
                            was_loading || was_refreshing || had_error || !same_at
                        }
                        Ok(home) => {
                            s.store_ext.home_error = Some(
                                home.message
                                    .filter(|m| !m.is_empty())
                                    .unwrap_or_else(|| {
                                        "Exo couldn't reach the store. Try again.".into()
                                    }),
                            );
                            true
                        }
                        Err(_) => {
                            s.store_ext.home_error = Some(
                                "The store could not be reached. Check your connection and try again."
                                    .into(),
                            );
                            true
                        }
                    }
                });
            });
        }
    }

    pub fn open_store_game(&mut self, app_id: &str) {
        self.store_load_game_full(app_id);
    }

    pub fn close_store_game(&mut self) {
        self.store_close_game_full();
    }

    pub fn set_window_focused(&mut self, focused: bool) {
        let changed = self.chrome.window_focused != focused;
        self.chrome.window_focused = focused;
        crate::gamepad::set_window_focused(focused);
        if changed {
            self.sync_discord_gif_focus(focused);
            if !focused {
                self.discord.admin.pause_shop_animations();
            }
            self.notify_host_window_state();
        }
    }

    pub fn apply_gamepad_action_if(&mut self, action: GamepadAction, tx: &mut Tx) -> bool {
        if !matches!(action, GamepadAction::Connected(_))
            && (self.chrome.gamepad_paused || !self.chrome.window_focused)
        {
            return false;
        }
        if let GamepadAction::Connected(on) = action
            && self.gamepad_connected == on
        {
            return false;
        }
        self.apply_gamepad_action(action, tx);
        true
    }

    pub fn apply_gamepad_action(&mut self, action: GamepadAction, tx: &mut Tx) {
        if !matches!(action, GamepadAction::Connected(_)) {
            if self.chrome.gamepad_paused || !self.chrome.window_focused {
                return;
            }
            self.input_mode = InputMode::Gamepad;
        }
        match action {
            GamepadAction::Connected(on) => {
                self.gamepad_connected = on;
                if !on {
                    self.input_mode = InputMode::Pointer;
                }
            }
            GamepadAction::PrevTab => crate::gamepad::cycle_room_subtab(self, -1),
            GamepadAction::NextTab => crate::gamepad::cycle_room_subtab(self, 1),
            GamepadAction::Settings => self.toggle_settings(),
            GamepadAction::PrevRoom => {
                let len = Room::NAV_TABS.len();
                let cur = Room::NAV_TABS
                    .iter()
                    .position(|&r| r == self.room)
                    .unwrap_or(0);
                let target = Room::NAV_TABS[(cur + len - 1) % len];
                self.switch_room(target);
                tx.focus(target.key(), true);
            }
            GamepadAction::NextRoom => {
                let len = Room::NAV_TABS.len();
                let cur = Room::NAV_TABS
                    .iter()
                    .position(|&r| r == self.room)
                    .unwrap_or(0);
                let target = Room::NAV_TABS[(cur + 1) % len];
                self.switch_room(target);
                tx.focus(target.key(), true);
            }
            GamepadAction::Search => {
                if self.palette_open {
                    self.close_palette();
                } else {
                    self.open_palette(tx);
                }
            }
            GamepadAction::Back => {
                if self.open_game_id.is_some() || self.store_game.is_some() {
                    tx.unclipped_flights();
                }
                self.dismiss_top_layer_tx(tx);
            }
            GamepadAction::QuickPlay => {
                if let Some(id) = self.selected_game().map(|g| g.id.clone()) {
                    self.launch_game(&id);
                }
            }
            GamepadAction::Confirm => {
                if self.setup.beat.is_some() {
                    self.setup_beat_skip();
                } else if self.palette_open {
                    if let Some(item) = self.palette_results().get(self.palette_index) {
                        self.execute_palette_target(item.target.clone(), tx);
                    }
                } else if self.room == Room::Library && self.open_game_id.is_none() {
                    if let Some(id) = self.selected_game().map(|g| g.id.clone()) {
                        let flight_id = if self.library_all_games {
                            format!("grid:{id}")
                        } else {
                            format!("deck:{id}")
                        };
                        self.open_game_page_from(&id, Some(flight_id), tx);
                        tx.focus("gp-play", true);
                    }
                } else if self.room == Room::Discord
                    && self.discord.shop_open
                    && self.discord.admin.shop_selected.is_none()
                    && self.open_focused_shop_card()
                {
                } else if let Some(g) = self.open_game().cloned()
                    && g.installed
                {
                    self.launch_game(&g.id);
                } else {
                    tx.send_key(rune::KeyEvent {
                        key: rune::Key::Enter,
                        mods: rune::Mods::default(),
                    });
                }
            }
            GamepadAction::Left
            | GamepadAction::Right
            | GamepadAction::Up
            | GamepadAction::Down => {
                if self.palette_open {
                    let items = self.palette_results();
                    let len = items.len();
                    if len > 0 {
                        if matches!(action, GamepadAction::Down | GamepadAction::Right) {
                            self.palette_index = (self.palette_index + 1) % len;
                        } else {
                            self.palette_index = (self.palette_index + len - 1) % len;
                        }
                        tx.scroll_into_view(format!(
                            "command-palette-{}",
                            items[self.palette_index].id
                        ));
                    }
                    return;
                }
                if self.room == Room::Library && self.open_game_id.is_none() {
                    let ids: Vec<String> = self
                        .filtered_games()
                        .into_iter()
                        .take(self.visible_limit)
                        .map(|g| g.id.clone())
                        .collect();
                    if ids.is_empty() {
                        return;
                    }
                    let cur = self
                        .selected_game_id
                        .as_deref()
                        .and_then(|id| ids.iter().position(|x| x == id))
                        .unwrap_or(0);
                    let delta: isize = if self.library_all_games {
                        let (cols, _, _) = crate::library::all_grid_metrics(self.lib.grid_width);
                        let stride = cols as isize;
                        match action {
                            GamepadAction::Left => -1,
                            GamepadAction::Right => 1,
                            GamepadAction::Up => -stride,
                            GamepadAction::Down => stride,
                            _ => 0,
                        }
                    } else {
                        match action {
                            GamepadAction::Left => -1,
                            GamepadAction::Right => 1,
                            GamepadAction::Up => {
                                tx.focus("hero-play", true);
                                return;
                            }
                            GamepadAction::Down => 0,
                            _ => 0,
                        }
                    };
                    let next = (cur as isize + delta).clamp(0, (ids.len() - 1) as isize) as usize;
                    let next_id = ids[next].clone();
                    let focus_key = format!("tile-{next_id}");
                    self.clear_deck_hover_handoff();
                    self.selected_game_id = Some(next_id.clone());
                    if self.library_all_games {
                        self.lib.grid_focused_id = Some(next_id);
                    }
                    tx.focus(focus_key.clone(), true);
                    tx.scroll_into_view(focus_key);
                    return;
                }
                if self.room == Room::Discord
                    && self.discord.shop_open
                    && self.discord.admin.shop_selected.is_none()
                {
                    let (dx, dy) = match action {
                        GamepadAction::Left => (-1, 0),
                        GamepadAction::Right => (1, 0),
                        GamepadAction::Up => (0, -1),
                        GamepadAction::Down => (0, 1),
                        _ => (0, 0),
                    };
                    if self.step_shop_grid_focus(dx, dy, tx) {
                        return;
                    }
                }
                let backward = matches!(action, GamepadAction::Left | GamepadAction::Up);
                tx.send_key(rune::KeyEvent {
                    key: rune::Key::Tab,
                    mods: rune::Mods {
                        shift: backward,
                        ..rune::Mods::default()
                    },
                });
            }
        }
    }

    #[allow(dead_code)]
    pub fn dismiss_top_layer(&mut self) -> bool {
        let mut tx = Tx::default();
        self.dismiss_top_layer_tx(&mut tx)
    }

    pub fn dismiss_top_layer_tx(&mut self, tx: &mut Tx) -> bool {
        if let Some(ref driver) = self.boot.driver_install
            && driver.visible()
        {
            if driver.working() {
                return true;
            }
            self.dismiss_driver_install();
            return true;
        }
        if self.whats_new.sheet_open {
            if self.whats_new.not_now && !self.whats_new.busy() {
                self.set_aside_update_sheet();
            }
            return true;
        }
        if self.whats_new.mode.is_some() {
            self.close_whats_new();
            return true;
        }
        if self.web_host.is_open() {
            self.close_web_surface();
            return true;
        }
        if self.chrome.gamepad_paused {
            self.chrome.gamepad_paused = false;
            return true;
        }
        if self.frame_gen_pending_risk.take().is_some() {
            return true;
        }
        if !(self.lib.folder_sheet.is_some() && self.is_confirm_armed("folder-sheet-discard"))
            && self.disarm_confirm()
        {
            return true;
        }
        if self.island.person_menu.is_some() {
            self.island_close_person_menu();
            return true;
        }
        if self.chrome.mini_volume_open {
            self.chrome.mini_volume_open = false;
            return true;
        }
        if self.context_menu.is_some() {
            self.close_context_menu();
            return true;
        }
        if self.open_dropdown.is_some() {
            self.open_dropdown = None;
            return true;
        }
        if self.wp4.account_menu_store.take().is_some() {
            self.wp4.account_menu_confirm_id = None;
            return true;
        }
        if self.capture_menu_open {
            self.capture_menu_open = false;
            return true;
        }
        if self.library_more_open {
            self.library_more_open = false;
            return true;
        }
        if self.library_add_open {
            self.library_add_open = false;
            return true;
        }
        if self.library_filter_open {
            self.library_filter_open = false;
            return true;
        }
        if self.lib.gifts_open {
            self.lib.gifts_open = false;
            return true;
        }
        if let Some(ref crop) = self.lib.folder_cropper {
            if !crop.busy {
                self.lib.folder_cropper = None;
            }
            return true;
        }
        if self.lib.folder_sheet.is_some() {
            self.request_close_folder_sheet(tx);
            return true;
        }
        if self.lib.open_folder_id.is_some() {
            self.close_folder_panel();
            return true;
        }
        if self.lib.select_folder_menu_open {
            self.lib.select_folder_menu_open = false;
            return true;
        }
        if self.lib.selecting {
            self.exit_select_mode();
            return true;
        }
        if self.pc.part_menu.is_some() {
            self.pc.part_menu = None;
            return true;
        }
        if self.downloads.open {
            self.close_downloads();
            return true;
        }
        if self.palette_open {
            self.close_palette();
            return true;
        }
        if self.wp4.report_open {
            self.wp4_close_report();
            return true;
        }
        if self.key_modal_open {
            self.close_key_modal();
            return true;
        }
        if self.settings_open {
            self.dismiss_settings_escape();
            return true;
        }
        if self.setup.beat.is_some() {
            self.finish_tour();
            return true;
        }
        if self.props_open {
            self.props_open = false;
            return true;
        }
        if self.room == Room::Discord && self.discord.admin.dismiss_top() {
            return true;
        }
        if self.room == Room::Discord && self.discord.custom_status_open {
            self.discord.custom_status_open = false;
            return true;
        }
        if self.room == Room::Discord && self.discord.settings_open {
            self.dismiss_discord_settings_escape();
            return true;
        }
        if self.room == Room::Discord && self.discord.status_menu_open {
            self.discord.status_menu_open = false;
            return true;
        }
        if self.room == Room::Discord && self.discord.inbox_open {
            self.discord.inbox_open = false;
            return true;
        }
        if self.room == Room::Discord && self.discord.dm_search_open {
            self.discord.dm_search_open = false;
            self.discord.dm_search_query = TextEdit::default();
            return true;
        }
        if self.room == Room::Discord && self.discord.add_friend_open {
            self.discord.add_friend_open = false;
            return true;
        }
        if self.room == Room::Discord && self.discord.chat.editing.is_some() {
            self.discord.chat.editing = None;
            return true;
        }
        if self.room == Room::Discord
            && self.discord.chat.drawer != crate::discord_chat_state::ChatDrawer::None
        {
            if self.discord.chat.drawer == crate::discord_chat_state::ChatDrawer::Search {
                return self.dismiss_discord_search_escape();
            }
            self.discord.chat.drawer = crate::discord_chat_state::ChatDrawer::None;
            return true;
        }
        if self.room == Room::Discord && self.discord.chat.reply_to.is_some() {
            self.discord.chat.reply_to = None;
            return true;
        }
        if self.room == Room::Discord && self.discord.voice_ui.fullscreen_stream {
            self.discord.voice_ui.fullscreen_stream = false;
            return true;
        }
        if self.room == Room::Discord
            && self.discord.voice_ui.panel != crate::discord_voice_state::VoicePanel::None
        {
            self.discord.voice_ui.panel = crate::discord_voice_state::VoicePanel::None;
            return true;
        }
        if self.pc.controller_ui.calibrate_dialog.open {
            self.close_calibrate_dialog();
            return true;
        }
        if let Some(ref mut ed) = self.pc.controller_ui.profile_editor {
            if ed.open_choice.take().is_some() {
                return true;
            }
            if ed.game_picker_open {
                ed.game_picker_open = false;
                return true;
            }
            self.pc.controller_ui.profile_editor = None;
            return true;
        }
        if self.media.lightbox.is_open() {
            self.media.lightbox.close();
            return true;
        }
        if self.media.captures_ui.send_dialog.open {
            self.media.captures_ui.send_dialog.open = false;
            return true;
        }
        if self.media.snip_editor.is_some() {
            self.close_snip_editor();
            return true;
        }
        if self.media.clip_editor_open {
            self.media.clip_editor_open = false;
            return true;
        }
        if self.media.captures_ui.viewer_more_open || self.media.captures_ui.viewer_share_open {
            self.media.captures_ui.viewer_more_open = false;
            self.media.captures_ui.viewer_share_open = false;
            return true;
        }
        if self.media.open_capture_id.is_some() {
            self.close_capture_item();
            return true;
        }
        if self.media.captures_open {
            self.close_captures();
            return true;
        }
        if let Some(cid) = self.discord.voice_ui.ringing_channel_id.clone() {
            self.decline_discord_call(&cid);
            return true;
        }
        if self.game_page.perf_sheet.take().is_some() {
            return true;
        }
        if self.open_game_id.is_some() {
            self.close_game_page();
            return true;
        }
        if self.room == Room::Library {
            if !self.library_search.text.is_empty() {
                self.library_search.text.clear();
                self.library_search.sync_invariants();
                if self.library_all_games {
                    tx.focus("all-games-search-input", false);
                } else if self.library_search_open {
                    tx.focus("library-search-input", false);
                }
                return true;
            }
            if !self.library_all_games && self.library_search_open {
                self.library_search_open = false;
                return true;
            }
        }
        if self.room == Room::Library && self.library_all_games {
            self.close_all_games();
            return true;
        }
        if self.store_ext.lightbox_index.is_some() {
            self.store_close_lightbox();
            return true;
        }
        if self.store_has_page_open() {
            self.close_store_game();
            return true;
        }
        if self.room == Room::Store && self.store_back_one_level() {
            return true;
        }
        if self.room == Room::Devices && self.pc.mouse_panel_open {
            self.close_mouse_panel();
            return true;
        }
        if self.room == Room::Devices {
            if self.pc.audio_ui.system_eq_disclosure_open {
                self.cancel_system_eq_disclosure();
                return true;
            }
            if self.pc.audio_ui.headphone_picker_open {
                self.pc.audio_ui.headphone_picker_open = false;
                return true;
            }
            if self.pc.audio_ui.open_picker.take().is_some() {
                return true;
            }
            if self.pc.controller_ui.open_choice.take().is_some() {
                return true;
            }
            if self.pc.selected_device_id.is_some() {
                self.pc.selected_device_id = None;
                return true;
            }
        }
        if !self.notices.is_empty() {
            return self.dismiss_newest_notice();
        }
        if self.notice.is_some() {
            self.notice = None;
            self.notice_last_synced = None;
        }
        false
    }

    pub fn dismiss_settings_escape(&mut self) {
        if self.dismiss_settings_dialog() {
            return;
        }
        if self.open_dropdown.is_some() {
            self.close_dropdown();
            return;
        }
        if self.media.captures_ui.settings_open_choice.take().is_some() {
            return;
        }
        if self.media.captures_ui.listening_hotkey.take().is_some() {
            return;
        }
        if self.wp4.download_hours_open {
            self.wp4.download_hours_open = false;
            return;
        }
        if self.wp4.account_menu_store.take().is_some() {
            return;
        }
        self.close_settings();
    }

    pub fn dismiss_discord_settings_escape(&mut self) {
        if self.discord.settings_ext.device_menu.take().is_some() {
            return;
        }
        if self.discord.settings_ext.recording_keybind.take().is_some() {
            return;
        }
        if self.discord.settings_ext.logout_confirm {
            self.discord.settings_ext.logout_confirm = false;
            return;
        }
        if self.discord.settings_ext.devices_view {
            self.discord.settings_ext.devices_view = false;
            return;
        }
        self.close_discord_settings_clean();
    }

    pub fn infer_notice_tone(text: &str) -> NoticeTone {
        let lower = text.to_lowercase();
        if lower.contains("failed")
            || lower.contains("error")
            || lower.contains("unable")
            || lower.contains("could not")
            || lower.contains("couldn't")
            || lower.contains("invalid")
            || lower.contains("denied")
            || lower.contains("disconnected")
            || lower.contains("not connected")
        {
            NoticeTone::Bad
        } else if lower.contains("saved")
            || lower.contains("activated")
            || lower.contains("copied")
            || lower.contains("installed")
            || lower.contains("connected")
            || lower.contains("updated")
            || lower.contains("captured")
            || lower.contains("added")
        {
            NoticeTone::Good
        } else {
            NoticeTone::Neutral
        }
    }

    pub fn handle_achievement_unlocked(&mut self, ev: exo_rpc::AchievementUnlockedEvent) -> bool {
        let name = ev.name.trim();
        if !self.settings.achievement_banners || name.is_empty() {
            return false;
        }
        let game = ev.game.trim();
        self.push_rich_notice(crate::notice::RichNoticeSpec {
            key_id: Some(format!("achievement-{name}")),
            title: Some(name.to_string()),
            where_label: (!game.is_empty()).then(|| game.to_string()),
            text: ev.body(),
            tone: NoticeTone::Good,
            ..crate::notice::RichNoticeSpec::default()
        });
        true
    }

    pub fn push_notice(&mut self, text: impl Into<String>, tone: NoticeTone) -> u64 {
        self.push_notice_inner(text.into(), tone, None, None)
    }

    pub fn push_notice_with_action(
        &mut self,
        text: impl Into<String>,
        tone: NoticeTone,
        action_label: impl Into<String>,
        action: NoticeAction,
    ) -> u64 {
        self.push_notice_inner(text.into(), tone, Some(action_label.into()), Some(action))
    }

    fn push_notice_inner(
        &mut self,
        text: String,
        tone: NoticeTone,
        action_label: Option<String>,
        action: Option<NoticeAction>,
    ) -> u64 {
        if (tone != NoticeTone::Bad && action.is_none()) || self.notice_is_repeat(text.clone()) {
            self.notice = Some(text.clone());
            self.notice_last_synced = Some(text);
            return 0;
        }
        let id = self.next_notice_id;
        self.next_notice_id = self.next_notice_id.saturating_add(1);
        self.notices.push_back(NoticeItem {
            id,
            key_id: None,
            title: None,
            where_label: None,
            text: text.clone(),
            tone,
            sticky: false,
            lasting: false,
            count: 0,
            progress: None,
            action: match (action_label, action) {
                (Some(label), Some(NoticeAction::DownloadNewerUpscalers)) => {
                    Some(NoticeActionSpec {
                        label,
                        danger: false,
                        busy: false,
                        confirm: None,
                        kind: crate::notice::NoticeActionKind::DownloadNewerUpscalers {
                            notice_id: id,
                        },
                    })
                }
                _ => None,
            },
            on_open: None,
            avatar_url: None,
            avatar_initial: None,
            remaining_secs: NOTICE_DURATION_SECS,
            last_tick: None,
            hovered: false,
            dragging: false,
            drag_x: 0.0,
            drag_prev_x: 0.0,
            drag_prev_t: self.clock_secs,
            drag_vx: 0.0,
        });
        while self.notices.len() > MAX_NOTICES {
            self.notices.pop_front();
        }
        self.notice = Some(text.clone());
        self.notice_last_synced = Some(text);
        id
    }

    pub fn dismiss_notice(&mut self, id: u64) -> bool {
        if let Some(pos) = self.notices.iter().position(|n| n.id == id) {
            self.notices.remove(pos);
            self.promote_waiting_notices();
            if self.notices.is_empty() {
                self.notice = None;
                self.notice_last_synced = None;
            }
            return true;
        }
        false
    }

    pub fn dismiss_newest_notice(&mut self) -> bool {
        if let Some(pos) = self.notices.iter().rposition(|n| !n.lasting) {
            self.notices.remove(pos);
            self.promote_waiting_notices();
            if self.notices.is_empty() {
                self.notice = None;
                self.notice_last_synced = None;
            }
            return true;
        }
        false
    }

    fn schedule_notice_wake(&self, now: f64, tx: &mut Tx) {
        let min_rem = self
            .notices
            .iter()
            .filter(|n| !n.hovered && !n.dragging && !n.sticky && !n.lasting)
            .map(|n| n.remaining_secs)
            .reduce(f64::min);
        if let Some(rem) = min_rem {
            tx.wake_at(now + rem.max(0.001));
        }
    }

    pub fn set_notice_hovered(&mut self, id: u64, hovering: bool, tx: &mut Tx) {
        let now = tx.clock();
        self.clock_secs = now;
        if let Some(item) = self.notices.iter_mut().find(|n| n.id == id) {
            if hovering {
                if !item.hovered
                    && !item.dragging
                    && let Some(prev) = item.last_tick
                {
                    item.remaining_secs = (item.remaining_secs - (now - prev).max(0.0)).max(0.0);
                }
                item.hovered = true;
                item.last_tick = Some(now);
            } else {
                item.hovered = false;
                item.last_tick = Some(now);
            }
        }
        self.schedule_notice_wake(now, tx);
    }

    pub fn begin_notice_drag(&mut self, id: u64, now: f64) {
        self.clock_secs = now;
        if let Some(item) = self.notices.iter_mut().find(|n| n.id == id) {
            if !item.hovered
                && !item.dragging
                && let Some(prev) = item.last_tick
            {
                item.remaining_secs = (item.remaining_secs - (now - prev).max(0.0)).max(0.0);
            }
            item.dragging = true;
            item.last_tick = Some(now);
            item.drag_prev_x = item.drag_x;
            item.drag_prev_t = now;
            item.drag_vx = 0.0;
        }
    }

    pub fn update_notice_drag(&mut self, id: u64, x: f32, now: f64) {
        self.clock_secs = now;
        if let Some(item) = self.notices.iter_mut().find(|n| n.id == id) {
            let dt = (now - item.drag_prev_t) as f32;
            if dt > 0.0005 {
                let instant_vx = (x - item.drag_prev_x) / dt;
                item.drag_vx = item.drag_vx * 0.4 + instant_vx * 0.6;
                item.drag_prev_x = x;
                item.drag_prev_t = now;
            }
            item.drag_x = x;
            item.last_tick = Some(now);
        }
    }

    pub fn end_notice_drag(&mut self, id: u64, cancelled: bool, tx: &mut Tx) {
        let now = tx.clock();
        self.clock_secs = now;
        let should_dismiss = self
            .notices
            .iter()
            .find(|n| n.id == id)
            .is_some_and(|item| {
                !cancelled
                    && (item.drag_x > crate::notice::SWIPE_DISMISS_DX
                        || item.drag_vx > crate::notice::SWIPE_DISMISS_VX)
            });
        if should_dismiss {
            self.dismiss_notice(id);
        } else if let Some(item) = self.notices.iter_mut().find(|n| n.id == id) {
            item.dragging = false;
            item.drag_x = 0.0;
            item.drag_vx = 0.0;
            item.last_tick = Some(now);
        }
        self.schedule_notice_wake(now, tx);
    }

    pub fn sync_and_tick_notices(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.clock_secs = now;
        self.enforce_cache_bounds();
        self.sync_mouse_panel_visibility();
        let mut changed = false;

        if !self.room_left_at.is_empty() {
            self.prune_inactive_rooms(now, false);
            let active = self.current_cache_room();
            if let Some(next_due) = self
                .room_left_at
                .iter()
                .filter_map(|(&room, &left_at)| {
                    if room == active {
                        return None;
                    }
                    let ttl = Self::room_prune_ttl(room, false);
                    if !ttl.is_finite() {
                        return None;
                    }
                    let due = left_at + ttl;
                    (due > now).then_some(due)
                })
                .min_by(|a, b| a.total_cmp(b))
            {
                tx.wake_at(next_due);
            }
        }

        if let Some((_, deadline)) = self.armed_confirm {
            if now >= deadline {
                self.disarm_confirm();
                tx.animated();
                changed = true;
            } else {
                tx.wake_at(deadline);
            }
        }

        self.tick_game_page_timers(now, tx);

        if self.notice != self.notice_last_synced {
            self.notice_last_synced = self.notice.clone();
            if let Some(text) = self.notice.clone()
                && !text.trim().is_empty()
            {
                let tone = Self::infer_notice_tone(&text);
                self.push_notice(text, tone);
                tx.animated();
                changed = true;
            }
        }

        if self.whats_new.boot_hold_active {
            if now >= crate::whats_new::BOOT_HOLD_SECS {
                self.whats_new.boot_hold_active = false;
                changed = true;
            } else {
                tx.wake_at(crate::whats_new::BOOT_HOLD_SECS);
            }
        }

        if let Some(until) = self.key_modal.copied_until {
            if now >= until {
                self.key_modal.copied_until = None;
                changed = true;
            } else {
                tx.wake_at(until);
            }
        }

        if self.notices.is_empty() {
            return changed;
        }

        for item in &mut self.notices {
            if item.hovered || item.dragging || item.sticky || item.lasting {
                item.last_tick = Some(now);
            } else {
                if let Some(prev) = item.last_tick {
                    item.remaining_secs -= (now - prev).max(0.0);
                }
                item.last_tick = Some(now);
            }
        }

        let before = self.notices.len();
        self.notices.retain(|item| {
            item.hovered
                || item.dragging
                || item.sticky
                || item.lasting
                || item.remaining_secs > 0.0
        });
        if self.notices.len() != before {
            self.promote_waiting_notices();
            if self.notices.is_empty() {
                self.notice = None;
                self.notice_last_synced = None;
            }
            tx.animated();
            changed = true;
        }

        self.schedule_notice_wake(now, tx);
        changed
    }

    pub fn open_palette(&mut self, tx: &mut Tx) {
        self.palette_open = true;
        self.palette_needs_focus = false;
        self.palette_index = 0;
        self.palette_query.text.clear();
        self.palette_query.sync_invariants();
        self.load_palette_extras();
        self.sync_chrome_layout();
        self.sync_mouse_panel_visibility();
        tx.focus("palette-input", false);
    }

    pub fn close_palette(&mut self) {
        self.palette_open = false;
        self.palette_needs_focus = false;
        self.palette_index = 0;
        self.sync_chrome_layout();
        self.sync_mouse_panel_visibility();
    }

    pub fn palette_results(&self) -> Vec<PaletteItem> {
        let query = self.palette_query.text.trim().to_lowercase();
        let mut items = Vec::new();

        const PALETTE_ROOMS: [(Room, &[&str]); 8] = [
            (Room::Library, &[]),
            (Room::Store, &[]),
            (
                Room::Discord,
                &[
                    "home", "friends", "messages", "dms", "servers", "playing", "voice",
                ],
            ),
            (Room::Music, &[]),
            (Room::Devices, &[]),
            (
                Room::ExoAi,
                &[
                    "exo ai",
                    "auto tune",
                    "specs",
                    "overclock",
                    "undervolt",
                    "autopilot",
                    "system tuning",
                    "shaders",
                    "updates",
                    "drivers",
                    "storage",
                ],
            ),
            (Room::Apps, &["uninstall", "programs", "bloat", "startup"]),
            (Room::Settings, &[]),
        ];

        for (room, keywords) in PALETTE_ROOMS {
            let label = room.label();
            let matched = query.is_empty()
                || label.to_lowercase().contains(&query)
                || keywords.iter().any(|k| k.contains(&query));
            if matched {
                items.push(PaletteItem {
                    id: format!("pal-room-{}", room.key()),
                    group: "Go to",
                    title: label.into(),
                    detail: None,
                    target: PaletteTarget::Room(room),
                });
            }
        }

        if !query.is_empty() {
            const PC_SECTIONS: [(&str, &str, &str, &[&str]); 13] = [
                (
                    "overview",
                    "This PC",
                    "PC",
                    &[
                        "this pc",
                        "about",
                        "specs",
                        "processor",
                        "cpu",
                        "cores",
                        "graphics card",
                        "gpu",
                        "video memory",
                        "vram",
                        "memory",
                        "ram",
                        "windows version",
                        "windows update",
                        "build",
                        "best settings",
                    ],
                ),
                (
                    "drivers",
                    "Updates",
                    "PC",
                    &[
                        "updates",
                        "update",
                        "check for updates",
                        "windows update",
                        "drivers",
                        "driver",
                        "chipset",
                        "bios",
                        "firmware",
                        "runtimes",
                        "redistributables",
                        "directx",
                        "vulkan",
                    ],
                ),
                (
                    "graphics",
                    "Graphics",
                    "PC",
                    &[
                        "nvidia",
                        "radeon",
                        "intel",
                        "driver profile",
                        "g-sync",
                        "upscalers",
                        "dlss",
                        "fsr",
                        "xess",
                    ],
                ),
                (
                    "shaders",
                    "Shaders",
                    "PC",
                    &["shaders", "compile", "shader cache"],
                ),
                (
                    "control",
                    "Control Panel",
                    "PC",
                    &[
                        "control panel",
                        "nvidia control panel",
                        "nvcp",
                        "3d settings",
                        "adrenalin",
                        "graphics command center",
                    ],
                ),
                (
                    "display",
                    "Display",
                    "PC",
                    &[
                        "screen",
                        "monitor",
                        "refresh rate",
                        "hz",
                        "hdr",
                        "color",
                        "scaling",
                        "super resolution",
                        "digital vibrance",
                    ],
                ),
                (
                    "board",
                    "Motherboard",
                    "PC",
                    &[
                        "motherboard",
                        "bios",
                        "uefi",
                        "recovery",
                        "advanced startup",
                        "secure boot",
                        "tpm",
                        "memory integrity",
                    ],
                ),
                (
                    "network",
                    "Network",
                    "PC",
                    &[
                        "network",
                        "internet",
                        "ethernet",
                        "wi-fi",
                        "wifi",
                        "wireless",
                        "network adapter",
                        "ping",
                        "latency",
                        "packet loss",
                        "background scan",
                    ],
                ),
                (
                    "autopilot",
                    "Autopilot",
                    "PC",
                    &[
                        "autopilot",
                        "game optimizer",
                        "game booster",
                        "stutter",
                        "frame times",
                        "game mode",
                        "background apps",
                        "core parking",
                        "standby list",
                        "islc",
                        "dpc latency",
                        "vram",
                    ],
                ),
                (
                    "performance",
                    "Performance",
                    "PC",
                    &[
                        "performance",
                        "power plan",
                        "gpu scheduling",
                        "resizable bar",
                        "rebar",
                        "msi mode",
                        "system tuning",
                        "hpet",
                        "page file",
                        "virtual memory",
                        "hvci",
                        "restore point",
                    ],
                ),
                (
                    "drives",
                    "Drives",
                    "PC",
                    &[
                        "drives",
                        "storage",
                        "ssd",
                        "nvme",
                        "hard drive",
                        "disk",
                        "disk space",
                        "smart",
                        "trim",
                        "defrag",
                        "write cache",
                        "directstorage fast path",
                    ],
                ),
                (
                    "compress",
                    "Compress games",
                    "PC",
                    &[
                        "compress",
                        "compress games",
                        "compression",
                        "compactgui",
                        "compact os",
                        "free up space",
                        "save space",
                        "shrink games",
                    ],
                ),
                (
                    "apps",
                    "Apps",
                    "Apps",
                    &[
                        "apps",
                        "uninstall",
                        "programs",
                        "leftovers",
                        "clean up",
                        "junk",
                        "bloatware",
                        "startup",
                        "startup apps",
                        "autostart",
                        "temp files",
                    ],
                ),
            ];
            for (sec_id, title, detail, keywords) in PC_SECTIONS {
                if title.to_lowercase().contains(&query)
                    || detail.to_lowercase().contains(&query)
                    || keywords.iter().any(|k| k.contains(&query))
                {
                    items.push(PaletteItem {
                        id: format!("pal-pc-{sec_id}"),
                        group: "Go to",
                        title: title.into(),
                        detail: Some(detail.into()),
                        target: PaletteTarget::PcSection(sec_id),
                    });
                }
            }

            crate::palette::append_settings_pages(&query, &mut items);
        }

        let snap = self.library_snapshot();
        let mut seen = std::collections::HashSet::new();
        let mut added = 0usize;
        for &idx in &snap.title_sorted_indices {
            if added >= 50 {
                break;
            }
            if !query.is_empty() && !snap.title_lower[idx].contains(&query) {
                continue;
            }
            added += 1;
            let game = &self.games[idx];
            let norm = snap.title_lower[idx].trim().to_string();
            if !seen.insert(norm) {
                continue;
            }
            items.push(PaletteItem {
                id: format!("pal-game-{}", game.id),
                group: "Library",
                title: game.title.clone(),
                detail: None,
                target: PaletteTarget::OpenGame(game.id.clone()),
            });
        }

        let actions: [(&str, &str, &[&str], PaletteTarget); 9] = [
            (
                "pal-action-add-game",
                "Add a game",
                &["exe", "portable"],
                PaletteTarget::AddGame,
            ),
            (
                "pal-action-key",
                "Activate a key",
                &["redeem", "code"],
                PaletteTarget::ActivateKey,
            ),
            (
                "pal-action-refresh",
                "Refresh library",
                &["scan", "rescan"],
                PaletteTarget::RefreshLibrary,
            ),
            (
                "pal-action-tour",
                "Take the tour",
                &["guide", "walkthrough", "onboarding", "help", "intro"],
                PaletteTarget::StartTour,
            ),
            (
                "pal-action-setup",
                "Resume setup",
                &["onboarding", "welcome", "setup"],
                PaletteTarget::ResumeSetup,
            ),
            (
                "pal-action-update",
                "Check for updates",
                &["upgrade"],
                PaletteTarget::CheckUpdates,
            ),
            (
                "pal-action-report",
                "Report a problem",
                &["bug", "issue", "feedback", "support", "logs"],
                PaletteTarget::ReportProblem,
            ),
            (
                "pal-action-minimize",
                "Minimize window",
                &[],
                PaletteTarget::MinimizeWindow,
            ),
            (
                "pal-action-close",
                "Close window",
                &["quit", "exit"],
                PaletteTarget::CloseWindow,
            ),
        ];
        for (id, title, keywords, target) in actions {
            if query.is_empty()
                || title.to_lowercase().contains(&query)
                || keywords.iter().any(|k| k.contains(&query))
            {
                items.push(PaletteItem {
                    id: id.into(),
                    group: "Actions",
                    title: title.into(),
                    detail: None,
                    target,
                });
            }
        }

        self.append_palette_extras(&query, &mut items);

        items
    }

    pub fn execute_palette_target(&mut self, target: PaletteTarget, tx: &mut Tx) {
        self.close_palette();
        match target {
            PaletteTarget::Room(room) => self.switch_room(room),
            PaletteTarget::SettingsSection(sec) => {
                self.pc.settings_section = sec;
                self.switch_room(Room::Settings);
            }
            PaletteTarget::PcSection(sec) => {
                if sec == "apps" {
                    self.switch_room(Room::Apps);
                } else {
                    self.switch_room(Room::ExoAi);
                    match sec {
                        "storage" | "drives" | "compress" => {
                            self.pc.exo_ai_storage_open = true;
                            self.load_pc_drives();
                        }
                        "graphics" => {
                            self.pc.part_menu = Some(crate::pc_state::PcPartMenu::Graphics)
                        }
                        "display" => self.pc.part_menu = Some(crate::pc_state::PcPartMenu::Display),
                        _ => self.pc.exo_ai_storage_open = false,
                    }
                }
            }
            PaletteTarget::OpenGame(id) => self.open_game_page(&id),
            PaletteTarget::AddGame => {
                self.switch_room(Room::Library);
                self.library_all_games = true;
                self.open_key_modal(tx);
            }
            PaletteTarget::RefreshLibrary => {
                self.switch_room(Room::Library);
                self.refresh_library();
            }
            PaletteTarget::ActivateKey => self.open_key_modal(tx),
            PaletteTarget::StartTour => self.start_tour(),
            PaletteTarget::CheckUpdates => self.manual_check_update(),
            PaletteTarget::MinimizeWindow => tx.minimize(),
            PaletteTarget::CloseWindow => tx.close_window(),
            PaletteTarget::ResumeSetup => self.setup_resume(),
            PaletteTarget::ReportProblem => self.wp4_open_report(),
            other => self.execute_palette_extra(other),
        }
    }

    pub fn launch_game(&mut self, id: &str) {
        self.game_action(METHOD_GAME_LAUNCH, id, "Launching", "Launched");
    }

    pub fn install_game(&mut self, id: &str) {
        self.game_action(
            METHOD_GAME_INSTALL,
            id,
            "Starting install for",
            "Install started for",
        );
    }

    pub fn update_game(&mut self, id: &str) {
        self.game_action(METHOD_GAME_UPDATE, id, "Updating", "Update started for");
    }

    pub fn open_game_folder(&mut self, id: &str) {
        self.game_action(
            METHOD_GAME_OPEN_FOLDER,
            id,
            "Opening folder for",
            "Opened folder for",
        );
    }

    #[cfg(test)]
    pub fn uninstall_game(&mut self, id: &str) {
        self.disarm_confirm();
        self.game_action(
            exo_rpc::METHOD_GAME_UNINSTALL,
            id,
            "Uninstalling",
            "Uninstall started for",
        );
    }

    pub fn cancel_install(&mut self, id: &str) {
        self.game_action(
            METHOD_GAME_CANCEL_INSTALL,
            id,
            "Canceling install for",
            "Canceled install for",
        );
    }

    pub fn pause_install(&mut self, id: &str) {
        self.game_action(
            METHOD_GAME_PAUSE_INSTALL,
            id,
            "Pausing download for",
            "Paused download for",
        );
    }

    fn game_action(
        &mut self,
        method: &'static str,
        id: &str,
        pending_verb: &str,
        done_verb: &'static str,
    ) {
        let title = self
            .games
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.title.clone())
            .unwrap_or_else(|| id.to_string());
        self.notice = Some(format!("{pending_verb} {title}…"));

        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let game_id = id.to_string();
            rpc.call::<_, ActionResult>(method, &json!({ "id": game_id }), move |res| {
                handle.update(move |s, _| match res {
                    Ok(r) if r.ok => {
                        s.notice = Some(r.message.unwrap_or_else(|| format!("{done_verb} {title}")))
                    }
                    Ok(r) => {
                        s.notice = Some(
                            r.message
                                .unwrap_or_else(|| format!("Action failed for {title}")),
                        )
                    }
                    Err(e) => s.notice = Some(format!("Action failed: {e}")),
                });
            });
        }
    }

    pub fn refresh_library(&mut self) {
        self.refreshing = true;
        self.notice = Some("Refreshing library…".into());

        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, LibraryPayload>(
                METHOD_LIBRARY_REFRESH,
                &json!({ "force": true }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(lib) => {
                            let count = lib.games.len();
                            s.lib.library_error = None;
                            s.lib.refresh_error = None;
                            s.apply_library(lib);
                            s.notice = Some(format!("Library refreshed ({count} games)"));
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            s.refreshing = false;
                            if s.games.is_empty() {
                                s.lib.library_error = Some(msg.clone());
                            } else {
                                s.lib.refresh_error = Some(msg.clone());
                            }
                            s.notice = Some(format!("Refresh failed: {msg}"));
                        }
                    });
                },
            );
        } else {
            self.refreshing = false;
            self.notice = Some("Standalone preview mode".into());
        }
    }

    pub fn apply_bootstrap(&mut self, boot: ShellBootstrap) {
        self.apply_art_base(boot.art_base);
        self.apply_settings(boot.settings);
        self.apply_library(boot.library);
        self.apply_music_playback(boot.music_playback.playback);
        self.discord.status = boot.discord_status;
        self.load_web_preferences();
        self.warm_library_on_startup();
        match self.room {
            Room::Discord if !self.discord.loaded => self.load_discord_room(),
            Room::Music => self.load_music_room(),
            _ => {}
        }
        self.load_shell_chrome_state();
    }

    pub fn apply_music_volume(&mut self, ev: MusicVolumeEvent) {
        let clamped = ev.level.clamp(0.0, 1.0);
        self.media.music_volume = clamped;
        self.media.music_muted = clamped <= 0.0001;
    }

    pub fn apply_capture_state(&mut self, live: CaptureLiveState) {
        if let Some(ref mut st) = self.media.capture_status {
            st.state = Some(live);
        } else {
            self.media.capture_status = Some(CaptureStatusReply {
                ok: true,
                state: Some(live),
                ..Default::default()
            });
        }
    }

    pub fn apply_capture_saved(&mut self, ev: CaptureSavedEvent) {
        let id = ev.item.id.clone();
        let name = ev.item.name.clone();
        let edit = ev.edit || ev.item.kind == "image";
        self.media.capture_items.retain(|it| it.id != id);
        self.media.capture_items.insert(0, ev.item);
        if edit {
            self.open_captures(None);
            self.open_capture_item(&id);
            self.open_snip_editor(&id);
        } else if !name.is_empty() {
            self.notice = Some(format!("Saved {name}."));
        }
    }

    pub fn apply_install_queue(&mut self, ev: InstallQueueEvent) {
        self.install_queue = Some(ev);
    }

    pub fn apply_game_run_state(&mut self, ev: GameRunStateEvent) {
        if let Some(game) = self.games.iter_mut().find(|g| g.id == ev.id) {
            game.is_running = ev.is_running;
            game.can_stop = ev.can_stop;
        }
        self.sync_any_game_running();
        self.bump_library_revision();
        self.on_game_run_state(&ev.id);
    }

    pub fn apply_launch_status(&mut self, ev: LaunchStatusEvent) {
        if let Some(game) = self.games.iter_mut().find(|g| g.id == ev.game_id) {
            match ev.phase.as_str() {
                "running" => {
                    game.is_running = true;
                    game.can_stop = !ev.handoff_only;
                }
                "stopped" | "failed" => {
                    game.is_running = false;
                    game.can_stop = false;
                }
                _ => {}
            }
        }
        self.sync_any_game_running();
        self.bump_library_revision();
        if (!ev.ok || matches!(ev.phase.as_str(), "failed" | "stopFailed"))
            && let Some(msg) = ev.message.filter(|m| !m.trim().is_empty())
        {
            self.notice = Some(msg);
        }
    }

    pub fn apply_app_update_state(&mut self, ev: AppUpdateStateEvent) {
        self.pc.checking_update = ev.state == "checking";
        self.pc.installing_update =
            matches!(ev.state.as_str(), "downloading" | "applying" | "restarting");
        if matches!(ev.state.as_str(), "idle" | "failed") {
            self.pc.update_progress = None;
        }
        self.app_update_state = ev.state;
    }

    pub fn apply_exo_account_changed(&mut self) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async_if(
            METHOD_EXO_ACCOUNT_STATE,
            json!({}),
            |s, res: Result<ExoAccountState, String>| {
                if let Ok(acct) = res {
                    s.pc.account = acct;
                    true
                } else {
                    false
                }
            },
        );
    }

    pub fn apply_autopilot_live(&mut self, live: Option<AutopilotLive>) {
        if let Some(ref mut ap) = self.pc.autopilot {
            ap.live = live;
        }
    }

    pub fn apply_autopilot_report(&mut self, ev: AutopilotReportEvent) {
        if !ev.title.is_empty() {
            self.notice = Some(format!("Autopilot report saved for {}.", ev.title));
        }
        if self.room == Room::ExoAi {
            self.load_pc_exo_ai();
        }
    }

    pub fn apply_shaders_changed(&mut self) {
        if self.room == Room::ExoAi {
            self.load_pc_exo_ai();
        }
        self.on_game_shaders_changed();
    }

    pub fn apply_store_changed(&mut self, ev: StoreChangedEvent) {
        if ev.what == "wishlist" {
            self.load_store_wishlist();
        } else if ev.what == "home"
            && (self.room == Room::Store || self.store_home.is_some())
            && !self.store_loading
        {
            self.load_store_home(false);
        }
    }

    #[cfg(windows)]
    pub fn bootstrap_rpc(rpc: Arc<RpcClient>, handle: rune::AppHandle<AppState>) {
        let rpc_for_media = Arc::clone(&rpc);
        rpc.call::<_, ShellBootstrap>(METHOD_SHELL_BOOTSTRAP, &json!({}), move |res| match res {
            Ok(boot) => {
                if let Some(media_pipe) = boot.binary_media_pipe.clone() {
                    let rpc_media = Arc::clone(&rpc_for_media);
                    std::thread::Builder::new()
                        .name("exo-media-connect".into())
                        .spawn(move || {
                            let _ = rpc_media
                                .connect_media_pipe(&media_pipe, std::time::Duration::from_secs(3));
                        })
                        .ok();
                }
                handle.update(move |s, _| {
                    s.apply_bootstrap(boot);
                    s.warm_discord();
                    s.load_capture_status();
                    s.warm_store_on_startup();
                    s.wp4_warm_startup();
                    s.check_system_eq_health_on_launch();
                });
            }
            Err(e) => {
                let msg = e.to_string();
                handle.update(move |s, _| {
                    s.refreshing = false;
                    s.lib.library_error = Some(msg.clone());
                    s.status = HostStatus::Error(msg.clone());
                    s.notice = Some(format!("Failed to bootstrap host: {msg}"));
                });
            }
        });
    }
}

pub fn title_hue(title: &str) -> f32 {
    let hash = title.bytes().fold(2166136261u32, |acc, b| {
        acc.wrapping_mul(16777619) ^ b as u32
    });
    (hash % 360) as f32
}

fn demo_games() -> Vec<Game> {
    let raw = [
        (
            "demo:cyberpunk",
            "Cyberpunk 2077",
            "steam",
            true,
            8520,
            Some(68_000_000_000),
        ),
        (
            "demo:cs2",
            "Counter-Strike 2",
            "steam",
            true,
            37080,
            Some(42_500_000_000),
        ),
        (
            "demo:elden",
            "Elden Ring",
            "steam",
            true,
            5640,
            Some(66_200_000_000),
        ),
        (
            "demo:valorant",
            "Valorant",
            "riot",
            true,
            18720,
            Some(34_800_000_000),
        ),
        (
            "demo:hades2",
            "Hades II",
            "steam",
            true,
            2760,
            Some(10_400_000_000),
        ),
        (
            "demo:bg3",
            "Baldur's Gate 3",
            "steam",
            true,
            11280,
            Some(144_000_000_000),
        ),
        (
            "demo:apex",
            "Apex Legends",
            "steam",
            true,
            12600,
            Some(74_000_000_000),
        ),
        (
            "demo:hollow",
            "Hollow Knight",
            "steam",
            true,
            3480,
            Some(9_100_000_000),
        ),
        ("demo:aw2", "Alan Wake 2", "epic", false, 1740, None),
        (
            "demo:hd2",
            "Helldivers 2",
            "steam",
            true,
            4440,
            Some(82_000_000_000),
        ),
        ("demo:fh5", "Forza Horizon 5", "xbox", false, 3780, None),
        ("demo:doom", "Doom Eternal", "steam", false, 2460, None),
    ];
    raw.into_iter()
        .map(
            |(id, title, store, installed, playtime_minutes, size_bytes)| Game {
                id: id.into(),
                title: title.into(),
                store: store.into(),
                stores: vec![store.into()],
                installed,
                owned: true,
                playtime_minutes,
                size_bytes,
                tags: vec!["Action".into(), "Singleplayer".into()],
                ..Default::default()
            },
        )
        .collect()
}

fn demo_store_home() -> StoreHome {
    let tile = |app_id: &str, name: &str, price: &str, discount: i32| StoreTile {
        app_id: app_id.into(),
        name: name.into(),
        price_text: Some(price.into()),
        discount,
        art: Some(StoreArt::default()),
        ..Default::default()
    };
    StoreHome {
        ok: true,
        at: None,
        message: None,
        hero: vec![
            tile("1091500", "Cyberpunk 2077: Ultimate Edition", "$35.99", 40),
            tile("1245620", "Elden Ring: Shadow of the Erdtree", "$47.99", 20),
        ],
        shelves: vec![StoreShelf {
            id: "deals".into(),
            title: "Top deals".into(),
            items: vec![
                tile("1145350", "Hades II", "$23.99", 20),
                tile("1086940", "Baldur's Gate 3", "$47.99", 20),
                tile("553850", "Helldivers 2", "$31.99", 20),
                tile("367520", "Hollow Knight", "$7.49", 50),
                tile("782330", "DOOM Eternal", "$9.99", 75),
                tile("1817070", "Marvel's Spider-Man Remastered", "$29.99", 50),
            ],
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::{CaptureItem, DiscordStatus, MusicPlayback, MusicPlaybackReply};

    #[test]
    fn achievement_unlocked_pushes_a_banner_only_when_enabled() {
        let mut s = AppState::with_demo_games();
        s.settings.achievement_banners = true;
        s.notices.clear();
        s.notice = None;
        let ev = exo_rpc::AchievementUnlockedEvent {
            game: "Hades".into(),
            name: "Escaped".into(),
            description: "Made it out alive".into(),
            tier: "rare".into(),
            unlocked: 3,
            total: 49,
            ..Default::default()
        };
        assert!(s.handle_achievement_unlocked(ev.clone()));
        let banner = s.notices.back().expect("achievement banner queued");
        assert_eq!(banner.title.as_deref(), Some("Escaped"));
        assert_eq!(banner.where_label.as_deref(), Some("Hades"));
        assert_eq!(banner.text, "Made it out alive");
        assert_eq!(banner.tone, NoticeTone::Good);
        s.notices.clear();
        s.settings.achievement_banners = false;
        assert!(!s.handle_achievement_unlocked(ev));
        assert!(s.notices.is_empty(), "banners off means no toast");
    }

    #[test]
    fn apply_bootstrap_populates_library_music_and_discord() {
        let mut s = AppState::for_host_pipe();
        let boot = ShellBootstrap {
            ok: true,
            art_base: ArtBase {
                covers: "https://covers.exo-launcher.local/".into(),
                ..Default::default()
            },
            settings: LauncherSettings {
                fps_counter: true,
                ..Default::default()
            },
            library: LibraryPayload {
                games: vec![Game {
                    id: "steam:10".into(),
                    title: "Half-Life".into(),
                    ..Default::default()
                }],
                count: 1,
                recent: vec!["steam:10".into()],
                ..Default::default()
            },
            music_playback: MusicPlaybackReply {
                ok: true,
                playback: Some(MusicPlayback {
                    status: "playing".into(),
                    title: "Still Alive".into(),
                    ..Default::default()
                }),
            },
            discord_status: DiscordStatus {
                state: "ready".into(),
                ..Default::default()
            },
            binary_media_pipe: Some("exo-pipe-media".into()),
        };

        s.apply_bootstrap(boot);
        assert_eq!(s.games.len(), 1);
        assert!(s.settings.fps_counter);
        assert_eq!(
            s.media.playback.as_ref().map(|p| p.title.as_str()),
            Some("Still Alive")
        );
        assert_eq!(s.discord.status.state, "ready");
    }

    #[test]
    fn push_event_handlers_update_state_without_roundtrip() {
        let mut s = AppState::with_demo_games();
        s.apply_music_volume(MusicVolumeEvent {
            level: 0.35,
            source: "app".into(),
        });
        assert!((s.media.music_volume - 0.35).abs() < 1e-6);
        assert!(!s.media.music_muted);

        s.apply_capture_state(CaptureLiveState {
            present: true,
            buffering: true,
            recording: true,
            recording_ms: Some(4200.0),
            replay: true,
            ..Default::default()
        });
        assert!(
            s.media
                .capture_status
                .as_ref()
                .and_then(|c| c.state.as_ref())
                .is_some_and(|st| st.recording)
        );

        s.apply_capture_saved(CaptureSavedEvent {
            item: CaptureItem {
                id: "cap-new".into(),
                name: "Clutch Clip".into(),
                ..Default::default()
            },
            edit: false,
        });
        assert_eq!(s.media.capture_items[0].id, "cap-new");

        s.apply_game_run_state(GameRunStateEvent {
            id: "demo:cs2".into(),
            is_running: true,
            can_stop: true,
        });
        let cs2 = s.games.iter().find(|g| g.id == "demo:cs2").unwrap();
        assert!(cs2.is_running && cs2.can_stop);

        s.apply_launch_status(LaunchStatusEvent {
            game_id: "demo:cs2".into(),
            ok: false,
            message: Some("Launch failed".into()),
            phase: "failed".into(),
            ..Default::default()
        });
        let cs2 = s.games.iter().find(|g| g.id == "demo:cs2").unwrap();
        assert!(!cs2.is_running);
        assert_eq!(s.notice.as_deref(), Some("Launch failed"));

        s.apply_app_update_state(AppUpdateStateEvent {
            state: "downloading".into(),
        });
        assert!(s.pc.installing_update);
        assert_eq!(s.app_update_state, "downloading");
    }
}

const MARKETPLACE_TITLES: &[&str] = &[
    "actor locker",
    "actorlocker",
    "auto footstep",
    "autofootstep",
    "async loading",
    "ai for npc",
    "metahuman",
    "unreal engine",
    "c++",
    "sequence manager",
    "montage sequence",
    "electric dreams",
    "code flow",
    "quixel",
    "megascan",
    "twinmotion",
    "lyra starter",
    "city sample",
    "content example",
    "starter content",
    "vehicle variety",
    "fab plugin",
    "unreal marketplace",
];

const EXACT_DROP_TITLES: &[&str] = &["discord", "epiconlineservices", "eosoverlay"];

const TOOL_TITLES: &[&str] = &["soundtrack", "dedicated server", "software development kit"];

fn compact_title(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn is_marketplace_or_engine_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    let packed = compact_title(title);
    if EXACT_DROP_TITLES.contains(&packed.as_str()) {
        return true;
    }
    MARKETPLACE_TITLES.iter().any(|needle| {
        let needle_packed: String = needle.chars().filter(|c| !c.is_whitespace()).collect();
        lower.contains(needle) || packed.contains(&needle_packed)
    })
}

fn has_word_demo(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    if lower.contains("(demo)") {
        return true;
    }
    let bytes = lower.as_bytes();
    let word = b"demo";
    if bytes.len() < word.len() {
        return false;
    }
    for i in 0..=bytes.len() - word.len() {
        if &bytes[i..i + word.len()] == word {
            let left_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let end = i + word.len();
            let right_ok =
                end == bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
            if left_ok && right_ok {
                return true;
            }
        }
    }
    false
}

fn is_tool_or_extra_title(title: &str) -> bool {
    let padded = format!(" {} ", title.to_lowercase());
    TOOL_TITLES.iter().any(|needle| padded.contains(needle)) || has_word_demo(title)
}

pub fn is_playable_library_game(game: &Game, show_tools: bool) -> bool {
    if game.is_add_portable || game.id == "local:add" {
        return false;
    }
    let id_lower = game.id.to_ascii_lowercase();
    if !id_lower.starts_with("steam:") && is_marketplace_or_engine_title(&game.title) {
        return false;
    }
    if !show_tools && is_tool_or_extra_title(&game.title) {
        return false;
    }
    if compact_title(&game.title) == "emergence" && id_lower.starts_with("epic:") {
        return false;
    }
    true
}

fn is_installing_game(game: &Game, transfer_id: Option<&str>) -> bool {
    let Some(tid) = transfer_id else {
        return false;
    };
    if game.id == tid || game.variants.iter().any(|v| v.id == tid) {
        return true;
    }
    if let Some(rest) = tid
        .strip_prefix("steam:")
        .or_else(|| tid.strip_prefix("STEAM:"))
    {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && game.art_steam_app_id().as_deref() == Some(digits.as_str()) {
            return true;
        }
    }
    false
}

pub fn is_shelf_game(game: &Game, transfer_id: Option<&str>, show_tools: bool) -> bool {
    if !is_playable_library_game(game, show_tools) {
        return false;
    }
    if is_installing_game(game, transfer_id) {
        return true;
    }
    if game.installed || game.owned {
        return true;
    }
    game.store == "local"
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = u64::from(m);
    let d = u64::from(d);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

pub fn parse_iso_utc_ms(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if s.len() == 10 {
        return Some(days * 86_400_000);
    }
    if !matches!(bytes[10], b'T' | b't' | b' ') || s.len() < 19 {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let hour: i64 = s[11..13].parse().ok()?;
    let min: i64 = s[14..16].parse().ok()?;
    let sec: i64 = s[17..19].parse().ok()?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&min) || !(0..=60).contains(&sec) {
        return None;
    }
    let mut rest = &s[19..];
    let mut ms: i64 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_len = after_dot.bytes().take_while(|b| b.is_ascii_digit()).count();
        let frac = &after_dot[..frac_len];
        if !frac.is_empty() {
            let mut scaled = 0i64;
            for idx in 0..3 {
                let digit = frac
                    .as_bytes()
                    .get(idx)
                    .map(|b| i64::from(b - b'0'))
                    .unwrap_or(0);
                scaled = scaled * 10 + digit;
            }
            ms = scaled;
        }
        rest = &after_dot[frac_len..];
    }
    let tz_offset_ms: i64 = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else if let Some(sign_byte) = rest.as_bytes().first().copied()
        && (sign_byte == b'+' || sign_byte == b'-')
    {
        let sign = if sign_byte == b'+' { 1i64 } else { -1i64 };
        let tz = &rest[1..];
        let (th, tm) = if let Some((h, m)) = tz.split_once(':') {
            (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?)
        } else if tz.len() == 4 {
            (tz[0..2].parse::<i64>().ok()?, tz[2..4].parse::<i64>().ok()?)
        } else {
            return None;
        };
        sign * (th * 3600 + tm * 60) * 1000
    } else {
        return None;
    };
    let utc_ms = days * 86_400_000 + (hour * 3600 + min * 60 + sec) * 1000 + ms - tz_offset_ms;
    Some(utc_ms)
}

#[cfg(test)]
mod library_sort_and_confirm_tests {
    use super::*;

    fn mk_game(
        id: &str,
        title: &str,
        installed: bool,
        owned: bool,
        last_played_utc: Option<&str>,
    ) -> Game {
        Game {
            id: id.into(),
            title: title.into(),
            store: "steam".into(),
            stores: vec!["steam".into()],
            installed,
            owned,
            last_played_utc: last_played_utc.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn last_launched_sort_matches_react_timestamps_tiebreaks_and_hygiene() {
        let mut s = AppState::with_demo_games();
        s.settings.show_library_tools = false;
        s.settings.hidden_games = vec!["steam:hidden".into()];
        s.recent_ids = vec!["steam:tie-first".into(), "steam:tie-second".into()];
        s.sort = LibrarySort::LastLaunched;
        s.filters.clear();
        s.games = vec![
            mk_game(
                "steam:older-z",
                "Older Z",
                true,
                true,
                Some("2026-04-10T10:00:00Z"),
            ),
            mk_game(
                "steam:newer-frac",
                "Newer Fractional",
                false,
                true,
                Some("2026-04-10T10:00:00.5000000Z"),
            ),
            mk_game(
                "steam:offset",
                "Offset Newer",
                false,
                true,
                Some("2026-04-10T12:00:01+02:00"),
            ),
            mk_game("steam:never-b", "Beta Never", true, true, None),
            mk_game("steam:never-a", "alpha never", false, true, None),
            mk_game("steam:tie-second", "Tie Alpha", true, true, None),
            mk_game("steam:tie-first", "Tie Zulu", false, true, None),
            mk_game(
                "steam:hidden",
                "Hidden Game",
                true,
                true,
                Some("2026-05-01T00:00:00Z"),
            ),
            mk_game(
                "steam:demo",
                "Cool Game Demo",
                true,
                true,
                Some("2026-05-02T00:00:00Z"),
            ),
            mk_game(
                "steam:unowned",
                "Not Owned",
                false,
                false,
                Some("2026-05-03T00:00:00Z"),
            ),
        ];

        let ids: Vec<&str> = s
            .filtered_games()
            .into_iter()
            .map(|g| g.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "steam:offset",
                "steam:newer-frac",
                "steam:older-z",
                "steam:tie-first",
                "steam:tie-second",
                "steam:never-a",
                "steam:never-b",
            ]
        );
    }

    #[test]
    fn confirm_button_arms_disarms_on_escape_timeout_and_fires_on_second_press() {
        let mut s = AppState::with_demo_games();
        let mut tx = Tx::default();
        assert!(!s.is_confirm_armed("gp-uninstall"));

        s.arm_or_confirm_game_uninstall("demo:cyberpunk", &mut tx);
        assert!(s.is_confirm_armed("gp-uninstall"));
        assert!(s.notice.is_none());

        assert!(s.dismiss_top_layer());
        assert!(!s.is_confirm_armed("gp-uninstall"));

        s.clock_secs = 10.0;
        s.arm_or_confirm_game_uninstall("demo:cyberpunk", &mut tx);
        assert!(s.is_confirm_armed("gp-uninstall"));
        s.sync_and_tick_notices(13.5, &mut tx);
        assert!(s.is_confirm_armed("gp-uninstall"));
        s.sync_and_tick_notices(14.0, &mut tx);
        assert!(!s.is_confirm_armed("gp-uninstall"));

        s.arm_or_confirm_game_uninstall("demo:cyberpunk", &mut tx);
        assert!(s.is_confirm_armed("gp-uninstall"));
        s.arm_or_confirm_game_uninstall("demo:cyberpunk", &mut tx);
        assert!(!s.is_confirm_armed("gp-uninstall"));
        assert!(
            s.notice
                .as_deref()
                .is_some_and(|n| n.contains("Uninstalling"))
        );
    }

    #[test]
    fn disk_cached_remote_art_loads_off_thread_after_startup() {
        const TINY_PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGP4DwQACfsD/fteaysAAAAASUVORK5CYII=";
        let tiny_png = exo_rpc::base64::decode(TINY_PNG_B64).expect("valid png");
        let cache_dir =
            std::env::temp_dir().join(format!("exo-ui-disk-art-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");

        let mut s = AppState::with_demo_games();
        s.remote_cache_dir = Some(cache_dir.clone());
        s.install_waker(Arc::new(|| {}));
        let url = "https://cdn.discordapp.com/avatars/7/a.png?ex=1&is=1&hm=a";
        let path = remote_art::cache_path_for(&cache_dir, url);
        std::fs::write(&path, &tiny_png).expect("write cached art");

        assert!(s.remote_image_sized(url, 128.0, 1.0).is_none());
        let room = s.current_cache_room();
        assert!(s.land_remote_image(url, 128.0, 1.0, room, path).is_some());
        let resigned = "https://cdn.discordapp.com/avatars/7/a.png?ex=2&is=2&hm=b";
        assert!(s.remote_image_sized(resigned, 128.0, 1.0).is_some());

        let other = "https://cdn.discordapp.com/avatars/8/b.png";
        std::fs::write(remote_art::cache_path_for(&cache_dir, other), &tiny_png)
            .expect("write cached art");
        s.startup_disk_art.set(true);
        assert!(s.remote_image_sized(other, 128.0, 1.0).is_some());
        s.startup_disk_art.set(false);

        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn memory_leak_regression_10k_music_and_discord_pushes_stay_bounded() {
        use exo_rpc::{
            DiscordMessage, DiscordMessageEvent, DiscordPresenceEvent, DiscordTypingEvent,
            DiscordUser,
        };

        const TINY_PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGP4DwQACfsD/fteaysAAAAASUVORK5CYII=";
        let tiny_png = exo_rpc::base64::decode(TINY_PNG_B64).expect("valid png");

        let cache_dir =
            std::env::temp_dir().join(format!("exo-ui-leak-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");

        let mut s = AppState::with_demo_games();
        s.remote_cache_dir = Some(cache_dir.clone());
        s.images.borrow_mut().set_budget(2 << 20, 48);
        s.install_waker(Arc::new(|| {}));
        s.room = Room::Library;

        let padded_data_url = format!("data:image/png;base64,{TINY_PNG_B64}");
        let mut music_redraws = 0usize;
        let mut paused_redraws = 0usize;

        for i in 0..10_000usize {
            let track_idx = i / 100;
            let tick = (i % 100) as i64;
            let playing = tick < 80;
            let pos_ms = if playing { tick * 200 } else { 16_000 };
            let url = format!(
                "https://cdn.discordapp.com/avatars/100/track_{track_idx}.png?ex={i:x}&is=1&hm={:x}",
                i.wrapping_mul(31)
            );
            let cached_path = remote_art::cache_path_for(&cache_dir, &url);
            if !cached_path.is_file() {
                std::fs::write(&cached_path, &tiny_png).expect("write cached art");
            }
            let pb = MusicPlayback {
                provider: "apple".into(),
                source: "apple".into(),
                status: if playing { "playing" } else { "paused" }.into(),
                title: format!("Track {track_idx}"),
                artist: "Artist".into(),
                album: "Album".into(),
                artwork_url: Some(url),
                artwork_data_url: Some(padded_data_url.clone()),
                position_ms: Some(pos_ms),
                duration_ms: Some(180_000),
                position_age_ms: None,
                rate: None,
                seq: None,
                can_play: true,
                can_pause: true,
                can_prev: true,
                can_next: true,
                can_seek: true,
            };
            let redrew = s.apply_host_event(HostEvent::MusicPlayback(Some(pb)));
            if playing {
                if redrew {
                    music_redraws += 1;
                }
            } else if tick > 80 && redrew {
                paused_redraws += 1;
            }
            assert!(
                s.media
                    .playback
                    .as_ref()
                    .and_then(|p| p.artwork_data_url.as_ref())
                    .is_none()
            );
            if tick == 0 || tick == 10 {
                let _ = s.current_playback_art(1.0);
            }
        }

        assert_eq!(paused_redraws, 0);
        assert!(music_redraws < 2500, "unexpected redraws: {music_redraws}");

        let mut library_discord_redraws = 0usize;
        for i in 0..10_000usize {
            let ev = HostEvent::DiscordPresence(DiscordPresenceEvent {
                user_id: format!("user-{}", i % 250),
                status: if i % 2 == 0 { "online" } else { "idle" }.into(),
                activity: Some(format!("Game {}", i % 10)),
                activity_type: Some(0),
                rich: None,
                prep: None,
            });
            if s.apply_host_event(ev) {
                library_discord_redraws += 1;
            }
        }
        assert_eq!(library_discord_redraws, 0);

        s.clock_secs = 10.0;
        s.switch_room(Room::Discord);
        for i in 0..120usize {
            let base = format!("https://cdn.discordapp.com/avatars/{i}/hash.png");
            let url_a = format!("{base}?ex=100&is=1&hm=aaa");
            let url_b = format!("{base}?ex=999&is=2&hm=zzz");
            let p = remote_art::cache_path_for(&cache_dir, &url_a);
            if !p.is_file() {
                std::fs::write(&p, &tiny_png).expect("write avatar");
            }
            s.startup_disk_art.set(true);
            let img_a = s.remote_image_sized(&url_a, 128.0, 1.0);
            s.startup_disk_art.set(false);
            let img_b = s.remote_image_sized(&url_b, 128.0, 1.0);
            assert!(img_a.is_some());
            assert!(img_b.is_some());
            if let Some(ref ic) = s.image_cache {
                let raw = ic.rgba(64, 64, vec![42; 64 * 64 * 4]);
                s.images.borrow_mut().insert(
                    format!("synthetic-discord:{i}"),
                    Some(raw),
                    CacheRoom::Discord,
                    128.0,
                    1.0,
                );
            }
        }

        for i in 0..1_000usize {
            let cid = format!("chan-{}", i % 40);
            let msg = DiscordMessage {
                id: format!("msg-{i}"),
                channel_id: cid.clone(),
                author: DiscordUser {
                    id: "u1".into(),
                    username: "Alice".into(),
                    ..Default::default()
                },
                content: format!("hello {i}"),
                ..Default::default()
            };
            s.apply_host_event(HostEvent::DiscordMessage(Box::new(DiscordMessageEvent {
                kind: "create".into(),
                channel_id: cid.clone(),
                id: Some(format!("msg-{i}")),
                message: Some(msg),
            })));
            if i < 200 {
                s.apply_host_event(HostEvent::DiscordTyping(DiscordTypingEvent {
                    channel_id: cid,
                    user_id: format!("typer-{i}"),
                    name: "Bob".into(),
                }));
            }
        }

        let (entries, bytes, retained_count, retained_bytes) = s.cache_stats();
        let max_entries = s.images.borrow().max_entries();
        let max_bytes = s.images.borrow().max_bytes();
        assert!(entries <= max_entries, "{entries} > {max_entries}");
        assert!(bytes <= max_bytes, "{bytes} > {max_bytes}");
        assert!(
            retained_bytes <= max_bytes,
            "rune retained {retained_bytes} > {max_bytes} ({retained_count} entries)"
        );
        assert!(s.discord.chat.messages_by_channel.len() <= 12);
        for msgs in s.discord.chat.messages_by_channel.values() {
            assert!(msgs.len() <= 200);
        }
        assert!(s.discord.chat.typing_by_channel.len() <= 32);

        s.clock_secs = 20.0;
        s.switch_room(Room::Library);
        assert!(s.images.borrow().room_count(CacheRoom::Discord) > 0);
        let mut tx = Tx::default();
        s.sync_and_tick_notices(51.0, &mut tx);
        assert_eq!(s.images.borrow().room_count(CacheRoom::Discord), 0);
        assert!(s.discord.chat.messages_by_channel.is_empty());
        assert!(s.discord.members_by_guild.is_empty());
        assert!(s.discord.channels_by_guild.is_empty());

        s.on_rest(&mut tx);
        let (_, _, after_rest_retained, _) = s.cache_stats();
        assert_eq!(after_rest_retained, 0);

        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    fn local_art_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("exo-ui-local-art-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("art dir");
        dir
    }

    fn tiny_png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("encode png");
        out.into_inner()
    }

    #[test]
    fn local_art_steps_past_missing_candidates_as_the_decoder_reports_them() {
        let dir = local_art_dir("steps");
        let present = dir.join("c.png");
        std::fs::write(&present, tiny_png()).expect("write");
        let paths = vec![dir.join("a.png"), dir.join("b.png"), present];
        let mut s = AppState::default();
        s.install_waker(Arc::new(|| {}));
        let key = "test-art:steps".to_string();

        let mut asks = 0;
        let found = loop {
            asks += 1;
            assert!(asks <= paths.len(), "each ask moves past a candidate");
            let candidate = s
                .local_file_image(key.clone(), &paths, 128.0, 1.0, CacheRoom::Library)
                .expect("a candidate while the file that exists is ahead");
            if candidate.wait().is_ok() {
                break candidate;
            }
            assert!(s.images.borrow().stage(&key) < 2);
        };
        assert_eq!(s.images.borrow().stage(&key), 2);
        let again = s
            .local_file_image(key.clone(), &paths, 128.0, 1.0, CacheRoom::Library)
            .expect("cached");
        assert_eq!(again.id(), found.id());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cover_that_finishes_decoding_asks_for_the_view_again() {
        let dir = local_art_dir("settle");
        let present = dir.join("c.png");
        std::fs::write(&present, tiny_png()).expect("write");
        let mut s = AppState::default();
        s.install_waker(Arc::new(|| {}));
        assert_eq!(s.images.borrow_mut().settle_pending(), (false, false));
        let img = s
            .local_file_image(
                "test-art:settle".into(),
                &[present],
                128.0,
                1.0,
                CacheRoom::Library,
            )
            .expect("pending cover");
        img.wait().expect("decodes");
        assert_eq!(s.images.borrow_mut().settle_pending().1, false);
        assert_eq!(s.images.borrow_mut().settle_pending(), (false, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dark_logo_becomes_a_white_silhouette_and_a_light_one_is_left_alone() {
        let png = |rgb: [u8; 3]| {
            let mut out = std::io::Cursor::new(Vec::new());
            let mut img = image::RgbaImage::from_pixel(8, 4, image::Rgba([0, 0, 0, 0]));
            for x in 0..6 {
                img.put_pixel(x, 1, image::Rgba([rgb[0], rgb[1], rgb[2], 255]));
            }
            img.write_to(&mut out, image::ImageFormat::Png)
                .expect("png");
            out.into_inner()
        };
        let (w, h, rgba) = light_logo_rgba(&png([12, 12, 14])).expect("dark logo is relit");
        assert_eq!((w, h), (8, 4));
        assert_eq!(&rgba[4 * 8..4 * 8 + 4], &[255, 255, 255, 255]);
        assert_eq!(rgba[3], 0);
        assert!(light_logo_rgba(&png([240, 240, 240])).is_none());
        assert!(light_logo_rgba(b"not an image").is_none());
    }

    #[test]
    fn local_art_with_no_file_on_disk_ends_as_a_cached_miss() {
        let dir = local_art_dir("miss");
        let paths = vec![dir.join("a.png"), dir.join("b.png")];
        let mut s = AppState::default();
        s.install_waker(Arc::new(|| {}));
        let key = "test-art:miss".to_string();
        while let Some(img) =
            s.local_file_image(key.clone(), &paths, 128.0, 1.0, CacheRoom::Library)
        {
            assert!(img.wait().is_err());
        }
        assert!(s.images.borrow().is_failed(&key));
        assert!(
            s.local_file_image(key, &paths, 128.0, 1.0, CacheRoom::Library)
                .is_none()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_art_before_the_first_frame_picks_the_existing_file_at_once() {
        let dir = local_art_dir("startup");
        let present = dir.join("c.png");
        std::fs::write(&present, tiny_png()).expect("write");
        let paths = vec![dir.join("a.png"), dir.join("b.png"), present];
        let mut s = AppState::default();
        s.install_waker(Arc::new(|| {}));
        s.startup_disk_art.set(true);
        let img = s
            .local_file_image(
                "test-art:startup".into(),
                &paths,
                128.0,
                1.0,
                CacheRoom::Library,
            )
            .expect("existing file");
        s.startup_disk_art.set(false);
        img.wait().expect("decodes");
        assert_eq!(s.images.borrow().stage("test-art:startup"), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn leaving_library_reaches_idle_without_stuck_room_prune_wake() {
        let mut s = AppState::with_demo_games();
        s.clock_secs = 1.0;
        s.whats_new.auto_shown = true;
        s.lib.last_rescan_secs = 10_000.0;
        s.switch_room(Room::Apps);
        assert!(s.room_left_at.contains_key(&CacheRoom::Library));

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(|st, now, tx| {
            st.clock_secs = now;
            let mut changed = st.sync_and_tick_notices(now, tx);
            changed |= st.tick_library_with_tx(now, Some(tx));
            changed |= st.store_tick_with_tx(now, Some(tx));
            changed |= st.wp4_tick_with_tx(now, Some(tx));
            changed |= st.music_tick_with_tx(now, Some(tx));
            changed |= st.tick_power_guard_with_tx(now, Some(tx));
            changed |= st.tick_hw_sensors_with_tx(now, Some(tx));
            st.tick_audio_eq_polling_with_tx(now, Some(tx));
            st.tick_controller_watch_with_tx(now, Some(tx));
            changed |= st.tick_discord_typing(now, tx);
            changed
        });

        rt.frame(1.0);
        rt.settle_all();
        rt.frame(2.0);
        rt.frame(62.0);
        rt.settle_all();
        rt.frame(63.0);

        assert!(
            rt.wake_deadline().is_none(),
            "expected no pending wake 60s after leaving Library, got {:?}",
            rt.wake_deadline()
        );
    }

    #[test]
    fn dependent_timers_schedule_explicit_wakes() {
        let now = 100.0;

        let check_wake = |s: AppState, poll: fn(&mut AppState, f64, &mut Tx) -> bool, t: f64| {
            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1280.0, 800.0),
                rune::Env::new(true, 1.0),
            );
            rt.poll = Some(poll);
            rt.frame(t);
            rt.wake_deadline()
        };

        let mut s_store = AppState::default();
        s_store.room = Room::Store;
        s_store.store_ext.wishlist_checked_until = now + 3.0;
        assert!(
            check_wake(
                s_store,
                |st, t, tx| st.store_tick_with_tx(t, Some(tx)),
                now + 1.0
            )
            .is_some_and(|d| (d - (now + 3.0)).abs() < 0.01)
        );

        let mut s_wp4 = AppState::default();
        s_wp4.wp4.highlight_row = Some(("test-row", now + 3.0));
        assert!(
            check_wake(s_wp4, |st, t, tx| st.wp4_tick_with_tx(t, Some(tx)), now)
                .is_some_and(|d| (d - (now + 3.0)).abs() < 0.01)
        );

        let mut s_music = AppState::default();
        let now_ms = now_unix_ms();
        s_music.media.music_sleep_deadline_ms = Some(now_ms + 5_000);
        assert!(
            check_wake(s_music, |st, t, tx| st.music_tick_with_tx(t, Some(tx)), now)
                .is_some_and(|d| d > now)
        );

        let mut s_pg = AppState::default();
        s_pg.room = Room::ExoAi;
        s_pg.pc.power_guard_ui.last_poll_at = now;
        assert!(
            check_wake(
                s_pg,
                |st, t, tx| st.tick_power_guard_with_tx(t, Some(tx)),
                now + 0.1
            )
            .is_some_and(|d| d > now + 0.1)
        );

        let mut s_hw = AppState::default();
        s_hw.room = Room::ExoAi;
        s_hw.pc.hw_sensors_ui.last_poll_at = now;
        assert!(
            check_wake(
                s_hw,
                |st, t, tx| st.tick_hw_sensors_with_tx(t, Some(tx)),
                now + 0.2
            )
            .is_some_and(|d| d > now + 0.2)
        );
    }

    #[test]
    fn h12_island_and_h4_store_ticks_only_commit_on_visible_change() {
        let mut s_island = AppState::with_demo_games();
        s_island.discord.voice.state = "connected".into();
        s_island.island.call_started_at = Some(0.0);
        let mut rt_island = rune::Runtime::new(
            s_island,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt_island.check_live_only(false);
        rt_island.poll = Some(|st, now, tx| st.tick_island_timer(now, tx));
        rt_island.frame(0.0);
        rt_island.settle_all();
        rt_island.frame(0.016);
        let before_island = rune::commit_generation();
        for _ in 0..55 {
            rt_island.frame(0.016);
        }
        assert_eq!(rune::commit_generation() - before_island, 0);
        assert!(rt_island.wake_deadline().is_some_and(|d| d >= 1.0));
        rt_island.frame(0.20);
        assert_eq!(rune::commit_generation() - before_island, 1);

        let mut s_store = AppState::with_demo_games();
        s_store.room = Room::Store;
        s_store.store_home = Some(exo_rpc::StoreHome {
            ok: true,
            hero: vec![
                exo_rpc::StoreTile {
                    app_id: "10".into(),
                    name: "Alpha".into(),
                    ..Default::default()
                },
                exo_rpc::StoreTile {
                    app_id: "20".into(),
                    name: "Beta".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        s_store.store_ext.room_visible_since = Some(0.0);
        let mut rt_store = rune::Runtime::new(
            s_store,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt_store.check_live_only(false);
        rt_store.poll = Some(|st, now, tx| st.store_tick_with_tx(now, Some(tx)));
        rt_store.frame(0.0);
        rt_store.settle_all();
        rt_store.frame(0.016);
        let before_store = rune::commit_generation();
        for _ in 0..30 {
            rt_store.frame(0.1);
        }
        assert_eq!(rune::commit_generation() - before_store, 0);
        rt_store.frame(30.0);
        assert_eq!(rt_store.state.store_hero_index, 0);
        assert_eq!(rune::commit_generation() - before_store, 0);
    }

    #[test]
    fn h2_library_snapshot_computes_once_across_100_rebuilds_and_invalidates_on_mutations() {
        let mut s = AppState::with_demo_games();
        s.games = (0..500)
            .map(|i| {
                mk_game(
                    &format!("steam:{i}"),
                    &format!("Game {i:03}"),
                    i % 2 == 0,
                    true,
                    Some("2026-04-10T10:00:00Z"),
                )
            })
            .collect();
        s.settings.hidden_games = vec!["steam:5".into(), "steam:15".into()];
        s.settings.library_folders = vec![exo_rpc::LibraryFolder {
            id: "f1".into(),
            name: "Favorites".into(),
            color: Some("blue".into()),
            sort: None,
            art: None,
            games: vec!["steam:1".into(), "steam:2".into()],
        }];
        s.bump_library_revision();
        s.library_snapshot_builds.set(0);

        s.library_all_games = false;
        for _ in 0..100 {
            let _ = crate::library::view(&s, 1.0);
        }
        assert_eq!(s.library_snapshot_builds.get(), 1);

        s.library_all_games = true;
        for _ in 0..100 {
            let _ = crate::library::view(&s, 1.0);
        }
        assert_eq!(s.library_snapshot_builds.get(), 1);

        s.set_library_sort(LibrarySort::Title);
        for _ in 0..20 {
            let _ = crate::library::view(&s, 1.0);
        }
        assert_eq!(s.library_snapshot_builds.get(), 2);

        s.filters.push(LibraryChip::Installed);
        s.bump_library_revision();
        let _ = crate::library::view(&s, 1.0);
        assert_eq!(s.library_snapshot_builds.get(), 3);

        s.toggle_hide_game("steam:10");
        let _ = crate::library::view(&s, 1.0);
        assert_eq!(s.library_snapshot_builds.get(), 4);

        s.save_library_folders(Vec::new());
        let _ = crate::library::view(&s, 1.0);
        assert_eq!(s.library_snapshot_builds.get(), 5);

        s.apply_library(LibraryPayload {
            games: vec![mk_game("steam:999", "Fresh", true, true, None)],
            ..Default::default()
        });
        let _ = crate::library::view(&s, 1.0);
        assert_eq!(s.library_snapshot_builds.get(), 6);
    }

    #[test]
    fn h3_library_tile_hover_is_zero_commits_and_deck_handoff_debounces() {
        let mut s_grid = AppState::with_demo_games();
        s_grid.room = Room::Library;
        s_grid.library_all_games = true;
        let mut rt_grid = rune::Runtime::new(
            s_grid,
            crate::shell::view,
            (1440.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt_grid.check_live_only(false);
        rt_grid.frame(0.0);
        rt_grid.settle_all();
        rt_grid.frame(0.016);
        let tile_keys = [
            "tile-demo:cyberpunk",
            "tile-demo:cs2",
            "tile-demo:elden",
            "tile-demo:valorant",
        ];
        let centers: Vec<(f32, f32)> = tile_keys.iter().filter_map(|k| rt_grid.find(k)).collect();
        assert!(centers.len() >= 3);
        let before_grid = rune::commit_generation();
        let skips_before = rt_grid.live_only_events();
        for &(cx, cy) in &centers {
            rt_grid.pointer_move(cx, cy);
            rt_grid.frame(0.016);
        }
        rt_grid.pointer_move(4.0, 4.0);
        rt_grid.frame(0.016);
        assert_eq!(rune::commit_generation() - before_grid, 0);
        assert!(rt_grid.live_only_events() > skips_before);
        assert!(rt_grid.state.hovered_cover_key.is_none());

        let mut s_deck = AppState::with_demo_games();
        s_deck.room = Room::Library;
        s_deck.library_all_games = false;
        s_deck.selected_game_id = Some("demo:cyberpunk".into());
        let mut rt_deck = rune::Runtime::new(
            s_deck,
            crate::shell::view,
            (1440.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt_deck.check_live_only(false);
        rt_deck.poll = Some(|st, now, tx| st.tick_deck_hover_handoff(now, tx));
        rt_deck.frame(0.0);
        rt_deck.settle_all();
        rt_deck.frame(0.016);
        let (cs2_x, cs2_y) = rt_deck.find("tile-demo:cs2").expect("cs2 tile");
        let (elden_x, elden_y) = rt_deck.find("tile-demo:elden").expect("elden tile");
        let before_deck = rune::commit_generation();
        rt_deck.pointer_move(cs2_x, cs2_y);
        rt_deck.frame(0.016);
        rt_deck.pointer_move(elden_x, elden_y);
        rt_deck.frame(0.016);
        assert_eq!(rune::commit_generation() - before_deck, 0);
        assert_eq!(
            rt_deck.state.selected_game_id.as_deref(),
            Some("demo:cyberpunk")
        );
        assert!(rt_deck.wake_deadline().is_some());
        rt_deck.frame(0.16);
        assert_eq!(rune::commit_generation() - before_deck, 1);
        assert_eq!(
            rt_deck.state.selected_game_id.as_deref(),
            Some("demo:elden")
        );
    }

    #[test]
    fn m1_m6_m17_art_settling_scale_budget_logo_lru_and_chain() {
        let mut s = AppState::with_demo_games();
        s.install_waker(Arc::new(|| {}));
        s.room = Room::Library;

        s.sync_budget_for_scale(2.0);
        let hidpi_budget = s.images.borrow().max_bytes();
        assert_eq!(hidpi_budget, 320 << 20);
        assert_eq!(s.effective_scale(), 2.0);
        s.sync_budget_for_scale(1.0);
        assert_eq!(s.images.borrow().max_bytes(), hidpi_budget);
        assert_eq!(s.effective_scale(), 2.0);

        let (store_img, lib_a, lib_b, fallback_img) = {
            let ic = s.image_cache.as_ref().expect("image cache");
            let store_img = ic.rgba(2, 2, vec![1; 16]);
            let lib_a = ic.rgba(2, 2, vec![2; 16]);
            let lib_b = ic.rgba(2, 2, vec![3; 16]);
            let fallback_img = ic.rgba(2, 2, vec![9; 16]);
            (store_img, lib_a, lib_b, fallback_img)
        };
        let _ = store_img.wait();
        s.images.borrow_mut().insert(
            "store-1".into(),
            Some(store_img),
            CacheRoom::Store,
            64.0,
            2.0,
        );
        let mut tx = Tx::default();
        assert!(!s.tick_art(1.0, &mut tx));

        let _ = lib_a.wait();
        let _ = lib_b.wait();
        s.images
            .borrow_mut()
            .insert("lib-a".into(), Some(lib_a), CacheRoom::Library, 64.0, 2.0);
        s.images
            .borrow_mut()
            .insert("lib-b".into(), Some(lib_b), CacheRoom::Library, 64.0, 2.0);
        assert!(s.tick_art(1.0, &mut tx));
        assert!(!s.tick_art(1.05, &mut tx));

        let mut opaque_png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 10, 10, 255]))
            .write_to(&mut opaque_png, image::ImageFormat::Png)
            .expect("png");
        assert!(light_logo_rgba(&opaque_png.into_inner()).is_none());

        let url1 = "https://cdn.cloudflare.steamstatic.com/steam/apps/1/library_hero.jpg";
        let url2 = "https://cdn.cloudflare.steamstatic.com/steam/apps/1/library_hero_2x.jpg";
        let c1 = remote_art::canonical_cache_key(url1);
        let c2 = remote_art::canonical_cache_key(url2);
        let k1 = format!("rem:{c1}@480");
        let k2 = format!("rem:{c2}@480");
        assert!(
            s.remote_image_chain(&[url1, url2], 480.0, 1.0, CacheRoom::Library)
                .is_none()
        );
        assert!(!s.images.borrow().is_failed(&k2));
        s.images
            .borrow_mut()
            .insert(k1, None, CacheRoom::Library, 480.0, 1.0);
        let _ = fallback_img.wait();
        s.images.borrow_mut().insert(
            k2,
            Some(fallback_img.clone()),
            CacheRoom::Library,
            480.0,
            1.0,
        );
        let landed = s
            .remote_image_chain(&[url1, url2], 480.0, 1.0, CacheRoom::Library)
            .expect("advances to second candidate after first fails");
        assert_eq!(landed.id(), fallback_img.id());

        let url3 = "https://cdn.cloudflare.steamstatic.com/steam/apps/1/errored.jpg";
        let c3 = remote_art::canonical_cache_key(url3);
        let k3 = format!("rem:{c3}@480");
        let bad_img =
            s.image_cache
                .as_ref()
                .expect("image cache")
                .load_capped(vec![0, 1, 2, 3], 480.0, 1.0);
        let _ = bad_img.wait();
        assert!(bad_img.error().is_some());
        s.images
            .borrow_mut()
            .insert(k3.clone(), Some(bad_img), CacheRoom::Library, 480.0, 1.0);
        assert!(
            s.remote_image_in_room(url3, 480.0, 1.0, CacheRoom::Library)
                .is_none()
        );
        assert!(s.images.borrow().is_failed(&k3));
    }

    #[test]
    fn m2_m4_web_host_input_zero_commits_and_controller_jitter_coalesced() {
        let mut s = AppState::with_demo_games();
        s.web_host.active = Some(crate::web_host::WebSurfaceKind::StorePage {
            url: "https://store.steampowered.com".into(),
            title: "Steam".into(),
        });
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.check_live_only(false);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.016);
        let (cx, cy) = rt
            .find("web-host-viewport")
            .expect("web-host-viewport center");
        let before = rune::commit_generation();
        let skips_before = rt.live_only_events();
        for i in 0..10 {
            rt.pointer_move(cx + i as f32 * 2.0, cy);
            rt.frame(0.016);
        }
        rt.pointer_down(cx, cy);
        rt.frame(0.016);
        for i in 1..=8 {
            rt.pointer_move(cx + i as f32 * 4.0, cy + i as f32);
            rt.frame(0.016);
        }
        rt.pointer_up(cx + 32.0, cy + 8.0);
        rt.frame(0.016);
        assert_eq!(rune::commit_generation() - before, 0);
        assert!(rt.live_only_events() >= skips_before + 18);

        let mut s_ctrl = AppState::with_demo_games();
        s_ctrl.room = Room::Devices;
        s_ctrl.pc.controller_ui.watching_id = Some("pad-1".into());
        let mk_ev = |lx: u8, extras: u32| exo_rpc::ControllerStateEvent {
            id: "pad-1".into(),
            lx,
            ly: 128,
            rx: 128,
            ry: 128,
            l2: 0,
            r2: 0,
            profile: None,
            stop_l: None,
            stop_r: None,
            battery: Some(90),
            charging: false,
            extras,
        };
        assert!(s_ctrl.apply_host_event(HostEvent::ControllerState(mk_ev(128, 0))));
        let mut jitter_commits = 0usize;
        for i in 0..20u8 {
            let lx = if i % 2 == 0 { 129 } else { 128 };
            if s_ctrl.apply_host_event(HostEvent::ControllerState(mk_ev(lx, 0))) {
                jitter_commits += 1;
            }
        }
        assert_eq!(jitter_commits, 0);
        assert!(s_ctrl.apply_host_event(HostEvent::ControllerState(mk_ev(128, 1))));
    }

    #[test]
    fn l2_l9_any_game_running_and_bounded_caches() {
        let mut s = AppState::with_demo_games();
        assert!(!s.any_game_running);
        s.apply_game_run_state(GameRunStateEvent {
            id: "demo:cyberpunk".into(),
            is_running: true,
            can_stop: true,
        });
        assert!(s.any_game_running);
        s.apply_launch_status(LaunchStatusEvent {
            game_id: "demo:cyberpunk".into(),
            phase: "stopped".into(),
            ok: true,
            ..Default::default()
        });
        assert!(!s.any_game_running);

        for _ in 0..100 {
            s.media
                .music_history
                .push(crate::media_state::MusicNav::Home);
        }
        for i in 0..260 {
            s.media.music_queue_history.push(exo_rpc::PlayerTrack {
                title: format!("t{i}"),
                ..Default::default()
            });
            s.media.music_match_cache.insert(format!("k{i}"), None);
        }
        for i in 0..100 {
            s.discord
                .chat
                .dm_profile_cache
                .insert(format!("u{i}"), exo_rpc::DiscordProfileReply::default());
        }
        for i in 0..180 {
            s.discord
                .admin
                .person_cache
                .insert(("g1".into(), format!("u{i}")), json!({}));
        }
        for i in 0..300 {
            s.pc.app_icons
                .insert(format!("app{i}"), "data:image/png;base64,AA==".into());
        }
        s.discord.active_channel_id = Some("ch-keep".into());
        for c in 0..20 {
            let cid = if c == 0 {
                "ch-keep".to_string()
            } else {
                format!("ch-{c}")
            };
            let msgs: Vec<exo_rpc::DiscordMessage> = (0..260)
                .map(|m| exo_rpc::DiscordMessage {
                    id: format!("m-{m}"),
                    channel_id: cid.clone(),
                    ..Default::default()
                })
                .collect();
            s.discord.chat.messages_by_channel.insert(cid, msgs);
        }

        s.enforce_cache_bounds();

        assert!(s.media.music_history.len() <= MAX_MUSIC_HISTORY);
        assert!(s.media.music_queue_history.len() <= MAX_MUSIC_QUEUE_HISTORY);
        assert!(s.media.music_match_cache.len() <= MAX_MUSIC_MATCH_CACHE);
        assert!(s.discord.chat.dm_profile_cache.len() <= MAX_DM_PROFILE_CACHE);
        assert!(s.discord.admin.person_cache.len() <= MAX_PERSON_CACHE);
        assert!(s.pc.app_icons.len() <= MAX_APP_ICONS_ENTRIES);
        assert!(s.discord.chat.messages_by_channel.len() <= MAX_DISCORD_CHANNELS_CACHED);
        assert!(s.discord.chat.messages_by_channel.contains_key("ch-keep"));
        let kept = &s.discord.chat.messages_by_channel["ch-keep"];
        assert_eq!(kept.len(), MAX_DISCORD_MESSAGES_PER_CHANNEL);
        assert_eq!(kept.last().map(|m| m.id.as_str()), Some("m-259"));
    }

    #[test]
    fn item9_dismiss_top_layer_closes_innermost_first_and_captures_lightbox_blocks_keys() {
        let mut s = AppState::with_demo_games();
        let mut tx = Tx::default();

        s.settings_open = true;
        s.wp4.account_menu_store = Some("steam".into());
        s.open_context_menu(ContextMenuTarget::DiscordStatusMenu, 10.0, 10.0);
        s.open_dropdown = Some(OpenDropdown::TextSize);
        assert!(s.discord.status_menu_open);

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.context_menu.is_none());
        assert!(!s.discord.status_menu_open);
        assert!(s.open_dropdown.is_some());

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.open_dropdown.is_none());
        assert!(s.wp4.account_menu_store.is_some());

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.wp4.account_menu_store.is_none());
        assert!(s.settings_open);

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(!s.settings_open);

        s.enter_select_mode();
        s.lib.select_folder_menu_open = true;
        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(!s.lib.select_folder_menu_open);
        assert!(s.lib.selecting);
        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(!s.lib.selecting);

        s.open_new_folder_sheet(vec!["demo:cyberpunk".into()]);
        if let Some(ref mut sheet) = s.lib.folder_sheet {
            sheet.name.text = "Renamed".into();
        }
        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.lib.folder_sheet.is_some());
        assert!(s.is_confirm_armed("folder-sheet-discard"));
        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.lib.folder_sheet.is_none());

        s.room = Room::Discord;
        s.discord.inbox_open = true;
        s.discord.dm_search_open = true;
        s.discord.dm_search_query.text = "alex".into();
        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(!s.discord.inbox_open);
        assert!(s.discord.dm_search_open);
        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(!s.discord.dm_search_open);
        assert!(s.discord.dm_search_query.text.is_empty());

        s.media.captures_open = true;
        s.media.open_capture_id = Some("cap-1".into());
        s.media.lightbox.open(0);
        let ev = rune::KeyEvent {
            key: rune::Key::Right,
            mods: rune::Mods::default(),
        };
        assert!(!s.handle_captures_key(&ev, &mut tx));
    }

    #[test]
    fn followup_dismiss_layers_and_discord_mic_test_stop_on_room_leave() {
        let mut s = AppState::with_demo_games();
        let mut tx = Tx::default();

        s.settings_open = true;
        s.wp4.account_menu_store = Some("steam".into());
        s.wp4.account_menu_confirm_id = Some("acc-1".into());
        s.discord.voice_ui.ringing_channel_id = Some("dm-ring".into());

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.wp4.account_menu_store.is_none());
        assert!(s.wp4.account_menu_confirm_id.is_none());
        assert!(s.settings_open);
        assert_eq!(
            s.discord.voice_ui.ringing_channel_id.as_deref(),
            Some("dm-ring")
        );

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(!s.settings_open);
        assert_eq!(
            s.discord.voice_ui.ringing_channel_id.as_deref(),
            Some("dm-ring")
        );

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.discord.voice_ui.ringing_channel_id.is_none());

        s.room = Room::Devices;
        s.pc.selected_device_id = Some("dev:audio".into());
        s.pc.audio_ui.headphone_picker_open = true;
        s.pc.audio_ui.open_picker = Some("audio-fmt-out".into());
        s.pc.controller_ui.open_choice = Some("vibration".into());
        s.open_profile_editor(None);
        if let Some(ref mut ed) = s.pc.controller_ui.profile_editor {
            ed.game_picker_open = true;
            ed.open_choice = Some("light".into());
        }

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(
            s.pc.controller_ui
                .profile_editor
                .as_ref()
                .is_some_and(|e| e.open_choice.is_none() && e.game_picker_open)
        );
        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(
            s.pc.controller_ui
                .profile_editor
                .as_ref()
                .is_some_and(|e| !e.game_picker_open)
        );
        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.pc.controller_ui.profile_editor.is_none());

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(!s.pc.audio_ui.headphone_picker_open);
        assert!(s.pc.selected_device_id.is_some());

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.pc.audio_ui.open_picker.is_none());
        assert!(s.pc.selected_device_id.is_some());

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.pc.controller_ui.open_choice.is_none());
        assert!(s.pc.selected_device_id.is_some());

        assert!(s.dismiss_top_layer_tx(&mut tx));
        assert!(s.pc.selected_device_id.is_none());

        s.switch_room_without_history(Room::Discord);
        s.discord.settings_ext.mic_test_active = true;
        s.discord.settings_ext.mic_monitor_on = true;
        s.switch_room_without_history(Room::Library);
        assert!(!s.discord.settings_ext.mic_test_active);
        assert!(!s.discord.settings_ext.mic_monitor_on);
    }

    #[test]
    fn shop_mixed_art_reaches_idle_without_refetch_loop() {
        use exo_rpc::{
            DiscordShopCatalog, DiscordShopCategory, DiscordShopItem, DiscordShopProduct,
        };
        use std::sync::Mutex;

        thread_local! {
            static SHOP_REPRO_REBUILDS: Cell<usize> = const { Cell::new(0) };
        }
        fn counted_shop_view(st: &AppState, cx: &mut rune::Cx<AppState>) -> rune::El {
            SHOP_REPRO_REBUILDS.with(|c| c.set(c.get() + 1));
            crate::shell::view(st, cx)
        }
        SHOP_REPRO_REBUILDS.with(|c| c.set(0));

        let cache_dir =
            std::env::temp_dir().join(format!("exo-ui-shop-repro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");

        let valid_png = tiny_png();
        let corrupt_bytes = b"\x89PNG\r\n\x1a\ncorrupt-payload-not-decodable".to_vec();
        let fetch_counts: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
        let counts_cb = Arc::clone(&fetch_counts);

        let mut products = Vec::new();
        for i in 0..450usize {
            let item = match i % 3 {
                0 => DiscordShopItem {
                    kind: 0,
                    sku_id: format!("100000{i:04}"),
                    asset: Some(format!("a_ok_{i:04}")),
                    ..Default::default()
                },
                1 => DiscordShopItem {
                    kind: 1,
                    sku_id: format!("200000{i:04}"),
                    thumbnail_preview_src: Some(format!(
                        "https://cdn.discordapp.com/assets/shop/fail_{i:04}.png"
                    )),
                    ..Default::default()
                },
                _ => DiscordShopItem {
                    kind: 2,
                    sku_id: format!("300000{i:04}"),
                    asset: Some(format!("nameplates/bad_{i:04}/")),
                    ..Default::default()
                },
            };
            products.push(DiscordShopProduct {
                sku_id: format!("prod-{i:04}"),
                name: format!("Collectible {i:04}"),
                kind: 0,
                items: vec![item],
                ..Default::default()
            });
        }

        let mut s = AppState::with_demo_games();
        s.remote_cache_dir = Some(cache_dir.clone());
        s.install_waker(Arc::new(|| {}));
        s.room = Room::Discord;
        s.discord.shop_open = true;
        s.discord.admin.shop_catalog = Some(DiscordShopCatalog {
            categories: vec![DiscordShopCategory {
                sku_id: "cat-featured".into(),
                name: "Featured".into(),
                products,
                ..Default::default()
            }],
        });
        s.test_remote_fetcher = Some(Arc::new(move |url, dir| {
            let mut map = counts_cb.lock().expect("lock");
            *map.entry(url.to_string()).or_insert(0) += 1;
            drop(map);
            if url.contains("fail_") || url.contains("/200000") {
                return None;
            }
            let path = remote_art::cache_path_for(dir, url);
            if url.contains("bad_") || url.contains("/300000") {
                let _ = std::fs::write(&path, &corrupt_bytes);
                return Some(path);
            }
            let _ = std::fs::write(&path, &valid_png);
            Some(path)
        }));

        let mut rt = rune::Runtime::new(
            s,
            counted_shop_view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut Tx| {
            let notices = st.sync_and_tick_notices(now, tx);
            let art = st.tick_art(now, tx);
            let typing = st.tick_discord_typing(now, tx);
            notices || art || typing
        });

        let gen0 = rune::commit_generation();
        rt.frame(0.0);
        let mut commits_before_last_sec = 0u64;
        for step in 1..=300usize {
            if step == 240 {
                commits_before_last_sec = rune::commit_generation() - gen0;
            }
            rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(1));
        }

        let total_commits = rune::commit_generation() - gen0;
        let last_sec_commits = total_commits - commits_before_last_sec;
        let total_rebuilds = SHOP_REPRO_REBUILDS.with(Cell::get);
        let wake = rt.wake_deadline();
        let pending_completions = rt.state.test_remote_completions.borrow().len();
        let counts = fetch_counts.lock().expect("lock").clone();
        let unique_urls = counts.len();
        let total_fetches: usize = counts.values().sum();
        let max_per_url = counts.values().copied().max().unwrap_or(0);
        let multi_fetched = counts.values().filter(|&&c| c > 1).count();

        eprintln!(
            "SHOP_REPRO commits={total_commits} last_sec_commits={last_sec_commits} rebuilds={total_rebuilds} unique_urls={unique_urls} total_fetches={total_fetches} max_per_url={max_per_url} multi_fetched={multi_fetched} wake={wake:?} pending_completions={pending_completions}"
        );

        let _ = std::fs::remove_dir_all(&cache_dir);

        assert!(
            max_per_url <= 1,
            "URL fetched repeatedly: max_per_url={max_per_url}, total_fetches={total_fetches}, unique_urls={unique_urls}, commits={total_commits}, last_sec_commits={last_sec_commits}"
        );
        assert_eq!(
            last_sec_commits, 0,
            "commits did not settle in last second: last_sec_commits={last_sec_commits}, total_commits={total_commits}"
        );
        assert_eq!(pending_completions, 0);
        assert!(
            wake.is_none(),
            "runtime stayed awake after settling: wake={wake:?}"
        );
    }

    #[test]
    fn unvirtualized_over_budget_remote_images_do_not_thrash_or_loop() {
        use std::sync::Mutex;

        fn unvirtualized_grid_view(st: &AppState, _cx: &mut rune::Cx<AppState>) -> rune::El {
            let mut grid = rune::col().w_full();
            for i in 0..450usize {
                let url = match i % 3 {
                    0 => format!("https://cdn.discordapp.com/assets/shop/unvirt_ok_{i:04}.png"),
                    1 => format!("https://cdn.discordapp.com/assets/shop/unvirt_fail_{i:04}.png"),
                    _ => format!("https://cdn.discordapp.com/assets/shop/unvirt_bad_{i:04}.png"),
                };
                let _ = st.remote_image_sized(&url, 88.0, 1.0);
                grid = grid.child(rune::el().size(8.0, 8.0));
            }
            grid
        }

        let cache_dir =
            std::env::temp_dir().join(format!("exo-ui-unvirt-thrash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");

        let valid_png = tiny_png();
        let corrupt_bytes = b"\x89PNG\r\n\x1a\ncorrupt-payload-not-decodable".to_vec();
        let fetch_counts: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
        let counts_cb = Arc::clone(&fetch_counts);

        let mut s = AppState::with_demo_games();
        s.remote_cache_dir = Some(cache_dir.clone());
        s.install_waker(Arc::new(|| {}));
        s.room = Room::Discord;
        s.test_remote_fetcher = Some(Arc::new(move |url, dir| {
            let mut map = counts_cb.lock().expect("lock");
            *map.entry(url.to_string()).or_insert(0) += 1;
            drop(map);
            if url.contains("unvirt_fail_") {
                return None;
            }
            let path = remote_art::cache_path_for(dir, url);
            if url.contains("unvirt_bad_") {
                let _ = std::fs::write(&path, &corrupt_bytes);
                return Some(path);
            }
            let _ = std::fs::write(&path, &valid_png);
            Some(path)
        }));

        let mut rt = rune::Runtime::new(
            s,
            unvirtualized_grid_view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.tick_art(now, tx));

        let gen0 = rune::commit_generation();
        rt.frame(0.0);
        let mut commits_before_last_sec = 0u64;
        for step in 1..=300usize {
            if step == 240 {
                commits_before_last_sec = rune::commit_generation() - gen0;
            }
            rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(1));
        }
        let total_commits = rune::commit_generation() - gen0;
        let last_sec_commits = total_commits - commits_before_last_sec;
        let counts = fetch_counts.lock().expect("lock").clone();
        let max_per_url = counts.values().copied().max().unwrap_or(0);
        let wake = rt.wake_deadline();

        let _ = std::fs::remove_dir_all(&cache_dir);

        assert_eq!(counts.len(), 450);
        assert_eq!(max_per_url, 1);
        assert_eq!(last_sec_commits, 0);
        assert_eq!(rt.state.images.borrow().pending_len(), 0);
        assert!(wake.is_none(), "expected idle wake=None, got {wake:?}");
    }

    #[test]
    fn remote_image_failure_backoff_explicit_retry_room_reentry_and_cooldown() {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicBool, Ordering};

        let cache_dir =
            std::env::temp_dir().join(format!("exo-ui-retry-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");

        let valid_png = tiny_png();
        let corrupt_bytes = b"\x89PNG\r\n\x1a\ntruncated".to_vec();
        let succeed_now = Arc::new(AtomicBool::new(false));
        let succeed_cb = Arc::clone(&succeed_now);
        let counts: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
        let counts_cb = Arc::clone(&counts);

        const URL_FAIL: &str = "https://cdn.discordapp.com/assets/shop/retry_http.png";
        const URL_CORRUPT: &str = "https://cdn.discordapp.com/assets/shop/retry_corrupt.png";

        let mut s = AppState::with_demo_games();
        s.remote_cache_dir = Some(cache_dir.clone());
        s.install_waker(Arc::new(|| {}));
        s.room = Room::Discord;
        s.test_remote_fetcher = Some(Arc::new(move |url, dir| {
            let mut m = counts_cb.lock().expect("lock");
            *m.entry(url.to_string()).or_insert(0) += 1;
            drop(m);
            let path = remote_art::cache_path_for(dir, url);
            if succeed_cb.load(Ordering::Relaxed) {
                let _ = std::fs::write(&path, &valid_png);
                return Some(path);
            }
            if url.contains("retry_http") {
                return None;
            }
            let _ = std::fs::write(&path, &corrupt_bytes);
            Some(path)
        }));

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                let _ = st.remote_image_sized(URL_FAIL, 88.0, 1.0);
                let _ = st.remote_image_sized(URL_CORRUPT, 88.0, 1.0);
                rune::el().size(64.0, 64.0)
            },
            (640.0, 480.0),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.tick_art(now, tx));

        rt.frame(0.0);
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(1));
        }

        assert_eq!(counts.lock().expect("lock").get(URL_FAIL).copied(), Some(1));
        assert_eq!(
            counts.lock().expect("lock").get(URL_CORRUPT).copied(),
            Some(1)
        );
        assert!(
            !remote_art::cache_path_for(&cache_dir, URL_CORRUPT).exists(),
            "corrupt cached file must be deleted on decode failure"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "expected idle wake=None, got {:?}",
            rt.wake_deadline()
        );

        rt.update(|st, _| {
            let _ = st.remote_image_sized(URL_FAIL, 88.0, 1.0);
            let _ = st.remote_image_sized(URL_CORRUPT, 88.0, 1.0);
        });
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(counts.lock().expect("lock").get(URL_FAIL).copied(), Some(1));
        assert_eq!(
            counts.lock().expect("lock").get(URL_CORRUPT).copied(),
            Some(1)
        );

        succeed_now.store(true, Ordering::Relaxed);
        rt.update(|st, _| st.retry_remote_image(URL_FAIL, 88.0));
        for _ in 0..45 {
            rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(counts.lock().expect("lock").get(URL_FAIL).copied(), Some(2));
        assert_eq!(
            counts.lock().expect("lock").get(URL_CORRUPT).copied(),
            Some(1)
        );
        let ready_fail = rt.state.remote_image_sized(URL_FAIL, 88.0, 1.0);
        assert!(
            ready_fail
                .as_ref()
                .is_some_and(|i| i.is_ready() && i.error().is_none())
        );

        rt.update(|st, _| {
            st.switch_room_without_history(Room::Library);
            st.switch_room_without_history(Room::Discord);
        });
        for _ in 0..45 {
            rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            counts.lock().expect("lock").get(URL_CORRUPT).copied(),
            Some(2)
        );
        let ready_corrupt = rt.state.remote_image_sized(URL_CORRUPT, 88.0, 1.0);
        assert!(
            ready_corrupt
                .as_ref()
                .is_some_and(|i| i.is_ready() && i.error().is_none())
        );

        let url_cool = "https://cdn.discordapp.com/assets/shop/retry_http_cool.png";
        succeed_now.store(false, Ordering::Relaxed);
        let _ = rt.state.remote_image_sized(url_cool, 88.0, 1.0);
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(counts.lock().expect("lock").get(url_cool).copied(), Some(1));
        rt.state.images.borrow_mut().expire_failures_for_test();
        succeed_now.store(true, Ordering::Relaxed);
        let _ = rt.state.remote_image_sized(url_cool, 88.0, 1.0);
        for _ in 0..45 {
            rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(counts.lock().expect("lock").get(url_cool).copied(), Some(2));
        let ready_cool = rt.state.remote_image_sized(url_cool, 88.0, 1.0);
        assert!(
            ready_cool
                .as_ref()
                .is_some_and(|i| i.is_ready() && i.error().is_none())
        );
        assert!(
            rt.wake_deadline().is_none(),
            "expected idle wake=None after cooldown retry, got {:?}",
            rt.wake_deadline()
        );

        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    fn art_test_state(
        tag: &str,
    ) -> (
        AppState,
        std::path::PathBuf,
        Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        let cache_dir = std::env::temp_dir().join(format!("exo-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");
        let fetched: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let log = Arc::clone(&fetched);
        let png = tiny_png();
        let mut s = AppState::with_demo_games();
        s.remote_cache_dir = Some(cache_dir.clone());
        s.install_waker(Arc::new(|| {}));
        s.room = Room::Discord;
        s.test_remote_fetcher = Some(Arc::new(move |url, dir| {
            log.lock().expect("lock").push(url.to_string());
            let path = remote_art::cache_path_for(dir, url);
            let _ = std::fs::write(&path, &png);
            Some(path)
        }));
        (s, cache_dir, fetched)
    }

    fn steam_game(s: &AppState, app: &str) -> Game {
        let mut g = s.games[0].clone();
        g.id = format!("demo:art-{app}");
        g.includes.clear();
        g.variants.clear();
        g.cover_url = None;
        g.hero_url = None;
        g.launch_target = Some(format!("steam://rungameid/{app}"));
        g
    }

    #[test]
    fn a_game_logo_landing_while_discord_is_open_repaints_discord() {
        let (mut s, cache_dir, fetched) = art_test_state("logo-room");
        let game = steam_game(&s, "730");
        assert!(s.logo_image(&game, 1.0, s.current_cache_room()).is_none());
        assert_eq!(fetched.lock().expect("lock").len(), 1);
        let done: Vec<TestRemoteCompletion> =
            s.test_remote_completions.borrow_mut().drain(..).collect();
        assert_eq!(done.len(), 1);
        for c in done {
            assert_eq!(
                c.room,
                CacheRoom::Discord,
                "the logo is fetched for the room that asked"
            );
            assert!(
                s.finish_remote_image_fetch(
                    &c.url,
                    &c.inflight_key,
                    c.key_owned,
                    c.dim,
                    c.scale,
                    c.room,
                    c.fetched,
                ),
                "a logo that lands while Discord is open repaints Discord"
            );
        }
        assert!(s.logo_image(&game, 1.0, s.current_cache_room()).is_some());
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn tile_art_uses_disk_art_first_and_fetches_one_candidate_at_a_time() {
        let (mut s, cache_dir, fetched) = art_test_state("tile-art");
        let covers = cache_dir.join("covers");
        std::fs::create_dir_all(&covers).expect("covers");
        s.art_base.covers_dir = Some(covers.to_string_lossy().into_owned());
        let on_disk = steam_game(&s, "570");
        let hero = s.art_base.hero_paths(&on_disk)[0].clone();
        std::fs::write(&hero, tiny_png()).expect("hero on disk");
        let room = s.current_cache_room();
        assert!(matches!(
            s.game_art_in(Some(&on_disk), None, true, 640.0, 1.0, room),
            RemoteImageStatus::Loaded(_)
        ));
        assert!(
            fetched.lock().expect("lock").is_empty(),
            "art already on disk is never fetched"
        );

        let mut remote = steam_game(&s, "1091500");
        remote.hero_url = Some("https://cdn.discordapp.com/assets/tile/hero.png".into());
        let album = "https://i.scdn.co/image/album";
        for _ in 0..3 {
            assert!(matches!(
                s.game_art_in(Some(&remote), Some(album), true, 640.0, 1.0, room),
                RemoteImageStatus::Loading
            ));
        }
        assert_eq!(
            fetched.lock().expect("lock").as_slice(),
            ["https://cdn.discordapp.com/assets/tile/hero.png"],
            "only the first candidate is in flight"
        );
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn tile_art_with_no_candidates_reports_failed_not_loading() {
        let (s, cache_dir, fetched) = art_test_state("tile-none");
        let room = s.current_cache_room();
        assert!(matches!(
            s.game_art_in(None, None, true, 640.0, 1.0, room),
            RemoteImageStatus::Failed
        ));
        assert!(fetched.lock().expect("lock").is_empty());
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn remote_image_chain_advances_once_across_failed_and_corrupt_candidates() {
        use std::sync::Mutex;

        let cache_dir =
            std::env::temp_dir().join(format!("exo-ui-chain-advance-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");

        let valid_png = tiny_png();
        let corrupt_bytes = b"\x89PNG\r\n\x1a\ntruncated".to_vec();
        let counts: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
        let counts_cb = Arc::clone(&counts);

        const C0: &str = "https://cdn.discordapp.com/assets/shop/chain_http_fail.png";
        const C1: &str = "https://cdn.discordapp.com/assets/shop/chain_corrupt.png";
        const C2: &str = "https://cdn.discordapp.com/assets/shop/chain_good.png";

        let mut s = AppState::with_demo_games();
        s.remote_cache_dir = Some(cache_dir.clone());
        s.install_waker(Arc::new(|| {}));
        s.room = Room::Discord;
        s.test_remote_fetcher = Some(Arc::new(move |url, dir| {
            let mut m = counts_cb.lock().expect("lock");
            *m.entry(url.to_string()).or_insert(0) += 1;
            drop(m);
            if url == C0 {
                return None;
            }
            let path = remote_art::cache_path_for(dir, url);
            if url == C1 {
                let _ = std::fs::write(&path, &corrupt_bytes);
                return Some(path);
            }
            let _ = std::fs::write(&path, &valid_png);
            Some(path)
        }));

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                let _ = st.remote_image_chain(&[C0, C1, C2], 180.0, 1.0, CacheRoom::Discord);
                rune::el().size(64.0, 64.0)
            },
            (640.0, 480.0),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.tick_art(now, tx));

        rt.frame(0.0);
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(1));
        }

        let map = counts.lock().expect("lock").clone();
        assert_eq!(map.get(C0).copied(), Some(1));
        assert_eq!(map.get(C1).copied(), Some(1));
        assert_eq!(map.get(C2).copied(), Some(1));
        let final_img = rt
            .state
            .remote_image_chain(&[C0, C1, C2], 180.0, 1.0, CacheRoom::Discord);
        assert!(
            final_img
                .as_ref()
                .is_some_and(|i| i.is_ready() && i.error().is_none())
        );
        assert!(rt.wake_deadline().is_none());

        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn all_main_rooms_reach_idle_with_failing_and_undecodable_images() {
        use exo_rpc::{
            DiscordDm, DiscordFriend, DiscordShopCatalog, DiscordShopCategory, DiscordShopItem,
            DiscordShopProduct, MusicPlayback, PlayerCard, PlayerSection, StoreArt, StoreHome,
            StoreShelf, StoreTile,
        };
        use std::sync::Mutex;

        let cache_dir =
            std::env::temp_dir().join(format!("exo-ui-all-rooms-idle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");

        let valid_png = tiny_png();
        let corrupt_bytes = b"\x89PNG\r\n\x1a\ncorrupt-payload-not-decodable".to_vec();

        let make_url = |tag: &str, i: usize| -> String {
            match i % 3 {
                0 => format!("https://cdn.discordapp.com/assets/guard/{tag}_ok_{i:02}.png"),
                1 => format!("https://cdn.discordapp.com/assets/guard/{tag}_fail_{i:02}.png"),
                _ => format!("https://cdn.discordapp.com/assets/guard/{tag}_bad_{i:02}.png"),
            }
        };

        let run_room = |label: &str, configure: &dyn Fn(&mut AppState)| {
            let counts: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
            let counts_cb = Arc::clone(&counts);
            let ok_png = valid_png.clone();
            let bad_png = corrupt_bytes.clone();

            let mut s = AppState::with_demo_games();
            s.remote_cache_dir = Some(cache_dir.clone());
            s.install_waker(Arc::new(|| {}));
            s.chrome.top_bar_width = 1280.0;
            s.chrome.window_height = 800.0;
            s.test_remote_fetcher = Some(Arc::new(move |url, dir| {
                let mut m = counts_cb.lock().expect("lock");
                *m.entry(url.to_string()).or_insert(0) += 1;
                drop(m);
                if url.contains("_fail_") {
                    return None;
                }
                let path = remote_art::cache_path_for(dir, url);
                if url.contains("_bad_") {
                    let _ = std::fs::write(&path, &bad_png);
                    return Some(path);
                }
                let _ = std::fs::write(&path, &ok_png);
                Some(path)
            }));
            configure(&mut s);

            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1280.0, 800.0),
                rune::Env::new(true, 1.0),
            );
            rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut Tx| {
                let notices = st.sync_and_tick_notices(now, tx);
                let art = st.tick_art(now, tx);
                let typing = st.tick_discord_typing(now, tx);
                notices || art || typing
            });

            let gen0 = rune::commit_generation();
            rt.frame(0.0);
            let mut commits_before_last_sec = 0u64;
            for step in 1..=300usize {
                if step == 240 {
                    commits_before_last_sec = rune::commit_generation() - gen0;
                }
                rt.frame(1.0 / 60.0);
                std::thread::sleep(Duration::from_millis(1));
            }
            let total_commits = rune::commit_generation() - gen0;
            let last_sec_commits = total_commits - commits_before_last_sec;
            let map = counts.lock().expect("lock").clone();
            let max_per_url = map.values().copied().max().unwrap_or(0);
            let wake = rt.wake_deadline();

            assert!(
                !map.is_empty(),
                "room {label} should have exercised remote_image fetches"
            );
            assert!(
                max_per_url <= 1,
                "room {label} refetched a URL: max_per_url={max_per_url}, total_commits={total_commits}"
            );
            assert_eq!(
                last_sec_commits, 0,
                "room {label} kept committing in last second: last_sec_commits={last_sec_commits}, total_commits={total_commits}"
            );
            assert_eq!(
                rt.state.images.borrow().pending_len(),
                0,
                "room {label} left pending image watches"
            );
            assert!(
                wake.is_none(),
                "room {label} stayed awake after 5s: wake={wake:?}"
            );
        };

        run_room("library", &|s| {
            s.room = Room::Library;
            s.library_all_games = true;
            for (i, g) in s.games.iter_mut().enumerate() {
                g.cover_url = Some(make_url("lib_cov", i));
                g.hero_url = Some(make_url("lib_hero", i));
            }
        });

        run_room("store", &|s| {
            s.room = Room::Store;
            let tiles: Vec<StoreTile> = (0..18usize)
                .map(|i| StoreTile {
                    app_id: format!("app-{i}"),
                    name: format!("Store Game {i}"),
                    art: Some(StoreArt {
                        poster: Some(make_url("st_post", i)),
                        header: Some(make_url("st_hdr", i)),
                        hero: Some(make_url("st_hero", i)),
                        capsule: Some(make_url("st_cap", i)),
                    }),
                    ..Default::default()
                })
                .collect();
            s.store_home = Some(StoreHome {
                ok: true,
                hero: tiles[..3].to_vec(),
                shelves: vec![StoreShelf {
                    id: "shelf-1".into(),
                    title: "Featured".into(),
                    items: tiles,
                }],
                ..Default::default()
            });
        });

        run_room("music", &|s| {
            s.room = Room::Music;
            s.media.music_room_state = crate::media_state::MusicRoomState::Running;
            s.media.playback = Some(MusicPlayback {
                provider: "spotify".into(),
                status: "paused".into(),
                title: "Night Drive".into(),
                artist: "Synth".into(),
                album: "Horizon".into(),
                artwork_url: Some(make_url("mus_pb", 1)),
                ..Default::default()
            });
            let cards: Vec<PlayerCard> = (0..12usize)
                .map(|i| PlayerCard {
                    uri: format!("spotify:album:{i}"),
                    kind: "album".into(),
                    title: format!("Album {i}"),
                    subtitle: "Artist".into(),
                    image: make_url("mus_card", i),
                    ..Default::default()
                })
                .collect();
            s.media.music_library = cards.clone();
            s.media.music_home_sections = vec![PlayerSection {
                title: "Jump back in".into(),
                items: cards,
                ..Default::default()
            }];
        });

        run_room("discord_shop", &|s| {
            s.room = Room::Discord;
            s.discord.status.signed_in = true;
            s.discord.status.state = "connected".into();
            s.discord.shop_open = true;
            let products: Vec<DiscordShopProduct> = (0..36usize)
                .map(|i| DiscordShopProduct {
                    sku_id: format!("guard-sku-{i}"),
                    name: format!("Shop Item {i}"),
                    kind: (i % 3) as i32,
                    items: vec![DiscordShopItem {
                        kind: (i % 3) as i32,
                        sku_id: format!("guard-item-{i}"),
                        thumbnail_preview_src: Some(make_url("dc_shop", i)),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect();
            s.discord.admin.shop_catalog = Some(DiscordShopCatalog {
                categories: vec![DiscordShopCategory {
                    sku_id: "cat-guard".into(),
                    name: "Featured".into(),
                    products,
                    ..Default::default()
                }],
            });
        });

        run_room("discord_friends", &|s| {
            s.room = Room::Discord;
            s.discord.status.signed_in = true;
            s.discord.status.state = "connected".into();
            s.discord.shop_open = false;
            s.discord.friends = (0..12usize)
                .map(|i| DiscordFriend {
                    id: format!("fr-{i}"),
                    name: format!("Friend {i}"),
                    kind: "friend".into(),
                    status: "online".into(),
                    avatar: Some(make_url("dc_fr", i)),
                    ..Default::default()
                })
                .collect();
            s.discord.home.dms = (0..12usize)
                .map(|i| DiscordDm {
                    id: format!("dm-{i}"),
                    name: format!("DM {i}"),
                    avatar: Some(make_url("dc_dm", i)),
                    ..Default::default()
                })
                .collect();
        });

        let _ = std::fs::remove_dir_all(&cache_dir);
    }
}
