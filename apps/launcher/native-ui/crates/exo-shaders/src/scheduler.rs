use crate::policy::is_anti_cheat_process;
use crate::types::PauseReason;
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HMODULE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::core::{PCSTR, PCWSTR, PWSTR};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchedulerLimits {
    pub pause_gpu_temp_c: u32,
    pub abort_gpu_temp_c: u32,
    pub min_idle_secs: u64,
    pub pause_on_battery: bool,
    pub max_threads: usize,
}

impl Default for SchedulerLimits {
    fn default() -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let default_threads = cores.saturating_sub((cores / 4).max(1)).max(1);
        Self {
            pause_gpu_temp_c: 78,
            abort_gpu_temp_c: 80,
            min_idle_secs: 60,
            pause_on_battery: true,
            max_threads: default_threads,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SchedulerAction {
    Run,
    PauseUserActive,
    PauseGameRunning,
    PauseThermal,
    PauseBattery,
    AbortThermal,
}

impl SchedulerAction {
    pub const fn to_pause_reason(self) -> Option<PauseReason> {
        match self {
            Self::Run => None,
            Self::PauseUserActive => Some(PauseReason::UserActive),
            Self::PauseGameRunning => Some(PauseReason::GameRunning),
            Self::PauseThermal | Self::AbortThermal => Some(PauseReason::GpuThermal),
            Self::PauseBattery => Some(PauseReason::OnBattery),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TelemetrySample {
    pub idle_secs: u64,
    pub game_running: bool,
    pub gpu_temp_c: Option<u32>,
    pub on_battery: bool,
}

pub fn evaluate_scheduler(sample: TelemetrySample, limits: SchedulerLimits) -> SchedulerAction {
    if let Some(temp) = sample.gpu_temp_c {
        if temp >= limits.abort_gpu_temp_c {
            return SchedulerAction::AbortThermal;
        }
        if temp > limits.pause_gpu_temp_c {
            return SchedulerAction::PauseThermal;
        }
    }
    if sample.game_running {
        return SchedulerAction::PauseGameRunning;
    }
    if limits.pause_on_battery && sample.on_battery {
        return SchedulerAction::PauseBattery;
    }
    if limits.min_idle_secs > 0 && sample.idle_secs < limits.min_idle_secs {
        return SchedulerAction::PauseUserActive;
    }
    SchedulerAction::Run
}

pub fn system_idle_seconds() -> u64 {
    unsafe {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut info).as_bool() {
            let now = GetTickCount64();
            let last = info.dwTime as u64;
            let now32 = now & 0xFFFF_FFFF;
            let diff_ms = now32.wrapping_sub(last) & 0xFFFF_FFFF;
            diff_ms / 1000
        } else {
            0
        }
    }
}

pub fn is_on_battery() -> bool {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok() {
            status.ACLineStatus == 0
        } else {
            false
        }
    }
}

type NvmlInitFn = unsafe extern "C" fn() -> i32;
type NvmlGetHandleFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type NvmlGetTempFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;

struct NvmlTempProbe {
    _module: HMODULE,
    device: *mut c_void,
    get_temp: NvmlGetTempFn,
}

unsafe impl Send for NvmlTempProbe {}
unsafe impl Sync for NvmlTempProbe {}

static NVML_PROBE: OnceLock<Option<NvmlTempProbe>> = OnceLock::new();

fn init_nvml_probe() -> Option<NvmlTempProbe> {
    let mut wide: Vec<u16> = "nvml.dll".encode_utf16().collect();
    wide.push(0);
    let module =
        unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .ok()?;
    let init_ptr = unsafe { GetProcAddress(module, PCSTR(c"nvmlInit_v2".as_ptr().cast())) }?;
    let handle_ptr = unsafe {
        GetProcAddress(
            module,
            PCSTR(c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast()),
        )
    }?;
    let temp_ptr =
        unsafe { GetProcAddress(module, PCSTR(c"nvmlDeviceGetTemperature".as_ptr().cast())) }?;

    let init: NvmlInitFn = unsafe { std::mem::transmute(init_ptr) };
    let get_handle: NvmlGetHandleFn = unsafe { std::mem::transmute(handle_ptr) };
    let get_temp: NvmlGetTempFn = unsafe { std::mem::transmute(temp_ptr) };

    if unsafe { init() } != 0 {
        return None;
    }
    let mut device: *mut c_void = std::ptr::null_mut();
    if unsafe { get_handle(0, &mut device) } != 0 || device.is_null() {
        return None;
    }
    Some(NvmlTempProbe {
        _module: module,
        device,
        get_temp,
    })
}

pub fn query_gpu_temperature_c() -> Option<u32> {
    let probe = NVML_PROBE.get_or_init(init_nvml_probe).as_ref()?;
    let mut temp = 0u32;
    let rc = unsafe { (probe.get_temp)(probe.device, 0, &mut temp) };
    if rc == 0 && temp < 130 {
        Some(temp)
    } else {
        None
    }
}

pub fn detect_running_game(game_dirs: &[PathBuf]) -> Option<String> {
    if game_dirs.is_empty() {
        return None;
    }
    let normalized_dirs: Vec<String> = game_dirs
        .iter()
        .filter_map(|p| {
            let s = p.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
            let trimmed = s.trim_end_matches('\\');
            if trimmed.len() <= 3 {
                None
            } else {
                Some(format!("{trimmed}\\"))
            }
        })
        .collect();
    if normalized_dirs.is_empty() {
        return None;
    }
    let self_pid = std::process::id();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid > 4 && pid != self_pid {
                    let name_len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe_name = String::from_utf16_lossy(&entry.szExeFile[..name_len]);
                    if !is_anti_cheat_process(&exe_name)
                        && let Ok(proc_handle) =
                            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                    {
                        let mut buf = [0u16; 1024];
                        let mut len = buf.len() as u32;
                        let ok = QueryFullProcessImageNameW(
                            proc_handle,
                            PROCESS_NAME_FORMAT(0),
                            PWSTR(buf.as_mut_ptr()),
                            &mut len,
                        )
                        .is_ok();
                        let _ = CloseHandle(proc_handle);
                        if ok && len > 0 {
                            let full = String::from_utf16_lossy(&buf[..len as usize])
                                .replace('/', "\\")
                                .to_ascii_lowercase();
                            if normalized_dirs.iter().any(|dir| full.starts_with(dir)) {
                                found = Some(exe_name);
                                break;
                            }
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

pub fn sample_live_telemetry(game_dirs: &[PathBuf]) -> TelemetrySample {
    TelemetrySample {
        idle_secs: system_idle_seconds(),
        game_running: detect_running_game(game_dirs).is_some(),
        gpu_temp_c: query_gpu_temperature_c(),
        on_battery: is_on_battery(),
    }
}

#[derive(Debug, Default)]
struct PauseGateState {
    paused: bool,
    reason: Option<PauseReason>,
    cancelled: bool,
}

#[derive(Debug, Clone)]
pub struct PauseController {
    inner: Arc<(Mutex<PauseGateState>, Condvar)>,
    cancel_flag: Arc<AtomicBool>,
    paused_flag: Arc<AtomicBool>,
}

impl Default for PauseController {
    fn default() -> Self {
        Self::new()
    }
}

impl PauseController {
    pub fn new() -> Self {
        Self {
            inner: Arc::new((Mutex::new(PauseGateState::default()), Condvar::new())),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            paused_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel_flag)
    }

    pub fn reset(&self) {
        self.cancel_flag.store(false, Ordering::Release);
        self.paused_flag.store(false, Ordering::Release);
        if let Ok(mut g) = self.inner.0.lock() {
            g.paused = false;
            g.reason = None;
            g.cancelled = false;
            self.inner.1.notify_all();
        }
    }

    pub fn pause(&self, reason: PauseReason) {
        self.paused_flag.store(true, Ordering::Release);
        if let Ok(mut g) = self.inner.0.lock() {
            g.paused = true;
            g.reason = Some(reason);
            self.inner.1.notify_all();
        }
    }

    pub fn resume(&self) {
        self.paused_flag.store(false, Ordering::Release);
        if let Ok(mut g) = self.inner.0.lock() {
            g.paused = false;
            g.reason = None;
            self.inner.1.notify_all();
        }
    }

    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Release);
        self.paused_flag.store(false, Ordering::Release);
        if let Ok(mut g) = self.inner.0.lock() {
            g.cancelled = true;
            g.paused = false;
            self.inner.1.notify_all();
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused_flag.load(Ordering::Acquire)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel_flag.load(Ordering::Acquire)
    }

    pub fn pause_reason(&self) -> Option<PauseReason> {
        self.inner.0.lock().ok().and_then(|g| g.reason)
    }

    pub fn wait_while_paused(&self) -> bool {
        let Ok(mut g) = self.inner.0.lock() else {
            return false;
        };
        while g.paused && !g.cancelled {
            let Ok(next) = self.inner.1.wait(g) else {
                return false;
            };
            g = next;
        }
        !g.cancelled
    }
}

pub fn watch_cancel_signal<F>(
    cancel: Arc<AtomicBool>,
    stop_watcher: Arc<AtomicBool>,
    limits: SchedulerLimits,
    poll_interval: Duration,
    mut sample_fn: F,
) -> std::thread::JoinHandle<Option<SchedulerAction>>
where
    F: FnMut() -> TelemetrySample + Send + 'static,
{
    std::thread::spawn(move || {
        while !stop_watcher.load(Ordering::Acquire) {
            let action = evaluate_scheduler(sample_fn(), limits);
            if action != SchedulerAction::Run {
                cancel.store(true, Ordering::Release);
                return Some(action);
            }
            std::thread::sleep(poll_interval);
        }
        None
    })
}

pub fn measure_simulated_pause_latency_ms(limits: SchedulerLimits) -> f64 {
    let cancel = Arc::new(AtomicBool::new(false));
    let ready = Arc::new((Mutex::new(false), Condvar::new()));
    let state = Arc::new((Mutex::new(false), Condvar::new()));
    let ready_bg = Arc::clone(&ready);
    let state_bg = Arc::clone(&state);
    let cancel_bg = Arc::clone(&cancel);

    let handle = std::thread::spawn(move || {
        let (rlock, rcvar) = &*ready_bg;
        {
            let mut is_ready = rlock.lock().unwrap();
            *is_ready = true;
            rcvar.notify_one();
        }
        let (lock, cvar) = &*state_bg;
        let mut started = lock.lock().unwrap();
        while !*started {
            started = cvar.wait(started).unwrap();
        }
        let action = evaluate_scheduler(
            TelemetrySample {
                idle_secs: 120,
                game_running: true,
                gpu_temp_c: Some(62),
                on_battery: false,
            },
            limits,
        );
        if action != SchedulerAction::Run {
            cancel_bg.store(true, Ordering::Release);
        }
    });

    {
        let (rlock, rcvar) = &*ready;
        let mut is_ready = rlock.lock().unwrap();
        while !*is_ready {
            is_ready = rcvar.wait(is_ready).unwrap();
        }
    }

    let t0 = Instant::now();
    {
        let (lock, cvar) = &*state;
        let mut started = lock.lock().unwrap();
        *started = true;
        cvar.notify_one();
    }
    let _ = handle.join();
    assert!(cancel.load(Ordering::Acquire));
    t0.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_thermal_game_battery_and_idle_thresholds() {
        let limits = SchedulerLimits::default();
        assert_eq!(
            evaluate_scheduler(
                TelemetrySample {
                    idle_secs: 120,
                    game_running: false,
                    gpu_temp_c: Some(70),
                    on_battery: false,
                },
                limits
            ),
            SchedulerAction::Run
        );
        assert_eq!(
            evaluate_scheduler(
                TelemetrySample {
                    idle_secs: 120,
                    game_running: false,
                    gpu_temp_c: Some(79),
                    on_battery: false,
                },
                limits
            ),
            SchedulerAction::PauseThermal
        );
        assert_eq!(
            evaluate_scheduler(
                TelemetrySample {
                    idle_secs: 120,
                    game_running: false,
                    gpu_temp_c: Some(80),
                    on_battery: false,
                },
                limits
            ),
            SchedulerAction::AbortThermal
        );
        assert_eq!(
            evaluate_scheduler(
                TelemetrySample {
                    idle_secs: 120,
                    game_running: true,
                    gpu_temp_c: Some(65),
                    on_battery: false,
                },
                limits
            ),
            SchedulerAction::PauseGameRunning
        );
        assert_eq!(
            evaluate_scheduler(
                TelemetrySample {
                    idle_secs: 120,
                    game_running: false,
                    gpu_temp_c: Some(60),
                    on_battery: true,
                },
                limits
            ),
            SchedulerAction::PauseBattery
        );
        assert_eq!(
            evaluate_scheduler(
                TelemetrySample {
                    idle_secs: 5,
                    game_running: false,
                    gpu_temp_c: Some(60),
                    on_battery: false,
                },
                limits
            ),
            SchedulerAction::PauseUserActive
        );
    }

    #[test]
    fn simulated_pause_latency_and_watch_signal_are_under_50ms() {
        let latency = measure_simulated_pause_latency_ms(SchedulerLimits::default());
        assert!(
            latency < 50.0,
            "scheduler pause latency {latency:.2} ms exceeded 50 ms"
        );

        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let trigger = Arc::new(AtomicBool::new(false));
        let trig_clone = Arc::clone(&trigger);
        let h = watch_cancel_signal(
            Arc::clone(&cancel),
            Arc::clone(&stop),
            SchedulerLimits::default(),
            Duration::from_millis(5),
            move || TelemetrySample {
                idle_secs: if trig_clone.load(Ordering::Acquire) {
                    0
                } else {
                    120
                },
                game_running: false,
                gpu_temp_c: Some(55),
                on_battery: false,
            },
        );
        std::thread::sleep(Duration::from_millis(10));
        let t0 = Instant::now();
        trigger.store(true, Ordering::Release);
        let action = h.join().unwrap();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(action, Some(SchedulerAction::PauseUserActive));
        assert!(cancel.load(Ordering::Acquire));
        assert!(ms < 50.0, "live input pause took {ms:.2} ms");
    }

    #[test]
    fn pause_controller_unblocks_and_cancels_under_50ms() {
        let ctrl = PauseController::new();
        ctrl.pause(PauseReason::UserPaused);
        let c2 = ctrl.clone();
        let t = std::thread::spawn(move || c2.wait_while_paused());
        std::thread::sleep(Duration::from_millis(5));
        let t0 = Instant::now();
        ctrl.cancel();
        let continued = t.join().unwrap();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(!continued);
        assert!(ms < 50.0, "cancel took {ms:.2} ms");
    }
}
