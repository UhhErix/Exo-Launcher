//! Frames the window has actually presented, and the liveness nudge behind them.
//!
//! The RPC heartbeat runs on its own thread, so it stays alive while the render loop or swapchain is frozen. Counting
//! frames only inside `App::on_frame_drawn` (which `rune` runs after `submit_and_present_window` succeeds, and never on
//! skipped, occluded or lost-device frames) gives the host a signal that stalls whenever presentation stalls; recording
//! an unchanged surface or a completed hidden poll separately lets an idle window answer without drawing or inflating
//! `frames()`.
//!
//! A resting shown window answers a wake with its poll alone and asks for no frame (`RuntimeCore::app_wake`), so the
//! poll that changed nothing is its answer. A frame attempt that then fails to present (`FrameSkip::Timeout` or
//! `FrameSkip::Surface`) withdraws it and holds every later poll's answer until a frame presents.

use rune::Waker;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

static FRAMES: AtomicU64 = AtomicU64::new(0);
static LAST_INTERACTIVE_FRAME: AtomicU64 = AtomicU64::new(0);
const NO_REPLY: u8 = 0;
const UNCHANGED: u8 = 1;
const HIDDEN_POLL: u8 = 2;
const QUIET_POLL: u8 = 3;
static RESTING: AtomicU8 = AtomicU8::new(NO_REPLY);
/// A frame attempt failed to present since the last presented frame, so a poll can't vouch for what is on screen.
static PRESENT_FAILED: AtomicBool = AtomicBool::new(false);
static WAKER: OnceLock<Mutex<Option<Waker>>> = OnceLock::new();

/// Installs the runtime waker the heartbeat thread nudges. Called once, with the same waker the UI uses.
pub fn set_waker(waker: Waker) {
    let slot = WAKER.get_or_init(|| Mutex::new(None));
    if let Ok(mut slot) = slot.lock() {
        *slot = Some(waker);
    }
}

/// Records one presented frame (`FrameOutcome::Drawn`). Returns the new total count.
pub fn tick() -> u64 {
    RESTING.store(NO_REPLY, Ordering::Relaxed);
    PRESENT_FAILED.store(false, Ordering::Relaxed);
    FRAMES.fetch_add(1, Ordering::Relaxed) + 1
}

pub fn frames() -> u64 {
    FRAMES.load(Ordering::Relaxed)
}

/// Records that the UI thread answered a wake with `FrameOutcome::Unchanged` while an already-presented frame (`frames() > 0`)
/// remains intact on screen with a healthy GPU surface and nothing dirty waiting to draw.
pub fn note_resting_unchanged() {
    if FRAMES.load(Ordering::Relaxed) > 0 {
        PRESENT_FAILED.store(false, Ordering::Relaxed);
        RESTING.store(UNCHANGED, Ordering::Relaxed);
    }
}

/// Records a shown window's poll that changed nothing. Rune runs it alone for a resting window's wake and draws
/// nothing after it, so it answers for the frame already on screen unless a present has failed since that frame.
pub fn note_quiet_visible_poll() {
    if FRAMES.load(Ordering::Relaxed) > 0 && !PRESENT_FAILED.load(Ordering::Relaxed) {
        RESTING.store(QUIET_POLL, Ordering::Relaxed);
    }
}

/// Records a frame attempt that did not present (`FrameOutcome::Skipped`). A covered window can't draw, which says
/// nothing about presentation; any other reason withdraws the last poll's answer until a frame presents.
pub fn note_frame_skipped(covered: bool) {
    if !covered {
        PRESENT_FAILED.store(true, Ordering::Relaxed);
        RESTING.store(NO_REPLY, Ordering::Relaxed);
    }
}

/// Hidden and fully covered windows can answer a wake with just a poll, without encoding a frame.
pub fn note_hidden_poll() {
    RESTING.store(HIDDEN_POLL, Ordering::Relaxed);
}

/// Consume each reply once, even if visibility changed before the heartbeat read it.
pub fn take_resting(visible: bool) -> bool {
    let reply = RESTING.swap(NO_REPLY, Ordering::Relaxed);
    reply == UNCHANGED || reply == QUIET_POLL || (!visible && reply == HIDDEN_POLL)
}

/// Records that the frame at `frame` actually presented the post-bootstrap interactive shell (not the boot splash or
/// error gate).
pub fn mark_interactive_frame(frame: u64) {
    LAST_INTERACTIVE_FRAME.fetch_max(frame, Ordering::Relaxed);
}

/// Highest presented frame number at which the interactive shell itself was on screen (`0` until the first one lands).
pub fn last_interactive_frame() -> u64 {
    LAST_INTERACTIVE_FRAME.load(Ordering::Relaxed)
}

/// Asks the render loop to run a frame turn now. A frozen loop or stalled swapchain neither presents nor reports an
/// intact unchanged surface, which is what the host reads as a freeze.
pub fn nudge() {
    if let Some(slot) = WAKER.get()
        && let Ok(slot) = slot.lock()
        && let Some(ref waker) = *slot
    {
        waker();
    }
}

#[cfg(test)]
pub fn reset_for_tests() {
    FRAMES.store(0, Ordering::Relaxed);
    LAST_INTERACTIVE_FRAME.store(0, Ordering::Relaxed);
    RESTING.store(NO_REPLY, Ordering::Relaxed);
    PRESENT_FAILED.store(false, Ordering::Relaxed);
}

#[cfg(test)]
pub fn lock_for_tests() -> std::sync::MutexGuard<'static, ()> {
    static TEST_LOCK: Mutex<()> = Mutex::new(());
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    reset_for_tests();
    guard
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_presented_frame_is_counted_and_interactive_frames_are_tracked_separately() {
        let _guard = lock_for_tests();
        assert_eq!(frames(), 0);
        assert_eq!(last_interactive_frame(), 0);
        note_resting_unchanged();
        assert!(
            !take_resting(true),
            "a window with zero presented frames cannot be resting"
        );
        let splash = tick();
        assert_eq!(splash, 1);
        assert_eq!(last_interactive_frame(), 0);
        note_resting_unchanged();
        assert!(take_resting(true));
        assert!(!take_resting(true), "resting acknowledgement is one-shot");
        let shell = tick();
        mark_interactive_frame(shell);
        assert_eq!(frames(), 2);
        assert_eq!(last_interactive_frame(), 2);
    }

    #[test]
    fn nudge_wakes_the_installed_waker() {
        let hits = std::sync::Arc::new(AtomicU64::new(0));
        let seen = hits.clone();
        set_waker(std::sync::Arc::new(move || {
            seen.fetch_add(1, Ordering::Relaxed);
        }));
        nudge();
        assert!(hits.load(Ordering::Relaxed) >= 1);
    }

    #[test]
    fn a_resting_shown_window_answers_with_a_quiet_poll() {
        let _guard = lock_for_tests();
        note_quiet_visible_poll();
        assert!(!take_resting(true), "nothing presented yet");
        tick();
        note_quiet_visible_poll();
        assert!(
            take_resting(true),
            "the poll that changed nothing answers for the frame on screen"
        );
        assert!(!take_resting(true), "each poll answers once");
        note_quiet_visible_poll();
        assert!(
            take_resting(false),
            "the window hid after its poll; the poll still ran"
        );
    }

    #[test]
    fn a_failed_present_holds_quiet_polls_until_a_frame_presents() {
        let _guard = lock_for_tests();
        tick();
        note_quiet_visible_poll();
        note_frame_skipped(false);
        assert!(
            !take_resting(true),
            "the attempt after the poll did not present"
        );
        note_quiet_visible_poll();
        assert!(
            !take_resting(true),
            "a poll can't vouch for a screen that failed to present"
        );
        note_hidden_poll();
        assert!(
            !take_resting(true),
            "a hidden reply still can't cover a visible stall"
        );
        tick();
        note_quiet_visible_poll();
        assert!(take_resting(true), "a presented frame clears the failure");
    }

    #[test]
    fn a_window_that_starts_in_the_tray_answers_while_hidden() {
        let _guard = lock_for_tests();
        note_hidden_poll();
        assert!(
            take_resting(false),
            "a tray start has drawn nothing, and its poll still ran"
        );
        note_hidden_poll();
        assert!(
            !take_resting(true),
            "a hidden reply never answers for a shown window"
        );
    }

    #[test]
    fn a_covered_skip_keeps_the_answer_and_an_unchanged_frame_clears_a_failure() {
        let _guard = lock_for_tests();
        tick();
        note_quiet_visible_poll();
        note_frame_skipped(true);
        assert!(
            take_resting(true),
            "covered says nothing about presentation"
        );
        note_frame_skipped(false);
        note_resting_unchanged();
        assert!(
            take_resting(true),
            "Rune found the presented surface current"
        );
        note_quiet_visible_poll();
        assert!(take_resting(true));
    }
}
