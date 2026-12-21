use crate::state::{AppState, HostStatus};
#[allow(unused_imports)]
use exo_kit::PixelsExt;
use exo_kit::intro::{INTRO_WAKE, IntroCue, IntroPhase};
use exo_kit::{
    BG, CARD_PAD_LG, CONTROL_GAP, FG, MOTION_FLIGHT, MOTION_SHEET, RADIUS_RAISED, SPACE_8,
    SPACE_12, SPACE_24, exo_app_icon, fg_secondary, floating_panel, primary_button, quiet_button,
    reduced_fade_transition, scaled, type_body, type_detail, type_title,
};
use rune::{El, Pixels, SpringPair, SurfaceFit, Transition, col, el, row, text};
use serde_json::{Value, json};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub type BootIntro = IntroPhase;

#[derive(Debug, Clone, Default)]
pub struct BootState {
    pub painted_sent: bool,
    pub intro: BootIntro,
    intro_wake: Option<f64>,
    /// When the library behind the intro was first ready to show.
    pub intro_ready_since: Option<f64>,
    /// A key or click asked to get past the intro.
    pub intro_skip: bool,
    /// The intro breathed while the library loaded, so the light keeps breathing through the push.
    pub intro_held: bool,
    /// The room that panicked while building and why. Set from the render path, so a room that
    /// fails every build shows its card instead of panicking again on every frame.
    pub room_crash: std::cell::RefCell<Option<(String, String)>>,
    /// The host answered the local update-controls probe (state and current version, no network).
    pub update_controls_ok: bool,
    /// Per-launch token returned by `app.updateControlsProbe`, echoed back in `shell.startupHealthy` so only a UI
    /// session bound to this host launch can certify startup health.
    pub launch_token: Option<String>,
    /// A `shell.startupHealthy` request is currently in flight on the active pipe.
    pub healthy_in_flight: bool,
    /// The host confirmed this start is usable; latched once `shell.startupHealthy` succeeds.
    pub healthy_sent: bool,
    /// The presented-frame count when the shell bootstrap landed. Frames presented before it (or while the boot gate
    /// still owns the window) were the splash, so a usable start requires an interactive shell frame presented after it.
    pub bootstrapped_frames: Option<u64>,
}

impl AppState {
    pub fn copy_error_logs(&mut self, error: String, area: String) {
        #[cfg(windows)]
        self.call_host_async(
            "app.logsFor",
            json!({ "error": error, "area": area }),
            |s, res: Result<Value, String>| {
                let ok = res
                    .as_ref()
                    .ok()
                    .and_then(|v| v.get("ok").and_then(|b| b.as_bool()))
                    .unwrap_or(false);
                if ok {
                    s.answers
                        .stage("boot-copy-logs", exo_kit::Answer::done("Copied"));
                } else {
                    s.answers.stage(
                        "boot-copy-logs",
                        exo_kit::Answer::failed(
                            "Couldn't copy",
                            "Couldn’t copy logs. Try again, or open the logs.",
                        ),
                    );
                }
            },
        );
    }

    pub fn retry_boot_bootstrap(&mut self) {
        self.status = HostStatus::Connecting;
        self.boot.room_crash.take();
        self.answers.clear("boot-copy-logs");
        #[cfg(windows)]
        if self.rpc.is_none() || self.handle.is_none() {
            if let Some(ref trigger) = self.reconnect_trigger
                && trigger.send(()).is_ok()
            {
                return;
            }
            self.status = HostStatus::Error("Host connection is unavailable.".into());
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            exo_rpc::METHOD_SHELL_BOOTSTRAP,
            json!({}),
            |s, res: Result<exo_rpc::ShellBootstrap, String>| match res {
                Ok(boot) => {
                    s.boot.update_controls_ok = false;
                    s.boot.launch_token = None;
                    s.boot.healthy_in_flight = false;
                    s.boot.bootstrapped_frames = Some(crate::render_progress::frames());
                    s.apply_bootstrap(boot);
                    s.status = HostStatus::Connected;
                }
                Err(why) => {
                    s.status = HostStatus::Error(why);
                }
            },
        );
    }

    pub fn notify_shell_painted_once(&mut self) {
        if self.boot.painted_sent || self.status != HostStatus::Connected {
            return;
        }
        self.boot.painted_sent = true;
        #[cfg(windows)]
        self.call_host_async("shell.painted", json!({}), |_, _: Result<Value, String>| {});
    }

    /// True when a frame rendered right now is the post-bootstrap interactive shell itself (connected, not covered by
    /// the boot splash or error gate, and bootstrapped).
    pub fn is_presenting_interactive_shell(&self) -> bool {
        self.status == HostStatus::Connected
            && !self.should_show_boot_gate()
            && self.boot.bootstrapped_frames.is_some()
    }

    /// The interactive shell has actually been presented on screen: the bootstrap answered, the boot gate let go, and
    /// at least one interactive shell frame (`interactive_frame`) was presented after the bootstrap landed.
    pub fn interactive_shell_presented_with(&self, interactive_frame: u64) -> bool {
        self.is_presenting_interactive_shell()
            && self
                .boot
                .bootstrapped_frames
                .is_some_and(|at| interactive_frame > at)
    }

    /// A usable start, with the interactive presented-frame count passed in so the rule is testable without a GPU
    /// window: the interactive shell has been presented and the local update-controls probe succeeded.
    pub fn startup_healthy_ready_with(&self, interactive_frame: u64) -> bool {
        self.boot.update_controls_ok && self.interactive_shell_presented_with(interactive_frame)
    }

    pub fn startup_healthy_ready(&self) -> bool {
        self.startup_healthy_ready_with(crate::render_progress::last_interactive_frame())
    }

    /// Sends the launch-bound `shell.startupHealthy` acknowledgement once all three client-side gates hold: bootstrap
    /// applied, post-bootstrap interactive frame presented, and valid local update-controls reply received.
    pub fn notify_startup_healthy_once(&mut self) {
        if self.boot.healthy_sent || self.boot.healthy_in_flight || !self.startup_healthy_ready() {
            return;
        }
        #[cfg(windows)]
        {
            if self.rpc.is_none() || self.handle.is_none() {
                return;
            }
            self.boot.healthy_in_flight = true;
            let payload = json!({
                "launchToken": self.boot.launch_token,
                "frames": crate::render_progress::frames(),
                "interactiveFrame": crate::render_progress::last_interactive_frame(),
                "bootstrappedFrames": self.boot.bootstrapped_frames,
            });
            self.call_host_async(
                exo_rpc::METHOD_SHELL_STARTUP_HEALTHY,
                payload,
                |s, res: Result<Value, String>| {
                    s.boot.healthy_in_flight = false;
                    let certified = res
                        .ok()
                        .and_then(|v| v.get("ok").and_then(|b| b.as_bool()))
                        .unwrap_or(false);
                    if certified {
                        s.boot.healthy_sent = true;
                    }
                },
            );
        }
        #[cfg(not(windows))]
        {
            self.boot.healthy_sent = true;
        }
    }

    pub fn should_show_boot_gate(&self) -> bool {
        matches!(self.status, HostStatus::Connecting | HostStatus::Error(_))
            || self.whats_new.holds_boot()
            || self.boot.intro != BootIntro::Done
    }

    pub fn tick_boot_intro(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        if self.boot.intro == BootIntro::Done {
            return false;
        }
        if matches!(self.status, HostStatus::Error(_)) {
            exo_kit::sync_motion_wake(tx, INTRO_WAKE, &mut self.boot.intro_wake, None);
            // The error card and its retry are what matter now.
            self.boot.intro = BootIntro::Done;
            crate::intro::release();
            return true;
        }
        let ready = self.status == HostStatus::Connected
            && !self.whats_new.holds_boot()
            && self.boot.bootstrapped_frames.is_some();
        self.boot.intro_ready_since = ready.then(|| self.boot.intro_ready_since.unwrap_or(now));
        let cue = IntroCue {
            now,
            ready_since: self.boot.intro_ready_since,
            visible: tx.window_visible(),
            reduced: self.effective_reduce_motion(),
            skip: self.boot.intro_skip,
        };
        if cue.reduced {
            tx.settle_keep_scroll();
        }
        let (next, wake) = self.boot.intro.step(cue);
        exo_kit::sync_motion_wake(tx, INTRO_WAKE, &mut self.boot.intro_wake, wake);
        self.boot.intro_held |= matches!(next, BootIntro::Holding { .. });
        let changed = next != self.boot.intro;
        self.boot.intro = next;
        if changed && next == BootIntro::Done {
            crate::intro::release();
        }
        changed
    }
}

pub fn intro_suppressed() -> bool {
    let rehearsal = std::env::vars_os().any(|(key, value)| {
        let key = key.to_string_lossy();
        key.starts_with("EXO_BENCH_")
            || (key.starts_with("EXO_") && key.contains("PROOF"))
            || (key == "EXO_SKIP_INTRO" && value == "1")
    });
    let headless = std::env::args().any(|a| {
        matches!(
            a.split('=').next(),
            Some("--snap" | "--tree" | "--script" | "--headless")
        )
    });
    rehearsal || headless
}

pub fn boot_splash_if_needed(s: &AppState, window: (f32, f32)) -> Option<El> {
    if !s.should_show_boot_gate() {
        return None;
    }
    if let Some(intro) = crate::intro::overlay(s, window) {
        return Some(intro);
    }
    if let HostStatus::Error(ref err) = s.status {
        let err_copy = err.clone();
        let card = floating_panel("boot-error-card", scaled(448.0))
            .role("alert")
            .label("Settings could not be loaded")
            .radius(RADIUS_RAISED)
            .px(CARD_PAD_LG)
            .py(CARD_PAD_LG)
            .child(
                col()
                    .w_full()
                    .items_center()
                    .gap(SPACE_12)
                    .child(
                        text("Settings could not be loaded")
                            .font(type_title())
                            .color(FG),
                    )
                    .child(
                        text(err.clone())
                            .font(type_detail())
                            .color(exo_kit::glass::floating_ink(fg_secondary()))
                            .wrap(),
                    )
                    .child(
                        row()
                            .mt(SPACE_12)
                            .gap(CONTROL_GAP)
                            .center_y()
                            .child(
                                exo_kit::Btn::floating_primary("boot-retry", "Try again")
                                    .on_press(|s: &mut AppState| s.retry_boot_bootstrap()),
                            )
                            .child(
                                quiet_button("boot-open-logs", "Open logs", None, false)
                                    .on_press(|s: &mut AppState| s.open_app_logs()),
                            )
                            .child(
                                exo_kit::Btn::quiet("boot-copy-logs", "Copy logs")
                                    .answer(s.answers.get("boot-copy-logs"))
                                    .on_press(move |s: &mut AppState| {
                                        s.copy_error_logs(err_copy.clone(), "Boot".into());
                                    }),
                            ),
                    ),
            );
        return Some(
            col()
                .key("boot-error-gate")
                .w_full()
                .h_full()
                .fill(BG)
                .center()
                .px(SPACE_24)
                .child(card),
        );
    }

    if !matches!(s.status, HostStatus::Error(_)) {
        let aria = if s.whats_new.holds_boot() {
            "Checking for updates"
        } else {
            "Preparing library and game tools"
        };
        let (root_t, mark_t) = if s.effective_reduce_motion() {
            (reduced_fade_transition(), reduced_fade_transition())
        } else {
            (
                Transition::asymmetric(Transition::none(), Transition::opacity())
                    .springs(SpringPair::new(MOTION_FLIGHT, MOTION_FLIGHT)),
                Transition::asymmetric(
                    Transition::offset(0.0, 8.0)
                        .combined(Transition::scale(0.94))
                        .combined(Transition::opacity()),
                    Transition::offset(0.0, -6.0)
                        .combined(Transition::scale(0.86))
                        .combined(Transition::opacity()),
                )
                .springs(SpringPair::new(MOTION_SHEET, MOTION_FLIGHT)),
            )
        };
        let splash = col()
            .key("boot-splash")
            .role("status")
            .label(aria)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(BG)
            .center()
            .transition(root_t)
            .hit();
        if matches!(s.boot.intro, BootIntro::Waiting(_)) {
            return Some(splash);
        }
        return Some(
            splash.child(
                el().key("boot-splash-mark")
                    .transition(mark_t)
                    .child(splash_icon(128.0)),
            ),
        );
    }
    None
}

fn splash_icon(size: f32) -> El {
    thread_local! {
        static ICON: Option<Pixels> = Pixels::from_png(crate::EXO_APP_LOGO_PNG).ok();
    }
    ICON.with(|icon| match icon {
        Some(pixels) => el().size(size, size).pixels_fit(pixels, SurfaceFit::Fill),
        None => exo_app_icon(size),
    })
}

pub fn render_room_guarded(s: &AppState, label: &str, build: impl FnOnce() -> El) -> El {
    let crashed = s
        .boot
        .room_crash
        .borrow()
        .as_ref()
        .filter(|(crashed, _)| crashed == label)
        .map(|(_, msg)| msg.clone());
    if let Some(msg) = crashed {
        return error_boundary_card(s, label, &msg);
    }
    match catch_unwind(AssertUnwindSafe(build)) {
        Ok(view) => view,
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "an error".into());
            *s.boot.room_crash.borrow_mut() = Some((label.to_owned(), msg.clone()));
            error_boundary_card(s, label, &msg)
        }
    }
}

pub fn error_boundary_card(s: &AppState, label: &str, message: &str) -> El {
    let body = if label == "Exo" {
        "Exo hit an error. Try again, or open the logs to see what happened.".to_string()
    } else {
        format!("{label} hit an error. The rest of Exo is still running.")
    };
    let err_for_copy = format!("{label} stopped: {message}");
    let area = label.to_string();

    col()
        .key(format!("error-boundary-{label}"))
        .role("alert")
        .label("This part of Exo stopped")
        .w_full()
        .h_full()
        .center()
        .gap(SPACE_12)
        .px(SPACE_24)
        .child(
            text("This part of Exo stopped")
                .font(type_title())
                .color(FG),
        )
        .child(text(body).font(type_body()).color(fg_secondary()))
        .child(
            row()
                .mt(SPACE_8)
                .gap(CONTROL_GAP)
                .center_y()
                .child(
                    primary_button("boundary-retry", "Try again", None).on_press(
                        |s: &mut AppState| {
                            s.boot.room_crash.take();
                        },
                    ),
                )
                .child(
                    quiet_button("boundary-logs", "Open logs", None, false)
                        .on_press(|s: &mut AppState| s.open_app_logs()),
                )
                .child(
                    exo_kit::Btn::quiet("boundary-copy-logs", "Copy logs")
                        .answer(s.answers.get("boot-copy-logs"))
                        .on_press(move |s: &mut AppState| {
                            s.copy_error_logs(err_for_copy.clone(), area.clone());
                        }),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Room;

    const WINDOW: (f32, f32) = (1280.0, 720.0);

    #[test]
    fn error_boundary_catches_room_panic_and_renders_fallback() {
        let s = AppState::default();
        let _el = render_room_guarded(&s, "Library", || {
            panic!("boom");
        });
        // The crash is remembered, so the next frame shows the card without building the room again.
        let mut built = false;
        let _el = render_room_guarded(&s, "Library", || {
            built = true;
            el()
        });
        assert!(!built);
        // Another room still builds, and Try again clears it.
        let _el = render_room_guarded(&s, "Music", || {
            built = true;
            el()
        });
        assert!(built);
        s.boot.room_crash.take();
        built = false;
        let _el = render_room_guarded(&s, "Library", || {
            built = true;
            el()
        });
        assert!(built);
    }

    #[test]
    fn error_boundary_calls_the_room_by_name() {
        let mut rt = rune::Runtime::new(
            AppState::default(),
            |s: &AppState, _: &mut rune::Cx<AppState>| {
                error_boundary_card(s, Room::Library.label(), "boom")
            },
            (1280.0, 720.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.elements().iter().any(|e| e.text.as_deref()
            == Some("Library hit an error. The rest of Exo is still running.")));
    }

    /// Steps the runtime a display frame at a time until its clock reads `to` seconds.
    fn run_until(rt: &mut rune::Runtime<AppState>, to: f64) {
        while rt.clock() + 1e-9 < to {
            rt.frame((to - rt.clock()).min(1.0 / 60.0));
        }
    }

    fn connected_demo() -> AppState {
        let mut s = AppState::with_demo_games();
        s.status = HostStatus::Connected;
        s.whats_new.boot_hold_active = false;
        s
    }

    fn intro_runtime(s: AppState) -> rune::Runtime<AppState> {
        let mut rt = rune::Runtime::new(s, crate::shell::view, WINDOW, rune::Env::new(true, 1.0));
        rt.poll = Some(|s: &mut AppState, now, tx| s.tick_boot_intro(now, tx));
        rt
    }

    #[test]
    fn startup_intro_holds_the_splash_then_lets_go_once() {
        use exo_kit::intro::{INTRO_LAND, INTRO_PUSH};
        let mut s = connected_demo();
        s.boot.bootstrapped_frames = Some(0);
        assert!(boot_splash_if_needed(&s, WINDOW).is_none());
        s.boot.intro = BootIntro::Waiting(0);
        let mut rt = intro_runtime(s);
        rt.frame(0.0);
        assert!(rt.find("boot-intro").is_some());
        assert!(
            rt.find("intro-cover").is_some(),
            "the black cover is up from the first frame, so the library never shows through"
        );
        let mut frames = 0;
        while !matches!(rt.state.boot.intro, BootIntro::Playing { .. }) {
            rt.frame(1.0 / 60.0);
            frames += 1;
            assert!(
                frames < 30,
                "the intro starts after its warm frames: {:?}",
                rt.state.boot.intro
            );
        }
        let BootIntro::Playing { start } = rt.state.boot.intro else {
            unreachable!()
        };
        assert!(rt.find("intro-bar-0").is_some());
        run_until(&mut rt, start + 0.5);
        assert!(rt.state.should_show_boot_gate());
        run_until(&mut rt, start + INTRO_LAND + 0.02);
        assert!(matches!(rt.state.boot.intro, BootIntro::Pushing { .. }));
        assert!(rt.find("intro-portal").is_some());
        run_until(&mut rt, start + INTRO_LAND + INTRO_PUSH + 0.05);
        assert_eq!(rt.state.boot.intro, BootIntro::Done);
        assert!(!rt.state.should_show_boot_gate());
    }

    #[test]
    fn hidden_intro_uses_one_grace_deadline_until_visibility_changes() {
        let mut s = connected_demo();
        s.boot.bootstrapped_frames = Some(0);
        s.boot.intro = BootIntro::Waiting(0);
        let mut rt = intro_runtime(s);
        rt.set_live_visible(false);
        rt.frame(0.0);
        let grace = exo_kit::intro::INTRO_HIDDEN_GRACE;
        assert_eq!(
            rt.next_wake(),
            Some(std::time::Duration::from_secs_f64(grace))
        );
        assert!(rt.presented("intro-bar-0").is_none());
        rt.frame(grace);
        assert_eq!(rt.state.boot.intro, BootIntro::Done);
        assert!(rt.next_wake().is_none());
        rt.set_live_visible(true);
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("room-library").is_some());
        assert!(rt.presented("boot-intro").is_none());
    }

    #[test]
    fn a_slow_library_keeps_the_intro_breathing_until_it_is_ready() {
        use exo_kit::intro::{INTRO_LAND, INTRO_SETTLE};
        let mut s = connected_demo();
        s.boot.intro = BootIntro::Playing { start: 0.0 };
        let mut rt = intro_runtime(s);
        run_until(&mut rt, INTRO_LAND + 0.4);
        assert!(matches!(rt.state.boot.intro, BootIntro::Holding { .. }));
        assert!(rt.find("intro-breath").is_some());
        assert!(
            rt.find("intro-scan").is_some(),
            "light keeps crossing the face while it waits"
        );
        rt.state.boot.bootstrapped_frames = Some(0);
        run_until(&mut rt, INTRO_LAND + 0.4 + INTRO_SETTLE + 0.05);
        assert!(matches!(rt.state.boot.intro, BootIntro::Pushing { .. }));
        assert!(
            rt.find("intro-breath").is_some(),
            "the light keeps breathing through the push"
        );
        assert!(
            rt.find("intro-scan").is_none(),
            "the scan stays on the face instead of riding the tile past the viewer"
        );
    }

    #[test]
    fn a_key_or_click_skips_to_the_library_once_it_is_ready() {
        let mut s = connected_demo();
        s.boot.bootstrapped_frames = Some(0);
        s.boot.intro = BootIntro::Playing { start: 0.0 };
        let mut rt = intro_runtime(s);
        run_until(&mut rt, 0.3);
        assert!(
            rt.find("boot-intro").is_some(),
            "the intro covers the window"
        );
        rt.click("boot-intro");
        let after = rt.clock() + 0.05;
        run_until(&mut rt, after);
        assert_eq!(rt.state.boot.intro, BootIntro::Done);
        run_until(&mut rt, 0.8);
        assert!(rt.presented("boot-intro").is_none());
        assert!(
            rt.next_wake().is_none(),
            "skipped intro still wakes: {:?}",
            rt.next_wake()
        );
    }

    #[test]
    fn a_failed_connection_ends_the_intro_so_the_error_card_shows() {
        let mut s = AppState::for_host_pipe();
        s.boot.intro = BootIntro::Holding { start: 0.0 };
        s.status = HostStatus::Error("pipe timeout".into());
        let mut tx = rune::Tx::default();
        assert!(s.tick_boot_intro(2.0, &mut tx));
        assert_eq!(s.boot.intro, BootIntro::Done);
        assert!(s.should_show_boot_gate(), "the error card takes over");
    }

    #[test]
    fn boot_gate_shows_splash_while_connecting_and_error_card_on_failure() {
        let mut s = AppState::for_host_pipe();
        assert!(boot_splash_if_needed(&s, WINDOW).is_some());
        s.settings.reduce_motion = true;
        assert!(boot_splash_if_needed(&s, WINDOW).is_some());
        s.status = HostStatus::Error("pipe timeout".into());
        assert!(boot_splash_if_needed(&s, WINDOW).is_some());
        s.status = HostStatus::Connected;
        s.whats_new.boot_hold_active = false;
        assert!(boot_splash_if_needed(&s, WINDOW).is_none());
    }

    #[test]
    fn reduced_motion_uses_a_static_mark_during_a_slow_connection() {
        let mut s = AppState::for_host_pipe();
        s.settings.reduce_motion = true;
        s.boot.intro = BootIntro::Waiting(0);
        let mut rt = intro_runtime(s);
        run_until(&mut rt, 0.6);
        assert!(rt.presented("boot-splash-mark").is_some());
        assert!(rt.presented("boot-splash-glow").is_none());
        assert!(rt.presented("boot-intro").is_none());
        assert!(rt.backdrop_filters().is_empty());
        assert!(!rt.animating());
    }

    #[test]
    fn live_reduce_motion_releases_the_intro_and_its_deadline() {
        for system in [true, false] {
            let mut s = connected_demo();
            s.boot.bootstrapped_frames = Some(0);
            s.boot.intro = BootIntro::Waiting(0);
            let mut rt = intro_runtime(s);
            rt.set_system_reduced_motion(false);
            run_until(&mut rt, 0.3);
            assert!(rt.presented("intro-bar-0").is_some());
            if system {
                rt.set_system_reduced_motion(true);
            } else {
                rt.update(|s, _| s.settings.reduce_motion = true);
            }
            run_until(&mut rt, 0.50);
            assert!(rt.presented("room-library").is_some());
            assert!(rt.presented("boot-intro").is_none());
            assert!(!rt.animating(), "live Reduce motion should stop the intro");
            assert!(rt.next_wake().is_none());
        }
    }

    #[test]
    fn reduced_motion_skips_boot_intro_hold() {
        for via_system in [false, true] {
            let mut s = AppState::with_demo_games();
            s.boot.intro = BootIntro::Waiting(0);
            if via_system {
                s.chrome.system_reduced_motion.set(true);
            } else {
                s.settings.reduce_motion = true;
            }
            let mut tx = rune::Tx::default();
            assert!(s.tick_boot_intro(0.0, &mut tx));
            assert_eq!(s.boot.intro, BootIntro::Done);
            assert!(!s.should_show_boot_gate());
        }
    }

    /// Reaching the shell is not a usable start: the frame that counts is one drawn after the bootstrap landed and
    /// after the boot intro let go, and the update controls have to answer.
    #[test]
    fn a_start_is_healthy_only_with_bootstrap_controls_and_an_interactive_frame() {
        let mut s = AppState::default();
        s.status = HostStatus::Connected;
        s.boot.healthy_sent = false;
        assert!(
            !s.startup_healthy_ready_with(9),
            "nothing drawn before the bootstrap landed"
        );

        // The splash frame at the moment the bootstrap landed does not count as the interactive shell.
        s.boot.bootstrapped_frames = Some(9);
        s.boot.intro = BootIntro::Waiting(0);
        assert!(
            !s.startup_healthy_ready_with(9),
            "the boot intro still owns the window"
        );

        s.boot.intro = BootIntro::Done;
        s.boot.update_controls_ok = false;
        assert!(
            !s.startup_healthy_ready_with(10),
            "the update controls never answered"
        );
        assert!(
            !s.startup_healthy_ready_with(9),
            "the frame counted was the one before the bootstrap"
        );

        s.boot.update_controls_ok = true;
        assert!(
            s.startup_healthy_ready_with(10),
            "an interactive frame after the bootstrap, with the update controls answered, is a usable start"
        );

        s.status = HostStatus::Error("host is gone".into());
        assert!(
            !s.startup_healthy_ready_with(11),
            "a lost host is not a healthy start"
        );
    }

    #[test]
    fn nothing_is_reported_without_an_interactive_frame() {
        let mut s = AppState::default();
        s.status = HostStatus::Connected;
        s.boot.update_controls_ok = true;
        s.boot.bootstrapped_frames = Some(4);
        // No RPC handle in this state, so the call is a no-op; only the once-only latch is under test.
        s.boot.healthy_sent = false;
        s.notify_startup_healthy_once();
        assert!(
            !s.boot.healthy_sent,
            "a frame counted before the bootstrap is not the interactive shell"
        );
    }
}
