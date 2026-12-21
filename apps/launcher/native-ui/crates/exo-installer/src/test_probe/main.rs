//! A stand-in for `app\ExoLauncher.exe` in the launcher's tests: it records how it was started (arguments
//! and the variables the launcher sets) and, when asked, writes the startup receipt a real build writes once its UI is
//! usable. It has no window, so the tests can drive the real launcher and the real close/rollback paths end to end.
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

/// The state the replacement build would see at its very first launch, recorded the way the real host reads it:
/// the ledger count and whether the update health record was already written. The installer-ordering fixture uses this
/// to prove the ledger was reset before the build started, not after it.
fn record_launch_environment(root: &PathBuf) {
    let ledger = PathBuf::from(root).join("startup-health.json");
    let health = PathBuf::from(root).join("update-health.json");
    let count = fs::read_to_string(&ledger)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value.get("healthyLaunches").and_then(|v| v.as_u64()))
        .unwrap_or(0);
    let line = format!(
        "ledger_at_start={count}\nhealth_at_start={}\n",
        u8::from(health.is_file())
    );
    if let Some(path) = env::var("EXO_PROBE_FILE").ok().map(PathBuf::from)
        && let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path)
    {
        use std::io::Write;
        let _ = file.write_all(line.as_bytes());
    }
    // What UpdateHealthLedger.RecordHealthyLaunch does on the build's first usable start.
    let next = serde_json::json!({
        "schema": 1,
        "healthyLaunches": count + 1,
        "version": env::var("EXO_PROBE_VERSION").unwrap_or_default(),
    });
    let _ = fs::write(ledger, next.to_string());
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    #[cfg(windows)]
    let _sentinel = if args.iter().any(|arg| arg == "--probe-legacy-sentinel") {
        use windows::Win32::System::Threading::CreateMutexW;
        Some(
            unsafe {
                CreateMutexW(
                    None,
                    false,
                    windows::core::w!(r"Local\ExoLauncher.Installing"),
                )
            }
            .unwrap(),
        )
    } else {
        None
    };
    #[cfg(windows)]
    let primary = if let Some(path) = env::var_os("EXO_PROBE_PRIMARY_LOCK") {
        use std::os::windows::fs::OpenOptionsExt;
        let Ok(primary) = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(&path)
        else {
            if let Some(marker) = env::var_os("EXO_PROBE_SECONDARY_FILE") {
                let _ = fs::write(marker, std::process::id().to_string());
            }
            return;
        };
        let pid_path = PathBuf::from(path).with_extension("pid");
        let pending = pid_path.with_extension("pid.pending");
        fs::write(&pending, std::process::id().to_string()).unwrap();
        fs::rename(pending, pid_path).unwrap();
        Some(primary)
    } else {
        None
    };
    if env::var_os("EXO_PROBE_LEDGER_INC").is_some()
        && let Ok(root) = env::var("EXO_PROBE_RECEIPT_ROOT")
    {
        record_launch_environment(&PathBuf::from(root));
    }
    if let Ok(root) = env::var("EXO_PROBE_RECEIPT_ROOT") {
        let root = PathBuf::from(root);
        let pending = fs::read_to_string(root.join("update-pending.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
        if let Some(snapshot) = env::var_os("EXO_PROBE_PENDING_RECORD")
            && let Some(record) = pending.as_ref()
        {
            fs::write(snapshot, record.to_string()).unwrap();
        }
        if let Ok(nonce) = env::var("EXO_UPDATE_HEALTH_NONCE")
            && nonce.len() == 32
            && nonce.bytes().all(|b| b.is_ascii_hexdigit())
            && pending.as_ref().and_then(|p| p["nonce"].as_str()) == Some(nonce.as_str())
        {
            if let Some(marker) = env::var_os("EXO_PROBE_SECONDARY_FILE") {
                let marker = PathBuf::from(marker);
                let deadline = std::time::Instant::now() + Duration::from_secs(10);
                while !marker.is_file() && std::time::Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            if let Some(gate) = env::var_os("EXO_PROBE_RECEIPT_GATE") {
                let status = std::process::Command::new("dotnet")
                    .arg(gate)
                    .arg(&root)
                    .arg(env::current_exe().unwrap())
                    .arg(env::var("EXO_PROBE_VERSION").unwrap())
                    .arg(std::process::id().to_string())
                    .status()
                    .unwrap();
                assert!(
                    status.success(),
                    "the runtime receipt checks refused this startup"
                );
            } else {
                let receipt = serde_json::json!({
                    "schema": 1,
                    "nonce": nonce,
                    "version": env::var("EXO_PROBE_VERSION").unwrap_or_default(),
                    "processId": std::process::id(),
                    "executable": env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                    "healthy": true,
                });
                let _ = fs::write(
                    root.join(format!("update-health-{nonce}.json")),
                    receipt.to_string(),
                );
            }
            // Long enough for the installer's receipt poll to see it before this process exits.
            std::thread::sleep(Duration::from_millis(600));
        }
    }
    // A start the installer makes on its own (a reopen after a failed swap) carries no arguments; the test hands the
    // path down through the installer's environment instead.
    if let Some(path) = arg(&args, "--probe-file").or_else(|| env::var("EXO_PROBE_FILE").ok()) {
        let record = format!(
            "args={}\nfrom_setup={}\nsafe_mode={}\nnonce={}\n",
            serde_json::to_string(&args).unwrap_or_default(),
            env::var("EXO_FROM_SETUP").unwrap_or_default(),
            env::var("EXO_SAFE_MODE").unwrap_or_default(),
            env::var("EXO_UPDATE_HEALTH_NONCE").unwrap_or_default(),
        );
        // Appended, not replaced: a start that happens twice says so, and a test can tell one reopen from two.
        if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
            use std::io::Write;
            let _ = file.write_all(record.as_bytes());
        }
    }
    #[cfg(windows)]
    if let Some(_primary) = primary {
        if let Ok(name) = env::var("EXO_PROBE_HOLD_EVENT") {
            use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
            use windows::Win32::System::Threading::{
                OpenEventW, SYNCHRONIZATION_ACCESS_RIGHTS, WaitForSingleObject,
            };
            use windows::core::PCWSTR;
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let event = unsafe {
                OpenEventW(
                    SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
                    false,
                    PCWSTR(name.as_ptr()),
                )
            }
            .expect("hold event opens");
            let waited = unsafe { WaitForSingleObject(event, u32::MAX) };
            unsafe {
                let _ = CloseHandle(event);
            }
            assert_eq!(waited, WAIT_OBJECT_0);
        } else {
            std::thread::sleep(Duration::from_secs(30));
        }
        return;
    }
    if let Some(root) = arg(&args, "--probe-receipt")
        && let Ok(nonce) = env::var("EXO_UPDATE_HEALTH_NONCE")
        && nonce.len() == 32
    {
        let receipt = serde_json::json!({
            "schema": 1,
            "nonce": nonce,
            "version": arg(&args, "--probe-version").unwrap_or_default(),
            "processId": std::process::id(),
            "executable": env::args().next().unwrap_or_default(),
            "healthy": true,
        });
        let _ = fs::write(
            PathBuf::from(root).join(format!("update-health-{nonce}.json")),
            receipt.to_string(),
        );
    }
    if let Some(ms) = arg(&args, "--probe-sleep").and_then(|v| v.parse::<u64>().ok()) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}
