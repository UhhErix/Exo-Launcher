use crate::media_state::{
    MusicMenu, MusicNav, MusicPanel, NowPlayingTab, lyric_word_color, lyrics_active_index,
    lyrics_gap_before,
};
use crate::music::{Frame, Shelf, open_music_immersion, render_art, render_art_image, shelf};
use crate::music_look::MUSIC_ROW_ART;
use crate::state::AppState;
use exo_kit::{
    ANIM_FAST, Btn, ContextMenuSpec, DRAWER_PANEL_PAD, EmptyState, FG, Ground, HOVER_MARK_W_ROW,
    IconBtn, ListRow, LoadingState, MEDIA_ROW_PAD_X, MOTION_FAST, MOTION_STANDARD, MediaRow,
    MenuAnchor, MenuDismissCb, MenuEntry, MenuItem, MenuSubmenuCb, PillTabs, RADIUS_COVER,
    RADIUS_SMALL, RADIUS_SMALL_ART, ROW_H, SPACE_2, SPACE_4, SPACE_8, SPACE_12, SPACE_16, SPACE_24,
    SelectTrigger, SideDrawer, Slider, Space, TOP_BAR_ROOM_INSET, TRANSPARENT, Tone, bad, cluster,
    context_menu_layers_live, fg_on_art, fg_secondary, fg_tertiary, focus_rings, hover_mark_row,
    icon_chevron_down, icon_chevron_up, icon_close, icon_fullscreen, icon_monitor, media_detail,
    media_link, motion_reduced, playing_bars, pressed_ink, reduced_fade_transition, row_extra,
    scaled, select_trigger, slider_drag_fraction, slider_drag_fraction_vertical, stack, status_dot,
    switch_pill, type_body, type_detail, type_tabular, type_title, type_verse,
};
use exo_rpc::{PlayerCard, PlayerTrack};
use rune::{
    Align, Cursor, El, GrowthSpec, Phase, Side, SpringPair, Transition, col, el, row, text,
};
use serde_json::json;
use std::borrow::Cow;
use std::rc::Rc;

const SPOTIFY_QUALITIES: [(i32, &str); 6] = [
    (0, "Automatic"),
    (1, "Low"),
    (2, "Normal"),
    (3, "High"),
    (4, "Very high"),
    (5, "Lossless"),
];

const SPEEDS: [i32; 9] = [5, 8, 10, 12, 15, 20, 25, 30, 35];
const SLEEP_MINUTES: [i64; 5] = [15, 30, 45, 60, 90];
const PANEL_PAD: f32 = DRAWER_PANEL_PAD;
const PANEL_TOP: f32 = TOP_BAR_ROOM_INSET;
const EQ_H: f32 = 112.0;
const QUEUE_VIRTUAL_FROM: usize = 25;

pub(crate) fn toggle_track_like(
    s: &mut AppState,
    uri: &str,
    uid: &str,
    liked: bool,
    liked_page: bool,
) {
    let next = !liked;
    crate::media_state::set_track_override(&mut s.media.music_track_likes, uri.to_string(), next);
    s.media.music_revision = s.media.music_revision.wrapping_add(1);
    s.music_act_simple("like", json!({ "uri": uri, "on": next }));
    if liked_page && liked {
        let key = if uid.is_empty() { uri } else { uid }.to_string();
        s.media.music_page_removed.push(key.clone());
        s.media.music_songs_removed.push(key);
    } else {
        s.media.music_track_feedback = Some((
            uri.to_string(),
            if liked { "Removed" } else { "Saved" }.into(),
            false,
            s.media.music_clock_s + 2.4,
        ));
    }
}

fn panel_error(words: impl Into<String>) -> El {
    text(words.into())
        .font(type_detail())
        .color(bad())
        .py(SPACE_4)
        .w_full()
        .wrap()
}

fn queue_head(title: &str, action: Option<El>) -> El {
    row()
        .w_full()
        .center_y()
        .justify_between()
        .pb(SPACE_8)
        .child(
            text(title.to_string())
                .font(exo_kit::type_section())
                .color(fg_secondary()),
        )
        .children(action)
}

fn group_head(title: &str, action: Option<El>) -> El {
    queue_head(title, action).mt(SPACE_24)
}

fn open_rows(rows: Vec<El>) -> El {
    col().mx(-MEDIA_ROW_PAD_X).children(rows)
}

fn panel_fade_transition() -> Transition {
    if motion_reduced() {
        reduced_fade_transition()
    } else {
        Transition::opacity().springs(SpringPair::new(MOTION_STANDARD, MOTION_FAST))
    }
}

pub(crate) fn side_panel(s: &AppState, panel: MusicPanel, f: Frame) -> El {
    let title = match panel {
        MusicPanel::NowPlaying => "Now playing",
        MusicPanel::Queue => "Queue",
        MusicPanel::Devices => "Play on",
        MusicPanel::Sound => "Sound",
    };

    let content = match panel {
        MusicPanel::NowPlaying => now_playing_panel(s, f),
        MusicPanel::Queue => queue_panel(s, f.scale),
        MusicPanel::Devices => devices_panel(s),
        MusicPanel::Sound => sound_panel(s, f.panel_w),
    };

    let body = col()
        .key(format!("music-panel-body-{panel:?}"))
        .w_full()
        .transition(panel_fade_transition())
        .child(content);

    el().w(f.panel_w).h_full().min_h(0.0).pt(PANEL_TOP).child(
        SideDrawer::panel("music-side-panel", title, |s: &mut AppState, _| {
            s.media.music_panel = None;
        })
        .width(f.panel_w)
        .child(body)
        .build(),
    )
}

fn now_playing_panel(s: &AppState, f: Frame) -> El {
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let title = s
        .media
        .music_player_title
        .as_deref()
        .or_else(|| pb.map(|p| p.title.as_str()))
        .unwrap_or("Nothing playing");
    let size = (f.panel_w - PANEL_PAD * 2.0).min((f.vh * 0.36).max(220.0));
    let art = if let Some(ref url) = s.media.music_player_image {
        render_art(s, url, Some(size), RADIUS_COVER, false, f.scale)
    } else {
        render_art_image(
            s.playback_art_sized(size, f.scale),
            Some(size),
            RADIUS_COVER,
            false,
        )
    };

    let head_text = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(SPACE_4)
        .child(text(title).font(type_title()).color(FG).wrap())
        .child(song_artists_row(s, pb, false, false, None, false));

    let head = row()
        .w_full()
        .gap(SPACE_12)
        .center_y()
        .child(head_text)
        .child(
            IconBtn::plain(
                "music-now-immersive",
                "Immersive view",
                icon_fullscreen(16.0, FG),
            )
            .on_press_tx(|s: &mut AppState, tx| {
                open_music_immersion(s, tx, "music-now-immersive");
            }),
        );

    let mut body = stack(Space::S16)
        .child(row().w_full().justify_center().child(art))
        .child(head);
    if !s.media.music_track_uri.is_empty() {
        if s.media.music_service.has_related() {
            let is_related = s.media.music_now_tab == NowPlayingTab::Related;
            body = body.child(
                PillTabs::new(
                    "music-now-tab",
                    "Now playing",
                    if is_related { "related" } else { "lyrics" },
                    |s: &mut AppState, value, _| {
                        let uri = s.media.music_track_uri.clone();
                        if value == "related" {
                            s.media.music_now_tab = NowPlayingTab::Related;
                            s.load_music_related(&uri);
                        } else {
                            s.media.music_now_tab = NowPlayingTab::Lyrics;
                            s.load_music_lyrics(&uri);
                        }
                    },
                )
                .tab("lyrics", "Lyrics")
                .tab("related", "Related")
                .build(),
            );
            let tab_body = if is_related {
                related_view(s, f)
            } else {
                lyrics_view(s, false)
            };
            body = body.child(
                col()
                    .key(format!(
                        "music-now-body-{}",
                        if is_related { "related" } else { "lyrics" }
                    ))
                    .w_full()
                    .transition(panel_fade_transition())
                    .child(tab_body),
            );
        } else {
            body = body.child(lyrics_view(s, false));
        }
    }
    body
}

pub(crate) fn song_artists_row(
    s: &AppState,
    pb: Option<&exo_rpc::MusicPlayback>,
    leave_immersive: bool,
    on_art: bool,
    font_override: Option<rune::TextStyle>,
    include_album: bool,
) -> El {
    let font = font_override.unwrap_or_else(type_body);
    let ink = if on_art || Ground::current().is_art() {
        fg_on_art()
    } else {
        fg_secondary()
    };
    let album_suffix = include_album
        .then(|| {
            let album = pb.map(|p| p.album.trim()).unwrap_or("");
            let title = s
                .media
                .music_player_title
                .as_deref()
                .or_else(|| pb.map(|p| p.title.as_str()))
                .unwrap_or("")
                .trim();
            (!album.is_empty() && !album.eq_ignore_ascii_case(title)).then(|| album.to_string())
        })
        .flatten();
    if !s.media.music_player_artists.is_empty() {
        let mut r = row().gap(0.0).center_y();
        if !include_album {
            r = r.flex_wrap();
        }
        let last = s.media.music_player_artists.len().saturating_sub(1);
        for (i, a) in s.media.music_player_artists.iter().enumerate() {
            let mut label = if i > 0 {
                format!(", {}", a.name)
            } else {
                a.name.clone()
            };
            if i == last && album_suffix.is_some() {
                label.push_str(", ");
            }
            if !a.uri.is_empty() {
                let uri = a.uri.clone();
                let name = a.name.clone();
                r = r.child(
                    media_link(
                        format!("music-song-artist-{i}"),
                        label,
                        a.name.clone(),
                        font,
                        ink,
                    )
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if leave_immersive {
                            crate::music::close_music_immersion(s, tx);
                        }
                        s.music_open_nav(MusicNav::Collection {
                            uri: uri.clone(),
                            kind: "artist".into(),
                            title: name.clone(),
                            edit: false,
                        });
                    }),
                );
            } else {
                r = r.child(text(label).font(font).color(ink));
            }
        }
        if let Some(album) = album_suffix {
            r = r.child(text(album).font(font).color(ink).min_w(0.0).truncate());
        }
        return r;
    }
    let artist = pb.map(|p| p.artist.as_str()).unwrap_or("");
    let line = match (artist.is_empty(), album_suffix) {
        (false, Some(album)) => format!("{artist}, {album}"),
        (true, Some(album)) => album,
        (_, None) => artist.to_string(),
    };
    text(line).font(font).color(ink).truncate()
}

fn related_view(s: &AppState, f: Frame) -> El {
    if s.media.music_related_loading {
        return el()
            .w_full()
            .py(SPACE_16)
            .child(LoadingState::new("music-related-loading", "Loading related music…").build());
    }
    if s.media.music_related_sections.is_empty() {
        if let Some(ref err) = s.media.music_related_error {
            return panel_error(err.clone());
        }
        return el().w_full().py(SPACE_16).child(
            EmptyState::new(
                "Nothing related yet",
                "Similar songs and playlists will show up here.",
            )
            .key("music-related-empty")
            .build(),
        );
    }
    let inner = Frame {
        content_w: f.panel_w - PANEL_PAD * 2.0,
        vw: 1280.0,
        ..f
    };
    stack(Space::S24).children(
        s.media
            .music_related_sections
            .iter()
            .enumerate()
            .map(|(i, sec)| {
                let idx = 700 + i;
                shelf(
                    s,
                    inner,
                    Shelf {
                        id: format!("music-shelf-{idx}"),
                        key: format!("music-card-{idx}"),
                        title: &sec.title,
                        items: &sec.items,
                        more: sec.more.as_ref(),
                        whole: false,
                    },
                )
            }),
    )
}

pub(crate) fn sync_live_lyric_words(s: &AppState) -> (Option<usize>, bool) {
    let lines = &s.media.music_lyrics_lines;
    let synced = s.media.music_lyrics_synced;
    let pos_ms = s.media.current_position_ms();
    let active = lyrics_active_index(lines, synced, pos_ms);
    if synced
        && let Some(pos) = pos_ms
        && let Some(i) = active
        && let Some(line) = lines.get(i)
        && !line.words.is_empty()
        && line.words.len() <= s.media.music_live_word_colors.len()
    {
        for (wi, w) in line.words.iter().enumerate() {
            let color = lyric_word_color(w, pos);
            if s.media.music_live_word_colors[wi].get() != color {
                s.media.music_live_word_colors[wi].set(color);
            }
        }
    }
    let mut active_gap = false;
    if let Some(pos) = pos_ms
        && lines.iter().any(|l| !l.words.is_empty())
    {
        let mut prev_end = Some(0.0_f64);
        for line in lines {
            if let Some((from, to)) = lyrics_gap_before(prev_end, line.start)
                && pos >= from
                && pos < to
            {
                active_gap = true;
                break;
            }
            prev_end = line.words.iter().map(|w| w.end).reduce(f64::max);
        }
    }
    (active, active_gap)
}

pub(crate) fn lyrics_view(s: &AppState, large: bool) -> El {
    let on_art = large || Ground::current().is_art();
    let rest_ink = if on_art { fg_on_art() } else { fg_secondary() };
    if s.media.music_lyrics_loading {
        return el()
            .w_full()
            .py(SPACE_16)
            .child(LoadingState::new("music-lyrics-loading", "Loading lyrics…").build());
    }
    if s.media.music_lyrics_lines.is_empty() {
        if let Some(ref err) = s.media.music_lyrics_error {
            return col()
                .w_full()
                .py(SPACE_16)
                .gap(SPACE_12)
                .child(panel_error(err.clone()))
                .child(
                    row().child(Btn::plain("music-lyrics-retry", "Try again").on_press(
                        |s: &mut AppState| {
                            let uri = s.media.music_lyrics_uri.clone();
                            s.load_music_lyrics(&uri);
                        },
                    )),
                );
        }
        let message = if s.media.has_music_track() {
            "Lyrics aren’t available for this song."
        } else {
            "Play a song to see lyrics."
        };
        return text(message)
            .key("music-lyrics-empty")
            .role("status")
            .w_full()
            .py(SPACE_16)
            .font(if large { type_title() } else { type_body() })
            .color(rest_ink)
            .wrap();
    }
    let lines = &s.media.music_lyrics_lines;
    let synced = s.media.music_lyrics_synced;
    let pos_ms = s.media.current_position_ms();
    let active = lyrics_active_index(lines, synced, pos_ms);
    let timed = lines.iter().any(|l| !l.words.is_empty());
    let lead_agent = lines.iter().find_map(|l| l.agent.as_deref());
    let font = if large {
        let (width, height) = crate::music::viewport(s);
        type_verse(width, height)
    } else {
        type_title()
    };
    let line_pad = if large { SPACE_16 } else { SPACE_8 };
    let line_pad_y = if large { SPACE_4 } else { SPACE_8 };

    let mut list = col()
        .key("music-lyrics-list")
        .w_full()
        .min_w(0.0)
        .gap(if large {
            (font.size * 0.55).clamp(SPACE_12, 32.0)
        } else {
            SPACE_2
        });
    list = if large {
        let room = crate::music::viewport(s).1;
        list.pt(room * LYRICS_FOCUS)
            .pb(room * (1.0 - LYRICS_FOCUS))
            .px(SPACE_16)
    } else {
        list.mx(-line_pad)
    };
    let mut prev_end = Some(0.0_f64);
    for (i, line) in lines.iter().enumerate() {
        let gap = if timed {
            let g = lyrics_gap_before(prev_end, line.start);
            prev_end = line.words.iter().map(|w| w.end).reduce(f64::max);
            g
        } else {
            None
        };
        if let Some((from, to)) = gap {
            let active_gap = pos_ms.is_some_and(|p| p >= from && p < to);
            let share = pos_ms
                .map(|p| ((p - from) / (to - from).max(1.0)).clamp(0.0, 1.0) as f32)
                .unwrap_or(0.0);
            let dot_sz = if large { 8.0 } else { 6.0 };
            let dots = row()
                .gap(if large { SPACE_8 } else { SPACE_4 })
                .py(SPACE_8)
                .px(line_pad)
                .children((0..3).map(|d| {
                    let threshold = d as f32 / 3.0;
                    let pulse = if active_gap {
                        ((share - threshold) * 3.0).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let dot_alpha = if active_gap {
                        0.55 + 0.45 * pulse
                    } else {
                        0.38
                    };
                    el().size(dot_sz, dot_sz)
                        .radius(dot_sz * 0.5)
                        .fill(FG.alpha(dot_alpha))
                }));
            list = list.child(dots);
        }
        let is_active = active == Some(i);
        let sung = large && synced && active.is_some_and(|at| i < at);
        let color = if !synced || is_active {
            FG
        } else if sung {
            exo_kit::lyric_sung()
        } else if large {
            exo_kit::lyric_ahead()
        } else {
            rest_ink
        };
        let other_singer =
            lead_agent.is_some() && line.agent.as_deref().is_some_and(|a| Some(a) != lead_agent);

        let mut line_el = if large
            && synced
            && is_active
            && !line.words.is_empty()
            && line.words.len() <= s.media.music_live_word_colors.len()
            && let Some(pos) = pos_ms
        {
            let mut word_row = row().w_full().min_w(0.0).flex_wrap().items_end();
            for (wi, w) in line.words.iter().enumerate() {
                let mut piece = String::new();
                if wi > 0 && !w.text.starts_with(char::is_whitespace) {
                    piece.push(' ');
                }
                piece.push_str(&w.text);
                let live_col = &s.media.music_live_word_colors[wi];
                live_col.set(lyric_word_color(w, pos));
                let word_font = if w.bg { type_title() } else { font };
                word_row = word_row.child(
                    text(piece)
                        .font(word_font)
                        .color(FG)
                        .live_text_color(live_col),
                );
            }
            word_row
        } else {
            let display = if line.text.is_empty() {
                " ".to_string()
            } else {
                line.text.clone()
            };
            text(display)
                .font(font)
                .color(color)
                .w_full()
                .min_w(0.0)
                .wrap()
        };

        if synced && !line.text.is_empty() {
            let start = line.start;
            let radius = if large { RADIUS_COVER } else { RADIUS_SMALL };
            let mut btn = focus_rings(el(), radius)
                .key(format!("music-lyric-{i}"))
                .role("button")
                .label(line.text.clone())
                .checked(is_active)
                .focusable(true)
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .w_full()
                .min_w(0.0)
                .min_h(24.0)
                .px(line_pad)
                .py(line_pad_y)
                .radius(radius)
                .fill(TRANSPARENT)
                .hover_group_pointer()
                .hover(TRANSPARENT)
                .press(TRANSPARENT)
                .press_color(pressed_ink())
                .hover_motion(ANIM_FAST, ANIM_FAST)
                .press_motion(ANIM_FAST, ANIM_FAST)
                .motion(MOTION_FAST)
                .child(hover_mark_row(HOVER_MARK_W_ROW, 2.0, FG))
                .on_press(move |s: &mut AppState| s.music_seek_ms(start))
                .child(line_el);
            if large && is_active {
                btn = btn.on_layout_tx(move |s: &mut AppState, r, tx| {
                    let scroll = s.media.music_lyrics_scroll_y.get();
                    s.media.music_lyrics_active_at.set(Some((i, r, scroll)));
                    lyrics_follow(s, tx);
                    tx.live_only();
                });
            }
            if other_singer {
                btn = btn.items_end();
            }
            line_el = btn;
        } else {
            line_el = el().w_full().px(line_pad).py(line_pad_y).child(line_el);
        }
        list = list.child(line_el);
    }
    list
}

pub(crate) const LYRICS_FOCUS: f32 = 0.4;

pub(crate) fn lyrics_follow(s: &mut AppState, tx: &mut rune::Tx) {
    let vp = s.media.music_lyrics_viewport_rect.get();
    let Some((at, r, scroll)) = s.media.music_lyrics_active_at.get() else {
        return;
    };
    if vp[3] <= 1.0 {
        return;
    }
    let content_y = scroll + (r[1] - vp[1]);
    let target_y = (content_y + r[3] * 0.5 - vp[3] * LYRICS_FOCUS).max(0.0);
    let moved = (s.media.music_lyrics_followed_y.get() - target_y).abs() > 4.0;
    if s.media.music_lyrics_scroll_pending || s.media.music_lyrics_scrolled_idx != Some(at) || moved
    {
        s.media.music_lyrics_followed_y.set(target_y);
        s.media.music_lyrics_scroll_pending = false;
        s.media.music_lyrics_scrolled_idx = Some(at);
        if !s.effective_reduce_motion() {
            tx.motion(MOTION_STANDARD);
        }
        tx.scroll_to("music-immersion-lyrics", 0.0, target_y);
    }
}

fn queue_art(s: &AppState, track: &PlayerTrack, playing: bool, scale: f32) -> El {
    let mut art = el()
        .size(MUSIC_ROW_ART, MUSIC_ROW_ART)
        .radius(RADIUS_SMALL_ART)
        .clip_rounded(RADIUS_SMALL_ART)
        .child(render_art(
            s,
            &track.image,
            Some(MUSIC_ROW_ART),
            RADIUS_SMALL_ART,
            false,
            scale,
        ));
    if playing {
        art = art.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(exo_kit::scrim_fill())
                .center()
                .child(playing_bars(FG)),
        );
    }
    art
}

type OnRowClick = Rc<dyn Fn(&mut AppState)>;

fn queue_compact_row(
    s: &AppState,
    key: &str,
    track: &PlayerTrack,
    on_click: Option<OnRowClick>,
    current: bool,
    scale: f32,
) -> El {
    let playing = current && s.media.playback.as_ref().is_some_and(|p| p.is_playing());
    let line = MediaRow::new(key.to_string(), track.title.clone())
        .height(ROW_H)
        .divider(false)
        .selected(current)
        .lead(queue_art(s, track, playing, scale))
        .sub_text(track.artist_line());
    match on_click {
        Some(cb) if !current => {
            line.build_with(move |node| node.on_press(move |s: &mut AppState| cb(s)))
        }
        _ => line.passive(),
    }
}

fn queue_row_h() -> f32 {
    scaled(ROW_H).max(ROW_H)
}

fn queue_history_rows(s: &AppState, scale: f32) -> El {
    let count = s.media.music_queue_history.len();
    let ground = Ground::current();
    let build = move |s: &AppState, i: usize| {
        let _scope = exo_kit::GroundScope::enter(ground);
        let Some(t) = s.media.music_queue_history.get(i) else {
            return col();
        };
        let uri = t.uri.clone();
        queue_compact_row(
            s,
            &format!("music-q-hist-{i}"),
            t,
            Some(Rc::new(move |s: &mut AppState| {
                s.music_play_uri(&uri, None, None);
            })),
            false,
            scale,
        )
    };
    if count > QUEUE_VIRTUAL_FROM {
        col()
            .key("music-q-hist-rows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                queue_row_h(),
                |_s: &AppState, i| Cow::Owned(format!("music-q-hist-{i}")),
                build,
            )
    } else {
        col().w_full().children((0..count).map(|i| build(s, i)))
    }
}

#[derive(Clone, Copy)]
enum QueueList {
    Next,
    Autoplayed,
}

impl QueueList {
    fn tracks(self, data: &exo_rpc::PlayerViewData) -> &[PlayerTrack] {
        match self {
            Self::Next => &data.next,
            Self::Autoplayed => &data.autoplayed,
        }
    }
}

fn queue_skip_rows(s: &AppState, list: QueueList, scale: f32) -> El {
    let (prefix, key) = match list {
        QueueList::Next => ("music-q-next", "music-q-next-rows"),
        QueueList::Autoplayed => ("music-q-auto", "music-q-auto-rows"),
    };
    let count = s
        .media
        .music_queue_data
        .as_ref()
        .map_or(0, |d| list.tracks(d).len());
    let ground = Ground::current();
    let build = move |s: &AppState, i: usize| {
        let _scope = exo_kit::GroundScope::enter(ground);
        let Some(t) = s
            .media
            .music_queue_data
            .as_ref()
            .and_then(|d| list.tracks(d).get(i))
        else {
            return col();
        };
        let uri = t.uri.clone();
        let uid = t.uid.clone();
        queue_compact_row(
            s,
            &format!("{prefix}-{i}"),
            t,
            Some(Rc::new(move |s: &mut AppState| {
                s.music_queue_edit("skipTo", json!({ "uri": uri, "uid": uid }));
            })),
            false,
            scale,
        )
    };
    if count > QUEUE_VIRTUAL_FROM {
        col()
            .key(key)
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                queue_row_h(),
                move |_s: &AppState, i| Cow::Owned(format!("{prefix}-{i}")),
                build,
            )
    } else {
        col().w_full().children((0..count).map(|i| build(s, i)))
    }
}

pub(crate) fn queue_panel(s: &AppState, scale: f32) -> El {
    let svc = s.media.music_service;
    let mut body = col().key("music-queue").w_full();
    if let Some(ref err) = s.media.music_queue_error {
        body = body.child(panel_error(err.clone()));
    }
    if s.media.music_queue_failed {
        body = body.child(panel_error("Couldn’t update the queue. Try again."));
    }

    let Some(ref q) = s.media.music_queue_data else {
        if s.media.music_queue_error.is_none() {
            body = body.child(
                el().w_full()
                    .py(SPACE_16)
                    .child(LoadingState::new("music-queue-loading", "Loading the queue…").build()),
            );
        }
        return body;
    };

    let current = q.current.as_ref().filter(|track| {
        !s.media.music_immersion || track.uri.is_empty() || track.uri != s.media.music_track_uri
    });
    if let Some(cur) = current {
        body = body
            .child(queue_head("Now playing", None))
            .child(queue_compact_row(s, "music-q-cur", cur, None, true, scale));
    }

    if !q.queued.is_empty() {
        let moves = svc.has_edit_queue();
        let can_dequeue = svc.has_dequeue();
        let clear = (moves || can_dequeue).then(|| {
            exo_kit::section_action("music-q-clear", "Clear", "Clear the queue".into())
                .on_press(|s: &mut AppState| s.music_queue_edit("clearQueue", json!({})))
        });
        body = body.child(if current.is_some() {
            group_head("Queued", clear)
        } else {
            queue_head("Queued", clear)
        });

        let queued_len = q.queued.len();
        let rows = if queued_len > QUEUE_VIRTUAL_FROM {
            let ground = Ground::current();
            col()
                .key("music-q-queued-rows")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    queued_len,
                    queue_row_h(),
                    |s: &AppState, i| {
                        let id = s
                            .media
                            .music_queue_data
                            .as_ref()
                            .and_then(|d| d.queued.get(i))
                            .map(|t| {
                                if t.uid.is_empty() {
                                    t.uri.as_str()
                                } else {
                                    t.uid.as_str()
                                }
                            })
                            .unwrap_or("");
                        Cow::Owned(format!("music-q-row-{i}-{id}"))
                    },
                    move |s: &AppState, i| {
                        let _scope = exo_kit::GroundScope::enter(ground);
                        let Some(data) = s.media.music_queue_data.as_ref() else {
                            return col();
                        };
                        let Some(track) = data.queued.get(i) else {
                            return col();
                        };
                        queued_track_row(s, data, i, track, moves, can_dequeue, scale)
                    },
                )
        } else {
            col().w_full().children(
                q.queued
                    .iter()
                    .enumerate()
                    .map(|(i, track)| queued_track_row(s, q, i, track, moves, can_dequeue, scale)),
            )
        };
        body = body.child(open_rows(vec![rows]));
    }

    let switchable = svc.has_autoplay();
    let autoplay = q.autoplay != Some(false);
    if switchable {
        body = body.child(
            el().w_full().mt(SPACE_12).child(
                ListRow::setting("Autoplay")
                    .control(
                        switch_pill("music-q-autoplay", "Autoplay", autoplay).on_press(
                            move |s: &mut AppState| {
                                s.music_queue_edit("autoplay", json!({ "on": !autoplay }));
                            },
                        ),
                    )
                    .build(),
            ),
        );
    }

    if (autoplay || !switchable) && !q.next.is_empty() {
        body = body
            .child(group_head("Playing next", None))
            .child(open_rows(vec![queue_skip_rows(s, QueueList::Next, scale)]));
    }

    if autoplay && !q.autoplayed.is_empty() {
        body = body
            .child(group_head("Autoplay", None))
            .child(open_rows(vec![queue_skip_rows(
                s,
                QueueList::Autoplayed,
                scale,
            )]));
    }

    if current.is_none() && q.queued.is_empty() && q.next.is_empty() && q.autoplayed.is_empty() {
        body = body.child(
            el().w_full().py(SPACE_16).child(
                EmptyState::new(
                    "Nothing queued",
                    "Songs you add to the queue will play next.",
                )
                .key("music-queue-empty")
                .build(),
            ),
        );
    }

    if svc.has_history() && !s.media.music_queue_history.is_empty() {
        body = body
            .child(group_head("History", None))
            .child(open_rows(vec![queue_history_rows(s, scale)]));
    }

    body
}

fn queued_track_row(
    s: &AppState,
    q: &exo_rpc::PlayerViewData,
    i: usize,
    track: &PlayerTrack,
    moves: bool,
    can_dequeue: bool,
    scale: f32,
) -> El {
    let skip_uri = track.uri.clone();
    let skip_uid = track.uid.clone();
    let row_id = if track.uid.is_empty() {
        track.uri.as_str()
    } else {
        track.uid.as_str()
    };
    let ink = FG;
    let mut tools = row().center_y().group_opacity(0.0, 1.0);
    if moves {
        let up_disabled = i == 0;
        let down_disabled = i + 1 >= q.queued.len();
        let prev_ctx = i
            .checked_sub(1)
            .and_then(|p| q.queued.get(p))
            .map(|t| format!("before|{}|{}", t.uri, t.uid))
            .unwrap_or_default();
        let next_ctx = q
            .queued
            .get(i + 1)
            .map(|t| format!("after|{}|{}", t.uri, t.uid))
            .unwrap_or_default();
        let u_uri = track.uri.clone();
        let u_uid = track.uid.clone();
        let d_uri = track.uri.clone();
        let d_uid = track.uid.clone();
        let mut up = IconBtn::plain(
            format!("music-q-up-{i}"),
            format!("Move {} up", track.title),
            icon_chevron_up(16.0, ink),
        )
        .size_px(28.0)
        .disabled(up_disabled)
        .on_press(move |s: &mut AppState| {
            s.music_queue_edit(
                "queueMove",
                json!({ "uri": u_uri, "uid": u_uid, "context": prev_ctx }),
            );
        });
        if up_disabled {
            up = up.help(format!("Move {} up. Already first", track.title));
        }
        let mut down = IconBtn::plain(
            format!("music-q-dn-{i}"),
            format!("Move {} down", track.title),
            icon_chevron_down(16.0, ink),
        )
        .size_px(28.0)
        .disabled(down_disabled)
        .on_press(move |s: &mut AppState| {
            s.music_queue_edit(
                "queueMove",
                json!({ "uri": d_uri, "uid": d_uid, "context": next_ctx }),
            );
        });
        if down_disabled {
            down = down.help(format!("Move {} down. Already last", track.title));
        }
        tools = tools.child(up).child(down);
    }
    if moves || can_dequeue {
        let rm_uri = track.uri.clone();
        let rm_uid = track.uid.clone();
        tools = tools.child(
            IconBtn::plain(
                format!("music-q-rm-{i}"),
                format!("Remove {} from the queue", track.title),
                icon_close(16.0, ink),
            )
            .size_px(28.0)
            .on_press(move |s: &mut AppState| {
                s.music_queue_edit("dequeue", json!({ "uri": rm_uri, "uid": rm_uid }));
            }),
        );
    }
    let line = MediaRow::new(format!("music-q-item-{i}"), track.title.clone())
        .height(ROW_H)
        .divider(false)
        .lead(queue_art(s, track, false, scale))
        .sub_text(track.artist_line())
        .trailing(tools);
    el().key(format!("music-q-row-{i}-{row_id}"))
        .w_full()
        .child(line.build_with(move |node| {
            node.on_press(move |s: &mut AppState| {
                s.music_queue_edit("skipTo", json!({ "uri": skip_uri, "uid": skip_uid }));
            })
        }))
}

pub(crate) fn devices_panel(s: &AppState) -> El {
    let mut body = col().key("music-devices").w_full();
    if let Some(ref err) = s.media.music_devices_error {
        body = body.child(panel_error(err.clone()));
    }
    if !s.media.music_devices_loaded && s.media.music_devices_error.is_none() {
        return body.child(
            el().w_full()
                .py(SPACE_16)
                .child(LoadingState::new("music-devices-loading", "Finding devices…").build()),
        );
    }
    if s.media.music_devices.is_empty() {
        return body.child(
            el().w_full().py(SPACE_16).child(
                EmptyState::new(
                    "No devices found",
                    "Open your music app on another device to play there.",
                )
                .key("music-devices-empty")
                .action(
                    Btn::plain("music-devices-retry", "Try again")
                        .pad_x(0.0)
                        .on_press(|s: &mut AppState| s.load_music_devices()),
                )
                .build(),
            ),
        );
    }
    let rows = s
        .media
        .music_devices
        .iter()
        .enumerate()
        .map(|(i, dev)| {
            let name = if dev.local {
                "This computer".to_string()
            } else {
                dev.name.clone()
            };
            let sub = if dev.active {
                cluster(Space::INLINE)
                    .child(status_dot(Tone::Good, 6.0, None))
                    .child(
                        text("Playing")
                            .font(type_detail())
                            .color(exo_kit::fg_quiet()),
                    )
            } else {
                let raw = dev.r#type.replace('_', " ");
                let mut chars = raw.chars();
                let kind = match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => raw,
                };
                media_detail(kind)
            };
            let id = dev.id.clone();
            MediaRow::new(format!("music-device-{i}"), name)
                .height(ROW_H)
                .divider(false)
                .selected(dev.active)
                .checked(dev.active)
                .lead(
                    el().size(MUSIC_ROW_ART, MUSIC_ROW_ART)
                        .radius(RADIUS_SMALL_ART)
                        .fill(exo_kit::BG)
                        .box_shadow(rune::Shadow {
                            spread: 1.0,
                            color: exo_kit::hairline_strong(),
                            inset: true,
                            ..rune::Shadow::default()
                        })
                        .center()
                        .child(icon_monitor(18.0, FG)),
                )
                .second_line(Some(sub))
                .build_with(move |node| {
                    node.on_press(move |s: &mut AppState| {
                        s.music_transfer_device(&id);
                        if s.media.music_immersion_drawer == Some(MusicPanel::Devices) {
                            s.media.music_immersion_drawer = None;
                        }
                    })
                })
        })
        .collect();
    body.child(open_rows(rows))
}

fn sound_panel(s: &AppState, panel_w: f32) -> El {
    let svc = s.media.music_service;
    let slider_w = (panel_w - PANEL_PAD * 2.0).max(200.0);
    let mut body = col().key("music-sound").w_full();
    if let Some(ref err) = s.media.music_sound_failed {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .mb(SPACE_8),
        );
    }
    let mut rows: Vec<El> = Vec::new();
    if svc.has_audio() {
        collect_spotify_sound_rows(s, slider_w, &mut rows);
    } else if svc.has_quality() {
        rows.push(service_quality_section(s));
    }
    if svc.has_speed() {
        let now_tenths = (s.media.music_speed * 10.0).round() as i32;
        let shown = if SPEEDS.contains(&now_tenths) {
            now_tenths
        } else {
            10
        };
        rows.push(
            ListRow::setting("Playback speed")
                .control(choice_btn(
                    s,
                    "music-sound-speed-btn",
                    &format!("{}×", shown as f32 / 10.0),
                    MusicMenu::SoundSpeed,
                    "playback speed",
                ))
                .build(),
        );
    }
    let sleep_left = s.media.sleep_minutes_left();
    let sleep_detail = sleep_left.map(|m| format!("Pauses in {m} min"));
    let sleep_btn_label = sleep_left
        .map(|m| format!("{m} min left"))
        .unwrap_or_else(|| "Off".into());
    rows.push(
        ListRow::setting("Sleep timer")
            .detail(sleep_detail.as_deref())
            .control(choice_btn(
                s,
                "music-sound-sleep-btn",
                &sleep_btn_label,
                MusicMenu::SoundSleep,
                "sleep timer",
            ))
            .build(),
    );
    body.children(rows)
}

fn service_quality_section(s: &AppState) -> El {
    if s.media.music_sound_qualities.is_empty() {
        if let Some(ref err) = s.media.music_sound_error {
            return text(err.clone()).font(type_detail()).color(bad()).wrap();
        }
        return el().w_full().py(SPACE_12).child(
            LoadingState::new("music-sound-quality-loading", "Loading audio quality…").build(),
        );
    }
    let cur = s
        .media
        .music_sound_qualities
        .iter()
        .find(|q| q.id == s.media.music_sound_quality);
    let label = cur.map(|q| q.name.as_str()).unwrap_or("Audio quality");
    let detail = cur.and_then(|q| q.detail.as_deref());
    ListRow::setting("Audio quality")
        .detail(detail)
        .control(choice_btn(
            s,
            "music-sound-quality-btn",
            label,
            MusicMenu::SoundQuality,
            "audio quality",
        ))
        .build()
}

fn collect_spotify_sound_rows(s: &AppState, slider_w: f32, rows: &mut Vec<El>) {
    let Some(ref audio) = s.media.music_sound_spotify else {
        if let Some(ref err) = s.media.music_sound_error {
            rows.push(text(err.clone()).font(type_detail()).color(bad()).wrap());
        } else if s.media.music_sound_loading {
            rows.push(el().w_full().py(SPACE_12).child(
                LoadingState::new("music-sound-loading", "Loading sound settings…").build(),
            ));
        }
        return;
    };
    let Some(q_val) = audio.quality else {
        return;
    };
    let q_label = SPOTIFY_QUALITIES
        .iter()
        .find(|(v, _)| *v == q_val)
        .map(|(_, l)| *l)
        .unwrap_or("Automatic");
    let q_detail = (q_val == 5).then_some("Up to 24-bit/44.1 kHz FLAC");

    rows.push(
        ListRow::setting("Audio quality")
            .detail(q_detail)
            .control(choice_btn(
                s,
                "music-sound-quality-btn",
                q_label,
                MusicMenu::SoundQuality,
                "audio quality",
            ))
            .build(),
    );

    if let Some(ex) = audio.exclusive {
        rows.push(
            ListRow::setting("Exclusive mode")
                .control(
                    switch_pill("music-sound-exclusive", "Exclusive mode", ex).on_press(
                        move |s: &mut AppState| {
                            if let Some(ref mut a) = s.media.music_sound_spotify {
                                a.exclusive = Some(!ex);
                            }
                            s.music_set_spotify_audio("exclusive", json!({ "on": !ex }));
                        },
                    ),
                )
                .build(),
        );
    }

    let cf_on = audio.crossfade;
    let cf_sec = (audio.crossfade_ms as f32 / 1000.0)
        .round()
        .clamp(1.0, 12.0) as i32;
    let cf_detail = cf_on.then(|| format!("{cf_sec} s between songs"));
    let mut cf_block = col().w_full().child(
        ListRow::setting("Crossfade")
            .detail(cf_detail.as_deref())
            .control(
                switch_pill("music-sound-crossfade", "Crossfade", cf_on).on_press(
                    move |s: &mut AppState| {
                        if let Some(ref mut a) = s.media.music_sound_spotify {
                            a.crossfade = !cf_on;
                        }
                        s.music_set_spotify_audio("crossfade", json!({ "on": !cf_on }));
                    },
                ),
            )
            .build(),
    );
    if cf_on {
        cf_block = cf_block.child(
            row_extra(crossfade_slider(s, cf_sec, slider_w))
                .key("music-sound-crossfade-extra")
                .transition(panel_fade_transition()),
        );
    }
    rows.push(cf_block);

    let gapless = audio.gapless;
    rows.push(
        ListRow::setting("Gapless playback")
            .control(
                switch_pill("music-sound-gapless", "Gapless playback", gapless).on_press(
                    move |s: &mut AppState| {
                        if let Some(ref mut a) = s.media.music_sound_spotify {
                            a.gapless = !gapless;
                        }
                        s.music_set_spotify_audio("gapless", json!({ "on": !gapless }));
                    },
                ),
            )
            .build(),
    );

    let automix = audio.auto_mix;
    rows.push(
        ListRow::setting("Auto mix")
            .control(
                switch_pill("music-sound-automix", "Auto mix", automix).on_press(
                    move |s: &mut AppState| {
                        if let Some(ref mut a) = s.media.music_sound_spotify {
                            a.auto_mix = !automix;
                            if !automix {
                                a.crossfade = true;
                            }
                        }
                        s.music_set_spotify_audio("autoMix", json!({ "on": !automix }));
                    },
                ),
            )
            .build(),
    );

    let norm = audio.normalize;
    rows.push(
        ListRow::setting("Normalize volume")
            .control(
                switch_pill("music-sound-normalize", "Normalize volume", norm).on_press(
                    move |s: &mut AppState| {
                        if let Some(ref mut a) = s.media.music_sound_spotify {
                            a.normalize = !norm;
                        }
                        s.music_set_spotify_audio("normalize", json!({ "on": !norm }));
                    },
                ),
            )
            .build(),
    );

    if let Some(smart) = audio.smart_shuffle {
        rows.push(
            ListRow::setting("Smart shuffle")
                .control(
                    switch_pill("music-sound-smart-shuffle", "Smart shuffle", smart).on_press(
                        move |s: &mut AppState| {
                            if let Some(ref mut a) = s.media.music_sound_spotify {
                                a.smart_shuffle = Some(!smart);
                            }
                            s.music_set_spotify_audio("smartShuffle", json!({ "on": !smart }));
                        },
                    ),
                )
                .build(),
        );
    }

    let mono = audio.mono;
    rows.push(
        ListRow::setting("Mono audio")
            .control(
                switch_pill("music-sound-mono", "Mono audio", mono).on_press(
                    move |s: &mut AppState| {
                        if let Some(ref mut a) = s.media.music_sound_spotify {
                            a.mono = !mono;
                        }
                        s.music_set_spotify_audio("mono", json!({ "on": !mono }));
                    },
                ),
            )
            .build(),
    );

    if audio.equalizer.supported
        && let Some(eq_on) = audio.equalizer.enabled
        && let Some(ref filters) = audio.equalizer.filters
    {
        let mut eq_block = col().w_full().child(
            ListRow::setting("Equalizer")
                .control(switch_pill("music-sound-eq", "Equalizer", eq_on).on_press(
                    move |s: &mut AppState| {
                        if let Some(ref mut a) = s.media.music_sound_spotify {
                            a.equalizer.enabled = Some(!eq_on);
                        }
                        s.music_set_spotify_audio("equalizer", json!({ "on": !eq_on }));
                    },
                ))
                .build(),
        );
        if eq_on {
            eq_block = eq_block.child(
                row_extra(spotify_eq_bands(s, filters))
                    .key("music-sound-eq-extra")
                    .transition(panel_fade_transition()),
            );
        }
        rows.push(eq_block);
    }
}

fn crossfade_slider(s: &AppState, sec: i32, width: f32) -> El {
    const KEY: &str = "music-sound-crossfade-slider";
    let frac = ((sec - 1) as f32 / 11.0).clamp(0.0, 1.0);
    let track = Slider::new(KEY, "Crossfade length in seconds", width, frac)
        .dragging(s.chrome.slider_held(KEY).is_some())
        .build()
        .a11y_value(format!("{sec} seconds"))
        .my(SPACE_4)
        .on_drag(move |s: &mut AppState, d, _| {
            let f = slider_drag_fraction(d, frac);
            s.chrome.hold_slider(KEY, d.phase, f);
            let secs = (1.0 + f * 11.0).round() as i32;
            if let Some(ref mut a) = s.media.music_sound_spotify {
                a.crossfade_ms = secs * 1000;
            }
            if d.phase == Phase::Up && !d.cancelled() {
                s.music_set_spotify_audio("crossfadeMs", json!({ "index": secs * 1000 }));
            }
        });
    exo_kit::slider_range(
        track,
        f64::from(sec.clamp(1, 12)),
        1.0,
        12.0,
        1.0,
        true,
        |s: &mut AppState, v| {
            let ms = v.round() as i32 * 1000;
            if let Some(ref mut a) = s.media.music_sound_spotify {
                a.crossfade_ms = ms;
            }
            s.music_set_spotify_audio("crossfadeMs", json!({ "index": ms }));
        },
    )
}

fn spotify_eq_bands(s: &AppState, filters: &[exo_rpc::SpotifyEqFilter]) -> El {
    row()
        .key("music-eq-bands")
        .w_full()
        .py(SPACE_8)
        .justify_between()
        .children(filters.iter().enumerate().map(|(i, band)| {
            let gain = band.gain.round() as i32;
            let gain_txt = if gain > 0 {
                format!("+{gain}")
            } else {
                format!("{gain}")
            };
            let hz_txt = if band.frequency >= 1000.0 {
                format!("{} kHz", band.frequency / 1000.0)
            } else {
                format!("{} Hz", band.frequency.round() as i32)
            };
            let norm = ((gain as f32 + 12.0) / 24.0).clamp(0.0, 1.0);
            let key_id = band.key.clone();
            let key_keys = band.key.clone();
            let slider_key = format!("music-eq-slider-{i}");
            let held_key = slider_key.clone();
            let value_words = format!("{gain_txt} dB");
            col()
                .key(format!("music-eq-band-{i}"))
                .items_center()
                .gap(SPACE_8)
                .child(text(gain_txt).font(type_tabular(type_detail())).color(FG))
                .child(exo_kit::slider_range(
                    Slider::new(slider_key.clone(), format!("{hz_txt} gain"), EQ_H, norm)
                        .vertical()
                        .dragging(s.chrome.slider_held(&slider_key).is_some())
                        .build()
                        .a11y_value(value_words)
                        .on_drag(move |s: &mut AppState, d, _| {
                            let f = slider_drag_fraction_vertical(d, norm);
                            s.chrome.hold_slider(&held_key, d.phase, f);
                            let next_gain = (-12.0_f32 + f * 24.0_f32).round() as i32;
                            if let Some(ref mut a) = s.media.music_sound_spotify
                                && let Some(ref mut fs) = a.equalizer.filters
                                && let Some(b) = fs.iter_mut().find(|x| x.key == key_id)
                            {
                                b.gain = next_gain as f64;
                            }
                            if d.phase == Phase::Up && !d.cancelled() {
                                s.music_set_spotify_audio(
                                    "equalizerGain",
                                    json!({ "index": next_gain, "uid": key_id }),
                                );
                            }
                        }),
                    f64::from(gain.clamp(-12, 12)),
                    -12.0,
                    12.0,
                    1.0,
                    true,
                    move |s: &mut AppState, v| {
                        let next_gain = v.round() as i32;
                        if let Some(ref mut a) = s.media.music_sound_spotify
                            && let Some(ref mut fs) = a.equalizer.filters
                            && let Some(b) = fs.iter_mut().find(|x| x.key == key_keys)
                        {
                            b.gain = f64::from(next_gain);
                        }
                        s.music_set_spotify_audio(
                            "equalizerGain",
                            json!({ "index": next_gain, "uid": key_keys }),
                        );
                    },
                ))
                .child(
                    text(hz_txt)
                        .font(type_tabular(type_detail()))
                        .color(fg_tertiary()),
                )
        }))
}

fn choice_btn(s: &AppState, key: &str, label: &str, menu: MusicMenu, name: &str) -> El {
    let is_open = s
        .media
        .music_menu
        .as_ref()
        .is_some_and(|m| std::mem::discriminant(m) == std::mem::discriminant(&menu));
    select_trigger(
        SelectTrigger::new(key, format!("{label}, {name}"), label).open(is_open),
        move |s: &mut AppState, _| {
            if s.media
                .music_menu
                .as_ref()
                .is_some_and(|m| std::mem::discriminant(m) == std::mem::discriminant(&menu))
            {
                s.media.music_menu = None;
            } else {
                s.media.music_menu = Some(menu.clone());
            }
        },
    )
}

pub(crate) fn music_menus_overlay(s: &AppState, cx: &rune::Cx<AppState>) -> Vec<El> {
    let Some(ref menu) = s.media.music_menu else {
        return Vec::new();
    };
    let svc = s.media.music_service;
    let dismiss: MenuDismissCb<AppState> = Rc::new(|s: &mut AppState, _| {
        s.media.music_menu = None;
        s.media.music_delete_confirm_uri = None;
    });
    let no_sub: MenuSubmenuCb<AppState> = Rc::new(|_, _, _| {});
    let dropdown =
        |id: &str, key: String, align: Align, width: f32, entries: Vec<MenuEntry<AppState>>| {
            build_music_menu(
                cx,
                id,
                MenuAnchor::Element {
                    key,
                    side: Side::Bottom,
                    align,
                    gap: 4.0,
                },
                width,
                None,
                entries,
                dismiss.clone(),
                no_sub.clone(),
            )
        };

    match menu {
        MusicMenu::LibraryShowSort => {
            let filters = if s.media.music_library_top_filters.is_empty() {
                &s.media.music_library_filters
            } else {
                &s.media.music_library_top_filters
            };
            let mut entries = Vec::new();
            if !filters.is_empty() {
                entries.push(MenuEntry::Section("Show".into()));
                entries.push(MenuEntry::item(
                    MenuItem::new("music-lib-show-all", "All")
                        .checked(s.media.music_library_filter.is_empty())
                        .on_select(|s: &mut AppState, _| s.music_set_library_filter(String::new())),
                ));
                for f in filters {
                    let fid = f.id.clone();
                    entries.push(MenuEntry::item(
                        MenuItem::new(format!("music-lib-show-{}", f.id), f.name.clone())
                            .checked(s.media.music_library_filter == f.id)
                            .on_select(move |s: &mut AppState, _| {
                                s.music_set_library_filter(fid.clone());
                            }),
                    ));
                }
            }
            if !s.media.music_library_sorts.is_empty() {
                if !entries.is_empty() {
                    entries.push(MenuEntry::Separator);
                }
                entries.push(MenuEntry::Section("Sort by".into()));
                for so in &s.media.music_library_sorts {
                    let sid = so.id.clone();
                    entries.push(MenuEntry::item(
                        MenuItem::new(format!("music-lib-sort-{}", so.id), so.name.clone())
                            .checked(s.media.music_library_sort == so.id)
                            .on_select(move |s: &mut AppState, _| {
                                s.music_set_library_sort(sid.clone());
                            }),
                    ));
                }
            }
            dropdown(
                "music-menu-lib-sort",
                "music-lib-filter".into(),
                Align::Start,
                210.0,
                entries,
            )
        }
        MusicMenu::LibraryCreate => {
            let entries = vec![
                MenuEntry::item(
                    MenuItem::new("music-create-pl", "Create playlist")
                        .on_select(|s: &mut AppState, _| s.music_start_new_playlist(None)),
                ),
                MenuEntry::item(
                    MenuItem::new("music-create-folder", "Create folder")
                        .on_select(|s: &mut AppState, _| s.music_start_create_folder()),
                ),
            ];
            dropdown(
                "music-menu-create",
                "music-lib-create".into(),
                Align::End,
                180.0,
                entries,
            )
        }
        MusicMenu::LibraryRow {
            card,
            in_folder,
            anchor_key,
        } => {
            let entries = build_library_row_entries(s, card, *in_folder);
            dropdown(
                "music-menu-lib-row",
                anchor_key.clone(),
                Align::End,
                220.0,
                entries,
            )
        }
        MusicMenu::CardMore { card, point } => {
            let entries = build_home_card_entries(s, card);
            build_music_menu(
                cx,
                "music-menu-card",
                MenuAnchor::Point(point.0, point.1),
                220.0,
                None,
                entries,
                dismiss,
                no_sub,
            )
        }
        MusicMenu::PageMore { anchor_key } => {
            let entries = build_page_more_entries(s);
            dropdown(
                "music-menu-page-more",
                anchor_key.clone(),
                Align::Start,
                220.0,
                entries,
            )
        }
        MusicMenu::TrackMore {
            track,
            index,
            total,
            playlist,
            show_album,
            liked_page,
            can_move,
            whole,
            anchor_key,
            point,
            open_submenu,
            ..
        } => {
            let entries = build_track_menu_entries(
                s,
                TrackMenuCtx {
                    track,
                    index: *index,
                    total: *total,
                    playlist: playlist.as_deref(),
                    show_album: *show_album,
                    liked_page: *liked_page,
                    can_move: *can_move,
                    whole: *whole,
                },
            );
            let anchor = match point {
                Some((x, y)) => MenuAnchor::Point(*x, *y),
                None => MenuAnchor::Element {
                    key: anchor_key.clone(),
                    side: Side::Bottom,
                    align: Align::End,
                    gap: 4.0,
                },
            };
            let on_sub: MenuSubmenuCb<AppState> = Rc::new(|s: &mut AppState, idx, _| {
                if let Some(MusicMenu::TrackMore {
                    ref mut open_submenu,
                    ..
                }) = s.media.music_menu
                {
                    *open_submenu = idx;
                }
            });
            build_music_menu(
                cx,
                "music-menu-track",
                anchor,
                230.0,
                *open_submenu,
                entries,
                dismiss,
                on_sub,
            )
        }
        MusicMenu::MorePanels => {
            let has_track = s.media.playback.as_ref().is_some_and(|p| p.has_track());
            let can_shuffle = s.media.music_can_shuffle || has_track;
            let can_repeat = s.media.music_can_repeat || has_track;
            let mut entries: Vec<MenuEntry<AppState>> = Vec::new();
            if !s.media.music_track_uri.is_empty() {
                let like_text = if s.media.music_liked {
                    format!("Remove from {}", svc.liked_name())
                } else {
                    crate::music::like_label(s)
                };
                entries.push(MenuEntry::item(
                    MenuItem::new("music-more-like", like_text)
                        .checked(s.media.music_liked)
                        .on_select(|s: &mut AppState, _| {
                            s.media.music_menu = None;
                            s.music_toggle_like();
                        }),
                ));
                if svc.has_dislike() {
                    entries.push(MenuEntry::item(
                        MenuItem::new("music-more-dislike", "Dislike")
                            .checked(s.media.music_disliked)
                            .on_select(|s: &mut AppState, _| {
                                s.media.music_menu = None;
                                s.music_toggle_dislike();
                            }),
                    ));
                }
            }
            entries.push(MenuEntry::item(
                MenuItem::new("music-more-shuffle", "Shuffle")
                    .checked(s.media.music_shuffle)
                    .disabled(!can_shuffle)
                    .on_select(|s: &mut AppState, _| {
                        s.media.music_menu = None;
                        s.music_toggle_shuffle();
                    }),
            ));
            let repeat_label = match s.media.music_repeat {
                2 => "Repeat: this song",
                1 => "Repeat: all",
                _ => "Repeat",
            };
            entries.push(MenuEntry::item(
                MenuItem::new("music-more-repeat", repeat_label)
                    .checked(s.media.music_repeat > 0)
                    .disabled(!can_repeat)
                    .on_select(|s: &mut AppState, _| {
                        s.media.music_menu = None;
                        s.music_cycle_repeat();
                    }),
            ));
            entries.push(MenuEntry::Separator);

            let mut panels = vec![MusicPanel::Queue, MusicPanel::NowPlaying, MusicPanel::Sound];
            if svc.has_devices() {
                panels.insert(0, MusicPanel::Devices);
            }
            entries.extend(panels.into_iter().map(|p| {
                let lbl = p.label();
                MenuEntry::item(
                    MenuItem::new(format!("music-more-panel-{p:?}"), lbl)
                        .checked(s.media.music_panel == Some(p))
                        .on_select(move |s: &mut AppState, _| s.music_toggle_panel(p)),
                )
            }));
            if s.media.music_can_video && svc.has_video() {
                entries.push(MenuEntry::item(
                    MenuItem::new("music-more-video", "Play music video")
                        .checked(s.media.music_video)
                        .on_select(|s: &mut AppState, _| {
                            s.media.music_menu = None;
                            s.music_toggle_video();
                        }),
                ));
            }
            build_music_menu(
                cx,
                "music-menu-more-panels",
                MenuAnchor::Element {
                    key: "music-more".into(),
                    side: Side::Top,
                    align: Align::End,
                    gap: 6.0,
                },
                240.0,
                None,
                entries,
                dismiss,
                no_sub,
            )
        }
        MusicMenu::DockSectionsMore => {
            let selected = crate::music::dock_tab_selected(s);
            let entries: Vec<MenuEntry<AppState>> = crate::music::dock_overflow_tabs(s)
                .into_iter()
                .map(|(value, label)| {
                    MenuEntry::item(
                        MenuItem::new(format!("music-tab-more-{value}"), label)
                            .checked(selected == value)
                            .on_select(move |s: &mut AppState, _| {
                                crate::music::activate_dock_tab(s, value);
                            }),
                    )
                })
                .collect();
            build_music_menu(
                cx,
                "music-menu-dock-more",
                MenuAnchor::Element {
                    key: "music-tab-more".into(),
                    side: Side::Top,
                    align: Align::Start,
                    gap: 6.0,
                },
                180.0,
                None,
                entries,
                dismiss,
                no_sub,
            )
        }
        MusicMenu::SongsSort => {
            let entries = s
                .media
                .music_songs_sorts
                .iter()
                .map(|o| {
                    let id = o.id.clone();
                    MenuEntry::item(
                        MenuItem::new(format!("music-songs-sort-{}", o.id), o.name.clone())
                            .checked(s.media.music_songs_sort == o.id)
                            .on_select(move |s: &mut AppState, _| {
                                s.media.music_songs_sort = id.clone();
                                s.media.music_menu = None;
                                s.load_music_songs(false);
                            }),
                    )
                })
                .collect();
            dropdown(
                "music-menu-songs-sort",
                "music-songs-sort-btn".into(),
                Align::End,
                200.0,
                entries,
            )
        }
        MusicMenu::SoundQuality => {
            let entries: Vec<MenuEntry<AppState>> = if svc.has_audio() {
                let lossless = s
                    .media
                    .music_sound_spotify
                    .as_ref()
                    .is_some_and(|a| a.lossless);
                let cur = s.media.music_sound_spotify.as_ref().and_then(|a| a.quality);
                SPOTIFY_QUALITIES
                    .iter()
                    .filter(|(v, _)| *v != 5 || lossless)
                    .map(|&(v, lbl)| {
                        MenuEntry::item(
                            MenuItem::new(format!("music-qual-{v}"), lbl)
                                .checked(cur == Some(v))
                                .on_select(move |s: &mut AppState, _| {
                                    if let Some(ref mut a) = s.media.music_sound_spotify {
                                        a.quality = Some(v);
                                    }
                                    s.media.music_menu = None;
                                    s.music_set_spotify_audio("quality", json!({ "index": v }));
                                }),
                        )
                    })
                    .collect()
            } else {
                s.media
                    .music_sound_qualities
                    .iter()
                    .map(|q| {
                        let qid = q.id.clone();
                        MenuEntry::item(
                            MenuItem::new(format!("music-qual-{}", q.id), q.name.clone())
                                .checked(s.media.music_sound_quality == q.id)
                                .on_select(move |s: &mut AppState, _| {
                                    s.music_set_service_quality(qid.clone());
                                }),
                        )
                    })
                    .collect()
            };
            dropdown(
                "music-menu-sound-quality",
                "music-sound-quality-btn".into(),
                Align::End,
                180.0,
                entries,
            )
        }
        MusicMenu::SoundSpeed => {
            let cur = (s.media.music_speed * 10.0).round() as i32;
            let entries = SPEEDS
                .iter()
                .map(|&v| {
                    MenuEntry::item(
                        MenuItem::new(format!("music-speed-{v}"), format!("{}×", v as f32 / 10.0))
                            .checked(cur == v)
                            .on_select(move |s: &mut AppState, _| s.music_set_speed(v)),
                    )
                })
                .collect();
            dropdown(
                "music-menu-sound-speed",
                "music-sound-speed-btn".into(),
                Align::End,
                140.0,
                entries,
            )
        }
        MusicMenu::SoundSleep => {
            let left = s.media.sleep_minutes_left();
            let selected_min = s.media.music_sleep_minutes.or(left);
            let mut entries = vec![MenuEntry::item(
                MenuItem::new(
                    "music-sleep-off",
                    if left.is_some() { "Turn off" } else { "Off" },
                )
                .checked(left.is_none())
                .on_select(|s: &mut AppState, _| s.music_set_sleep_minutes(None)),
            )];
            for m in SLEEP_MINUTES {
                entries.push(MenuEntry::item(
                    MenuItem::new(format!("music-sleep-{m}"), format!("{m} min"))
                        .checked(left.is_some() && selected_min == Some(m))
                        .on_select(move |s: &mut AppState, _| s.music_set_sleep_minutes(Some(m))),
                ));
            }
            dropdown(
                "music-menu-sound-sleep",
                "music-sound-sleep-btn".into(),
                Align::End,
                160.0,
                entries,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_music_menu(
    cx: &rune::Cx<AppState>,
    id: &str,
    anchor: MenuAnchor,
    width: f32,
    open_submenu: Option<usize>,
    entries: Vec<MenuEntry<AppState>>,
    on_dismiss: MenuDismissCb<AppState>,
    on_submenu: MenuSubmenuCb<AppState>,
) -> Vec<El> {
    if entries.is_empty() {
        return Vec::new();
    }
    let return_focus = match &anchor {
        MenuAnchor::Element { key, .. } => Some(key.clone()),
        MenuAnchor::Point(_, _) => None,
    };
    let anchor = exo_kit::place_in_room(anchor, width, exo_kit::menu_height(&entries), |k| {
        cx.window_layout(k)
    });
    context_menu_layers_live(
        ContextMenuSpec {
            id: id.into(),
            anchor,
            width,
            open_submenu,
            return_focus,
            gamepad_focus: false,
            entries,
            on_dismiss,
            on_submenu,
        },
        &["top-bar"],
    )
}

fn build_home_card_entries(s: &AppState, card: &PlayerCard) -> Vec<MenuEntry<AppState>> {
    let svc = s.media.music_service;
    let mut entries = Vec::new();
    if card.kind != "folder" && !card.uri.is_empty() {
        let c = card.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-card-act-play", "Play")
                .on_select(move |s: &mut AppState, _| s.music_play_card(&c)),
        ));
    }
    if crate::media_state::page_for_card(card).is_some() {
        let uri = card.uri.clone();
        let kind = card.kind.clone();
        let title = card.title.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-card-act-open", "Open").on_select(move |s: &mut AppState, _| {
                s.music_open_card(uri.clone(), kind.clone(), title.clone());
            }),
        ));
    }
    if !card.uri.is_empty()
        && matches!(
            card.kind.as_str(),
            "album" | "playlist" | "artist" | "show" | "track"
        )
    {
        let in_lib = s.media.music_library.iter().any(|c| c.uri == card.uri);
        let uri = card.uri.clone();
        let next = !in_lib;
        entries.push(MenuEntry::item(
            MenuItem::new(
                "music-card-act-lib",
                if in_lib {
                    "Remove from library"
                } else {
                    "Add to library"
                },
            )
            .on_select(move |s: &mut AppState, _| {
                s.music_run_library_action("like", json!({ "uri": uri, "on": next }));
            }),
        ));
    }
    if let Some(link) = svc.share_url(&card.uri, card.url.as_deref()) {
        let copied = card.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-card-act-link", "Copy link").on_select(
                move |s: &mut AppState, tx| {
                    tx.copy(link.clone());
                    say_on_item(s, copied.clone(), "Copied");
                },
            ),
        ));
    }
    entries
}

/// Answers an action on a song, card or library row on that item itself: its caption line reads the word
/// ("Copied", "Queued") for a moment instead of a notice elsewhere on the page.
pub(crate) fn say_on_item(s: &mut AppState, uri: String, word: &str) {
    s.media.music_track_feedback = Some((uri, word.into(), false, s.media.music_clock_s + 2.4));
}

fn build_library_row_entries(
    s: &AppState,
    card: &PlayerCard,
    in_folder: bool,
) -> Vec<MenuEntry<AppState>> {
    let svc = s.media.music_service;
    let is_folder = card.kind == "folder";
    let own = is_folder || card.owned;
    let listed = card.kind != "collection" && card.kind != "episodes";
    let mut entries = Vec::new();

    if !is_folder {
        let c = card.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-lib-act-play", "Play")
                .on_select(move |s: &mut AppState, _| s.music_play_card(&c)),
        ));
    }
    if listed {
        let uri = card.uri.clone();
        let next_pin = !card.pinned;
        entries.push(MenuEntry::item(
            MenuItem::new(
                "music-lib-act-pin",
                if card.pinned { "Unpin" } else { "Pin" },
            )
            .on_select(move |s: &mut AppState, _| {
                s.music_run_library_action("pin", json!({ "uri": uri, "on": next_pin }));
            }),
        ));
    }
    if is_folder {
        let uri = card.uri.clone();
        let title = card.title.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-lib-act-rename", "Rename").on_select(
                move |s: &mut AppState, _| s.music_start_rename_folder(uri.clone(), title.clone()),
            ),
        ));
    }
    if let Some(link) = svc.share_url(&card.uri, card.url.as_deref()) {
        let copied = card.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-lib-act-link", "Copy link").on_select(
                move |s: &mut AppState, tx| {
                    tx.copy(link.clone());
                    say_on_item(s, copied.clone(), "Copied");
                },
            ),
        ));
    }
    if card.kind == "playlist" || is_folder {
        let mut move_items = Vec::new();
        for other in &s.media.music_library {
            if other.kind == "folder" && other.uri != card.uri {
                let u = card.uri.clone();
                let target = other.uri.clone();
                move_items.push(MenuEntry::item(
                    MenuItem::new(format!("music-lib-mv-{}", other.uri), other.title.clone())
                        .on_select(move |s: &mut AppState, _| {
                            s.music_run_library_action(
                                "moveToFolder",
                                json!({ "uri": u, "context": target }),
                            );
                        }),
                ));
            }
        }
        if in_folder {
            let u = card.uri.clone();
            let parent = s
                .media
                .music_folder_ref
                .as_ref()
                .map(|f| f.parent.clone())
                .filter(|p| !p.is_empty());
            move_items.push(MenuEntry::item(
                MenuItem::new("music-lib-mv-out", "Out of this folder").on_select(
                    move |s: &mut AppState, _| {
                        let mut body = json!({ "uri": u });
                        if let Some(ref p) = parent {
                            body["context"] = json!(p);
                        }
                        s.music_run_library_action("moveToFolder", body);
                    },
                ),
            ));
        }
        if !move_items.is_empty() {
            entries.push(MenuEntry::Separator);
            entries.push(MenuEntry::Section("Move to folder".into()));
            entries.extend(move_items);
        }
    }
    if own || listed {
        entries.push(MenuEntry::Separator);
        let uri = card.uri.clone();
        let armed = s.media.music_delete_confirm_uri.as_deref() == Some(card.uri.as_str());
        let label = if armed {
            if is_folder {
                "Delete folder with its playlists?"
            } else if own {
                "Delete playlist?"
            } else {
                "Remove from library?"
            }
        } else if is_folder {
            "Delete folder"
        } else if own {
            "Delete playlist"
        } else {
            "Remove from library"
        };
        entries.push(MenuEntry::item(
            MenuItem::new("music-lib-act-del", label)
                .danger()
                .on_select(move |s: &mut AppState, _| {
                    if !armed {
                        s.media.music_delete_confirm_uri = Some(uri.clone());
                        return;
                    }
                    s.media.music_delete_confirm_uri = None;
                    if is_folder {
                        s.music_run_library_action("deleteFolder", json!({ "uri": uri }));
                    } else {
                        s.music_run_library_action("like", json!({ "uri": uri, "on": false }));
                    }
                }),
        ));
    }
    entries
}

fn build_page_more_entries(s: &AppState) -> Vec<MenuEntry<AppState>> {
    let svc = s.media.music_service;
    let Some(ref data) = s.media.music_page_data else {
        return Vec::new();
    };
    let Some(ref hdr) = data.header else {
        return Vec::new();
    };
    let page_kind = match &s.media.music_nav {
        MusicNav::Collection { kind, .. } => kind.as_str(),
        _ => "",
    };
    let own = page_kind == "playlist"
        && hdr.owned.or(hdr.editable).unwrap_or(false)
        && svc.has_playlists();
    let lists = matches!(page_kind, "album" | "playlist" | "show");
    let mix = svc.has_mix() && (hdr.radio.unwrap_or(false) || page_kind == "artist");
    let mut entries = Vec::new();

    if mix {
        let u1 = hdr.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-page-shuffle", "Shuffle play").on_select(
                move |s: &mut AppState, _| s.music_act_simple("shufflePlay", json!({ "uri": u1 })),
            ),
        ));
        let u2 = hdr.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-page-mix", "Start mix").on_select(move |s: &mut AppState, _| {
                s.music_act_simple("radio", json!({ "uri": u2 }))
            }),
        ));
    }
    if lists && svc.has_queue_lists() && svc.has_play_next() {
        let u = hdr.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-page-next", "Play next").on_select(move |s: &mut AppState, _| {
                s.music_act_simple("playNext", json!({ "uri": u }))
            }),
        ));
    }
    if lists && svc.has_queue_lists() && svc.has_enqueue() {
        let u = hdr.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-page-queue", "Add to queue").on_select(
                move |s: &mut AppState, _| s.music_act_simple("enqueue", json!({ "uri": u })),
            ),
        ));
    }
    if own {
        let u = hdr.uri.clone();
        let t = hdr.title.clone();
        let d = hdr.description.clone().unwrap_or_default();
        let p = hdr.privacy.clone();
        let img = hdr.image.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-page-edit", "Edit details").on_select(
                move |s: &mut AppState, _| {
                    s.music_open_edit_playlist_sheet(
                        u.clone(),
                        t.clone(),
                        d.clone(),
                        p.clone(),
                        img.clone(),
                    );
                },
            ),
        ));
        if let Some(pub_now) = hdr.public {
            let u = hdr.uri.clone();
            entries.push(MenuEntry::item(
                MenuItem::new(
                    "music-page-privacy",
                    if pub_now {
                        "Make private"
                    } else {
                        "Make public"
                    },
                )
                .on_select(move |s: &mut AppState, _| {
                    s.music_act_simple("privacy", json!({ "uri": u, "on": !pub_now }));
                }),
            ));
        }
        if let Some(collab) = hdr.collaborative {
            let u = hdr.uri.clone();
            entries.push(MenuEntry::item(
                MenuItem::new(
                    "music-page-collab",
                    if collab {
                        "Stop letting others add songs"
                    } else {
                        "Let others add songs"
                    },
                )
                .on_select(move |s: &mut AppState, _| {
                    s.music_act_simple("collaborative", json!({ "uri": u, "on": !collab }));
                }),
            ));
        }
    }
    if let Some(ref dl) = hdr.downloaded
        && (dl.is_boolean() || dl.as_str() == Some("downloading"))
    {
        let is_dl = dl.as_bool() == Some(true) || dl.as_str() == Some("downloading");
        let u = hdr.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new(
                "music-page-download",
                if is_dl { "Remove download" } else { "Download" },
            )
            .on_select(move |s: &mut AppState, _| {
                s.music_act_simple("download", json!({ "uri": u, "on": !is_dl }));
            }),
        ));
    }
    if svc.has_song_radio() {
        let from_artist = if page_kind == "artist" {
            Some((hdr.uri.clone(), hdr.title.clone()))
        } else if page_kind == "album" {
            hdr.artists
                .iter()
                .find(|a| !a.uri.is_empty())
                .map(|a| (a.uri.clone(), a.name.clone()))
        } else {
            None
        };
        if let Some((a_uri, a_name)) = from_artist {
            entries.push(MenuEntry::item(
                MenuItem::new("music-page-radio", "Go to artist radio").on_select(
                    move |s: &mut AppState, _| {
                        s.music_open_radio(&a_uri, format!("{a_name} radio"));
                    },
                ),
            ));
        }
    }
    if let Some(link) = svc.share_url(&hdr.uri, hdr.url.as_deref()) {
        entries.push(MenuEntry::item(
            MenuItem::new("music-page-link", "Copy link").on_select(move |s: &mut AppState, tx| {
                tx.copy(link.clone());
                s.answers
                    .stage("music-page-more-btn", exo_kit::Answer::done("Copied"));
            }),
        ));
    }
    if own {
        entries.push(MenuEntry::Separator);
        let u = hdr.uri.clone();
        let armed = s.media.music_delete_confirm_uri.as_deref() == Some(hdr.uri.as_str());
        entries.push(MenuEntry::item(
            MenuItem::new(
                "music-page-delete",
                if armed {
                    "Delete playlist?"
                } else {
                    "Delete playlist"
                },
            )
            .danger()
            .on_select(move |s: &mut AppState, _| {
                if !armed {
                    s.media.music_delete_confirm_uri = Some(u.clone());
                    return;
                }
                s.media.music_delete_confirm_uri = None;
                s.music_act_simple("deletePlaylist", json!({ "uri": u }));
                s.music_playlist_deleted(&u);
            }),
        ));
    }
    entries
}

struct TrackMenuCtx<'a> {
    track: &'a PlayerTrack,
    index: usize,
    total: usize,
    playlist: Option<&'a str>,
    show_album: bool,
    liked_page: bool,
    can_move: bool,
    whole: bool,
}

fn build_track_menu_entries(s: &AppState, ctx: TrackMenuCtx<'_>) -> Vec<MenuEntry<AppState>> {
    let TrackMenuCtx {
        track,
        index,
        total,
        playlist,
        show_album,
        liked_page,
        can_move,
        whole,
    } = ctx;
    let svc = s.media.music_service;
    let is_ep = track.is_episode();
    let is_liked = s
        .media
        .music_track_likes
        .get(&track.uri)
        .copied()
        .or(track.liked)
        .unwrap_or(liked_page);
    let is_less = s
        .media
        .music_track_less
        .get(&track.uri)
        .copied()
        .or(track.disliked)
        .unwrap_or(false);
    let in_lib = s
        .media
        .music_track_in_lib
        .get(&track.uri)
        .copied()
        .or(track.in_library)
        .unwrap_or(false);

    let set_fb = say_on_item;

    let mut entries = Vec::new();
    if svc.has_mix() {
        let u = track.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-tr-mix", "Start mix").on_select(move |s: &mut AppState, _| {
                s.music_act_simple("radio", json!({ "uri": u }));
                set_fb(s, u.clone(), "Mix");
            }),
        ));
    }
    if svc.has_play_next() {
        let u = track.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-tr-next", "Play next").on_select(move |s: &mut AppState, _| {
                s.music_act_simple("playNext", json!({ "uri": u }));
                set_fb(s, u.clone(), "Plays next");
            }),
        ));
    }
    if svc.has_enqueue() {
        let u = track.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-tr-queue", "Add to queue").on_select(
                move |s: &mut AppState, _| {
                    s.music_act_simple("enqueue", json!({ "uri": u }));
                    set_fb(s, u.clone(), "Queued");
                },
            ),
        ));
    }
    {
        let u = track.uri.clone();
        let uid = track.uid.clone();
        let target_name = if is_ep && svc.has_shows() {
            "Episodes"
        } else {
            svc.liked_name()
        };
        let lbl = format!(
            "{} {target_name}",
            if is_liked { "Remove from" } else { "Save to" }
        );
        entries.push(MenuEntry::item(
            MenuItem::new("music-tr-like", lbl).on_select(move |s: &mut AppState, _| {
                toggle_track_like(s, &u, &uid, is_liked, liked_page);
            }),
        ));
    }
    if svc.has_suggest_less() {
        let u = track.uri.clone();
        let next = !is_less;
        entries.push(MenuEntry::item(
            MenuItem::new(
                "music-tr-less",
                if is_less {
                    "Undo suggest less"
                } else {
                    "Suggest less"
                },
            )
            .on_select(move |s: &mut AppState, _| {
                crate::media_state::set_track_override(
                    &mut s.media.music_track_less,
                    u.clone(),
                    next,
                );
                if next {
                    crate::media_state::set_track_override(
                        &mut s.media.music_track_likes,
                        u.clone(),
                        false,
                    );
                }
                s.media.music_revision = s.media.music_revision.wrapping_add(1);
                s.music_act_simple("suggestLess", json!({ "uri": u, "on": next }));
                set_fb(s, u.clone(), if next { "Noted" } else { "Undone" });
            }),
        ));
    }
    if svc.has_library() {
        let u = track.uri.clone();
        let uid = track.uid.clone();
        let next = !in_lib;
        entries.push(MenuEntry::item(
            MenuItem::new(
                "music-tr-lib",
                if in_lib {
                    "Remove from library"
                } else {
                    "Add to library"
                },
            )
            .on_select(move |s: &mut AppState, _| {
                crate::media_state::set_track_override(
                    &mut s.media.music_track_in_lib,
                    u.clone(),
                    next,
                );
                s.media.music_revision = s.media.music_revision.wrapping_add(1);
                s.music_act_simple("library", json!({ "uri": u, "on": next }));
                if !next && u.contains(":library-songs:") {
                    let key = if uid.is_empty() {
                        u.clone()
                    } else {
                        uid.clone()
                    };
                    s.media.music_page_removed.push(key.clone());
                    s.media.music_songs_removed.push(key);
                } else {
                    set_fb(s, u.clone(), if next { "Added" } else { "Removed" });
                }
            }),
        ));
    }
    if svc.has_station() {
        let u = track.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-tr-station", "Create station").on_select(
                move |s: &mut AppState, _| {
                    s.music_act_simple("station", json!({ "uri": u }));
                    set_fb(s, u.clone(), "Station");
                },
            ),
        ));
    }
    if is_ep && let Some(played_now) = track.played {
        let u = track.uri.clone();
        let next = !played_now;
        entries.push(MenuEntry::item(
            MenuItem::new(
                "music-tr-played",
                if played_now {
                    "Mark as unplayed"
                } else {
                    "Mark as played"
                },
            )
            .on_select(move |s: &mut AppState, _| {
                s.music_act_simple("played", json!({ "uri": u, "on": next }));
                set_fb(s, u.clone(), if next { "Played" } else { "Unplayed" });
            }),
        ));
    }
    if let Some(pl) = playlist
        && !track.uid.is_empty()
    {
        let pl_owned = pl.to_string();
        let u = track.uri.clone();
        let uid = track.uid.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-tr-remove", "Remove from this playlist").on_select(
                move |s: &mut AppState, _| {
                    s.music_act_simple(
                        "removeFromPlaylist",
                        json!({ "uri": u, "context": pl_owned, "uid": uid }),
                    );
                    s.media.music_page_removed.push(uid.clone());
                    s.media.music_revision = s.media.music_revision.wrapping_add(1);
                },
            ),
        ));
        if can_move && index > 0 {
            let pl_u = pl.to_string();
            let u_fb = track.uri.clone();
            entries.push(MenuEntry::item(
                MenuItem::new("music-tr-up", "Move up").on_select(move |s: &mut AppState, _| {
                    s.music_move_playlist_track(&pl_u, index, -1);
                    set_fb(s, u_fb.clone(), "Moved");
                }),
            ));
        }
        let max_down = if whole {
            total.saturating_sub(1)
        } else {
            total.saturating_sub(2)
        };
        if can_move && index < max_down {
            let pl_d = pl.to_string();
            let u_fb = track.uri.clone();
            entries.push(MenuEntry::item(
                MenuItem::new("music-tr-down", "Move down").on_select(
                    move |s: &mut AppState, _| {
                        s.music_move_playlist_track(&pl_d, index, 1);
                        set_fb(s, u_fb.clone(), "Moved");
                    },
                ),
            ));
        }
    }

    if !is_ep && svc.has_song_radio() {
        let u = track.uri.clone();
        let t = track.title.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-tr-radio", "Go to song radio").on_select(
                move |s: &mut AppState, tx| {
                    crate::music::close_music_immersion(s, tx);
                    s.music_open_radio(&u, format!("{t} radio"));
                },
            ),
        ));
    }
    if let Some(artist) = track.artists.first()
        && !artist.uri.is_empty()
    {
        let u = artist.uri.clone();
        let n = artist.name.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-tr-artist", "Go to artist").on_select(
                move |s: &mut AppState, tx| {
                    crate::music::close_music_immersion(s, tx);
                    s.music_open_nav(MusicNav::Collection {
                        uri: u.clone(),
                        kind: "artist".into(),
                        title: n.clone(),
                        edit: false,
                    });
                },
            ),
        ));
    }
    if show_album && let Some(ref album) = track.album {
        let u = album.uri.clone();
        let n = album.name.clone();
        entries.push(MenuEntry::item(
            MenuItem::new("music-tr-album", "Go to album").on_select(
                move |s: &mut AppState, tx| {
                    crate::music::close_music_immersion(s, tx);
                    s.music_open_nav(MusicNav::Collection {
                        uri: u.clone(),
                        kind: "album".into(),
                        title: n.clone(),
                        edit: false,
                    });
                },
            ),
        ));
    }
    if let Some(link) = svc.share_url(&track.uri, track.url.as_deref()) {
        let u = track.uri.clone();
        entries.push(MenuEntry::item(
            MenuItem::new(
                "music-tr-link",
                if is_ep {
                    "Copy episode link"
                } else {
                    "Copy song link"
                },
            )
            .on_select(move |s: &mut AppState, tx| {
                tx.copy(link.clone());
                set_fb(s, u.clone(), "Copied");
            }),
        ));
    }

    if svc.has_add_to_playlist() {
        let mut sub_entries = Vec::new();
        if svc.has_playlists() {
            let t_uri = track.uri.clone();
            sub_entries.push(MenuEntry::item(
                MenuItem::new("music-tr-new-pl", "New playlist").on_select(
                    move |s: &mut AppState, tx| {
                        crate::music::close_music_immersion(s, tx);
                        s.music_start_new_playlist(Some(t_uri.clone()));
                    },
                ),
            ));
        }
        for pl_card in &s.media.music_user_playlists {
            if Some(pl_card.uri.as_str()) == playlist {
                continue;
            }
            let t_uri = track.uri.clone();
            let p_uri = pl_card.uri.clone();
            sub_entries.push(MenuEntry::item(
                MenuItem::new(
                    format!("music-tr-add-{}", pl_card.uri),
                    pl_card.title.clone(),
                )
                .on_select(move |s: &mut AppState, _| {
                    s.music_act_simple("addToPlaylist", json!({ "uri": t_uri, "context": p_uri }));
                    set_fb(s, t_uri.clone(), "Added");
                }),
            ));
        }
        if !sub_entries.is_empty() {
            entries.push(MenuEntry::Separator);
            entries.push(MenuEntry::item(
                MenuItem::new("music-tr-add-pl", "Add to playlist").submenu(sub_entries),
            ));
        }
    }

    entries
}
