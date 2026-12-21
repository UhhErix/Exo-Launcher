use crate::boot::BootState;
use crate::downloads::DownloadsState;
use crate::events::EventRegistry;
use crate::gamepad::GamepadAction;
use crate::image_cache::{CacheRoom, ImageLruCache, bucket_dim, scale_bucket};
use crate::key_modal::KeyModalState;
use crate::library_state::is_installing_game;
use crate::media_state::MediaState;
use crate::palette::PaletteResults;
use crate::settings_state::SettingsHostState;
use crate::setup::SetupFlow;
use crate::shell::ShellChromeState;
use crate::whats_new::WhatsNewState;
use exo_rpc::types::COVER_CACHE_ORIGIN;
use exo_rpc::{
    ActionResult, AppUpdateStateEvent, ArtBase, CaptureLiveState, CaptureSavedEvent,
    CaptureStatusReply, Game, GameDetails, GameExtras, GameProperties, GameRunStateEvent,
    HostEvent, InstallProgress, InstallQueueEvent, KeyPreview, LaunchStatusEvent, LauncherSettings,
    LibraryPayload, METHOD_GAME_CANCEL_INSTALL, METHOD_GAME_INSTALL, METHOD_GAME_OPEN_FOLDER,
    METHOD_GAME_PAUSE_INSTALL, METHOD_GAME_UPDATE, METHOD_LIBRARY_REFRESH, MusicPlayback,
    MusicVolumeEvent, ShellBootstrap, remote_art,
};
use rune::{Image, ImageCache, TextEdit, Tx, Waker};
use serde_json::json;
use std::cell::{Cell, RefCell};
#[cfg(test)]
use std::collections::VecDeque;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

#[cfg(windows)]
use exo_rpc::RpcClient;

mod artwork;
mod controller;
mod games;
mod host;
#[cfg(test)]
mod library_sort_and_confirm_tests;
mod memory;
mod navigation;
mod palette;
mod snapshot;
mod startup;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod upload_proof;

pub use palette::{PaletteItem, PaletteTarget};
pub use snapshot::{LibrarySnapshot, LibrarySort, parse_iso_utc_ms};
#[cfg(test)]
pub(crate) use upload_proof::{art_mark, first_upload_frame};

pub const HERO_IMAGE_DIM: f32 = 1280.0;

pub(crate) const WAKE_ART_SETTLE: rune::WakeKey = rune::WakeKey::new(1);
pub(crate) const WAKE_CONFIRM_ARM: rune::WakeKey = rune::WakeKey::new(2);
pub(crate) const WAKE_BOOT_HOLD: rune::WakeKey = rune::WakeKey::new(5);
pub(crate) const WAKE_KEY_COPIED: rune::WakeKey = rune::WakeKey::new(6);
pub(crate) const WAKE_CAPTURES_POLL: rune::WakeKey = rune::WakeKey::new(7);
pub(crate) const WAKE_CAPTURE_CLOCK: rune::WakeKey = rune::WakeKey::new(8);
pub(crate) const WAKE_CAPTURE_VIDEO: rune::WakeKey = rune::WakeKey::new(9);
pub(crate) const WAKE_CAPTURE_COPIED: rune::WakeKey = rune::WakeKey::new(10);
pub(crate) const WAKE_CAPTURE_DECODE: rune::WakeKey = rune::WakeKey::new(11);
pub(crate) const WAKE_CAPTURE_SAVE: rune::WakeKey = rune::WakeKey::new(12);

#[derive(Clone, Debug)]
pub enum RemoteImageStatus {
    Loaded,
    Loading,
    Failed,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Room {
    #[default]
    Library,
    Discord,
    Music,
    Settings,
}

impl Room {
    pub const NAV_TABS: [Room; 3] = [Room::Library, Room::Discord, Room::Music];

    pub const fn label(self) -> &'static str {
        match self {
            Room::Library => "Library",
            Room::Discord => "Discord",
            Room::Music => "Music",
            Room::Settings => "Settings",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Room::Library => "nav-library",
            Room::Discord => "nav-discord",
            Room::Music => "nav-music",
            Room::Settings => "nav-settings",
        }
    }

    pub const fn tab_index(self) -> usize {
        match self {
            Room::Library => 0,
            Room::Discord => 1,
            Room::Music => 2,
            Room::Settings => 3,
        }
    }
}

#[cfg(test)]
thread_local! {
    static TEST_CLOCK_UNIX_SECS: Cell<Option<i64>> = const { Cell::new(None) };
}

#[cfg(test)]
pub(crate) const PROOF_CLOCK_UNIX_SECS: i64 = 1_796_701_680;

#[cfg(test)]
pub(crate) struct ProofClockGuard(Option<i64>);

#[cfg(test)]
impl ProofClockGuard {
    pub(crate) fn fixed(secs: i64) -> Self {
        let prev = TEST_CLOCK_UNIX_SECS.with(|c| c.replace(Some(secs)));
        Self(prev)
    }
}

#[cfg(test)]
impl Drop for ProofClockGuard {
    fn drop(&mut self) {
        TEST_CLOCK_UNIX_SECS.with(|c| c.set(self.0));
    }
}

pub fn now_unix_secs() -> i64 {
    #[cfg(test)]
    if let Some(fixed) = TEST_CLOCK_UNIX_SECS.with(Cell::get) {
        return fixed;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn now_unix_ms() -> i64 {
    #[cfg(test)]
    if let Some(fixed) = TEST_CLOCK_UNIX_SECS.with(Cell::get) {
        return fixed.saturating_mul(1000);
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextMenuTarget {
    Bar(crate::bar_modules::Id),
    SearchCapsule,
    NavTab(Room),
    CaptureButton,
    Clip(String),
    SettingsButton,
    GameCard(String),
    LibraryFolder(String),
    /// The progress control on the game page: pause, open the store's page, or
    /// cancel the transfer, as the host said this transfer allows.
    TransferActions {
        game_id: String,
        can_cancel: bool,
        control: exo_rpc::TransferControl,
        store_url: Option<String>,
    },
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
    MusicService,
    LibrarySort,
    LibraryStore,
    GameLanguage,
    GameBeta,
    GameFolder,
    GameAntiCheat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostStatus {
    Standalone,
    Connecting,
    Connected,
    Error(String),
}

pub struct AppState {
    pub(crate) placement: crate::window_placement::Store,
    pub handover: crate::handover::HandoverState,
    pub room: Room,
    pub settings_open: bool,
    pub window_visible: bool,
    pub window_hidden_to_tray: bool,
    pub room_dir: f32,
    pub library_all_games: bool,
    pub library_search_open: bool,
    pub library_search: TextEdit,
    pub library_more_open: bool,
    pub library_add_open: bool,
    pub library_show_hidden: bool,
    pub context_menu: Option<ContextMenuState>,
    pub open_dropdown: Option<OpenDropdown>,
    pub lib: crate::library_state::LibraryExtraState,
    pub sort: LibrarySort,
    pub status: HostStatus,
    /// The pipe under a connected shell dropped and a reconnect is running behind the window. The shell stays on
    /// screen and usable; only a host process that has actually exited becomes `HostStatus::Error`.
    pub reconnecting: bool,
    pub(crate) reconnect_trigger: Option<std::sync::mpsc::Sender<()>>,
    pub(crate) rpc_generation: u64,
    #[cfg(all(test, windows))]
    pub(crate) test_updates: Option<crate::host_link::TestUpdateQueue>,
    pub games: Vec<Game>,
    pub recent_ids: Vec<String>,
    pub selected_game_id: Option<String>,
    pub game_extras: Option<GameExtras>,
    pub game_details: Option<GameDetails>,
    pub game_props: Option<GameProperties>,
    pub game_page: crate::game_actions::GamePageState,
    pub props_open: bool,
    pub game_props_tab: usize,
    pub props_launch_opts: TextEdit,
    pub uninstall_confirm: bool,
    pub armed_confirm: Option<(String, f64)>,
    pub armed_confirm_at: Option<f64>,
    pub delete_key_held: bool,
    pub install_progress: Option<InstallProgress>,
    pub install_queue: Option<InstallQueueEvent>,
    pub app_update_state: String,
    pub key_modal_open: bool,
    pub key_input: TextEdit,
    pub key_preview: Option<KeyPreview>,
    pub key_submitting: bool,
    pub setup: SetupFlow,
    pub gamepad_connected: bool,
    pub input_mode: InputMode,
    pub settings: LauncherSettings,
    pub pc: SettingsHostState,
    pub wp4: crate::settings_state::SettingsUiState,
    pub media: MediaState,
    pub discord_host: crate::discord_host::HostedDiscord,
    /// Discord's own mute, deafen and call, through the host's link with Discord.
    pub discord_voice: crate::discord_voice::DiscordVoice,
    pub today: crate::today::TodayState,
    pub art_base: ArtBase,
    pub answers: exo_kit::Answers,
    pub feedback: crate::feedback::Feedback,
    pub(crate) fps_reading_invalid: bool,
    clock_secs: f64,
    pub refreshing: bool,
    pub palette_open: bool,
    pub palette_needs_focus: bool,
    pub palette_query: TextEdit,
    pub palette_index: usize,
    pub image_cache: Option<ImageCache>,
    pub remote_cache_dir: Option<PathBuf>,
    pub images: RefCell<ImageLruCache>,
    pub(crate) memory_sweep: crate::memory_reclaim::MemorySweep,
    last_scale_bucket: Cell<u8>,
    display_scale: Cell<f32>,
    art_settle_dirty: bool,
    art_upload_waiting: Cell<bool>,
    art_lookup_only: Cell<bool>,
    art_upload_looks: u8,
    last_art_commit: f64,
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
    /// Every (url, decode bucket) a test fetcher was asked for, logged where the
    /// request is made so an in-flight duplicate cannot hide it.
    #[cfg(test)]
    test_remote_log: RefCell<Vec<(String, f32)>>,
    #[cfg(test)]
    pub art_uploader: Option<bool>,
    /// A test holds the pane's hero request before it is issued, so "the art
    /// node appears only once its decode landed" is a fixed fact.
    #[cfg(test)]
    pub hold_hero_art: bool,
    pub events: Rc<EventRegistry>,
    pub chrome: ShellChromeState,
    pub downloads: DownloadsState,
    pub whats_new: WhatsNewState,
    pub boot: BootState,
    pub key_modal: KeyModalState,
    pub(crate) palette_cache: RefCell<Option<Rc<PaletteResults>>>,
    pub ui_discard_edit: TextEdit,
    pub web_host: Box<crate::web_host::LazyWebHostState>,
    #[cfg(windows)]
    pub rpc: Option<Arc<RpcClient>>,
    #[cfg(windows)]
    pub handle: Option<rune::AppHandle<AppState>>,

    #[cfg(windows)]
    #[cfg(all(test, windows))]
    pub(crate) test_host_updates: Option<HostTestUpdates>,
}

#[cfg(all(test, windows))]
pub(crate) type HostTestUpdates = Arc<std::sync::Mutex<Vec<Box<dyn FnOnce(&mut AppState) + Send>>>>;

impl AppState {
    pub fn clock_secs_now(&self) -> f64 {
        self.clock_secs
    }

    pub fn install_waker(&mut self, waker: Waker) {
        self.web_host.set_waker(waker.clone());
        self.image_cache = Some(ImageCache::new(waker));
    }

    /// Once a second while the Discord tab is on screen: asks the host about the guest. The
    /// answer arrives as its own state change, so this never forces a frame of its own. The
    /// guest is shown only while the tab is the top visible content, so a sheet opening or the
    /// window hiding is followed here, not only when the room changes.
    pub fn tick_discord_host(&mut self, now: f64, tx: &mut Tx) {
        let mut hosted = std::mem::take(&mut self.discord_host);
        hosted.tick(self, now, tx);
        self.discord_host = hosted;
    }

    pub fn set_window_visible(&mut self, visible: bool) {
        self.window_visible = visible;
        if !visible {
            self.today.banner = None;
            self.today.banner_hover = false;
            self.today_close();
        }
        self.set_discord_tab_visible(visible && self.discord_host.reported.is_some());
    }

    pub fn hide_discord_stage(&mut self) {
        let mut hosted = std::mem::take(&mut self.discord_host);
        hosted.blocked(self);
        self.discord_host = hosted;
    }

    /// The interface is exiting cleanly (Quit, from the window or the tray): said to the host
    /// before the process ends, because it is the only evidence of a normal quit.
    pub fn announce_clean_quit(&mut self) {
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            let _ = rpc.call_blocking::<_, serde_json::Value>(
                "discord.host.quitting",
                &serde_json::json!({}),
                std::time::Duration::from_millis(800),
            );
        }
    }

    pub fn report_discord_stage(&mut self, rect: [f32; 4], bottom_inset: f32) {
        let mut hosted = std::mem::take(&mut self.discord_host);
        hosted.report_stage(self, rect, bottom_inset);
        self.discord_host = hosted;
    }

    pub fn show_discord_stage(&mut self, bottom_inset: f32) {
        let mut hosted = std::mem::take(&mut self.discord_host);
        hosted.exposed(self, bottom_inset);
        self.discord_host = hosted;
    }

    /// The Discord tab came on screen or went away: the guest is shown or hidden there.
    pub fn set_discord_tab_visible(&mut self, visible: bool) {
        let mut hosted = std::mem::take(&mut self.discord_host);
        hosted.set_visible(self, visible);
        self.discord_host = hosted;
    }

    /// The tab's Open Discord, or "Try again" after a failed start.
    pub fn open_discord_guest(&mut self) {
        let mut hosted = std::mem::take(&mut self.discord_host);
        hosted.open(self);
        self.discord_host = hosted;
    }

    pub fn enable_discord_host(&mut self) {
        let mut hosted = std::mem::take(&mut self.discord_host);
        hosted.enable(self);
        self.discord_host = hosted;
    }

    pub fn effective_scale(&self) -> f32 {
        self.display_scale.get().max(1.0)
    }

    /// Device pixels per window point: where windows outside the view, like the hosted Discord,
    /// are placed.
    pub fn window_scale(&self) -> f32 {
        let scale = self.chrome.window_scale.get();
        if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        }
    }

    /// Device pixels per view point: the window's scale times the interface's zoom.
    pub fn view_scale(&self) -> f32 {
        self.window_scale() * self.chrome.view_zoom.get()
    }

    pub fn clock_secs(&self) -> f64 {
        self.clock_secs
    }

    pub fn now_secs(&self) -> f64 {
        self.clock_secs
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
        self.apply_settings_snapshot(settings);
        self.bump_library_revision();
        if let Some(mode) = self.settings.sort_mode.as_deref() {
            self.sort = LibrarySort::from_id(mode);
        }
        if !self.setup.loaded && self.status == HostStatus::Connected {
            self.setup.loaded = true;
            if raw.is_empty() && !tour_seen {
                self.welcome_begin();
            }
        }
    }

    pub fn text_scale(&self) -> f32 {
        match self.settings.text_size.as_deref() {
            Some("small") => 0.9,
            Some("large") => 1.14,
            _ => 1.0,
        }
    }

    pub fn set_window_focused(&mut self, focused: bool) {
        let changed = self.chrome.window_focused != focused;
        self.chrome.window_focused = focused;
        crate::gamepad::set_window_focused(focused);
        if changed {
            self.notify_host_window_state();
        }
        if !focused {
            // The OS can drop a borderless window while inactive. Recheck it
            // after focus returns, even if no frame was drawn in between.
            if self.media.music_fullscreen {
                self.media.music_fullscreen_os_confirmed.set(false);
                self.media.music_fullscreen_last_sent.set(None);
            }
            self.media.captures_ui.stop_listening();
            self.cancel_snip_text();
            self.disarm_confirm();
        }
        if focused {
            self.show_held_achievements();
        }
    }

    pub fn tick_ui(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.clock_secs = now;
        self.enforce_cache_bounds();
        let mut changed = false;

        if let Some((_, deadline)) = self.armed_confirm {
            if now >= deadline {
                self.disarm_confirm();
                tx.cancel_wake(WAKE_CONFIRM_ARM);
                tx.animated();
                changed = true;
            } else {
                tx.wake_at_key(WAKE_CONFIRM_ARM, deadline);
            }
        } else {
            tx.cancel_wake(WAKE_CONFIRM_ARM);
        }

        self.tick_game_page_timers(now, tx);

        if self.whats_new.boot_hold_active {
            if now >= crate::whats_new::BOOT_HOLD_SECS {
                self.whats_new.boot_hold_active = false;
                tx.cancel_wake(WAKE_BOOT_HOLD);
                changed = true;
            } else {
                tx.wake_at_key(WAKE_BOOT_HOLD, crate::whats_new::BOOT_HOLD_SECS);
            }
        } else {
            tx.cancel_wake(WAKE_BOOT_HOLD);
        }

        if let Some(until) = self.key_modal.copied_until {
            if now >= until {
                self.key_modal.copied_until = None;
                tx.cancel_wake(WAKE_KEY_COPIED);
                changed = true;
            } else {
                tx.wake_at_key(WAKE_KEY_COPIED, until);
            }
        } else {
            tx.cancel_wake(WAKE_KEY_COPIED);
        }

        let answering = self.answers.get("top-downloads-btn").is_some();
        if self.answers.tick(now, tx) {
            self.expire_removal_results();
            changed = true;
        }
        if answering && !self.show_downloads_button() && !self.effective_reduce_motion() {
            tx.animated();
        }
        changed
    }
}
