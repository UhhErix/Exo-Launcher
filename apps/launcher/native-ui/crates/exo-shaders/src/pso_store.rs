use crate::policy::{
    AntiCheatDetection, RecorderConsent, RouteDecision, RouteKind, evaluate_route,
};
pub use crate::pso_format::*;
use std::fs;
use std::path::{Path, PathBuf};

pub fn discover_default_recorder_dll() -> Option<PathBuf> {
    let cur = std::env::current_exe().ok()?;
    if let Some(dir) = cur.parent() {
        let direct = dir.join(RECORDER_SOURCE_DLL_NAME);
        if direct.is_file() {
            return Some(direct);
        }
        if let Some(parent) = dir.parent() {
            let sibling = parent.join(RECORDER_SOURCE_DLL_NAME);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    None
}

pub struct RecorderSessionGuard {
    game_dir: PathBuf,
    manifest: RecorderManifest,
}

impl RecorderSessionGuard {
    pub fn begin(
        game_dir: &Path,
        source_dll: &Path,
        config: &RecorderConfig,
        detection: &AntiCheatDetection,
        consent: RecorderConsent,
        game_running: bool,
    ) -> Result<Self, String> {
        let manifest = deploy_recorder(
            game_dir,
            source_dll,
            config,
            detection,
            consent,
            game_running,
        )?;
        Ok(Self {
            game_dir: game_dir.to_path_buf(),
            manifest,
        })
    }

    pub fn manifest(&self) -> &RecorderManifest {
        &self.manifest
    }

    pub fn finish(self, game_running: bool) -> Result<bool, String> {
        let dir = self.game_dir.clone();
        std::mem::forget(self);
        remove_recorder(&dir, game_running)
    }
}

impl Drop for RecorderSessionGuard {
    fn drop(&mut self) {
        let _ = remove_recorder(&self.game_dir, false);
    }
}

fn file_blake3_hex(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("read {} failed: {e}", path.display()))?;
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

pub fn is_recorder_deployed(game_dir: &Path) -> bool {
    game_dir.join(RECORDER_CONFIG_NAME).exists() || game_dir.join(RECORDER_MANIFEST_NAME).exists()
}

pub fn deploy_recorder(
    game_dir: &Path,
    source_dll: &Path,
    config: &RecorderConfig,
    detection: &AntiCheatDetection,
    consent: RecorderConsent,
    game_running: bool,
) -> Result<RecorderManifest, String> {
    let decision = evaluate_route(
        detection,
        RouteKind::RecorderProxy,
        consent,
        game_running,
        true,
    );
    if !decision.is_permitted() {
        return Err(match decision {
            RouteDecision::Denied { reason } => reason,
            _ => "Recorder deployment denied by policy.".into(),
        });
    }
    if !game_dir.is_dir() {
        return Err("Game directory does not exist.".into());
    }
    if !source_dll.is_file() {
        return Err("Recorder DLL binary is missing.".into());
    }

    let dst_dll = game_dir.join(RECORDER_DLL_NAME);
    let dst_cfg = game_dir.join(RECORDER_CONFIG_NAME);
    let dst_manifest = game_dir.join(RECORDER_MANIFEST_NAME);

    if dst_dll.exists() {
        let owned = fs::read_to_string(&dst_manifest)
            .ok()
            .and_then(|s| serde_json::from_str::<RecorderManifest>(&s).ok())
            .and_then(|m| {
                file_blake3_hex(&dst_dll)
                    .ok()
                    .map(|actual| actual == m.dll_blake3)
            })
            .unwrap_or(false);
        if !owned {
            return Err(
                "A non-Exo d3d12.dll already exists beside this game; refusing to overwrite."
                    .into(),
            );
        }
    }

    let dll_bytes = fs::read(source_dll).map_err(|e| format!("read recorder DLL failed: {e}"))?;
    let dll_hash = blake3::hash(&dll_bytes).to_hex().to_string();
    let cfg_bytes =
        serde_json::to_vec_pretty(config).map_err(|e| format!("serialize config failed: {e}"))?;
    let cfg_hash = blake3::hash(&cfg_bytes).to_hex().to_string();

    let manifest = RecorderManifest {
        version: 1,
        game_id: config.game_id.clone(),
        dll_blake3: dll_hash,
        config_blake3: cfg_hash,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| format!("serialize manifest failed: {e}"))?;

    fs::write(&dst_manifest, &manifest_bytes)
        .map_err(|e| format!("write recorder manifest failed: {e}"))?;
    if let Err(e) = fs::write(&dst_dll, &dll_bytes) {
        let _ = fs::remove_file(&dst_manifest);
        return Err(format!("write recorder DLL failed: {e}"));
    }
    if let Err(e) = fs::write(&dst_cfg, &cfg_bytes) {
        let _ = fs::remove_file(&dst_dll);
        let _ = fs::remove_file(&dst_manifest);
        return Err(format!("write recorder config failed: {e}"));
    }
    Ok(manifest)
}

pub fn remove_recorder(game_dir: &Path, game_running: bool) -> Result<bool, String> {
    if game_running {
        return Err("Game is currently running; remove the recorder after exit.".into());
    }
    let dst_dll = game_dir.join(RECORDER_DLL_NAME);
    let dst_cfg = game_dir.join(RECORDER_CONFIG_NAME);
    let dst_manifest = game_dir.join(RECORDER_MANIFEST_NAME);

    let mut removed_any = false;
    let manifest = fs::read_to_string(&dst_manifest)
        .ok()
        .and_then(|s| serde_json::from_str::<RecorderManifest>(&s).ok());

    if dst_dll.exists()
        && let Some(ref m) = manifest
        && let Ok(actual) = file_blake3_hex(&dst_dll)
        && actual == m.dll_blake3
    {
        fs::remove_file(&dst_dll).map_err(|e| format!("remove recorder DLL failed: {e}"))?;
        removed_any = true;
    }
    if dst_cfg.exists() {
        fs::remove_file(&dst_cfg).map_err(|e| format!("remove recorder config failed: {e}"))?;
        removed_any = true;
    }
    if dst_manifest.exists() {
        fs::remove_file(&dst_manifest)
            .map_err(|e| format!("remove recorder manifest failed: {e}"))?;
        removed_any = true;
    }
    Ok(removed_any)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{AntiCheatClass, resolve_anti_cheat_full};
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "exo-pso-store-{tag}-{}-{}",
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
    fn exopso_round_trip_dedups_and_tolerates_truncated_tail() {
        let dir = temp_dir("exopso");
        let path = dir.join("game.exopso");
        let rs = vec![1u8, 2, 3, 4];
        let cs = vec![9u8; 64];
        let key = compute_pso_key(&rs, &cs, 0);
        let rec = RecordedPsoRecord {
            key_hex: key.clone(),
            kind: RecordedPsoKind::Compute,
            root_sig_blob: rs,
            vs: Vec::new(),
            ps: Vec::new(),
            ds: Vec::new(),
            hs: Vec::new(),
            gs: Vec::new(),
            cs,
            graphics_state: None,
            node_mask: 0,
        };
        append_pso_record(&path, &rec).unwrap();
        append_pso_record(&path, &rec).unwrap();
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(&[0xFF, 0x00, 0x00, 0x00, 1, 2, 3]).unwrap();
        drop(f);

        let loaded = read_pso_records(&path).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].key_hex, key);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hostile_exopso_inputs_never_panic() {
        for sample in [
            &b""[..],
            &b"EXOPSO01"[..],
            &b"WRONGMAGIC123456"[..],
            &b"EXOPSO01\xff\xff\xff\xff00000000"[..],
            &b"EXOPSO01\x04\x00\x00\x0012345678abcd"[..],
        ] {
            let _ = parse_pso_records_bytes(sample);
        }
    }

    #[test]
    fn deploy_enforces_anticheat_consent_running_and_foreign_dll_safety() {
        let dir = temp_dir("deploy");
        let game_dir = dir.join("game");
        fs::create_dir_all(&game_dir).unwrap();
        let src_dll = dir.join(RECORDER_SOURCE_DLL_NAME);
        fs::write(&src_dll, b"EXO_FAKE_D3D12_RECORDER_BYTES").unwrap();

        let cfg = RecorderConfig {
            version: 1,
            enabled: true,
            game_id: "steam:1343240".into(),
            mode: RecorderMode::RecordAndWarm,
            record_path: dir.join("rec.exopso").display().to_string(),
            library_path: dir.join("lib.exoplib").display().to_string(),
            expected_adapter_vendor: 0x10DE,
            expected_adapter_device: 0x2484,
            expected_driver_version: "621.40".into(),
            max_recorded_psos: DEFAULT_MAX_RECORDED_PSOS,
            stats_path: None,
        };
        let full_consent = RecorderConsent {
            host_clean: true,
            player_consented: true,
            exo_started_session: true,
        };

        for denied in [
            AntiCheatClass::CompetitivePvpOnline,
            AntiCheatClass::OnlineNonCompetitivePve,
            AntiCheatClass::Unknown,
        ] {
            let det = resolve_anti_cheat_full(
                "steam:1343240",
                Some("Steam"),
                Some(denied),
                false,
                &game_dir,
                None,
            );
            assert!(deploy_recorder(&game_dir, &src_dll, &cfg, &det, full_consent, false).is_err());
            assert!(!is_recorder_deployed(&game_dir));
        }

        let clean_det = resolve_anti_cheat_full(
            "steam:1343240",
            Some("Steam"),
            Some(AntiCheatClass::OfflineAntiCheat),
            false,
            &game_dir,
            None,
        );
        assert!(
            deploy_recorder(
                &game_dir,
                &src_dll,
                &cfg,
                &clean_det,
                RecorderConsent::denied(),
                false
            )
            .is_err()
        );
        assert!(
            deploy_recorder(&game_dir, &src_dll, &cfg, &clean_det, full_consent, true).is_err()
        );

        let foreign = game_dir.join(RECORDER_DLL_NAME);
        fs::write(&foreign, b"FOREIGN_MOD_D3D12").unwrap();
        assert!(
            deploy_recorder(&game_dir, &src_dll, &cfg, &clean_det, full_consent, false).is_err()
        );
        fs::remove_file(&foreign).unwrap();

        let manifest = deploy_recorder(&game_dir, &src_dll, &cfg, &clean_det, full_consent, false)
            .expect("offline closed consented Exo session deploys cleanly");
        assert!(is_recorder_deployed(&game_dir));
        assert_eq!(manifest.game_id, "steam:1343240");

        assert!(remove_recorder(&game_dir, true).is_err());
        assert!(remove_recorder(&game_dir, false).unwrap());
        assert!(!is_recorder_deployed(&game_dir));
        assert!(!game_dir.join(RECORDER_DLL_NAME).exists());

        {
            let guard = RecorderSessionGuard::begin(
                &game_dir,
                &src_dll,
                &cfg,
                &clean_det,
                full_consent,
                false,
            )
            .expect("session guard deploys");
            assert_eq!(guard.manifest().game_id, "steam:1343240");
            assert!(is_recorder_deployed(&game_dir));
            assert!(game_dir.join(RECORDER_DLL_NAME).is_file());
        }
        assert!(!is_recorder_deployed(&game_dir));
        assert!(!game_dir.join(RECORDER_DLL_NAME).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
