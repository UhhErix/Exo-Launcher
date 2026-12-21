use super::*;

fn apply_apple_engine_info(
    media: &mut MediaState,
    engine: Option<&str>,
    engine_notice: Option<String>,
) -> bool {
    if media.music_service != MusicService::Apple {
        return false;
    }
    let next = match engine {
        Some("native") => None,
        Some("web") => Some(
            engine_notice
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| {
                    "Apple Music is running on the web player fallback (native API unavailable)."
                        .to_string()
                }),
        ),
        _ => return false,
    };
    if media.music_engine_notice != next {
        media.music_engine_notice = next;
        true
    } else {
        false
    }
}

pub fn apply_music_start_reply(
    media: &mut MediaState,
    in_music_room: bool,
    res: Result<PlayerStartReply, String>,
    attempt: u32,
) -> MusicStartAction {
    if let Ok(ref reply) = res {
        apply_apple_engine_info(media, reply.engine.as_deref(), reply.engine_notice.clone());
    }
    match res {
        Ok(reply) if reply.ok && reply.state == "running" => {
            if media.music_room_state != MusicRoomState::Running || media.music_sign_in_pending {
                media.music_browse_duplicate = None;
                media.music_radio_duplicate = None;
            }
            media.music_room_state = MusicRoomState::Running;
            media.music_room_message = None;
            media.music_sign_in_pending = false;
            MusicStartAction::LoadViews
        }
        Ok(reply) if reply.state == "loading" => {
            if media.music_room_state != MusicRoomState::Running {
                media.music_room_state = MusicRoomState::Loading;
            }
            media.music_room_message = reply.message;
            if !in_music_room {
                return MusicStartAction::Stop;
            }
            let stalled = media.music_clock_s - media.music_start_time_s >= MUSIC_START_TIMEOUT_S;
            if attempt >= MUSIC_START_MAX_ATTEMPTS || stalled {
                if media.music_room_state != MusicRoomState::Running {
                    let msg = format!("{} didn’t open. Try again.", media.music_service.label());
                    media.music_room_message = Some(msg.clone());
                    media.music_room_state = MusicRoomState::Error(msg);
                    media.clear_music_overlays_for_non_running();
                }
                return MusicStartAction::Stop;
            }
            let delay_ms = if attempt < MUSIC_START_FAST_ATTEMPTS {
                MUSIC_START_FAST_POLL_MS
            } else {
                MUSIC_START_SLOW_POLL_MS
            };
            MusicStartAction::RetryAfter {
                delay_ms,
                next_attempt: attempt + 1,
            }
        }
        Ok(reply) if reply.state == "signedOut" => {
            media.forget_kept_music_home();
            media.music_room_state = MusicRoomState::SignedOut;
            let sign_in_failed = media.music_sign_in_pending
                && reply
                    .message
                    .as_deref()
                    .is_some_and(|m| !m.trim().is_empty());
            media.music_room_message = reply.message.clone();
            media.music_home_loading = false;
            media.music_home_error = None;
            media.clear_music_overlays_for_non_running();
            if sign_in_failed {
                media.music_sign_in_pending = false;
                media.music_sign_in_status = None;
                media.music_sign_in_message = reply.message;
                MusicStartAction::Stop
            } else if in_music_room
                && media.music_sign_in_pending
                && attempt < MUSIC_SIGN_IN_MAX_ATTEMPTS
            {
                MusicStartAction::RetryAfter {
                    delay_ms: MUSIC_SIGN_IN_POLL_MS,
                    next_attempt: attempt + 1,
                }
            } else {
                MusicStartAction::Stop
            }
        }
        Ok(reply) if reply.state == "notPremium" => {
            media.forget_kept_music_home();
            media.music_room_state = MusicRoomState::NotPremium;
            media.music_room_message = reply.message;
            media.music_home_loading = false;
            media.music_home_error = None;
            media.clear_music_overlays_for_non_running();
            if in_music_room && media.music_sign_in_pending && attempt < MUSIC_SIGN_IN_MAX_ATTEMPTS
            {
                MusicStartAction::RetryAfter {
                    delay_ms: MUSIC_SIGN_IN_POLL_MS,
                    next_attempt: attempt + 1,
                }
            } else {
                MusicStartAction::Stop
            }
        }
        Ok(reply) => {
            media.music_sign_in_pending = false;
            media.music_home_loading = false;
            media.music_home_error = None;
            media.clear_music_overlays_for_non_running();
            let msg = reply
                .message
                .unwrap_or_else(|| "Exo couldn’t start the music player. Try again.".into());
            media.music_room_message = Some(msg.clone());
            media.music_room_state = MusicRoomState::Error(msg);
            MusicStartAction::Stop
        }
        Err(err) => {
            eprintln!("music start failed: {err}");
            media.music_sign_in_pending = false;
            media.music_home_loading = false;
            media.music_home_error = None;
            media.clear_music_overlays_for_non_running();
            let msg = "Exo couldn’t start the music player. Try again.".to_string();
            media.music_room_message = Some(msg.clone());
            media.music_room_state = MusicRoomState::Error(msg);
            MusicStartAction::Stop
        }
    }
}

impl AppState {
    pub fn load_music_playback(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            if self.media.music_playback_inflight {
                return;
            }
            self.media.music_playback_inflight = true;
            let session = self.media.music_session;
            rpc.call::<_, MusicPlaybackReply>(METHOD_MUSIC_PLAYBACK, &json!({}), move |res| {
                handle.update_if(move |s, _| {
                    if session != s.media.music_session {
                        return false;
                    }
                    s.media.music_playback_inflight = false;
                    if let Ok(reply) = res {
                        let changed = s.apply_music_playback(reply.playback);
                        s.on_music_playback_changed();
                        changed
                    } else {
                        false
                    }
                });
            });
        }
    }

    pub(crate) fn enter_music_room(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        self.sync_music_service_from_settings();
        if self.media.music_room_state != MusicRoomState::Running
            || self.media.music_sign_in_pending
        {
            self.load_music_room();
            return;
        }

        self.refresh_visible_lyrics();
        // Returning to a live engine is navigation, not a restart. Leave the
        // page and its in-flight requests alone, including pending home updates.
        self.load_music_player_state();
        if self.media.music_immersion || self.media.music_panel == Some(MusicPanel::Queue) {
            self.load_music_queue();
        }
        if self.media.music_nav == MusicNav::Home
            && self.media.music_home_sections.is_empty()
            && !self.media.music_home_loading
        {
            self.refresh_music_home();
        }
    }

    pub fn load_music_room(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        self.sync_music_service_from_settings();
        if let Some(pending) = self.media.music_home_pending.take()
            && !pending.is_empty()
        {
            self.media.music_home_sections = pending;
        }
        if let Some(pending) = self.media.music_recent_pending.take()
            && !pending.is_empty()
        {
            self.media.music_recent = pending;
        }
        if self.media.music_home_sections.is_empty() {
            self.show_kept_music_home();
        }
        if self.media.music_home_sections.is_empty() {
            self.media.music_home_frozen = false;
            self.media.music_home_loading = true;
            self.media.music_home_loading_since_s = self.media.music_clock_s;
            self.media.music_home_error = None;
        } else {
            self.media.music_home_frozen = true;
            self.media.music_home_error = None;
        }
        if matches!(self.media.music_room_state, MusicRoomState::Error(_)) {
            self.media.music_room_state = MusicRoomState::Loading;
            self.media.music_room_message = None;
        }
        self.media.music_start_gen = self.media.music_start_gen.wrapping_add(1);
        self.media.music_start_time_s = self.media.music_clock_s;
        let generation = self.media.music_start_gen;
        let service = self.media.music_service;
        self.load_music_playback();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            let vol_gen = self.media.music_volume_gen;
            rpc.call::<_, MusicVolumeReply>(METHOD_MUSIC_VOLUME, &json!({}), move |res| {
                if let Ok(v) = res {
                    handle.update(move |s, _| {
                        if s.media.music_volume_gen != vol_gen || s.media.music_volume_dragging {
                            return;
                        }
                        if let Some(norm) = v.level.and_then(NormalizedVolume::new) {
                            let lvl = norm.get();
                            s.media.music_volume = lvl;
                            s.media.music_volume_known = true;
                            if lvl > 0.0 {
                                s.media.music_last_audible_volume = lvl;
                            }
                        }
                        s.media.music_muted = v.muted;
                        s.media.music_volume_source = v.source;
                    });
                }
            });
            self.poll_music_start(service, generation, 0);
        }
        #[cfg(not(windows))]
        let _ = (generation, service);
    }

    pub fn on_music_status(&mut self, ev: MusicStatusEvent) -> bool {
        if self.room != Room::Music || ev.service != self.media.music_service.id() {
            return false;
        }
        let engine_changed = apply_apple_engine_info(
            &mut self.media,
            ev.engine.as_deref(),
            ev.engine_notice.clone(),
        );
        if self.media.music_sign_in_pending && ev.state == "running" {
            self.media.music_sign_in_pending = false;
            self.media.music_sign_in_busy = false;
            self.media.music_sign_in_status = None;
            self.media.music_sign_in_message = None;
            self.media.music_browse_duplicate = None;
            self.media.music_radio_duplicate = None;
            self.load_music_room();
            return true;
        }
        if self.media.music_sign_in_pending && ev.state == "signedOut" {
            self.media.music_sign_in_pending = false;
            self.media.music_sign_in_busy = false;
            self.media.music_sign_in_status = None;
            let msg = ev.message.filter(|m| !m.trim().is_empty());
            if let Some(m) = msg {
                self.media.music_sign_in_message = Some(m.clone());
                self.media.music_room_message = Some(m);
            } else {
                let svc = self.media.music_service;
                let generation = self.media.music_start_gen;
                self.poll_music_start(svc, generation, MUSIC_SIGN_IN_MAX_ATTEMPTS);
            }
            return true;
        }
        if self.media.music_room_state != MusicRoomState::Running || ev.state != "error" {
            return engine_changed;
        }
        let now = self.media.music_clock_s;
        self.media.music_restarts_s.retain(|&t| now - t < 60.0);
        if self.media.music_restarts_s.len() >= 2 {
            let msg = format!(
                "{} stopped. Open it again.",
                self.media.music_service.label()
            );
            self.media.music_room_message = Some(msg.clone());
            self.media.music_room_state = MusicRoomState::Error(msg);
            return true;
        }
        self.media.music_restarts_s.push(now);
        self.media.music_room_state = MusicRoomState::Loading;
        self.load_music_room();
        true
    }

    pub fn on_music_playback_changed(&mut self) {
        if self.media.playback.as_ref().is_some_and(|p| p.is_playing())
            && !self.media.music_home_sections.is_empty()
        {
            self.media.music_home_frozen = true;
        }
        let now = self.media.music_clock_s;
        let age_s = self
            .media
            .playback
            .as_ref()
            .and_then(|p| p.position_age_ms)
            .filter(|a| a.is_finite() && *a > 0.0)
            .unwrap_or(0.0)
            / 1000.0;
        self.media.music_playback_anchor_s = (now - age_s).max(0.0);
        self.media.sync_live_music_progress();

        if self.room == Room::Music && self.media.music_room_state == MusicRoomState::Running {
            self.load_music_player_state();
            if self.media.music_panel == Some(MusicPanel::Queue) || self.media.music_immersion {
                self.load_music_queue();
            }
        }
    }
}
