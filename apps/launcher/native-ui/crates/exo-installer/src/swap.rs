mod promotion_ledgers;

use crate::InstallError;
use crate::sha256::{sha256_file_hex, sha256_hex};
use crate::shell_reg::register_install;
use exo_delta::{ApplySummary, apply_delta_pack};
use promotion_ledgers::{PromotionLedgers, RecoveryPolicy};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const APP_USER_MODEL_ID: &str = "ImAvgErix.ExoLauncher";
pub const MAX_UNHEALTHY_ATTEMPTS: u32 = 2;
pub const QUIT_EVENT_PREFIX: &str = "Local\\ExoLauncher.Quit.";

pub fn quit_event_name(pid: u32) -> String {
    format!("{QUIT_EVENT_PREFIX}{pid}")
}

#[cfg(windows)]
fn signal_quit(pid: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    use windows::core::HSTRING;

    let name = HSTRING::from(quit_event_name(pid));
    let Ok(event) = (unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &name) }) else {
        return false;
    };
    let signalled = unsafe { SetEvent(event) }.is_ok();
    unsafe {
        let _ = CloseHandle(event);
    }
    signalled
}
#[cfg(windows)]
const FORWARDED_HEALTH_LAUNCH: i32 = 21;

#[derive(Debug, Clone)]
pub struct InstallRoot {
    pub base_dir: PathBuf,
    pub is_test_root: bool,
    pub registry_subkey: String,
    pub shortcuts_dir: Option<PathBuf>,
}

impl InstallRoot {
    pub fn production() -> Result<Self, InstallError> {
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| InstallError::InvalidArg("LOCALAPPDATA not set".into()))?;
        Ok(Self {
            base_dir: PathBuf::from(local_app_data).join("ExoLauncher"),
            is_test_root: false,
            registry_subkey: r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ExoLauncher"
                .to_string(),
            shortcuts_dir: None,
        })
    }

    /// The install a given folder is. The production root keeps its production identity; every other folder is a
    /// fixture with its own registry key and shortcuts, so a copy placed anywhere can never act on the owner's
    /// install by falling back to a default path.
    pub fn for_dir(dir: PathBuf) -> Result<Self, InstallError> {
        if Self::is_production_root(&dir) {
            Self::production()
        } else {
            Self::isolated_test(dir)
        }
    }

    /// Whether `dir` is the one install a person actually has.
    pub fn is_production_root(dir: &Path) -> bool {
        std::env::var_os("LOCALAPPDATA").is_some_and(|local| {
            install_path_identity(&PathBuf::from(local).join("ExoLauncher"))
                == install_path_identity(dir)
        })
    }

    pub fn isolated_test(root: PathBuf) -> Result<Self, InstallError> {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let prod = PathBuf::from(local).join("ExoLauncher");
            let root_cmp = fs::canonicalize(&root)
                .map(|p| normalize_cmp(&p))
                .unwrap_or_else(|_| normalize_cmp(&root));
            let prod_cmp = fs::canonicalize(&prod)
                .map(|p| normalize_cmp(&p))
                .unwrap_or_else(|_| normalize_cmp(&prod));
            if root_cmp == prod_cmp || root_cmp.starts_with(&format!("{prod_cmp}\\")) {
                return Err(InstallError::SafetyRefusal(
                    "refusing to use owner's %LOCALAPPDATA%\\ExoLauncher as test root".into(),
                ));
            }
        }
        let id = blake3::hash(root.to_string_lossy().as_bytes()).to_hex();
        let short_id = &id.as_str()[..16];
        Ok(Self {
            shortcuts_dir: Some(root.join("shortcuts")),
            base_dir: root,
            is_test_root: true,
            registry_subkey: format!(r"Software\ExoLauncherTest\{short_id}"),
        })
    }

    /// Downloaded installers default to the managed destination; an installed entry point supplies its own path.
    pub fn resolve_install_target(
        default: &Path,
        explicit: Option<&Path>,
    ) -> Result<PathBuf, InstallError> {
        let root = explicit.unwrap_or(default);
        if root.is_file()
            || (install_path_identity(root) != install_path_identity(default)
                && root.is_dir()
                && !root.join("app/ExoLauncher.exe").is_file()
                && fs::read_dir(root)?.next().is_some())
        {
            return Err(InstallError::SafetyRefusal(
                "The destination already exists and does not contain an Exo installation. No files were changed.".into(),
            ));
        }
        Ok(root.to_path_buf())
    }

    pub fn resolve_uninstall_target(
        executable: &Path,
        relaunch_root: Option<&Path>,
    ) -> Result<PathBuf, InstallError> {
        let own_root = executable.parent().and_then(|app| {
            app.file_name()?
                .to_str()?
                .eq_ignore_ascii_case("app")
                .then(|| app.parent())
                .flatten()
        });
        relaunch_root
            .or(own_root)
            .filter(|root| Self::has_install_marker(root))
            .map(Path::to_path_buf)
            .ok_or_else(|| {
                InstallError::SafetyRefusal(
                    "This uninstall command does not name an Exo installation.".into(),
                )
            })
    }

    fn has_install_marker(root: &Path) -> bool {
        root.join("VERSION").is_file() && root.join("app/ExoLauncher.exe").is_file()
    }

    pub fn app_dir(&self) -> PathBuf {
        self.base_dir.join("app")
    }

    pub fn health_path(&self) -> PathBuf {
        self.base_dir.join("update-health.json")
    }

    pub fn pending_path(&self) -> PathBuf {
        self.base_dir.join(UPDATE_PENDING_NAME)
    }

    pub fn receipt_path(&self, nonce: &str) -> PathBuf {
        self.base_dir.join(format!("update-health-{nonce}.json"))
    }
}

fn normalize_cmp(p: &Path) -> String {
    cmp_path_str(&p.to_string_lossy())
}

fn cmp_path_str(s: &str) -> String {
    let normalized = s.replace('/', "\\").to_ascii_lowercase();
    if let Some(rest) = normalized.strip_prefix(r"\\?\unc\") {
        return format!(r"\\{}", rest.trim_end_matches('\\'));
    }
    normalized
        .strip_prefix(r"\\?\")
        .unwrap_or(&normalized)
        .trim_end_matches('\\')
        .to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateHealthState {
    pub version: String,
    pub previous_dir: Option<String>,
    pub attempts: u32,
    pub healthy: bool,
    pub rolled_back: bool,
    pub swapped_at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct SwapResult {
    pub version: String,
    pub previous_dir: Option<PathBuf>,
    pub apply_summary: ApplySummary,
    pub swap_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthAction {
    NoPendingUpdate,
    ContinueLaunch {
        attempt: u32,
    },
    RolledBack {
        restored_from: PathBuf,
        elapsed_ms: u64,
    },
    /// The wait elapsed while the child was still running and no startup
    /// receipt had been armed for it, so the child was left running
    /// untouched. Killing it would kill a GUI that may be perfectly
    /// healthy; only a child that exited, or a receipt-armed child that
    /// stayed silent past the deadline, counts as a failed launch.
    StillRunning {
        attempt: u32,
    },
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{nanos}", std::process::id())
}

pub fn stage_and_swap(
    root: &InstallRoot,
    pack: &[u8],
    version: &str,
    verify_sig: Option<(&[u8; 64], &[u8; 32])>,
) -> Result<SwapResult, InstallError> {
    let (sig, pubkey) = verify_sig.ok_or_else(|| {
        InstallError::SafetyRefusal("unsigned pack refused: Ed25519 signature required".into())
    })?;
    if *pubkey == [0u8; 32] {
        return Err(InstallError::SafetyRefusal(
            "unconfigured release signing public key".into(),
        ));
    }
    fs::create_dir_all(&root.base_dir)?;
    let app_dir = root.app_dir();
    let incoming_dir = root
        .base_dir
        .join(format!("app.incoming-{}", unique_suffix()));
    let base_opt = if app_dir.exists() {
        Some(app_dir.as_path())
    } else {
        None
    };

    let apply_summary =
        match apply_delta_pack(base_opt, pack, Some(&incoming_dir), Some((sig, pubkey))) {
            Ok(s) => s,
            Err(e) => {
                // The half-built staging folder is left for the explicit cleaner: an install path never removes a tree.
                return Err(InstallError::Delta(e));
            }
        };

    let (previous_dir, swap_ms) = close_and_swap(root, &incoming_dir, version)?;

    Ok(SwapResult {
        version: version.to_string(),
        previous_dir,
        apply_summary,
        swap_ms,
    })
}

pub fn read_health(root: &InstallRoot) -> Result<Option<UpdateHealthState>, InstallError> {
    let path = root.health_path();
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)?;
    let state: UpdateHealthState =
        serde_json::from_str(&text).map_err(|e| InstallError::Health(e.to_string()))?;
    Ok(Some(state))
}

pub fn write_health(root: &InstallRoot, state: &UpdateHealthState) -> Result<(), InstallError> {
    let path = root.health_path();
    let tmp = root.base_dir.join("update-health.json.tmp");
    let json =
        serde_json::to_string_pretty(state).map_err(|e| InstallError::Health(e.to_string()))?;
    fs::write(&tmp, json)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

pub const HEALTH_LEDGER_NAME: &str = "startup-health.json";
const UPDATE_HEALTH_NAME: &str = "update-health.json";
const UPDATE_RESULT_NAME: &str = "update-result.json";

/// Healthy launches of the newly installed build before the payload it replaced is deleted. One receipt used to
/// retire the last-good copy at once, so a build that started once and broke on the second launch had nothing to go
/// back to. The count is shared with the C# host (UpdateHealthLedger), which writes the same file on every start.
pub const HEALTHY_LAUNCHES_BEFORE_RETIRE: u32 = 3;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HealthLedger {
    #[serde(default)]
    pub schema: u32,
    /// One schema for both writers: the C# host (`UpdateHealthLedger`) writes `healthyLaunches`, and this side reads
    /// that exact name, so `--clean` and the swap see the host's count instead of always reading zero.
    #[serde(default, rename = "healthyLaunches")]
    pub healthy_launches: u32,
    #[serde(default)]
    pub version: String,
}

pub fn read_health_ledger(root: &InstallRoot) -> HealthLedger {
    let path = root.base_dir.join(HEALTH_LEDGER_NAME);
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Counts one healthy launch of `version` and retires the payload that launch replaced once there have been enough.
/// The count belongs to one build: when the stored version is another one, the count starts again, so the first launch
/// of a new build can never retire its predecessor on the strength of the previous build's launches. Returns the count.
pub fn record_healthy_launch(root: &InstallRoot, version: &str) -> Result<u32, InstallError> {
    let mut ledger = read_health_ledger(root);
    let same_build = !ledger.version.trim().is_empty()
        && normalize_version(&ledger.version) == normalize_version(version);
    ledger.schema = 1;
    ledger.healthy_launches = if same_build {
        ledger.healthy_launches.saturating_add(1).min(10_000)
    } else {
        1
    };
    ledger.version = version.to_string();
    let tmp = root.base_dir.join("startup-health.json.tmp");
    fs::create_dir_all(&root.base_dir)?;
    fs::write(
        &tmp,
        serde_json::to_vec(&ledger).map_err(|e| InstallError::Health(e.to_string()))?,
    )?;
    fs::rename(&tmp, root.base_dir.join(HEALTH_LEDGER_NAME))?;
    if ledger.healthy_launches >= HEALTHY_LAUNCHES_BEFORE_RETIRE {
        retire_recorded_previous(root);
    }
    Ok(ledger.healthy_launches)
}

/// Starts the ledger over for a build that is being swapped in. The old build's launches say nothing about the new
/// one, and leaving them would make its first launch look like its third.
pub fn reset_health_ledger(root: &InstallRoot, version: &str) -> Result<(), InstallError> {
    let ledger = HealthLedger {
        schema: 1,
        healthy_launches: 0,
        version: version.to_string(),
    };
    let tmp = root.base_dir.join("startup-health.json.tmp");
    fs::create_dir_all(&root.base_dir)?;
    fs::write(
        &tmp,
        serde_json::to_vec(&ledger).map_err(|e| InstallError::Health(e.to_string()))?,
    )?;
    fs::rename(&tmp, root.base_dir.join(HEALTH_LEDGER_NAME))?;
    Ok(())
}

/// The shape of a backup this install's own transaction made: `app.previous-` and a hex or `pid-nanos` suffix.
/// Nothing else may ever be deleted as a backup.
pub fn is_previous_backup_name(name: &str) -> bool {
    has_backup_suffix(name, "app.previous-")
}

fn has_backup_suffix(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|suffix| {
        !suffix.is_empty()
            && suffix.bytes().any(|b| b.is_ascii_hexdigit())
            && suffix
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
    })
}

fn is_incoming_dir_name(name: &str) -> bool {
    name.strip_prefix(STAGED_DIR_PREFIX).is_some_and(|suffix| {
        !suffix.is_empty()
            && suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

fn is_child_component(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['\\', '/', ':', '\0'])
}

/// A folder a transaction owns: a direct child of the install root whose name is exactly one of the staging or
/// backup shapes this engine writes. Never the root, `app`, a nested path or anything that escaped the root.
fn transaction_child(
    root: &InstallRoot,
    name: &str,
    previous: bool,
) -> Result<PathBuf, InstallError> {
    let shape_ok = if previous {
        is_previous_backup_name(name)
    } else {
        is_incoming_dir_name(name)
    };
    checked_transaction_child(root, name, shape_ok)
}

fn checked_transaction_child(
    root: &InstallRoot,
    name: &str,
    shape_ok: bool,
) -> Result<PathBuf, InstallError> {
    if !is_child_component(name) || !shape_ok {
        return Err(InstallError::SafetyRefusal(format!(
            "the update journal names a folder this install does not own: {name:?}"
        )));
    }
    let path = root.base_dir.join(name);
    if path
        .parent()
        .is_none_or(|parent| normalize_cmp(parent) != normalize_cmp(&root.base_dir))
    {
        return Err(InstallError::SafetyRefusal(format!(
            "the update journal names a folder outside the install: {name:?}"
        )));
    }
    if let Ok(meta) = fs::symlink_metadata(&path)
        && exo_delta::is_reparse_point(&meta)
    {
        return Err(InstallError::SafetyRefusal(format!(
            "the update journal names a link, not a folder: {name:?}"
        )));
    }
    Ok(path)
}

/// The version of the tree in `app`, read the way the host reads it (`AppServices.RunningVersion` reads the same
/// file). It is the only evidence that the live tree is the build the ledger counted.
pub fn installed_version(root: &InstallRoot) -> Option<String> {
    for path in [
        root.app_dir().join("VERSION"),
        root.base_dir.join("VERSION"),
    ] {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.len() == 0 || meta.len() > 64 || exo_delta::is_reparse_point(&meta) {
            continue;
        }
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        let version = text.trim();
        if !version.is_empty() && version.len() <= 32 {
            return Some(version.to_string());
        }
    }
    None
}

/// Removes the one backup this install recorded for the update that a build has now proven itself past, and nothing
/// else. Every condition is required: `update-health.json`'s own `previous_dir`, a direct child of this root named
/// exactly `app.previous-<hex>`, a live `app\\ExoLauncher.exe`, and that live tree being the new version the ledger
/// counted. This is the only place a recovery path deletes a folder.
fn retire_recorded_previous(root: &InstallRoot) -> usize {
    let Some(name) = read_health(root)
        .ok()
        .flatten()
        .and_then(|state| state.previous_dir)
    else {
        return 0;
    };
    let Ok(path) = transaction_child(root, &name, true) else {
        return 0;
    };
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return 0;
    };
    if !meta.is_dir() || exo_delta::is_reparse_point(&meta) {
        return 0;
    }
    if !root.app_dir().join("ExoLauncher.exe").is_file() {
        return 0;
    }
    let counted = read_health_ledger(root).version;
    let live = installed_version(root).unwrap_or_default();
    if counted.trim().is_empty() || normalize_version(&counted) != normalize_version(&live) {
        return 0;
    }
    usize::from(fs::remove_dir_all(&path).is_ok())
}

pub fn mark_healthy(root: &InstallRoot) -> Result<(), InstallError> {
    if let Some(mut state) = read_health(root)? {
        state.healthy = true;
        // The previous payload is kept: it stays the rollback copy until the app has counted several healthy launches
        // (record_healthy_launch, the same startup-health.json the C# host writes). Changing this field would drop the
        // only copy a second launch could fall back to.
        write_health(root, &state)?;
        settle_native_outcome(root, &state.version, "succeeded");
    }
    Ok(())
}

pub fn rollback_now(root: &InstallRoot) -> Result<(PathBuf, u64), InstallError> {
    let t0 = Instant::now();
    let prev_path = resolve_previous_dir(root)?;
    let app_dir = root.app_dir();
    if app_dir.exists() {
        graceful_close_in_dir(&app_dir, 10_000)?;
    }
    if let Err(err) = restore_previous_verified(root, &prev_path, &app_dir) {
        // The tree could not be put back. Keep the record that names where the old payload is, so a later start (or a
        // person) can finish it instead of finding an install with no app folder and no note. A journal that named no
        // staging folder keeps naming none.
        let mut journal = read_journal(root).unwrap_or(SwapJournal {
            schema: 1,
            version: String::new(),
            incoming: None,
            previous: None,
            phase: "rollback-failed".into(),
            at_utc: utc_now_iso(),
        });
        journal.phase = "rollback-failed".into();
        // The staging folder was consumed by the promotion: a record that kept naming it would read, on the next
        // start, as a swap that got its new tree in place.
        journal.incoming = None;
        journal.previous = prev_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .or(journal.previous);
        let _ = write_journal(root, &journal);
        return Err(err);
    }
    let elapsed_ms = t0.elapsed().as_millis() as u64;
    if let Some(mut state) = read_health(root)? {
        state.rolled_back = true;
        state.previous_dir = None;
        write_health(root, &state)?;
        settle_native_outcome(root, &state.version, "rolled-back");
    }
    clear_journal(root);
    Ok((prev_path, elapsed_ms))
}

fn resolve_previous_dir(root: &InstallRoot) -> Result<PathBuf, InstallError> {
    if let Some(state) = read_health(root)?
        && let Some(name) = state.previous_dir
    {
        // A record naming something that is not this install's own backup is refused, not joined.
        let path = transaction_child(root, &name, true)?;
        if path.is_dir() {
            return Ok(path);
        }
    }
    let mut candidates: Vec<PathBuf> = fs::read_dir(&root.base_dir)?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(is_previous_backup_name)
        })
        .collect();
    candidates.sort();
    candidates
        .pop()
        .ok_or_else(|| InstallError::Health("no app.previous backup directory found".into()))
}

pub fn record_launch_attempt(root: &InstallRoot) -> Result<HealthAction, InstallError> {
    let Some(mut state) = read_health(root)? else {
        return Ok(HealthAction::NoPendingUpdate);
    };
    if state.healthy || state.rolled_back || state.previous_dir.is_none() {
        return Ok(HealthAction::NoPendingUpdate);
    }
    state.attempts = state.attempts.saturating_add(1);
    write_health(root, &state)?;
    if state.attempts >= MAX_UNHEALTHY_ATTEMPTS {
        let (restored_from, elapsed_ms) = rollback_now(root)?;
        return Ok(HealthAction::RolledBack {
            restored_from,
            elapsed_ms,
        });
    }
    Ok(HealthAction::ContinueLaunch {
        attempt: state.attempts,
    })
}

pub const UPDATE_HEALTH_NONCE_ENV: &str = "EXO_UPDATE_HEALTH_NONCE";
pub const UPDATE_PENDING_NAME: &str = "update-pending.json";

struct ArmedReceipt {
    nonce: String,
    version: String,
}

/// The version of the update currently awaiting its first healthy launch,
/// when there is one. Mirrors the pending test in `record_launch_attempt`.
fn pending_health_version(root: &InstallRoot) -> Result<Option<String>, InstallError> {
    Ok(match read_health(root)? {
        Some(state) if !state.healthy && !state.rolled_back && state.previous_dir.is_some() => {
            Some(state.version)
        }
        _ => None,
    })
}

pub(crate) fn is_promotion_nonce(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn new_health_nonce() -> Result<String, InstallError> {
    #[cfg(windows)]
    {
        let guid = windows::core::GUID::new().map_err(|e| {
            InstallError::Win32(format!("Could not identify the update promotion: {e}"))
        })?;
        Ok(format!("{:032x}", guid.to_u128()))
    }
    #[cfg(not(windows))]
    {
        let material = format!("{}|{:?}", std::process::id(), SystemTime::now());
        let digest = blake3::hash(material.as_bytes()).to_hex();
        Ok(digest.as_str()[..32].to_string())
    }
}

fn strip_verbatim_prefix(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return PathBuf::from(rest.to_string());
    }
    p
}

fn absolute_exe_path(exe: &Path) -> PathBuf {
    if let Ok(p) = fs::canonicalize(exe) {
        return strip_verbatim_prefix(p);
    }
    if exe.is_absolute() {
        exe.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(exe)
    }
}

/// The version shape both sides compare with, for callers outside this module (the launcher).
pub fn normalize_version_for_compare(v: &str) -> String {
    normalize_version(v)
}

/// Notes a failure the launcher itself hit where the app and the update result read it. `UpdateOutcome` treats this
/// file as an update that did not take, which is exactly what an unfinished or failed install is.
pub fn record_install_error(root: &InstallRoot, message: &str) {
    let _ = fs::create_dir_all(&root.base_dir);
    let _ = fs::write(
        root.base_dir.join("update-error.log"),
        format!("{message} Your installation was not changed."),
    );
}

/// Mirrors `AppUpdateService.Normalize` on the C# side, which the startup
/// receipt check compares the pending version against.
fn normalize_version(v: &str) -> String {
    let mut core = v.trim();
    if let Some(rest) = core.strip_prefix('v').or_else(|| core.strip_prefix('V')) {
        core = rest;
    }
    let cut = core.find(['+', '-']).unwrap_or(core.len());
    let core = &core[..cut];
    let mut parts: Vec<&str> = core
        .split('.')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    while parts.len() < 3 {
        parts.push("0");
    }
    parts[..3].join(".")
}

/// Arms the same receipt protocol `Complete-ExoUpdate.ps1` uses: writes
/// `update-pending.json` naming `version` and returns the nonce to pass to
/// the child in `EXO_UPDATE_HEALTH_NONCE`. The running app answers by
/// writing `update-health-<nonce>.json` once its UI is up
/// (`UpdateStartupHealth.UiReady`, reached from `shell.ready`/
/// `shell.bootstrap`). Returns `None` when the pending file cannot be
/// written; the caller must then not treat a silent deadline as failure.
fn arm_startup_receipt(root: &InstallRoot, exe: &Path, version: &str) -> Option<ArmedReceipt> {
    let nonce = match read_pending_receipt(exe)
        .ok()?
        .filter(|record| record.version == version)
    {
        Some(record) => record.nonce,
        None => new_health_nonce().ok()?,
    };
    write_pending_receipt(root, exe, version, &nonce).ok()?;
    Some(ArmedReceipt {
        nonce,
        version: version.to_string(),
    })
}

#[derive(Deserialize)]
pub(crate) struct PendingReceipt {
    schema: u32,
    pub nonce: String,
    version: String,
    executable: PathBuf,
}

pub(crate) fn read_pending_receipt(exe: &Path) -> std::io::Result<Option<PendingReceipt>> {
    use std::io::ErrorKind::NotFound;

    let Some(app) = exe.parent() else {
        return Ok(None);
    };
    let Some(root) = app.parent() else {
        return Ok(None);
    };
    let path = root.join(UPDATE_PENDING_NAME);
    let read = || -> std::io::Result<Option<PendingReceipt>> {
        for path in [root, app, exe] {
            if exo_delta::is_reparse_point(&fs::symlink_metadata(path)?) {
                return Ok(None);
            }
        }
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || exo_delta::is_reparse_point(&meta) || meta.len() > 4096 {
            return Ok(None);
        }
        let record: PendingReceipt = serde_json::from_slice(&fs::read(path)?)?;
        Ok((record.schema == 1
            && is_promotion_nonce(&record.nonce)
            && record.executable.is_absolute()
            && install_path_identity(&record.executable) == install_path_identity(exe))
        .then_some(record))
    };
    match read() {
        Err(err) if err.kind() == NotFound => Ok(None),
        result => result,
    }
}

fn pending_receipt_json(exe: &Path, version: &str, nonce: &str) -> serde_json::Value {
    let exe_abs = absolute_exe_path(exe);
    serde_json::json!({
        "schema": 1,
        "nonce": nonce,
        "version": version,
        "executable": exe_abs.to_string_lossy(),
        "createdUtc": utc_now_iso(),
    })
}

fn write_pending_receipt(
    root: &InstallRoot,
    exe: &Path,
    version: &str,
    nonce: &str,
) -> Result<(), InstallError> {
    promotion_ledgers::write_record(
        root,
        UPDATE_PENDING_NAME,
        &pending_receipt_json(exe, version, nonce),
    )?;
    Ok(())
}

fn disarm_startup_receipt(root: &InstallRoot, armed: &Option<ArmedReceipt>) {
    if let Some(armed) = armed {
        let _ = fs::remove_file(root.pending_path());
        let _ = fs::remove_file(root.receipt_path(&armed.nonce));
    }
}

/// Validates a C# startup receipt the way `Test-ExoStartupReceipt` in
/// `Complete-ExoUpdate.ps1` does.
fn startup_receipt_pid(root: &InstallRoot, nonce: &str, version: &str, exe: &Path) -> Option<u32> {
    let receipt = root.receipt_path(nonce);
    let meta = fs::symlink_metadata(&receipt).ok()?;
    if meta.len() > 4096 || exo_delta::is_reparse_point(&meta) {
        return None;
    }
    let text = fs::read_to_string(&receipt).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let obj = value.as_object()?;
    let valid = obj.get("schema").and_then(|v| v.as_u64()) == Some(1)
        && obj.get("healthy").and_then(|v| v.as_bool()) == Some(true)
        && obj.get("nonce").and_then(|v| v.as_str()) == Some(nonce)
        && obj
            .get("version")
            .and_then(|v| v.as_str())
            .is_some_and(|rv| normalize_version(rv) == normalize_version(version))
        && obj
            .get("executable")
            .and_then(|v| v.as_str())
            .is_some_and(|e| install_path_identity(Path::new(e)) == install_path_identity(exe));
    if !valid {
        return None;
    }
    obj.get("processId")?.as_u64()?.try_into().ok()
}

fn startup_receipt_healthy(
    root: &InstallRoot,
    nonce: &str,
    version: &str,
    exe: &Path,
    pid: u32,
) -> bool {
    startup_receipt_pid(root, nonce, version, exe) == Some(pid)
}

fn launch_is_healthy(
    root: &InstallRoot,
    armed: &Option<ArmedReceipt>,
    exe: &Path,
    pid: u32,
) -> Result<bool, InstallError> {
    if let Some(state) = read_health(root)?
        && state.healthy
    {
        return Ok(true);
    }
    if let Some(armed) = armed
        && startup_receipt_healthy(root, &armed.nonce, &armed.version, exe, pid)
    {
        // The receipt is authoritative: fold it into the Rust health state
        // (which also retires the previous payload) before reporting up.
        let _ = mark_healthy(root);
        return Ok(true);
    }
    Ok(false)
}

pub fn watch_launch_with_rollback(
    root: &InstallRoot,
    exe_rel_or_abs: &Path,
    args: &[String],
    health_wait_ms: u64,
) -> Result<HealthAction, InstallError> {
    watch_launch_with_rollback_inner(root, exe_rel_or_abs, args, health_wait_ms, &[], None)
}

pub fn watch_health(
    root: &InstallRoot,
    exe: &Path,
    wait_ms: u64,
    guard: InstallingGuard,
) -> Result<HealthAction, InstallError> {
    if guard.recovered_ledgers {
        return Ok(HealthAction::NoPendingUpdate);
    }
    watch_launch_with_rollback_inner(root, exe, &[], wait_ms, &[], Some(guard))
}

#[cfg(windows)]
fn watch_handoff(
    root: &InstallRoot,
    armed: &ArmedReceipt,
    exe: &Path,
    secondary_pid: u32,
    deadline: Instant,
    guard: InstallingGuard,
) -> Result<HealthAction, InstallError> {
    // The elected primary cannot initialize its UI until the writer releases this lock.
    drop(guard);
    let receipt_pid = || {
        let pid = startup_receipt_pid(root, &armed.nonce, &armed.version, exe)?;
        (pid != secondary_pid && crate::processes::host_pid_running(exe, Some(pid))).then_some(pid)
    };
    let current = || {
        read_pending_receipt(exe).map(|pending| {
            pending.is_some_and(|pending| {
                pending.nonce == armed.nonce && pending.version == armed.version
            })
        })
    };
    loop {
        if !matches!(current(), Ok(true)) || receipt_pid().is_some() || Instant::now() >= deadline {
            let remaining_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(u128::from(INSTALLING_LOCK_TIMEOUT_MS)) as u32;
            let _guard = InstallingGuard::acquire_with_timeout(root, remaining_ms)?;
            let result = match current() {
                Ok(false) => return Ok(HealthAction::NoPendingUpdate),
                Ok(true) if receipt_pid().is_some() => {
                    Some(mark_healthy(root).map(|()| HealthAction::NoPendingUpdate))
                }
                Ok(true) if Instant::now() >= deadline => Some(record_launch_attempt(root)),
                Err(err) if Instant::now() >= deadline => return Err(err.into()),
                _ => None,
            };
            if let Some(result) = result {
                if result.is_ok() {
                    let _ = fs::remove_file(root.pending_path());
                    let _ = fs::remove_file(root.receipt_path(&armed.nonce));
                }
                return result;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn watch_launch_with_rollback_inner(
    root: &InstallRoot,
    exe_rel_or_abs: &Path,
    args: &[String],
    health_wait_ms: u64,
    extra_env: &[(&str, &str)],
    _guard: Option<InstallingGuard>,
) -> Result<HealthAction, InstallError> {
    let exe = if exe_rel_or_abs.is_absolute() {
        exe_rel_or_abs.to_path_buf()
    } else {
        root.app_dir().join(exe_rel_or_abs)
    };
    // Only a pending update gets a receipt armed. Without one there is no
    // producer for the Rust health flag either, and a still-running child
    // at the deadline must be left alone (see StillRunning).
    let armed = match pending_health_version(root)? {
        Some(version) => arm_startup_receipt(root, &exe, &version),
        None => None,
    };
    let mut command = Command::new(&exe);
    command.args(args).current_dir(&root.base_dir);
    match &armed {
        Some(armed) => {
            command.env(UPDATE_HEALTH_NONCE_ENV, &armed.nonce);
        }
        None => {
            command.env_remove(UPDATE_HEALTH_NONCE_ENV);
        }
    }
    for (key, value) in extra_env {
        command.env(key, value);
    }
    if let Some((key, value)) = exo_handover::launch_env() {
        command.env(key, value);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            disarm_startup_receipt(root, &armed);
            return Err(e.into());
        }
    };
    exo_handover::launched(&root.app_dir());
    let pid = child.id();
    let deadline = Instant::now() + Duration::from_millis(health_wait_ms);
    let result = loop {
        match launch_is_healthy(root, &armed, &exe, pid) {
            Ok(true) => break Ok(HealthAction::NoPendingUpdate),
            Ok(false) => {}
            Err(e) => break Err(e),
        }
        match child.try_wait() {
            Ok(Some(_status)) => {
                #[cfg(windows)]
                if _status.code() == Some(FORWARDED_HEALTH_LAUNCH)
                    && let Some(armed) = &armed
                    && _guard.is_some()
                    && install_path_identity(&exe)
                        == install_path_identity(&root.app_dir().join("ExoLauncher.exe"))
                    && crate::processes::host_running(&exe)
                {
                    return watch_handoff(root, armed, &exe, pid, deadline, _guard.unwrap());
                }
                // The child may have written its receipt just before exiting.
                match launch_is_healthy(root, &armed, &exe, pid) {
                    Ok(true) => break Ok(HealthAction::NoPendingUpdate),
                    Ok(false) => break record_launch_attempt(root),
                    Err(e) => break Err(e),
                }
            }
            Ok(None) => {}
            Err(e) => break Err(e.into()),
        }
        if Instant::now() >= deadline {
            // Re-check immediately before acting on the deadline: a child
            // that became healthy since the top-of-loop check must not be
            // killed or rolled back.
            match launch_is_healthy(root, &armed, &exe, pid) {
                Ok(true) => break Ok(HealthAction::NoPendingUpdate),
                Ok(false) => {}
                Err(e) => break Err(e),
            }
            if armed.is_some() {
                let _ = child.kill();
                let _ = child.wait();
                break record_launch_attempt(root);
            }
            break match record_launch_attempt(root) {
                Ok(HealthAction::ContinueLaunch { attempt }) => {
                    Ok(HealthAction::StillRunning { attempt })
                }
                other => other,
            };
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    disarm_startup_receipt(root, &armed);
    result
}

#[cfg(windows)]
pub fn graceful_close_in_dir(app_dir: &Path, timeout_ms: u64) -> Result<(), InstallError> {
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WAIT_TIMEOUT};
    use windows::Win32::System::ProcessStatus::EnumProcesses;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        QueryFullProcessImageNameW, WaitForSingleObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
    };
    use windows::core::{BOOL, PWSTR};

    let needle = normalize_cmp(app_dir);
    let prefix = format!("{needle}\\");
    let my_pid = std::process::id();

    let mut pids = vec![0u32; 4096];
    let mut bytes_returned = 0u32;
    let ok = unsafe {
        EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * std::mem::size_of::<u32>()) as u32,
            &mut bytes_returned,
        )
    };
    if ok.is_err() {
        return Ok(());
    }
    let count = (bytes_returned as usize) / std::mem::size_of::<u32>();
    let mut matching_pids = Vec::new();
    let mut name_buf = [0u16; 1024];

    for &pid in &pids[..count] {
        if pid == 0 || pid == my_pid {
            continue;
        }
        let Ok(handle) = (unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )
        }) else {
            continue;
        };
        let mut len = name_buf.len() as u32;
        let queried = unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(name_buf.as_mut_ptr()),
                &mut len,
            )
        };
        if queried.is_ok() {
            let full = String::from_utf16_lossy(&name_buf[..len as usize]).to_ascii_lowercase();
            if full.starts_with(&prefix) {
                matching_pids.push((pid, handle));
                continue;
            }
        }
        unsafe {
            let _ = CloseHandle(handle);
        }
    }

    if matching_pids.is_empty() {
        return Ok(());
    }

    struct EnumCtx {
        pids: Vec<u32>,
    }
    for (pid, _) in &matching_pids {
        signal_quit(*pid);
    }
    let ctx = EnumCtx {
        pids: matching_pids.iter().map(|(p, _)| *p).collect(),
    };
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &*(lparam.0 as *const EnumCtx) };
        let mut wpid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut wpid));
        }
        if ctx.pids.contains(&wpid) {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, Default::default(), Default::default());
            }
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&ctx as *const EnumCtx as isize));
    }

    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut alive = Vec::new();
    for (pid, handle) in matching_pids {
        let rem = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .min(u32::MAX as u128) as u32;
        let waited = unsafe { WaitForSingleObject(handle, rem) };
        if waited == WAIT_TIMEOUT {
            alive.push((pid, handle));
        } else {
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    }
    if alive.is_empty() {
        return Ok(());
    }

    // A windowless host (EXO_HEADLESS_HOST) or a hung UI never answers WM_CLOSE: exactly the processes that keep
    // app locked so a rollback cannot rename it back. End them, then report a survivor rather than start renaming
    // a folder something still holds.
    use windows::Win32::System::Threading::{PROCESS_TERMINATE, TerminateProcess};
    let mut survivors = Vec::new();
    for (pid, handle) in alive {
        let terminate = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) };
        match terminate {
            Ok(terminator) => {
                let _ = unsafe { TerminateProcess(terminator, 1) };
                unsafe {
                    let _ = WaitForSingleObject(terminator, 10_000);
                    let _ = CloseHandle(terminator);
                    let _ = CloseHandle(handle);
                }
            }
            Err(_) => {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                survivors.push(pid);
            }
        }
    }
    if survivors.is_empty() {
        Ok(())
    } else {
        Err(InstallError::Win32(format!(
            "Exo could not be closed (process {survivors:?} is still running); the install was not changed"
        )))
    }
}

#[cfg(not(windows))]
pub fn graceful_close_in_dir(_app_dir: &Path, _timeout_ms: u64) -> Result<(), InstallError> {
    Ok(())
}

impl InstallRoot {
    pub fn at(base_dir: PathBuf) -> Self {
        Self {
            base_dir,
            is_test_root: false,
            registry_subkey: r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ExoLauncher"
                .to_string(),
            shortcuts_dir: None,
        }
    }
}

pub const STAGED_DIR_PREFIX: &str = "app.incoming-";
pub const STAGED_MANIFEST_NAME: &str = "payload-manifest.json";
pub const DELTA_FAILED_NAME: &str = "delta-failed.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StagedFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub setup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StagedManifest {
    pub schema: u32,
    pub version: String,
    pub files: Vec<StagedFile>,
}

impl StagedManifest {
    pub fn payload(&self) -> impl Iterator<Item = &StagedFile> {
        self.files.iter().filter(|f| !f.setup)
    }
}

pub fn is_staged_dir_name(name: &str) -> bool {
    name.len() == STAGED_DIR_PREFIX.len() + 32
        && name.starts_with(STAGED_DIR_PREFIX)
        && name[STAGED_DIR_PREFIX.len()..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()))
}

pub fn parse_staged_manifest(bytes: &[u8]) -> Result<StagedManifest, InstallError> {
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
        return Err(InstallError::InvalidArg(
            "payload manifest missing or too large".into(),
        ));
    }
    let manifest: StagedManifest = serde_json::from_slice(bytes)
        .map_err(|_| InstallError::InvalidArg("files.json is not a valid file list".into()))?;
    if manifest.schema != 1 || manifest.files.is_empty() || manifest.files.len() > 50_000 {
        return Err(InstallError::InvalidArg("invalid payload manifest".into()));
    }
    if !is_version(&manifest.version) {
        return Err(InstallError::InvalidArg(
            "the staged list has no usable version".into(),
        ));
    }
    let mut seen = HashSet::new();
    for file in &manifest.files {
        if !exo_delta::is_safe_relative_path(&file.path) {
            return Err(InstallError::SafetyRefusal(format!(
                "files.json names a path outside the app folder: {}",
                file.path
            )));
        }
        if !is_sha256_hex(&file.sha256) || !seen.insert(file.path.to_ascii_lowercase()) {
            return Err(InstallError::InvalidArg(format!(
                "duplicate or bad payload manifest entry: {}",
                file.path
            )));
        }
    }
    Ok(manifest)
}

pub fn read_staged_manifest(path: &Path) -> Result<StagedManifest, InstallError> {
    let meta = fs::symlink_metadata(path)?;
    if exo_delta::is_reparse_point(&meta) || meta.len() > 8 * 1024 * 1024 {
        return Err(InstallError::SafetyRefusal(
            "payload manifest cannot be a link".into(),
        ));
    }
    parse_staged_manifest(&fs::read(path)?)
}

fn staged_path(root: &Path, relative: &str) -> Result<PathBuf, InstallError> {
    let path = root.join(relative.replace('/', "\\"));
    let prefix = format!("{}\\", normalize_cmp(root));
    if !normalize_cmp(&path).starts_with(&prefix) {
        return Err(InstallError::SafetyRefusal(format!(
            "files.json names a path outside the staged folder: {relative}"
        )));
    }
    Ok(path)
}

fn walk_staged_files(root: &Path) -> Result<Vec<PathBuf>, InstallError> {
    let meta = fs::symlink_metadata(root)?;
    if exo_delta::is_reparse_point(&meta) {
        return Err(InstallError::SafetyRefusal(
            "update paths cannot be links".into(),
        ));
    }
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir)?.flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            if exo_delta::is_reparse_point(&meta) {
                return Err(InstallError::SafetyRefusal(
                    "payload links are not allowed".into(),
                ));
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                found.push(path);
            }
        }
    }
    Ok(found)
}

pub fn verify_staged_dir(incoming: &Path, manifest: &StagedManifest) -> Result<u64, InstallError> {
    let mut verified = 0u64;
    for file in manifest.payload() {
        let path = staged_path(incoming, &file.path)?;
        let meta = fs::symlink_metadata(&path).map_err(|_| {
            InstallError::InvalidArg(format!("the staged folder is missing {}", file.path))
        })?;
        if exo_delta::is_reparse_point(&meta) || !meta.is_file() || meta.len() != file.size {
            return Err(InstallError::InvalidArg(format!(
                "payload size mismatch: {}",
                file.path
            )));
        }
        if !sha256_file_hex(&path)?.eq_ignore_ascii_case(&file.sha256) {
            return Err(InstallError::InvalidArg(format!(
                "payload checksum mismatch: {}",
                file.path
            )));
        }
        verified += 1;
    }
    let listed: HashSet<String> = manifest
        .payload()
        .map(|f| f.path.replace('\\', "/").to_ascii_lowercase())
        .collect();
    let mut unexpected = 0usize;
    for path in walk_staged_files(incoming)? {
        let relative = path
            .strip_prefix(incoming)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase();
        if listed.contains(&relative) || is_root_payload_manifest(incoming, &path, manifest) {
            continue;
        }
        unexpected += 1;
    }
    if unexpected > 0 {
        return Err(InstallError::InvalidArg(
            "the staged folder has other files than files.json lists".into(),
        ));
    }
    Ok(verified)
}

/// The one file a staged folder carries that files.json cannot list: the manifest itself, written by
/// New-PayloadManifest.ps1 after it listed every payload file. It is never part of the payload, and counting it as an
/// unexpected file made every production file-level update on Windows fail verification before the first rename.
/// Only that exact name at the root of the staged folder is excused; any other extra file is still refused.
fn is_root_payload_manifest(incoming: &Path, path: &Path, manifest: &StagedManifest) -> bool {
    let named = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(STAGED_MANIFEST_NAME))
        && path
            .parent()
            .is_some_and(|parent| normalize_cmp(parent) == normalize_cmp(incoming));
    // It has to be the manifest this swap was given, entry for entry: the same version is not enough, or a different
    // valid manifest for that version would be excused and the payload it lists would never be checked. Only the
    // manifest's own entry is left out (a file cannot list itself), so every other path, size and digest must agree.
    named
        && read_staged_manifest(path)
            .map(|staged| same_payload_entries(&staged, manifest))
            .unwrap_or(false)
}

/// Whether two file lists name the same payload: every entry that is not the manifest itself matches in path, size and
/// SHA-256, and neither list has an entry the other lacks.
fn same_payload_entries(left: &StagedManifest, right: &StagedManifest) -> bool {
    if left.version != right.version {
        return false;
    }
    let key = |f: &StagedFile| f.path.replace('\\', "/").to_ascii_lowercase();
    let payload = |m: &StagedManifest| -> Vec<(String, u64, String)> {
        m.payload()
            .filter(|f| !f.path.eq_ignore_ascii_case(STAGED_MANIFEST_NAME))
            .map(|f| (key(f), f.size, f.sha256.to_ascii_lowercase()))
            .collect()
    };
    let a = payload(left);
    let b = payload(right);
    !a.is_empty() && a.len() == b.len() && a.iter().all(|entry| b.contains(entry))
}

pub fn delta_failed_json(version: &str, message: &str, at_utc: &str) -> Vec<u8> {
    let quote = |value: &str| serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        "{{\"schema\":1,\"version\":{},\"message\":{},\"atUtc\":{}}}",
        quote(version),
        quote(message),
        quote(at_utc)
    )
    .into_bytes()
}

pub fn write_delta_failed(
    updates_dir: &Path,
    version: &str,
    message: &str,
) -> Result<(), InstallError> {
    fs::create_dir_all(updates_dir)?;
    fs::write(
        updates_dir.join(DELTA_FAILED_NAME),
        delta_failed_json(version, message, &utc_now_iso()),
    )?;
    Ok(())
}

pub fn utc_now_iso() -> String {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = elapsed.as_secs();
    let (year, month, day) = civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:07}+00:00",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60,
        elapsed.subsec_nanos() / 100
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub fn user_message(err: &InstallError) -> String {
    match err {
        InstallError::Io(e) => e.to_string(),
        InstallError::Delta(e) => format!("{e:?}"),
        InstallError::Win32(m)
        | InstallError::InvalidArg(m)
        | InstallError::SafetyRefusal(m)
        | InstallError::Network(m)
        | InstallError::Health(m) => m.clone(),
    }
}

fn rename_with_retries(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = None;
    for _ in 0..10 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) => {
                last = Some(err);
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("the folder could not be moved")))
}

pub const JOURNAL_NAME: &str = "update-journal.json";

/// Written before the first rename of a swap, so a power loss or a crash between them leaves a record of which folder
/// holds which tree. It is removed only once a runnable tree is confirmed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwapJournal {
    pub schema: u32,
    pub version: String,
    /// The staging folder the swap was promoting, when one exists. Absent is represented as absent: an empty name
    /// must never be joined onto the root and read as the install itself.
    #[serde(default)]
    pub incoming: Option<String>,
    pub previous: Option<String>,
    /// swapping | swapped | rollback-failed
    pub phase: String,
    pub at_utc: String,
}

fn journal_path(root: &InstallRoot) -> PathBuf {
    root.base_dir.join(JOURNAL_NAME)
}

pub fn write_journal(root: &InstallRoot, journal: &SwapJournal) -> Result<(), InstallError> {
    fs::create_dir_all(&root.base_dir)?;
    let value =
        serde_json::to_value(journal).map_err(|err| InstallError::Health(err.to_string()))?;
    promotion_ledgers::write_record(root, JOURNAL_NAME, &value)?;
    Ok(())
}

pub fn read_journal(root: &InstallRoot) -> Option<SwapJournal> {
    let text = fs::read_to_string(journal_path(root)).ok()?;
    let mut journal: SwapJournal = serde_json::from_str(&text).ok()?;
    // Journals written before staging had its own optional field named an absent folder with an empty string.
    if journal.incoming.as_deref() == Some("") {
        journal.incoming = None;
    }
    Some(journal)
}

pub fn clear_journal(root: &InstallRoot) {
    if promotion_ledgers::pending(root) {
        return;
    }
    let _ = fs::remove_file(journal_path(root));
    let _ = fs::remove_file(root.base_dir.join("update-journal.json.tmp"));
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalRecovery {
    /// No swap was in flight.
    Nothing,
    /// The promoted tree was in place; the journal and any staging tree were finished off.
    Completed { version: String },
    /// The interrupted swap was undone and the earlier tree is back in `app`.
    Restored { from: PathBuf },
    /// The interrupted swap was pushed forward: `app` now holds the incoming tree.
    Promoted { version: String },
}

/// Finishes or undoes a swap that a power loss or a killed helper left between its renames. It runs before anything
/// starts the app, so a start can never find the installation with no `app` folder. The result always leaves
/// `app/ExoLauncher.exe` in place, holding either the old or the new complete tree.
pub fn recover_from_journal(root: &InstallRoot) -> Result<JournalRecovery, InstallError> {
    recover_promotion_ledgers(root)?;
    let Some(journal) = read_journal(root) else {
        return Ok(JournalRecovery::Nothing);
    };
    // Every name in the journal is checked before anything is looked at or moved. A name that is not this install's
    // own staging/backup folder fails the recovery and leaves the journal in place, so a forged or half-written entry
    // can never point a rename or a removal at the root, `app` or a path outside the install.
    let incoming = journal
        .incoming
        .as_deref()
        .map(|name| transaction_child(root, name, false))
        .transpose()?;
    let previous = match journal.previous.as_deref() {
        Some(name) => Some((name.to_string(), transaction_child(root, name, true)?)),
        None => None,
    };
    let app = root.app_dir();
    let live = app.join("ExoLauncher.exe").is_file();
    if live {
        // A rollback that could not finish is read before anything infers a promotion from the folders on disk: it
        // leaves the live tree exactly where it was, and it can leave a journal whose staging folder was already
        // renamed into `app`, so "the staging folder is gone" is true there too and must not be read as a finished
        // swap. Nothing here rewrites the version or the health record over a tree that was never promoted, and the
        // record stays so the failure is still visible.
        if journal.phase == "rollback-failed" {
            return Err(InstallError::Health(
                "the earlier rollback did not finish; the running build was left unchanged".into(),
            ));
        }
        // Only a staging folder that is gone says the promote happened. An absent staging folder (a journal that
        // never reached its first rename) leaves the live version file alone.
        let promoted = incoming.as_ref().is_some_and(|path| !path.is_dir());
        if promoted {
            // The promoted tree is the one that runs now; its version is the journal's.
            let _ = write_installed_version(root, &journal.version);
            if let Some((name, path)) = &previous
                && path.is_dir()
                && !read_health(root).ok().flatten().is_some_and(|health| {
                    health.version == journal.version && health.previous_dir.as_ref() == Some(name)
                })
            {
                // Between the two renames the swap got as far as promoting the new tree: track it so a build that
                // fails to start is still rolled back to the payload it replaced.
                let _ = write_health(
                    root,
                    &UpdateHealthState {
                        version: journal.version.clone(),
                        previous_dir: Some(name.clone()),
                        attempts: 0,
                        healthy: false,
                        rolled_back: false,
                        swapped_at_ms: now_ms(),
                    },
                );
            }
            clear_journal(root);
            return Ok(JournalRecovery::Completed {
                version: journal.version,
            });
        }
        // The journal was written but no rename happened: the install is the tree it always was. Staging stays on
        // disk for the explicit cleaner; nothing is deleted here.
        clear_journal(root);
        return Ok(JournalRecovery::Nothing);
    }

    // No live tree: the first rename happened and the second did not.
    if let Some((name, path)) = previous.clone()
        && path.is_dir()
    {
        if let Err(err) = restore_previous_verified(root, &path, &app) {
            let mut failed = journal.clone();
            failed.phase = "rollback-failed".into();
            failed.previous = Some(name);
            // The staging name has been consumed by the promotion (or never existed): a journal that kept it would
            // say on the next start that the promote happened. The failure record says only what failed.
            failed.incoming = None;
            let _ = write_journal(root, &failed);
            return Err(err);
        }
        if let Some(mut state) = read_health(root).ok().flatten() {
            state.rolled_back = true;
            state.previous_dir = None;
            let _ = write_health(root, &state);
        }
        clear_journal(root);
        return Ok(JournalRecovery::Restored { from: path });
    }

    if let Some(path) = &incoming
        && path.join("ExoLauncher.exe").is_file()
    {
        rename_with_retries(path, &app)?;
        if app.join("ExoLauncher.exe").is_file() {
            let _ = write_installed_version(root, &journal.version);
            clear_journal(root);
            return Ok(JournalRecovery::Promoted {
                version: journal.version,
            });
        }
    }
    Err(InstallError::Health(
        "an interrupted update left no runnable app folder to restore".into(),
    ))
}

pub const INSTALLING_MUTEX_NAME: &str = r"Local\ExoLauncher.Installing";

/// How long an engine waits for an install another engine is writing before it refuses to touch that install.
pub const INSTALLING_LOCK_TIMEOUT_MS: u32 = 60_000;

/// The shared install identity: absolute Windows path, with only ASCII letters folded.
pub(crate) fn install_path_identity(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    let path = expand_short_install_path(path);
    cmp_path_str(&path.to_string_lossy())
}

pub fn install_lock_name(root: &Path, production: &Path) -> String {
    let identity = install_path_identity(root);
    if identity == install_path_identity(production) {
        return INSTALLING_MUTEX_NAME.to_owned();
    }
    let bytes: Vec<_> = identity.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let id = sha256_hex(&bytes);
    format!("{INSTALLING_MUTEX_NAME}.{}", &id[..16])
}

pub fn installing_mutex_name(root: &InstallRoot) -> String {
    let production = std::env::var_os("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("ExoLauncher"))
        .unwrap_or_default();
    install_lock_name(&root.base_dir, &production)
}

// Windows PowerShell's GetFullPath resolves 8.3 components. Match it even for a root that is about to be created.
#[cfg(windows)]
fn expand_short_install_path(path: PathBuf) -> PathBuf {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Storage::FileSystem::GetLongPathNameW;
    use windows::core::PCWSTR;

    if !path.to_string_lossy().contains('~') {
        return path;
    }
    for ancestor in path.ancestors() {
        let source: Vec<_> = ancestor.as_os_str().encode_wide().chain([0]).collect();
        let source = PCWSTR(source.as_ptr());
        let capacity = unsafe { GetLongPathNameW(source, None) };
        if capacity == 0 {
            continue;
        }
        let mut buffer = vec![0; capacity as usize];
        let count = unsafe { GetLongPathNameW(source, Some(&mut buffer)) };
        if count != 0 && count < capacity {
            let mut full = PathBuf::from(OsString::from_wide(&buffer[..count as usize]));
            let suffix = path
                .strip_prefix(ancestor)
                .expect("ancestor of install path");
            if !suffix.as_os_str().is_empty() {
                full.push(suffix);
            }
            return full;
        }
    }
    path
}

/// Whether an install or update holds this install's transaction mutex.
#[cfg(windows)]
pub fn installing_mutex_held(root: &InstallRoot) -> bool {
    mutex_exists(&installing_mutex_name(root))
}

#[cfg(windows)]
pub(crate) fn mutex_exists(name: &str) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS};
    use windows::core::PCWSTR;
    let name = to_wide(name);
    match unsafe {
        OpenMutexW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
            false,
            PCWSTR(name.as_ptr()),
        )
    } {
        Ok(handle) => {
            unsafe {
                let _ = CloseHandle(handle);
            }
            true
        }
        Err(_) => false,
    }
}

#[cfg(not(windows))]
pub fn installing_mutex_held(_root: &InstallRoot) -> bool {
    false
}

/// Holds this install's transaction mutex for as long as it lives, so a launch made while this swap runs waits instead
/// of starting the old build out of a folder that is being renamed, and so two engines never swap one install at once.
/// Windows drops the name when the process ends.
#[cfg(windows)]
pub struct InstallingGuard {
    handle: windows::Win32::Foundation::HANDLE,
    owned: bool,
    recovered_ledgers: bool,
}

#[cfg(windows)]
impl InstallingGuard {
    /// Take ownership, accepting an abandoned transaction for recovery.
    pub fn acquire(root: &InstallRoot) -> Result<Self, InstallError> {
        let timeout = if root.is_test_root || cfg!(debug_assertions) {
            std::env::var("EXO_TEST_INSTALL_LOCK_MS")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(INSTALLING_LOCK_TIMEOUT_MS)
        } else {
            INSTALLING_LOCK_TIMEOUT_MS
        };
        Self::acquire_with_timeout(root, timeout)
    }

    pub fn acquire_with_timeout(root: &InstallRoot, timeout_ms: u32) -> Result<Self, InstallError> {
        use windows::Win32::Foundation::{
            ERROR_ALREADY_EXISTS, GetLastError, WAIT_ABANDONED, WAIT_OBJECT_0,
        };
        use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
        use windows::core::PCWSTR;

        let name = installing_mutex_name(root);
        let production = name == INSTALLING_MUTEX_NAME;
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        let name = to_wide(&name);
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
            .map_err(|e| InstallError::Win32(format!("CreateMutexW installing: {e}")))?;
        let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let mut guard = Self {
            handle,
            recovered_ledgers: false,
            owned: matches!(
                unsafe { WaitForSingleObject(handle, timeout_ms) },
                WAIT_OBJECT_0 | WAIT_ABANDONED
            ),
        };
        if !guard.owned {
            return Err(Self::busy());
        }
        // Shipped 4.2.x writers only kept the named object alive. A signaled mutex is safe only
        // once those writers have gone; an observer with an open handle doesn't count.
        while production && crate::processes::legacy_writer_active(root, existing) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Self::busy());
            }
            std::thread::sleep(remaining.min(Duration::from_millis(200)));
        }
        guard.recovered_ledgers = recover_promotion_ledgers(root)?;
        Ok(guard)
    }

    fn busy() -> InstallError {
        InstallError::SafetyRefusal(
            "Another Exo update is already running. Your installation was not changed.".into(),
        )
    }
}

#[cfg(windows)]
impl Drop for InstallingGuard {
    fn drop(&mut self) {
        unsafe {
            if self.owned {
                let _ = windows::Win32::System::Threading::ReleaseMutex(self.handle);
            }
            let _ = windows::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

#[cfg(not(windows))]
pub struct InstallingGuard {
    recovered_ledgers: bool,
}

#[cfg(not(windows))]
impl InstallingGuard {
    pub fn acquire(root: &InstallRoot) -> Result<Self, InstallError> {
        Ok(Self {
            recovered_ledgers: recover_promotion_ledgers(root)?,
        })
    }

    pub fn acquire_with_timeout(
        root: &InstallRoot,
        _timeout_ms: u32,
    ) -> Result<Self, InstallError> {
        Self::acquire(root)
    }
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Puts the previous tree back, retried and verified: `app` is always left with a runnable tree, and a failed
/// compensating move is never silent.
fn restore_previous_verified(
    root: &InstallRoot,
    previous: &Path,
    app_dir: &Path,
) -> Result<(), InstallError> {
    if !previous.is_dir() {
        return Err(InstallError::InvalidArg(
            "the previous payload is gone".into(),
        ));
    }
    let broken = root
        .base_dir
        .join(format!("app.failed-{}", unique_suffix()));
    let had_app = app_dir.exists();
    if had_app {
        rename_with_retries(app_dir, &broken)?;
    }
    if let Err(err) = rename_with_retries(previous, app_dir) {
        if had_app && !app_dir.exists() {
            let _ = rename_with_retries(&broken, app_dir);
        }
        return Err(InstallError::Io(err));
    }
    if !app_dir.join("ExoLauncher.exe").is_file() {
        let _ = rename_with_retries(app_dir, previous);
        if had_app {
            let _ = rename_with_retries(&broken, app_dir);
        }
        return Err(InstallError::Health(
            "the restored app folder has no ExoLauncher.exe".into(),
        ));
    }
    // The broken tree is moved aside (`app.failed-*`), never deleted: recovery only renames, and the explicit cleaner
    // removes what a later run leaves behind.
    // The version file follows the tree: a start that reads it must name the build that is actually there.
    sync_installed_version(root);
    Ok(())
}

/// Writes the version shape the host reads (`AppServices.RunningVersion`, its `..\VERSION` candidate) at the install
/// root. The installers write it; a tree restored from a backup brings its own back.
pub fn write_installed_version(root: &InstallRoot, version: &str) -> Result<(), InstallError> {
    if !is_version(version) {
        return Ok(());
    }
    fs::create_dir_all(&root.base_dir)?;
    let tmp = root.base_dir.join("VERSION.tmp");
    fs::write(&tmp, format!("{version}\r\n"))?;
    fs::rename(&tmp, root.base_dir.join("VERSION"))?;
    Ok(())
}

/// Makes the root version file describe the tree now in `app`: a restored backup brings its own version back, and a
/// tree that names no version leaves none behind rather than a name that would arm a receipt the build can never answer.
fn sync_installed_version(root: &InstallRoot) {
    let version = fs::read_to_string(root.app_dir().join("VERSION"))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|version| !version.is_empty() && version.len() <= 32 && is_version(version));
    match version {
        Some(version) => {
            let _ = write_installed_version(root, &version);
        }
        None => {
            let _ = fs::remove_file(root.base_dir.join("VERSION"));
        }
    }
}

pub fn close_and_swap(
    root: &InstallRoot,
    incoming: &Path,
    version: &str,
) -> Result<(Option<PathBuf>, f64), InstallError> {
    let app_dir = root.app_dir();
    let has_app = promotion_ledgers::directory(&app_dir)?;
    if has_app {
        graceful_close_in_dir(&app_dir, 15_000)?;
    }
    let t_swap = Instant::now();
    let policy = if fs::symlink_metadata(app_dir.join("ExoLauncher.exe"))
        .is_ok_and(|meta| meta.is_file() && !exo_delta::is_reparse_point(&meta))
        && installed_version(root).is_some()
    {
        RecoveryPolicy::Rollback
    } else {
        RecoveryPolicy::Repair
    };
    let planned = has_app.then(|| {
        root.base_dir
            .join(format!("{}{}", policy.backup_prefix(), unique_suffix()))
    });
    // Before the first rename: if this process dies between the two moves, the next start knows which folder holds
    // the new tree, which holds the old one, and that a swap was in flight.
    let mut journal = SwapJournal {
        schema: 1,
        version: version.to_string(),
        incoming: incoming
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()),
        previous: planned
            .as_ref()
            .filter(|_| policy == RecoveryPolicy::Rollback)
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned()),
        phase: "swapping".into(),
        at_utc: utc_now_iso(),
    };
    let health = UpdateHealthState {
        version: version.to_owned(),
        previous_dir: journal.previous.clone(),
        attempts: 0,
        healthy: false,
        rolled_back: false,
        swapped_at_ms: now_ms(),
    };
    let transaction = planned
        .as_ref()
        .map(|previous| {
            let nonce = new_health_nonce()?;
            let records = [
                native_outcome(version, policy.published_status()),
                health_ledger_record(version),
                serde_json::to_value(&health)
                    .map_err(|err| InstallError::Health(err.to_string()))?,
                pending_receipt_json(&app_dir.join("ExoLauncher.exe"), version, &nonce),
            ];
            PromotionLedgers::prepare(root, nonce, incoming, previous, policy, records)
        })
        .transpose();
    let transaction = match transaction {
        Ok(transaction) => transaction,
        Err(err) => return Err(promotion_refusal(root, err)),
    };
    if let Err(err) = write_journal(root, &journal) {
        return Err(promotion_refusal(root, err));
    }
    let previous_dir = if let Some(prev) = planned {
        match rename_with_retries(&app_dir, &prev) {
            Ok(()) => Some(prev),
            Err(err) => return Err(promotion_refusal(root, err.into())),
        }
    } else {
        None
    };
    if let Err(err) = rename_with_retries(incoming, &app_dir) {
        return Err(promotion_refusal(root, err.into()));
    }
    let swap_ms = t_swap.elapsed().as_secs_f64() * 1000.0;
    journal.phase = "swapped".into();
    let _ = write_journal(root, &journal);
    let published = if let Some(transaction) = transaction {
        transaction.publish(root)
    } else {
        promotion_ledgers::write_record(root, HEALTH_LEDGER_NAME, &health_ledger_record(version))
            .map_err(InstallError::Io)
            .and_then(|()| write_health(root, &health))
    };
    if let Err(err) = published {
        if previous_dir.is_none() && rename_with_retries(&app_dir, incoming).is_ok() {
            clear_journal(root);
        }
        return Err(promotion_refusal(root, err));
    }
    let _ = write_installed_version(root, version);
    // And the launcher outside `app` is refreshed to this build's engine, so the recovery entry never lags the app.
    install_launcher(root);
    if previous_dir.is_some() && policy == RecoveryPolicy::Repair {
        clear_journal(root);
        return Ok((None, swap_ms));
    }
    Ok((previous_dir, swap_ms))
}

fn health_ledger_record(version: &str) -> serde_json::Value {
    serde_json::json!({ "schema": 1, "healthyLaunches": 0, "version": version })
}

fn recover_promotion_ledgers(root: &InstallRoot) -> Result<bool, InstallError> {
    let recovered = promotion_ledgers::recover(root)?;
    if recovered {
        clear_journal(root);
    }
    Ok(recovered)
}

fn promotion_refusal(root: &InstallRoot, err: InstallError) -> InstallError {
    let mut message = format!("The update could not prepare startup verification: {err}");
    if let Err(recovery) = recover_promotion_ledgers(root) {
        message.push_str(&format!(" Recovery is still pending: {recovery}"));
    }
    record_install_error(root, &message);
    InstallError::Health(message)
}

fn native_outcome(version: &str, status: &str) -> serde_json::Value {
    serde_json::json!({
        "schema": 1, "source": "native", "version": version, "status": status, "atUtc": utc_now_iso(),
    })
}

fn settle_native_outcome(root: &InstallRoot, version: &str, status: &str) {
    let existing = fs::read(root.base_dir.join(UPDATE_RESULT_NAME))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    if existing.is_some_and(|record| {
        record["source"] == "native"
            && record["version"] == version
            && record["status"] == "checking-startup"
    }) {
        let _ = promotion_ledgers::write_record(
            root,
            UPDATE_RESULT_NAME,
            &native_outcome(version, status),
        );
    }
}

#[derive(Debug, Clone)]
pub struct SwapStagedOutcome {
    pub version: String,
    pub previous_dir: Option<PathBuf>,
    pub files_verified: u64,
    pub swap_ms: f64,
    pub health: Option<HealthAction>,
}

pub struct StagedSwapRequest<'a> {
    pub root: &'a InstallRoot,
    pub incoming: &'a Path,
    pub manifest: &'a StagedManifest,
    pub version: &'a str,
    pub setup_dir: Option<&'a Path>,
    pub updates_dir: Option<&'a Path>,
    pub launch_wait_ms: Option<u64>,
    /// The SHA-256 of the manifest bytes the host verified before it handed this update over. The helper re-hashes the
    /// staged `payload-manifest.json` and refuses when it is not that file, so a manifest swapped in after the host's
    /// check cannot become the list the swap trusts.
    pub manifest_sha256: Option<&'a str>,
}

/// Where a post-swap registration failure is noted. Deliberately not
/// `update-error.log`: `UpdateOutcome` reads that file as a failed update
/// when no succeeded result exists (the Rust path never writes one), so
/// logging a successful swap's registration failure there would make the
/// next launch report an update that installed fine as not installed.
pub const REGISTRATION_ERROR_NAME: &str = "registration-error.log";

pub fn register_install_best_effort(
    root: &InstallRoot,
    version: &str,
    installed_bytes: u64,
    installer_exe: &Path,
) {
    match register_install(root, version, installed_bytes, installer_exe) {
        Ok(_) => {
            let _ = fs::remove_file(root.base_dir.join(REGISTRATION_ERROR_NAME));
        }
        Err(err) => {
            eprintln!("exo-installer: registration failed after install: {err}");
            let _ = fs::write(
                root.base_dir.join(REGISTRATION_ERROR_NAME),
                format!(
                    "Registration after the update did not finish: {err} The installed app was updated; registration will be retried on the next update."
                ),
            );
        }
    }
}

pub fn swap_staged_dir(req: &StagedSwapRequest<'_>) -> Result<SwapStagedOutcome, InstallError> {
    let result = swap_staged_inner(req);
    if let Err(err) = &result {
        let message = user_message(err);
        finish_staged_failure(req.root, req.updates_dir, req.version, &message);
    }
    result
}

pub fn finish_staged_failure(
    root: &InstallRoot,
    updates: Option<&Path>,
    version: &str,
    message: &str,
) {
    record_staged_failure(root, updates, version, message);
    if !root.app_dir().join("ExoLauncher.exe").is_file() && !installed_host_running(root) {
        let _ = recover_from_journal(root);
    }
    let _ = reopen_installed_app(root);
}

pub fn record_staged_failure(
    root: &InstallRoot,
    updates: Option<&Path>,
    version: &str,
    message: &str,
) {
    if let Some(updates) = updates {
        let _ = write_delta_failed(updates, version, message);
    }
    record_install_error(
        root,
        &format!("The file-level update did not start: {message}"),
    );
}

fn swap_staged_inner(req: &StagedSwapRequest<'_>) -> Result<SwapStagedOutcome, InstallError> {
    let root = req.root;
    let incoming = req.incoming;
    let name = incoming
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| InstallError::InvalidArg("unexpected staging location".into()))?;
    if !is_staged_dir_name(name)
        || normalize_cmp(incoming.parent().unwrap_or(incoming)) != normalize_cmp(&root.base_dir)
    {
        return Err(InstallError::SafetyRefusal(
            "unexpected staging location".into(),
        ));
    }
    if req.manifest.version != req.version {
        return Err(InstallError::InvalidArg(
            "the staged files are for another version".into(),
        ));
    }
    // Authenticate the list before anything is renamed: the host hands over the digest of the manifest it verified,
    // and the staged manifest must be that same file. Matching version strings is not an identity check, and a helper
    // that is not handed a digest has nothing to check the list against, so it refuses.
    let expected = req.manifest_sha256.ok_or_else(|| {
        InstallError::SafetyRefusal(
            "the update's verified payload manifest digest is required; nothing was changed".into(),
        )
    })?;
    if !is_sha256_hex(expected) {
        return Err(InstallError::SafetyRefusal(
            "the update's manifest digest is not a SHA-256".into(),
        ));
    }
    let staged_manifest = incoming.join(STAGED_MANIFEST_NAME);
    let meta = fs::symlink_metadata(&staged_manifest).map_err(|_| {
        InstallError::SafetyRefusal(
            "the staged folder carries no payload manifest to authenticate".into(),
        )
    })?;
    if exo_delta::is_reparse_point(&meta) {
        return Err(InstallError::SafetyRefusal(
            "the staged payload manifest cannot be a link".into(),
        ));
    }
    let actual = sha256_file_hex(&staged_manifest)?;
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(InstallError::SafetyRefusal(
            "the staged payload manifest is not the one that was verified".into(),
        ));
    }
    for path in [&root.base_dir, &root.app_dir(), incoming] {
        if path.exists() && exo_delta::is_reparse_point(&fs::symlink_metadata(path)?) {
            return Err(InstallError::SafetyRefusal(
                "update paths cannot be links".into(),
            ));
        }
    }
    let app_dir = root.app_dir();
    if !app_dir.join("ExoLauncher.exe").is_file() {
        return Err(InstallError::InvalidArg(
            "the installed app folder is not where it should be".into(),
        ));
    }
    fs::create_dir_all(&root.base_dir)?;
    let files_verified = verify_staged_dir(incoming, req.manifest)?;
    let (previous_dir, swap_ms) = close_and_swap(root, incoming, req.version)?;

    let health = match req.launch_wait_ms {
        Some(wait_ms) => {
            // A child that could not be spawned at all left a swapped tree nothing is running from: roll back rather
            // than return an error over a broken install.
            let action = match watch_launch_with_rollback(
                root,
                Path::new("ExoLauncher.exe"),
                &[],
                wait_ms,
            ) {
                Ok(action) => action,
                Err(err) => {
                    // The restored tree is reopened once, by `swap_staged_dir`, which is the single place a failed
                    // swap leaves the user with an open Exo.
                    let _ = rollback_now(root);
                    return Err(err);
                }
            };
            if matches!(action, HealthAction::ContinueLaunch { .. }) {
                rollback_now(root)?;
            }
            // StillRunning: no receipt was armed and the new build is still
            // up. It was left running on purpose; reporting a rollback
            // here would be the lie this path exists to avoid.
            if action != HealthAction::NoPendingUpdate
                && !matches!(action, HealthAction::StillRunning { .. })
            {
                // Reopened by `swap_staged_dir` once, after this error is recorded.
                return Err(InstallError::Health(
                    "the new build did not start; the previous one is back".into(),
                ));
            }
            Some(action)
        }
        None => None,
    };

    // Setup's own files join the promoted tree first: the installer's uninstaller has to be in `app` before the
    // uninstall entry is written, or an update would remove the entry it should keep.
    if let Some(setup) = req.setup_dir {
        move_setup_files(setup, &app_dir)?;
    }
    // Registered only after the new tree is known to run (or is deliberately still running): a swap that rolled back
    // must not leave the failed version in the uninstall entry. The entry names the engine inside `app`, never the
    // staged helper under `updates\`, which the next cleanup deletes.
    let installer_exe = [root.app_dir().join("exo-installer.exe")]
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| {
            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("exo-installer.exe"))
        });
    let installed_bytes: u64 = {
        let mut total = 0u64;
        for file in walk_staged_files(&app_dir)? {
            total += fs::symlink_metadata(&file).map(|m| m.len()).unwrap_or(0);
        }
        total
    };
    // This build's engine takes over the launcher at the root, so the recovery entry is never an older one.
    register_install_best_effort(root, req.version, installed_bytes, &installer_exe);

    // A still-running, never-confirmed build keeps its previous payload: it is the only rollback copy if this build
    // later fails to start. Staging cleanup is the explicit `--clean` command's and the installer's job; a swap itself
    // never deletes a tree.
    // A runnable tree is confirmed: the journal has nothing left to say.
    clear_journal(root);
    if let Some(updates) = req.updates_dir {
        let _ = fs::remove_file(updates.join(DELTA_FAILED_NAME));
    }

    Ok(SwapStagedOutcome {
        version: req.version.to_string(),
        previous_dir,
        files_verified,
        swap_ms,
        health,
    })
}

pub fn installed_host_running(root: &InstallRoot) -> bool {
    #[cfg(windows)]
    {
        crate::processes::host_running(&root.app_dir().join("ExoLauncher.exe"))
    }
    #[cfg(not(windows))]
    {
        let _ = root;
        false
    }
}

/// Start the restored host if the failed update left this installation without a running host.
pub fn reopen_installed_app(root: &InstallRoot) -> Option<u32> {
    let exe = root.app_dir().join("ExoLauncher.exe");
    if promotion_ledgers::pending(root) || !exe.is_file() || installed_host_running(root) {
        return None;
    }
    let mut command = Command::new(&exe);
    // This start is the update's own: without the marker the build would hold itself back behind the install mutex
    // this helper still holds, and the user would be left with nothing on screen.
    command
        .env("EXO_FROM_SETUP", "1")
        .current_dir(root.app_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some((key, value)) = exo_handover::launch_env() {
        command.env(key, value);
    }
    let child = command.spawn().ok()?;
    exo_handover::launched(&root.app_dir());
    let pid = child.id();
    // Dropping a Child does not wait for or kill it: the new build keeps running on its own.
    drop(child);
    Some(pid)
}

/// Copies the installer engine to `<root>\Exo.exe`, the launcher every shortcut points at. It lives outside `app`
/// so a start can recover an install whose `app` folder is missing. Best effort: a swap that has already promoted a
/// healthy tree must not fail over a copy, and the next update tries again.
pub fn install_launcher(root: &InstallRoot) -> bool {
    let Some(source) = [root.app_dir().join("exo-installer.exe")]
        .into_iter()
        .find(|p| p.is_file())
    else {
        return false;
    };
    let target = root.base_dir.join(crate::shell_reg::LAUNCHER_NAME);
    let temporary = root.base_dir.join("Exo.exe.tmp");
    fs::copy(&source, &temporary).is_ok()
        && match fs::rename(&temporary, &target) {
            Ok(()) => true,
            // A running launcher holds the old file. The next start still works with the copy already there.
            Err(_) => {
                let _ = fs::remove_file(&temporary);
                target.is_file()
            }
        }
}

pub fn move_setup_files(setup_dir: &Path, app_dir: &Path) -> Result<u64, InstallError> {
    if !setup_dir.is_dir() {
        return Ok(0);
    }
    let mut moved = 0u64;
    for entry in fs::read_dir(setup_dir)?.flatten() {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if exo_delta::is_reparse_point(&meta) || !meta.is_file() {
            continue;
        }
        let target = app_dir.join(entry.file_name());
        if target.exists() {
            let _ = fs::remove_file(&target);
        }
        fs::rename(&path, &target)?;
        moved += 1;
    }
    let _ = fs::remove_dir_all(setup_dir);
    Ok(moved)
}

fn is_leftover_dir_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("app.") else {
        return false;
    };
    let rest = rest
        .strip_prefix("incoming")
        .or_else(|| rest.strip_prefix("previous"))
        .or_else(|| rest.strip_prefix("failed"));
    let Some(rest) = rest else {
        return false;
    };
    let rest = rest.strip_prefix("-dev").unwrap_or(rest);
    let Some(suffix) = rest.strip_prefix('-') else {
        return false;
    };
    !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn is_leftover_health_name(name: &str) -> bool {
    name == "update-health.json"
        || name == "update-pending.json"
        || (name.starts_with("update-health-") && name.ends_with(".json"))
}

fn older_than(path: &Path, age: Duration) -> bool {
    fs::symlink_metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|elapsed| elapsed > age)
}

/// Removes staging leftovers. A replaced payload (`app.previous-*`) is never removed here: the health ledger retires
/// the one backup its transaction recorded, after several healthy launches of the build that replaced it. Matching the
/// name alone would delete a backup another build still needs.
pub fn clean_leftovers(base_dir: &Path) -> Result<usize, InstallError> {
    if !base_dir.is_dir() {
        return Ok(0);
    }
    let named = base_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("ExoLauncher"));
    if !named {
        return Ok(0);
    }
    let mut removed = 0usize;
    for entry in fs::read_dir(base_dir)?.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if exo_delta::is_reparse_point(&meta) {
            continue;
        }
        if meta.is_dir()
            && is_leftover_dir_name(&name)
            && !name.starts_with("app.previous-")
            && fs::remove_dir_all(&path).is_ok()
        {
            removed += 1;
        } else if meta.is_file()
            && (is_leftover_health_name(&name) && older_than(&path, Duration::from_secs(86_400))
                || name == "update-error.log")
        {
            let _ = fs::remove_file(&path);
        }
    }
    let updates = base_dir.join("updates");
    if updates.is_dir() {
        for entry in fs::read_dir(&updates)?.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            // Staged helpers (`exo-installer-<hash>.exe`, written by AppUpdateService.Delta for each swap) went
            // uncleaned and piled up next to the downloaded installers.
            let staged_helper = name.starts_with("exo-installer-") && name.ends_with(".exe");
            if (name.starts_with("ExoLauncher-Setup-") || staged_helper)
                && older_than(&path, Duration::from_secs(600))
            {
                let _ = fs::remove_file(&path);
            }
        }
    }
    Ok(removed)
}

#[derive(Debug, PartialEq, Eq)]
pub enum HostExit {
    Exited,
    TimedOut,
}

#[cfg(windows)]
pub fn wait_for_pid(pid: u32, timeout_ms: u32) -> Result<HostExit, InstallError> {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    if pid == 0 || pid == std::process::id() {
        return Err(InstallError::InvalidArg("invalid host process id".into()));
    }
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else {
        return Ok(HostExit::Exited);
    };
    let status = unsafe { WaitForSingleObject(handle, timeout_ms) };
    unsafe {
        let _ = CloseHandle(handle);
    }
    match status {
        WAIT_OBJECT_0 => Ok(HostExit::Exited),
        WAIT_TIMEOUT => Ok(HostExit::TimedOut),
        _ => Err(InstallError::Win32(format!(
            "Cannot wait for Exo to exit: {status:?}"
        ))),
    }
}

#[cfg(not(windows))]
pub fn wait_for_pid(_pid: u32, _timeout_ms: u32) -> Result<HostExit, InstallError> {
    Ok(HostExit::Exited)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quit_event_is_named_for_the_process_exo_ui_listens_in() {
        assert_eq!(quit_event_name(4242), "Local\\ExoLauncher.Quit.4242");
    }

    #[cfg(windows)]
    #[test]
    fn closing_exo_signals_the_quit_event_of_a_process_that_listens() {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
        use windows::core::HSTRING;

        let pid = u32::MAX - std::process::id();
        assert!(!signal_quit(pid), "no listener, nothing to signal");
        let name = HSTRING::from(quit_event_name(pid));
        let event = unsafe { CreateEventW(None, false, false, &name) }.expect("listener event");
        assert!(signal_quit(pid));
        assert_eq!(unsafe { WaitForSingleObject(event, 0) }, WAIT_OBJECT_0);
        unsafe {
            let _ = CloseHandle(event);
        }
    }
    use crate::sha256::sha256_hex;
    use crate::shell_reg::remove_registry_key;

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!("exo-swap-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn manifest_json(version: &str, files: &[(&str, u64, &str)]) -> Vec<u8> {
        let entries: Vec<String> = files
            .iter()
            .map(|(path, size, sha)| {
                format!(r#"{{"path":"{path}","size":{size},"sha256":"{sha}"}}"#)
            })
            .collect();
        format!(
            r#"{{"schema":1,"version":"{version}","files":[{}]}}"#,
            entries.join(",")
        )
        .into_bytes()
    }

    fn staged_update(tag: &str, new_exe: &[u8]) -> (InstallRoot, PathBuf, StagedManifest, PathBuf) {
        let root_dir = tmp_dir(tag);
        let root = InstallRoot::isolated_test(root_dir.clone()).unwrap();
        fs::create_dir_all(root.app_dir()).unwrap();
        fs::write(root.app_dir().join("ExoLauncher.exe"), b"old-exe").unwrap();
        fs::write(root.app_dir().join("VERSION"), "4.0.0").unwrap();
        let incoming = root_dir.join(format!("app.incoming-{}", "a".repeat(31) + "b"));
        fs::create_dir_all(&incoming).unwrap();
        fs::write(incoming.join("ExoLauncher.exe"), new_exe).unwrap();
        let manifest_bytes = manifest_json(
            "4.0.1",
            &[(
                "ExoLauncher.exe",
                new_exe.len() as u64,
                &sha256_hex(new_exe),
            )],
        );
        // Production stages the manifest inside the folder too; the helper authenticates that file.
        fs::write(incoming.join(STAGED_MANIFEST_NAME), &manifest_bytes).unwrap();
        let manifest_path = root_dir.join("payload-manifest.json");
        fs::write(&manifest_path, &manifest_bytes).unwrap();
        let manifest = read_staged_manifest(&manifest_path).unwrap();
        (root, incoming, manifest, root_dir)
    }

    #[test]
    fn staged_manifest_guards_paths_and_hashes() {
        let sha = sha256_hex(b"hello");
        let good = manifest_json("4.0.1", &[("ExoLauncher.exe", 5, &sha)]);
        let manifest = parse_staged_manifest(&good).unwrap();
        assert_eq!(manifest.version, "4.0.1");
        assert_eq!(manifest.payload().count(), 1);

        let with_extras = format!(
            r#"{{"schema":1,"app":"launcher","version":"4.0.1","installer":"{}","pack":{{"name":"files.pack","size":9,"sha256":"{}"}},"files":[{{"path":"ExoLauncher.exe","size":5,"sha256":"{}","offset":0,"length":9,"setup":false}}]}}"#,
            "a".repeat(64),
            "b".repeat(64),
            sha
        );
        let parsed = parse_staged_manifest(with_extras.as_bytes()).unwrap();
        assert!(!parsed.files[0].setup);

        let traversal = manifest_json("4.0.1", &[("../evil.exe", 1, &sha)]);
        assert!(matches!(
            parse_staged_manifest(&traversal).unwrap_err(),
            InstallError::SafetyRefusal(_)
        ));
        let rooted = manifest_json("4.0.1", &[("C:/Windows/cmd.exe", 1, &sha)]);
        assert!(parse_staged_manifest(&rooted).is_err());
        let bad_sha = manifest_json("4.0.1", &[("ExoLauncher.exe", 5, "deadbeef")]);
        assert!(parse_staged_manifest(&bad_sha).is_err());
        let duplicate = manifest_json(
            "4.0.1",
            &[("ExoLauncher.exe", 5, &sha), ("exolauncher.exe", 5, &sha)],
        );
        assert!(parse_staged_manifest(&duplicate).is_err());
        let bad_schema = format!(
            r#"{{"schema":2,"version":"4.0.1","files":[{{"path":"ExoLauncher.exe","size":5,"sha256":"{sha}"}}]}}"#
        );
        assert!(parse_staged_manifest(bad_schema.as_bytes()).is_err());
        let empty = b"";
        assert!(parse_staged_manifest(empty).is_err());
    }

    #[test]
    fn staged_verify_accepts_a_matching_folder_and_rejects_tampering() {
        let root = tmp_dir("verify");
        let incoming = root.join(format!("app.incoming-{}", "0123456789abcdef".repeat(2)));
        fs::create_dir_all(&incoming).unwrap();
        fs::write(incoming.join("ExoLauncher.exe"), b"new-exe").unwrap();
        let manifest = parse_staged_manifest(&manifest_json(
            "4.0.1",
            &[("ExoLauncher.exe", 7, &sha256_hex(b"new-exe"))],
        ))
        .unwrap();
        assert_eq!(verify_staged_dir(&incoming, &manifest).unwrap(), 1);

        fs::write(incoming.join("ExoLauncher.exe"), b"bogus!!").unwrap();
        let tampered = verify_staged_dir(&incoming, &manifest).unwrap_err();
        assert!(matches!(
            tampered,
            InstallError::InvalidArg(ref m) if m.contains("checksum mismatch")
        ));

        fs::write(incoming.join("ExoLauncher.exe"), b"new-exe").unwrap();
        fs::write(incoming.join("extra.dll"), b"x").unwrap();
        let extra = verify_staged_dir(&incoming, &manifest).unwrap_err();
        assert!(matches!(
            extra,
            InstallError::InvalidArg(ref m) if m.contains("other files")
        ));

        assert!(!is_staged_dir_name(
            "app.incoming-0123456789ABCDEF0123456789ABCDEF"
        ));
        assert!(is_staged_dir_name(
            "app.incoming-0123456789abcdef0123456789abcdef"
        ));
        assert!(!is_staged_dir_name("app.incoming-xyz"));
        let _ = fs::remove_dir_all(&root);
    }

    /// The staged folder always carries the manifest that lists its own payload (New-PayloadManifest.ps1 writes it
    /// after listing every file, so it cannot list itself). Counting it as an unexpected file made every production
    /// file-level update on Windows fail verification before the first rename. Only that file at the root is excused.
    #[test]
    fn staged_verify_accepts_the_root_payload_manifest_and_still_rejects_other_extras() {
        let root = tmp_dir("verify-manifest");
        let incoming = root.join(format!("app.incoming-{}", "0123456789abcdef".repeat(2)));
        fs::create_dir_all(&incoming).unwrap();
        fs::write(incoming.join("ExoLauncher.exe"), b"new-exe").unwrap();
        let digest = sha256_hex(b"new-exe");
        let manifest_bytes = manifest_json("4.0.1", &[("ExoLauncher.exe", 7, &digest)]);
        fs::write(incoming.join(STAGED_MANIFEST_NAME), &manifest_bytes).unwrap();
        let manifest = parse_staged_manifest(&manifest_bytes).unwrap();

        assert_eq!(verify_staged_dir(&incoming, &manifest).unwrap(), 1);

        // The same name nested one level down is an ordinary unlisted file.
        fs::create_dir_all(incoming.join("nested")).unwrap();
        fs::write(incoming.join("nested").join(STAGED_MANIFEST_NAME), b"{}").unwrap();
        let nested = verify_staged_dir(&incoming, &manifest).unwrap_err();
        assert!(matches!(
            nested,
            InstallError::InvalidArg(ref m) if m.contains("other files")
        ));
        fs::remove_dir_all(incoming.join("nested")).unwrap();

        let other = manifest_json("9.9.9", &[]);
        fs::write(incoming.join(STAGED_MANIFEST_NAME), &other).unwrap();
        let wrong_manifest = verify_staged_dir(&incoming, &manifest).unwrap_err();
        assert!(matches!(
            wrong_manifest,
            InstallError::InvalidArg(ref m) if m.contains("other files")
        ));
        fs::write(incoming.join(STAGED_MANIFEST_NAME), &manifest_bytes).unwrap();
        assert_eq!(verify_staged_dir(&incoming, &manifest).unwrap(), 1);

        // Any other extra file is still refused next to the manifest.
        fs::write(incoming.join("extra.dll"), b"x").unwrap();
        let extra = verify_staged_dir(&incoming, &manifest).unwrap_err();
        assert!(matches!(
            extra,
            InstallError::InvalidArg(ref m) if m.contains("other files")
        ));
        let _ = fs::remove_dir_all(&root);
    }

    /// The payload a build replaced is the only copy a second launch can fall back to: it stays until several
    /// healthy launches have been counted, and the count is the same startup-health.json the C# host writes.
    #[test]
    fn healthy_launches_are_counted_and_retire_the_previous_payload_at_three() {
        let root_dir = tmp_dir("ledger");
        let root = InstallRoot::isolated_test(root_dir.clone()).unwrap();
        fs::create_dir_all(root.app_dir()).unwrap();
        fs::write(root.app_dir().join("ExoLauncher.exe"), b"new-exe").unwrap();
        fs::write(root.app_dir().join("VERSION"), b"4.0.1\r\n").unwrap();
        let previous = root_dir.join("app.previous-0123456789abcdef0123456789abcdef");
        fs::create_dir_all(&previous).unwrap();
        fs::write(previous.join("ExoLauncher.exe"), b"old-exe").unwrap();
        write_health(
            &root,
            &UpdateHealthState {
                version: "4.0.1".to_string(),
                previous_dir: Some(previous.file_name().unwrap().to_string_lossy().into_owned()),
                attempts: 0,
                healthy: false,
                rolled_back: false,
                swapped_at_ms: now_ms(),
            },
        )
        .unwrap();

        mark_healthy(&root).unwrap();
        assert!(
            previous.exists(),
            "the first healthy receipt must not retire the last-good payload"
        );
        assert_eq!(record_healthy_launch(&root, "4.0.1").unwrap(), 1);
        assert_eq!(record_healthy_launch(&root, "4.0.1").unwrap(), 2);
        assert!(previous.exists());
        assert_eq!(record_healthy_launch(&root, "4.0.1").unwrap(), 3);
        assert!(
            !previous.exists(),
            "three healthy launches retire the replaced payload"
        );
        let _ = fs::remove_dir_all(&root_dir);
    }

    #[test]
    fn a_failed_update_reopens_the_restored_build() {
        let root_dir = tmp_dir("reopen");
        let root = InstallRoot::isolated_test(root_dir.clone()).unwrap();
        fs::create_dir_all(root.app_dir()).unwrap();
        // An executable that exits at once, standing in for the restored build (the test binary would run the tests).
        let probe = std::path::Path::new(
            &std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()),
        )
        .join("System32")
        .join("where.exe");
        if !probe.is_file() {
            return;
        }
        fs::copy(&probe, root.app_dir().join("ExoLauncher.exe")).unwrap();

        let pid = reopen_installed_app(&root).expect("the restored build is started");
        assert!(pid > 0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while process_alive(pid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!process_alive(pid));

        fs::remove_file(root.app_dir().join("ExoLauncher.exe")).unwrap();
        assert!(
            reopen_installed_app(&root).is_none(),
            "a missing build is not reported as reopened"
        );
        let _ = fs::remove_dir_all(&root_dir);
    }

    #[test]
    fn a_finished_swap_leaves_no_recovery_journal() {
        let (root, incoming, manifest, root_dir) = staged_update("journal", b"new-exe");
        assert!(read_journal(&root).is_none());
        swap_staged_dir(&StagedSwapRequest {
            root: &root,
            incoming: &incoming,
            manifest: &manifest,
            version: "4.0.1",
            setup_dir: None,
            updates_dir: Some(&root_dir.join("updates")),
            launch_wait_ms: None,
            manifest_sha256: Some(
                &sha256_file_hex(&root_dir.join("payload-manifest.json")).unwrap(),
            ),
        })
        .unwrap();
        assert!(
            read_journal(&root).is_none(),
            "a confirmed swap has nothing left to recover"
        );
        let _ = fs::remove_dir_all(&root_dir);
    }

    #[test]
    fn swap_staged_dir_swaps_the_folders_and_records_health() {
        let (root, incoming, manifest, root_dir) = staged_update("swap", b"new-exe");
        let updates = root_dir.join("updates");
        let outcome = swap_staged_dir(&StagedSwapRequest {
            root: &root,
            incoming: &incoming,
            manifest: &manifest,
            version: "4.0.1",
            setup_dir: None,
            updates_dir: Some(&updates),
            launch_wait_ms: None,
            manifest_sha256: Some(
                &sha256_file_hex(&root_dir.join("payload-manifest.json")).unwrap(),
            ),
        })
        .unwrap();
        assert_eq!(outcome.files_verified, 1);
        assert_eq!(
            fs::read(root.app_dir().join("ExoLauncher.exe")).unwrap(),
            b"new-exe"
        );
        assert!(!incoming.exists());
        let previous = outcome.previous_dir.clone().unwrap();
        assert!(previous.is_dir());
        assert_eq!(
            fs::read(previous.join("ExoLauncher.exe")).unwrap(),
            b"old-exe"
        );
        let health = read_health(&root).unwrap().unwrap();
        assert_eq!(health.version, "4.0.1");
        assert!(!health.healthy);
        assert_eq!(
            health.previous_dir.as_deref(),
            previous.file_name().and_then(|n| n.to_str())
        );

        let (restored_from, _) = rollback_now(&root).unwrap();
        assert_eq!(restored_from, previous);
        assert!(!restored_from.exists());
        assert_eq!(
            fs::read(root.app_dir().join("ExoLauncher.exe")).unwrap(),
            b"old-exe"
        );
        assert!(read_health(&root).unwrap().unwrap().rolled_back);

        let _ = remove_registry_key(&root);
        let _ = fs::remove_dir_all(&root_dir);
    }

    #[test]
    fn swap_staged_dir_succeeds_when_registration_fails_after_the_swap() {
        let (root, incoming, manifest, root_dir) =
            staged_update("swap-registration-fails", b"new-exe");
        fs::write(root_dir.join("shortcuts"), b"blocked").unwrap();
        let updates = root_dir.join("updates");
        let outcome = swap_staged_dir(&StagedSwapRequest {
            root: &root,
            incoming: &incoming,
            manifest: &manifest,
            version: "4.0.1",
            setup_dir: None,
            updates_dir: Some(&updates),
            launch_wait_ms: None,
            manifest_sha256: Some(
                &sha256_file_hex(&root_dir.join("payload-manifest.json")).unwrap(),
            ),
        })
        .unwrap();
        assert_eq!(outcome.files_verified, 1);
        assert_eq!(
            fs::read(root.app_dir().join("ExoLauncher.exe")).unwrap(),
            b"new-exe"
        );
        assert!(!incoming.exists());
        let log = fs::read_to_string(root_dir.join(REGISTRATION_ERROR_NAME)).unwrap();
        assert!(
            log.contains("Registration after the update did not finish:"),
            "{log}"
        );
        assert!(log.contains("The installed app was updated"), "{log}");
        assert!(log.contains("next update"), "{log}");
        assert!(!log.contains("next launch"), "{log}");
        assert!(
            !root_dir.join("update-error.log").exists(),
            "a successful swap must not leave an update-error.log behind"
        );
        assert!(!updates.join(DELTA_FAILED_NAME).exists());

        let _ = remove_registry_key(&root);
        let _ = fs::remove_dir_all(&root_dir);
    }

    #[test]
    fn swap_staged_dir_writes_delta_failed_and_keeps_the_app() {
        let (root, incoming, manifest, root_dir) = staged_update("failed", b"new-exe");
        fs::write(incoming.join("ExoLauncher.exe"), b"tampered").unwrap();
        let updates = root_dir.join("updates");
        let err = swap_staged_dir(&StagedSwapRequest {
            root: &root,
            incoming: &incoming,
            manifest: &manifest,
            version: "4.0.1",
            setup_dir: None,
            updates_dir: Some(&updates),
            launch_wait_ms: None,
            manifest_sha256: Some(
                &sha256_file_hex(&root_dir.join("payload-manifest.json")).unwrap(),
            ),
        })
        .unwrap_err();
        assert!(matches!(err, InstallError::InvalidArg(ref m) if m.contains("mismatch")));
        assert_eq!(
            fs::read(root.app_dir().join("ExoLauncher.exe")).unwrap(),
            b"old-exe"
        );
        assert!(incoming.is_dir());
        assert!(!root_dir.join("app.previous-0").exists());

        let written = fs::read(updates.join(DELTA_FAILED_NAME)).unwrap();
        let text = std::str::from_utf8(&written).unwrap();
        let head = "{\"schema\":1,\"version\":\"4.0.1\",\"message\":\"payload size mismatch: ExoLauncher.exe\",\"atUtc\":\"";
        assert!(text.starts_with(head), "{text}");
        assert!(text.ends_with("+00:00\"}"), "{text}");
        assert_eq!(text.len(), head.len() + 35);
        assert!(root_dir.join("update-error.log").is_file());

        let _ = fs::remove_dir_all(&root_dir);
    }

    #[cfg(windows)]
    fn process_alive(pid: u32) -> bool {
        use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        };
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else {
            return false;
        };
        let alive = unsafe { WaitForSingleObject(handle, 0) } == WAIT_TIMEOUT;
        unsafe {
            let _ = CloseHandle(handle);
        }
        alive
    }

    #[cfg(windows)]
    #[test]
    fn swap_staged_dir_rolls_back_when_the_first_launch_does_not_become_healthy() {
        let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let exe_bytes =
            fs::read(PathBuf::from(windir).join("System32").join("whoami.exe")).unwrap();
        let (root, incoming, manifest, root_dir) = staged_update("swap-failed-launch", &exe_bytes);
        let updates = root_dir.join("updates");
        let err = swap_staged_dir(&StagedSwapRequest {
            root: &root,
            incoming: &incoming,
            manifest: &manifest,
            version: "4.0.1",
            setup_dir: None,
            updates_dir: Some(&updates),
            launch_wait_ms: Some(30_000),
            manifest_sha256: Some(
                &sha256_file_hex(&root_dir.join("payload-manifest.json")).unwrap(),
            ),
        })
        .unwrap_err();
        assert!(
            matches!(err, InstallError::Health(ref m) if m.contains("the new build did not start; the previous one is back")),
            "{err:?}"
        );
        assert_eq!(
            fs::read(root.app_dir().join("ExoLauncher.exe")).unwrap(),
            b"old-exe"
        );
        assert!(!incoming.exists());
        let health = read_health(&root).unwrap().unwrap();
        assert!(health.rolled_back);
        assert_eq!(health.attempts, 1);
        assert!(health.previous_dir.is_none());
        let failed = fs::read_to_string(updates.join(DELTA_FAILED_NAME)).unwrap();
        assert!(
            failed.contains("the new build did not start; the previous one is back"),
            "{failed}"
        );
        let log = fs::read_to_string(root_dir.join("update-error.log")).unwrap();
        assert!(log.contains("Your installation was not changed."), "{log}");

        let _ = remove_registry_key(&root);
        let _ = fs::remove_dir_all(&root_dir);
    }

    #[test]
    fn version_normalization_matches_the_csharp_receipt_check() {
        assert_eq!(normalize_version("0.1.0"), "0.1.0");
        assert_eq!(normalize_version("v0.1"), "0.1.0");
        assert_eq!(normalize_version("0.1.0.9"), "0.1.0");
        assert_eq!(normalize_version(" 0.1.1-beta+build "), "0.1.1");
        assert_eq!(normalize_version(""), "0.0.0");
    }

    #[test]
    fn startup_receipt_validation_mirrors_the_power_shell_check() {
        let root_dir = tmp_dir("receipt-check");
        let root = InstallRoot::isolated_test(root_dir.clone()).unwrap();
        let exe = root.app_dir().join("ExoLauncher.exe");
        let nonce = "0123456789abcdef0123456789abcdef";
        let receipt = serde_json::json!({
            "schema": 1,
            "nonce": nonce,
            "version": "v0.1",
            "processId": 4242,
            "executable": exe.to_string_lossy().replace('\\', "/"),
            "healthy": true,
        });
        fs::write(root.receipt_path(nonce), receipt.to_string()).unwrap();
        assert!(startup_receipt_healthy(&root, nonce, "0.1.0", &exe, 4242));
        assert!(!startup_receipt_healthy(&root, nonce, "0.1.0", &exe, 4243));
        assert!(!startup_receipt_healthy(
            &root,
            "fedcba9876543210fedcba9876543210",
            "0.1.0",
            &exe,
            4242
        ));
        assert!(!startup_receipt_healthy(&root, nonce, "0.2.0", &exe, 4242));
        let _ = fs::remove_dir_all(&root_dir);
    }

    #[cfg(windows)]
    #[test]
    fn watch_launch_with_rollback_kills_a_still_running_child_at_the_deadline() {
        let pid_env = "EXO_SWAP_TEST_HANG_PID_FILE";
        if let Ok(pid_file) = std::env::var(pid_env) {
            fs::write(&pid_file, std::process::id().to_string()).unwrap();
            std::thread::sleep(Duration::from_secs(60));
            return;
        }
        let root_dir = tmp_dir("watch-deadline");
        let root = InstallRoot::isolated_test(root_dir.clone()).unwrap();
        fs::create_dir_all(root.app_dir()).unwrap();
        fs::create_dir_all(root_dir.join("app.previous-hang")).unwrap();
        write_health(
            &root,
            &UpdateHealthState {
                version: "4.0.1".to_string(),
                previous_dir: Some("app.previous-hang".to_string()),
                attempts: 0,
                healthy: false,
                rolled_back: false,
                swapped_at_ms: now_ms(),
            },
        )
        .unwrap();
        let pid_path = root_dir.join("child.pid");
        let pid_file = pid_path.to_string_lossy().into_owned();
        let started = Instant::now();
        let action = watch_launch_with_rollback_inner(
            &root,
            &std::env::current_exe().unwrap(),
            &[
                "--exact".to_string(),
                "swap::tests::watch_launch_with_rollback_kills_a_still_running_child_at_the_deadline"
                    .to_string(),
                "--nocapture".to_string(),
            ],
            15_000,
            &[(pid_env, pid_file.as_str())],
            None,
        )
        .unwrap();
        assert_eq!(action, HealthAction::ContinueLaunch { attempt: 1 });
        assert!(
            started.elapsed() >= Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        assert!(
            started.elapsed() < Duration::from_secs(35),
            "{:?}",
            started.elapsed()
        );
        let pid_text = fs::read_to_string(&pid_path)
            .expect("child writes its pid file well before the deadline");
        let pid: u32 = pid_text.trim().parse().expect("child pid file holds a pid");
        assert!(!process_alive(pid));
        assert!(!root.pending_path().exists());
        let _ = fs::remove_dir_all(&root_dir);
    }

    #[cfg(windows)]
    #[test]
    fn watch_launch_accepts_the_csharp_startup_receipt_and_leaves_the_child_running() {
        let root_env = "EXO_SWAP_TEST_RECEIPT_ROOT";
        if let Ok(root_dir) = std::env::var(root_env) {
            let nonce = std::env::var(UPDATE_HEALTH_NONCE_ENV).expect("watcher arms the nonce");
            assert_eq!(nonce.len(), 32);
            let exe = std::env::current_exe().unwrap();
            let receipt = serde_json::json!({
                "schema": 1,
                "nonce": nonce,
                "version": "4.0.1",
                "processId": std::process::id(),
                "executable": exe.to_string_lossy(),
                "healthy": true,
            });
            fs::write(
                Path::new(&root_dir).join(format!("update-health-{nonce}.json")),
                receipt.to_string(),
            )
            .unwrap();
            return;
        }
        let root_dir = tmp_dir("watch-receipt");
        let root = InstallRoot::isolated_test(root_dir.clone()).unwrap();
        fs::create_dir_all(root.app_dir()).unwrap();
        let previous = root_dir.join("app.previous-receipt");
        fs::create_dir_all(&previous).unwrap();
        fs::write(previous.join("ExoLauncher.exe"), b"old-exe").unwrap();
        write_health(
            &root,
            &UpdateHealthState {
                version: "4.0.1".to_string(),
                previous_dir: Some("app.previous-receipt".to_string()),
                attempts: 0,
                healthy: false,
                rolled_back: false,
                swapped_at_ms: now_ms(),
            },
        )
        .unwrap();
        let root_s = root_dir.to_string_lossy().into_owned();
        let started = Instant::now();
        let action = watch_launch_with_rollback_inner(
            &root,
            &std::env::current_exe().unwrap(),
            &[
                "--exact".to_string(),
                "swap::tests::watch_launch_accepts_the_csharp_startup_receipt_and_leaves_the_child_running"
                    .to_string(),
                "--nocapture".to_string(),
            ],
            30_000,
            &[(root_env, root_s.as_str())],
            None,
        )
        .unwrap();
        assert_eq!(action, HealthAction::NoPendingUpdate);
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
        let health = read_health(&root).unwrap().unwrap();
        assert!(health.healthy);
        // One receipt no longer retires the last-good payload: it stays the rollback copy until the app has counted
        // several healthy launches (the C# ledger, tested there).
        assert_eq!(health.previous_dir.as_deref(), Some("app.previous-receipt"));
        assert_eq!(health.attempts, 0);
        assert!(
            previous.exists(),
            "the previous payload is kept past the first healthy receipt"
        );
        assert!(!root.pending_path().exists());
        let leftovers: Vec<String> = fs::read_dir(&root_dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.file_name().to_string_lossy().into_owned()))
            .filter(|n| n.starts_with("update-health-") && n != "update-health.json")
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        let _ = fs::remove_dir_all(&root_dir);
    }

    #[cfg(windows)]
    #[test]
    fn watch_launch_without_a_pending_update_never_kills_a_still_running_child() {
        let pid_env = "EXO_SWAP_TEST_HANG_PID_FILE";
        if let Ok(pid_file) = std::env::var(pid_env) {
            fs::write(&pid_file, std::process::id().to_string()).unwrap();
            std::thread::sleep(Duration::from_secs(60));
            return;
        }
        let root_dir = tmp_dir("watch-unarmed");
        let root = InstallRoot::isolated_test(root_dir.clone()).unwrap();
        fs::create_dir_all(root.app_dir()).unwrap();
        // No update-health.json: nothing is pending, so no receipt is armed
        // and the watcher has no proof this child is unhealthy.
        let pid_path = root_dir.join("child.pid");
        let pid_file = pid_path.to_string_lossy().into_owned();
        let action = watch_launch_with_rollback_inner(
            &root,
            &std::env::current_exe().unwrap(),
            &[
                "--exact".to_string(),
                "swap::tests::watch_launch_without_a_pending_update_never_kills_a_still_running_child"
                    .to_string(),
                "--nocapture".to_string(),
            ],
            10_000,
            &[(pid_env, pid_file.as_str())],
            None,
        )
        .unwrap();
        assert_eq!(action, HealthAction::NoPendingUpdate);
        let pid_text = fs::read_to_string(&pid_path)
            .expect("child writes its pid file well before the deadline");
        let pid: u32 = pid_text.trim().parse().expect("child pid file holds a pid");
        assert!(process_alive(pid), "unarmed child must be left running");
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::{
                OpenProcess, PROCESS_TERMINATE, TerminateProcess,
            };
            let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }.unwrap();
            unsafe {
                let _ = TerminateProcess(handle, 1);
                let _ = CloseHandle(handle);
            }
        }
        std::thread::sleep(Duration::from_millis(200));
        let _ = fs::remove_dir_all(&root_dir);
    }
    #[test]
    fn delta_failed_json_is_written_as_power_shell_does() {
        let bytes = delta_failed_json(
            "4.0.1",
            "The new build did not start; the previous one is back.",
            "2026-12-06T01:02:03.4567890+00:00",
        );
        assert_eq!(
            std::str::from_utf8(&bytes).unwrap(),
            "{\"schema\":1,\"version\":\"4.0.1\",\"message\":\"The new build did not start; the previous one is back.\",\"atUtc\":\"2026-12-06T01:02:03.4567890+00:00\"}"
        );
        let escaped = delta_failed_json(
            "4.0.1",
            "a \"quoted\" \\ message",
            "2026-12-06T01:02:03.4567890+00:00",
        );
        let text = std::str::from_utf8(&escaped).unwrap();
        assert!(text.contains(r#"\"quoted\""#), "{text}");
        assert!(text.contains(r#"\\ message"#), "{text}");

        let now = utc_now_iso();
        assert_eq!(now.len(), 33);
        assert!(now.ends_with("+00:00"));
        assert_eq!(&now[4..5], "-");
        assert_eq!(&now[10..11], "T");
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_000), (2024, 10, 4));
    }

    #[test]
    fn clean_removes_leftovers_and_keeps_the_app() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("ExoLauncher-clean-{}-{nanos}", std::process::id()));
        fs::create_dir_all(root.join("app")).unwrap();
        fs::write(root.join("app").join("ExoLauncher.exe"), b"x").unwrap();
        for name in [
            format!("app.incoming-{}", "c".repeat(32)),
            "app.previous-123".to_string(),
            "app.failed-b00".to_string(),
            "app.incoming-dev-xyz".to_string(),
        ] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        fs::create_dir_all(root.join("keep")).unwrap();
        fs::write(root.join("update-error.log"), b"note").unwrap();
        let old_health = root.join("update-health-old.json");
        fs::write(&old_health, b"{}").unwrap();
        let updates = root.join("updates");
        fs::create_dir_all(&updates).unwrap();
        let old_setup = updates.join("ExoLauncher-Setup-abc.exe");
        fs::write(&old_setup, b"setup").unwrap();
        for path in [&old_health, &old_setup] {
            fs::OpenOptions::new()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(SystemTime::now() - Duration::from_secs(2 * 86_400))
                .unwrap();
        }
        let fresh_health = root.join("update-health-fresh.json");
        fs::write(&fresh_health, b"{}").unwrap();
        let fresh_setup = updates.join("ExoLauncher-Setup-new.exe");
        fs::write(&fresh_setup, b"setup").unwrap();

        assert_eq!(clean_leftovers(&root).unwrap(), 3);
        assert!(
            root.join("app.previous-123").is_dir(),
            "the host's health ledger alone retires a backup, never the cleaner"
        );
        assert!(root.join("app").join("ExoLauncher.exe").is_file());
        assert!(root.join("keep").is_dir());
        assert!(!root.join("update-error.log").exists());
        assert!(!old_health.exists());
        assert!(fresh_health.exists());
        assert!(!old_setup.exists());
        assert!(fresh_setup.exists());
        let _ = fs::remove_dir_all(&root);

        assert_eq!(clean_leftovers(&tmp_dir("non-exo")).unwrap(), 0);
    }
    /// Every place this module deletes a tree, checked against the smaller design's rule: the ledger's guarded
    /// retirement is the only automatic one; the others are an explicit maintenance command or the setup folder a
    /// completed swap has already emptied. Recovery and journal replay have none.
    #[test]
    fn every_tree_deletion_is_the_guarded_retirement_or_an_explicit_cleanup() {
        let source = include_str!("swap.rs");
        let runtime = source.split("#[cfg(test)]").next().unwrap_or(source);
        let mut owner = String::new();
        let mut deletions = Vec::new();
        for line in runtime.lines() {
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed
                .strip_prefix("pub fn ")
                .or_else(|| trimmed.strip_prefix("fn "))
            {
                owner = rest
                    .split(['(', '<'])
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
            }
            if line.contains("remove_dir_all(") {
                deletions.push((owner.clone(), line.trim().to_string()));
            }
        }
        assert!(!deletions.is_empty(), "the scan found no deletion to check");
        for (owner, line) in deletions {
            assert!(
                matches!(
                    owner.as_str(),
                    "retire_recorded_previous" | "clean_leftovers" | "move_setup_files"
                ),
                "a tree is deleted outside the guarded retirement or an explicit cleanup, in {owner}: {line}"
            );
        }
    }
}
