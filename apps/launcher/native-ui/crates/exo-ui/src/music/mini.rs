use super::transport::{seek_value_text, volume_key};
use super::*;

pub(super) const MINI_SEEK_HIT: f32 = 24.0;
pub(super) const MINI_SEEK_TRACK: f32 = 4.0;
const MINI_SEEK_THUMB: f32 = 12.0;
const MINI_SEEK_MIN: f32 = 140.0;
const MINI_RAIL_WIDE: f32 = 200.0;
const MINI_RAIL_MAX: f32 = 320.0;
const MINI_COMPACT_HIT: f32 = 16.0;
pub(crate) const MINI_H: f32 = exo_kit::TOP_BAR_CAPSULE_H;
pub(crate) const MINI_MAX_W: f32 = 640.0;
pub(crate) const MINI_FULL_MIN_W: f32 = 248.0;
pub(super) const MINI_MEDIUM_MIN_W: f32 = 168.0;
pub(super) const MINI_SMALL_MIN_W: f32 = 128.0;
pub(super) const MINI_TINY_MIN_W: f32 = 60.0;
const MINI_ART_SIZE: f32 = 24.0;
const MINI_ART_TARGET: f32 = 28.0;

const MINI_TRANSPORT_GAP: f32 = SPACE_4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MiniStep {
    Full,
    Medium,
    Small,
    Tiny,
    Hidden,
}

impl MiniStep {
    pub(crate) fn from_available(avail: f32) -> Self {
        if avail >= MINI_FULL_MIN_W {
            Self::Full
        } else if avail >= MINI_MEDIUM_MIN_W {
            Self::Medium
        } else if avail >= MINI_SMALL_MIN_W {
            Self::Small
        } else if avail >= MINI_TINY_MIN_W {
            Self::Tiny
        } else {
            Self::Hidden
        }
    }
}

fn mini_seek_track(
    width: f32,
    fraction: f32,
    dragging: bool,
    disabled: bool,
    rail_inset: Option<f32>,
    duration: i64,
) -> El {
    let frac = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let wide = rail_inset.is_some();
    let inset = rail_inset.unwrap_or_default();
    let len = (width - 2.0 * inset).max(MINI_SEEK_THUMB);
    let hit = if wide {
        MINI_SEEK_HIT
    } else {
        MINI_COMPACT_HIT
    };
    let thickness = if wide { MINI_SEEK_TRACK } else { 2.0 };
    let thumb_size = if wide { MINI_SEEK_THUMB } else { 6.0 };
    let filled = len * frac;
    let r = thumb_size * 0.5;
    let thumb_at = inset + filled.clamp(r, (len - r).max(r)) - r;
    let bar_at = if wide {
        (hit - thickness) * 0.5
    } else {
        hit - thickness - 2.0
    };
    let thumb_y = bar_at + (thickness - thumb_size) * 0.5;
    let reveal = if dragging { 1.0 } else { 0.0 };

    let fill = el().radius(RADIUS_PILL).fill(FG).w(filled).h(thickness);
    let bar = el()
        .key("bar")
        .a11y_hidden()
        .group_opacity(if wide { 1.0 } else { reveal }, 1.0)
        .absolute(inset, bar_at)
        .w(len)
        .h(thickness)
        .radius(RADIUS_PILL)
        .clip_rounded(RADIUS_PILL)
        .fill(track_fill())
        .child(fill);

    let root = el()
        .key("mini-seek")
        .role("slider")
        .label("Seek song")
        .focusable(!disabled)
        .disabled(disabled)
        .hit()
        .radius(RADIUS_PILL)
        .cursor(if disabled {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .w(width)
        .min_w(width)
        .h(hit);

    if disabled {
        return root.child(bar.dim(DISABLED_ALPHA));
    }

    let thumb = el()
        .key("thumb")
        .a11y_hidden()
        .absolute(thumb_at, thumb_y)
        .size(thumb_size, thumb_size)
        .radius(RADIUS_PILL)
        .fill(FG)
        .group_opacity(reveal, 1.0);
    let position = Some(f64::from(frac) * duration as f64);
    let time = |x, key: &'static str, label| {
        row()
            .key(key)
            .absolute(x, 0.0)
            .size(inset, hit)
            .center()
            .a11y_hidden()
            .inert()
            .group_opacity(reveal, 1.0)
            .child(
                text(label)
                    .font(type_tabular(type_detail()))
                    .color(FG)
                    .truncate(),
            )
    };
    focus_rings(root, RADIUS_PILL)
        .hover_group()
        .hover_motion(ANIM_FAST, ANIM_FAST)
        .child(bar)
        .child(thumb)
        .children((inset > 0.0).then(|| time(0.0, "mini-elapsed", format_time_clock(position))))
        .children((inset > 0.0).then(|| {
            time(
                width - inset,
                "mini-remaining",
                format_remaining_clock(position, Some(duration)),
            )
        }))
}

#[derive(Clone, Debug, Default)]
pub(crate) struct MiniMeasurements {
    names: Option<(String, String, rune::TextStyle, rune::TextStyle, f32)>,
    time: Option<(i64, rune::TextStyle, f32)>,
}

#[cfg(test)]
thread_local! {
    pub(crate) static MINI_BUILDS: std::cell::Cell<[usize; 6]> = const { std::cell::Cell::new([0; 6]) };
}

#[cfg(test)]
fn mini_built(index: usize) {
    let mut counts = MINI_BUILDS.get();
    counts[index] += 1;
    MINI_BUILDS.set(counts);
}

impl MiniMeasurements {
    fn measure(
        &mut self,
        track: &exo_rpc::MusicPlayback,
        title: rune::TextStyle,
        artist: rune::TextStyle,
    ) -> (f32, f32) {
        let natural = match &self.names {
            Some((t, a, tf, af, w))
                if *t == track.title && *a == track.artist && *tf == title && *af == artist =>
            {
                *w
            }
            _ => {
                #[cfg(test)]
                mini_built(0);
                let w = rune::text::advance(&track.title, title)
                    .max(rune::text::advance(&track.artist, artist))
                    .ceil()
                    .clamp(32.0, 220.0);
                self.names = Some((track.title.clone(), track.artist.clone(), title, artist, w));
                w
            }
        };
        let duration = track.duration_ms.unwrap_or_default();
        let font = type_tabular(type_detail());
        let gutter = match self.time {
            Some((d, f, w)) if d == duration && f == font => w,
            _ => {
                #[cfg(test)]
                mini_built(1);
                let label = format_remaining_clock(Some(0.0), Some(duration));
                let w = (rune::text::advance(&label, font).ceil() + SPACE_4).clamp(34.0, 60.0);
                self.time = Some((duration, font, w));
                w
            }
        };
        (natural, gutter)
    }
}

#[derive(Clone, Copy)]
struct MiniLayout {
    wide: bool,
    text_w: f32,
    seek_w: f32,
    inset: f32,
    show_like: bool,
}

impl MiniLayout {
    fn fit(width: f32, natural: f32, gutter: f32, has_uri: bool) -> Self {
        let transport = MINI_BTN * 3.0 + 2.0 * MINI_TRANSPORT_GAP;
        let fixed = SPACE_2 + MINI_ART_TARGET + transport + MINI_BTN + SPACE_4;
        let room = width - fixed - 3.0 * SPACE_4 - SPACE_8;
        if room < MINI_SEEK_MIN + natural.min(72.0) {
            return Self {
                wide: false,
                text_w: width - fixed - 3.0 * SPACE_8,
                seek_w: width - 2.0 * SPACE_8,
                inset: 0.0,
                show_like: false,
            };
        }
        let heart = MINI_BTN + SPACE_4;
        let full = MINI_RAIL_WIDE + 2.0 * gutter;
        let preferred_text = natural.min(128.0);
        let show_like = has_uri && room >= full + heart + preferred_text;
        let room = room - if show_like { heart } else { 0.0 };
        let inset = if room >= full + preferred_text {
            gutter
        } else {
            0.0
        };
        let rail_room = room - 2.0 * inset;
        let reserved = (rail_room - preferred_text).clamp(MINI_SEEK_MIN, MINI_RAIL_WIDE);
        let text_w = natural.min(rail_room - reserved);
        let rail = (rail_room - text_w).min(MINI_RAIL_MAX);
        Self {
            wide: true,
            text_w,
            seek_w: rail + 2.0 * inset,
            inset,
            show_like,
        }
    }
}

pub(crate) fn bar_module(s: &AppState) -> crate::bar_modules::Module {
    let track = s.media.playback.as_ref().unwrap();
    let (natural, gutter) = s.chrome.mini_measurements.borrow_mut().measure(
        track,
        rune::TextStyle {
            weight: type_control().weight,
            ..exo_kit::type_label().lh(14.0)
        },
        exo_kit::type_label().lh(14.0),
    );
    crate::bar_modules::Modules::player(
        MINI_TINY_MIN_W,
        MINI_FULL_MIN_W,
        (MINI_FULL_MIN_W + natural + gutter * 2.0).min(MINI_MAX_W),
    )
}

pub fn mini_player(s: &AppState, scale: f32, available_w: f32) -> Option<El> {
    if s.room == Room::Music && !s.media.captures_ui.open {
        return None;
    }

    let available_w = available_w.min(MINI_MAX_W);
    let step = MiniStep::from_available(available_w);
    let top_bar_ground = crate::shell::top_bar_backdrop(s);
    if step == MiniStep::Hidden {
        return None;
    }

    let track = s.media.playback.as_ref().filter(|p| p.has_track())?;

    let playing = track.is_playing();
    let duration_ms = track.duration_ms.unwrap_or(0);
    let pos_ms = s.media.current_position_ms();
    let live_progress = match (pos_ms, track.duration_ms) {
        (Some(pos), Some(dur)) if dur > 0 => (pos as f32 / dur as f32).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let progress = s.chrome.mini_seek_preview.unwrap_or(live_progress);
    let can_prev = track.can_prev;
    let can_next = track.can_next;
    let can_toggle = if playing {
        track.can_pause
    } else {
        track.can_play
    };
    let can_seek = track.can_seek && duration_ms > 0;

    let track_key = if !s.media.music_track_uri.is_empty() {
        s.media.music_track_uri.as_str()
    } else {
        track.title.as_str()
    };
    let art = (step != MiniStep::Tiny)
        .then(|| s.current_playback_art(scale))
        .flatten();
    let art_id = art.as_ref().map(rune::Image::id);
    let dragging = s.chrome.mini_dragging_seek;
    let reduced = s.effective_reduce_motion();

    let title_font = rune::TextStyle {
        weight: type_control().weight,
        ..exo_kit::type_label().lh(14.0)
    };
    let artist_font = exo_kit::type_label().lh(14.0);
    let layout = (step == MiniStep::Full).then(|| {
        let (natural, gutter) =
            s.chrome
                .mini_measurements
                .borrow_mut()
                .measure(track, title_font, artist_font);
        MiniLayout::fit(
            available_w,
            natural,
            if can_seek { gutter } else { 0.0 },
            !s.media.music_track_uri.is_empty(),
        )
    });
    let end_pad = SPACE_4;
    let gap = match layout {
        Some(l) if l.wide => SPACE_4,
        Some(_) => SPACE_8,
        None => 0.0,
    };
    let style = (
        step,
        top_bar_ground,
        available_w.to_bits(),
        reduced,
        exo_kit::text_scale().to_bits(),
    );
    let capsule = rune::memo(
        "music-mini-player",
        (style, gap.to_bits(), end_pad.to_bits()),
        || {
            #[cfg(test)]
            mini_built(2);
            bar_capsule_sized("music-mini-player", MINI_H, top_bar_ground)
                .w(available_w)
                .pl(if step == MiniStep::Tiny {
                    SPACE_4
                } else {
                    SPACE_2
                })
                .pr(end_pad)
                .gap(gap)
                .justify_between()
                .on_hover_change(|s: &mut AppState, inside, _| {
                    if inside {
                        s.warm_music();
                    }
                })
        },
    );
    let leading = rune::memo(
        match step {
            MiniStep::Full | MiniStep::Hidden => "mini-leading",
            MiniStep::Medium => "mini-leading-medium",
            MiniStep::Small => "mini-leading-small",
            MiniStep::Tiny => "mini-leading-tiny",
        },
        (
            style,
            track_key,
            track.title.as_str(),
            track.artist.as_str(),
            playing,
            art_id,
            (can_prev, can_next, can_toggle),
            layout.map(|l| (l.wide, l.text_w.to_bits())),
            (step != MiniStep::Full).then(|| volume_key(s)),
            ["music-toggle", "music-next", "music-prev"].map(|key| s.answers.get(key)),
        ),
        move || {
            #[cfg(test)]
            mini_built(3);
            let toggle_key = match step {
                MiniStep::Full => "mini-toggle",
                MiniStep::Medium => "mini-toggle-medium",
                MiniStep::Small | MiniStep::Tiny => "mini-toggle-compact",
                MiniStep::Hidden => "mini-toggle",
            };
            let toggle_icon = if playing {
                icon_pause_filled(16.0, FG)
            } else {
                icon_play(16.0, FG)
            };
            let toggle_btn = IconBtn::plain(
                toggle_key,
                if playing { "Pause music" } else { "Play music" },
                toggle_icon,
            )
            .size_px(MINI_BTN)
            .answer(s.answers.get("music-toggle"))
            .disabled(!can_toggle)
            .on_press(|s: &mut AppState| s.music_transport_toggle());

            let popup = || VolumePlace::Mini.controls(s, None);
            let capsule = crate::today::swap_content(row().center_y().justify_between().gap(0.0))
                .transition_motion(MOTION_FAST, rune::Anim::INSTANT);
            let capsule = if step == MiniStep::Full {
                capsule
            } else {
                capsule.w_full()
            };
            if step == MiniStep::Tiny {
                return capsule.child(toggle_btn).child(popup());
            }

            let thumb = el()
                .key("mini-cover")
                .size(MINI_ART_SIZE, MINI_ART_SIZE)
                .radius(RADIUS_PILL)
                .clip_rounded(RADIUS_PILL);
            let thumb = if let Some(img) = art {
                thumb.pixels_fit(img.pixels(), SurfaceFit::Fill)
            } else {
                thumb.center().child(icon_music(16.0, FG))
            };
            let open_label = if !track.artist.is_empty() {
                format!("{} by {}, open Music", track.title, track.artist)
            } else {
                format!("{}, open Music", track.title)
            };
            let art_h = if layout.is_some_and(|l| !l.wide) {
                MINI_BTN
            } else {
                MINI_ART_TARGET
            };
            let art_trigger = focus_rings(el(), RADIUS_PILL)
                .key("mini-open-music")
                .role("button")
                .label(open_label.clone())
                .help(open_label)
                .focusable(true)
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .size(MINI_ART_TARGET, art_h)
                .center()
                .on_press(|s: &mut AppState| {
                    s.switch_room(Room::Music);
                })
                .child(
                    el().key("mini-art")
                        .size(MINI_ART_TARGET, art_h)
                        .center()
                        .child(thumb),
                );
            if step == MiniStep::Small {
                return capsule.child(art_trigger).child(toggle_btn).child(popup());
            }

            let mut prev_btn = IconBtn::plain(
                "mini-prev",
                "Previous song",
                icon_skip_back_filled(16.0, FG),
            )
            .size_px(MINI_BTN)
            .answer(s.answers.get("music-prev"))
            .disabled(!can_prev)
            .on_press(|s: &mut AppState| s.music_control("previous"));
            if !can_prev {
                prev_btn = prev_btn.help("Previous song. Not available");
            }
            let mut next_btn =
                IconBtn::plain("mini-next", "Next song", icon_skip_forward_filled(16.0, FG))
                    .size_px(MINI_BTN)
                    .answer(s.answers.get("music-next"))
                    .disabled(!can_next)
                    .on_press(|s: &mut AppState| s.music_control("next"));
            if !can_next {
                next_btn = next_btn.help("Next song. Not available");
            }
            let controls = row()
                .key("mini-controls")
                .min_w(3.0 * MINI_BTN + 2.0 * MINI_TRANSPORT_GAP)
                .gap(MINI_TRANSPORT_GAP)
                .center_y()
                .child(prev_btn)
                .child(toggle_btn)
                .child(next_btn);

            if step == MiniStep::Medium {
                return capsule.child(art_trigger).child(controls).child(popup());
            }

            let MiniLayout { wide, text_w, .. } = layout.expect("full player");
            let bottom_clearance = if wide { 0.0 } else { SPACE_4 + SPACE_2 };
            let words = col()
                .key("mini-text-seek")
                .w(text_w)
                .min_w(text_w)
                .h(MINI_H)
                .pb(bottom_clearance)
                .justify_center()
                .child(
                    text(track.title.clone())
                        .key("mini-title")
                        .font(if wide {
                            title_font
                        } else {
                            title_font.lh(13.0)
                        })
                        .color(FG)
                        .w(text_w)
                        .truncate(),
                )
                .children((!track.artist.is_empty()).then(|| {
                    text(track.artist.clone())
                        .key("mini-artist")
                        .font(if wide {
                            artist_font
                        } else {
                            artist_font.lh(13.0)
                        })
                        .color(top_bar_ground.detail_ink())
                        .w(text_w)
                        .truncate()
                }));

            let controls = if wide {
                row().pl(SPACE_4).child(controls)
            } else {
                controls
            };
            capsule
                .gap(gap)
                .child(art_trigger)
                .child(words)
                .child(controls)
        },
    );
    let Some(MiniLayout {
        wide,
        seek_w,
        inset,
        show_like,
        ..
    }) = layout
    else {
        return Some(capsule.child(leading));
    };
    let trailing = rune::memo(
        "mini-trailing",
        (
            style,
            show_like,
            s.media.music_liked,
            s.media.music_service.liked_name(),
            volume_key(s),
        ),
        || {
            #[cfg(test)]
            mini_built(4);
            let like = show_like.then(|| {
                let name = like_label(s);
                let heart = if s.media.music_liked {
                    exo_kit::icon_heart(16.0, FG)
                } else {
                    icon_heart_outline(16.0, FG)
                };
                IconBtn::plain("mini-like", &name, heart)
                    .size_px(MINI_BTN)
                    .on_press(|s: &mut AppState| s.music_toggle_like())
                    .checked(s.media.music_liked)
                    .help(name)
            });

            row()
                .center_y()
                .gap(SPACE_4)
                .children(like)
                .child(VolumePlace::Mini.controls(s, None))
        },
    );
    let seek_bar = rune::memo(
        "mini-seek",
        (
            style,
            wide,
            seek_w.to_bits(),
            inset.to_bits(),
            progress.to_bits(),
            track.duration_ms,
            dragging,
            can_seek,
            s.answers.get("music-seek"),
        ),
        || {
            #[cfg(test)]
            mini_built(5);
            let mut seek_bar = mini_seek_track(
                seek_w,
                progress,
                dragging,
                !can_seek,
                wide.then_some(inset),
                duration_ms,
            )
            .a11y_value(seek_value_text(
                Some(f64::from(progress) * duration_ms as f64),
                track.duration_ms,
            ));
            if can_seek {
                seek_bar = seek_bar.on_drag(move |s: &mut AppState, d, _| {
                    let frac = if wide {
                        ((d.x - inset) / (d.w - 2.0 * inset).max(1.0)).clamp(0.0, 1.0)
                    } else {
                        slider_drag_fraction(d, progress)
                    };
                    match d.phase {
                        Phase::Down | Phase::Move => {
                            s.chrome.mini_dragging_seek = true;
                            s.chrome.mini_seek_preview = Some(frac);
                        }
                        Phase::Up => {
                            s.chrome.mini_dragging_seek = false;
                            s.chrome.mini_seek_preview = None;
                            if !d.cancelled() {
                                let target = (duration_ms as f64 * frac as f64).round() as i64;
                                s.seek_music_ms(target);
                            }
                        }
                    }
                });
                seek_bar = exo_kit::slider_range(
                    seek_bar,
                    duration_ms as f64 * f64::from(progress.clamp(0.0, 1.0)),
                    0.0,
                    duration_ms as f64,
                    5000.0,
                    true,
                    |s: &mut AppState, v| s.seek_music_ms(v.round() as i64),
                );
            }
            if let Some(answer) = s.answers.get("music-seek") {
                use exo_kit::AnswerControl;
                seek_bar = seek_bar.answer_feedback(answer);
            }

            seek_bar
        },
    );
    let capsule = if wide {
        capsule.child(leading).child(seek_bar)
    } else {
        capsule
            .child(seek_bar.absolute(SPACE_8, MINI_H - MINI_COMPACT_HIT))
            .child(leading)
    };
    Some(capsule.child(trailing))
}
