use crate::image_cache::bucket_dim;
use crate::native_media::{NativeMediaSession, NativeMediaSource, NativeMediaState};
use crate::state::{AppState, HostStatus, InputMode};
use exo_kit::{
    BG, Btn, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, GlassBackdrop, IconBtn,
    PAGE_GUTTER, PRESS_SCALE, RADIUS_CARD, RADIUS_PILL, RADIUS_SMALL, SPRING_BASE, SPRING_FLIGHT,
    SPRING_MOVE, SPRING_QUICK, TITLEBAR_HEIGHT, TRANSPARENT, apply_glass_over, fg_muted,
    focus_ring_color, hover_fill, icon_chevron_left, icon_chevron_right, icon_close, icon_maximize,
    icon_pause, icon_play, icon_volume, icon_volume_off, pressed_fill, spinner, subtle_fill,
    track_fill, type_control, type_small,
};
use exo_rpc::{StoreArt, StoreGame, StoreMedia, remote_art};
use rune::{
    Align, Cursor, El, Key, LiveRegion, SpringPair, SurfaceFit, Transition, col, el, row, text,
};
use rune_media::{Player, PlayerState};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShownMedia {
    Trailer(usize),
    Screenshot(usize),
}

pub enum RemoteImageStatus {
    Ready(rune::Image),
    Loading,
    Failed,
}

pub fn remote_image_status(s: &AppState, url: &str, max_dim: f32, scale: f32) -> RemoteImageStatus {
    if url.is_empty() || remote_art::parse_allowed_https(url).is_none() {
        return RemoteImageStatus::Failed;
    }
    let dim = bucket_dim(max_dim);
    let cache_key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(url));
    if s.images.borrow().is_failed(&cache_key) {
        return RemoteImageStatus::Failed;
    }
    if let Some(img) = s.remote_image_sized(url, max_dim, scale) {
        if img.error().is_some() {
            return RemoteImageStatus::Failed;
        }
        return RemoteImageStatus::Ready(img);
    }
    if s.images.borrow().is_failed(&cache_key) {
        return RemoteImageStatus::Failed;
    }
    if s.image_cache.is_some() && s.remote_cache_dir.is_none() {
        return RemoteImageStatus::Failed;
    }
    RemoteImageStatus::Loading
}

pub fn media_has_source(m: &StoreMedia) -> bool {
    m.av1.as_deref().is_some_and(|u| !u.is_empty())
        || m.hls.as_deref().is_some_and(|u| !u.is_empty())
}

pub fn preferred_trailer_url(m: &StoreMedia, use_hls_fallback: bool) -> Option<(&str, bool)> {
    let av1 = m.av1.as_deref().filter(|u| u.starts_with("https://"));
    let hls = m.hls.as_deref().filter(|u| u.starts_with("https://"));
    if !use_hls_fallback {
        if let Some(u) = av1 {
            return Some((u, false));
        }
        if let Some(u) = hls {
            return Some((u, true));
        }
        None
    } else {
        hls.map(|u| (u, true))
    }
}

pub fn thumb_of_screenshot(url: &str) -> String {
    let lower = url.to_ascii_lowercase();
    if let Some(pos) = lower.rfind(".1920x1080.jpg") {
        let mut out = String::with_capacity(url.len());
        out.push_str(&url[..pos]);
        out.push_str(".600x338.jpg");
        out.push_str(&url[pos + ".1920x1080.jpg".len()..]);
        out
    } else {
        url.to_string()
    }
}

#[cfg(test)]
pub fn default_shown_media(game: &StoreGame) -> Option<ShownMedia> {
    default_shown_media_for(game, true)
}

pub fn default_shown_media_for(game: &StoreGame, allow_trailers: bool) -> Option<ShownMedia> {
    if allow_trailers && let Some(idx) = game.media.iter().position(media_has_source) {
        return Some(ShownMedia::Trailer(idx));
    }
    if !game.screenshots.is_empty() {
        return Some(ShownMedia::Screenshot(0));
    }
    None
}

fn format_media_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".into();
    }
    let total = secs.floor() as u64;
    let mins = total / 60;
    let rem = total % 60;
    format!("{mins}:{rem:02}")
}

fn trailer_is_failed(s: &AppState) -> bool {
    if let Some(ref mf) = s.store_ext.trailer_mf {
        return mf.state() == NativeMediaState::Failed;
    }
    if let Some(ref p) = s.store_ext.trailer_player {
        return matches!(p.state(), PlayerState::Failed(_));
    }
    false
}

fn lightbox_card_transition() -> Transition {
    let enter = Transition::scale(0.98).combined(Transition::opacity());
    let exit = Transition::scale(0.98).combined(Transition::opacity());
    Transition::asymmetric(enter, exit).springs(SpringPair::new(SPRING_MOVE, SPRING_QUICK))
}

fn format_trailer_time_label(cur_time: f64, dur: f64, loading: bool) -> String {
    if loading && dur <= 0.0 {
        "Loading…".to_string()
    } else if dur > 0.0 {
        format!(
            "{} / {}",
            format_media_time(cur_time),
            format_media_time(dur)
        )
    } else {
        format_media_time(cur_time)
    }
}

impl AppState {
    pub fn store_trailer_snapshot(&self) -> (f64, f64, bool, bool) {
        if let Some(ref mf) = self.store_ext.trailer_mf {
            let st = mf.state();
            let cur_time = mf.time();
            let dur = mf.duration().unwrap_or(0.0);
            let playing = mf.is_playing();
            let loading = st == NativeMediaState::Loading && !self.store_ext.trailer_seen_frame;
            return (cur_time, dur, playing, loading);
        }
        if let Some(ref p) = self.store_ext.trailer_player {
            let st = p.state();
            let cur_time = p.time();
            let dur = p.duration().unwrap_or(0.0);
            let playing = p.is_playing();
            let loading = matches!(st, PlayerState::Loading) && !self.store_ext.trailer_seen_frame;
            return (cur_time, dur, playing, loading);
        }
        (0.0, 0.0, false, false)
    }

    pub fn store_trailer_wants_poll(&self) -> bool {
        if let Some(ref mf) = self.store_ext.trailer_mf {
            return matches!(
                mf.state(),
                NativeMediaState::Playing | NativeMediaState::Loading
            );
        }
        if let Some(ref p) = self.store_ext.trailer_player {
            return matches!(p.state(), PlayerState::Playing | PlayerState::Loading)
                || p.is_playing();
        }
        false
    }

    pub fn store_sync_trailer_live(&self) {
        let (cur_time, dur, _, loading) = self.store_trailer_snapshot();
        let label = format_trailer_time_label(cur_time, dur, loading);
        self.store_ext.trailer_time_live.set(label);
        let frac = if dur > 0.0 {
            (cur_time / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let track_w = self.store_ext.trailer_track_width.get().max(0.0);
        self.store_ext
            .trailer_progress_live
            .set([0.0, 0.0, frac * track_w, 4.0]);
    }

    pub fn store_stop_trailer(&mut self) {
        if let Some(ref p) = self.store_ext.trailer_player {
            p.pause();
        }
        if let Some(ref mf) = self.store_ext.trailer_mf {
            mf.stop();
        }
        self.store_ext.trailer_player = None;
        self.store_ext.trailer_mf = None;
        self.store_ext.trailer_playing = false;
        self.store_ext.trailer_seen_frame = false;
        self.store_ext.trailer_known_dur = 0.0;
        self.store_ext.trailer_using_hls_fallback = false;
        self.store_ext.trailer_a11y_sec.set(None);
        self.store_ext.trailer_a11y_last_commit.set(0.0);
        self.store_ext.trailer_time_live.set("0:00");
        self.store_ext
            .trailer_progress_live
            .set([0.0, 0.0, 0.0, 4.0]);
    }

    pub fn store_sync_trailer_for_game(&mut self) {
        self.store_stop_trailer();
        self.store_ext.trailer_resume = None;
        self.store_ext.lightbox_index = None;
        self.store_ext.lightbox_return_key = None;
        let allow_trailers = self.status != HostStatus::Standalone;
        let shown = self
            .store_game
            .as_ref()
            .and_then(|g| default_shown_media_for(g, allow_trailers));
        self.store_ext.shown_media = shown.clone();
        if let Some(ShownMedia::Trailer(idx)) = shown {
            self.store_start_trailer(idx);
        }
    }

    pub fn store_restore_trailer_on_return(&mut self) {
        if self.status == HostStatus::Standalone
            || self.store_ext.trailer_mf.is_some()
            || self.store_ext.trailer_player.is_some()
        {
            return;
        }
        let Some(ShownMedia::Trailer(idx)) = self.store_ext.shown_media else {
            return;
        };
        let Some(app_id) = self.store_game.as_ref().and_then(|g| {
            g.media
                .get(idx)
                .filter(|m| media_has_source(m))
                .map(|_| g.app_id.clone())
        }) else {
            return;
        };
        let resume = self
            .store_ext
            .trailer_resume
            .as_ref()
            .filter(|r| r.app_id == app_id && r.index == idx)
            .cloned();
        self.store_ext.trailer_resume = None;
        let pos = resume.as_ref().map(|r| r.position).filter(|&t| t > 0.05);
        let dur = resume.as_ref().map(|r| r.duration).filter(|&d| d > 0.0);
        self.store_start_trailer_with(idx, false, pos, dur);
    }

    pub fn store_restore_or_sync_media(&mut self) {
        let Some(ref g) = self.store_game else {
            return;
        };
        match self.store_ext.shown_media {
            Some(ShownMedia::Trailer(idx))
                if self.status != HostStatus::Standalone
                    && g.media.get(idx).is_some_and(media_has_source) =>
            {
                if self.store_ext.trailer_mf.is_none() && self.store_ext.trailer_player.is_none() {
                    self.store_restore_trailer_on_return();
                }
            }
            Some(ShownMedia::Screenshot(idx)) if idx < g.screenshots.len() => {}
            _ => self.store_sync_trailer_for_game(),
        }
    }

    pub fn store_select_media(&mut self, shown: ShownMedia) {
        if self.store_ext.shown_media.as_ref() == Some(&shown) {
            if let ShownMedia::Trailer(idx) = shown {
                if trailer_is_failed(self)
                    || (self.status != HostStatus::Standalone
                        && self.store_ext.trailer_mf.is_none()
                        && self.store_ext.trailer_player.is_none())
                {
                    self.store_retry_trailer(idx);
                } else if self.status != HostStatus::Standalone && !self.store_ext.trailer_playing {
                    self.store_toggle_trailer_play();
                }
            }
            return;
        }
        self.store_ext.trailer_resume = None;
        self.store_stop_trailer();
        self.store_ext.shown_media = Some(shown.clone());
        if let ShownMedia::Trailer(idx) = shown {
            self.store_start_trailer(idx);
        }
    }

    pub fn store_retry_trailer(&mut self, idx: usize) {
        self.store_ext.trailer_resume = None;
        self.store_stop_trailer();
        self.store_ext.trailer_retry_seq = self.store_ext.trailer_retry_seq.wrapping_add(1);
        self.store_ext.shown_media = Some(ShownMedia::Trailer(idx));
        self.store_start_trailer(idx);
    }

    pub fn store_start_trailer(&mut self, idx: usize) {
        let autoplay = !self.effective_reduce_motion();
        self.store_start_trailer_with(idx, autoplay, None, None);
    }

    pub fn store_start_trailer_with(
        &mut self,
        idx: usize,
        autoplay: bool,
        initial_seek: Option<f64>,
        initial_dur: Option<f64>,
    ) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let chosen = self
            .store_game
            .as_ref()
            .and_then(|g| g.media.get(idx))
            .and_then(|m| preferred_trailer_url(m, self.store_ext.trailer_using_hls_fallback))
            .map(|(u, is_hls)| (u.to_string(), is_hls));
        let Some((url, is_hls)) = chosen else {
            return;
        };
        let want_play = autoplay && !self.effective_reduce_motion();
        self.store_ext.trailer_using_hls_fallback = is_hls;
        self.store_ext.trailer_seen_frame = false;
        self.store_ext.trailer_known_dur = initial_dur
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(0.0);
        self.store_ext.trailer_a11y_sec.set(None);
        self.store_ext.trailer_a11y_last_commit.set(0.0);
        self.store_ext.trailer_time_live.set("Loading…");
        self.store_ext
            .trailer_progress_live
            .set([0.0, 0.0, 0.0, 4.0]);
        let source = NativeMediaSource::classify(&url, None);
        if source.uses_mf_dcomp() {
            let session = NativeMediaSession::start_with_options(
                source,
                self.store_ext.trailer_muted,
                want_play,
                initial_seek,
                initial_dur,
                self.store_ext.waker.clone(),
            );
            self.store_ext.trailer_playing = want_play;
            self.store_ext.trailer_mf = Some(Box::new(session));
            self.store_sync_trailer_live();
            return;
        }
        let player = Player::url(url);
        player.set_muted(self.store_ext.trailer_muted);
        if let Some(ref waker) = self.store_ext.waker {
            player.set_waker(waker.clone());
        }
        if let Some(seek_t) = initial_seek.filter(|t| t.is_finite() && *t > 0.05) {
            player.seek(seek_t);
        }
        if want_play {
            player.play();
            self.store_ext.trailer_playing = true;
        } else {
            self.store_ext.trailer_playing = false;
        }
        self.store_ext.trailer_player = Some(player);
        self.store_sync_trailer_live();
    }

    #[cfg(test)]
    pub fn store_poll_trailer_state(&mut self) -> bool {
        let now = self.clock_now();
        self.store_poll_trailer_state_at(now)
    }

    pub fn store_poll_trailer_state_at(&mut self, now: f64) -> bool {
        let mut changed = false;
        if let Some(ref p) = self.store_ext.trailer_player {
            if p.time() > 0.01 && !self.store_ext.trailer_seen_frame {
                self.store_ext.trailer_seen_frame = true;
                changed = true;
            }
            let dur = p.duration().unwrap_or(0.0);
            if dur > 0.0 && (dur - self.store_ext.trailer_known_dur).abs() > 0.5 {
                self.store_ext.trailer_known_dur = dur;
                changed = true;
            }
            match p.state() {
                PlayerState::Ended => {
                    if self.store_ext.trailer_playing {
                        self.store_ext.trailer_playing = false;
                        changed = true;
                    }
                }
                PlayerState::Failed(_) => {
                    if self.store_ext.trailer_playing {
                        self.store_ext.trailer_playing = false;
                        changed = true;
                    }
                    if !self.store_ext.trailer_using_hls_fallback
                        && let Some(ShownMedia::Trailer(idx)) = self.store_ext.shown_media
                        && self
                            .store_game
                            .as_ref()
                            .and_then(|g| g.media.get(idx))
                            .and_then(|m| preferred_trailer_url(m, true))
                            .is_some()
                    {
                        if let Some(ref old_p) = self.store_ext.trailer_player {
                            old_p.pause();
                        }
                        self.store_ext.trailer_player = None;
                        self.store_ext.trailer_using_hls_fallback = true;
                        self.store_start_trailer(idx);
                        return true;
                    }
                }
                _ => {}
            }
            if self.store_trailer_wants_poll() || changed {
                self.store_sync_trailer_live();
            }
        }
        if let Some(ref mf) = self.store_ext.trailer_mf {
            if mf.frames_rendered() > 0 && !self.store_ext.trailer_seen_frame {
                self.store_ext.trailer_seen_frame = true;
                changed = true;
            }
            let dur = mf.duration().unwrap_or(0.0);
            if dur > 0.0 && (dur - self.store_ext.trailer_known_dur).abs() > 0.5 {
                self.store_ext.trailer_known_dur = dur;
                changed = true;
            }
            match mf.state() {
                NativeMediaState::Ended => {
                    if self.store_ext.trailer_playing {
                        self.store_ext.trailer_playing = false;
                        changed = true;
                    }
                }
                NativeMediaState::Failed => {
                    if self.store_ext.trailer_playing {
                        self.store_ext.trailer_playing = false;
                        changed = true;
                    }
                    if !self.store_ext.trailer_using_hls_fallback
                        && let Some(ShownMedia::Trailer(idx)) = self.store_ext.shown_media
                        && self
                            .store_game
                            .as_ref()
                            .and_then(|g| g.media.get(idx))
                            .and_then(|m| preferred_trailer_url(m, true))
                            .is_some()
                    {
                        if let Some(ref old_mf) = self.store_ext.trailer_mf {
                            old_mf.stop();
                        }
                        self.store_ext.trailer_mf = None;
                        self.store_ext.trailer_using_hls_fallback = true;
                        self.store_start_trailer(idx);
                        return true;
                    }
                }
                _ => {}
            }
            if self.store_trailer_wants_poll() || changed {
                self.store_sync_trailer_live();
            }
        }
        let (cur_time, _, playing, _) = self.store_trailer_snapshot();
        let cur_sec = cur_time.floor().max(0.0) as u64;
        if changed {
            self.store_ext.trailer_a11y_sec.set(Some(cur_sec));
            self.store_ext.trailer_a11y_last_commit.set(now);
        } else if playing {
            let prev_sec = self.store_ext.trailer_a11y_sec.get();
            let last_commit = self.store_ext.trailer_a11y_last_commit.get();
            if prev_sec.is_none() {
                self.store_ext.trailer_a11y_sec.set(Some(cur_sec));
                self.store_ext.trailer_a11y_last_commit.set(now);
            } else if prev_sec != Some(cur_sec) && (now - last_commit >= 1.0 || now < last_commit) {
                self.store_ext.trailer_a11y_sec.set(Some(cur_sec));
                self.store_ext.trailer_a11y_last_commit.set(now);
                changed = true;
            }
        }
        changed
    }

    pub fn store_toggle_trailer_play(&mut self) {
        if let Some(ref p) = self.store_ext.trailer_player {
            if p.is_playing() {
                p.pause();
                self.store_ext.trailer_playing = false;
            } else {
                let at_end = matches!(p.state(), PlayerState::Ended)
                    || p.duration()
                        .is_some_and(|dur| dur > 0.0 && p.time() >= dur - 0.15);
                if at_end {
                    p.seek(0.0);
                }
                p.play();
                self.store_ext.trailer_playing = true;
            }
        } else if let Some(ref mf) = self.store_ext.trailer_mf {
            if mf.is_playing() {
                mf.pause();
                self.store_ext.trailer_playing = false;
            } else {
                mf.play();
                self.store_ext.trailer_playing = true;
            }
        } else if self.status != HostStatus::Standalone
            && let Some(ShownMedia::Trailer(idx)) = self.store_ext.shown_media
        {
            let resume = self.store_ext.trailer_resume.take().filter(|r| {
                r.index == idx
                    && self
                        .store_game
                        .as_ref()
                        .is_some_and(|g| g.app_id == r.app_id)
            });
            let pos = resume.as_ref().map(|r| r.position).filter(|&t| t > 0.05);
            let dur = resume.as_ref().map(|r| r.duration).filter(|&d| d > 0.0);
            self.store_start_trailer_with(idx, true, pos, dur);
        }
        let (cur_time, _, _, _) = self.store_trailer_snapshot();
        self.store_ext
            .trailer_a11y_sec
            .set(Some(cur_time.floor().max(0.0) as u64));
        self.store_ext
            .trailer_a11y_last_commit
            .set(self.clock_now());
        self.store_sync_trailer_live();
    }

    pub fn store_toggle_trailer_mute(&mut self) {
        self.store_ext.trailer_muted = !self.store_ext.trailer_muted;
        if let Some(ref p) = self.store_ext.trailer_player {
            p.set_muted(self.store_ext.trailer_muted);
        }
        if let Some(ref mf) = self.store_ext.trailer_mf {
            mf.set_muted(self.store_ext.trailer_muted);
        }
    }

    pub fn store_seek_trailer(&mut self, secs: f64) {
        let dur = self.store_trailer_snapshot().1;
        let clamped = if dur > 0.0 {
            secs.clamp(0.0, dur)
        } else {
            secs.max(0.0)
        };
        if let Some(ref p) = self.store_ext.trailer_player {
            p.seek(clamped);
        } else if let Some(ref mf) = self.store_ext.trailer_mf {
            mf.seek(clamped);
        }
        self.store_ext
            .trailer_a11y_sec
            .set(Some(clamped.floor().max(0.0) as u64));
        self.store_ext
            .trailer_a11y_last_commit
            .set(self.clock_now());
        let label = format_trailer_time_label(clamped, dur, false);
        self.store_ext.trailer_time_live.set(label);
        let frac = if dur > 0.0 {
            (clamped / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let track_w = self.store_ext.trailer_track_width.get().max(0.0);
        self.store_ext
            .trailer_progress_live
            .set([0.0, 0.0, frac * track_w, 4.0]);
    }

    pub fn store_retry_screenshot(&mut self) {
        let shot_idx = self
            .store_ext
            .lightbox_index
            .or(match self.store_ext.shown_media {
                Some(ShownMedia::Screenshot(idx)) => Some(idx),
                _ => None,
            });
        if let Some(url) = self
            .store_game
            .as_ref()
            .and_then(|g| shot_idx.and_then(|i| g.screenshots.get(i)))
            .cloned()
        {
            let mut images = self.images.borrow_mut();
            for max_dim in [1920.0, 1440.0, 320.0] {
                let dim = bucket_dim(max_dim);
                let key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(&url));
                images.remove(&key);
            }
            let thumb = thumb_of_screenshot(&url);
            if thumb != url {
                let dim = bucket_dim(320.0);
                let key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(&thumb));
                images.remove(&key);
            }
        }
        self.store_ext.screenshot_retry_seq = self.store_ext.screenshot_retry_seq.wrapping_add(1);
    }

    pub fn store_open_lightbox(&mut self, index: usize) {
        let return_key = self
            .store_game
            .as_ref()
            .map(|g| format!("sg-banner-{}", g.app_id));
        self.store_open_lightbox_from(index, return_key);
    }

    pub fn store_open_lightbox_from(&mut self, index: usize, return_key: Option<String>) {
        let len = self.store_game.as_ref().map_or(0, |g| g.screenshots.len());
        if len == 0 {
            return;
        }
        self.store_stop_trailer();
        let clamped = index.min(len - 1);
        self.store_ext.shown_media = Some(ShownMedia::Screenshot(clamped));
        self.store_ext.lightbox_index = Some(clamped);
        self.store_ext.lightbox_return_key = return_key;
        self.wake_top_bar_from_input();
    }

    pub fn store_close_lightbox(&mut self) {
        self.store_ext.lightbox_index = None;
        self.store_ext.lightbox_return_key = None;
        self.wake_top_bar_from_input();
    }

    pub fn store_step_lightbox(&mut self, delta: isize) {
        let len = self.store_game.as_ref().map_or(0, |g| g.screenshots.len());
        if len == 0 {
            return;
        }
        let Some(cur) = self.store_ext.lightbox_index else {
            return;
        };
        let next = (cur as isize + delta).rem_euclid(len as isize) as usize;
        self.store_ext.lightbox_index = Some(next);
        self.store_ext.shown_media = Some(ShownMedia::Screenshot(next));
    }
}

fn focus_ring_style(gamepad: bool) -> (f32, f32, rune::Color) {
    if gamepad {
        (2.0, 3.0, FG)
    } else {
        (FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
    }
}

fn trailer_control_strip(
    s: &AppState,
    playing: bool,
    muted: bool,
    cur_time: f64,
    dur: f64,
    loading: bool,
) -> El {
    let frac = if dur > 0.0 {
        (cur_time / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let time_label = format_trailer_time_label(cur_time, dur, loading);
    s.store_ext.trailer_time_live.set(time_label.clone());
    let track_w = s.store_ext.trailer_track_width.get().max(0.0);
    s.store_ext
        .trailer_progress_live
        .set([0.0, 0.0, frac * track_w, 4.0]);

    let play_btn = IconBtn::quiet(
        "sg-trailer-play",
        if playing {
            "Pause trailer"
        } else {
            "Play trailer"
        },
        if playing {
            icon_pause(13.0, FG)
        } else {
            icon_play(13.0, FG)
        },
    )
    .compact()
    .busy(loading && playing && cur_time <= 0.01 && dur <= 0.0)
    .on_press(|s: &mut AppState| s.store_toggle_trailer_play());

    let mute_btn = IconBtn::quiet(
        "sg-trailer-mute",
        if muted {
            "Unmute trailer"
        } else {
            "Mute trailer"
        },
        if muted {
            icon_volume_off(13.0, FG)
        } else {
            icon_volume(13.0, FG)
        },
    )
    .compact()
    .on_press(|s: &mut AppState| s.store_toggle_trailer_mute());

    let visual_track = el()
        .w_full()
        .h(4.0)
        .radius(RADIUS_PILL)
        .clip_rounded(RADIUS_PILL)
        .fill(track_fill())
        .on_layout_tx(|s: &mut AppState, rect, tx| {
            if rect[2] > 1.0 && (s.store_ext.trailer_track_width.get() - rect[2]).abs() > 0.5 {
                s.store_ext.trailer_track_width.set(rect[2]);
                s.store_sync_trailer_live();
            }
            tx.live_only();
        })
        .child(
            el().key("sg-trailer-fill")
                .pin(Some(0.0), Some(0.0), None, Some(0.0))
                .w((frac * track_w).max(0.0))
                .h(4.0)
                .radius(RADIUS_PILL)
                .fill(FG)
                .live_rect(&s.store_ext.trailer_progress_live),
        );

    let mut track = el()
        .key("sg-trailer-progress")
        .grow(1.0)
        .min_w(0.0)
        .h(24.0)
        .center_y()
        .label("Trailer position")
        .a11y_value(time_label.clone())
        .child(visual_track);

    if dur > 0.0 {
        track = track
            .role("slider")
            .range_value(cur_time, 0.0, dur)
            .range_step(5.0)
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .hit()
            .cursor(Cursor::Pointer)
            .on_drag(move |s: &mut AppState, drag, _tx| {
                if drag.cancelled() || drag.w <= 1.0 {
                    return;
                }
                let f = (drag.x / drag.w).clamp(0.0, 1.0) as f64;
                s.store_seek_trailer(f * dur);
            })
            .on_set_value(|s: &mut AppState, val, _tx| s.store_seek_trailer(val))
            .on_step(move |s: &mut AppState, delta, _tx| {
                let now_t = s.store_trailer_snapshot().0;
                let next = (now_t + delta as f64 * 5.0).clamp(0.0, dur);
                s.store_seek_trailer(next);
            })
            .on_step_limit(move |s: &mut AppState, max, _tx| {
                s.store_seek_trailer(if max { dur } else { 0.0 });
            });
    } else {
        track = track.role("progressbar").range_value(0.0, 0.0, 1.0);
    }

    let time_el = if loading && dur <= 0.0 {
        text("Loading…")
            .key("sg-trailer-time")
            .font(type_small())
            .color(FG.alpha(0.88))
    } else {
        let reserve = if dur >= 3600.0 {
            "9:59:59 / 9:59:59"
        } else if dur > 0.0 {
            "99:59 / 99:59"
        } else {
            "99:59"
        };
        text(reserve)
            .key("sg-trailer-time")
            .font(type_small().features("'tnum' 1"))
            .color(FG.alpha(0.88))
            .align(Align::End)
            .a11y_value(time_label)
            .live_text(&s.store_ext.trailer_time_live)
    };

    apply_glass_over(
        row()
            .key("sg-trailer-controls")
            .pin(Some(12.0), None, Some(12.0), Some(12.0))
            .h(40.0)
            .px(10.0)
            .gap(10.0)
            .center_y()
            .radius(RADIUS_PILL)
            .child(play_btn)
            .child(track)
            .child(time_el)
            .child(mute_btn),
        ExoGlass::ClearMedia,
        GlassBackdrop::from_media(!crate::shell::modal_scrim_active(s)),
    )
}

pub const MEDIA_STRIP_RESERVE: f32 = 100.0;

pub fn media_stage_max_height(window_height: f32, has_thumbs: bool) -> f32 {
    let win_h = if window_height > 0.0 {
        window_height
    } else {
        800.0
    };
    let strip_h = if has_thumbs { MEDIA_STRIP_RESERVE } else { 0.0 };
    let top_pad = TITLEBAR_HEIGHT + 12.0;
    let bottom_pad = 24.0;
    (win_h - top_pad - strip_h - bottom_pad).clamp(220.0, 820.0)
}

pub fn media_wait(window_height: f32) -> El {
    let max_stage_h = media_stage_max_height(window_height, true);
    let max_stage_w = (max_stage_h * 16.0 / 9.0).round();
    let stage = el()
        .key("sg-media-wait-stage")
        .role("status")
        .label("Loading media")
        .w_full()
        .max_w(max_stage_w)
        .aspect_ratio(16.0 / 9.0)
        .max_h(max_stage_h)
        .radius(RADIUS_CARD)
        .continuous_corners()
        .fill(subtle_fill());
    let strip = row().w_full().gap(8.0).children((0..8).map(|i| {
        el().key(format!("sg-thumb-wait-{i}"))
            .grow(1.0)
            .min_w(0.0)
            .h(81.0)
            .radius(RADIUS_SMALL)
            .continuous_corners()
            .fill(subtle_fill())
    }));
    col().w_full().gap(12.0).child(stage).child(strip)
}

pub fn media_viewer(s: &AppState, game: &StoreGame, scale: f32) -> El {
    let allow_trailers = s.status != HostStatus::Standalone;
    let shown = s
        .store_ext
        .shown_media
        .clone()
        .or_else(|| default_shown_media_for(game, allow_trailers));
    let flight_id = s
        .cover_flight_id
        .clone()
        .unwrap_or_else(|| format!("store:hero:{}", game.app_id));
    let gamepad = s.input_mode == InputMode::Gamepad;
    let (ring_w, ring_off, ring_col) = focus_ring_style(gamepad);

    let has_thumbs = game.media.iter().any(media_has_source) || !game.screenshots.is_empty();
    let max_stage_h = media_stage_max_height(s.chrome.window_height, has_thumbs);
    let max_stage_w = (max_stage_h * 16.0 / 9.0).round();

    let mut stage = el()
        .key(format!("sg-banner-{}", game.app_id))
        .w_full()
        .max_w(max_stage_w)
        .aspect_ratio(16.0 / 9.0)
        .max_h(max_stage_h)
        .radius(RADIUS_CARD)
        .continuous_corners();

    let mut art_surface = el()
        .key(format!("sg-banner-art-{}", game.app_id))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(RADIUS_CARD)
        .continuous_corners()
        .clip_rounded(RADIUS_CARD)
        .matched(flight_id)
        .motion(SPRING_FLIGHT);

    let mut stage_overlays: Vec<El> = Vec::new();

    match &shown {
        Some(ShownMedia::Trailer(idx)) => {
            let trailer_idx = *idx;
            if let Some(m) = game.media.get(trailer_idx) {
                let poster_img = s.remote_image_sized(&m.thumb, 1440.0, scale);
                let player_ref = s.store_ext.trailer_player.as_ref();
                let player_state = player_ref.map(Player::state);
                let mf_ref = s.store_ext.trailer_mf.as_ref();
                let mf_state = mf_ref.map(|mf| mf.state());
                let failed = matches!(player_state, Some(PlayerState::Failed(_)))
                    || matches!(mf_state, Some(NativeMediaState::Failed));

                let trailer_scrim = || {
                    el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                        .h(180.0)
                        .linear_gradient(
                            std::f32::consts::PI,
                            [(0.0, BG.alpha(0.0)), (1.0, BG.alpha(0.76))],
                        )
                };

                if s.status == HostStatus::Standalone {
                    if let Some(ref img) = poster_img {
                        art_surface = art_surface
                            .pixels_fit(img.pixels(), SurfaceFit::Fill)
                            .child(trailer_scrim());
                    } else {
                        art_surface = art_surface.fill(BG);
                    }
                    stage_overlays.push(
                        el().key("sg-trailer-standalone")
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .center()
                            .child(apply_glass_over(
                                el().px(14.0).py(8.0).radius(RADIUS_PILL).child(
                                    text("Trailers aren’t available in offline preview.")
                                        .font(type_small())
                                        .color(FG),
                                ),
                                ExoGlass::ClearMedia,
                                GlassBackdrop::from_media(
                                    poster_img.is_some() && !crate::shell::modal_scrim_active(s),
                                ),
                            )),
                    );
                } else if let Some(mf) = mf_ref
                    && !failed
                {
                    let st = mf_state.unwrap_or(NativeMediaState::Loading);
                    let cur_time = mf.time();
                    let dur = mf.duration().unwrap_or(0.0);
                    let frame_ready = s.store_ext.trailer_seen_frame || mf.frames_rendered() > 0;
                    art_surface = art_surface.fill(BG).child(
                        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .native_surface(mf.surface(), SurfaceFit::Fit),
                    );
                    if !frame_ready {
                        let mut cover = el()
                            .key("sg-trailer-cover")
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .fill(BG);
                        if let Some(ref img) = poster_img {
                            cover = cover.pixels_fit(img.pixels(), SurfaceFit::Fill);
                        }
                        art_surface = art_surface.child(cover);
                    }
                    art_surface = art_surface.child(trailer_scrim());
                    let playing = mf.is_playing();
                    stage_overlays.push(trailer_control_strip(
                        s,
                        playing,
                        s.store_ext.trailer_muted,
                        cur_time,
                        dur,
                        st == NativeMediaState::Loading && !frame_ready,
                    ));
                } else if let Some(player) = player_ref
                    && !failed
                {
                    let cur_time = player.time();
                    let dur = player.duration().unwrap_or(0.0);
                    let is_loading = matches!(player_state, Some(PlayerState::Loading));
                    let show_cover = is_loading
                        || (!s.store_ext.trailer_seen_frame
                            && !matches!(player_state, Some(PlayerState::Ended)));
                    art_surface = art_surface.fill(BG).child(
                        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .video(player, SurfaceFit::Fit),
                    );
                    if show_cover {
                        let mut cover = el()
                            .key("sg-trailer-cover")
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .fill(BG);
                        if let Some(ref img) = poster_img {
                            cover = cover.pixels_fit(img.pixels(), SurfaceFit::Fill);
                        }
                        art_surface = art_surface.child(cover);
                    }
                    art_surface = art_surface.child(trailer_scrim());
                    let playing = player.is_playing();
                    stage_overlays.push(trailer_control_strip(
                        s,
                        playing,
                        s.store_ext.trailer_muted,
                        cur_time,
                        dur,
                        is_loading && !s.store_ext.trailer_seen_frame,
                    ));
                } else if failed {
                    if let Some(ref img) = poster_img {
                        art_surface = art_surface
                            .pixels_fit(img.pixels(), SurfaceFit::Fill)
                            .child(
                                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                    .fill(BG.alpha(0.64)),
                            );
                    } else {
                        art_surface = art_surface.fill(BG);
                    }
                    stage_overlays.push(
                        col()
                            .key("sg-trailer-error")
                            .role("alert")
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .center()
                            .gap(10.0)
                            .child(
                                text("Trailer couldn’t load.")
                                    .font(type_control())
                                    .color(FG),
                            )
                            .child(
                                Btn::secondary("sg-trailer-retry", "Try again")
                                    .glass(
                                        poster_img.is_some()
                                            && !crate::shell::modal_scrim_active(s),
                                    )
                                    .on_press(move |s: &mut AppState| {
                                        s.store_retry_trailer(trailer_idx);
                                    }),
                            ),
                    );
                } else {
                    if let Some(ref img) = poster_img {
                        art_surface = art_surface
                            .pixels_fit(img.pixels(), SurfaceFit::Fill)
                            .child(trailer_scrim());
                    } else {
                        art_surface = art_surface.fill(BG);
                    }
                    let (resume_t, resume_d) = s
                        .store_ext
                        .trailer_resume
                        .as_ref()
                        .filter(|r| r.app_id == game.app_id && r.index == trailer_idx)
                        .map(|r| (r.position, r.duration))
                        .unwrap_or((0.0, 0.0));
                    stage_overlays.push(trailer_control_strip(
                        s,
                        false,
                        s.store_ext.trailer_muted,
                        resume_t,
                        resume_d,
                        false,
                    ));
                }
            } else {
                art_surface = art_surface.fill(BG);
            }
        }
        Some(ShownMedia::Screenshot(idx)) => {
            let shot_idx = *idx;
            if let Some(url) = game.screenshots.get(shot_idx) {
                match remote_image_status(s, url, 1440.0, scale) {
                    RemoteImageStatus::Ready(img) => {
                        art_surface = art_surface.pixels_fit(img.pixels(), SurfaceFit::Fill);
                        let mut expand_badge = apply_glass_over(
                            el().pin(None, None, Some(12.0), Some(12.0))
                                .size(32.0, 32.0)
                                .radius(RADIUS_PILL)
                                .center()
                                .child(icon_maximize(14.0, FG)),
                            ExoGlass::ClearMedia,
                            GlassBackdrop::from_media(!crate::shell::modal_scrim_active(s)),
                        );
                        if !gamepad {
                            expand_badge = expand_badge.group_opacity(0.0, 1.0);
                        }
                        stage_overlays.push(expand_badge);
                        let opener_key = format!("sg-banner-{}", game.app_id);
                        stage = stage
                            .role("button")
                            .label("View screenshot full screen")
                            .focusable(true)
                            .focus_ring(ring_w, ring_off, ring_col)
                            .hit()
                            .cursor(Cursor::Pointer)
                            .hover_group()
                            .press_on_down()
                            .press_scale(PRESS_SCALE)
                            .hover_motion(SPRING_QUICK, SPRING_BASE)
                            .on_press(move |s: &mut AppState| {
                                s.store_open_lightbox_from(shot_idx, Some(opener_key.clone()));
                            });
                    }
                    RemoteImageStatus::Failed => {
                        art_surface = art_surface.fill(BG);
                        stage_overlays.push(
                            col()
                                .key("sg-stage-shot-error")
                                .role("alert")
                                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                .center()
                                .gap(10.0)
                                .child(
                                    text("Screenshot couldn’t load.")
                                        .font(type_control())
                                        .color(FG),
                                )
                                .child(
                                    Btn::secondary("sg-stage-shot-retry", "Try again")
                                        .on_press(|s: &mut AppState| s.store_retry_screenshot()),
                                ),
                        );
                    }
                    RemoteImageStatus::Loading => {
                        art_surface = art_surface.fill(BG);
                        let opener_key = format!("sg-banner-{}", game.app_id);
                        stage_overlays.push(
                            el().key("sg-stage-shot-loading")
                                .role("status")
                                .label("Loading screenshot")
                                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                .center()
                                .child(spinner("sg-stage-shot-spinner", 20.0, fg_muted())),
                        );
                        stage = stage
                            .role("button")
                            .label("View screenshot full screen")
                            .focusable(true)
                            .focus_ring(ring_w, ring_off, ring_col)
                            .hit()
                            .cursor(Cursor::Pointer)
                            .hover_group()
                            .press_on_down()
                            .press_scale(PRESS_SCALE)
                            .hover_motion(SPRING_QUICK, SPRING_BASE)
                            .on_press(move |s: &mut AppState| {
                                s.store_open_lightbox_from(shot_idx, Some(opener_key.clone()));
                            });
                    }
                }
            } else {
                art_surface = art_surface.fill(BG);
            }
        }
        None => {
            let fallback_url = game
                .header
                .as_deref()
                .or_else(|| game.art.as_ref().and_then(StoreArt::best_hero))
                .map(ToString::to_string)
                .unwrap_or_else(|| StoreArt::steam_url(&game.app_id, "hero"));
            if let Some(img) = s.remote_image_sized(&fallback_url, 1440.0, scale) {
                art_surface = art_surface.pixels_fit(img.pixels(), SurfaceFit::Fill);
            } else {
                art_surface = art_surface.fill(BG);
            }
        }
    }

    stage = stage.child(art_surface).children(stage_overlays);

    let mut thumbs: Vec<El> = Vec::new();
    for (i, m) in game.media.iter().enumerate() {
        if !media_has_source(m) {
            continue;
        }
        let selected = matches!(shown, Some(ShownMedia::Trailer(cur)) if cur == i);
        let thumb_img = s.remote_image_sized(&m.thumb, 320.0, scale);
        let mut art = el()
            .size(144.0, 81.0)
            .radius(RADIUS_SMALL)
            .continuous_corners()
            .clip_rounded(RADIUS_SMALL);
        if let Some(img) = thumb_img {
            art = art.pixels_fit(img.pixels(), SurfaceFit::Fill);
        } else {
            art = art.fill(BG);
        }
        art = art.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .child(
                    el().size(28.0, 28.0)
                        .radius(RADIUS_PILL)
                        .center()
                        .fill(BG.alpha(0.58))
                        .child(icon_play(14.0, FG)),
                ),
        );
        if !selected {
            art = art.dim(0.45);
        }
        let indicator = el()
            .w(if selected { 28.0 } else { 0.0 })
            .h(3.0)
            .radius(RADIUS_PILL)
            .fill(if selected { FG } else { TRANSPARENT })
            .motion(SPRING_QUICK);
        let btn = col()
            .key(format!("sg-thumb-trailer-{i}"))
            .role("option")
            .label(format!("Show trailer {}", i + 1))
            .checked(selected)
            .focus_selected(selected)
            .focusable(true)
            .focus_ring(ring_w, ring_off, ring_col)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .gap(4.0)
            .items_center()
            .radius(RADIUS_SMALL)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press(move |s: &mut AppState| {
                s.store_select_media(ShownMedia::Trailer(i));
            })
            .child(art)
            .child(indicator);
        thumbs.push(btn);
    }

    for (i, shot) in game.screenshots.iter().enumerate() {
        let selected = matches!(shown, Some(ShownMedia::Screenshot(cur)) if cur == i);
        let small = thumb_of_screenshot(shot);
        let thumb_img = match remote_image_status(s, &small, 320.0, scale) {
            RemoteImageStatus::Ready(img) => Some(img),
            RemoteImageStatus::Failed if small != *shot => s.remote_image_sized(shot, 320.0, scale),
            _ => None,
        };
        let mut art = el()
            .size(144.0, 81.0)
            .radius(RADIUS_SMALL)
            .continuous_corners()
            .clip_rounded(RADIUS_SMALL);
        if let Some(img) = thumb_img {
            art = art.pixels_fit(img.pixels(), SurfaceFit::Fill);
        } else {
            art = art.fill(BG);
        }
        if !selected {
            art = art.dim(0.45);
        }
        let indicator = el()
            .w(if selected { 28.0 } else { 0.0 })
            .h(3.0)
            .radius(RADIUS_PILL)
            .fill(if selected { FG } else { TRANSPARENT })
            .motion(SPRING_QUICK);
        let btn = col()
            .key(format!("sg-thumb-shot-{i}"))
            .role("option")
            .label(format!("Show screenshot {}", i + 1))
            .checked(selected)
            .focus_selected(selected)
            .focusable(true)
            .focus_ring(ring_w, ring_off, ring_col)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .gap(4.0)
            .items_center()
            .radius(RADIUS_SMALL)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press(move |s: &mut AppState| {
                s.store_select_media(ShownMedia::Screenshot(i));
            })
            .child(art)
            .child(indicator);
        thumbs.push(btn);
    }

    let mut wrap = col().w_full().gap(12.0).child(stage);
    if !thumbs.is_empty() {
        let fade_right = if thumbs.len() > 5 { 24.0 } else { 0.0 };
        wrap = wrap.child(
            row()
                .key("sg-media-strip")
                .role("listbox")
                .label("Trailers and screenshots")
                .focus_group()
                .w_full()
                .gap(8.0)
                .scroll_x()
                .clip_fade_linear(0.0, 0.0, fade_right, 0.0)
                .children(thumbs),
        );
    }
    wrap
}

pub fn lightbox_image_size(
    win_w: f32,
    win_h: f32,
    has_nav: bool,
    aspect: Option<f32>,
) -> (f32, f32) {
    let horiz_reserve = if has_nav { 168.0 } else { 48.0 };
    let vert_reserve = TITLEBAR_HEIGHT + 108.0;
    let avail_w = (win_w - horiz_reserve).clamp(320.0, 1520.0);
    let avail_h = (win_h - vert_reserve).clamp(200.0, 855.0);
    let ratio = aspect.unwrap_or(16.0 / 9.0).clamp(0.5, 3.0);
    if avail_w / ratio <= avail_h {
        (avail_w.round(), (avail_w / ratio).round().max(160.0))
    } else {
        ((avail_h * ratio).round().max(240.0), avail_h.round())
    }
}

pub fn lightbox_layers(s: &AppState, scale: f32) -> Vec<El> {
    let Some(idx) = s.store_ext.lightbox_index else {
        return Vec::new();
    };
    let Some(ref game) = s.store_game else {
        return Vec::new();
    };
    let Some(url) = game.screenshots.get(idx) else {
        return Vec::new();
    };
    let total = game.screenshots.len();
    let img_status = remote_image_status(s, url, 1920.0, scale);

    if total > 1 {
        let prev_idx = (idx + total - 1) % total;
        let next_idx = (idx + 1) % total;
        if let Some(prev_url) = game.screenshots.get(prev_idx) {
            let _ = s.remote_image_sized(prev_url, 1920.0, scale);
        }
        if next_idx != prev_idx
            && let Some(next_url) = game.screenshots.get(next_idx)
        {
            let _ = s.remote_image_sized(next_url, 1920.0, scale);
        }
    }

    let win_w = s.store_viewport_width();
    let win_h = if s.chrome.window_height > 0.0 {
        s.chrome.window_height
    } else {
        800.0
    };
    let img_aspect = match &img_status {
        RemoteImageStatus::Ready(loaded) => loaded
            .size()
            .filter(|&[w, h]| w > 0 && h > 0)
            .map(|[w, h]| w as f32 / h as f32),
        _ => None,
    };
    let (box_w, box_h) = lightbox_image_size(win_w, win_h, total > 1, img_aspect);

    let mut image_box = el()
        .key(format!(
            "store-lightbox-img-{idx}-{}",
            s.store_ext.screenshot_retry_seq
        ))
        .w(box_w)
        .h(box_h)
        .radius(RADIUS_CARD)
        .continuous_corners()
        .clip_rounded(RADIUS_CARD)
        .hit()
        .transition(lightbox_card_transition());

    match img_status {
        RemoteImageStatus::Ready(loaded) => {
            image_box = image_box.pixels_fit(loaded.pixels(), SurfaceFit::Fit);
        }
        RemoteImageStatus::Failed => {
            image_box = image_box.fill(BG).center().child(
                col()
                    .key("store-lightbox-error")
                    .role("alert")
                    .center()
                    .gap(12.0)
                    .child(
                        text("Screenshot couldn’t load.")
                            .font(type_control())
                            .color(FG),
                    )
                    .child(
                        Btn::secondary("store-lightbox-retry", "Try again")
                            .on_press(|s: &mut AppState| s.store_retry_screenshot()),
                    ),
            );
        }
        RemoteImageStatus::Loading => {
            image_box = image_box.fill(BG).center().child(
                col()
                    .role("status")
                    .label("Loading screenshot")
                    .center()
                    .gap(10.0)
                    .child(spinner("store-lightbox-spinner", 22.0, fg_muted()))
                    .child(
                        text("Loading screenshot…")
                            .font(type_control())
                            .color(fg_muted()),
                    ),
            );
        }
    }

    let lb_glass = !crate::shell::modal_scrim_active(s);
    let lb_backdrop = GlassBackdrop::from_media(lb_glass);
    let counter = apply_glass_over(
        el().key("store-lightbox-counter")
            .role("status")
            .live_region(LiveRegion::Polite)
            .h(34.0)
            .px(14.0)
            .center()
            .radius(RADIUS_PILL)
            .child(
                text(format!("{} / {}", idx + 1, total))
                    .font(type_control())
                    .color(FG),
            ),
        ExoGlass::Control,
        lb_backdrop,
    );

    let close_btn = IconBtn::secondary(
        "store-lightbox-close",
        "Close screenshot viewer",
        icon_close(16.0, FG),
    )
    .glass(lb_glass)
    .on_press(|s: &mut AppState| s.store_close_lightbox())
    .autofocus();

    let header_row = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(el().size(36.0, 1.0))
        .child(counter)
        .child(close_btn);

    let mut stage_row = row().center_y().gap(16.0);
    if total > 1 {
        let prev = IconBtn::secondary(
            "store-lightbox-prev",
            "Show previous screenshot",
            icon_chevron_left(18.0, FG),
        )
        .glass(lb_glass)
        .on_press(|s: &mut AppState| s.store_step_lightbox(-1));
        let next = IconBtn::secondary(
            "store-lightbox-next",
            "Show next screenshot",
            icon_chevron_right(18.0, FG),
        )
        .glass(lb_glass)
        .on_press(|s: &mut AppState| s.store_step_lightbox(1));
        stage_row = stage_row.child(prev).child(image_box).child(next);
    } else {
        stage_row = stage_row.child(image_box);
    }

    let return_key = s
        .store_ext
        .lightbox_return_key
        .clone()
        .unwrap_or_else(|| format!("sg-banner-{}", game.app_id));

    let modal = col()
        .key("store-lightbox-stage")
        .role("dialog")
        .label("Screenshot viewer")
        .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
        .px(PAGE_GUTTER)
        .py(16.0)
        .gap(12.0)
        .justify_between()
        .items_center()
        .modal(true, |s: &mut AppState| s.store_close_lightbox())
        .modal_live(["top-bar", "top-bar-drag-strip"])
        .modal_scrim(BG.alpha(0.84))
        .focus_return(return_key)
        .on_pointer_move_local(|s: &mut AppState, p, tx| {
            s.note_top_bar_pointer_move(p.window_y, tx);
        })
        .on_background_press(|s: &mut AppState| s.store_close_lightbox())
        .on_key(|s: &mut AppState, ev, _| {
            s.wake_top_bar_from_input();
            match ev.key {
                Key::Escape => {
                    s.store_close_lightbox();
                    true
                }
                Key::Left => {
                    s.store_step_lightbox(-1);
                    true
                }
                Key::Right => {
                    s.store_step_lightbox(1);
                    true
                }
                _ => false,
            }
        })
        .child(header_row)
        .child(el().grow(1.0).min_h(0.0).w_full().center().child(stage_row))
        .child(el().h(12.0));

    vec![modal]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_cache::CacheRoom;
    use exo_rpc::StoreMedia;

    #[test]
    fn thumb_of_screenshot_rewrites_full_hd_suffix() {
        assert_eq!(
            thumb_of_screenshot(
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1091500/ss_abc.1920x1080.jpg?t=1"
            ),
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1091500/ss_abc.600x338.jpg?t=1"
        );
        assert_eq!(
            thumb_of_screenshot("https://shared.fastly.steamstatic.com/other.jpg"),
            "https://shared.fastly.steamstatic.com/other.jpg"
        );
    }

    #[test]
    fn default_shown_media_prefers_av1_or_hls_trailer_and_skips_in_standalone() {
        let game = StoreGame {
            media: vec![
                StoreMedia {
                    thumb: "t0".into(),
                    hls: None,
                    av1: None,
                },
                StoreMedia {
                    thumb: "t1".into(),
                    hls: None,
                    av1: Some("https://video.fastly.steamstatic.com/a.mpd".into()),
                },
            ],
            screenshots: vec!["https://shared.fastly.steamstatic.com/s0.jpg".into()],
            ..Default::default()
        };
        assert_eq!(default_shown_media(&game), Some(ShownMedia::Trailer(1)));
        assert_eq!(
            default_shown_media_for(&game, false),
            Some(ShownMedia::Screenshot(0))
        );

        let av1_and_hls = StoreMedia {
            thumb: "t".into(),
            av1: Some("https://video.fastly.steamstatic.com/a.mpd".into()),
            hls: Some("https://video.fastly.steamstatic.com/a.m3u8".into()),
        };
        assert_eq!(
            preferred_trailer_url(&av1_and_hls, false),
            Some(("https://video.fastly.steamstatic.com/a.mpd", false))
        );
        assert_eq!(
            preferred_trailer_url(&av1_and_hls, true),
            Some(("https://video.fastly.steamstatic.com/a.m3u8", true))
        );

        let shots_only = StoreGame {
            screenshots: vec!["s0".into()],
            ..Default::default()
        };
        assert_eq!(
            default_shown_media(&shots_only),
            Some(ShownMedia::Screenshot(0))
        );
        assert_eq!(default_shown_media(&StoreGame::default()), None);
        assert_eq!(format_media_time(75.2), "1:15");
    }

    #[test]
    fn lightbox_steps_wraps_and_fits_window_bounds() {
        let mut s = AppState::with_demo_games();
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "1091500".into(),
            screenshots: vec![
                "https://shared.fastly.steamstatic.com/a.jpg".into(),
                "https://shared.fastly.steamstatic.com/b.jpg".into(),
                "https://shared.fastly.steamstatic.com/c.jpg".into(),
            ],
            ..Default::default()
        });
        s.store_open_lightbox(0);
        assert_eq!(s.store_ext.lightbox_index, Some(0));
        s.store_step_lightbox(-1);
        assert_eq!(s.store_ext.lightbox_index, Some(2));
        s.store_step_lightbox(1);
        assert_eq!(s.store_ext.lightbox_index, Some(0));
        s.store_close_lightbox();
        assert_eq!(s.store_ext.lightbox_index, None);

        let (w_small, h_small) = lightbox_image_size(1280.0, 800.0, true, None);
        assert!(w_small <= 1280.0 - 168.0);
        assert!(h_small <= 800.0 - TITLEBAR_HEIGHT - 108.0);

        let (w_hd, h_hd) = lightbox_image_size(1920.0, 1080.0, true, None);
        assert!(w_hd <= 1520.0);
        assert!(h_hd <= 855.0);
    }

    #[test]
    fn standalone_sync_never_selects_unplayable_trailer() {
        let mut s = AppState::with_demo_games();
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "1091500".into(),
            media: vec![StoreMedia {
                thumb: "https://shared.fastly.steamstatic.com/t.jpg".into(),
                hls: Some("https://video.fastly.steamstatic.com/a.m3u8".into()),
                av1: Some("https://video.fastly.steamstatic.com/a.mpd".into()),
            }],
            screenshots: vec!["https://shared.fastly.steamstatic.com/s.jpg".into()],
            ..Default::default()
        });
        s.store_sync_trailer_for_game();
        assert_eq!(s.store_ext.shown_media, Some(ShownMedia::Screenshot(0)));
        assert!(s.store_ext.trailer_player.is_none());
        assert!(s.store_ext.trailer_mf.is_none());
    }

    #[test]
    fn failed_screenshot_is_detected_and_cleared_on_retry() {
        let mut s = AppState::with_demo_games();
        let url = "https://shared.fastly.steamstatic.com/broken.jpg";
        let other_url = "https://shared.fastly.steamstatic.com/other.jpg";
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "1091500".into(),
            screenshots: vec![url.into()],
            ..Default::default()
        });
        s.store_ext.shown_media = Some(ShownMedia::Screenshot(0));

        let dim = bucket_dim(1920.0);
        let key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(url));
        let other_key = format!(
            "rem:{}@{dim:.0}",
            remote_art::canonical_cache_key(other_url)
        );
        {
            let mut images = s.images.borrow_mut();
            images.insert(key, None, CacheRoom::Store, dim, 1.0);
            images.insert(other_key.clone(), None, CacheRoom::Store, dim, 1.0);
        }
        assert!(matches!(
            remote_image_status(&s, url, 1920.0, 1.0),
            RemoteImageStatus::Failed
        ));
        s.store_retry_screenshot();
        assert!(!matches!(
            remote_image_status(&s, url, 1920.0, 1.0),
            RemoteImageStatus::Failed
        ));
        assert!(
            s.images.borrow().is_failed(&other_key),
            "retrying one screenshot must not evict unrelated Store room cache entries"
        );
    }

    #[test]
    fn preferred_trailer_url_chooses_av1_then_hls_fallback() {
        let both = StoreMedia {
            thumb: "https://shared.fastly.steamstatic.com/t.jpg".into(),
            av1: Some("https://video.fastly.steamstatic.com/a.mpd".into()),
            hls: Some("https://video.fastly.steamstatic.com/a.m3u8".into()),
        };
        assert_eq!(
            preferred_trailer_url(&both, false),
            Some(("https://video.fastly.steamstatic.com/a.mpd", false))
        );
        assert_eq!(
            preferred_trailer_url(&both, true),
            Some(("https://video.fastly.steamstatic.com/a.m3u8", true))
        );
        let hls_only = StoreMedia {
            thumb: "https://shared.fastly.steamstatic.com/t.jpg".into(),
            av1: None,
            hls: Some("https://video.fastly.steamstatic.com/b.m3u8".into()),
        };
        assert_eq!(
            preferred_trailer_url(&hls_only, false),
            Some(("https://video.fastly.steamstatic.com/b.m3u8", true))
        );
        let av1_only = StoreMedia {
            thumb: "https://shared.fastly.steamstatic.com/t.jpg".into(),
            av1: Some("https://video.fastly.steamstatic.com/c.mpd".into()),
            hls: None,
        };
        assert_eq!(preferred_trailer_url(&av1_only, true), None);
    }

    #[test]
    fn lightbox_modal_fits_small_window_centers_arrows_handles_escape_and_limits_prefetches() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, ImageCache, Key, Runtime};

        let temp_dir =
            std::env::temp_dir().join(format!("exo-store-lightbox-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let shots: Vec<String> = (0..5)
            .map(|i| format!("https://shared.fastly.steamstatic.com/ss_{i}.1920x1080.jpg"))
            .collect();
        let pixel_buf = [40u8, 80, 140, 255];
        for url in &shots {
            let path = remote_art::cache_path_for(&temp_dir, url);
            image::save_buffer_with_format(
                &path,
                &pixel_buf,
                1,
                1,
                image::ColorType::Rgba8,
                image::ImageFormat::Png,
            )
            .expect("write fixture png");
        }

        let mut s = AppState::with_demo_games();
        s.image_cache = Some(ImageCache::with_budget(
            std::sync::Arc::new(|| {}),
            64 << 20,
        ));
        s.remote_cache_dir = Some(temp_dir.clone());
        s.startup_disk_art.set(true);
        s.switch_room(Room::Store);
        s.open_store_game("1091500");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "1091500".into(),
            name: "Test Game".into(),
            screenshots: shots.clone(),
            ..Default::default()
        });
        s.store_open_lightbox(2);

        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (img_rect, _) = rt
            .presented("store-lightbox-img-2-0")
            .expect("lightbox image presented");
        assert!(
            img_rect[2] < 1280.0 && img_rect[3] < 800.0,
            "lightbox image must fit inside 1280x800 window: {img_rect:?}"
        );
        let (prev_rect, _) = rt
            .presented("store-lightbox-prev")
            .expect("prev arrow presented");
        let (next_rect, _) = rt
            .presented("store-lightbox-next")
            .expect("next arrow presented");
        let img_mid_y = img_rect[1] + img_rect[3] * 0.5;
        let prev_mid_y = prev_rect[1] + prev_rect[3] * 0.5;
        let next_mid_y = next_rect[1] + next_rect[3] * 0.5;
        assert!(
            (prev_mid_y - img_mid_y).abs() <= 2.0 && (next_mid_y - img_mid_y).abs() <= 2.0,
            "arrows must be vertically centered on image: img={img_mid_y}, prev={prev_mid_y}, next={next_mid_y}"
        );

        let cache = rt.state.image_cache.as_ref().unwrap();
        let dim = bucket_dim(1920.0);
        let has_key = |idx: usize| {
            let k = format!(
                "rem:{}@{dim:.0}",
                remote_art::canonical_cache_key(&shots[idx])
            );
            rt.state.images.borrow_mut().get(&k, Some(cache)).is_some()
        };
        assert!(has_key(2), "shown screenshot must be loaded at 1920");
        assert!(has_key(1), "previous neighbour must be preloaded at 1920");
        assert!(has_key(3), "next neighbour must be preloaded at 1920");
        assert!(
            !has_key(0),
            "distant screenshot 0 must not be fetched at 1920"
        );
        assert!(
            !has_key(4),
            "distant screenshot 4 must not be fetched at 1920"
        );

        assert!(
            rt.presented("top-bar-scrim").is_none(),
            "lightbox modal below title bar must not paint a manual top-bar-scrim"
        );
        assert!(rt.presented("store-lightbox-stage").is_some());

        rt.key(rune::KeyEvent {
            key: Key::Left,
            mods: rune::Mods::default(),
        });
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.store_ext.lightbox_index, Some(1));

        rt.key(rune::KeyEvent {
            key: Key::Right,
            mods: rune::Mods::default(),
        });
        rt.frame(3.0 / 60.0);
        assert_eq!(rt.state.store_ext.lightbox_index, Some(2));

        rt.key(rune::KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(4.0 / 60.0);
        assert_eq!(rt.state.store_ext.lightbox_index, None);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn failed_stage_screenshot_shows_error_and_retry_and_standalone_trailer_warns() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, Runtime};

        let bad_url = "https://shared.fastly.steamstatic.com/broken_stage.1920x1080.jpg";
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.open_store_game("1091500");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "1091500".into(),
            name: "Test Game".into(),
            media: vec![StoreMedia {
                thumb: "https://shared.fastly.steamstatic.com/t.jpg".into(),
                hls: Some("https://video.fastly.steamstatic.com/a.m3u8".into()),
                av1: None,
            }],
            screenshots: vec![bad_url.into()],
            ..Default::default()
        });
        s.store_sync_trailer_for_game();
        assert_eq!(s.store_ext.shown_media, Some(ShownMedia::Screenshot(0)));

        let dim = bucket_dim(1440.0);
        let key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(bad_url));
        s.images
            .borrow_mut()
            .insert(key, None, CacheRoom::Store, dim, 1.0);

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("sg-stage-shot-error").is_some());
        assert!(rt.presented("sg-stage-shot-retry").is_some());
        assert!(rt.presented("sg-stage-shot-spinner").is_none());

        let (rx, ry) = rt.find("sg-stage-shot-retry").expect("retry btn");
        rt.pointer_down(rx, ry);
        rt.pointer_up(rx, ry);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.store_ext.screenshot_retry_seq, 1);

        rt.update(|s, _| s.store_select_media(ShownMedia::Trailer(0)));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("sg-trailer-standalone").is_some());
    }

    #[test]
    fn store_trailer_pause_and_resume_flips_state_and_button_label() {
        let mut s = AppState::with_demo_games();
        s.status = HostStatus::Connected;
        s.switch_room(crate::state::Room::Store);
        s.open_store_game("42");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "42".into(),
            name: "Trailer Test".into(),
            media: vec![StoreMedia {
                thumb: String::new(),
                hls: Some("https://cdn.example/trailer.mpd".into()),
                av1: None,
            }],
            ..Default::default()
        });
        s.store_ext.shown_media = Some(ShownMedia::Trailer(0));
        s.store_ext.trailer_seen_frame = true;
        s.store_ext.trailer_playing = true;
        s.store_ext.trailer_mf = Some(Box::new(NativeMediaSession::for_test(
            NativeMediaState::Playing,
            8.0,
            Some(60.0),
        )));

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y_label = |rt: &rune::Runtime<AppState>| -> Option<String> {
            rt.accessibility_tree()
                .nodes
                .iter()
                .find(|(_, n)| matches!(n.label(), Some("Play trailer" | "Pause trailer")))
                .and_then(|(_, n)| n.label().map(str::to_string))
        };
        assert_eq!(a11y_label(&rt).as_deref(), Some("Pause trailer"));

        let (px, py) = rt.find("sg-trailer-play").expect("sg-trailer-play");
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(!rt.state.store_ext.trailer_playing);
        assert_eq!(
            rt.state.store_ext.trailer_mf.as_ref().map(|m| m.state()),
            Some(NativeMediaState::Paused)
        );
        assert_eq!(a11y_label(&rt).as_deref(), Some("Play trailer"));

        let (px, py) = rt.find("sg-trailer-play").expect("sg-trailer-play");
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(rt.state.store_ext.trailer_playing);
        assert_eq!(
            rt.state.store_ext.trailer_mf.as_ref().map(|m| m.state()),
            Some(NativeMediaState::Playing)
        );
        assert_eq!(a11y_label(&rt).as_deref(), Some("Pause trailer"));
    }

    #[test]
    fn trailer_live_updates_do_not_commit_and_paused_schedules_no_wakes() {
        let mut s = AppState::with_demo_games();
        s.status = HostStatus::Connected;
        s.switch_room(crate::state::Room::Store);
        s.open_store_game("42");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "42".into(),
            name: "Live Trailer Test".into(),
            media: vec![StoreMedia {
                thumb: String::new(),
                av1: Some("https://cdn.example/trailer.mpd".into()),
                hls: None,
            }],
            ..Default::default()
        });
        s.store_ext.shown_media = Some(ShownMedia::Trailer(0));
        s.store_ext.trailer_seen_frame = true;
        s.store_ext.trailer_known_dur = 100.0;
        s.store_ext.trailer_playing = true;
        s.store_ext.trailer_mf = Some(Box::new(NativeMediaSession::for_test(
            NativeMediaState::Playing,
            5.0,
            Some(100.0),
        )));

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.check_live_only(false);
        rt.poll = Some(|st, now, tx| st.store_tick_with_tx(now, Some(tx)));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.016);

        let track_w = rt.state.store_ext.trailer_track_width.get();
        assert!(
            track_w > 100.0,
            "expected measured track width, got {track_w}"
        );
        if let Some(ref mf) = rt.state.store_ext.trailer_mf {
            mf.set_test_time(6.0, 10);
        }
        rt.frame(0.016);
        let before = rune::commit_generation();

        for step in 1..=9 {
            let next_t = 6.0 + step as f64 * 0.8;
            if let Some(ref mf) = rt.state.store_ext.trailer_mf {
                mf.set_test_time(next_t, step * 60);
            }
            rt.frame(0.1);
        }

        assert_eq!(
            rune::commit_generation() - before,
            0,
            "sub-second trailer updates must use live channels with zero commits"
        );
        assert_eq!(
            rt.state.store_ext.trailer_time_live.get().as_ref(),
            "0:13 / 1:40"
        );
        assert!(
            rt.state.store_ext.trailer_progress_live.get()[2] > track_w * 0.12,
            "live progress bar width must advance with time"
        );
        assert!(rt.wake_deadline().is_some());

        if let Some(ref mf) = rt.state.store_ext.trailer_mf {
            mf.set_test_time(14.0, 600);
        }
        rt.frame(0.15);
        assert_eq!(
            rune::commit_generation() - before,
            1,
            "crossing 1s with a new whole second must commit once to refresh a11y readout"
        );
        let a11y_at_14 = rt.a11y_json();
        assert!(
            a11y_at_14.contains("0:14 / 1:40"),
            "a11y tree must reflect live trailer time after 1s throttle: {a11y_at_14}"
        );

        if let Some(ref mf) = rt.state.store_ext.trailer_mf {
            mf.set_test_time(16.0, 720);
        }
        rt.update(|st, _| st.store_toggle_trailer_play());
        rt.frame(0.15);
        assert!(!rt.state.store_trailer_wants_poll());
        assert!(
            rt.wake_deadline().is_none(),
            "paused trailer must schedule no wakes"
        );
        let a11y_paused = rt.a11y_json();
        assert!(
            a11y_paused.contains("0:16 / 1:40"),
            "pausing must immediately refresh a11y readout"
        );

        rt.update(|st, _| st.store_seek_trailer(45.0));
        rt.frame(0.15);
        let a11y_seek = rt.a11y_json();
        assert!(
            a11y_seek.contains("0:45 / 1:40"),
            "seeking must immediately refresh a11y readout"
        );
    }

    #[test]
    fn store_trailer_and_title_survive_room_switch_and_play_works() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, ImageCache, Runtime};

        let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 32 << 20);
        let logo_img = cache.rgba(64, 32, vec![255u8; 64 * 32 * 4]);
        let _ = logo_img.wait();

        let mut s = AppState::with_demo_games();
        s.status = HostStatus::Connected;
        s.settings.reduce_motion = false;
        s.image_cache = Some(cache);
        let logo_url = StoreArt::steam_url("892970", "logo");
        let logo_dim = bucket_dim(640.0);
        let logo_key = format!(
            "rem:{}@{logo_dim:.0}",
            remote_art::canonical_cache_key(&logo_url)
        );
        s.images
            .borrow_mut()
            .insert(logo_key, Some(logo_img), CacheRoom::Store, logo_dim, 1.0);

        s.switch_room(Room::Store);
        s.open_store_game("892970");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "892970".into(),
            name: "Valheim".into(),
            media: vec![StoreMedia {
                thumb: String::new(),
                av1: Some("https://video.akamai.steamstatic.com/valheim/dash_av1.mpd".into()),
                hls: Some("https://video.akamai.steamstatic.com/valheim/hls.m3u8".into()),
            }],
            ..Default::default()
        });
        s.store_ext.shown_media = Some(ShownMedia::Trailer(0));
        s.store_ext.trailer_seen_frame = true;
        s.store_ext.trailer_known_dur = 87.0;
        s.store_ext.trailer_playing = true;
        s.store_ext.trailer_mf = Some(Box::new(NativeMediaSession::for_test(
            NativeMediaState::Playing,
            12.4,
            Some(87.0),
        )));

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.presented("sg-title-892970").is_some());
        assert!(rt.presented("sg-logo-892970").is_none());
        assert!(rt.presented("sg-trailer-controls").is_some());

        let (dx, dy) = rt.find("nav-devices").expect("nav-devices");
        rt.pointer_move(dx, dy);
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        assert_eq!(rt.state.room, Room::Devices);
        assert!(rt.state.store_ext.trailer_mf.is_none());
        assert!(rt.state.store_ext.trailer_resume.is_some());

        let (sx, sy) = rt.find("nav-store").expect("nav-store");
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);

        assert_eq!(rt.state.room, Room::Store);
        assert!(
            rt.presented("sg-title-892970").is_some(),
            "title must remain text on return"
        );
        assert!(
            rt.presented("sg-logo-892970").is_none(),
            "title must not swap to a logo image on return"
        );
        assert!(
            rt.state.store_ext.trailer_mf.is_some(),
            "returning to Store must restore a trailer session"
        );
        assert!(!rt.state.store_ext.trailer_playing);
        assert!(
            rt.presented("sg-trailer-controls").is_some(),
            "trailer controls must be visible on return"
        );
        assert!(
            rt.presented("sg-trailer-play").is_some(),
            "Play trailer button must be presented on return"
        );
        let a11y_return = rt.a11y_json();
        assert!(a11y_return.contains("Play trailer"));
        assert!(
            a11y_return.contains("0:12 / 1:27"),
            "restored paused trailer must keep saved position: {a11y_return}"
        );

        let (px, py) = rt.find("sg-trailer-play").expect("sg-trailer-play");
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(6.0 / 60.0);
        rt.settle_all();
        rt.frame(7.0 / 60.0);

        assert!(
            rt.state.store_ext.trailer_playing,
            "pressing Play after room return must start playback"
        );
        assert!(
            rt.state
                .store_ext
                .trailer_mf
                .as_ref()
                .is_some_and(|mf| mf.is_playing())
        );
        assert!(rt.a11y_json().contains("Pause trailer"));

        rt.update(|st, _| st.switch_room(Room::Devices));
        rt.frame(8.0 / 60.0);
        rt.update(|st, _| st.switch_room(Room::Store));
        rt.frame(9.0 / 60.0);
        rt.settle_all();
        rt.frame(10.0 / 60.0);
        assert!(!rt.state.store_ext.trailer_playing);

        let (tx, ty) = rt.find("sg-thumb-trailer-0").expect("sg-thumb-trailer-0");
        rt.pointer_move(tx, ty);
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        rt.frame(11.0 / 60.0);
        rt.settle_all();
        rt.frame(12.0 / 60.0);
        assert!(
            rt.state.store_ext.trailer_playing,
            "clicking Trailer 1 thumbnail after return must start playback"
        );
    }

    #[test]
    fn restored_trailer_keeps_opaque_cover_until_first_frame_renders() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, Runtime};

        let mut s = AppState::with_demo_games();
        s.status = HostStatus::Connected;
        s.switch_room(Room::Store);
        s.open_store_game("892970");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "892970".into(),
            name: "Valheim".into(),
            media: vec![StoreMedia {
                thumb: String::new(),
                av1: Some("https://video.akamai.steamstatic.com/valheim/dash_av1.mpd".into()),
                hls: None,
            }],
            ..Default::default()
        });
        s.store_ext.shown_media = Some(ShownMedia::Trailer(0));
        s.store_ext.trailer_seen_frame = true;
        s.store_ext.trailer_known_dur = 87.0;
        s.store_ext.trailer_playing = true;
        s.store_ext.trailer_mf = Some(Box::new(NativeMediaSession::for_test(
            NativeMediaState::Playing,
            19.4,
            Some(87.0),
        )));

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
        rt.poll = Some(|st, now, tx| st.store_tick_with_tx(now, Some(tx)));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        rt.update(|st, _| st.switch_room(Room::Devices));
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        rt.update(|st, _| st.switch_room(Room::Store));
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);

        let mf = rt
            .state
            .store_ext
            .trailer_mf
            .as_ref()
            .expect("restored mf session");
        assert!(mf.time() >= 19.0);
        assert_eq!(mf.frames_rendered(), 0);
        assert!(
            !rt.state.store_ext.trailer_seen_frame,
            "initial seek timestamp must not mark trailer_seen_frame before a decoded frame renders"
        );
        let (cover_rect, cover_op) = rt
            .presented("sg-trailer-cover")
            .expect("restored trailer must show opaque cover before first frame renders");
        assert!(cover_op > 0.99, "cover_op={cover_op} rect={cover_rect:?}");
        assert!(cover_rect[2] > 200.0 && cover_rect[3] > 100.0);
        let dark_cover = rt.instances.iter().any(|inst| {
            (inst.rect[0] - cover_rect[0]).abs() <= 2.0
                && (inst.rect[1] - cover_rect[1]).abs() <= 2.0
                && (inst.rect[2] - cover_rect[2]).abs() <= 2.0
                && (inst.rect[3] - cover_rect[3]).abs() <= 2.0
                && inst.fill[0] <= 0.01
                && inst.fill[1] <= 0.01
                && inst.fill[2] <= 0.01
                && inst.fill[3] >= 0.99
        });
        assert!(
            dark_cover,
            "fallback trailer cover before first frame must be opaque black, never white"
        );

        if let Some(ref mf) = rt.state.store_ext.trailer_mf {
            mf.set_test_time(19.4, 1);
        }
        rt.frame(5.0 / 60.0);
        rt.settle_all();
        rt.frame(6.0 / 60.0);
        assert!(rt.state.store_ext.trailer_seen_frame);
        assert!(
            rt.presented("sg-trailer-cover").is_none(),
            "opaque cover must unmount once the first decoded frame renders"
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "fetches real public Steam CDN trailer media for Halo MCC (app 976730)"]
    fn real_steam_trailer_plays_pauses_resumes_and_restarts_from_end() {
        use std::time::{Duration, Instant};

        let dash_url = "https://video.akamai.steamstatic.com/store_trailers/976730/343221/c4201ae2b2ab5907068af2bb2c909610f7a173bb/1750603089/dash_av1.mpd?t=1611767856";
        let hls_url = "https://video.akamai.steamstatic.com/store_trailers/976730/343221/c4201ae2b2ab5907068af2bb2c909610f7a173bb/1750603089/hls_264_master.m3u8?t=1611767856";

        let mut s = AppState::with_demo_games();
        s.status = HostStatus::Connected;
        s.settings.reduce_motion = false;
        s.switch_room(crate::state::Room::Store);
        s.open_store_game("976730");
        s.store_game = Some(StoreGame {
            ok: true,
            app_id: "976730".into(),
            name: "Halo: The Master Chief Collection".into(),
            media: vec![StoreMedia {
                thumb: "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/256819673/movie.293x165.jpg?t=1611767856".into(),
                av1: Some(dash_url.into()),
                hls: Some(hls_url.into()),
            }],
            ..Default::default()
        });
        s.store_ext.trailer_track_width.set(600.0);
        s.store_sync_trailer_for_game();

        assert_eq!(s.store_ext.shown_media, Some(ShownMedia::Trailer(0)));
        assert!(
            s.store_ext.trailer_mf.is_some(),
            "real Steam trailer must select Media Foundation ClearDash backend for dash_av1.mpd"
        );
        {
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            mf.surface().notify_external_host(rune::ExternalHostEvent {
                hwnd: 0,
                dcomp_device: 0,
                slot_visual: 0,
                rect: [0, 0, 960, 540],
            });
        }

        let start = Instant::now();
        let mut initial_frames = None;
        while start.elapsed() < Duration::from_secs(12) {
            let _ = s.store_poll_trailer_state();
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            assert_ne!(
                mf.state(),
                NativeMediaState::Failed,
                "trailer failed: {:?}",
                mf.error()
            );
            let t = mf.time();
            let f = mf.frames_rendered();
            if initial_frames.is_none() && f > 0 {
                initial_frames = Some(f);
            }
            if t >= 1.5 && f > initial_frames.unwrap_or(0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }

        let (t1, dur, f1) = {
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            (
                mf.time(),
                mf.duration().unwrap_or(0.0),
                mf.frames_rendered(),
            )
        };
        let live_text_1 = s.store_ext.trailer_time_live.get().to_string();
        let live_w_1 = s.store_ext.trailer_progress_live.get()[2];
        eprintln!(
            "AFTER START: time={t1:.3}s dur={dur:.1}s frames={f1} live_text={live_text_1:?} live_w={live_w_1:.1}"
        );
        assert!(
            dur > 90.0,
            "expected full ~99.2s duration from MPD, got {dur}"
        );
        assert!(t1 > 1.0, "expected time > 1.0s after start, got {t1}");
        assert!(
            f1 > initial_frames.unwrap_or(0),
            "expected decoded/rendered frames to advance after start: initial={initial_frames:?} f1={f1}"
        );
        assert!(live_w_1 > 0.0, "live progress bar must advance from 0");

        let commit_during_play = s.store_poll_trailer_state();
        assert!(
            !commit_during_play,
            "steady-state playing poll must update live channels without committing"
        );

        s.store_toggle_trailer_play();
        std::thread::sleep(Duration::from_millis(250));
        let _ = s.store_poll_trailer_state();
        let (t_pause_start, f_pause_start) = {
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            (mf.time(), mf.frames_rendered())
        };
        assert!(!s.store_trailer_wants_poll());
        std::thread::sleep(Duration::from_millis(1200));
        let (t_pause_end, f_pause_end) = {
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            (mf.time(), mf.frames_rendered())
        };
        eprintln!(
            "AFTER PAUSE: t_start={t_pause_start:.3}s t_end={t_pause_end:.3}s frames={f_pause_start}->{f_pause_end}"
        );
        assert!(
            (t_pause_end - t_pause_start).abs() < 0.15,
            "time must stop while paused: {t_pause_start:.3} -> {t_pause_end:.3}"
        );
        assert_eq!(
            f_pause_end, f_pause_start,
            "rendered frames must stop advancing while paused"
        );

        s.store_toggle_trailer_play();
        let resume_start = Instant::now();
        while resume_start.elapsed() < Duration::from_secs(6) {
            let _ = s.store_poll_trailer_state();
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            if mf.time() >= t_pause_end + 1.2 && mf.frames_rendered() > f_pause_end {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let (t_resumed, f_resumed) = {
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            (mf.time(), mf.frames_rendered())
        };
        eprintln!(
            "AFTER RESUME: time={t_resumed:.3}s frames={f_pause_end}->{f_resumed} live_text={:?}",
            s.store_ext.trailer_time_live.get()
        );
        assert!(
            t_resumed >= t_pause_end + 1.0,
            "time must advance after resume: {t_pause_end:.3} -> {t_resumed:.3}"
        );
        assert!(
            f_resumed > f_pause_end,
            "decoded/rendered frames must advance after resume: {f_pause_end} -> {f_resumed}"
        );

        s.store_seek_trailer(25.0);
        let past_cliff = Instant::now();
        let f_before_25 = s.store_ext.trailer_mf.as_ref().unwrap().frames_rendered();
        while past_cliff.elapsed() < Duration::from_secs(6) {
            let _ = s.store_poll_trailer_state();
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            if mf.time() >= 26.2 && mf.frames_rendered() > f_before_25 + 30 {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let (t_25, f_25) = {
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            (mf.time(), mf.frames_rendered())
        };
        eprintln!("PAST 24s CLIFF: time={t_25:.3}s frames={f_before_25}->{f_25}");
        assert!(
            t_25 >= 26.0,
            "playback must continue past old 8-segment 24s cap, got {t_25:.3}s"
        );
        assert!(
            f_25 > f_before_25 + 30,
            "frames must keep decoding past 24s: {f_before_25} -> {f_25}"
        );

        s.store_seek_trailer((dur - 1.8).max(0.0));
        let end_wait = Instant::now();
        while end_wait.elapsed() < Duration::from_secs(10) {
            let _ = s.store_poll_trailer_state();
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            if mf.state() == NativeMediaState::Ended {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let (end_state, end_time, f_at_end) = {
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            (mf.state(), mf.time(), mf.frames_rendered())
        };
        eprintln!("AT END: state={end_state:?} time={end_time:.3}s frames={f_at_end}");
        assert_eq!(end_state, NativeMediaState::Ended);
        assert!(!s.store_ext.trailer_playing);

        s.store_toggle_trailer_play();
        let restart_wait = Instant::now();
        while restart_wait.elapsed() < Duration::from_secs(6) {
            let _ = s.store_poll_trailer_state();
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            if mf.time() >= 1.2 && mf.time() < 10.0 && mf.frames_rendered() > f_at_end + 30 {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let (t_restart, f_restart, st_restart) = {
            let mf = s.store_ext.trailer_mf.as_ref().unwrap();
            (mf.time(), mf.frames_rendered(), mf.state())
        };
        eprintln!(
            "AFTER RESTART AT END: state={st_restart:?} time={t_restart:.3}s frames={f_at_end}->{f_restart}"
        );
        assert_eq!(st_restart, NativeMediaState::Playing);
        assert!(
            (1.0..10.0).contains(&t_restart),
            "play at end must restart from 0 and advance, got {t_restart:.3}s"
        );
        assert!(
            f_restart > f_at_end + 30,
            "frames must advance after restarting from end: {f_at_end} -> {f_restart}"
        );

        s.store_stop_trailer();
    }
}
