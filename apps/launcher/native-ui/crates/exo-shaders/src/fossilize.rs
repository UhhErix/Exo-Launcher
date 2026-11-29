use crate::scheduler::{SchedulerAction, SchedulerLimits, TelemetrySample, evaluate_scheduler};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const FOSSILIZE_MAGIC: &[u8; 10] = b"\x81FOSSILIZE";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const MAX_FOZ_INSPECT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_FOZ_ENTRIES: usize = 500_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FossilizeArchiveInfo {
    pub path: String,
    pub file_bytes: u64,
    pub format_version: u8,
    pub valid: bool,
    pub entry_count: usize,
    pub payload_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FossilizeReplayPlan {
    pub app_id: String,
    pub replay_exe: String,
    pub input_archives: Vec<String>,
    pub pipeline_cache_out: String,
    pub num_threads: usize,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum FossilizeReplayOutcome {
    Completed {
        elapsed_ms: u64,
        threads_used: usize,
        archives_replayed: usize,
        output_cache_bytes: u64,
    },
    Deferred {
        action: SchedulerAction,
    },
    Aborted {
        action: SchedulerAction,
        elapsed_ms: u64,
    },
    TimedOut {
        elapsed_ms: u64,
    },
    Failed {
        exit_code: Option<i32>,
        reason: String,
    },
}

pub fn parse_fossilize_bytes(bytes: &[u8]) -> Option<(u8, usize, u64)> {
    if bytes.len() < 16 {
        return None;
    }
    if &bytes[0..10] != FOSSILIZE_MAGIC {
        return None;
    }
    let version = bytes[15];
    let mut entry_count = 0usize;
    let mut payload_bytes = 0u64;

    if version >= 5 {
        let mut cursor = 16usize;
        while cursor.saturating_add(4) <= bytes.len() && entry_count < MAX_FOZ_ENTRIES {
            let name_len = u32::from_le_bytes([
                bytes[cursor],
                bytes[cursor + 1],
                bytes[cursor + 2],
                bytes[cursor + 3],
            ]) as usize;
            if name_len == 0 || name_len > 256 {
                break;
            }
            let Some(after_name) = cursor.checked_add(4).and_then(|c| c.checked_add(name_len))
            else {
                break;
            };
            let Some(hdr_end) = after_name.checked_add(24) else {
                break;
            };
            if hdr_end > bytes.len() {
                break;
            }
            let stored_size = u32::from_le_bytes([
                bytes[after_name + 16],
                bytes[after_name + 17],
                bytes[after_name + 18],
                bytes[after_name + 19],
            ]) as usize;
            let Some(next) = hdr_end.checked_add(stored_size) else {
                break;
            };
            if next > bytes.len() {
                break;
            }
            entry_count += 1;
            payload_bytes = payload_bytes.saturating_add(stored_size as u64);
            cursor = next;
        }
    }

    Some((version, entry_count, payload_bytes))
}

pub fn inspect_fossilize_archive(path: &Path) -> Option<FossilizeArchiveInfo> {
    let mut file = File::open(path).ok()?;
    let file_bytes = file.metadata().ok()?.len();
    if file_bytes < 16 {
        return None;
    }
    if file_bytes <= MAX_FOZ_INSPECT_BYTES {
        let mut buf = Vec::with_capacity(file_bytes as usize);
        if file.read_to_end(&mut buf).is_ok() {
            if let Some((version, entry_count, payload_bytes)) = parse_fossilize_bytes(&buf) {
                return Some(FossilizeArchiveInfo {
                    path: path.display().to_string(),
                    file_bytes,
                    format_version: version,
                    valid: true,
                    entry_count,
                    payload_bytes,
                });
            }
            return Some(FossilizeArchiveInfo {
                path: path.display().to_string(),
                file_bytes,
                format_version: buf[15],
                valid: false,
                entry_count: 0,
                payload_bytes: 0,
            });
        }
    }
    let mut header = [0u8; 16];
    let n = file.read(&mut header).ok()?;
    if n < 16 {
        return None;
    }
    let valid = &header[0..10] == FOSSILIZE_MAGIC;
    Some(FossilizeArchiveInfo {
        path: path.display().to_string(),
        file_bytes,
        format_version: header[15],
        valid,
        entry_count: 0,
        payload_bytes: 0,
    })
}

pub fn detect_default_steam_root() -> Option<PathBuf> {
    for candidate in [r"C:\Program Files (x86)\Steam", r"C:\Program Files\Steam"] {
        let p = PathBuf::from(candidate);
        if find_steam_fossilize_replay(&p).is_some() {
            return Some(p);
        }
    }
    None
}

pub fn find_steam_fossilize_replay(steam_root: &Path) -> Option<PathBuf> {
    for rel in [
        r"bin\fossilize-replay64.exe",
        r"bin\fossilize-replay.exe",
        "fossilize-replay64.exe",
    ] {
        let candidate = steam_root.join(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn discover_steam_fossilize_archives(
    steam_library: &Path,
    app_id: &str,
) -> Vec<FossilizeArchiveInfo> {
    let foz_dir = steam_library
        .join("steamapps")
        .join("shadercache")
        .join(app_id)
        .join("fozpipelinesv6");
    let Ok(entries) = fs::read_dir(&foz_dir) else {
        return Vec::new();
    };
    let mut archives = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("foz"))
            && let Some(info) = inspect_fossilize_archive(&path)
            && info.valid
        {
            archives.push(info);
        }
    }
    archives.sort_by(|a, b| a.path.cmp(&b.path));
    archives
}

pub fn plan_fossilize_replay(
    steam_root: &Path,
    steam_library: &Path,
    app_id: &str,
    max_threads: usize,
) -> Option<FossilizeReplayPlan> {
    let replay_exe = find_steam_fossilize_replay(steam_root)?;
    let archives = discover_steam_fossilize_archives(steam_library, app_id);
    if archives.is_empty() {
        return None;
    }
    let foz_dir = steam_library
        .join("steamapps")
        .join("shadercache")
        .join(app_id)
        .join("fozpipelinesv6");
    let pipeline_cache_out = foz_dir.join("steamapp_pipeline_cache.foz");
    let num_threads = max_threads.max(1);
    let input_archives: Vec<String> = archives.into_iter().map(|a| a.path).collect();
    let mut args = vec![
        "--num-threads".to_string(),
        num_threads.to_string(),
        "--on-disk-pipeline-cache".to_string(),
        pipeline_cache_out.display().to_string(),
        "--progress".to_string(),
    ];
    args.extend(input_archives.iter().cloned());
    Some(FossilizeReplayPlan {
        app_id: app_id.to_string(),
        replay_exe: replay_exe.display().to_string(),
        input_archives,
        pipeline_cache_out: pipeline_cache_out.display().to_string(),
        num_threads,
        args,
    })
}

pub fn run_fossilize_replay_with_scheduler<F>(
    plan: &FossilizeReplayPlan,
    limits: SchedulerLimits,
    poll_interval: Duration,
    timeout: Duration,
    mut sample_fn: F,
) -> FossilizeReplayOutcome
where
    F: FnMut() -> TelemetrySample,
{
    let initial = evaluate_scheduler(sample_fn(), limits);
    if initial != SchedulerAction::Run {
        return FossilizeReplayOutcome::Deferred { action: initial };
    }

    let started = Instant::now();
    let mut child = match Command::new(&plan.replay_exe)
        .args(&plan.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return FossilizeReplayOutcome::Failed {
                exit_code: None,
                reason: format!("spawn {} failed: {e}", plan.replay_exe),
            };
        }
    };

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let elapsed_ms = started.elapsed().as_millis() as u64;
                if status.success() {
                    let output_cache_bytes = fs::metadata(&plan.pipeline_cache_out)
                        .map(|m| m.len())
                        .unwrap_or(0);
                    return FossilizeReplayOutcome::Completed {
                        elapsed_ms,
                        threads_used: plan.num_threads,
                        archives_replayed: plan.input_archives.len(),
                        output_cache_bytes,
                    };
                }
                return FossilizeReplayOutcome::Failed {
                    exit_code: status.code(),
                    reason: format!("fossilize-replay exited with status {status}"),
                };
            }
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return FossilizeReplayOutcome::Failed {
                    exit_code: None,
                    reason: format!("wait failed: {e}"),
                };
            }
        }

        let action = evaluate_scheduler(sample_fn(), limits);
        if action != SchedulerAction::Run {
            let _ = child.kill();
            let _ = child.wait();
            return FossilizeReplayOutcome::Aborted {
                action,
                elapsed_ms: started.elapsed().as_millis() as u64,
            };
        }

        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return FossilizeReplayOutcome::TimedOut {
                elapsed_ms: started.elapsed().as_millis() as u64,
            };
        }

        std::thread::sleep(poll_interval);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_fossilize_magic_and_rejects_corrupt_inputs_without_panic() {
        let mut buf = vec![0u8; 16];
        buf[0..10].copy_from_slice(FOSSILIZE_MAGIC);
        buf[15] = 6;
        let name = b"0123456789abcdef";
        buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
        buf.extend_from_slice(name);
        let mut hdr = [0u8; 24];
        hdr[16..20].copy_from_slice(&8u32.to_le_bytes());
        buf.extend_from_slice(&hdr);
        buf.extend_from_slice(&[0xAAu8; 8]);

        let (ver, count, payload) = parse_fossilize_bytes(&buf).unwrap();
        assert_eq!(ver, 6);
        assert_eq!(count, 1);
        assert_eq!(payload, 8);

        for bad in [
            &b""[..],
            &b"\x81FOSSILIZE"[..],
            &b"NOTFOSSILIZE1234"[..],
            &b"\x81FOSSILIZE\0\0\0\0\0\x06\xff\xff\xff\xff"[..],
        ] {
            let _ = parse_fossilize_bytes(bad);
        }
    }

    #[test]
    fn defers_replay_when_user_active_or_gpu_hot() {
        let plan = FossilizeReplayPlan {
            app_id: "570".into(),
            replay_exe: "cmd.exe".into(),
            input_archives: vec!["a.foz".into()],
            pipeline_cache_out: "out.foz".into(),
            num_threads: 4,
            args: vec!["/C".into(), "exit".into(), "0".into()],
        };
        let limits = SchedulerLimits::default();
        let active = run_fossilize_replay_with_scheduler(
            &plan,
            limits,
            Duration::from_millis(20),
            Duration::from_secs(5),
            || TelemetrySample {
                idle_secs: 5,
                game_running: false,
                gpu_temp_c: Some(55),
                on_battery: false,
            },
        );
        assert_eq!(
            active,
            FossilizeReplayOutcome::Deferred {
                action: SchedulerAction::PauseUserActive
            }
        );
    }
}
