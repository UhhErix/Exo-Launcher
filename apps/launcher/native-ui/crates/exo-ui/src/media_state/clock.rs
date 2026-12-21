use super::*;

impl MediaState {
    pub fn apply_player_state_data(&mut self, data: &PlayerStateData) {
        self.music_track_uri = data.track_uri.clone();
        self.music_shuffle = data.shuffle;
        self.music_repeat = data.repeat;
        self.music_can_shuffle = data.can_shuffle;
        self.music_can_repeat = data.can_repeat;
        self.music_liked = data.liked;
        self.music_disliked = data.disliked.unwrap_or(false);
        self.music_can_video = data.can_video.unwrap_or(false);
        self.music_video = data.video.unwrap_or(false);
        if let Some(sp) = data.speed
            && sp > 0.0
        {
            self.music_speed = sp;
        }
        self.music_player_image = data.image.clone().filter(|s| !s.is_empty());
        self.music_player_title = data.title.clone().filter(|s| !s.is_empty());
        self.music_player_artists = data.artists.clone();
    }

    pub fn service_idx(service: MusicService) -> usize {
        match service {
            MusicService::Spotify => 0,
            MusicService::Apple => 1,
            MusicService::YouTube => 2,
        }
    }

    pub fn current_position_ms(&self) -> Option<f64> {
        if let Some(preview) = self.music_seek_preview_ms {
            return Some(preview);
        }
        let pb = self.playback.as_ref()?;
        music_position_ms(pb, self.music_playback_anchor_s, self.music_clock_s)
    }

    pub fn sleep_minutes_left(&self) -> Option<i64> {
        let deadline = self.music_sleep_deadline_ms?;
        let now = now_epoch_ms();
        if deadline <= now {
            return None;
        }
        Some(((deadline - now) as f64 / 60_000.0).round().max(1.0) as i64)
    }

    pub fn sync_live_music_progress(&self) {
        if !self.music_immersion
            || (self.music_immersion_chrome_faded.get() && self.music_seek_preview_ms.is_none())
        {
            return;
        }
        let pos_ms = self.current_position_ms();
        let dur_ms = self
            .playback
            .as_ref()
            .filter(|p| p.has_track())
            .and_then(|p| p.duration_ms);
        let frac = match (pos_ms, dur_ms) {
            (Some(p), Some(d)) if p.is_finite() && d > 0 => (p / d as f64).clamp(0.0, 1.0) as f32,
            _ => 0.0,
        };
        let pos_str = format_time_clock(pos_ms);
        if self.music_live_pos_text.get().as_ref() != pos_str.as_str() {
            self.music_live_pos_text.set(pos_str);
        }
        let rem_str = format_remaining_clock(pos_ms, dur_ms);
        if self.music_live_rem_text.get().as_ref() != rem_str.as_str() {
            self.music_live_rem_text.set(rem_str);
        }
        if !self.music_immersion_chrome_faded.get() {
            let imm_w = self.music_live_imm_width.get();
            let (imm_fill, imm_thumb) = slider_live_geometry_h(imm_w, frac, exo_kit::SLIDER_TRACK);
            if self.music_live_imm_fill.get() != imm_fill {
                self.music_live_imm_fill.set(imm_fill);
            }
            if self.music_live_imm_thumb.get() != imm_thumb {
                self.music_live_imm_thumb.set(imm_thumb);
            }
        }
    }
}

impl AppState {
    pub fn wake_immersion_controls(&self, tx: Option<&mut rune::Tx>) {
        self.media
            .music_immersion_last_activity_s
            .set(self.media.music_clock_s);
        let was_faded = self.media.music_immersion_chrome_faded.replace(false);
        self.media.music_live_imm_chrome_opacity.set(1.0);
        if was_faded {
            self.media.sync_live_music_progress();
        }
        if let Some(t) = tx
            && self.is_music_fullscreen()
        {
            t.wake_at_key(
                MUSIC_TICK_WAKE,
                self.media.music_clock_s + MUSIC_IMMERSION_CHROME_IDLE_S,
            );
        }
    }

    #[cfg(test)]
    pub fn music_tick(&mut self, now_s: f64) -> bool {
        self.music_tick_with_tx(now_s, None)
    }

    pub fn music_tick_with_tx(&mut self, now_s: f64, tx: Option<&mut rune::Tx>) -> bool {
        let prev_sec = self.media.music_clock_s.floor() as i64;
        self.media.music_clock_s = now_s;
        let mut redraw = false;
        let mut next_wake: Option<f64> = None;
        let mut schedule = |due: f64| {
            if due > now_s && next_wake.is_none_or(|cur| due < cur) {
                next_wake = Some(due);
            }
        };

        if let Some(deadline) = self.media.music_sleep_deadline_ms {
            let wall = now_epoch_ms();
            if wall >= deadline {
                self.media.music_sleep_deadline_ms = None;
                self.media.music_sleep_minutes = None;
                self.music_control("pause");
                redraw = true;
            } else {
                let remaining_s = (deadline - wall) as f64 / 1000.0;
                schedule(now_s + remaining_s);
                if self.room == Room::Music && self.media.music_panel == Some(MusicPanel::Sound) {
                    let cur_sec = now_s.floor() as i64;
                    if cur_sec / 60 != prev_sec / 60 {
                        redraw = true;
                    }
                    let rem_mod_s = ((deadline - wall) % 60_000) as f64 / 1000.0;
                    schedule(now_s + rem_mod_s.max(1.0));
                }
            }
        }

        if let Some((_, deadline)) = self.media.music_play_pending {
            if self.media.playback.as_ref().is_some_and(|p| p.is_playing()) {
                self.media.music_play_pending = None;
                redraw = true;
            } else if now_s >= deadline {
                self.media.music_play_pending = None;
                let msg = format!(
                    "{} didn’t start playing in time. Try again.",
                    self.media.music_service.label()
                );
                self.media.music_bar_failed = Some((msg.clone(), now_s + 8.0));
                self.media.music_page_failed = Some(msg);
                schedule(now_s + 8.0);
                redraw = true;
            } else {
                schedule(deadline);
            }
        }
        if let Some((_, until)) = self.media.music_bar_failed {
            if now_s >= until {
                self.media.music_bar_failed = None;
                redraw = true;
            } else {
                schedule(until);
            }
        }
        if let Some((_, _, _, until)) = self.media.music_track_feedback {
            if now_s >= until {
                self.media.music_track_feedback = None;
                redraw = true;
            } else {
                schedule(until);
            }
        }

        if self.room == Room::Music && self.media.music_room_state == MusicRoomState::Running {
            if self.media.music_home_loading && self.media.music_home_sections.is_empty() {
                let deadline = self.media.music_home_loading_since_s + MUSIC_HOME_LOAD_TIMEOUT_S;
                if now_s >= deadline {
                    self.fail_music_home_load(None);
                    redraw = true;
                } else {
                    schedule(deadline);
                }
            }
            let playing = self.media.playback.as_ref().is_some_and(|p| p.is_playing());
            let focused = self.chrome.window_focused;
            let reduced = self.effective_reduce_motion();
            if playing && focused && self.media.music_immersion {
                let progress_visible = !self.media.music_immersion_chrome_faded.get()
                    || self.media.music_seek_preview_ms.is_some();
                if progress_visible {
                    let cur_sec = now_s.floor() as i64;
                    if cur_sec != prev_sec || self.media.music_seek_preview_ms.is_some() {
                        self.media.sync_live_music_progress();
                    }
                    schedule(now_s.floor() + 1.0);
                }
            }
            if self.media.music_immersion {
                let fullscreen = self.is_music_fullscreen();
                let can_fade = focused
                    && self.media.music_immersion_drawer.is_none()
                    && self.media.music_menu.is_none()
                    && !self.media.music_seek_dragging
                    && !self.media.music_volume_dragging
                    && (fullscreen || (playing && !reduced));
                if can_fade {
                    let fade_at = self.media.music_immersion_last_activity_s.get()
                        + MUSIC_IMMERSION_CHROME_IDLE_S;
                    if now_s >= fade_at {
                        if !self.media.music_immersion_chrome_faded.replace(true) {
                            self.media.music_live_imm_chrome_opacity.set(0.0);
                            if fullscreen {
                                redraw = true;
                            }
                        }
                    } else {
                        if self.media.music_immersion_chrome_faded.replace(false) {
                            self.media.music_live_imm_chrome_opacity.set(1.0);
                            self.media.sync_live_music_progress();
                            if fullscreen {
                                redraw = true;
                            }
                        }
                        schedule(fade_at);
                    }
                } else if self.media.music_immersion_chrome_faded.replace(false) {
                    self.media.music_live_imm_chrome_opacity.set(1.0);
                    self.media.sync_live_music_progress();
                    if fullscreen {
                        redraw = true;
                    }
                }
            } else if self.media.music_immersion_chrome_faded.replace(false) {
                self.media.music_live_imm_chrome_opacity.set(1.0);
                self.media.sync_live_music_progress();
            }
            if playing && focused && self.media.music_immersion {
                if self.media.music_lyrics_synced && !self.media.music_lyrics_lines.is_empty() {
                    let pos_ms = self.media.current_position_ms();
                    let active = lyrics_active_index(&self.media.music_lyrics_lines, true, pos_ms);
                    if active != self.media.music_lyrics_scrolled_idx {
                        self.media.music_lyrics_scrolled_idx = active;
                        self.media.music_lyrics_scroll_pending = active.is_some();
                        redraw = true;
                    }
                    if let Some(pos_ms) = pos_ms {
                        let active_has_words = !reduced
                            && active
                                .and_then(|i| self.media.music_lyrics_lines.get(i))
                                .is_some_and(|l| !l.words.is_empty());
                        if active_has_words {
                            let mut any_sweeping = false;
                            let mut next_word_start: Option<f64> = None;
                            if let Some(idx) = active
                                && let Some(line) = self.media.music_lyrics_lines.get(idx)
                            {
                                for (wi, w) in line
                                    .words
                                    .iter()
                                    .take(self.media.music_live_word_colors.len())
                                    .enumerate()
                                {
                                    let col = lyric_word_color(w, pos_ms);
                                    let cur = self.media.music_live_word_colors[wi].get();
                                    if (cur.a - col.a).abs() >= 0.02
                                        || (cur.r - col.r).abs() >= 0.01
                                        || (cur.g - col.g).abs() >= 0.01
                                        || (cur.b - col.b).abs() >= 0.01
                                    {
                                        self.media.music_live_word_colors[wi].set(col);
                                    }
                                    if pos_ms >= w.start && pos_ms < w.end {
                                        any_sweeping = true;
                                    } else if w.start > pos_ms {
                                        next_word_start = Some(
                                            next_word_start.map_or(w.start, |cur| cur.min(w.start)),
                                        );
                                    }
                                }
                            }
                            if any_sweeping {
                                schedule(now_s + 0.10);
                            } else if let Some(next_ms) = next_word_start.or_else(|| {
                                self.media
                                    .music_lyrics_lines
                                    .iter()
                                    .map(|l| l.start)
                                    .find(|&ms| ms > pos_ms)
                            }) {
                                schedule(now_s + ((next_ms - pos_ms) / 1000.0).max(0.05));
                            }
                        } else if let Some(next_ms) = self
                            .media
                            .music_lyrics_lines
                            .iter()
                            .map(|l| l.start)
                            .find(|&ms| ms > pos_ms)
                        {
                            schedule(now_s + ((next_ms - pos_ms) / 1000.0).max(0.05));
                        }
                    }
                }
            } else {
                if !self.media.music_immersion && self.media.music_lyrics_scrolled_idx.is_some() {
                    self.media.music_lyrics_scrolled_idx = None;
                    self.media.music_lyrics_scroll_pending = false;
                }
                if playing
                    && focused
                    && self.media.music_panel == Some(MusicPanel::NowPlaying)
                    && self.media.music_lyrics_synced
                    && !self.media.music_lyrics_lines.is_empty()
                {
                    let pos_ms = self.media.current_position_ms();
                    let active = lyrics_active_index(&self.media.music_lyrics_lines, true, pos_ms);
                    if active != self.media.music_lyrics_active_idx {
                        self.media.music_lyrics_active_idx = active;
                        redraw = true;
                    }
                    if let Some(pos_ms) = pos_ms
                        && let Some(next_ms) = self
                            .media
                            .music_lyrics_lines
                            .iter()
                            .map(|l| l.start)
                            .find(|&ms| ms > pos_ms)
                    {
                        schedule(now_s + ((next_ms - pos_ms) / 1000.0).max(0.05));
                    }
                }
            }
        }
        if let Some(t) = tx {
            match next_wake {
                Some(due) => t.wake_at_key(MUSIC_TICK_WAKE, due),
                None => t.cancel_wake(MUSIC_TICK_WAKE),
            }
        }
        redraw
    }
}
