use crate::pso_dx12::Dx12WarmContext;
use crate::pso_format::{RecordedPsoKind, RecordedPsoRecord};
use crate::scheduler::PauseController;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Direct3D12::{ID3D12PipelineState, ID3D12RootSignature};
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
const WORKER_MAGIC: &[u8; 4] = b"EXW1";
const CANCEL_BYTE: u8 = 0x5A;
const PAUSE_BYTE: u8 = 0x50;
const RESUME_BYTE: u8 = 0x52;

pub fn resolve_worker_command(explicit: Option<&Path>) -> Option<(PathBuf, Vec<String>)> {
    if let Some(p) = explicit
        && p.is_file()
    {
        return Some((p.to_path_buf(), Vec::new()));
    }
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let sibling = dir.join("exo-shader-worker.exe");
            if sibling.is_file() {
                return Some((sibling, Vec::new()));
            }
            if let Some(parent) = dir.parent() {
                let target_sibling = parent.join("exo-shader-worker.exe");
                if target_sibling.is_file() {
                    return Some((target_sibling, Vec::new()));
                }
            }
        }
        let stem = cur
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if stem == "exo-ui" || stem == "exo-shaders-service" {
            return Some((cur, vec!["--shader-worker".into()]));
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkerMode {
    CompileOnly,
    CompileAndSaveLibrary,
    VerifyTimingsOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkerFaultInjection {
    None,
    AbortProcess,
    HangMs(u32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerPsoJob {
    pub index: u32,
    pub label: String,
    pub record: RecordedPsoRecord,
    pub fault: WorkerFaultInjection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerBatchHeader {
    pub mode: WorkerMode,
    pub threads: u32,
    pub out_library_path: Option<String>,
    pub job_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkerEvent {
    Ready {
        vendor_id: u32,
        device_id: u32,
        driver_version: String,
    },
    ItemDone {
        index: u32,
        ok: bool,
        elapsed_us: u64,
        device_removed: bool,
        error: String,
    },
    BatchDone {
        compiled: u32,
        failed: u32,
        library_bytes: u64,
        elapsed_ms: u64,
    },
    Fatal {
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct WorkerItemTiming {
    pub index: u32,
    pub ok: bool,
    pub elapsed_us: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WorkerRunReport {
    pub requested: usize,
    pub compiled: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub worker_restarts: usize,
    pub crash_culprits: Vec<u32>,
    pub library_bytes: u64,
    pub elapsed_ms: u64,
    pub timings: Vec<WorkerItemTiming>,
    pub vendor_id: u32,
    pub device_id: u32,
    pub driver_version: String,
}

#[derive(Debug, Clone)]
pub struct WorkerLaunchSpec {
    pub worker_exe: PathBuf,
    pub worker_args: Vec<String>,
    pub stage_root: PathBuf,
    pub stage_exe_name: Option<String>,
    pub mode: WorkerMode,
    pub threads: usize,
    pub out_library_path: Option<PathBuf>,
    pub per_item_timeout: Duration,
    pub max_restarts: usize,
}

impl WorkerLaunchSpec {
    pub fn discover_default_worker_exe() -> Option<(PathBuf, Vec<String>)> {
        let cur = std::env::current_exe().ok()?;
        let cur_name = cur
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if cur_name == "exo-ui.exe" {
            return Some((cur, vec!["--shader-worker".to_string()]));
        }
        if let Some(dir) = cur.parent() {
            let direct = dir.join("exo-shader-worker.exe");
            if direct.is_file() {
                return Some((direct, Vec::new()));
            }
            if let Some(parent) = dir.parent() {
                let sibling = parent.join("exo-shader-worker.exe");
                if sibling.is_file() {
                    return Some((sibling, Vec::new()));
                }
            }
        }
        None
    }
}

struct JobObjectGuard {
    handle: HANDLE,
}

impl JobObjectGuard {
    fn create() -> Result<Self, String> {
        unsafe {
            let handle = CreateJobObjectW(None, None)
                .map_err(|e| format!("CreateJobObjectW failed: {e}"))?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .map_err(|e| {
                let _ = CloseHandle(handle);
                format!("SetInformationJobObject failed: {e}")
            })?;
            Ok(Self { handle })
        }
    }

    fn assign(&self, child: &Child) -> Result<(), String> {
        let proc_handle = HANDLE(child.as_raw_handle());
        unsafe {
            AssignProcessToJobObject(self.handle, proc_handle)
                .map_err(|e| format!("AssignProcessToJobObject failed: {e}"))
        }
    }
}

impl Drop for JobObjectGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

struct StagedBinaryGuard {
    stage_dir: Option<PathBuf>,
    exe_path: PathBuf,
}

impl StagedBinaryGuard {
    fn prepare(
        source_exe: &Path,
        stage_root: &Path,
        stage_exe_name: Option<&str>,
    ) -> Result<Self, String> {
        if !source_exe.is_file() {
            return Err(format!(
                "worker executable not found: {}",
                source_exe.display()
            ));
        }
        let Some(raw_name) = stage_exe_name else {
            return Ok(Self {
                stage_dir: None,
                exe_path: source_exe.to_path_buf(),
            });
        };
        let sanitized = sanitize_exe_filename(raw_name);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let stage_dir = stage_root.join(format!("run-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&stage_dir)
            .map_err(|e| format!("create stage dir {} failed: {e}", stage_dir.display()))?;
        let target = stage_dir.join(&sanitized);
        if fs::hard_link(source_exe, &target).is_err() {
            fs::copy(source_exe, &target)
                .map_err(|e| format!("stage worker binary to {} failed: {e}", target.display()))?;
        }
        Ok(Self {
            stage_dir: Some(stage_dir),
            exe_path: target,
        })
    }
}

impl Drop for StagedBinaryGuard {
    fn drop(&mut self) {
        if let Some(ref dir) = self.stage_dir {
            for _ in 0..5 {
                if fs::remove_dir_all(dir).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

pub fn sanitize_exe_filename(raw: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut out = String::with_capacity(base.len() + 4);
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ' ') {
            out.push(ch);
        }
    }
    let trimmed = out.trim().trim_matches('.');
    if trimmed.is_empty() {
        return "exo-shader-worker.exe".into();
    }
    if trimmed.to_ascii_lowercase().ends_with(".exe") {
        trimmed.to_string()
    } else {
        format!("{trimmed}.exe")
    }
}

fn write_frame(w: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "frame exceeds limit",
        ));
    }
    w.write_all(WORKER_MAGIC)?;
    w.write_all(&(payload.len() as u32).to_le_bytes())?;
    w.write_all(payload)?;
    w.flush()
}

fn read_frame(r: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut header = [0u8; 8];
    match r.read_exact(&mut header) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    if &header[0..4] != WORKER_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad worker frame magic",
        ));
    }
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "worker frame exceeds size bound",
        ));
    }
    let mut payload = vec![0u8; len];
    r.read_exact(&mut payload)?;
    Ok(Some(payload))
}

fn encode_job(job: &WorkerPsoJob) -> Vec<u8> {
    let mut buf = Vec::with_capacity(
        64 + job.record.root_sig_blob.len()
            + job.record.vs.len()
            + job.record.ps.len()
            + job.record.cs.len(),
    );
    buf.extend_from_slice(&job.index.to_le_bytes());
    let kind_byte = match job.record.kind {
        RecordedPsoKind::Compute => 0u8,
        RecordedPsoKind::Graphics => 1u8,
    };
    buf.push(kind_byte);
    match job.fault {
        WorkerFaultInjection::None => {
            buf.push(0);
            buf.extend_from_slice(&0u32.to_le_bytes());
        }
        WorkerFaultInjection::AbortProcess => {
            buf.push(1);
            buf.extend_from_slice(&0u32.to_le_bytes());
        }
        WorkerFaultInjection::HangMs(ms) => {
            buf.push(2);
            buf.extend_from_slice(&ms.to_le_bytes());
        }
    }
    buf.extend_from_slice(&job.record.node_mask.to_le_bytes());
    push_bytes(&mut buf, job.label.as_bytes());
    push_bytes(&mut buf, job.record.key_hex.as_bytes());
    push_bytes(&mut buf, &job.record.root_sig_blob);
    push_bytes(&mut buf, &job.record.vs);
    push_bytes(&mut buf, &job.record.ps);
    push_bytes(&mut buf, &job.record.ds);
    push_bytes(&mut buf, &job.record.hs);
    push_bytes(&mut buf, &job.record.gs);
    push_bytes(&mut buf, &job.record.cs);
    let gfx_bytes = job
        .record
        .graphics_state
        .as_ref()
        .and_then(|g| serde_json::to_vec(g).ok())
        .unwrap_or_default();
    push_bytes(&mut buf, &gfx_bytes);
    buf
}

fn push_bytes(dst: &mut Vec<u8>, bytes: &[u8]) {
    dst.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    dst.extend_from_slice(bytes);
}

fn take_bytes<'a>(src: &'a [u8], cursor: &mut usize) -> Option<&'a [u8]> {
    let hdr_end = cursor.checked_add(4)?;
    if hdr_end > src.len() {
        return None;
    }
    let len = u32::from_le_bytes([
        src[*cursor],
        src[*cursor + 1],
        src[*cursor + 2],
        src[*cursor + 3],
    ]) as usize;
    *cursor = hdr_end;
    let end = cursor.checked_add(len)?;
    if end > src.len() {
        return None;
    }
    let out = &src[*cursor..end];
    *cursor = end;
    Some(out)
}

fn decode_job(src: &[u8]) -> Option<WorkerPsoJob> {
    if src.len() < 14 {
        return None;
    }
    let index = u32::from_le_bytes([src[0], src[1], src[2], src[3]]);
    let kind = match src[4] {
        0 => RecordedPsoKind::Compute,
        1 => RecordedPsoKind::Graphics,
        _ => return None,
    };
    let fault_tag = src[5];
    let fault_arg = u32::from_le_bytes([src[6], src[7], src[8], src[9]]);
    let fault = match fault_tag {
        0 => WorkerFaultInjection::None,
        1 => WorkerFaultInjection::AbortProcess,
        2 => WorkerFaultInjection::HangMs(fault_arg),
        _ => return None,
    };
    let node_mask = u32::from_le_bytes([src[10], src[11], src[12], src[13]]);
    let mut cursor = 14usize;
    let label = String::from_utf8_lossy(take_bytes(src, &mut cursor)?).into_owned();
    let key_hex = String::from_utf8_lossy(take_bytes(src, &mut cursor)?).into_owned();
    let root_sig_blob = take_bytes(src, &mut cursor)?.to_vec();
    let vs = take_bytes(src, &mut cursor)?.to_vec();
    let ps = take_bytes(src, &mut cursor)?.to_vec();
    let ds = take_bytes(src, &mut cursor)?.to_vec();
    let hs = take_bytes(src, &mut cursor)?.to_vec();
    let gs = take_bytes(src, &mut cursor)?.to_vec();
    let cs = take_bytes(src, &mut cursor)?.to_vec();
    let gfx_raw = take_bytes(src, &mut cursor)?;
    let graphics_state = if gfx_raw.is_empty() {
        None
    } else {
        serde_json::from_slice(gfx_raw).ok()
    };
    Some(WorkerPsoJob {
        index,
        label,
        record: RecordedPsoRecord {
            key_hex,
            kind,
            root_sig_blob,
            vs,
            ps,
            ds,
            hs,
            gs,
            cs,
            graphics_state,
            node_mask,
        },
        fault,
    })
}

pub fn run_worker_stdio() -> i32 {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let stdin = io::stdin();
    let mut reader = io::BufReader::new(stdin.lock());
    let out_mutex = Arc::new(Mutex::new(io::stdout()));

    let send_event = |ev: &WorkerEvent| {
        if let Ok(bytes) = serde_json::to_vec(ev)
            && let Ok(mut guard) = out_mutex.lock()
        {
            let _ = write_frame(&mut *guard, &bytes);
        }
    };

    let header_bytes = match read_frame(&mut reader) {
        Ok(Some(b)) => b,
        Ok(None) => return 0,
        Err(e) => {
            send_event(&WorkerEvent::Fatal {
                message: format!("read batch header failed: {e}"),
            });
            return 2;
        }
    };
    let header: WorkerBatchHeader = match serde_json::from_slice(&header_bytes) {
        Ok(h) => h,
        Err(e) => {
            send_event(&WorkerEvent::Fatal {
                message: format!("decode batch header failed: {e}"),
            });
            return 2;
        }
    };

    let mut jobs = Vec::with_capacity((header.job_count as usize).min(100_000));
    for _ in 0..header.job_count {
        match read_frame(&mut reader) {
            Ok(Some(frame)) => {
                if let Some(job) = decode_job(&frame) {
                    jobs.push(job);
                } else {
                    send_event(&WorkerEvent::Fatal {
                        message: "corrupt job frame".into(),
                    });
                    return 2;
                }
            }
            Ok(None) => break,
            Err(e) => {
                send_event(&WorkerEvent::Fatal {
                    message: format!("read job frame failed: {e}"),
                });
                return 2;
            }
        }
    }

    let cancel = Arc::new(AtomicBool::new(false));
    let pause_gate = Arc::new((Mutex::new(false), Condvar::new()));
    let cancel_reader = Arc::clone(&cancel);
    let pause_reader = Arc::clone(&pause_gate);
    drop(reader);
    std::thread::spawn(move || {
        let mut s = io::stdin();
        let mut b = [0u8; 1];
        loop {
            match s.read(&mut b) {
                Ok(0) | Err(_) => {
                    cancel_reader.store(true, Ordering::Release);
                    if let Ok(mut p) = pause_reader.0.lock() {
                        *p = false;
                        pause_reader.1.notify_all();
                    }
                    break;
                }
                Ok(_) if b[0] == CANCEL_BYTE => {
                    cancel_reader.store(true, Ordering::Release);
                    if let Ok(mut p) = pause_reader.0.lock() {
                        *p = false;
                        pause_reader.1.notify_all();
                    }
                    break;
                }
                Ok(_) if b[0] == PAUSE_BYTE => {
                    if let Ok(mut p) = pause_reader.0.lock() {
                        *p = true;
                    }
                }
                Ok(_) if b[0] == RESUME_BYTE => {
                    if let Ok(mut p) = pause_reader.0.lock() {
                        *p = false;
                        pause_reader.1.notify_all();
                    }
                }
                Ok(_) => {}
            }
        }
    });

    let ctx = match Dx12WarmContext::new() {
        Ok(c) => c,
        Err(e) => {
            send_event(&WorkerEvent::Fatal { message: e });
            return 1;
        }
    };
    send_event(&WorkerEvent::Ready {
        vendor_id: ctx.vendor_id(),
        device_id: ctx.device_id(),
        driver_version: ctx.driver_version().to_string(),
    });

    let mut root_sigs: HashMap<[u8; 32], ID3D12RootSignature> = HashMap::new();
    for job in &jobs {
        let hash = *blake3::hash(&job.record.root_sig_blob).as_bytes();
        if let std::collections::hash_map::Entry::Vacant(slot) = root_sigs.entry(hash)
            && let Ok(rs) = ctx.create_root_signature(&job.record.root_sig_blob)
        {
            slot.insert(rs);
        }
    }

    let started = Instant::now();
    let next = AtomicUsize::new(0);
    let compiled = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let save_lib = header.mode == WorkerMode::CompileAndSaveLibrary;
    let stored_psos: Mutex<Vec<(String, ID3D12PipelineState)>> = Mutex::new(Vec::new());
    let threads = (header.threads as usize).max(1).min(jobs.len().max(1));

    std::thread::scope(|s| {
        for _ in 0..threads {
            let out_ref = Arc::clone(&out_mutex);
            let cancel_ref = Arc::clone(&cancel);
            let pause_ref = Arc::clone(&pause_gate);
            let ctx_ref = &ctx;
            let jobs_ref = &jobs;
            let rs_ref = &root_sigs;
            let next_ref = &next;
            let compiled_ref = &compiled;
            let failed_ref = &failed;
            let stored_ref = &stored_psos;
            s.spawn(move || {
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                loop {
                    if let Ok(mut paused) = pause_ref.0.lock() {
                        while *paused && !cancel_ref.load(Ordering::Acquire) {
                            match pause_ref.1.wait(paused) {
                                Ok(g) => paused = g,
                                Err(_) => break,
                            }
                        }
                    }
                    if cancel_ref.load(Ordering::Acquire) {
                        break;
                    }
                    let pos = next_ref.fetch_add(1, Ordering::Relaxed);
                    if pos >= jobs_ref.len() {
                        break;
                    }
                    let job = &jobs_ref[pos];
                    match job.fault {
                        WorkerFaultInjection::AbortProcess => {
                            std::process::exit(0x5B);
                        }
                        WorkerFaultInjection::HangMs(ms) => {
                            std::thread::sleep(Duration::from_millis(ms as u64));
                        }
                        WorkerFaultInjection::None => {}
                    }
                    let rs_hash = *blake3::hash(&job.record.root_sig_blob).as_bytes();
                    let t0 = Instant::now();
                    let (ok, dev_removed, err_text) = match rs_ref.get(&rs_hash) {
                        Some(rs) => match ctx_ref.create_pso_from_record(rs, &job.record) {
                            Ok(pso) => {
                                compiled_ref.fetch_add(1, Ordering::Relaxed);
                                if save_lib && let Ok(mut g) = stored_ref.lock() {
                                    g.push((job.record.key_hex.clone(), pso));
                                }
                                (true, false, String::new())
                            }
                            Err(e) => {
                                failed_ref.fetch_add(1, Ordering::Relaxed);
                                let removed = e.code() == DXGI_ERROR_DEVICE_REMOVED;
                                if removed {
                                    cancel_ref.store(true, Ordering::Release);
                                }
                                (false, removed, e.to_string())
                            }
                        },
                        None => {
                            failed_ref.fetch_add(1, Ordering::Relaxed);
                            (false, false, "root signature creation failed".into())
                        }
                    };
                    let elapsed_us = t0.elapsed().as_micros() as u64;
                    let ev = WorkerEvent::ItemDone {
                        index: job.index,
                        ok,
                        elapsed_us,
                        device_removed: dev_removed,
                        error: err_text,
                    };
                    if let Ok(bytes) = serde_json::to_vec(&ev)
                        && let Ok(mut guard) = out_ref.lock()
                    {
                        let _ = write_frame(&mut *guard, &bytes);
                    }
                    if dev_removed {
                        break;
                    }
                }
            });
        }
    });

    let mut library_bytes = 0u64;
    if save_lib
        && !cancel.load(Ordering::Acquire)
        && let Some(ref out_path) = header.out_library_path
        && let Ok(entries) = stored_psos.into_inner()
        && !entries.is_empty()
        && let Ok(bytes) = ctx.serialize_pipeline_library(
            &entries,
            Path::new(out_path),
            ctx.vendor_id(),
            ctx.device_id(),
            ctx.driver_version(),
        )
    {
        library_bytes = bytes as u64;
    }

    send_event(&WorkerEvent::BatchDone {
        compiled: compiled.load(Ordering::Relaxed) as u32,
        failed: failed.load(Ordering::Relaxed) as u32,
        library_bytes,
        elapsed_ms: started.elapsed().as_millis() as u64,
    });
    0
}

pub fn run_isolated_batch<F>(
    spec: &WorkerLaunchSpec,
    jobs: &[WorkerPsoJob],
    ctrl: &PauseController,
    mut on_item: F,
) -> Result<WorkerRunReport, String>
where
    F: FnMut(&WorkerItemTiming, usize, usize),
{
    let total_started = Instant::now();
    if jobs.is_empty() {
        return Ok(WorkerRunReport {
            requested: 0,
            compiled: 0,
            failed: 0,
            cancelled: false,
            worker_restarts: 0,
            crash_culprits: Vec::new(),
            library_bytes: 0,
            elapsed_ms: 0,
            timings: Vec::new(),
            vendor_id: 0,
            device_id: 0,
            driver_version: String::new(),
        });
    }

    let staged = StagedBinaryGuard::prepare(
        &spec.worker_exe,
        &spec.stage_root,
        spec.stage_exe_name.as_deref(),
    )?;

    let mut completed_set: HashSet<u32> = HashSet::new();
    let mut timings: Vec<WorkerItemTiming> = Vec::with_capacity(jobs.len());
    let mut crash_culprits: Vec<u32> = Vec::new();
    let mut compiled = 0usize;
    let mut failed = 0usize;
    let mut worker_restarts = 0usize;
    let mut library_bytes = 0u64;
    let mut vendor_id = 0u32;
    let mut device_id = 0u32;
    let mut driver_version = String::new();
    let mut was_cancelled = false;

    loop {
        if ctrl.is_cancelled() {
            was_cancelled = true;
            break;
        }
        if !ctrl.wait_while_paused() {
            was_cancelled = true;
            break;
        }
        let remaining: Vec<&WorkerPsoJob> = jobs
            .iter()
            .filter(|j| !completed_set.contains(&j.index))
            .collect();
        if remaining.is_empty() {
            break;
        }
        if worker_restarts > spec.max_restarts {
            for rem in remaining {
                let t = WorkerItemTiming {
                    index: rem.index,
                    ok: false,
                    elapsed_us: 0,
                    error: Some("aborted after exceeding worker crash recovery limit".into()),
                };
                failed += 1;
                completed_set.insert(rem.index);
                on_item(&t, compiled, failed);
                timings.push(t);
            }
            break;
        }

        let attempt_threads = if worker_restarts == 0 {
            spec.threads.max(1)
        } else {
            1
        };
        let job_obj = JobObjectGuard::create()?;
        let mut child = Command::new(&staged.exe_path)
            .args(&spec.worker_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
            .spawn()
            .map_err(|e| format!("spawn worker {} failed: {e}", staged.exe_path.display()))?;
        job_obj.assign(&child)?;

        let mut child_stdin = child
            .stdin
            .take()
            .ok_or_else(|| "worker stdin unavailable".to_string())?;
        let child_stdout = child
            .stdout
            .take()
            .ok_or_else(|| "worker stdout unavailable".to_string())?;

        let header = WorkerBatchHeader {
            mode: spec.mode,
            threads: attempt_threads as u32,
            out_library_path: spec
                .out_library_path
                .as_ref()
                .map(|p| p.display().to_string()),
            job_count: remaining.len() as u32,
        };
        let header_bytes =
            serde_json::to_vec(&header).map_err(|e| format!("encode batch header failed: {e}"))?;
        let _ = write_frame(&mut child_stdin, &header_bytes);
        for job in &remaining {
            if write_frame(&mut child_stdin, &encode_job(job)).is_err() {
                break;
            }
        }

        let (ev_tx, ev_rx) = mpsc::channel::<Option<WorkerEvent>>();
        let reader_handle = std::thread::spawn(move || {
            let mut r = io::BufReader::new(child_stdout);
            while let Ok(Some(frame)) = read_frame(&mut r) {
                if let Ok(ev) = serde_json::from_slice::<WorkerEvent>(&frame) {
                    if ev_tx.send(Some(ev)).is_err() {
                        break;
                    }
                } else {
                    break;
                }
            }
            let _ = ev_tx.send(None);
        });

        let mut last_progress = Instant::now();
        let mut batch_done = false;
        let mut need_restart = false;
        let mut cancel_sent = false;
        let mut remote_paused = false;
        let mut hung = false;
        let mut fatal_msg: Option<String> = None;

        while !batch_done {
            if ctrl.is_cancelled() && !cancel_sent {
                cancel_sent = true;
                was_cancelled = true;
                let _ = child_stdin.write_all(&[CANCEL_BYTE]);
                let _ = child_stdin.flush();
            } else if !cancel_sent {
                let want_pause = ctrl.is_paused();
                if want_pause && !remote_paused {
                    remote_paused = true;
                    let _ = child_stdin.write_all(&[PAUSE_BYTE]);
                    let _ = child_stdin.flush();
                } else if !want_pause && remote_paused {
                    remote_paused = false;
                    last_progress = Instant::now();
                    let _ = child_stdin.write_all(&[RESUME_BYTE]);
                    let _ = child_stdin.flush();
                }
            }

            let wait_slice = Duration::from_millis(8).min(spec.per_item_timeout);
            match ev_rx.recv_timeout(wait_slice) {
                Ok(Some(WorkerEvent::Ready {
                    vendor_id: vid,
                    device_id: did,
                    driver_version: drv,
                })) => {
                    vendor_id = vid;
                    device_id = did;
                    driver_version = drv;
                    last_progress = Instant::now();
                }
                Ok(Some(WorkerEvent::ItemDone {
                    index,
                    ok,
                    elapsed_us,
                    device_removed,
                    error,
                })) => {
                    last_progress = Instant::now();
                    if completed_set.insert(index) {
                        if ok {
                            compiled += 1;
                        } else {
                            failed += 1;
                        }
                        let item = WorkerItemTiming {
                            index,
                            ok,
                            elapsed_us,
                            error: if error.is_empty() { None } else { Some(error) },
                        };
                        on_item(&item, compiled, failed);
                        timings.push(item);
                    }
                    if device_removed {
                        need_restart = true;
                        break;
                    }
                }
                Ok(Some(WorkerEvent::BatchDone {
                    library_bytes: lb, ..
                })) => {
                    library_bytes = lb;
                    batch_done = true;
                }
                Ok(Some(WorkerEvent::Fatal { message })) => {
                    fatal_msg = Some(message);
                    break;
                }
                Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if !was_cancelled {
                        need_restart = true;
                    }
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if remote_paused {
                        last_progress = Instant::now();
                        continue;
                    }
                    if was_cancelled && last_progress.elapsed() >= Duration::from_secs(2) {
                        break;
                    }
                    if !was_cancelled && last_progress.elapsed() >= spec.per_item_timeout {
                        hung = true;
                        need_restart = true;
                        break;
                    }
                }
            }
        }

        drop(child_stdin);
        if hung {
            let _ = child.kill();
            let _ = child.wait();
            drop(job_obj);
        } else {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if let Ok(Some(_)) = child.try_wait() {
                    break;
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            drop(job_obj);
        }
        let _ = reader_handle.join();

        if let Some(msg) = fatal_msg {
            return Err(msg);
        }
        if was_cancelled {
            break;
        }
        if need_restart {
            if let Some(culprit) = remaining.iter().find(|j| !completed_set.contains(&j.index))
                && (attempt_threads == 1 || remaining.len() == 1)
            {
                let reason = if hung {
                    "worker timed out during pipeline compilation (driver hang isolated)".into()
                } else {
                    "worker crashed during pipeline compilation (driver fault isolated)".into()
                };
                completed_set.insert(culprit.index);
                crash_culprits.push(culprit.index);
                failed += 1;
                let item = WorkerItemTiming {
                    index: culprit.index,
                    ok: false,
                    elapsed_us: 0,
                    error: Some(reason),
                };
                on_item(&item, compiled, failed);
                timings.push(item);
            }
            worker_restarts += 1;
            continue;
        }
        if batch_done {
            break;
        }
    }

    timings.sort_by_key(|t| t.index);
    Ok(WorkerRunReport {
        requested: jobs.len(),
        compiled,
        failed,
        cancelled: was_cancelled,
        worker_restarts,
        crash_culprits,
        library_bytes,
        elapsed_ms: total_started.elapsed().as_millis() as u64,
        timings,
        vendor_id,
        device_id,
        driver_version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pso_format::compute_pso_key;

    fn make_test_jobs(count: usize, seed: u64) -> Vec<WorkerPsoJob> {
        let rs = Dx12WarmContext::benchmark_root_signature_blob().unwrap();
        let (blobs, _) = Dx12WarmContext::compile_hlsl_corpus_with_seed(count, 4, seed).unwrap();
        blobs
            .into_iter()
            .enumerate()
            .map(|(i, cs)| WorkerPsoJob {
                index: i as u32,
                label: format!("cs_{i}"),
                record: RecordedPsoRecord {
                    key_hex: compute_pso_key(&rs, &cs, 0),
                    kind: RecordedPsoKind::Compute,
                    root_sig_blob: rs.clone(),
                    vs: Vec::new(),
                    ps: Vec::new(),
                    ds: Vec::new(),
                    hs: Vec::new(),
                    gs: Vec::new(),
                    cs,
                    graphics_state: None,
                    node_mask: 0,
                },
                fault: WorkerFaultInjection::None,
            })
            .collect()
    }

    #[test]
    fn job_binary_codec_round_trips_and_rejects_corrupt_input() {
        let jobs = make_test_jobs(1, 7);
        let encoded = encode_job(&jobs[0]);
        let decoded = decode_job(&encoded).expect("decode ok");
        assert_eq!(decoded.index, jobs[0].index);
        assert_eq!(decoded.label, jobs[0].label);
        assert_eq!(decoded.record, jobs[0].record);

        for bad in [&b""[..], &b"\x00\x01\x02"[..], &[0xFFu8; 32][..]] {
            assert!(decode_job(bad).is_none());
        }
    }
}
