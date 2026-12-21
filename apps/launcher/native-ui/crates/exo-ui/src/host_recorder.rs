use crate::shell;
use crate::state::{AppState, HostStatus, HostTestUpdates};
use exo_rpc::{RpcClient, WirePreference};
use rune::{App, AppSpec, Runtime};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};

const SENTINEL: &str = "test.sentinel";
const PATIENCE: Duration = Duration::from_secs(10);

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

pub(crate) struct RecordingHost {
    client: Arc<RpcClient>,
    app: App<AppState>,
    calls: Calls,
    seen: AtomicUsize,
    updates: HostTestUpdates,
}

impl RecordingHost {
    pub(crate) fn start() -> Self {
        Self::responding(|_, _| None)
    }

    pub(crate) fn responding(
        reply: impl FnMut(&str, &Value) -> Option<Result<Value, String>> + Send + 'static,
    ) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "exo-ui-recording-host-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let wide: Vec<u16> = OsStr::new(&format!(r"\\.\pipe\{name}"))
            .encode_wide()
            .chain(Some(0))
            .collect();
        let pipe = unsafe {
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
        assert_ne!(pipe, INVALID_HANDLE_VALUE, "create the recording pipe");
        let calls = Calls::default();
        let into = calls.clone();
        let pipe = pipe as usize;
        std::thread::spawn(move || record(pipe as HANDLE, &into, reply));
        let client =
            RpcClient::connect_with_preference(&name, PATIENCE, WirePreference::Json, |_| {})
                .expect("connect to the recording host");
        let app = App::new(AppSpec::new(
            "recording",
            (1280.0, 800.0),
            AppState::default,
            shell::view,
        ));
        Self {
            client,
            app,
            calls,
            seen: AtomicUsize::new(0),
            updates: HostTestUpdates::default(),
        }
    }

    pub(crate) fn attach(&self, s: &mut AppState) {
        s.rpc = Some(self.client.clone());
        s.handle = Some(self.app.handle());
        s.test_host_updates = Some(self.updates.clone());
        s.status = HostStatus::Connected;
        s.remote_cache_dir = None;
    }

    pub(crate) fn receive(&self, rt: &mut Runtime<AppState>) {
        let apply = self.take_replies();
        rt.update(|s, _| apply(s));
    }

    pub(crate) fn take_replies(&self) -> impl FnOnce(&mut AppState) + use<> {
        let until = Instant::now() + PATIENCE;
        loop {
            let updates = std::mem::take(&mut *self.updates.lock().expect("updates"));
            if !updates.is_empty() {
                return move |s: &mut AppState| {
                    for update in updates {
                        update(s);
                    }
                };
            }
            assert!(
                Instant::now() < until,
                "the host reply did not reach the shell"
            );
            std::thread::yield_now();
        }
    }

    pub(crate) fn sent(&self) -> Vec<(String, Value)> {
        let mark = format!("{}", self.seen.fetch_add(1, Ordering::Relaxed));
        self.client
            .call_raw(SENTINEL, &json!({ "mark": mark }), |_| {});
        let until = Instant::now() + PATIENCE;
        loop {
            {
                let mut calls = self.calls.lock().expect("calls");
                if let Some(at) = calls
                    .iter()
                    .position(|(method, params)| method == SENTINEL && params["mark"] == mark)
                {
                    let mut taken: Vec<_> = calls.drain(..=at).collect();
                    taken.pop();
                    return taken;
                }
            }
            assert!(Instant::now() < until, "the recording host stopped reading");
            std::thread::yield_now();
        }
    }
}

impl Drop for RecordingHost {
    fn drop(&mut self) {
        self.client.close();
    }
}

fn record(
    pipe: HANDLE,
    calls: &Calls,
    mut reply: impl FnMut(&str, &Value) -> Option<Result<Value, String>>,
) {
    unsafe {
        ConnectNamedPipe(pipe, null_mut());
    }
    let mut pending = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        let ok = unsafe {
            ReadFile(
                pipe,
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                &mut read,
                null_mut(),
            )
        };
        if ok == 0 || read == 0 {
            break;
        }
        pending.extend_from_slice(&chunk[..read as usize]);
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            let Ok(request) = serde_json::from_slice::<Value>(&line) else {
                continue;
            };
            if let Some(method) = request["method"].as_str() {
                calls
                    .lock()
                    .expect("calls")
                    .push((method.to_string(), request["params"].clone()));
                if let Some(reply) = reply(method, &request["params"]) {
                    let id = &request["id"];
                    let message = match reply {
                        Ok(result) => json!({"version": 1, "id": id, "ok": true, "result": result}),
                        Err(error) => json!({"version": 1, "id": id, "ok": false, "error": error}),
                    };
                    let line = format!("{message}\n");
                    unsafe {
                        WriteFile(
                            pipe,
                            line.as_ptr(),
                            line.len() as u32,
                            null_mut(),
                            null_mut(),
                        );
                    }
                }
            }
        }
    }
    unsafe {
        CloseHandle(pipe);
    }
}
