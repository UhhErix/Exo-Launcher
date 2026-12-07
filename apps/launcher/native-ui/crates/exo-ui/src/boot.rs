use crate::state::{AppState, HostStatus, NoticeTone};
use exo_kit::{
    BG, FG, MOTION_FLIGHT, MOTION_IN, MOTION_INTRO, RADIUS_RAISED, exo_app_icon, fg_secondary,
    floating_panel, primary_button, quiet_button, scaled, type_body, type_detail, type_title,
};
use rune::{Color, El, SpringPair, Transition, col, el, row, text};
use serde_json::{Value, json};
use std::panic::{AssertUnwindSafe, catch_unwind};

const BOOT_INTRO_SECS: f64 = 0.9;
const BOOT_INTRO_WARM_FRAMES: u8 = 3;
const BOOT_INTRO_FRAME_SECS: f64 = 1.0 / 60.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum BootIntro {
    Waiting(u8),
    Playing {
        until: f64,
    },
    #[default]
    Done,
}

#[derive(Debug, Clone, Default)]
pub struct BootState {
    pub painted_sent: bool,
    pub intro: BootIntro,
    pub room_crash: Option<(String, String)>,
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
                    s.push_notice("Copied logs to clipboard", NoticeTone::Good);
                } else {
                    s.push_notice(
                        "Couldn’t copy logs. Try again, or open the logs.",
                        NoticeTone::Bad,
                    );
                }
            },
        );
    }

    pub fn retry_boot_bootstrap(&mut self) {
        self.status = HostStatus::Connecting;
        self.boot.room_crash = None;
        #[cfg(windows)]
        self.call_host_async(
            exo_rpc::METHOD_SHELL_BOOTSTRAP,
            json!({}),
            |s, res: Result<exo_rpc::ShellBootstrap, String>| match res {
                Ok(boot) => {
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

    pub fn should_show_boot_gate(&self) -> bool {
        matches!(self.status, HostStatus::Connecting | HostStatus::Error(_))
            || self.whats_new.holds_boot()
            || self.boot.intro != BootIntro::Done
    }

    pub fn tick_boot_intro(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        if self.boot.intro != BootIntro::Done && self.effective_reduce_motion() {
            self.boot.intro = BootIntro::Done;
            return true;
        }
        match self.boot.intro {
            BootIntro::Done => false,
            BootIntro::Waiting(seen) if seen < BOOT_INTRO_WARM_FRAMES => {
                self.boot.intro = BootIntro::Waiting(seen + 1);
                tx.wake_at(now + BOOT_INTRO_FRAME_SECS);
                true
            }
            BootIntro::Waiting(_) => {
                let until = now + BOOT_INTRO_SECS;
                self.boot.intro = BootIntro::Playing { until };
                tx.wake_at(until);
                true
            }
            BootIntro::Playing { until } if now >= until => {
                self.boot.intro = BootIntro::Done;
                true
            }
            BootIntro::Playing { until } => {
                tx.wake_at(until);
                false
            }
        }
    }
}

pub fn boot_splash_if_needed(s: &AppState) -> Option<El> {
    if !s.should_show_boot_gate() {
        return None;
    }
    if let HostStatus::Error(ref err) = s.status {
        let err_copy = err.clone();
        let card = floating_panel("boot-error-card", scaled(448.0))
            .role("alert")
            .label("Settings could not be loaded")
            .radius(RADIUS_RAISED)
            .px(24.0)
            .py(24.0)
            .child(
                col()
                    .w_full()
                    .items_center()
                    .gap(10.0)
                    .child(
                        text("Settings could not be loaded")
                            .font(type_title())
                            .color(FG),
                    )
                    .child(
                        text(err.clone())
                            .font(type_detail())
                            .color(fg_secondary())
                            .wrap(),
                    )
                    .child(
                        row()
                            .mt(10.0)
                            .gap(8.0)
                            .center_y()
                            .child(
                                primary_button("boot-retry", "Try again", None)
                                    .on_press(|s: &mut AppState| s.retry_boot_bootstrap()),
                            )
                            .child(
                                quiet_button("boot-open-logs", "Open logs", None, false)
                                    .on_press(|s: &mut AppState| s.open_app_logs()),
                            )
                            .child(
                                quiet_button("boot-copy-logs", "Copy logs", None, false).on_press(
                                    move |s: &mut AppState| {
                                        s.copy_error_logs(err_copy.clone(), "Boot".into());
                                    },
                                ),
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
                .px(24.0)
                .child(card),
        );
    }

    if !matches!(s.status, HostStatus::Error(_)) {
        let aria = if s.whats_new.holds_boot() {
            "Checking for updates"
        } else {
            "Preparing library and game tools"
        };
        let (root_t, glow_t, mark_t) = if s.effective_reduce_motion() {
            (Transition::none(), Transition::none(), Transition::none())
        } else {
            (
                Transition::asymmetric(Transition::none(), Transition::opacity())
                    .springs(SpringPair::new(MOTION_FLIGHT, MOTION_FLIGHT)),
                Transition::asymmetric(Transition::opacity(), Transition::opacity())
                    .springs(SpringPair::new(MOTION_FLIGHT, MOTION_IN)),
                Transition::asymmetric(
                    Transition::offset(0.0, 8.0)
                        .combined(Transition::scale(0.94))
                        .combined(Transition::opacity()),
                    Transition::offset(0.0, -6.0)
                        .combined(Transition::scale(0.86))
                        .combined(Transition::opacity()),
                )
                .springs(SpringPair::new(MOTION_INTRO, MOTION_FLIGHT)),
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
            splash
                .child(
                    el().key("boot-splash-glow")
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .radial_gradient(
                            [0.5, 0.5],
                            320.0,
                            [(0.0, FG.alpha(0.086)), (1.0, Color::TRANSPARENT)],
                        )
                        .enter_delay(0.12)
                        .transition(glow_t),
                )
                .child(
                    el().key("boot-splash-mark")
                        .transition(mark_t)
                        .child(exo_app_icon(128.0)),
                ),
        );
    }
    None
}

pub fn render_room_guarded(s: &AppState, label: &str, build: impl FnOnce() -> El) -> El {
    if let Some((ref crashed_label, ref crashed_msg)) = s.boot.room_crash
        && crashed_label == label
    {
        return error_boundary_card(label, crashed_msg);
    }
    match catch_unwind(AssertUnwindSafe(build)) {
        Ok(view) => view,
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "an error".into());
            error_boundary_card(label, &msg)
        }
    }
}

pub fn error_boundary_card(label: &str, message: &str) -> El {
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
        .gap(12.0)
        .px(24.0)
        .child(
            text("This part of Exo stopped")
                .font(type_title())
                .color(FG),
        )
        .child(text(body).font(type_body()).color(fg_secondary()))
        .child(
            row()
                .mt(8.0)
                .gap(8.0)
                .center_y()
                .child(
                    primary_button("boundary-retry", "Try again", None).on_press(
                        |s: &mut AppState| {
                            s.boot.room_crash = None;
                        },
                    ),
                )
                .child(
                    quiet_button("boundary-logs", "Open logs", None, false)
                        .on_press(|s: &mut AppState| s.open_app_logs()),
                )
                .child(
                    quiet_button("boundary-copy-logs", "Copy logs", None, false).on_press(
                        move |s: &mut AppState| {
                            s.copy_error_logs(err_for_copy.clone(), area.clone());
                        },
                    ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Room;

    #[test]
    fn error_boundary_catches_room_panic_and_renders_fallback() {
        let s = AppState::default();
        let _el = render_room_guarded(&s, "Library", || {
            panic!("boom");
        });
    }

    #[test]
    fn error_boundary_calls_the_room_by_name() {
        let mut rt = rune::Runtime::new(
            AppState::default(),
            |_: &AppState, _: &mut rune::Cx<AppState>| {
                error_boundary_card(Room::Library.label(), "boom")
            },
            (1280.0, 720.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.elements().iter().any(|e| e.text.as_deref()
            == Some("Library hit an error. The rest of Exo is still running.")));
    }

    #[test]
    fn startup_intro_holds_the_splash_then_lets_go_once() {
        let mut s = AppState::with_demo_games();
        assert!(boot_splash_if_needed(&s).is_none());
        s.boot.intro = BootIntro::Waiting(0);
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 720.0),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(|s: &mut AppState, now, tx| s.tick_boot_intro(now, tx));
        rt.frame(0.0);
        assert!(rt.find("boot-splash").is_some());
        for step in 1..=4 {
            rt.frame(f64::from(step) * 0.02);
        }
        assert!(rt.find("boot-splash-mark").is_some());
        assert!(matches!(rt.state.boot.intro, BootIntro::Playing { .. }));
        rt.frame(0.5);
        assert!(rt.state.should_show_boot_gate());
        rt.frame(1.3);
        assert_eq!(rt.state.boot.intro, BootIntro::Done);
        assert!(!rt.state.should_show_boot_gate());
    }

    #[test]
    fn boot_gate_shows_splash_while_connecting_and_error_card_on_failure() {
        let mut s = AppState::for_host_pipe();
        assert!(boot_splash_if_needed(&s).is_some());
        s.settings.reduce_motion = true;
        assert!(boot_splash_if_needed(&s).is_some());
        s.status = HostStatus::Error("pipe timeout".into());
        assert!(boot_splash_if_needed(&s).is_some());
        s.status = HostStatus::Connected;
        s.whats_new.boot_hold_active = false;
        assert!(boot_splash_if_needed(&s).is_none());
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
}
