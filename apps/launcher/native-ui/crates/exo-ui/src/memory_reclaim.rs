#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    const LOW_MEMORY_RESOURCE_NOTIFICATION: u32 = 0;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMemoryResourceNotification(notification_type: u32) -> *mut c_void;
        fn QueryMemoryResourceNotification(handle: *mut c_void, state: *mut i32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetProcessHeap() -> *mut c_void;
        fn HeapCompact(heap: *mut c_void, flags: u32) -> usize;
        fn GetCurrentProcess() -> *mut c_void;
        fn SetProcessWorkingSetSizeEx(
            process: *mut c_void,
            min_ws: usize,
            max_ws: usize,
            flags: u32,
        ) -> i32;
    }

    pub struct LowMemoryHandle(*mut c_void);

    impl LowMemoryHandle {
        pub fn new() -> Option<Self> {
            let h = unsafe { CreateMemoryResourceNotification(LOW_MEMORY_RESOURCE_NOTIFICATION) };
            if h.is_null() { None } else { Some(Self(h)) }
        }

        pub fn is_low_memory(&self) -> bool {
            let mut state: i32 = 0;
            let ok = unsafe { QueryMemoryResourceNotification(self.0, &mut state) };
            ok != 0 && state != 0
        }
    }

    impl Drop for LowMemoryHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    pub fn compact_heap() {
        unsafe {
            let heap = GetProcessHeap();
            if !heap.is_null() {
                let _ = HeapCompact(heap, 0);
            }
        }
    }

    pub fn reclaim_process_memory() -> bool {
        compact_heap();
        unsafe {
            let proc = GetCurrentProcess();
            SetProcessWorkingSetSizeEx(proc, usize::MAX, usize::MAX, 0) != 0
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct LowMemoryHandle;

    impl LowMemoryHandle {
        pub fn new() -> Option<Self> {
            None
        }

        pub fn is_low_memory(&self) -> bool {
            false
        }
    }

    pub fn reclaim_process_memory() -> bool {
        false
    }
}

const LOW_MEM_POLL_INTERVAL_SECS: f64 = 5.0;
const LOW_MEM_SWEEP_COOLDOWN_SECS: f64 = 30.0;

pub struct MemorySweep {
    low_mem_handle: Option<imp::LowMemoryHandle>,
    last_poll_secs: f64,
    last_sweep_secs: f64,
    sweep_count: u64,
}

impl Default for MemorySweep {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySweep {
    pub fn new() -> Self {
        Self {
            low_mem_handle: imp::LowMemoryHandle::new(),
            last_poll_secs: -LOW_MEM_POLL_INTERVAL_SECS,
            last_sweep_secs: -LOW_MEM_SWEEP_COOLDOWN_SECS,
            sweep_count: 0,
        }
    }

    pub fn should_sweep_low_memory(&mut self, now_secs: f64) -> bool {
        if !now_secs.is_finite() {
            return false;
        }
        if now_secs - self.last_poll_secs < LOW_MEM_POLL_INTERVAL_SECS {
            return false;
        }
        self.last_poll_secs = now_secs;
        let low = self
            .low_mem_handle
            .as_ref()
            .is_some_and(imp::LowMemoryHandle::is_low_memory);
        if !low {
            return false;
        }
        if now_secs - self.last_sweep_secs < LOW_MEM_SWEEP_COOLDOWN_SECS {
            return false;
        }
        self.last_sweep_secs = now_secs;
        self.sweep_count += 1;
        true
    }

    pub fn reclaim_process_memory(&mut self) -> bool {
        self.sweep_count += 1;
        imp::reclaim_process_memory()
    }

    #[cfg(test)]
    pub fn sweep_count(&self) -> u64 {
        self.sweep_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_sweep_reclaim_succeeds_and_tracks_count() {
        let mut sweep = MemorySweep::new();
        assert_eq!(sweep.sweep_count(), 0);
        let ok = sweep.reclaim_process_memory();
        #[cfg(windows)]
        assert!(
            ok,
            "SetProcessWorkingSetSizeEx trim should succeed on Windows"
        );
        let _ = ok;
        assert_eq!(sweep.sweep_count(), 1);
    }

    #[test]
    fn memory_sweep_poll_throttles_and_handles_non_finite_time() {
        let mut sweep = MemorySweep::new();
        assert!(!sweep.should_sweep_low_memory(f64::NAN));
        assert!(!sweep.should_sweep_low_memory(f64::INFINITY));
        let _ = sweep.should_sweep_low_memory(10.0);
        // Immediate second poll within 5s must be throttled
        assert!(!sweep.should_sweep_low_memory(11.0));
    }
}
