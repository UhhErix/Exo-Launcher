pub use exo_rpc::anticheat::{AntiCheatClass, is_anti_cheat_process};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RouteKind {
    DriverCacheScan,
    ReadOnlyFileParse,
    OutOfProcessPrecompile,
    FossilizeReplay,
    RecorderProxy,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecorderConsent {
    pub host_clean: bool,
    pub player_consented: bool,
    pub exo_started_session: bool,
}

impl RecorderConsent {
    pub const fn denied() -> Self {
        Self {
            host_clean: false,
            player_consented: false,
            exo_started_session: false,
        }
    }

    pub const fn is_complete(self) -> bool {
        self.host_clean && self.player_consented && self.exo_started_session
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "decision")]
pub enum RouteDecision {
    Allowed,
    AllowedWithNote { note: String },
    Denied { reason: String },
}

impl RouteDecision {
    pub fn is_permitted(&self) -> bool {
        matches!(self, Self::Allowed | Self::AllowedWithNote { .. })
    }

    pub fn denial_reason(&self) -> Option<&str> {
        match self {
            Self::Denied { reason } => Some(reason.as_str()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AntiCheatDetection {
    pub class: AntiCheatClass,
    pub markers: Vec<String>,
    pub is_riot: bool,
    pub host_no_recorder: bool,
    pub unreadable: bool,
}

impl AntiCheatDetection {
    pub fn recorder_refusal(&self) -> Option<String> {
        if self.is_riot {
            return Some("Riot game: never recorded.".into());
        }
        if self.host_no_recorder {
            return Some("Exo Launcher keeps the recorder out of this game.".into());
        }
        if self.unreadable {
            return Some(
                "Install folder could not be checked for anti-cheat; recorder refused.".into(),
            );
        }
        if !self.markers.is_empty() {
            return Some(format!(
                "Anti-cheat detected ({}): never recorded.",
                self.markers.join(", ")
            ));
        }
        match self.class {
            AntiCheatClass::OfflineAntiCheat => None,
            AntiCheatClass::OnlineNonCompetitivePve => {
                Some("Online PvE game: recorder is not enabled automatically.".into())
            }
            AntiCheatClass::CompetitivePvpOnline => {
                Some("Competitive online game: never recorded.".into())
            }
            AntiCheatClass::Unknown => {
                Some("Anti-cheat status unknown; treated as protected and never recorded.".into())
            }
        }
    }

    pub fn allows_recorder_candidate(&self) -> bool {
        self.recorder_refusal().is_none()
    }
}

pub fn evaluate_route(
    detection: &AntiCheatDetection,
    route: RouteKind,
    consent: RecorderConsent,
    game_running: bool,
    has_restore_manifest: bool,
) -> RouteDecision {
    match route {
        RouteKind::DriverCacheScan
        | RouteKind::ReadOnlyFileParse
        | RouteKind::OutOfProcessPrecompile
        | RouteKind::FossilizeReplay => RouteDecision::Allowed,
        RouteKind::RecorderProxy => {
            if let Some(reason) = detection.recorder_refusal() {
                return RouteDecision::Denied { reason };
            }
            if !consent.host_clean {
                return RouteDecision::Denied {
                    reason: "Host has not confirmed this game has no anti-cheat.".into(),
                };
            }
            if !consent.player_consented {
                return RouteDecision::Denied {
                    reason: "Player consent for recording this game is required.".into(),
                };
            }
            if !consent.exo_started_session {
                return RouteDecision::Denied {
                    reason: "Recorder may only be placed for a session started by Exo.".into(),
                };
            }
            if game_running {
                return RouteDecision::Denied {
                    reason: "Game is currently running; never place or remove the recorder while active."
                        .into(),
                };
            }
            if !has_restore_manifest {
                return RouteDecision::Denied {
                    reason: "Recorder requires a tracked restore manifest before placement.".into(),
                };
            }
            RouteDecision::AllowedWithNote {
                note: "Offline game with verified consent for an Exo session; recorder removed on exit."
                    .into(),
            }
        }
    }
}

const EXACT_MARKERS: &[(&str, &str)] = &[
    ("easyanticheat", "Easy Anti-Cheat"),
    ("easyanticheat_eos", "Easy Anti-Cheat"),
    ("start_protected_game.exe", "Easy Anti-Cheat"),
    ("easyanticheat_eos_setup.exe", "Easy Anti-Cheat"),
    ("easyanticheat_setup.exe", "Easy Anti-Cheat"),
    ("battleye", "BattlEye"),
    ("beservice.exe", "BattlEye"),
    ("beservice_x64.exe", "BattlEye"),
    ("belauncher.exe", "BattlEye"),
    ("beclient.dll", "BattlEye"),
    ("beclient_x64.dll", "BattlEye"),
    ("eaanticheat", "EA Javelin"),
    ("eaanticheat.installer.exe", "EA Javelin"),
    ("eaanticheat.gameservicelauncher.exe", "EA Javelin"),
    ("eaanticheat.gameservicelauncher.dll", "EA Javelin"),
    ("gameguard", "nProtect GameGuard"),
    ("nprotect", "nProtect GameGuard"),
    ("gameguard.des", "nProtect GameGuard"),
    ("xigncode", "XIGNCODE3"),
    ("ncguardsdk", "NCGuard"),
    ("ncguard", "NCGuard"),
    ("randgrid.sys", "Ricochet"),
    ("modernwarfare.exe", "Ricochet"),
    ("anticheatexpert", "Anti-Cheat Expert"),
    ("aceantibotclient", "Anti-Cheat Expert"),
    ("tp3helper.exe", "Anti-Cheat Expert"),
    ("sguard", "Anti-Cheat Expert"),
    ("sguard64.exe", "Anti-Cheat Expert"),
    ("sguardsvc64.exe", "Anti-Cheat Expert"),
    ("ace-base64.dll", "Anti-Cheat Expert"),
    ("ace-base.dat", "Anti-Cheat Expert"),
    ("ace-base.sys", "Anti-Cheat Expert"),
    ("tenprotect", "TenProtect"),
    ("tessafe.sys", "TenProtect"),
    ("hoyokprotect.sys", "HoYoverse anti-cheat"),
    ("mhypbase.dll", "HoYoverse anti-cheat"),
    ("mhyprot.sys", "HoYoverse anti-cheat"),
    ("mhyprot2.sys", "HoYoverse anti-cheat"),
    ("mhyprot3.sys", "HoYoverse anti-cheat"),
    ("genshinimpact.exe", "HoYoverse anti-cheat"),
    ("yuanshen.exe", "HoYoverse anti-cheat"),
    ("starrail.exe", "HoYoverse anti-cheat"),
    ("zenlesszonezero.exe", "HoYoverse anti-cheat"),
    ("bh3.exe", "HoYoverse anti-cheat"),
    ("vgk.sys", "Riot Vanguard"),
    ("vgc.exe", "Riot Vanguard"),
    ("neacclient.exe", "NetEase anti-cheat"),
    ("neacsafe64.sys", "NetEase anti-cheat"),
    ("neacsafe64_ex.sys", "NetEase anti-cheat"),
    ("nep2.dll", "NetEase Protect"),
    ("blackcall.aes", "Nexon Game Security"),
    ("blackcall64.aes", "Nexon Game Security"),
    ("blackcat64.sys", "Nexon Game Security"),
    ("hshield", "AhnLab HackShield"),
    ("punkbuster", "PunkBuster"),
    ("pnkbstra.exe", "PunkBuster"),
    ("pbsvc.exe", "PunkBuster"),
    ("pbsv.dll", "PunkBuster"),
    ("equ8", "EQU8"),
    ("equ8_conf.json", "EQU8"),
    ("faceit", "FACEIT"),
    (".build.info", "Warden"),
    (".product.db", "Warden"),
    ("warframe.x64.exe", "Warframe anti-cheat"),
    ("elytra", "Elytra"),
    ("elytra.exe", "Elytra"),
    ("dungeoncrawler.exe", "IronShield"),
    ("forzahorizon5.exe", "Forza anti-cheat"),
    ("forzahorizon6.exe", "Forza anti-cheat"),
    ("robloxplayerbeta.exe", "Hyperion"),
    ("robloxplayerbeta.dll", "Hyperion"),
    ("arbiter.dll", "Arbiter"),
    ("denuvoac", "Denuvo Anti-Cheat"),
    ("denuvo anti-cheat", "Denuvo Anti-Cheat"),
    ("denuvo-anti-cheat.sys", "Denuvo Anti-Cheat"),
    ("denuvo-anti-cheat-runtime.dll", "Denuvo Anti-Cheat"),
];

const PREFIX_MARKERS: &[(&str, &str)] = &[
    ("easyanticheat", "Easy Anti-Cheat"),
    ("eac_launcher", "Easy Anti-Cheat"),
    ("beservice", "BattlEye"),
    ("beclient", "BattlEye"),
    ("bedaisy", "BattlEye"),
    ("battleye", "BattlEye"),
    ("eaanticheat", "EA Javelin"),
    ("randgrid", "Ricochet"),
    ("sguard", "Anti-Cheat Expert"),
    ("ace-base", "Anti-Cheat Expert"),
    ("mhyprot", "HoYoverse anti-cheat"),
    ("mhypbase", "HoYoverse anti-cheat"),
    ("vgk", "Riot Vanguard"),
    ("vgc", "Riot Vanguard"),
    ("neacclient", "NetEase anti-cheat"),
    ("neacsafe", "NetEase anti-cheat"),
    ("pnkbstr", "PunkBuster"),
    ("equ8", "EQU8"),
    ("faceit", "FACEIT"),
    ("gameguard", "nProtect GameGuard"),
    ("ricochet", "Ricochet"),
    ("xigncode", "XIGNCODE3"),
    ("denuvo-anti-cheat", "Denuvo Anti-Cheat"),
];

const RIOT_PROGRAMS: &[&str] = &[
    "valorant.exe",
    "valorant-win64-shipping.exe",
    "league of legends.exe",
    "leagueclient.exe",
    "leagueclientux.exe",
    "leagueclientuxrender.exe",
    "lor.exe",
    "lion-win64-shipping.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "riotclientuxrender.exe",
];

const VALVE_VAC_STEAM_IDS: &[&str] = &[
    "steam:10",
    "steam:30",
    "steam:80",
    "steam:240",
    "steam:300",
    "steam:320",
    "steam:440",
    "steam:500",
    "steam:550",
    "steam:570",
    "steam:730",
    "steam:4000",
    "steam:1422450",
];

const KNOWN_PROTECTED_IDS: &[(&str, &str)] = &[
    ("steam:2139460", "NetEase anti-cheat"),
    ("steam:2767030", "NetEase anti-cheat"),
    (
        "epic:575efd0b5dd54429b035ffc8fe2d36d0",
        "NetEase anti-cheat",
    ),
    ("steam:2943650", "NetEase anti-cheat"),
    ("steam:2782500", "NetEase anti-cheat"),
    ("steam:1203220", "NetEase anti-cheat"),
    ("steam:3564740", "NetEase anti-cheat"),
    ("steam:2073850", "Elytra"),
    ("steam:2016590", "IronShield"),
    ("steam:1551360", "Forza anti-cheat"),
    ("steam:2483190", "Forza anti-cheat"),
    ("steam:2000950", "Ricochet"),
    ("steam:1938090", "Ricochet"),
    ("steam:1962663", "Ricochet"),
    ("steam:238960", "Path of Exile anti-cheat"),
    ("steam:2694490", "Path of Exile anti-cheat"),
];

pub fn is_riot_game(store: Option<&str>, install_dir: &Path, exe: Option<&str>) -> bool {
    if let Some(s) = store {
        let lower = s.to_ascii_lowercase();
        if lower.contains("riot") {
            return true;
        }
    }
    let dir_str = install_dir
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    if dir_str.contains("\\riot games\\") || dir_str.ends_with("\\riot games") {
        return true;
    }
    if let Some(e) = exe {
        let file = Path::new(e)
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if RIOT_PROGRAMS.contains(&file.as_str()) {
            return true;
        }
    }
    false
}

pub fn resolve_anti_cheat_full(
    game_id: &str,
    store: Option<&str>,
    host_class: Option<AntiCheatClass>,
    host_no_recorder: bool,
    install_dir: &Path,
    exe: Option<&str>,
) -> AntiCheatDetection {
    let mut is_riot = is_riot_game(store, install_dir, exe);
    let mut found = Vec::new();
    let lower_id = game_id.to_ascii_lowercase();

    if let Some(s) = store {
        let sl = s.to_ascii_lowercase();
        if sl.contains("battle.net") || sl.contains("battlenet") {
            found.push("Warden".to_string());
        } else if sl.contains("roblox") {
            found.push("Hyperion".to_string());
        } else if sl.contains("riot") {
            found.push("Riot Vanguard".to_string());
        }
    }

    if VALVE_VAC_STEAM_IDS.contains(&lower_id.as_str()) {
        found.push("Valve Anti-Cheat".to_string());
    }
    for &(known_id, label) in KNOWN_PROTECTED_IDS {
        if lower_id == known_id {
            found.push(label.to_string());
        }
    }

    let base = host_class.unwrap_or(AntiCheatClass::Unknown);
    if is_riot {
        found.push("Riot Vanguard".to_string());
        found.sort();
        found.dedup();
        return AntiCheatDetection {
            class: AntiCheatClass::CompetitivePvpOnline,
            markers: found,
            is_riot: true,
            host_no_recorder: true,
            unreadable: false,
        };
    }

    if !install_dir.exists() {
        found.sort();
        found.dedup();
        let class = if !found.is_empty() {
            AntiCheatClass::CompetitivePvpOnline
        } else {
            base.stricter_of(AntiCheatClass::Unknown)
        };
        return AntiCheatDetection {
            class,
            markers: found,
            is_riot: false,
            host_no_recorder,
            unreadable: true,
        };
    }

    let mut visited = 0usize;
    let mut unreadable = false;
    walk_markers(
        install_dir,
        0,
        &mut visited,
        &mut unreadable,
        &mut is_riot,
        &mut found,
    );
    found.sort();
    found.dedup();

    let local_floor = if is_riot || !found.is_empty() {
        AntiCheatClass::CompetitivePvpOnline
    } else if unreadable || visited > 4096 {
        AntiCheatClass::Unknown
    } else {
        base
    };

    AntiCheatDetection {
        class: base.stricter_of(local_floor),
        markers: found,
        is_riot,
        host_no_recorder: host_no_recorder || is_riot,
        unreadable: unreadable || visited > 4096,
    }
}

pub fn resolve_anti_cheat_class(
    host_class: Option<AntiCheatClass>,
    install_dir: &Path,
) -> AntiCheatDetection {
    resolve_anti_cheat_full("", None, host_class, false, install_dir, None)
}

fn match_entry_marker(name_lower: &str, depth: usize, is_riot: &mut bool) -> Option<&'static str> {
    if RIOT_PROGRAMS.contains(&name_lower) {
        *is_riot = true;
        return Some("Riot Vanguard");
    }
    if name_lower == "cod.exe" && depth <= 1 {
        return Some("Ricochet");
    }
    if name_lower.ends_with(".xem") {
        return Some("XIGNCODE3");
    }
    if name_lower.ends_with("_be.exe") {
        return Some("BattlEye");
    }
    if name_lower.ends_with("_eac.exe") {
        return Some("Easy Anti-Cheat");
    }
    for &(exact, label) in EXACT_MARKERS {
        if name_lower == exact {
            if label == "Riot Vanguard" {
                *is_riot = true;
            }
            return Some(label);
        }
    }
    for &(prefix, label) in PREFIX_MARKERS {
        if name_lower.starts_with(prefix) {
            if label == "Riot Vanguard" {
                *is_riot = true;
            }
            return Some(label);
        }
    }
    None
}

fn walk_markers(
    dir: &Path,
    depth: usize,
    visited: &mut usize,
    unreadable: &mut bool,
    is_riot: &mut bool,
    found: &mut Vec<String>,
) {
    if depth > 4 || *visited > 4096 {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => {
            *unreadable = true;
            return;
        }
    };
    for entry in entries {
        let Ok(entry) = entry else {
            *unreadable = true;
            continue;
        };
        *visited += 1;
        if *visited > 4096 {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            *unreadable = true;
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if let Some(label) = match_entry_marker(&name, depth, is_riot) {
            found.push(label.to_string());
        }
        if ft.is_dir() {
            walk_markers(
                &entry.path(),
                depth + 1,
                visited,
                unreadable,
                is_riot,
                found,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "exo-policy-{tag}-{}-{}",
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
    fn unknown_and_competitive_games_can_precompile_read_only_but_never_record() {
        let root = temp_dir("cs2");
        let bin = root.join("game").join("bin").join("win64");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("cs2.exe"), b"stub").unwrap();

        let det = resolve_anti_cheat_full("steam:730", Some("Steam"), None, false, &root, None);
        assert_eq!(det.class, AntiCheatClass::CompetitivePvpOnline);
        assert!(det.markers.iter().any(|m| m == "Valve Anti-Cheat"));

        let full_consent = RecorderConsent {
            host_clean: true,
            player_consented: true,
            exo_started_session: true,
        };
        assert!(
            !evaluate_route(&det, RouteKind::RecorderProxy, full_consent, false, true)
                .is_permitted()
        );
        assert!(
            evaluate_route(
                &det,
                RouteKind::DriverCacheScan,
                RecorderConsent::denied(),
                false,
                false
            )
            .is_permitted()
        );
        assert!(
            evaluate_route(
                &det,
                RouteKind::ReadOnlyFileParse,
                RecorderConsent::denied(),
                false,
                false
            )
            .is_permitted()
        );
        assert!(
            evaluate_route(
                &det,
                RouteKind::OutOfProcessPrecompile,
                RecorderConsent::denied(),
                false,
                false
            )
            .is_permitted()
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn riot_games_are_always_refused_independent_of_host_flag() {
        let root = temp_dir("riot");
        fs::write(root.join("VALORANT-Win64-Shipping.exe"), b"stub").unwrap();
        let det = resolve_anti_cheat_full(
            "custom:val",
            Some("Added in Exo"),
            Some(AntiCheatClass::OfflineAntiCheat),
            false,
            &root,
            Some("VALORANT-Win64-Shipping.exe"),
        );
        assert!(det.is_riot);
        assert_eq!(det.class, AntiCheatClass::CompetitivePvpOnline);

        let full_consent = RecorderConsent {
            host_clean: true,
            player_consented: true,
            exo_started_session: true,
        };
        let decision = evaluate_route(&det, RouteKind::RecorderProxy, full_consent, false, true);
        assert!(!decision.is_permitted());
        assert!(decision.denial_reason().unwrap().contains("Riot"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn host_offline_plus_eac_marker_escalates_and_blocks_recorder() {
        let root = temp_dir("eac");
        fs::create_dir_all(root.join("EasyAntiCheat")).unwrap();
        let det = resolve_anti_cheat_full(
            "steam:1245620",
            Some("Steam"),
            Some(AntiCheatClass::OfflineAntiCheat),
            false,
            &root,
            None,
        );
        assert_eq!(det.class, AntiCheatClass::CompetitivePvpOnline);
        assert!(det.markers.iter().any(|m| m == "Easy Anti-Cheat"));
        let full_consent = RecorderConsent {
            host_clean: true,
            player_consented: true,
            exo_started_session: true,
        };
        assert!(
            !evaluate_route(&det, RouteKind::RecorderProxy, full_consent, false, true)
                .is_permitted()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn recorder_requires_all_three_consent_flags_clean_offline_closed_and_manifest() {
        let root = temp_dir("offline");
        fs::write(root.join("Game.exe"), b"stub").unwrap();
        let det = resolve_anti_cheat_full(
            "steam:1343240",
            Some("Steam"),
            Some(AntiCheatClass::OfflineAntiCheat),
            false,
            &root,
            None,
        );
        assert_eq!(det.class, AntiCheatClass::OfflineAntiCheat);
        assert!(det.markers.is_empty());

        let full = RecorderConsent {
            host_clean: true,
            player_consented: true,
            exo_started_session: true,
        };
        assert!(evaluate_route(&det, RouteKind::RecorderProxy, full, false, true).is_permitted());
        assert!(!evaluate_route(&det, RouteKind::RecorderProxy, full, true, true).is_permitted());
        assert!(!evaluate_route(&det, RouteKind::RecorderProxy, full, false, false).is_permitted());

        for bad_consent in [
            RecorderConsent {
                host_clean: false,
                player_consented: true,
                exo_started_session: true,
            },
            RecorderConsent {
                host_clean: true,
                player_consented: false,
                exo_started_session: true,
            },
            RecorderConsent {
                host_clean: true,
                player_consented: true,
                exo_started_session: false,
            },
        ] {
            assert!(
                !evaluate_route(&det, RouteKind::RecorderProxy, bad_consent, false, true)
                    .is_permitted()
            );
        }

        let host_flagged = resolve_anti_cheat_full(
            "steam:1343240",
            Some("Steam"),
            Some(AntiCheatClass::OfflineAntiCheat),
            true,
            &root,
            None,
        );
        assert!(
            !evaluate_route(&host_flagged, RouteKind::RecorderProxy, full, false, true)
                .is_permitted()
        );

        let missing_dir = root.join("does-not-exist");
        let missing_det = resolve_anti_cheat_full(
            "steam:1343240",
            Some("Steam"),
            Some(AntiCheatClass::OfflineAntiCheat),
            false,
            &missing_dir,
            None,
        );
        assert!(missing_det.unreadable);
        assert!(
            !evaluate_route(&missing_det, RouteKind::RecorderProxy, full, false, true)
                .is_permitted()
        );

        let _ = fs::remove_dir_all(&root);
    }
}
