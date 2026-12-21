use crate::media_types::MusicPlaybackReply;
use crate::types::{ArtBase, LauncherSettings, LibraryPayload};
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestId(pub String);

impl RequestId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShellBootstrap {
    pub ok: bool,
    pub art_base: ArtBase,
    pub settings: LauncherSettings,
    pub library: LibraryPayload,
    pub music_playback: MusicPlaybackReply,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MusicVolumeEvent {
    pub level: f64,
    pub source: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AchievementUnlockedEvent {
    pub game: String,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub tier: String,
    pub percent: Option<f64>,
    pub unlocked: i64,
    pub total: i64,
    pub held: bool,
}

impl AchievementUnlockedEvent {
    pub fn progress_line(&self) -> String {
        format!("{} of {} unlocked", self.unlocked, self.total)
    }

    pub fn body(&self) -> String {
        let description = self.description.trim();
        if description.is_empty() {
            self.progress_line()
        } else {
            description.to_string()
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureSavedEvent {
    pub name: String,
    pub id: Option<String>,
    pub kind: String,
    pub game: String,
    pub rel_path: Option<String>,
    pub in_game: bool,
    pub saved_at: Option<String>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureFailedEvent {
    pub message: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureLibraryChangedEvent {
    pub reason: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PausedDownloadItem {
    pub game_id: String,
    pub title: String,
    pub store: String,
    pub action: String,
    pub can_resume: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstallQueueEvent {
    pub queued_game_ids: Vec<String>,
    pub paused_downloads: Vec<PausedDownloadItem>,
    pub held: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameRunStateEvent {
    pub id: String,
    pub is_running: bool,
    pub can_stop: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LaunchStatusEvent {
    pub game_id: String,
    pub ok: bool,
    pub message: Option<String>,
    pub phase: String,
    pub process_id: Option<u32>,
    pub backend_started: Option<String>,
    pub handoff_only: bool,
    pub needs_dependencies: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppUpdateStateEvent {
    pub state: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoreChangedEvent {
    pub what: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoreSaleEvent {
    pub app_id: String,
    pub name: String,
    #[serde(rename = "final")]
    pub final_cents: Option<i64>,
    pub discount: i32,
    pub currency: Option<String>,
    pub price: Option<String>,
}
