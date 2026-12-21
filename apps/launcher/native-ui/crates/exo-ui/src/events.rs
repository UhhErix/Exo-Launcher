use crate::state::AppState;
use exo_rpc::HostEvent;
use serde_json::Value;
use std::collections::HashMap;
#[cfg(test)]
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostEventKind {
    LibraryUpdated,
    InstallProgress,
    UpdateProgress,
    MusicPlayback,
    MusicVolume,
    MusicStatus,
    CaptureState,
    CaptureSaved,
    CaptureFailed,
    CaptureLibraryChanged,
    InstallQueue,
    GameRunState,
    LaunchStatus,
    AppUpdateState,
    AccountsProgress,
    BackupStopped,
    ComponentsFailed,
    AchievementUnlocked,
    GameAchievements,
    GameDetailsUpdated,
    Raw,
    Disconnected,
}

impl HostEventKind {
    pub fn of(ev: &HostEvent) -> Self {
        match ev {
            HostEvent::LibraryUpdated(_) => Self::LibraryUpdated,
            HostEvent::InstallProgress(_) => Self::InstallProgress,
            HostEvent::UpdateProgress(_) => Self::UpdateProgress,
            HostEvent::MusicPlayback(_) => Self::MusicPlayback,
            HostEvent::MusicVolume(_) => Self::MusicVolume,
            HostEvent::MusicStatus(_) => Self::MusicStatus,
            HostEvent::CaptureState(_) => Self::CaptureState,
            HostEvent::CaptureSaved(_) => Self::CaptureSaved,
            HostEvent::CaptureFailed(_) => Self::CaptureFailed,
            HostEvent::CaptureLibraryChanged(_) => Self::CaptureLibraryChanged,
            HostEvent::InstallQueue(_) => Self::InstallQueue,
            HostEvent::GameRunState(_) => Self::GameRunState,
            HostEvent::LaunchStatus(_) => Self::LaunchStatus,
            HostEvent::AppUpdateState(_) => Self::AppUpdateState,
            HostEvent::AccountsProgress(_) => Self::AccountsProgress,
            HostEvent::BackupStopped(_) => Self::BackupStopped,
            HostEvent::ComponentsFailed(_) => Self::ComponentsFailed,
            HostEvent::AchievementUnlocked(_) => Self::AchievementUnlocked,
            HostEvent::GameAchievements(_) => Self::GameAchievements,
            HostEvent::GameDetailsUpdated(_) => Self::GameDetailsUpdated,
            HostEvent::Raw { .. } => Self::Raw,
            HostEvent::Disconnected(_) => Self::Disconnected,
            _ => Self::Raw,
        }
    }
}

pub type EventHandler = fn(&mut AppState, HostEvent) -> bool;
pub type RawEventHandler = fn(&mut AppState, &Value) -> bool;

#[derive(Clone, Default)]
pub struct EventRegistry {
    typed: HashMap<HostEventKind, Vec<EventHandler>>,
    raw: HashMap<&'static str, Vec<RawEventHandler>>,
}

impl EventRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_defaults() -> Self {
        let mut reg = Self::new();
        register_shell(&mut reg);
        register_library(&mut reg);
        register_media(&mut reg);
        register_game(&mut reg);
        crate::settings_state::register_wp4_events(&mut reg);
        crate::shell::register_events(&mut reg);
        crate::downloads::register_events(&mut reg);
        crate::whats_new::register_events(&mut reg);
        crate::feedback::register_events(&mut reg);
        crate::key_modal::register_events(&mut reg);
        crate::handover::register_events(&mut reg);
        reg
    }

    pub fn on(&mut self, kind: HostEventKind, handler: EventHandler) {
        self.typed.entry(kind).or_default().push(handler);
    }

    pub fn on_raw(&mut self, event: &'static str, handler: RawEventHandler) {
        self.raw.entry(event).or_default().push(handler);
    }

    pub fn dispatch(&self, state: &mut AppState, ev: HostEvent) -> bool {
        let mut redraw = false;
        if let HostEvent::Raw {
            ref event,
            ref data,
        } = ev
            && let Some(handlers) = self.raw.get(event.as_str())
        {
            for handler in handlers {
                redraw |= handler(state, data);
            }
        }
        let kind = HostEventKind::of(&ev);
        if let Some(handlers) = self.typed.get(&kind)
            && let Some((last, rest)) = handlers.split_last()
        {
            for handler in rest {
                redraw |= handler(state, ev.clone());
            }
            redraw |= last(state, ev);
        }
        redraw
    }
}

impl AppState {
    #[cfg(test)]
    pub fn register_event(&mut self, kind: HostEventKind, handler: EventHandler) {
        Rc::make_mut(&mut self.events).on(kind, handler);
    }

    #[cfg(test)]
    pub fn register_raw_event(&mut self, event: &'static str, handler: RawEventHandler) {
        Rc::make_mut(&mut self.events).on_raw(event, handler);
    }
}

fn register_shell(reg: &mut EventRegistry) {
    reg.on(HostEventKind::InstallProgress, |state, ev| {
        let HostEvent::InstallProgress(p) = ev else {
            return false;
        };
        let next = p.is_active.then_some(p);
        let changed = state.install_progress.is_some() || next.is_some();
        state.install_progress = next;
        changed
    });
    reg.on(HostEventKind::UpdateProgress, |state, ev| {
        let HostEvent::UpdateProgress(p) = ev else {
            return false;
        };
        state.pc.update_progress = Some(p);
        true
    });
    reg.on(HostEventKind::InstallQueue, |state, ev| {
        let HostEvent::InstallQueue(q) = ev else {
            return false;
        };
        state.apply_install_queue(q);
        true
    });
    reg.on(HostEventKind::AppUpdateState, |state, ev| {
        let HostEvent::AppUpdateState(s) = ev else {
            return false;
        };
        state.apply_app_update_state(s);
        true
    });
    reg.on(HostEventKind::Disconnected, |state, ev| {
        let HostEvent::Disconnected(why) = ev else {
            return false;
        };
        // A dropped pipe is not the end of the session: the connect thread re-attaches and re-bootstraps while the
        // window keeps showing the shell. The error screen belongs to a host that has actually gone away, which the
        // connect thread decides when its attempts run out (state::AppState::host_unavailable).
        crate::fps_overlay::present(Default::default(), 1.0);
        state.host_disconnected(why);
        true
    });
}

fn register_library(reg: &mut EventRegistry) {
    reg.on(HostEventKind::LibraryUpdated, |state, ev| {
        let HostEvent::LibraryUpdated(lib) = ev else {
            return false;
        };
        state.apply_library_event(lib)
    });
    reg.on(HostEventKind::GameRunState, |state, ev| {
        let HostEvent::GameRunState(rs) = ev else {
            return false;
        };
        state.apply_game_run_state(rs);
        true
    });
    reg.on(HostEventKind::LaunchStatus, |state, ev| {
        let HostEvent::LaunchStatus(ls) = ev else {
            return false;
        };
        state.apply_launch_status(ls);
        true
    });
}

fn register_media(reg: &mut EventRegistry) {
    reg.on(HostEventKind::MusicPlayback, |state, ev| {
        let HostEvent::MusicPlayback(pb) = ev else {
            return false;
        };
        let changed = state.apply_music_playback(pb);
        state.on_music_playback_changed();
        changed
    });
    reg.on(HostEventKind::MusicVolume, |state, ev| {
        let HostEvent::MusicVolume(vol) = ev else {
            return false;
        };
        let prev_vol = state.media.music_volume;
        let prev_muted = state.media.music_muted;
        state.apply_music_volume(vol);
        state.media.music_volume_known = true;
        if state.media.music_volume > 0.0 {
            state.media.music_last_audible_volume = state.media.music_volume;
        }
        (prev_vol - state.media.music_volume).abs() > 0.001 || prev_muted != state.media.music_muted
    });
    reg.on(HostEventKind::MusicStatus, |state, ev| {
        let HostEvent::MusicStatus(st) = ev else {
            return false;
        };
        state.on_music_status(st)
    });
    reg.on(HostEventKind::CaptureState, |state, ev| {
        let HostEvent::CaptureState(live) = ev else {
            return false;
        };
        state.apply_capture_state(live);
        true
    });
    reg.on(HostEventKind::CaptureSaved, |state, ev| {
        let HostEvent::CaptureSaved(saved) = ev else {
            return false;
        };
        state.apply_capture_saved(*saved);
        true
    });
    reg.on(HostEventKind::CaptureFailed, |state, ev| {
        let HostEvent::CaptureFailed(failed) = ev else {
            return false;
        };
        state.apply_capture_failed(&failed.message);
        true
    });
    reg.on(HostEventKind::CaptureLibraryChanged, |state, ev| {
        let HostEvent::CaptureLibraryChanged(_) = ev else {
            return false;
        };
        state.apply_capture_library_changed();
        true
    });
    reg.on_raw("fps.reading", |state, data| {
        match serde_json::from_value::<crate::fps_overlay::Reading>(data.clone()) {
            Ok(reading) => {
                state.fps_reading_invalid = false;
                crate::fps_overlay::present(reading, state.text_scale());
            }
            Err(error) => {
                if !state.fps_reading_invalid {
                    state.fps_reading_invalid = true;
                    crate::fps_overlay::warn_reading(&error);
                }
            }
        }
        false
    });
    reg.on_raw("fps.state", AppState::fps_state);
    reg.on_raw("discord.host.call", |state, data| {
        let changed = state.discord_host.apply_call(data);
        if changed {
            state.release_held_unlock();
        }
        changed
    });
    reg.on_raw("discord.host.voice", AppState::apply_discord_voice);
    reg.on_raw(
        exo_rpc::EVENT_DISCORD_NOTIFICATION,
        AppState::today_discord_note,
    );
    reg.on_raw("capture.clipProgress", AppState::clip_progress);
    reg.on_raw("capture.libraryChanged", |state, _| {
        state.apply_capture_library_changed();
        true
    });
}

fn register_game(reg: &mut EventRegistry) {
    reg.on_raw("steam.settingsApplied", AppState::steam_settings_applied);
    reg.on(HostEventKind::AchievementUnlocked, |state, ev| {
        let HostEvent::AchievementUnlocked(ev) = ev else {
            return false;
        };
        let noted = state.today_achievement_note(&ev);
        state.handle_achievement_unlocked(ev) || noted
    });
    reg.on(HostEventKind::GameAchievements, |state, ev| {
        let HostEvent::GameAchievements(ga) = ev else {
            return false;
        };
        state.handle_game_achievements(ga)
    });
    reg.on(HostEventKind::GameDetailsUpdated, |state, ev| {
        let HostEvent::GameDetailsUpdated(details) = ev else {
            return false;
        };
        state.handle_game_details_updated(*details)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::HostStatus;
    use exo_rpc::{
        AppUpdateStateEvent, GameDetails, GameDetailsEvent, InstallProgress, MusicVolumeEvent,
    };
    use serde_json::json;

    #[test]
    fn game_details_event_updates_open_game_only() {
        let mut s = AppState::with_demo_games();
        let open_id = s.selected_game_id.clone().expect("demo selection");
        let shown = s.apply_host_event(HostEvent::GameDetailsUpdated(Box::new(GameDetailsEvent {
            id: open_id.clone(),
            details: GameDetails {
                ok: true,
                id: open_id.clone(),
                description: Some("Shown.".into()),
                ..Default::default()
            },
        })));
        assert!(shown);
        assert_eq!(
            s.selected_game_details()
                .and_then(|d| d.description.as_deref()),
            Some("Shown.")
        );
        let other = s.apply_host_event(HostEvent::GameDetailsUpdated(Box::new(GameDetailsEvent {
            id: "demo:other".into(),
            details: GameDetails {
                ok: true,
                id: "demo:other".into(),
                description: Some("Elsewhere.".into()),
                ..Default::default()
            },
        })));
        assert!(!other);
        assert_eq!(
            s.selected_game_details()
                .and_then(|d| d.description.as_deref()),
            Some("Shown.")
        );
        assert!(s.game_page.details_cache.contains_key("demo:other"));
    }

    #[test]
    fn default_registry_dispatches_typed_events() {
        let mut s = AppState::with_demo_games();
        assert!(
            s.apply_host_event(HostEvent::AppUpdateState(AppUpdateStateEvent {
                state: "available".into(),
            }))
        );
        assert_eq!(s.app_update_state, "available");

        assert!(
            s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                game_id: Some("steam:10".into()),
                is_active: true,
                ..Default::default()
            }))
        );
        assert!(s.install_progress.is_some());

        assert!(
            s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                is_active: false,
                ..Default::default()
            }))
        );
        assert!(s.install_progress.is_none());
        assert!(
            !s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                is_active: false,
                ..Default::default()
            }))
        );
    }

    #[test]
    fn raw_event_handlers_match_exact_name_and_ignore_unregistered() {
        let mut s = AppState::with_demo_games();
        s.register_raw_event("example.extension", |state, data| {
            state.feedback.component = data
                .get("caller")
                .and_then(|v| v.as_str())
                .map(|c| format!("Call from {c}"));
            true
        });

        assert!(!s.apply_host_event(HostEvent::Raw {
            event: "unknown.event".into(),
            data: json!({}),
        }));
        assert!(s.feedback.component.is_none());

        assert!(s.apply_host_event(HostEvent::Raw {
            event: "example.extension".into(),
            data: json!({ "caller": "Alex" }),
        }));
        assert_eq!(s.feedback.component.as_deref(), Some("Call from Alex"));
    }

    #[test]
    fn multiple_typed_handlers_all_run_and_combine_redraw() {
        let mut s = AppState::with_demo_games();
        s.register_event(HostEventKind::MusicVolume, |state, _| {
            state.feedback.component = Some("secondary".into());
            false
        });

        let redrew = s.apply_host_event(HostEvent::MusicVolume(MusicVolumeEvent {
            level: 0.25,
            source: "host".into(),
        }));
        assert!(redrew);
        assert_eq!(s.feedback.component.as_deref(), Some("secondary"));
    }

    /// A dropped pipe is not the end of the session: the shell stays on screen, says it is reconnecting, and the
    /// error screen is left for a host that is really gone (see `host_link`).
    #[test]
    fn a_dropped_pipe_keeps_the_shell_and_says_it_is_reconnecting() {
        let mut s = AppState::with_demo_games();
        s.status = HostStatus::Connected;
        assert!(s.apply_host_event(HostEvent::Disconnected("pipe closed".into())));
        assert!(
            !matches!(s.status, HostStatus::Error(_)),
            "a drop the host can recover from is not an error screen"
        );
        assert!(s.reconnecting);
        assert_eq!(s.settings_dot(), Some(exo_kit::DotTone::Bad));
        assert!(
            s.rpc.is_none(),
            "the dead client must not take further calls"
        );

        s.host_unavailable("Exo closed.".into());
        assert!(matches!(s.status, HostStatus::Error(ref why) if why == "Exo closed."));
        assert!(!s.reconnecting);
    }
}
