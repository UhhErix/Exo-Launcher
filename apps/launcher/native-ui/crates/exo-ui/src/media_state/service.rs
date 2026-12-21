use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicService {
    Spotify,
    Apple,
    YouTube,
}

impl MusicService {
    pub fn from_pref(pref: Option<&str>) -> Self {
        match pref.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("apple") | Some("cider") => Self::Apple,
            Some("youtube") | Some("ytmusic") => Self::YouTube,
            _ => Self::Spotify,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::Apple => "apple",
            Self::YouTube => "youtube",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::Apple => "Apple Music",
            Self::YouTube => "YouTube Music",
        }
    }

    pub fn liked_name(self) -> &'static str {
        match self {
            Self::Apple | Self::YouTube | Self::Spotify => "Liked songs",
        }
    }

    pub fn premium_url(self) -> Option<&'static str> {
        match self {
            Self::Spotify => Some("https://www.spotify.com/premium/"),
            _ => None,
        }
    }

    pub fn new_playlist_name(self, count: usize) -> Option<String> {
        match self {
            Self::Spotify => Some(format!("My playlist #{}", count + 1)),
            _ => None,
        }
    }

    pub fn has_recent(self) -> bool {
        matches!(self, Self::Apple | Self::Spotify)
    }

    pub fn has_devices(self) -> bool {
        self == Self::Spotify
    }

    pub fn has_add_to_playlist(self) -> bool {
        true
    }

    pub fn has_enqueue(self) -> bool {
        true
    }

    pub fn has_play_next(self) -> bool {
        true
    }

    pub fn has_shows(self) -> bool {
        matches!(self, Self::Spotify | Self::YouTube)
    }

    pub fn has_audio(self) -> bool {
        self == Self::Spotify
    }

    pub fn has_quality(self) -> bool {
        matches!(self, Self::YouTube | Self::Apple)
    }

    pub fn has_edit_queue(self) -> bool {
        matches!(self, Self::Spotify | Self::YouTube)
    }

    pub fn has_dequeue(self) -> bool {
        matches!(self, Self::Spotify | Self::YouTube | Self::Apple)
    }

    pub fn has_history(self) -> bool {
        self == Self::Apple
    }

    pub fn has_autoplay(self) -> bool {
        matches!(self, Self::YouTube | Self::Apple)
    }

    pub fn has_station(self) -> bool {
        self == Self::Apple
    }

    pub fn has_mix(self) -> bool {
        self == Self::YouTube
    }

    pub fn has_song_radio(self) -> bool {
        self == Self::Spotify
    }

    pub fn has_library(self) -> bool {
        self == Self::Apple
    }

    pub fn has_suggest_less(self) -> bool {
        self == Self::Apple
    }

    pub fn has_dislike(self) -> bool {
        self == Self::YouTube
    }

    pub fn has_playlists(self) -> bool {
        true
    }

    pub fn has_cover(self) -> bool {
        self == Self::Spotify
    }

    pub fn has_folders(self) -> bool {
        self == Self::Spotify
    }

    pub fn has_discography(self) -> bool {
        self == Self::Spotify
    }

    pub fn has_speed(self) -> bool {
        self == Self::Spotify
    }

    pub fn has_video(self) -> bool {
        self == Self::YouTube
    }

    pub fn has_related(self) -> bool {
        self == Self::YouTube
    }

    pub fn has_queue_lists(self) -> bool {
        matches!(self, Self::YouTube | Self::Apple)
    }

    pub fn start_method(self) -> Option<&'static str> {
        match self {
            Self::Spotify => Some(METHOD_SPOTIFY_START),
            Self::Apple => Some(METHOD_APPLEMUSIC_START),
            Self::YouTube => Some(METHOD_YTMUSIC_START),
        }
    }

    pub fn view_method(self) -> Option<&'static str> {
        match self {
            Self::Spotify => Some(METHOD_SPOTIFY_VIEW),
            Self::Apple => Some(METHOD_APPLEMUSIC_VIEW),
            Self::YouTube => Some(METHOD_YTMUSIC_VIEW),
        }
    }

    pub fn act_method(self) -> Option<&'static str> {
        match self {
            Self::Spotify => Some(METHOD_SPOTIFY_ACT),
            Self::Apple => Some(METHOD_APPLEMUSIC_ACT),
            Self::YouTube => Some(METHOD_YTMUSIC_ACT),
        }
    }

    pub fn share_url(self, uri: &str, explicit_url: Option<&str>) -> Option<String> {
        if let Some(u) = explicit_url.filter(|u| !u.is_empty()) {
            return Some(u.to_string());
        }
        match self {
            Self::Spotify => spotify_share_url(uri),
            Self::YouTube => youtube_share_url(uri),
            Self::Apple => None,
        }
    }
}

pub fn encode_act_params(service: MusicService, action: &str, mut body: Value) -> Value {
    if service == MusicService::Spotify && action == "deletePlaylist" {
        let uri = body
            .get("uri")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        return json!({ "action": "like", "uri": uri, "on": false });
    }
    if matches!(service, MusicService::YouTube | MusicService::Apple) {
        let name = body.get("name").and_then(|v| v.as_str()).map(String::from);
        let desc = body
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let privacy = body
            .get("privacy")
            .and_then(|v| v.as_str())
            .map(String::from);
        let uri = body.get("uri").and_then(|v| v.as_str()).map(String::from);
        if action == "createPlaylist" {
            let text = json!({ "name": name, "description": desc, "privacy": privacy }).to_string();
            let mut out = json!({ "action": action, "text": text });
            if let Some(u) = uri {
                out["uri"] = json!(u);
            }
            return out;
        }
        if action == "editPlaylist" {
            let text = json!({ "name": name, "description": desc, "privacy": privacy }).to_string();
            let mut out = json!({ "action": action, "text": text });
            if let Some(u) = uri {
                out["context"] = json!(u);
            }
            return out;
        }
        if action == "deletePlaylist" {
            let mut out = json!({ "action": action });
            if let Some(u) = uri {
                out["context"] = json!(u);
            }
            return out;
        }
    }
    body["action"] = json!(action);
    body
}

impl AppState {
    pub fn open_music_settings(&mut self) {
        self.pc.settings_section = SettingsSection::General;
        self.switch_room(Room::Settings);
    }

    pub(crate) fn reset_music_requests(&mut self) {
        let media = &mut self.media;
        media.music_session = media.music_session.wrapping_add(1);
        media.music_library_inflight = None;
        media.music_player_inflight = false;
        media.music_playback_inflight = false;
    }

    pub fn sync_music_service_from_settings(&mut self) {
        let pref = self
            .settings
            .ui_prefs
            .get("exo.musicWebService")
            .or_else(|| self.settings.ui_prefs.get("musicService"))
            .and_then(|v| v.as_str());
        let next = MusicService::from_pref(pref);
        if self.media.music_service != next {
            #[cfg(windows)]
            if let Some(prev) = self.media.music_nav_req.take()
                && let Some(ref rpc) = self.rpc
            {
                rpc.cancel(&prev);
            }
            self.media.music_service = next;
            self.media.music_room_state = MusicRoomState::Loading;
            self.media.music_room_message = None;
            self.chrome.music_y = Default::default();
            self.media.music_home_library_reserved = false;
            self.media.music_nav = MusicNav::Home;
            self.media.music_history.clear();
            self.media.music_panel = None;
            self.media.clear_music_overlays_for_non_running();
            self.apply_music_playback(None);
            self.media.music_seek_dragging = false;
            self.media.music_seek_preview_ms = None;
            self.media.music_shuffle = false;
            self.media.music_repeat = 0;
            self.media.music_can_shuffle = false;
            self.media.music_can_repeat = false;
            self.media.music_liked = false;
            self.media.music_disliked = false;
            self.media.music_can_video = false;
            self.media.music_video = false;
            self.media.music_track_uri.clear();
            self.media.music_player_title = None;
            self.media.music_player_image = None;
            self.media.music_player_artists.clear();
            self.media.music_elsewhere_device_id = None;
            self.media.music_bar_failed = None;
            self.media.music_play_pending = None;
            self.media.music_last_play_request = None;
            self.media.music_last_play_retry = None;
            self.media.music_engine_notice = None;
            self.media.music_library.clear();
            self.media.music_library_filters.clear();
            self.media.music_library_top_filters.clear();
            self.media.music_library_filter.clear();
            self.media.music_library_sorts.clear();
            self.media.music_library_sort.clear();
            self.media.music_library_loaded = false;
            self.media.music_library_loaded_query = None;
            self.reset_music_requests();
            self.media.music_library_error = None;
            self.media.music_library_failed = None;
            self.media.music_folder_stack.clear();
            self.media.music_folder_ref = None;
            self.media.music_folder_naming = None;
            self.media.music_recent.clear();
            self.media.music_home_sections.clear();
            self.media.music_browse_sections = None;
            self.media.music_radio_sections = None;
            self.media.music_browse_has_tracks = false;
            self.media.music_radio_has_tracks = false;
            self.media.music_browse_duplicate = None;
            self.media.music_radio_duplicate = None;
            self.media.music_browse_probe_sent = false;
            self.media.music_radio_probe_sent = false;
            self.media.music_home_frozen = false;
            self.media.music_home_pending = None;
            self.media.music_recent_pending = None;
            self.media.music_home_cached = false;
            self.media.music_home_has_library = None;
            self.media.music_recent_cached = false;
            self.media.music_page_data = None;
            self.media.music_page_loading = false;
            self.media.music_page_error = None;
            self.media.music_page_more_loading = false;
            self.media.music_page_removed.clear();
            self.media.music_page_saved = None;
            self.media.music_page_failed = None;
            self.media.music_track_feedback = None;
            self.media.music_track_likes.clear();
            self.media.music_track_less.clear();
            self.media.music_track_in_lib.clear();
            self.media.music_queue_data = None;
            self.media.music_queue_history.clear();
            self.media.music_queue_error = None;
            self.media.music_queue_failed = false;
            self.invalidate_lyrics();
            self.media.music_related_uri.clear();
            self.media.music_related_sections.clear();
            self.media.music_related_loading = false;
            self.media.music_related_error = None;
            self.media.music_devices.clear();
            self.media.music_devices_loaded = false;
            self.media.music_devices_error = None;
            self.media.music_sound_spotify = None;
            self.media.music_sound_qualities.clear();
            self.media.music_sound_quality.clear();
            self.media.music_sound_loading = false;
            self.media.music_sound_error = None;
            self.media.music_sound_failed = None;
            self.media.music_songs_tracks.clear();
            self.media.music_songs_total = 0;
            self.media.music_songs_context_uri.clear();
            self.media.music_songs_loaded = false;
            self.media.music_songs_loading_more = false;
            self.media.music_songs_error = None;
            self.media.music_songs_removed.clear();
            self.media.music_user_playlists.clear();
            self.media.music_sign_in_pending = false;
            self.media.music_sign_in_busy = false;
            self.media.music_sign_in_message = None;
            self.media.music_sign_in_status = None;
            self.media.music_home_loading = false;
            self.media.music_home_loading_since_s = self.media.music_clock_s;
            self.media.music_home_error = None;
            self.media.music_start_gen = self.media.music_start_gen.wrapping_add(1);
            self.media.music_start_time_s = self.media.music_clock_s;
            self.media.sync_live_music_progress();
        }
    }

    pub(crate) fn set_music_room_visible(&self, visible: bool) {
        #[cfg(windows)]
        if let Some(rpc) = &self.rpc {
            rpc.call_raw(
                METHOD_MUSIC_WARM,
                &json!({ "roomVisible": visible }),
                |_| {},
            );
        }
    }

    pub fn warm_music(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        if self.media.music_clock_s - self.media.music_warmed_at_s < WARM_COOLDOWN_S {
            return;
        }
        self.media.music_warmed_at_s = self.media.music_clock_s;
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(METHOD_MUSIC_WARM, &json!({}), |_| {});
        }
    }
}
