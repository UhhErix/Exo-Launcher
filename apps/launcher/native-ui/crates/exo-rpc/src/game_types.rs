use crate::types::{Game, null_as_default};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingRequirement {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub can_offer_install: bool,
}

pub type LaunchResponse = crate::types::ActionResult;

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct PropertyChoice {
    #[serde(deserialize_with = "null_as_default")]
    pub value: String,
    #[serde(deserialize_with = "null_as_default")]
    pub label: String,
    pub detail: Option<String>,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct GameContent {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub name: String,
    #[serde(deserialize_with = "null_as_default")]
    pub enabled: bool,
    pub size_bytes: Option<u64>,
    #[serde(deserialize_with = "null_as_default")]
    pub toggle: bool,
    pub state: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct MovingProgress {
    #[serde(deserialize_with = "null_as_default")]
    pub done: u64,
    #[serde(deserialize_with = "null_as_default")]
    pub total: u64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AntiCheatLaunch {
    #[serde(deserialize_with = "null_as_default")]
    pub value: String,
    #[serde(deserialize_with = "null_as_default")]
    pub detail: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompressState {
    #[serde(deserialize_with = "null_as_default")]
    pub state: String,
    pub percent: Option<f64>,
    #[serde(deserialize_with = "null_as_default")]
    pub saved: u64,
    pub size: Option<u64>,
    pub estimate: Option<u64>,
    #[serde(deserialize_with = "null_as_default")]
    pub sampled: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub changed: u64,
    pub algorithm: Option<String>,
    pub message: Option<String>,
    pub anti_cheat: Option<String>,
    pub held: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtworkMutationResponse {
    #[serde(deserialize_with = "null_as_default")]
    pub ok: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub cancelled: bool,
    pub message: Option<String>,
    pub game: Option<Game>,
    pub art_revision: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DequeueReply {
    #[serde(deserialize_with = "null_as_default")]
    pub ok: bool,
    pub message: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub queued_game_ids: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub paused_downloads: Vec<crate::events::PausedDownloadItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstallResponse {
    #[serde(deserialize_with = "null_as_default")]
    pub ok: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub message: String,
    pub path: Option<String>,
    pub progress: Option<crate::types::InstallProgress>,
    #[serde(deserialize_with = "null_as_default")]
    pub queued: bool,
    pub queued_game_ids: Option<Vec<String>>,
    pub paused_downloads: Option<Vec<crate::events::PausedDownloadItem>>,
    #[serde(deserialize_with = "null_as_default")]
    pub handoff_only: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub needs_dependencies: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UninstallResponse {
    #[serde(deserialize_with = "null_as_default")]
    pub ok: bool,
    pub message: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub queued: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub handoff_only: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OpenUrlReply {
    #[serde(deserialize_with = "null_as_default")]
    pub ok: bool,
    pub lookalike: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameAchievementsEvent {
    pub account_revision: u64,
    pub coverage_revision: u64,
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub unlocked: u32,
    #[serde(deserialize_with = "null_as_default")]
    pub total: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameOptimizeEvent {
    #[serde(deserialize_with = "null_as_default")]
    pub title: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompressProgressEvent {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    pub compress: CompressState,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct GameUpscalerFile {
    #[serde(deserialize_with = "null_as_default")]
    pub file_name: String,
    #[serde(deserialize_with = "null_as_default")]
    pub relative_path: String,
    #[serde(deserialize_with = "null_as_default")]
    pub display_name: String,
    #[serde(deserialize_with = "null_as_default")]
    pub family: String,
    pub api: Option<String>,
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    pub latest_release: Option<String>,
    pub signed_by: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub vendor_signed: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub state: String,
    #[serde(deserialize_with = "null_as_default")]
    pub origin: String,
    #[serde(deserialize_with = "null_as_default")]
    pub can_update: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub can_restore: bool,
    pub skip_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct GameUpscalersStatus {
    #[serde(deserialize_with = "null_as_default")]
    pub ok: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub game_id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub has_upscalers: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub up_to_date: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub has_updates: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub can_restore: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub running: bool,
    pub anti_cheat: Option<String>,
    #[serde(default)]
    pub anti_cheat_class: crate::anticheat::AntiCheatClass,
    #[serde(deserialize_with = "null_as_default")]
    pub policy: String,
    #[serde(deserialize_with = "null_as_default")]
    pub blocked: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub requires_confirm: bool,
    pub blocked_reason: Option<String>,
    pub confirm_message: Option<String>,
    pub message: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub files: Vec<GameUpscalerFile>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct GameUpscalerFileOutcome {
    #[serde(deserialize_with = "null_as_default")]
    pub file_name: String,
    pub folder: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub state: String,
    pub before: Option<String>,
    pub after: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub message: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct GameUpscalersActionReply {
    #[serde(deserialize_with = "null_as_default")]
    pub ok: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub updated: u32,
    #[serde(deserialize_with = "null_as_default")]
    pub skipped: u32,
    #[serde(deserialize_with = "null_as_default")]
    pub failed: u32,
    #[serde(deserialize_with = "null_as_default")]
    pub message: String,
    #[serde(deserialize_with = "null_as_default")]
    pub files: Vec<GameUpscalerFileOutcome>,
    pub status: Option<GameUpscalersStatus>,
}
