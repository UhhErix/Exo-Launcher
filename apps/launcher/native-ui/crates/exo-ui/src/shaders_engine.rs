use crate::pc_state::{SettingsAndPcState, format_bytes};
use crate::state::AppState;
use exo_rpc::{ShaderEstimate, ShaderSnapGame, ShadersAddonStatus, ShadersSnapshot};
use exo_shaders::policy::RecorderConsent;
use exo_shaders::{
    Capabilities, CompileProgress, Engine, EngineConfig, EngineError, EngineEvent, EngineStatus,
    GameStatus, HostGameInput, Snapshot,
};
use rune::{Live, LiveText};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::mpsc;

pub struct ShadersLiveBindings {
    pub progress_pct: Live<f32>,
    pub stage_text: LiveText,
    pub current_item: LiveText,
    pub rate_text: LiveText,
}

impl Default for ShadersLiveBindings {
    fn default() -> Self {
        Self::new()
    }
}

impl ShadersLiveBindings {
    pub fn new() -> Self {
        Self {
            progress_pct: Live::new(0.0),
            stage_text: LiveText::new(""),
            current_item: LiveText::new(""),
            rate_text: LiveText::new(""),
        }
    }

    pub fn apply_progress(&self, prog: &CompileProgress) {
        let ratio = prog
            .percent
            .map(|p| (p as f32 / 100.0).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        self.progress_pct.set(ratio);
        self.stage_text.set(prog.stage_text.as_str());
        self.current_item.set(prog.current_item.as_str());
        let rate = if prog.pipelines_per_sec > 0.05 {
            if let Some(eta) = prog.eta_seconds {
                format!("{:.1}/s · ETA {:.0}s", prog.pipelines_per_sec, eta.max(0.0))
            } else {
                format!("{:.1}/s", prog.pipelines_per_sec)
            }
        } else {
            String::new()
        };
        self.rate_text.set(rate.as_str());
    }

    pub fn clear(&self) {
        self.progress_pct.set(0.0);
        self.stage_text.set("");
        self.current_item.set("");
        self.rate_text.set("");
    }
}

#[derive(Default)]
pub struct NativeShadersUiState {
    pub engine: Option<Engine>,
    pub events: Option<mpsc::Receiver<EngineEvent>>,
    pub live: ShadersLiveBindings,
    pub last_rev: u64,
    pub progress_updates_applied: u64,
    pub view_commits_triggered: u64,
    pub last_capabilities: Option<Capabilities>,
}

pub fn default_native_shaders_data_dir() -> PathBuf {
    std::env::var("EXO_SHADERS_NATIVE_DATA_DIR")
        .or_else(|_| std::env::var("LOCALAPPDATA").map(|base| format!("{base}\\ExoShadersNative")))
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("ExoShadersNative"))
}

pub fn format_engine_error_one_line(err: &EngineError) -> String {
    let raw = match err {
        EngineError::NotSupported { reason, .. } => reason.clone(),
        other => other.to_string(),
    };
    raw.replace(['\r', '\n'], " ").trim().to_string()
}

pub fn convert_snapshot_games(snap: &Snapshot) -> Vec<ShaderSnapGame> {
    snap.games
        .iter()
        .map(|g| {
            let status_text = if g.status == GameStatus::Unsupported && !g.status_reason.is_empty()
            {
                g.status_reason.clone()
            } else {
                g.status_text.clone()
            };
            let estimate = (g.estimated_pipelines > 0).then(|| ShaderEstimate {
                seconds: (g.estimated_pipelines as f64 / 20.0).max(1.0),
                low_seconds: Some((g.estimated_pipelines as f64 / 40.0).max(1.0)),
                learned: false,
            });
            ShaderSnapGame {
                id: g.id.clone(),
                name: g.name.clone(),
                install_dir: Some(g.install_dir.clone()),
                status_text: Some(status_text),
                tone: Some(g.status.tone().to_string()),
                queued: g.queued,
                compiling: g.compiling,
                percent: g.percent,
                estimate,
                in_add_all_ready: g.can_compile,
                error: g.error.clone(),
            }
        })
        .collect()
}

pub fn convert_addon_status(snap: &Snapshot) -> ShadersAddonStatus {
    let games = convert_snapshot_games(snap);
    ShadersAddonStatus {
        ok: true,
        present: true,
        state: Some(snap.status.as_str().to_string()),
        message: Some(format!("Native engine ({})", snap.gpu.name)),
        snapshot: Some(ShadersSnapshot {
            rev: snap.rev,
            games,
        }),
    }
}

pub fn apply_typed_snapshot_to_pc(pc: &mut SettingsAndPcState, snap: &Snapshot) {
    let addon = convert_addon_status(snap);
    let games = addon
        .snapshot
        .as_ref()
        .map(|s| s.games.clone())
        .unwrap_or_default();
    pc.shaders = Some(addon);
    pc.shader_snap_games = games;
    pc.shaders_scanning = snap.status == EngineStatus::Scanning;
    pc.shaders_queue_running = snap.queue.running;
    pc.shaders_queue_paused = snap.queue.paused;
    pc.shaders_queue_can_start = snap.queue.can_start;
    pc.shaders_queue_waiting = snap.queue.waiting.iter().map(|w| w.id.clone()).collect();
    pc.shaders_queue_current_id = snap.queue.current.as_ref().map(|c| c.id.clone());
    pc.shaders_queue_current_pct = snap.queue.current.as_ref().and_then(|c| c.percent);
    pc.shaders_cache_off = if snap.nvidia_cache_limit.available && snap.nvidia_cache_limit.disabled
    {
        Some("NVIDIA shader disk cache is disabled in driver settings.".to_string())
    } else {
        None
    };
    pc.shaders_old_driver_note = if snap.old_driver_bytes > 0 {
        Some(format!(
            "{} from older drivers",
            format_bytes(snap.old_driver_bytes)
        ))
    } else {
        None
    };
}

impl AppState {
    pub fn ensure_native_shaders_engine(&mut self) -> Engine {
        if let Some(ref eng) = self.pc.native_shaders_ui.engine {
            return eng.clone();
        }
        let mut cfg = EngineConfig::new(default_native_shaders_data_dir(), false);
        cfg.defer_initial_cache_scan = true;
        let engine = Engine::new(cfg);
        let rx = engine.subscribe();
        let snap = engine.snapshot();
        self.pc.native_shaders_ui.last_rev = snap.rev;
        self.pc.native_shaders_ui.last_capabilities = Some(snap.capabilities.clone());
        apply_typed_snapshot_to_pc(&mut self.pc, &snap);
        self.pc.native_shaders_ui.engine = Some(engine.clone());
        self.pc.native_shaders_ui.events = Some(rx);

        let bg_engine = engine.clone();
        let host_games: Vec<HostGameInput> = self
            .games
            .iter()
            .map(|g| HostGameInput {
                id: g.id.clone(),
                name: g.title.clone(),
                install_dir: None,
                exe: None,
                store: Some(g.store.clone()),
                anti_cheat_class: None,
                no_recorder: false,
            })
            .collect();
        std::thread::spawn(move || {
            let _ = bg_engine.refresh_inventory();
            let _ = bg_engine.sync_library(host_games, true);
        });
        engine
    }

    pub fn tick_native_shaders_with_tx(&mut self, tx: Option<&mut rune::Tx>) -> bool {
        let mut drained = Vec::new();
        if let Some(ref rx) = self.pc.native_shaders_ui.events {
            while let Ok(ev) = rx.try_recv() {
                drained.push(ev);
            }
        }
        if drained.is_empty() {
            return false;
        }

        let mut structural_changed = false;
        let mut saw_live_progress = false;

        for ev in drained {
            match ev {
                EngineEvent::Progress(prog) => {
                    self.pc.native_shaders_ui.live.apply_progress(&prog);
                    self.pc.native_shaders_ui.progress_updates_applied += 1;
                    saw_live_progress = true;
                }
                EngineEvent::SnapshotChanged(snap) => {
                    self.pc.native_shaders_ui.last_rev = snap.rev;
                    self.pc.native_shaders_ui.last_capabilities = Some(snap.capabilities.clone());
                    if !snap.compiling {
                        self.pc.native_shaders_ui.live.clear();
                    }
                    apply_typed_snapshot_to_pc(&mut self.pc, &snap);
                    self.pc.native_shaders_ui.view_commits_triggered += 1;
                    structural_changed = true;
                }
                EngineEvent::Verified { proof, .. } => {
                    self.notice = Some(proof.summary);
                    self.pc.native_shaders_ui.view_commits_triggered += 1;
                    structural_changed = true;
                }
                EngineEvent::DriverUpdated {
                    current,
                    stale_game_ids,
                    ..
                } => {
                    if !stale_game_ids.is_empty() {
                        self.pc.shaders_old_driver_note = Some(format!(
                            "Driver updated to {current}; {} game(s) can be refreshed.",
                            stale_game_ids.len()
                        ));
                        self.pc.native_shaders_ui.view_commits_triggered += 1;
                        structural_changed = true;
                    }
                }
                EngineEvent::Notice { title, text, .. } => {
                    self.notice = Some(format!("{title}: {text}"));
                    self.pc.native_shaders_ui.view_commits_triggered += 1;
                    structural_changed = true;
                }
                EngineEvent::Error { message, .. } => {
                    self.pc.shaders_error = Some(message);
                    self.pc.native_shaders_ui.view_commits_triggered += 1;
                    structural_changed = true;
                }
            }
        }

        if !structural_changed
            && saw_live_progress
            && let Some(t) = tx
        {
            t.live_only();
        }
        structural_changed
    }

    pub fn run_native_shaders_steps(&mut self, key: &str, steps: Vec<(&'static str, Value)>) {
        self.pc.shaders_busy = Some(key.to_string());
        self.pc.shaders_error = None;
        let engine = self.ensure_native_shaders_engine();
        let handle = self.handle.clone();

        std::thread::spawn(move || {
            let mut err_msg: Option<String> = None;
            for (method, params) in steps {
                let res: Result<(), EngineError> = match method {
                    "scan" => engine.discover().map(|_| ()),
                    "queue.add" => {
                        let ids: Vec<String> = params
                            .get("ids")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(Value::as_str)
                                    .map(str::to_string)
                                    .collect()
                            })
                            .or_else(|| {
                                params
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .map(|s| vec![s.to_string()])
                            })
                            .unwrap_or_default();
                        engine.queue_add(&ids)
                    }
                    "queue.start" => engine.queue_start().map(|_| ()),
                    "queue.pause" => engine.queue_pause(),
                    "queue.resume" => engine.queue_resume(),
                    "queue.stop" => engine.queue_stop(),
                    "queue.remove" => {
                        let id = params.get("id").and_then(Value::as_str).unwrap_or("");
                        engine.queue_remove(id)
                    }
                    "game.compile" => {
                        let id = params.get("id").and_then(Value::as_str).unwrap_or("");
                        engine.compile_game(id).map(|_| ())
                    }
                    "game.verify" => {
                        let id = params.get("id").and_then(Value::as_str).unwrap_or("");
                        engine.verify_game(id).map(|_| ())
                    }
                    "cache.freeOldDriver" => engine.clean_old_driver_caches().map(|_| ()),
                    "driver.setCacheLimit" => {
                        let idx = params.get("index").and_then(Value::as_u64).unwrap_or(0) as u32;
                        engine.set_nvidia_cache_limit(idx, None).map(|_| ())
                    }
                    "driver.setCleanupGuard" => {
                        let on = params.get("on").and_then(Value::as_bool).unwrap_or(false);
                        engine.set_windows_cleanup_guard(on)
                    }
                    "asd.refresh" => engine.probe_asd().map(|_| ()),
                    "recorder.set" => {
                        let id = params.get("id").and_then(Value::as_str).unwrap_or("");
                        let on = params.get("on").and_then(Value::as_bool).unwrap_or(false);
                        let consent = RecorderConsent {
                            host_clean: params
                                .get("hostClean")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                            player_consented: params
                                .get("playerConsented")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                            exo_started_session: params
                                .get("session")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                        };
                        engine.set_recorder(id, on, consent, None).map(|_| ())
                    }
                    other => Err(EngineError::NotSupported {
                        capability: other.to_string(),
                        reason: format!("{other} is not supported by Exo Shaders yet."),
                    }),
                };
                if let Err(e) = res {
                    err_msg = Some(format_engine_error_one_line(&e));
                    break;
                }
            }
            let snap = engine.snapshot();
            if let Some(h) = handle {
                h.update(move |s, _| {
                    s.pc.shaders_busy = None;
                    if let Some(msg) = err_msg {
                        s.pc.shaders_error = Some(msg);
                    }
                    apply_typed_snapshot_to_pc(&mut s.pc, &snap);
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_shaders::CompileStage;
    use exo_shaders::pso_dx12::Dx12WarmContext;
    use exo_shaders::pso_format::{RecordedPsoKind, RecordedPsoRecord, compute_pso_key};
    use exo_shaders::scheduler::PauseController;
    use exo_shaders::worker::{
        WorkerFaultInjection, WorkerLaunchSpec, WorkerMode, WorkerPsoJob, run_isolated_batch,
    };
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    #[test]
    fn progress_events_update_live_channels_with_zero_view_commits() {
        let mut s = AppState::for_host_pipe();
        let (tx, rx) = mpsc::channel();
        s.pc.native_shaders_ui.events = Some(rx);

        for i in 1..=50usize {
            tx.send(EngineEvent::Progress(CompileProgress {
                game_id: "steam:100".into(),
                game_name: "Demo".into(),
                stage: CompileStage::Warming,
                stage_text: format!("Compiling {i} / 50 pipelines"),
                found: 50,
                compiled: i,
                failed: 0,
                skipped: 0,
                bytes_processed: (i * 4096) as u64,
                total_bytes: 50 * 4096,
                current_item: format!("cs_{i:02}"),
                percent: Some((i as f64 / 50.0) * 100.0),
                pipelines_per_sec: 42.5,
                elapsed_ms: i as u64 * 20,
                eta_seconds: Some(((50 - i) as f64) / 42.5),
                verification: None,
            }))
            .unwrap();
            let committed = s.tick_native_shaders_with_tx(None);
            assert!(!committed, "progress event must not force a view commit");
        }

        assert_eq!(s.pc.native_shaders_ui.progress_updates_applied, 50);
        assert_eq!(s.pc.native_shaders_ui.view_commits_triggered, 0);
        assert!((s.pc.native_shaders_ui.live.progress_pct.get() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn typed_snapshot_conversion_and_not_supported_formatting() {
        let dir = std::env::temp_dir().join(format!(
            "exo-ui-seam-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = EngineConfig::new(dir.join("data"), false);
        cfg.defer_initial_cache_scan = true;
        cfg.per_driver_roots_override = Some(Vec::new());
        let engine = Engine::new(cfg);
        let snap = engine.snapshot();

        let mut pc = SettingsAndPcState::empty_for_host();
        apply_typed_snapshot_to_pc(&mut pc, &snap);
        assert!(pc.shaders.as_ref().is_some_and(|sh| sh.present && sh.ok));
        assert!(!pc.shaders_queue_running);

        let line = format_engine_error_one_line(&EngineError::NotSupported {
            capability: "windowsCleanupGuard".into(),
            reason: "Windows cleanup guard requires elevation.\nTry again later.".into(),
        });
        assert!(!line.contains('\n'));
        assert!(line.contains("Windows cleanup guard"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ui_frame_pacing_stays_smooth_during_isolated_d3d12_compile() {
        let worker_exe = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("debug")
            .join("exo-shader-worker.exe");
        if !worker_exe.is_file() {
            return;
        }
        let rs = Dx12WarmContext::benchmark_root_signature_blob().unwrap();
        let (blobs, _) = Dx12WarmContext::compile_hlsl_corpus_with_seed(16, 4, 4242).unwrap();
        let jobs: Vec<WorkerPsoJob> = blobs
            .into_iter()
            .enumerate()
            .map(|(i, cs)| WorkerPsoJob {
                index: i as u32,
                label: format!("pace_{i}"),
                record: RecordedPsoRecord {
                    key_hex: compute_pso_key(&rs, &cs, 0),
                    kind: RecordedPsoKind::Compute,
                    root_sig_blob: rs.clone(),
                    vs: Vec::new(),
                    ps: Vec::new(),
                    ds: Vec::new(),
                    hs: Vec::new(),
                    gs: Vec::new(),
                    cs,
                    graphics_state: None,
                    node_mask: 0,
                },
                fault: WorkerFaultInjection::None,
            })
            .collect();

        let measure_ticks = |state: &mut AppState, frames: usize| -> Vec<f64> {
            let mut times_ms = Vec::with_capacity(frames);
            for i in 0..frames {
                let t0 = Instant::now();
                let _ = state.tick_native_shaders_with_tx(None);
                state
                    .pc
                    .native_shaders_ui
                    .live
                    .progress_pct
                    .set((i as f32 / frames as f32).clamp(0.0, 1.0));
                times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
                std::thread::sleep(Duration::from_millis(4));
            }
            times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
            times_ms
        };

        let mut s = AppState::for_host_pipe();
        let (ev_tx, ev_rx) = mpsc::channel();
        s.pc.native_shaders_ui.events = Some(ev_rx);

        let idle_times = measure_ticks(&mut s, 40);
        let root = std::env::temp_dir().join(format!("exo-ui-pace-{}", std::process::id()));
        let spec = WorkerLaunchSpec {
            worker_exe,
            worker_args: Vec::new(),
            stage_root: root.join("stage"),
            stage_exe_name: Some("FramePaceProbe.exe".into()),
            mode: WorkerMode::CompileOnly,
            threads: 4,
            out_library_path: None,
            per_item_timeout: Duration::from_secs(15),
            max_restarts: 1,
        };
        let ctrl = PauseController::new();
        let tx_bg = ev_tx.clone();
        let bg = std::thread::spawn(move || {
            run_isolated_batch(&spec, &jobs, &ctrl, |item, compiled, failed| {
                let _ = tx_bg.send(EngineEvent::Progress(CompileProgress {
                    game_id: "steam:pace".into(),
                    game_name: "Pace".into(),
                    stage: CompileStage::Warming,
                    stage_text: format!("Compiling {compiled} / 16"),
                    found: 16,
                    compiled,
                    failed,
                    skipped: 0,
                    bytes_processed: 0,
                    total_bytes: 0,
                    current_item: format!("item_{}", item.index),
                    percent: Some((compiled as f64 / 16.0) * 100.0),
                    pipelines_per_sec: 100.0,
                    elapsed_ms: 10,
                    eta_seconds: Some(0.1),
                    verification: None,
                }));
            })
        });

        let active_times = measure_ticks(&mut s, 60);
        let report = bg.join().unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&root);

        let p95 = |v: &[f64]| v[((v.len() as f64 * 0.95) as usize).min(v.len() - 1)];
        let p99 = |v: &[f64]| v[((v.len() as f64 * 0.99) as usize).min(v.len() - 1)];
        println!(
            "EXO_UI_FRAME_PACING: idle_p50={:.4}ms idle_p95={:.4}ms idle_max={:.4}ms | compile_p50={:.4}ms compile_p95={:.4}ms compile_p99={:.4}ms compile_max={:.4}ms | compiled={} view_commits={}",
            idle_times[idle_times.len() / 2],
            p95(&idle_times),
            idle_times[idle_times.len() - 1],
            active_times[active_times.len() / 2],
            p95(&active_times),
            p99(&active_times),
            active_times[active_times.len() - 1],
            report.compiled,
            s.pc.native_shaders_ui.view_commits_triggered
        );
        assert_eq!(report.compiled, 16);
        assert_eq!(s.pc.native_shaders_ui.view_commits_triggered, 0);
        assert!(
            p99(&active_times) < 4.0,
            "UI tick p99 exceeded 4 ms budget during isolated compile: {:.3} ms",
            p99(&active_times)
        );
    }
}
