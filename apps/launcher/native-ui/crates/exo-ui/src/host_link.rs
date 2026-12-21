//! Keeping the window attached to its host process: the first connection, and every connection after a drop.
//!
//! The RPC client reports the end of an established pipe as `HostEvent::Disconnected`. That used to end the session on an
//! error screen telling the user to restart Exo, even though the host was still running and still accepting connections.
//! A drop now goes back through the same connect-and-bootstrap step, with a capped backoff (250 ms doubling to 5 s), for
//! as long as the host process lives; only when the host process has exited does the UI transition to the error screen.

use crate::state::AppState;
use exo_rpc::{
    HostEvent, METHOD_SHELL_BOOTSTRAP, RpcClient, RpcError, ShellBootstrap, WirePreference,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

#[cfg(all(test, windows))]
pub(crate) type TestUpdateFn = Box<dyn FnOnce(&mut AppState, &mut rune::Tx) -> bool + Send>;
#[cfg(all(test, windows))]
pub(crate) type TestUpdateQueue = Arc<std::sync::Mutex<Vec<TestUpdateFn>>>;

/// The first pause before a retry attempt, doubling up to `MAX_BACKOFF`.
pub(crate) const FIRST_BACKOFF: Duration = Duration::from_millis(250);
pub(crate) const MAX_BACKOFF: Duration = Duration::from_secs(5);
/// The reconnect budget for opening the pipe and negotiating the wire format.
pub(crate) const ATTEMPT_BUDGET: Duration = Duration::from_secs(6);
/// The first dial gets longer: at startup the host may not have opened its pipe yet.
pub(crate) const FIRST_BUDGET: Duration = Duration::from_secs(30);
/// The bootstrap answer is part of the attempt: a pipe that answers Hello and then never bootstraps is not a connection.
const BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(20);

/// UI update target used by `host_link` so production (`rune::AppHandle<AppState>`) and headless `Runtime<AppState>`
/// integration tests execute the exact same connect/reconnect thread and state transitions.
#[cfg(windows)]
pub(crate) trait HostUiSink: Clone + Send + Sync + 'static {
    fn update(&self, f: impl FnOnce(&mut AppState, &mut rune::Tx) + Send + 'static);
    fn update_if(&self, f: impl FnOnce(&mut AppState, &mut rune::Tx) -> bool + Send + 'static);
    fn app_handle(&self) -> rune::AppHandle<AppState>;
}

#[cfg(windows)]
impl HostUiSink for rune::AppHandle<AppState> {
    fn update(&self, f: impl FnOnce(&mut AppState, &mut rune::Tx) + Send + 'static) {
        rune::AppHandle::update(self, f);
    }

    fn update_if(&self, f: impl FnOnce(&mut AppState, &mut rune::Tx) -> bool + Send + 'static) {
        rune::AppHandle::update_if(self, f);
    }

    fn app_handle(&self) -> rune::AppHandle<AppState> {
        self.clone()
    }
}

/// Where the host listens and how the wire is negotiated.
#[derive(Clone)]
pub(crate) struct HostLink {
    pipe: String,
    preference: WirePreference,
    first_budget: Duration,
    attempt_budget: Duration,
    #[cfg(windows)]
    watch: Arc<HostProcessWatch>,
    #[cfg(all(test, windows))]
    before_adopt: Option<Arc<dyn Fn(u64) + Send + Sync>>,
}

/// A connection that answered Hello and bootstrapped the shell.
pub(crate) struct Attached {
    pub client: Arc<RpcClient>,
    pub boot: ShellBootstrap,
}

impl HostLink {
    pub(crate) fn new(pipe: impl Into<String>) -> Self {
        Self {
            pipe: pipe.into(),
            preference: WirePreference::from_env(),
            first_budget: FIRST_BUDGET,
            attempt_budget: ATTEMPT_BUDGET,
            #[cfg(windows)]
            watch: Arc::new(HostProcessWatch::parent()),
            #[cfg(all(test, windows))]
            before_adopt: None,
        }
    }

    /// Pins wire framing for deterministic named-pipe tests without mutating process env vars.
    #[cfg(test)]
    pub(crate) fn with_preference(mut self, preference: WirePreference) -> Self {
        self.preference = preference;
        self
    }

    /// Pins a specific host process ID for tests verifying reconnect while PID lives vs error on PID exit.
    #[cfg(all(test, windows))]
    pub(crate) fn with_host_pid(mut self, pid: u32) -> Self {
        self.watch = Arc::new(HostProcessWatch::for_pid(pid, false));
        self
    }

    /// Adjusts dial budgets in tests while exercising the production reconnect loop.
    #[cfg(all(test, windows))]
    pub(crate) fn with_budgets(mut self, first: Duration, attempt: Duration) -> Self {
        self.first_budget = first;
        self.attempt_budget = attempt;
        self
    }

    /// Replaces the watched host PID (e.g. when a test starts a new host process before clicking Try again).
    #[cfg(all(test, windows))]
    pub(crate) fn retarget_host_pid(&self, pid: u32) {
        self.watch.replace_pid(pid);
    }

    /// One attempt: open the pipe, then bootstrap the shell on it. The two belong together, because a connection that
    /// ends during the bootstrap is not one the window can use.
    pub(crate) fn connect_and_bootstrap(
        &self,
        budget: Duration,
        on_event: impl Fn(HostEvent) + Send + Sync + 'static,
    ) -> Result<Attached, String> {
        let client = RpcClient::connect_retrying(&self.pipe, budget, self.preference, on_event)
            .map_err(describe)?;
        crate::startup_timing::mark(crate::startup_timing::Mark::Connected);
        let boot = match client.call_blocking::<_, ShellBootstrap>(
            METHOD_SHELL_BOOTSTRAP,
            &serde_json::json!({}),
            BOOTSTRAP_TIMEOUT,
        ) {
            Ok(boot) => {
                crate::startup_timing::mark(crate::startup_timing::Mark::Bootstrapped);
                boot
            }
            Err(err) => {
                client.close();
                return Err(describe(err));
            }
        };
        if !boot.ok {
            client.close();
            return Err("Exo did not finish loading its library.".into());
        }
        Ok(Attached { client, boot })
    }
}

fn describe(err: RpcError) -> String {
    match err {
        RpcError::Timeout => "Exo is taking too long to answer.".into(),
        RpcError::Disconnected => "Exo closed the connection.".into(),
        RpcError::Io(e) => format!("Exo is not reachable ({e})."),
        other => other.to_string(),
    }
}

/// The connect thread: attach the window, wait on the connection it installed, and re-attach when it drops. A drop
/// only becomes an error screen when the host process has exited (or the initial startup budget expires), and pressing
/// "Try again" on that error screen wakes this thread for a fresh attempt.
#[cfg(windows)]
pub(crate) fn run(link: HostLink, handle: rune::AppHandle<AppState>) {
    run_with_sink(link, handle, None);
}

#[cfg(windows)]
pub(crate) fn run_with_sink<S: HostUiSink>(link: HostLink, sink: S, stop: Option<Arc<AtomicBool>>) {
    let is_stopped = || {
        stop.as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
    };
    let (retry_tx, retry_rx) = channel::<()>();
    sink.update(move |s, _| {
        s.reconnect_trigger = Some(retry_tx);
    });
    let tick = stop.is_some().then_some(Duration::from_millis(50));

    let mut generation = 0u64;
    let mut first = true;
    while !is_stopped() {
        let (dropped_tx, dropped_rx) = channel::<u64>();
        let mut connect = |budget| {
            generation += 1;
            let attempt = generation;
            let pending = PendingLibrary::default();
            link.connect_and_bootstrap(
                budget,
                dispatcher(&sink, dropped_tx.clone(), attempt, pending.clone()),
            )
            .map(|attached| (attached, attempt, pending))
        };
        let attached = if first {
            connect(link.first_budget)
        } else {
            let watch = Arc::clone(&link.watch);
            retrying_with_wait(
                || !is_stopped() && watch.is_alive(),
                |pause| !is_stopped() && watch.wait_alive(pause),
                || connect(link.attempt_budget),
            )
        };
        drop(dropped_tx);
        if is_stopped() {
            if let Ok((att, _, _)) = attached {
                att.client.close();
            }
            return;
        }
        let (Attached { client, mut boot }, active_gen, pending) = match attached {
            Ok(pair) => pair,
            Err(why) => {
                sink.update(move |s, _| s.host_unavailable(why));
                loop {
                    if is_stopped() {
                        return;
                    }
                    match wait_on(&retry_rx, tick) {
                        Ok(()) => break,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                while retry_rx.try_recv().is_ok() {}
                first = true;
                continue;
            }
        };
        #[cfg(test)]
        if let Some(before_adopt) = &link.before_adopt {
            before_adopt(active_gen);
        }
        crate::spawn_heartbeat(&client);
        let adopted = Arc::clone(&client);
        let adopt_handle = sink.app_handle();
        sink.update(move |s, _| {
            pending.merge_into(&mut boot.library);
            s.adopt_connection(adopted, boot, adopt_handle, active_gen);
        });
        while retry_rx.try_recv().is_ok() {}
        while !client.is_closed() {
            if is_stopped() {
                client.close();
                return;
            }
            match wait_on(&dropped_rx, tick) {
                Ok(number) if number == active_gen => break,
                Ok(_) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        first = false;
    }
}

#[cfg(windows)]
fn wait_on<T>(
    rx: &std::sync::mpsc::Receiver<T>,
    tick: Option<Duration>,
) -> Result<T, std::sync::mpsc::RecvTimeoutError> {
    match tick {
        Some(tick) => rx.recv_timeout(tick),
        None => rx
            .recv()
            .map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected),
    }
}

#[cfg(windows)]
#[derive(Clone, Default)]
struct PendingLibrary(Arc<std::sync::Mutex<Option<exo_rpc::LibraryPayload>>>);

#[cfg(windows)]
impl PendingLibrary {
    fn keep(&self, update: exo_rpc::LibraryPayload) {
        let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if pending.as_ref().is_none_or(|prior| {
            update.sequence > prior.sequence && update.account_revision >= prior.account_revision
        }) {
            *pending = Some(update);
        }
    }

    fn merge_into(&self, boot: &mut exo_rpc::LibraryPayload) {
        let pending = self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut update) = pending.filter(|lib| {
            lib.sequence > boot.sequence && lib.account_revision >= boot.account_revision
        }) {
            update.progress = update.progress.or_else(|| boot.progress.take());
            update.queued_game_ids = update
                .queued_game_ids
                .or_else(|| boot.queued_game_ids.take());
            update.paused_downloads = update
                .paused_downloads
                .or_else(|| boot.paused_downloads.take());
            *boot = update;
        }
    }
}

#[cfg(windows)]
fn dispatcher<S: HostUiSink>(
    sink: &S,
    dropped: Sender<u64>,
    attempt: u64,
    pending: PendingLibrary,
) -> impl Fn(HostEvent) + Send + Sync + 'static {
    let sink = sink.clone();
    move |ev: HostEvent| {
        let ended = matches!(ev, HostEvent::Disconnected(_));
        let activate = matches!(&ev, HostEvent::Raw { event, .. } if event == "app.open")
            .then(|| sink.app_handle());
        let pending = pending.clone();
        sink.update_if(move |s, tx| {
            if s.rpc_generation != attempt || s.rpc.is_none() {
                if s.rpc_generation < attempt
                    && let HostEvent::LibraryUpdated(update) = ev
                {
                    pending.keep(update);
                }
                return false;
            }
            if let Some(handle) = activate {
                handle.open();
            }
            s.apply_host_event_with_tx(ev, Some(tx))
        });
        if ended {
            let _ = dropped.send(attempt);
        }
    }
}

/// Runs `attempt` until it succeeds, pausing between failures with the reconnect backoff (250 ms, doubling to 5 s), for
/// as long as `host_alive` holds. Returns the last failure as soon as the host process exits.
pub(crate) fn retrying_with_wait<T>(
    mut host_alive: impl FnMut() -> bool,
    mut wait_alive: impl FnMut(Duration) -> bool,
    mut attempt: impl FnMut() -> Result<T, String>,
) -> Result<T, String> {
    let mut pause = FIRST_BACKOFF;
    loop {
        match attempt() {
            Ok(value) => return Ok(value),
            Err(why) => {
                if !host_alive() || !wait_alive(pause) || !host_alive() {
                    return Err(why);
                }
                pause = (pause * 2).min(MAX_BACKOFF);
            }
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn run(_link: HostLink, _handle: rune::AppHandle<AppState>) {}

/// Holds a kernel handle to the host process opened once at startup so PID reuse cannot fool liveness checks and
/// `WaitForSingleObject` wakes immediately when the host process exits during a backoff sleep.
#[cfg(windows)]
#[derive(Debug)]
struct HostProcessWatch {
    handle: std::sync::Mutex<Option<isize>>,
}

#[cfg(windows)]
impl HostProcessWatch {
    fn parent() -> Self {
        match parent_process_id() {
            Some(pid) => Self::for_pid(pid, true),
            None => Self {
                handle: std::sync::Mutex::new(None),
            },
        }
    }

    fn open_raw(pid: u32, check_older_than_self: bool) -> Option<isize> {
        use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
        use windows::Win32::System::Threading::{
            GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE,
        };

        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        let opened = unsafe { OpenProcess(access, false, pid) }.ok();
        opened.and_then(|h: HANDLE| {
            if check_older_than_self {
                let mut parent_create = FILETIME::default();
                let mut my_create = FILETIME::default();
                let mut unused1 = FILETIME::default();
                let mut unused2 = FILETIME::default();
                let mut unused3 = FILETIME::default();
                let ok_parent = unsafe {
                    GetProcessTimes(
                        h,
                        &mut parent_create,
                        &mut unused1,
                        &mut unused2,
                        &mut unused3,
                    )
                }
                .is_ok();
                let ok_self = unsafe {
                    GetProcessTimes(
                        GetCurrentProcess(),
                        &mut my_create,
                        &mut unused1,
                        &mut unused2,
                        &mut unused3,
                    )
                }
                .is_ok();
                if ok_parent && ok_self && filetime_u64(parent_create) > filetime_u64(my_create) {
                    let _ = unsafe { CloseHandle(h) };
                    return None;
                }
            }
            Some(h.0 as isize)
        })
    }

    fn for_pid(pid: u32, check_older_than_self: bool) -> Self {
        Self {
            handle: std::sync::Mutex::new(Self::open_raw(pid, check_older_than_self)),
        }
    }

    #[cfg(test)]
    fn replace_pid(&self, pid: u32) {
        let next = Self::open_raw(pid, false);
        let mut guard = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(old) = guard.take() {
            let _ = unsafe {
                windows::Win32::Foundation::CloseHandle(windows::Win32::Foundation::HANDLE(
                    old as *mut core::ffi::c_void,
                ))
            };
        }
        *guard = next;
    }

    fn is_alive(&self) -> bool {
        self.wait_alive(Duration::ZERO)
    }

    fn wait_alive(&self, pause: Duration) -> bool {
        use windows::Win32::Foundation::{HANDLE, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::WaitForSingleObject;

        let raw = *self.handle.lock().unwrap_or_else(|e| e.into_inner());
        let Some(raw) = raw else {
            return false;
        };
        let ms = pause.as_millis().min(u32::MAX as u128) as u32;
        unsafe { WaitForSingleObject(HANDLE(raw as *mut core::ffi::c_void), ms) == WAIT_TIMEOUT }
    }
}

#[cfg(windows)]
impl Drop for HostProcessWatch {
    fn drop(&mut self) {
        if let Some(raw) = self.handle.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = unsafe {
                windows::Win32::Foundation::CloseHandle(windows::Win32::Foundation::HANDLE(
                    raw as *mut core::ffi::c_void,
                ))
            };
        }
    }
}

#[cfg(windows)]
fn filetime_u64(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

#[cfg(windows)]
fn parent_process_id() -> Option<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            let me = std::process::id();
            loop {
                if entry.th32ProcessID == me {
                    found = Some(entry.th32ParentProcessID);
                    break;
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = windows::Win32::Foundation::CloseHandle(snapshot);
        found
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::boot::BootIntro;
    use crate::state::{HostStatus, Room};
    use exo_rpc::exo_wire::{
        self, FrameHeader, FrameKind, PayloadEncoding, WireReader, WireWriter,
    };
    use rune::{Env, Runtime};
    use serde_json::{Value, json};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::process::{Command, Stdio};
    use std::ptr::{null, null_mut};
    use std::sync::Mutex;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    #[derive(Clone)]
    struct TestUiSink {
        app_handle: rune::AppHandle<AppState>,
        queue: TestUpdateQueue,
        event_queued: Option<Sender<()>>,
    }

    impl TestUiSink {
        fn new(app_handle: rune::AppHandle<AppState>) -> Self {
            Self {
                app_handle,
                queue: Arc::new(Mutex::new(Vec::new())),
                event_queued: None,
            }
        }

        fn install(&self, state: &mut AppState) {
            state.test_updates = Some(Arc::clone(&self.queue));
        }

        fn drain(&self, rt: &mut Runtime<AppState>, now: f64) {
            let mut dirty = false;
            loop {
                let batch: Vec<TestUpdateFn> = {
                    let mut guard = self.queue.lock().unwrap();
                    if guard.is_empty() {
                        break;
                    }
                    guard.drain(..).collect()
                };
                for job in batch {
                    let mut tx = rune::Tx::default();
                    if job(&mut rt.state, &mut tx) {
                        dirty = true;
                    }
                }
            }
            if dirty {
                rt.invalidate();
            }
            rt.frame(now);
        }

        fn clear(&self) {
            self.queue.lock().unwrap().clear();
        }
    }

    impl HostUiSink for TestUiSink {
        fn update(&self, f: impl FnOnce(&mut AppState, &mut rune::Tx) + Send + 'static) {
            self.queue.lock().unwrap().push(Box::new(move |s, tx| {
                f(s, tx);
                true
            }));
        }

        fn update_if(&self, f: impl FnOnce(&mut AppState, &mut rune::Tx) -> bool + Send + 'static) {
            self.queue.lock().unwrap().push(Box::new(f));
            if let Some(event_queued) = &self.event_queued {
                let _ = event_queued.send(());
            }
        }

        fn app_handle(&self) -> rune::AppHandle<AppState> {
            self.app_handle.clone()
        }
    }

    fn unique_pipe(tag: &str) -> String {
        format!(
            "exo-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )
    }

    fn open_instance(pipe_name: &str) -> HANDLE {
        let full = format!(r"\\.\pipe\{pipe_name}");
        let wide: Vec<u16> = OsStr::new(&full).encode_wide().chain(Some(0)).collect();
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                64 * 1024,
                64 * 1024,
                0,
                null(),
            )
        };
        assert_ne!(handle, INVALID_HANDLE_VALUE, "create pipe instance");
        unsafe { ConnectNamedPipe(handle, null_mut()) };
        handle
    }

    fn read_request(handle: HANDLE) -> Option<Value> {
        loop {
            let mut line = Vec::new();
            let mut byte = [0u8; 1];
            loop {
                let mut read = 0u32;
                let ok = unsafe { ReadFile(handle, byte.as_mut_ptr(), 1, &mut read, null_mut()) };
                if ok == 0 || read == 0 {
                    return None;
                }
                if byte[0] == b'\n' {
                    break;
                }
                line.push(byte[0]);
            }
            let text = String::from_utf8(line).ok()?;
            if text.trim().is_empty() {
                continue;
            }
            return serde_json::from_str(&text).ok();
        }
    }

    fn write_reply(handle: HANDLE, id: &str, result: Value) {
        let body = json!({
            "id": id,
            "ok": true,
            "result": result,
        });
        let mut line = serde_json::to_vec(&body).unwrap();
        line.push(b'\n');
        let mut written = 0u32;
        unsafe {
            WriteFile(
                handle,
                line.as_ptr(),
                line.len() as u32,
                &mut written,
                null_mut(),
            )
        };
    }

    fn read_wire_frame(handle: HANDLE) -> Option<(FrameHeader, Vec<u8>)> {
        fn read_exact(handle: HANDLE, mut bytes: &mut [u8]) -> Option<()> {
            while !bytes.is_empty() {
                let mut read = 0;
                let ok = unsafe {
                    ReadFile(
                        handle,
                        bytes.as_mut_ptr(),
                        bytes.len() as u32,
                        &mut read,
                        null_mut(),
                    )
                };
                if ok == 0 || read == 0 {
                    return None;
                }
                bytes = &mut bytes[read as usize..];
            }
            Some(())
        }

        let mut header = [0; exo_wire::HEADER_LEN];
        read_exact(handle, &mut header)?;
        let header = FrameHeader::decode(&header).unwrap();
        let mut payload = vec![0; header.payload_len as usize];
        read_exact(handle, &mut payload)?;
        Some((header, payload))
    }

    fn write_wire(handle: HANDLE, bytes: &[u8]) {
        let mut written = 0;
        let ok = unsafe {
            WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                null_mut(),
            )
        };
        assert_ne!(ok, 0, "write pipe reply");
        assert_eq!(written as usize, bytes.len());
    }

    fn hello(handle: HANDLE) {
        let (header, _) = read_wire_frame(handle).expect("binary hello");
        assert_eq!(header.kind, FrameKind::Hello);
        write_wire(
            handle,
            &exo_wire::encode_hello_ack_frame(exo_wire::HelloAckPayload {
                negotiated_version: exo_wire::WIRE_VERSION,
                status: exo_wire::HELLO_STATUS_OK,
                flags: exo_wire::FLAG_USE_SCHEMA_IDS,
                max_frame_bytes: exo_wire::MAX_FRAME_BYTES as u32,
                host_schema_hash: exo_wire::SCHEMA_HASH,
            }),
        );
    }

    fn wire_method(header: FrameHeader, payload: &[u8]) -> &str {
        exo_wire::method_name(header.method_id).unwrap_or_else(|| {
            let name = WireReader::new(payload)
                .get_short_str()
                .unwrap_or("invalid");
            panic!("startup method missing from wire schema: {name}")
        })
    }

    fn reply_wire(handle: HANDLE, request: FrameHeader, result: Value) {
        let mut writer = WireWriter::with_capacity(1024);
        writer.reserve_header();
        writer.put_u8(PayloadEncoding::JsonUtf8 as u8);
        writer.put_raw(&serde_json::to_vec(&result).unwrap());
        write_wire(
            handle,
            writer.finalize_frame(FrameKind::ResponseOk, request.method_id, request.req_id),
        );
    }

    fn answer_host_method(
        method: &str,
        session: u32,
        launch_token: &str,
        offline_feed: bool,
    ) -> Value {
        match method {
            "shell.bootstrap" => json!({
                "ok": true,
                "settings": {
                    "onboardingComplete": true
                },
                "library": {
                    "games": [
                        { "id": "steam:10", "title": "Half-Life" },
                        { "id": "steam:400", "title": if session == 1 { "Portal" } else { "Portal (Reloaded)" } }
                    ],
                    "count": 2
                }
            }),
            "app.updateControlsProbe" => json!({
                "ok": true,
                "local": true,
                "state": "idle",
                "current": "0.1.0",
                "launchToken": launch_token,
            }),
            "app.checkUpdate" => {
                if offline_feed {
                    json!({
                        "ok": false,
                        "alreadyLatest": false,
                        "updateAvailable": false,
                        "current": "0.1.0",
                        "state": "idle",
                        "message": "Offline"
                    })
                } else {
                    json!({
                        "ok": true,
                        "alreadyLatest": true,
                        "updateAvailable": false,
                        "current": "0.1.0",
                        "latest": "0.1.0",
                        "state": "idle"
                    })
                }
            }
            "shell.startupHealthy" => json!({
                "ok": true,
                "bootstrapped": true,
                "framePresented": true,
                "updateControls": true,
            }),
            "friends.badge" => json!({ "count": 0 }),
            "shell.windowState" => json!({ "ok": true, "maximized": false }),
            "music.volume" => json!({ "level": 0.8, "muted": false }),
            _ => json!({ "ok": true }),
        }
    }

    fn wait_until(
        timeout: Duration,
        sink: &TestUiSink,
        rt: &mut Runtime<AppState>,
        now: &mut f64,
        mut pred: impl FnMut(&Runtime<AppState>) -> bool,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            *now += 0.016;
            sink.drain(rt, *now);
            if pred(rt) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        *now += 0.016;
        sink.drain(rt, *now);
        pred(rt)
    }

    #[test]
    fn only_the_newest_pre_adoption_library_reaches_the_first_frame() {
        let _rp_guard = crate::render_progress::lock_for_tests();
        let pipe = unique_pipe("pre-adopt-order");
        let server = {
            let pipe = pipe.clone();
            std::thread::spawn(move || {
                let h = open_instance(&pipe);
                hello(h);
                let (request, body) = read_wire_frame(h).expect("bootstrap");
                assert_eq!(wire_method(request, &body), "shell.bootstrap");
                let mut boot = answer_host_method("shell.bootstrap", 1, "tok-s1", false);
                boot["library"]["sequence"] = json!(10);
                boot["library"]["progress"] =
                    json!({"gameId":"gog:1","phase":"install","isActive":true});
                reply_wire(h, request, boot);
                for sequence in [11, 13, 12] {
                    let game = format!("steam:{sequence}");
                    let update = json!({"sequence":sequence,"games":[{"id":game,"title":game,"store":"steam"}],
                        "recent":[game], "queuedGameIds":[game]});
                    let mut writer = WireWriter::with_capacity(512);
                    writer.reserve_header();
                    writer.put_u8(PayloadEncoding::JsonUtf8 as u8);
                    writer.put_raw(&serde_json::to_vec(&update).unwrap());
                    write_wire(
                        h,
                        writer.finalize_frame(
                            FrameKind::Event,
                            exo_wire::EVENT_ID_LIBRARY_UPDATED,
                            0,
                        ),
                    );
                }
                while let Some((header, body)) = read_wire_frame(h) {
                    let method = wire_method(header, &body);
                    reply_wire(h, header, answer_host_method(method, 1, "tok-s1", false));
                }
                unsafe { CloseHandle(h) };
            })
        };
        let app = rune::App::new(rune::AppSpec::new(
            "Initial library",
            (1280.0, 800.0),
            AppState::for_host_pipe,
            crate::shell::view,
        ));
        let mut sink = TestUiSink::new(app.handle());
        let (tx, rx) = channel();
        sink.event_queued = Some(tx);
        let rx = Mutex::new(rx);
        let mut link = HostLink::new(pipe)
            .with_preference(WirePreference::Binary)
            .with_host_pid(std::process::id());
        link.before_adopt = Some(Arc::new(move |_| {
            for _ in 0..3 {
                rx.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .expect("library event");
            }
        }));
        let mut state = AppState::for_host_pipe();
        state.boot.intro = BootIntro::Done;
        sink.install(&mut state);
        let mut rt = Runtime::new(
            state,
            crate::shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        let stop = Arc::new(AtomicBool::new(false));
        let connector = {
            let sink = sink.clone();
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || run_with_sink(link, sink, Some(stop)))
        };
        let connected = wait_until(Duration::from_secs(10), &sink, &mut rt, &mut 0.0, |rt| {
            rt.state.rpc_generation == 1 && rt.state.status == HostStatus::Connected
        });
        stop.store(true, Ordering::Release);
        if let Some(client) = rt.state.rpc.take() {
            client.close();
        }
        sink.clear();
        connector.join().expect("connector");
        server.join().expect("server");
        assert!(connected);
        assert_eq!(rt.state.games.len(), 1);
        assert_eq!(rt.state.games[0].id, "steam:13");
        assert_eq!(rt.state.selected_game_id.as_deref(), Some("steam:13"));
        assert_eq!(rt.state.recent_ids, ["steam:13"]);
        assert_eq!(
            rt.state.install_queue.as_ref().unwrap().queued_game_ids,
            ["steam:13"]
        );
        assert!(rt.state.install_progress.is_some());
    }

    #[test]
    fn pipe_closed_after_bootstrap_reply_before_adoption_reconnects() {
        let _rp_guard = crate::render_progress::lock_for_tests();
        let pipe = unique_pipe("pre-adopt-drop");
        let server = {
            let pipe = pipe.clone();
            std::thread::spawn(move || {
                let h1 = open_instance(&pipe);
                hello(h1);
                let (request, body) = read_wire_frame(h1).expect("first bootstrap");
                assert_eq!(wire_method(request, &body), "shell.bootstrap");
                reply_wire(
                    h1,
                    request,
                    answer_host_method("shell.bootstrap", 1, "tok-s1", false),
                );
                unsafe {
                    FlushFileBuffers(h1);
                    DisconnectNamedPipe(h1);
                    CloseHandle(h1);
                }

                let h2 = open_instance(&pipe);
                hello(h2);
                let (request, body) = read_wire_frame(h2).expect("second bootstrap");
                assert_eq!(wire_method(request, &body), "shell.bootstrap");
                reply_wire(
                    h2,
                    request,
                    answer_host_method("shell.bootstrap", 2, "tok-s2", false),
                );
                while let Some((request, body)) = read_wire_frame(h2) {
                    let method = wire_method(request, &body);
                    reply_wire(h2, request, answer_host_method(method, 2, "tok-s2", false));
                }
                unsafe { CloseHandle(h2) };
            })
        };

        let app = rune::App::new(rune::AppSpec::new(
            "Exo Bootstrap Drop Test",
            (1280.0, 800.0),
            AppState::for_host_pipe,
            crate::shell::view,
        ));
        let mut sink = TestUiSink::new(app.handle());
        let (event_queued, event_dispatched) = channel();
        sink.event_queued = Some(event_queued);
        let event_dispatched = Mutex::new(event_dispatched);
        let mut link = HostLink::new(pipe)
            .with_preference(WirePreference::Binary)
            .with_host_pid(std::process::id());
        link.before_adopt = Some(Arc::new(move |generation| {
            if generation == 1 {
                event_dispatched
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .expect("disconnect must be dispatched while the first adoption is blocked");
            }
        }));
        let mut state = AppState::for_host_pipe();
        state.boot.intro = BootIntro::Done;
        sink.install(&mut state);
        let mut rt = Runtime::new(
            state,
            crate::shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(crate::poll_state);
        let stop = Arc::new(AtomicBool::new(false));
        let connector = {
            let sink = sink.clone();
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || run_with_sink(link, sink, Some(stop)))
        };

        let mut now = 0.0;
        assert!(
            wait_until(Duration::from_secs(10), &sink, &mut rt, &mut now, |rt| {
                rt.state.rpc_generation == 2
                    && rt.state.status == HostStatus::Connected
                    && !rt.state.reconnecting
                    && rt.state.boot.launch_token.as_deref() == Some("tok-s2")
            }),
            "a drop dispatched before adoption must lead to a usable second session"
        );
        assert!(rt.find("nav-settings-dot").is_none());

        stop.store(true, Ordering::Release);
        rt.state.rpc.take().unwrap().close();
        sink.clear();
        connector.join().expect("connector");
        server.join().expect("server");
    }

    #[test]
    fn a_seven_second_reconnect_bootstrap_keeps_the_existing_view_and_restores_the_controls() {
        let _rp_guard = crate::render_progress::lock_for_tests();
        let pipe = unique_pipe("established-drop");
        let drop_first = Arc::new(AtomicBool::new(false));
        let allow_second = Arc::new(AtomicBool::new(false));
        let stop_second = Arc::new(AtomicBool::new(false));
        let methods_s1 = Arc::new(Mutex::new(Vec::<String>::new()));
        let methods_s2 = Arc::new(Mutex::new(Vec::<String>::new()));

        let server = {
            let pipe = pipe.clone();
            let drop_first = Arc::clone(&drop_first);
            let allow_second = Arc::clone(&allow_second);
            let stop_second = Arc::clone(&stop_second);
            let methods_s1 = Arc::clone(&methods_s1);
            let methods_s2 = Arc::clone(&methods_s2);
            std::thread::spawn(move || {
                let h1 = open_instance(&pipe);
                hello(h1);
                while !drop_first.load(Ordering::Acquire) {
                    let Some((req, body)) = read_wire_frame(h1) else {
                        break;
                    };
                    let method = wire_method(req, &body);
                    methods_s1.lock().unwrap().push(method.to_string());
                    reply_wire(h1, req, answer_host_method(method, 1, "tok-s1", false));
                }
                unsafe {
                    DisconnectNamedPipe(h1);
                    CloseHandle(h1);
                }

                while !allow_second.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(10));
                }

                let h2 = open_instance(&pipe);
                hello(h2);
                while !stop_second.load(Ordering::Acquire) {
                    let Some((req, body)) = read_wire_frame(h2) else {
                        break;
                    };
                    let method = wire_method(req, &body);
                    methods_s2.lock().unwrap().push(method.to_string());
                    if method == "shell.bootstrap" {
                        std::thread::sleep(Duration::from_secs(7));
                    }
                    reply_wire(h2, req, answer_host_method(method, 2, "tok-s2", false));
                }
                unsafe {
                    DisconnectNamedPipe(h2);
                    CloseHandle(h2);
                }
            })
        };

        let app = rune::App::new(rune::AppSpec::new(
            "Exo Reconnect Test",
            (1280.0, 800.0),
            crate::state::AppState::for_host_pipe,
            crate::shell::view,
        ));
        let sink = TestUiSink::new(app.handle());
        let mut init = crate::state::AppState::for_host_pipe();
        sink.install(&mut init);
        let mut rt = Runtime::new(
            init,
            crate::shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(crate::poll_state);

        let stop_link = Arc::new(AtomicBool::new(false));
        let link = HostLink::new(pipe)
            .with_preference(WirePreference::Binary)
            .with_host_pid(std::process::id());
        let link_thread = {
            let sink = sink.clone();
            let stop_link = Arc::clone(&stop_link);
            std::thread::spawn(move || run_with_sink(link, sink, Some(stop_link)))
        };

        let mut now = 0.0;
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                rt.state.status == HostStatus::Connected && rt.state.boot.update_controls_ok
            }),
            "initial connection must bootstrap and complete local updateControlsProbe"
        );
        assert_eq!(rt.state.games.len(), 2);

        rt.state.switch_room_without_history(Room::Music, None);
        rt.state.selected_game_id = Some("steam:400".into());
        rt.invalidate();
        now += 0.016;
        rt.frame(now);
        crate::count_drawn_frame(&rt);
        assert_eq!(rt.state.room, Room::Music);
        assert!(rt.find("nav-settings-dot").is_none());

        // Drop the established pipe while holding the second server instance back briefly so we observe the
        // non-blocking "Reconnecting…" state rendered over the live shell.
        drop_first.store(true, Ordering::Release);
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                rt.state.reconnecting
            }),
            "UI must enter reconnecting state on HostEvent::Disconnected"
        );
        assert_eq!(rt.state.status, HostStatus::Connected);
        assert!(rt.state.reconnecting);
        assert!(
            rt.find("nav-settings-dot").is_some(),
            "non-blocking Reconnecting… line must render while reconnecting"
        );
        assert!(
            rt.find("boot-error-gate").is_none(),
            "error gate must not cover the shell while the host PID is alive"
        );

        // Open the second server pipe instance on the same pipe name (matching NamedPipeHostTransport.AcceptLoopAsync).
        allow_second.store(true, Ordering::Release);
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                !rt.state.reconnecting
                    && rt.state.status == HostStatus::Connected
                    && rt.state.boot.update_controls_ok
                    && rt
                        .state
                        .games
                        .iter()
                        .any(|g| g.title == "Portal (Reloaded)")
            }),
            "real host_link thread must reconnect, re-bootstrap, and re-verify local update controls"
        );

        assert_eq!(
            rt.state.room,
            Room::Music,
            "current room must be restored after re-bootstrap"
        );
        assert_eq!(
            rt.state.selected_game_id.as_deref(),
            Some("steam:400"),
            "selected game must be preserved across re-bootstrap"
        );
        assert!(
            rt.find("nav-settings-dot").is_none(),
            "Reconnecting… status line must disappear once reconnected"
        );
        assert!(
            rt.find("boot-splash").is_none() && rt.find("boot-error-gate").is_none(),
            "restored view must not be covered by boot splash or error gate after reconnect"
        );

        let seen1 = methods_s1.lock().unwrap().clone();
        let seen2 = methods_s2.lock().unwrap().clone();
        assert_eq!(
            rt.state.rpc_generation, 2,
            "the first reconnect attempt must complete"
        );
        assert_eq!(
            seen2
                .iter()
                .filter(|m| m.as_str() == "shell.bootstrap")
                .count(),
            1
        );
        assert!(
            seen1.iter().any(|m| m == "app.pendingOpen")
                && seen1.iter().any(|m| m == "shell.painted"),
            "first bootstrap runs one-time startup calls ({seen1:?})"
        );
        assert!(
            seen2.iter().any(|m| m == "app.pendingOpen")
                && !seen2.iter().any(|m| m == "shell.painted"),
            "reconnect asks for an open held while the pipe was down and never replays the first paint ({seen2:?})"
        );
        assert!(
            seen2.iter().any(|m| m == "shell.bootstrap")
                && seen2.iter().any(|m| m == "app.updateControlsProbe"),
            "reconnect must re-bootstrap and complete local update-controls interaction ({seen2:?})"
        );

        // Verify an explicit interactive update-controls action works on the reconnected client.
        let checks_before = methods_s2
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m.as_str() == "app.checkUpdate")
            .count();
        rt.state.open_settings();
        rt.state.pc.settings_section = crate::settings_state::SettingsSection::About;
        rt.invalidate();
        assert!(
            wait_until(Duration::from_secs(3), &sink, &mut rt, &mut now, |rt| {
                rt.find("set-check-upd").is_some()
            }),
            "check button must render after reconnect"
        );
        rt.click("set-check-upd");
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |_| {
                methods_s2
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|m| m.as_str() == "app.checkUpdate")
                    .count()
                    > checks_before
            }),
            "manual update-controls check must round-trip over the reconnected pipe"
        );

        stop_link.store(true, Ordering::Release);
        stop_second.store(true, Ordering::Release);
        if let Some(rpc) = rt.state.rpc.take() {
            rpc.close();
        }
        sink.clear();
        link_thread.join().expect("host_link thread");
        server.join().expect("server thread");
    }

    #[test]
    fn host_process_exit_stops_reconnecting_shows_error_screen_and_try_again_works() {
        let _rp_guard = crate::render_progress::lock_for_tests();
        let pipe = unique_pipe("host-exit");
        let drop_first = Arc::new(AtomicBool::new(false));
        let allow_revived = Arc::new(AtomicBool::new(false));
        let stop_revived = Arc::new(AtomicBool::new(false));

        let server = {
            let pipe = pipe.clone();
            let drop_first = Arc::clone(&drop_first);
            let allow_revived = Arc::clone(&allow_revived);
            let stop_revived = Arc::clone(&stop_revived);
            std::thread::spawn(move || {
                let h1 = open_instance(&pipe);
                while !drop_first.load(Ordering::Acquire) {
                    let Some(req) = read_request(h1) else { break };
                    let id = req.get("id").and_then(|v| v.as_str()).unwrap_or("0");
                    let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
                    write_reply(h1, id, answer_host_method(method, 1, "tok-1", false));
                }
                unsafe {
                    DisconnectNamedPipe(h1);
                    CloseHandle(h1);
                }

                while !allow_revived.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                let h2 = open_instance(&pipe);
                while !stop_revived.load(Ordering::Acquire) {
                    let Some(req) = read_request(h2) else { break };
                    let id = req.get("id").and_then(|v| v.as_str()).unwrap_or("0");
                    let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
                    write_reply(h2, id, answer_host_method(method, 2, "tok-2", false));
                }
                unsafe {
                    DisconnectNamedPipe(h2);
                    CloseHandle(h2);
                }
            })
        };

        let mut fake_host_proc = Command::new("ping.exe")
            .args(["-n", "15", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn fake host process");
        let fake_pid = fake_host_proc.id();

        let app = rune::App::new(rune::AppSpec::new(
            "Exo Host Exit Test",
            (1280.0, 800.0),
            crate::state::AppState::for_host_pipe,
            crate::shell::view,
        ));
        let sink = TestUiSink::new(app.handle());
        let mut init = crate::state::AppState::for_host_pipe();
        sink.install(&mut init);
        let mut rt = Runtime::new(
            init,
            crate::shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(crate::poll_state);

        let stop_link = Arc::new(AtomicBool::new(false));
        let link = HostLink::new(pipe)
            .with_preference(WirePreference::Json)
            .with_host_pid(fake_pid)
            .with_budgets(Duration::from_secs(8), Duration::from_millis(250));
        let link_for_retarget = link.clone();
        let link_thread = {
            let sink = sink.clone();
            let stop_link = Arc::clone(&stop_link);
            std::thread::spawn(move || run_with_sink(link, sink, Some(stop_link)))
        };

        let mut now = 0.0;
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                rt.state.status == HostStatus::Connected
            }),
            "initial connect while host PID is alive"
        );

        // Drop the pipe while the host PID is still alive: UI shows Reconnecting…, not the error screen.
        drop_first.store(true, Ordering::Release);
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                rt.state.reconnecting
            }),
            "pipe drop while host PID lives must show Reconnecting…"
        );
        assert!(rt.find("nav-settings-dot").is_some());
        assert!(rt.find("boot-error-gate").is_none());

        // Let at least one backoff cycle run while alive, then terminate the host process: WaitForSingleObject wakes
        // immediately and transitions the real UI to the error gate with actionable controls.
        std::thread::sleep(Duration::from_millis(320));
        let kill_started = Instant::now();
        let _ = fake_host_proc.kill();
        let _ = fake_host_proc.wait();

        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                matches!(rt.state.status, HostStatus::Error(_))
            }),
            "host PID exit must transition UI from Reconnecting… to HostStatus::Error"
        );
        assert!(
            kill_started.elapsed() < Duration::from_secs(4),
            "WaitForSingleObject must wake immediately on host PID exit"
        );
        assert!(!rt.state.reconnecting);
        assert!(rt.find("boot-error-gate").is_some());
        assert!(rt.find("boot-retry").is_some());
        assert!(rt.find("boot-open-logs").is_some());
        assert!(rt.find("boot-copy-logs").is_some());
        assert!(rt.find("nav-settings-dot").is_none());

        // Bring a host back and press the real "Try again" button on the error screen.
        link_for_retarget.retarget_host_pid(std::process::id());
        allow_revived.store(true, Ordering::Release);
        rt.click("boot-retry");
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                rt.state.status == HostStatus::Connected && !rt.state.reconnecting
            }),
            "pressing Try again must wake host_link and recover to HostStatus::Connected"
        );
        assert!(rt.find("boot-error-gate").is_none());

        stop_link.store(true, Ordering::Release);
        stop_revived.store(true, Ordering::Release);
        if let Some(rpc) = rt.state.rpc.take() {
            rpc.close();
        }
        sink.clear();
        link_thread.join().expect("host_link thread");
        server.join().expect("server thread");
    }

    #[tear_pbt::test(runs = 24)]
    fn the_retry_pauses_between_attempts_and_stops_with_the_host() {
        use tear_pbt::prelude::*;
        property(r#gen::u8_range(1..=12), |_, stop| {
            let attempts = std::cell::Cell::new(0);
            let mut pauses = Vec::new();
            let failure = retrying_with_wait::<()>(
                || attempts.get() < stop,
                |pause| {
                    pauses.push(pause.as_millis());
                    true
                },
                || {
                    attempts.set(attempts.get() + 1);
                    Err(attempts.get().to_string())
                },
            );
            assert_eq!(failure, Err(stop.to_string()), "last failure");
            assert_eq!(attempts.get(), stop, "no retry after host exit");
            let expected = [
                250, 500, 1000, 2000, 4000, 5000, 5000, 5000, 5000, 5000, 5000,
            ];
            assert_eq!(pauses, expected[..usize::from(stop - 1)], "capped backoff");
        })
        .check();
    }

    #[test]
    fn startup_healthy_requires_bootstrap_presented_interactive_frame_and_probe_reply() {
        let _rp_guard = crate::render_progress::lock_for_tests();
        let pipe = unique_pipe("health-gates");
        let probe_arrived_s1 = Arc::new(AtomicBool::new(false));
        let release_probe_s1 = Arc::new(AtomicBool::new(false));
        let drop_on_healthy_s1 = Arc::new(AtomicBool::new(true));
        let dropped_s1_on_healthy = Arc::new(AtomicBool::new(false));
        let healthy_tokens = Arc::new(Mutex::new(Vec::<String>::new()));
        let stop_server = Arc::new(AtomicBool::new(false));

        let server = {
            let pipe = pipe.clone();
            let probe_arrived_s1 = Arc::clone(&probe_arrived_s1);
            let release_probe_s1 = Arc::clone(&release_probe_s1);
            let drop_on_healthy_s1 = Arc::clone(&drop_on_healthy_s1);
            let dropped_s1_on_healthy = Arc::clone(&dropped_s1_on_healthy);
            let healthy_tokens = Arc::clone(&healthy_tokens);
            let stop_server = Arc::clone(&stop_server);
            std::thread::spawn(move || {
                for session in 1..=2u32 {
                    let h = open_instance(&pipe);
                    let token = format!("launch-token-{session}");
                    while !stop_server.load(Ordering::Acquire) {
                        let Some(req) = read_request(h) else { break };
                        let id = req.get("id").and_then(|v| v.as_str()).unwrap_or("0");
                        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
                        if session == 1 && method == "app.updateControlsProbe" {
                            probe_arrived_s1.store(true, Ordering::Release);
                            while !release_probe_s1.load(Ordering::Acquire)
                                && !stop_server.load(Ordering::Acquire)
                            {
                                std::thread::sleep(Duration::from_millis(10));
                            }
                        }
                        if method == "shell.startupHealthy" {
                            if drop_on_healthy_s1.swap(false, Ordering::AcqRel) {
                                dropped_s1_on_healthy.store(true, Ordering::Release);
                                break;
                            }
                            let echoed = req
                                .get("params")
                                .and_then(|p| p.get("launchToken"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            healthy_tokens.lock().unwrap().push(echoed);
                        }
                        write_reply(h, id, answer_host_method(method, session, &token, true));
                    }
                    unsafe {
                        DisconnectNamedPipe(h);
                        CloseHandle(h);
                    }
                    if stop_server.load(Ordering::Acquire) {
                        break;
                    }
                }
            })
        };

        let app = rune::App::new(rune::AppSpec::new(
            "Exo Health Gate Test",
            (1280.0, 800.0),
            crate::state::AppState::for_host_pipe,
            crate::shell::view,
        ));
        let sink = TestUiSink::new(app.handle());
        let mut init = crate::state::AppState::for_host_pipe();
        init.boot.intro = BootIntro::Waiting(0);
        sink.install(&mut init);

        let mut rt = Runtime::new(
            init,
            crate::shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(crate::poll_state);

        // Present a pre-bootstrap splash frame.
        let mut now = 0.0;
        rt.frame(now);
        crate::count_drawn_frame(&rt);
        assert_eq!(crate::render_progress::frames(), 1);
        assert_eq!(crate::render_progress::last_interactive_frame(), 0);

        let stop_link = Arc::new(AtomicBool::new(false));
        let link = HostLink::new(pipe)
            .with_preference(WirePreference::Json)
            .with_host_pid(std::process::id())
            .with_budgets(Duration::from_secs(10), Duration::from_secs(3));
        let link_thread = {
            let sink = sink.clone();
            let stop_link = Arc::clone(&stop_link);
            std::thread::spawn(move || run_with_sink(link, sink, Some(stop_link)))
        };

        // Wait until session 1 bootstrap is adopted and app.updateControlsProbe has reached the offline host (which holds its reply).
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                rt.state.status == HostStatus::Connected && probe_arrived_s1.load(Ordering::Acquire)
            }),
            "session 1 bootstrap applied and probe request held by host"
        );

        // Gate 1: BootIntro still owns the window — presenting frames while boot gate is active must NOT count as interactive shell.
        rt.state.boot.intro = BootIntro::Playing { start: now };
        rt.invalidate();
        now += 0.016;
        sink.drain(&mut rt, now);
        crate::count_drawn_frame(&rt);
        assert_eq!(crate::render_progress::last_interactive_frame(), 0);
        assert!(!rt.state.startup_healthy_ready());
        assert!(healthy_tokens.lock().unwrap().is_empty());

        // Gate 2: Release boot intro and present a real post-bootstrap interactive shell frame while probe reply is still held.
        rt.state.boot.intro = BootIntro::Done;
        rt.invalidate();
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                !rt.state.should_show_boot_gate()
            }),
            "offline checkUpdate settled so boot gate released"
        );
        now += 0.016;
        rt.frame(now);
        crate::count_drawn_frame(&rt);
        assert!(
            crate::render_progress::last_interactive_frame()
                > rt.state.boot.bootstrapped_frames.unwrap_or(u64::MAX),
            "post-bootstrap interactive shell frame presented"
        );
        std::thread::sleep(Duration::from_millis(60));
        now += 0.016;
        sink.drain(&mut rt, now);
        assert!(
            !rt.state.boot.update_controls_ok,
            "probe reply is still held by the host"
        );
        assert!(
            healthy_tokens.lock().unwrap().is_empty() && !rt.state.boot.healthy_sent,
            "held probe reply must block shell.startupHealthy"
        );

        // Gate 3: Release the probe reply, then drop the pipe right when shell.startupHealthy arrives so the final ack never completes.
        release_probe_s1.store(true, Ordering::Release);
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |_| {
                dropped_s1_on_healthy.load(Ordering::Acquire)
            }),
            "real async probe reply unlocked shell.startupHealthy, which the host dropped before acknowledging"
        );
        assert!(
            healthy_tokens.lock().unwrap().is_empty(),
            "dropped final acknowledgement must produce zero certified receipts"
        );
        assert!(!rt.state.boot.healthy_sent);

        // Session 2: real host_link reconnects on the second pipe instance; once an interactive frame is presented after
        // the new bootstrap and the new probe reply lands, poll_state automatically sends shell.startupHealthy once.
        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                !rt.state.reconnecting
                    && rt.state.status == HostStatus::Connected
                    && rt.state.boot.launch_token.as_deref() == Some("launch-token-2")
            }),
            "session 2 reconnected and received launch-token-2"
        );
        now += 0.016;
        rt.frame(now);
        crate::count_drawn_frame(&rt);

        assert!(
            wait_until(Duration::from_secs(15), &sink, &mut rt, &mut now, |rt| {
                rt.state.boot.healthy_sent
            }),
            "session 2 automatically certified startup health after interactive frame + probe reply"
        );

        // Extra frames must never send a duplicate receipt acknowledgement.
        for _ in 0..3 {
            now += 0.016;
            sink.drain(&mut rt, now);
            crate::count_drawn_frame(&rt);
        }
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(
            healthy_tokens.lock().unwrap().clone(),
            vec!["launch-token-2".to_string()],
            "exactly one certified startupHealthy acknowledgement sent"
        );

        stop_link.store(true, Ordering::Release);
        stop_server.store(true, Ordering::Release);
        if let Some(rpc) = rt.state.rpc.take() {
            rpc.close();
        }
        sink.clear();
        link_thread.join().expect("host_link thread");
        server.join().expect("server thread");
    }
}
