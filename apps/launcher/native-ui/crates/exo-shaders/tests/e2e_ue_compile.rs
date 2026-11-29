use exo_shaders::pso_dx12::Dx12WarmContext;
use exo_shaders::pso_store::{pipeline_library_path, read_pipeline_library_if_compatible};
use exo_shaders::{CompileStage, Engine, EngineConfig, EngineEvent, GameStatus, HostGameInput};
use flate2::Compression;
use flate2::write::ZlibEncoder;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "exo-e2e-ue-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_fstring(out: &mut Vec<u8>, s: &str) {
    let len = (s.len() + 1) as i32;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

fn pak_entry_header_size(version: u32, compression_idx: u32, block_count: usize) -> u64 {
    let mut sz = 8 + 8 + 8 + 4 + 20;
    if version >= 3 {
        if compression_idx != 0 {
            sz += 4 + (block_count as u64) * 16;
        }
        sz += 5;
    }
    sz
}

fn build_synthetic_pak_v11(entries: &[(&str, &[u8], &str)]) -> Vec<u8> {
    let mut pak = Vec::new();
    let mut encoded_entries = Vec::new();
    let mut dir_map: Vec<(&str, &str, i32)> = Vec::new();
    let method_names = ["Zlib", "Zstd"];

    for &(rel_path, payload, comp_name) in entries {
        let entry_off = pak.len() as u64;
        let (method_idx, stored_bytes) = match comp_name {
            "Zlib" => {
                let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
                enc.write_all(payload).unwrap();
                (1u32, enc.finish().unwrap())
            }
            "Zstd" => (2u32, zstd::stream::encode_all(payload, 1).unwrap()),
            _ => (0u32, payload.to_vec()),
        };

        let block_count = if method_idx != 0 { 1usize } else { 0usize };
        let hdr_sz = pak_entry_header_size(11, method_idx, block_count);
        pak.extend_from_slice(&vec![0u8; hdr_sz as usize]);
        pak.extend_from_slice(&stored_bytes);

        let enc_off = encoded_entries.len() as i32;
        let flags: u32 = (1 << 31)
            | (1 << 30)
            | (1 << 29)
            | ((method_idx & 0x3F) << 23)
            | (((block_count as u32) & 0xFFFF) << 6);
        encoded_entries.extend_from_slice(&flags.to_le_bytes());
        encoded_entries.extend_from_slice(&(entry_off as u32).to_le_bytes());
        encoded_entries.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        if method_idx != 0 {
            encoded_entries.extend_from_slice(&(stored_bytes.len() as u32).to_le_bytes());
        }

        let (dir, fname) = rel_path.rsplit_once('/').unwrap_or(("", rel_path));
        dir_map.push((dir, fname, enc_off));
    }

    let full_dir_offset = pak.len() as u64;
    let mut full_dir = Vec::new();
    full_dir.extend_from_slice(&(dir_map.len() as u32).to_le_bytes());
    for (dir, fname, enc_off) in dir_map {
        write_fstring(&mut full_dir, dir);
        full_dir.extend_from_slice(&1u32.to_le_bytes());
        write_fstring(&mut full_dir, fname);
        full_dir.extend_from_slice(&enc_off.to_le_bytes());
    }
    pak.extend_from_slice(&full_dir);

    let index_offset = pak.len() as u64;
    let mut index = Vec::new();
    write_fstring(&mut index, "../../../");
    index.extend_from_slice(&0u64.to_le_bytes());
    index.extend_from_slice(&0u32.to_le_bytes());
    index.extend_from_slice(&1u32.to_le_bytes());
    index.extend_from_slice(&full_dir_offset.to_le_bytes());
    index.extend_from_slice(&(full_dir.len() as u64).to_le_bytes());
    index.extend_from_slice(&[0u8; 20]);
    index.extend_from_slice(&(encoded_entries.len() as u32).to_le_bytes());
    index.extend_from_slice(&encoded_entries);
    index.extend_from_slice(&0u32.to_le_bytes());
    pak.extend_from_slice(&index);

    let mut footer = vec![0u8; 221];
    footer[16] = 0;
    footer[17..21].copy_from_slice(&0x5A6F_12E1u32.to_le_bytes());
    footer[21..25].copy_from_slice(&11u32.to_le_bytes());
    footer[25..33].copy_from_slice(&index_offset.to_le_bytes());
    footer[33..41].copy_from_slice(&(index.len() as u64).to_le_bytes());
    for (i, name) in method_names.iter().enumerate() {
        let base = 17 + 44 + i * 32;
        footer[base..base + name.len()].copy_from_slice(name.as_bytes());
    }
    pak.extend_from_slice(&footer);
    pak
}

#[test]
fn engine_compiles_synthetic_ue5_pak_read_only_in_isolated_worker_and_saves_library() {
    let root = temp_dir("compile");
    let game_dir = root.join("GameInstall");
    let paks_dir = game_dir.join("MyGame").join("Content").join("Paks");
    let bin_dir = game_dir.join("MyGame").join("Binaries").join("Win64");
    fs::create_dir_all(&paks_dir).unwrap();
    fs::create_dir_all(&bin_dir).unwrap();
    let exe_stub = bin_dir.join("SyntheticUE5-Win64-Shipping.exe");
    fs::write(&exe_stub, b"MZ_STUB").unwrap();

    let (cs_blobs, _) = Dx12WarmContext::compile_hlsl_corpus_with_seed(4, 4, 8810).unwrap();
    let vs_hlsl = r#"
struct VsIn { float3 pos : POSITION; float2 uv : TEXCOORD0; };
struct VsOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
VsOut main(VsIn i) { VsOut o; o.pos = float4(i.pos, 1.0); o.uv = i.uv; return o; }
"#;
    let ps_hlsl = r#"
struct PsIn { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
float4 main(PsIn i) : SV_Target0 { return float4(i.uv, 0.5, 1.0); }
"#;
    let vs_bytes = Dx12WarmContext::compile_hlsl_source(vs_hlsl, "main", "vs_5_0").unwrap();
    let ps_bytes = Dx12WarmContext::compile_hlsl_source(ps_hlsl, "main", "ps_5_0").unwrap();

    let mut lib_a = b"UE5_LIB_A".to_vec();
    for b in &cs_blobs[..2] {
        lib_a.extend_from_slice(b);
    }
    lib_a.extend_from_slice(&vs_bytes);

    let mut lib_b = b"UE5_LIB_B".to_vec();
    for b in &cs_blobs[2..] {
        lib_b.extend_from_slice(b);
    }
    lib_b.extend_from_slice(&ps_bytes);

    let pak_bytes = build_synthetic_pak_v11(&[
        ("MyGame/Content/Global.ushaderbytecode", &lib_a, "Zlib"),
        ("MyGame/Content/Game.ushaderbytecode", &lib_b, "Zstd"),
    ]);
    let pak_path = paks_dir.join("pakchunk0-Windows.pak");
    fs::write(&pak_path, &pak_bytes).unwrap();
    let pak_hash_before = blake3::hash(&fs::read(&pak_path).unwrap());

    let data_dir = root.join("data");
    let mut cfg = EngineConfig::new(data_dir.clone(), false);
    cfg.defer_initial_cache_scan = true;
    cfg.per_driver_roots_override = Some(Vec::new());
    cfg.worker_exe = Some(PathBuf::from(env!("CARGO_BIN_EXE_exo-shader-worker")));
    cfg.scheduler_limits.pause_on_battery = false;

    let engine = Engine::new(cfg);
    let rx = engine.subscribe();

    let caps = engine.capabilities();
    assert!(caps.operations.before_first_play_ue);
    assert!(caps.operations.before_first_play_dx_standalone);
    assert!(caps.operations.isolated_d3d12_worker);

    engine
        .sync_library(
            vec![HostGameInput {
                id: "steam:998877".into(),
                name: "Synthetic UE5".into(),
                install_dir: Some(game_dir.display().to_string()),
                exe: Some("SyntheticUE5-Win64-Shipping.exe".into()),
                store: Some("Steam".into()),
                anti_cheat_class: None,
                no_recorder: false,
            }],
            false,
        )
        .unwrap();

    let plan = engine.plan("steam:998877").unwrap();
    assert!(plan.can_compile);

    let final_prog = engine.compile_game("steam:998877").unwrap();
    assert_eq!(final_prog.stage, CompileStage::Done);
    assert_eq!(final_prog.found, 5);
    assert_eq!(final_prog.compiled, 5);
    assert_eq!(final_prog.failed, 0);

    let mut saw_progress = 0usize;
    while let Ok(ev) = rx.try_recv() {
        if matches!(ev, EngineEvent::Progress(_)) {
            saw_progress += 1;
        }
    }
    assert!(saw_progress >= 5, "expected live progress events");

    let snap = engine.snapshot();
    assert!(!snap.compiling);
    let game = snap.games.iter().find(|g| g.id == "steam:998877").unwrap();
    assert_eq!(game.status, GameStatus::Warmed);
    assert_eq!(game.compiled_pipelines, 5);

    let lib_path = pipeline_library_path(&data_dir, "steam:998877");
    let lib = read_pipeline_library_if_compatible(
        &lib_path,
        snap.gpu.vendor_id,
        snap.gpu.device_id,
        &snap.gpu.driver_version,
    )
    .unwrap();
    assert!(lib.is_some(), "expected compatible saved .exoplib");

    let pak_hash_after = blake3::hash(&fs::read(&pak_path).unwrap());
    assert_eq!(pak_hash_before, pak_hash_after);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn hybrid_service_coexistence_capabilities_yield_and_isolated_files() {
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    let root = temp_dir("hybrid-svc");
    let data_dir = root.join("native-data");
    let unity_dir = root.join("UnitySample");
    let unity_data = unity_dir.join("UnitySample_Data");
    fs::create_dir_all(&unity_data).unwrap();
    fs::write(unity_dir.join("UnityPlayer.dll"), b"MZ\x00\x00").unwrap();
    fs::write(unity_data.join("globalgamemanagers"), b"UNITY").unwrap();

    let svc_exe = PathBuf::from(env!("CARGO_BIN_EXE_exo-shaders-service"));
    let mut child = Command::new(&svc_exe)
        .args(["--data-dir", &data_dir.display().to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn exo-shaders-service");

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    let mut read_json = || -> Value {
        let mut line = String::new();
        let n = reader.read_line(&mut line).expect("read stdout line");
        assert!(n > 0, "unexpected EOF from service");
        serde_json::from_str(&line).expect("valid JSON line")
    };

    let ready = read_json();
    assert_eq!(ready["event"], json!("ready"));
    assert_eq!(ready["data"]["service"], json!("exo-shaders-native"));
    let first_state = read_json();
    assert_eq!(first_state["event"], json!("state"));

    let dup = Command::new(&svc_exe)
        .args(["--data-dir", &data_dir.display().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn duplicate instance");
    assert_eq!(dup.status.code(), Some(3));

    let mut rpc = |id: u64, method: &str, params: Option<Value>| -> Value {
        let req = match params {
            Some(p) => json!({ "id": id, "method": method, "params": p }),
            None => json!({ "id": id, "method": method }),
        };
        writeln!(stdin, "{req}").unwrap();
        stdin.flush().unwrap();
        loop {
            let msg = read_json();
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                return msg;
            }
        }
    };

    let caps_resp = rpc(1, "capabilities", None);
    let caps = &caps_resp["result"];
    assert_eq!(caps["families"]["unreal"]["find"], json!(true));
    assert_eq!(caps["families"]["unreal"]["compile"], json!(true));
    assert_eq!(caps["families"]["unreal"]["verify"], json!(true));
    assert_eq!(caps["families"]["unity"]["find"], json!(true));
    assert_eq!(caps["families"]["unity"]["compile"], json!(false));
    assert_eq!(caps["families"]["unity"]["verify"], json!(false));
    assert_eq!(caps["driverCache"]["inventory"], json!(true));
    assert_eq!(caps["driverCache"]["cleanOld"], json!(true));
    assert_eq!(caps["scheduling"]["busy"], json!(true));
    assert_eq!(caps["scheduling"]["yieldControl"], json!(true));

    let lib_resp = rpc(
        2,
        "exo.library",
        Some(json!({
            "games": [{
                "id": "host:unity-99",
                "name": "Unity Sample",
                "installDir": unity_dir.display().to_string(),
                "store": "Steam"
            }]
        })),
    );
    assert_eq!(lib_resp["result"]["ok"], json!(true));

    let snap_resp = rpc(3, "snapshot", None);
    assert_eq!(
        snap_resp["result"]["games"][0]["id"],
        json!("host:unity-99")
    );

    let comp_err = rpc(4, "game.compile", Some(json!({ "id": "host:unity-99" })));
    assert!(
        comp_err["error"]
            .as_str()
            .is_some_and(|e| e.to_ascii_lowercase().contains("not supported")),
        "expected not supported error, got {comp_err}"
    );
    let ver_err = rpc(5, "game.verify", Some(json!({ "id": "host:unity-99" })));
    assert!(
        ver_err["error"]
            .as_str()
            .is_some_and(|e| e.to_ascii_lowercase().contains("not supported")),
        "expected not supported error, got {ver_err}"
    );

    let yield_resp = rpc(
        6,
        "yield",
        Some(json!({ "active": true, "stop": true, "reason": "peer compiling" })),
    );
    assert_eq!(yield_resp["result"]["ok"], json!(true));
    assert_eq!(yield_resp["result"]["busy"]["yielded"], json!(true));
    assert_eq!(yield_resp["result"]["busy"]["busy"], json!(false));

    let busy_resp = rpc(7, "busy", None);
    assert_eq!(busy_resp["result"]["yielded"], json!(true));
    assert_eq!(busy_resp["result"]["busy"], json!(false));

    let unyield_resp = rpc(8, "yield", Some(json!({ "active": false })));
    assert_eq!(unyield_resp["result"]["busy"]["yielded"], json!(false));

    let shut_resp = rpc(9, "shutdown", None);
    assert_eq!(shut_resp["result"]["ok"], json!(true));
    let status = child.wait().expect("wait for service exit");
    assert!(status.success());

    assert!(data_dir.join("exo-native-snapshot.json").is_file());
    assert!(!data_dir.join("exo-snapshot.json").exists());
    let _ = fs::remove_dir_all(&root);
}
