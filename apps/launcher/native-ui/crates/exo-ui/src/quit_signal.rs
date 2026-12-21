pub const EVENT_PREFIX: &str = "Local\\ExoLauncher.Quit.";

pub fn event_name(pid: u32) -> String {
    format!("{EVENT_PREFIX}{pid}")
}

#[cfg(windows)]
pub fn listen(on_quit: impl FnOnce() + Send + 'static) -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
    use windows::core::HSTRING;

    let name = HSTRING::from(event_name(std::process::id()));
    let Ok(event) = (unsafe { CreateEventW(None, false, false, &name) }) else {
        return false;
    };
    let raw = event.0 as usize;
    let spawned = std::thread::Builder::new()
        .name("exo-quit-signal".into())
        .spawn(move || {
            let event = HANDLE(raw as *mut core::ffi::c_void);
            let signalled = unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0;
            unsafe {
                let _ = CloseHandle(event);
            }
            if signalled {
                on_quit();
            }
        });
    if spawned.is_err() {
        unsafe {
            let _ = CloseHandle(HANDLE(raw as *mut core::ffi::c_void));
        }
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_event_is_named_for_the_process_the_installer_closes() {
        assert_eq!(event_name(4242), "Local\\ExoLauncher.Quit.4242");
    }

    #[cfg(windows)]
    #[test]
    fn signalling_the_event_runs_the_quit_once() {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
        use windows::core::HSTRING;

        let (sent, received) = std::sync::mpsc::channel();
        assert!(listen(move || sent.send(()).unwrap()));
        let name = HSTRING::from(event_name(std::process::id()));
        let event =
            unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &name) }.expect("the listener's event");
        unsafe {
            SetEvent(event).expect("signal");
            let _ = CloseHandle(event);
        }
        received
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the quit ran");
        assert!(
            received
                .recv_timeout(std::time::Duration::from_millis(200))
                .is_err(),
            "one signal, one quit"
        );
    }
}
