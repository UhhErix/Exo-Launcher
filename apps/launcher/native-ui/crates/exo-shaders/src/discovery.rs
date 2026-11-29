use crate::policy::AntiCheatClass;
use crate::types::HostGameInput;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_MANIFEST_BYTES: u64 = 8 * 1024 * 1024;
const MAX_VDF_TOKENS: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredGame {
    pub id: String,
    pub name: String,
    pub store: String,
    pub install_dir: PathBuf,
    pub exe: Option<PathBuf>,
    pub steam_shadercache_dir: Option<PathBuf>,
    pub host_anti_cheat_class: Option<AntiCheatClass>,
    pub host_no_recorder: bool,
}

pub fn validate_game_folder(folder: &Path) -> Result<(), String> {
    let raw = folder.to_string_lossy();
    if raw.trim().is_empty() {
        return Err("Pick the game's own install folder.".into());
    }
    if !folder.is_absolute() {
        return Err("Game folder must be an absolute path.".into());
    }
    for comp in folder.components() {
        if matches!(comp, std::path::Component::ParentDir) {
            return Err("Game folder path may not contain parent traversal.".into());
        }
    }
    let normalized = raw.replace('/', "\\");
    let trimmed = normalized.trim_end_matches('\\');
    if trimmed.len() <= 2 || trimmed.ends_with(':') {
        return Err(format!(
            "{trimmed}\\ is a whole drive: pick the game's own folder."
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    for forbidden in [
        "c:\\windows",
        "c:\\program files",
        "c:\\program files (x86)",
        "c:\\users",
        "c:\\programdata",
    ] {
        if lower == forbidden {
            return Err(format!(
                "{trimmed} is a system folder: pick the game's own folder."
            ));
        }
    }
    if lower.ends_with("\\steamapps\\common") || lower.ends_with("\\steamapps") {
        return Err("Pick a single game's folder, not the whole Steam library folder.".into());
    }
    if !folder.is_dir() {
        return Err("Game folder does not exist.".into());
    }
    Ok(())
}

pub fn normalize_dir_key(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = resolved.to_string_lossy().replace('/', "\\");
    let stripped = s.strip_prefix("\\\\?\\").unwrap_or(&s);
    stripped.trim_end_matches('\\').to_ascii_lowercase()
}

pub fn parse_vdf_kv_pairs(input: &str) -> Vec<(String, String)> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && tokens.len() < MAX_VDF_TOKENS {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'{' {
            tokens.push(VdfToken::Open);
            i += 1;
            continue;
        }
        if b == b'}' {
            tokens.push(VdfToken::Close);
            i += 1;
            continue;
        }
        if b == b'"' {
            i += 1;
            let mut s = String::new();
            while i < bytes.len() && s.len() < 4096 {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    let next = bytes[i + 1];
                    match next {
                        b'\\' => s.push('\\'),
                        b'"' => s.push('"'),
                        b'n' => s.push('\n'),
                        b't' => s.push('\t'),
                        other => s.push(other as char),
                    }
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    s.push(bytes[i] as char);
                    i += 1;
                }
            }
            tokens.push(VdfToken::Str(s));
            continue;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'{'
            && bytes[i] != b'}'
            && bytes[i] != b'"'
        {
            i += 1;
        }
        if i > start {
            tokens.push(VdfToken::Str(
                String::from_utf8_lossy(&bytes[start..i]).into_owned(),
            ));
        }
    }

    let mut pairs = Vec::new();
    let mut idx = 0usize;
    while idx + 1 < tokens.len() {
        if let (VdfToken::Str(k), VdfToken::Str(v)) = (&tokens[idx], &tokens[idx + 1]) {
            pairs.push((k.clone(), v.clone()));
            idx += 2;
        } else {
            idx += 1;
        }
    }
    pairs
}

enum VdfToken {
    Open,
    Close,
    Str(String),
}

pub fn parse_steam_library_folders_vdf(content: &str) -> Vec<PathBuf> {
    let mut libs = Vec::new();
    let mut seen = HashSet::new();
    for (k, v) in parse_vdf_kv_pairs(content) {
        if k.eq_ignore_ascii_case("path") && !v.trim().is_empty() {
            let p = PathBuf::from(v.trim());
            let key = p.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                libs.push(p);
            }
        }
    }
    libs
}

pub fn parse_steam_appmanifest_acf(content: &str, steam_library: &Path) -> Option<DiscoveredGame> {
    let mut app_id = None;
    let mut name = None;
    let mut install_dir = None;
    for (k, v) in parse_vdf_kv_pairs(content) {
        if k.eq_ignore_ascii_case("appid") && app_id.is_none() {
            app_id = Some(v);
        } else if k.eq_ignore_ascii_case("name") && name.is_none() {
            name = Some(v);
        } else if k.eq_ignore_ascii_case("installdir") && install_dir.is_none() {
            install_dir = Some(v);
        }
    }
    let app_id = app_id?;
    if !app_id.chars().all(|c| c.is_ascii_digit()) || app_id.is_empty() {
        return None;
    }
    if app_id == "228980" {
        return None;
    }
    let rel_dir = install_dir?;
    if rel_dir.contains("..") || rel_dir.contains('/') || rel_dir.contains('\\') {
        return None;
    }
    let full_dir = steam_library
        .join("steamapps")
        .join("common")
        .join(&rel_dir);
    if !full_dir.is_dir() {
        return None;
    }
    let sc_dir = steam_library
        .join("steamapps")
        .join("shadercache")
        .join(&app_id);
    let steam_shadercache_dir = if sc_dir.is_dir() { Some(sc_dir) } else { None };
    Some(DiscoveredGame {
        id: format!("steam:{app_id}"),
        name: name.unwrap_or(rel_dir),
        store: "Steam".into(),
        install_dir: full_dir,
        exe: None,
        steam_shadercache_dir,
        host_anti_cheat_class: None,
        host_no_recorder: false,
    })
}

fn read_bounded_utf8(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_MANIFEST_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

pub fn discover_steam_games_from_root(steam_root: &Path) -> Vec<DiscoveredGame> {
    let mut libraries = Vec::new();
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Some(txt) = read_bounded_utf8(&vdf_path) {
        libraries = parse_steam_library_folders_vdf(&txt);
    }
    if !libraries
        .iter()
        .any(|p| normalize_dir_key(p) == normalize_dir_key(steam_root))
    {
        libraries.insert(0, steam_root.to_path_buf());
    }

    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            if let Some(txt) = read_bounded_utf8(&entry.path())
                && let Some(game) = parse_steam_appmanifest_acf(&txt, &lib)
                && seen_ids.insert(game.id.clone())
            {
                out.push(game);
            }
        }
    }
    out
}

pub fn discover_epic_games_from_manifests(manifests_dir: &Path) -> Vec<DiscoveredGame> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(manifests_dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_none_or(|e| !e.eq_ignore_ascii_case("item"))
        {
            continue;
        }
        let Some(raw) = read_bounded_utf8(&path) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if v.get("bIsIncompleteInstall")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(app_name) = v.get("AppName").and_then(Value::as_str) else {
            continue;
        };
        let Some(install_loc) = v.get("InstallLocation").and_then(Value::as_str) else {
            continue;
        };
        let install_dir = PathBuf::from(install_loc);
        if validate_game_folder(&install_dir).is_err() {
            continue;
        }
        let title = v
            .get("DisplayName")
            .and_then(Value::as_str)
            .unwrap_or(app_name)
            .to_string();
        let exe = v
            .get("LaunchExecutable")
            .and_then(Value::as_str)
            .map(|rel| install_dir.join(rel))
            .filter(|p| p.is_file());
        out.push(DiscoveredGame {
            id: format!("epic:{app_name}"),
            name: title,
            store: "Epic Games".into(),
            install_dir,
            exe,
            steam_shadercache_dir: None,
            host_anti_cheat_class: None,
            host_no_recorder: false,
        });
    }
    out
}

pub fn discover_legendary_games(installed_json: &Path) -> Vec<DiscoveredGame> {
    let mut out = Vec::new();
    let Some(raw) = read_bounded_utf8(installed_json) else {
        return out;
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) else {
        return out;
    };
    for (app_name, val) in map {
        let Some(install_path) = val.get("install_path").and_then(Value::as_str) else {
            continue;
        };
        let install_dir = PathBuf::from(install_path);
        if validate_game_folder(&install_dir).is_err() {
            continue;
        }
        let title = val
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(&app_name)
            .to_string();
        let exe = val
            .get("executable")
            .and_then(Value::as_str)
            .map(|rel| install_dir.join(rel))
            .filter(|p| p.is_file());
        out.push(DiscoveredGame {
            id: format!("epic:{app_name}"),
            name: title,
            store: "Epic Games".into(),
            install_dir,
            exe,
            steam_shadercache_dir: None,
            host_anti_cheat_class: None,
            host_no_recorder: false,
        });
    }
    out
}

pub fn discover_local_store_games() -> Vec<DiscoveredGame> {
    let mut all = Vec::new();
    for steam_root in [r"C:\Program Files (x86)\Steam", r"C:\Program Files\Steam"] {
        let p = Path::new(steam_root);
        if p.is_dir() {
            all.extend(discover_steam_games_from_root(p));
        }
    }
    if let Ok(program_data) = env::var("PROGRAMDATA") {
        let epic_manifests = PathBuf::from(program_data)
            .join("Epic")
            .join("EpicGamesLauncher")
            .join("Data")
            .join("Manifests");
        if epic_manifests.is_dir() {
            all.extend(discover_epic_games_from_manifests(&epic_manifests));
        }
    }
    if let Ok(local) = env::var("LOCALAPPDATA") {
        let base = PathBuf::from(&local);
        for candidate in [
            base.join("ExoLauncher")
                .join("legendary")
                .join("installed.json"),
            base.join("ExoLauncher")
                .join("tools")
                .join("legendary")
                .join("installed.json"),
            base.join("legendary").join("installed.json"),
        ] {
            if candidate.is_file() {
                all.extend(discover_legendary_games(&candidate));
            }
        }
    }
    if let Ok(profile) = env::var("USERPROFILE") {
        let leg = PathBuf::from(profile)
            .join(".config")
            .join("legendary")
            .join("installed.json");
        if leg.is_file() {
            all.extend(discover_legendary_games(&leg));
        }
    }
    dedupe_discovered(all)
}

pub fn merge_host_and_local_games(
    local: Vec<DiscoveredGame>,
    host: &[HostGameInput],
) -> (Vec<DiscoveredGame>, Vec<(String, String, String)>) {
    let mut by_dir: HashMap<String, DiscoveredGame> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for game in local {
        let key = normalize_dir_key(&game.install_dir);
        by_dir.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            game
        });
    }

    let mut refused = Vec::new();
    let mut seen_host_ids = HashSet::new();
    for item in host {
        if item.id.trim().is_empty() || !seen_host_ids.insert(item.id.clone()) {
            continue;
        }
        let Some(ref raw_dir) = item.install_dir else {
            refused.push((
                item.id.clone(),
                item.name.clone(),
                "Game install folder is missing.".into(),
            ));
            continue;
        };
        let dir = PathBuf::from(raw_dir);
        if let Err(problem) = validate_game_folder(&dir) {
            refused.push((item.id.clone(), item.name.clone(), problem));
            continue;
        }
        let key = normalize_dir_key(&dir);
        if let Some(existing) = by_dir.get_mut(&key) {
            existing.id = item.id.clone();
            if !item.name.trim().is_empty() {
                existing.name = item.name.clone();
            }
            if let Some(ref store) = item.store
                && !store.trim().is_empty()
            {
                existing.store = store.clone();
            }
            if item.anti_cheat_class.is_some() {
                existing.host_anti_cheat_class =
                    match (existing.host_anti_cheat_class, item.anti_cheat_class) {
                        (Some(a), Some(b)) => Some(a.stricter_of(b)),
                        (None, b) => b,
                        (a, None) => a,
                    };
            }
            existing.host_no_recorder |= item.no_recorder;
            if existing.exe.is_none()
                && let Some(ref e) = item.exe
            {
                let ep = PathBuf::from(e);
                let resolved = if ep.is_absolute() { ep } else { dir.join(ep) };
                if resolved.is_file() {
                    existing.exe = Some(resolved);
                }
            }
            if existing.steam_shadercache_dir.is_none() {
                existing.steam_shadercache_dir = infer_steam_shadercache_dir(&item.id, &dir);
            }
        } else {
            let exe = item
                .exe
                .as_deref()
                .map(|e| {
                    let p = PathBuf::from(e);
                    if p.is_absolute() { p } else { dir.join(p) }
                })
                .filter(|p| p.is_file());
            let steam_sc = infer_steam_shadercache_dir(&item.id, &dir);
            order.push(key.clone());
            by_dir.insert(
                key,
                DiscoveredGame {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    store: item
                        .store
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "Exo Launcher".into()),
                    install_dir: dir,
                    exe,
                    steam_shadercache_dir: steam_sc,
                    host_anti_cheat_class: item.anti_cheat_class,
                    host_no_recorder: item.no_recorder,
                },
            );
        }
    }

    let merged = order
        .into_iter()
        .filter_map(|k| by_dir.remove(&k))
        .collect();
    (merged, refused)
}

fn infer_steam_shadercache_dir(game_id: &str, install_dir: &Path) -> Option<PathBuf> {
    let app_id = game_id.strip_prefix("steam:")?;
    if !app_id.chars().all(|c| c.is_ascii_digit()) || app_id.is_empty() {
        return None;
    }
    let common = install_dir.parent()?;
    if common
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("common"))
    {
        let steamapps = common.parent()?;
        let sc = steamapps.join("shadercache").join(app_id);
        if sc.is_dir() {
            return Some(sc);
        }
    }
    None
}

fn dedupe_discovered(games: Vec<DiscoveredGame>) -> Vec<DiscoveredGame> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for g in games {
        let key = normalize_dir_key(&g.install_dir);
        if seen.insert(key) {
            out.push(g);
        }
    }
    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let p = env::temp_dir().join(format!(
            "exo-disc-{tag}-{}-{}",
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
    fn parses_steam_library_vdf_and_appmanifest_safely() {
        let root = temp_root("steam");
        let steamapps = root.join("steamapps");
        let game_dir = steamapps.join("common").join("SampleGame");
        let sc_dir = steamapps.join("shadercache").join("1343240");
        fs::create_dir_all(&game_dir).unwrap();
        fs::create_dir_all(&sc_dir).unwrap();

        let vdf = format!(
            "\"libraryfolders\"\n{{\n  \"0\"\n  {{\n    \"path\" \"{}\"\n  }}\n}}\n",
            root.display().to_string().replace('\\', "\\\\")
        );
        fs::write(steamapps.join("libraryfolders.vdf"), &vdf).unwrap();
        let acf = r#"
"AppState"
{
    "appid" "1343240"
    "name" "Sample Game"
    "installdir" "SampleGame"
}
"#;
        fs::write(steamapps.join("appmanifest_1343240.acf"), acf).unwrap();

        let libs = parse_steam_library_folders_vdf(&vdf);
        assert_eq!(libs.len(), 1);
        let found = discover_steam_games_from_root(&root);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "steam:1343240");
        assert_eq!(found[0].name, "Sample Game");
        assert!(found[0].steam_shadercache_dir.is_some());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hostile_vdf_and_traversal_manifests_are_rejected_without_panic() {
        let hostile_acf = r#"
"AppState"
{
    "appid" "12345"
    "name" "Evil"
    "installdir" "..\\..\\Windows"
}
"#;
        let root = temp_root("hostile");
        assert!(parse_steam_appmanifest_acf(hostile_acf, &root).is_none());
        let garbage = "\"\"\"{{{}}}\\\\\"unterminated";
        let _ = parse_vdf_kv_pairs(garbage);
        assert!(validate_game_folder(Path::new(r"C:\")).is_err());
        assert!(validate_game_folder(Path::new(r"C:\Windows")).is_err());
        assert!(validate_game_folder(Path::new(r"relative\path")).is_err());
        assert!(validate_game_folder(Path::new(r"C:\Games\..\Windows")).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn host_library_ids_override_local_store_ids_for_same_folder() {
        let root = temp_root("host-id");
        let game_dir = root.join("SharedGame");
        fs::create_dir_all(&game_dir).unwrap();
        let sc_dir = root.join("shadercache");
        fs::create_dir_all(&sc_dir).unwrap();

        let local = vec![DiscoveredGame {
            id: "steam:1343240".into(),
            name: "Local Name".into(),
            store: "Steam".into(),
            install_dir: game_dir.clone(),
            exe: None,
            steam_shadercache_dir: Some(sc_dir.clone()),
            host_anti_cheat_class: None,
            host_no_recorder: false,
        }];
        let host = vec![HostGameInput {
            id: "exo:host-game-42".into(),
            name: "Host Display Name".into(),
            install_dir: Some(game_dir.display().to_string()),
            exe: None,
            store: Some("Steam".into()),
            anti_cheat_class: Some(AntiCheatClass::OfflineAntiCheat),
            no_recorder: true,
        }];

        let (merged, refused) = merge_host_and_local_games(local, &host);
        assert!(refused.is_empty());
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, "exo:host-game-42");
        assert_eq!(merged[0].name, "Host Display Name");
        assert_eq!(merged[0].steam_shadercache_dir, Some(sc_dir));
        assert!(merged[0].host_no_recorder);
        let _ = fs::remove_dir_all(&root);
    }
}
