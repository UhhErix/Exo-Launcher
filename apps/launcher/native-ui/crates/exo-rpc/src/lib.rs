pub mod anticheat;
pub mod app_types;
pub mod base64;
pub mod device_types;
pub mod events;
pub mod game_types;
pub mod local_time;
pub mod media_types;
pub mod pipe;
pub mod remote_art;
pub mod settings_types;
pub mod today_types;
pub mod types;
pub mod wire_codec;
pub use exo_wire;
use exo_wire::HOST_CONTRACT_VERSION;

pub use anticheat::AntiCheatClass;
pub use app_types::{
    BackupDay, BackupNote, BackupOffer, BackupStatus, ClientsEpic, ClientsStatus, ClientsSteam,
    UpdateCheckReply, UpdateProgress,
};
pub use device_types::{ControllerStateEvent, HidInputEvent};
pub use events::{
    AchievementUnlockedEvent, AppUpdateStateEvent, CaptureFailedEvent, CaptureLibraryChangedEvent,
    CaptureSavedEvent, GameRunStateEvent, InstallQueueEvent, LaunchStatusEvent, MusicVolumeEvent,
    PausedDownloadItem, RequestId, ShellBootstrap, StoreChangedEvent, StoreSaleEvent,
};
pub use game_types::{
    AntiCheatLaunch, ArtworkMutationResponse, CompressProgressEvent, CompressState, DequeueReply,
    GameAchievementsEvent, GameContent, GameOptimizeEvent, GameUpscalerFile,
    GameUpscalerFileOutcome, GameUpscalersActionReply, GameUpscalersStatus, InstallResponse,
    LaunchResponse, MissingRequirement, MovingProgress, OpenUrlReply, PropertyChoice,
    UninstallResponse,
};
pub use media_types::{
    CaptureClipReply, CaptureHotkeys, CaptureItemDto, CaptureListReply, CaptureLiveState,
    CaptureSaveEditReply, CaptureSettingsDto, CaptureStatusReply, CaptureTrimInfoReply,
    CaptureUnseenCountReply, LyricsLine, LyricsWord, MusicControlReply, MusicPlayback,
    MusicPlaybackReply, MusicStatusEvent, MusicVolumeReply, PlayerActReply, PlayerAlbumRef,
    PlayerArtist, PlayerCard, PlayerDevice, PlayerFolderRef, PlayerHeader, PlayerLink,
    PlayerOption, PlayerRating, PlayerSection, PlayerStartReply, PlayerStateData, PlayerStateReply,
    PlayerTrack, PlayerViewData, PlayerViewReply, SpotifyAudio, SpotifyAudioReply, SpotifyEq,
    SpotifyEqFilter, SpotifyLinkReply, format_duration_ms,
};
pub use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};
pub use settings_types::{
    AccountsProgressEvent, AmazonAccountInfo, BackupActionReply, BackupStoppedEvent,
    ComponentsFailedEvent, EpicAccountsInfo, EpicAddedAccount, GogAccountInfo,
    NativeAuthProviderStatus, NativeAuthProvidersReply, PickFolderReply, ReportPreviewReply,
    ReportSendReply, RiotAccountEntry, RiotAccountsInfo, SteamAccountEntry, SteamAccountReply,
    SteamAccountsInfo, SteamSignInStep, StoreAccounts, StoreLocalCheck, StoreStatus,
    StoresAuthReply, TelemetrySentReply, WebClientOptions,
};
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};
pub use today_types::{
    DiscordCallChannel, DiscordCallPerson, DiscordNotification, EVENT_DISCORD_NOTIFICATION,
    FreeGame, FreeGamesReply, METHOD_FREE_GAMES_GET, METHOD_FREE_GAMES_SEEN, METHOD_FREE_GAMES_SET,
    METHOD_WEATHER_GET, METHOD_WEATHER_PLACES, METHOD_WEATHER_SET_PLACE, Weather,
    WeatherAttribution, WeatherDay, WeatherHour, WeatherNow, WeatherPlace, WeatherPlacesReply,
    WeatherReply,
};
pub use types::{
    ActionResult, ArtBase, Game, GameAchievementRow, GameDetailAchievement, GameDetailNews,
    GameDetails, GameDetailsEvent, GameExtras, GameGetReply, GameProperties, GamePropertySetReply,
    GameVariant, HostEvent, InstallProgress, KeyPreview, LauncherSettings, LibraryPayload,
    LibraryRefreshAllReply, PickPathReply, PlaytimeKind, PlaytimeSeedReply, RiotAccounts,
    RiotSavedAccount, StoreAccountsReply, TransferControl, UninstallReply,
};

const MAX_INBOUND_BYTES: usize = 32 * 1024 * 1024;

pub const METHOD_APP_CHECK_UPDATE: &str = "app.checkUpdate";
pub const METHOD_APP_INSTALL_UPDATE: &str = "app.installUpdate";
pub const METHOD_APP_OPEN_LOGS: &str = "app.openLogs";
pub const METHOD_APP_REPAIR_CACHE: &str = "app.repairCache";
pub const METHOD_APP_UPDATE_CONTROLS_PROBE: &str = "app.updateControlsProbe";
pub const METHOD_APPLEMUSIC_ACT: &str = "applemusic.act";
pub const METHOD_APPLEMUSIC_START: &str = "applemusic.start";
pub const METHOD_APPLEMUSIC_VIEW: &str = "applemusic.view";
pub const METHOD_ART_BASE: &str = "art.base";
pub const METHOD_ART_REFETCH: &str = "art.refetch";
pub const METHOD_ART_REPLACE: &str = "art.replace";
pub const METHOD_ART_RESET: &str = "art.reset";
pub const METHOD_AUTH_NATIVE_PROVIDERS: &str = "auth.nativeProviders";
pub const METHOD_CAPTURE_ACT: &str = "capture.act";
pub const METHOD_CAPTURE_CANCEL_CLIP: &str = "capture.cancelClip";
pub const METHOD_CAPTURE_REEL_INFO: &str = "capture.reelInfo";
pub const METHOD_CAPTURE_REEL: &str = "capture.reel";
pub const METHOD_CAPTURE_SHRINK: &str = "capture.shrink";
pub const METHOD_CAPTURE_REPLACE_SHRINK: &str = "capture.replaceShrink";
pub const METHOD_CAPTURE_DELETE: &str = "capture.delete";
pub const METHOD_CAPTURE_LIST: &str = "capture.list";
pub const METHOD_CAPTURE_REVEAL: &str = "capture.reveal";
pub const METHOD_CAPTURE_SAVE_EDIT: &str = "capture.saveEdit";
pub const METHOD_CAPTURE_SETTINGS: &str = "capture.settings";
pub const METHOD_CAPTURE_STATUS: &str = "capture.status";
pub const METHOD_CAPTURE_TRIM: &str = "capture.trim";
pub const METHOD_CAPTURE_TRIM_INFO: &str = "capture.trimInfo";
pub const METHOD_CAPTURE_UNSEEN_COUNT: &str = "capture.unseenCount";

pub const METHOD_BACKUP_STATUS: &str = "backup.status";
pub const METHOD_CLIENTS_STATUS: &str = "clients.status";

pub const METHOD_LIBRARY_GET: &str = "library.get";
pub const METHOD_LIBRARY_REFRESH: &str = "library.refresh";
pub const METHOD_GAME_GET: &str = "game.get";
pub const METHOD_GAME_EXTRAS: &str = "game.extras";
pub const METHOD_GAME_DETAILS: &str = "game.details";
pub const METHOD_GAME_LAUNCH: &str = "game.launch";
pub const METHOD_GAME_STOP: &str = "game.stop";
pub const METHOD_GAME_INSTALL: &str = "game.install";
pub const METHOD_ACCOUNTS_LIST: &str = "accounts.list";
pub const METHOD_ACCOUNTS_SWITCH: &str = "accounts.switch";
pub const METHOD_LIBRARY_REFRESH_ALL: &str = "library.refreshAll";
pub const METHOD_SHELL_PICK_FOLDER: &str = "shell.pickFolder";
pub const METHOD_SHELL_PICK_PROGRAM: &str = "shell.pickProgram";
pub const METHOD_GAME_UPDATE: &str = "game.update";
pub const METHOD_GAME_UNINSTALL: &str = "game.uninstall";
pub const METHOD_GAME_REPAIR: &str = "game.repair";
pub const METHOD_GAME_OPEN_FOLDER: &str = "game.openFolder";
pub const METHOD_GAME_CANCEL_INSTALL: &str = "game.cancelInstall";
pub const METHOD_GAME_DEQUEUE: &str = "game.dequeue";
pub const METHOD_GAME_PAUSE_INSTALL: &str = "game.pauseInstall";
pub const METHOD_GAME_PROGRESS: &str = "game.progress";
pub const METHOD_GAME_PROPERTIES: &str = "game.properties";
pub const METHOD_GAME_PROPERTIES_SET: &str = "game.properties.set";
pub const METHOD_GAME_RESUME_DOWNLOAD: &str = "game.resumeDownload";
pub const METHOD_GAME_UPSCALERS_STATUS: &str = "game.upscalers.status";
pub const METHOD_GAME_UPSCALERS_UPDATE: &str = "game.upscalers.update";
pub const METHOD_GAME_UPSCALERS_RESTORE: &str = "game.upscalers.restore";
pub const METHOD_KEYS_PREVIEW: &str = "keys.preview";
pub const METHOD_KEYS_ACTIVATE: &str = "keys.activate";
pub const METHOD_MUSIC_CONTROL: &str = "music.control";
pub const METHOD_MUSIC_PLAYBACK: &str = "music.playback";
pub const METHOD_MUSIC_SIGN_IN: &str = "music.signIn";
pub const METHOD_MUSIC_VOLUME: &str = "music.volume";
pub const METHOD_MUSIC_WARM: &str = "music.warm";
pub const METHOD_PLAYTIME_SET_SEED: &str = "playtime.setSeed";
pub const METHOD_RUNTIMES_INSTALL: &str = "runtimes.install";
pub const METHOD_SETTINGS_GET: &str = "settings.get";
pub const METHOD_SETTINGS_SET: &str = "settings.set";
pub const METHOD_RPC_CANCEL: &str = "rpc.cancel";
pub const METHOD_SHELL_BOOTSTRAP: &str = "shell.bootstrap";
pub const METHOD_SHELL_OPEN_URL: &str = "shell.openUrl";
pub const METHOD_SHELL_READY: &str = "shell.ready";
pub const METHOD_SHELL_STARTUP_HEALTHY: &str = "shell.startupHealthy";
pub const METHOD_SHELL_WINDOW_FOCUS: &str = "shell.windowFocus";
pub const METHOD_UI_HAND_OVER: &str = "ui.handOver";
pub const METHOD_UI_HANDOVER_ACK: &str = "ui.handoverAck";
pub const METHOD_UI_HANDOVER_READY: &str = "ui.handoverReady";
pub const METHOD_UI_HANDOVER_VERDICT: &str = "ui.handoverVerdict";
pub const METHOD_UI_SNAPSHOT: &str = "ui.snapshot";
pub const METHOD_SPOTIFY_ACT: &str = "spotify.act";
pub const METHOD_SPOTIFY_LINK: &str = "spotify.link";
pub const METHOD_SPOTIFY_START: &str = "spotify.start";
pub const METHOD_SPOTIFY_VIEW: &str = "spotify.view";
pub const METHOD_WEB_PREFERENCES_GET: &str = "web.preferences.get";
pub const METHOD_WEB_PREFERENCES_SET: &str = "web.preferences.set";
pub const METHOD_YTMUSIC_ACT: &str = "ytmusic.act";
pub const METHOD_YTMUSIC_START: &str = "ytmusic.start";
pub const METHOD_YTMUSIC_VIEW: &str = "ytmusic.view";
pub const METHOD_ACCOUNTS_ADD: &str = "accounts.add";
pub const METHOD_ACCOUNTS_REMOVE: &str = "accounts.remove";
pub const METHOD_ACCOUNTS_SIGN_OUT: &str = "accounts.signOut";
pub const METHOD_ACCOUNTS_EPIC_ADD: &str = "accounts.epicAdd";
pub const METHOD_ACCOUNTS_EPIC_IMPORT: &str = "accounts.epicImport";
pub const METHOD_ACCOUNTS_EPIC_REMOVE: &str = "accounts.epicRemove";
pub const METHOD_ACCOUNTS_EPIC_NEW_LAUNCHER: &str = "accounts.epicNewLauncher";
pub const METHOD_ACHIEVEMENTS_PREVIEW: &str = "achievements.preview";
pub const METHOD_FPS_COUNTER: &str = "fps.counter";
pub const METHOD_BACKUP_NOW: &str = "backup.now";
pub const METHOD_BACKUP_EXPORT: &str = "backup.export";
pub const METHOD_BACKUP_IMPORT: &str = "backup.import";
pub const METHOD_BACKUP_RESTORE: &str = "backup.restore";
pub const METHOD_BACKUP_DECLINE: &str = "backup.decline";
pub const METHOD_CLIENTS_FIX: &str = "clients.fix";

pub const METHOD_REPORT_PREVIEW: &str = "report.preview";
pub const METHOD_REPORT_SEND: &str = "report.send";
pub const METHOD_SHELL_SHOW_STORE: &str = "shell.showStore";
pub const METHOD_STEAM_ACCOUNT: &str = "steam.account";
pub const METHOD_STEAM_SET_OFFLINE: &str = "steam.setOffline";
pub const METHOD_STEAM_SIGN_IN_QR: &str = "steam.signInQr";
pub const METHOD_STEAM_SIGN_IN_POLL: &str = "steam.signInPoll";
pub const METHOD_STEAM_SIGN_IN_PASSWORD: &str = "steam.signInPassword";
pub const METHOD_STEAM_SIGN_IN_GUARD: &str = "steam.signInGuard";
pub const METHOD_STEAM_SIGN_IN_CANCEL: &str = "steam.signInCancel";
pub const METHOD_STEAM_SIGN_OUT: &str = "steam.signOut";
pub const METHOD_STORES_AUTH: &str = "stores.auth";
pub const METHOD_STORES_CHECK: &str = "stores.check";
pub const METHOD_STORES_MATRIX: &str = "stores.matrix";
pub const METHOD_STORES_PLAY_OFFLINE: &str = "stores.playOffline";
pub const METHOD_TELEMETRY_SENT: &str = "telemetry.sent";
pub const METHOD_TELEMETRY_DELETE: &str = "telemetry.delete";

#[cfg(test)]
const USED_METHODS: &[&str] = &[
    METHOD_APP_CHECK_UPDATE,
    METHOD_APP_INSTALL_UPDATE,
    METHOD_APP_OPEN_LOGS,
    METHOD_APP_REPAIR_CACHE,
    METHOD_APP_UPDATE_CONTROLS_PROBE,
    METHOD_APPLEMUSIC_ACT,
    METHOD_APPLEMUSIC_START,
    METHOD_APPLEMUSIC_VIEW,
    METHOD_ART_BASE,
    METHOD_ART_REFETCH,
    METHOD_ART_REPLACE,
    METHOD_ART_RESET,
    METHOD_AUTH_NATIVE_PROVIDERS,
    METHOD_CAPTURE_ACT,
    METHOD_CAPTURE_CANCEL_CLIP,
    METHOD_CAPTURE_REEL_INFO,
    METHOD_CAPTURE_REEL,
    METHOD_CAPTURE_SHRINK,
    METHOD_CAPTURE_REPLACE_SHRINK,
    METHOD_CAPTURE_DELETE,
    METHOD_CAPTURE_LIST,
    METHOD_CAPTURE_REVEAL,
    METHOD_CAPTURE_SAVE_EDIT,
    METHOD_CAPTURE_SETTINGS,
    METHOD_CAPTURE_STATUS,
    METHOD_CAPTURE_TRIM,
    METHOD_CAPTURE_TRIM_INFO,
    METHOD_CAPTURE_UNSEEN_COUNT,
    METHOD_LIBRARY_GET,
    METHOD_LIBRARY_REFRESH,
    METHOD_LIBRARY_REFRESH_ALL,
    METHOD_SHELL_PICK_PROGRAM,
    METHOD_GAME_GET,
    METHOD_GAME_EXTRAS,
    METHOD_GAME_DETAILS,
    METHOD_GAME_LAUNCH,
    METHOD_GAME_STOP,
    METHOD_GAME_INSTALL,
    METHOD_GAME_UPDATE,
    METHOD_GAME_UNINSTALL,
    METHOD_GAME_REPAIR,
    METHOD_GAME_OPEN_FOLDER,
    METHOD_GAME_CANCEL_INSTALL,
    METHOD_GAME_DEQUEUE,
    METHOD_GAME_PAUSE_INSTALL,
    METHOD_GAME_PROGRESS,
    METHOD_GAME_PROPERTIES,
    METHOD_GAME_PROPERTIES_SET,
    METHOD_GAME_RESUME_DOWNLOAD,
    METHOD_GAME_UPSCALERS_STATUS,
    METHOD_GAME_UPSCALERS_UPDATE,
    METHOD_GAME_UPSCALERS_RESTORE,
    METHOD_KEYS_PREVIEW,
    METHOD_KEYS_ACTIVATE,
    METHOD_MUSIC_CONTROL,
    METHOD_MUSIC_PLAYBACK,
    METHOD_MUSIC_SIGN_IN,
    METHOD_MUSIC_VOLUME,
    METHOD_MUSIC_WARM,
    METHOD_PLAYTIME_SET_SEED,
    METHOD_RUNTIMES_INSTALL,
    METHOD_SETTINGS_GET,
    METHOD_SETTINGS_SET,
    METHOD_BACKUP_STATUS,
    METHOD_CLIENTS_STATUS,
    METHOD_SHELL_BOOTSTRAP,
    METHOD_SHELL_OPEN_URL,
    METHOD_SHELL_READY,
    METHOD_SHELL_STARTUP_HEALTHY,
    METHOD_SHELL_WINDOW_FOCUS,
    METHOD_UI_HAND_OVER,
    METHOD_UI_HANDOVER_ACK,
    METHOD_UI_HANDOVER_READY,
    METHOD_UI_HANDOVER_VERDICT,
    METHOD_UI_SNAPSHOT,
    METHOD_SPOTIFY_ACT,
    METHOD_SPOTIFY_LINK,
    METHOD_SPOTIFY_START,
    METHOD_SPOTIFY_VIEW,
    METHOD_ACCOUNTS_LIST,
    METHOD_ACCOUNTS_ADD,
    METHOD_ACCOUNTS_SWITCH,
    METHOD_ACCOUNTS_REMOVE,
    METHOD_ACCOUNTS_SIGN_OUT,
    METHOD_ACCOUNTS_EPIC_ADD,
    METHOD_ACCOUNTS_EPIC_IMPORT,
    METHOD_ACCOUNTS_EPIC_REMOVE,
    METHOD_ACCOUNTS_EPIC_NEW_LAUNCHER,
    METHOD_ACHIEVEMENTS_PREVIEW,
    METHOD_BACKUP_NOW,
    METHOD_BACKUP_EXPORT,
    METHOD_BACKUP_IMPORT,
    METHOD_BACKUP_RESTORE,
    METHOD_BACKUP_DECLINE,
    METHOD_CLIENTS_FIX,
    METHOD_REPORT_PREVIEW,
    METHOD_REPORT_SEND,
    METHOD_SHELL_PICK_FOLDER,
    METHOD_SHELL_SHOW_STORE,
    METHOD_STEAM_ACCOUNT,
    METHOD_STEAM_SET_OFFLINE,
    METHOD_STEAM_SIGN_IN_QR,
    METHOD_STEAM_SIGN_IN_POLL,
    METHOD_STEAM_SIGN_IN_PASSWORD,
    METHOD_STEAM_SIGN_IN_GUARD,
    METHOD_STEAM_SIGN_IN_CANCEL,
    METHOD_STEAM_SIGN_OUT,
    METHOD_STORES_AUTH,
    METHOD_STORES_CHECK,
    METHOD_STORES_MATRIX,
    METHOD_STORES_PLAY_OFFLINE,
    METHOD_TELEMETRY_SENT,
    METHOD_TELEMETRY_DELETE,
    METHOD_WEATHER_GET,
    METHOD_WEATHER_PLACES,
    METHOD_WEATHER_SET_PLACE,
    METHOD_WEB_PREFERENCES_GET,
    METHOD_WEB_PREFERENCES_SET,
    METHOD_YTMUSIC_ACT,
    METHOD_YTMUSIC_START,
    METHOD_YTMUSIC_VIEW,
];

#[derive(Debug)]
pub enum RpcError {
    Io(io::Error),
    Json(serde_json::Error),
    Wire(exo_wire::WireError),
    Host(String),
    Disconnected,
    Overflow,
    Timeout,
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "pipe io: {e}"),
            Self::Json(e) => write!(f, "json: {e}"),
            Self::Wire(e) => write!(f, "wire: {e}"),
            Self::Host(msg) => f.write_str(msg),
            Self::Disconnected => f.write_str("host disconnected"),
            Self::Overflow => f.write_str("rpc outbound queue overflowed"),
            Self::Timeout => f.write_str("rpc timed out"),
        }
    }
}

impl std::error::Error for RpcError {}

impl From<io::Error> for RpcError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<serde_json::Error> for RpcError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

impl From<exo_wire::WireError> for RpcError {
    fn from(value: exo_wire::WireError) -> Self {
        Self::Wire(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirePreference {
    Auto,
    Binary,
    Json,
}

impl WirePreference {
    pub fn from_env() -> Self {
        match std::env::var("EXO_RPC_WIRE")
            .ok()
            .as_deref()
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("json") => Self::Json,
            Some("binary") | Some("wire") | Some("exw1") => Self::Binary,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveWireMode {
    Binary {
        use_schema_ids: bool,
        binary_hot_codecs: bool,
        max_payload_bytes: usize,
    },
    Json,
}

pub fn effective_max_frame_bytes(negotiated: u32) -> usize {
    if negotiated == 0 {
        exo_wire::MAX_FRAME_BYTES
    } else {
        (negotiated as usize).min(exo_wire::MAX_FRAME_BYTES)
    }
}

pub fn validate_outbound_payload_len(
    payload_len: usize,
    max_payload_bytes: usize,
) -> Result<(), RpcError> {
    if payload_len > max_payload_bytes {
        return Err(RpcError::Wire(exo_wire::WireError::FrameTooLarge(
            payload_len.min(u32::MAX as usize) as u32,
        )));
    }
    Ok(())
}

pub(crate) enum WirePayload {
    Json(Box<RawValue>),
    Binary { method_id: u16, bytes: Vec<u8> },
}

type PendingCallback = Box<dyn FnOnce(Result<WirePayload, RpcError>) + Send + 'static>;

const OUTBOUND_QUEUE_CAP: usize = 256;
const EVENT_QUEUE_CAP: usize = 256;
const MAX_PENDING_REQUESTS: usize = 4096;
const PENDING_TTL: Duration = Duration::from_secs(120);

struct PendingTable<V> {
    cap: usize,
    ttl: Duration,
    next_seq: u64,
    entries: HashMap<String, (u64, Instant, V)>,
    order: VecDeque<(u64, String)>,
}

impl<V> PendingTable<V> {
    fn new(cap: usize, ttl: Duration) -> Self {
        Self {
            cap: cap.max(1),
            ttl,
            next_seq: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn with_defaults() -> Self {
        Self::new(MAX_PENDING_REQUESTS, PENDING_TTL)
    }

    fn insert_at(&mut self, id: String, value: V, now: Instant) -> Vec<V> {
        let mut evicted = Vec::new();
        while let Some((seq, front_id)) = self.order.front() {
            let remove_front = match self.entries.get(front_id) {
                None => true,
                Some((entry_seq, inserted_at, _)) => {
                    *entry_seq != *seq || now.saturating_duration_since(*inserted_at) >= self.ttl
                }
            };
            if !remove_front {
                break;
            }
            let (seq, front_id) = self.order.pop_front().expect("front exists");
            if self
                .entries
                .get(&front_id)
                .is_some_and(|(s, _, _)| *s == seq)
                && let Some((_, _, v)) = self.entries.remove(&front_id)
            {
                evicted.push(v);
            }
        }
        self.next_seq = self.next_seq.wrapping_add(1);
        let seq = self.next_seq;
        if let Some((_, _, old)) = self.entries.insert(id.clone(), (seq, now, value)) {
            evicted.push(old);
        }
        self.order.push_back((seq, id));
        while self.entries.len() > self.cap {
            let Some((seq, front_id)) = self.order.pop_front() else {
                break;
            };
            if self
                .entries
                .get(&front_id)
                .is_some_and(|(s, _, _)| *s == seq)
                && let Some((_, _, v)) = self.entries.remove(&front_id)
            {
                evicted.push(v);
            }
        }
        if self.order.len() > self.entries.len().saturating_mul(2).saturating_add(64) {
            self.order
                .retain(|(seq, key)| self.entries.get(key).is_some_and(|(s, _, _)| s == seq));
        }
        evicted
    }

    fn insert(&mut self, id: String, value: V) -> Vec<V> {
        self.insert_at(id, value, Instant::now())
    }

    fn remove(&mut self, id: &str) -> Option<V> {
        self.entries.remove(id).map(|(_, _, v)| v)
    }

    fn drain(&mut self) -> Vec<V> {
        self.order.clear();
        self.entries.drain().map(|(_, (_, _, v))| v).collect()
    }
}

enum DispatchWork {
    Response(PendingCallback, Result<WirePayload, RpcError>),
    Event(Box<HostEvent>),
}

#[derive(Debug)]
struct OutboundFrame {
    request_id: Option<String>,
    bytes: Vec<u8>,
}

struct BoundedQueueState<T> {
    items: VecDeque<T>,
    closed: bool,
}

struct BoundedQueue<T> {
    cap: usize,
    state: Mutex<BoundedQueueState<T>>,
    cond: Condvar,
}

impl<T> BoundedQueue<T> {
    fn new(cap: usize) -> Self {
        let cap = cap.max(1);
        Self {
            cap,
            state: Mutex::new(BoundedQueueState {
                items: VecDeque::with_capacity(cap.min(64)),
                closed: false,
            }),
            cond: Condvar::new(),
        }
    }

    fn push_drop_oldest(&self, item: T) -> Result<Option<T>, T> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.closed {
            return Err(item);
        }
        let evicted = if guard.items.len() >= self.cap {
            guard.items.pop_front()
        } else {
            None
        };
        guard.items.push_back(item);
        self.cond.notify_one();
        Ok(evicted)
    }

    fn pop_blocking(&self) -> Option<T> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(item) = guard.items.pop_front() {
                return Some(item);
            }
            if guard.closed {
                return None;
            }
            guard = self.cond.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn close(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.closed = true;
        guard.items.clear();
        self.cond.notify_all();
    }
}

struct DispatchQueueState {
    responses: VecDeque<(PendingCallback, Result<WirePayload, RpcError>)>,
    events: VecDeque<HostEvent>,
    closed: bool,
}

struct DispatchQueue {
    event_cap: usize,
    state: Mutex<DispatchQueueState>,
    cond: Condvar,
}

impl DispatchQueue {
    fn new(event_cap: usize) -> Self {
        Self {
            event_cap: event_cap.max(1),
            state: Mutex::new(DispatchQueueState {
                responses: VecDeque::new(),
                events: VecDeque::with_capacity(event_cap.clamp(1, 64)),
                closed: false,
            }),
            cond: Condvar::new(),
        }
    }

    fn send(&self, work: DispatchWork) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.closed {
            return false;
        }
        match work {
            DispatchWork::Response(cb, res) => {
                guard.responses.push_back((cb, res));
            }
            DispatchWork::Event(ev) => {
                let ev = *ev;
                if matches!(ev, HostEvent::MusicPlayback(_))
                    && let Some(slot) = guard
                        .events
                        .iter_mut()
                        .rev()
                        .find(|e| matches!(e, HostEvent::MusicPlayback(_)))
                {
                    *slot = ev;
                    self.cond.notify_one();
                    return true;
                }
                if guard.events.len() >= self.event_cap {
                    guard.events.pop_front();
                }
                guard.events.push_back(ev);
            }
        }
        self.cond.notify_one();
        true
    }

    /// Delivers a callback drained from the pending table through the dispatch thread, so a completion never runs on the
    /// writer, reader or closing thread (a callback that re-enters the client or takes a caller lock there could invert
    /// the lock order or block I/O). Only a queue that has already closed hands the callback back to run here, and then
    /// there is no dispatch thread left to run it later.
    fn send_response(&self, cb: PendingCallback, res: Result<WirePayload, RpcError>) {
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.closed {
                guard.responses.push_back((cb, res));
                self.cond.notify_one();
                return;
            }
        }
        cb(res);
    }

    fn pop_blocking(&self) -> Option<DispatchWork> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some((cb, res)) = guard.responses.pop_front() {
                return Some(DispatchWork::Response(cb, res));
            }
            if let Some(ev) = guard.events.pop_front() {
                return Some(DispatchWork::Event(Box::new(ev)));
            }
            if guard.closed {
                return None;
            }
            guard = self.cond.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn close(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.closed = true;
        self.cond.notify_all();
    }
}

#[derive(Deserialize)]
struct WireEnvelope<'a> {
    #[serde(borrow, default)]
    id: Option<Cow<'a, str>>,
    #[serde(default)]
    ok: Option<bool>,
    #[serde(borrow, default)]
    result: Option<&'a RawValue>,
    #[serde(borrow, default)]
    error: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    event: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    data: Option<&'a RawValue>,
}

fn null_raw() -> Box<RawValue> {
    RawValue::from_string("null".to_string()).expect("valid null raw json")
}

#[cfg(windows)]
pub struct RpcClient {
    pipe: Arc<pipe::PipeHandle>,
    outbound: Arc<BoundedQueue<OutboundFrame>>,
    pending: Arc<Mutex<PendingTable<PendingCallback>>>,
    next_id: AtomicU64,
    closed: Arc<AtomicBool>,
    dispatch_tx: Arc<DispatchQueue>,
    wire_mode: ActiveWireMode,
}

/// What the first exchange on a pipe settled on.
#[cfg(windows)]
#[derive(Debug)]
enum Negotiation {
    Binary(ActiveWireMode, Vec<u8>),
    Json(Vec<u8>),
    /// The binary Hello went unanswered (or was answered by something that is not exo-wire) and the preference was
    /// Auto. The pipe has already seen binary bytes, so it can never carry NDJSON: the legacy negotiation has to be
    /// retried on a fresh connection. Speaking JSON on this pipe is what wedged the UI against a host that had
    /// already committed to binary framing.
    RetryLegacy,
}

/// The legacy NDJSON hello: an empty line. A host that predates exo-wire ignores it and starts reading JSON.
pub const LEGACY_HELLO: &[u8] = b"\n";

/// How long an Auto connection keeps reading for a binary Hello before it decides the host speaks legacy NDJSON. A
/// cold host can take well over the first short read to answer, and answering late is not the same as answering wrongly:
/// a single 200 ms miss must not downgrade a binary host to JSON framing for the rest of its life.
#[cfg(windows)]
const AUTO_HELLO_GRACE: Duration = Duration::from_millis(1500);

#[cfg(windows)]
fn negotiate_wire(
    pipe: &pipe::PipeHandle,
    pref: WirePreference,
    deadline: Instant,
) -> Result<Negotiation, RpcError> {
    if pref == WirePreference::Json {
        return Ok(Negotiation::Json(Vec::new()));
    }
    let write_ev = pipe::EventHandle::new()?;
    let read_ev = pipe::EventHandle::new()?;
    let hello = exo_wire::encode_hello_frame(exo_wire::HelloPayload::current());
    pipe.write_all_overlapped(write_ev.raw(), &hello)?;

    let read_deadline = match pref {
        WirePreference::Binary => deadline.min(Instant::now() + Duration::from_secs(2)),
        _ => deadline.min(Instant::now() + AUTO_HELLO_GRACE),
    };
    let mut initial = Vec::with_capacity(64);
    let mut tmp = [0u8; 512];
    let ack_total = exo_wire::HEADER_LEN + exo_wire::HELLO_PAYLOAD_LEN;

    loop {
        let left = read_deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return match pref {
                WirePreference::Binary => Err(RpcError::Timeout),
                _ => Ok(Negotiation::RetryLegacy),
            };
        }
        let step_ms = (left.as_millis().min(200) as u32).max(1);
        match pipe.read_overlapped_timeout(&read_ev, &mut tmp, step_ms) {
            Ok(Some(0)) => {
                return match pref {
                    WirePreference::Binary => Err(RpcError::Disconnected),
                    _ => Ok(Negotiation::RetryLegacy),
                };
            }
            Ok(Some(n)) => {
                initial.extend_from_slice(&tmp[..n]);
                break;
            }
            Ok(None) => continue,
            Err(e) => {
                return match pref {
                    WirePreference::Binary => Err(RpcError::Io(e)),
                    _ => Ok(Negotiation::RetryLegacy),
                };
            }
        }
    }

    if initial[0] != b'E' {
        return match pref {
            WirePreference::Binary => Err(RpcError::Wire(exo_wire::WireError::BadMagic(0))),
            _ => Ok(Negotiation::RetryLegacy),
        };
    }

    while initial.len() < ack_total {
        let left = read_deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return match pref {
                WirePreference::Binary => Err(RpcError::Timeout),
                _ => Ok(Negotiation::RetryLegacy),
            };
        }
        let step_ms = (left.as_millis().min(200) as u32).max(1);
        match pipe.read_overlapped_timeout(&read_ev, &mut tmp, step_ms) {
            Ok(Some(0)) => {
                return match pref {
                    WirePreference::Binary => Err(RpcError::Disconnected),
                    _ => Ok(Negotiation::RetryLegacy),
                };
            }
            Ok(Some(n)) => {
                initial.extend_from_slice(&tmp[..n]);
                if pref == WirePreference::Auto && initial[0] != exo_wire::WIRE_MAGIC_BYTES[0] {
                    return Ok(Negotiation::RetryLegacy);
                }
            }
            Ok(None) => continue,
            Err(e) => {
                return match pref {
                    WirePreference::Binary => Err(RpcError::Io(e)),
                    _ => Ok(Negotiation::RetryLegacy),
                };
            }
        }
    }

    if initial[0..4] != exo_wire::WIRE_MAGIC_BYTES {
        return match pref {
            WirePreference::Binary => Err(RpcError::Wire(exo_wire::WireError::BadMagic(0))),
            _ => Ok(Negotiation::RetryLegacy),
        };
    }

    decode_hello_ack(&initial)
}

/// Reads the host's HelloAck from the bytes already received. A host built against another exo-wire schema is refused
/// here, before a single coded record arrives: its progress, library and bootstrap payloads use a different field
/// layout, and continuing would drop those frames instead of showing them.
fn decode_hello_ack(initial: &[u8]) -> Result<Negotiation, RpcError> {
    let ack_total = exo_wire::HEADER_LEN + exo_wire::HELLO_PAYLOAD_LEN;
    if initial.len() < ack_total {
        return Err(RpcError::Wire(exo_wire::WireError::UnexpectedEof));
    }
    let hdr_bytes: [u8; exo_wire::HEADER_LEN] =
        initial[0..exo_wire::HEADER_LEN].try_into().unwrap();
    let hdr = exo_wire::FrameHeader::decode(&hdr_bytes)?;
    if hdr.kind != exo_wire::FrameKind::HelloAck
        || hdr.payload_len as usize != exo_wire::HELLO_PAYLOAD_LEN
    {
        return Err(RpcError::Wire(exo_wire::WireError::InvalidKind(
            hdr.kind as u8,
        )));
    }
    let ack = exo_wire::HelloAckPayload::decode(&initial[exo_wire::HEADER_LEN..ack_total])?;
    if ack.negotiated_version != exo_wire::WIRE_VERSION {
        return Err(RpcError::Wire(exo_wire::WireError::UnsupportedVersion(
            ack.negotiated_version,
        )));
    }
    if ack.status != exo_wire::HELLO_STATUS_OK || ack.host_schema_hash != exo_wire::SCHEMA_HASH {
        return Err(RpcError::Wire(exo_wire::WireError::SchemaMismatch(
            ack.host_schema_hash,
            exo_wire::SCHEMA_HASH,
        )));
    }
    Ok(Negotiation::Binary(
        ActiveWireMode::Binary {
            use_schema_ids: (ack.flags & exo_wire::FLAG_USE_SCHEMA_IDS) != 0,
            binary_hot_codecs: (ack.flags & exo_wire::FLAG_BINARY_HOT_CODECS) != 0,
            max_payload_bytes: effective_max_frame_bytes(ack.max_frame_bytes),
        },
        initial[ack_total..].to_vec(),
    ))
}
#[derive(Serialize)]
struct RpcRequest<'a, P: ?Sized> {
    version: u32,
    id: &'a str,
    method: &'a str,
    params: &'a P,
}

fn serialize_request_line<P: Serialize + ?Sized>(
    id: &str,
    method: &str,
    params: &P,
) -> Result<Vec<u8>, serde_json::Error> {
    let mut bytes = serde_json::to_vec(&RpcRequest {
        version: HOST_CONTRACT_VERSION,
        id,
        method,
        params,
    })?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(windows)]
impl RpcClient {
    pub fn connect(
        pipe_name: &str,
        timeout: Duration,
        on_event: impl Fn(HostEvent) + Send + Sync + 'static,
    ) -> Result<Arc<Self>, RpcError> {
        Self::connect_with_preference(pipe_name, timeout, WirePreference::from_env(), on_event)
    }

    pub fn connect_with_preference(
        pipe_name: &str,
        timeout: Duration,
        preference: WirePreference,
        on_event: impl Fn(HostEvent) + Send + Sync + 'static,
    ) -> Result<Arc<Self>, RpcError> {
        Self::connect_arc(pipe_name, timeout, preference, Arc::new(on_event))
    }

    /// Connects, retrying with capped backoff until the deadline elapses. A host that is still starting (or whose
    /// earlier connection ended during the handshake) is reached instead of leaving the UI on a permanent error
    /// screen. Refusals that a retry cannot fix (a bad Hello, an unsupported wire version) are returned at once.
    pub fn connect_retrying(
        pipe_name: &str,
        deadline: Duration,
        preference: WirePreference,
        on_event: impl Fn(HostEvent) + Send + Sync + 'static,
    ) -> Result<Arc<Self>, RpcError> {
        let on_event: Arc<dyn Fn(HostEvent) + Send + Sync> = Arc::new(on_event);
        let started = Instant::now();
        let mut delay = Duration::from_millis(200);
        let mut last = RpcError::Timeout;
        loop {
            let left = deadline.saturating_sub(started.elapsed());
            if left.is_zero() {
                return Err(last);
            }
            let attempt = left.min(Duration::from_secs(6));
            match Self::connect_arc(pipe_name, attempt, preference, Arc::clone(&on_event)) {
                Ok(client) => return Ok(client),
                Err(RpcError::Disconnected) => last = RpcError::Disconnected,
                Err(RpcError::Timeout) => last = RpcError::Timeout,
                Err(err @ RpcError::Io(_)) => last = err,
                Err(err) => return Err(err),
            }
            let left = deadline.saturating_sub(started.elapsed());
            if left.is_zero() {
                return Err(last);
            }
            std::thread::sleep(delay.min(left));
            delay = (delay * 2).min(Duration::from_secs(2));
        }
    }

    fn connect_arc(
        pipe_name: &str,
        timeout: Duration,
        preference: WirePreference,
        on_event: Arc<dyn Fn(HostEvent) + Send + Sync>,
    ) -> Result<Arc<Self>, RpcError> {
        let deadline = Instant::now() + timeout;
        let mut pipe = pipe::PipeHandle::connect(pipe_name, timeout)?;
        let (wire_mode, initial_bytes) = match negotiate_wire(&pipe, preference, deadline)? {
            Negotiation::Binary(mode, leftover) => (mode, leftover),
            Negotiation::Json(leftover) => (ActiveWireMode::Json, leftover),
            Negotiation::RetryLegacy => {
                // Only Auto reaches here. The pipe that saw a binary Hello is abandoned: a host that was slow to
                // answer it has committed to binary framing, and one that answered with something else never saw a
                // well-formed Hello. Either way the legacy negotiation belongs on a new connection.
                drop(pipe);
                // The host accept loop may not have its next instance listening yet, and a closing instance can
                // still hand out a handle that is already broken: both the connect and the hello are retried
                // within the remaining budget of this connect call.
                loop {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(RpcError::Timeout);
                    }
                    let next = match pipe::PipeHandle::connect(pipe_name, left) {
                        Ok(next) => next,
                        Err(_) if Instant::now() < deadline => {
                            let pause = Duration::from_millis(100)
                                .min(deadline.saturating_duration_since(Instant::now()));
                            if !pause.is_zero() {
                                std::thread::sleep(pause);
                            }
                            continue;
                        }
                        Err(err) => return Err(RpcError::Io(err)),
                    };
                    let write_ev = pipe::EventHandle::new()?;
                    match next.write_all_overlapped(write_ev.raw(), LEGACY_HELLO) {
                        Ok(()) => {
                            pipe = next;
                            break;
                        }
                        Err(_) if Instant::now() < deadline => {
                            let pause = Duration::from_millis(100)
                                .min(deadline.saturating_duration_since(Instant::now()));
                            if !pause.is_zero() {
                                std::thread::sleep(pause);
                            }
                        }
                        Err(err) => return Err(RpcError::Io(err)),
                    }
                }
                (ActiveWireMode::Json, Vec::new())
            }
        };
        let outbound = Arc::new(BoundedQueue::<OutboundFrame>::new(OUTBOUND_QUEUE_CAP));
        let dispatch_tx = Arc::new(DispatchQueue::new(EVENT_QUEUE_CAP));
        let pending: Arc<Mutex<PendingTable<PendingCallback>>> =
            Arc::new(Mutex::new(PendingTable::with_defaults()));
        let closed = Arc::new(AtomicBool::new(false));

        let dispatch_events = Arc::clone(&on_event);
        let dispatch_rx = Arc::clone(&dispatch_tx);
        std::thread::Builder::new()
            .name("exo-rpc-dispatch".into())
            .spawn(move || {
                while let Some(work) = dispatch_rx.pop_blocking() {
                    match work {
                        DispatchWork::Response(cb, res) => cb(res),
                        DispatchWork::Event(ev) => dispatch_events(*ev),
                    }
                }
            })?;

        let client = Arc::new(Self {
            pipe,
            outbound,
            pending,
            next_id: AtomicU64::new(1),
            closed,
            dispatch_tx,
            wire_mode,
        });

        // Both threads hold only the pieces they touch plus a weak handle to the client: a strong handle would keep
        // the client from ever being dropped, and its Drop is what wakes a blocked reader.
        let writer = Arc::downgrade(&client);
        let outbound = Arc::clone(&client.outbound);
        std::thread::Builder::new()
            .name("exo-rpc-writer".into())
            .spawn(move || {
                let Ok(event) = pipe::EventHandle::new() else {
                    if let Some(client) = writer.upgrade() {
                        client.teardown("event handle unavailable");
                    }
                    return;
                };
                while let Some(frame) = outbound.pop_blocking() {
                    let Some(client) = writer.upgrade() else {
                        return;
                    };
                    if client.closed.load(Ordering::Acquire) {
                        break;
                    }
                    if let Err(err) = client.pipe.write_all_overlapped(event.raw(), &frame.bytes) {
                        // A failed write used to end this thread without touching the closed flag, the pending
                        // calls or the reader: every caller then waited out its timeout on a pipe that would never
                        // answer, and nothing told the UI it had disconnected.
                        client.teardown(&format!("write failed: {err}"));
                        break;
                    }
                }
            })?;

        let reader = Arc::downgrade(&client);
        let read_pipe = Arc::clone(&client.pipe);
        let read_pending = Arc::clone(&client.pending);
        let read_dispatch = Arc::clone(&client.dispatch_tx);
        let read_mode = client.wire_mode;
        std::thread::Builder::new()
            .name("exo-rpc-reader".into())
            .spawn(move || {
                let reason = match read_mode {
                    ActiveWireMode::Binary { .. } => {
                        read_wire_loop(&read_pipe, initial_bytes, &read_pending, &read_dispatch)
                    }
                    ActiveWireMode::Json => {
                        read_loop(&read_pipe, initial_bytes, &read_pending, &read_dispatch)
                    }
                };
                if let Some(client) = reader.upgrade() {
                    client.teardown(&reason);
                }
            })?;

        Ok(client)
    }

    /// The one teardown for a failed read or write: whoever gets here first closes the queues (which wakes the idle
    /// writer and any blocked sender), cancels the pipe, completes every pending call with Disconnected and emits
    /// exactly one disconnect event. Safe to call from either side, any number of times.
    fn teardown(&self, reason: &str) -> bool {
        if self.closed.swap(true, Ordering::AcqRel) {
            return false;
        }
        self.outbound.close();
        self.pipe.cancel();
        let drained = {
            let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            map.drain()
        };
        for cb in drained {
            self.dispatch_tx
                .send_response(cb, Err(RpcError::Disconnected));
        }
        let _ = self
            .dispatch_tx
            .send(DispatchWork::Event(Box::new(HostEvent::Disconnected(
                reason.to_string(),
            ))));
        true
    }

    pub fn wire_mode(&self) -> ActiveWireMode {
        self.wire_mode
    }

    pub fn server_pid(&self) -> Option<u32> {
        self.pipe.server_pid()
    }

    fn call_raw_json<P: Serialize>(
        &self,
        method: &str,
        params: &P,
        callback: PendingCallback,
    ) -> RequestId {
        let num_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let id = num_id.to_string();
        let req_id = RequestId(id.clone());
        if self.closed.load(Ordering::Acquire) {
            callback(Err(RpcError::Disconnected));
            return req_id;
        }
        let (payload, max_bytes) = match self.wire_mode {
            ActiveWireMode::Binary {
                use_schema_ids,
                binary_hot_codecs,
                max_payload_bytes,
            } => match encode_binary_request(
                num_id,
                method,
                params,
                use_schema_ids,
                binary_hot_codecs,
            ) {
                Ok(bytes) => (
                    bytes,
                    max_payload_bytes.saturating_add(exo_wire::HEADER_LEN),
                ),
                Err(e) => {
                    callback(Err(RpcError::Json(e)));
                    return req_id;
                }
            },
            ActiveWireMode::Json => match serialize_request_line(&id, method, params) {
                Ok(bytes) => (bytes, exo_wire::MAX_FRAME_BYTES),
                Err(e) => {
                    callback(Err(RpcError::Json(e)));
                    return req_id;
                }
            },
        };
        if let Err(e) = validate_outbound_payload_len(payload.len(), max_bytes) {
            callback(Err(e));
            return req_id;
        }
        let evicted = {
            let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            map.insert(id.clone(), callback)
        };
        for cb in evicted {
            self.dispatch_tx.send_response(cb, Err(RpcError::Overflow));
        }
        let frame = OutboundFrame {
            request_id: Some(id.clone()),
            bytes: payload,
        };
        match self.outbound.push_drop_oldest(frame) {
            Ok(evicted) => self.resolve_evicted(evicted),
            Err(_) => {
                let cb = self
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                if let Some(cb) = cb {
                    cb(Err(RpcError::Disconnected));
                }
            }
        }
        req_id
    }

    fn enqueue_quiet(&self, bytes: Vec<u8>) {
        let frame = OutboundFrame {
            request_id: None,
            bytes,
        };
        if let Ok(evicted) = self.outbound.push_drop_oldest(frame) {
            self.resolve_evicted(evicted);
        }
    }

    fn resolve_evicted(&self, evicted: Option<OutboundFrame>) {
        let Some(request_id) = evicted.and_then(|frame| frame.request_id) else {
            return;
        };
        let callback = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&request_id);
        if let Some(cb) = callback {
            self.dispatch_tx.send_response(cb, Err(RpcError::Overflow));
        }
    }

    pub fn call_quiet<P: Serialize>(&self, method: &str, params: &P) -> RequestId {
        let num_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let id = num_id.to_string();
        let req_id = RequestId(id.clone());
        if self.closed.load(Ordering::Acquire) {
            return req_id;
        }
        let (payload, max_bytes) = match self.wire_mode {
            ActiveWireMode::Binary {
                use_schema_ids,
                binary_hot_codecs,
                max_payload_bytes,
            } => match encode_binary_request(
                num_id,
                method,
                params,
                use_schema_ids,
                binary_hot_codecs,
            ) {
                Ok(bytes) => (
                    bytes,
                    max_payload_bytes.saturating_add(exo_wire::HEADER_LEN),
                ),
                Err(_) => return req_id,
            },
            ActiveWireMode::Json => match serialize_request_line(&id, method, params) {
                Ok(bytes) => (bytes, exo_wire::MAX_FRAME_BYTES),
                Err(_) => return req_id,
            },
        };
        if validate_outbound_payload_len(payload.len(), max_bytes).is_err() {
            return req_id;
        }
        self.enqueue_quiet(payload);
        req_id
    }

    pub fn call_raw<P: Serialize>(
        &self,
        method: &str,
        params: &P,
        callback: impl FnOnce(Result<Value, RpcError>) + Send + 'static,
    ) -> RequestId {
        self.call_raw_json(
            method,
            params,
            Box::new(move |res| {
                let typed = res.and_then(decode_wire_to_value);
                callback(typed);
            }),
        )
    }

    pub fn call<P: Serialize, R: DeserializeOwned + Send + 'static>(
        &self,
        method: &str,
        params: &P,
        callback: impl FnOnce(Result<R, RpcError>) + Send + 'static,
    ) -> RequestId {
        self.call_raw_json(
            method,
            params,
            Box::new(move |res| {
                let typed = res.and_then(decode_wire_typed::<R>);
                callback(typed);
            }),
        )
    }

    pub fn cancel(&self, id: &RequestId) -> bool {
        let removed = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id.as_str())
            .is_some();
        if removed && !self.closed.load(Ordering::Acquire) {
            let cancel_num = self.next_id.fetch_add(1, Ordering::Relaxed);
            match self.wire_mode {
                ActiveWireMode::Binary {
                    use_schema_ids,
                    binary_hot_codecs,
                    ..
                } => {
                    if binary_hot_codecs && let Ok(target_num) = id.as_str().parse::<u64>() {
                        let body = wire_codec::encode_cancel_param(target_num);
                        let frame = exo_wire::encode_request_frame(
                            cancel_num,
                            METHOD_RPC_CANCEL,
                            use_schema_ids,
                            exo_wire::PayloadEncoding::BinaryTyped,
                            &body,
                        );
                        self.enqueue_quiet(frame);
                    } else if let Ok(json_body) =
                        serde_json::to_vec(&json!({ "requestId": id.as_str() }))
                    {
                        let frame = exo_wire::encode_request_frame(
                            cancel_num,
                            METHOD_RPC_CANCEL,
                            use_schema_ids,
                            exo_wire::PayloadEncoding::JsonUtf8,
                            &json_body,
                        );
                        self.enqueue_quiet(frame);
                    }
                }
                ActiveWireMode::Json => {
                    let cancel_id = format!("c{cancel_num}");
                    let envelope = json!({
                        "version": HOST_CONTRACT_VERSION,
                        "id": cancel_id,
                        "method": METHOD_RPC_CANCEL,
                        "params": { "requestId": id.as_str() },
                    });
                    if let Ok(mut payload) = serde_json::to_vec(&envelope) {
                        payload.push(b'\n');
                        self.enqueue_quiet(payload);
                    }
                }
            }
        }
        removed
    }

    pub fn call_blocking<P: Serialize, R: DeserializeOwned + Send + 'static>(
        &self,
        method: &str,
        params: &P,
        timeout: Duration,
    ) -> Result<R, RpcError> {
        let (tx, rx) = mpsc::channel();
        let id = self.call(method, params, move |res| {
            let _ = tx.send(res);
        });
        match rx.recv_timeout(timeout) {
            Ok(res) => res,
            Err(_) => {
                self.cancel(&id);
                Err(RpcError::Timeout)
            }
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub fn close(&self) {
        // The same teardown as a failure, so a caller blocked on a pending request is released here too. The
        // disconnect event is suppressed: closing on purpose is not a drop, and the dispatch queue is closed right
        // after, so an event would only race its own shutdown.
        if !self.closed.swap(true, Ordering::AcqRel) {
            self.outbound.close();
            self.pipe.cancel();
            let drained = {
                let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
                map.drain()
            };
            for cb in drained {
                self.dispatch_tx
                    .send_response(cb, Err(RpcError::Disconnected));
            }
        }
        self.dispatch_tx.close();
    }
}

#[cfg(windows)]
impl Drop for RpcClient {
    fn drop(&mut self) {
        self.close();
    }
}

fn encode_binary_request<P: Serialize>(
    req_id: u64,
    method: &str,
    params: &P,
    use_schema_ids: bool,
    binary_hot_codecs: bool,
) -> Result<Vec<u8>, serde_json::Error> {
    let json_bytes = serde_json::to_vec(params)?;
    if json_bytes == b"{}" || json_bytes == b"null" {
        return Ok(exo_wire::encode_request_frame(
            req_id,
            method,
            use_schema_ids,
            exo_wire::PayloadEncoding::Empty,
            &[],
        ));
    }
    if binary_hot_codecs
        && matches!(method, METHOD_GAME_GET | METHOD_GAME_EXTRAS)
        && let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&json_bytes)
        && map.len() == 1
        && let Some(Value::String(id)) = map.get("id")
    {
        let body = wire_codec::encode_game_id_param(id);
        return Ok(exo_wire::encode_request_frame(
            req_id,
            method,
            use_schema_ids,
            exo_wire::PayloadEncoding::BinaryTyped,
            &body,
        ));
    }
    Ok(exo_wire::encode_request_frame(
        req_id,
        method,
        use_schema_ids,
        exo_wire::PayloadEncoding::JsonUtf8,
        &json_bytes,
    ))
}

fn decode_wire_typed<R: DeserializeOwned + 'static>(payload: WirePayload) -> Result<R, RpcError> {
    use std::any::{Any, TypeId};
    match payload {
        WirePayload::Json(raw) => serde_json::from_str::<R>(raw.get()).map_err(RpcError::Json),
        WirePayload::Binary { method_id, bytes } => {
            if TypeId::of::<R>() == TypeId::of::<LibraryPayload>()
                && matches!(
                    method_id,
                    exo_wire::METHOD_ID_LIBRARY_GET | exo_wire::METHOD_ID_LIBRARY_REFRESH
                )
            {
                let val = wire_codec::decode_library_payload(&bytes)?;
                return Ok(*Box::<dyn Any>::downcast::<R>(Box::new(val)).unwrap());
            }
            if TypeId::of::<R>() == TypeId::of::<GameGetReply>()
                && method_id == exo_wire::METHOD_ID_GAME_GET
            {
                let val = wire_codec::decode_game_get_reply(&bytes)?;
                return Ok(*Box::<dyn Any>::downcast::<R>(Box::new(val)).unwrap());
            }
            if TypeId::of::<R>() == TypeId::of::<GameExtras>()
                && method_id == exo_wire::METHOD_ID_GAME_EXTRAS
            {
                let val = wire_codec::decode_game_extras(&bytes)?;
                return Ok(*Box::<dyn Any>::downcast::<R>(Box::new(val)).unwrap());
            }
            if TypeId::of::<R>() == TypeId::of::<ShellBootstrap>()
                && method_id == exo_wire::METHOD_ID_SHELL_BOOTSTRAP
            {
                let val = wire_codec::decode_shell_bootstrap(&bytes)?;
                return Ok(*Box::<dyn Any>::downcast::<R>(Box::new(val)).unwrap());
            }
            Err(RpcError::Wire(exo_wire::WireError::InvalidEncoding(
                exo_wire::PayloadEncoding::BinaryTyped as u8,
            )))
        }
    }
}

fn decode_wire_to_value(payload: WirePayload) -> Result<Value, RpcError> {
    match payload {
        WirePayload::Json(raw) => serde_json::from_str::<Value>(raw.get()).map_err(RpcError::Json),
        WirePayload::Binary { .. } => Err(RpcError::Wire(exo_wire::WireError::InvalidEncoding(
            exo_wire::PayloadEncoding::BinaryTyped as u8,
        ))),
    }
}

#[cfg(windows)]
fn read_wire_loop(
    pipe: &pipe::PipeHandle,
    initial_bytes: Vec<u8>,
    pending: &Mutex<PendingTable<PendingCallback>>,
    dispatch_tx: &DispatchQueue,
) -> String {
    let event = match pipe::EventHandle::new() {
        Ok(e) => e,
        Err(e) => return e.to_string(),
    };
    let mut ring = Vec::with_capacity(64 * 1024);
    ring.extend_from_slice(&initial_bytes);
    let mut ring_pos = 0usize;
    let mut chunk = vec![0u8; 64 * 1024];

    loop {
        while ring.len() - ring_pos < exo_wire::HEADER_LEN {
            if ring_pos > 0 {
                ring.drain(..ring_pos);
                ring_pos = 0;
            }
            let n = match pipe.read_overlapped(event.raw(), &mut chunk) {
                Ok(0) => return "eof".into(),
                Ok(n) => n,
                Err(e) => return e.to_string(),
            };
            ring.extend_from_slice(&chunk[..n]);
        }

        let hdr_bytes: [u8; exo_wire::HEADER_LEN] = ring[ring_pos..ring_pos + exo_wire::HEADER_LEN]
            .try_into()
            .unwrap();
        let hdr = match exo_wire::FrameHeader::decode(&hdr_bytes) {
            Ok(h) => h,
            Err(e) => return format!("wire header error: {e}"),
        };
        let payload_len = hdr.payload_len as usize;
        if payload_len > MAX_INBOUND_BYTES {
            return "inbound wire frame exceeded limit".into();
        }
        let frame_total = exo_wire::HEADER_LEN + payload_len;
        while ring.len() - ring_pos < frame_total {
            if ring_pos > 0 {
                ring.drain(..ring_pos);
                ring_pos = 0;
            }
            let needed = frame_total - ring.len();
            let old_len = ring.len();
            let read_len = needed.max(chunk.len()).min(256 * 1024);
            if read_len > chunk.len() {
                chunk.resize(read_len, 0);
            }
            let n = match pipe.read_overlapped(event.raw(), &mut chunk[..read_len]) {
                Ok(0) => return "eof".into(),
                Ok(n) => n,
                Err(e) => return e.to_string(),
            };
            ring.extend_from_slice(&chunk[..n]);
            if ring.len() == old_len {
                return "eof".into();
            }
        }

        let payload = &ring[ring_pos + exo_wire::HEADER_LEN..ring_pos + frame_total];
        dispatch_wire_frame(hdr, payload, pending, dispatch_tx);
        ring_pos += frame_total;
        if ring_pos == ring.len() {
            ring.clear();
            ring_pos = 0;
            if ring.capacity() > 512 * 1024 {
                ring.shrink_to(64 * 1024);
            }
        }
    }
}

fn dispatch_wire_frame(
    hdr: exo_wire::FrameHeader,
    payload: &[u8],
    pending: &Mutex<PendingTable<PendingCallback>>,
    dispatch_tx: &DispatchQueue,
) {
    match hdr.kind {
        exo_wire::FrameKind::ResponseOk => {
            let id = hdr.req_id.to_string();
            let cb = pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            let Some(cb) = cb else {
                return;
            };
            let res = if payload.is_empty() {
                Ok(WirePayload::Json(null_raw()))
            } else {
                match exo_wire::PayloadEncoding::from_u8(payload[0]) {
                    Ok(exo_wire::PayloadEncoding::Empty) => Ok(WirePayload::Json(null_raw())),
                    Ok(exo_wire::PayloadEncoding::JsonUtf8) => {
                        match std::str::from_utf8(&payload[1..]) {
                            Ok(s) => RawValue::from_string(s.to_owned())
                                .map(WirePayload::Json)
                                .map_err(RpcError::Json),
                            Err(_) => Err(RpcError::Wire(exo_wire::WireError::InvalidUtf8)),
                        }
                    }
                    Ok(exo_wire::PayloadEncoding::BinaryTyped) => Ok(WirePayload::Binary {
                        method_id: hdr.method_id,
                        bytes: payload[1..].to_vec(),
                    }),
                    Err(e) => Err(RpcError::Wire(e)),
                }
            };
            let _ = dispatch_tx.send(DispatchWork::Response(cb, res));
        }
        exo_wire::FrameKind::ResponseErr => {
            let id = hdr.req_id.to_string();
            let cb = pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            if let Some(cb) = cb {
                let err = std::str::from_utf8(payload)
                    .unwrap_or("Host request failed")
                    .to_owned();
                let _ = dispatch_tx.send(DispatchWork::Response(cb, Err(RpcError::Host(err))));
            }
        }
        exo_wire::FrameKind::Event => {
            let mut r = exo_wire::WireReader::new(payload);
            let (event_id, event_name) = if hdr.method_id == exo_wire::EVENT_ID_UNKNOWN {
                let Ok(name) = r.get_short_str() else {
                    return;
                };
                (exo_wire::event_id(name), name)
            } else {
                let Some(name) = exo_wire::event_name(hdr.method_id) else {
                    return;
                };
                (hdr.method_id, name)
            };
            let Ok(enc_byte) = r.get_u8() else {
                return;
            };
            let Ok(enc) = exo_wire::PayloadEncoding::from_u8(enc_byte) else {
                return;
            };
            let body = r.remaining_slice();
            match enc {
                exo_wire::PayloadEncoding::BinaryTyped => {
                    let ev = match event_id {
                        exo_wire::EVENT_ID_INSTALL_PROGRESS => {
                            wire_codec::decode_install_progress_frame(body)
                                .ok()
                                .map(HostEvent::InstallProgress)
                        }
                        exo_wire::EVENT_ID_LIBRARY_UPDATED => {
                            wire_codec::decode_library_payload(body)
                                .ok()
                                .map(HostEvent::LibraryUpdated)
                        }
                        _ => None,
                    };
                    if let Some(ev) = ev {
                        let _ = dispatch_tx.send(DispatchWork::Event(Box::new(ev)));
                    }
                }
                exo_wire::PayloadEncoding::Empty => {
                    let ev = parse_event(event_name, "null");
                    let _ = dispatch_tx.send(DispatchWork::Event(Box::new(ev)));
                }
                exo_wire::PayloadEncoding::JsonUtf8 => {
                    let Ok(data_raw) = std::str::from_utf8(body) else {
                        return;
                    };
                    let ev = parse_event(event_name, data_raw);
                    let _ = dispatch_tx.send(DispatchWork::Event(Box::new(ev)));
                }
            }
        }
        exo_wire::FrameKind::BinaryMedia
        | exo_wire::FrameKind::Request
        | exo_wire::FrameKind::Hello
        | exo_wire::FrameKind::HelloAck => {}
    }
}

#[cfg(windows)]
fn read_loop(
    pipe: &pipe::PipeHandle,
    initial_bytes: Vec<u8>,
    pending: &Mutex<PendingTable<PendingCallback>>,
    dispatch_tx: &DispatchQueue,
) -> String {
    let event = match pipe::EventHandle::new() {
        Ok(e) => e,
        Err(e) => return e.to_string(),
    };
    let mut buf = vec![0u8; 32 * 1024];
    let mut line = Vec::with_capacity(4096);
    if !initial_bytes.is_empty() {
        let mut start = 0;
        for i in 0..initial_bytes.len() {
            if initial_bytes[i] != b'\n' {
                continue;
            }
            line.extend_from_slice(&initial_bytes[start..i]);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if !line.is_empty() {
                dispatch_line_to(&line, pending, dispatch_tx);
            }
            line.clear();
            start = i + 1;
        }
        if start < initial_bytes.len() {
            line.extend_from_slice(&initial_bytes[start..]);
        }
    }

    loop {
        let n = match pipe.read_overlapped(event.raw(), &mut buf) {
            Ok(0) => return "eof".into(),
            Ok(n) => n,
            Err(e) => return e.to_string(),
        };
        let mut start = 0;
        for i in 0..n {
            if buf[i] != b'\n' {
                continue;
            }
            if line.len() + (i - start) > MAX_INBOUND_BYTES {
                return "inbound message exceeded limit".into();
            }
            line.extend_from_slice(&buf[start..i]);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if !line.is_empty() {
                dispatch_line_to(&line, pending, dispatch_tx);
            }
            line.clear();
            if line.capacity() > 64 * 1024 {
                line.shrink_to(4096);
            }
            start = i + 1;
        }
        if start < n {
            if line.len() + (n - start) > MAX_INBOUND_BYTES {
                return "inbound message exceeded limit".into();
            }
            line.extend_from_slice(&buf[start..n]);
        }
    }
}

fn raw_fallback(name: &str, data_raw: &str) -> HostEvent {
    HostEvent::Raw {
        event: name.to_string(),
        data: serde_json::from_str::<Value>(data_raw).unwrap_or(Value::Null),
    }
}

fn parse_event(name: &str, data_raw: &str) -> HostEvent {
    match name {
        "library.updated" => serde_json::from_str::<LibraryPayload>(data_raw)
            .map(HostEvent::LibraryUpdated)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "install.progress" => serde_json::from_str::<InstallProgress>(data_raw)
            .map(HostEvent::InstallProgress)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "install.queue" => serde_json::from_str::<InstallQueueEvent>(data_raw)
            .map(HostEvent::InstallQueue)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "game.runState" => serde_json::from_str::<GameRunStateEvent>(data_raw)
            .map(HostEvent::GameRunState)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "launch.status" => serde_json::from_str::<LaunchStatusEvent>(data_raw)
            .map(HostEvent::LaunchStatus)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "app.updateProgress" => serde_json::from_str::<UpdateProgress>(data_raw)
            .map(HostEvent::UpdateProgress)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "app.updateState" => serde_json::from_str::<AppUpdateStateEvent>(data_raw)
            .map(HostEvent::AppUpdateState)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "accounts.progress" => serde_json::from_str::<AccountsProgressEvent>(data_raw)
            .map(HostEvent::AccountsProgress)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "backup.stopped" => serde_json::from_str::<BackupStoppedEvent>(data_raw)
            .map(HostEvent::BackupStopped)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "components.failed" => serde_json::from_str::<ComponentsFailedEvent>(data_raw)
            .map(HostEvent::ComponentsFailed)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "store.changed" => serde_json::from_str::<StoreChangedEvent>(data_raw)
            .map(HostEvent::StoreChanged)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "achievement.unlocked" => serde_json::from_str::<AchievementUnlockedEvent>(data_raw)
            .map(HostEvent::AchievementUnlocked)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "game.achievements" => serde_json::from_str::<GameAchievementsEvent>(data_raw)
            .map(HostEvent::GameAchievements)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "game.detailsUpdated" => serde_json::from_str::<GameDetailsEvent>(data_raw)
            .map(|details| HostEvent::GameDetailsUpdated(Box::new(details)))
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "game.optimizedAgain" => serde_json::from_str::<GameOptimizeEvent>(data_raw)
            .map(HostEvent::GameOptimizedAgain)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "game.optimizeHeld" => serde_json::from_str::<GameOptimizeEvent>(data_raw)
            .map(HostEvent::GameOptimizeHeld)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "compress.progress" => serde_json::from_str::<CompressProgressEvent>(data_raw)
            .map(HostEvent::CompressProgress)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "store.sale" => serde_json::from_str::<StoreSaleEvent>(data_raw)
            .map(HostEvent::StoreSale)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "music.playback" => {
            fn present_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
            where
                D: serde::Deserializer<'de>,
                T: Deserialize<'de>,
            {
                Option::<T>::deserialize(d).map(Some)
            }
            #[derive(Deserialize)]
            struct PlaybackWrap {
                #[serde(default, deserialize_with = "present_option")]
                playback: Option<Option<MusicPlayback>>,
            }
            let pb = if data_raw == "null" {
                None
            } else if let Ok(PlaybackWrap {
                playback: Some(inner),
            }) = serde_json::from_str::<PlaybackWrap>(data_raw)
            {
                inner
            } else {
                serde_json::from_str::<MusicPlayback>(data_raw).ok()
            };
            HostEvent::MusicPlayback(pb)
        }
        "music.volume" => serde_json::from_str::<MusicVolumeEvent>(data_raw)
            .map(HostEvent::MusicVolume)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "music.status" => serde_json::from_str::<MusicStatusEvent>(data_raw)
            .map(HostEvent::MusicStatus)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "capture.state" => serde_json::from_str::<CaptureLiveState>(data_raw)
            .map(HostEvent::CaptureState)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "capture.saved" => serde_json::from_str::<CaptureSavedEvent>(data_raw)
            .map(|ev| HostEvent::CaptureSaved(Box::new(ev)))
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "capture.failed" => serde_json::from_str::<CaptureFailedEvent>(data_raw)
            .map(HostEvent::CaptureFailed)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "capture.libraryChanged" => serde_json::from_str::<CaptureLibraryChangedEvent>(data_raw)
            .map(HostEvent::CaptureLibraryChanged)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "controller.state" => serde_json::from_str::<ControllerStateEvent>(data_raw)
            .map(HostEvent::ControllerState)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "hid.changed" => HostEvent::HidChanged,
        "hid.input" => serde_json::from_str::<HidInputEvent>(data_raw)
            .map(HostEvent::HidInput)
            .unwrap_or_else(|_| raw_fallback(name, data_raw)),
        "shell.window" => raw_fallback(name, data_raw),
        "app.open" => raw_fallback(name, data_raw),
        "anticheat.missing" => raw_fallback(name, data_raw),
        "stores.outage" => raw_fallback(name, data_raw),
        "keys.found" => raw_fallback(name, data_raw),
        _ => raw_fallback(name, data_raw),
    }
}

fn dispatch_line_to(
    raw: &[u8],
    pending: &Mutex<PendingTable<PendingCallback>>,
    dispatch_tx: &DispatchQueue,
) {
    let Ok(env) = serde_json::from_slice::<WireEnvelope<'_>>(raw) else {
        return;
    };
    if let Some(id) = env.id.as_deref() {
        let cb = pending.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        if let Some(cb) = cb {
            let ok = env.ok.unwrap_or(false);
            let res = if ok {
                Ok(WirePayload::Json(
                    env.result.map(RawValue::to_owned).unwrap_or_else(null_raw),
                ))
            } else {
                let err = env
                    .error
                    .as_deref()
                    .unwrap_or("Host request failed")
                    .to_string();
                Err(RpcError::Host(err))
            };
            let _ = dispatch_tx.send(DispatchWork::Response(cb, res));
        }
        return;
    }
    if let Some(name) = env.event.as_deref() {
        let data_raw = env.data.map(RawValue::get).unwrap_or("null");
        let ev = parse_event(name, data_raw);
        let _ = dispatch_tx.send(DispatchWork::Event(Box::new(ev)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig {
            cases: 512,
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        #[test]
        fn prop_c13_pending_table_bounded_ttl_and_zero_callback_leaks(
            cap in 1usize..16,
            ttl_secs in 1u64..10,
            ops in proptest::collection::vec((0u8..4, 0u16..32, 0u64..5), 1..64),
        ) {
            use std::time::{Duration, Instant};

            let mut table = PendingTable::<u64>::new(cap, Duration::from_secs(ttl_secs));
            let mut now = Instant::now();
            let mut inserted: u64 = 0;
            let mut resolved: u64 = 0;
            for (op, id_num, dt) in ops {
                now += Duration::from_secs(dt);
                let id = format!("req-{id_num}");
                match op {
                    0..=2 => {
                        inserted += 1;
                        let evicted = table.insert_at(id, inserted, now);
                        resolved += evicted.len() as u64;
                    }
                    _ => {
                        if table.remove(&id).is_some() {
                            resolved += 1;
                        }
                    }
                }
                prop_assert!(
                    table.entries.len() <= cap,
                    "C-13 pending table exceeded cap {cap}: len={}",
                    table.entries.len()
                );
                prop_assert!(
                    table.order.len() <= cap.saturating_mul(2).saturating_add(65),
                    "C-13 order queue leaked: order_len={} cap={cap}",
                    table.order.len()
                );
            }
            resolved += table.drain().len() as u64;
            prop_assert_eq!(resolved, inserted, "C-13 every pending callback must resolve exactly once");
        }
    }

    const CONTRACT_JSON: &str = include_str!("../../../../contracts/host-v1.json");

    #[test]
    fn host_contract_contains_every_rust_rpc_method() {
        let contract: Value = serde_json::from_str(CONTRACT_JSON).expect("valid host-v1.json");
        assert_eq!(contract["version"], HOST_CONTRACT_VERSION);
        for (section, wire) in [("methods", exo_wire::METHODS), ("events", exo_wire::EVENTS)] {
            let signatures = contract[section].as_object().expect("contract section");
            assert!(signatures.values().all(Value::is_string), "{section}");
            let mut names: Vec<_> = signatures.keys().map(String::as_str).collect();
            names.sort_unstable();
            assert_eq!(
                wire, names,
                "{section} differ from the generated wire table"
            );
        }
        let mut seen = std::collections::HashSet::new();
        for method in USED_METHODS {
            assert!(seen.insert(method), "duplicate Rust RPC method: {method}");
            assert!(
                contract["methods"].get(*method).is_some(),
                "Rust calls undeclared host method: {method}"
            );
        }
    }

    /// The progress record gained control/storeUrl after f7fbfdac without a schema bump, so that host's reply and
    /// this UI's reader disagreed on the layout and the transfer was dropped. The handshake now refuses that pair.
    #[test]
    fn handshake_refuses_a_host_built_on_another_exo_wire_schema() {
        const OLD_HOST_HASH: u64 = 0xbfe6_f378_8064_c569;
        assert_ne!(OLD_HOST_HASH, exo_wire::SCHEMA_HASH);
        let old_host = exo_wire::encode_hello_ack_frame(exo_wire::HelloAckPayload {
            negotiated_version: exo_wire::WIRE_VERSION,
            status: exo_wire::HELLO_STATUS_SCHEMA_MISMATCH,
            flags: exo_wire::FLAG_USE_SCHEMA_IDS | exo_wire::FLAG_BINARY_HOT_CODECS,
            max_frame_bytes: exo_wire::MAX_FRAME_BYTES as u32,
            host_schema_hash: OLD_HOST_HASH,
        });
        match decode_hello_ack(&old_host) {
            Err(RpcError::Wire(exo_wire::WireError::SchemaMismatch(host, ui))) => {
                assert_eq!(host, OLD_HOST_HASH);
                assert_eq!(ui, exo_wire::SCHEMA_HASH);
            }
            Err(other) => panic!("expected a schema refusal, got {other:?}"),
            Ok(_) => panic!("a host on the old schema must be refused, not negotiated with"),
        }

        // The refusal this build's C# host sends at a schema mismatch acknowledges a version it does not implement,
        // so peers that only compare versions stop too. This UI stops on the version before any record arrives.
        let refused_by_version = exo_wire::encode_hello_ack_frame(exo_wire::HelloAckPayload {
            negotiated_version: 0,
            status: exo_wire::HELLO_STATUS_SCHEMA_MISMATCH,
            flags: 0,
            max_frame_bytes: exo_wire::MAX_FRAME_BYTES as u32,
            host_schema_hash: exo_wire::SCHEMA_HASH,
        });
        match decode_hello_ack(&refused_by_version) {
            Err(RpcError::Wire(exo_wire::WireError::UnsupportedVersion(0))) => {}
            other => panic!("a version refusal must stop the handshake, got {other:?}"),
        }

        let matched = exo_wire::encode_hello_ack_frame(exo_wire::HelloAckPayload {
            negotiated_version: exo_wire::WIRE_VERSION,
            status: exo_wire::HELLO_STATUS_OK,
            flags: exo_wire::FLAG_USE_SCHEMA_IDS | exo_wire::FLAG_BINARY_HOT_CODECS,
            max_frame_bytes: exo_wire::MAX_FRAME_BYTES as u32,
            host_schema_hash: exo_wire::SCHEMA_HASH,
        });
        let Negotiation::Binary(mode, leftover) =
            decode_hello_ack(&matched).expect("a matched host negotiates")
        else {
            panic!("a matched host must negotiate binary mode");
        };
        assert!(matches!(
            mode,
            ActiveWireMode::Binary {
                use_schema_ids: true,
                binary_hot_codecs: true,
                ..
            }
        ));
        assert!(leftover.is_empty());
    }

    #[test]
    fn action_result_carries_a_structured_reason() {
        let refused: ActionResult = serde_json::from_str(
            r#"{"ok":false,"message":"A test instance changes nothing on this PC.","reason":"test-instance"}"#,
        )
        .expect("refusal with a reason");
        assert_eq!(refused.reason.as_deref(), Some("test-instance"));
        let plain: ActionResult = serde_json::from_str(r#"{"ok":false,"message":"nope"}"#)
            .expect("reply without a reason");
        assert_eq!(plain.reason, None);
    }

    #[test]
    fn art_base_rejects_traversal_and_unsafe_leaves() {
        let base = ArtBase {
            covers: "https://covers.exo-launcher.local/tok/".into(),
            covers_dir: Some(std::env::temp_dir().to_string_lossy().into_owned()),
        };
        assert!(
            base.local_cover_path("https://covers.exo-launcher.local/tok/..%2Fsecret.png")
                .is_none()
        );
        assert!(
            base.local_cover_path("https://evil.example/tok/a.png")
                .is_none()
        );
    }

    #[test]
    fn parses_music_playback_flat_wrapped_and_null() {
        let flat = br#"{"event":"music.playback","data":{"status":"playing","title":"Track A","artist":"Artist A","provider":"spotify","source":"music"}}"#;
        let wrapped = br#"{"event":"music.playback","data":{"playback":{"status":"paused","title":"Track B"}}}"#;
        let wrapped_null = br#"{"event":"music.playback","data":{"playback":null}}"#;
        let bare_null = br#"{"event":"music.playback","data":null}"#;
        let pending = Mutex::new(PendingTable::with_defaults());
        let queue = DispatchQueue::new(EVENT_QUEUE_CAP);

        dispatch_line_to(flat, &pending, &queue);
        match queue.pop_blocking().unwrap() {
            DispatchWork::Event(ev) => match *ev {
                HostEvent::MusicPlayback(Some(pb)) => {
                    assert_eq!(pb.status, "playing");
                    assert_eq!(pb.title, "Track A");
                    assert_eq!(pb.artist, "Artist A");
                }
                _ => panic!("expected flat MusicPlayback(Some)"),
            },
            _ => panic!("expected flat MusicPlayback(Some)"),
        }

        dispatch_line_to(wrapped, &pending, &queue);
        match queue.pop_blocking().unwrap() {
            DispatchWork::Event(ev) => match *ev {
                HostEvent::MusicPlayback(Some(pb)) => {
                    assert_eq!(pb.status, "paused");
                    assert_eq!(pb.title, "Track B");
                }
                _ => panic!("expected wrapped MusicPlayback(Some)"),
            },
            _ => panic!("expected wrapped MusicPlayback(Some)"),
        }

        dispatch_line_to(wrapped_null, &pending, &queue);
        match queue.pop_blocking().unwrap() {
            DispatchWork::Event(ev) if matches!(*ev, HostEvent::MusicPlayback(None)) => {}
            _ => panic!("expected wrapped MusicPlayback(None)"),
        }

        dispatch_line_to(bare_null, &pending, &queue);
        match queue.pop_blocking().unwrap() {
            DispatchWork::Event(ev) if matches!(*ev, HostEvent::MusicPlayback(None)) => {}
            _ => panic!("expected bare null MusicPlayback(None)"),
        }
    }

    #[test]
    fn parses_all_newly_wired_host_events() {
        type EventCase = (&'static [u8], fn(HostEvent) -> bool);
        let cases: &[EventCase] = &[
            (
                br#"{"event":"music.volume","data":{"level":0.42,"source":"app"}}"#,
                |ev| matches!(ev, HostEvent::MusicVolume(v) if (v.level - 0.42).abs() < 1e-6 && v.source == "app"),
            ),
            (
                br#"{"event":"capture.state","data":{"present":true,"buffering":true,"recording":false}}"#,
                |ev| matches!(ev, HostEvent::CaptureState(s) if s.present && s.buffering && !s.recording),
            ),
            (
                br#"{"event":"capture.saved","data":{"name":"Clip 1","id":"af63dc4c8601ec8c","kind":"clip","game":"Rocket League"}}"#,
                |ev| matches!(ev, HostEvent::CaptureSaved(s) if s.name == "Clip 1" && s.id.as_deref() == Some("af63dc4c8601ec8c") && s.kind == "clip" && s.game == "Rocket League"),
            ),
            (
                br#"{"event":"capture.failed","data":{"message":"Recording stopped: the disk is full."}}"#,
                |ev| matches!(ev, HostEvent::CaptureFailed(f) if f.message == "Recording stopped: the disk is full."),
            ),
            (
                br#"{"event":"capture.libraryChanged","data":{"reason":"retention"}}"#,
                |ev| matches!(ev, HostEvent::CaptureLibraryChanged(c) if c.reason == "retention"),
            ),
            (
                br#"{"event":"controller.state","data":{"id":"pad-1","lx":128,"ly":127,"rx":200,"ry":50,"l2":10,"r2":255,"profile":2,"stopL":1,"stopR":2,"battery":80,"charging":true,"extras":64}}"#,
                |ev| matches!(ev, HostEvent::ControllerState(c) if c.id == "pad-1" && c.lx == 128 && c.r2 == 255 && c.profile == Some(2) && c.extras == 64 && c.charging),
            ),
            (
                br#"{"event":"hid.changed","data":{}}"#,
                |ev| matches!(ev, HostEvent::HidChanged),
            ),
            (
                br#"{"event":"hid.input","data":{"device":"dev1","reportId":5,"data":"AQID"}}"#,
                |ev| matches!(ev, HostEvent::HidInput(h) if h.device == "dev1" && h.report_id == 5 && h.data == "AQID"),
            ),
            (
                br#"{"event":"install.queue","data":{"queuedGameIds":["steam:10"],"pausedDownloads":[],"held":null}}"#,
                |ev| matches!(ev, HostEvent::InstallQueue(q) if q.queued_game_ids == vec!["steam:10"]),
            ),
            (
                br#"{"event":"game.runState","data":{"id":"steam:10","isRunning":true,"canStop":true}}"#,
                |ev| matches!(ev, HostEvent::GameRunState(r) if r.id == "steam:10" && r.is_running && r.can_stop),
            ),
            (
                br#"{"event":"launch.status","data":{"gameId":"steam:10","ok":true,"phase":"running","processId":4242}}"#,
                |ev| matches!(ev, HostEvent::LaunchStatus(l) if l.game_id == "steam:10" && l.phase == "running" && l.process_id == Some(4242)),
            ),
            (
                br#"{"event":"app.updateState","data":{"state":"downloading"}}"#,
                |ev| matches!(ev, HostEvent::AppUpdateState(u) if u.state == "downloading"),
            ),
            (
                br#"{"event":"store.changed","data":{"what":"wishlist"}}"#,
                |ev| matches!(ev, HostEvent::StoreChanged(s) if s.what == "wishlist"),
            ),
            (
                br#"{"event":"game.achievements","data":{"id":"steam:10","unlocked":12,"total":40}}"#,
                |ev| matches!(ev, HostEvent::GameAchievements(a) if a.id == "steam:10" && a.unlocked == 12 && a.total == 40),
            ),
            (
                br#"{"event":"game.optimizedAgain","data":{"title":"Cyberpunk 2077"}}"#,
                |ev| matches!(ev, HostEvent::GameOptimizedAgain(o) if o.title == "Cyberpunk 2077"),
            ),
            (
                br#"{"event":"game.optimizeHeld","data":{"title":"Cyberpunk 2077"}}"#,
                |ev| matches!(ev, HostEvent::GameOptimizeHeld(o) if o.title == "Cyberpunk 2077"),
            ),
            (
                br#"{"event":"compress.progress","data":{"id":"steam:10","compress":{"state":"compressing","percent":0.42,"saved":1024,"sampled":true,"changed":0}}}"#,
                |ev| matches!(ev, HostEvent::CompressProgress(c) if c.id == "steam:10" && c.compress.state == "compressing" && c.compress.saved == 1024),
            ),
            (
                br#"{"event":"store.sale","data":{"appId":"1091500","name":"Cyberpunk 2077","final":2999,"discount":50,"currency":"USD","price":"$29.99"}}"#,
                |ev| matches!(ev, HostEvent::StoreSale(s) if s.app_id == "1091500" && s.discount == 50),
            ),
        ];
        let pending = Mutex::new(PendingTable::with_defaults());
        let queue = DispatchQueue::new(EVENT_QUEUE_CAP);
        for (idx, (payload, check)) in cases.iter().enumerate() {
            dispatch_line_to(payload, &pending, &queue);
            let work = queue.pop_blocking().expect("event dispatched");
            match work {
                DispatchWork::Event(ev) => assert!(check(*ev), "case {idx} failed"),
                _ => panic!("case {idx} was not an Event"),
            }
        }
    }

    #[test]
    fn raw_value_response_dispatch_avoids_value_roundtrip() {
        let line = br#"{"version":1,"id":"7","ok":true,"result":{"ok":true,"artBase":{"covers":"https://covers.exo-launcher.local/"},"settings":{},"library":{"games":[],"count":0},"musicPlayback":{"ok":true,"playback":null}}}"#;
        let pending: Mutex<PendingTable<PendingCallback>> =
            Mutex::new(PendingTable::with_defaults());
        let queue = DispatchQueue::new(EVENT_QUEUE_CAP);
        let (res_tx, res_rx) = mpsc::channel();
        pending.lock().unwrap().insert(
            "7".into(),
            Box::new(move |raw_res| {
                let boot = raw_res.and_then(decode_wire_typed::<ShellBootstrap>);
                let _ = res_tx.send(boot);
            }),
        );
        dispatch_line_to(line, &pending, &queue);
        match queue.pop_blocking().unwrap() {
            DispatchWork::Response(cb, res) => cb(res),
            _ => panic!("expected Response"),
        }
        let boot = res_rx.try_recv().unwrap().expect("decoded ShellBootstrap");
        assert!(boot.ok);
    }

    #[test]
    #[ignore]
    fn bench_dispatch_cost() {
        let mut games = String::from(r#"{"version":1,"id":"1","ok":true,"result":{"games":["#);
        for i in 0..250 {
            if i > 0 {
                games.push(',');
            }
            games.push_str(&format!(
                r#"{{"id":"steam:{i}","title":"Benchmark Game {i}","store":"steam","installed":true,"playtimeMinutes":{},"isRunning":false,"canStop":false,"cover":"https://covers.exo-launcher.local/tok/steam_{i}.jpg","hero":"https://covers.exo-launcher.local/tok/hero_{i}.jpg","logo":"https://covers.exo-launcher.local/tok/logo_{i}.png","status":"Ready","launchTarget":"{i}","genres":["Action","RPG"],"tags":["Singleplayer","Controller"],"variants":[]}}"#,
                i * 15
            ));
        }
        games.push_str(r#"],"count":250,"recent":["steam:1","steam:2"]}}"#);
        let lib_bytes = games.as_bytes();
        let mut reader_times = Vec::with_capacity(50);
        let mut total_times = Vec::with_capacity(50);
        let pending: Mutex<PendingTable<PendingCallback>> =
            Mutex::new(PendingTable::with_defaults());
        let queue = DispatchQueue::new(EVENT_QUEUE_CAP);
        for _ in 0..50 {
            let (done_tx, done_rx) = mpsc::channel();
            pending.lock().unwrap().insert(
                "1".to_string(),
                Box::new(move |res: Result<WirePayload, RpcError>| {
                    let typed = res.and_then(decode_wire_typed::<LibraryPayload>);
                    let _ = done_tx.send(typed.unwrap().games.len());
                }),
            );
            let t0 = std::time::Instant::now();
            dispatch_line_to(lib_bytes, &pending, &queue);
            let reader_ms = t0.elapsed().as_secs_f64() * 1000.0;
            if let DispatchWork::Response(cb, res) = queue.pop_blocking().unwrap() {
                cb(res);
            }
            let count = done_rx.recv().unwrap();
            assert_eq!(count, 250);
            reader_times.push(reader_ms);
            total_times.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        reader_times.sort_by(|a, b| a.total_cmp(b));
        total_times.sort_by(|a, b| a.total_cmp(b));
        println!(
            "LIB_DISPATCH_READER bytes={} n=50 p50={:.3}ms p95={:.3}ms max={:.3}ms",
            lib_bytes.len(),
            reader_times[24],
            reader_times[47],
            reader_times[49]
        );
        println!(
            "LIB_DISPATCH_TOTAL bytes={} n=50 p50={:.3}ms p95={:.3}ms max={:.3}ms",
            lib_bytes.len(),
            total_times[24],
            total_times[47],
            total_times[49]
        );
    }

    #[test]
    fn bounded_queue_drops_oldest_when_full() {
        let q = BoundedQueue::new(3);
        for i in 0..5 {
            assert!(q.push_drop_oldest(i).is_ok());
        }
        assert_eq!(q.pop_blocking(), Some(2));
        assert_eq!(q.pop_blocking(), Some(3));
        assert_eq!(q.pop_blocking(), Some(4));
        q.close();
        assert_eq!(q.pop_blocking(), None);
        assert!(q.push_drop_oldest(9).is_err());
    }

    #[test]
    fn evicted_outbound_frame_resolves_its_pending_callback() {
        let queue = BoundedQueue::new(1);
        let pending: Mutex<PendingTable<PendingCallback>> =
            Mutex::new(PendingTable::with_defaults());
        let seen = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&seen);
        pending.lock().unwrap().insert(
            "1".to_string(),
            Box::new(move |res| {
                assert!(matches!(res, Err(RpcError::Overflow)));
                flag.store(true, Ordering::Release);
            }),
        );
        let first = OutboundFrame {
            request_id: Some("1".to_string()),
            bytes: vec![1],
        };
        let evicted = queue.push_drop_oldest(first).expect("first enqueue");
        assert!(evicted.is_none());
        let second = OutboundFrame {
            request_id: Some("2".to_string()),
            bytes: vec![2],
        };
        let evicted = queue.push_drop_oldest(second).expect("second enqueue");
        let id = evicted.and_then(|f| f.request_id).expect("evicted id");
        assert_eq!(id, "1");
        let callback = pending.lock().unwrap().remove(&id).expect("pending entry");
        callback(Err(RpcError::Overflow));
        assert!(seen.load(Ordering::Acquire));
        assert!(pending.lock().unwrap().entries.is_empty());
    }

    #[test]
    fn dispatch_queue_bounds_events_and_coalesces_music_playback() {
        let q = DispatchQueue::new(4);
        for i in 0..10 {
            q.send(DispatchWork::Event(Box::new(HostEvent::Raw {
                event: format!("u{i}"),
                data: Value::Null,
            })));
        }
        for i in 0..5 {
            q.send(DispatchWork::Event(Box::new(HostEvent::MusicPlayback(
                Some(MusicPlayback {
                    title: format!("track-{i}"),
                    position_ms: Some(i * 1000),
                    ..Default::default()
                }),
            ))));
        }
        let mut presences = Vec::new();
        let mut music = Vec::new();
        q.close();
        while let Some(work) = q.pop_blocking() {
            if let DispatchWork::Event(ev) = work {
                match *ev {
                    HostEvent::Raw { event, .. } => presences.push(event),
                    HostEvent::MusicPlayback(Some(m)) => music.push(m.title),
                    _ => {}
                }
            }
        }
        assert_eq!(presences, vec!["u7", "u8", "u9"]);
        assert_eq!(music, vec!["track-4"]);
    }

    #[test]
    fn parses_all_wp9_push_events() {
        assert!(matches!(
            parse_event("compress.progress", r#"{"id":"steam:730","compress":{"state":"compressing","percent":0.5}}"#),
            HostEvent::CompressProgress(c) if c.id == "steam:730" && c.compress.state == "compressing"
        ));
    }

    #[test]
    fn wire_frame_dispatch_handles_binary_response_event_and_error() {
        let pending: Mutex<PendingTable<PendingCallback>> =
            Mutex::new(PendingTable::with_defaults());
        let queue = DispatchQueue::new(EVENT_QUEUE_CAP);

        let (extras_tx, extras_rx) = mpsc::channel();
        pending.lock().unwrap().insert(
            "11".into(),
            Box::new(move |res| {
                let _ = extras_tx.send(res.and_then(decode_wire_typed::<GameExtras>));
            }),
        );
        let mut ew = exo_wire::WireWriter::with_capacity(64);
        ew.put_u8(exo_wire::PayloadEncoding::BinaryTyped as u8);
        ew.put_bool(true);
        ew.put_u64(55);
        ew.put_u64(66);
        ew.put_opt_u32(Some(9));
        ew.put_opt_u32(Some(25));
        ew.put_opt_str(None);
        ew.put_u32(0);
        ew.put_opt_u64(None);
        ew.put_opt_str(None);
        dispatch_wire_frame(
            exo_wire::FrameHeader {
                version: exo_wire::WIRE_VERSION,
                kind: exo_wire::FrameKind::ResponseOk,
                method_id: exo_wire::METHOD_ID_GAME_EXTRAS,
                req_id: 11,
                payload_len: ew.as_slice().len() as u32,
            },
            ew.as_slice(),
            &pending,
            &queue,
        );
        if let DispatchWork::Response(cb, res) = queue.pop_blocking().unwrap() {
            cb(res);
        }
        let extras = extras_rx.try_recv().unwrap().unwrap();
        assert!(extras.ok);
        assert_eq!(
            (extras.account_revision, extras.coverage_revision),
            (55, 66)
        );
        assert_eq!(extras.achievements_unlocked, Some(9));
        assert_eq!(extras.achievements_total, Some(25));

        let (err_tx, err_rx) = mpsc::channel();
        pending.lock().unwrap().insert(
            "12".into(),
            Box::new(move |res| {
                let _ = err_tx.send(res.and_then(decode_wire_to_value));
            }),
        );
        dispatch_wire_frame(
            exo_wire::FrameHeader {
                version: exo_wire::WIRE_VERSION,
                kind: exo_wire::FrameKind::ResponseErr,
                method_id: exo_wire::METHOD_ID_GAME_GET,
                req_id: 12,
                payload_len: 9,
            },
            b"not found",
            &pending,
            &queue,
        );
        if let DispatchWork::Response(cb, res) = queue.pop_blocking().unwrap() {
            cb(res);
        }
        assert!(matches!(err_rx.try_recv().unwrap(), Err(RpcError::Host(m)) if m == "not found"));

        let mut aw = exo_wire::WireWriter::with_capacity(64);
        aw.put_u8(exo_wire::PayloadEncoding::BinaryTyped as u8);
        aw.put_opt_str(Some("steam:870780"));
        aw.put_str("downloading");
        aw.put_f64(42.5);
        aw.put_u64(512);
        aw.put_u64(1024);
        aw.put_u64(64);
        aw.put_opt_str(None);
        aw.put_str("pause");
        aw.put_opt_str(None);
        aw.put_u8(0b101);
        dispatch_wire_frame(
            exo_wire::FrameHeader {
                version: exo_wire::WIRE_VERSION,
                kind: exo_wire::FrameKind::Event,
                method_id: exo_wire::EVENT_ID_INSTALL_PROGRESS,
                req_id: 0,
                payload_len: aw.as_slice().len() as u32,
            },
            aw.as_slice(),
            &pending,
            &queue,
        );
        assert!(matches!(
            queue.pop_blocking().unwrap(),
            DispatchWork::Event(ev) if matches!(&*ev, HostEvent::InstallProgress(p) if p.phase == "downloading" && p.can_cancel)
        ));

        let status_id = exo_wire::event_id("music.status");
        assert_ne!(status_id, exo_wire::EVENT_ID_UNKNOWN);
        let mut status = exo_wire::WireWriter::with_capacity(64);
        status.put_u8(exo_wire::PayloadEncoding::JsonUtf8 as u8);
        status.put_raw(br#"{"service":"apple","state":"running"}"#);
        dispatch_wire_frame(
            exo_wire::FrameHeader {
                version: exo_wire::WIRE_VERSION,
                kind: exo_wire::FrameKind::Event,
                method_id: status_id,
                req_id: 0,
                payload_len: status.as_slice().len() as u32,
            },
            status.as_slice(),
            &pending,
            &queue,
        );
        queue.close();
        assert!(matches!(
            queue.pop_blocking().unwrap(),
            DispatchWork::Event(ev) if matches!(&*ev, HostEvent::MusicStatus(s) if s.service == "apple" && s.state == "running")
        ));
    }

    #[cfg(windows)]
    #[test]
    fn auto_wire_mode_falls_back_to_json_against_legacy_ndjson_server() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-legacy-fallback-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();

        let server_handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                64 * 1024,
                64 * 1024,
                0,
                null(),
            )
        };
        assert_ne!(server_handle, INVALID_HANDLE_VALUE);
        let handle_addr = server_handle as usize;

        let server = std::thread::spawn(move || {
            let h = handle_addr as windows_sys::Win32::Foundation::HANDLE;
            unsafe {
                ConnectNamedPipe(h, null_mut());
            }
            // The client probes with a binary Hello first, which this pre-exo-wire host cannot answer. The client has
            // to give that connection up and retry NDJSON on a fresh pipe; this server's accept loop serves that one.
            let mut probe = [0u8; 256];
            let mut probe_read = 0u32;
            let _ = unsafe {
                ReadFile(
                    h,
                    probe.as_mut_ptr(),
                    probe.len() as u32,
                    &mut probe_read,
                    null_mut(),
                )
            };
            unsafe {
                CloseHandle(h);
            }
            let next_wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
            let h = unsafe {
                CreateNamedPipeW(
                    next_wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    256 * 1024,
                    256 * 1024,
                    0,
                    null(),
                )
            };
            assert_ne!(h, INVALID_HANDLE_VALUE);
            unsafe {
                ConnectNamedPipe(h, null_mut());
            }
            let mut acc = Vec::new();
            let mut buf = [0u8; 4096];
            let mut lines_seen = 0;
            while lines_seen < 2 {
                let mut read = 0u32;
                let ok = unsafe {
                    ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut())
                };
                if ok == 0 || read == 0 {
                    break;
                }
                acc.extend_from_slice(&buf[..read as usize]);
                while let Some(pos) = acc.iter().position(|&b| b == b'\n') {
                    let line = acc[..pos].to_vec();
                    acc.drain(..=pos);
                    lines_seen += 1;
                    if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                        let id = v.get("id").and_then(Value::as_str).unwrap_or("1");
                        let reply = format!(
                            "{{\"version\":1,\"id\":\"{id}\",\"ok\":true,\"result\":{{\"ok\":true,\"legacy\":true}}}}\n"
                        );
                        let mut written = 0u32;
                        unsafe {
                            WriteFile(
                                h,
                                reply.as_ptr(),
                                reply.len() as u32,
                                &mut written,
                                null_mut(),
                            );
                        }
                    }
                }
            }
            unsafe {
                CloseHandle(h);
            }
        });

        let client = RpcClient::connect_with_preference(
            &pipe_name,
            Duration::from_secs(3),
            WirePreference::Auto,
            |_| {},
        )
        .expect("connect with auto fallback");
        assert_eq!(client.wire_mode(), ActiveWireMode::Json);

        let reply: Value = client
            .call_blocking("system.about", &json!({}), Duration::from_secs(3))
            .expect("legacy json rpc succeeded");
        assert_eq!(reply.get("legacy").and_then(Value::as_bool), Some(true));

        client.close();
        let _ = server.join();
    }

    #[cfg(windows)]
    #[test]
    fn json_only_legacy_host_negotiates_down_and_serves_every_host_v1_method() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-json-all-methods-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();

        let server_handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                256 * 1024,
                256 * 1024,
                0,
                null(),
            )
        };
        assert_ne!(server_handle, INVALID_HANDLE_VALUE);
        let handle_addr = server_handle as usize;
        let expected_methods = exo_wire::METHODS.len();

        let server = std::thread::spawn(move || {
            let h = handle_addr as windows_sys::Win32::Foundation::HANDLE;
            unsafe {
                ConnectNamedPipe(h, null_mut());
            }
            // The client probes with a binary Hello first, which this pre-exo-wire host cannot answer. The client has
            // to give that connection up and retry NDJSON on a fresh pipe; this server's accept loop serves that one.
            let mut probe = [0u8; 256];
            let mut probe_read = 0u32;
            let _ = unsafe {
                ReadFile(
                    h,
                    probe.as_mut_ptr(),
                    probe.len() as u32,
                    &mut probe_read,
                    null_mut(),
                )
            };
            unsafe {
                CloseHandle(h);
            }
            let next_wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
            let h = unsafe {
                CreateNamedPipeW(
                    next_wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    256 * 1024,
                    256 * 1024,
                    0,
                    null(),
                )
            };
            assert_ne!(h, INVALID_HANDLE_VALUE);
            unsafe {
                ConnectNamedPipe(h, null_mut());
            }
            let mut acc = Vec::new();
            let mut buf = [0u8; 16 * 1024];
            let mut handled = 0usize;
            while handled < expected_methods {
                let mut read = 0u32;
                let ok = unsafe {
                    ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut())
                };
                if ok == 0 || read == 0 {
                    break;
                }
                acc.extend_from_slice(&buf[..read as usize]);
                while let Some(pos) = acc.iter().position(|&b| b == b'\n') {
                    let line = acc[..pos].to_vec();
                    acc.drain(..=pos);
                    if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                        let Some(id) = v.get("id").and_then(Value::as_str) else {
                            continue;
                        };
                        let Some(method) = v.get("method").and_then(Value::as_str) else {
                            continue;
                        };
                        handled += 1;
                        let reply = serde_json::to_string(&json!({
                            "version": 1,
                            "id": id,
                            "ok": true,
                            "result": { "method": method }
                        }))
                        .unwrap()
                            + "\n";
                        let mut written = 0u32;
                        unsafe {
                            WriteFile(
                                h,
                                reply.as_ptr(),
                                reply.len() as u32,
                                &mut written,
                                null_mut(),
                            );
                        }
                    }
                }
            }
            unsafe {
                CloseHandle(h);
            }
            handled
        });

        let client = RpcClient::connect_with_preference(
            &pipe_name,
            Duration::from_secs(3),
            WirePreference::Auto,
            |_| {},
        )
        .expect("connect to json-only host");
        assert_eq!(client.wire_mode(), ActiveWireMode::Json);

        for &method in exo_wire::METHODS {
            let reply: Value = client
                .call_blocking(method, &json!({}), Duration::from_secs(3))
                .unwrap_or_else(|e| panic!("json fallback failed for {method}: {e}"));
            assert_eq!(
                reply.get("method").and_then(Value::as_str),
                Some(method),
                "wrong echoed method for {method}"
            );
        }

        client.close();
        let handled = server.join().expect("server thread");
        assert_eq!(handled, exo_wire::METHODS.len());
    }

    #[test]
    fn fuzz_corrupt_binary_hot_decoders_never_panic() {
        let queue = DispatchQueue::new(32);
        let pending: Mutex<PendingTable<PendingCallback>> =
            Mutex::new(PendingTable::with_defaults());
        let mut seed: u64 = 0xd1b5_4a32_d192_ed03;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        let length_bombs: &[&[u8]] = &[
            &[0xFF, 0xFF, 0xFF, 0xFF],
            &[1, 1, 0xFF, 0xFF, 0xFF, 0xFF],
            &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF],
            &[99, 0xFF, 0xFE, 0xFD],
        ];
        for &bomb in length_bombs {
            assert!(wire_codec::decode_game_get_reply(bomb).is_err());
            assert!(wire_codec::decode_library_payload(bomb).is_err());
            assert!(wire_codec::decode_game_extras(bomb).is_err());
            assert!(wire_codec::decode_shell_bootstrap(bomb).is_err());
            assert!(wire_codec::decode_install_progress_frame(bomb).is_err());
        }

        let kinds = [
            exo_wire::FrameKind::Request,
            exo_wire::FrameKind::ResponseOk,
            exo_wire::FrameKind::ResponseErr,
            exo_wire::FrameKind::Event,
            exo_wire::FrameKind::BinaryMedia,
            exo_wire::FrameKind::Hello,
            exo_wire::FrameKind::HelloAck,
        ];

        for case in 0..2048usize {
            let len = (next_u64() as usize) % 128;
            let mut buf = vec![0u8; len];
            for b in &mut buf {
                *b = (next_u64() & 0xFF) as u8;
            }
            let _ = wire_codec::decode_game_get_reply(&buf);
            let _ = wire_codec::decode_library_payload(&buf);
            let _ = wire_codec::decode_game_extras(&buf);
            let _ = wire_codec::decode_shell_bootstrap(&buf);
            let _ = wire_codec::decode_install_progress_frame(&buf);

            let hdr = exo_wire::FrameHeader {
                version: exo_wire::WIRE_VERSION,
                kind: kinds[case % kinds.len()],
                method_id: (next_u64() & 0xFFFF) as u16,
                req_id: case as u64,
                payload_len: buf.len() as u32,
            };
            dispatch_wire_frame(hdr, &buf, &pending, &queue);
        }
    }

    #[cfg(windows)]
    #[test]
    fn corrupt_binary_frame_on_live_pipe_drops_to_error_without_panic_or_hang() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let cases: &[(&str, Vec<u8>)] = &[
            (
                "bad_magic_garbage",
                b"NOT_EXW1_CORRUPT_GARBAGE_BYTES_0123456789".to_vec(),
            ),
            ("oversized_payload_len", {
                let mut h = exo_wire::FrameHeader {
                    version: exo_wire::WIRE_VERSION,
                    kind: exo_wire::FrameKind::ResponseOk,
                    method_id: exo_wire::METHOD_ID_GAME_GET,
                    req_id: 1,
                    payload_len: 4,
                }
                .encode()
                .to_vec();
                h[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
                h
            }),
            ("invalid_encoding_byte", {
                let mut w = exo_wire::WireWriter::with_capacity(32);
                w.reserve_header();
                w.put_u8(99);
                w.put_raw(b"bad");
                w.finalize_frame(
                    exo_wire::FrameKind::ResponseOk,
                    exo_wire::METHOD_ID_GAME_GET,
                    1,
                );
                w.into_vec()
            }),
            ("invalid_utf8_json_payload", {
                let mut w = exo_wire::WireWriter::with_capacity(32);
                w.reserve_header();
                w.put_u8(exo_wire::PayloadEncoding::JsonUtf8 as u8);
                w.put_raw(&[0xFF, 0xFE, 0xFD, 0xFC]);
                w.finalize_frame(
                    exo_wire::FrameKind::ResponseOk,
                    exo_wire::METHOD_ID_GAME_GET,
                    1,
                );
                w.into_vec()
            }),
            ("truncated_payload_eof", {
                let mut h = exo_wire::FrameHeader {
                    version: exo_wire::WIRE_VERSION,
                    kind: exo_wire::FrameKind::ResponseOk,
                    method_id: exo_wire::METHOD_ID_GAME_GET,
                    req_id: 1,
                    payload_len: 1024,
                }
                .encode()
                .to_vec();
                h.extend_from_slice(&[1, 2, 3, 4]);
                h
            }),
        ];

        for (label, corrupt_bytes) in cases {
            let pipe_name = format!(
                "exo-corrupt-{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let full = format!(r"\\.\pipe\{pipe_name}");
            let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();

            let server_handle = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    64 * 1024,
                    64 * 1024,
                    0,
                    null(),
                )
            };
            assert_ne!(
                server_handle, INVALID_HANDLE_VALUE,
                "pipe create for {label}"
            );
            let handle_addr = server_handle as usize;
            let payload_to_send = corrupt_bytes.clone();

            let server = std::thread::spawn(move || {
                let h = handle_addr as windows_sys::Win32::Foundation::HANDLE;
                unsafe {
                    ConnectNamedPipe(h, null_mut());
                }
                let mut buf = [0u8; 256];
                let mut read = 0u32;
                let _ = unsafe {
                    ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut())
                };
                let ack = exo_wire::encode_hello_ack_frame(exo_wire::HelloAckPayload {
                    negotiated_version: exo_wire::WIRE_VERSION,
                    status: exo_wire::HELLO_STATUS_OK,
                    flags: exo_wire::FLAG_USE_SCHEMA_IDS | exo_wire::FLAG_BINARY_HOT_CODECS,
                    max_frame_bytes: exo_wire::MAX_FRAME_BYTES as u32,
                    host_schema_hash: exo_wire::SCHEMA_HASH,
                });
                let mut written = 0u32;
                let _ = unsafe {
                    WriteFile(h, ack.as_ptr(), ack.len() as u32, &mut written, null_mut())
                };
                let _ = unsafe {
                    ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut())
                };
                let _ = unsafe {
                    WriteFile(
                        h,
                        payload_to_send.as_ptr(),
                        payload_to_send.len() as u32,
                        &mut written,
                        null_mut(),
                    )
                };
                unsafe {
                    CloseHandle(h);
                }
            });

            let client = RpcClient::connect_with_preference(
                &pipe_name,
                Duration::from_secs(3),
                WirePreference::Binary,
                |_| {},
            )
            .unwrap_or_else(|e| panic!("connect binary for {label}: {e}"));

            let started = std::time::Instant::now();
            let res: Result<Value, RpcError> = client.call_blocking(
                "game.get",
                &json!({ "id": "steam:1" }),
                Duration::from_secs(2),
            );
            assert!(
                res.is_err(),
                "expected error on corrupt frame case {label}, got {res:?}"
            );
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "corrupt frame case {label} hung until timeout"
            );

            client.close();
            let _ = server.join();
        }
    }

    #[test]
    fn serialize_request_line_emits_protocol_envelope_directly() {
        #[derive(Serialize)]
        struct P<'a> {
            id: &'a str,
        }
        let raw =
            serialize_request_line("9", "game.get", &P { id: "steam:730" }).expect("serialize");
        assert_eq!(raw.last(), Some(&b'\n'));
        let parsed: Value = serde_json::from_slice(&raw).expect("parse");
        assert_eq!(parsed["version"], HOST_CONTRACT_VERSION);
        assert_eq!(parsed["id"], "9");
        assert_eq!(parsed["method"], "game.get");
        assert_eq!(parsed["params"]["id"], "steam:730");
    }

    #[cfg(windows)]
    #[test]
    fn call_quiet_sends_without_pending_callback_and_drops_reply() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-quiet-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
        let server_handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                64 * 1024,
                64 * 1024,
                0,
                null(),
            )
        };
        assert_ne!(server_handle, INVALID_HANDLE_VALUE);
        let handle_addr = server_handle as usize;

        let server = std::thread::spawn(move || {
            let h = handle_addr as windows_sys::Win32::Foundation::HANDLE;
            unsafe {
                ConnectNamedPipe(h, null_mut());
            }
            let mut buf = [0u8; 4096];
            let mut acc = Vec::new();
            let mut seen_methods = Vec::new();
            while seen_methods.len() < 2 {
                let mut read = 0u32;
                let ok = unsafe {
                    ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut())
                };
                if ok == 0 || read == 0 {
                    break;
                }
                acc.extend_from_slice(&buf[..read as usize]);
                while let Some(pos) = acc.iter().position(|&b| b == b'\n') {
                    let line: Vec<u8> = acc.drain(..=pos).collect();
                    let Ok(val) = serde_json::from_slice::<Value>(&line) else {
                        continue;
                    };
                    let id = val["id"].as_str().unwrap_or("").to_string();
                    let method = val["method"].as_str().unwrap_or("").to_string();
                    seen_methods.push(method.clone());
                    let resp = format!(
                        "{{\"id\":\"{id}\",\"ok\":true,\"result\":{{\"echo\":\"{method}\"}}}}\n"
                    );
                    let mut written = 0u32;
                    let _ = unsafe {
                        WriteFile(
                            h,
                            resp.as_ptr(),
                            resp.len() as u32,
                            &mut written,
                            null_mut(),
                        )
                    };
                }
            }
            unsafe {
                CloseHandle(h);
            }
            seen_methods
        });

        let client = RpcClient::connect_with_preference(
            &pipe_name,
            Duration::from_secs(3),
            WirePreference::Json,
            |_| {},
        )
        .expect("connect json");

        let quiet_id = client.call_quiet("telemetry.track", &json!({ "room": "library" }));
        assert!(!quiet_id.as_str().is_empty());
        assert!(client.pending.lock().unwrap().entries.is_empty());
        assert!(!client.cancel(&quiet_id));

        let reply: Value = client
            .call_blocking("shell.windowState", &json!({}), Duration::from_secs(3))
            .expect("follow-up blocking call succeeds");
        assert_eq!(reply["echo"], "shell.windowState");

        client.close();
        let methods = server.join().expect("server thread");
        assert_eq!(methods, vec!["telemetry.track", "shell.windowState"]);
    }

    #[cfg(windows)]
    #[test]
    fn c03_closed_outbound_callback_does_not_deadlock_on_reentrant_access() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use std::sync::mpsc;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-c03-reentrant-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
        let server_handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                null(),
            )
        };
        assert_ne!(server_handle, INVALID_HANDLE_VALUE);
        let handle_addr = server_handle as usize;
        let server = std::thread::spawn(move || {
            let h = handle_addr as windows_sys::Win32::Foundation::HANDLE;
            unsafe {
                ConnectNamedPipe(h, null_mut());
                CloseHandle(h);
            }
        });

        let client = Arc::new(
            RpcClient::connect_with_preference(
                &pipe_name,
                Duration::from_secs(3),
                WirePreference::Json,
                |_| {},
            )
            .expect("connect"),
        );
        client.close();
        let _ = server.join();

        let (done_tx, done_rx) = mpsc::channel();
        let client_for_thread = Arc::clone(&client);
        std::thread::spawn(move || {
            let client_in_cb = Arc::clone(&client_for_thread);
            client_for_thread.call("library.get", &json!({}), move |res: Result<Value, _>| {
                assert!(matches!(res, Err(RpcError::Disconnected)));
                let _ =
                    client_in_cb.call("shell.windowState", &json!({}), |_: Result<Value, _>| {});
                let _ = done_tx.send(());
            });
        });

        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("C-03 callback deadlocked while pending mutex was held");
    }

    /// A host that is slow to answer the binary Hello (a loaded machine, a first start) used to make the client
    /// switch to NDJSON on the same pipe while the host committed to exo-wire and then closed it. The UI connected
    /// once, so that was a permanent error screen. The legacy negotiation must happen on a fresh pipe instead.
    #[cfg(windows)]
    #[test]
    fn auto_wire_retries_legacy_on_a_fresh_pipe_and_never_mixes_framing() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-fresh-pipe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();

        let open_instance = |wide: &[u16]| unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                64 * 1024,
                64 * 1024,
                0,
                null(),
            )
        };

        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let first_handle = open_instance(&wide);
        assert_ne!(first_handle, INVALID_HANDLE_VALUE);
        let first_handle = first_handle as usize;
        let wide2 = wide.clone();

        let server = std::thread::spawn(move || {
            let first_handle = first_handle as windows_sys::Win32::Foundation::HANDLE;
            unsafe {
                ConnectNamedPipe(first_handle, null_mut());
            }
            let mut buf = [0u8; 512];
            let mut read = 0u32;
            let _ = unsafe {
                ReadFile(
                    first_handle,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut read,
                    null_mut(),
                )
            };
            assert_eq!(&buf[..read as usize][..4], b"EXW1", "binary Hello expected");
            assert_eq!(
                read as usize,
                exo_wire::HEADER_LEN + exo_wire::HELLO_PAYLOAD_LEN,
                "first pipe must receive only binary Hello and zero mixed NDJSON bytes"
            );
            std::thread::sleep(AUTO_HELLO_GRACE + Duration::from_millis(150));
            let ack = exo_wire::encode_hello_ack_frame(exo_wire::HelloAckPayload {
                negotiated_version: exo_wire::WIRE_VERSION,
                status: exo_wire::HELLO_STATUS_OK,
                flags: 0,
                max_frame_bytes: exo_wire::MAX_FRAME_BYTES as u32,
                host_schema_hash: exo_wire::SCHEMA_HASH,
            });
            let mut written = 0u32;
            let _ = unsafe {
                WriteFile(
                    first_handle,
                    ack.as_ptr(),
                    ack.len() as u32,
                    &mut written,
                    null_mut(),
                )
            };
            unsafe { CloseHandle(first_handle) };
            let _ = ready_tx.send(());

            let second = open_instance(&wide2);
            assert_ne!(second, INVALID_HANDLE_VALUE);
            unsafe { ConnectNamedPipe(second, null_mut()) };
            let mut acc = Vec::new();
            let mut handled = 0usize;
            while handled < 1 {
                let mut read = 0u32;
                let ok = unsafe {
                    ReadFile(
                        second,
                        buf.as_mut_ptr(),
                        buf.len() as u32,
                        &mut read,
                        null_mut(),
                    )
                };
                if ok == 0 || read == 0 {
                    break;
                }
                acc.extend_from_slice(&buf[..read as usize]);
                while let Some(pos) = acc.iter().position(|&b| b == b'\n') {
                    let line = acc[..pos].to_vec();
                    acc.drain(..=pos);
                    if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                        let Some(id) = v.get("id").and_then(Value::as_str) else {
                            continue;
                        };
                        handled += 1;
                        let reply = serde_json::to_string(&json!({
                            "version": 1,
                            "id": id,
                            "ok": true,
                            "result": { "freshPipe": true }
                        }))
                        .unwrap()
                            + "\n";
                        let mut written = 0u32;
                        unsafe {
                            WriteFile(
                                second,
                                reply.as_ptr(),
                                reply.len() as u32,
                                &mut written,
                                null_mut(),
                            )
                        };
                    }
                }
            }
            unsafe { CloseHandle(second) };
            let _ = done_tx.send(handled);
        });

        let client = RpcClient::connect_with_preference(
            &pipe_name,
            Duration::from_secs(5),
            WirePreference::Auto,
            |_| {},
        )
        .expect("connect must recover on a fresh pipe");
        assert_eq!(client.wire_mode(), ActiveWireMode::Json);
        ready_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("the binary-first pipe must be given up");
        let reply: Value = client
            .call_blocking("system.about", &json!({}), Duration::from_secs(3))
            .expect("legacy json rpc on the fresh pipe");
        assert_eq!(reply.get("freshPipe").and_then(Value::as_bool), Some(true));
        client.close();
        assert_eq!(
            done_rx
                .recv_timeout(Duration::from_secs(3))
                .expect("second connection served"),
            1
        );
        server.join().expect("server thread");
    }

    /// One teardown for a failed read or write: it completes every pending call, emits exactly one disconnect, and
    /// a second failure on the same client does nothing. Before this, a write failure ended the writer thread
    /// without failing the calls it had queued.
    #[cfg(windows)]
    #[test]
    fn teardown_completes_pending_calls_once_and_is_idempotent() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-teardown-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
        let server_handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                64 * 1024,
                64 * 1024,
                0,
                null(),
            )
        };
        assert_ne!(server_handle, INVALID_HANDLE_VALUE);
        let handle_addr = server_handle as usize;
        let server = std::thread::spawn(move || {
            let h = handle_addr as windows_sys::Win32::Foundation::HANDLE;
            unsafe { ConnectNamedPipe(h, null_mut()) };
            let mut buf = [0u8; 512];
            let mut read = 0u32;
            let _ =
                unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut()) };
            let ack = exo_wire::encode_hello_ack_frame(exo_wire::HelloAckPayload {
                negotiated_version: exo_wire::WIRE_VERSION,
                status: exo_wire::HELLO_STATUS_OK,
                flags: 0,
                max_frame_bytes: exo_wire::MAX_FRAME_BYTES as u32,
                host_schema_hash: exo_wire::SCHEMA_HASH,
            });
            let mut written = 0u32;
            let _ =
                unsafe { WriteFile(h, ack.as_ptr(), ack.len() as u32, &mut written, null_mut()) };
            std::thread::sleep(Duration::from_millis(600));
            unsafe { CloseHandle(h) };
        });

        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let client = RpcClient::connect_with_preference(
            &pipe_name,
            Duration::from_secs(3),
            WirePreference::Binary,
            move |ev| {
                if matches!(ev, HostEvent::Disconnected(_)) {
                    seen.lock().unwrap().push(());
                }
            },
        )
        .expect("binary connect");
        let (tx, rx) = std::sync::mpsc::channel();
        let _id = client.call(
            "system.about",
            &json!({}),
            move |res: Result<Value, RpcError>| {
                let _ = tx.send(res.err().map(|e| matches!(e, RpcError::Disconnected)));
            },
        );
        assert!(
            client.teardown("write failed: simulated"),
            "the first teardown owns the failure"
        );
        assert!(
            !client.teardown("write failed: simulated again"),
            "a second teardown must be a no-op"
        );
        let outcome = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("pending call completed");
        assert_eq!(outcome, Some(true), "pending call failed as disconnected");
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(
            events.lock().unwrap().len(),
            1,
            "exactly one disconnect event"
        );
        assert!(client.is_closed());
        client.close();
        server.join().expect("server thread");
    }

    /// The startup connect retries with bounded backoff, so a host that starts its first pipe instance a moment
    /// after the UI does not leave the UI on an error screen.
    #[cfg(windows)]
    #[test]
    fn connect_retrying_reaches_a_host_that_listens_late() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-late-host-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
        let server = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let h = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    64 * 1024,
                    64 * 1024,
                    0,
                    null(),
                )
            };
            assert_ne!(h, INVALID_HANDLE_VALUE);
            unsafe { ConnectNamedPipe(h, null_mut()) };
            let mut buf = [0u8; 512];
            let mut read = 0u32;
            let _ =
                unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut()) };
            let ack = exo_wire::encode_hello_ack_frame(exo_wire::HelloAckPayload {
                negotiated_version: exo_wire::WIRE_VERSION,
                status: exo_wire::HELLO_STATUS_OK,
                flags: 0,
                max_frame_bytes: exo_wire::MAX_FRAME_BYTES as u32,
                host_schema_hash: exo_wire::SCHEMA_HASH,
            });
            let mut written = 0u32;
            let _ =
                unsafe { WriteFile(h, ack.as_ptr(), ack.len() as u32, &mut written, null_mut()) };
            std::thread::sleep(Duration::from_millis(300));
            unsafe { CloseHandle(h) };
        });

        let client = RpcClient::connect_retrying(
            &pipe_name,
            Duration::from_secs(5),
            WirePreference::Binary,
            |_| {},
        )
        .expect("a late host is still reached");
        assert!(!client.is_closed());
        client.close();
        server.join().expect("server thread");
    }

    /// A cold binary host can take longer than one short read to answer the Hello. Answering late must not be read as
    /// answering with a different wire: the first 200 ms timeout used to downgrade the connection to legacy NDJSON, which
    /// a host that speaks exo-wire can never serve.
    #[cfg(windows)]
    #[test]
    fn a_slow_cold_start_is_not_downgraded_to_legacy_json() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-slow-hello-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
        let server = std::thread::spawn(move || {
            let h = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    64 * 1024,
                    64 * 1024,
                    0,
                    null(),
                )
            };
            assert_ne!(h, INVALID_HANDLE_VALUE);
            unsafe { ConnectNamedPipe(h, null_mut()) };
            let mut buf = [0u8; 512];
            let mut read = 0u32;
            let _ =
                unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut()) };
            // A cold start: the host is up but has not finished answering the Hello yet.
            std::thread::sleep(Duration::from_millis(800));
            let ack = exo_wire::encode_hello_ack_frame(exo_wire::HelloAckPayload {
                negotiated_version: exo_wire::WIRE_VERSION,
                status: exo_wire::HELLO_STATUS_OK,
                flags: 0,
                max_frame_bytes: exo_wire::MAX_FRAME_BYTES as u32,
                host_schema_hash: exo_wire::SCHEMA_HASH,
            });
            let mut written = 0u32;
            let _ =
                unsafe { WriteFile(h, ack.as_ptr(), ack.len() as u32, &mut written, null_mut()) };
            std::thread::sleep(Duration::from_millis(200));
            unsafe { CloseHandle(h) };
        });

        let client = RpcClient::connect_with_preference(
            &pipe_name,
            Duration::from_secs(5),
            WirePreference::Auto,
            |_| {},
        )
        .expect("the slow host is reached");
        assert!(
            matches!(client.wire_mode(), ActiveWireMode::Binary { .. }),
            "a late Hello is still the binary wire, not a downgrade to legacy NDJSON"
        );
        client.close();
        server.join().expect("server thread");
    }

    /// The legacy retry spends what is left of the caller's connect budget. A broken first connection used to restart
    /// the full timeout on the next attempt, so the window could stay on "Connecting" for several times the budget.
    #[cfg(windows)]
    #[test]
    fn the_legacy_retry_stays_inside_the_connect_budget() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-legacy-budget-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
        let server = std::thread::spawn(move || {
            // Spend 350 ms of the caller's 1200 ms budget before the first pipe instance even listens, so a fresh
            // timeout copy inside RetryLegacy would overshoot 1550+ ms instead of staying within ~1200 ms.
            std::thread::sleep(Duration::from_millis(350));
            let h = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    64 * 1024,
                    64 * 1024,
                    0,
                    null(),
                )
            };
            assert_ne!(h, INVALID_HANDLE_VALUE);
            unsafe { ConnectNamedPipe(h, null_mut()) };
            let mut buf = [0u8; 512];
            let mut read = 0u32;
            let _ =
                unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut()) };
            // A host that answers the Hello with something that is not exo-wire, then goes away: only Auto reaches the
            // legacy retry, on a new connection the host does not have ready.
            let mut written = 0u32;
            let _ = unsafe { WriteFile(h, b"X".as_ptr(), 1, &mut written, null_mut()) };
            std::thread::sleep(Duration::from_millis(2200));
            unsafe { CloseHandle(h) };
        });

        let timeout = Duration::from_millis(1200);
        let started = Instant::now();
        let outcome =
            RpcClient::connect_with_preference(&pipe_name, timeout, WirePreference::Auto, |_| {});
        let elapsed = started.elapsed();
        assert!(
            outcome.is_err(),
            "no second instance ever answers the legacy hello"
        );
        assert!(
            elapsed >= Duration::from_millis(1050),
            "the attempt uses the budget it was given ({elapsed:?})"
        );
        assert!(
            elapsed < Duration::from_millis(1500),
            "the legacy retry spends only the remaining budget, never a fresh timeout ({elapsed:?} for {timeout:?})"
        );
        server.join().expect("server thread");
    }

    /// Draining pending calls during `close()` or `teardown()` must route completions through the dispatch thread
    /// instead of running callbacks synchronously on the closing or reader/writer thread, where a callback that
    /// acquires a caller mutex or re-enters `RpcClient` would deadlock or block I/O.
    #[cfg(windows)]
    #[test]
    fn drained_pending_callbacks_run_on_dispatch_thread_without_lock_inversion() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = format!(
            "exo-drain-dispatch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
        let (req_seen_tx, req_seen_rx) = std::sync::mpsc::channel::<()>();
        let (drop_srv_tx, drop_srv_rx) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let h = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    64 * 1024,
                    64 * 1024,
                    0,
                    null(),
                )
            };
            assert_ne!(h, INVALID_HANDLE_VALUE);
            unsafe { ConnectNamedPipe(h, null_mut()) };
            // Read the request once it reaches the wire, then hold without answering so it stays pending until close().
            let mut buf = [0u8; 512];
            let mut read = 0u32;
            let _ =
                unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut()) };
            let _ = req_seen_tx.send(());
            let _ = drop_srv_rx.recv_timeout(Duration::from_secs(5));
            unsafe { CloseHandle(h) };
        });

        let client = RpcClient::connect_with_preference(
            &pipe_name,
            Duration::from_secs(3),
            WirePreference::Json,
            |_| {},
        )
        .expect("connect");

        let caller_lock = Arc::new(Mutex::new(false));
        let cb_lock = Arc::clone(&caller_lock);
        let cb_client = Arc::clone(&client);
        let (done_tx, done_rx) = std::sync::mpsc::channel::<(String, bool)>();

        client.call::<_, serde_json::Value>("library.get", &serde_json::json!({}), move |res| {
            assert!(matches!(res, Err(RpcError::Disconnected)));
            // Re-enter RpcClient and acquire caller_lock, which the caller thread holds across client.close().
            // If close() ran this callback synchronously on the caller thread, locking cb_lock would deadlock!
            let guard = cb_lock
                .lock()
                .expect("caller lock must not be held by this thread");
            let thread_name = std::thread::current().name().unwrap_or("").to_string();
            let _ = cb_client.call_quiet("shell.heartbeat", &serde_json::json!({}));
            let _ = done_tx.send((thread_name, *guard));
        });

        req_seen_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("request written to pipe and pending");

        {
            let mut held = caller_lock.lock().expect("lock");
            *held = true;
            // Hold caller_lock across close() to prove close() does not invoke drained callbacks synchronously.
            client.close();
        }

        let (thread_name, saw_updated_guard) = done_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("drained callback delivered on dispatch thread");
        assert_eq!(thread_name, "exo-rpc-dispatch");
        assert!(saw_updated_guard);

        drop(client);
        let _ = drop_srv_tx.send(());
        server.join().expect("server thread");
    }
}
