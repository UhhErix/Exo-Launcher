use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicPlayback {
    #[serde(default)]
    pub seq: Option<u64>,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub artwork_data_url: Option<String>,
    #[serde(default)]
    pub position_ms: Option<i64>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    #[serde(default)]
    pub position_age_ms: Option<f64>,
    #[serde(default)]
    pub rate: Option<f64>,
    #[serde(default)]
    pub can_play: bool,
    #[serde(default)]
    pub can_pause: bool,
    #[serde(default)]
    pub can_prev: bool,
    #[serde(default)]
    pub can_next: bool,
    #[serde(default)]
    pub can_seek: bool,
}

impl MusicPlayback {
    pub fn is_playing(&self) -> bool {
        self.status.eq_ignore_ascii_case("playing")
    }

    pub fn has_track(&self) -> bool {
        !self.title.trim().is_empty() && !self.status.eq_ignore_ascii_case("none")
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicPlaybackReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub playback: Option<MusicPlayback>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicControlReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub cause: Option<String>,
    #[serde(default)]
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicVolumeReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub level: Option<f64>,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicStatusEvent {
    #[serde(default)]
    pub service: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub engine: Option<String>,
    #[serde(default)]
    pub engine_notice: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerActReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub uri: Option<String>,
}

fn null_vec<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerStartReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub engine: Option<String>,
    #[serde(default)]
    pub engine_notice: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerCard {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub owned: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerLink {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerOption {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerArtist {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerAlbumRef {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerTrack {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub uid: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, deserialize_with = "null_vec")]
    pub artists: Vec<PlayerArtist>,
    #[serde(default)]
    pub album: Option<PlayerAlbumRef>,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub duration_ms: f64,
    #[serde(default)]
    pub explicit: bool,
    #[serde(default)]
    pub playable: bool,
    #[serde(default)]
    pub liked: Option<bool>,
    #[serde(default)]
    pub disliked: Option<bool>,
    #[serde(default)]
    pub in_library: Option<bool>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub played: Option<bool>,
    #[serde(default)]
    pub progress_ms: Option<f64>,
}

impl PlayerTrack {
    pub fn artist_line(&self) -> String {
        self.artists
            .iter()
            .map(|a| a.name.as_str())
            .filter(|n| !n.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn is_episode(&self) -> bool {
        self.uri.starts_with("spotify:episode:")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSection {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub more: Option<PlayerLink>,
    #[serde(default, deserialize_with = "null_vec")]
    pub items: Vec<PlayerCard>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerHeader {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "null_vec")]
    pub artists: Vec<PlayerArtist>,
    #[serde(default)]
    pub saved: Option<bool>,
    #[serde(default)]
    pub editable: Option<bool>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default, deserialize_with = "null_vec")]
    pub badges: Vec<String>,
    #[serde(default, deserialize_with = "null_vec")]
    pub facts: Vec<String>,
    #[serde(default)]
    pub station: Option<String>,
    #[serde(default)]
    pub privacy: Option<String>,
    #[serde(default)]
    pub radio: Option<bool>,
    #[serde(default)]
    pub owned: Option<bool>,
    #[serde(default)]
    pub public: Option<bool>,
    #[serde(default)]
    pub collaborative: Option<bool>,
    #[serde(default)]
    pub downloaded: Option<Value>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default, deserialize_with = "null_vec")]
    pub copyright: Vec<String>,
    #[serde(default)]
    pub duration_ms: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerDevice {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub r#type: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub local: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsWord {
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub end: f64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub bg: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsLine {
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub text: String,
    #[serde(default, deserialize_with = "null_vec")]
    pub words: Vec<LyricsWord>,
    #[serde(default)]
    pub agent: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerRating {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub liked: Option<bool>,
    #[serde(default)]
    pub disliked: Option<bool>,
    #[serde(default)]
    pub in_library: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerFolderRef {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub parent: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyEqFilter {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub frequency: f64,
    #[serde(default)]
    pub gain: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyEq {
    #[serde(default)]
    pub supported: bool,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub filters: Option<Vec<SpotifyEqFilter>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyAudio {
    #[serde(default)]
    pub quality: Option<i32>,
    #[serde(default)]
    pub lossless: bool,
    #[serde(default)]
    pub crossfade: bool,
    #[serde(default)]
    pub crossfade_ms: i32,
    #[serde(default)]
    pub gapless: bool,
    #[serde(default)]
    pub auto_mix: bool,
    #[serde(default)]
    pub normalize: bool,
    #[serde(default)]
    pub mono: bool,
    #[serde(default)]
    pub exclusive: Option<bool>,
    #[serde(default)]
    pub smart_shuffle: Option<bool>,
    #[serde(default)]
    pub equalizer: SpotifyEq,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyAudioReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub data: Option<SpotifyAudio>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerStateData {
    #[serde(default)]
    pub track_uri: String,
    #[serde(default)]
    pub context_uri: String,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub repeat: i32,
    #[serde(default)]
    pub liked: bool,
    #[serde(default)]
    pub can_shuffle: bool,
    #[serde(default)]
    pub can_repeat: bool,
    #[serde(default)]
    pub disliked: Option<bool>,
    #[serde(default)]
    pub can_video: Option<bool>,
    #[serde(default)]
    pub video: Option<bool>,
    #[serde(default)]
    pub speed: Option<f64>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "null_vec")]
    pub artists: Vec<PlayerArtist>,
    #[serde(default)]
    pub autoplay: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerStateReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub data: Option<PlayerStateData>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerViewData {
    #[serde(default, deserialize_with = "null_vec")]
    pub sections: Vec<PlayerSection>,
    /// Host verdict that this editorial page repeats the Home feed. Newer hosts send it on
    /// browse/radio views; older hosts omit it and the UI falls back to comparing cards.
    #[serde(default)]
    pub duplicate: Option<bool>,
    #[serde(default)]
    pub more: Option<PlayerLink>,
    #[serde(default, deserialize_with = "null_vec")]
    pub items: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub top: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub artists: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub albums: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub playlists: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub shows: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub audiobooks: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub episodes: Vec<PlayerTrack>,
    #[serde(default, deserialize_with = "null_vec")]
    pub singles: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub related: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub compilations: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub appears_on: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub featuring: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub discovered_on: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub tags: Vec<PlayerOption>,
    #[serde(default)]
    pub uri: Option<String>,
    #[serde(default, deserialize_with = "null_vec")]
    pub tracks: Vec<PlayerTrack>,
    #[serde(default)]
    pub header: Option<PlayerHeader>,
    #[serde(default)]
    pub rating: Option<String>,
    #[serde(default, deserialize_with = "null_vec")]
    pub ratings: Vec<PlayerRating>,
    #[serde(default)]
    pub offset: Option<u32>,
    #[serde(default)]
    pub total: Option<u32>,
    #[serde(default)]
    pub context_uri: Option<String>,
    #[serde(default)]
    pub current: Option<PlayerTrack>,
    #[serde(default, deserialize_with = "null_vec")]
    pub queued: Vec<PlayerTrack>,
    #[serde(default, deserialize_with = "null_vec")]
    pub next: Vec<PlayerTrack>,
    #[serde(default, deserialize_with = "null_vec")]
    pub autoplayed: Vec<PlayerTrack>,
    #[serde(default, deserialize_with = "null_vec")]
    pub stations: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub videos: Vec<PlayerCard>,
    #[serde(default, deserialize_with = "null_vec")]
    pub devices: Vec<PlayerDevice>,
    #[serde(default, deserialize_with = "null_vec")]
    pub filters: Vec<PlayerOption>,
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default, deserialize_with = "null_vec")]
    pub sorts: Vec<PlayerOption>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub folder: Option<PlayerFolderRef>,
    #[serde(default, deserialize_with = "null_vec")]
    pub lines: Vec<LyricsLine>,
    #[serde(default)]
    pub synced: Option<bool>,
    #[serde(default, deserialize_with = "null_vec")]
    pub qualities: Vec<PlayerOption>,
    #[serde(default)]
    pub quality: Option<String>,
    #[serde(default)]
    pub track_uri: Option<String>,
    #[serde(default)]
    pub shuffle: Option<bool>,
    #[serde(default)]
    pub repeat: Option<i32>,
    #[serde(default)]
    pub liked: Option<bool>,
    #[serde(default)]
    pub disliked: Option<bool>,
    #[serde(default)]
    pub can_shuffle: Option<bool>,
    #[serde(default)]
    pub can_repeat: Option<bool>,
    #[serde(default)]
    pub can_video: Option<bool>,
    #[serde(default)]
    pub video: Option<bool>,
    #[serde(default)]
    pub speed: Option<f64>,
    #[serde(default)]
    pub autoplay: Option<bool>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerViewReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub data: Option<PlayerViewData>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureHotkeys {
    pub save_replay: bool,
    pub record: bool,
    pub snip: bool,
    pub print_screen: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureSettingsDto {
    pub replay_seconds: i32,
    pub replay_mode: String,
    pub cursor: bool,
    pub save_replay_keys: String,
    pub record_keys: String,
    pub snip_keys: String,
    pub print_screen: bool,
    pub after_snip: String,
    pub folder: String,
    pub keep_gb: i32,
    pub keep_days: i32,
    pub auto_shrink: bool,
    pub call_voices: bool,
    pub microphone: String,
    pub microphones: Vec<CaptureMicrophone>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CaptureMicrophone {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureLiveState {
    pub replay: bool,
    pub running: bool,
    pub buffering: bool,
    pub replay_retained_ms: Option<f64>,
    pub replay_limit_seconds: Option<f64>,
    pub recording: bool,
    pub holds_call: bool,
    pub recording_ms: Option<f64>,
    pub codec: Option<String>,
    pub encoder: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub hdr: bool,
    pub error: Option<String>,
    pub hotkeys: CaptureHotkeys,
    pub present: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureStatusReply {
    pub ok: bool,
    pub message: Option<String>,
    pub present: bool,
    pub folder: Option<String>,
    pub state: Option<CaptureLiveState>,
    pub settings: Option<CaptureSettingsDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureItemDto {
    pub id: String,
    pub kind: String,
    pub game: String,
    pub name: String,
    pub duration_ms: Option<f64>,
    pub saved_at: String,
    pub size_bytes: u64,
    pub thumb: Option<String>,
    pub rel_path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureListReply {
    pub ok: bool,
    pub message: Option<String>,
    pub present: bool,
    pub folder: Option<String>,
    pub items: Vec<CaptureItemDto>,
    pub latest: Option<CaptureItemDto>,
    pub total: u32,
    pub clips: u32,
    pub screenshots: u32,
    pub total_bytes: u64,
    pub offset: u32,
    pub thumbs_dir: Option<String>,
    pub thumbs_pending: u32,
    pub thumbs_paused: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureUnseenCountReply {
    pub ok: bool,
    pub count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureSaveEditReply {
    pub ok: bool,
    pub message: Option<String>,
    pub item: Option<CaptureItemDto>,
    pub token: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureClipReply {
    pub ok: bool,
    pub message: Option<String>,
    pub item: Option<CaptureItemDto>,
    pub token: Option<String>,
    pub duration_ms: u64,
    pub convert: bool,
    pub before_bytes: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureTrimInfoReply {
    pub ok: bool,
    pub message: Option<String>,
    pub source: Option<String>,
    pub duration_ms: u64,
    pub keyframes_ms: Option<Vec<u64>>,
    pub can_export: bool,
}

pub fn format_duration_ms(ms: f64) -> String {
    let total_secs = (ms.max(0.0) / 1000.0).floor() as u64;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpotifyLinkReply {
    pub ok: bool,
    pub uri: Option<String>,
    pub message: Option<String>,
}
