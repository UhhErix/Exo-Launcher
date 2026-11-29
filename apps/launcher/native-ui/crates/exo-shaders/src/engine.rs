use crate::asd::{AsdStatus, probe_asd_status};
use crate::discovery::{
    DiscoveredGame, discover_local_store_games, merge_host_and_local_games, normalize_dir_key,
};
use crate::driver_cache::{
    DriverCacheInventory, DriverChange, GpuAdapterInfo, OldDriverCleanupReport,
    backup_and_clear_old_driver_caches, check_driver_change, default_driver_cache_roots,
    default_per_driver_roots, empty_inventory_for_gpu, find_stale_old_driver_caches,
    query_primary_gpu, scan_driver_caches,
};
use crate::fossilize::{
    FossilizeReplayOutcome, FossilizeReplayPlan, detect_default_steam_root, plan_fossilize_replay,
    run_fossilize_replay_with_scheduler,
};
use crate::game_cache::{EngineFamily, GameShaderProfile, PrecacheKind, scan_game_directory_full};
use crate::nvidia_drs::{
    NvidiaCacheLimitStatus, apply_nvidia_cache_limit, read_nvidia_cache_limit,
};
use crate::policy::{
    AntiCheatClass, RecorderConsent, RouteKind, evaluate_route, resolve_anti_cheat_full,
};
use crate::pso_store::{
    DEFAULT_MAX_RECORDED_PSOS, RecorderConfig, RecorderMode, deploy_recorder,
    discover_default_recorder_dll, is_recorder_deployed, pipeline_library_path,
    read_pipeline_library_if_compatible, read_pso_records, recorded_pso_path, remove_recorder,
};
use crate::scheduler::{
    PauseController, SchedulerAction, SchedulerLimits, detect_running_game, evaluate_scheduler,
    sample_live_telemetry,
};
use crate::types::{
    AsdCapabilities, BusyState, Capabilities, CompilePlan, CompileProgress, CompileSourceItem,
    CompileSourceKind, CompileStage, DriverCacheCapabilities, EngineConfig, EngineError,
    EngineEvent, EngineFamilyCapability, EngineStatus, FamilyJobCapability, GameRecord, GameStatus,
    HostGameInput, LibrarySyncReport, NoticeKind, OperationCapabilities, PauseReason,
    PolicySummary, QueueItemSnapshot, QueueSnapshot, RecorderCapabilities, RefusedLibraryEntry,
    SchedulingCapabilities, Snapshot, VerificationCapabilities, VerificationProof,
};
use crate::ue_archive::extract_game_shader_jobs;
use crate::verify::{snapshot_default_driver_cache, verify_driver_cache_fresh_process};
use crate::worker::{WorkerLaunchSpec, WorkerMode, resolve_worker_command, run_isolated_batch};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Default)]
struct PerGameRuntime {
    compiled_pipelines: usize,
    failed_pipelines: usize,
    skipped_pipelines: usize,
    compiled_driver: Option<String>,
    cold_timings_us: HashMap<u32, u64>,
    last_cache_delta_bytes: i64,
    last_cache_delta_files: i64,
    last_verification: Option<VerificationProof>,
    error: Option<String>,
}

struct EngineState {
    config: EngineConfig,
    rev: u64,
    scanning: bool,
    compiling: bool,
    paused: bool,
    pause_reason: Option<PauseReason>,
    yielded: bool,
    yield_reason: Option<String>,
    verifying_game_id: Option<String>,
    recorder_auto: bool,
    gpu: GpuAdapterInfo,
    inventory: DriverCacheInventory,
    old_driver_bytes: u64,
    driver_change: DriverChange,
    nvidia_cache_limit: NvidiaCacheLimitStatus,
    asd_status: AsdStatus,
    host_games: Vec<HostGameInput>,
    profiles: Vec<GameShaderProfile>,
    runtime: HashMap<String, PerGameRuntime>,
    queue_waiting: Vec<String>,
    queue_current: Option<QueueItemSnapshot>,
    queue_finished: Vec<QueueItemSnapshot>,
    active_progress: Option<CompileProgress>,
    last_activity: Instant,
    subscribers: Vec<mpsc::Sender<EngineEvent>>,
    capabilities_override: Option<OperationCapabilities>,
}

pub struct Engine {
    inner: Arc<Mutex<EngineState>>,
    pause_ctrl: PauseController,
}

impl Clone for Engine {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            pause_ctrl: self.pause_ctrl.clone(),
        }
    }
}

impl Engine {
    pub fn new(config: EngineConfig) -> Self {
        let gpu = query_primary_gpu();
        let inventory = if config.defer_initial_cache_scan {
            empty_inventory_for_gpu(gpu.clone())
        } else {
            let roots = default_driver_cache_roots();
            scan_driver_caches(&roots)
        };
        let driver_change = if config.safe_mode {
            DriverChange::Unchanged {
                current: crate::driver_cache::DriverStamp {
                    adapter_name: gpu.name.clone(),
                    driver_version: gpu.driver_version.clone(),
                    driver_raw: gpu.driver_raw,
                },
            }
        } else {
            check_driver_change(&config.data_dir, &gpu)
        };
        let nvidia_cache_limit = if config.defer_initial_cache_scan || gpu.vendor != "nvidia" {
            NvidiaCacheLimitStatus::unavailable()
        } else {
            read_nvidia_cache_limit()
        };
        let asd_status = probe_asd_status(&[]);
        let old_driver_bytes = if config.defer_initial_cache_scan {
            0
        } else {
            let per_drv_roots = config
                .per_driver_roots_override
                .clone()
                .unwrap_or_else(default_per_driver_roots);
            find_stale_old_driver_caches(
                &config.data_dir,
                &per_drv_roots,
                gpu.vendor_id,
                gpu.device_id,
                &gpu.driver_version,
            )
            .iter()
            .map(|e| e.bytes)
            .sum()
        };

        let state = EngineState {
            config,
            rev: 1,
            scanning: false,
            compiling: false,
            paused: false,
            pause_reason: None,
            yielded: false,
            yield_reason: None,
            verifying_game_id: None,
            recorder_auto: false,
            gpu,
            inventory,
            old_driver_bytes,
            driver_change,
            nvidia_cache_limit,
            asd_status,
            host_games: Vec::new(),
            profiles: Vec::new(),
            runtime: HashMap::new(),
            queue_waiting: Vec::new(),
            queue_current: None,
            queue_finished: Vec::new(),
            active_progress: None,
            last_activity: Instant::now(),
            subscribers: Vec::new(),
            capabilities_override: None,
        };
        Self {
            inner: Arc::new(Mutex::new(state)),
            pause_ctrl: PauseController::new(),
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        self.inner
            .lock()
            .map(|s| s.config.data_dir.clone())
            .unwrap_or_default()
    }

    pub fn safe_mode(&self) -> bool {
        self.inner
            .lock()
            .map(|s| s.config.safe_mode)
            .unwrap_or(true)
    }

    pub fn touch(&self) {
        if let Ok(mut s) = self.inner.lock() {
            s.last_activity = Instant::now();
        }
    }

    pub fn last_activity_elapsed(&self) -> Duration {
        self.inner
            .lock()
            .map(|s| s.last_activity.elapsed())
            .unwrap_or_default()
    }

    pub fn is_busy(&self) -> bool {
        self.busy_state().busy
    }

    pub fn busy_state(&self) -> BusyState {
        self.inner
            .lock()
            .map(|s| build_busy_state(&s))
            .unwrap_or(BusyState {
                busy: false,
                compiling: false,
                scanning: false,
                verifying: false,
                yielded: false,
                yield_reason: None,
                active_game_id: None,
            })
    }

    pub fn has_pending_work(&self) -> bool {
        self.inner
            .lock()
            .map(|s| {
                s.compiling
                    || s.scanning
                    || s.verifying_game_id.is_some()
                    || !s.queue_waiting.is_empty()
            })
            .unwrap_or(false)
    }

    pub fn is_yielded(&self) -> bool {
        self.inner.lock().map(|s| s.yielded).unwrap_or(false)
    }

    pub fn yield_to_peer(
        &self,
        stop: bool,
        reason: Option<String>,
    ) -> Result<BusyState, EngineError> {
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        s.yielded = true;
        s.yield_reason = reason.or_else(|| Some("Yielded to peer shader engine".into()));
        if stop {
            self.pause_ctrl.cancel();
            s.compiling = false;
            s.paused = false;
            s.pause_reason = Some(PauseReason::PeerYield);
            s.verifying_game_id = None;
            s.queue_waiting.clear();
            if let Some(mut cur) = s.queue_current.take() {
                cur.stage = CompileStage::Stopped;
                cur.stage_text = "Yielded".into();
                s.queue_finished.push(cur);
            }
            s.active_progress = None;
        } else if s.compiling || s.verifying_game_id.is_some() {
            self.pause_ctrl.pause(PauseReason::PeerYield);
            s.paused = true;
            s.pause_reason = Some(PauseReason::PeerYield);
        }
        s.rev += 1;
        s.last_activity = Instant::now();
        let busy = build_busy_state(&s);
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(busy)
    }

    pub fn clear_yield(&self) -> Result<BusyState, EngineError> {
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        s.yielded = false;
        s.yield_reason = None;
        if s.pause_reason == Some(PauseReason::PeerYield) {
            if s.compiling && s.paused {
                self.pause_ctrl.resume();
            }
            s.paused = false;
            s.pause_reason = None;
        }
        s.rev += 1;
        s.last_activity = Instant::now();
        let busy = build_busy_state(&s);
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(busy)
    }

    pub fn subscribe(&self) -> mpsc::Receiver<EngineEvent> {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut s) = self.inner.lock() {
            s.subscribers.push(tx);
        }
        rx
    }

    pub fn snapshot(&self) -> Snapshot {
        let guard = self.inner.lock().expect("engine state lock");
        build_snapshot(&guard)
    }

    pub fn capabilities(&self) -> Capabilities {
        let guard = self.inner.lock().expect("engine state lock");
        compute_capabilities(&guard)
    }

    pub fn refresh_inventory(&self) -> Result<DriverCacheInventory, EngineError> {
        let (data_dir, per_drv_roots) = {
            let s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            (
                s.config.data_dir.clone(),
                s.config
                    .per_driver_roots_override
                    .clone()
                    .unwrap_or_else(default_per_driver_roots),
            )
        };
        let roots = default_driver_cache_roots();
        let inv = scan_driver_caches(&roots);
        let old_driver_bytes: u64 = find_stale_old_driver_caches(
            &data_dir,
            &per_drv_roots,
            inv.gpu.vendor_id,
            inv.gpu.device_id,
            &inv.gpu.driver_version,
        )
        .iter()
        .map(|e| e.bytes)
        .sum();
        let nv_limit = if inv.gpu.vendor == "nvidia" {
            read_nvidia_cache_limit()
        } else {
            NvidiaCacheLimitStatus::unavailable()
        };
        let snap = {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            s.gpu = inv.gpu.clone();
            s.inventory = inv.clone();
            s.old_driver_bytes = old_driver_bytes;
            s.nvidia_cache_limit = nv_limit;
            if !s.config.safe_mode {
                s.driver_change = check_driver_change(&s.config.data_dir, &s.gpu);
            }
            s.rev += 1;
            s.last_activity = Instant::now();
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap.clone())));
            snap
        };
        Ok(snap.cache_inventory)
    }

    pub fn sync_library(
        &self,
        host_games: Vec<HostGameInput>,
        include_local_stores: bool,
    ) -> Result<LibrarySyncReport, EngineError> {
        let local = if include_local_stores {
            discover_local_store_games()
        } else {
            Vec::new()
        };
        let (merged, refused_raw) = merge_host_and_local_games(local, &host_games);
        let profiles = scan_discovered_games(&merged);
        let asd = probe_asd_status(&profiles);

        let refused: Vec<RefusedLibraryEntry> = refused_raw
            .into_iter()
            .map(|(id, name, problem)| RefusedLibraryEntry { id, name, problem })
            .collect();

        let (accepted, changed) = {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            let prev_keys: Vec<String> = s
                .profiles
                .iter()
                .map(|p| {
                    format!(
                        "{}|{}|{}",
                        p.id, p.install_dir, p.anti_cheat.host_no_recorder
                    )
                })
                .collect();
            let next_keys: Vec<String> = profiles
                .iter()
                .map(|p| {
                    format!(
                        "{}|{}|{}",
                        p.id, p.install_dir, p.anti_cheat.host_no_recorder
                    )
                })
                .collect();
            let changed = prev_keys != next_keys;
            s.host_games = host_games;
            s.profiles = profiles;
            s.asd_status = asd;
            s.rev += 1;
            s.last_activity = Instant::now();
            let accepted = s.profiles.len();
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
            (accepted, changed)
        };

        Ok(LibrarySyncReport {
            accepted,
            changed,
            refused,
        })
    }

    pub fn discover(&self) -> Result<Vec<GameRecord>, EngineError> {
        {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            s.scanning = true;
            s.rev += 1;
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        }

        let (host_copy, data_dir, per_drv_roots) = {
            let s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            (
                s.host_games.clone(),
                s.config.data_dir.clone(),
                s.config
                    .per_driver_roots_override
                    .clone()
                    .unwrap_or_else(default_per_driver_roots),
            )
        };
        let local = discover_local_store_games();
        let (merged, _) = merge_host_and_local_games(local, &host_copy);
        let profiles = scan_discovered_games(&merged);
        let asd = probe_asd_status(&profiles);
        let roots = default_driver_cache_roots();
        let inv = scan_driver_caches(&roots);
        let old_driver_bytes: u64 = find_stale_old_driver_caches(
            &data_dir,
            &per_drv_roots,
            inv.gpu.vendor_id,
            inv.gpu.device_id,
            &inv.gpu.driver_version,
        )
        .iter()
        .map(|e| e.bytes)
        .sum();
        let nv_limit = if inv.gpu.vendor == "nvidia" {
            read_nvidia_cache_limit()
        } else {
            NvidiaCacheLimitStatus::unavailable()
        };

        let snap = {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            s.scanning = false;
            s.gpu = inv.gpu.clone();
            s.inventory = inv;
            s.old_driver_bytes = old_driver_bytes;
            s.nvidia_cache_limit = nv_limit;
            s.profiles = profiles;
            s.asd_status = asd;
            s.rev += 1;
            s.last_activity = Instant::now();
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap.clone())));
            snap
        };

        Ok(snap.games)
    }

    pub fn plan(&self, game_id: &str) -> Result<CompilePlan, EngineError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        let profile = guard
            .profiles
            .iter()
            .find(|p| p.id == game_id)
            .ok_or_else(|| EngineError::GameNotFound {
                id: game_id.to_string(),
            })?;
        Ok(build_compile_plan(&guard, profile))
    }

    pub fn queue_add(&self, ids: &[String]) -> Result<(), EngineError> {
        self.require_not_safe("queue.add")?;
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        for id in ids {
            if !s.profiles.iter().any(|p| p.id == *id) {
                return Err(EngineError::GameNotFound { id: id.clone() });
            }
            if !s.queue_waiting.iter().any(|q| q == id)
                && s.queue_current.as_ref().is_none_or(|c| c.id != *id)
            {
                s.queue_waiting.push(id.clone());
            }
        }
        s.rev += 1;
        s.last_activity = Instant::now();
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(())
    }

    pub fn queue_move(&self, id: &str, index: usize) -> Result<(), EngineError> {
        self.require_not_safe("queue.move")?;
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        if let Some(pos) = s.queue_waiting.iter().position(|q| q == id) {
            let item = s.queue_waiting.remove(pos);
            let dst = index.min(s.queue_waiting.len());
            s.queue_waiting.insert(dst, item);
            s.rev += 1;
            s.last_activity = Instant::now();
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        }
        Ok(())
    }

    pub fn queue_remove(&self, id: &str) -> Result<(), EngineError> {
        self.require_not_safe("queue.remove")?;
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        if s.queue_current.as_ref().is_some_and(|c| c.id == id) {
            self.pause_ctrl.cancel();
        }
        s.queue_waiting.retain(|q| q != id);
        s.queue_finished.retain(|q| q.id != id);
        s.rev += 1;
        s.last_activity = Instant::now();
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(())
    }

    pub fn queue_pause(&self) -> Result<(), EngineError> {
        self.require_not_safe("queue.pause")?;
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        if !s.compiling {
            return Err(EngineError::InvalidArgument(
                "No shader compile is running.".into(),
            ));
        }
        self.pause_ctrl.pause(PauseReason::UserPaused);
        s.paused = true;
        s.pause_reason = Some(PauseReason::UserPaused);
        s.rev += 1;
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(())
    }

    pub fn queue_resume(&self) -> Result<(), EngineError> {
        self.require_not_safe("queue.resume")?;
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        if s.yielded {
            return Err(EngineError::InvalidArgument(
                "Native shader engine is currently yielded to another shader engine.".into(),
            ));
        }
        if !s.compiling {
            return Err(EngineError::InvalidArgument(
                "No paused shader compile to resume.".into(),
            ));
        }
        self.pause_ctrl.resume();
        s.paused = false;
        s.pause_reason = None;
        s.rev += 1;
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(())
    }

    pub fn queue_stop(&self) -> Result<(), EngineError> {
        self.require_not_safe("queue.stop")?;
        self.pause_ctrl.cancel();
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        s.compiling = false;
        s.paused = false;
        s.pause_reason = None;
        s.queue_waiting.clear();
        if let Some(mut cur) = s.queue_current.take() {
            cur.stage = CompileStage::Stopped;
            cur.stage_text = "Stopped".into();
            s.queue_finished.push(cur);
        }
        s.active_progress = None;
        s.rev += 1;
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(())
    }

    pub fn compile_game(&self, game_id: &str) -> Result<CompileProgress, EngineError> {
        self.require_not_safe("game.compile")?;
        if self.is_yielded() {
            return Err(EngineError::InvalidArgument(
                "Native shader engine is currently yielded to another shader engine.".into(),
            ));
        }
        let plan = self.plan(game_id)?;
        if !plan.can_compile {
            return Err(EngineError::NotSupported {
                capability: format!("beforeFirstPlayCompile({})", plan.engine.display_name()),
                reason: plan.reason,
            });
        }

        if plan
            .sources
            .iter()
            .any(|src| src.kind == CompileSourceKind::SteamFossilize)
        {
            if let Some(app_id) = game_id.strip_prefix("steam:")
                && let Some(steam_root) = detect_default_steam_root()
            {
                let limits = self.scheduler_limits();
                if let Some(foz_plan) =
                    plan_fossilize_replay(&steam_root, &steam_root, app_id, limits.max_threads)
                {
                    return self.execute_fossilize_plan(game_id, &plan.game_name, &foz_plan);
                }
            }
            if plan
                .sources
                .iter()
                .all(|src| src.kind == CompileSourceKind::SteamFossilize)
            {
                return Err(EngineError::NoShadersAvailable {
                    game_id: game_id.to_string(),
                    reason: format!(
                        "No replayable Steam Fossilize cache found for {} (requires a Steam AppID with valid .foz archives).",
                        plan.game_name
                    ),
                });
            }
        }

        self.execute_isolated_d3d12_compile(game_id)
    }

    pub fn queue_start(&self) -> Result<Vec<CompileProgress>, EngineError> {
        self.require_not_safe("queue.start")?;
        if self.is_yielded() {
            return Err(EngineError::InvalidArgument(
                "Native shader engine is currently yielded to another shader engine.".into(),
            ));
        }
        let queued: Vec<String> = {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            if s.queue_waiting.is_empty() {
                return Err(EngineError::InvalidArgument(
                    "Compile queue is empty.".into(),
                ));
            }
            std::mem::take(&mut s.queue_waiting)
        };

        let mut results = Vec::new();
        let mut last_err = None;
        for id in queued {
            match self.compile_game(&id) {
                Ok(prog) => results.push(prog),
                Err(e) => {
                    last_err = Some(e);
                }
            }
        }
        if results.is_empty()
            && let Some(err) = last_err
        {
            return Err(err);
        }
        Ok(results)
    }

    pub fn verify_game(&self, game_id: &str) -> Result<VerificationProof, EngineError> {
        self.require_not_safe("game.verify")?;
        if self.is_yielded() {
            return Err(EngineError::InvalidArgument(
                "Native shader engine is currently yielded to another shader engine.".into(),
            ));
        }
        let (
            profile,
            data_dir,
            worker_exe_opt,
            worker_args_cfg,
            cold_timings,
            delta_bytes,
            delta_files,
        ) = {
            let s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            let profile = s
                .profiles
                .iter()
                .find(|p| p.id == game_id)
                .cloned()
                .ok_or_else(|| EngineError::GameNotFound {
                    id: game_id.to_string(),
                })?;
            let rt = s.runtime.get(game_id);
            let cold = rt
                .filter(|r| !r.cold_timings_us.is_empty())
                .map(|r| r.cold_timings_us.clone());
            let db = rt.map(|r| r.last_cache_delta_bytes).unwrap_or(0);
            let df = rt.map(|r| r.last_cache_delta_files).unwrap_or(0);
            (
                profile,
                s.config.data_dir.clone(),
                s.config.worker_exe.clone(),
                s.config.worker_args.clone(),
                cold,
                db,
                df,
            )
        };

        let rec_path = recorded_pso_path(&data_dir, game_id);
        let has_recorded = rec_path.is_file()
            && read_pso_records(&rec_path)
                .map(|v| !v.is_empty())
                .unwrap_or(false);
        let engine_unsupported_for_verify = matches!(
            profile.engine,
            EngineFamily::Unity
                | EngineFamily::Source2
                | EngineFamily::Frostbite
                | EngineFamily::IdTech
                | EngineFamily::Godot
                | EngineFamily::CallOfDuty
                | EngineFamily::SteamFossilize
        );
        if engine_unsupported_for_verify && !has_recorded {
            return Err(EngineError::NotSupported {
                capability: format!("verifyDriverCache({})", profile.engine.display_name()),
                reason: format!(
                    "Driver cache verification for {} is not supported yet by the native engine.",
                    profile.engine.display_name()
                ),
            });
        }

        let Some((worker_exe, default_args)) = resolve_worker_command(worker_exe_opt.as_deref())
        else {
            return Err(EngineError::NotSupported {
                capability: "verifyDriverCache".into(),
                reason: "Shader compiler worker executable was not found.".into(),
            });
        };
        let worker_args = if worker_args_cfg.is_empty() {
            default_args
        } else {
            worker_args_cfg
        };

        let extracted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            extract_game_shader_jobs(&profile, Some(&rec_path))
        }))
        .map_err(|_| EngineError::Io("parser trapped unexpected fault".into()))?;

        if extracted.jobs.is_empty() {
            return Err(EngineError::NoShadersAvailable {
                game_id: game_id.to_string(),
                reason: format!(
                    "No extractable D3D12 pipelines found to verify for {}.",
                    profile.name
                ),
            });
        }

        {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            s.verifying_game_id = Some(game_id.to_string());
            s.rev += 1;
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        }

        self.pause_ctrl.reset();
        let slot = blake3::hash(game_id.as_bytes()).to_hex()[..16].to_string();
        let res = verify_driver_cache_fresh_process(
            game_id,
            worker_exe,
            worker_args,
            data_dir.join("stage").join(slot),
            profile.exe.clone(),
            &extracted.jobs,
            cold_timings.as_ref(),
            delta_bytes,
            delta_files,
            &self.pause_ctrl,
        );

        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        s.verifying_game_id = None;
        match res {
            Ok(proof) => {
                let rt = s.runtime.entry(game_id.to_string()).or_default();
                rt.last_verification = Some(proof.clone());
                s.rev += 1;
                let snap = build_snapshot(&s);
                emit_event(
                    &mut s,
                    EngineEvent::Verified {
                        game_id: game_id.to_string(),
                        proof: proof.clone(),
                    },
                );
                emit_event(
                    &mut s,
                    EngineEvent::Notice {
                        kind: if proof.verified_landed {
                            NoticeKind::VerifyDone
                        } else {
                            NoticeKind::VerifyFailed
                        },
                        title: format!("{} verification", profile.name),
                        text: proof.summary.clone(),
                    },
                );
                emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
                Ok(proof)
            }
            Err(e) => {
                s.rev += 1;
                let snap = build_snapshot(&s);
                emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
                Err(EngineError::WorkerFailed(e))
            }
        }
    }

    pub fn set_nvidia_cache_limit(
        &self,
        index: u32,
        free_gb_override: Option<u64>,
    ) -> Result<NvidiaCacheLimitStatus, EngineError> {
        self.require_not_safe("driver.setCacheLimit")?;
        let (vendor, game_dirs) = {
            let s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            let dirs: Vec<PathBuf> = s
                .profiles
                .iter()
                .map(|p| PathBuf::from(&p.install_dir))
                .collect();
            (s.gpu.vendor.clone(), dirs)
        };
        if vendor != "nvidia" {
            return Err(EngineError::NotSupported {
                capability: "nvidiaCacheLimit".into(),
                reason: "Shader cache size limit is only configurable on NVIDIA GPUs.".into(),
            });
        }
        if let Some(running) = detect_running_game(&game_dirs) {
            return Err(EngineError::GameRunning { game_id: running });
        }
        let status = apply_nvidia_cache_limit(index, free_gb_override).map_err(EngineError::Io)?;
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        s.nvidia_cache_limit = status.clone();
        s.rev += 1;
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(status)
    }

    pub fn set_windows_cleanup_guard(&self, _on: bool) -> Result<(), EngineError> {
        self.require_not_safe("driver.setCleanupGuard")?;
        Err(EngineError::NotSupported {
            capability: "windowsCleanupGuard".into(),
            reason: "Changing Windows Disk Cleanup registry settings requires an elevated helper."
                .into(),
        })
    }

    pub fn clean_old_driver_caches(&self) -> Result<OldDriverCleanupReport, EngineError> {
        self.require_not_safe("cache.freeOldDriver")?;
        let (data_dir, per_driver_roots, vendor_id, device_id, driver_version, game_dirs) = {
            let s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            let roots = s
                .config
                .per_driver_roots_override
                .clone()
                .unwrap_or_else(default_per_driver_roots);
            let dirs: Vec<PathBuf> = s
                .profiles
                .iter()
                .map(|p| PathBuf::from(&p.install_dir))
                .collect();
            (
                s.config.data_dir.clone(),
                roots,
                s.gpu.vendor_id,
                s.gpu.device_id,
                s.gpu.driver_version.clone(),
                dirs,
            )
        };
        if let Some(running) = detect_running_game(&game_dirs) {
            return Err(EngineError::GameRunning { game_id: running });
        }
        let report = backup_and_clear_old_driver_caches(
            &data_dir,
            &per_driver_roots,
            vendor_id,
            device_id,
            &driver_version,
        )
        .map_err(EngineError::Io)?;
        let remaining_old_bytes: u64 = find_stale_old_driver_caches(
            &data_dir,
            &per_driver_roots,
            vendor_id,
            device_id,
            &driver_version,
        )
        .iter()
        .map(|e| e.bytes)
        .sum();
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        s.old_driver_bytes = remaining_old_bytes;
        s.rev += 1;
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(report)
    }

    pub fn probe_asd(&self) -> Result<AsdStatus, EngineError> {
        self.require_not_safe("asd.refresh")?;
        let profiles = self
            .inner
            .lock()
            .map(|s| s.profiles.clone())
            .unwrap_or_default();
        let status = probe_asd_status(&profiles);
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        s.asd_status = status.clone();
        s.rev += 1;
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(status)
    }

    pub fn stop_verify(&self) -> Result<(), EngineError> {
        self.pause_ctrl.cancel();
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        if s.verifying_game_id.take().is_some() {
            s.rev += 1;
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        }
        Ok(())
    }

    pub fn undo_asd(&self, game_id: &str) -> Result<(), EngineError> {
        self.require_not_safe("game.asdUndo")?;
        let exists = self
            .inner
            .lock()
            .map(|s| s.profiles.iter().any(|p| p.id == game_id))
            .unwrap_or(false);
        if !exists {
            return Err(EngineError::GameNotFound {
                id: game_id.to_string(),
            });
        }
        Err(EngineError::NotSupported {
            capability: "asdCloudDownload".into(),
            reason: "No Exo-installed ASD cache to undo for this game.".into(),
        })
    }

    pub fn set_recorder_auto(&self, on: bool) -> Result<(), EngineError> {
        self.require_not_safe("recorder.auto")?;
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        if on
            && s.config
                .recorder_dll_path
                .as_ref()
                .is_none_or(|p| !p.is_file())
            && discover_default_recorder_dll().is_none()
        {
            return Err(EngineError::NotSupported {
                capability: "d3d12Recorder".into(),
                reason: "Recorder DLL is not installed in this build yet.".into(),
            });
        }
        s.recorder_auto = on;
        s.rev += 1;
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(())
    }

    pub fn set_recorder(
        &self,
        game_id: &str,
        on: bool,
        consent: RecorderConsent,
        game_running_override: Option<bool>,
    ) -> Result<bool, EngineError> {
        self.require_not_safe("recorder.set")?;
        let (profile, data_dir, dll_path, gpu) = {
            let s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            let profile = s
                .profiles
                .iter()
                .find(|p| p.id == game_id)
                .cloned()
                .ok_or_else(|| EngineError::GameNotFound {
                    id: game_id.to_string(),
                })?;
            (
                profile,
                s.config.data_dir.clone(),
                s.config.recorder_dll_path.clone(),
                s.gpu.clone(),
            )
        };
        let dir = PathBuf::from(&profile.install_dir);
        let running = game_running_override
            .unwrap_or_else(|| detect_running_game(std::slice::from_ref(&dir)).is_some());

        if !on {
            remove_recorder(&dir, running).map_err(EngineError::Io)?;
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            s.rev += 1;
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
            return Ok(false);
        }

        let fresh_detection = resolve_anti_cheat_full(
            &profile.id,
            Some(&profile.store),
            Some(profile.anti_cheat.class),
            profile.anti_cheat.host_no_recorder,
            &dir,
            profile.exe.as_deref(),
        );
        let decision = evaluate_route(
            &fresh_detection,
            RouteKind::RecorderProxy,
            consent,
            running,
            true,
        );
        if let Some(reason) = decision.denial_reason() {
            return Err(EngineError::AntiCheatRefused {
                game_id: game_id.to_string(),
                reason: reason.to_string(),
            });
        }

        let dll = dll_path
            .filter(|p| p.is_file())
            .or_else(discover_default_recorder_dll)
            .ok_or_else(|| EngineError::NotSupported {
                capability: "d3d12Recorder".into(),
                reason: "Recorder DLL is not installed in this build yet.".into(),
            })?;

        let cfg = RecorderConfig {
            version: 1,
            enabled: true,
            game_id: game_id.to_string(),
            mode: RecorderMode::RecordAndWarm,
            record_path: recorded_pso_path(&data_dir, game_id).display().to_string(),
            library_path: pipeline_library_path(&data_dir, game_id)
                .display()
                .to_string(),
            expected_adapter_vendor: gpu.vendor_id,
            expected_adapter_device: gpu.device_id,
            expected_driver_version: gpu.driver_version,
            max_recorded_psos: DEFAULT_MAX_RECORDED_PSOS,
            stats_path: None,
        };
        deploy_recorder(&dir, &dll, &cfg, &fresh_detection, consent, running)
            .map_err(EngineError::Io)?;

        let deployed = is_recorder_deployed(&dir);
        let mut s = self
            .inner
            .lock()
            .map_err(|_| EngineError::Io("lock poisoned".into()))?;
        s.rev += 1;
        let snap = build_snapshot(&s);
        emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        Ok(deployed)
    }

    pub fn write_at_rest_snapshot(&self, snapshot_json: &serde_json::Value) {
        let Ok(s) = self.inner.lock() else {
            return;
        };
        if s.config.safe_mode {
            return;
        }
        let path = s.config.data_dir.join("exo-native-snapshot.json");
        if let Ok(bytes) = serde_json::to_vec_pretty(snapshot_json) {
            let _ = fs::create_dir_all(&s.config.data_dir);
            let _ = fs::write(path, bytes);
        }
    }

    pub fn shutdown(&self) {
        self.pause_ctrl.cancel();
        if let Ok(mut s) = self.inner.lock() {
            s.compiling = false;
            s.paused = false;
            s.queue_waiting.clear();
            s.queue_current = None;
            s.active_progress = None;
        }
    }

    pub fn scheduler_limits(&self) -> SchedulerLimits {
        self.inner
            .lock()
            .map(|s| s.config.scheduler_limits)
            .unwrap_or_default()
    }

    fn require_not_safe(&self, operation: &str) -> Result<(), EngineError> {
        if self.safe_mode() {
            Err(EngineError::SafeModeBlocked {
                operation: operation.to_string(),
            })
        } else {
            Ok(())
        }
    }

    fn execute_fossilize_plan(
        &self,
        game_id: &str,
        game_name: &str,
        plan: &FossilizeReplayPlan,
    ) -> Result<CompileProgress, EngineError> {
        let game_dirs: Vec<PathBuf> = self
            .inner
            .lock()
            .map(|s| {
                s.profiles
                    .iter()
                    .map(|p| PathBuf::from(&p.install_dir))
                    .collect()
            })
            .unwrap_or_default();
        let limits = SchedulerLimits {
            min_idle_secs: 0,
            ..self.scheduler_limits()
        };
        let total_archives = plan.input_archives.len();
        let started = Instant::now();

        {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            s.compiling = true;
            s.paused = false;
            s.pause_reason = None;
            let prog = CompileProgress {
                game_id: game_id.to_string(),
                game_name: game_name.to_string(),
                stage: CompileStage::Warming,
                stage_text: "Replaying Vulkan Fossilize shader cache".into(),
                found: total_archives,
                compiled: 0,
                failed: 0,
                skipped: 0,
                bytes_processed: 0,
                total_bytes: 0,
                current_item: plan.input_archives.first().cloned().unwrap_or_default(),
                percent: None,
                pipelines_per_sec: 0.0,
                elapsed_ms: 0,
                eta_seconds: None,
                verification: None,
            };
            s.active_progress = Some(prog.clone());
            s.queue_current = Some(QueueItemSnapshot {
                id: game_id.to_string(),
                name: game_name.to_string(),
                number: 1,
                stage: CompileStage::Warming,
                stage_text: prog.stage_text.clone(),
                found: total_archives,
                compiled: 0,
                failed: 0,
                skipped: 0,
                bytes_processed: 0,
                current_item: prog.current_item.clone(),
                percent: None,
                pipelines_per_sec: None,
                eta_seconds: None,
                error: None,
            });
            s.rev += 1;
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::Progress(prog));
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        }

        let outcome = run_fossilize_replay_with_scheduler(
            plan,
            limits,
            Duration::from_millis(50),
            Duration::from_secs(600),
            || sample_live_telemetry(&game_dirs),
        );

        let elapsed_ms = started.elapsed().as_millis() as u64;
        let (stage, compiled, failed, bytes, err_msg) = match outcome {
            FossilizeReplayOutcome::Completed {
                archives_replayed,
                output_cache_bytes,
                ..
            } => (
                CompileStage::Done,
                archives_replayed,
                0,
                output_cache_bytes,
                None,
            ),
            FossilizeReplayOutcome::Deferred { action }
            | FossilizeReplayOutcome::Aborted { action, .. } => (
                CompileStage::Stopped,
                0,
                0,
                0,
                Some(format!("Stopped by scheduler: {action:?}")),
            ),
            FossilizeReplayOutcome::TimedOut { .. } => (
                CompileStage::Failed,
                0,
                total_archives,
                0,
                Some("Fossilize replay timed out.".into()),
            ),
            FossilizeReplayOutcome::Failed { reason, .. } => {
                (CompileStage::Failed, 0, total_archives, 0, Some(reason))
            }
        };

        let final_prog = CompileProgress {
            game_id: game_id.to_string(),
            game_name: game_name.to_string(),
            stage,
            stage_text: stage.display_text().into(),
            found: total_archives,
            compiled,
            failed,
            skipped: 0,
            bytes_processed: bytes,
            total_bytes: bytes,
            current_item: plan.pipeline_cache_out.clone(),
            percent: Some(if stage == CompileStage::Done {
                100.0
            } else {
                0.0
            }),
            pipelines_per_sec: if elapsed_ms > 0 {
                (compiled as f64) / (elapsed_ms as f64 / 1000.0)
            } else {
                0.0
            },
            elapsed_ms,
            eta_seconds: Some(0.0),
            verification: None,
        };

        {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            s.compiling = false;
            s.queue_current = None;
            s.active_progress = None;
            let driver_ver = s.gpu.driver_version.clone();
            let rt = s.runtime.entry(game_id.to_string()).or_default();
            rt.compiled_pipelines = compiled;
            rt.failed_pipelines = failed;
            rt.error = err_msg.clone();
            if stage == CompileStage::Done {
                rt.compiled_driver = Some(driver_ver);
            }
            s.queue_finished.push(QueueItemSnapshot {
                id: game_id.to_string(),
                name: game_name.to_string(),
                number: 1,
                stage,
                stage_text: final_prog.stage_text.clone(),
                found: total_archives,
                compiled,
                failed,
                skipped: 0,
                bytes_processed: bytes,
                current_item: final_prog.current_item.clone(),
                percent: final_prog.percent,
                pipelines_per_sec: Some(final_prog.pipelines_per_sec),
                eta_seconds: Some(0.0),
                error: err_msg.clone(),
            });
            s.rev += 1;
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::Progress(final_prog.clone()));
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
            if let Some(msg) = err_msg {
                emit_event(
                    &mut s,
                    EngineEvent::Notice {
                        kind: NoticeKind::Error,
                        title: format!("{game_name} replay failed"),
                        text: msg,
                    },
                );
            }
        }

        Ok(final_prog)
    }

    fn execute_isolated_d3d12_compile(
        &self,
        game_id: &str,
    ) -> Result<CompileProgress, EngineError> {
        let (profile, data_dir, worker_exe_opt, worker_args_cfg, limits, game_dirs) = {
            let s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            let profile = s
                .profiles
                .iter()
                .find(|p| p.id == game_id)
                .cloned()
                .ok_or_else(|| EngineError::GameNotFound {
                    id: game_id.to_string(),
                })?;
            let dirs: Vec<PathBuf> = s
                .profiles
                .iter()
                .map(|p| PathBuf::from(&p.install_dir))
                .collect();
            (
                profile,
                s.config.data_dir.clone(),
                s.config.worker_exe.clone(),
                s.config.worker_args.clone(),
                SchedulerLimits {
                    min_idle_secs: 0,
                    ..s.config.scheduler_limits
                },
                dirs,
            )
        };

        let target_dir = PathBuf::from(&profile.install_dir);
        if let Some(running) = detect_running_game(std::slice::from_ref(&target_dir)) {
            return Err(EngineError::GameRunning { game_id: running });
        }

        let Some((worker_exe, default_args)) = resolve_worker_command(worker_exe_opt.as_deref())
        else {
            return Err(EngineError::NotSupported {
                capability: "isolatedD3d12Worker".into(),
                reason: "Shader compiler worker executable was not found.".into(),
            });
        };
        let worker_args = if worker_args_cfg.is_empty() {
            default_args
        } else {
            worker_args_cfg
        };

        let rec_path = recorded_pso_path(&data_dir, game_id);
        let extracted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            extract_game_shader_jobs(&profile, Some(&rec_path))
        }))
        .map_err(|_| EngineError::Io("parser trapped unexpected fault".into()))?;

        if extracted.jobs.is_empty() {
            let reason = if extracted.notes.is_empty() {
                format!(
                    "No extractable DXBC/DXIL shaders found in {} ({}).",
                    profile.name,
                    profile.engine.display_name()
                )
            } else {
                extracted.notes.join("; ")
            };
            return Err(EngineError::NoShadersAvailable {
                game_id: game_id.to_string(),
                reason,
            });
        }

        self.pause_ctrl.reset();
        let total_jobs = extracted.jobs.len();
        let total_bytes = extracted.bytes_scanned;
        let game_name = profile.name.clone();
        let started = Instant::now();

        {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            s.compiling = true;
            s.paused = false;
            s.pause_reason = None;
            let prog = CompileProgress {
                game_id: game_id.to_string(),
                game_name: game_name.clone(),
                stage: CompileStage::Warming,
                stage_text: format!("Compiling 0 / {total_jobs} pipelines"),
                found: total_jobs,
                compiled: 0,
                failed: 0,
                skipped: 0,
                bytes_processed: total_bytes,
                total_bytes,
                current_item: extracted
                    .jobs
                    .first()
                    .map(|j| j.label.clone())
                    .unwrap_or_default(),
                percent: Some(0.0),
                pipelines_per_sec: 0.0,
                elapsed_ms: 0,
                eta_seconds: None,
                verification: None,
            };
            s.active_progress = Some(prog.clone());
            s.queue_current = Some(QueueItemSnapshot {
                id: game_id.to_string(),
                name: game_name.clone(),
                number: 1,
                stage: CompileStage::Warming,
                stage_text: prog.stage_text.clone(),
                found: total_jobs,
                compiled: 0,
                failed: 0,
                skipped: 0,
                bytes_processed: total_bytes,
                current_item: prog.current_item.clone(),
                percent: Some(0.0),
                pipelines_per_sec: None,
                eta_seconds: None,
                error: None,
            });
            s.rev += 1;
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::Progress(prog));
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
        }

        let stop_watcher = Arc::new(AtomicBool::new(false));
        let stop_w = Arc::clone(&stop_watcher);
        let ctrl_w = self.pause_ctrl.clone();
        let inner_w = Arc::clone(&self.inner);
        let watcher = std::thread::spawn(move || {
            let mut auto_paused = false;
            while !stop_w.load(Ordering::Acquire) {
                let action = evaluate_scheduler(sample_live_telemetry(&game_dirs), limits);
                match action {
                    SchedulerAction::AbortThermal => {
                        ctrl_w.cancel();
                        if let Ok(mut s) = inner_w.lock() {
                            s.paused = false;
                            s.pause_reason = Some(PauseReason::GpuThermal);
                            s.rev += 1;
                            let snap = build_snapshot(&s);
                            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
                        }
                        break;
                    }
                    SchedulerAction::PauseGameRunning
                    | SchedulerAction::PauseThermal
                    | SchedulerAction::PauseBattery
                    | SchedulerAction::PauseUserActive => {
                        if let Some(reason) = action.to_pause_reason()
                            && !ctrl_w.is_paused()
                        {
                            auto_paused = true;
                            ctrl_w.pause(reason);
                            if let Ok(mut s) = inner_w.lock() {
                                s.paused = true;
                                s.pause_reason = Some(reason);
                                s.rev += 1;
                                let snap = build_snapshot(&s);
                                emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
                            }
                        }
                    }
                    SchedulerAction::Run => {
                        if auto_paused
                            && !matches!(
                                ctrl_w.pause_reason(),
                                Some(PauseReason::UserPaused | PauseReason::PeerYield)
                            )
                        {
                            auto_paused = false;
                            ctrl_w.resume();
                            if let Ok(mut s) = inner_w.lock() {
                                s.paused = false;
                                s.pause_reason = None;
                                s.rev += 1;
                                let snap = build_snapshot(&s);
                                emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        });

        let lib_out = pipeline_library_path(&data_dir, game_id);
        let stage_slot = blake3::hash(game_id.as_bytes()).to_hex()[..16].to_string();
        let spec = WorkerLaunchSpec {
            worker_exe,
            worker_args,
            stage_root: data_dir.join("stage").join(stage_slot),
            stage_exe_name: profile.exe.clone(),
            mode: WorkerMode::CompileAndSaveLibrary,
            threads: limits.max_threads.max(1),
            out_library_path: Some(lib_out),
            per_item_timeout: Duration::from_secs(20),
            max_restarts: 8,
        };

        let cache_before = snapshot_default_driver_cache();
        let labels: Vec<String> = extracted.jobs.iter().map(|j| j.label.clone()).collect();
        let report_res = run_isolated_batch(
            &spec,
            &extracted.jobs,
            &self.pause_ctrl,
            |item, compiled, failed| {
                let done = compiled + failed;
                let elapsed_s = started.elapsed().as_secs_f64().max(0.001);
                let pps = done as f64 / elapsed_s;
                let pct = ((done as f64 / total_jobs.max(1) as f64) * 100.0).clamp(0.0, 100.0);
                let remaining = total_jobs.saturating_sub(done);
                let eta = if pps > 0.05 && remaining > 0 {
                    Some(remaining as f64 / pps)
                } else {
                    None
                };
                let current_item = labels.get(item.index as usize).cloned().unwrap_or_default();
                let prog = CompileProgress {
                    game_id: game_id.to_string(),
                    game_name: game_name.clone(),
                    stage: CompileStage::Warming,
                    stage_text: format!("Compiling {done} / {total_jobs} pipelines"),
                    found: total_jobs,
                    compiled,
                    failed,
                    skipped: 0,
                    bytes_processed: total_bytes,
                    total_bytes,
                    current_item: current_item.clone(),
                    percent: Some(pct),
                    pipelines_per_sec: pps,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    eta_seconds: eta,
                    verification: None,
                };
                if let Ok(mut s) = self.inner.lock() {
                    s.active_progress = Some(prog.clone());
                    if let Some(ref mut cur) = s.queue_current {
                        cur.compiled = compiled;
                        cur.failed = failed;
                        cur.percent = Some(pct);
                        cur.pipelines_per_sec = Some(pps);
                        cur.eta_seconds = eta;
                        cur.current_item = current_item;
                        cur.stage_text = prog.stage_text.clone();
                    }
                    emit_event(&mut s, EngineEvent::Progress(prog));
                }
            },
        );

        stop_watcher.store(true, Ordering::Release);
        let _ = watcher.join();

        let cache_after = snapshot_default_driver_cache();
        let cache_delta_bytes = cache_after.total_bytes as i64 - cache_before.total_bytes as i64;
        let cache_delta_files = cache_after.total_files as i64 - cache_before.total_files as i64;

        let report = match report_res {
            Ok(r) => r,
            Err(e) => {
                if let Ok(mut s) = self.inner.lock() {
                    s.compiling = false;
                    s.paused = false;
                    s.pause_reason = None;
                    s.active_progress = None;
                    if let Some(mut cur) = s.queue_current.take() {
                        cur.stage = CompileStage::Failed;
                        cur.stage_text = "Failed".into();
                        cur.error = Some(e.clone());
                        s.queue_finished.push(cur);
                    }
                    let rt = s.runtime.entry(game_id.to_string()).or_default();
                    rt.error = Some(e.clone());
                    s.rev += 1;
                    let snap = build_snapshot(&s);
                    emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
                }
                return Err(EngineError::WorkerFailed(e));
            }
        };

        let elapsed_ms = started.elapsed().as_millis() as u64;
        let stage = if report.cancelled {
            CompileStage::Stopped
        } else if report.compiled > 0 {
            CompileStage::Done
        } else {
            CompileStage::Failed
        };
        let stage_text = match stage {
            CompileStage::Done => format!(
                "Compiled {} pipeline(s) ({} failed)",
                report.compiled, report.failed
            ),
            CompileStage::Stopped => "Stopped".into(),
            _ => "All pipelines failed to compile".into(),
        };
        let pps = if elapsed_ms > 0 {
            (report.compiled + report.failed) as f64 / (elapsed_ms as f64 / 1000.0)
        } else {
            0.0
        };
        let final_prog = CompileProgress {
            game_id: game_id.to_string(),
            game_name: game_name.clone(),
            stage,
            stage_text: stage_text.clone(),
            found: total_jobs,
            compiled: report.compiled,
            failed: report.failed,
            skipped: report.crash_culprits.len(),
            bytes_processed: total_bytes,
            total_bytes,
            current_item: String::new(),
            percent: Some(if stage == CompileStage::Done {
                100.0
            } else {
                ((report.compiled + report.failed) as f64 / total_jobs.max(1) as f64) * 100.0
            }),
            pipelines_per_sec: pps,
            elapsed_ms,
            eta_seconds: Some(0.0),
            verification: None,
        };

        {
            let mut s = self
                .inner
                .lock()
                .map_err(|_| EngineError::Io("lock poisoned".into()))?;
            s.compiling = false;
            s.paused = false;
            s.pause_reason = None;
            s.active_progress = None;
            let drv = s.gpu.driver_version.clone();
            let rt = s.runtime.entry(game_id.to_string()).or_default();
            rt.compiled_pipelines = report.compiled;
            rt.failed_pipelines = report.failed;
            rt.skipped_pipelines = report.crash_culprits.len();
            rt.cold_timings_us.clear();
            for t in &report.timings {
                if t.ok {
                    rt.cold_timings_us.insert(t.index, t.elapsed_us);
                }
            }
            rt.last_cache_delta_bytes = cache_delta_bytes;
            rt.last_cache_delta_files = cache_delta_files;
            if stage == CompileStage::Done && report.compiled > 0 {
                rt.compiled_driver = Some(drv);
                rt.error = None;
            } else if stage == CompileStage::Failed {
                rt.error = Some(stage_text.clone());
            }
            if let Some(mut cur) = s.queue_current.take() {
                cur.stage = stage;
                cur.stage_text = stage_text.clone();
                cur.compiled = report.compiled;
                cur.failed = report.failed;
                cur.skipped = report.crash_culprits.len();
                cur.percent = final_prog.percent;
                cur.pipelines_per_sec = Some(pps);
                cur.eta_seconds = Some(0.0);
                s.queue_finished.push(cur);
            }
            s.rev += 1;
            let snap = build_snapshot(&s);
            emit_event(&mut s, EngineEvent::Progress(final_prog.clone()));
            emit_event(&mut s, EngineEvent::SnapshotChanged(Box::new(snap)));
            if stage == CompileStage::Done {
                emit_event(
                    &mut s,
                    EngineEvent::Notice {
                        kind: NoticeKind::Info,
                        title: format!("{game_name} shaders ready"),
                        text: stage_text,
                    },
                );
            }
        }

        Ok(final_prog)
    }
}

fn scan_discovered_games(games: &[DiscoveredGame]) -> Vec<GameShaderProfile> {
    let mut seen_dirs = HashSet::new();
    let mut unique = Vec::new();
    for g in games {
        if seen_dirs.insert(normalize_dir_key(&g.install_dir)) {
            unique.push(g);
        }
    }
    let mut out = Vec::with_capacity(unique.len());
    for g in unique {
        out.push(scan_game_directory_full(
            &g.id,
            &g.name,
            &g.store,
            &g.install_dir,
            g.exe.as_deref(),
            g.host_anti_cheat_class,
            g.host_no_recorder,
            g.steam_shadercache_dir.as_deref(),
        ));
    }
    out
}

fn emit_event(state: &mut EngineState, event: EngineEvent) {
    state
        .subscribers
        .retain(|tx| tx.send(event.clone()).is_ok());
}

fn compute_capabilities(state: &EngineState) -> Capabilities {
    let fossilize_available = detect_default_steam_root().is_some();
    let worker_available =
        crate::worker::resolve_worker_command(state.config.worker_exe.as_deref()).is_some();
    let recorder_available = state
        .config
        .recorder_dll_path
        .as_ref()
        .is_some_and(|p| p.is_file())
        || discover_default_recorder_dll().is_some();
    let operations = state
        .capabilities_override
        .clone()
        .unwrap_or(OperationCapabilities {
            discover_games: true,
            driver_cache_inventory: true,
            driver_cache_clean_old: true,
            nvidia_cache_limit: state.gpu.vendor == "nvidia" && state.nvidia_cache_limit.available,
            windows_cleanup_guard: false,
            asd_probe: true,
            asd_cloud_download: false,
            isolated_d3d12_worker: worker_available,
            before_first_play_ue: true,
            before_first_play_dx_standalone: true,
            before_first_play_fossilize: fossilize_available,
            verify_driver_cache: worker_available,
            d3d12_recorder: recorder_available,
            before_after_benchmark: false,
            community_sharing: false,
        });

    let engines = EngineFamily::ALL
        .iter()
        .map(|&engine| match engine {
            EngineFamily::Unreal5 | EngineFamily::Unreal4 => EngineFamilyCapability {
                engine,
                detect_from_files: true,
                parse_shader_archives: operations.before_first_play_ue,
                before_first_play_compile: operations.before_first_play_ue
                    && operations.isolated_d3d12_worker,
                recorded_compile: operations.d3d12_recorder && operations.isolated_d3d12_worker,
                verify_cache: operations.verify_driver_cache,
                notes: if operations.before_first_play_ue {
                    "Parses UE shader archives and pipeline caches read-only and compiles in an isolated D3D12 worker."
                        .into()
                } else {
                    "Engine detected from validated pak/utoc headers; archive compiler pending."
                        .into()
                },
            },
            EngineFamily::SteamFossilize => EngineFamilyCapability {
                engine,
                detect_from_files: true,
                parse_shader_archives: true,
                before_first_play_compile: operations.before_first_play_fossilize,
                recorded_compile: false,
                verify_cache: false,
                notes: if operations.before_first_play_fossilize {
                    "Validates .foz archives and replays via Steam fossilize-replay under scheduler guard."
                        .into()
                } else {
                    "Validates .foz archives; Steam fossilize-replay binary not found on this PC."
                        .into()
                },
            },
            EngineFamily::GenericDx => EngineFamilyCapability {
                engine,
                detect_from_files: true,
                parse_shader_archives: operations.before_first_play_dx_standalone,
                before_first_play_compile: operations.before_first_play_dx_standalone
                    && operations.isolated_d3d12_worker,
                recorded_compile: operations.d3d12_recorder && operations.isolated_d3d12_worker,
                verify_cache: operations.verify_driver_cache,
                notes: "Detects standalone DXBC/DXIL/CSO shader files read-only.".into(),
            },
            other => EngineFamilyCapability {
                engine: other,
                detect_from_files: true,
                parse_shader_archives: false,
                before_first_play_compile: false,
                recorded_compile: operations.d3d12_recorder && operations.isolated_d3d12_worker,
                verify_cache: false,
                notes: "Detected from game files; before-first-play parser not supported yet."
                    .into(),
            },
        })
        .collect();

    let ue_compile = operations.before_first_play_ue && operations.isolated_d3d12_worker;
    let dx_compile = operations.before_first_play_dx_standalone && operations.isolated_d3d12_worker;
    let mut families = BTreeMap::new();
    families.insert(
        "unreal".to_string(),
        FamilyJobCapability {
            find: true,
            compile: ue_compile,
            verify: operations.verify_driver_cache,
            record: operations.d3d12_recorder,
        },
    );
    families.insert(
        "dx".to_string(),
        FamilyJobCapability {
            find: true,
            compile: dx_compile,
            verify: operations.verify_driver_cache,
            record: operations.d3d12_recorder,
        },
    );
    families.insert(
        "vulkan".to_string(),
        FamilyJobCapability {
            find: true,
            compile: operations.before_first_play_fossilize,
            verify: false,
            record: false,
        },
    );
    for key in ["unity", "source2", "frostbite", "idtech", "godot"] {
        families.insert(
            key.to_string(),
            FamilyJobCapability {
                find: true,
                compile: false,
                verify: false,
                record: operations.d3d12_recorder,
            },
        );
    }
    families.insert(
        "cod".to_string(),
        FamilyJobCapability {
            find: true,
            compile: false,
            verify: false,
            record: false,
        },
    );

    let driver_cache = DriverCacheCapabilities {
        inventory: operations.driver_cache_inventory,
        clean_old: operations.driver_cache_clean_old,
        nvidia_limit: operations.nvidia_cache_limit,
        cleanup_guard: operations.windows_cleanup_guard,
    };
    let scheduling = SchedulingCapabilities {
        pause: true,
        resume: true,
        stop: true,
        busy: true,
        yield_control: true,
    };
    let verification = VerificationCapabilities {
        fresh_process: operations.verify_driver_cache,
        pipeline_library: operations.verify_driver_cache,
        stop: true,
    };
    let asd = AsdCapabilities {
        probe: operations.asd_probe,
        cloud_download: operations.asd_cloud_download,
        undo: false,
    };
    let recorder = RecorderCapabilities {
        available: operations.d3d12_recorder,
        opt_in_clean_only: true,
        session_cleanup: true,
        auto: false,
    };

    Capabilities {
        families,
        driver_cache,
        scheduling,
        verification,
        asd,
        recorder,
        operations,
        engines,
    }
}

fn build_busy_state(state: &EngineState) -> BusyState {
    let compiling = state.compiling && !state.paused;
    let active_game_id = if compiling {
        state.queue_current.as_ref().map(|c| c.id.clone())
    } else {
        state.verifying_game_id.clone()
    };
    let busy = compiling || state.scanning || state.verifying_game_id.is_some();
    BusyState {
        busy,
        compiling,
        scanning: state.scanning,
        verifying: state.verifying_game_id.is_some(),
        yielded: state.yielded,
        yield_reason: state.yield_reason.clone(),
        active_game_id,
    }
}

fn build_compile_plan(state: &EngineState, profile: &GameShaderProfile) -> CompilePlan {
    let caps = compute_capabilities(state);
    let mut sources = Vec::new();

    if caps.operations.before_first_play_fossilize {
        for foz in profile.fossilize_archives.iter().filter(|a| a.valid) {
            sources.push(CompileSourceItem {
                kind: CompileSourceKind::SteamFossilize,
                path: foz.path.clone(),
                pipelines: foz.entry_count.max((foz.file_bytes / 4096).max(1) as usize),
                bytes: foz.file_bytes,
                note: format!("Fossilize v{} archive", foz.format_version),
            });
        }
    }

    if caps.operations.before_first_play_ue {
        for art in &profile.precache_artifacts {
            let kind = match art.kind {
                PrecacheKind::UeShaderBytecode => Some(CompileSourceKind::UeShaderLibrary),
                PrecacheKind::UePipelineCache => Some(CompileSourceKind::UePipelineCache),
                PrecacheKind::UePak | PrecacheKind::UeIoStore => {
                    Some(CompileSourceKind::UeShaderLibrary)
                }
                _ => None,
            };
            if let Some(k) = kind {
                sources.push(CompileSourceItem {
                    kind: k,
                    path: art.path.clone(),
                    pipelines: 0,
                    bytes: art.bytes,
                    note: format!("{:?}", art.kind),
                });
            }
        }
    }

    if caps.operations.before_first_play_dx_standalone {
        for art in &profile.precache_artifacts {
            if art.kind == PrecacheKind::StandaloneDxBytecode {
                sources.push(CompileSourceItem {
                    kind: CompileSourceKind::StandaloneDxBytecode,
                    path: art.path.clone(),
                    pipelines: 1,
                    bytes: art.bytes,
                    note: "Standalone DXBC/DXIL shader".into(),
                });
            }
        }
    }

    let rec_path = recorded_pso_path(&state.config.data_dir, &profile.id);
    if caps.operations.isolated_d3d12_worker
        && rec_path.is_file()
        && let Ok(recs) = read_pso_records(&rec_path)
        && !recs.is_empty()
    {
        let bytes = fs::metadata(&rec_path).map(|m| m.len()).unwrap_or(0);
        sources.push(CompileSourceItem {
            kind: CompileSourceKind::RecordedD3d12,
            path: rec_path.display().to_string(),
            pipelines: recs.len(),
            bytes,
            note: "Recorded D3D12 pipelines".into(),
        });
    }

    let total_pipelines: usize = sources.iter().map(|s| s.pipelines).sum();
    let total_bytes: u64 = sources.iter().map(|s| s.bytes).sum();
    let can_compile = !sources.is_empty();
    let reason = if can_compile {
        format!("{} shader source(s) ready to precompile.", sources.len())
    } else if profile.pak_count > 0 || profile.utoc_count > 0 {
        format!(
            "{} archives detected, but before-first-play compiler is not wired yet.",
            profile.engine.display_name()
        )
    } else {
        format!(
            "No supported shader archives found for {} ({}).",
            profile.name,
            profile.engine.display_name()
        )
    };

    CompilePlan {
        game_id: profile.id.clone(),
        game_name: profile.name.clone(),
        engine: profile.engine,
        sources,
        total_pipelines,
        total_bytes,
        can_compile,
        reason,
    }
}

fn build_snapshot(state: &EngineState) -> Snapshot {
    let caps = compute_capabilities(state);
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let threads = state.config.scheduler_limits.max_threads;
    let status = if state.scanning {
        EngineStatus::Scanning
    } else if state.compiling {
        if state.paused {
            EngineStatus::Paused
        } else {
            EngineStatus::Compiling
        }
    } else if state.verifying_game_id.is_some() {
        EngineStatus::Verifying
    } else {
        EngineStatus::Idle
    };

    let old_driver_bytes = state.old_driver_bytes;

    let mut ready_count = 0usize;
    let mut games = Vec::with_capacity(state.profiles.len());
    for p in &state.profiles {
        let plan = build_compile_plan(state, p);
        let rt = state.runtime.get(&p.id);
        let rec_path = recorded_pso_path(&state.config.data_dir, &p.id);
        let recorded_pso_count = if rec_path.is_file() {
            read_pso_records(&rec_path).map(|v| v.len()).unwrap_or(0)
        } else {
            0
        };
        let lib_path = pipeline_library_path(&state.config.data_dir, &p.id);
        let has_valid_lib = read_pipeline_library_if_compatible(
            &lib_path,
            state.gpu.vendor_id,
            state.gpu.device_id,
            &state.gpu.driver_version,
        )
        .ok()
        .flatten()
        .is_some();

        let compiling_now = state
            .queue_current
            .as_ref()
            .is_some_and(|c| c.id == p.id && state.compiling);
        let queued = compiling_now || state.queue_waiting.iter().any(|id| id == &p.id);
        let percent = if compiling_now {
            state.active_progress.as_ref().and_then(|ap| ap.percent)
        } else {
            None
        };

        let compiled_for_current_driver = has_valid_lib
            || rt
                .and_then(|r| r.compiled_driver.as_deref())
                .is_some_and(|d| d == state.gpu.driver_version);
        let stale_driver = rt
            .and_then(|r| r.compiled_driver.as_deref())
            .is_some_and(|d| d != state.gpu.driver_version);

        let (game_status, status_text, status_reason) = if compiled_for_current_driver {
            (
                GameStatus::Warmed,
                "Warmed".to_string(),
                format!("Compiled for driver {}", state.gpu.driver_version),
            )
        } else if stale_driver && plan.can_compile {
            (
                GameStatus::Stale,
                "Needs rebuilding".to_string(),
                format!(
                    "Driver updated to {}; shader cache needs rebuilding.",
                    state.gpu.driver_version
                ),
            )
        } else if plan.can_compile {
            (
                GameStatus::Ready,
                "Ready to compile".to_string(),
                plan.reason.clone(),
            )
        } else if matches!(
            p.anti_cheat.class,
            AntiCheatClass::CompetitivePvpOnline | AntiCheatClass::Unknown
        ) {
            (
                GameStatus::Managed,
                "Not supported yet".to_string(),
                plan.reason.clone(),
            )
        } else {
            (
                GameStatus::Unsupported,
                "Not supported yet".to_string(),
                plan.reason.clone(),
            )
        };

        if plan.can_compile && !matches!(game_status, GameStatus::Warmed) {
            ready_count += 1;
        }

        let recorder_refusal = p.anti_cheat.recorder_refusal();
        let can_record = caps.operations.d3d12_recorder && recorder_refusal.is_none();
        let recorder_installed = is_recorder_deployed(Path::new(&p.install_dir));

        games.push(GameRecord {
            id: p.id.clone(),
            name: p.name.clone(),
            store: p.store.clone(),
            install_dir: p.install_dir.clone(),
            exe: p.exe.clone(),
            engine: p.engine,
            anti_cheat: p.anti_cheat.clone(),
            status: game_status,
            status_text,
            status_reason,
            can_compile: plan.can_compile,
            can_record,
            recorder_refusal,
            recorder_installed,
            recorded_pso_count,
            pak_count: p.pak_count,
            utoc_count: p.utoc_count,
            shader_artifacts: p.precache_artifacts.clone(),
            fossilize_archives: p.fossilize_archives.clone(),
            estimated_pipelines: p.estimated_pipelines,
            compiled_pipelines: rt.map(|r| r.compiled_pipelines).unwrap_or(0),
            failed_pipelines: rt.map(|r| r.failed_pipelines).unwrap_or(0),
            skipped_pipelines: rt.map(|r| r.skipped_pipelines).unwrap_or(0),
            compiled_driver: rt.and_then(|r| r.compiled_driver.clone()),
            last_verification: rt.and_then(|r| r.last_verification.clone()),
            queued,
            compiling: compiling_now,
            percent,
            error: rt.and_then(|r| r.error.clone()),
            scan_us: p.scan_us,
        });
    }

    let waiting: Vec<QueueItemSnapshot> = state
        .queue_waiting
        .iter()
        .enumerate()
        .map(|(idx, id)| {
            let name = state
                .profiles
                .iter()
                .find(|p| p.id == *id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| id.clone());
            QueueItemSnapshot {
                id: id.clone(),
                name,
                number: idx + if state.queue_current.is_some() { 2 } else { 1 },
                stage: CompileStage::Waiting,
                stage_text: "Queued".into(),
                found: 0,
                compiled: 0,
                failed: 0,
                skipped: 0,
                bytes_processed: 0,
                current_item: String::new(),
                percent: None,
                pipelines_per_sec: None,
                eta_seconds: None,
                error: None,
            }
        })
        .collect();

    let queue = QueueSnapshot {
        running: state.compiling,
        compiling: state.compiling && !state.paused,
        paused: state.paused,
        pause_reason: state.pause_reason,
        can_start: !state.compiling && !state.yielded && (!waiting.is_empty() || ready_count > 0),
        can_clear: !waiting.is_empty() || !state.queue_finished.is_empty(),
        current: state.queue_current.clone(),
        waiting,
        finished: state.queue_finished.clone(),
    };

    let policy = PolicySummary {
        active: !state.config.safe_mode,
        threads,
        processor_count: cores,
        pause_gpu_temp_c: state.config.scheduler_limits.pause_gpu_temp_c,
        abort_gpu_temp_c: state.config.scheduler_limits.abort_gpu_temp_c,
        summary:
            "Clean-room MIT Rust engine. Pauses within 50 ms on input, game launch, or GPU >78 C."
                .into(),
        lines: vec![
            format!(
                "Compiles with {threads} of {cores} CPU threads at below-normal priority in an isolated worker"
            ),
            "Zero GPL dependencies, zero network requests, read-only game archive scanning".into(),
        ],
    };

    Snapshot {
        rev: state.rev,
        status,
        scanning: state.scanning,
        compiling: state.compiling && !state.paused,
        paused: state.paused,
        pause_reason: state.pause_reason,
        busy: build_busy_state(state),
        verifying_game_id: state.verifying_game_id.clone(),
        gpu: state.gpu.clone(),
        driver_change: state.driver_change.clone(),
        cache_inventory: state.inventory.clone(),
        nvidia_cache_limit: state.nvidia_cache_limit.clone(),
        asd_status: state.asd_status.clone(),
        capabilities: caps,
        games,
        queue,
        active_progress: state.active_progress.clone(),
        policy,
        recorder_auto: state.recorder_auto,
        old_driver_bytes,
        ready_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "exo-engine-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&p);
        p
    }

    #[test]
    fn startup_to_first_snapshot_is_under_50ms() {
        let dir = temp_dir("startup");
        let mut cfg = EngineConfig::new(dir.clone(), true);
        cfg.defer_initial_cache_scan = true;
        let t0 = Instant::now();
        let engine = Engine::new(cfg);
        let snap = engine.snapshot();
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(snap.status, EngineStatus::Idle);
        assert!(!snap.compiling);
        assert!(snap.capabilities.operations.discover_games);
        assert!(snap.capabilities.operations.driver_cache_inventory);
        assert!(!snap.capabilities.operations.windows_cleanup_guard);
        assert!(
            elapsed_ms < 50.0,
            "startup to first snapshot took {elapsed_ms:.2} ms (limit 50 ms)"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_operations_return_explicit_not_supported_error() {
        let dir = temp_dir("honest");
        let game_dir = dir.join("SampleGame");
        fs::create_dir_all(&game_dir).unwrap();
        let mut cfg = EngineConfig::new(dir.join("data"), false);
        cfg.defer_initial_cache_scan = true;
        cfg.per_driver_roots_override = Some(Vec::new());
        let engine = Engine::new(cfg);

        engine
            .sync_library(
                vec![HostGameInput {
                    id: "steam:1343240".into(),
                    name: "Sample".into(),
                    install_dir: Some(game_dir.display().to_string()),
                    exe: None,
                    store: Some("Steam".into()),
                    anti_cheat_class: Some(AntiCheatClass::OfflineAntiCheat),
                    no_recorder: false,
                }],
                false,
            )
            .unwrap();

        assert!(matches!(
            engine.set_windows_cleanup_guard(true),
            Err(EngineError::NotSupported { .. })
        ));
        assert!(matches!(
            engine.verify_game("steam:1343240"),
            Err(EngineError::NotSupported { .. } | EngineError::NoShadersAvailable { .. })
        ));
        assert!(matches!(
            engine.compile_game("steam:1343240"),
            Err(EngineError::NotSupported { .. })
        ));
        assert!(!engine.snapshot().compiling);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refused_anticheat_game_can_never_reach_recorder() {
        let dir = temp_dir("ac-gate");
        let eac_dir = dir.join("EacGame");
        let riot_dir = dir.join("Riot Games").join("VALORANT");
        fs::create_dir_all(eac_dir.join("EasyAntiCheat")).unwrap();
        fs::create_dir_all(&riot_dir).unwrap();
        let fake_dll = dir.join("exo_d3d12_recorder.dll");
        fs::write(&fake_dll, b"FAKE_DLL").unwrap();

        let mut cfg = EngineConfig::new(dir.join("data"), false);
        cfg.defer_initial_cache_scan = true;
        cfg.recorder_dll_path = Some(fake_dll);
        let engine = Engine::new(cfg);

        engine
            .sync_library(
                vec![
                    HostGameInput {
                        id: "steam:9001".into(),
                        name: "EacTitle".into(),
                        install_dir: Some(eac_dir.display().to_string()),
                        exe: None,
                        store: Some("Steam".into()),
                        anti_cheat_class: Some(AntiCheatClass::OfflineAntiCheat),
                        no_recorder: false,
                    },
                    HostGameInput {
                        id: "riot:val".into(),
                        name: "VALORANT".into(),
                        install_dir: Some(riot_dir.display().to_string()),
                        exe: None,
                        store: Some("Riot Client".into()),
                        anti_cheat_class: Some(AntiCheatClass::OfflineAntiCheat),
                        no_recorder: false,
                    },
                ],
                false,
            )
            .unwrap();

        let full = RecorderConsent {
            host_clean: true,
            player_consented: true,
            exo_started_session: true,
        };
        for id in ["steam:9001", "riot:val"] {
            let err = engine
                .set_recorder(id, true, full, Some(false))
                .unwrap_err();
            assert!(matches!(err, EngineError::AntiCheatRefused { .. }));
        }
        assert!(!is_recorder_deployed(&eac_dir));
        assert!(!is_recorder_deployed(&riot_dir));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hybrid_capabilities_and_unsupported_verify_are_exact() {
        let dir = temp_dir("hybrid-caps");
        let unity_dir = dir.join("UnityGame");
        let unity_data = unity_dir.join("Demo_Data");
        fs::create_dir_all(&unity_data).unwrap();
        fs::write(unity_dir.join("UnityPlayer.dll"), b"MZ\x00\x00").unwrap();
        fs::write(unity_data.join("globalgamemanagers"), b"UNITY").unwrap();

        let mut cfg = EngineConfig::new(dir.join("data"), false);
        cfg.defer_initial_cache_scan = true;
        cfg.per_driver_roots_override = Some(Vec::new());
        let engine = Engine::new(cfg);

        let caps = engine.capabilities();
        assert!(caps.families["unreal"].find);
        assert!(caps.families["unity"].find);
        assert!(!caps.families["unity"].compile);
        assert!(!caps.families["unity"].verify);
        assert!(!caps.families["source2"].compile);
        assert!(!caps.families["source2"].verify);
        assert!(!caps.families["cod"].record);
        assert!(caps.driver_cache.inventory);
        assert!(caps.driver_cache.clean_old);
        assert!(!caps.driver_cache.cleanup_guard);
        assert!(caps.scheduling.busy);
        assert!(caps.scheduling.yield_control);
        assert!(!caps.asd.cloud_download);
        assert!(!caps.recorder.auto);

        engine
            .sync_library(
                vec![HostGameInput {
                    id: "host:unity-1".into(),
                    name: "Unity Title".into(),
                    install_dir: Some(unity_dir.display().to_string()),
                    exe: None,
                    store: Some("Steam".into()),
                    anti_cheat_class: Some(AntiCheatClass::OfflineAntiCheat),
                    no_recorder: false,
                }],
                false,
            )
            .unwrap();

        let snap = engine.snapshot();
        assert_eq!(snap.games.len(), 1);
        assert_eq!(snap.games[0].id, "host:unity-1");
        assert_eq!(snap.games[0].engine, EngineFamily::Unity);

        assert!(matches!(
            engine.compile_game("host:unity-1"),
            Err(EngineError::NotSupported { .. })
        ));
        assert!(matches!(
            engine.verify_game("host:unity-1"),
            Err(EngineError::NotSupported { .. })
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn yield_prevents_concurrent_compile_and_completes_quickly() {
        let dir = temp_dir("yield-ctrl");
        let game_dir = dir.join("SampleGame");
        fs::create_dir_all(&game_dir).unwrap();
        let mut cfg = EngineConfig::new(dir.join("data"), false);
        cfg.defer_initial_cache_scan = true;
        cfg.per_driver_roots_override = Some(Vec::new());
        let engine = Engine::new(cfg);
        engine
            .sync_library(
                vec![HostGameInput {
                    id: "host:sample-1".into(),
                    name: "Sample".into(),
                    install_dir: Some(game_dir.display().to_string()),
                    exe: None,
                    store: Some("Steam".into()),
                    anti_cheat_class: None,
                    no_recorder: false,
                }],
                false,
            )
            .unwrap();

        assert!(!engine.busy_state().busy);
        assert!(!engine.busy_state().yielded);

        let t0 = Instant::now();
        let yielded = engine
            .yield_to_peer(true, Some("fork compiling".into()))
            .unwrap();
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(elapsed_ms < 50.0, "yield took {elapsed_ms:.2} ms");
        assert!(yielded.yielded);
        assert!(!yielded.busy);
        assert_eq!(yielded.yield_reason.as_deref(), Some("fork compiling"));

        assert!(matches!(
            engine.compile_game("host:sample-1"),
            Err(EngineError::InvalidArgument(_))
        ));
        assert!(matches!(
            engine.verify_game("host:sample-1"),
            Err(EngineError::InvalidArgument(_))
        ));
        assert!(matches!(
            engine.queue_start(),
            Err(EngineError::InvalidArgument(_))
        ));

        let resumed = engine.clear_yield().unwrap();
        assert!(!resumed.yielded);
        assert!(!resumed.busy);
        let _ = fs::remove_dir_all(&dir);
    }
}
