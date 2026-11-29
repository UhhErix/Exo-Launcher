use exo_shaders::pso_dx12::compile_hlsl_source;
use exo_shaders::ue_archive::extract_game_shader_jobs;
use exo_shaders::verify::verify_pipeline_library_warm_load;
use exo_shaders::{
    CompileStage, Engine, EngineConfig, EngineEvent, HostGameInput, VerificationMethod,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "exo-verify-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn compile_heavy_seeded_shaders(count: usize, seed: u64) -> Vec<Vec<u8>> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let mut body = String::from(
            "RWStructuredBuffer<float4> outBuf : register(u0);\n\
             [numthreads(64,1,1)]\n\
             void main(uint3 tid : SV_DispatchThreadID) {\n\
             float4 a = float4(tid.x, tid.y, tid.z, 1.0f);\n",
        );
        for k in 0..96usize {
            let c1 = ((seed.wrapping_add((i * 131 + k * 17) as u64) % 997) as f32) * 0.0013 + 0.5;
            let c2 = ((seed.wrapping_add((i * 53 + k * 29) as u64) % 883) as f32) * 0.0017 + 0.25;
            body.push_str(&format!(
                "a = float4(sin(a.x*{c1:.5}f+a.y*{c2:.5}f), cos(a.y*{c2:.5}f-a.z*{c1:.5}f), exp2(frac(a.z*{c1:.5}f)), rsqrt(abs(a.w)+1.0f+a.x*a.x*0.01f));\n"
            ));
        }
        body.push_str("outBuf[tid.x] = a;\n}\n");
        out.push(compile_hlsl_source(&body, "main", "cs_5_0").unwrap());
    }
    out
}

#[test]
fn proves_compiled_shaders_land_in_driver_cache_via_fresh_second_process_and_pipeline_library() {
    let root = temp_dir("fresh-proof");
    let game_dir = root.join("GameInstall");
    let shader_dir = game_dir.join("Shaders");
    fs::create_dir_all(&shader_dir).unwrap();
    fs::write(
        game_dir.join("ExoVerifyProof-Win64-Shipping.exe"),
        b"MZ_STUB",
    )
    .unwrap();

    let unique_seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;

    let blobs = compile_heavy_seeded_shaders(6, unique_seed);
    for (i, blob) in blobs.iter().enumerate() {
        fs::write(shader_dir.join(format!("heavy_{i:02}.cso")), blob).unwrap();
    }

    let data_dir = root.join("data");
    let mut cfg = EngineConfig::new(data_dir.clone(), false);
    cfg.defer_initial_cache_scan = true;
    cfg.per_driver_roots_override = Some(Vec::new());
    cfg.worker_exe = Some(PathBuf::from(env!("CARGO_BIN_EXE_exo-shader-worker")));
    cfg.scheduler_limits.pause_on_battery = false;
    cfg.scheduler_limits.max_threads = 2;

    let engine = Engine::new(cfg);
    let rx = engine.subscribe();
    assert!(engine.capabilities().operations.verify_driver_cache);

    engine
        .sync_library(
            vec![HostGameInput {
                id: "steam:777555".into(),
                name: "Exo Verify Proof".into(),
                install_dir: Some(game_dir.display().to_string()),
                exe: Some("ExoVerifyProof-Win64-Shipping.exe".into()),
                store: Some("Steam".into()),
                anti_cheat_class: None,
                no_recorder: false,
            }],
            false,
        )
        .unwrap();

    let compile_prog = engine.compile_game("steam:777555").unwrap();
    assert_eq!(compile_prog.stage, CompileStage::Done);
    assert_eq!(compile_prog.compiled, 6);

    let proof = engine.verify_game("steam:777555").unwrap();
    println!("DRIVER_CACHE_PROOF: {}", proof.summary);
    println!(
        "METRICS: sampled={} hits={} hit_rate={:.2}% cold_med_ms={:.3} warm_med_ms={:.3} speedup={:.2}x delta_bytes={} delta_files={} driver={}",
        proof.sampled_pipelines,
        proof.cache_hits,
        proof.hit_rate * 100.0,
        proof.cold_median_ms,
        proof.warm_median_ms,
        proof.speedup_ratio,
        proof.driver_cache_delta_bytes,
        proof.driver_cache_delta_files,
        proof.driver_version
    );

    assert_eq!(
        proof.method,
        VerificationMethod::FreshProcessTimingAndCacheDelta
    );
    assert_eq!(proof.sampled_pipelines, 6);
    assert!(
        proof.verified_landed,
        "expected driver cache verification to pass: {}",
        proof.summary
    );
    assert!(
        proof.hit_rate >= 0.80,
        "hit rate too low: {}",
        proof.summary
    );
    assert!(
        proof.speedup_ratio >= 5.0,
        "expected >= 5x fresh-process speedup, got {:.2}x",
        proof.speedup_ratio
    );
    assert!(
        proof.warm_median_ms < 2.5,
        "expected sub-2.5ms warm median, got {:.3} ms",
        proof.warm_median_ms
    );

    let mut saw_verified_event = false;
    while let Ok(ev) = rx.try_recv() {
        if matches!(ev, EngineEvent::Verified { .. }) {
            saw_verified_event = true;
        }
    }
    assert!(saw_verified_event);

    let profile = exo_shaders::game_cache::scan_game_directory_full(
        "steam:777555",
        "Exo Verify Proof",
        "steam",
        &game_dir,
        Some(Path::new("ExoVerifyProof-Win64-Shipping.exe")),
        None,
        false,
        None,
    );
    let jobs = extract_game_shader_jobs(&profile, None).jobs;
    let lib_proof = verify_pipeline_library_warm_load(&data_dir, "steam:777555", &jobs).unwrap();
    println!("PIPELINE_LIB_PROOF: {}", lib_proof.summary);
    assert!(lib_proof.verified_landed);
    assert_eq!(lib_proof.cache_hits, 6);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn uncompiled_fresh_shaders_honestly_report_not_verified() {
    let root = temp_dir("uncompiled");
    let game_dir = root.join("GameInstall");
    let shader_dir = game_dir.join("Shaders");
    fs::create_dir_all(&shader_dir).unwrap();
    fs::write(
        game_dir.join("NeverCompiled-Win64-Shipping.exe"),
        b"MZ_STUB",
    )
    .unwrap();

    let unique_seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .wrapping_add(0x9E37_79B9) as u64;

    let blobs = compile_heavy_seeded_shaders(3, unique_seed);
    for (i, blob) in blobs.iter().enumerate() {
        fs::write(shader_dir.join(format!("cold_{i:02}.cso")), blob).unwrap();
    }

    let data_dir = root.join("data");
    let mut cfg = EngineConfig::new(data_dir, false);
    cfg.defer_initial_cache_scan = true;
    cfg.per_driver_roots_override = Some(Vec::new());
    cfg.worker_exe = Some(PathBuf::from(env!("CARGO_BIN_EXE_exo-shader-worker")));
    cfg.scheduler_limits.pause_on_battery = false;

    let engine = Engine::new(cfg);
    engine
        .sync_library(
            vec![HostGameInput {
                id: "steam:777556".into(),
                name: "Never Compiled".into(),
                install_dir: Some(game_dir.display().to_string()),
                exe: Some("NeverCompiled-Win64-Shipping.exe".into()),
                store: Some("Steam".into()),
                anti_cheat_class: None,
                no_recorder: false,
            }],
            false,
        )
        .unwrap();

    let proof = engine.verify_game("steam:777556").unwrap();
    println!("COLD_HONESTY_PROOF: {}", proof.summary);
    assert!(
        !proof.verified_landed,
        "uncompiled cold shaders must not claim verified_landed: {}",
        proof.summary
    );

    let _ = fs::remove_dir_all(&root);
}
