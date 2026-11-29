use crate::driver_cache::format_bytes;
use crate::engine::Engine;
use crate::nvidia_drs::cache_size_choices;
use crate::policy::RecorderConsent;
use crate::types::{EngineConfig, HostGameInput, Snapshot};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

#[derive(Clone)]
pub struct ServiceState {
    pub engine: Engine,
    ui_visible: Arc<AtomicBool>,
    exit_when_idle_secs: Arc<AtomicU64>,
}

impl ServiceState {
    pub fn new(data_dir: PathBuf, safe: bool) -> Self {
        let mut cfg = EngineConfig::new(data_dir, safe);
        cfg.defer_initial_cache_scan = true;
        Self {
            engine: Engine::new(cfg),
            ui_visible: Arc::new(AtomicBool::new(true)),
            exit_when_idle_secs: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn with_engine(engine: Engine) -> Self {
        Self {
            engine,
            ui_visible: Arc::new(AtomicBool::new(true)),
            exit_when_idle_secs: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn is_ui_visible(&self) -> bool {
        self.ui_visible.load(Ordering::Acquire)
    }

    pub fn idle_expired(&self) -> bool {
        let secs = self.exit_when_idle_secs.load(Ordering::Acquire);
        if secs == 0 {
            return false;
        }
        !self.engine.has_pending_work()
            && self.engine.last_activity_elapsed() >= Duration::from_secs(secs.max(5))
    }

    pub fn snapshot_json(&self, at_rest: bool) -> Value {
        snapshot_to_json(&self.engine.snapshot(), at_rest)
    }

    pub fn write_at_rest_snapshot(&self) {
        let snap = self.snapshot_json(true);
        self.engine.write_at_rest_snapshot(&snap);
    }

    pub fn handle_method(&self, method: &str, params: Option<&Value>) -> Result<Value, String> {
        self.engine.touch();
        match method {
            "snapshot" => Ok(self.snapshot_json(false)),
            "capabilities" => Ok(json!(self.engine.capabilities())),
            "busy" => Ok(json!(self.engine.busy_state())),
            "yield" => {
                let active = params
                    .and_then(|p| p.get("active"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let stop = params
                    .and_then(|p| p.get("stop"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let reason = params
                    .and_then(|p| p.get("reason"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let busy = if active {
                    self.engine
                        .yield_to_peer(stop, reason)
                        .map_err(|e| e.to_string())?
                } else {
                    self.engine.clear_yield().map_err(|e| e.to_string())?
                };
                Ok(json!({
                    "ok": true,
                    "busy": busy,
                }))
            }
            "ui.visible" => {
                if let Some(v) = params
                    .and_then(|p| p.get("visible"))
                    .and_then(Value::as_bool)
                {
                    self.ui_visible.store(v, Ordering::Release);
                }
                Ok(json!({ "ok": true }))
            }
            "exitWhenIdle" => {
                let secs = params
                    .and_then(|p| p.get("seconds"))
                    .and_then(Value::as_u64)
                    .unwrap_or(15);
                let clamped = if secs == 0 { 0 } else { secs.clamp(5, 3600) };
                self.exit_when_idle_secs.store(clamped, Ordering::Release);
                Ok(json!({ "ok": true }))
            }
            "exo.library" => {
                let arr = params
                    .and_then(|p| p.get("games"))
                    .and_then(Value::as_array)
                    .ok_or_else(|| "missing games array".to_string())?;
                let mut parsed = Vec::with_capacity(arr.len());
                for item in arr {
                    if let Ok(g) = serde_json::from_value::<HostGameInput>(item.clone()) {
                        parsed.push(g);
                    }
                }
                let report = self
                    .engine
                    .sync_library(parsed, false)
                    .map_err(|e| e.to_string())?;
                Ok(json!({
                    "ok": true,
                    "changed": report.changed,
                    "games": report.accepted,
                    "refused": report.refused,
                }))
            }
            "scan" => {
                let games = self.engine.discover().map_err(|e| e.to_string())?;
                let snap = self.engine.snapshot();
                Ok(json!({
                    "ok": true,
                    "games": games.len(),
                    "files": snap.cache_inventory.total_files,
                    "bytes": snap.cache_inventory.total_bytes,
                    "scanUs": snap.cache_inventory.scan_us,
                }))
            }
            "queue.add" => {
                let mut ids = Vec::new();
                if let Some(arr) = params.and_then(|p| p.get("ids")).and_then(Value::as_array) {
                    for id in arr.iter().filter_map(Value::as_str) {
                        ids.push(id.to_string());
                    }
                } else if let Some(id) = params.and_then(|p| p.get("id")).and_then(Value::as_str) {
                    ids.push(id.to_string());
                } else {
                    return Err("missing id or ids".into());
                }
                self.engine.queue_add(&ids).map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "queue.move" => {
                let id = params
                    .and_then(|p| p.get("id"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "missing id".to_string())?;
                let index = params
                    .and_then(|p| p.get("index"))
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "missing index".to_string())?
                    as usize;
                self.engine
                    .queue_move(id, index)
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "queue.remove" => {
                let id = params
                    .and_then(|p| p.get("id"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "missing id".to_string())?;
                self.engine.queue_remove(id).map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "queue.start" => {
                let results = self.engine.queue_start().map_err(|e| e.to_string())?;
                Ok(json!({
                    "ok": true,
                    "results": results,
                }))
            }
            "queue.pause" => {
                self.engine.queue_pause().map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "queue.resume" => {
                self.engine.queue_resume().map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "queue.stop" => {
                self.engine.queue_stop().map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "game.compile" => {
                let id = params
                    .and_then(|p| p.get("id"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "missing game id".to_string())?;
                let prog = self.engine.compile_game(id).map_err(|e| e.to_string())?;
                Ok(json!({
                    "ok": true,
                    "progress": prog,
                }))
            }
            "game.verify" => {
                let id = params
                    .and_then(|p| p.get("id"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "missing game id".to_string())?;
                let proof = self.engine.verify_game(id).map_err(|e| e.to_string())?;
                Ok(json!({
                    "ok": true,
                    "started": false,
                    "proof": proof,
                }))
            }
            "game.verifyStop" => {
                self.engine.stop_verify().map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "game.asdUndo" => {
                let id = params
                    .and_then(|p| p.get("id"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "missing game id".to_string())?;
                self.engine.undo_asd(id).map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "recorder.auto" => {
                let on = params
                    .and_then(|p| p.get("on"))
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "missing on".to_string())?;
                self.engine
                    .set_recorder_auto(on)
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "recorder.set" => {
                let id = params
                    .and_then(|p| p.get("id"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "missing game id".to_string())?;
                let on = params
                    .and_then(|p| p.get("on"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let host_clean = params
                    .and_then(|p| p.get("hostClean"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let player_consented = params
                    .and_then(|p| p.get("playerConsented"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let exo_session = params
                    .and_then(|p| p.get("session"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let running = params
                    .and_then(|p| p.get("gameRunning"))
                    .and_then(Value::as_bool);
                let consent = RecorderConsent {
                    host_clean,
                    player_consented,
                    exo_started_session: exo_session,
                };
                let deployed = self
                    .engine
                    .set_recorder(id, on, consent, running)
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true, "deployed": deployed }))
            }
            "driver.setCacheLimit" => {
                let index = params
                    .and_then(|p| p.get("index"))
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "missing index".to_string())? as u32;
                let free_override = params
                    .and_then(|p| p.get("freeGbOverride"))
                    .and_then(Value::as_u64);
                let status = self
                    .engine
                    .set_nvidia_cache_limit(index, free_override)
                    .map_err(|e| e.to_string())?;
                Ok(json!({
                    "ok": true,
                    "text": format!("Shader cache limit set to {}.", status.limit_current),
                    "cacheLimit": status,
                }))
            }
            "driver.setCleanupGuard" => {
                let on = params
                    .and_then(|p| p.get("on"))
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "missing boolean 'on'".to_string())?;
                self.engine
                    .set_windows_cleanup_guard(on)
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            }
            "cache.inventory" => {
                let inv = self.engine.refresh_inventory().map_err(|e| e.to_string())?;
                Ok(json!({
                    "ok": true,
                    "gpu": inv.gpu,
                    "totalBytes": inv.total_bytes,
                    "totalFiles": inv.total_files,
                    "scanUs": inv.scan_us,
                    "folders": inv.dirs,
                }))
            }
            "cache.freeOldDriver" => {
                let report = self
                    .engine
                    .clean_old_driver_caches()
                    .map_err(|e| e.to_string())?;
                Ok(json!({
                    "ok": true,
                    "inspected": report.inspected,
                    "keptValid": report.kept_valid,
                    "cleared": report.cleared,
                    "backedUpBytes": report.backed_up_bytes,
                    "backupPaths": report.backup_paths,
                }))
            }
            "asd.refresh" => {
                let status = self.engine.probe_asd().map_err(|e| e.to_string())?;
                Ok(json!({
                    "ok": true,
                    "asd": status,
                }))
            }
            "shutdown" => {
                self.engine.shutdown();
                Ok(json!({ "ok": true }))
            }
            other => Err(format!("unknown method '{other}'")),
        }
    }
}

pub fn snapshot_to_json(snap: &Snapshot, at_rest: bool) -> Value {
    let status_str = if at_rest {
        "idle"
    } else {
        snap.status.as_str()
    };
    let old_driver_note = if snap.old_driver_bytes > 0 {
        Some(format!(
            "{} from older drivers",
            format_bytes(snap.old_driver_bytes)
        ))
    } else {
        None
    };

    let games_json: Vec<Value> = snap
        .games
        .iter()
        .map(|g| {
            let mut obj = json!({
                "id": g.id,
                "name": g.name,
                "store": g.store,
                "installDir": g.install_dir,
                "engine": g.engine.display_name(),
                "engineFamily": g.engine,
                "status": g.status.as_str(),
                "statusText": g.status_text,
                "statusTitle": g.status_text,
                "statusReason": g.status_reason,
                "tone": g.status.tone(),
                "queued": !at_rest && g.queued,
                "compiling": !at_rest && g.compiling,
                "inAddAllReady": g.can_compile,
                "pipelines": g.estimated_pipelines,
                "compiledPipelines": g.compiled_pipelines,
                "failedPipelines": g.failed_pipelines,
                "skippedPipelines": g.skipped_pipelines,
                "antiCheatClass": g.anti_cheat.class,
                "antiCheatMarkers": g.anti_cheat.markers,
                "recorder": {
                    "on": g.recorder_installed,
                    "canSet": g.can_record,
                    "refusal": g.recorder_refusal,
                    "installed": g.recorder_installed,
                },
                "actions": {
                    "compile": g.can_compile,
                    "compileText": if g.can_compile { "Compile" } else { &g.status_text },
                },
            });
            if let Some(pct) = g.percent
                && !at_rest
            {
                obj["percent"] = json!(pct);
            }
            if let Some(ref err) = g.error {
                obj["error"] = json!(err);
            }
            if let Some(ref proof) = g.last_verification {
                obj["verification"] = json!(proof);
            }
            obj
        })
        .collect();

    let queue_json = if at_rest {
        json!({
            "running": false,
            "compiling": false,
            "paused": false,
            "canStart": snap.ready_count > 0,
            "canClear": false,
            "waiting": [],
            "finished": [],
        })
    } else {
        json!({
            "running": snap.queue.running,
            "compiling": snap.queue.compiling,
            "paused": snap.queue.paused,
            "pauseReason": snap.queue.pause_reason,
            "canStart": snap.queue.can_start,
            "canClear": snap.queue.can_clear,
            "current": snap.queue.current,
            "waiting": snap.queue.waiting,
            "finished": snap.queue.finished,
        })
    };

    let cache_sizes: Vec<Value> = cache_size_choices()
        .into_iter()
        .map(|(index, label)| json!({ "index": index, "label": label }))
        .collect();

    let busy_json = if at_rest {
        json!({
            "busy": false,
            "compiling": false,
            "scanning": false,
            "verifying": false,
            "yielded": false,
            "yieldReason": Value::Null,
            "activeGameId": Value::Null,
        })
    } else {
        json!(snap.busy)
    };

    let status_line = if at_rest {
        "Idle"
    } else if snap.busy.yielded && status_str != "compiling" {
        "Yielded"
    } else if status_str == "idle" {
        "Idle"
    } else {
        status_str
    };

    json!({
        "rev": if at_rest { 0 } else { snap.rev },
        "capabilities": snap.capabilities,
        "busy": busy_json,
        "app": {
            "status": status_str,
            "statusLine": status_line,
            "scanning": !at_rest && snap.scanning,
            "busy": !at_rest && snap.busy.busy,
            "yielded": !at_rest && snap.busy.yielded,
            "verifying": if at_rest { Value::Null } else { json!(snap.verifying_game_id) },
            "summary": format!(
                "{} games found · {} ready · {} driver cache",
                snap.games.len(),
                snap.ready_count,
                format_bytes(snap.cache_inventory.total_bytes)
            ),
            "readyCount": snap.ready_count,
            "recommendedCount": snap.ready_count,
            "waitingCount": if at_rest { 0 } else { snap.queue.waiting.len() },
            "speedNote": format!(
                "Native MIT Rust · {} of {} threads",
                snap.policy.threads, snap.policy.processor_count
            ),
            "librarySort": "status",
            "version": env!("CARGO_PKG_VERSION"),
            "engineVersion": env!("CARGO_PKG_VERSION"),
            "gpu": {
                "name": snap.gpu.name,
                "vendor": snap.gpu.vendor,
                "vendorName": snap.gpu.vendor_name,
                "driver": snap.gpu.driver_version,
                "driverLine": format!("Driver {}", snap.gpu.driver_version),
            },
            "cache": {
                "used": snap.cache_inventory.total_bytes,
                "usedText": format_bytes(snap.cache_inventory.total_bytes),
                "upperBound": false,
                "limitText": snap.nvidia_cache_limit.limit_current,
                "limitCurrent": snap.nvidia_cache_limit.limit_current,
                "isDriverDefault": snap.nvidia_cache_limit.is_driver_default,
                "percent": 0,
                "configurable": snap.nvidia_cache_limit.configurable,
                "largest": snap.nvidia_cache_limit.largest,
                "off": snap.nvidia_cache_limit.off_warning,
                "path": snap.cache_inventory.dirs.first().map(|d| d.path.as_str()).unwrap_or(""),
                "oldDriver": snap.old_driver_bytes,
                "oldDriverNote": old_driver_note,
                "intro": "Native Rust driver shader cache inventory",
            },
            "driverMode": "Ask me first",
            "driverModeNote": "Reports stale games after driver updates.",
            "recording": { "count": "0", "space": "0 B", "games": [] },
            "launchers": [],
        },
        "games": games_json,
        "hidden": [],
        "queue": queue_json,
        "progress": if at_rest { Value::Null } else { json!(snap.active_progress) },
        "settings": {
            "meta": {
                "processorCount": snap.policy.processor_count,
                "cacheSizes": cache_sizes,
            }
        },
        "recorder": { "auto": snap.recorder_auto },
        "sharing": { "upload": false },
        "policy": {
            "on": snap.policy.active,
            "summary": snap.policy.summary,
            "threads": snap.policy.threads,
            "processorCount": snap.policy.processor_count,
            "memoryGB": 4,
            "ramGB": 16,
            "lines": snap.policy.lines,
        },
        "manualFolders": [],
    })
}

pub const SUPPORTED_METHODS: &[&str] = &[
    "snapshot",
    "capabilities",
    "busy",
    "yield",
    "ui.visible",
    "scan",
    "queue.add",
    "queue.move",
    "queue.remove",
    "queue.start",
    "queue.pause",
    "queue.resume",
    "queue.stop",
    "game.compile",
    "game.verify",
    "game.verifyStop",
    "game.asdUndo",
    "recorder.auto",
    "recorder.set",
    "driver.setCacheLimit",
    "driver.setCleanupGuard",
    "cache.inventory",
    "cache.freeOldDriver",
    "asd.refresh",
    "exo.library",
    "exitWhenIdle",
    "shutdown",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_mode_allows_reads_and_blocks_mutations() {
        let dir = std::env::temp_dir().join(format!("exo-proto-{}", std::process::id()));
        let st = ServiceState::new(dir, true);
        let snap = st.handle_method("snapshot", None).expect("snapshot ok");
        assert!(snap.get("games").is_some());
        assert!(snap.get("queue").is_some());
        assert!(snap.get("capabilities").is_some());
        assert!(snap.get("busy").is_some());
        let err = st
            .handle_method("game.compile", Some(&json!({"id": "steam:1"})))
            .unwrap_err();
        assert_eq!(err, "not available in safe mode");
    }

    #[test]
    fn unknown_method_and_unsupported_methods_are_honest() {
        let dir = std::env::temp_dir().join(format!("exo-proto2-{}", std::process::id()));
        let st = ServiceState::new(dir, false);
        assert_eq!(
            st.handle_method("nope", None).unwrap_err(),
            "unknown method 'nope'"
        );
        let err = st
            .handle_method("driver.setCleanupGuard", Some(&json!({"on": true})))
            .unwrap_err();
        assert!(err.starts_with("not supported yet"));
    }

    #[test]
    fn capabilities_busy_and_yield_protocol_methods_work() {
        let dir = std::env::temp_dir().join(format!("exo-proto-hyb-{}", std::process::id()));
        let st = ServiceState::new(dir.clone(), false);

        let caps = st
            .handle_method("capabilities", None)
            .expect("capabilities ok");
        assert_eq!(caps["families"]["unreal"]["find"], json!(true));
        assert_eq!(caps["families"]["unity"]["find"], json!(true));
        assert_eq!(caps["families"]["unity"]["compile"], json!(false));
        assert_eq!(caps["families"]["unity"]["verify"], json!(false));
        assert_eq!(caps["families"]["source2"]["compile"], json!(false));
        assert_eq!(caps["families"]["cod"]["record"], json!(false));
        assert_eq!(caps["driverCache"]["inventory"], json!(true));
        assert_eq!(caps["driverCache"]["cleanOld"], json!(true));
        assert_eq!(caps["driverCache"]["cleanupGuard"], json!(false));
        assert_eq!(caps["scheduling"]["busy"], json!(true));
        assert_eq!(caps["scheduling"]["yieldControl"], json!(true));
        assert_eq!(caps["recorder"]["optInCleanOnly"], json!(true));

        let busy0 = st.handle_method("busy", None).expect("busy ok");
        assert_eq!(busy0["busy"], json!(false));
        assert_eq!(busy0["yielded"], json!(false));

        let y1 = st
            .handle_method(
                "yield",
                Some(&json!({"active": true, "stop": false, "reason": "peer compiling"})),
            )
            .expect("yield ok");
        assert_eq!(y1["ok"], json!(true));
        assert_eq!(y1["busy"]["yielded"], json!(true));
        assert_eq!(y1["busy"]["busy"], json!(false));
        assert_eq!(y1["busy"]["yieldReason"], json!("peer compiling"));

        let y2 = st
            .handle_method("yield", Some(&json!({"active": false})))
            .expect("clear yield ok");
        assert_eq!(y2["ok"], json!(true));
        assert_eq!(y2["busy"]["yielded"], json!(false));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
