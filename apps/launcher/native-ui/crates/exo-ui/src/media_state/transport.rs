use super::*;

impl AppState {
    pub fn refresh_music_playback(&mut self) {
        self.load_music_playback();
    }

    pub fn music_seek_ms(&mut self, position_ms: f64) {
        if !position_ms.is_finite() {
            return;
        }
        let max_ms = self
            .media
            .playback
            .as_ref()
            .and_then(|p| p.duration_ms)
            .filter(|&d| d > 0)
            .map(|d| d as f64);
        let clamped = match max_ms {
            Some(dur) => position_ms.clamp(0.0, dur),
            None => position_ms.max(0.0),
        };
        if let Some(ref mut pb) = self.media.playback {
            pb.position_ms = Some(clamped.round() as i64);
            self.media.music_playback_anchor_s = self.media.music_clock_s;
        }
        self.media.music_seek_preview_ms = None;
        self.media.sync_live_music_progress();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, MusicControlReply>(
                METHOD_MUSIC_CONTROL,
                &json!({ "action": "seek", "positionMs": clamped }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(r) if r.ok => {
                            s.media.music_bar_failed = None;
                        }
                        other => {
                            let msg = non_empty_msg(other.ok().and_then(|r| r.message), || {
                                "This song can’t play from that position. Try another position."
                                    .into()
                            });
                            s.answers.stage(
                                "music-seek",
                                exo_kit::Answer::failed("Couldn't seek", &msg),
                            );
                            s.media.music_bar_failed = Some((msg, s.media.music_clock_s + 4.5));
                            s.refresh_music_playback();
                        }
                    });
                },
            );
        }
    }

    pub fn music_seek_by_ms(&mut self, delta_ms: f64) -> bool {
        if !delta_ms.is_finite() {
            return false;
        }
        let can_seek = self.media.playback.as_ref().is_some_and(|p| p.can_seek);
        if !can_seek {
            return false;
        }
        let Some(pos) = self.media.current_position_ms() else {
            return false;
        };
        self.music_seek_ms((pos + delta_ms).max(0.0));
        true
    }

    pub fn music_fallback_play_target(&self) -> Option<MusicFallbackPlay> {
        if let Some(ref last) = self.media.music_last_play_request
            && !last.is_empty()
        {
            if last.contains(":track:") {
                return Some(MusicFallbackPlay::Track {
                    uri: last.clone(),
                    title: self
                        .media
                        .music_player_title
                        .clone()
                        .unwrap_or_else(|| "Last played".into()),
                    artist: String::new(),
                    context: None,
                    index: None,
                });
            }
            return Some(MusicFallbackPlay::Context(last.clone()));
        }
        if let Some(t) = self
            .media
            .music_queue_history
            .iter()
            .find(|t| !t.uri.is_empty())
        {
            return Some(MusicFallbackPlay::Track {
                uri: t.uri.clone(),
                title: t.title.clone(),
                artist: t.artist_line(),
                context: None,
                index: None,
            });
        }
        match &self.media.music_nav {
            MusicNav::Songs => {
                if let Some((idx, t)) = self
                    .media
                    .music_songs_tracks
                    .iter()
                    .enumerate()
                    .find(|(_, t)| !t.uri.is_empty())
                {
                    return Some(MusicFallbackPlay::Track {
                        uri: t.uri.clone(),
                        title: t.title.clone(),
                        artist: t.artist_line(),
                        context: None,
                        index: Some(idx),
                    });
                }
            }
            MusicNav::Collection { uri, .. } => {
                if let Some(ref data) = self.media.music_page_data
                    && let Some((idx, t)) = data
                        .tracks
                        .iter()
                        .enumerate()
                        .find(|(_, t)| !t.uri.is_empty())
                {
                    return Some(MusicFallbackPlay::Track {
                        uri: t.uri.clone(),
                        title: t.title.clone(),
                        artist: t.artist_line(),
                        context: (!uri.is_empty()).then(|| uri.clone()),
                        index: Some(idx),
                    });
                }
                if !uri.is_empty() {
                    return Some(MusicFallbackPlay::Context(uri.clone()));
                }
            }
            MusicNav::Search => {
                if let Some(ref data) = self.media.music_page_data {
                    if let Some(t) = data.tracks.iter().find(|t| !t.uri.is_empty()) {
                        return Some(MusicFallbackPlay::Track {
                            uri: t.uri.clone(),
                            title: t.title.clone(),
                            artist: t.artist_line(),
                            context: None,
                            index: None,
                        });
                    }
                    if let Some(card) = data
                        .sections
                        .iter()
                        .flat_map(|sec| sec.items.iter())
                        .find(|c| !c.uri.is_empty() && c.kind != "folder")
                    {
                        return Some(MusicFallbackPlay::Card(card.clone()));
                    }
                }
            }
            _ => {}
        }
        if let Some(card) = self
            .media
            .music_recent
            .iter()
            .find(|c| !c.uri.is_empty() && c.kind != "folder")
        {
            return Some(MusicFallbackPlay::Card(card.clone()));
        }
        if let Some(card) = self
            .media
            .music_home_sections
            .iter()
            .flat_map(|sec| sec.items.iter())
            .find(|c| !c.uri.is_empty() && c.kind != "folder")
        {
            return Some(MusicFallbackPlay::Card(card.clone()));
        }
        if let Some(card) = self
            .media
            .music_library
            .iter()
            .find(|c| !c.uri.is_empty() && c.kind != "folder")
        {
            return Some(MusicFallbackPlay::Card(card.clone()));
        }
        None
    }

    pub fn music_transport_toggle(&mut self) {
        if self.media.playback.as_ref().is_some_and(|p| p.has_track()) {
            self.music_control("toggle");
            return;
        }
        let Some(target) = self.music_fallback_play_target() else {
            return;
        };
        let standalone = self.status == HostStatus::Standalone;
        match target {
            MusicFallbackPlay::Card(card) => {
                if standalone {
                    self.media.playback = Some(MusicPlayback {
                        provider: self.media.music_service.id().into(),
                        source: "session".into(),
                        status: "playing".into(),
                        title: card.title.clone(),
                        artist: card.subtitle.clone(),
                        can_play: true,
                        can_pause: true,
                        can_prev: true,
                        can_next: true,
                        ..Default::default()
                    });
                }
                self.music_play_card(&card);
            }
            MusicFallbackPlay::Track {
                uri,
                title,
                artist,
                context,
                index,
            } => {
                if standalone {
                    self.media.playback = Some(MusicPlayback {
                        provider: self.media.music_service.id().into(),
                        source: "session".into(),
                        status: "playing".into(),
                        title,
                        artist,
                        can_play: true,
                        can_pause: true,
                        can_prev: true,
                        can_next: true,
                        ..Default::default()
                    });
                }
                self.music_play_uri(&uri, context.as_deref(), index);
            }
            MusicFallbackPlay::Context(ctx) => {
                if standalone {
                    self.media.playback = Some(MusicPlayback {
                        provider: self.media.music_service.id().into(),
                        source: "session".into(),
                        status: "playing".into(),
                        title: self
                            .media
                            .music_player_title
                            .clone()
                            .unwrap_or_else(|| "Playing".into()),
                        can_play: true,
                        can_pause: true,
                        can_prev: true,
                        can_next: true,
                        ..Default::default()
                    });
                }
                self.music_play_context(&ctx);
            }
        }
    }

    pub fn music_control(&mut self, action: &str) {
        let wire_action = if action == "prev" { "previous" } else { action };
        let target = match wire_action {
            "previous" => "music-prev",
            "next" => "music-next",
            _ => "music-toggle",
        };
        self.answers.clear(target);
        self.media.music_bar_failed = None;
        self.media.music_page_failed = None;
        self.media.music_elsewhere_device_id = None;
        let was_playing = self.media.playback.as_ref().is_some_and(|p| p.is_playing());
        let starting = wire_action == "play" || (wire_action == "toggle" && !was_playing);
        let live_host = self.status != HostStatus::Standalone;
        if starting && live_host {
            self.media.music_play_pending = Some(("dock".into(), self.media.music_clock_s + 12.0));
        } else {
            self.media.music_play_pending = None;
        }
        if let Some(ref mut pb) = self.media.playback {
            match wire_action {
                "toggle" => {
                    if pb.is_playing() {
                        pb.status = "paused".into();
                    } else if !live_host {
                        pb.status = "playing".into();
                    }
                }
                "play" => {
                    if !live_host {
                        pb.status = "playing".into();
                    }
                }
                "pause" => pb.status = "paused".into(),
                _ => {}
            }
            if pb.is_playing() && !self.media.music_home_sections.is_empty() {
                self.media.music_home_frozen = true;
            }
        }
        #[cfg(windows)]
        self.update_music_taskbar();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, MusicControlReply>(
                METHOD_MUSIC_CONTROL,
                &json!({ "action": wire_action }),
                move |res| {
                    handle.update(move |s, _| {
                        let (control_ok, fail_msg) = match res {
                            Ok(r) if r.ok => (true, None),
                            Ok(r) => {
                                let another_device = r.cause.as_deref() == Some("another-device");
                                if another_device {
                                    s.media.music_elsewhere_device_id = r.device_id;
                                }
                                let msg =
                                    r.message.filter(|m| !m.trim().is_empty()).or_else(|| {
                                        if another_device {
                                            (s.room != Room::Music)
                                                .then(|| "Playing on another device.".into())
                                        } else {
                                            Some("Couldn’t control playback. Try again.".into())
                                        }
                                    });
                                (false, msg)
                            }
                            Err(_) => (false, Some("Couldn’t control playback. Try again.".into())),
                        };
                        if !control_ok {
                            s.media.music_play_pending = None;
                        }
                        if let Some(msg) = fail_msg {
                            s.media.music_bar_failed =
                                Some((msg.clone(), s.media.music_clock_s + 8.0));
                            s.media.music_page_failed = Some(msg.clone());
                            s.answers
                                .stage(target, exo_kit::Answer::failed("Couldn't play", msg));
                        }
                        if needs_music_playback_refresh(control_ok, s.media.playback.as_ref()) {
                            s.refresh_music_playback();
                        }
                    });
                },
            );
        }
    }

    #[cfg(windows)]
    pub(crate) fn update_music_taskbar(&self) {
        let buttons = if self.status == HostStatus::Connected && !self.reconnecting {
            crate::taskbar::Buttons::for_playback(self.media.playback.as_ref())
        } else {
            crate::taskbar::Buttons::default()
        };
        crate::taskbar::update(self.pc.owner_hwnd, buttons);
    }

    pub fn music_set_volume(&mut self, level: f64, muted: Option<bool>) {
        let Some(norm) = NormalizedVolume::new(level) else {
            return;
        };
        let prev_volume = self.media.music_volume;
        let prev_muted = self.media.music_muted;
        let clamped = norm.get();
        self.media.music_volume_gen = self.media.music_volume_gen.wrapping_add(1);
        let generation = self.media.music_volume_gen;
        self.media.music_volume = clamped;
        self.media.music_volume_known = true;
        if clamped > 0.0 {
            self.media.music_last_audible_volume = clamped;
        }
        if let Some(m) = muted {
            self.media.music_muted = m;
        } else {
            self.media.music_muted = clamped <= 0.0;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            let wire_level = if self.media.music_muted { 0.0 } else { clamped };
            let params = match muted {
                Some(true) => json!({ "level": 0.0 }),
                Some(false) => json!({ "level": wire_level }),
                None => json!({ "level": clamped }),
            };
            rpc.call::<_, MusicVolumeReply>(METHOD_MUSIC_VOLUME, &params, move |res| {
                handle.update(move |s, _| {
                    if s.media.music_volume_gen != generation {
                        return;
                    }
                    match res {
                        Ok(v) if v.ok => {
                            if !s.media.music_volume_dragging
                                && let Some(norm) = v.level.and_then(NormalizedVolume::new)
                            {
                                let lvl = norm.get();
                                s.media.music_volume = lvl;
                                s.media.music_volume_known = true;
                                s.media.music_muted = v.muted;
                                if lvl > 0.0 {
                                    s.media.music_last_audible_volume = lvl;
                                }
                            }
                        }
                        other => {
                            let msg = non_empty_msg(other.ok().and_then(|v| v.message), || {
                                "Couldn’t change music volume. Try again.".into()
                            });
                            if !s.media.music_volume_dragging {
                                s.media.music_volume = prev_volume;
                                s.media.music_muted = prev_muted;
                            }
                            s.media.music_bar_failed =
                                Some((msg.clone(), s.media.music_clock_s + 4.5));
                            s.answers.stage(
                                "music-volume",
                                exo_kit::Answer::failed("Couldn't set volume", msg),
                            );
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (prev_volume, prev_muted, generation);
    }

    pub fn music_step_volume_pct(&mut self, step_pct: i32) {
        let cur = if self.media.music_muted {
            0.0
        } else {
            self.media.music_volume * 100.0
        };
        let next = ((cur.round() as i32).saturating_add(step_pct).clamp(0, 100) as f64) / 100.0;
        self.music_set_volume(next, None);
    }

    pub fn music_toggle_mute(&mut self) {
        if self.media.music_muted || self.media.music_volume <= 0.001 {
            let restore = self.media.music_last_audible_volume.clamp(0.05, 1.0);
            self.music_set_volume(restore, Some(false));
        } else {
            self.media.music_last_audible_volume = self.media.music_volume;
            self.music_set_volume(0.0, Some(true));
        }
    }
}
