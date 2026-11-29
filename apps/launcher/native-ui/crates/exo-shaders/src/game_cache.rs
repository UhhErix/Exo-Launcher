use crate::fossilize::{FossilizeArchiveInfo, inspect_fossilize_archive};
use crate::policy::{AntiCheatClass, AntiCheatDetection, resolve_anti_cheat_full};
use crate::ue_archive::{UePakHeader, UeUtocHeader, inspect_pak_header, inspect_utoc_header};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineFamily {
    Unreal4,
    Unreal5,
    SteamFossilize,
    Unity,
    Godot,
    CallOfDuty,
    Frostbite,
    Source2,
    IdTech,
    GenericDx,
    Unknown,
}

impl EngineFamily {
    pub const ALL: [Self; 11] = [
        Self::Unreal5,
        Self::Unreal4,
        Self::SteamFossilize,
        Self::Unity,
        Self::Source2,
        Self::Frostbite,
        Self::IdTech,
        Self::Godot,
        Self::CallOfDuty,
        Self::GenericDx,
        Self::Unknown,
    ];

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Unreal5 => "Unreal Engine 5",
            Self::Unreal4 => "Unreal Engine 4",
            Self::SteamFossilize => "Vulkan (Steam Fossilize)",
            Self::Unity => "Unity",
            Self::Godot => "Godot",
            Self::CallOfDuty => "IW Engine (Call of Duty)",
            Self::Frostbite => "Frostbite",
            Self::Source2 => "Source 2",
            Self::IdTech => "id Tech",
            Self::GenericDx => "DirectX",
            Self::Unknown => "Unknown engine",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrecacheKind {
    UePak,
    UeIoStore,
    UePipelineCache,
    UeShaderBytecode,
    SteamFossilize,
    UnityShaderCache,
    GodotShaderCache,
    CallOfDutyPsoLib,
    FrostbiteCache,
    Source2Cache,
    IdTechVkCache,
    Dx12PipelineLibrary,
    StandaloneDxBytecode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrecacheArtifact {
    pub path: String,
    pub kind: PrecacheKind,
    pub bytes: u64,
    pub modified_unix_secs: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrecompileInvalidationReason {
    DriverUpdated,
    AdapterChanged,
    GameBuildChanged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrecompileNotice {
    pub game_id: String,
    pub game_name: String,
    pub engine: EngineFamily,
    pub reason: PrecompileInvalidationReason,
    pub prompt: String,
    pub can_auto_prepare: bool,
    pub requires_user_launch: bool,
    pub precache_file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameShaderProfile {
    pub id: String,
    pub name: String,
    pub store: String,
    pub install_dir: String,
    pub exe: Option<String>,
    pub engine: EngineFamily,
    pub anti_cheat: AntiCheatDetection,
    pub pak_count: usize,
    pub utoc_count: usize,
    pub shader_cache_files: usize,
    pub shader_cache_bytes: u64,
    pub precache_artifacts: Vec<PrecacheArtifact>,
    pub fossilize_archives: Vec<FossilizeArchiveInfo>,
    pub sample_pak: Option<UePakHeader>,
    pub sample_utoc: Option<UeUtocHeader>,
    pub estimated_pipelines: usize,
    pub scan_us: u64,
}

pub fn scan_game_directory(
    id: &str,
    name: &str,
    install_dir: &Path,
    host_class: Option<AntiCheatClass>,
    steam_shadercache_dir: Option<&Path>,
) -> GameShaderProfile {
    scan_game_directory_full(
        id,
        name,
        "Exo Launcher",
        install_dir,
        None,
        host_class,
        false,
        steam_shadercache_dir,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn scan_game_directory_full(
    id: &str,
    name: &str,
    store: &str,
    install_dir: &Path,
    known_exe: Option<&Path>,
    host_class: Option<AntiCheatClass>,
    host_no_recorder: bool,
    steam_shadercache_dir: Option<&Path>,
) -> GameShaderProfile {
    let start = Instant::now();
    let mut scan = WalkAccum::default();
    walk_game(install_dir, 0, &mut scan);

    let chosen_exe = known_exe
        .filter(|p| p.is_file())
        .map(|p| p.display().to_string())
        .or_else(|| scan.best_exe.as_ref().map(|(_, p)| p.display().to_string()));

    let anti_cheat = resolve_anti_cheat_full(
        id,
        Some(store),
        host_class,
        host_no_recorder,
        install_dir,
        chosen_exe.as_deref(),
    );

    let mut fossilize_archives = scan.fossilize_archives;
    if let Some(sc_dir) = steam_shadercache_dir
        && sc_dir.exists()
    {
        collect_fossilize(sc_dir, 0, &mut fossilize_archives);
    }

    let engine = if scan.utoc_count > 0 {
        EngineFamily::Unreal5
    } else if scan.pak_count > 0 {
        if scan.sample_pak.as_ref().is_some_and(|p| p.version >= 11) {
            EngineFamily::Unreal5
        } else {
            EngineFamily::Unreal4
        }
    } else if scan.has_cod {
        EngineFamily::CallOfDuty
    } else if scan.has_frostbite {
        EngineFamily::Frostbite
    } else if scan.has_idtech {
        EngineFamily::IdTech
    } else if scan.has_godot {
        EngineFamily::Godot
    } else if scan.has_unity {
        EngineFamily::Unity
    } else if scan.has_source2 {
        EngineFamily::Source2
    } else if fossilize_archives.iter().any(|a| a.valid) {
        EngineFamily::SteamFossilize
    } else if scan.shader_cache_files > 0 {
        EngineFamily::GenericDx
    } else {
        EngineFamily::Unknown
    };

    let estimated_pipelines = estimate_pipelines(
        scan.pak_count,
        scan.utoc_count,
        &scan.precache_artifacts,
        &fossilize_archives,
    );

    GameShaderProfile {
        id: id.into(),
        name: name.into(),
        store: store.into(),
        install_dir: install_dir.display().to_string(),
        exe: chosen_exe,
        engine,
        anti_cheat,
        pak_count: scan.pak_count,
        utoc_count: scan.utoc_count,
        shader_cache_files: scan.shader_cache_files,
        shader_cache_bytes: scan.shader_cache_bytes,
        precache_artifacts: scan.precache_artifacts,
        fossilize_archives,
        sample_pak: scan.sample_pak,
        sample_utoc: scan.sample_utoc,
        estimated_pipelines,
        scan_us: start.elapsed().as_micros() as u64,
    }
}

#[derive(Default)]
struct WalkAccum {
    visited: usize,
    pak_count: usize,
    utoc_count: usize,
    shader_cache_files: usize,
    shader_cache_bytes: u64,
    precache_artifacts: Vec<PrecacheArtifact>,
    fossilize_archives: Vec<FossilizeArchiveInfo>,
    sample_pak: Option<UePakHeader>,
    sample_utoc: Option<UeUtocHeader>,
    best_exe: Option<(i32, PathBuf)>,
    has_unity: bool,
    has_godot: bool,
    has_cod: bool,
    has_frostbite: bool,
    has_source2: bool,
    has_idtech: bool,
}

fn estimate_pipelines(
    pak_count: usize,
    utoc_count: usize,
    artifacts: &[PrecacheArtifact],
    foz: &[FossilizeArchiveInfo],
) -> usize {
    let foz_est: usize = foz
        .iter()
        .filter(|a| a.valid)
        .map(|a| {
            if a.entry_count > 0 {
                a.entry_count
            } else {
                (a.file_bytes / 4096).max(1) as usize
            }
        })
        .sum();
    let standalone_dx: usize = artifacts
        .iter()
        .filter(|a| a.kind == PrecacheKind::StandaloneDxBytecode)
        .count();
    let ue_caches: usize = artifacts
        .iter()
        .filter(|a| {
            matches!(
                a.kind,
                PrecacheKind::UePipelineCache | PrecacheKind::UeShaderBytecode
            )
        })
        .count();
    let other_caches = artifacts
        .len()
        .saturating_sub(standalone_dx)
        .saturating_sub(ue_caches)
        .saturating_sub(pak_count)
        .saturating_sub(utoc_count);
    standalone_dx
        + (ue_caches * 64)
        + (pak_count * 120)
        + (utoc_count * 250)
        + (other_caches * 40)
        + foz_est
}

fn score_game_exe(name_lower: &str, bytes: u64, depth: usize) -> Option<i32> {
    if !name_lower.ends_with(".exe") {
        return None;
    }
    for skip in [
        "unins",
        "crashreport",
        "crashpad",
        "ueprereq",
        "vcredist",
        "dxsetup",
        "dotnet",
        "launcher",
        "updater",
        "setup",
        "easyanticheat",
        "battleye",
        "beservice",
        "belauncher",
        "_be.exe",
        "_eac.exe",
        "start_protected_game",
        "cef",
        "webview",
    ] {
        if name_lower.contains(skip) {
            return None;
        }
    }
    let mut score = 10i32;
    if name_lower.ends_with("-win64-shipping.exe") {
        score += 100;
    }
    if depth <= 1 {
        score += 20;
    }
    if bytes > 10 * 1024 * 1024 {
        score += 30;
    } else if bytes > 1024 * 1024 {
        score += 10;
    }
    Some(score)
}

fn push_artifact(
    scan: &mut WalkAccum,
    path: &Path,
    kind: PrecacheKind,
    bytes: u64,
    modified: Option<u64>,
) {
    scan.shader_cache_files += 1;
    scan.shader_cache_bytes = scan.shader_cache_bytes.saturating_add(bytes);
    if scan.precache_artifacts.len() < 256 {
        scan.precache_artifacts.push(PrecacheArtifact {
            path: path.display().to_string(),
            kind,
            bytes,
            modified_unix_secs: modified,
        });
    }
}

fn walk_game(dir: &Path, depth: usize, scan: &mut WalkAccum) {
    if depth > 6 || scan.visited > 8192 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        scan.visited += 1;
        if scan.visited > 8192 {
            return;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if ft.is_dir() {
            if name == "shaders_pc" {
                scan.has_source2 = true;
            } else if matches!(
                name.as_str(),
                "cod22" | "cod23" | "cod24" | "cod25" | "cod26"
            ) {
                scan.has_cod = true;
            } else if name == "shader_cache"
                && dir.to_string_lossy().to_ascii_lowercase().contains("godot")
            {
                scan.has_godot = true;
            }
            walk_game(&path, depth + 1, scan);
        } else if ft.is_file() {
            let (bytes, modified) = entry
                .metadata()
                .map(|m| {
                    let mod_s = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs());
                    (m.len(), mod_s)
                })
                .unwrap_or((0, None));

            if let Some(score) = score_game_exe(&name, bytes, depth)
                && scan.best_exe.as_ref().is_none_or(|(best, _)| score > *best)
            {
                scan.best_exe = Some((score, path.clone()));
            }

            if name == "unityplayer.dll" || name == "globalgamemanagers" {
                scan.has_unity = true;
            } else if name == "godot.windows.editor.x86_64.exe"
                || (name.starts_with("godot") && name.ends_with(".dll"))
            {
                scan.has_godot = true;
            } else if name.starts_with("idtech") || name.contains("vkpipelinecache") {
                scan.has_idtech = true;
            } else if name.ends_with(".toc")
                && dir
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("data"))
            {
                scan.has_frostbite = true;
            }

            if name.ends_with(".pak") {
                if let Some(hdr) = inspect_pak_header(&path) {
                    scan.pak_count += 1;
                    if scan.sample_pak.is_none() {
                        scan.sample_pak = Some(hdr);
                    }
                    push_artifact(scan, &path, PrecacheKind::UePak, bytes, modified);
                }
            } else if name.ends_with(".utoc") {
                if let Some(hdr) = inspect_utoc_header(&path) {
                    scan.utoc_count += 1;
                    if scan.sample_utoc.is_none() {
                        scan.sample_utoc = Some(hdr);
                    }
                    push_artifact(scan, &path, PrecacheKind::UeIoStore, bytes, modified);
                }
            } else if name.ends_with(".upipelinecache") || name.ends_with(".ushaderprecache") {
                push_artifact(scan, &path, PrecacheKind::UePipelineCache, bytes, modified);
            } else if name.ends_with(".ushaderbytecode") {
                push_artifact(scan, &path, PrecacheKind::UeShaderBytecode, bytes, modified);
            } else if name.ends_with(".psolib") {
                let lower_path = path.to_string_lossy().to_ascii_lowercase();
                let kind = if scan.has_cod || lower_path.contains("cod") {
                    scan.has_cod = true;
                    PrecacheKind::CallOfDutyPsoLib
                } else {
                    PrecacheKind::Dx12PipelineLibrary
                };
                push_artifact(scan, &path, kind, bytes, modified);
            } else if name.ends_with(".plib") || name == "shader.cache2" || name == "psocache.bin" {
                push_artifact(
                    scan,
                    &path,
                    PrecacheKind::Dx12PipelineLibrary,
                    bytes,
                    modified,
                );
            } else if name.ends_with(".pcdx12") || name.ends_with(".psocache") {
                scan.has_frostbite = true;
                push_artifact(scan, &path, PrecacheKind::FrostbiteCache, bytes, modified);
            } else if name.contains("vkpipelinecache") || name.ends_with(".vkcache") {
                push_artifact(scan, &path, PrecacheKind::IdTechVkCache, bytes, modified);
            } else if name.ends_with(".scache") {
                scan.has_godot = true;
                push_artifact(scan, &path, PrecacheKind::GodotShaderCache, bytes, modified);
            } else if name.ends_with(".graphicsstate") || name.contains("shadervariant") {
                scan.has_unity = true;
                push_artifact(scan, &path, PrecacheKind::UnityShaderCache, bytes, modified);
            } else if name.ends_with(".foz") {
                if let Some(info) = inspect_fossilize_archive(&path) {
                    if info.valid {
                        push_artifact(scan, &path, PrecacheKind::SteamFossilize, bytes, modified);
                    }
                    if scan.fossilize_archives.len() < 64 {
                        scan.fossilize_archives.push(info);
                    }
                }
            } else if name.ends_with(".vpk") {
                if has_vpk_magic(&path) {
                    scan.has_source2 = true;
                }
            } else if name.ends_with(".vcs") {
                scan.has_source2 = true;
                push_artifact(scan, &path, PrecacheKind::Source2Cache, bytes, modified);
            } else if name.ends_with(".cso") || name.ends_with(".dxil") || name.ends_with(".dxbc") {
                let kind = if scan.has_source2 {
                    PrecacheKind::Source2Cache
                } else {
                    PrecacheKind::StandaloneDxBytecode
                };
                push_artifact(scan, &path, kind, bytes, modified);
            }
        }
    }
}

fn has_vpk_magic(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    use std::io::Read;
    f.read_exact(&mut magic).is_ok() && u32::from_le_bytes(magic) == 0x55AA_1234
}

fn collect_fossilize(dir: &Path, depth: usize, out: &mut Vec<FossilizeArchiveInfo>) {
    if depth > 4 || out.len() >= 64 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            collect_fossilize(&path, depth + 1, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("foz"))
            && let Some(info) = inspect_fossilize_archive(&path)
        {
            out.push(info);
        }
    }
}

pub fn classify_status_label(profile: &GameShaderProfile) -> (&'static str, &'static str) {
    let has_valid_foz = profile.fossilize_archives.iter().any(|a| a.valid);
    let has_ue_or_dx = profile.precache_artifacts.iter().any(|a| {
        matches!(
            a.kind,
            PrecacheKind::UeShaderBytecode
                | PrecacheKind::UePipelineCache
                | PrecacheKind::StandaloneDxBytecode
                | PrecacheKind::UePak
                | PrecacheKind::UeIoStore
        )
    });
    if has_ue_or_dx || has_valid_foz {
        ("ready", "Ready to compile from game files")
    } else if matches!(
        profile.anti_cheat.class,
        AntiCheatClass::CompetitivePvpOnline | AntiCheatClass::Unknown
    ) {
        ("managed", "Driver cache managed (no recorder — anti-cheat)")
    } else {
        ("unsupported", "No supported shader archives found yet")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_cef_pak_is_not_misclassified_as_unreal() {
        let root = std::env::temp_dir().join(format!(
            "exo-cef-pak-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let locales = root.join("cef").join("locales");
        fs::create_dir_all(&locales).unwrap();
        fs::write(locales.join("en-US.pak"), b"NOT_UNREAL_CHROME_PAK_BYTES").unwrap();

        let prof = scan_game_directory(
            "custom:cef",
            "CefApp",
            &root,
            Some(AntiCheatClass::OfflineAntiCheat),
            None,
        );
        assert_eq!(prof.pak_count, 0);
        assert_eq!(prof.engine, EngineFamily::Unknown);

        let _ = fs::remove_dir_all(&root);
    }
}
