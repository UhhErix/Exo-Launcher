use crate::discord::DcFocus;
use crate::discord::avatar_box;
use crate::discord_chat;
use crate::discord_state::DiscordSettingsPage;
use crate::discord_threads::{
    dc_drawer_transition, dc_finish_modal, dc_modal_size, dc_scroll_fade, dc_window_bounds,
};
use crate::discord_voice_state::{GoLiveTab, StreamPhase, VoicePanel};
use crate::state::{AppState, ContextMenuTarget};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    BG, Btn, BtnKind, Chip, DISABLED_ALPHA, ExoScrollBar, FG, Ground, INSET_X, INSET_Y, IconBtn,
    MOTION_IN, MOTION_OUT, Material, PRESS_SCALE, PRIMARY_FG, RADIUS_COVER, RADIUS_PILL,
    RADIUS_RAISED, RADIUS_SMALL, ROW_PRESS_SCALE, bad, chip_row, control_fill, divider,
    fg_secondary, good, hairline, hover_fill, icon_app_window, icon_chat, icon_chevron_left,
    icon_close, icon_hand, icon_headphones, icon_headphones_off, icon_lock, icon_maximize,
    icon_mic, icon_mic_off, icon_monitor, icon_music, icon_phone, icon_phone_off, icon_refresh,
    icon_screen_share, icon_search, icon_settings, icon_video, icon_volume, icon_volume_off,
    material, modal_card_transition, modal_host, pressed_fill, switch_pill, type_body,
    type_control, type_detail, type_label, type_section, type_title, warn,
};

use exo_rpc::{
    DiscordChannel, DiscordGoLiveStatsEvent, DiscordSoundItem, DiscordVoiceMember, GoLiveSource,
};
use rune::{
    Cursor, El, Key, ScrollSpec, SurfaceFit, TextEdit, col, edit_access, el, row, text, text_input,
};
use serde_json::json;

pub fn fit_tiles(width: f32, height: f32, count: usize, gap: f32) -> f32 {
    if count == 0 || width <= 0.0 || height <= 0.0 {
        return 320.0;
    }
    let mut best = 0.0_f32;
    for cols in 1..=count {
        let rows = count.div_ceil(cols);
        let cw = (width - gap * (cols.saturating_sub(1) as f32)) / (cols as f32);
        let ch = (height - gap * (rows.saturating_sub(1) as f32)) / (rows as f32) * (16.0 / 9.0);
        best = best.max(cw.min(ch));
    }
    best.min(1280.0).floor().max(120.0)
}

fn stream_tile_metrics(avail_h: f32) -> (f32, f32) {
    let tile_h = (avail_h * 0.08).clamp(28.0, 112.0);
    let gap = if avail_h < 520.0 { 8.0 } else { 14.0 };
    (tile_h, gap)
}

fn stage_tile_width(stage_w: f32, stage_h: f32, count: usize, gap: f32) -> f32 {
    if count == 0 {
        return 420.0;
    }
    let n = count as f32;
    let row = if stage_w > 0.0 {
        ((stage_w - gap * (n - 1.0) - 2.0).max(0.0) / n).floor()
    } else {
        0.0
    };
    if row >= 240.0 {
        return row.min(560.0);
    }
    if stage_w > 0.0 && stage_h > 0.0 {
        return fit_tiles(stage_w, stage_h, count, gap).min(480.0);
    }
    if count == 1 { 420.0 } else { 280.0 }
}

fn note_stage_size(s: &mut AppState, r: [f32; 4]) {
    if r[2] > 0.0 && r[3] > 0.0 {
        let next = (r[2], r[3]);
        if (s.discord.voice_ui.stage_size.0 - next.0).abs() > 2.0
            || (s.discord.voice_ui.stage_size.1 - next.1).abs() > 2.0
        {
            s.discord.voice_ui.stage_size = next;
        }
    }
}

fn format_golive_stats(st: &DiscordGoLiveStatsEvent) -> String {
    let codec = st
        .codec
        .as_deref()
        .filter(|c| !c.is_empty())
        .map(|c| format!("{c} · "))
        .unwrap_or_default();
    let rate = if let Some(max) = st.max.filter(|&m| m > 0.0) {
        format!("up to {:.1} Mbps", max / 1_000_000.0)
    } else {
        format!("{:.1} Mbps", st.bitrate / 1_000_000.0)
    };
    let sound = st
        .sound
        .as_deref()
        .filter(|x| !x.is_empty())
        .map(|x| format!(" · {x}"))
        .unwrap_or_default();
    format!(
        "{}×{} · {:.0} fps · {codec}{rate}{sound}",
        st.width, st.height, st.fps
    )
}

fn screen_meta(src: &GoLiveSource) -> Option<String> {
    if src.kind != "screen" {
        return None;
    }
    let mut parts = Vec::new();
    if src.width > 0 && src.height > 0 {
        parts.push(format!("{}×{}", src.width, src.height));
    }
    if src.hz > 0 {
        parts.push(format!("{} Hz", src.hz));
    }
    if src.primary {
        parts.push("Primary".into());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

const CALL_BAR_FULL_MIN_STAGE_W: f32 = 760.0;
const VOICE_CHAT_W: f32 = 420.0;
const VOICE_CHAT_SIDE_MIN: f32 = 480.0;

pub(crate) fn call_bar_should_be_compact(stage_width: f32) -> bool {
    stage_width < CALL_BAR_FULL_MIN_STAGE_W
}

fn estimated_stage_width(s: &AppState, chat_open: bool) -> f32 {
    if s.discord.voice_ui.stage_size.0 > 0.0 {
        return s.discord.voice_ui.stage_size.0 + 36.0;
    }
    let (avail_w, _) = dc_window_bounds(s);
    let content_w = (avail_w - 312.0).max(280.0);
    if chat_open && !voice_chat_is_overlay(s) {
        (content_w - 12.0 - VOICE_CHAT_W).max(260.0)
    } else {
        content_w
    }
}

fn stage_inner_width(s: &AppState) -> f32 {
    if s.discord.voice_ui.stage_size.0 > 0.0 {
        return s.discord.voice_ui.stage_size.0;
    }
    estimated_stage_width(s, false)
}

pub(crate) fn voice_chat_is_overlay(s: &AppState) -> bool {
    let (avail_w, _) = dc_window_bounds(s);
    let content_w = (avail_w - 312.0).max(280.0);
    (content_w - 12.0 - VOICE_CHAT_W) < VOICE_CHAT_SIDE_MIN
}

#[derive(Clone, Copy, PartialEq)]
enum BarState {
    Off,
    On,
    Broadcasting,
    Silenced,
}

impl BarState {
    fn when(on: bool, state: Self) -> Self {
        if on { state } else { Self::Off }
    }
}

fn bar_word_btn(
    key: &'static str,
    word: &'static str,
    label: &'static str,
    state: BarState,
    compact: bool,
    icon: El,
) -> El {
    let kind = if state == BarState::Silenced {
        BtnKind::Destructive
    } else {
        BtnKind::Quiet
    };
    let checked = state != BarState::Off;
    if compact {
        let mut button = IconBtn::new(kind, key, label, icon).checked(checked);
        if state == BarState::Broadcasting {
            button = button.broadcast_look();
        }
        button.build().size(40.0, 40.0)
    } else {
        let mut button = Btn::new(kind, key, word)
            .aria_label(label)
            .icon(icon)
            .checked(checked);
        if state == BarState::Broadcasting {
            button = button.broadcast_look();
        }
        button.build().h(40.0)
    }
}

fn bar_divider() -> El {
    row()
        .w(4.0)
        .h(24.0)
        .center()
        .child(el().w(1.0).h(24.0).fill(hairline()))
}

fn stream_theater(s: &AppState, user_id: &str, members: &[DiscordVoiceMember]) -> El {
    let streamer_name = members
        .iter()
        .find(|m| m.id == user_id)
        .map(|m| m.name.clone())
        .unwrap_or_else(|| "Stream".into());

    let phase = s.discord.voice_ui.stream_phase.clone();
    let feed = s.discord.voice_ui.stream_pixels_for(user_id);
    let mix = s
        .discord
        .voice_ui
        .user_mix
        .get(user_id)
        .cloned()
        .unwrap_or_default();
    let uid_mute = user_id.to_string();
    let uid_retry = user_id.to_string();
    let fs = s.discord.voice_ui.fullscreen_stream;
    let playing = matches!(phase, StreamPhase::Playing) && feed.is_some();

    let mut telemetry = String::new();
    let mut surface = el()
        .key("dc-stream-surface")
        .aspect_fit(16.0 / 9.0)
        .radius(RADIUS_RAISED)
        .clip_rounded(RADIUS_RAISED)
        .fill(BG)
        .center()
        .on_hover_change(|s: &mut AppState, inside, _| {
            if s.discord.voice_ui.stream_overlay != inside {
                s.discord.voice_ui.stream_overlay = inside;
            }
        });

    if let (StreamPhase::Playing, Some((pixels, stats))) = (&phase, feed) {
        let codec_label = if stats.codec.eq_ignore_ascii_case("h265") {
            "H.265 hardware"
        } else if stats.hardware {
            "H.264 hardware"
        } else {
            "H.264"
        };
        telemetry = if stats.width > 0 && stats.height > 0 {
            format!(
                "{}×{} · {:.0} fps · {codec_label}",
                stats.width,
                stats.height,
                stats.fps.max(1.0)
            )
        } else {
            format!("Decoding {codec_label}…")
        };
        surface = surface.child(
            el().key("dc-stream-video")
                .w_full()
                .h_full()
                .pixels_fit(&pixels, SurfaceFit::Fit),
        );
    } else if let StreamPhase::Failed(why) = &phase {
        surface = surface.child(
            col()
                .key("dc-stream-stopped")
                .center()
                .gap(10.0)
                .px(24.0)
                .child(
                    el().size(52.0, 52.0)
                        .radius(26.0)
                        .center()
                        .child(icon_close(20.0, bad())),
                )
                .child(text(why.clone()).font(type_body()).color(fg_secondary()))
                .child(
                    Btn::quiet("dc-stream-retry", "Try again")
                        .icon(icon_refresh(16.0, FG))
                        .on_press(move |s: &mut AppState| s.watch_discord_stream(&uid_retry)),
                ),
        );
    } else {
        surface = surface.child(
            col()
                .key("dc-stream-waiting")
                .center()
                .gap(10.0)
                .child(
                    el().size(52.0, 52.0)
                        .radius(26.0)
                        .center()
                        .child(icon_screen_share(20.0, fg_secondary())),
                )
                .child(
                    text(format!("Connecting to {streamer_name}’s stream…"))
                        .font(type_body())
                        .color(fg_secondary()),
                ),
        );
    }

    let mut title = row()
        .gap(8.0)
        .center_y()
        .grow(1.0)
        .min_w(0.0)
        .child(exo_kit::live_tag())
        .child(text(streamer_name).font(type_section()).color(FG));
    if !telemetry.is_empty() {
        title = title.child(
            text(telemetry)
                .font(type_label())
                .color(fg_secondary())
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    }

    let tools = row()
        .gap(6.0)
        .center_y()
        .child(
            IconBtn::quiet(
                "dc-stream-mute",
                if mix.stream_muted {
                    "Unmute stream"
                } else {
                    "Mute stream"
                },
                icon_volume(16.0, FG),
            )
            .checked_icon(icon_volume_off(16.0, FG))
            .checked(mix.stream_muted)
            .on_press(move |s: &mut AppState| {
                s.set_discord_user_mix(&uid_mute, None, None, Some(!mix.stream_muted));
            }),
        )
        .child(
            IconBtn::quiet(
                "dc-stream-fs",
                if fs {
                    "Compact stream"
                } else {
                    "Expand stream"
                },
                icon_maximize(16.0, FG),
            )
            .checked(fs)
            .on_press(|s: &mut AppState| {
                s.discord.voice_ui.fullscreen_stream = !s.discord.voice_ui.fullscreen_stream;
            }),
        )
        .child(
            IconBtn::quiet("dc-stream-stop", "Stop watching", icon_close(16.0, FG))
                .on_press(|s: &mut AppState| s.stop_watching_discord_stream()),
        );

    // Over the picture the strip spans it; over black it hugs its words.
    let overlay = row()
        .key("dc-stream-overlay")
        .pin(Some(10.0), Some(10.0), playing.then_some(10.0), None)
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .justify_between()
        .child(title)
        .child(tools);
    let show_overlay = s.discord.voice_ui.stream_overlay || !playing;
    if show_overlay {
        surface = surface.child(material(
            overlay,
            Material::Bar,
            Ground::from_media(playing),
        ));
    }

    col()
        .key("dc-stream-theater")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(surface)
}

fn participant_tile(
    s: &AppState,
    guild_id: Option<&str>,
    m: &DiscordVoiceMember,
    compact: bool,
    tile_w: f32,
    can_demote: Option<(String, String)>,
    scale: f32,
) -> El {
    let muted_by_you = s
        .discord
        .voice_ui
        .user_mix
        .get(&m.id)
        .is_some_and(|mix| mix.muted);
    let speaking = s.discord.speaking.contains(&m.id) && !muted_by_you;
    let is_watching = s.discord.voice_ui.watching_stream.as_deref() == Some(m.id.as_str());
    let uid_watch = m.id.clone();
    let uid_profile = m.id.clone();
    let name_profile = m.name.clone();
    let avatar_profile = m.avatar.clone();
    let ctx_target = ContextMenuTarget::DiscordMember {
        guild_id: guild_id.map(str::to_string),
        user_id: m.id.clone(),
        name: m.name.clone(),
        username: None,
        in_voice: true,
    };

    let (w, h) = (tile_w, (tile_w * 9.0 / 16.0).round());
    // A short tile becomes a name chip: one row of initial and name, so nothing is cut off.
    let tight = compact && h < 96.0;
    let av_size = if tight {
        (h * 0.44).clamp(16.0, 32.0)
    } else if compact {
        if w < 144.0 { 30.0 } else { 36.0 }
    } else if w >= 600.0 {
        112.0
    } else {
        72.0
    };

    let mut tile = el()
        .key(format!("dc-stage-tile-{}", m.id))
        .role("group")
        .label(m.name.clone())
        .focusable(true)
        .dc_focus(RADIUS_RAISED)
        .size(w, h)
        .radius(RADIUS_RAISED)
        .clip_rounded(RADIUS_RAISED)
        .fill(BG)
        .hit()
        .cursor(Cursor::Pointer)
        .on_secondary_press(move |s: &mut AppState, p, _| {
            s.open_context_menu(ctx_target.clone(), p.x, p.y);
        })
        .on_press(move |s: &mut AppState| {
            crate::discord_profile::open_profile(
                s,
                &uid_profile,
                &name_profile,
                "",
                avatar_profile.as_deref(),
            );
        });

    if let Some(av_url) = m.avatar.as_deref()
        && let Some(img) = s.discord_remote_image_sized(av_url, 128.0, scale)
    {
        tile = tile
            .child(
                el().pin(Some(-24.0), Some(-24.0), Some(-24.0), Some(-24.0))
                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
                    .blur(36.0)
                    .opacity(0.42),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(BG.alpha(0.48)),
            );
    }

    let mut center_col = if tight {
        row().w_full().h_full().px(8.0).gap(6.0).center_y()
    } else {
        col()
            .w_full()
            .h_full()
            .pb(if compact { 20.0 } else { 0.0 })
            .center()
            .gap(if compact { 6.0 } else { 10.0 })
    }
    .child(avatar_box(
        s,
        m.avatar.as_deref(),
        &m.name,
        av_size,
        av_size * 0.5,
        None,
        speaking,
        scale,
    ));

    if tight {
        let mut line = row().min_w(0.0).grow(1.0).gap(4.0).center_y().child(
            text(m.name.clone())
                .font(type_detail())
                .color(FG)
                .truncate(),
        );
        if m.deaf || m.server_deaf {
            line = line.child(icon_headphones_off(12.0, bad()));
        } else if m.mute || m.server_mute || muted_by_you {
            line = line.child(icon_mic_off(12.0, warn()));
        }
        center_col = center_col.child(line);
    }

    let is_me = s.discord.home.me.as_ref().is_some_and(|me| me.id == m.id);
    if m.stream && !is_me && !tight {
        center_col = center_col.child(
            row()
                .key(format!("dc-watch-{}", m.id))
                .role("button")
                .label(if is_watching {
                    "Stop watching stream"
                } else {
                    "Watch stream"
                })
                .checked(is_watching)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .dc_focus(RADIUS_PILL)
                .hit()
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .h(if compact { 24.0 } else { 28.0 })
                .px(if compact { 10.0 } else { 12.0 })
                .gap(6.0)
                .center_y()
                .radius(RADIUS_PILL)
                .fill(if is_watching {
                    exo_kit::track_fill()
                } else {
                    control_fill()
                })
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .on_press(move |s: &mut AppState| {
                    if is_watching {
                        s.stop_watching_discord_stream();
                    } else {
                        s.watch_discord_stream(&uid_watch);
                    }
                })
                .child(icon_screen_share(
                    12.0,
                    if is_watching { good() } else { FG },
                ))
                .child(
                    text(if is_watching {
                        "Watching"
                    } else {
                        "Watch stream"
                    })
                    .font(type_label())
                    .color(if is_watching { good() } else { FG }),
                ),
        );
    }

    if let Some((gid_d, cid_d)) = can_demote {
        let uid_d = m.id.clone();
        center_col = center_col.child(
            Btn::quiet(format!("dc-demote-{}", m.id), "Move to audience")
                .compact()
                .on_press(move |s: &mut AppState| {
                    s.set_discord_stage_state(&gid_d, &cid_d, Some(&uid_d), Some(true), None);
                }),
        );
    }

    tile = tile.child(center_col);

    if m.stream && !tight {
        tile = tile.child(
            el().pin(None, Some(10.0), Some(10.0), None)
                .child(exo_kit::live_tag()),
        );
    }

    let mut badge = row()
        .pin(Some(14.0), None, None, Some(12.0))
        .h(22.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(BG.alpha(0.60))
        .child(
            text(m.name.clone())
                .font(type_detail())
                .color(FG)
                .truncate(),
        );

    if m.deaf || m.server_deaf {
        badge = badge.child(icon_headphones_off(12.0, bad()));
    } else if m.mute || m.server_mute || muted_by_you {
        badge = badge.child(icon_mic_off(12.0, warn()));
    }

    if !tight {
        tile = tile.child(badge);
    }

    tile = tile.child(
        el().key(format!("dc-stage-ring-{}", m.id))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(RADIUS_RAISED)
            .border(2.0, good())
            .opacity(if speaking { 1.0 } else { 0.0 })
            .motion(MOTION_OUT)
            .inert(),
    );

    tile
}

fn my_stream_tile(s: &AppState, members: &[DiscordVoiceMember], tile_w: f32, scale: f32) -> El {
    let tile_h = (tile_w * 9.0 / 16.0).round();
    let title = s
        .discord
        .voice_ui
        .golive_title
        .clone()
        .unwrap_or_else(|| "Live stream".into());
    let stats_line = s
        .discord
        .voice_ui
        .golive_stats
        .as_ref()
        .map(format_golive_stats);
    let viewers: Vec<&DiscordVoiceMember> = s
        .discord
        .voice_ui
        .golive_viewers
        .iter()
        .filter_map(|id| members.iter().find(|m| &m.id == id))
        .collect();

    let mut tile = el()
        .key("dc-my-stream-tile")
        .size(tile_w, tile_h)
        .radius(RADIUS_RAISED)
        .clip_rounded(RADIUS_RAISED)
        .fill(BG);

    if let Some(me_id) = s.discord.home.me.as_ref().map(|m| m.id.as_str())
        && let Some(dec) = s
            .discord
            .voice_ui
            .decoders
            .get(&("self".to_string(), me_id.to_string()))
    {
        tile = tile.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(&dec.pixels, SurfaceFit::Fit),
        );
    } else {
        tile = tile.child(
            col()
                .w_full()
                .h_full()
                .center()
                .gap(8.0)
                .child(icon_screen_share(20.0, FG))
                .child(text(title.clone()).font(type_section()).color(FG)),
        );
    }

    let narrow = tile_w < 300.0;
    let mut controls = row().pin(None, Some(8.0), Some(8.0), None).gap(6.0);
    controls = controls.child(if narrow {
        IconBtn::plain(
            "dc-mystream-hide",
            "Hide preview",
            icon_screen_share(14.0, fg_secondary()),
        )
        .build()
        .size(28.0, 28.0)
    } else {
        Btn::quiet("dc-mystream-hide", "Hide preview")
            .compact()
            .on_press(|s: &mut AppState| {
                s.discord.voice_ui.golive_preview_shown = false;
                s.want_own_stream_frames(false);
            })
    });
    controls = controls.child(if narrow {
        IconBtn::new(
            BtnKind::Destructive,
            "dc-mystream-stop",
            "Stop streaming",
            icon_close(14.0, bad()),
        )
        .build()
        .size(28.0, 28.0)
    } else {
        Btn::destructive("dc-mystream-stop", "Stop streaming")
            .compact()
            .icon(icon_close(12.0, bad()))
            .on_press(|s: &mut AppState| s.stop_discord_golive())
    });
    tile = tile.child(controls);

    let badge_text = match stats_line {
        Some(st) if narrow => st,
        Some(st) => format!("{title} · {st}"),
        None => title,
    };
    tile = tile.child(
        row()
            .pin(Some(12.0), None, None, Some(10.0))
            .px(10.0)
            .py(4.0)
            .radius(RADIUS_PILL)
            .fill(BG.alpha(0.76))
            .child(text(badge_text).font(type_label()).color(FG).truncate()),
    );

    if !viewers.is_empty() {
        let mut vrow = row()
            .pin(None, None, Some(12.0), Some(10.0))
            .px(8.0)
            .py(4.0)
            .gap(4.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(BG.alpha(0.76));
        for v in viewers.iter().take(3) {
            vrow = vrow.child(avatar_box(
                s,
                v.avatar.as_deref(),
                &v.name,
                20.0,
                10.0,
                None,
                false,
                scale,
            ));
        }
        if viewers.len() > 3 {
            vrow = vrow.child(
                text(format!("+{}", viewers.len() - 3))
                    .font(type_label())
                    .color(FG),
            );
        }
        tile = tile.child(vrow);
    }

    tile
}

fn close_golive_layer(s: &mut AppState) {
    if s.discord.voice_ui.golive_step_chosen.is_some() {
        s.discord.voice_ui.golive_step_chosen = None;
    } else {
        s.open_voice_panel(VoicePanel::None);
    }
}

fn golive_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let (w, max_h) = dc_modal_size(s, 860.0, 600.0);
    let close_btn = IconBtn::plain(
        "dc-gl-close",
        "Close share screen",
        icon_close(16.0, fg_secondary()),
    )
    .compact()
    .on_press(|s: &mut AppState| s.open_voice_panel(VoicePanel::None));

    if let Some(chosen) = s.discord.voice_ui.golive_step_chosen.as_ref() {
        let title = chosen.game.as_deref().unwrap_or(&chosen.title).to_string();
        let cur_h = s.discord.voice_ui.golive_height;
        let max_fps = if chosen.hz >= 15 { chosen.hz + 1 } else { 240 };
        let rates: Vec<i32> = [15, 30, 60, 120]
            .into_iter()
            .filter(|&r| r <= max_fps)
            .collect();
        let cur_fps = s
            .discord
            .voice_ui
            .golive_fps
            .min(*rates.last().unwrap_or(&60));
        let sound_on = s.discord.voice_ui.golive_sound;
        let res_note = if cur_h > 0 && chosen.height > 0 && cur_h > chosen.height {
            let what = if chosen.kind == "screen" {
                "screen"
            } else {
                "window"
            };
            Some(format!(
                "Your {what} is {}p, so this streams at {}p.",
                chosen.height, chosen.height
            ))
        } else {
            None
        };
        let sound_desc = if chosen.kind == "window" {
            format!(
                "Sends {}’s sound only.",
                chosen
                    .app
                    .as_deref()
                    .filter(|a| !a.is_empty())
                    .unwrap_or("this app")
            )
        } else {
            "Sends everything your PC plays, except Exo and the call.".into()
        };

        let head = col()
            .w_full()
            .child(
                row()
                    .w_full()
                    .px(INSET_X)
                    .py(INSET_Y)
                    .gap(10.0)
                    .center_y()
                    .child(
                        IconBtn::plain(
                            "dc-gl-back",
                            "Pick something else",
                            icon_chevron_left(16.0, FG),
                        )
                        .compact()
                        .on_press(|s: &mut AppState| s.discord.voice_ui.golive_step_chosen = None),
                    )
                    .child(if chosen.kind == "screen" {
                        icon_monitor(20.0, FG)
                    } else {
                        icon_app_window(20.0, FG)
                    })
                    .child(
                        text(title.clone())
                            .font(type_title())
                            .color(FG)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(close_btn),
            )
            .child(divider());

        let res_row = row()
            .role("radiogroup")
            .focus_group()
            .w_full()
            .gap(6.0)
            .flex_wrap()
            .children(
                [
                    (720, "720p"),
                    (1080, "1080p"),
                    (1440, "1440p"),
                    (0, "Source"),
                ]
                .into_iter()
                .map(|(h, lbl)| {
                    Chip::new(format!("dc-gl-res-{h}"), lbl, cur_h == h)
                        .role("radio")
                        .on_press(move |s: &mut AppState| s.discord.voice_ui.golive_height = h)
                }),
            );

        let fps_row = row()
            .role("radiogroup")
            .focus_group()
            .w_full()
            .gap(6.0)
            .flex_wrap()
            .children(rates.into_iter().map(|r| {
                Chip::new(format!("dc-gl-fps-{r}"), format!("{r} fps"), cur_fps == r)
                    .role("radio")
                    .on_press(move |s: &mut AppState| s.discord.voice_ui.golive_fps = r)
            }));

        let preview_box = el()
            .grow(1.0)
            .min_w(0.0)
            .h(if w >= 680.0 { 320.0 } else { 180.0 })
            .radius(RADIUS_COVER)
            .fill(BG)
            .center()
            .child(
                col()
                    .center()
                    .gap(8.0)
                    .child(if chosen.kind == "screen" {
                        icon_monitor(20.0, fg_secondary())
                    } else {
                        icon_app_window(20.0, fg_secondary())
                    })
                    .child(
                        text(chosen.title.clone())
                            .font(type_body())
                            .color(fg_secondary()),
                    )
                    .children(
                        screen_meta(chosen)
                            .map(|m| text(m).font(type_label()).color(fg_secondary())),
                    ),
            );

        let options = col()
            .w(if w >= 680.0 {
                320.0
            } else {
                (w - 40.0).max(260.0)
            })
            .gap(14.0)
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(text("Resolution").font(type_control()).color(FG))
                    .child(res_row)
                    .children(res_note.map(|n| {
                        text(n)
                            .font(type_label())
                            .color(fg_secondary())
                            .w_full()
                            .wrap()
                    })),
            )
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(text("Frame rate").font(type_control()).color(FG))
                    .child(fps_row),
            )
            .child(
                row()
                    .w_full()
                    .py(6.0)
                    .justify_between()
                    .center_y()
                    .gap(12.0)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text("Stream sound").font(type_control()).color(FG))
                            .child(
                                text(sound_desc)
                                    .font(type_label())
                                    .color(fg_secondary())
                                    .w_full()
                                    .wrap(),
                            ),
                    )
                    .child(
                        switch_pill("dc-gl-sound", "Stream sound", sound_on).on_press(
                            |s: &mut AppState| {
                                s.discord.voice_ui.golive_sound = !s.discord.voice_ui.golive_sound;
                            },
                        ),
                    ),
            )
            .children(s.discord.voice_ui.golive_error.as_ref().map(|e| {
                text(e.clone())
                    .font(type_detail())
                    .color(bad())
                    .w_full()
                    .wrap()
            }))
            .child(
                Btn::primary("dc-gl-start", "Start stream")
                    .icon(icon_screen_share(16.0, PRIMARY_FG))
                    .on_press(|s: &mut AppState| {
                        s.discord.voice_ui.golive_preview_shown = true;
                        s.want_own_stream_frames(true);
                        s.start_discord_golive();
                    })
                    .autofocus(),
            );

        let step_body = if w >= 680.0 {
            row().w_full().gap(18.0).child(preview_box).child(options)
        } else {
            col().w_full().gap(14.0).child(preview_box).child(options)
        };

        return dc_finish_modal(
            modal_host("dc-golive-panel", close_golive_layer)
                .label(format!("Stream settings: {title}"))
                .material(Material::Raised)
                .width(w)
                .max_h(max_h)
                .header(head)
                .child(step_body)
                .build(),
        );
    }

    let tab = s.discord.voice_ui.golive_tab;
    let apps_tab = Chip::new(
        "dc-gl-tab-apps",
        "Applications",
        tab == GoLiveTab::Applications,
    )
    .on_press(|s: &mut AppState| s.discord.voice_ui.golive_tab = GoLiveTab::Applications);
    let screens_tab = Chip::new("dc-gl-tab-screens", "Screens", tab == GoLiveTab::Screens)
        .on_press(|s: &mut AppState| s.discord.voice_ui.golive_tab = GoLiveTab::Screens);
    let tabs_header = col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(INSET_X)
                .py(INSET_Y)
                .gap(12.0)
                .justify_between()
                .center_y()
                .child(chip_row([
                    if tab == GoLiveTab::Applications {
                        apps_tab.autofocus()
                    } else {
                        apps_tab
                    },
                    if tab == GoLiveTab::Screens {
                        screens_tab.autofocus()
                    } else {
                        screens_tab
                    },
                ]))
                .child(close_btn),
        )
        .child(divider());

    let game_src = s
        .discord
        .voice_ui
        .golive_sources
        .iter()
        .find(|src| src.game.is_some());
    let want_kind = match tab {
        GoLiveTab::Applications => "window",
        GoLiveTab::Screens => "screen",
    };
    let filtered: Vec<&GoLiveSource> = s
        .discord
        .voice_ui
        .golive_sources
        .iter()
        .filter(|src| {
            src.kind == want_kind
                && !(tab == GoLiveTab::Applications && game_src.is_some_and(|g| g.id == src.id))
        })
        .collect();

    let mut body = col().w_full().gap(12.0);
    if s.discord.voice_ui.golive_service_disabled
        || s.discord.voice_ui.golive_capture_mode.as_deref() == Some("dxgi")
    {
        body = body.child(
            text(if s.discord.voice_ui.golive_service_disabled {
                "Using screen compatibility mode (Windows Capture Service is disabled)."
            } else {
                "Using screen compatibility mode."
            })
            .font(type_label())
            .color(fg_secondary()),
        );
    }

    if tab == GoLiveTab::Applications
        && let Some(game) = game_src
    {
        let g_clone = game.clone();
        let g_name = game.game.clone().unwrap_or_else(|| game.title.clone());
        body = body.child(
            row()
                .key("dc-gl-game-banner")
                .role("button")
                .label(format!("Share {g_name}"))
                .focusable(true)
                .dc_focus(RADIUS_COVER)
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .press_scale(ROW_PRESS_SCALE)
                .w_full()
                .padding(12.0)
                .gap(12.0)
                .center_y()
                .radius(RADIUS_COVER)
                .fill(BG.alpha(0.60))
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .on_press(move |s: &mut AppState| s.pick_golive_source(g_clone.clone()))
                .child(icon_app_window(20.0, FG))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text("Game").font(type_label()).color(fg_secondary()))
                        .child(text(g_name).font(type_section()).color(FG).truncate()),
                )
                .child(
                    row()
                        .h(28.0)
                        .px(12.0)
                        .center()
                        .radius(RADIUS_PILL)
                        .fill(FG)
                        .child(text("Share screen").font(type_control()).color(PRIMARY_FG)),
                ),
        );
    }

    let mut grid = row().w_full().gap(10.0).flex_wrap();
    if s.discord.voice_ui.golive_loading && s.discord.voice_ui.golive_sources.is_empty() {
        grid = grid.child(
            el().w_full().py(28.0).center().child(
                text("Finding your windows…")
                    .font(type_detail())
                    .color(fg_secondary()),
            ),
        );
    } else if filtered.is_empty() {
        grid = grid.child(
            el().w_full().py(28.0).center().child(
                text(s.discord.voice_ui.golive_error.as_deref().unwrap_or(
                    if tab == GoLiveTab::Applications {
                        if game_src.is_some() {
                            "No other windows to share."
                        } else {
                            "No windows to share."
                        }
                    } else {
                        "No screens found."
                    },
                ))
                .font(type_detail())
                .color(fg_secondary()),
            ),
        );
    } else {
        for src in filtered {
            let src_clone = src.clone();
            let meta = screen_meta(src);
            let card = col()
                .key(format!("dc-gl-src-{}", src.id))
                .role("button")
                .label(format!("Share {}", src.title))
                .cursor(Cursor::Pointer)
                .focusable(true)
                .dc_focus(RADIUS_COVER)
                .hit()
                .press_on_down()
                .press_scale(ROW_PRESS_SCALE)
                .w(196.0)
                .padding(10.0)
                .gap(8.0)
                .radius(RADIUS_COVER)
                .fill(BG.alpha(0.56))
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .on_press(move |s: &mut AppState| s.pick_golive_source(src_clone.clone()))
                .child(
                    el().w_full()
                        .h(96.0)
                        .radius(RADIUS_SMALL)
                        .fill(BG)
                        .center()
                        .child(if src.kind == "screen" {
                            icon_monitor(20.0, fg_secondary())
                        } else {
                            icon_app_window(20.0, fg_secondary())
                        }),
                )
                .child(
                    text(src.title.clone())
                        .font(type_control())
                        .color(FG)
                        .w_full()
                        .truncate(),
                )
                .child(
                    text(meta.or_else(|| src.app.clone()).unwrap_or_else(|| {
                        if src.kind == "screen" {
                            "Display"
                        } else {
                            "Window"
                        }
                        .into()
                    }))
                    .font(type_label())
                    .color(fg_secondary())
                    .w_full()
                    .truncate(),
                );
            grid = grid.child(card);
        }
    }

    dc_finish_modal(
        modal_host("dc-golive-panel", close_golive_layer)
            .label("Share screen")
            .material(Material::Raised)
            .width(w)
            .max_h(max_h)
            .header(tabs_header)
            .child(body.child(grid))
            .build(),
    )
}

fn soundboard_section(heading: &str, items: &[&DiscordSoundItem]) -> El {
    let mut grid = row().w_full().gap(8.0).flex_wrap();
    for sound in items {
        let s_clone = (*sound).clone();
        let label = sound.name.clone();
        let disabled = sound.available == Some(false);
        let mut tile = row()
            .key(format!("dc-sb-{}", sound.sound_id))
            .role("button")
            .label(label.clone())
            .disabled(disabled)
            .focusable(!disabled)
            .cursor(if disabled {
                Cursor::NotAllowed
            } else {
                Cursor::Pointer
            })
            .hit()
            .w(112.0)
            .h(38.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(RADIUS_COVER)
            .fill(BG.alpha(0.56))
            .motion(MOTION_OUT);
        if disabled {
            tile = tile.opacity(DISABLED_ALPHA);
        } else {
            tile = tile
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .dc_focus(RADIUS_COVER)
                .on_press(move |s: &mut AppState| s.play_discord_sound(&s_clone));
        }
        grid = grid.child(
            tile.child(icon_music(12.0, fg_secondary())).child(
                text(label)
                    .font(type_detail())
                    .color(if disabled { fg_secondary() } else { FG })
                    .truncate(),
            ),
        );
    }
    col()
        .w_full()
        .gap(6.0)
        .child(text(heading).font(type_label()).color(fg_secondary()))
        .child(grid)
}

fn soundboard_popover(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let sb_muted = s
        .discord
        .voice_ui
        .audio
        .as_ref()
        .is_some_and(|a| a.soundboard_muted);
    let sb_vol = if sb_muted {
        0
    } else {
        s.discord
            .voice_ui
            .audio
            .as_ref()
            .map(|a| a.soundboard_volume.round() as i32)
            .unwrap_or(100)
    };

    let header = col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(32.0)
                        .px(10.0)
                        .gap(6.0)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(BG)
                        .child(icon_search(16.0, fg_secondary()))
                        .child(
                            text_input(&s.discord.voice_ui.soundboard_query, type_detail())
                                .key("dc-sb-search")
                                .label("Filter sounds")
                                .autofocus()
                                .placeholder_when_idle(
                                    &s.discord.voice_ui.soundboard_query,
                                    "Filter sounds",
                                    fg_secondary(),
                                )
                                .grow(1.0)
                                .color(FG)
                                .single_line()
                                .on_edit(edit_access(|s: &mut AppState| {
                                    &mut s.discord.voice_ui.soundboard_query
                                })),
                        ),
                )
                .child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(
                            IconBtn::plain(
                                "dc-sb-mute",
                                if sb_muted {
                                    "Unmute soundboard"
                                } else {
                                    "Mute soundboard"
                                },
                                if sb_muted || sb_vol == 0 {
                                    icon_volume_off(16.0, fg_secondary())
                                } else {
                                    icon_volume(16.0, FG)
                                },
                            )
                            .compact()
                            .checked(sb_muted)
                            .on_press(move |s: &mut AppState| {
                                s.set_discord_audio(json!({ "soundboardMuted": !sb_muted }));
                            }),
                        )
                        .child(
                            el().key("dc-sb-vol-dn")
                                .role("button")
                                .label_static("Lower soundboard volume")
                                .focusable(true)
                                .dc_focus(RADIUS_PILL)
                                .cursor(Cursor::Pointer)
                                .hit()
                                .press_on_down()
                                .press_scale(PRESS_SCALE)
                                .size(26.0, 26.0)
                                .radius(RADIUS_PILL)
                                .hover(hover_fill())
                                .press(pressed_fill())
                                .hover_motion(MOTION_IN, MOTION_OUT)
                                .motion(MOTION_OUT)
                                .center()
                                .on_press(move |s: &mut AppState| {
                                    let next = (sb_vol - 15).max(0);
                                    if next == 0 {
                                        s.set_discord_audio(json!({ "soundboardMuted": true }));
                                    } else {
                                        s.set_discord_audio(json!({
                                            "soundboardVolume": next,
                                            "soundboardMuted": false
                                        }));
                                    }
                                })
                                .child(text("−").font(type_detail()).color(FG)),
                        )
                        .child(
                            text(format!("{sb_vol}%"))
                                .font(type_label())
                                .color(fg_secondary()),
                        )
                        .child(
                            el().key("dc-sb-vol-up")
                                .role("button")
                                .label_static("Raise soundboard volume")
                                .focusable(true)
                                .dc_focus(RADIUS_PILL)
                                .cursor(Cursor::Pointer)
                                .hit()
                                .press_on_down()
                                .press_scale(PRESS_SCALE)
                                .size(26.0, 26.0)
                                .radius(RADIUS_PILL)
                                .hover(hover_fill())
                                .press(pressed_fill())
                                .hover_motion(MOTION_IN, MOTION_OUT)
                                .motion(MOTION_OUT)
                                .center()
                                .on_press(move |s: &mut AppState| {
                                    let next = (sb_vol + 15).min(100);
                                    s.set_discord_audio(json!({
                                        "soundboardVolume": next,
                                        "soundboardMuted": false
                                    }));
                                })
                                .child(text("+").font(type_detail()).color(FG)),
                        ),
                )
                .child(
                    IconBtn::plain(
                        "dc-sb-close",
                        "Close soundboard",
                        icon_close(16.0, fg_secondary()),
                    )
                    .compact()
                    .on_press(|s: &mut AppState| s.open_voice_panel(VoicePanel::None)),
                ),
        )
        .child(divider());

    let q = s
        .discord
        .voice_ui
        .soundboard_query
        .text
        .trim()
        .to_lowercase();
    let keep = |item: &&DiscordSoundItem| q.is_empty() || item.name.to_lowercase().contains(&q);
    let guild_items: Vec<_> = s
        .discord
        .voice_ui
        .soundboard_guild
        .iter()
        .filter(keep)
        .collect();
    let default_items: Vec<_> = s
        .discord
        .voice_ui
        .soundboard_defaults
        .iter()
        .filter(keep)
        .collect();
    let other_guilds: Vec<(&str, Vec<&DiscordSoundItem>)> = s
        .discord
        .voice_ui
        .soundboard_guilds
        .iter()
        .map(|g| {
            (
                g.name.as_str(),
                g.items.iter().filter(keep).collect::<Vec<_>>(),
            )
        })
        .filter(|(_, items)| !items.is_empty())
        .collect();

    let mut content = col().w_full().gap(12.0);
    if let Some(ref err) = s.discord.voice_ui.soundboard_error {
        content = content.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }
    if s.discord.voice_ui.soundboard_loading
        && guild_items.is_empty()
        && default_items.is_empty()
        && other_guilds.is_empty()
    {
        content = content.child(
            el().w_full().py(24.0).center().child(
                text("Loading sounds…")
                    .font(type_detail())
                    .color(fg_secondary()),
            ),
        );
    } else {
        if !guild_items.is_empty() {
            content = content.child(soundboard_section("This server", &guild_items));
        }
        for (gname, items) in &other_guilds {
            content = content.child(soundboard_section(gname, items));
        }
        if !default_items.is_empty() {
            content = content.child(soundboard_section("Discord", &default_items));
        }
        if guild_items.is_empty() && other_guilds.is_empty() && default_items.is_empty() {
            content = content.child(
                el().w_full().py(24.0).center().child(
                    text(if !q.is_empty() {
                        "No sounds match that filter."
                    } else {
                        "No sounds available here."
                    })
                    .font(type_detail())
                    .color(fg_secondary()),
                ),
            );
        }
    }

    let (w, max_h) = dc_modal_size(s, 420.0, 480.0);
    dc_finish_modal(
        modal_host("dc-soundboard-panel", |s: &mut AppState| {
            s.open_voice_panel(VoicePanel::None);
        })
        .label("Soundboard")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(header)
        .body_padding(16.0, 12.0)
        .child(content)
        .build(),
    )
}

fn audio_diag_popover(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let connected = s.discord.voice.state == "connected";
    let heading = if connected {
        "Voice connected"
    } else {
        "Audio and diagnostics"
    };
    let header = col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(12.0)
                .justify_between()
                .center_y()
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(el().size(8.0, 8.0).radius(4.0).fill(if connected {
                            good()
                        } else {
                            warn()
                        }))
                        .child(text(heading).font(type_section()).color(if connected {
                            good()
                        } else {
                            FG
                        })),
                )
                .child(
                    IconBtn::plain(
                        "dc-audio-close",
                        "Close audio panel",
                        icon_close(16.0, fg_secondary()),
                    )
                    .compact()
                    .on_press(|s: &mut AppState| s.open_voice_panel(VoicePanel::None)),
                ),
        )
        .child(divider());

    let mut body = col().w_full().gap(10.0);

    if connected {
        let dur = s.voice_duration_label().unwrap_or_else(|| "00:00".into());
        body = body.child(
            row()
                .w_full()
                .px(12.0)
                .py(10.0)
                .justify_between()
                .center_y()
                .radius(RADIUS_COVER)
                .fill(BG.alpha(0.56))
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text(s.discord.voice_channel_label())
                                .font(type_control())
                                .color(FG),
                        )
                        .child(
                            row().gap(6.0).center_y().child(icon_lock(12.0, FG)).child(
                                text(format!("End-to-end encrypted · {dur}"))
                                    .font(type_label())
                                    .color(fg_secondary()),
                            ),
                        ),
                ),
        );
    }

    if let Some(ref audio) = s.discord.voice_ui.audio {
        let cur_in = audio.input.as_deref().unwrap_or("");
        let cur_out = audio.output.as_deref().unwrap_or("");

        let in_row = row()
            .role("radiogroup")
            .focus_group()
            .w_full()
            .gap(6.0)
            .flex_wrap()
            .children(audio.inputs.iter().take(4).map(|d| {
                let active = cur_in == d.id;
                let did = d.id.clone();
                Chip::new(format!("dc-aud-in-{}", d.id), d.name.clone(), active)
                    .role("radio")
                    .on_press(move |s: &mut AppState| s.set_discord_audio(json!({ "input": did })))
            }));
        let out_row = row()
            .role("radiogroup")
            .focus_group()
            .w_full()
            .gap(6.0)
            .flex_wrap()
            .children(audio.outputs.iter().take(4).map(|d| {
                let active = cur_out == d.id;
                let did = d.id.clone();
                Chip::new(format!("dc-aud-out-{}", d.id), d.name.clone(), active)
                    .role("radio")
                    .on_press(move |s: &mut AppState| s.set_discord_audio(json!({ "output": did })))
            }));

        body = body
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(
                        text("Input device")
                            .font(type_label())
                            .color(fg_secondary()),
                    )
                    .child(in_row),
            )
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(
                        text("Output device")
                            .font(type_label())
                            .color(fg_secondary()),
                    )
                    .child(out_row),
            );
    } else {
        body = body.child(
            text("Loading audio devices…")
                .font(type_detail())
                .color(fg_secondary()),
        );
    }

    let footer = row().w_full().px(16.0).py(12.0).justify_end().child(
        Btn::quiet("dc-aud-open-settings", "Voice and video settings")
            .compact()
            .icon(icon_settings(16.0, FG))
            .on_press(|s: &mut AppState| {
                s.discord.voice_ui.panel = VoicePanel::None;
                s.open_discord_settings(DiscordSettingsPage::Voice);
            }),
    );

    let (w, max_h) = dc_modal_size(s, 380.0, 520.0);
    dc_finish_modal(
        modal_host("dc-audio-panel", |s: &mut AppState| {
            s.open_voice_panel(VoicePanel::None);
        })
        .label(heading)
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(header)
        .body_padding(16.0, 12.0)
        .child(body)
        .footer(footer)
        .build(),
    )
}

pub fn voice_overlay_layers(s: &AppState) -> Vec<El> {
    match s.discord.voice_ui.panel {
        VoicePanel::None => Vec::new(),
        VoicePanel::GoLive => vec![golive_modal(s)],
        VoicePanel::Soundboard => vec![soundboard_popover(s)],
        VoicePanel::Audio => vec![audio_diag_popover(s)],
    }
}

pub fn voice_stage_view(
    s: &AppState,
    guild_id: Option<&str>,
    ch: &DiscordChannel,
    scale: f32,
) -> El {
    let in_this_voice = s.discord.voice.channel_id.as_deref() == Some(ch.id.as_str())
        && s.discord.voice.state != "off";
    let mut roster: Vec<DiscordVoiceMember> = ch.members.clone().unwrap_or_default();
    if in_this_voice
        && roster.is_empty()
        && let Some(me) = s.discord.home.me.as_ref()
    {
        roster.insert(
            0,
            DiscordVoiceMember {
                id: me.id.clone(),
                name: me.name.clone(),
                avatar: me.avatar.clone(),
                mute: s.discord.voice.muted,
                deaf: s.discord.voice.deafened,
                video: s.discord.voice_ui.camera_on,
                ..Default::default()
            },
        );
    }
    let members = roster.as_slice();
    if s.discord.voice_ui.fullscreen_stream
        && let Some(ref watching) = s.discord.voice_ui.watching_stream
    {
        return el()
            .key("dc-voice-stage")
            .grow(1.0)
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .radius(RADIUS_RAISED)
            .fill(BG)
            .padding(12.0)
            .child(stream_theater(s, watching, members));
    }
    let is_stage = ch.channel_type == 13 || ch.kind == "stage" || ch.stage_topic.is_some();
    let is_golive = matches!(
        s.discord.voice_ui.golive_state.as_str(),
        "live" | "connecting" | "starting"
    );
    let chat_open = s.discord.voice_ui.show_voice_chat;

    let head_left = row()
        .gap(10.0)
        .center_y()
        .grow(1.0)
        .min_w(0.0)
        .child(icon_volume(16.0, fg_secondary()))
        .child(
            text(ch.name.clone())
                .font(type_title())
                .color(FG)
                .truncate(),
        );

    let head_right = row()
        .gap(8.0)
        .center_y()
        .children(in_this_voice.then(|| {
            IconBtn::plain("dc-voice-head-diag", "Audio mixer", icon_settings(16.0, FG))
                .on_press(|s: &mut AppState| s.open_voice_panel(VoicePanel::Audio))
        }))
        .child(
            IconBtn::plain(
                "dc-voice-chat-toggle",
                if chat_open {
                    "Hide channel chat"
                } else {
                    "Show channel chat"
                },
                icon_chat(16.0, FG),
            )
            .checked_icon(exo_kit::icon_chat_filled(16.0, FG))
            .checked(chat_open)
            .on_press(|s: &mut AppState| s.toggle_voice_chat()),
        );

    let voice_head = row()
        .w_full()
        .h(54.0)
        .px(18.0)
        .gap(10.0)
        .justify_between()
        .center_y()
        .child(head_left)
        .child(head_right);

    let watching_any = s.discord.voice_ui.watching_stream.is_some();
    let stream_gap = stream_tile_metrics(dc_window_bounds(s).1).1;
    let mut stage_inner = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(18.0)
        .pb(84.0)
        .gap(if watching_any { stream_gap } else { 14.0 });

    let speakers: Vec<&DiscordVoiceMember> = if is_stage {
        members.iter().filter(|m| !m.suppress).collect()
    } else {
        members.iter().collect()
    };
    let mut audience: Vec<&DiscordVoiceMember> = if is_stage {
        members.iter().filter(|m| m.suppress).collect()
    } else {
        Vec::new()
    };
    audience.sort_by_key(|m| if m.request_to_speak.is_some() { 0 } else { 1 });
    let me_id = s.discord.home.me.as_ref().map(|m| m.id.as_str());
    let me_member = me_id.and_then(|id| members.iter().find(|m| m.id == id));
    let raising_count = audience
        .iter()
        .filter(|m| m.request_to_speak.is_some())
        .count();
    let can_moderate = is_stage && ch.can_moderate_stage;

    if is_stage {
        let topic = ch
            .stage_topic
            .clone()
            .or_else(|| ch.topic.clone())
            .unwrap_or_else(|| ch.name.clone());
        let gid_s = guild_id.unwrap_or("").to_string();
        let cid_s = ch.id.clone();
        let mut banner = col()
            .key("dc-stage-banner")
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(8.0)
            .radius(RADIUS_COVER)
            .fill(BG);

        let info_row = row().w_full().justify_between().center_y().gap(10.0).child(
            row()
                .gap(8.0)
                .center_y()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    row()
                        .px(8.0)
                        .py(3.0)
                        .radius(RADIUS_PILL)
                        .fill(if ch.stage_topic.is_some() {
                            exo_kit::track_fill()
                        } else {
                            control_fill()
                        })
                        .child(
                            text(if ch.stage_topic.is_some() {
                                "Live stage"
                            } else {
                                "Stage"
                            })
                            .font(type_label())
                            .color(if ch.stage_topic.is_some() { good() } else { FG }),
                        ),
                )
                .child(text(topic).font(type_section()).color(FG).truncate())
                .children((raising_count > 0).then(|| {
                    text(format!("{raising_count} waiting to speak"))
                        .font(type_detail())
                        .color(fg_secondary())
                })),
        );

        if let Some(mode) = s.discord.voice_ui.stage_editing_mode {
            let cid_go = cid_s.clone();
            let act = if mode == "start" {
                "stageStart"
            } else {
                "stageEdit"
            };
            banner = banner.child(info_row).child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        text_input(&s.discord.voice_ui.stage_topic_input, type_body())
                            .key("dc-stage-topic-in")
                            .label("Stage topic")
                            .placeholder_when_idle(
                                &s.discord.voice_ui.stage_topic_input,
                                "What’s this stage about?",
                                fg_secondary(),
                            )
                            .grow(1.0)
                            .h(34.0)
                            .px(10.0)
                            .radius(RADIUS_SMALL)
                            .fill(exo_kit::control_fill_raised())
                            .color(FG)
                            .single_line()
                            .on_edit(edit_access(|s: &mut AppState| {
                                &mut s.discord.voice_ui.stage_topic_input
                            })),
                    )
                    .child(
                        Btn::primary(
                            "dc-stage-topic-go",
                            if mode == "start" { "Start" } else { "Save" },
                        )
                        .disabled(s.discord.voice_ui.stage_topic_input.text.trim().is_empty())
                        .on_press(move |s: &mut AppState| {
                            let val = s.discord.voice_ui.stage_topic_input.text.trim().to_string();
                            if !val.is_empty() {
                                s.manage_discord_stage(act, &cid_go, Some(val));
                            }
                        }),
                    )
                    .child(
                        Btn::quiet("dc-stage-topic-cancel", "Cancel").on_press(
                            |s: &mut AppState| s.discord.voice_ui.stage_editing_mode = None,
                        ),
                    ),
            );
        } else {
            let mut actions = row().gap(8.0).center_y();
            if in_this_voice && let Some(me_m) = me_member {
                if me_m.suppress {
                    let req = me_m.request_to_speak.is_some() || s.discord.voice_ui.stage_requested;
                    let (g1, c1) = (gid_s.clone(), cid_s.clone());
                    actions = actions.child(
                        Btn::quiet(
                            "dc-stage-rts",
                            if req {
                                "Lower hand"
                            } else {
                                "Request to speak"
                            },
                        )
                        .compact()
                        .icon(icon_hand(16.0, FG))
                        .on_press(move |s: &mut AppState| {
                            s.set_discord_stage_state(&g1, &c1, None, None, Some(!req));
                        }),
                    );
                    if can_moderate {
                        let (g2, c2) = (gid_s.clone(), cid_s.clone());
                        actions = actions.child(
                            Btn::primary("dc-stage-join", "Join stage")
                                .compact()
                                .on_press(move |s: &mut AppState| {
                                    s.set_discord_stage_state(&g2, &c2, None, Some(false), None);
                                }),
                        );
                    }
                } else {
                    let (g3, c3) = (gid_s.clone(), cid_s.clone());
                    actions = actions.child(
                        Btn::quiet("dc-stage-to-aud", "Move to audience")
                            .compact()
                            .on_press(move |s: &mut AppState| {
                                s.set_discord_stage_state(&g3, &c3, None, Some(true), None);
                            }),
                    );
                }
            }
            if can_moderate {
                if ch.stage_topic.is_some() {
                    let existing = ch.stage_topic.clone().unwrap_or_default();
                    let cid_end = cid_s.clone();
                    actions = actions.child(
                        Btn::quiet("dc-stage-edit", "Edit topic")
                            .compact()
                            .on_press(move |s: &mut AppState| {
                                s.discord.voice_ui.stage_topic_input = TextEdit::new(&existing);
                                s.discord.voice_ui.stage_editing_mode = Some("edit");
                            }),
                    );
                    if s.discord.voice_ui.stage_end_confirm {
                        actions = actions.child(
                            Btn::destructive("dc-stage-end-yes", "End stage?")
                                .compact()
                                .on_press(move |s: &mut AppState| {
                                    s.manage_discord_stage("stageEnd", &cid_end, None);
                                }),
                        );
                    } else {
                        actions = actions.child(
                            Btn::quiet("dc-stage-end", "End stage").compact().on_press(
                                |s: &mut AppState| {
                                    s.discord.voice_ui.stage_end_confirm = true;
                                },
                            ),
                        );
                    }
                } else {
                    let init = ch.topic.clone().unwrap_or_default();
                    actions = actions.child(
                        Btn::primary("dc-stage-start", "Start stage")
                            .compact()
                            .on_press(move |s: &mut AppState| {
                                s.discord.voice_ui.stage_topic_input = TextEdit::new(&init);
                                s.discord.voice_ui.stage_editing_mode = Some("start");
                            }),
                    );
                }
            }
            banner = banner.child(info_row.child(actions));
        }

        stage_inner = stage_inner.child(banner);
    }

    if !is_stage
        && let Some(ref act) = ch.activity
        && !act.is_empty()
    {
        stage_inner = stage_inner.child(
            row()
                .w_full()
                .px(14.0)
                .py(8.0)
                .gap(8.0)
                .center_y()
                .radius(RADIUS_COVER)
                .fill(BG)
                .child(text("Activity").font(type_label()).color(fg_secondary()))
                .child(text(act.clone()).font(type_control()).color(FG)),
        );
    }

    if !s.discord.voice_ui.call_songs.is_empty() && in_this_voice {
        let mut songs_row = row().w_full().gap(8.0).flex_wrap().center_y();
        for cs in &s.discord.voice_ui.call_songs {
            if let Some(ref r) = cs.rich
                && let Some(ref details) = r.details
            {
                let artist = r.state.as_deref().unwrap_or("");
                let line = if artist.is_empty() {
                    format!("{}: {details}", cs.name)
                } else {
                    format!("{}: {details} — {artist}", cs.name)
                };
                songs_row = songs_row.child(
                    row()
                        .key(format!("dc-callsong-{}", cs.user_id))
                        .px(10.0)
                        .py(5.0)
                        .gap(6.0)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(control_fill())
                        .child(icon_music(12.0, FG))
                        .child(text(line).font(type_label()).color(FG).truncate()),
                );
            }
        }
        stage_inner = stage_inner.child(songs_row);
    }

    if is_golive {
        let title = s
            .discord
            .voice_ui
            .golive_title
            .clone()
            .unwrap_or_else(|| "Sharing screen".into());
        let viewer_count = s.discord.voice_ui.golive_viewers.len();
        let stats_txt = if let Some(ref st) = s.discord.voice_ui.golive_stats {
            format!(
                "{}×{} · {:.0} fps · {:.1} Mbps · {viewer_count} {}",
                st.width,
                st.height,
                st.fps,
                st.bitrate / 1_000_000.0,
                if viewer_count == 1 {
                    "viewer"
                } else {
                    "viewers"
                }
            )
        } else {
            "Starting capture…".into()
        };
        stage_inner = stage_inner.child(
            row()
                .key("dc-golive-banner")
                .w_full()
                .px(14.0)
                .py(10.0)
                .justify_between()
                .center_y()
                .radius(RADIUS_COVER)
                .fill(BG)
                .child(
                    row()
                        .gap(10.0)
                        .center_y()
                        .child(el().size(8.0, 8.0).radius(4.0).fill(good()))
                        .child(
                            col()
                                .gap(1.0)
                                .child(
                                    text(format!("Live · {title}"))
                                        .font(type_control())
                                        .color(FG),
                                )
                                .child(text(stats_txt).font(type_label()).color(good())),
                        ),
                )
                .child(
                    Btn::destructive("dc-golive-stop-top", "Stop sharing")
                        .compact()
                        .icon(icon_close(16.0, bad()))
                        .on_press(|s: &mut AppState| s.stop_discord_golive()),
                ),
        );
    }

    if let Some(ref watch_uid) = s.discord.voice_ui.watching_stream {
        stage_inner = stage_inner.child(stream_theater(s, watch_uid, members));
    }

    let show_my_stream = is_golive && in_this_voice && s.discord.voice_ui.golive_preview_shown;
    let total_tiles = speakers.len() + usize::from(show_my_stream);
    if total_tiles == 0 && !watching_any {
        stage_inner = stage_inner.child(
            col()
                .w_full()
                .grow(1.0)
                .center()
                .gap(10.0)
                .child(
                    el().size(56.0, 56.0)
                        .radius(28.0)
                        .fill(BG)
                        .center()
                        .child(icon_volume(20.0, FG)),
                )
                .child(text(ch.name.clone()).font(type_title()).color(FG))
                .child(
                    text(if is_stage && !audience.is_empty() {
                        "No one is speaking yet."
                    } else {
                        "No one is here yet."
                    })
                    .font(type_body())
                    .color(fg_secondary()),
                ),
        );
    } else if !s.discord.voice_ui.fullscreen_stream {
        let (sw, sh) = s.discord.voice_ui.stage_size;
        let count = total_tiles.max(1);
        let dyn_w = if watching_any {
            let room = count as f32;
            let by_h = stream_tile_metrics(dc_window_bounds(s).1).0 * (16.0 / 9.0);
            let by_w = if sw > 0.0 {
                ((sw - 12.0 * (room - 1.0) - 2.0).max(0.0) / room).floor()
            } else {
                by_h
            };
            by_w.min(by_h).floor().clamp(96.0, 320.0)
        } else {
            stage_tile_width(sw, sh, count, 12.0)
        };
        let mut tiles = row().w_full().gap(12.0).flex_wrap().justify_center();
        for m in &speakers {
            let demote = if can_moderate && in_this_voice && Some(m.id.as_str()) != me_id {
                guild_id.map(|g| (g.to_string(), ch.id.clone()))
            } else {
                None
            };
            tiles = tiles.child(participant_tile(
                s,
                guild_id,
                m,
                watching_any,
                dyn_w,
                demote,
                scale,
            ));
        }
        if show_my_stream {
            tiles = tiles.child(my_stream_tile(s, members, dyn_w, scale));
        }
        if watching_any {
            let tile_h = (dyn_w * 9.0 / 16.0).round();
            stage_inner = stage_inner.child(
                col()
                    .key("dc-stage-tiles-wrap")
                    .w_full()
                    .h(tile_h)
                    .min_h(0.0)
                    .on_layout(note_stage_size)
                    .child(tiles),
            );
        } else {
            stage_inner = stage_inner.child(
                col()
                    .key("dc-stage-tiles-wrap")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .on_layout(note_stage_size)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .scroll_fade(dc_scroll_fade())
                    .child(col().w_full().grow(1.0).min_h(320.0).center().child(tiles))
                    .exo_scroll_bar(),
            );
        }
    }

    if is_stage && !audience.is_empty() {
        let mut aud_list = row().w_full().gap(8.0).flex_wrap();
        for m in &audience {
            let raising = m.request_to_speak.is_some();
            let uid = m.id.clone();
            let gid_i = guild_id.unwrap_or("").to_string();
            let cid_i = ch.id.clone();
            aud_list = aud_list.child(
                row()
                    .key(format!("dc-stage-aud-{}", m.id))
                    .px(10.0)
                    .py(6.0)
                    .gap(8.0)
                    .center_y()
                    .radius(RADIUS_PILL)
                    .fill(BG)
                    .child(avatar_box(
                        s,
                        m.avatar.as_deref(),
                        &m.name,
                        24.0,
                        12.0,
                        None,
                        false,
                        scale,
                    ))
                    .child(text(m.name.clone()).font(type_detail()).color(FG))
                    .children((can_moderate && in_this_voice).then(|| {
                        Btn::quiet(
                            format!("dc-stage-inv-{}", m.id),
                            if raising {
                                "Invite to speak"
                            } else {
                                "Bring to stage"
                            },
                        )
                        .compact()
                        .on_press(move |s: &mut AppState| {
                            s.set_discord_stage_state(
                                &gid_i,
                                &cid_i,
                                Some(&uid),
                                Some(false),
                                None,
                            );
                        })
                    })),
            );
        }
        stage_inner = stage_inner.child(
            col()
                .key("dc-stage-audience")
                .w_full()
                .gap(6.0)
                .child(
                    text(format!("Audience · {}", audience.len()))
                        .font(type_label())
                        .color(fg_secondary()),
                )
                .child(aud_list),
        );
    }

    if let Some(err) = s.discord.voice_ui.voice_error.as_ref().or(s
        .discord
        .voice_ui
        .stage_error
        .as_ref())
    {
        stage_inner = stage_inner.child(
            row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .justify_between()
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(control_fill())
                .child(text(err.clone()).font(type_detail()).color(bad()))
                .child(
                    IconBtn::plain("dc-voice-err-x", "Dismiss error", icon_close(12.0, FG))
                        .compact()
                        .on_press(|s: &mut AppState| {
                            s.discord.voice_ui.voice_error = None;
                            s.discord.voice_ui.stage_error = None;
                        }),
                ),
        );
    }

    let muted = s.discord.voice.muted;
    let deaf = s.discord.voice.deafened;
    let cam = s.discord.voice_ui.camera_on;
    let gid_btn = guild_id.map(str::to_string);
    let cid_btn = ch.id.clone();
    let chat_overlay = chat_open && voice_chat_is_overlay(s);
    let sheet_w = ((stage_inner_width(s) * 0.92).clamp(240.0, VOICE_CHAT_W)).floor();
    let stage_w = estimated_stage_width(s, chat_open);
    // The bar sits in the strip of stage the chat leaves it; with no room it is not drawn.
    let bar_room = if chat_overlay {
        stage_w - sheet_w
    } else {
        stage_w
    };
    let bar_ok = !chat_overlay || bar_room >= 200.0;
    let compact_bar = call_bar_should_be_compact(bar_room);
    // A narrow stage keeps the controls that matter: microphone, deafen, leave.
    let tiny_bar = bar_room < 460.0;

    let mut voice_bar = if !in_this_voice {
        row()
            .key("dc-voice-bar")
            .role("button")
            .label(if is_stage { "Join stage" } else { "Join voice" })
            .cursor(Cursor::Pointer)
            .focusable(true)
            .dc_focus(RADIUS_PILL)
            .hit()
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .h(56.0)
            .px(28.0)
            .center()
            .radius(RADIUS_PILL)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press(move |s: &mut AppState| s.join_discord_voice(gid_btn.as_deref(), &cid_btn))
            .child(
                text(if is_stage { "Join stage" } else { "Join voice" })
                    .font(type_control())
                    .color(FG),
            )
    } else {
        let leave_btn =
            IconBtn::destructive("dc-voice-leave", "Leave call", icon_phone_off(20.0, bad()))
                .on_press(|s: &mut AppState| s.leave_discord_voice())
                .size(40.0, 40.0);

        row()
            .key("dc-voice-bar")
            .h(56.0)
            .max_w((bar_room - 24.0).max(140.0))
            .px(8.0)
            .gap(if compact_bar { 6.0 } else { 8.0 })
            .center_y()
            .radius(RADIUS_PILL)
            .child(
                bar_word_btn(
                    "dc-voice-mute",
                    if muted {
                        "Unmute microphone"
                    } else {
                        "Mute microphone"
                    },
                    if muted {
                        "Unmute microphone"
                    } else {
                        "Mute microphone"
                    },
                    BarState::when(muted, BarState::Silenced),
                    compact_bar,
                    if muted {
                        icon_mic_off(20.0, bad())
                    } else {
                        icon_mic(20.0, FG)
                    },
                )
                .on_press(|s: &mut AppState| s.toggle_discord_mute())
                .on_secondary_press(|s: &mut AppState, p, _| {
                    s.open_context_menu(
                        ContextMenuTarget::DiscordAudioQuick { input: true },
                        p.x,
                        p.y,
                    );
                }),
            )
            .child(
                bar_word_btn(
                    "dc-voice-deafen",
                    if deaf { "Undeafen" } else { "Deafen" },
                    if deaf { "Undeafen" } else { "Deafen" },
                    BarState::when(deaf, BarState::Silenced),
                    compact_bar,
                    if deaf {
                        icon_headphones_off(20.0, bad())
                    } else {
                        icon_headphones(20.0, FG)
                    },
                )
                .on_press(|s: &mut AppState| s.toggle_discord_deafen())
                .on_secondary_press(|s: &mut AppState, p, _| {
                    s.open_context_menu(
                        ContextMenuTarget::DiscordAudioQuick { input: false },
                        p.x,
                        p.y,
                    );
                }),
            )
            .children(if tiny_bar {
                Vec::new()
            } else {
                vec![
                    bar_word_btn(
                        "dc-voice-cam",
                        "Camera",
                        if cam {
                            "Turn off camera"
                        } else {
                            "Turn on camera"
                        },
                        BarState::when(cam, BarState::Broadcasting),
                        compact_bar,
                        if cam {
                            exo_kit::icon_video_filled(20.0, FG)
                        } else {
                            icon_video(20.0, FG)
                        },
                    )
                    .on_press(|s: &mut AppState| s.toggle_discord_camera()),
                    bar_divider(),
                    bar_word_btn(
                        "dc-voice-share",
                        if is_golive { "Live" } else { "Share screen" },
                        if is_golive {
                            "Open stream options"
                        } else {
                            "Share screen"
                        },
                        BarState::when(is_golive, BarState::Broadcasting),
                        compact_bar,
                        if is_golive {
                            exo_kit::icon_screen_share_filled(20.0, FG)
                        } else {
                            icon_screen_share(20.0, FG)
                        },
                    )
                    .on_press(move |s: &mut AppState| {
                        if is_golive {
                            s.open_context_menu(ContextMenuTarget::DiscordGoLiveMenu, 0.0, 0.0);
                        } else {
                            s.open_voice_panel(VoicePanel::GoLive);
                        }
                    })
                    .on_secondary_press(|s: &mut AppState, p, _| {
                        s.open_context_menu(ContextMenuTarget::DiscordGoLiveMenu, p.x, p.y);
                    }),
                    bar_word_btn(
                        "dc-voice-sb",
                        "Open soundboard",
                        "Open soundboard",
                        BarState::when(
                            s.discord.voice_ui.panel == VoicePanel::Soundboard,
                            BarState::On,
                        ),
                        compact_bar,
                        if s.discord.voice_ui.panel == VoicePanel::Soundboard {
                            exo_kit::icon_music_filled(20.0, FG)
                        } else {
                            icon_music(20.0, FG)
                        },
                    )
                    .on_press(|s: &mut AppState| s.open_voice_panel(VoicePanel::Soundboard)),
                    bar_divider(),
                ]
            })
            .child(leave_btn)
    };

    let voice_has_video = !crate::shell::modal_scrim_active(s)
        && (watching_any || show_my_stream || cam || speakers.iter().any(|m| m.video));
    voice_bar = material(
        voice_bar,
        Material::Bar,
        Ground::from_media(voice_has_video),
    );

    let chat_pane = col()
        .key("dc-voice-chat-pane")
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .radius(RADIUS_RAISED)
        .fill(BG)
        .transition(dc_drawer_transition())
        .child(discord_chat::timeline_and_composer(
            s,
            &ch.id,
            format!("Message #{}", ch.name),
            format!("Welcome to #{}", ch.name),
            ch.topic
                .clone()
                .unwrap_or_else(|| format!("Voice channel chat for {}.", ch.name)),
            ch.can_send != Some(false),
            scale,
        ));

    let mut voice_pane = el()
        .key("dc-voice-stage")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .radius(RADIUS_RAISED)
        .fill(BG)
        .child(
            col()
                .w_full()
                .h_full()
                .min_h(0.0)
                .child(voice_head)
                .child(stage_inner),
        );

    if chat_overlay && !bar_ok {
        // No room for the bar and the chat: the chat is the pane, and the header's toggle brings
        // the stage back.
        return voice_pane.child(
            el().key("dc-voice-chat-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG)
                .hit()
                .on_press(|s: &mut AppState| s.toggle_voice_chat())
                .child(
                    row()
                        .key("dc-voice-chat-sheet")
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .hit()
                        .child(chat_pane.w_full().h_full()),
                ),
        );
    }

    if chat_overlay {
        voice_pane = voice_pane.child(
            el().key("dc-voice-chat-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG.alpha(0.55))
                .hit()
                .on_press(|s: &mut AppState| s.toggle_voice_chat())
                .child(
                    row()
                        .key("dc-voice-chat-sheet")
                        .pin(None, Some(0.0), Some(0.0), Some(72.0))
                        .w(sheet_w)
                        .hit()
                        .child(chat_pane.w(sheet_w).h_full()),
                ),
        );
        if bar_ok {
            voice_pane = voice_pane.child(
                row()
                    .pin(Some(0.0), None, Some(sheet_w), Some(18.0))
                    .justify_center()
                    .child(voice_bar),
            );
        }
        return voice_pane;
    }

    if bar_ok {
        voice_pane = voice_pane.child(
            row()
                .pin(Some(0.0), None, Some(0.0), Some(18.0))
                .justify_center()
                .child(voice_bar),
        );
    }

    if !chat_open {
        return voice_pane;
    }
    row()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .gap(12.0)
        .child(voice_pane)
        .child(chat_pane.w(VOICE_CHAT_W))
}

pub fn incoming_call_overlay(s: &AppState) -> Option<El> {
    let cid = s.discord.voice_ui.ringing_channel_id.clone()?;
    let dm = s.discord.home.dms.iter().find(|d| d.id == cid);
    let caller = dm
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "Incoming call".into());
    let av = dm.and_then(|d| d.avatar.as_deref());
    let cid_ans = cid.clone();
    let cid_vid = cid.clone();
    let cid_dec = cid.clone();
    let cid_esc = cid.clone();

    let mut card = row()
        .key("dc-incoming-call")
        .role("dialog")
        .label(format!("Incoming call from {caller}"))
        .pin(None, Some(64.0), Some(18.0), None)
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .radius(RADIUS_RAISED)
        .continuous_corners()
        .transition(modal_card_transition())
        .hit()
        .on_key(move |s: &mut AppState, ev, _| {
            if ev.key == Key::Escape {
                s.decline_discord_call(&cid_esc);
                true
            } else {
                false
            }
        })
        .child(avatar_box(s, av, &caller, 40.0, 20.0, None, true, 1.0))
        .child(
            col()
                .gap(3.0)
                .child(text(caller).font(type_section()).color(FG))
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(el().size(7.0, 7.0).radius(3.5).fill(good()))
                        .child(
                            text("Incoming call")
                                .font(type_label())
                                .color(fg_secondary()),
                        ),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(
                    el().key("dc-ring-answer")
                        .role("button")
                        .label("Join call")
                        .focusable(true)
                        .dc_focus(RADIUS_PILL)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .press_scale(PRESS_SCALE)
                        .size(34.0, 34.0)
                        .radius(RADIUS_PILL)
                        .fill(FG)
                        .hover(exo_kit::primary_hover_fill())
                        .press(exo_kit::primary_press_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .motion(MOTION_OUT)
                        .center()
                        .on_press(move |s: &mut AppState| {
                            s.discord.voice_ui.ringing_channel_id = None;
                            s.join_discord_voice(None, &cid_ans);
                            s.open_active_voice_channel();
                        })
                        .child(icon_phone(16.0, PRIMARY_FG)),
                )
                .child(
                    el().key("dc-ring-video")
                        .role("button")
                        .label("Join with video")
                        .focusable(true)
                        .dc_focus(RADIUS_PILL)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .press_scale(PRESS_SCALE)
                        .size(34.0, 34.0)
                        .radius(RADIUS_PILL)
                        .fill(control_fill())
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .motion(MOTION_OUT)
                        .center()
                        .on_press(move |s: &mut AppState| {
                            s.discord.voice_ui.ringing_channel_id = None;
                            s.join_discord_voice(None, &cid_vid);
                            s.toggle_discord_camera();
                            s.open_active_voice_channel();
                        })
                        .child(icon_video(16.0, FG)),
                )
                .child(
                    el().key("dc-ring-decline")
                        .role("button")
                        .label("Decline")
                        .focusable(true)
                        .dc_focus(RADIUS_PILL)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .press_scale(PRESS_SCALE)
                        .size(34.0, 34.0)
                        .radius(RADIUS_PILL)
                        .fill(exo_kit::quiet_on_glass())
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .motion(MOTION_OUT)
                        .center()
                        .on_press(move |s: &mut AppState| s.decline_discord_call(&cid_dec))
                        .child(icon_phone_off(16.0, bad())),
                ),
        );
    card = material(card, Material::Smoke, crate::shell::top_bar_backdrop(s)).raise();
    Some(card)
}

/// Every window the app runs at, and its 125% and 150% scales. The minimum is the shell's own
/// floor (StoreWindowRules.ShellMinWidth / ShellMinHeight: 640x400).
#[cfg(test)]
pub(crate) const STAGE_SHAPES: &[(&str, f32, f32, f32)] = &[
    ("minimum 640x400", 640.0, 400.0, 1.0),
    ("1280x720", 1280.0, 720.0, 1.0),
    ("1366x768", 1366.0, 768.0, 1.0),
    ("1600x900", 1600.0, 900.0, 1.0),
    ("1920x1080", 1920.0, 1080.0, 1.0),
    ("2560x1440", 2560.0, 1440.0, 1.0),
    ("3440x1440", 3440.0, 1440.0, 1.0),
    ("3840x2160", 3840.0, 2160.0, 1.0),
    ("900x1400 tall", 900.0, 1400.0, 1.0),
    ("1536x864 at 125% (1920x1080 screen)", 1536.0, 864.0, 1.25),
    ("1280x720 at 150% (1920x1080 screen)", 1280.0, 720.0, 1.5),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_tiles_respects_16_9_and_max_1280() {
        let solo = fit_tiles(1400.0, 900.0, 1, 12.0);
        assert_eq!(solo, 1280.0);
        let quad = fit_tiles(1200.0, 700.0, 4, 12.0);
        assert!((550.0..=600.0).contains(&quad), "quad={quad}");
        let tiny = fit_tiles(100.0, 60.0, 9, 12.0);
        assert_eq!(tiny, 120.0);
    }

    #[test]
    fn stage_tiles_keep_one_row_until_they_would_be_too_small() {
        assert_eq!(stage_tile_width(1572.0, 890.0, 3, 12.0), 515.0);
        assert_eq!(stage_tile_width(1200.0, 700.0, 1, 12.0), 560.0);
        let many = stage_tile_width(1572.0, 890.0, 8, 12.0);
        assert!(
            many * 8.0 + 12.0 * 7.0 > 1572.0,
            "eight tiles are too wide for one row, so they reflow to equal cells: {many}"
        );
        assert!(many >= 240.0, "the reflowed tiles stay usable: {many}");
    }

    #[test]
    fn format_golive_stats_matches_react_format() {
        let st = DiscordGoLiveStatsEvent {
            width: 1920,
            height: 1080,
            fps: 60.0,
            bitrate: 6_000_000.0,
            max: Some(8_000_000.0),
            codec: Some("H265".into()),
            sound: Some("Game audio".into()),
        };
        assert_eq!(
            format_golive_stats(&st),
            "1920×1080 · 60 fps · H265 · up to 8.0 Mbps · Game audio"
        );
    }

    #[test]
    fn call_bar_uses_compact_mode_at_1280_split() {
        assert!(call_bar_should_be_compact(460.0));
        assert!(!call_bar_should_be_compact(900.0));
    }

    #[test]
    fn golive_modal_clamps_inside_1280x800_and_switches_tabs() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.voice_ui.panel = VoicePanel::GoLive;
        s.discord.voice_ui.golive_sources = vec![
            GoLiveSource {
                id: "app:1".into(),
                kind: "window".into(),
                title: "Demo Game".into(),
                app: Some("Demo".into()),
                ..Default::default()
            },
            GoLiveSource {
                id: "screen:1".into(),
                kind: "screen".into(),
                title: "Display 1".into(),
                width: 2560,
                height: 1440,
                hz: 144,
                primary: true,
                ..Default::default()
            },
        ];

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| el().w_full().h_full().child(golive_modal(st)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let modal_rect = rt
            .presented("dc-golive-panel")
            .expect("golive modal rect")
            .0;
        assert!(modal_rect[0] >= 0.0, "left clipped: {modal_rect:?}");
        assert!(
            modal_rect[0] + modal_rect[2] <= 1280.0,
            "right overflow: {modal_rect:?}"
        );
        assert!(
            modal_rect[1] >= exo_kit::TOP_BAR_H - 1.0,
            "overlaps titlebar: {modal_rect:?}"
        );
        assert!(
            modal_rect[1] + modal_rect[3] <= 800.0,
            "bottom overflow: {modal_rect:?}"
        );

        let (sx, sy) = rt.find("dc-gl-tab-screens").expect("screens tab");
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.discord.voice_ui.golive_tab, GoLiveTab::Screens);
    }

    #[test]
    fn voice_call_bar_fits_inside_1280_split_stage() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.voice.state = "connected".into();
        s.discord.voice.guild_id = Some("g1".into());
        s.discord.voice.channel_id = Some("v1".into());
        s.discord.voice_ui.show_voice_chat = true;
        s.discord.channels_by_guild.insert(
            "g1".into(),
            exo_rpc::DiscordChannels {
                channels: vec![DiscordChannel {
                    id: "v1".into(),
                    name: "Squad Voice".into(),
                    kind: "voice".into(),
                    channel_type: 2,
                    members: Some(vec![DiscordVoiceMember {
                        id: "u1".into(),
                        name: "Nova".into(),
                        ..Default::default()
                    }]),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                let ch = &st.discord.channels_by_guild["g1"].channels[0];
                row()
                    .w(960.0)
                    .h(740.0)
                    .child(voice_stage_view(st, Some("g1"), ch, 1.0))
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);

        let stage = rt.presented("dc-voice-stage").expect("voice stage").0;
        let bar = rt.presented("dc-voice-bar").expect("voice bar").0;
        assert!(
            bar[0] >= stage[0] - 1.0 && bar[0] + bar[2] <= stage[0] + stage[2] + 1.0,
            "voice call bar overflows stage in split view: bar={bar:?}, stage={stage:?}"
        );
    }

    fn voice_channel_state((w, h): (f32, f32)) -> AppState {
        let mut s = AppState::default();
        s.chrome.top_bar_width = w;
        s.chrome.window_height = h;
        s.discord.voice.state = "connected".into();
        s.discord.voice.guild_id = Some("g1".into());
        s.discord.voice.channel_id = Some("v1".into());
        s.discord.channels_by_guild.insert(
            "g1".into(),
            exo_rpc::DiscordChannels {
                channels: vec![DiscordChannel {
                    id: "v1".into(),
                    name: "Squad Voice".into(),
                    kind: "voice".into(),
                    channel_type: 2,
                    members: Some(vec![
                        DiscordVoiceMember {
                            id: "me".into(),
                            name: "Alex".into(),
                            ..Default::default()
                        },
                        DiscordVoiceMember {
                            id: "u1".into(),
                            name: "Kira".into(),
                            stream: true,
                            ..Default::default()
                        },
                        DiscordVoiceMember {
                            id: "u2".into(),
                            name: "Soren".into(),
                            ..Default::default()
                        },
                    ]),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        s
    }

    fn watched_stream_state(phase: StreamPhase, size: (f32, f32)) -> AppState {
        let mut s = voice_channel_state(size);
        let demo = crate::discord_voice_state::DiscordVoiceUiState::demo();
        s.discord.voice_ui.demo_stream_pixels = demo.demo_stream_pixels;
        s.discord.voice_ui.watching_stream = Some("u1".into());
        s.discord.voice_ui.stream_phase = phase;
        s
    }

    fn draw_voice_stage(s: AppState, size: (f32, f32)) -> rune::Runtime<AppState> {
        draw_voice_stage_at(s, size, 1.0)
    }

    fn draw_voice_stage_at(s: AppState, (w, h): (f32, f32), dpi: f32) -> rune::Runtime<AppState> {
        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                let ch = &st.discord.channels_by_guild["g1"].channels[0];
                el().w_full()
                    .h_full()
                    .child(voice_stage_view(st, Some("g1"), ch, 1.0))
            },
            (w, h),
            rune::Env::new(true, dpi),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt
    }

    #[test]
    fn a_watched_stream_fills_the_stage_from_the_press_to_the_first_frame() {
        for size in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let opening =
                draw_voice_stage(watched_stream_state(StreamPhase::Connecting, size), size);
            let (card, _) = opening
                .presented("dc-stream-waiting")
                .expect("the connecting card");
            let (held, _) = opening
                .presented("dc-stream-surface")
                .expect("the stream box");
            assert!(
                card[2] <= held[2] + 1.0,
                "the card sits inside the picture's box at {size:?}: {card:?} {held:?}"
            );

            let playing = draw_voice_stage(watched_stream_state(StreamPhase::Playing, size), size);
            let (surface, _) = playing
                .presented("dc-stream-surface")
                .expect("the stream box");
            assert!(
                (surface[0] - held[0]).abs() < 1.0
                    && (surface[1] - held[1]).abs() < 1.0
                    && (surface[2] - held[2]).abs() < 1.0
                    && (surface[3] - held[3]).abs() < 1.0,
                "the picture lands in the box the card held at {size:?}: card {held:?} picture {surface:?}"
            );
            let (room, _) = playing.presented("dc-stream-theater").expect("the theatre");
            let fit_h = room[3].min(room[2] * 9.0 / 16.0);
            assert!(
                surface[3] >= 0.80 * fit_h - 1.0,
                "the picture covers the room at {size:?}: {surface:?} of {room:?}"
            );
            let (pane, _) = playing.presented("dc-voice-stage").expect("the stage");
            let (bar, _) = playing.presented("dc-voice-bar").expect("the call bar");
            let stage_room = bar[1] - (pane[1] + 54.0);
            assert!(
                surface[3] >= 0.80 * stage_room - 1.0,
                "the picture is most of the stage between header and bar at {size:?}: {surface:?} of {stage_room}"
            );
            assert!(
                (surface[2] / surface[3] - 16.0 / 9.0).abs() < 0.02,
                "the picture is 16:9 at {size:?}: {surface:?}"
            );
            assert!(
                surface[2] <= room[2] + 1.0 && surface[3] <= room[3] + 1.0,
                "the picture stays inside the stage at {size:?}: {surface:?} of {room:?}"
            );
            assert!(
                surface[3] >= 0.80 * room[3] - 1.0,
                "the picture fills the stage's short side at {size:?}: {surface:?} of {room:?}"
            );
        }
    }

    #[test]
    fn the_stream_stage_holds_at_every_window_and_scale() {
        for &(label, w, h, dpi) in STAGE_SHAPES {
            let mut s = watched_stream_state(StreamPhase::Playing, (w, h));
            s.discord.voice_ui.show_voice_chat = false;
            let rt = draw_voice_stage_at(s, (w, h), dpi);
            let window = [0.0, 0.0, w, h];

            for e in rt.elements() {
                if e.exiting || e.scrolling || e.virtual_extent {
                    continue;
                }
                let [x, y, ew, eh] = e.rect;
                assert!(
                    x >= -0.5
                        && y >= -0.5
                        && x + ew <= window[2] + 0.5
                        && y + eh <= window[3] + 0.5,
                    "{label}: {} '{}' leaves the {window:?} window: {:?}",
                    e.role,
                    e.key.as_deref().unwrap_or(&e.path),
                    e.rect
                );
                // An ellipsis is a horizontal cut; a line box may sit a pixel inside a padded row.
                if e.role == "text"
                    && ((e.visible[0] - e.rect[0]).abs() >= 1.0
                        || (e.visible[2] - e.rect[2]).abs() >= 1.0)
                {
                    panic!(
                        "{label}: text {:?} is clipped without an ellipsis: visible {:?} of {:?}",
                        e.text.as_deref().unwrap_or(""),
                        e.visible,
                        e.rect
                    );
                }
            }

            let (theater, _) = rt.presented("dc-stream-theater").expect("the theatre");
            let (surface, _) = rt.presented("dc-stream-surface").expect("the picture");
            let limiting = theater[3].min(theater[2] * 9.0 / 16.0);
            assert!(
                (surface[2] / surface[3] - 16.0 / 9.0).abs() < 0.02,
                "{label}: the picture keeps the stream's shape: {surface:?}"
            );
            assert!(
                surface[3] >= 0.80 * limiting - 1.0,
                "{label}: the picture is the largest 16:9 rect the stage takes: {surface:?} of {theater:?}"
            );
            assert!(
                surface[2] <= theater[2] + 1.0 && surface[3] <= theater[3] + 1.0,
                "{label}: the picture stays inside its theatre: {surface:?} of {theater:?}"
            );
        }
    }

    #[test]
    fn a_stream_that_stopped_keeps_its_box_and_offers_try_again() {
        let size = (1920.0, 1080.0);
        let rt = draw_voice_stage(
            watched_stream_state(
                StreamPhase::Failed("Discord closed this stream. Try again.".into()),
                size,
            ),
            size,
        );
        let (surface, _) = rt.presented("dc-stream-surface").expect("the stream box");
        let (stopped, _) = rt.presented("dc-stream-stopped").expect("the reason");
        assert!(
            stopped[1] >= surface[1] - 1.0
                && stopped[1] + stopped[3] <= surface[1] + surface[3] + 1.0,
            "the reason sits in the picture's box: {stopped:?} {surface:?}"
        );
        let (retry, _) = rt.find("dc-stream-retry").expect("Try again on the stage");
        assert!(
            retry >= surface[0] && retry <= surface[0] + surface[2],
            "Try again is on the picture: {retry:?} {surface:?}"
        );
    }

    #[test]
    fn the_channel_chat_beside_the_stage_is_a_420_panel() {
        let size = (1920.0, 1080.0);
        let mut s = watched_stream_state(StreamPhase::Playing, size);
        s.discord.voice_ui.show_voice_chat = true;
        let rt = draw_voice_stage(s, size);
        let (chat, _) = rt.presented("dc-voice-chat-pane").expect("the chat pane");
        let (stage, _) = rt.presented("dc-voice-stage").expect("the stage");
        assert!(
            (chat[2] - 420.0).abs() < 1.0,
            "the chat is a 420 wide panel: {chat:?}"
        );
        assert!(
            (stage[2] - (size.0 - chat[2] - 12.0)).abs() < 2.0,
            "the stage keeps the rest: {stage:?} beside {chat:?}"
        );
    }

    #[test]
    fn the_fullscreen_stream_is_the_picture_and_its_overlay_only() {
        let size = (1920.0, 1080.0);
        let mut s = watched_stream_state(StreamPhase::Playing, size);
        s.discord.voice_ui.fullscreen_stream = true;
        let mut rt = draw_voice_stage(s, size);
        assert!(
            rt.presented("dc-voice-bar").is_none(),
            "the call bar is gone over the picture"
        );
        let (surface, _) = rt.presented("dc-stream-surface").expect("the stream box");
        rt.pointer_move(surface[0] + surface[2] * 0.5, surface[1] + surface[3] * 0.5);
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        rt.frame(4.0 / 60.0);
        assert!(
            rt.state.discord.voice_ui.stream_overlay,
            "hovering the picture shows its overlay"
        );
        assert!(
            rt.presented("dc-stream-overlay").is_some(),
            "the overlay is there on hover"
        );
        assert!(
            surface[3] >= 0.80 * (size.1 - 24.0),
            "the picture fills the window: {surface:?}"
        );
    }
}
