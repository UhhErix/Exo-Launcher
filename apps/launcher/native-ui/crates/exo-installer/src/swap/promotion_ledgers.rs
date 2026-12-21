use super::{
    HEALTH_LEDGER_NAME, InstallError, InstallRoot, UPDATE_HEALTH_NAME, UPDATE_PENDING_NAME,
    UPDATE_RESULT_NAME, checked_transaction_child, has_backup_suffix, is_promotion_nonce,
    rename_with_retries, transaction_child,
};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(crate) const JOURNAL: &str = "update-ledger.journal";
pub(super) const NAMES: [&str; 4] = [
    UPDATE_RESULT_NAME,
    HEALTH_LEDGER_NAME,
    UPDATE_HEALTH_NAME,
    UPDATE_PENDING_NAME,
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RecoveryPolicy {
    Rollback,
    Repair,
}

impl RecoveryPolicy {
    pub(super) fn backup_prefix(self) -> &'static str {
        match self {
            Self::Rollback => "app.previous-",
            Self::Repair => "app.damaged-",
        }
    }

    pub(super) fn published_status(self) -> &'static str {
        match self {
            Self::Rollback => "checking-startup",
            Self::Repair => "succeeded",
        }
    }
}

pub(super) struct PromotionLedgers {
    nonce: String,
    incoming: String,
    previous: String,
    has_old: [bool; 4],
}

impl PromotionLedgers {
    fn artifact(&self, root: &InstallRoot, name: &str, suffix: &str) -> PathBuf {
        root.base_dir
            .join(format!("{name}.{}.{suffix}", self.nonce))
    }

    pub(super) fn prepare(
        root: &InstallRoot,
        nonce: String,
        incoming: &Path,
        previous: &Path,
        policy: RecoveryPolicy,
        records: [serde_json::Value; 4],
    ) -> Result<Self, InstallError> {
        let mut transaction = Self {
            nonce,
            incoming: child_name(incoming)?,
            previous: child_name(previous)?,
            has_old: [false; 4],
        };
        let mut journal = format!(
            "[ledger]\r\nnonce={}\r\nincoming={}\r\nprevious={}\r\n",
            transaction.nonce, transaction.incoming, transaction.previous
        );
        for (index, (name, value)) in NAMES.into_iter().zip(records).enumerate() {
            write_durable(
                &transaction.artifact(root, name, "new"),
                value.to_string().as_bytes(),
            )?;
            let old = regular_file(&root.base_dir.join(name))?;
            transaction.has_old[index] = old;
            if old {
                copy_durable(
                    &root.base_dir.join(name),
                    &transaction.artifact(root, name, "old"),
                )?;
            }
            let backup = if old {
                format!("{name}.{}.old", transaction.nonce)
            } else {
                "absent".to_owned()
            };
            journal.push_str(&format!("{name}={backup}\r\n"));
        }
        if policy == RecoveryPolicy::Repair {
            journal.push_str("policy=repair\r\n");
        }
        let result = (|| {
            let tmp = transaction.artifact(root, JOURNAL, "new");
            write_durable(&tmp, journal.as_bytes())?;
            move_durable(&tmp, &root.base_dir.join(JOURNAL))
        })();
        result?;
        Ok(transaction)
    }

    pub(super) fn publish(&self, root: &InstallRoot) -> Result<(), InstallError> {
        for (index, name) in NAMES.into_iter().enumerate() {
            move_durable(&self.artifact(root, name, "new"), &root.base_dir.join(name))?;
            publication_barrier(root, index + 1);
        }
        self.finish(root)?;
        Ok(())
    }

    fn finish(&self, root: &InstallRoot) -> io::Result<()> {
        let retired = self.artifact(root, JOURNAL, "done");
        move_durable(&root.base_dir.join(JOURNAL), &retired)?;
        let _ = fs::remove_file(retired);
        for name in NAMES {
            for suffix in ["new", "old", "restore"] {
                let _ = fs::remove_file(self.artifact(root, name, suffix));
            }
        }
        Ok(())
    }
}

fn child_name(path: &Path) -> io::Result<String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("invalid promotion directory"))
}

fn regular_file(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !exo_delta::is_reparse_point(&meta) => Ok(true),
        Ok(_) => Err(io::Error::other(format!(
            "{} is not a regular file",
            path.display()
        ))),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

pub(super) fn directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !exo_delta::is_reparse_point(&meta) => Ok(true),
        Ok(_) => Err(io::Error::other(format!(
            "{} is not an ordinary directory",
            path.display()
        ))),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

pub(super) fn pending(root: &InstallRoot) -> bool {
    !matches!(root.base_dir.join(JOURNAL).symlink_metadata(), Err(err) if err.kind() == io::ErrorKind::NotFound)
}

pub(super) fn recover(root: &InstallRoot) -> Result<bool, InstallError> {
    let path = root.base_dir.join(JOURNAL);
    if !regular_file(&path)? {
        return Ok(false);
    }
    if !directory(&root.base_dir)? || fs::metadata(&path)?.len() > 4096 {
        return Err(io::Error::other("invalid update ledger journal").into());
    }
    let text = fs::read_to_string(path)?;
    let mut lines = text.lines();
    let invalid = || io::Error::other("invalid update ledger journal");
    if lines.next() != Some("[ledger]") {
        return Err(invalid().into());
    }
    let mut value = |key: &str| {
        let (found, value) = lines.next()?.split_once('=')?;
        (found == key).then_some(value.to_owned())
    };
    let nonce = value("nonce")
        .filter(|nonce| is_promotion_nonce(nonce))
        .ok_or_else(invalid)?;
    let mut transaction = PromotionLedgers {
        nonce,
        incoming: value("incoming").ok_or_else(invalid)?,
        previous: value("previous").ok_or_else(invalid)?,
        has_old: [false; 4],
    };
    for (index, name) in NAMES.into_iter().enumerate() {
        transaction.has_old[index] = match value(name).as_deref() {
            Some("absent") => false,
            Some(backup) if backup == format!("{name}.{}.old", transaction.nonce) => true,
            _ => return Err(invalid().into()),
        };
    }
    let incoming = transaction_child(root, &transaction.incoming, false)?;
    let policy = match lines.next() {
        None => RecoveryPolicy::Rollback,
        Some("policy=repair") if lines.next().is_none() => RecoveryPolicy::Repair,
        _ => return Err(invalid().into()),
    };
    let previous = checked_transaction_child(
        root,
        &transaction.previous,
        has_backup_suffix(&transaction.previous, policy.backup_prefix()),
    )?;
    let app = root.app_dir();
    let has_previous = directory(&previous)?;
    let has_incoming = directory(&incoming)?;
    let has_app = directory(&app)?;
    if !has_previous && !(has_incoming && has_app) {
        return Err(io::Error::other("the earlier app payload is unavailable").into());
    }
    if policy == RecoveryPolicy::Rollback
        && has_previous
        && !regular_file(&previous.join("ExoLauncher.exe"))?
    {
        return Err(io::Error::other("the earlier app executable is unavailable").into());
    }

    for (index, name) in NAMES.into_iter().enumerate() {
        let not_replaced = regular_file(&transaction.artifact(root, name, "new"))?;
        if not_replaced {
            continue;
        }
        let destination = root.base_dir.join(name);
        if transaction.has_old[index] {
            let old = transaction.artifact(root, name, "old");
            if !regular_file(&old)? {
                return Err(invalid().into());
            }
            let copy = transaction.artifact(root, name, "restore");
            copy_durable(&old, &copy)?;
            move_durable(&copy, &destination)?;
        } else if regular_file(&destination)? {
            fs::remove_file(destination)?;
        }
    }
    if has_previous {
        if has_app {
            rename_with_retries(&app, &incoming)?;
        }
        rename_with_retries(&previous, &app)?;
    }
    transaction.finish(root)?;
    Ok(true)
}

fn write_durable(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn copy_durable(source: &Path, destination: &Path) -> io::Result<()> {
    let mut source = fs::File::open(source)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .or_else(|err| {
            // Recovery may have been interrupted while writing its disposable copy.
            if err.kind() != io::ErrorKind::AlreadyExists || !regular_file(destination)? {
                return Err(err);
            }
            fs::remove_file(destination)?;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(destination)
        })?;
    io::copy(&mut source, &mut file)?;
    file.sync_all()
}

pub(super) fn write_record(
    root: &InstallRoot,
    name: &str,
    value: &serde_json::Value,
) -> io::Result<()> {
    let tmp = root
        .base_dir
        .join(format!("{name}.{}.new", super::unique_suffix()));
    let result = write_durable(&tmp, value.to_string().as_bytes())
        .and_then(|()| move_durable(&tmp, &root.base_dir.join(name)));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(windows)]
fn move_durable(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;
    let from: Vec<_> = from.as_os_str().encode_wide().chain([0]).collect();
    let to: Vec<_> = to.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|err| io::Error::other(err.to_string()))
}

#[cfg(not(windows))]
fn move_durable(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

fn publication_barrier(root: &InstallRoot, replaced: usize) {
    if !root.is_test_root || !cfg!(debug_assertions) {
        return;
    }
    let Ok(after) = std::env::var("EXO_TEST_LEDGER_BARRIER_AFTER") else {
        return;
    };
    if after.parse::<usize>() != Ok(replaced) {
        return;
    }
    let ready = root.base_dir.join("ledger-test.ready");
    if fs::write(ready, replaced.to_string()).is_err() {
        return;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !root.base_dir.join("ledger-test.go").exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
