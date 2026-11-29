use crate::asd::AsdStatus;
use crate::driver_cache::{DriverCacheInventory, DriverChange, GpuAdapterInfo};
use crate::fossilize::FossilizeArchiveInfo;
use crate::game_cache::{EngineFamily, PrecacheArtifact};
use crate::nvidia_drs::NvidiaCacheLimitStatus;
use crate::policy::{AntiCheatClass, AntiCheatDetection};
use crate::scheduler::SchedulerLimits;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub data_dir: PathBuf,
    pub safe_mode: bool,
    pub worker_exe: Option<PathBuf>,
    pub worker_args: Vec<String>,
    pub scheduler_limits: SchedulerLimits,
    pub recorder_dll_path: Option<PathBuf>,
    pub per_driver_roots_override: Option<Vec<PathBuf>>,
    pub defer_initial_cache_scan: bool,
}

impl EngineConfig {
    pub fn new(data_dir: PathBuf, safe_mode: bool) -> Self {
        Self {
            data_dir,
            safe_mode,
            worker_exe: None,
            worker_args: Vec::new(),
            scheduler_limits: SchedulerLimits::default(),
            recorder_dll_path: None,
            per_driver_roots_override: None,
            defer_initial_cache_scan: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    SafeModeBlocked { operation: String },
    NotSupported { capability: String, reason: String },
    GameNotFound { id: String },
    AntiCheatRefused { game_id: String, reason: String },
    GameRunning { game_id: String },
    NoShadersAvailable { game_id: String, reason: String },
    InvalidArgument(String),
    WorkerFailed(String),
    Io(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SafeModeBlocked { .. } => write!(f, "not available in safe mode"),
            Self::NotSupported { capability, reason } => {
                write!(f, "not supported yet ({capability}): {reason}")
            }
            Self::GameNotFound { id } => write!(f, "no game {id}"),
            Self::AntiCheatRefused { reason, .. } => write!(f, "{reason}"),
            Self::GameRunning { game_id } => {
                write!(f, "game {game_id} is currently running; close it first")
            }
            Self::NoShadersAvailable { reason, .. } => write!(f, "{reason}"),
            Self::InvalidArgument(msg) => write!(f, "{msg}"),
            Self::WorkerFailed(msg) => write!(f, "shader worker failed: {msg}"),
            Self::Io(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for EngineError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineStatus {
    Idle,
    Scanning,
    Compiling,
    Paused,
    Verifying,
}

impl EngineStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Scanning => "scanning",
            Self::Compiling => "compiling",
            Self::Paused => "paused",
            Self::Verifying => "verifying",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PauseReason {
    UserPaused,
    UserActive,
    GameRunning,
    GpuThermal,
    OnBattery,
    PeerYield,
}

impl PauseReason {
    pub const fn label(self) -> &'static str {
        match self {
            Self::UserPaused => "Paused",
            Self::UserActive => "Paused while PC is in use",
            Self::GameRunning => "Paused while a game is running",
            Self::GpuThermal => "Paused for GPU temperature",
            Self::OnBattery => "Paused on battery power",
            Self::PeerYield => "Yielded to another shader engine",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BusyState {
    pub busy: bool,
    pub compiling: bool,
    pub scanning: bool,
    pub verifying: bool,
    pub yielded: bool,
    pub yield_reason: Option<String>,
    pub active_game_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompileStage {
    Waiting,
    Indexing,
    Planning,
    Materializing,
    Warming,
    Verifying,
    Paused,
    Done,
    Failed,
    Stopped,
}

impl CompileStage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Indexing => "indexing",
            Self::Planning => "planning",
            Self::Materializing => "materializing",
            Self::Warming => "warming",
            Self::Verifying => "verifying",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }

    pub const fn display_text(self) -> &'static str {
        match self {
            Self::Waiting => "Queued",
            Self::Indexing => "Reading shader archives",
            Self::Planning => "Building compile plan",
            Self::Materializing => "Extracting shader bytecode",
            Self::Warming => "Compiling pipelines",
            Self::Verifying => "Verifying driver cache",
            Self::Paused => "Paused",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationCapabilities {
    pub discover_games: bool,
    pub driver_cache_inventory: bool,
    pub driver_cache_clean_old: bool,
    pub nvidia_cache_limit: bool,
    pub windows_cleanup_guard: bool,
    pub asd_probe: bool,
    pub asd_cloud_download: bool,
    pub isolated_d3d12_worker: bool,
    pub before_first_play_ue: bool,
    pub before_first_play_dx_standalone: bool,
    pub before_first_play_fossilize: bool,
    pub verify_driver_cache: bool,
    pub d3d12_recorder: bool,
    pub before_after_benchmark: bool,
    pub community_sharing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineFamilyCapability {
    pub engine: EngineFamily,
    pub detect_from_files: bool,
    pub parse_shader_archives: bool,
    pub before_first_play_compile: bool,
    pub recorded_compile: bool,
    pub verify_cache: bool,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyJobCapability {
    pub find: bool,
    pub compile: bool,
    pub verify: bool,
    pub record: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverCacheCapabilities {
    pub inventory: bool,
    pub clean_old: bool,
    pub nvidia_limit: bool,
    pub cleanup_guard: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchedulingCapabilities {
    pub pause: bool,
    pub resume: bool,
    pub stop: bool,
    pub busy: bool,
    pub yield_control: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationCapabilities {
    pub fresh_process: bool,
    pub pipeline_library: bool,
    pub stop: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsdCapabilities {
    pub probe: bool,
    pub cloud_download: bool,
    pub undo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecorderCapabilities {
    pub available: bool,
    pub opt_in_clean_only: bool,
    pub session_cleanup: bool,
    pub auto: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub families: BTreeMap<String, FamilyJobCapability>,
    pub driver_cache: DriverCacheCapabilities,
    pub scheduling: SchedulingCapabilities,
    pub verification: VerificationCapabilities,
    pub asd: AsdCapabilities,
    pub recorder: RecorderCapabilities,
    pub operations: OperationCapabilities,
    pub engines: Vec<EngineFamilyCapability>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostGameInput {
    pub id: String,
    #[serde(alias = "title")]
    pub name: String,
    #[serde(default)]
    pub install_dir: Option<String>,
    #[serde(default)]
    pub exe: Option<String>,
    #[serde(default)]
    pub store: Option<String>,
    #[serde(default)]
    pub anti_cheat_class: Option<AntiCheatClass>,
    #[serde(default)]
    pub no_recorder: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GameStatus {
    Warmed,
    Ready,
    NeedsRecording,
    Stale,
    Managed,
    Unsupported,
}

impl GameStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warmed => "warmed",
            Self::Ready => "ready",
            Self::NeedsRecording => "needsRecording",
            Self::Stale => "stale",
            Self::Managed => "managed",
            Self::Unsupported => "unsupported",
        }
    }

    pub const fn tone(self) -> &'static str {
        match self {
            Self::Warmed => "accent",
            Self::Ready | Self::Stale => "primary",
            Self::NeedsRecording => "warn",
            Self::Managed | Self::Unsupported => "muted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VerificationMethod {
    FreshProcessTimingAndCacheDelta,
    PipelineLibraryWarmLoad,
    FossilizeCacheOutput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationProof {
    pub game_id: String,
    pub method: VerificationMethod,
    pub sampled_pipelines: usize,
    pub cache_hits: usize,
    pub hit_rate: f64,
    pub cold_median_ms: f64,
    pub warm_median_ms: f64,
    pub speedup_ratio: f64,
    pub driver_cache_delta_bytes: i64,
    pub driver_cache_delta_files: i64,
    pub verified_landed: bool,
    pub driver_version: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompileProgress {
    pub game_id: String,
    pub game_name: String,
    pub stage: CompileStage,
    pub stage_text: String,
    pub found: usize,
    pub compiled: usize,
    pub failed: usize,
    pub skipped: usize,
    pub bytes_processed: u64,
    pub total_bytes: u64,
    pub current_item: String,
    pub percent: Option<f64>,
    pub pipelines_per_sec: f64,
    pub elapsed_ms: u64,
    pub eta_seconds: Option<f64>,
    pub verification: Option<VerificationProof>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompileSourceKind {
    UeShaderLibrary,
    UePipelineCache,
    StandaloneDxBytecode,
    RecordedD3d12,
    SteamFossilize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompileSourceItem {
    pub kind: CompileSourceKind,
    pub path: String,
    pub pipelines: usize,
    pub bytes: u64,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompilePlan {
    pub game_id: String,
    pub game_name: String,
    pub engine: EngineFamily,
    pub sources: Vec<CompileSourceItem>,
    pub total_pipelines: usize,
    pub total_bytes: u64,
    pub can_compile: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRecord {
    pub id: String,
    pub name: String,
    pub store: String,
    pub install_dir: String,
    pub exe: Option<String>,
    pub engine: EngineFamily,
    pub anti_cheat: AntiCheatDetection,
    pub status: GameStatus,
    pub status_text: String,
    pub status_reason: String,
    pub can_compile: bool,
    pub can_record: bool,
    pub recorder_refusal: Option<String>,
    pub recorder_installed: bool,
    pub recorded_pso_count: usize,
    pub pak_count: usize,
    pub utoc_count: usize,
    pub shader_artifacts: Vec<PrecacheArtifact>,
    pub fossilize_archives: Vec<FossilizeArchiveInfo>,
    pub estimated_pipelines: usize,
    pub compiled_pipelines: usize,
    pub failed_pipelines: usize,
    pub skipped_pipelines: usize,
    pub compiled_driver: Option<String>,
    pub last_verification: Option<VerificationProof>,
    pub queued: bool,
    pub compiling: bool,
    pub percent: Option<f64>,
    pub error: Option<String>,
    pub scan_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItemSnapshot {
    pub id: String,
    pub name: String,
    pub number: usize,
    pub stage: CompileStage,
    pub stage_text: String,
    pub found: usize,
    pub compiled: usize,
    pub failed: usize,
    pub skipped: usize,
    pub bytes_processed: u64,
    pub current_item: String,
    pub percent: Option<f64>,
    pub pipelines_per_sec: Option<f64>,
    pub eta_seconds: Option<f64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSnapshot {
    pub running: bool,
    pub compiling: bool,
    pub paused: bool,
    pub pause_reason: Option<PauseReason>,
    pub can_start: bool,
    pub can_clear: bool,
    pub current: Option<QueueItemSnapshot>,
    pub waiting: Vec<QueueItemSnapshot>,
    pub finished: Vec<QueueItemSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicySummary {
    pub active: bool,
    pub threads: usize,
    pub processor_count: usize,
    pub pause_gpu_temp_c: u32,
    pub abort_gpu_temp_c: u32,
    pub summary: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub rev: u64,
    pub status: EngineStatus,
    pub scanning: bool,
    pub compiling: bool,
    pub paused: bool,
    pub pause_reason: Option<PauseReason>,
    pub busy: BusyState,
    pub verifying_game_id: Option<String>,
    pub gpu: GpuAdapterInfo,
    pub driver_change: DriverChange,
    pub cache_inventory: DriverCacheInventory,
    pub nvidia_cache_limit: NvidiaCacheLimitStatus,
    pub asd_status: AsdStatus,
    pub capabilities: Capabilities,
    pub games: Vec<GameRecord>,
    pub queue: QueueSnapshot,
    pub active_progress: Option<CompileProgress>,
    pub policy: PolicySummary,
    pub recorder_auto: bool,
    pub old_driver_bytes: u64,
    pub ready_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoticeKind {
    DriverStale,
    VerifyDone,
    VerifyFailed,
    Error,
    Info,
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    SnapshotChanged(Box<Snapshot>),
    Progress(CompileProgress),
    Verified {
        game_id: String,
        proof: VerificationProof,
    },
    DriverUpdated {
        previous: String,
        current: String,
        stale_game_ids: Vec<String>,
    },
    Notice {
        kind: NoticeKind,
        title: String,
        text: String,
    },
    Error {
        game_id: Option<String>,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefusedLibraryEntry {
    pub id: String,
    pub name: String,
    pub problem: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySyncReport {
    pub accepted: usize,
    pub changed: bool,
    pub refused: Vec<RefusedLibraryEntry>,
}
