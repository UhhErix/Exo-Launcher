use super::transport::{
    device_label, mute_button, playback_controls, seek_slider, verdict_controls, volume_slider,
};
use super::*;

pub(super) fn show_immersion_queue(s: &mut AppState, tx: &mut Tx, queue: bool) {
    // Swapping columns must not leave the previous lyrics painted over the queue.
    tx.instant();
    if queue {
        s.media.music_immersion_drawer = Some(MusicPanel::Queue);
        s.load_music_queue();
    } else {
        s.media.music_immersion_drawer = None;
        s.refresh_visible_lyrics();
    }
}

fn immersion_queue_column(s: &AppState, scale: f32, tail: f32) -> El {
    col()
        .key("music-immersion-drawer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(-tail))
        .min_h(0.0)
        .child(
            col()
                .key("music-immersion-drawer-scroll")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(compact_scroll_fade())
                .scroll_margin(STAGE_CAPSULE_H + SPACE_48)
                .child(
                    queue_panel(s, scale)
                        .pl(MEDIA_ROW_PAD_X)
                        .pr(SPACE_16)
                        .pb(tail + SPACE_16),
                )
                .exo_scroll_bar(),
        )
}

pub(super) fn immersion_devices_drawer(s: &AppState, drawer_h: f32) -> El {
    let glass = exo_kit::glass::floats();
    let ground = if glass { Ground::Glass } else { Ground::Void };
    let _scope = GroundScope::enter(ground);
    let body = devices_panel(s).pl(MEDIA_ROW_PAD_X).pr(SPACE_16);
    let drawer_h = if !s.media.music_devices.is_empty() && s.media.music_devices_error.is_none() {
        let rows = s.media.music_devices.len() as f32 * scaled(ROW_H).max(ROW_H);
        drawer_h.min(SHEET_PAD * 2.0 + CONTROL_H + SPACE_16 + rows)
    } else {
        drawer_h.min(320.0)
    };
    let compact = drawer_h < 240.0;
    let drawer_w = if viewport(s).0 >= PANEL_WIDE_FROM {
        PANEL_WIDE_W
    } else {
        PANEL_W
    };

    let mut drawer = col()
        .key("music-immersion-drawer")
        .w(drawer_w)
        .h(drawer_h)
        .padding(if compact { SPACE_16 } else { SHEET_PAD })
        .gap(if compact { SPACE_8 } else { SPACE_16 })
        .hit()
        .cursor(Cursor::Default)
        .fill(if glass { exo_kit::TRANSPARENT } else { BG })
        .radius(RADIUS_RAISED)
        .clip_rounded(RADIUS_RAISED);
    if !glass {
        drawer = drawer.box_shadow(rune::Shadow {
            spread: 1.0,
            color: hairline_strong(),
            inset: true,
            ..rune::Shadow::default()
        });
    }
    let drawer = drawer
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Play on").font(type_title()).color(FG))
                .child(
                    IconBtn::plain(
                        "music-immersion-drawer-close",
                        "Close panel",
                        exo_kit::icon_close(16.0, FG),
                    )
                    .on_press_tx(|s: &mut AppState, tx| {
                        s.media.music_immersion_drawer = None;
                        s.wake_immersion_controls(Some(tx));
                    })
                    .help(tip(s, "Close panel", Shortcut::Close)),
                ),
        )
        .child(
            col()
                .key("music-immersion-drawer-scroll")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(compact_scroll_fade())
                .child(body)
                .exo_scroll_bar(),
        );
    let drawer = if glass {
        material(drawer, Material::Dialog, Ground::Void)
    } else {
        drawer
    };
    apply_sheet_motion(drawer)
}

fn current_playing_track(s: &AppState) -> Option<exo_rpc::PlayerTrack> {
    if s.media.music_track_uri.is_empty() {
        return None;
    }
    if let Some(track) = s
        .media
        .music_queue_data
        .as_ref()
        .and_then(|q| q.current.as_ref())
        .filter(|t| t.uri == s.media.music_track_uri)
    {
        let mut track = track.clone();
        if track.liked.is_none() {
            track.liked = Some(s.media.music_liked);
        }
        return Some(track);
    }
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let title = s
        .media
        .music_player_title
        .clone()
        .or_else(|| pb.map(|p| p.title.clone()))
        .unwrap_or_default();
    let artists = if !s.media.music_player_artists.is_empty() {
        s.media.music_player_artists.clone()
    } else if let Some(artist) = pb.map(|p| p.artist.as_str()).filter(|a| !a.is_empty()) {
        vec![exo_rpc::PlayerArtist {
            uri: String::new(),
            name: artist.to_string(),
        }]
    } else {
        Vec::new()
    };
    Some(exo_rpc::PlayerTrack {
        uri: s.media.music_track_uri.clone(),
        title,
        artists,
        image: s
            .media
            .music_player_image
            .clone()
            .or_else(|| pb.and_then(|p| p.artwork_url.clone()))
            .unwrap_or_default(),
        duration_ms: pb.and_then(|p| p.duration_ms).unwrap_or(0) as f64,
        playable: true,
        liked: Some(s.media.music_liked),
        disliked: Some(s.media.music_disliked),
        ..Default::default()
    })
}

fn immersion_view_hash(
    s: &AppState,
    scale: f32,
    art_img: Option<&rune::Image>,
    active_lyric: Option<usize>,
    active_gap: bool,
) -> u64 {
    let mut h = DefaultHasher::new();
    let (vp_w, vp_h) = viewport(s);
    vp_w.to_bits().hash(&mut h);
    vp_h.to_bits().hash(&mut h);
    scale.to_bits().hash(&mut h);
    scaled(1.0).to_bits().hash(&mut h);
    s.effective_reduce_motion().hash(&mut h);
    crate::shell::modal_scrim_active(s).hash(&mut h);
    s.image_cache.is_some().hash(&mut h);
    #[cfg(test)]
    s.images.borrow().len().hash(&mut h);
    s.media.music_imm_art_gate.token().hash(&mut h);
    std::mem::discriminant(&s.media.music_service).hash(&mut h);
    std::mem::discriminant(&s.status).hash(&mut h);
    let fs_active = s.is_music_fullscreen();
    fs_active.hash(&mut h);
    (fs_active && s.media.music_immersion_chrome_faded.get()).hash(&mut h);
    s.media.music_track_uri.hash(&mut h);
    s.media.music_player_title.hash(&mut h);
    s.media.music_player_image.hash(&mut h);
    s.media.current_art_key.hash(&mut h);
    art_img.map(rune::Image::id).hash(&mut h);
    s.media.music_player_artists.len().hash(&mut h);
    for a in &s.media.music_player_artists {
        a.uri.hash(&mut h);
        a.name.hash(&mut h);
    }
    if let Some(pb) = s.media.playback.as_ref().filter(|p| p.has_track()) {
        true.hash(&mut h);
        pb.status.hash(&mut h);
        pb.title.hash(&mut h);
        pb.artist.hash(&mut h);
        pb.album.hash(&mut h);
        pb.duration_ms.hash(&mut h);
        pb.can_seek.hash(&mut h);
        pb.artwork_url.hash(&mut h);
    } else {
        false.hash(&mut h);
    }
    let pos_ms = s.media.current_position_ms();
    if active_gap {
        pos_ms.map(|p| (p / 50.0).floor() as i64).hash(&mut h);
    } else {
        pos_ms.map(|p| (p / 1000.0).floor() as i64).hash(&mut h);
    }
    s.media.music_seek_dragging.hash(&mut h);
    s.media.music_seek_preview_ms.is_some().hash(&mut h);
    s.media.music_volume.to_bits().hash(&mut h);
    s.media.music_volume_known.hash(&mut h);
    s.media.music_volume_dragging.hash(&mut h);
    s.media.music_muted.hash(&mut h);
    s.media.music_liked.hash(&mut h);
    s.media.music_disliked.hash(&mut h);
    s.media.music_shuffle.hash(&mut h);
    s.media.music_repeat.hash(&mut h);
    s.media.music_can_shuffle.hash(&mut h);
    s.media.music_can_repeat.hash(&mut h);
    s.media.music_elsewhere_device_id.hash(&mut h);
    s.media.music_immersion_drawer.hash(&mut h);
    match &s.media.music_menu {
        Some(MusicMenu::TrackMore { anchor_key, .. }) => Some(anchor_key.as_str()),
        _ => None,
    }
    .hash(&mut h);
    s.media.music_devices_error.hash(&mut h);
    s.media.music_devices.len().hash(&mut h);
    for d in &s.media.music_devices {
        d.id.hash(&mut h);
        d.name.hash(&mut h);
        d.active.hash(&mut h);
        d.local.hash(&mut h);
    }

    s.media.music_lyrics_loading.hash(&mut h);
    s.media.music_lyrics_error.hash(&mut h);
    s.media.music_lyrics_synced.hash(&mut h);
    s.media.music_lyrics_uri.hash(&mut h);
    active_lyric.hash(&mut h);
    active_gap.hash(&mut h);
    s.media.music_lyrics_lines.len().hash(&mut h);
    for l in &s.media.music_lyrics_lines {
        l.start.to_bits().hash(&mut h);
        l.text.hash(&mut h);
        l.words.len().hash(&mut h);
        l.agent.hash(&mut h);
    }
    if s.media.music_immersion_drawer == Some(MusicPanel::Queue) {
        s.media.music_queue_failed.hash(&mut h);
        s.media.music_queue_error.hash(&mut h);
        s.media.music_queue_history.len().hash(&mut h);
        if let Some(ref q) = s.media.music_queue_data {
            true.hash(&mut h);
            q.current.as_ref().map(|t| t.uri.as_str()).hash(&mut h);
            q.next.len().hash(&mut h);
            for t in &q.next {
                t.uri.hash(&mut h);
                t.title.hash(&mut h);
                t.image.hash(&mut h);
            }
        } else {
            false.hash(&mut h);
        }
    }
    h.finish()
}

#[cfg(test)]
pub(crate) fn track_art_mark(key: &str, image: &rune::Image) -> u32 {
    let mut hash = DefaultHasher::new();
    (key, image.id()).hash(&mut hash);
    hash.finish() as u32
}

pub(super) fn immersion_view(s: &AppState, scale: f32) -> El {
    s.media.sync_live_music_progress();
    let (active_lyric, active_gap) = crate::music_sound::sync_live_lyric_words(s);
    let (vp_w, vp_h) = viewport(s);
    let stage_fit = window_fit(vp_w, vp_h);
    let pending = std::cell::Cell::new(false);
    let art_img = s
        .playback_art_sized(STAGE_ART * stage_fit, scale)
        .and_then(|img| s.drawable_art(img, Some(&pending)))
        .or_else(|| {
            s.current_playback_art(scale)
                .and_then(|img| s.drawable_art(img, Some(&pending)))
        })
        .map(|a| a.0);
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let title = s
        .media
        .music_player_title
        .as_deref()
        .or_else(|| pb.map(|p| p.title.as_str()))
        .unwrap_or("Nothing playing");
    let track_key = if !s.media.music_track_uri.is_empty() {
        s.media.music_track_uri.as_str()
    } else {
        title
    };
    let wash_transition = if motion_reduced() {
        reduced_fade_transition()
    } else {
        Transition::opacity().springs(SpringPair::new(MOTION_SHEET, MOTION_FAST))
    };
    let backdrop = stage_wash(
        format!("music-immerse-bg-{track_key}"),
        art_img.as_ref().map(|img| img.pixels()),
        wash_transition,
    );
    #[cfg(test)]
    let backdrop = match art_img.as_ref() {
        Some(img) => backdrop.mark(track_art_mark(
            &format!("music-immerse-bg-{track_key}"),
            img,
        )),
        None => backdrop,
    };
    let version = immersion_view_hash(s, scale, art_img.as_ref(), active_lyric, active_gap);
    let fg = rune::memo("music-immersion-fg", version, || {
        s.media.music_art_pending.set(pending.get());
        let built = immersion_view_build(s, scale, art_img);
        s.media
            .music_imm_art_gate
            .finish(s.media.music_art_pending.get());
        built
    });
    let fullscreen = s.is_music_fullscreen();
    let fs_cursor_hidden = fullscreen && s.media.music_immersion_chrome_faded.get();
    el().key("music-immersion-room")
        .role("region")
        .label(if fullscreen {
            "Fullscreen player"
        } else {
            "Immersive player"
        })
        .w_full()
        .h_full()
        .fill(BG)
        .hit()
        .cursor(if fs_cursor_hidden {
            Cursor::Hidden
        } else {
            Cursor::Default
        })
        .on_pointer_move_local(|s: &mut AppState, p, tx| {
            if s.is_music_fullscreen() && s.media.music_immersion_chrome_faded.get() {
                s.wake_immersion_controls(Some(tx));
                s.wake_top_bar_from_input();
            } else {
                let woke_bar = s.note_top_bar_pointer_move(p.window_y, tx);
                s.wake_immersion_controls(Some(tx));
                if !woke_bar {
                    tx.live_only();
                }
            }
        })
        .on_key(|s: &mut AppState, _, _| {
            s.wake_top_bar_from_input();
            false
        })
        .child(backdrop)
        .child(fg)
}

pub(super) struct ImmersionDockLayout {
    pub(super) capsule_w: f32,
    pub(super) pad_x: f32,
    pub(super) seek_w: f32,
    pub(super) control_gap: f32,
    pub(super) left_w: f32,
    pub(super) right_w: f32,
    pub(super) volume_w: f32,
}

pub(super) fn immersion_dock_layout(vp_w: f32, vp_h: f32, tabs_w: f32) -> ImmersionDockLayout {
    let vp_w = if vp_w.is_finite() { vp_w.max(0.0) } else { 0.0 };
    let vp_h = if vp_h.is_finite() { vp_h.max(0.0) } else { 0.0 };
    let tabs_w = if tabs_w.is_finite() {
        tabs_w.max(0.0)
    } else {
        0.0
    };
    let fit = window_fit(vp_w, vp_h);
    let wide = vp_w / REFERENCE_W;
    let capsule_w = (STAGE_CAPSULE_W * wide)
        .clamp(STAGE_CAPSULE_MIN_W, STAGE_CAPSULE_W * 1.25)
        .min((vp_w - 40.0).max(0.0))
        .floor();
    let pad_x = (STAGE_CAPSULE_PAD_X * wide)
        .clamp(24.0, STAGE_CAPSULE_PAD_X)
        .floor();
    let inner = (capsule_w - pad_x * 2.0).max(0.0);
    let seek_w = (inner - (TRANSPORT_TIME_W + TRANSPORT_TIME_GAP) * 2.0).max(80.0);
    let control_gap = (20.0 * fit).clamp(CONTROL_GAP, 24.0).round();
    let center_w = TRANSPORT_PLAY_STAGE + TRANSPORT_BTN * 4.0 + control_gap * 4.0;
    let sides_total = (inner - center_w - CONTROL_GAP * 2.0).max(0.0);
    let symmetric = (sides_total * 0.5).floor();
    let right_needed = if tabs_w > 0.0 {
        tabs_w + TRANSPORT_BTN
    } else {
        0.0
    };
    let right_w = symmetric.max(right_needed.min(sides_total).floor());
    let left_w = (sides_total - right_w).max(0.0).floor();
    let volume_w = (STAGE_VOLUME_W * wide)
        .clamp(56.0, STAGE_VOLUME_W)
        .min((right_w - tabs_w - TRANSPORT_BTN - 8.0).max(0.0))
        .floor();
    ImmersionDockLayout {
        capsule_w,
        pad_x,
        seek_w,
        control_gap,
        left_w,
        right_w,
        volume_w,
    }
}

pub(super) struct ImmersionSpace {
    pub(super) head_top: f32,
    stage_pt: f32,
    stage_pb: f32,
    pub(super) dock_bottom: f32,
    pub(super) avail_h: f32,
}

pub(super) fn immersion_space(height: f32, fit: f32, fullscreen: bool) -> ImmersionSpace {
    let head_top = if fullscreen {
        SPACE_24
    } else {
        TOP_BAR_ROOM_INSET
    };
    let stage_pt = head_top + CONTROL_H + (SPACE_24 * fit).clamp(SPACE_8, SPACE_32).floor();
    let dock_bottom = (36.0 * fit).clamp(SPACE_16, 48.0).round();
    let stage_pb =
        STAGE_CAPSULE_H + dock_bottom + (SPACE_24 * fit).clamp(SPACE_12, SPACE_32).round();
    ImmersionSpace {
        head_top,
        stage_pt,
        stage_pb,
        dock_bottom,
        avail_h: (height - stage_pt - stage_pb).max(0.0),
    }
}

fn immersion_view_build(s: &AppState, scale: f32, art_img: Option<rune::Image>) -> El {
    let _scope = GroundScope::enter(Ground::Art);
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let reduced = s.effective_reduce_motion();

    let title = s
        .media
        .music_player_title
        .as_deref()
        .or_else(|| pb.map(|p| p.title.as_str()))
        .unwrap_or("Nothing playing");
    let track_key = if !s.media.music_track_uri.is_empty() {
        s.media.music_track_uri.as_str()
    } else {
        title
    };
    let pos_ms = s.media.current_position_ms();
    let dur_ms = pb.and_then(|p| p.duration_ms);
    let can_seek = pb.is_some_and(|p| p.can_seek);
    let queue_tab = s.media.music_immersion_drawer == Some(MusicPanel::Queue);

    let fullscreen = s.is_music_fullscreen();
    let fs_cursor_hidden = fullscreen && s.media.music_immersion_chrome_faded.get();
    let (vp_w, vp_h) = viewport(s);
    let fit = window_fit(vp_w, vp_h);
    let wide = vp_w / REFERENCE_W;
    let ImmersionSpace {
        head_top,
        stage_pt,
        stage_pb,
        dock_bottom,
        avail_h,
    } = immersion_space(vp_h, fit, fullscreen);
    let short = avail_h < 240.0;
    let split_queue = queue_tab && short;
    let stacked = !split_queue && (short || vp_w < STAGE_STACK_BELOW);
    let head_x = room_gutter(vp_w);
    let side_x = if fullscreen || split_queue {
        head_x
    } else {
        (STAGE_SIDE * wide)
            .clamp(SPACE_24, STAGE_SIDE * 1.4)
            .floor()
    };
    let stage_gap = if split_queue {
        SPACE_24
    } else {
        (128.0 * fit).clamp(SPACE_32, 144.0).floor()
    };
    let play_size = TRANSPORT_PLAY_STAGE;
    let dock_h = STAGE_CAPSULE_H;
    let stack_gap = if short { SPACE_8 } else { SPACE_16 };
    let inner_w = (vp_w - side_x * 2.0).max(280.0);

    let (title_font, sub_font) = if avail_h < 420.0 || inner_w < 520.0 {
        (type_title(), type_body())
    } else if vp_h < 900.0 {
        (
            exo_kit::type_page_title_compact(),
            exo_kit::type_body_on_art(),
        )
    } else {
        (type_page_title(), exo_kit::type_panel_title())
    };
    let meta_h = title_font.size * 1.25 + sub_font.size * 1.35 + SPACE_8;
    let art_gap = if split_queue {
        SPACE_8
    } else if fit < 0.85 {
        SPACE_16
    } else {
        SPACE_24
    };
    let art_pad = SPACE_4;
    let base_art = if fullscreen {
        STAGE_ART * 1.18
    } else {
        STAGE_ART
    };
    let art_share = if fullscreen { 0.64 } else { STAGE_ART_SHARE };
    let wanted_art: f32 = if short {
        (avail_h * 0.36).max(48.0)
    } else if stacked {
        (avail_h * 0.3).clamp(96.0, 220.0)
    } else {
        (base_art * fit)
            .min((vp_h * art_share).max(base_art))
            .min(avail_h - meta_h - art_gap - art_pad * 2.0)
            .min((inner_w - stage_gap) * 0.48)
            .max(120.0)
    };
    let art_size = wanted_art.floor();
    let left_col_w = if stacked {
        inner_w
    } else if split_queue {
        (inner_w * 0.4).min(320.0)
    } else {
        art_size
            .max(wanted_art.min(STAGE_ART * 0.62))
            .min((inner_w - stage_gap) * 0.5)
            + art_pad * 2.0
    };
    let imm_ground = Ground::from_media(!crate::shell::modal_scrim_active(s));
    let time_font = if exo_kit::glass::liquid() && imm_ground.is_art() {
        exo_kit::glass_label_style(type_tabular(type_detail()))
    } else {
        type_tabular(type_detail())
    };
    let art_radius = if art_size >= 320.0 {
        exo_kit::RADIUS_FIELD
    } else {
        RADIUS_COVER
    };
    #[cfg(test)]
    let mark = art_img
        .as_ref()
        .map(|img| track_art_mark(&format!("music-immerse-art-{track_key}"), img));
    let art_content = if art_img.is_some() {
        render_art_image(art_img, Some(art_size), art_radius, false)
    } else {
        el().size(art_size, art_size)
            .radius(art_radius)
            .fill(BG)
            .box_shadow(rune::Shadow {
                spread: 1.0,
                color: hairline_strong(),
                inset: true,
                ..rune::Shadow::default()
            })
            .center()
            .child(icon_music(20.0, fg_on_art()))
    };

    #[cfg(test)]
    let art_content = art_content.mark(mark.unwrap_or_default());

    let cover_transition = if reduced {
        reduced_fade_transition()
    } else {
        Transition::asymmetric(
            Transition::offset(24.0, 0.0).combined(Transition::opacity()),
            Transition::offset(-24.0, 0.0).combined(Transition::opacity()),
        )
        .springs(SpringPair::new(MOTION_STANDARD, MOTION_FAST))
    };

    let mut art_card = hero_flight(
        el().key(format!("music-immerse-art-{track_key}"))
            .size(art_size, art_size)
            .radius(art_radius)
            .clip_rounded(art_radius)
            .shadow(40.0, 120.0, shadow_cover_lifted())
            .transition(cover_transition)
            .child(art_content),
        format!("music-now-playing-art-{track_key}"),
    );
    art_card = art_card
        .hit()
        .cursor(if fs_cursor_hidden {
            Cursor::Hidden
        } else {
            Cursor::Pointer
        })
        .on_double_press(|s: &mut AppState, tx: &mut Tx| {
            toggle_music_fullscreen(s, tx, "music-immersion-fullscreen");
        });
    if !s.media.music_track_uri.is_empty() {
        art_card = art_card.on_wheel(|s: &mut AppState, w, tx| {
            if w.dy.abs() > 0.01 && !w.mods.ctrl {
                s.wake_immersion_controls(Some(tx));
                s.music_step_volume_pct(if w.dy > 0.0 { 5 } else { -5 });
                return true;
            }
            false
        });
    }

    let art_frame_size = art_size + art_pad * 2.0;
    let art_frame = el()
        .size(art_frame_size, art_frame_size)
        .center()
        .child(art_card);

    let words = col()
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .gap(SPACE_4)
        .child(
            text(title)
                .key("music-immersion-title")
                .role("heading")
                .font(title_font)
                .color(FG)
                .w_full()
                .truncate(),
        )
        .child(song_artists_row(s, pb, true, true, Some(sub_font), true));
    let more_key = "music-immersion-more";
    let more_open = matches!(
        s.media.music_menu,
        Some(MusicMenu::TrackMore { ref anchor_key, .. }) if anchor_key == more_key
    );
    let immersion_more = (!s.media.music_track_uri.is_empty()).then(|| {
        let label = format!("More for {title}");
        IconBtn::plain(more_key, label.clone(), icon_more_horiz(16.0, FG))
            .ground(control_ground(imm_ground))
            .expanded(more_open)
            .on_press_tx(move |s: &mut AppState, tx| {
                s.wake_immersion_controls(Some(tx));
                if matches!(
                    s.media.music_menu,
                    Some(MusicMenu::TrackMore { ref anchor_key, .. }) if anchor_key == more_key
                ) {
                    s.media.music_menu = None;
                } else if let Some(track) = current_playing_track(s) {
                    s.load_music_user_playlists();
                    s.media.music_menu = Some(MusicMenu::TrackMore {
                        track,
                        index: 0,
                        total: 1,
                        playlist: None,
                        show_album: true,
                        liked_page: false,
                        can_move: false,
                        whole: false,
                        anchor_key: more_key.into(),
                        point: None,
                        open_submenu: None,
                    });
                }
            })
            .help(label)
    });
    let meta_actions = row()
        .gap(CONTROL_GAP)
        .center_y()
        .child(verdict_controls(s, imm_ground))
        .children(immersion_more);
    let meta = row()
        .key("music-immersion-meta")
        .min_w(0.0)
        .gap(CONTROL_GAP * 1.5)
        .items_end()
        .child(words)
        .child(meta_actions);
    let left_col = if stacked {
        row()
            .w(left_col_w)
            .gap(SPACE_16)
            .center_y()
            .child(art_frame)
            .child(meta.grow(1.0).w(0.0))
    } else {
        col()
            .w(left_col_w)
            .items_start()
            .gap(art_gap)
            .child(art_frame)
            .child(meta.w(left_col_w).px(art_pad))
    };

    let cap_ground = if imm_ground.is_art() {
        Ground::Glass
    } else {
        imm_ground
    };
    let left_h = art_frame_size + art_gap + meta_h;
    let right_h = if queue_tab {
        avail_h.min(left_h.max(640.0))
    } else {
        avail_h.min((left_h + 160.0).max(720.0))
    };
    let right_max_w = if queue_tab {
        STAGE_QUEUE_MAX_W
    } else {
        READING_MAX_W.max((vp_w * 0.44).min(1040.0))
    };
    let mut right_col = col()
        .key("music-immersion-side")
        .grow(1.0)
        .min_w(0.0)
        .max_w(right_max_w)
        .min_h(0.0)
        .gap(CONTROL_GAP * 1.5);
    right_col = if stacked {
        right_col.h_full()
    } else {
        right_col.h(right_h)
    };
    let tail = stage_pb
        + if stacked {
            0.0
        } else {
            (avail_h - right_h) * 0.5
        };
    if queue_tab {
        right_col = right_col.child(immersion_queue_column(s, scale, tail));
    } else if s.media.music_lyrics_lines.is_empty() {
        // Short status text must never sit underneath the scrolling lyric fades.
        right_col = right_col.child(
            el().key("music-immersion-lyrics")
                .w_full()
                .grow(1.0)
                .center()
                .child(lyrics_view(s, true)),
        );
    } else {
        let scroll_y_cell = s.media.music_lyrics_scroll_y.clone();
        let stack_fade = ((avail_h - art_frame_size - stack_gap) * 0.16).clamp(0.0, 32.0);
        let fade_top = if stacked {
            stack_fade
        } else {
            (right_h * 0.18).clamp(32.0, 140.0)
        };
        let fade_bottom = if stacked {
            stack_fade
        } else {
            (right_h * 0.22).clamp(32.0, 170.0)
        };
        right_col = right_col.child(
            col()
                .key("music-immersion-lyrics")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(-tail))
                .scroll_margin(stage_pb)
                .min_w(0.0)
                .min_h(0.0)
                .clip_fade(0.0, fade_top, 0.0, fade_bottom.min(dock_bottom))
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .on_scroll_offset(move |pos| scroll_y_cell.set(pos.offset[1]))
                .on_layout_tx(move |s: &mut AppState, mut r, tx| {
                    r[3] = (r[3] - tail).max(0.0);
                    let before = s.media.music_lyrics_viewport_rect.get();
                    s.media.music_lyrics_viewport_rect.set(r);
                    if (before[3] - r[3]).abs() > 0.5 {
                        s.media.music_lyrics_scroll_pending = true;
                    }
                    crate::music_sound::lyrics_follow(s, tx);
                    tx.live_only();
                })
                .child(col().w_full().pb(tail).child(lyrics_view(s, true))),
        );
    }

    let stage = if stacked {
        col()
            .w_full()
            .h_full()
            .pt(stage_pt)
            .pb(stage_pb)
            .px(side_x)
            .gap(stack_gap)
            .child(left_col)
            .child(right_col.w_full())
    } else {
        row()
            .w_full()
            .h_full()
            .pt(stage_pt)
            .pb(stage_pb)
            .px(side_x)
            .gap(stage_gap)
            .justify_center()
            .items_center()
            .child(left_col)
            .child(right_col)
    };

    let leave_btn = Btn::plain("music-immersion-close", "Back")
        .pad_x(if exo_kit::glass::liquid() && imm_ground.is_art() {
            SPACE_12
        } else {
            0.0
        })
        .icon(icon_chevron_down(16.0, FG))
        .on_art(imm_ground.is_art())
        .on_press_tx(|s: &mut AppState, tx| close_music_immersion(s, tx))
        .help(tip(s, "Back", Shortcut::Close));
    let fs_btn = (!fullscreen).then(|| {
        IconBtn::plain(
            "music-immersion-fullscreen",
            "Full screen",
            icon_fullscreen(20.0, FG),
        )
        .on_art(imm_ground.is_art())
        .on_press_tx(|s: &mut AppState, tx| {
            enter_music_fullscreen(s, tx, "music-immersion-fullscreen");
        })
        .help(tip(s, "Full screen", Shortcut::Fullscreen))
    });
    let mut head = row()
        .key("music-immersion-head")
        .pin(Some(head_x), Some(head_top), Some(head_x), None)
        .h(CONTROL_H)
        .justify_between()
        .center_y()
        .child(leave_btn)
        .children(fs_btn);
    if fullscreen {
        head = head.live_opacity(
            s.media
                .music_live_imm_chrome_opacity
                .smooth(MOTION_STANDARD),
        );
        if fs_cursor_hidden {
            head = head.inert();
        }
    }

    let view_tabs: [(&str, &str); 2] = [("lyrics", "Lyrics"), ("queue", "Queue")];
    let tabs_w = view_tabs
        .iter()
        .map(|(_, name)| rune::text::advance(name, type_control()).ceil() + SPACE_16 * 2.0)
        .sum::<f32>()
        + SPACE_2
        + CONTROL_GAP * 1.5;
    let dock_layout = immersion_dock_layout(vp_w, vp_h, tabs_w);
    let capsule_w = dock_layout.capsule_w;
    let pad_x = dock_layout.pad_x;
    let seek_w = dock_layout.seek_w;
    let progress = row()
        .key("music-immersion-progress")
        .w_full()
        .gap(TRANSPORT_TIME_GAP)
        .center_y()
        .child(
            row().w(TRANSPORT_TIME_W).child(
                text(format_time_clock(pos_ms))
                    .live_text(&s.media.music_live_pos_text)
                    .font(time_font)
                    .color(if exo_kit::glass::liquid() && imm_ground.is_art() {
                        exo_kit::inactive_ink_on_glass()
                    } else {
                        fg_on_art_body()
                    }),
            ),
        )
        .child(seek_slider(s, seek_w, pos_ms, dur_ms, can_seek))
        .child(
            row().w(TRANSPORT_TIME_W).justify_end().child(
                text(format_remaining_clock(pos_ms, dur_ms))
                    .live_text(&s.media.music_live_rem_text)
                    .font(time_font)
                    .color(if exo_kit::glass::liquid() && imm_ground.is_art() {
                        exo_kit::inactive_ink_on_glass()
                    } else {
                        fg_on_art_body()
                    }),
            ),
        );

    let devices_open = s.media.music_immersion_drawer == Some(MusicPanel::Devices);
    let control_gap = dock_layout.control_gap;
    let left_w = dock_layout.left_w;
    let right_w = dock_layout.right_w;
    let device: Option<El> = s.media.music_service.has_devices().then(|| {
        let label = device_label(s);
        select_trigger(
            SelectTrigger::new(
                "music-immersion-devices",
                format!("{label}, output device"),
                label,
            )
            .leading(Some(icon_monitor(18.0, FG)))
            .open(devices_open),
            |s: &mut AppState, tx| {
                s.wake_immersion_controls(Some(tx));
                if s.media.music_immersion_drawer == Some(MusicPanel::Devices) {
                    s.media.music_immersion_drawer = None;
                } else {
                    if s.media.music_immersion_drawer == Some(MusicPanel::Queue) {
                        tx.instant();
                    }
                    s.media.music_immersion_drawer = Some(MusicPanel::Devices);
                    s.load_music_devices();
                }
            },
        )
    });
    let volume_w = dock_layout.volume_w;
    let mut volume_group = row()
        .key("music-immersion-volume")
        .gap(SPACE_4)
        .center_y()
        .child(mute_button(
            s,
            "music-immersion-mute",
            cap_ground,
            TRANSPORT_BTN,
        ));
    if volume_w >= 48.0 {
        volume_group = volume_group.child(volume_slider(
            s,
            "music-immersion-vol-slider",
            volume_w,
            Ground::Void,
        ));
    }
    let mut right_side = row()
        .w(right_w)
        .min_w(0.0)
        .gap(CONTROL_GAP * 1.5)
        .justify_end()
        .center_y()
        .child(volume_group);
    {
        let mut tabs = PillTabs::new(
            "music-immersion-tab",
            "Now playing",
            if queue_tab { "queue" } else { "lyrics" },
            |s: &mut AppState, value, tx| {
                s.wake_immersion_controls(Some(tx));
                show_immersion_queue(s, tx, value == "queue");
            },
        )
        .height(CONTROL_H)
        .pad_x(SPACE_16)
        .gap(SPACE_2);
        for &(value, label) in &view_tabs {
            tabs = tabs.tab(value, label);
        }
        // A focused tablist normally consumes letters for type-select before window shortcuts.
        right_side = right_side.child(tabs.build().on_key(|s: &mut AppState, ev, tx| {
            if ev.mods != Default::default()
                || !matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("q") || t.eq_ignore_ascii_case("l"))
                || !handle_key(s, ev, tx)
            {
                return false;
            }
            let focus = if s.media.music_immersion_drawer == Some(MusicPanel::Queue) {
                "music-immersion-tab-queue"
            } else {
                "music-immersion-tab-lyrics"
            };
            tx.focus(focus, true);
            true
        }));
    }

    let controls_row = row()
        .key("music-immersion-controls")
        .w_full()
        .h(play_size)
        .center_y()
        .justify_between()
        .child(row().w(left_w).min_w(0.0).center_y().children(device))
        .child(playback_controls(s, play_size, control_gap, cap_ground))
        .child(right_side);

    let transport_dock = col()
        .key("music-immersion-dock")
        .hit()
        .cursor(Cursor::Default)
        .on_pointer_move_local(|s: &mut AppState, _, tx| {
            let reveal_cursor =
                s.is_music_fullscreen() && s.media.music_immersion_chrome_faded.get();
            s.wake_immersion_controls(Some(tx));
            if !reveal_cursor {
                tx.live_only();
            }
        })
        .w(capsule_w)
        .h(dock_h)
        .px(pad_x)
        .gap(SPACE_8)
        .justify_center()
        .child(progress)
        .child(controls_row);
    let transport_dock = if exo_kit::glass::liquid() && imm_ground.is_art() {
        exo_kit::glass::rounded_surface(transport_dock.radius(RADIUS_PILL), false)
    } else {
        glass(transport_dock, imm_ground)
    };

    let mut dock_layer = row()
        .pin(Some(0.0), None, Some(0.0), Some(dock_bottom))
        .justify_center()
        .live_opacity(
            s.media
                .music_live_imm_chrome_opacity
                .smooth(MOTION_STANDARD),
        )
        .child(transport_dock);
    if fs_cursor_hidden {
        dock_layer = dock_layer.inert();
    }

    let chrome = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(head)
        .child(dock_layer);
    el().key("music-immersion-fg")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(stage)
        .child(exo_kit::glass::frame_capture())
        .child(chrome)
}
