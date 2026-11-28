use crate::image_cache::bucket_dim;
use crate::native_media::{NativeMediaSession, NativeMediaSource, NativeMediaState};
use crate::state::{AppState, HostStatus, InputMode};
use exo_kit::{
    BG, Btn, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn, PAGE_GUTTER, PRESS_SCALE,
    RADIUS_CARD, RADIUS_PILL, RADIUS_SMALL, SPRING_BASE, SPRING_FLIGHT, SPRING_MOVE, SPRING_QUICK,
    TITLEBAR_HEIGHT, TRANSPARENT, apply_glass, fg_muted, focus_ring_color, hover_fill,
    icon_chevron_left, icon_chevron_right, icon_close, icon_maximize, icon_pause, icon_play,
    icon_volume, icon_volume_off, pressed_fill, spinner, subtle_fill, track_fill, type_control,
    type_small,
};
use exo_rpc::{StoreArt, StoreGame, StoreMedia, remote_art};
use rune::{Cursor, El, Key, LiveRegion, SpringPair, SurfaceFit, Transition, col, el, row, text};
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

impl AppState {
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
        self.store_ext.trailer_using_hls_fallback = false;
    }

    pub fn store_sync_trailer_for_game(&mut self) {
        self.store_stop_trailer();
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

    pub fn store_select_media(&mut self, shown: ShownMedia) {
        if self.store_ext.shown_media.as_ref() == Some(&shown) {
            if let ShownMedia::Trailer(idx) = shown
                && trailer_is_failed(self)
            {
                self.store_retry_trailer(idx);
            }
            return;
        }
        self.store_stop_trailer();
        self.store_ext.shown_media = Some(shown.clone());
        if let ShownMedia::Trailer(idx) = shown {
            self.store_start_trailer(idx);
        }
    }

    pub fn store_retry_trailer(&mut self, idx: usize) {
        self.store_stop_trailer();
        self.store_ext.trailer_retry_seq = self.store_ext.trailer_retry_seq.wrapping_add(1);
        self.store_ext.shown_media = Some(ShownMedia::Trailer(idx));
        self.store_start_trailer(idx);
    }

    pub fn store_start_trailer(&mut self, idx: usize) {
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
        self.store_ext.trailer_using_hls_fallback = is_hls;
        self.store_ext.trailer_seen_frame = false;
        let source = NativeMediaSource::classify(&url, None);
        if source.uses_mf_dcomp() {
            let session = NativeMediaSession::start(
                source,
                self.store_ext.trailer_muted,
                self.store_ext.waker.clone(),
            );
            self.store_ext.trailer_playing = !self.settings.reduce_motion;
            if self.settings.reduce_motion {
                session.pause();
            }
            self.store_ext.trailer_mf = Some(Box::new(session));
            return;
        }
        let player = Player::url(url);
        player.set_muted(self.store_ext.trailer_muted);
        if let Some(ref waker) = self.store_ext.waker {
            player.set_waker(waker.clone());
        }
        if !self.settings.reduce_motion {
            player.play();
            self.store_ext.trailer_playing = true;
        } else {
            self.store_ext.trailer_playing = false;
        }
        self.store_ext.trailer_player = Some(player);
    }

    pub fn store_poll_trailer_state(&mut self) -> bool {
        let mut changed = false;
        if let Some(ref p) = self.store_ext.trailer_player {
            if p.time() > 0.01 && !self.store_ext.trailer_seen_frame {
                self.store_ext.trailer_seen_frame = true;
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
        }
        if let Some(ref mf) = self.store_ext.trailer_mf {
            if mf.time() > 0.01 && !self.store_ext.trailer_seen_frame {
                self.store_ext.trailer_seen_frame = true;
                changed = true;
            }
            if mf.state() == NativeMediaState::Failed {
                self.store_ext.trailer_playing = false;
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
        }
        changed
    }

    pub fn store_toggle_trailer_play(&mut self) {
        if let Some(ref p) = self.store_ext.trailer_player {
            if p.is_playing() {
                p.pause();
                self.store_ext.trailer_playing = false;
            } else {
                p.play();
                self.store_ext.trailer_playing = true;
            }
        } else if let Some(ref mf) = self.store_ext.trailer_mf {
            if mf.is_playing() {
                mf.pause();
                self.store_ext.trailer_playing = false;
            } else {
                if let Some(dur) = mf.duration()
                    && dur > 0.0
                    && mf.time() >= dur - 0.15
                {
                    mf.seek(0.0);
                }
                mf.play();
                self.store_ext.trailer_playing = true;
            }
        }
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
        let clamped = secs.max(0.0);
        if let Some(ref p) = self.store_ext.trailer_player {
            p.seek(clamped);
        } else if let Some(ref mf) = self.store_ext.trailer_mf {
            mf.seek(clamped);
        }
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

fn trailer_control_strip(playing: bool, muted: bool, cur_time: f64, dur: f64, loading: bool) -> El {
    let frac = if dur > 0.0 {
        (cur_time / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let time_label = if loading && dur <= 0.0 {
        "Loading…".to_string()
    } else if dur > 0.0 {
        format!(
            "{} / {}",
            format_media_time(cur_time),
            format_media_time(dur)
        )
    } else {
        format_media_time(cur_time)
    };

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
    .busy(loading && cur_time <= 0.01 && dur <= 0.0)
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
        .fill(track_fill())
        .child(
            el().h(4.0)
                .w_frac(frac)
                .radius(RADIUS_PILL)
                .fill(FG)
                .motion(SPRING_QUICK),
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
                let next = (cur_time + delta as f64 * 5.0).clamp(0.0, dur);
                s.store_seek_trailer(next);
            })
            .on_step_limit(move |s: &mut AppState, max, _tx| {
                s.store_seek_trailer(if max { dur } else { 0.0 });
            });
    } else {
        track = track.role("progressbar").range_value(0.0, 0.0, 1.0);
    }

    apply_glass(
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
            .child(text(time_label).font(type_small()).color(FG.alpha(0.88)))
            .child(mute_btn),
        ExoGlass::ClearMedia,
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
                            .child(apply_glass(
                                el().px(14.0).py(8.0).radius(RADIUS_PILL).child(
                                    text("Trailers aren’t available in offline preview.")
                                        .font(type_small())
                                        .color(FG),
                                ),
                                ExoGlass::ClearMedia,
                            )),
                    );
                } else if let Some(mf) = mf_ref
                    && !failed
                {
                    let st = mf_state.unwrap_or(NativeMediaState::Loading);
                    let cur_time = mf.time();
                    let dur = mf.duration().unwrap_or(0.0);
                    let show_poster = st == NativeMediaState::Loading
                        && cur_time <= 0.01
                        && !s.store_ext.trailer_seen_frame;
                    art_surface = art_surface.fill(BG).child(
                        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .native_surface(mf.surface(), SurfaceFit::Fit),
                    );
                    if show_poster && let Some(ref img) = poster_img {
                        art_surface = art_surface.child(
                            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                .pixels_fit(img.pixels(), SurfaceFit::Fill),
                        );
                    }
                    art_surface = art_surface.child(trailer_scrim());
                    let playing = mf.is_playing();
                    stage_overlays.push(trailer_control_strip(
                        playing,
                        s.store_ext.trailer_muted,
                        cur_time,
                        dur,
                        st == NativeMediaState::Loading && !s.store_ext.trailer_seen_frame,
                    ));
                } else if let Some(player) = player_ref
                    && !failed
                {
                    let cur_time = player.time();
                    let dur = player.duration().unwrap_or(0.0);
                    let is_loading = matches!(player_state, Some(PlayerState::Loading));
                    let show_poster = is_loading
                        || (cur_time <= 0.01
                            && !s.store_ext.trailer_seen_frame
                            && !matches!(player_state, Some(PlayerState::Ended)));
                    art_surface = art_surface.fill(BG).child(
                        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .video(player, SurfaceFit::Fit),
                    );
                    if show_poster && let Some(ref img) = poster_img {
                        art_surface = art_surface.child(
                            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                .pixels_fit(img.pixels(), SurfaceFit::Fill),
                        );
                    }
                    art_surface = art_surface.child(trailer_scrim());
                    let playing = player.is_playing();
                    stage_overlays.push(trailer_control_strip(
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
                                    .glass(true)
                                    .on_press(move |s: &mut AppState| {
                                        s.store_retry_trailer(trailer_idx);
                                    }),
                            ),
                    );
                } else if let Some(ref img) = poster_img {
                    art_surface = art_surface
                        .pixels_fit(img.pixels(), SurfaceFit::Fill)
                        .child(trailer_scrim());
                } else {
                    art_surface = art_surface.fill(BG);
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
                        let mut expand_badge = apply_glass(
                            el().pin(None, None, Some(12.0), Some(12.0))
                                .size(32.0, 32.0)
                                .radius(RADIUS_PILL)
                                .center()
                                .child(icon_maximize(14.0, FG)),
                            ExoGlass::ClearMedia,
                        );
                        if !gamepad {
                            expand_badge = expand_badge.group_opacity(0.0, 1.0);
                        }
                        stage_overlays.push(expand_badge);
                        let opener_key = format!("sg-banner-{}", game.app_id);
                        stage = stage
                            .role("button")
                            .label("View screenshot fullscreen")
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
                            .label("View screenshot fullscreen")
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
            .label(format!("Trailer {}", i + 1))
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
            .label(format!("Screenshot {}", i + 1))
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

    let counter = apply_glass(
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
    );

    let close_btn = IconBtn::secondary(
        "store-lightbox-close",
        "Close screenshot viewer",
        icon_close(16.0, FG),
    )
    .glass(true)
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
            "Previous screenshot",
            icon_chevron_left(18.0, FG),
        )
        .glass(true)
        .on_press(|s: &mut AppState| s.store_step_lightbox(-1));
        let next = IconBtn::secondary(
            "store-lightbox-next",
            "Next screenshot",
            icon_chevron_right(18.0, FG),
        )
        .glass(true)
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
}
