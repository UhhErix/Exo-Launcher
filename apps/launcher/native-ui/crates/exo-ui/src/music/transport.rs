use super::*;

pub(super) fn seek_value_text(pos_ms: Option<f64>, dur_ms: Option<i64>) -> String {
    format!(
        "{} of {}",
        format_time_clock(pos_ms),
        format_time_clock(dur_ms.map(|d| d as f64))
    )
}

pub(super) fn seek_slider(
    s: &AppState,
    width: f32,
    pos_ms: Option<f64>,
    dur_ms: Option<i64>,
    enabled: bool,
) -> El {
    s.media.music_live_imm_width.set(width);
    s.media.sync_live_music_progress();
    let frac = match (pos_ms, dur_ms) {
        (Some(p), Some(d)) if d > 0 => (p as f32 / d as f32).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let seekable = dur_ms.filter(|&d| enabled && d > 0);
    let built = Slider::new("music-immersion-seek", "Seek", width, frac)
        .live(&s.media.music_live_imm_fill, &s.media.music_live_imm_thumb)
        .reveal_thumb()
        .dragging(s.media.music_seek_dragging)
        .disabled(seekable.is_none())
        .ground(Ground::Void)
        .build();
    let mut track = built.a11y_value(seek_value_text(pos_ms, dur_ms));
    if let Some(answer) = s.answers.get("music-seek") {
        use exo_kit::AnswerControl;
        track = track.answer_feedback(answer);
    }
    if let Some(dur) = seekable {
        track = track.on_drag(move |s: &mut AppState, d, tx| {
            let target = f64::from(slider_drag_fraction(d, frac)) * dur as f64;
            match d.phase {
                Phase::Down => {
                    s.media.music_seek_dragging = true;
                    s.media.music_seek_preview_ms = Some(target);
                    s.media.sync_live_music_progress();
                }
                Phase::Move => {
                    s.media.music_seek_dragging = true;
                    s.media.music_seek_preview_ms = Some(target);
                    s.media.sync_live_music_progress();
                    tx.live_only();
                }
                Phase::Up => {
                    s.media.music_seek_dragging = false;
                    s.media.music_seek_preview_ms = None;
                    if !d.cancelled() {
                        s.music_seek_ms(target);
                    } else {
                        s.media.sync_live_music_progress();
                    }
                }
            }
        });
        track = exo_kit::slider_range(
            track,
            pos_ms.unwrap_or(0.0).clamp(0.0, dur as f64),
            0.0,
            dur as f64,
            5000.0,
            true,
            |s: &mut AppState, v| s.music_seek_ms(v),
        );
    } else {
        track = track.help(if dur_ms.is_none() {
            "Nothing playing"
        } else {
            "This song can’t be sought"
        });
    }
    track
}

fn volume_percent(s: &AppState) -> Option<i32> {
    if !s.media.music_volume_known && s.status != crate::state::HostStatus::Standalone {
        return None;
    }
    Some(if s.media.music_muted {
        0
    } else {
        (s.media.music_volume.clamp(0.0, 1.0) * 100.0).round() as i32
    })
}

pub(super) const VOLUME_W: f32 = 96.0;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum VolumePlace {
    Mini,
    Dock,
}

impl VolumePlace {
    fn trigger(self) -> &'static str {
        match self {
            Self::Mini => "mini-volume",
            Self::Dock => "music-dock-volume",
        }
    }

    fn keys(self) -> (&'static str, &'static str) {
        match self {
            Self::Mini => ("mini-mute", "mini-volume-slider"),
            Self::Dock => ("music-dock-mute", "music-dock-volume-slider"),
        }
    }

    pub(super) fn controls(self, s: &AppState, slider: Option<f32>) -> El {
        let size = if self == Self::Mini {
            MINI_BTN
        } else {
            TRANSPORT_BTN
        };
        let (mute_key, slider_key) = self.keys();
        let mut controls = row()
            .center_y()
            .gap(SPACE_4)
            .min_w(size + slider.map_or(0.0, |w| SPACE_4 + w));
        if let Some(width) = slider {
            controls = controls
                .child(mute_button(s, mute_key, Ground::Glass, size))
                .child(volume_slider(s, slider_key, width, Ground::Glass));
        } else {
            controls = controls.child(
                IconBtn::plain(self.trigger(), "Music volume", volume_icon(s))
                    .size_px(size)
                    .ground(Ground::Glass)
                    .expanded(s.chrome.volume_popup == Some(self))
                    .on_press(move |s: &mut AppState| s.chrome.volume_popup = Some(self))
                    .on_wheel(volume_wheel),
            );
        }
        controls
    }
}

fn volume_icon(s: &AppState) -> El {
    if s.media.music_muted {
        icon_volume_mute_filled(16.0, FG)
    } else if s.media.music_volume < 0.5 {
        icon_volume_low(16.0, FG)
    } else {
        icon_volume(16.0, FG)
    }
}

fn volume_wheel(s: &mut AppState, w: rune::WheelEvent, tx: &mut Tx) -> bool {
    if w.dy.abs() <= 0.01 || w.mods.ctrl {
        return false;
    }
    if s.media.music_immersion {
        s.wake_immersion_controls(Some(tx));
    }
    s.music_step_volume_pct(if w.dy > 0.0 { 5 } else { -5 });
    true
}

pub(crate) fn volume_popover(s: &AppState, cx: &rune::Cx<AppState>) -> Option<El> {
    let place = s.chrome.volume_popup?;
    let trigger = place.trigger();
    let dock = s.room == Room::Music && !s.media.captures_ui.open;
    if cx.layout(trigger).is_none() || dock != (place == VolumePlace::Dock) {
        // The room, track or layout changed while the popover was open.
        return Some(
            el().key("volume-dismiss")
                .size(0.0, 0.0)
                .on_mount(|s: &mut AppState, _| {
                    s.chrome.volume_popup = None;
                }),
        );
    }
    let side = if place == VolumePlace::Mini {
        rune::Side::Bottom
    } else {
        rune::Side::Top
    };
    Some(
        exo_kit::material(
            row()
                .key("music-volume-popover")
                .h(48.0)
                .pl(SPACE_4)
                .pr(SPACE_12)
                .center_y(),
            Material::Smoke.shaped(exo_kit::Shape::Pill),
            Ground::Glass,
        )
        .anchored(trigger, side, rune::Align::Center, SPACE_8)
        .role("dialog")
        .label("Music volume")
        .focus_return(trigger)
        .modal(true, |s: &mut AppState| s.chrome.volume_popup = None)
        .child(place.controls(s, Some(VOLUME_W))),
    )
}

pub(super) fn volume_key(s: &AppState) -> impl Hash + '_ {
    (
        s.media.music_volume.to_bits(),
        s.media.music_muted,
        s.media.music_volume_known,
        s.media.music_volume_dragging,
        s.chrome.volume_popup,
        s.answers.get("music-volume"),
    )
}

pub(super) fn volume_slider(s: &AppState, key: &'static str, width: f32, ground: Ground) -> El {
    let pct = if s.media.music_muted {
        0.0
    } else {
        s.media.music_volume.clamp(0.0, 1.0) as f32
    };
    let words = volume_percent(s).map_or_else(|| "Unknown".to_string(), |v| format!("{v}%"));
    let slider = Slider::new(key, "Music volume", width, pct)
        .ground(ground)
        .dragging(s.media.music_volume_dragging)
        .build()
        .a11y_value(words.clone())
        .help(format!("Volume {words}"))
        .on_drag(move |s: &mut AppState, d, _| {
            let frac = f64::from(slider_drag_fraction(d, pct));
            s.media.music_volume_dragging = d.phase != Phase::Up;
            if !d.cancelled() {
                s.music_set_volume(frac, None);
            }
        })
        .on_wheel(volume_wheel);
    let slider = if let Some(answer) = s.answers.get("music-volume") {
        use exo_kit::AnswerControl;
        slider.answer_feedback(answer)
    } else {
        slider
    };
    exo_kit::slider_range(
        slider,
        f64::from(pct),
        0.0,
        1.0,
        0.05,
        true,
        |s: &mut AppState, v| s.music_set_volume(v, None),
    )
}

pub(super) struct TransportBtn<'a> {
    pub(super) key: String,
    pub(super) name: &'a str,
    pub(super) help: String,
    pub(super) icons: (El, El),
    pub(super) reason: Option<&'a str>,
    pub(super) checked: Option<bool>,
    pub(super) ground: Ground,
}

fn transport_button_tx(
    spec: TransportBtn<'_>,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let base =
        IconBtn::plain(spec.key, spec.name, spec.icons.0).ground(if spec.ground == Ground::Glass {
            spec.ground
        } else {
            control_ground(spec.ground)
        });
    let mut button = base
        .checked_icon(spec.icons.1)
        .disabled(spec.reason.is_some());
    if let Some(on) = spec.checked {
        button = button.checked(on);
    }
    let node = button.on_press_tx(on_press);
    match spec.reason {
        Some(reason) => node.help(format!("{}. {reason}", spec.name)),
        None => node.help(spec.help),
    }
}

pub(super) fn transport_button(
    spec: TransportBtn<'_>,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    transport_button_tx(spec, move |s, _| on_press(s))
}

pub(crate) fn like_label(s: &AppState) -> String {
    format!("Save to {}", s.media.music_service.liked_name())
}

pub(super) fn verdict_controls(s: &AppState, ground: Ground) -> El {
    let mut r = row().gap(CONTROL_GAP).center_y();
    if !s.media.music_track_uri.is_empty() {
        let name = like_label(s);
        let heart = if s.media.music_liked {
            exo_kit::icon_heart(20.0, FG)
        } else {
            icon_heart_outline(20.0, FG)
        };
        r = r.child(
            IconBtn::plain("music-immersion-like", &name, heart)
                .ground(control_ground(ground))
                .on_press(|s: &mut AppState| s.music_toggle_like())
                .checked(s.media.music_liked)
                .help(tip(s, &name, Shortcut::Like)),
        );
        if s.media.music_service.has_dislike() {
            let thumb = if s.media.music_disliked {
                icon_thumbs_down_filled(20.0, FG)
            } else {
                icon_thumbs_down(20.0, FG)
            };
            r = r.child(
                IconBtn::plain("music-immersion-dislike", "Dislike", thumb)
                    .ground(control_ground(ground))
                    .on_press(|s: &mut AppState| s.music_toggle_dislike())
                    .checked(s.media.music_disliked)
                    .help(tip(s, "Dislike", Shortcut::Dislike)),
            );
        }
    }
    r
}

pub(super) fn playback_controls(s: &AppState, play_size: f32, gap: f32, ground: Ground) -> El {
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let has_track = pb.is_some();
    let playing = pb.is_some_and(|p| p.is_playing());
    let can_shuffle = s.media.music_can_shuffle || has_track;
    let can_repeat = s.media.music_can_repeat || has_track;
    let idle = (!has_track).then_some("Nothing playing");

    let shuffle_icon = if s.media.music_shuffle {
        icon_shuffle_filled(18.0, FG)
    } else {
        icon_shuffle(18.0, FG)
    };
    let shuffle = IconBtn::plain("music-immersion-shuffle", "Shuffle", shuffle_icon)
        .ground(control_ground(ground))
        .disabled(!can_shuffle)
        .on_press(|s: &mut AppState| s.music_toggle_shuffle())
        .checked(s.media.music_shuffle)
        .help(if can_shuffle {
            tip(s, "Shuffle", Shortcut::Shuffle)
        } else {
            "Shuffle. Nothing to shuffle".into()
        });
    let previous = transport_button(
        TransportBtn {
            key: "music-immersion-prev".into(),
            name: "Previous",
            help: tip(s, "Previous", Shortcut::Previous),
            icons: (
                icon_skip_back_filled(18.0, FG),
                icon_skip_back_filled(18.0, FG),
            ),
            reason: idle,
            checked: None,
            ground,
        },
        |s: &mut AppState| s.music_control("previous"),
    );
    let play_label = if playing {
        "Pause music"
    } else if has_track {
        "Play music"
    } else {
        "Nothing to play"
    };
    let mut play = primary_circle_play_btn(
        "music-immersion-toggle",
        play_label,
        play_size,
        playing,
        !has_track,
        |s: &mut AppState| s.music_transport_toggle(),
    );
    play = if has_track {
        play.help(tip(s, play_label, Shortcut::Play))
    } else {
        play.help("Nothing to play. Choose something first")
    };
    let next = transport_button(
        TransportBtn {
            key: "music-immersion-next".into(),
            name: "Next",
            help: tip(s, "Next", Shortcut::Next),
            icons: (
                icon_skip_forward_filled(18.0, FG),
                icon_skip_forward_filled(18.0, FG),
            ),
            reason: idle,
            checked: None,
            ground,
        },
        |s: &mut AppState| s.music_control("next"),
    );
    let repeat = s.media.music_repeat;
    let (repeat_icon, state) = match repeat {
        2 => (icon_repeat_one_filled(18.0, FG), "This song"),
        1 => (icon_repeat_filled(18.0, FG), "All songs"),
        _ => (icon_repeat(18.0, FG), "Off"),
    };
    let repeat_button = IconBtn::plain("music-immersion-repeat", "Repeat", repeat_icon)
        .ground(control_ground(ground))
        .disabled(!can_repeat)
        .on_press(|s: &mut AppState| s.music_cycle_repeat())
        .checked(repeat > 0)
        .a11y_value(state)
        .help(if can_repeat {
            tip(s, "Repeat", Shortcut::Repeat)
        } else {
            "Repeat. Nothing to repeat".into()
        });

    let mut center = row()
        .gap(gap)
        .center_y()
        .child(shuffle)
        .child(previous)
        .child(play)
        .child(next)
        .child(repeat_button);

    if let Some(ref device) = s.media.music_elsewhere_device_id {
        let id = device.clone();
        center = center.child(
            Btn::plain("music-immersion-play-here", "Play here")
                .ground(control_ground(ground))
                .on_press(move |s: &mut AppState| s.music_transfer_device(&id)),
        );
    }
    center
}

pub(super) fn page_shows_playing_art(s: &AppState) -> bool {
    if !matches!(s.media.music_nav, MusicNav::Collection { .. }) {
        return false;
    }
    let Some(data) = s.media.music_page_data.as_ref() else {
        return false;
    };
    let header_image = data.header.as_ref().map(|h| h.image.as_str()).unwrap_or("");
    let playing_image = s
        .media
        .music_player_image
        .as_deref()
        .or_else(|| {
            s.media
                .playback
                .as_ref()
                .and_then(|p| p.artwork_url.as_deref())
        })
        .unwrap_or("");
    !header_image.is_empty() && header_image == playing_image
}

pub(super) fn playing_place(s: &AppState) -> Option<(usize, usize)> {
    let MusicNav::Collection { kind, .. } = &s.media.music_nav else {
        return None;
    };
    if kind == "artist" || s.media.music_track_uri.is_empty() {
        return None;
    }
    let data = s.media.music_page_data.as_ref()?;
    let at = data
        .tracks
        .iter()
        .position(|t| t.uri == s.media.music_track_uri)?;
    let total = (data.total.unwrap_or(0) as usize).max(data.tracks.len());
    Some((at + 1, total))
}

pub(crate) fn device_label(s: &AppState) -> String {
    let named = match s.media.music_elsewhere_device_id.as_deref() {
        Some(id) => s.media.music_devices.iter().find(|d| d.id == id),
        None => s.media.music_devices.iter().find(|d| d.active),
    };
    match named {
        Some(d) if !d.local && !d.name.is_empty() => {
            if d.name.chars().count() > 18 {
                let mut short: String = d.name.chars().take(17).collect();
                short.push('…');
                short
            } else {
                d.name.clone()
            }
        }
        None if s.media.music_elsewhere_device_id.is_some() => "Another device".into(),
        _ => "This PC".into(),
    }
}

pub(super) fn mute_button(s: &AppState, key: &'static str, ground: Ground, size: f32) -> El {
    IconBtn::plain(key, "Mute music", volume_icon(s))
        .checked_icon(icon_volume_mute_filled(16.0, FG))
        .checked(s.media.music_muted)
        .size_px(size)
        .ground(ground)
        .on_press_tx(|s: &mut AppState, tx| {
            if s.media.music_immersion {
                s.wake_immersion_controls(Some(tx));
            }
            s.music_toggle_mute();
        })
        .on_wheel(volume_wheel)
}
