use crate::InstallError;
use crate::sha256::sha256_file_hex;
use crate::shell_reg::register_install;
use exo_delta::{ApplySummary, apply_delta_pack};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const APP_USER_MODEL_ID: &str = "ImAvgErix.ExoLauncher";
pub const MAX_UNHEALTHY_ATTEMPTS: u32 = 2;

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

    pub fn isolated_test(root: PathBuf) -> Result<Self, InstallError> {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let prod = PathBuf::from(local).join("ExoLauncher");
            let norm_root = normalize_cmp(&root);
            let norm_prod = normalize_cmp(&prod);
            if norm_root == norm_prod || norm_root.starts_with(&format!("{norm_prod}\\")) {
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

    pub fn app_dir(&self) -> PathBuf {
        self.base_dir.join("app")
    }

    pub fn health_path(&self) -> PathBuf {
        self.base_dir.join("update-health.json")
    }
}

fn normalize_cmp(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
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
                let _ = fs::remove_dir_all(&incoming_dir);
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

pub fn mark_healthy(root: &InstallRoot) -> Result<(), InstallError> {
    if let Some(mut state) = read_health(root)? {
        state.healthy = true;
        if let Some(prev_name) = state.previous_dir.take() {
            let prev_path = root.base_dir.join(prev_name);
            if prev_path.exists() {
                let _ = fs::remove_dir_all(prev_path);
            }
        }
        write_health(root, &state)?;
    }
    Ok(())
}

pub fn rollback_now(root: &InstallRoot) -> Result<(PathBuf, u64), InstallError> {
    let t0 = Instant::now();
    let prev_path = resolve_previous_dir(root)?;
    let app_dir = root.app_dir();
    if app_dir.exists() {
        graceful_close_in_dir(&app_dir, 10_000)?;
        let broken = root
            .base_dir
            .join(format!("app.failed-{}", unique_suffix()));
        fs::rename(&app_dir, &broken)?;
        if let Err(err) = fs::rename(&prev_path, &app_dir) {
            let _ = fs::rename(&broken, &app_dir);
            return Err(InstallError::Io(err));
        }
        let _ = fs::remove_dir_all(&broken);
    } else {
        fs::rename(&prev_path, &app_dir)?;
    }
    let elapsed_ms = t0.elapsed().as_millis() as u64;
    if let Some(mut state) = read_health(root)? {
        state.rolled_back = true;
        state.previous_dir = None;
        write_health(root, &state)?;
    }
    Ok((prev_path, elapsed_ms))
}

fn resolve_previous_dir(root: &InstallRoot) -> Result<PathBuf, InstallError> {
    if let Some(state) = read_health(root)?
        && let Some(name) = state.previous_dir
    {
        let p = root.base_dir.join(&name);
        if p.is_dir() {
            return Ok(p);
        }
    }
    let mut candidates: Vec<PathBuf> = fs::read_dir(&root.base_dir)?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("app.previous-"))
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

pub fn watch_launch_with_rollback(
    root: &InstallRoot,
    exe_rel_or_abs: &Path,
    args: &[String],
    health_wait_ms: u64,
) -> Result<HealthAction, InstallError> {
    let exe = if exe_rel_or_abs.is_absolute() {
        exe_rel_or_abs.to_path_buf()
    } else {
        root.app_dir().join(exe_rel_or_abs)
    };
    let mut child = Command::new(&exe)
        .args(args)
        .current_dir(&root.base_dir)
        .spawn()?;
    let deadline = Instant::now() + Duration::from_millis(health_wait_ms);
    loop {
        if let Some(state) = read_health(root)?
            && state.healthy
        {
            return Ok(HealthAction::NoPendingUpdate);
        }
        if let Some(status) = child.try_wait()? {
            if status.success()
                && let Some(state) = read_health(root)?
                && state.healthy
            {
                return Ok(HealthAction::NoPendingUpdate);
            }
            return record_launch_attempt(root);
        }
        if Instant::now() >= deadline {
            return record_launch_attempt(root);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(windows)]
pub fn graceful_close_in_dir(app_dir: &Path, timeout_ms: u64) -> Result<(), InstallError> {
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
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
    for (_, handle) in matching_pids {
        let rem = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .min(u32::MAX as u128) as u32;
        unsafe {
            let _ = WaitForSingleObject(handle, rem);
            let _ = CloseHandle(handle);
        }
    }
    Ok(())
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
    let listed = manifest.payload().count();
    if walk_staged_files(incoming)?.len() != listed {
        return Err(InstallError::InvalidArg(
            "the staged folder has other files than files.json lists".into(),
        ));
    }
    Ok(verified)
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

pub fn close_and_swap(
    root: &InstallRoot,
    incoming: &Path,
    version: &str,
) -> Result<(Option<PathBuf>, f64), InstallError> {
    let app_dir = root.app_dir();
    if app_dir.exists() {
        graceful_close_in_dir(&app_dir, 15_000)?;
    }
    let t_swap = Instant::now();
    let previous_dir = if app_dir.exists() {
        let prev = root
            .base_dir
            .join(format!("app.previous-{}", unique_suffix()));
        rename_with_retries(&app_dir, &prev)?;
        Some(prev)
    } else {
        None
    };
    if let Err(err) = rename_with_retries(incoming, &app_dir) {
        if let Some(prev) = &previous_dir {
            let _ = rename_with_retries(prev, &app_dir);
        }
        let _ = fs::remove_dir_all(incoming);
        return Err(InstallError::Io(err));
    }
    let swap_ms = t_swap.elapsed().as_secs_f64() * 1000.0;
    let health = UpdateHealthState {
        version: version.to_string(),
        previous_dir: previous_dir
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned()),
        attempts: 0,
        healthy: false,
        rolled_back: false,
        swapped_at_ms: now_ms(),
    };
    write_health(root, &health)?;
    Ok((previous_dir, swap_ms))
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
}

pub fn swap_staged_dir(req: &StagedSwapRequest<'_>) -> Result<SwapStagedOutcome, InstallError> {
    let result = swap_staged_inner(req);
    if let Err(err) = &result {
        let message = user_message(err);
        if let Some(updates) = req.updates_dir {
            let _ = write_delta_failed(updates, req.version, &message);
        }
        let _ = fs::write(
            req.root.base_dir.join("update-error.log"),
            format!(
                "The file-level update did not start: {message} Your installation was not changed."
            ),
        );
    }
    result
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

    let installer_exe =
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("exo-installer.exe"));
    let installed_bytes: u64 = {
        let mut total = 0u64;
        for file in walk_staged_files(&app_dir)? {
            total += fs::symlink_metadata(&file).map(|m| m.len()).unwrap_or(0);
        }
        total
    };
    register_install(root, req.version, installed_bytes, &installer_exe)?;

    let health = match req.launch_wait_ms {
        Some(wait_ms) => {
            let action =
                watch_launch_with_rollback(root, Path::new("ExoLauncher.exe"), &[], wait_ms)?;
            if action != HealthAction::NoPendingUpdate {
                return Err(InstallError::Health(
                    "the new build did not start; the previous one is back".into(),
                ));
            }
            Some(action)
        }
        None => None,
    };

    if let Some(setup) = req.setup_dir {
        move_setup_files(setup, &app_dir)?;
    }
    if req.launch_wait_ms.is_some() {
        let _ = clean_leftovers(&root.base_dir);
    }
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
    name == "update-health.json" || (name.starts_with("update-health-") && name.ends_with(".json"))
}

fn older_than(path: &Path, age: Duration) -> bool {
    fs::symlink_metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|elapsed| elapsed > age)
}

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
        if meta.is_dir() && is_leftover_dir_name(&name) && fs::remove_dir_all(&path).is_ok() {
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
            if name.starts_with("ExoLauncher-Setup-") && older_than(&path, Duration::from_secs(600))
            {
                let _ = fs::remove_file(&path);
            }
        }
    }
    Ok(removed)
}

#[cfg(windows)]
pub fn wait_for_pid(pid: u32, timeout_ms: u64) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    if pid == 0 || pid == std::process::id() {
        return;
    }
    if let Ok(handle) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        unsafe {
            let _ = WaitForSingleObject(handle, timeout_ms.min(u64::from(u32::MAX)) as u32);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(not(windows))]
pub fn wait_for_pid(_pid: u32, _timeout_ms: u64) {}

#[cfg(test)]
mod tests {
    use super::*;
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
        let incoming = root_dir.join(format!("app.incoming-{}", "a".repeat(31) + "b"));
        fs::create_dir_all(&incoming).unwrap();
        fs::write(incoming.join("ExoLauncher.exe"), new_exe).unwrap();
        let manifest_path = root_dir.join("payload-manifest.json");
        fs::write(
            &manifest_path,
            manifest_json(
                "4.0.1",
                &[(
                    "ExoLauncher.exe",
                    new_exe.len() as u64,
                    &sha256_hex(new_exe),
                )],
            ),
        )
        .unwrap();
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

        let _ = remove_registry_key(&root.registry_subkey);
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

        assert_eq!(clean_leftovers(&root).unwrap(), 4);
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
}
