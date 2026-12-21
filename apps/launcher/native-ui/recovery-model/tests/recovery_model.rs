//! The startup-safety state machine as a tear property test (tear-pbt, run by cargo test).
//!
//! Each case draws a sequence of things a real install goes through — starts, a crash between each rename of a swap,
//! a completed update, the explicit rollback — and runs them against the real code on a temporary install root: the
//! real journal, the real renames, the real ledger and the real launcher.
//!
//! The invariants are the smaller design's: recovery and journal replay only rename, so no tree outside
//! `app.previous-*` is ever deleted; after any fault and a start, `app\ExoLauncher.exe` is a complete old or new tree,
//! or the start takes the repair-message path and nothing at all was deleted.
use exo_installer::launcher::{LaunchOutcome, run_launcher_with};
use exo_installer::sha256::{sha256_file_hex, sha256_hex};
use exo_installer::swap::{
    HEALTH_LEDGER_NAME, InstallRoot, StagedSwapRequest, SwapJournal, UpdateHealthState,
    read_health_ledger, read_journal, read_staged_manifest, reset_health_ledger, rollback_now,
    swap_staged_dir, write_health, write_installed_version, write_journal,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tear_pbt::prelude::*;

/// What can happen to an install between two starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    /// The user starts Exo from the shortcut.
    Start,
    /// A power loss right after the swap wrote its journal, before the first rename: `app` is still the old tree.
    CrashAfterJournal,
    /// A power loss between the two renames: `app` is gone and `app.previous-*` holds it.
    CrashAfterFirstRename,
    /// A power loss after the promote, before the health state was written.
    CrashAfterPromote,
    /// A power loss after the health state, before the bookkeeping finished.
    CrashAfterHealth,
    /// A power loss after the ledger was started over and the version written, before the journal was cleared.
    CrashAfterLedger,
    /// An update was applied through the real swap.
    UpdateApplied,
    /// The user chooses Roll back.
    RollBack,
}

const OPS: [Op; 8] = [
    Op::Start,
    Op::CrashAfterJournal,
    Op::CrashAfterFirstRename,
    Op::CrashAfterPromote,
    Op::CrashAfterHealth,
    Op::CrashAfterLedger,
    Op::UpdateApplied,
    Op::RollBack,
];

const OLD: &[u8] = b"old-complete-tree";
const NEW: &[u8] = b"new-complete-tree";

fn tmp(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("exo-model-{tag}-{}-{id}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("create model directory {}: {e}", path.display()),
        }
    }
}

/// A complete tree the launcher (and anyone reading the folder) can recognise.
fn build_tree(folder: &Path, exe: &[u8], version: &str) {
    let _ = fs::remove_dir_all(folder);
    fs::create_dir_all(folder).unwrap();
    fs::write(folder.join("ExoLauncher.exe"), exe).unwrap();
    fs::write(folder.join("VERSION"), format!("{version}\r\n")).unwrap();
}

fn install_engine(root: &InstallRoot) {
    let _ = fs::write(root.app_dir().join("exo-installer.exe"), b"engine");
    let _ = fs::write(root.base_dir.join("Exo.exe"), b"launcher");
}

/// User data that sits beside `app` and must never be touched by a start, a crash or a recovery.
fn write_user_data(dir: &Path) {
    fs::write(dir.join("settings.json"), b"settings").unwrap();
    fs::create_dir_all(dir.join("Games")).unwrap();
    fs::write(dir.join("Games").join("save.dat"), b"save").unwrap();
}

fn user_data_intact(dir: &Path) -> bool {
    fs::read(dir.join("settings.json")).ok().as_deref() == Some(b"settings".as_slice())
        && fs::read(dir.join("Games").join("save.dat")).ok().as_deref() == Some(b"save".as_slice())
}

/// One update: stage the new tree and swap it in through the real code.
fn apply_update(root: &InstallRoot, dir: &Path, version: &str) {
    let incoming = dir.join(format!("app.incoming-{}", "a".repeat(32)));
    build_tree(&incoming, NEW, version);
    let version_file = format!("{version}\r\n");
    let manifest_bytes = format!(
        r#"{{"schema":1,"version":"{version}","files":[{{"path":"ExoLauncher.exe","size":{},"sha256":"{}"}},{{"path":"VERSION","size":{},"sha256":"{}"}}]}}"#,
        NEW.len(),
        sha256_hex(NEW),
        version_file.len(),
        sha256_hex(version_file.as_bytes()),
    );
    fs::write(incoming.join("payload-manifest.json"), &manifest_bytes).unwrap();
    let manifest_path = dir.join("payload-manifest.json");
    fs::write(&manifest_path, &manifest_bytes).unwrap();
    let Ok(manifest) = read_staged_manifest(&manifest_path) else {
        return;
    };
    let _ = swap_staged_dir(&StagedSwapRequest {
        root,
        incoming: &incoming,
        manifest: &manifest,
        version,
        setup_dir: None,
        updates_dir: None,
        launch_wait_ms: None,
        manifest_sha256: Some(&sha256_file_hex(&manifest_path).unwrap()),
    });
}

fn write_health_naming(root: &InstallRoot, previous: &Path, version: &str) {
    let _ = write_health(
        root,
        &UpdateHealthState {
            version: version.to_string(),
            previous_dir: Some(previous.file_name().unwrap().to_string_lossy().into_owned()),
            attempts: 0,
            healthy: false,
            rolled_back: false,
            swapped_at_ms: 0,
        },
    );
}

/// The phase-by-phase crash: everything up to the named point happened, then the process stopped. Unlike the old
/// model, the old tree is only renamed away after the first rename really happens, and the incoming tree is only
/// promoted for the phases after it.
fn crash_after(root: &InstallRoot, dir: &Path, phase: &str) {
    // Every transaction gets its own folder names, exactly as the real swap does; a name is never reused, so a
    // second crash can never try to move a tree onto a backup that already exists.
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let previous = dir.join(format!("app.previous-{unique:x}"));
    let incoming = dir.join(format!("app.incoming-{}", "b".repeat(32)));
    let _ = fs::remove_dir_all(&incoming);
    build_tree(&incoming, NEW, "0.1.1");
    write_journal(
        root,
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
    if phase == "after-journal" {
        return;
    }
    if root.app_dir().is_dir() {
        fs::rename(root.app_dir(), &previous).unwrap();
    } else {
        let _ = fs::remove_dir_all(&previous);
    }
    if phase == "after-first-rename" {
        return;
    }
    fs::rename(&incoming, root.app_dir()).unwrap();
    if phase == "after-promote" {
        return;
    }
    write_health_naming(root, &previous, "0.1.1");
    if phase == "after-health" {
        return;
    }
    let _ = write_installed_version(root, "0.1.1");
    let _ = reset_health_ledger(root, "0.1.1");
    // after-ledger: the journal is still there, waiting to be cleared.
}

/// Every folder that can hold a tree for this install: `app` and its transaction siblings.
fn tree_holders(dir: &Path) -> Vec<PathBuf> {
    let mut holders = vec![dir.join("app")];
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("app.previous-")
                || name.starts_with("app.failed-")
                || name.starts_with("app.incoming-")
            {
                holders.push(entry.path());
            }
        }
    }
    holders
}

fn tree_exists_somewhere(dir: &Path, exe: &[u8]) -> bool {
    tree_holders(dir)
        .into_iter()
        .any(|folder| fs::read(folder.join("ExoLauncher.exe")).ok().as_deref() == Some(exe))
}

fn app_is_complete(root: &InstallRoot) -> bool {
    match fs::read(root.app_dir().join("ExoLauncher.exe")) {
        Ok(bytes) => bytes == OLD || bytes == NEW,
        Err(_) => false,
    }
}

fn run_case(ops: &[Op]) {
    // The repair message is a person's; a model run checks the decision without a window.
    unsafe { std::env::set_var("EXO_LAUNCHER_NO_UI", "1") };
    let dir = tmp("walk");
    let root = InstallRoot::isolated_test(dir.clone()).unwrap();
    build_tree(&root.app_dir(), OLD, "0.1.0");
    install_engine(&root);
    write_user_data(&dir);

    let spawner = |_exe: &Path, _args: &[String], _safe: bool| Ok::<u32, std::io::Error>(4242);
    let mut new_introduced = false;

    for op in ops {
        match op {
            Op::Start => {
                let _ = run_launcher_with(&root, &[], false, &spawner);
            }
            Op::CrashAfterJournal => {
                crash_after(&root, &dir, "after-journal");
                new_introduced = true;
            }
            Op::CrashAfterFirstRename => {
                crash_after(&root, &dir, "after-first-rename");
                new_introduced = true;
            }
            Op::CrashAfterPromote => {
                crash_after(&root, &dir, "after-promote");
                new_introduced = true;
            }
            Op::CrashAfterHealth => {
                crash_after(&root, &dir, "after-promote");
                if let Some(previous) = tree_holders(&dir)
                    .into_iter()
                    .find(|p| p.to_string_lossy().contains("app.previous-"))
                {
                    write_health_naming(&root, &previous, "0.1.1");
                }
                new_introduced = true;
            }
            Op::CrashAfterLedger => {
                crash_after(&root, &dir, "after-ledger");
                new_introduced = true;
            }
            Op::UpdateApplied => {
                apply_update(&root, &dir, "0.1.1");
                new_introduced = true;
            }
            Op::RollBack => {
                let _ = rollback_now(&root);
            }
        }

        // Invariants after every single step.
        assert!(
            root.base_dir.join("Exo.exe").is_file(),
            "the shortcut's target must never disappear after {op:?}"
        );
        assert!(
            user_data_intact(&dir),
            "user data beside app must survive {op:?}"
        );
        if let Ok(bytes) = fs::read(root.app_dir().join("ExoLauncher.exe")) {
            assert!(
                bytes == OLD || bytes == NEW,
                "a partial tree was promoted after {op:?}"
            );
        }
        assert!(
            tree_exists_somewhere(&dir, OLD),
            "the old tree was deleted after {op:?}"
        );
        if new_introduced {
            assert!(
                tree_exists_somewhere(&dir, NEW),
                "the new tree was deleted after {op:?}"
            );
        }
    }

    // Whatever happened, the shortcut now reaches a complete build or says the install needs the installer.
    let outcome = run_launcher_with(&root, &[], false, &spawner).unwrap();
    match outcome {
        LaunchOutcome::Started { .. } => assert!(
            app_is_complete(&root),
            "a start reported success without a complete app after {ops:?}"
        ),
        LaunchOutcome::NeedsRepair => {
            assert!(
                !root.app_dir().join("ExoLauncher.exe").is_file(),
                "the repair path was taken with a runnable tree after {ops:?}"
            );
            assert!(
                tree_exists_somewhere(&dir, OLD),
                "the repair path deleted the old tree after {ops:?}"
            );
        }
        LaunchOutcome::Busy => panic!("no swap was held; a start cannot wait forever"),
    }
    assert!(
        user_data_intact(&dir),
        "user data survives the final start after {ops:?}"
    );
    let journal = read_journal(&root);
    if let Some(journal) = journal {
        assert!(
            journal.incoming.is_some() || journal.phase == "rollback-failed",
            "a journal left after a start must name staging or a failed rollback: {journal:?}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[tear_pbt::test]
fn every_start_sequence_reaches_a_complete_build_or_the_repair_message() {
    property(
        r#gen::vec(r#gen::constant_from(OPS), 0..=10),
        |_cx, ops: Vec<Op>| {
            run_case(&ops);
        },
    )
    .check();
}

#[tear_pbt::test]
fn replay_preserves_a_failed_rollback_regardless_of_the_staging_directory() {
    property(r#gen::constant_from([0, 1, 2]), |_cx, staging| {
        let dir = tmp("failed-rollback");
        let root = InstallRoot::isolated_test(dir.clone()).unwrap();
        build_tree(&root.app_dir(), NEW, "0.1.1");
        let incoming = "app.incoming-0123456789abcdef0123456789abcdef";
        if staging == 2 {
            build_tree(&dir.join(incoming), OLD, "0.1.0");
        }
        let previous = "app.previous-123";
        fs::create_dir(dir.join(previous)).unwrap();
        fs::write(dir.join(previous).join("partial.dll"), b"partial").unwrap();
        write_journal(
            &root,
            &SwapJournal {
                schema: 1,
                version: "0.1.1".into(),
                phase: "rollback-failed".into(),
                incoming: (staging != 0).then(|| incoming.into()),
                previous: Some(previous.into()),
                at_utc: "2026-01-01T00:00:00Z".into(),
            },
        )
        .unwrap();
        let journal = dir.join("update-journal.json");
        let evidence = fs::read(&journal).unwrap();
        fs::write(dir.join("VERSION"), b"untouched version").unwrap();
        let launch = |exe: &Path, _args: &[String], _safe: bool| {
            assert_eq!(fs::read(exe).unwrap(), NEW, "live-payload");
            Ok::<u32, std::io::Error>(1)
        };

        let outcome = run_launcher_with(&root, &[], false, &launch).unwrap();

        assert!(
            matches!(outcome, LaunchOutcome::Started { .. }),
            "launches-live-app"
        );
        assert_eq!(
            fs::read(&journal).ok().as_deref(),
            Some(evidence.as_slice()),
            "preserves-failure-evidence"
        );
        assert_eq!(
            fs::read(dir.join("VERSION")).unwrap(),
            b"untouched version",
            "preserves-version"
        );
        assert!(
            !root.health_path().exists(),
            "does-not-arm-incomplete-backup"
        );
        assert_eq!(
            fs::read(dir.join(previous).join("partial.dll")).unwrap(),
            b"partial",
            "preserves-backup"
        );
        let _ = fs::remove_dir_all(&dir);
    })
    .check();
}

/// The exact sequence the reviewers named: three healthy launches of A, then B installed, then B's first launch.
#[test]
fn a_new_build_keeps_the_copy_it_replaced_on_its_first_launch() {
    unsafe { std::env::set_var("EXO_LAUNCHER_NO_UI", "1") };
    let dir = tmp("upgrade");
    let root = InstallRoot::isolated_test(dir.clone()).unwrap();
    build_tree(&root.app_dir(), OLD, "0.1.0");
    install_engine(&root);

    for expected in 1..=3 {
        assert_eq!(
            exo_installer::swap::record_healthy_launch(&root, "0.1.0").unwrap(),
            expected
        );
    }
    assert_eq!(read_health_ledger(&root).healthy_launches, 3);

    apply_update(&root, &dir, "0.1.1");
    let previous: Vec<PathBuf> = tree_holders(&dir)
        .into_iter()
        .filter(|p| p.to_string_lossy().contains("app.previous-"))
        .collect();
    assert_eq!(previous.len(), 1, "the update kept exactly one backup");

    assert_eq!(
        exo_installer::swap::record_healthy_launch(&root, "0.1.1").unwrap(),
        1,
        "the new build's count starts at one"
    );
    assert!(
        previous[0].is_dir(),
        "A is still runnable after B's first launch, so B can be rolled back"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A file left from an older schema must not be read as this build's count.
#[test]
fn the_ledger_is_the_same_json_on_both_sides() {
    let dir = tmp("schema");
    let root = InstallRoot::isolated_test(dir.clone()).unwrap();
    fs::write(
        dir.join(HEALTH_LEDGER_NAME),
        r#"{"schema":1,"healthyLaunches":2,"version":"0.1.0"}"#,
    )
    .unwrap();
    assert_eq!(read_health_ledger(&root).healthy_launches, 2);
    assert_eq!(
        exo_installer::swap::record_healthy_launch(&root, "0.1.1").unwrap(),
        1
    );
    let written = fs::read_to_string(dir.join(HEALTH_LEDGER_NAME)).unwrap();
    assert!(written.contains("\"healthyLaunches\":1"), "{written}");
    let _ = fs::remove_dir_all(&dir);
}

/// The ledger's retirement is the one deletion a start may make, and only with every guard in place.
#[test]
fn only_the_recorded_backup_is_retired_after_three_healthy_launches() {
    let dir = tmp("retire");
    let root = InstallRoot::isolated_test(dir.clone()).unwrap();
    build_tree(&root.app_dir(), NEW, "0.1.1");
    let previous = dir.join("app.previous-0123456789abcdef0123456789abcdef");
    build_tree(&previous, OLD, "0.1.0");
    write_health_naming(&root, &previous, "0.1.1");
    for expected in 1..=3 {
        assert_eq!(
            exo_installer::swap::record_healthy_launch(&root, "0.1.1").unwrap(),
            expected
        );
    }
    assert!(!previous.exists(), "three healthy launches retire it");
    assert!(root.app_dir().join("ExoLauncher.exe").is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[tear_pbt::test]
fn failed_update_reopens_only_a_closed_host() {
    use exo_installer::swap::{InstallingGuard, reopen_installed_app};
    use std::process::{Command, Stdio};

    property(r#gen::constant_from([true, false]), |_, alive| {
        let dir = tmp("tear-reopen");
        let root = InstallRoot::isolated_test(dir.clone()).unwrap();
        fs::create_dir(root.app_dir()).unwrap();
        let installed = root.app_dir().join("ExoLauncher.exe");
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        fs::copy(system.join("cmd.exe"), &installed).unwrap();
        let mut host = Command::new(&installed)
            .args(["/d", "/q", "/k"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        if !alive {
            host.kill().unwrap();
            host.wait().unwrap();
        }
        let lock = InstallingGuard::acquire(&root).unwrap();
        let reopened = reopen_installed_app(&root);
        drop(lock);
        if alive {
            host.kill().unwrap();
        }
        host.wait().unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            reopened.is_some(),
            !alive,
            "reopen-if-and-only-if-host-has-exited"
        );
    })
    .check();
}

#[cfg(windows)]
#[tear_pbt::test]
fn native_launcher_can_take_a_released_install_lock_with_live_observers() {
    use exo_installer::swap::{InstallingGuard, installing_mutex_name};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> isize;
        fn CloseHandle(handle: isize) -> i32;
    }
    struct Observer(isize);
    impl Drop for Observer {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    property(r#gen::constant_from([1, 2, 3, 4]), |_, count| {
        let dir = tmp("tear-install-handoff");
        let root = InstallRoot::isolated_test(dir.clone()).unwrap();
        build_tree(&root.app_dir(), OLD, "0.1.0");
        let guard = InstallingGuard::acquire(&root).unwrap();
        let name: Vec<_> = installing_mutex_name(&root)
            .encode_utf16()
            .chain([0])
            .collect();
        let observers: Vec<_> = (0..count)
            .map(|_| {
                let handle = unsafe { OpenMutexW(0x0010_0000, 0, name.as_ptr()) };
                assert_ne!(handle, 0, "observer-has-synchronization-access");
                Observer(handle)
            })
            .collect();
        drop(guard);
        let spawn = |_: &Path, args: &[String], _: bool| {
            assert_eq!(
                args,
                ["exolauncher://pending"],
                "activation-keeps-arguments"
            );
            Ok(42)
        };
        let result = run_launcher_with(&root, &["exolauncher://pending".into()], false, &spawn);
        drop(observers);
        let _ = fs::remove_dir_all(&dir);
        assert!(
            matches!(result, Ok(LaunchOutcome::Started { pid: 42, .. })),
            "released-mutex-starts-with-live-observers"
        );
    })
    .check();
}

#[cfg(windows)]
#[tear_pbt::test]
fn launcher_passes_only_the_current_promotion_receipt_nonce() {
    use exo_installer::launcher::run_launcher;
    use std::time::{Duration, Instant};

    let variants = r#gen::constant_from(["current", "stale", "foreign", "decimal", "short"]);
    property(variants, |_, variant| {
        let dir = tmp("tear-promotion-nonce");
        let root = InstallRoot::isolated_test(dir.clone()).unwrap();
        let app = root.app_dir();
        fs::create_dir(&app).unwrap();
        let exe = app.join("ExoLauncher.exe");
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        fs::copy(system.join("cmd.exe"), &exe).unwrap();
        let nonce = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let changed = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let source = match variant {
            "decimal" => "123-456",
            "short" => "abcd",
            _ => nonce,
        };
        let executable = if variant == "foreign" {
            dir.join("Other.exe")
        } else {
            exe
        };
        fs::write(app.join(".exo-promotion"), source).unwrap();
        let pending = serde_json::json!({
            "schema": 1,
            "nonce": if variant == "stale" { changed } else { source },
            "version": "4.2.1",
            "executable": executable,
            "createdUtc": exo_installer::swap::utc_now_iso(),
        });
        fs::write(root.pending_path(), pending.to_string()).unwrap();
        let args = [
            "/d",
            "/q",
            "/c",
            "set",
            "EXO_UPDATE_HEALTH_NONCE",
            ">nonce.out",
        ]
        .map(String::from);
        assert!(matches!(
            run_launcher(&root, &args, false).unwrap(),
            LaunchOutcome::Started { .. }
        ));
        let output = app.join("nonce.out");
        let deadline = Instant::now() + Duration::from_secs(4);
        let shown = loop {
            if let Ok(text) = fs::read_to_string(&output)
                && (variant != "current" || !text.is_empty() || Instant::now() >= deadline)
            {
                break text;
            }
            assert!(
                Instant::now() < deadline,
                "the real child did not write nonce.out"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        let _ = fs::remove_dir_all(&dir);
        let expected = if variant == "current" {
            format!("EXO_UPDATE_HEALTH_NONCE={nonce}")
        } else {
            String::new()
        };
        assert_eq!(
            shown.trim(),
            expected,
            "only-the-current-promotion-can-request-health"
        );
    })
    .check();
}

#[cfg(windows)]
#[tear_pbt::test]
fn a_failed_ledger_publication_restores_the_pre_swap_state() {
    use std::os::windows::fs::OpenOptionsExt;

    let cases = r#gen::constant_from([
        (0, true),
        (1, true),
        (2, true),
        (3, true),
        (1, false),
        (2, false),
        (3, false),
    ]);
    property(cases, |_, (blocked, had_outcome)| {
        let dir = tmp("tear-ledger-refusal");
        let root = InstallRoot::isolated_test(dir.clone()).unwrap();
        build_tree(&root.app_dir(), OLD, "0.1.0");
        let records = [
            "update-result.json",
            HEALTH_LEDGER_NAME,
            "update-health.json",
            "update-pending.json",
        ];
        let previous: Vec<_> = records
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let path = dir.join(name);
                let bytes = (index != 0 || had_outcome).then(|| format!("old {name}").into_bytes());
                if let Some(bytes) = &bytes {
                    fs::write(&path, bytes).unwrap();
                }
                (path, bytes)
            })
            .collect();
        let obstruction = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&previous[blocked].0)
            .unwrap();
        apply_update(&root, &dir, "0.1.1");
        drop(obstruction);

        let exe = fs::read(root.app_dir().join("ExoLauncher.exe")).unwrap();
        let unchanged = previous
            .iter()
            .all(|(path, bytes)| fs::read(path).ok() == *bytes);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(exe, OLD, "refusal-restores-the-live-tree");
        assert!(
            unchanged,
            "refusal-preserves-presence-and-bytes-of-all-ledgers"
        );
    })
    .check();
}

#[cfg(windows)]
#[tear_pbt::test]
fn lock_successors_only_open_the_app_after_restoring_interrupted_ledgers() {
    property(
        r#gen::tuple((r#gen::usize_range(1..=4), r#gen::bool(), r#gen::bool())),
        |_, (replaced, had_outcome, temporarily_locked)| {
            verify_interrupted_ledger(replaced, had_outcome, temporarily_locked, false);
        },
    )
    .check();
}

#[cfg(windows)]
#[tear_pbt::test]
fn damaged_repair_recovery_allows_another_owner_to_retry() {
    property(
        r#gen::tuple((r#gen::usize_range(1..=4), r#gen::bool(), r#gen::bool())),
        |_, (replaced, had_outcome, temporarily_locked)| {
            verify_interrupted_ledger(replaced, had_outcome, temporarily_locked, true);
        },
    )
    .check();
}

#[cfg(windows)]
fn verify_interrupted_ledger(
    replaced: usize,
    had_outcome: bool,
    temporarily_locked: bool,
    damaged: bool,
) {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tmp("ledger-interrupted");
    let root = InstallRoot::isolated_test(dir.clone()).unwrap();
    let nonce = "a".repeat(32);
    let incoming = "app.incoming-123";
    let previous = if damaged {
        "app.damaged-123"
    } else {
        "app.previous-123"
    };
    build_tree(&root.app_dir(), NEW, "0.1.1");
    if damaged {
        fs::create_dir(dir.join(previous)).unwrap();
        fs::write(dir.join(previous).join("sentinel"), OLD).unwrap();
    } else {
        build_tree(&dir.join(previous), OLD, "0.1.0");
    }
    write_journal(
        &root,
        &SwapJournal {
            schema: 1,
            version: "0.1.1".into(),
            incoming: Some(incoming.into()),
            previous: (!damaged).then(|| previous.into()),
            phase: "swapped".into(),
            at_utc: String::new(),
        },
    )
    .unwrap();
    let records = [
        "update-result.json",
        HEALTH_LEDGER_NAME,
        "update-health.json",
        "update-pending.json",
    ];
    let mut journal =
        format!("[ledger]\nnonce={nonce}\nincoming={incoming}\nprevious={previous}\n");
    let originals = records.map(|name| {
        let original = (name != records[0] || had_outcome).then(|| format!("old {name}"));
        let destination = dir.join(name);
        let backup = if let Some(value) = &original {
            let backup = format!("{name}.{nonce}.old");
            fs::write(dir.join(&backup), value).unwrap();
            fs::write(&destination, value).unwrap();
            backup
        } else {
            "absent".to_owned()
        };
        journal.push_str(&format!("{name}={backup}\n"));
        let replacement = dir.join(format!("{name}.{nonce}.new"));
        fs::write(&replacement, format!("new {name}")).unwrap();
        (destination, original, replacement)
    });
    if damaged {
        journal.push_str("policy=repair\n");
    }
    for (destination, _, replacement) in originals.iter().take(replaced) {
        fs::rename(replacement, destination).unwrap();
    }
    let ledger_journal = dir.join("update-ledger.journal");
    fs::write(&ledger_journal, journal).unwrap();

    let start = || {
        run_launcher_with(&root, &[], false, &|exe, _, _| {
            assert_eq!(fs::read(exe).unwrap(), OLD, "open-sees-the-old-executable");
            for (path, original, _) in &originals {
                assert_eq!(
                    fs::read_to_string(path).ok().as_ref(),
                    original.as_ref(),
                    "open-sees-every-old-ledger"
                );
            }
            Ok(123)
        })
    };
    if temporarily_locked {
        let guard = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&originals[0].0)
            .unwrap();
        assert!(start().is_err(), "unrestored-ledgers-block-launch");
        assert!(
            ledger_journal.is_file() && read_journal(&root).is_some(),
            "failed-undo-keeps-both-journals"
        );
        drop(guard);
    }
    let outcome = start().expect("a successor can recover after the lock is released");
    if damaged {
        assert_eq!(
            outcome,
            LaunchOutcome::NeedsRepair,
            "damaged-tree-is-not-launched"
        );
        assert_eq!(
            fs::read(root.app_dir().join("sentinel")).unwrap(),
            OLD,
            "damaged-tree-files-survive"
        );
        for (path, original, _) in &originals {
            assert_eq!(
                fs::read_to_string(path).ok().as_ref(),
                original.as_ref(),
                "damaged-repair-restores-every-old-ledger"
            );
        }
    } else {
        assert_eq!(
            outcome,
            LaunchOutcome::Started {
                pid: 123,
                safe_mode: false
            }
        );
    }
    assert!(
        !ledger_journal.exists() && read_journal(&root).is_none(),
        "successful-undo-clears-both-journals"
    );
    let _ = fs::remove_dir_all(&dir);
}
