//! One start's timeline, from the process's creation to the first usable frame. The first usable frame logs it to the
//! host once as a PERF line, so a slow start can be read from the app log without a profiler.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static MAIN: OnceLock<Instant> = OnceLock::new();
static SPAWN_TO_MAIN_US: AtomicU64 = AtomicU64::new(UNSET);
static MARKS: [AtomicU64; 4] = [const { AtomicU64::new(UNSET) }; 4];
const UNSET: u64 = u64::MAX;

/// A step of the start, each kept the first time it happens.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Mark {
    Connected = 0,
    Bootstrapped = 1,
    Window = 2,
    FirstFrame = 3,
}

/// The process's `main` began: the clock every mark is measured on.
pub(crate) fn start() {
    MAIN.get_or_init(Instant::now);
    #[cfg(windows)]
    if let Some(us) = since_process_creation_us() {
        SPAWN_TO_MAIN_US.store(us, Ordering::Relaxed);
    }
}

pub(crate) fn mark(mark: Mark) {
    let Some(main) = MAIN.get() else { return };
    let us = main.elapsed().as_micros() as u64;
    let _ = MARKS[mark as usize].compare_exchange(UNSET, us, Ordering::Relaxed, Ordering::Relaxed);
}

/// The PERF line for a start whose first usable frame was just drawn; once per process.
pub(crate) fn interactive_line() -> Option<String> {
    static SENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let main = MAIN.get()?;
    if SENT.swap(true, Ordering::Relaxed) {
        return None;
    }
    let interactive = main.elapsed().as_micros() as u64;
    let line = format_line(
        SPAWN_TO_MAIN_US.load(Ordering::Relaxed),
        std::array::from_fn(|i| MARKS[i].load(Ordering::Relaxed)),
        interactive,
    );
    Some(format!("{line}{}", rune_steps(*main)))
}

/// Rune's own launch marks (event loop, window, GPU, fonts, first frame) and notes, on the same clock.
fn rune_steps(main: Instant) -> String {
    let mut steps: Vec<String> = rune::marks::marks()
        .into_iter()
        .map(|(name, at)| {
            let ms = at
                .checked_duration_since(main)
                .map_or(-(main.duration_since(at).as_secs_f64() * 1000.0), |d| {
                    d.as_secs_f64() * 1000.0
                });
            format!("{name}={ms:.1}")
        })
        .collect();
    steps.extend(
        rune::marks::notes()
            .into_iter()
            .map(|(key, value)| format!("{key}={value}")),
    );
    if steps.is_empty() {
        String::new()
    } else {
        format!(" rune {}", steps.join(";"))
    }
}

fn format_line(spawn_to_main: u64, marks: [u64; 4], interactive: u64) -> String {
    let ms = |us: u64| {
        if us == UNSET {
            "-".to_string()
        } else {
            format!("{:.1}", us as f64 / 1000.0)
        }
    };
    format!(
        "PERF ui-start spawnToMainMs={} connectedMs={} bootstrappedMs={} windowMs={} firstFrameMs={} interactiveMs={}",
        ms(spawn_to_main),
        ms(marks[Mark::Connected as usize]),
        ms(marks[Mark::Bootstrapped as usize]),
        ms(marks[Mark::Window as usize]),
        ms(marks[Mark::FirstFrame as usize]),
        ms(interactive),
    )
}

/// How long ago Windows created this process (the loader and runtime start before `main`).
#[cfg(windows)]
fn since_process_creation_us() -> Option<u64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut made, mut left, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut made,
            &mut left,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    let now = unsafe { GetSystemTimePreciseAsFileTime() };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    ticks(now)
        .checked_sub(ticks(made))
        .map(|hundred_ns| hundred_ns / 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_every_step_and_marks_the_missing_ones() {
        let line = format_line(12_345, [80_000, 310_500, UNSET, 600_000], 850_250);
        assert_eq!(
            line,
            "PERF ui-start spawnToMainMs=12.3 connectedMs=80.0 bootstrappedMs=310.5 windowMs=- firstFrameMs=600.0 interactiveMs=850.2"
        );
    }

    #[test]
    fn a_step_keeps_its_first_time() {
        start();
        mark(Mark::Window);
        let first = MARKS[Mark::Window as usize].load(Ordering::Relaxed);
        assert_ne!(first, UNSET);
        std::thread::sleep(std::time::Duration::from_millis(2));
        mark(Mark::Window);
        assert_eq!(MARKS[Mark::Window as usize].load(Ordering::Relaxed), first);
    }
}
