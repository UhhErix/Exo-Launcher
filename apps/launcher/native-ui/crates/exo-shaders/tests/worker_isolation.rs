use exo_shaders::pso_dx12::Dx12WarmContext;
use exo_shaders::pso_format::{RecordedPsoKind, RecordedPsoRecord, compute_pso_key};
use exo_shaders::scheduler::PauseController;
use exo_shaders::types::PauseReason;
use exo_shaders::worker::{
    WorkerFaultInjection, WorkerLaunchSpec, WorkerMode, WorkerPsoJob, run_isolated_batch,
};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "exo-worker-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn make_jobs(count: usize, seed: u64) -> Vec<WorkerPsoJob> {
    let rs = Dx12WarmContext::benchmark_root_signature_blob().unwrap();
    let (blobs, _) = Dx12WarmContext::compile_hlsl_corpus_with_seed(count, 4, seed).unwrap();
    blobs
        .into_iter()
        .enumerate()
        .map(|(i, cs)| WorkerPsoJob {
            index: i as u32,
            label: format!("cs_{i}"),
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
        .collect()
}

#[test]
fn isolated_worker_recovers_from_crash_and_hang_without_losing_batch() {
    let worker_exe = PathBuf::from(env!("CARGO_BIN_EXE_exo-shader-worker"));
    let root = temp_dir("crash-hang");

    let mut jobs = make_jobs(6, 4201);
    jobs[2].fault = WorkerFaultInjection::AbortProcess;
    jobs[4].fault = WorkerFaultInjection::HangMs(4000);

    let spec = WorkerLaunchSpec {
        worker_exe,
        worker_args: Vec::new(),
        stage_root: root.join("stage"),
        stage_exe_name: Some("SyntheticGame-Win64-Shipping.exe".into()),
        mode: WorkerMode::CompileOnly,
        threads: 2,
        out_library_path: None,
        per_item_timeout: Duration::from_millis(350),
        max_restarts: 8,
    };

    let ctrl = PauseController::new();
    let report = run_isolated_batch(&spec, &jobs, &ctrl, |_, _, _| {}).unwrap();
    assert_eq!(report.requested, 6);
    assert_eq!(report.compiled, 4);
    assert_eq!(report.failed, 2);
    assert!(report.worker_restarts >= 2);
    assert!(report.crash_culprits.contains(&2));
    assert!(report.crash_culprits.contains(&4));
    assert!(!report.cancelled);
    assert!(report.vendor_id != 0);
    assert!(!report.driver_version.is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn isolated_worker_saves_pipeline_library_and_cleans_stage() {
    let worker_exe = PathBuf::from(env!("CARGO_BIN_EXE_exo-shader-worker"));
    let root = temp_dir("save-lib");
    let stage_root = root.join("stage");
    let lib_path = root.join("game.exoplib");

    let jobs = make_jobs(4, 7711);
    let spec = WorkerLaunchSpec {
        worker_exe,
        worker_args: Vec::new(),
        stage_root: stage_root.clone(),
        stage_exe_name: Some("SyntheticUnreal-Win64-Shipping.exe".into()),
        mode: WorkerMode::CompileAndSaveLibrary,
        threads: 2,
        out_library_path: Some(lib_path.clone()),
        per_item_timeout: Duration::from_secs(10),
        max_restarts: 2,
    };

    let ctrl = PauseController::new();
    let report = run_isolated_batch(&spec, &jobs, &ctrl, |_, _, _| {}).unwrap();
    assert_eq!(report.compiled, 4);
    assert_eq!(report.failed, 0);
    assert!(report.library_bytes > 0);
    assert!(lib_path.is_file());

    let leftover_runs = fs::read_dir(&stage_root).map(|it| it.count()).unwrap_or(0);
    assert_eq!(leftover_runs, 0, "staged binary directory must be cleaned");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn isolated_worker_pauses_resumes_and_cancels_live() {
    let worker_exe = PathBuf::from(env!("CARGO_BIN_EXE_exo-shader-worker"));
    let root = temp_dir("pause-cancel");

    let mut jobs = make_jobs(6, 9933);
    for j in &mut jobs {
        j.fault = WorkerFaultInjection::HangMs(40);
    }
    let spec = WorkerLaunchSpec {
        worker_exe,
        worker_args: Vec::new(),
        stage_root: root.join("stage"),
        stage_exe_name: None,
        mode: WorkerMode::CompileOnly,
        threads: 1,
        out_library_path: None,
        per_item_timeout: Duration::from_secs(5),
        max_restarts: 2,
    };

    let ctrl = PauseController::new();
    let ctrl_pause = ctrl.clone();
    let (first_tx, first_rx) = mpsc::channel::<()>();
    let seen = Arc::new(AtomicUsize::new(0));
    let seen_cb = Arc::clone(&seen);

    let handle = std::thread::spawn(move || {
        let mut sent = false;
        run_isolated_batch(&spec, &jobs, &ctrl_pause, |_, compiled, _| {
            seen_cb.store(compiled, Ordering::Release);
            if !sent && compiled >= 1 {
                sent = true;
                let _ = first_tx.send(());
            }
        })
    });

    first_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    ctrl.pause(PauseReason::UserActive);
    std::thread::sleep(Duration::from_millis(90));
    let count_while_paused = seen.load(Ordering::Acquire);
    std::thread::sleep(Duration::from_millis(120));
    let count_still_paused = seen.load(Ordering::Acquire);
    assert!(
        count_still_paused <= count_while_paused + 1,
        "worker continued advancing while paused ({count_while_paused} -> {count_still_paused})"
    );

    let cancel_t0 = Instant::now();
    ctrl.cancel();
    let report = handle.join().unwrap().unwrap();
    let cancel_ms = cancel_t0.elapsed().as_secs_f64() * 1000.0;
    assert!(report.cancelled);
    assert!(report.compiled < 6);
    assert!(cancel_ms < 500.0, "live cancel took {cancel_ms:.1} ms");

    let _ = fs::remove_dir_all(&root);
}
