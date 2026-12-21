//! Exo's launcher: the stable entry point at the install root (`Exo.exe`), outside the `app` folder it starts.
//!
//! It exists because `app` is the one folder an update renames. A recovery entry inside it disappears exactly when it
//! is needed. Every shortcut, the Start menu, the taskbar pin and the protocol link point here instead. A start does
//! exactly one thing: finish or undo an interrupted swap by renaming folders back where they belong, then start
//! `app\ExoLauncher.exe` with every argument it was given. It never counts starts, never rolls back a healthy build
//! and never deletes anything; an install that cannot be started gets one message telling the user to run the
//! installer again.
use crate::InstallError;
use crate::swap::{
    InstallRoot, InstallingGuard, UPDATE_HEALTH_NONCE_ENV, read_pending_receipt,
    recover_from_journal,
};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

/// Passed to the build by the launcher when Shift is held or `--safe-mode` was asked for. The host uses it to skip
/// optional background work only; every normal start path stays the same.
pub const SAFE_MODE_FLAG: &str = "--safe-mode";
pub const SAFE_MODE_ENV: &str = "EXO_SAFE_MODE";
/// What a start says when there is no runnable tree and no swap left to finish.
pub const REPAIR_MESSAGE: &str = "Exo needs repair. Run the installer again from getexo.app.";
const LAUNCH_LOCK_TIMEOUT_MS: u32 = 180_000;
pub const BUSY_MESSAGE: &str = "Exo is finishing an update. Try again in a minute.";
pub const GETEXO_URL: &str = "https://getexo.app";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchOutcome {
    /// `app\ExoLauncher.exe` was started with exactly the arguments this start was given.
    Started { pid: u32, safe_mode: bool },
    /// An update held the install for the whole wait; the caller must exit with a busy error.
    Busy,
    /// There is no runnable tree: the user was told to run the installer again, and nothing was changed.
    NeedsRepair,
}

/// Starts one process. The real start is `Command::spawn`; the recovery model test passes a recorder so it can run
/// hundreds of start/crash sequences without a process per step, exercising the same decision path.
pub type Spawner<'a> = &'a dyn Fn(&Path, &[String], bool) -> std::io::Result<u32>;

fn spawn_build(exe: &Path, args: &[String], safe_mode: bool) -> std::io::Result<u32> {
    let mut command = Command::new(exe);
    command
        .current_dir(exe.parent().unwrap_or(exe))
        .args(args)
        .stdin(Stdio::null());
    if safe_mode {
        command.arg(SAFE_MODE_FLAG);
        command.env(SAFE_MODE_ENV, "1");
    }
    command.env("EXO_FROM_SETUP", "1");
    command.env_remove(UPDATE_HEALTH_NONCE_ENV);
    if let Some(nonce) = pending_promotion(exe) {
        command.env(UPDATE_HEALTH_NONCE_ENV, nonce);
    }
    let child = command.spawn()?;
    let pid = child.id();
    drop(child);
    Ok(pid)
}

fn pending_promotion(exe: &Path) -> Option<String> {
    let record = read_pending_receipt(exe).ok()??;
    let marker = exe.parent()?.join(".exo-promotion");
    let meta = fs::symlink_metadata(&marker).ok()?;
    if !meta.is_file() || exo_delta::is_reparse_point(&meta) || meta.len() > 64 {
        return None;
    }
    (fs::read_to_string(marker).ok()?.trim() == record.nonce).then_some(record.nonce)
}

/// Whether `app` holds a runnable tree: the executable the whole start path reasons about is there.
pub fn app_is_runnable(root: &InstallRoot) -> bool {
    root.app_dir().join("ExoLauncher.exe").is_file()
}

/// Shift held at a launcher start asks for Safe Mode. It is only ever read here, at the one entry point a person
/// starts; nothing else infers it.
#[cfg(windows)]
pub fn shift_held() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    unsafe { (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
}

#[cfg(not(windows))]
pub fn shift_held() -> bool {
    false
}

/// The launcher's whole start: finish or undo an interrupted swap, then start `app\ExoLauncher.exe`, or say that the
/// install needs the installer.
pub fn run_launcher(
    root: &InstallRoot,
    extra_args: &[String],
    safe_mode: bool,
) -> Result<LaunchOutcome, InstallError> {
    run_launcher_with(root, extra_args, safe_mode, &spawn_build)
}

/// `run_launcher` with the process start supplied by the caller.
pub fn run_launcher_with(
    root: &InstallRoot,
    extra_args: &[String],
    safe_mode: bool,
    spawner: Spawner<'_>,
) -> Result<LaunchOutcome, InstallError> {
    // A swap under way owns `app`: wait for it instead of starting the tree it is renaming. The transaction is then
    // taken for this start's own journal replay and kept until the build has been spawned, so a swap cannot begin in
    // the middle of a recovery and a replay cannot run inside another helper's swap.
    let timeout = if root.is_test_root {
        std::env::var("EXO_TEST_LAUNCH_LOCK_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(LAUNCH_LOCK_TIMEOUT_MS)
    } else {
        LAUNCH_LOCK_TIMEOUT_MS
    };
    let transaction = match InstallingGuard::acquire_with_timeout(root, timeout) {
        Ok(transaction) => transaction,
        Err(InstallError::SafetyRefusal(_)) => {
            show_message(BUSY_MESSAGE, false);
            return Ok(LaunchOutcome::Busy);
        }
        Err(error) => return Err(error),
    };
    // Journal replay only renames folders. A journal that names a path this install does not own is left exactly as
    // it is, and the live build is still what starts.
    if let Err(err) = recover_from_journal(root) {
        crate::swap::record_install_error(
            root,
            &format!("An interrupted update could not be finished: {err}"),
        );
    }
    if !app_is_runnable(root) {
        drop(transaction);
        show_message(REPAIR_MESSAGE, true);
        return Ok(LaunchOutcome::NeedsRepair);
    }
    let started = spawner(
        &root.app_dir().join("ExoLauncher.exe"),
        extra_args,
        safe_mode,
    );
    drop(transaction);
    let pid = started.map_err(|e| InstallError::Win32(format!("Exo could not be started: {e}")))?;
    Ok(LaunchOutcome::Started { pid, safe_mode })
}

/// One plain message, then the place that can repair the install. No window, no buttons of our own, nothing that has
/// to be maintained. A headless run (a test, a scheduled start) leaves a line on stderr instead.
fn show_message(message: &str, offer_download: bool) {
    if std::env::var_os("EXO_LAUNCHER_NO_UI").is_some() {
        eprintln!("{message}");
        return;
    }
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::{
            MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL,
        };
        use windows::core::PCWSTR;
        let wide = |s: &str| {
            s.encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        };
        let text = wide(message);
        let title = wide("Exo Launcher");
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
        if !offer_download {
            return;
        }
        let verb = wide("open");
        let url = wide(GETEXO_URL);
        unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(url.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = offer_download;
        eprintln!("{message}");
    }
}
