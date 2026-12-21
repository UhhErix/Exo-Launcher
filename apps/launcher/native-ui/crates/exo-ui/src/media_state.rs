use crate::settings_state::SettingsSection;
use crate::state::{AppState, HostStatus, Room};
use exo_rpc::{
    ActionResult, CaptureStatusReply, LyricsLine, METHOD_APPLEMUSIC_ACT, METHOD_APPLEMUSIC_START,
    METHOD_APPLEMUSIC_VIEW, METHOD_CAPTURE_ACT, METHOD_CAPTURE_STATUS, METHOD_MUSIC_CONTROL,
    METHOD_MUSIC_PLAYBACK, METHOD_MUSIC_SIGN_IN, METHOD_MUSIC_VOLUME, METHOD_MUSIC_WARM,
    METHOD_SHELL_OPEN_URL, METHOD_SPOTIFY_ACT, METHOD_SPOTIFY_LINK, METHOD_SPOTIFY_START,
    METHOD_SPOTIFY_VIEW, METHOD_YTMUSIC_ACT, METHOD_YTMUSIC_START, METHOD_YTMUSIC_VIEW,
    MusicControlReply, MusicPlayback, MusicPlaybackReply, MusicStatusEvent, MusicVolumeReply,
    PlayerActReply, PlayerArtist, PlayerCard, PlayerDevice, PlayerFolderRef, PlayerOption,
    PlayerSection, PlayerStartReply, PlayerStateData, PlayerStateReply, PlayerTrack,
    PlayerViewData, PlayerViewReply, SpotifyAudio, SpotifyAudioReply, SpotifyLinkReply,
};
#[cfg(any(test, feature = "dev-preview"))]
use exo_rpc::{CaptureLiveState, CaptureSettingsDto};
use rune::{Color, Image, Live, LiveText, TextEdit};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

mod actions;
mod audio;
mod capture;
mod clock;
mod cover;
mod defaults;
mod home;
mod library;
mod links;
mod lyrics;
mod pages;
mod panels;
mod playlists;
mod progress;
mod service;
#[cfg(test)]
mod slider_geometry_tests;
mod startup;
mod status;
#[cfg(test)]
mod tests;
mod transport;

pub use cover::validate_cover_image;
pub use home::music_sections_duplicate;
pub use links::{spotify_share_url, youtube_share_url};
#[cfg(test)]
pub use lyrics::lyrics_gaps;
pub use lyrics::{lyric_word_color, lyrics_active_index, lyrics_gap_before, sanitize_lyrics_lines};
pub use pages::page_for_card;
pub use progress::{
    format_commas, format_remaining_clock, format_time_clock, music_position_ms,
    needs_music_playback_refresh, now_epoch_ms, slider_live_geometry_h,
};
pub use service::{MusicService, encode_act_params};
pub use status::apply_music_start_reply;

pub const MUSIC_LIVE_WORD_CAP: usize = 48;

#[cfg(test)]
pub(crate) type MusicTestUpdate = Box<dyn FnOnce(&mut AppState, &mut rune::Tx) -> bool + Send>;

#[cfg(test)]
pub(crate) type MusicTestUpdates = std::sync::Arc<std::sync::Mutex<Vec<MusicTestUpdate>>>;

#[cfg(windows)]
#[derive(Clone)]
pub(crate) enum UiHandle {
    Live(rune::AppHandle<AppState>),
    #[cfg(test)]
    Test(MusicTestUpdates),
}

#[cfg(windows)]
impl UiHandle {
    pub(crate) fn update(&self, f: impl FnOnce(&mut AppState, &mut rune::Tx) + Send + 'static) {
        self.update_if(move |s, tx| {
            f(s, tx);
            true
        });
    }

    pub(crate) fn update_if(
        &self,
        f: impl FnOnce(&mut AppState, &mut rune::Tx) -> bool + Send + 'static,
    ) {
        match self {
            Self::Live(handle) => handle.update_if(f),
            #[cfg(test)]
            Self::Test(queue) => {
                if let Ok(mut guard) = queue.lock() {
                    guard.push(Box::new(f));
                }
            }
        }
    }
}

#[cfg(windows)]
fn non_empty_msg(message: Option<String>, fallback: impl FnOnce() -> String) -> String {
    message
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(fallback)
}

const MUSIC_START_FAST_ATTEMPTS: u32 = 20;
const MUSIC_START_FAST_POLL_MS: u64 = 500;
const MUSIC_START_SLOW_POLL_MS: u64 = 1000;
const MUSIC_START_MAX_ATTEMPTS: u32 = 120;
const MUSIC_SIGN_IN_POLL_MS: u64 = 2000;
const MUSIC_SIGN_IN_MAX_ATTEMPTS: u32 = 300;
#[cfg(windows)]
const MUSIC_HOME_RETRY_MS: u64 = 1000;
pub const MUSIC_HOME_LOAD_TIMEOUT_S: f64 = 15.0;
pub const MUSIC_START_TIMEOUT_S: f64 = 30.0;
const WARM_COOLDOWN_S: f64 = 5.0;

pub const MAX_TRACK_OVERRIDE_ENTRIES: usize = 1024;
pub const MAX_MUSIC_HISTORY: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NormalizedVolume(f64);

impl NormalizedVolume {
    pub fn new(v: f64) -> Option<Self> {
        v.is_finite().then(|| Self(v.clamp(0.0, 1.0)))
    }

    pub fn get(self) -> f64 {
        self.0
    }
}

pub fn set_track_override(map: &mut HashMap<String, bool>, uri: String, value: bool) {
    if !map.contains_key(&uri) && map.len() >= MAX_TRACK_OVERRIDE_ENTRIES {
        map.clear();
    }
    map.insert(uri, value);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicStartAction {
    LoadViews,
    RetryAfter { delay_ms: u64, next_attempt: u32 },
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicPlayRetry {
    Context(String),
    Uri {
        uri: String,
        context: Option<String>,
        index: Option<usize>,
        query: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicNav {
    Home,
    Library,
    Songs,
    Browse {
        uri: Option<String>,
        title: Option<String>,
    },
    Search,
    Collection {
        uri: String,
        kind: String,
        title: String,
        edit: bool,
    },
    Discography {
        uri: String,
        title: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MusicPanel {
    NowPlaying,
    Queue,
    Devices,
    Sound,
}

impl MusicPanel {
    pub fn label(self) -> &'static str {
        match self {
            Self::NowPlaying => "Now playing",
            Self::Queue => "Queue",
            Self::Devices => "Play on",
            Self::Sound => "Sound",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NowPlayingTab {
    Lyrics,
    Related,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicRoomState {
    Loading,
    Running,
    SignedOut,
    NotPremium,
    Error(String),
}

#[derive(Debug, Clone)]
pub enum MusicMenu {
    LibraryShowSort,
    LibraryCreate,
    LibraryRow {
        card: PlayerCard,
        in_folder: bool,
        anchor_key: String,
    },
    CardMore {
        card: PlayerCard,
        point: (f32, f32),
    },
    PageMore {
        anchor_key: String,
    },
    TrackMore {
        track: PlayerTrack,
        index: usize,
        total: usize,
        playlist: Option<String>,
        show_album: bool,
        liked_page: bool,
        can_move: bool,
        whole: bool,
        anchor_key: String,
        point: Option<(f32, f32)>,
        open_submenu: Option<usize>,
    },
    MorePanels,
    DockSectionsMore,
    SongsSort,
    SoundQuality,
    SoundSpeed,
    SoundSleep,
}

#[derive(Clone)]
pub struct PlaylistSheetState {
    pub uri: Option<String>,
    pub orig_title: String,
    pub orig_desc: String,
    pub orig_privacy: Option<String>,
    pub name_edit: TextEdit,
    pub desc_edit: TextEdit,
    pub privacy: Option<String>,
    pub image_url: String,
    pub cover_data_url: Option<String>,
    pub cover_preview: Option<Image>,
    pub track_uri: Option<String>,
    pub folder_uri: Option<String>,
    pub return_focus: Option<String>,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct ArtMemoGate {
    #[cfg(test)]
    pub builds: Cell<usize>,
    settled: Cell<bool>,
    miss: Cell<u64>,
}

impl ArtMemoGate {
    pub fn token(&self) -> u64 {
        if !self.settled.get() {
            let next = self.miss.get().wrapping_add(1);
            self.miss.set(next);
            next
        } else {
            self.miss.get()
        }
    }

    pub fn finish(&self, pending: bool) {
        #[cfg(test)]
        self.builds.set(self.builds.get() + 1);
        self.settled.set(!pending);
    }
}

pub struct MediaState {
    inner: Box<MediaStateInner>,
}

impl std::ops::Deref for MediaState {
    type Target = MediaStateInner;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl std::ops::DerefMut for MediaState {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

pub const MUSIC_IMMERSION_CHROME_IDLE_S: f64 = 4.0;
const MUSIC_TICK_WAKE: rune::WakeKey = rune::WakeKey::new(0x4d55_5349_4354_4943);

pub struct MediaStateInner {
    pub music_service: MusicService,
    pub music_room_state: MusicRoomState,
    pub music_room_message: Option<String>,
    pub music_nav: MusicNav,
    pub music_nav_dir: f32,
    pub music_history: Vec<MusicNav>,
    pub music_panel: Option<MusicPanel>,
    pub music_immersion: bool,
    pub music_fullscreen: bool,
    pub music_fullscreen_opened_immersion: bool,
    pub music_fullscreen_exit_pending: bool,
    pub music_fullscreen_prev_game_running: bool,
    pub music_fullscreen_os_observed: Cell<bool>,
    pub music_fullscreen_os_confirmed: Cell<bool>,
    pub music_fullscreen_external_exit: Cell<bool>,
    pub music_fullscreen_last_sent: Cell<Option<bool>>,
    #[cfg(test)]
    pub music_fullscreen_requests: Vec<bool>,
    pub music_immersion_return_focus: Option<String>,
    pub music_immersion_drawer: Option<MusicPanel>,
    pub playback: Option<MusicPlayback>,
    pub music_playback_anchor_s: f64,
    pub music_clock_s: f64,
    pub music_live_pos_text: LiveText,
    pub music_live_rem_text: LiveText,
    pub music_live_imm_fill: Live<[f32; 4]>,
    pub music_live_imm_thumb: Live<[f32; 2]>,
    pub music_live_imm_width: Cell<f32>,
    pub music_live_imm_chrome_opacity: Live<f32>,
    pub music_immersion_last_activity_s: Cell<f64>,
    pub music_immersion_chrome_faded: Cell<bool>,
    pub current_art_key: Option<String>,
    pub current_art: Option<Image>,
    pub music_volume: f64,
    pub music_volume_gen: u64,
    pub music_last_audible_volume: f64,
    pub music_volume_known: bool,
    pub music_volume_source: Option<String>,
    pub music_volume_dragging: bool,
    pub music_muted: bool,
    pub music_seek_dragging: bool,
    pub music_seek_preview_ms: Option<f64>,
    pub music_shuffle: bool,
    pub music_repeat: i32,
    pub music_can_shuffle: bool,
    pub music_can_repeat: bool,
    pub music_liked: bool,
    pub music_disliked: bool,
    pub music_can_video: bool,
    pub music_video: bool,
    pub music_speed: f64,
    pub music_track_uri: String,
    pub music_player_title: Option<String>,
    pub music_player_image: Option<String>,
    pub music_player_artists: Vec<PlayerArtist>,
    pub music_elsewhere_device_id: Option<String>,
    pub music_bar_failed: Option<(String, f64)>,
    pub music_play_pending: Option<(String, f64)>,

    pub music_library: Vec<PlayerCard>,
    pub music_library_filters: Vec<PlayerOption>,
    pub music_library_top_filters: Vec<PlayerOption>,
    pub music_library_filter: String,
    pub music_library_sorts: Vec<PlayerOption>,
    pub music_library_sort: String,
    pub music_library_loaded: bool,
    pub music_library_loaded_query: Option<String>,
    pub music_library_inflight: Option<String>,
    music_session: u64,
    music_play_gen: u64,
    music_library_revision: u64,
    music_queue_revision: u64,
    pub music_player_inflight: bool,
    pub music_playback_inflight: bool,
    pub music_library_error: Option<String>,
    pub music_library_failed: Option<String>,
    pub music_folder_stack: Vec<PlayerCard>,
    pub music_folder_ref: Option<PlayerFolderRef>,
    pub music_folder_naming: Option<String>,
    pub music_folder_name_edit: TextEdit,

    pub music_recent: Vec<PlayerCard>,
    pub music_home_sections: Vec<PlayerSection>,
    pub music_browse_sections: Option<Vec<PlayerSection>>,
    pub music_radio_sections: Option<Vec<PlayerSection>>,
    /// Whether the editorial view carries its own track list above the card shelves.
    pub music_browse_has_tracks: bool,
    pub music_radio_has_tracks: bool,
    /// Host verdicts for the editorial tabs (the duplicate flag on the view reply). None until
    /// a host that sends it answers, so the card comparison stays the fallback.
    pub music_browse_duplicate: Option<bool>,
    pub music_radio_duplicate: Option<bool>,
    pub music_browse_probe_sent: bool,
    pub music_radio_probe_sent: bool,
    pub music_home_frozen: bool,
    pub music_home_pending: Option<Vec<PlayerSection>>,
    pub music_recent_pending: Option<Vec<PlayerCard>>,
    /// Home and Recent as kept from the last visit (shown at once while the player starts); the
    /// live answer replaces them whatever the freeze says.
    pub music_home_cached: bool,
    /// Last successful root library answer, independent of the selected folder or filter.
    pub music_home_has_library: Option<bool>,
    pub music_home_library_reserved: bool,
    pub music_recent_cached: bool,
    pub music_page_data: Option<PlayerViewData>,
    pub music_page_loading: bool,
    pub music_page_error: Option<String>,
    pub music_page_more_loading: bool,
    pub music_page_removed: Vec<String>,
    pub music_page_saved: Option<bool>,
    pub music_page_failed: Option<String>,
    pub music_track_feedback: Option<(String, String, bool, f64)>,
    pub music_track_likes: HashMap<String, bool>,
    pub music_track_less: HashMap<String, bool>,
    pub music_track_in_lib: HashMap<String, bool>,

    pub music_songs_sort: String,
    pub music_songs_sorts: Vec<PlayerOption>,
    pub music_songs_filter: TextEdit,
    pub music_songs_applied_filter: String,
    pub music_songs_tracks: Vec<PlayerTrack>,
    pub music_songs_total: u32,
    pub music_songs_context_uri: String,
    pub music_songs_liked: bool,
    pub music_songs_loaded: bool,
    pub music_songs_loading_more: bool,
    pub music_songs_error: Option<String>,
    pub music_songs_removed: Vec<String>,

    pub music_search_edit: TextEdit,
    pub music_search_filter: String,
    pub music_search_only: String,
    pub music_search_query_loaded: String,

    pub music_queue_data: Option<PlayerViewData>,
    pub music_queue_history: Vec<PlayerTrack>,
    pub music_queue_error: Option<String>,
    pub music_queue_failed: bool,

    pub music_now_tab: NowPlayingTab,
    pub music_lyrics_uri: String,
    music_lyrics_revision: u64,
    pub music_lyrics_lines: Vec<LyricsLine>,
    pub music_lyrics_synced: bool,
    pub music_lyrics_loading: bool,
    pub music_lyrics_error: Option<String>,
    pub music_lyrics_active_idx: Option<usize>,
    pub music_lyrics_scrolled_idx: Option<usize>,
    pub music_lyrics_scroll_pending: bool,
    pub music_lyrics_active_at: Cell<Option<(usize, [f32; 4], f32)>>,
    pub music_lyrics_followed_y: Cell<f32>,
    pub music_lyrics_viewport_rect: Live<[f32; 4]>,
    pub music_lyrics_scroll_y: std::rc::Rc<Cell<f32>>,
    pub music_live_word_colors: Vec<Live<Color>>,
    pub music_last_play_request: Option<String>,
    pub music_last_play_retry: Option<MusicPlayRetry>,
    pub music_engine_notice: Option<String>,
    pub music_related_uri: String,
    pub music_related_sections: Vec<PlayerSection>,
    pub music_related_loading: bool,
    pub music_related_error: Option<String>,

    pub music_devices: Vec<PlayerDevice>,
    pub music_devices_loaded: bool,
    pub music_devices_error: Option<String>,

    pub music_sound_spotify: Option<SpotifyAudio>,
    pub music_sound_qualities: Vec<PlayerOption>,
    pub music_sound_quality: String,
    pub music_sound_loading: bool,
    pub music_sound_error: Option<String>,
    pub music_sound_failed: Option<String>,
    pub music_sleep_deadline_ms: Option<i64>,
    pub music_sleep_minutes: Option<i64>,

    pub music_user_playlists: Vec<PlayerCard>,
    pub music_user_playlists_rev: u64,
    pub music_playlist_sheet: Option<PlaylistSheetState>,
    pub music_menu: Option<MusicMenu>,
    pub music_hover_card: Option<String>,
    pub music_hover_control: Option<String>,
    pub music_delete_confirm_uri: Option<String>,

    pub music_start_gen: u64,
    pub music_revision: u64,
    pub music_sign_in_pending: bool,
    pub music_sign_in_busy: bool,
    pub music_sign_in_message: Option<String>,
    pub music_sign_in_status: Option<String>,
    pub music_home_loading: bool,
    pub music_home_loading_since_s: f64,
    pub music_home_error: Option<String>,
    pub music_art_pending: Cell<bool>,
    pub music_home_art_gate: ArtMemoGate,
    pub music_item_art_gate: ArtMemoGate,
    pub music_imm_art_gate: ArtMemoGate,
    pub music_warmed_at_s: f64,
    pub music_restarts_s: Vec<f64>,
    pub music_signed_in_services: [bool; 3],
    pub music_start_time_s: f64,
    #[cfg(windows)]
    pub music_nav_req: Option<exo_rpc::RequestId>,
    #[cfg(test)]
    pub test_updates: Option<MusicTestUpdates>,

    pub capture_status: Option<CaptureStatusReply>,
    pub captures_ui: crate::captures::CapturesUiState,
}

pub const MAX_COVER_UPLOAD_BYTES: usize = 4 * 1024 * 1024;

/// Conservative content fallback for hosts that do not send the duplicate flag.
///
/// Both pages must show at least DUPLICATE_MIN_CARDS distinct cards, and at least
/// DUPLICATE_OVERLAP_PCT percent of the *larger* page must also appear on the other one.
/// The old rule measured against the smaller page, so four featured cards also present in a
/// forty-card Home feed read as a 75% duplicate and hid a real tab; demanding most of the
/// bigger page, and a real pageful of cards, keeps that from happening.
pub const DUPLICATE_MIN_CARDS: usize = 6;
pub const DUPLICATE_OVERLAP_PCT: usize = 75;

impl MediaStateInner {
    pub fn has_music_track(&self) -> bool {
        self.playback.as_ref().is_some_and(|p| p.has_track()) || !self.music_track_uri.is_empty()
    }

    pub fn request_exit_music_fullscreen(&mut self) {
        let should_emit = self.music_fullscreen || self.music_fullscreen_os_observed.get();
        self.music_fullscreen = false;
        self.music_fullscreen_opened_immersion = false;
        self.music_fullscreen_os_confirmed.set(false);
        self.music_fullscreen_external_exit.set(false);
        if should_emit {
            self.music_fullscreen_exit_pending = true;
            self.music_fullscreen_last_sent.set(None);
        }
        self.music_immersion_chrome_faded.set(false);
        self.music_live_imm_chrome_opacity.set(1.0);
    }

    /// Signed out (or not premium): the kept Home is someone's listening, so it goes, from the
    /// screen as well when that is what shows.
    pub fn forget_kept_music_home(&mut self) {
        crate::music_home_cache::clear();
        self.music_home_has_library = None;
        self.music_home_library_reserved = false;
        if self.music_home_cached {
            self.music_home_sections.clear();
            self.music_home_cached = false;
        }
        if self.music_recent_cached {
            self.music_recent.clear();
            self.music_recent_cached = false;
        }
    }

    pub fn clear_music_overlays_for_non_running(&mut self) {
        self.music_menu = None;
        self.music_playlist_sheet = None;
        self.music_folder_naming = None;
        self.music_delete_confirm_uri = None;
        self.music_immersion = false;
        self.music_immersion_drawer = None;
        self.music_immersion_return_focus = None;
        self.request_exit_music_fullscreen();
    }

    pub fn music_new_is_duplicate(&self) -> bool {
        // The host knows its own feed; trust its verdict when it sends one.
        if let Some(duplicate) = self.music_browse_duplicate {
            return duplicate;
        }
        if self.music_browse_has_tracks {
            return false;
        }
        self.music_browse_sections
            .as_deref()
            .is_some_and(|browse| music_sections_duplicate(&self.music_home_sections, browse))
    }

    pub fn music_radio_is_duplicate(&self) -> bool {
        if let Some(duplicate) = self.music_radio_duplicate {
            return duplicate;
        }
        if self.music_radio_has_tracks {
            return false;
        }
        let Some(radio) = self.music_radio_sections.as_deref() else {
            return false;
        };
        music_sections_duplicate(&self.music_home_sections, radio)
            || self
                .music_browse_sections
                .as_deref()
                .is_some_and(|browse| music_sections_duplicate(browse, radio))
    }
}

impl AppState {
    #[cfg(windows)]
    pub(crate) fn music_handle(&self) -> Option<UiHandle> {
        #[cfg(test)]
        if let Some(ref queue) = self.media.test_updates {
            return Some(UiHandle::Test(std::sync::Arc::clone(queue)));
        }
        self.handle.clone().map(UiHandle::Live)
    }
}

#[derive(Debug, Clone)]
pub enum MusicFallbackPlay {
    Context(String),
    Track {
        uri: String,
        title: String,
        artist: String,
        context: Option<String>,
        index: Option<usize>,
    },
    Card(PlayerCard),
}
