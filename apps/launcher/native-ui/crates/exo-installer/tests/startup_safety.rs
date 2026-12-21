//! Startup-safety flows driven end to end: the real `exo-installer` binary in its `--swap-staged` and default launch
//! modes, a real probe executable standing in for `app\ExoLauncher.exe`, and real temporary install roots. Every case
//! here fails on the commit before the fixes: Exo.exe only launched with `--launch`, the helper ignored the host's
//! manifest digest, journal replay could delete the install, uninstall could erase user data, and activation clicks
//! were counted as failed starts.
use exo_installer::launcher::{LaunchOutcome, REPAIR_MESSAGE, run_launcher_with};
use exo_installer::sha256::{sha256_file_hex, sha256_hex};
use exo_installer::swap::{
    HEALTH_LEDGER_NAME, InstallRoot, JournalRecovery, StagedSwapRequest, SwapJournal,
    UpdateHealthState, installing_mutex_held, read_health, read_health_ledger, read_journal,
    read_staged_manifest, record_healthy_launch, recover_from_journal, rollback_now,
    swap_staged_dir, write_health, write_journal,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PROBE: &str = env!("CARGO_BIN_EXE_launch_probe");
const INSTALLER: &str = env!("CARGO_BIN_EXE_exo-installer");

// Different fixture profiles still resolve to the same Windows installation mutex.
#[cfg(windows)]
static DEFAULT_ROOT_FIXTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn tmp(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("exo-startup-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    path
}

fn root_at(dir: &Path) -> InstallRoot {
    InstallRoot::isolated_test(dir.to_path_buf()).unwrap()
}

/// A complete runnable tree in `folder`: the probe executable plus the version file the launcher reads.
fn build_tree(folder: &Path, version: &str) {
    fs::create_dir_all(folder).unwrap();
    fs::copy(PROBE, folder.join("ExoLauncher.exe")).unwrap();
    fs::write(folder.join("VERSION"), format!("{version}\r\n")).unwrap();
}

fn manifest_json(version: &str, files: &[(&str, u64, &str)]) -> Vec<u8> {
    let entries: Vec<String> = files
        .iter()
        .map(|(path, size, sha)| format!(r#"{{"path":"{path}","size":{size},"sha256":"{sha}"}}"#))
        .collect();
    format!(
        r#"{{"schema":1,"version":"{version}","files":[{}]}}"#,
        entries.join(",")
    )
    .into_bytes()
}

/// A staged update: `app` holds `old-exe`, and `app.incoming-<32 hex>` holds a verified new tree.
struct Staged {
    root: InstallRoot,
    dir: PathBuf,
    incoming: PathBuf,
    manifest_path: PathBuf,
}

fn stage(dir: &Path, new_exe: &[u8]) -> Staged {
    let root = root_at(dir);
    fs::create_dir_all(root.app_dir()).unwrap();
    fs::write(root.app_dir().join("ExoLauncher.exe"), b"old-exe").unwrap();
    fs::write(root.app_dir().join("VERSION"), "4.0.0").unwrap();
    let incoming = dir.join(format!("app.incoming-{}", "a".repeat(31) + "b"));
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
    // Production stages the manifest inside the folder too (New-PayloadManifest.ps1 writes it); the helper
    // authenticates that file.
    fs::write(incoming.join("payload-manifest.json"), &manifest_bytes).unwrap();
    let manifest_path = dir.join("payload-manifest.json");
    fs::write(&manifest_path, &manifest_bytes).unwrap();
    Staged {
        root,
        dir: dir.to_path_buf(),
        incoming,
        manifest_path,
    }
}

fn spawn_installer(args: &[&str]) -> Child {
    Command::new(INSTALLER)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the installer binary starts")
}

fn wait_for<F: FnMut() -> bool>(limit: Duration, what: &str, mut f: F) {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for {what}");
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

fn ledger_root(dir: &Path) -> InstallRoot {
    root_at(dir)
}

/// The launcher entry every shortcut names: the installer binary copied to `<root>\Exo.exe`, exactly as NSIS and
/// `install_launcher` place it.
fn place_root_exo(dir: &Path) -> PathBuf {
    let exo = dir.join("Exo.exe");
    fs::copy(INSTALLER, &exo).unwrap();
    exo
}

/// Runs the root entry the way a shortcut or protocol handler does: no installer command, no `--launch`.
fn run_root_exo(dir: &Path, args: &[&str], probe_file: Option<&Path>) -> Output {
    let exo = dir.join("Exo.exe");
    let mut command = Command::new(&exo);
    command
        .args(args)
        .env("EXO_LAUNCHER_NO_UI", "1")
        .stdin(Stdio::null());
    if let Some(marker) = probe_file {
        command.env("EXO_PROBE_FILE", marker);
    }
    command.output().expect("the root Exo.exe starts")
}

// ---------------------------------------------------------------------------------------------------------------
// The health ledger: one schema with the C# host, one count per build.
// ---------------------------------------------------------------------------------------------------------------

/// The C# host writes `{"schema":1,"healthyLaunches":3,"version":"0.1.0"}` (`UpdateHealthLedger`). The Rust side has to
/// read that exact file and, on 0.1.1's first launch, count one — not four.
#[test]
fn the_ledger_is_one_schema_and_a_new_build_restarts_the_count() {
    let dir = tmp("ledger");
    let root = ledger_root(&dir);
    fs::write(
        dir.join(HEALTH_LEDGER_NAME),
        r#"{"schema":1,"healthyLaunches":3,"version":"0.1.0"}"#,
    )
    .unwrap();

    let ledger = read_health_ledger(&root);
    assert_eq!(
        ledger.healthy_launches, 3,
        "the host's camelCase field is read"
    );
    assert_eq!(ledger.version, "0.1.0");

    assert_eq!(record_healthy_launch(&root, "0.1.1").unwrap(), 1);
    let written = fs::read_to_string(dir.join(HEALTH_LEDGER_NAME)).unwrap();
    assert!(written.contains("\"healthyLaunches\":1"), "{written}");
    assert!(written.contains("\"version\":\"0.1.1\""), "{written}");
    assert_eq!(read_health_ledger(&root).healthy_launches, 1);

    // The same build keeps counting.
    assert_eq!(record_healthy_launch(&root, "0.1.1").unwrap(), 2);
    assert_eq!(record_healthy_launch(&root, "v0.1.1+build").unwrap(), 3);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_swap_starts_the_ledger_over_for_the_build_it_promotes() {
    let dir = tmp("ledger-swap");
    let staged = stage(&dir, b"new-exe");
    fs::write(
        dir.join(HEALTH_LEDGER_NAME),
        r#"{"schema":1,"healthyLaunches":3,"version":"4.0.0"}"#,
    )
    .unwrap();
    let manifest = read_staged_manifest(&staged.manifest_path).unwrap();
    swap_staged_dir(&StagedSwapRequest {
        root: &staged.root,
        incoming: &staged.incoming,
        manifest: &manifest,
        version: "4.0.1",
        setup_dir: None,
        updates_dir: None,
        launch_wait_ms: None,
        manifest_sha256: Some(&sha256_file_hex(&staged.manifest_path).unwrap()),
    })
    .unwrap();
    let ledger = read_health_ledger(&staged.root);
    assert_eq!(
        ledger.healthy_launches, 0,
        "the old build's launches say nothing about this one"
    );
    assert_eq!(ledger.version, "4.0.1");
    let _ = fs::remove_dir_all(&dir);
}

/// A staged update whose payload carries the update engine and the installer's uninstaller, as a release's does.
fn install_a_payload_with_the_engine(dir: &Path) -> (Staged, Vec<u8>) {
    let staged = stage(dir, b"new-exe");
    let engine = fs::read(INSTALLER).unwrap();
    fs::write(staged.incoming.join("exo-installer.exe"), &engine).unwrap();
    fs::write(
        staged.incoming.join("Uninstall.exe"),
        b"installer-uninstaller",
    )
    .unwrap();
    let manifest_bytes = manifest_json(
        "4.0.1",
        &[
            ("ExoLauncher.exe", 7, &sha256_hex(b"new-exe")),
            (
                "exo-installer.exe",
                engine.len() as u64,
                &sha256_hex(&engine),
            ),
            ("Uninstall.exe", 21, &sha256_hex(b"installer-uninstaller")),
        ],
    );
    fs::write(
        staged.incoming.join("payload-manifest.json"),
        &manifest_bytes,
    )
    .unwrap();
    fs::write(&staged.manifest_path, &manifest_bytes).unwrap();
    let manifest = read_staged_manifest(&staged.manifest_path).unwrap();
    swap_staged_dir(&StagedSwapRequest {
        root: &staged.root,
        incoming: &staged.incoming,
        manifest: &manifest,
        version: "4.0.1",
        setup_dir: Some(&dir.join("updates")),
        updates_dir: Some(&dir.join("updates")),
        launch_wait_ms: None,
        manifest_sha256: Some(&sha256_file_hex(&staged.manifest_path).unwrap()),
    })
    .unwrap();
    (staged, engine)
}

/// The install's own version file, and the launcher where every shortcut points, are written by the swap: without them
/// a start cannot name the build it launches, and the shortcut would open a folder that is being renamed.
#[test]
fn a_swap_leaves_the_launcher_and_the_version_the_shortcuts_use() {
    let dir = tmp("launcher-install");
    let (staged, engine) = install_a_payload_with_the_engine(&dir);

    let launcher = dir.join("Exo.exe");
    assert!(
        launcher.is_file(),
        "the shortcut's target exists after an install"
    );
    assert_eq!(fs::read(&launcher).unwrap(), engine);
    assert_eq!(
        fs::read_to_string(dir.join("VERSION")).unwrap().trim(),
        "4.0.1",
        "a start can name the build it is starting"
    );
    let _ = exo_installer::shell_reg::remove_registry_key(&staged.root);
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------------------------
// Uninstall: the installer's own, with its confirmation. Exo.exe has no uninstall path and deletes no user data.
// ---------------------------------------------------------------------------------------------------------------

/// One string value of the install's own registry key (a test root's, which the tests then remove).
#[cfg(windows)]
fn read_registry_string(root: &InstallRoot, value: &str) -> Option<String> {
    use windows::Win32::System::Registry::{
        KEY_READ, REG_SZ, RegCloseKey, RegLoadAppKeyW, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(std::iter::once(0)).collect() };
    let hive_path = wide(&root.base_dir.join("registry.hiv").to_string_lossy());
    let mut hive = Default::default();
    unsafe { RegLoadAppKeyW(PCWSTR(hive_path.as_ptr()), &mut hive, KEY_READ.0, 0, None) }
        .ok()
        .unwrap();
    let key = wide(&root.registry_subkey);
    let value = wide(value);
    let mut handle = Default::default();
    let opened =
        unsafe { RegOpenKeyExW(hive, PCWSTR(key.as_ptr()), Some(0), KEY_READ, &mut handle) }
            .is_ok();
    unsafe {
        RegCloseKey(hive).ok().unwrap();
    }
    if !opened {
        return None;
    }
    let mut kind = REG_SZ;
    let mut size = 0u32;
    let mut text = Vec::new();
    let read = unsafe {
        RegQueryValueExW(
            handle,
            PCWSTR(value.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if read.is_ok() && size > 0 {
        text.resize(size as usize / 2, 0u16);
        let ok = unsafe {
            RegQueryValueExW(
                handle,
                PCWSTR(value.as_ptr()),
                None,
                Some(&mut kind),
                Some(text.as_mut_ptr() as *mut u8),
                Some(&mut size),
            )
        }
        .is_ok();
        if !ok {
            text.clear();
        }
    }
    unsafe {
        let _ = RegCloseKey(handle);
    }
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    (end > 0).then(|| String::from_utf16_lossy(&text[..end]))
}

/// Apps & features must uninstall through the installer's own uninstaller, with its confirmation. The launcher is not
/// an uninstaller, and an install without that uninstaller has no entry rather than one aimed at some other root.
#[cfg(windows)]
#[test]
fn the_uninstall_entry_is_the_installers_own_and_never_the_launcher() {
    let dir = tmp("uninstall-entry");
    let (staged, _engine) = install_a_payload_with_the_engine(&dir);
    let entry = read_registry_string(&staged.root, "UninstallString")
        .expect("the swap registers the install");
    let expected = dir.join("app").join("Uninstall.exe");
    assert_eq!(
        entry,
        format!("\"{}\"", expected.display()),
        "the entry names the installer's uninstaller"
    );
    assert!(
        !entry.contains("Exo.exe"),
        "the launcher is not an uninstaller: {entry}"
    );
    assert!(
        !entry.to_ascii_lowercase().contains("updates"),
        "the staged helper is not the uninstaller: {entry}"
    );
    let _ = exo_installer::shell_reg::remove_registry_key(&staged.root);
    let _ = fs::remove_dir_all(&dir);

    // An install whose app folder carries no installer uninstaller has no uninstall entry at all.
    let bare = tmp("uninstall-entry-bare");
    let bare_root = root_at(&bare);
    fs::create_dir_all(bare_root.app_dir()).unwrap();
    fs::write(bare_root.app_dir().join("ExoLauncher.exe"), b"app").unwrap();
    exo_installer::shell_reg::register_install(&bare_root, "0.1.0", 3, &bare.join("Exo.exe"))
        .unwrap();
    assert_eq!(
        read_registry_string(&bare_root, "UninstallString"),
        None,
        "an absent uninstaller leaves no entry, never the launcher's"
    );
    let _ = exo_installer::shell_reg::remove_registry_key(&bare_root);
    let _ = fs::remove_dir_all(&bare);
}

/// The retired `--uninstall` path: it must refuse before touching anything, keep every byte of user data, and never
/// resolve to a default root (the copy in this fixture is the whole install).
#[test]
fn exo_refuses_uninstall_and_preserves_user_data() {
    let dir = tmp("uninstall-refused");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.0");
    fs::write(dir.join("settings.json"), b"settings").unwrap();
    fs::create_dir_all(dir.join("Games")).unwrap();
    fs::write(dir.join("Games").join("save.dat"), b"save").unwrap();
    place_root_exo(&dir);

    for args in [
        vec!["--uninstall"],
        vec!["--uninstall", "--test-root", dir.to_str().unwrap()],
        vec!["--uninstall", "--purge-data"],
    ] {
        let out = run_root_exo(&dir, &args, None);
        assert!(!out.status.success(), "uninstall is not a launcher command");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(said.contains("Apps & features"), "{said}");
        assert!(root.app_dir().join("ExoLauncher.exe").is_file());
        assert_eq!(fs::read(dir.join("settings.json")).unwrap(), b"settings");
        assert_eq!(
            fs::read(dir.join("Games").join("save.dat")).unwrap(),
            b"save"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------------------------
// Recovering an interrupted swap: renames only, and the app folder is always left runnable.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn recover_restores_the_previous_tree_after_a_power_loss_between_the_renames() {
    let dir = tmp("recover-restore");
    let root = root_at(&dir);
    let previous = dir.join("app.previous-0123456789abcdef0123456789abcdef");
    build_tree(&previous, "0.1.0");
    let incoming = dir.join(format!("app.incoming-{}", "c".repeat(32)));
    build_tree(&incoming, "0.1.1");
    // The first rename happened; the process died before the second one, so app is gone.
    write_journal(
        &root,
        &SwapJournal {
            schema: 1,
            version: "0.1.1".into(),
            incoming: Some(incoming.file_name().unwrap().to_string_lossy().into_owned()),
            previous: Some(previous.file_name().unwrap().to_string_lossy().into_owned()),
            phase: "swapping".into(),
            at_utc: exo_installer::swap::utc_now_iso(),
        },
    )
    .unwrap();

    let outcome = recover_from_journal(&root).unwrap();
    assert!(
        matches!(outcome, JournalRecovery::Restored { .. }),
        "{outcome:?}"
    );
    assert!(root.app_dir().join("ExoLauncher.exe").is_file());
    assert_eq!(
        fs::read_to_string(root.app_dir().join("VERSION"))
            .unwrap()
            .trim(),
        "0.1.0",
        "the known-good tree is back"
    );
    assert!(
        incoming.is_dir(),
        "recovery renames; staging is left for the explicit cleaner"
    );
    assert!(
        read_journal(&root).is_none(),
        "a finished recovery leaves no journal"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn recover_promotes_the_incoming_tree_when_there_is_no_previous_one() {
    let dir = tmp("recover-promote");
    let root = root_at(&dir);
    let incoming = dir.join(format!("app.incoming-{}", "d".repeat(32)));
    build_tree(&incoming, "0.1.1");
    write_journal(
        &root,
        &SwapJournal {
            schema: 1,
            version: "0.1.1".into(),
            incoming: Some(incoming.file_name().unwrap().to_string_lossy().into_owned()),
            previous: None,
            phase: "swapping".into(),
            at_utc: exo_installer::swap::utc_now_iso(),
        },
    )
    .unwrap();

    let outcome = recover_from_journal(&root).unwrap();
    assert!(
        matches!(outcome, JournalRecovery::Promoted { .. }),
        "{outcome:?}"
    );
    assert_eq!(
        fs::read_to_string(root.app_dir().join("VERSION"))
            .unwrap()
            .trim(),
        "0.1.1"
    );
    assert!(read_journal(&root).is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn recover_finishes_a_swap_that_already_promoted_its_tree() {
    let dir = tmp("recover-finish");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.1");
    let previous = dir.join("app.previous-0123456789abcdef0123456789abcdef");
    build_tree(&previous, "0.1.0");
    write_journal(
        &root,
        &SwapJournal {
            schema: 1,
            version: "0.1.1".into(),
            incoming: Some(format!("app.incoming-{}", "e".repeat(32))),
            previous: Some(previous.file_name().unwrap().to_string_lossy().into_owned()),
            phase: "swapping".into(),
            at_utc: exo_installer::swap::utc_now_iso(),
        },
    )
    .unwrap();

    let outcome = recover_from_journal(&root).unwrap();
    assert!(
        matches!(outcome, JournalRecovery::Completed { .. }),
        "{outcome:?}"
    );
    assert_eq!(
        fs::read_to_string(root.app_dir().join("VERSION"))
            .unwrap()
            .trim(),
        "0.1.1"
    );
    // The promoted tree is tracked, so a build that fails to start can still be rolled back.
    let health = read_health(&root).unwrap().unwrap();
    assert_eq!(health.version, "0.1.1");
    assert!(health.previous_dir.is_some());
    assert!(read_journal(&root).is_none());
    let _ = fs::remove_dir_all(&dir);
}

/// A journal written before the first rename must change nothing: the live tree is still the old build, and its
/// version file must not be relabelled as the update that never happened.
#[test]
fn a_journal_written_before_any_rename_changes_nothing() {
    let dir = tmp("recover-before");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.0");
    let incoming = dir.join(format!("app.incoming-{}", "f".repeat(32)));
    build_tree(&incoming, "0.1.1");
    write_journal(
        &root,
        &SwapJournal {
            schema: 1,
            version: "0.1.1".into(),
            incoming: Some(incoming.file_name().unwrap().to_string_lossy().into_owned()),
            previous: Some("app.previous-0123456789abcdef0123456789abcdef".into()),
            phase: "swapping".into(),
            at_utc: exo_installer::swap::utc_now_iso(),
        },
    )
    .unwrap();

    assert_eq!(
        recover_from_journal(&root).unwrap(),
        JournalRecovery::Nothing
    );
    assert_eq!(
        fs::read_to_string(root.app_dir().join("VERSION"))
            .unwrap()
            .trim(),
        "0.1.0",
        "the running tree keeps its own version"
    );
    assert!(incoming.is_dir(), "nothing was deleted");
    let _ = fs::remove_dir_all(&dir);
}

/// The promoted staging directory is already gone when a rollback discovers that its backup is incomplete.
#[test]
fn a_failed_rollback_leaves_the_live_tree_and_user_data_untouched() {
    let dir = tmp("recover-rollback-failed");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.1");
    let previous = dir.join("app.previous-0123456789abcdef0123456789abcdef");
    fs::create_dir_all(&previous).unwrap();
    fs::write(previous.join("partial.dll"), b"incomplete").unwrap();
    let incoming = "app.incoming-0123456789abcdef0123456789abcdef";
    let swapped = SwapJournal {
        schema: 1,
        version: "0.1.1".into(),
        phase: "swapped".into(),
        incoming: Some(incoming.into()),
        previous: Some(previous.file_name().unwrap().to_string_lossy().into_owned()),
        at_utc: "2026-01-01T00:00:00Z".into(),
    };
    write_journal(&root, &swapped).unwrap();
    fs::write(dir.join("VERSION"), b"version sentinel").unwrap();
    fs::write(dir.join("settings.json"), b"settings").unwrap();
    fs::create_dir_all(dir.join("Games")).unwrap();
    fs::write(dir.join("Games").join("save.dat"), b"save").unwrap();
    write_health(
        &root,
        &UpdateHealthState {
            version: "0.1.1".into(),
            previous_dir: Some(previous.file_name().unwrap().to_string_lossy().into_owned()),
            attempts: 0,
            healthy: false,
            rolled_back: false,
            swapped_at_ms: 0,
        },
    )
    .unwrap();
    place_root_exo(&dir);

    assert!(
        rollback_now(&root).is_err(),
        "the incomplete backup cannot be restored"
    );
    let journal = read_journal(&root).expect("the failed rollback is recorded");
    assert_eq!(journal.phase, "rollback-failed");
    assert_eq!(
        journal.incoming, None,
        "absent staging is represented as absent"
    );

    let health_bytes = fs::read(root.health_path()).unwrap();
    // A journal persisted by an earlier engine may still retain the consumed name.
    write_journal(
        &root,
        &SwapJournal {
            incoming: Some(incoming.into()),
            ..journal
        },
    )
    .unwrap();
    let journal_bytes = fs::read(dir.join("update-journal.json")).unwrap();
    let marker = dir.join("started.txt");
    let out = run_root_exo(&dir, &[], Some(&marker));
    assert!(
        out.status.success(),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    wait_for(Duration::from_secs(20), "the live build to start", || {
        marker.is_file()
    });
    assert_eq!(
        fs::read(root.app_dir().join("ExoLauncher.exe")).unwrap(),
        fs::read(PROBE).unwrap(),
        "the live app is where it was"
    );
    assert_eq!(
        fs::read(previous.join("partial.dll")).unwrap(),
        b"incomplete"
    );
    assert_eq!(fs::read(root.health_path()).unwrap(), health_bytes);
    assert_eq!(
        fs::read(dir.join("update-journal.json")).unwrap(),
        journal_bytes
    );
    assert_eq!(fs::read(dir.join("VERSION")).unwrap(), b"version sentinel");
    assert_eq!(fs::read(dir.join("settings.json")).unwrap(), b"settings");
    assert_eq!(
        fs::read(dir.join("Games").join("save.dat")).unwrap(),
        b"save"
    );
    assert_eq!(
        read_journal(&root).map(|j| j.phase),
        Some("rollback-failed".to_string()),
        "the failure is still visible after the start"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A forged or half-written journal must be refused before any rename or removal, and the install left exactly as it
/// was. This is the case that used to resolve an empty name to the install root.
#[test]
fn recover_rejects_invalid_journal_names_without_touching_the_root() {
    for (incoming, previous) in [
        (Some("..\\exo-outside"), None),
        (None, Some("..")),
        (None, Some("app")),
        (Some("app..\\escape"), None),
        (Some("C:\\Windows"), None),
    ] {
        let dir = tmp("recover-invalid");
        let root = root_at(&dir);
        build_tree(&root.app_dir(), "0.1.0");
        fs::write(dir.join("settings.json"), b"settings").unwrap();
        fs::write(
            dir.join("update-journal.json"),
            serde_json::json!({
                "schema": 1,
                "version": "0.1.1",
                "incoming": incoming,
                "previous": previous,
                "phase": "swapping",
                "at_utc": exo_installer::swap::utc_now_iso(),
            })
            .to_string(),
        )
        .unwrap();

        assert!(
            recover_from_journal(&root).is_err(),
            "invalid component names are refused: {incoming:?} {previous:?}"
        );
        assert!(read_journal(&root).is_some(), "the journal is preserved");
        assert!(root.app_dir().join("ExoLauncher.exe").is_file());
        assert_eq!(fs::read(dir.join("settings.json")).unwrap(), b"settings");
        assert!(!dir.parent().unwrap().join("exo-outside").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

/// Only the ledger retires a backup, and only when every condition holds: the recorded name, a direct child of this
/// root, the live app, and that live tree being the new version the count belongs to.
#[test]
fn only_a_guarded_recorded_backup_is_ever_deleted() {
    let dir = tmp("retire-guard");
    let root = root_at(&dir);
    let app = root.app_dir();
    build_tree(&app, "0.1.1");
    let recorded = dir.join("app.previous-0123456789abcdef0123456789abcdef");
    build_tree(&recorded, "0.1.0");
    write_health(
        &root,
        &UpdateHealthState {
            version: "0.1.1".into(),
            previous_dir: Some(recorded.file_name().unwrap().to_string_lossy().into_owned()),
            attempts: 0,
            healthy: false,
            rolled_back: false,
            swapped_at_ms: 0,
        },
    )
    .unwrap();

    // A name that is not the recorded one is never touched.
    let unrelated = dir.join("app.previous-ffffffffffffffffffffffffffffffff");
    build_tree(&unrelated, "0.1.0");
    for _ in 0..3 {
        record_healthy_launch(&root, "0.1.1").unwrap();
    }
    assert!(
        !recorded.exists(),
        "the recorded backup is retired at three"
    );
    assert!(unrelated.is_dir(), "a backup by name alone is not deleted");

    // The live tree must be the counted version.
    let wrong_version = dir.join("app.previous-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    build_tree(&wrong_version, "0.1.0");
    write_health(
        &root,
        &UpdateHealthState {
            version: "0.1.1".into(),
            previous_dir: Some(
                wrong_version
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            ),
            attempts: 0,
            healthy: false,
            rolled_back: false,
            swapped_at_ms: 0,
        },
    )
    .unwrap();
    fs::write(dir.join("VERSION"), b"9.9.9\r\n").unwrap();
    fs::write(app.join("VERSION"), b"9.9.9\r\n").unwrap();
    for _ in 0..3 {
        record_healthy_launch(&root, "0.1.1").unwrap();
    }
    assert!(
        wrong_version.is_dir(),
        "a live tree of another version does not retire anything"
    );
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------------------------
// Trust: the manifest the host verified is the only one the helper accepts, and its digest is required.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn swap_refuses_a_manifest_that_is_not_the_verified_one() {
    let dir = tmp("trust-digest");
    let staged = stage(&dir, b"new-exe");
    let manifest = read_staged_manifest(&staged.manifest_path).unwrap();
    // A different but valid manifest for the same version: its bytes are not the ones the host verified.
    let other = dir.join("other.json");
    fs::write(
        &other,
        manifest_json(
            "4.0.1",
            &[
                ("ExoLauncher.exe", 7, &sha256_hex(b"new-exe")),
                ("extra.dll", 1, &sha256_hex(b"x")),
            ],
        ),
    )
    .unwrap();

    let err = swap_staged_dir(&StagedSwapRequest {
        root: &staged.root,
        incoming: &staged.incoming,
        manifest: &manifest,
        version: "4.0.1",
        setup_dir: None,
        updates_dir: None,
        launch_wait_ms: None,
        manifest_sha256: Some(&sha256_file_hex(&other).unwrap()),
    })
    .unwrap_err();
    assert!(
        matches!(err, exo_installer::InstallError::SafetyRefusal(ref m) if m.contains("not the one that was verified")),
        "{err:?}"
    );
    assert_eq!(
        fs::read(staged.root.app_dir().join("ExoLauncher.exe")).unwrap(),
        b"old-exe",
        "nothing was renamed"
    );
    assert!(staged.incoming.is_dir());
    let _ = fs::remove_dir_all(&dir);
}

/// A different but valid manifest for the same version is not an identity check.
#[test]
fn swap_refuses_a_same_version_manifest_with_other_entries() {
    let dir = tmp("trust-same-version");
    let staged = stage(&dir, b"new-exe");
    // The staged folder carries its own manifest, and the host hands over that file's digest: the digest matches, but
    // the authoritative list is for another payload, so the folder does not verify.
    let staged_manifest =
        manifest_json("4.0.1", &[("ExoLauncher.exe", 7, &sha256_hex(b"new-exe"))]);
    fs::write(
        staged.incoming.join("payload-manifest.json"),
        &staged_manifest,
    )
    .unwrap();
    let authoritative = dir.join("files.json");
    fs::write(
        &authoritative,
        manifest_json("4.0.1", &[("ExoLauncher.exe", 7, &sha256_hex(b"imposter"))]),
    )
    .unwrap();
    let manifest = read_staged_manifest(&authoritative).unwrap();

    let err = swap_staged_dir(&StagedSwapRequest {
        root: &staged.root,
        incoming: &staged.incoming,
        manifest: &manifest,
        version: "4.0.1",
        setup_dir: None,
        updates_dir: None,
        launch_wait_ms: None,
        manifest_sha256: Some(&sha256_hex(&staged_manifest)),
    })
    .unwrap_err();
    assert!(
        matches!(err, exo_installer::InstallError::InvalidArg(ref m) if m.contains("other files") || m.contains("mismatch")),
        "{err:?}"
    );
    assert_eq!(
        fs::read(staged.root.app_dir().join("ExoLauncher.exe")).unwrap(),
        b"old-exe"
    );
    let _ = fs::remove_dir_all(&dir);
}

fn swap_args<'a>(staged: &'a Staged, digest: &'a str, extra: &[&'a str]) -> Vec<String> {
    let mut args = vec![
        "--swap-staged".to_string(),
        staged.dir.to_string_lossy().into_owned(),
        "--incoming".to_string(),
        staged.incoming.to_string_lossy().into_owned(),
        "--manifest".to_string(),
        staged.manifest_path.to_string_lossy().into_owned(),
        "--version".to_string(),
        "4.0.1".to_string(),
    ];
    if !digest.is_empty() {
        args.push("--manifest-sha256".to_string());
        args.push(digest.to_string());
    }
    args.extend(extra.iter().map(|s| s.to_string()));
    args
}

#[cfg(windows)]
#[test]
fn native_default_root_repair_retries_after_pending_replacement_is_denied() {
    let _profile = DEFAULT_ROOT_FIXTURE.lock().unwrap();
    use exo_delta::{build_full_pack, sign_pack};
    use exo_installer::swap::{InstallingGuard, stage_and_swap};
    use std::os::windows::fs::OpenOptionsExt;

    const CHILD_PROFILE: &str = "EXO_REPAIR_FIXTURE_PROFILE";
    const VERSION: &str = "4.0.1";
    const SENTINEL: &[u8] = b"files from the damaged app";
    const OLD_PENDING: &str = "{}";

    if let Some(profile) = std::env::var_os(CHILD_PROFILE) {
        let profile = PathBuf::from(profile);
        let root = InstallRoot::production().unwrap();
        assert_eq!(root.base_dir, profile.join("ExoLauncher"));
        let _guard = InstallingGuard::acquire(&root).unwrap();
        let (pack, _) = build_full_pack(&profile.join("payload"), 1).unwrap();
        let (sig, key) = sign_pack(&pack, &[0x77; 32]).unwrap();
        let swap = stage_and_swap(&root, &pack, VERSION, Some((&sig, &key)))
            .expect("the signed native repair finishes");
        assert!(
            swap.previous_dir.is_none(),
            "a damaged tree cannot be rolled back to"
        );
        return;
    }

    let profile = tmp("signed-repair");
    let dir = profile.join("ExoLauncher");
    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(app.join("sentinel"), SENTINEL).unwrap();
    fs::write(app.join("VERSION"), "4.0.0").unwrap();
    let pending = dir.join("update-pending.json");
    fs::write(&pending, OLD_PENDING).unwrap();
    let payload = profile.join("payload");
    build_tree(&payload, VERSION);
    fs::copy(INSTALLER, payload.join("exo-installer.exe")).unwrap();

    let repair = || {
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "native_default_root_repair_retries_after_pending_replacement_is_denied",
                "--nocapture",
            ])
            .env(CHILD_PROFILE, &profile)
            .env("LOCALAPPDATA", &profile)
            .output()
            .unwrap()
    };
    let obstruction = fs::OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(&pending)
        .unwrap();
    let first = repair();
    drop(obstruction);
    let refusal = String::from_utf8_lossy(&first.stderr);
    assert!(
        !first.status.success() && refusal.contains("could not prepare startup verification"),
        "the first owner must refuse the locked publication: {refusal}"
    );
    assert_eq!(fs::read_to_string(&pending).unwrap(), OLD_PENDING);

    let retry = repair();
    assert!(
        retry.status.success(),
        "a new owner can complete the signed repair: {}",
        String::from_utf8_lossy(&retry.stderr)
    );
    assert_eq!(
        sha256_file_hex(&app.join("ExoLauncher.exe")).unwrap(),
        sha256_file_hex(Path::new(PROBE)).unwrap()
    );
    assert_eq!(
        fs::read_to_string(dir.join("VERSION")).unwrap().trim(),
        VERSION
    );
    for name in [
        "update-result.json",
        HEALTH_LEDGER_NAME,
        "update-health.json",
        "update-pending.json",
    ] {
        let record: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(name)).unwrap()).unwrap();
        assert_eq!(record["version"], VERSION, "{name}");
        if name == "update-health.json" {
            assert!(
                record["previous_dir"].is_null(),
                "repair must not record a damaged rollback destination"
            );
        }
    }
    assert!(!dir.join("update-ledger.journal").exists());
    assert!(!dir.join("update-journal.json").exists());
    let damaged: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("app.damaged-")
        })
        .collect();
    assert_eq!(damaged.len(), 1);
    assert_eq!(fs::read(damaged[0].join("sentinel")).unwrap(), SENTINEL);

    let opened = profile.join("opened");
    let exo = Command::new(dir.join("Exo.exe"))
        .arg("exolauncher://after-repair")
        .env("LOCALAPPDATA", &profile)
        .env("EXO_LAUNCHER_NO_UI", "1")
        .env("EXO_PROBE_FILE", &opened)
        .output()
        .unwrap();
    assert!(
        exo.status.success(),
        "{}",
        String::from_utf8_lossy(&exo.stderr)
    );
    wait_for(Duration::from_secs(5), "the repaired Exo to open", || {
        fs::read_to_string(&opened).is_ok_and(|args| args.contains("exolauncher://after-repair"))
    });
    let _ = fs::remove_dir_all(&profile);
}

#[cfg(windows)]
#[test]
fn native_swap_restores_ledgers_after_failed_replacement_or_owner_exit() {
    for scenario in ["pending-locked", "owner-exited", "restore-locked"] {
        verify_native_ledger_recovery(scenario);
    }
}

#[cfg(windows)]
fn verify_native_ledger_recovery(scenario: &str) {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tmp(scenario);
    let new_exe = fs::read(PROBE).unwrap();
    let staged = stage(&dir, &new_exe);
    let app = staged.root.app_dir();
    fs::write(app.join("VERSION"), "4.0.0").unwrap();
    fs::write(dir.join("VERSION"), "4.0.0").unwrap();
    let retained = dir.join("app.previous-0123456789abcdef0123456789abcdef");
    build_tree(&retained, "3.9.0");
    let original = [
        (
            "update-result.json",
            r#"{"schema":1,"version":"4.0.0","status":"succeeded"}"#,
        ),
        (
            HEALTH_LEDGER_NAME,
            r#"{"schema":1,"version":"4.0.0","healthyLaunches":2}"#,
        ),
        (
            "update-health.json",
            r#"{"version":"4.0.0","previous_dir":"app.previous-0123456789abcdef0123456789abcdef","attempts":0,"healthy":true,"rolled_back":false,"swapped_at_ms":42}"#,
        ),
        (
            "update-pending.json",
            r#"{"schema":1,"version":"4.0.0","nonce":"11111111111111111111111111111111"}"#,
        ),
    ];
    for (name, value) in original {
        fs::write(dir.join(name), value).unwrap();
    }
    let deny_delete = |path: &Path| {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(path)
            .unwrap()
    };
    let pending = (scenario != "owner-exited").then(|| deny_delete(&staged.root.pending_path()));
    let digest = sha256_file_hex(&staged.manifest_path).unwrap();
    let run = || {
        let mut command = Command::new(INSTALLER);
        command
            .args(swap_args(&staged, &digest, &["--wait-ms", "8000"]))
            .env("EXO_PROBE_RECEIPT_ROOT", &dir)
            .env("EXO_PROBE_VERSION", "4.0.1")
            .stdin(Stdio::null());
        command
    };
    let barriers = match scenario {
        "owner-exited" => Some("1"),
        "restore-locked" => Some("3"),
        _ => None,
    };
    let recover = || {
        Command::new(INSTALLER)
            .args([
                "--watch-health",
                "--test-root",
                dir.to_str().unwrap(),
                "--wait-ms",
                "1000",
            ])
            .output()
            .unwrap()
    };
    if let Some(after) = barriers {
        let mut publisher = run()
            .env("EXO_TEST_LEDGER_BARRIER_AFTER", after)
            .spawn()
            .unwrap();
        let ready = dir.join("ledger-test.ready");
        wait_for(
            Duration::from_secs(10),
            "paused native ledger publisher",
            || ready.is_file(),
        );
        assert!(
            fs::read_to_string(dir.join("update-result.json"))
                .unwrap()
                .contains("checking-startup")
        );
        let health =
            (scenario == "restore-locked").then(|| deny_delete(&dir.join("update-health.json")));
        if health.is_some() {
            fs::write(dir.join("ledger-test.go"), "").unwrap();
            assert!(!publisher.wait().unwrap().success());
            assert!(
                !recover().status.success(),
                "recovery ignored the locked destination"
            );
        } else {
            stop_child(publisher);
        }
        assert!(dir.join("update-ledger.journal").is_file());
        assert!(dir.join("update-journal.json").is_file());
        assert_eq!(fs::read(app.join("ExoLauncher.exe")).unwrap(), new_exe);
        drop(health);
        drop(pending);
        let recovered = recover();
        assert!(recovered.status.success(), "{recovered:?}");
    } else {
        let refused = run().output().unwrap();
        assert!(!refused.status.success(), "{refused:?}");
        assert!(
            fs::read_to_string(dir.join("update-error.log"))
                .unwrap()
                .contains("could not prepare startup verification")
        );
        drop(pending);
    }
    assert_eq!(fs::read(app.join("ExoLauncher.exe")).unwrap(), b"old-exe");
    assert_eq!(
        fs::read_to_string(dir.join("VERSION")).unwrap().trim(),
        "4.0.0"
    );
    assert!(retained.join("ExoLauncher.exe").is_file());
    for (name, value) in original {
        assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), value, "{name}");
    }
    assert!(!dir.join("update-ledger.journal").exists());
    assert!(!dir.join("update-journal.json").exists());
    assert!(staged.incoming.join("payload-manifest.json").is_file());
    let retried = run().output().unwrap();
    assert!(retried.status.success(), "{retried:?}");
    let result: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("update-result.json")).unwrap()).unwrap();
    assert_eq!(result["status"], "succeeded");
    assert_eq!(result["version"], "4.0.1");
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn a_delayed_native_watch_rearms_the_same_promotion_before_launch() {
    let dir = tmp("expired-native-receipt");
    let staged = stage(&dir, &fs::read(PROBE).unwrap());
    let manifest = read_staged_manifest(&staged.manifest_path).unwrap();
    swap_staged_dir(&StagedSwapRequest {
        root: &staged.root,
        incoming: &staged.incoming,
        manifest: &manifest,
        version: "4.0.1",
        setup_dir: None,
        updates_dir: None,
        launch_wait_ms: None,
        manifest_sha256: Some(&sha256_file_hex(&staged.manifest_path).unwrap()),
    })
    .unwrap();

    let pending_path = staged.root.pending_path();
    let mut expired: serde_json::Value =
        serde_json::from_slice(&fs::read(&pending_path).unwrap()).unwrap();
    expired["createdUtc"] = "2000-01-01T00:00:00Z".into();
    fs::write(&pending_path, expired.to_string()).unwrap();
    let snapshot = dir.join("pending-at-launch.json");
    let survived = dir.join("probe-survived.txt");
    let outcome = Command::new(INSTALLER)
        .args([
            "--watch-health",
            "--test-root",
            dir.to_str().unwrap(),
            "--wait-ms",
            "8000",
        ])
        .env("EXO_PROBE_RECEIPT_ROOT", &dir)
        .env("EXO_PROBE_VERSION", "4.0.1")
        .env("EXO_PROBE_PENDING_RECORD", &snapshot)
        .env("EXO_PROBE_FILE", &survived)
        .output()
        .unwrap();
    assert!(outcome.status.success(), "{outcome:?}");
    assert!(String::from_utf8_lossy(&outcome.stdout).contains("NoPendingUpdate"));
    let armed: serde_json::Value = serde_json::from_slice(&fs::read(snapshot).unwrap()).unwrap();
    assert_eq!(
        armed["nonce"], expired["nonce"],
        "monitoring must not change the promotion ID"
    );
    assert_ne!(
        armed["createdUtc"], expired["createdUtc"],
        "the child saw an expired receipt window"
    );
    assert!(
        survived.is_file(),
        "the healthy child was allowed to finish"
    );
    assert!(read_health(&staged.root).unwrap().unwrap().healthy);
    let _ = fs::remove_dir_all(&dir);
}

/// The real binary refuses a digest the host did not verify, before any rename, and leaves the old build running.
#[test]
fn the_helper_refuses_a_wrong_manifest_digest() {
    let dir = tmp("digest-wrong");
    let staged = stage(&dir, b"new-exe");
    fs::copy(PROBE, staged.root.app_dir().join("ExoLauncher.exe")).unwrap();
    let marker = dir.join("reopened.txt");
    let wrong = "0".repeat(64);

    let out = Command::new(INSTALLER)
        .args(swap_args(&staged, &wrong, &["--wait-ms", "5000"]))
        .env("EXO_PROBE_FILE", &marker)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!out.status.success(), "a wrong digest is refused");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not the one that was verified"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read(staged.root.app_dir().join("ExoLauncher.exe")).unwrap(),
        fs::read(PROBE).unwrap(),
        "nothing was renamed"
    );
    assert!(staged.incoming.is_dir());
    wait_for(
        Duration::from_secs(20),
        "the old build to be reopened",
        || marker.is_file(),
    );
    let record = fs::read_to_string(&marker).unwrap();
    assert_eq!(
        record.matches("from_setup=").count(),
        1,
        "the refusal opens Exo exactly once: {record}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn a_digest_refusal_waits_until_the_old_primary_has_exited_before_reopening() {
    let dir = tmp("digest-refusal-primary");
    let staged = stage(&dir, b"new-exe");
    let app = staged.root.app_dir().join("ExoLauncher.exe");
    fs::copy(PROBE, &app).unwrap();
    let primary_lock = dir.join("primary.lock");
    let primary_pid = primary_lock.with_extension("pid");
    let host = Command::new(&app)
        .env("EXO_PROBE_PRIMARY_LOCK", &primary_lock)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let host_pid = host.id().to_string();
    wait_for(Duration::from_secs(10), "the original primary", || {
        fs::read_to_string(&primary_pid).is_ok_and(|pid| pid == host_pid)
    });
    let attempts = dir.join("reopened.txt");
    let updates = dir.join("updates");
    let mut helper = Command::new(INSTALLER)
        .args(swap_args(
            &staged,
            &"0".repeat(64),
            &[
                "--wait-pid",
                &host_pid,
                "--updates",
                updates.to_str().unwrap(),
            ],
        ))
        .env("EXO_PROBE_PRIMARY_LOCK", &primary_lock)
        .env("EXO_PROBE_FILE", &attempts)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(600));
    assert!(!installing_mutex_held(&staged.root));
    let tried_early = attempts.is_file() || helper.try_wait().unwrap().is_some();
    stop_child(host);
    assert!(
        !tried_early,
        "reopening while the primary is up only sends it a secondary activation"
    );
    assert!(!helper.wait().unwrap().success());
    let refusal = fs::read_to_string(updates.join("delta-failed.json")).unwrap();
    assert!(
        refusal.contains("not the one that was verified"),
        "{refusal}"
    );
    wait_for(Duration::from_secs(10), "the reopened primary", || {
        fs::read_to_string(&primary_pid).is_ok_and(|pid| !pid.is_empty() && pid != host_pid)
            && fs::read_to_string(&attempts).is_ok_and(|record| record.contains("from_setup="))
    });
    let pid: u32 = fs::read_to_string(primary_pid).unwrap().parse().unwrap();
    assert!(process_alive(pid));
    assert_eq!(
        fs::read_to_string(attempts)
            .unwrap()
            .matches("from_setup=")
            .count(),
        1
    );
    assert!(updates.join("delta-failed.json").is_file());
    assert!(staged.incoming.is_dir() && read_journal(&staged.root).is_none());
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, false, pid).unwrap();
        TerminateProcess(handle, 0).unwrap();
        CloseHandle(handle).unwrap();
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A manifest replaced after the host computed its digest is not the one the swap trusts.
#[test]
fn the_helper_refuses_a_staged_manifest_replaced_after_the_digest() {
    let dir = tmp("digest-replaced");
    let staged = stage(&dir, b"new-exe");
    fs::copy(PROBE, staged.root.app_dir().join("ExoLauncher.exe")).unwrap();
    let good = sha256_file_hex(&staged.manifest_path).unwrap();
    // The same version, another payload: valid on its own, but not the file whose digest the host verified.
    let replaced = manifest_json(
        "4.0.1",
        &[
            ("ExoLauncher.exe", 7, &sha256_hex(b"new-exe")),
            ("extra.dll", 1, &sha256_hex(b"x")),
        ],
    );
    fs::write(staged.incoming.join("payload-manifest.json"), &replaced).unwrap();
    let marker = dir.join("reopened.txt");

    let out = Command::new(INSTALLER)
        .args(swap_args(&staged, &good, &["--wait-ms", "5000"]))
        .env("EXO_PROBE_FILE", &marker)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!out.status.success(), "a replaced manifest is refused");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not the one that was verified"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read(staged.root.app_dir().join("ExoLauncher.exe")).unwrap(),
        fs::read(PROBE).unwrap(),
        "nothing was renamed"
    );
    wait_for(
        Duration::from_secs(20),
        "the old build to be reopened",
        || marker.is_file(),
    );
    let record = fs::read_to_string(&marker).unwrap();
    assert_eq!(
        record.matches("from_setup=").count(),
        1,
        "the refusal opens Exo exactly once: {record}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Without the host's digest there is nothing to authenticate the list against, so the helper refuses instead of
/// hashing the mutable file itself.
#[test]
fn the_helper_requires_the_hosts_manifest_digest() {
    let dir = tmp("digest-missing");
    let staged = stage(&dir, b"new-exe");
    fs::copy(PROBE, staged.root.app_dir().join("ExoLauncher.exe")).unwrap();
    let marker = dir.join("reopened.txt");

    let out = Command::new(INSTALLER)
        .args(swap_args(&staged, "", &["--wait-ms", "5000"]))
        .env("EXO_PROBE_FILE", &marker)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!out.status.success(), "a swap without a digest is refused");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("--manifest-sha256"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read(staged.root.app_dir().join("ExoLauncher.exe")).unwrap(),
        fs::read(PROBE).unwrap(),
        "nothing was renamed"
    );
    wait_for(
        Duration::from_secs(20),
        "the old build to be reopened",
        || marker.is_file(),
    );
    let record = fs::read_to_string(&marker).unwrap();
    assert_eq!(
        record.matches("from_setup=").count(),
        1,
        "the refusal opens Exo exactly once: {record}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------------------------
// The install transaction is owned, not merely named: two helpers never swap in parallel.
// ---------------------------------------------------------------------------------------------------------------

#[cfg(windows)]
#[test]
fn a_swap_holds_the_installing_mutex_so_a_launch_waits_for_it() {
    let dir = tmp("mutex");
    let staged = stage(&dir, &fs::read(PROBE).unwrap());
    let digest = sha256_file_hex(&staged.manifest_path).unwrap();

    let mut swap = spawn_installer(&[
        "--swap-staged",
        staged.dir.to_str().unwrap(),
        "--incoming",
        staged.incoming.to_str().unwrap(),
        "--manifest",
        staged.manifest_path.to_str().unwrap(),
        "--manifest-sha256",
        &digest,
        "--version",
        "4.0.1",
        "--wait-ms",
        "2000",
    ]);

    wait_for(
        Duration::from_secs(20),
        "the install mutex to be held",
        || installing_mutex_held(&staged.root),
    );

    wait_for(Duration::from_secs(60), "the helper to finish", || {
        matches!(swap.try_wait(), Ok(Some(_)))
    });
    wait_for(Duration::from_secs(10), "the mutex to be released", || {
        !installing_mutex_held(&staged.root)
    });
    let _ = fs::remove_dir_all(&dir);
}

/// Same-root contenders wait behind a staged helper; another root runs immediately.
#[cfg(windows)]
#[test]
fn competing_engines_wait_without_touching_the_active_transaction() {
    let dir = tmp("mutex-second");
    let staged = stage(&dir, b"new-exe");
    let owner = exo_installer::swap::InstallingGuard::acquire(&staged.root).unwrap();
    let spawn = || {
        Command::new(INSTALLER)
            .args(swap_args(&staged, &"0".repeat(64), &[]))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut first = spawn();
    let mut second = spawn();
    assert!(second.try_wait().unwrap().is_none());
    assert_no_swap(&staged);

    let other = tmp("mutex-other-root");
    let isolated = stage(&other, b"new-exe");
    let output = Command::new(INSTALLER)
        .args(swap_args(&isolated, &"0".repeat(64), &[]))
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("not the one that was verified"),
        "{output:?}"
    );
    assert!(first.try_wait().unwrap().is_none());

    drop(owner);
    assert!(!first.wait().unwrap().success());
    assert!(!second.wait().unwrap().success());
    assert_no_swap(&staged);
    let _ = fs::remove_dir_all(&other);
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
fn stop_child(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(windows)]
struct SignalEventOnDrop(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for SignalEventOnDrop {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::SetEvent;
        unsafe {
            let _ = SetEvent(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn powershell_lock(root: &Path, ready: &Path, release: &Path) -> Command {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/installer/Install-Lock.ps1");
    let mut command = Command::new("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command"])
        .arg(concat!(
            ". $env:EXO_LOCK_SCRIPT -DefinitionsOnly; ",
            "$lock = Enter-ExoInstallLock $env:EXO_LOCK_ROOT 10000; if (!$lock) { exit 1 }; ",
            "try { [IO.File]::WriteAllText($env:EXO_LOCK_READY, (Get-ExoInstallLockName $env:EXO_LOCK_ROOT)); ",
            "while (![IO.File]::Exists($env:EXO_LOCK_RELEASE)) { Start-Sleep -Milliseconds 25 } ",
            "} finally { $lock.ReleaseMutex(); $lock.Dispose() }"
        ))
        .env("EXO_LOCK_SCRIPT", script).env("EXO_LOCK_ROOT", root)
        .env("EXO_LOCK_READY", ready).env("EXO_LOCK_RELEASE", release)
        .stdin(Stdio::null());
    command
}

#[cfg(windows)]
fn assert_no_swap(staged: &Staged) {
    assert_eq!(
        fs::read(staged.root.app_dir().join("ExoLauncher.exe")).unwrap(),
        b"old-exe"
    );
    assert!(staged.incoming.is_dir());
    assert!(read_journal(&staged.root).is_none());
    assert!(!staged.root.health_path().exists());
}

#[cfg(windows)]
#[test]
fn unicode_root_excludes_native_and_powershell_contenders_in_both_orders() {
    use exo_installer::swap::InstallingGuard;
    let dir = tmp("mutex-İ");
    let staged = stage(&dir, b"new-exe");
    fs::write(
        staged.incoming.join("payload-manifest.json"),
        b"invalid JSON",
    )
    .unwrap();
    let bad_health = br#"{ "version": "4.0.0", "previous_dir": "app.previous-123", "attempts": 0,
        "healthy": false, "rolled_back": false, "swapped_at_ms": 0 }"#;
    fs::write(staged.root.health_path(), bad_health).unwrap();
    let previous = dir.join("app.previous-123");
    build_tree(&previous, "4.0.0");
    let lock_name = {
        let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/installer");
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-File"])
            .arg(scripts.join("Install-Lock.ps1"))
            .arg("-LockRoot")
            .arg(&dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(
        lock_name,
        exo_installer::swap::installing_mutex_name(&staged.root),
        "path={dir:?} absolute={:?} rawSha={}",
        std::path::absolute(&dir),
        sha256_hex(dir.to_string_lossy().to_lowercase().as_bytes()),
    );
    let ready = dir.join("ready");
    let release = dir.join("release");
    let guard = InstallingGuard::acquire(&staged.root).unwrap();
    let mut powershell = powershell_lock(&dir, &ready, &release).spawn().unwrap();
    std::thread::sleep(Duration::from_secs(2));
    assert!(!ready.exists());
    assert!(powershell.try_wait().unwrap().is_none());
    drop(guard);
    wait_for(
        Duration::from_secs(15),
        "PowerShell to own the lock",
        || ready.is_file(),
    );
    assert_eq!(fs::read_to_string(&ready).unwrap(), lock_name);

    let mut contenders = [
        Command::new(INSTALLER)
            .args(swap_args(&staged, &"0".repeat(64), &[]))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
        Command::new(place_root_exo(&dir))
            .env("EXO_LAUNCHER_NO_UI", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
        spawn_installer(&["--rollback", "--test-root", dir.to_str().unwrap()]),
    ];
    std::thread::sleep(Duration::from_millis(800));
    let waiting = contenders
        .iter_mut()
        .all(|c| c.try_wait().unwrap().is_none());
    let untouched = staged.incoming.is_dir()
        && previous.is_dir()
        && fs::read(staged.root.health_path()).unwrap() == bad_health
        && !dir.join("update-error.log").exists()
        && read_journal(&staged.root).is_none();
    for contender in contenders {
        stop_child(contender);
    }
    fs::write(&release, "").unwrap();
    assert!(powershell.wait().unwrap().success());
    assert!(
        waiting,
        "the Rust helper, launcher and rollback must wait behind the PowerShell owner"
    );
    assert!(
        untouched,
        "contenders may not modify health, receipts, journal or trees"
    );
    assert!(previous.is_dir());
    assert_eq!(
        fs::read(staged.root.app_dir().join("ExoLauncher.exe")).unwrap(),
        b"old-exe"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
fn raw_install_mutex(root: &InstallRoot, owned: bool) -> windows::Win32::Foundation::HANDLE {
    use exo_installer::swap::installing_mutex_name;
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::PCWSTR;
    let name: Vec<_> = installing_mutex_name(root)
        .encode_utf16()
        .chain([0])
        .collect();
    unsafe { CreateMutexW(None, owned, PCWSTR(name.as_ptr())) }.unwrap()
}

#[cfg(windows)]
#[test]
fn a_released_mutex_with_a_lingering_nonowning_handle_allows_a_real_launch() {
    use exo_installer::swap::{InstallingGuard, installing_mutex_name};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS};
    use windows::core::PCWSTR;

    let dir = tmp("mutex-handoff");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "4.0.0");
    place_root_exo(&dir);
    let first = InstallingGuard::acquire(&root).unwrap();
    let name: Vec<_> = installing_mutex_name(&root)
        .encode_utf16()
        .chain([0])
        .collect();
    let observer = unsafe {
        OpenMutexW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
            false,
            PCWSTR(name.as_ptr()),
        )
    }
    .unwrap();
    drop(first);
    drop(InstallingGuard::acquire(&root).unwrap());
    let marker = dir.join("launched");
    let result = run_root_exo(&dir, &["exolauncher://handoff"], Some(&marker));
    unsafe {
        CloseHandle(observer).unwrap();
    }
    assert!(result.status.success(), "{result:?}");
    wait_for(
        Duration::from_secs(3),
        "real launcher to forward the link",
        || marker.is_file(),
    );
    assert!(
        fs::read_to_string(marker)
            .unwrap()
            .contains("exolauncher://handoff")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn both_engines_take_over_an_abandoned_transaction() {
    use exo_installer::swap::InstallingGuard;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    for powershell in [false, true] {
        let dir = tmp("abandoned");
        let staged = stage(&dir, b"new-exe");
        let root = staged.root.clone();
        let handle = std::thread::spawn(move || raw_install_mutex(&root, true).0 as usize)
            .join()
            .unwrap();
        if powershell {
            let ready = dir.join("ready");
            let release = dir.join("release");
            fs::write(&release, "").unwrap();
            let out = powershell_lock(&dir, &ready, &release).output().unwrap();
            assert!(out.status.success() && ready.is_file(), "{out:?}");
        } else {
            let guard = InstallingGuard::acquire(&staged.root).unwrap();
            drop(guard);
        }
        unsafe {
            CloseHandle(HANDLE(handle as *mut _)).unwrap();
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

/// A start made while a swap holds the install must wait, not open the tree the swap is renaming.
#[cfg(windows)]
#[test]
fn a_start_waits_for_the_swap_instead_of_opening_the_tree_it_is_renaming() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = tmp("launch-waits");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.1");
    // No window when the wait ends on an install with nothing to start.
    unsafe { std::env::set_var("EXO_LAUNCHER_NO_UI", "1") };
    let guard = exo_installer::swap::InstallingGuard::acquire(&root).unwrap();
    let started = Arc::new(AtomicBool::new(false));
    let flag = started.clone();
    let spawner = move |_exe: &Path, _args: &[String], _safe: bool| {
        flag.store(true, Ordering::SeqCst);
        Ok::<u32, std::io::Error>(7)
    };
    let worker_root = root.clone();
    let worker = std::thread::spawn(move || {
        exo_installer::launcher::run_launcher_with(&worker_root, &[], false, &spawner)
    });
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        !started.load(Ordering::SeqCst),
        "the folder is being renamed; a start now would open half an install"
    );
    drop(guard);
    let outcome = worker.join().unwrap().unwrap();
    assert!(started.load(Ordering::SeqCst), "{outcome:?}");
    assert!(
        matches!(outcome, LaunchOutcome::Started { .. }),
        "{outcome:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------------------------
// Rollback closes a windowless host, not only windows it can post WM_CLOSE to.
// ---------------------------------------------------------------------------------------------------------------

#[cfg(windows)]
#[test]
fn rollback_ends_a_headless_build_and_puts_the_previous_tree_back() {
    let dir = tmp("rollback-headless");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.1");
    let previous = dir.join("app.previous-0123456789abcdef0123456789abcdef");
    build_tree(&previous, "0.1.0");
    write_health(
        &root,
        &UpdateHealthState {
            version: "0.1.1".into(),
            previous_dir: Some(previous.file_name().unwrap().to_string_lossy().into_owned()),
            attempts: 0,
            healthy: false,
            rolled_back: false,
            swapped_at_ms: 0,
        },
    )
    .unwrap();

    // A headless host: no top-level window, so WM_CLOSE never reaches it.
    let mut child = Command::new(root.app_dir().join("ExoLauncher.exe"))
        .args(["--probe-sleep", "60000"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    std::thread::sleep(Duration::from_millis(300));
    assert!(process_alive(pid), "the headless build is running");

    let started = Instant::now();
    let (restored, _) = rollback_now(&root).unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(restored, previous);
    assert_eq!(
        fs::read_to_string(root.app_dir().join("VERSION"))
            .unwrap()
            .trim(),
        "0.1.0",
        "the previous tree is back in app"
    );
    assert!(
        !process_alive(pid),
        "the headless build was ended, so app could be renamed"
    );
    let _ = child.wait();
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------------------------
// A swap that fails after the host exited still leaves Exo running, exactly once.
// ---------------------------------------------------------------------------------------------------------------

#[cfg(windows)]
#[test]
fn a_failed_swap_reopens_the_old_build_as_the_updates_own_start() {
    let dir = tmp("reopen");
    let staged = stage(&dir, b"new-exe");
    // The installed build is a real executable: it records how it was started.
    fs::copy(PROBE, staged.root.app_dir().join("ExoLauncher.exe")).unwrap();
    // The staged payload does not match its list, so verification fails before any rename.
    fs::write(staged.incoming.join("ExoLauncher.exe"), b"tampered").unwrap();
    let digest = sha256_file_hex(&staged.manifest_path).unwrap();
    let marker = dir.join("reopened.txt");

    let swap = Command::new(INSTALLER)
        .args(swap_args(&staged, &digest, &["--wait-ms", "5000"]))
        .env("EXO_PROBE_FILE", &marker)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!swap.success(), "the tampered update is refused");

    wait_for(
        Duration::from_secs(20),
        "the old build to be reopened",
        || marker.is_file(),
    );
    let record = fs::read_to_string(&marker).unwrap();
    assert!(
        record.contains("from_setup=1"),
        "the reopen is the update's own start, not a held-back one: {record}"
    );
    assert_eq!(
        record.matches("from_setup=").count(),
        1,
        "the refusal opens Exo once, not once per error path: {record}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A failure inside the launch watcher reopens once: the inner swap no longer reopens and the outer handler does.
#[cfg(windows)]
#[test]
fn a_failed_launch_watcher_reopens_the_restored_build_once() {
    let dir = tmp("reopen-watcher");
    let staged = stage(&dir, &fs::read(PROBE).unwrap());
    fs::copy(PROBE, staged.root.app_dir().join("ExoLauncher.exe")).unwrap();
    let digest = sha256_file_hex(&staged.manifest_path).unwrap();
    let marker = dir.join("reopened.txt");

    let swap = Command::new(INSTALLER)
        .args(swap_args(&staged, &digest, &["--wait-ms", "1"]))
        .env("EXO_PROBE_FILE", &marker)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(
        !swap.success(),
        "the build that never certified is rolled back"
    );
    wait_for(
        Duration::from_secs(30),
        "the restored build to be reopened",
        || marker.is_file(),
    );
    std::thread::sleep(Duration::from_millis(500));
    let record = fs::read_to_string(&marker).unwrap();
    assert_eq!(
        record.matches("from_setup=1").count(),
        1,
        "one reopen from the single failure handler: {record}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// The swap that got furthest: both renames done, then the health record could not be written. The new tree cannot be
/// tracked, so the old one is put back and the user gets exactly one Exo to use.
#[cfg(windows)]
#[test]
fn a_swap_that_cannot_record_its_health_puts_the_old_build_back_and_opens_it_once() {
    let dir = tmp("health-failure");
    let staged = stage(&dir, b"old-exe");
    // A directory where the health record belongs: the post-promotion write fails with nothing named in the manifest.
    fs::create_dir_all(dir.join("update-health.json")).unwrap();
    fs::copy(PROBE, staged.root.app_dir().join("ExoLauncher.exe")).unwrap();
    let digest = sha256_file_hex(&staged.manifest_path).unwrap();
    let marker = dir.join("reopened.txt");

    let status = Command::new(INSTALLER)
        .args(swap_args(&staged, &digest, &["--wait-ms", "5000"]))
        .env("EXO_PROBE_FILE", &marker)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!status.success(), "an untracked swap is not a success");
    assert_eq!(
        fs::read(staged.root.app_dir().join("ExoLauncher.exe")).unwrap(),
        fs::read(PROBE).unwrap(),
        "the tree that cannot be tracked is not left installed"
    );
    wait_for(Duration::from_secs(20), "Exo to be opened", || {
        marker.is_file()
    });
    std::thread::sleep(Duration::from_millis(500));
    let record = fs::read_to_string(&marker).unwrap();
    assert_eq!(
        record.matches("from_setup=").count(),
        1,
        "one reopen, not one per failure path: {record}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// The host exits before it starts the helper, so a swap the helper refuses before it can begin must still leave the
/// user with an open Exo. Here the manifest is not a file list at all: nothing was renamed, and the old build runs.
#[cfg(windows)]
#[test]
fn a_swap_refused_before_it_starts_still_opens_exo() {
    let dir = tmp("reopen-refused");
    let staged = stage(&dir, b"new-exe");
    fs::copy(PROBE, staged.root.app_dir().join("ExoLauncher.exe")).unwrap();
    fs::write(&staged.manifest_path, b"{ not a file list").unwrap();
    let digest = sha256_hex(b"{ not a file list");
    let marker = dir.join("reopened.txt");

    let status = Command::new(INSTALLER)
        .args(swap_args(&staged, &digest, &["--wait-ms", "5000"]))
        .env("EXO_PROBE_FILE", &marker)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(
        !status.success(),
        "a manifest that is not a list is refused"
    );
    wait_for(Duration::from_secs(20), "Exo to be opened again", || {
        fs::read_to_string(&marker).is_ok_and(|record| record.contains("from_setup="))
    });
    let record = fs::read_to_string(&marker).unwrap();
    assert!(
        record.contains("from_setup=1"),
        "the reopen is the update's own start: {record}"
    );
    assert_eq!(
        fs::read(staged.root.app_dir().join("ExoLauncher.exe")).unwrap(),
        fs::read(PROBE).unwrap(),
        "nothing was renamed"
    );
    let _ = fs::remove_dir_all(&dir);
}
// ---------------------------------------------------------------------------------------------------------------
// The launcher: the default with no flag, the shortcut's target, protocol links, and no start counting at all.
// ---------------------------------------------------------------------------------------------------------------

/// Runs the launcher binary with an explicit fixture root (the same path `--test-root` names).
fn launcher(dir: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "--test-root".to_string(),
        dir.to_string_lossy().into_owned(),
    ];
    args.extend(extra.iter().map(|s| s.to_string()));
    Command::new(INSTALLER)
        .args(&args)
        .env("EXO_LAUNCHER_NO_UI", "1")
        .stdin(Stdio::null())
        .output()
        .expect("the launcher starts")
}

/// A shortcut's target and arguments, read from the `.lnk` the installer wrote.
#[cfg(windows)]
fn shortcut_details(path: &Path) -> (String, String) {
    use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{Interface, PCWSTR};
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        let persist: IPersistFile = link.cast().unwrap();
        let name = wide(&path.to_string_lossy());
        persist.Load(PCWSTR(name.as_ptr()), STGM_READ).unwrap();
        let mut target = [0u16; 1024];
        let mut data = WIN32_FIND_DATAW::default();
        link.GetPath(&mut target, &mut data, 0).unwrap();
        let mut arguments = [0u16; 1024];
        link.GetArguments(&mut arguments).unwrap();
        if init.is_ok() {
            CoUninitialize();
        }
        let text = |buf: &[u16]| {
            String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
        };
        (text(&target), text(&arguments))
    }
}

/// Blocker 1: the shipped entry is `Exo.exe` with no arguments. Nothing passes `--launch`, and it must still start
/// `app\ExoLauncher.exe`.
#[test]
fn the_root_exo_starts_exo_with_no_arguments() {
    let dir = tmp("root-noargs");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.0");
    place_root_exo(&dir);
    let marker = dir.join("started.txt");

    let out = run_root_exo(&dir, &[], Some(&marker));
    assert!(
        out.status.success(),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    wait_for(Duration::from_secs(20), "the build to start", || {
        marker.is_file()
    });
    let record = fs::read_to_string(&marker).unwrap();
    assert!(
        record.contains("args=[]"),
        "no arguments were invented: {record}"
    );
    assert!(record.contains("from_setup=1"), "{record}");

    let alias = dir.join("aliased.txt");
    let out = run_root_exo(&dir, &["--launch"], Some(&alias));
    assert!(out.status.success(), "{out:?}");
    wait_for(Duration::from_secs(20), "the aliased start", || {
        alias.is_file()
    });
    let record = fs::read_to_string(&alias).unwrap();
    assert!(
        record.contains("args=[]"),
        "--launch is not passed on: {record}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Blocker 1: an `exolauncher://` link reaches the root Exo.exe as its only argument and the app receives it unchanged.
#[test]
fn the_root_exo_passes_a_protocol_link_through() {
    let dir = tmp("root-uri");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.0");
    place_root_exo(&dir);
    let marker = dir.join("started.txt");

    let out = run_root_exo(&dir, &["exolauncher://library"], Some(&marker));
    assert!(
        out.status.success(),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    wait_for(Duration::from_secs(20), "the build to start", || {
        marker.is_file()
    });
    let record = fs::read_to_string(&marker).unwrap();
    assert!(
        record.contains("exolauncher://library"),
        "the link reaches the app: {record}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Blocker 1: the actual `.lnk` the installer registers points at the root launcher with no `--launch` argument, and
/// invoking exactly what the shortcut names starts Exo.
#[cfg(windows)]
#[test]
fn the_registered_shortcut_invokes_the_root_exo_and_starts_exo() {
    let dir = tmp("shortcut");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.0");
    let exo = place_root_exo(&dir);
    let reg = exo_installer::shell_reg::register_install(&root, "0.1.0", 0, &exo).unwrap();

    for (path, what) in [
        (&reg.start_menu_shortcut, "Start menu"),
        (&reg.desktop_shortcut, "desktop"),
    ] {
        let (target, arguments) = shortcut_details(path);
        let target = fs::canonicalize(&target).unwrap();
        let expected = fs::canonicalize(&exo).unwrap();
        assert_eq!(
            target.to_string_lossy().to_ascii_lowercase(),
            expected.to_string_lossy().to_ascii_lowercase(),
            "the {what} shortcut targets the root launcher"
        );
        assert_eq!(
            arguments, "",
            "the {what} shortcut adds no launcher-only flag"
        );
    }

    // Invoke precisely what the Start menu shortcut names: the launcher, no arguments.
    let (target, _) = shortcut_details(&reg.start_menu_shortcut);
    let marker = dir.join("started.txt");
    let out = Command::new(&target)
        .env("EXO_LAUNCHER_NO_UI", "1")
        .env("EXO_PROBE_FILE", &marker)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    wait_for(Duration::from_secs(20), "the build to start", || {
        marker.is_file()
    });
    let record = fs::read_to_string(&marker).unwrap();
    assert!(record.contains("from_setup=1"), "{record}");

    let linked = dir.join("linked.txt");
    let out = Command::new(&target)
        .args(["exolauncher://library"])
        .env("EXO_LAUNCHER_NO_UI", "1")
        .env("EXO_PROBE_FILE", &linked)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    wait_for(Duration::from_secs(20), "the linked start", || {
        linked.is_file()
    });
    let record = fs::read_to_string(&linked).unwrap();
    assert!(
        record.contains("exolauncher://library"),
        "the app receives the protocol link: {record}"
    );
    let _ = exo_installer::shell_reg::remove_registry_key(&root);
    let _ = fs::remove_dir_all(&dir);
}

/// Blocker 4: a click on an already-running copy is an activation, not a failed start. Four of them must not roll the
/// healthy build back, and the next real start still opens it.
#[cfg(windows)]
#[test]
fn activation_clicks_while_exo_runs_never_roll_back_the_healthy_build() {
    let dir = tmp("activations");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.1");
    let previous = dir.join("app.previous-0123456789abcdef0123456789abcdef");
    build_tree(&previous, "0.1.0");
    write_health(
        &root,
        &UpdateHealthState {
            version: "0.1.1".into(),
            previous_dir: Some(previous.file_name().unwrap().to_string_lossy().into_owned()),
            attempts: 0,
            healthy: false,
            rolled_back: false,
            swapped_at_ms: 0,
        },
    )
    .unwrap();
    place_root_exo(&dir);

    // The healthy primary Exo stays alive across every click.
    let mut primary = Command::new(root.app_dir().join("ExoLauncher.exe"))
        .args(["--probe-sleep", "30000"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));

    for click in 1..=4 {
        // Each secondary invocation spawns a copy that forwards to the primary and exits without a receipt, exactly
        // as Program.cs does for Route.ToRunningExo.
        let marker = dir.join(format!("click-{click}.txt"));
        let out = run_root_exo(&dir, &[], Some(&marker));
        assert!(out.status.success(), "click {click}: {out:?}");
        wait_for(
            Duration::from_secs(20),
            "the secondary copy to start",
            || marker.is_file(),
        );
        assert_eq!(
            fs::read_to_string(root.app_dir().join("VERSION"))
                .unwrap()
                .trim(),
            "0.1.1",
            "click {click} must not roll back the healthy build"
        );
        assert!(primary.try_wait().unwrap().is_none(), "Exo is still open");
    }

    let _ = primary.kill();
    let _ = primary.wait();
    let marker = dir.join("after-primary.txt");
    let out = run_root_exo(&dir, &[], Some(&marker));
    assert!(out.status.success(), "{out:?}");
    wait_for(Duration::from_secs(20), "Exo to start again", || {
        marker.is_file()
    });
    assert_eq!(
        fs::read_to_string(root.app_dir().join("VERSION"))
            .unwrap()
            .trim(),
        "0.1.1",
        "the healthy build is still the one that runs"
    );
    assert!(
        !dir.join("recovery-offer.json").exists(),
        "no recovery is offered for a healthy install"
    );
    assert!(
        !dir.join("launch-state.json").exists(),
        "starts are no longer counted at all"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_launcher_finishes_an_interrupted_swap_before_it_starts_anything() {
    let dir = tmp("launch-journal");
    let root = root_at(&dir);
    let previous = dir.join("app.previous-0123456789abcdef0123456789abcdef");
    build_tree(&previous, "0.1.0");
    write_journal(
        &root,
        &SwapJournal {
            schema: 1,
            version: "0.1.1".into(),
            incoming: Some(format!("app.incoming-{}", "f".repeat(32))),
            previous: Some(previous.file_name().unwrap().to_string_lossy().into_owned()),
            phase: "swapping".into(),
            at_utc: exo_installer::swap::utc_now_iso(),
        },
    )
    .unwrap();
    let marker = dir.join("started.txt");
    place_root_exo(&dir);

    // The shortcut's own invocation: the root launcher, no arguments, no test-only flag.
    let out = run_root_exo(&dir, &[], Some(&marker));
    assert!(
        out.status.success(),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(root.app_dir().join("VERSION"))
            .unwrap()
            .trim(),
        "0.1.0",
        "the shortcut reaches a runnable build even with app missing"
    );
    wait_for(
        Duration::from_secs(20),
        "the recovered build to start",
        || marker.is_file(),
    );
    assert!(read_journal(&root).is_none());
    let _ = fs::remove_dir_all(&dir);
}

/// Blocker 5's replacement under the smaller design: with no runnable tree the launcher says so once and changes
/// nothing, instead of offering a window whose repair path downloaded and ran a setup.
#[test]
fn the_launcher_says_exo_needs_repair_and_changes_nothing() {
    let dir = tmp("launch-repair");
    let root = root_at(&dir);
    fs::create_dir_all(&root.base_dir).unwrap();
    fs::write(dir.join("settings.json"), b"settings").unwrap();
    fs::create_dir_all(dir.join("Games")).unwrap();
    fs::write(dir.join("Games").join("save.dat"), b"save").unwrap();
    place_root_exo(&dir);

    let out = run_root_exo(&dir, &[], None);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout} {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains(REPAIR_MESSAGE),
        "one plain message names the way back: {stdout}"
    );
    assert!(!root.app_dir().exists(), "nothing was invented to start");
    assert_eq!(fs::read(dir.join("settings.json")).unwrap(), b"settings");
    assert_eq!(
        fs::read(dir.join("Games").join("save.dat")).unwrap(),
        b"save"
    );
    assert!(
        !dir.join("recovery-offer.json").exists(),
        "the recovery window and its repair path are gone"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_launcher_starts_the_build_in_safe_mode_when_asked() {
    let dir = tmp("launch-safe");
    build_tree(&root_at(&dir).app_dir(), "0.1.1");
    let marker = dir.join("started.txt");
    let out = launcher(
        &dir,
        &["--safe-mode", "--probe-file", marker.to_str().unwrap()],
    );
    assert!(
        out.status.success(),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    wait_for(Duration::from_secs(20), "the build to start", || {
        marker.is_file()
    });
    let record = fs::read_to_string(&marker).unwrap();
    assert!(record.contains("safe_mode=1"), "{record}");
    assert!(
        record.contains("\"--safe-mode\""),
        "the flag reaches the build: {record}"
    );
    assert!(record.contains("from_setup=1"), "{record}");
    let _ = fs::remove_dir_all(&dir);
}

/// The removed recovery/repair command is refused outright: it must not download, execute or pass through.
#[test]
fn the_removed_recovery_command_refuses_and_starts_nothing() {
    let dir = tmp("recovery-removed");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.0");
    place_root_exo(&dir);
    let marker = dir.join("started.txt");

    let out = run_root_exo(&dir, &["--recovery", "repair"], Some(&marker));
    assert!(!out.status.success(), "repair was removed from Exo.exe");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("run the installer again"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(root.app_dir().join("ExoLauncher.exe").is_file());
    assert!(!marker.exists(), "nothing was started");
    let _ = fs::remove_dir_all(&dir);
}

/// The program's own start path, without a process: whatever happened, it starts a build or asks for the installer.
#[test]
fn the_launcher_decides_between_a_build_and_the_repair_message() {
    let dir = tmp("launch-decides");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "0.1.0");
    let started = std::cell::Cell::new(0u32);
    let spawner = |_exe: &Path, _args: &[String], _safe: bool| {
        started.set(started.get() + 1);
        Ok::<u32, std::io::Error>(99)
    };
    assert!(matches!(
        run_launcher_with(&root, &[], false, &spawner).unwrap(),
        LaunchOutcome::Started { pid: 99, .. }
    ));
    assert_eq!(started.get(), 1);

    fs::remove_dir_all(root.app_dir()).unwrap();
    assert_eq!(
        run_launcher_with(&root, &[], false, &spawner).unwrap(),
        LaunchOutcome::NeedsRepair
    );
    assert_eq!(started.get(), 1, "needing repair starts nothing");
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------------------------
// The full update's receipt ledger: the replacement's first healthy launch is counted once, on top of zero.
// ---------------------------------------------------------------------------------------------------------------

/// Drives the real Complete-ExoUpdate.ps1 with a real replacement executable (the probe) that writes the receipt and
/// increments the ledger exactly as UpdateHealthLedger.RecordHealthyLaunch does. The ledger and health file must be
/// published by the installer before the child starts. Completion must preserve its first healthy launch.
#[cfg(windows)]
#[test]
fn complete_exo_update_preserves_the_replacements_first_recorded_launch() {
    use std::process::Command as Pc;
    let dir = tmp("complete-update");
    let root = root_at(&dir);
    let app = root.app_dir();
    fs::create_dir_all(&app).unwrap();
    fs::copy(PROBE, app.join("ExoLauncher.exe")).unwrap();
    for (name, bytes) in [
        ("ExoLauncher.dll", b"dll".as_slice()),
        ("ExoLauncher.deps.json", b"deps".as_slice()),
        ("ExoLauncher.runtimeconfig.json", b"runtime".as_slice()),
        ("exo-ui.exe", b"ui".as_slice()),
    ] {
        fs::write(app.join(name), bytes).unwrap();
    }
    let previous = dir.join("app.previous-123");
    fs::create_dir_all(&previous).unwrap();
    fs::write(previous.join("ExoLauncher.exe"), b"old").unwrap();

    let scripts = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tools/installer")
        .canonicalize()
        .unwrap();
    let manifest = Pc::new("pwsh")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(scripts.join("New-PayloadManifest.ps1"))
        .args(["-PayloadRoot"])
        .arg(&app)
        .args(["-Version", "0.1.0"])
        .output()
        .expect("pwsh runs New-PayloadManifest.ps1");
    assert!(
        manifest.status.success(),
        "{}",
        String::from_utf8_lossy(&manifest.stderr)
    );

    let nonce = "abcdefabcdefabcdefabcdefabcdefab";
    fs::write(app.join(".exo-promotion"), nonce).unwrap();
    let prepared = Pc::new("pwsh")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(scripts.join("New-PromotionState.ps1"))
        .arg("-OutputDirectory")
        .arg(&dir)
        .arg("-RenderInstallRoot")
        .arg(&dir)
        .arg("-RenderPreviousDirectory")
        .arg(&previous)
        .args(["-RenderVersion", "0.1.0", "-StageNonce", nonce])
        .output()
        .expect("pwsh stages the promotion ledgers");
    assert!(prepared.status.success(), "{prepared:?}");
    for name in [
        "update-result.json",
        "startup-health.json",
        "update-health.json",
        "update-pending.json",
    ] {
        fs::rename(dir.join(format!("{name}.{nonce}.new")), dir.join(name)).unwrap();
    }
    let marker = dir.join("probe.txt");
    let out = Pc::new("pwsh")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(scripts.join("Complete-ExoUpdate.ps1"))
        .args(["-InstallRoot"])
        .arg(&dir)
        .args(["-PreviousDirectory"])
        .arg(&previous)
        .args(["-Version", "0.1.0", "-PromotionId", nonce])
        .env("EXO_PROBE_FILE", &marker)
        .env("EXO_PROBE_RECEIPT_ROOT", &dir)
        .env("EXO_PROBE_VERSION", "0.1.0")
        .env("EXO_PROBE_LEDGER_INC", "1")
        .output()
        .expect("pwsh runs Complete-ExoUpdate.ps1");
    assert!(
        out.status.success(),
        "{}\\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let record = fs::read_to_string(&marker).unwrap();
    assert!(record.contains("nonce=abcdefabcdefabcdefabcdefabcdefab"));
    assert!(
        record.contains("ledger_at_start=0"),
        "the replacement starts on a fresh count: {record}"
    );
    assert!(
        record.contains("health_at_start=1"),
        "the update health record exists before the replacement starts: {record}"
    );
    let ledger: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("startup-health.json")).unwrap()).unwrap();
    assert_eq!(
        ledger["healthyLaunches"], 1,
        "the replacement's first healthy launch is not erased afterwards"
    );
    let result: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("update-result.json")).unwrap()).unwrap();
    assert_eq!(result["status"], "succeeded");
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn all_lock_names_match_shared_windows_vectors() {
    let vectors: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../contracts/install-lock-vectors.json"
    ))
    .unwrap();
    for vector in vectors.as_array().unwrap() {
        let root = Path::new(vector["root"].as_str().unwrap());
        let default = Path::new(vector["production"].as_str().unwrap());
        assert_eq!(
            exo_installer::swap::install_lock_name(root, default),
            vector["name"].as_str().unwrap()
        );
    }
}

#[test]
fn downloaded_installs_default_to_the_managed_root_and_uninstallers_use_their_own() {
    let dir = tmp("root-resolution");
    let default = dir.join("LocalAppData/ExoLauncher");
    assert_eq!(
        InstallRoot::resolve_install_target(&default, None).unwrap(),
        default
    );
    let fixture = dir.join("fixture");
    build_tree(&fixture.join("app"), "4.2.0");
    fs::write(fixture.join("VERSION"), "4.2.0").unwrap();
    assert_eq!(
        InstallRoot::resolve_uninstall_target(&fixture.join("app/Uninstall.exe"), None).unwrap(),
        fixture
    );
    build_tree(&default.join("app"), "4.2.0");
    fs::write(default.join("settings.json"), "preserved").unwrap();
    fs::create_dir(default.join("updates")).unwrap();
    assert_eq!(
        InstallRoot::resolve_install_target(&default, None).unwrap(),
        default
    );
    fs::remove_dir_all(default.join("app")).unwrap();
    assert_eq!(
        InstallRoot::resolve_install_target(&default, Some(&default)).unwrap(),
        default
    );
    fs::remove_file(fixture.join("VERSION")).unwrap();
    assert_eq!(
        InstallRoot::resolve_install_target(&default, Some(&fixture)).unwrap(),
        fixture
    );
    for name in ["VERSION", "Exo.exe", "update-error.log"] {
        fs::write(dir.join(name), name).unwrap();
    }
    assert!(InstallRoot::resolve_install_target(&default, Some(&dir)).is_err());
    for name in ["VERSION", "Exo.exe", "update-error.log"] {
        assert_eq!(fs::read(dir.join(name)).unwrap(), name.as_bytes());
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn setup_and_nsis_default_install_to_local_appdata_and_installer_has_no_unbounded_wait() {
    // Exo Setup (crate exo-setup, told about Exo Launcher by exo-launcher-setup): %LOCALAPPDATA% as
    // the variable says (then the known folder), ExoLauncher in it, and the program's own folder
    // only ever decides which install an uninstall takes, never where an install goes.
    let host = include_str!("../../exo-setup/src/host.rs");
    assert!(host.contains("let local = std::env::var_os(\"LOCALAPPDATA\")"));
    assert!(host.contains(".or_else(local_app_data)"));
    assert!(host.contains("let usual = local.join(product.id);"));
    let product = include_str!("../../exo-launcher-setup/src/main.rs");
    assert!(product.contains("id: \"ExoLauncher\","));
    let app = include_str!("../../exo-setup/src/app.rs").replace("\r\n", "\n");
    assert_eq!(app.matches("root_of_app_program(").count(), 1);
    assert!(app.contains("    if uninstall\n        && !from_temp\n        && !fake\n        && product.root_arg\n        && let Some(root) = host::root_of_app_program(&exe)"));
    let nsis = include_str!("../../../../tools/ExoLauncher.nsi");
    let init = nsis
        .split("Function .onInit")
        .nth(1)
        .unwrap()
        .split("FunctionEnd")
        .next()
        .unwrap();
    assert!(init.contains("ReadEnvStr $InstallRoot \"LOCALAPPDATA\""));
    assert!(init.contains("$InstallRoot\\ExoLauncher"));
    assert!(!init.contains("$EXEDIR"));
    let mut sources = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(path) = sources.pop() {
        if path.is_dir() {
            sources.extend(
                fs::read_dir(&path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            assert!(
                !fs::read_to_string(&path).unwrap().contains("INFINITE"),
                "{path:?}"
            );
        }
    }
}

#[cfg(windows)]
#[test]
fn staged_refusal_bounds_host_wait_and_reopens_only_if_the_host_is_gone() {
    use exo_installer::swap::InstallingGuard;
    for host_is_alive in [true, false] {
        let dir = tmp("host-wait-timeout");
        let staged = stage(&dir, b"new-exe");
        fs::copy(PROBE, staged.root.app_dir().join("ExoLauncher.exe")).unwrap();
        let host = Command::new(staged.root.app_dir().join("ExoLauncher.exe"))
            .args(["--probe-sleep", "30000"])
            .spawn()
            .unwrap();
        let pid = host.id().to_string();
        let host = if host_is_alive {
            Some(host)
        } else {
            stop_child(host);
            None
        };
        let marker = dir.join("reopened");
        let updates = dir.join("updates");
        let mut child = Command::new(INSTALLER)
            .args(swap_args(
                &staged,
                &"0".repeat(64),
                &["--wait-pid", &pid, "--updates", updates.to_str().unwrap()],
            ))
            .env("EXO_TEST_HOST_WAIT_MS", "1400")
            .env("EXO_PROBE_FILE", &marker)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        if host_is_alive {
            std::thread::sleep(Duration::from_millis(500));
            assert!(
                !installing_mutex_held(&staged.root),
                "host wait precedes mutex acquisition"
            );
        }
        wait_for(Duration::from_secs(8), "bounded helper exit", || {
            child.try_wait().unwrap().is_some()
        });
        assert!(!child.wait().unwrap().success());
        assert!(updates.join("delta-failed.json").is_file());
        assert!(dir.join("update-error.log").is_file());
        let guard = InstallingGuard::acquire(&staged.root).unwrap();
        if let Some(host) = host {
            assert!(!marker.exists() && process_alive(host.id()));
            stop_child(host);
        } else {
            wait_for(Duration::from_secs(4), "Exo to reopen", || marker.is_file());
            assert_eq!(
                fs::read_to_string(marker)
                    .unwrap()
                    .matches("from_setup=1")
                    .count(),
                1
            );
        }
        drop(guard);
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(windows)]
#[test]
fn launcher_during_an_update_forwards_the_pending_link_once_or_reports_busy() {
    use exo_installer::launcher::BUSY_MESSAGE;
    use exo_installer::swap::InstallingGuard;
    let dir = tmp("busy-uri");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "4.2.0");
    let exo = place_root_exo(&dir);
    let guard = InstallingGuard::acquire(&root).unwrap();
    let marker = dir.join("launched");
    let uri = "exolauncher://held-update/once";
    let invoke = |timeout| {
        let mut command = Command::new(&exo);
        command
            .arg(uri)
            .env("EXO_TEST_LAUNCH_LOCK_MS", timeout)
            .env("EXO_LAUNCHER_NO_UI", "1")
            .env("EXO_PROBE_FILE", &marker);
        command
    };
    let busy = invoke("100").output().unwrap();
    assert!(!busy.status.success());
    assert!(String::from_utf8_lossy(&busy.stderr).contains(BUSY_MESSAGE));
    let mut pending = invoke("3000").stdout(Stdio::null()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(900));
    assert!(pending.try_wait().unwrap().is_none() && !marker.is_file());
    drop(guard);
    assert!(pending.wait().unwrap().success());
    wait_for(Duration::from_secs(3), "pending URI to reach Exo", || {
        marker.is_file()
    });
    assert_eq!(fs::read_to_string(marker).unwrap().matches(uri).count(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn staged_refusal_rechecks_host_after_waiting_for_the_writer() {
    use exo_installer::swap::InstallingGuard;

    // The host outlives the PID wait, then exits while the helper is waiting for this writer.
    for (lock_timeout, deferred_timeout, keep_host) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        let dir = tmp("late-host-exit");
        let staged = stage(&dir, b"new-exe");
        let installed = staged.root.app_dir().join("ExoLauncher.exe");
        fs::copy(PROBE, &installed).unwrap();
        let mut host = Some(
            Command::new(installed)
                .args(["--probe-sleep", "30000"])
                .spawn()
                .unwrap(),
        );
        let pid = host.as_ref().unwrap().id().to_string();
        let marker = dir.join("reopened");
        let primary = dir.join("reopened.lock");
        let updates = dir.join("updates");
        let holder = InstallingGuard::acquire(&staged.root).unwrap();
        let mut helper = Command::new(INSTALLER)
            .args(swap_args(
                &staged,
                &"0".repeat(64),
                &["--wait-pid", &pid, "--updates", updates.to_str().unwrap()],
            ))
            .env("EXO_TEST_HOST_WAIT_MS", "100")
            .env(
                "EXO_TEST_INSTALL_LOCK_MS",
                if lock_timeout { "1800" } else { "15000" },
            )
            .env("EXO_PROBE_FILE", &marker)
            .env("EXO_PROBE_PRIMARY_LOCK", &primary)
            .env(
                "EXO_TEST_DEFERRED_LOCK_MS",
                if deferred_timeout { "1400" } else { "15000" },
            )
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(700));
        assert!(
            helper.try_wait().unwrap().is_none(),
            "helper should still be waiting behind the writer"
        );
        if lock_timeout {
            wait_for(Duration::from_secs(8), "the helper's lock timeout", || {
                helper.try_wait().unwrap().is_some()
            });
            assert!(
                !marker.exists(),
                "an active writer must not be interrupted by a reopen"
            );
        }
        assert!(process_alive(host.as_ref().unwrap().id()));
        if !keep_host {
            stop_child(host.take().unwrap());
        }
        if deferred_timeout {
            wait_for(Duration::from_secs(8), "the deferred lock timeout", || {
                updates.join("delta-failed.json").is_file()
                    && dir.join("update-error.log").is_file()
            });
            assert!(
                !marker.exists(),
                "a second timeout must not launch inside the active transaction"
            );
        }
        drop(holder);
        assert!(!helper.wait().unwrap().success());
        if let Some(host) = host {
            std::thread::sleep(Duration::from_millis(500));
            assert!(!marker.exists() && process_alive(host.id()));
            stop_child(host);
            let _ = fs::remove_dir_all(&dir);
            continue;
        }
        wait_for(
            Duration::from_secs(8),
            "the existing host to reopen once",
            || fs::read_to_string(&marker).is_ok_and(|record| record.contains("from_setup=")),
        );
        let error = fs::read_to_string(dir.join("update-error.log")).unwrap();
        assert!(
            error.contains(if lock_timeout {
                "Another Exo update"
            } else {
                "manifest is not the one"
            }),
            "{error}"
        );
        assert!(updates.join("delta-failed.json").is_file());
        assert!(dir.join("update-error.log").is_file());
        assert_eq!(
            fs::read_to_string(&marker)
                .unwrap()
                .matches("from_setup=1")
                .count(),
            1
        );
        let pid = fs::read_to_string(primary.with_extension("pid"))
            .unwrap()
            .parse()
            .unwrap();
        assert!(process_alive(pid), "the reopened host is alive");
        kill_probe_pid(pid);
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(windows)]
fn kill_probe_pid(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, false, pid).unwrap();
        TerminateProcess(handle, 1).unwrap();
        CloseHandle(handle).unwrap();
    }
    wait_for(Duration::from_secs(4), "fixture host to exit", || {
        !process_alive(pid)
    });
}

#[cfg(windows)]
#[test]
fn native_writer_waits_for_a_legacy_sentinel_but_not_a_released_observer() {
    let _profile = DEFAULT_ROOT_FIXTURE.lock().unwrap();
    let profile = tmp("legacy-writer");
    let root = profile.join("ExoLauncher");
    let incoming = root.join("app.incoming-sentinel");
    fs::create_dir_all(&incoming).unwrap();
    let script = profile.join("Apply-ExoDelta.ps1");
    let ready = profile.join("ready");
    let release = profile.join("release");
    fs::write(&script, r#"
param($InstallRoot, $Ready, $Release)
$sentinel = [Threading.Mutex]::new($false, 'Local\ExoLauncher.Installing')
[IO.File]::WriteAllText($Ready, 'holding')
try {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    while (-not [IO.File]::Exists($Release) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 20 }
} finally { $sentinel.Dispose() }
"#).unwrap();
    let mut legacy = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .arg("-InstallRoot")
        .arg(&root)
        .arg("-Ready")
        .arg(&ready)
        .arg("-Release")
        .arg(&release)
        .spawn()
        .unwrap();
    wait_for(
        Duration::from_secs(10),
        "the legacy writer's unowned sentinel",
        || ready.is_file(),
    );
    let mut writer = Command::new(INSTALLER)
        .arg("--clean")
        .arg(&root)
        .env("LOCALAPPDATA", &profile)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(800));
    let still_waiting = writer.try_wait().unwrap().is_none() && incoming.is_dir();
    let other = profile.join("ExoLauncherUnrelated");
    fs::create_dir_all(other.join("app.incoming-sentinel")).unwrap();
    let mut unrelated = Command::new(INSTALLER)
        .arg("--clean")
        .arg(&other)
        .env("LOCALAPPDATA", &profile)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for(
        Duration::from_secs(4),
        "unrelated fixture writer to finish",
        || unrelated.try_wait().unwrap().is_some(),
    );
    assert!(unrelated.wait().unwrap().success());
    assert!(!other.join("app.incoming-sentinel").exists());
    fs::write(&release, "").unwrap();
    assert!(legacy.wait().unwrap().success());
    assert!(writer.wait().unwrap().success());
    assert!(
        still_waiting,
        "an active legacy writer must keep the new writer out"
    );
    assert!(!incoming.exists());

    let observer = unsafe {
        windows::Win32::System::Threading::CreateMutexW(
            None,
            false,
            windows::core::w!(r"Local\ExoLauncher.Installing"),
        )
    }
    .unwrap();
    let mut writer = Command::new(INSTALLER)
        .arg("--clean")
        .arg(&root)
        .env("LOCALAPPDATA", &profile)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for(
        Duration::from_secs(4),
        "writer handoff with a harmless production-mutex observer",
        || writer.try_wait().unwrap().is_some(),
    );
    assert!(writer.wait().unwrap().success());
    unsafe {
        windows::Win32::Foundation::CloseHandle(observer).unwrap();
    }
    let _ = fs::remove_dir_all(&profile);
}

#[cfg(windows)]
fn set_legacy_setup_version(exe: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::LibraryLoader::{
        BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
    };
    use windows::core::PCWSTR;

    fn words(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn block(key: &str, kind: u16, value: &[u8], children: &[u8]) -> Vec<u8> {
        let mut data = vec![0; 2];
        data.extend(((value.len() >> kind) as u16).to_le_bytes());
        data.extend(kind.to_le_bytes());
        data.extend(words(key));
        data.resize(data.len().next_multiple_of(4), 0);
        data.extend(value);
        if !children.is_empty() {
            data.resize(data.len().next_multiple_of(4), 0);
            data.extend(children);
        }
        let len = (data.len() as u16).to_le_bytes();
        data[..2].copy_from_slice(&len);
        data
    }

    let original = block("OriginalFilename", 1, &words("ExoLauncher-Setup.exe"), &[]);
    let table = block("040904b0", 1, &[], &original);
    let strings = block("StringFileInfo", 1, &[], &table);
    let fixed = [
        0xfeef04bd_u32,
        0x10000,
        0x40002,
        0,
        0x40002,
        0,
        0,
        0,
        0x40004,
        1,
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect::<Vec<_>>();
    let info = block("VS_VERSION_INFO", 0, &fixed, &strings);
    let path: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let update = BeginUpdateResourceW(PCWSTR(path.as_ptr()), false).unwrap();
        UpdateResourceW(
            update,
            PCWSTR(16 as _),
            PCWSTR(1 as _),
            1033,
            Some(info.as_ptr().cast()),
            info.len() as u32,
        )
        .unwrap();
        EndUpdateResourceW(update, false).unwrap();
    }
}

#[cfg(windows)]
#[test]
fn production_clean_refuses_legacy_setup_uninstaller_and_native_writers() {
    let _profile = DEFAULT_ROOT_FIXTURE.lock().unwrap();
    let profile = tmp("legacy-images");
    let root = profile.join("ExoLauncher");
    let sibling = profile.join("ExoLauncherSibling");
    let app = root.join("app");
    let tmp = profile.join("Temp");
    let relaunch = tmp.join("~nsu-fixture.tmp");
    let incoming = root.join(format!("app.incoming-{}", "a".repeat(32)));
    fs::create_dir_all(&relaunch).unwrap();
    fs::create_dir_all(&app).unwrap();
    let historical = std::env::var_os("EXO_TEST_LEGACY_NATIVE_EXE");
    for (name, parent) in [
        ("Au_.exe", &relaunch),
        ("Un_A.exe", &relaunch),
        ("another.exe", &relaunch),
        ("Uninstall.exe", &app),
        ("ExoLauncher-Setup-4.2.0.exe", &profile),
        ("ExoSetup-4.2.0.exe", &profile),
        ("exo-4.2.0.exe", &profile),
        ("exo-installer.exe", &app),
    ] {
        fs::create_dir_all(&incoming).unwrap();
        let exe = parent.join(name);
        fs::copy(PROBE, &exe).unwrap();
        let named_native = name == "exo-installer.exe";
        let renamed = name == "exo-4.2.0.exe";
        if !named_native {
            set_legacy_setup_version(&exe);
        }
        let marker = profile.join(format!("{name}.started"));
        let mut command = Command::new(&exe);
        command
            .arg("--probe-sleep")
            .arg("15000")
            .env("EXO_PROBE_FILE", &marker);
        let mut waiting_host = None;
        if named_native {
            command.arg("--swap-staged").arg(&root);
            if let Some(historical) = &historical {
                fs::copy(historical, &exe).unwrap();
                let staged = incoming.join("payload-manifest.json");
                let payload = fs::read(PROBE).unwrap();
                fs::write(
                    &staged,
                    manifest_json(
                        "4.2.1",
                        &[(
                            "ExoLauncher.exe",
                            payload.len() as u64,
                            &sha256_hex(&payload),
                        )],
                    ),
                )
                .unwrap();
                fs::write(incoming.join("ExoLauncher.exe"), payload).unwrap();
                let host = Command::new(PROBE)
                    .args(["--probe-sleep", "15000"])
                    .spawn()
                    .unwrap();
                command
                    .arg("--wait-pid")
                    .arg(host.id().to_string())
                    .arg("--manifest")
                    .arg(&staged)
                    .arg("--incoming")
                    .arg(&incoming)
                    .args(["--version", "4.2.1"]);
                waiting_host = Some(host);
            }
        } else if renamed {
            command.arg("--probe-legacy-sentinel");
        } else if parent == &relaunch {
            command.arg(format!("_?={}", app.display()));
        }
        let mut legacy = command
            .env("LOCALAPPDATA", &profile)
            .env("TEMP", &tmp)
            .spawn()
            .unwrap();
        if waiting_host.is_some() {
            std::thread::sleep(Duration::from_millis(350));
            assert!(
                legacy.try_wait().unwrap().is_none(),
                "historical native helper did not reach PID wait"
            );
        } else {
            wait_for(Duration::from_secs(5), name, || marker.is_file());
        }
        let clean = |path: &Path| {
            Command::new(INSTALLER)
                .arg("--clean")
                .arg(path)
                .env("LOCALAPPDATA", &profile)
                .env("TEMP", &tmp)
                .env("EXO_TEST_INSTALL_LOCK_MS", "900")
                .output()
                .unwrap()
        };
        let started = Instant::now();
        let refused = clean(&root);
        assert!(!refused.status.success(), "{name}: {refused:?}");
        assert!(String::from_utf8_lossy(&refused.stderr).contains("Another Exo update"));
        assert!(started.elapsed() >= Duration::from_millis(750));
        assert!(incoming.is_dir(), "{name}: active staging tree removed");
        fs::create_dir_all(sibling.join("app.incoming-123")).unwrap();
        assert!(clean(&sibling).status.success());
        assert!(!sibling.join("app.incoming-123").exists());
        stop_child(legacy);
        if let Some(host) = waiting_host {
            stop_child(host);
        }
        assert!(
            clean(&root).status.success(),
            "{name}: clean didn't resume after writer exit"
        );
        assert!(!incoming.exists());
    }
    let _ = fs::remove_dir_all(&profile);
}
#[cfg(windows)]
#[test]
fn completion_keeps_its_lock_after_the_parent_dies_and_cannot_roll_back_a_newer_promotion() {
    use exo_installer::swap::InstallingGuard;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

    let dir = tmp("completion-owner");
    let root = root_at(&dir);
    build_tree(&root.app_dir(), "4.2.1");
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/installer");
    let previous = dir.join("app.previous-123");
    fs::create_dir(&previous).unwrap();
    fs::write(previous.join("ExoLauncher.exe"), b"old").unwrap();
    let exe = fs::read(PROBE).unwrap();
    fs::write(
        root.app_dir().join("payload-manifest.json"),
        manifest_json(
            "4.2.1",
            &[
                ("ExoLauncher.exe", exe.len() as u64, &sha256_hex(&exe)),
                ("VERSION", 7, &sha256_hex(b"4.2.1\r\n")),
            ],
        ),
    )
    .unwrap();
    fs::write(
        root.app_dir().join(".exo-promotion"),
        "abcdefabcdefabcdefabcdefabcdefab",
    )
    .unwrap();

    let hold_name = format!(
        "Local\\ExoProbeHold-{}-{}",
        std::process::id(),
        dir.file_name().unwrap().to_string_lossy()
    );
    let hold_wide: Vec<u16> = hold_name.encode_utf16().chain([0]).collect();
    let hold_event = unsafe {
        windows::Win32::System::Threading::CreateEventW(
            None,
            true,
            false,
            windows::core::PCWSTR(hold_wide.as_ptr()),
        )
    }
    .unwrap();
    let _hold_signal = SignalEventOnDrop(hold_event);
    let wait_file = dir.join("primary.lock");
    let parent_script = dir.join("parent.ps1");
    fs::write(&parent_script, r#"
        & pwsh -NoProfile -NonInteractive -File $env:EXO_WORKER -InstallRoot $env:EXO_ROOT -PreviousDirectory $env:EXO_BACKUP -Version 4.2.1 -PromotionId abcdefabcdefabcdefabcdefabcdefab
    "#).unwrap();
    let worker = scripts.join("Complete-ExoUpdate.ps1");
    let mut parent = Command::new("pwsh")
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(&parent_script)
        .env("EXO_WORKER", &worker)
        .env("EXO_ROOT", &dir)
        .env("EXO_BACKUP", &previous)
        .env("EXO_PROBE_PRIMARY_LOCK", &wait_file)
        .env("EXO_PROBE_HOLD_EVENT", &hold_name)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid_path = wait_file.with_extension("pid");
    wait_for(
        Duration::from_secs(15),
        "first completion to start the health-check host",
        || pid_path.is_file(),
    );
    let host: u32 = fs::read_to_string(&pid_path).unwrap().parse().unwrap();
    parent.kill().unwrap();
    parent.wait().unwrap();
    assert!(process_alive(host));
    assert!(installing_mutex_held(&root));

    let ready = dir.join("other-writer");
    let release = dir.join("other-release");
    fs::write(&release, "").unwrap();
    let mut second = powershell_lock(&dir, &ready, &release).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(800));
    assert!(!ready.exists());
    assert!(
        second.try_wait().unwrap().is_none(),
        "the live completion still owns the transaction"
    );
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, false, host).unwrap();
        TerminateProcess(handle, 1).unwrap();
        CloseHandle(handle).unwrap();
    }
    assert!(second.wait().unwrap().success());
    let outcome = dir.join("update-result.json");
    let status: serde_json::Value = serde_json::from_slice(&fs::read(&outcome).unwrap()).unwrap();
    assert_eq!(status["status"], "rolled-back");

    // A delayed old completion from the same version must leave a different writer's app and receipts alone.
    let shared = InstallingGuard::acquire(&root).unwrap();
    let pending = root.pending_path();
    fs::write(&pending, b"winning writer's pending receipt").unwrap();
    fs::write(&outcome, b"winning writer's result").unwrap();
    build_tree(&previous, "4.2.0");
    build_tree(&root.app_dir(), "4.2.1");
    fs::write(
        root.app_dir().join(".exo-promotion"),
        "fedcbafedcbafedcbafedcbafedcbafe",
    )
    .unwrap();
    drop(shared);
    let stale = Command::new("pwsh")
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(worker)
        .arg("-InstallRoot")
        .arg(&dir)
        .arg("-PreviousDirectory")
        .arg(&previous)
        .args([
            "-Version",
            "4.2.1",
            "-PromotionId",
            "abcdefabcdefabcdefabcdefabcdefab",
        ])
        .output()
        .unwrap();
    assert_eq!(stale.status.code(), Some(2), "{stale:?}");
    assert_eq!(
        fs::read(root.app_dir().join(".exo-promotion")).unwrap(),
        b"fedcbafedcbafedcbafedcbafedcbafe"
    );
    assert_eq!(fs::read(previous.join("VERSION")).unwrap(), b"4.2.0\r\n");
    assert_eq!(
        fs::read(pending).unwrap(),
        b"winning writer's pending receipt"
    );
    assert_eq!(fs::read(outcome).unwrap(), b"winning writer's result");
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn an_inaccessible_wait_pid_does_not_skip_the_failure_receipt_or_reopening() {
    use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
    use windows::core::HRESULT;

    let pid = match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, 4) } {
        Err(error) => {
            assert_eq!(error.code(), HRESULT::from(ERROR_ACCESS_DENIED));
            4
        }
        Ok(handle) => {
            unsafe { CloseHandle(handle) }.unwrap();
            let missing = u32::MAX;
            let error = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, missing) }.unwrap_err();
            assert_eq!(error.code(), HRESULT::from(ERROR_INVALID_PARAMETER));
            missing
        }
    };
    let pid = pid.to_string();
    let dir = tmp("recycled-pid");
    let staged = stage(&dir, b"new-exe");
    fs::copy(PROBE, staged.root.app_dir().join("ExoLauncher.exe")).unwrap();
    let marker = dir.join("reopened");
    let updates = dir.join("updates");
    let result = Command::new(INSTALLER)
        .args(swap_args(
            &staged,
            &"0".repeat(64),
            &["--wait-pid", &pid, "--updates", updates.to_str().unwrap()],
        ))
        .env("EXO_PROBE_FILE", &marker)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(updates.join("delta-failed.json").is_file());
    wait_for(
        Duration::from_secs(4),
        "reopen after OpenProcess refused",
        || marker.is_file(),
    );
    assert_eq!(
        fs::read_to_string(marker)
            .unwrap()
            .matches("from_setup=1")
            .count(),
        1
    );
    let _ = fs::remove_dir_all(&dir);
}
