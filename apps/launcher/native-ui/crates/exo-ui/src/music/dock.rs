use super::transport::{
    TransportBtn, VOLUME_W, device_label, page_shows_playing_art, playing_place, transport_button,
    volume_key,
};
use super::*;

const DOCK_DETAIL_MIN_W: f32 = 40.0;

pub(super) fn tab_nav(title: &str) -> MusicNav {
    MusicNav::Browse {
        uri: None,
        title: Some(title.into()),
    }
}

pub(crate) fn dock_tab_items(s: &AppState) -> Vec<(&'static str, &'static str)> {
    let active = dock_tab_selected(s);
    let mut items = Vec::with_capacity(7);
    items.push(("home", "Home"));
    // A duplicate tab disappears once the user leaves it; while they are still on it the tab
    // stays, so a late host verdict cannot make the dock flicker under their pointer.
    if active == "new" || !s.media.music_new_is_duplicate() {
        items.push(("new", "New"));
    }
    if s.media.music_service == MusicService::Apple
        && (active == "radio" || !s.media.music_radio_is_duplicate())
    {
        items.push(("radio", "Radio"));
    }
    items.push(("playlists", "Playlists"));
    items.push(("albums", "Albums"));
    items.push(("artists", "Artists"));
    items.push(("songs", songs_label(s)));
    items
}

pub(crate) fn dock_tab_selected(s: &AppState) -> &'static str {
    match &s.media.music_nav {
        MusicNav::Home => "home",
        MusicNav::Songs => "songs",
        MusicNav::Library => {
            let cur = s.media.music_library_filter.as_str();
            if cur.is_empty()
                || cur.eq_ignore_ascii_case("playlists")
                || core_filter(s, "playlists").as_deref() == Some(cur)
            {
                "playlists"
            } else if cur.eq_ignore_ascii_case("albums")
                || core_filter(s, "albums").as_deref() == Some(cur)
            {
                "albums"
            } else if cur.eq_ignore_ascii_case("artists")
                || core_filter(s, "artists").as_deref() == Some(cur)
            {
                "artists"
            } else {
                ""
            }
        }
        MusicNav::Browse {
            uri: None,
            title: Some(t),
        } if t == "New" => "new",
        MusicNav::Browse {
            uri: None,
            title: Some(t),
        } if t == "Radio" => "radio",
        _ => "",
    }
}

pub(crate) fn activate_dock_tab(s: &mut AppState, value: &str) {
    match value {
        "home" => s.music_open_nav(MusicNav::Home),
        "new" => s.music_open_nav(tab_nav("New")),
        "radio" => s.music_open_nav(tab_nav("Radio")),
        "songs" => s.music_open_nav(MusicNav::Songs),
        "playlists" | "albums" | "artists" => {
            let filter = core_filter(s, value).unwrap_or_else(|| value.to_string());
            s.music_show_library(Some(filter));
        }
        _ => {}
    }
}

fn dock_tab_label_w(label: &str, pad: f32) -> f32 {
    rune::text::advance(label, type_control()).ceil() + pad * 2.0
}

fn dock_tabs_budget(width: f32, dock_gap: f32) -> f32 {
    let min_search = if width < DOCK_COMPACT_BELOW {
        110.0
    } else {
        DOCK_SEARCH_MIN_W
    };
    let min_player = if width < DOCK_COMPACT_BELOW {
        160.0
    } else if width < 1120.0 {
        240.0
    } else {
        360.0
    };
    (width - min_player - min_search - dock_gap * 2.0).max(120.0)
}

pub(crate) type DockTabItem = (&'static str, &'static str);
pub(crate) type DockTabsPartition = (Vec<DockTabItem>, Vec<DockTabItem>, f32);

pub(crate) fn dock_tabs_partition(s: &AppState, pad: f32, budget: f32) -> DockTabsPartition {
    let all = dock_tab_items(s);
    let widths: Vec<f32> = all
        .iter()
        .map(|(_, label)| dock_tab_label_w(label, pad))
        .collect();
    let total_inner: f32 =
        widths.iter().sum::<f32>() + SPACE_2 * all.len().saturating_sub(1) as f32;
    let total_w = total_inner + DOCK_PAD * 2.0;
    if total_w <= budget || all.len() <= 1 {
        return (all, Vec::new(), total_w);
    }

    let more_w = dock_tab_label_w("More", pad);
    let inner_budget = (budget - DOCK_PAD * 2.0 - more_w - SPACE_2).max(40.0);
    let mut visible: Vec<(DockTabItem, f32)> = Vec::with_capacity(all.len());
    let mut overflow: Vec<(DockTabItem, f32)> = Vec::new();
    let mut used = 0.0_f32;
    for (item, w) in all.into_iter().zip(widths) {
        let add = if visible.is_empty() { w } else { SPACE_2 + w };
        if visible.is_empty() || used + add <= inner_budget {
            used += add;
            visible.push((item, w));
        } else {
            overflow.push((item, w));
        }
    }

    let selected = dock_tab_selected(s);
    if !selected.is_empty()
        && let Some(pos) = overflow.iter().position(|((v, _), _)| *v == selected)
    {
        let (chosen, chosen_w) = overflow.remove(pos);
        while visible.len() > 1 && used + SPACE_2 + chosen_w > inner_budget {
            let (displaced, displaced_w) = visible.pop().expect("visible has > 1");
            used -= displaced_w + SPACE_2;
            overflow.insert(0, (displaced, displaced_w));
        }
        if visible.len() == 1 && visible[0].1 + SPACE_2 + chosen_w > inner_budget {
            let (displaced, displaced_w) = visible.pop().expect("visible has 1");
            used = 0.0;
            overflow.insert(0, (displaced, displaced_w));
        }
        used += if visible.is_empty() {
            chosen_w
        } else {
            SPACE_2 + chosen_w
        };
        visible.push((chosen, chosen_w));
    }

    let final_inner = used + SPACE_2 + more_w;
    (
        visible.into_iter().map(|(item, _)| item).collect(),
        overflow.into_iter().map(|(item, _)| item).collect(),
        final_inner + DOCK_PAD * 2.0,
    )
}

pub(crate) fn dock_overflow_tabs(s: &AppState) -> Vec<(&'static str, &'static str)> {
    let f = Frame::of(s, 1.0, Ground::Void);
    let (_, width) = dock_span_in(f.main_w(), f.gutter);
    let dock_gap = if width < DOCK_COMPACT_BELOW {
        CONTROL_GAP
    } else {
        DOCK_GAP
    };
    let pad = dock_tab_pad(width);
    let budget = dock_tabs_budget(width, dock_gap);
    dock_tabs_partition(s, pad, budget).1
}

fn dock_tabs(
    s: &AppState,
    pad: f32,
    visible: &[(&'static str, &'static str)],
    has_more: bool,
) -> El {
    let selected = dock_tab_selected(s);
    let more_open = matches!(s.media.music_menu, Some(MusicMenu::DockSectionsMore));
    let mut h = DefaultHasher::new();
    selected.hash(&mut h);
    visible.hash(&mut h);
    has_more.hash(&mut h);
    more_open.hash(&mut h);
    pad.to_bits().hash(&mut h);
    scaled(1.0).to_bits().hash(&mut h);
    rune::memo("music-tab", h.finish(), || {
        let mut tabs = PillTabs::new(
            "music-tab",
            "Music sections",
            selected,
            |s: &mut AppState, value, _| activate_dock_tab(s, value),
        )
        .height(DOCK_H - DOCK_PAD * 2.0)
        .pad_x(pad)
        .gap(SPACE_2);
        for &(value, label) in visible {
            tabs = tabs.tab(value, label);
        }
        let bar = tabs.build();
        if !has_more {
            return bar;
        }
        let more_btn = Btn::plain("music-tab-more", "More")
            .aria_label("More music sections")
            .ground(Ground::Glass)
            .pad_x(pad)
            .expanded(more_open)
            .on_press(|s: &mut AppState| {
                s.media.music_menu = match s.media.music_menu {
                    Some(MusicMenu::DockSectionsMore) => None,
                    _ => Some(MusicMenu::DockSectionsMore),
                };
            })
            .h(DOCK_H - DOCK_PAD * 2.0);
        row().gap(SPACE_2).center_y().child(bar).child(more_btn)
    })
}

pub(crate) fn dock_span_in(avail_w: f32, gutter: f32) -> (f32, f32) {
    let avail = if avail_w.is_finite() {
        avail_w.max(0.0)
    } else {
        0.0
    };
    let side = gutter
        .min(((avail - 320.0) * 0.5).max(SPACE_16))
        .max(SPACE_16)
        .min((avail * 0.5).floor());
    let max_span = (avail - side * 2.0).max(0.0);
    let width = max_span.min(DOCK_MAX_W);
    let left = ((avail - width) * 0.5).floor().max(0.0);
    (left, width)
}

#[cfg(test)]
pub(crate) fn dock_span(vw: f32) -> (f32, f32) {
    dock_span_in(vw, room_gutter(vw))
}

fn dock_tab_pad(width: f32) -> f32 {
    if width < 1120.0 { SPACE_12 } else { SPACE_16 }
}

pub(super) fn dock_search_w(width: f32, tabs_w: f32, dock_gap: f32) -> f32 {
    let floor_w = if width < DOCK_COMPACT_BELOW {
        110.0
    } else {
        DOCK_SEARCH_FLOOR_W
    };
    let min_player = if width < DOCK_COMPACT_BELOW {
        160.0
    } else {
        DOCK_PLAYER_TARGET_W.min(width * 0.35)
    };
    let wanted = (width * 0.24).clamp(DOCK_SEARCH_MIN_W, DOCK_SEARCH_W);
    let spare = width - tabs_w - dock_gap * 2.0 - min_player;
    let max_room = (width - tabs_w - dock_gap * 2.0 - DOCK_H).max(0.0);
    wanted
        .min(spare.max(floor_w))
        .min(width * 0.38)
        .min(max_room)
        .floor()
}

fn dock_more(s: &AppState) -> El {
    let more_active = s.media.music_panel.is_some();
    let more_open = matches!(s.media.music_menu, Some(MusicMenu::MorePanels));
    let mut more = IconBtn::plain("music-more", "More", icon_more_horiz(20.0, FG))
        .ground(Ground::Glass)
        .expanded(more_open);
    if more_active {
        more = more.checked(true);
    }
    more.on_press(|s: &mut AppState| {
        s.media.music_menu = match s.media.music_menu {
            Some(MusicMenu::MorePanels) => None,
            _ => Some(MusicMenu::MorePanels),
        };
    })
}

fn dock_player(s: &AppState, f: Frame, player_w: f32) -> El {
    let inline = player_w >= DOCK_LYRICS_FROM + TRANSPORT_BTN + SPACE_2 + SPACE_4 + VOLUME_W;
    let width =
        (player_w - TRANSPORT_BTN - SPACE_2 - if inline { SPACE_4 + VOLUME_W } else { 0.0 })
            .max(0.0);
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let queued_title = s
        .media
        .music_player_title
        .as_deref()
        .filter(|t| !t.trim().is_empty());
    let has_track = pb.is_some() || queued_title.is_some();
    let playing = pb.is_some_and(|p| p.is_playing());
    let play_pending = s.media.music_play_pending.is_some();
    let title = pb
        .map(|p| p.title.as_str())
        .or(queued_title)
        .unwrap_or("Nothing playing");
    let queued_artist = if pb.is_none() && queued_title.is_some() {
        s.media
            .music_player_artists
            .iter()
            .map(|a| a.name.as_str())
            .filter(|n| !n.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        String::new()
    };
    let artist = pb
        .map(|p| p.artist.as_str())
        .unwrap_or(queued_artist.as_str());
    let show_art = !page_shows_playing_art(s) && width >= DOCK_ART + TRANSPORT_BTN * 2.0 + 30.0;
    let playback_art = show_art.then(|| s.current_playback_art(f.scale)).flatten();
    let ground = dock_ground(s);
    let can_play_now = has_track || s.music_fallback_play_target().is_some();
    let place = playing_place(s);
    let mut h = DefaultHasher::new();
    player_w.to_bits().hash(&mut h);
    volume_key(s).hash(&mut h);
    f.scale.to_bits().hash(&mut h);
    scaled(1.0).to_bits().hash(&mut h);
    std::mem::discriminant(&ground).hash(&mut h);
    std::mem::discriminant(&s.media.music_service).hash(&mut h);
    has_track.hash(&mut h);
    playing.hash(&mut h);
    play_pending.hash(&mut h);
    can_play_now.hash(&mut h);
    title.hash(&mut h);
    artist.hash(&mut h);
    s.media.music_track_uri.hash(&mut h);
    s.media
        .music_bar_failed
        .as_ref()
        .map(|(e, _)| e.as_str())
        .hash(&mut h);
    s.media.music_elsewhere_device_id.hash(&mut h);
    if s.media.music_elsewhere_device_id.is_some() {
        device_label(s).hash(&mut h);
    }
    place.hash(&mut h);
    show_art.hash(&mut h);
    s.media.current_art_key.hash(&mut h);
    pb.and_then(|p| p.artwork_url.as_deref()).hash(&mut h);
    playback_art
        .as_ref()
        .map(|i| (i.is_ready(), i.error().is_some()))
        .hash(&mut h);
    s.media.music_panel.is_some().hash(&mut h);
    matches!(s.media.music_menu, Some(MusicMenu::MorePanels)).hash(&mut h);
    rune::memo("music-transport-bar", h.finish(), || {
        let _scope = GroundScope::enter(Ground::Glass);
        let bar = dock_player_build(s, width, pb, playback_art, show_art, place)
            .child(VolumePlace::Dock.controls(s, inline.then_some(VOLUME_W)));
        if exo_kit::glass::liquid() && ground != Ground::Void {
            exo_kit::glass::rounded_surface(bar.radius(RADIUS_PILL), false)
        } else {
            glass(bar, ground)
        }
    })
}

fn dock_player_build(
    s: &AppState,
    width: f32,
    pb: Option<&exo_rpc::MusicPlayback>,
    playback_art: Option<rune::Image>,
    show_art: bool,
    place: Option<(usize, usize)>,
) -> El {
    let ground = Ground::Glass;
    let queued_title = s
        .media
        .music_player_title
        .as_deref()
        .filter(|t| !t.trim().is_empty());
    let has_track = pb.is_some() || queued_title.is_some();
    let playing = pb.is_some_and(|p| p.is_playing());
    let play_pending = s.media.music_play_pending.is_some();
    let title = pb
        .map(|p| p.title.as_str())
        .or(queued_title)
        .unwrap_or("Nothing playing");
    let queued_artist = if pb.is_none() && queued_title.is_some() {
        s.media
            .music_player_artists
            .iter()
            .map(|a| a.name.as_str())
            .filter(|n| !n.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        String::new()
    };
    let artist = pb
        .map(|p| p.artist.as_str())
        .unwrap_or(queued_artist.as_str());

    let detail = if let Some((ref err, _)) = s.media.music_bar_failed {
        Some((err.clone(), bad()))
    } else if play_pending {
        Some(("Starting playback…".to_string(), ground.detail_ink()))
    } else if s.media.music_elsewhere_device_id.is_some() {
        Some((format!("Playing on {}", device_label(s)), FG))
    } else {
        let words = match (artist.is_empty(), place) {
            (false, Some((at, total))) => format!("{artist} · track {at} of {total}"),
            (false, None) => artist.to_string(),
            (true, Some((at, total))) => format!("track {at} of {total}"),
            (true, None) => String::new(),
        };
        (!words.is_empty()).then_some((words, ground.detail_ink()))
    };

    let words_on = width >= DOCK_WORDS_FROM;
    let track_key = if !s.media.music_track_uri.is_empty() {
        s.media.music_track_uri.as_str()
    } else {
        title
    };

    let mut left = row()
        .key("music-bar-now")
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .h_full()
        .gap(SPACE_12)
        .center_y();
    if has_track {
        left = left
            .hit()
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut AppState, tx: &mut Tx| open_music_immersion(s, tx, "music-bar-art"));
    }
    if show_art {
        let mut art = hero_flight(
            el().key("music-bar-art")
                .size(DOCK_ART, DOCK_ART)
                .radius(RADIUS_SMALL_ART)
                .child(render_art_image(
                    playback_art,
                    Some(DOCK_ART),
                    RADIUS_SMALL_ART,
                    false,
                )),
            format!("music-now-playing-art-{track_key}"),
        );
        if has_track {
            let name = format!("{title}, open the player");
            art = focus_rings(
                art.role("button")
                    .label(name.clone())
                    .focusable(true)
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .help(tip(s, &name, Shortcut::Immersive))
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        open_music_immersion(s, tx, "music-bar-art")
                    }),
                RADIUS_SMALL_ART,
            );
        }
        left = left.child(art);
    }
    let has_fs = has_track && width >= DOCK_FULLSCREEN_FROM;
    let has_lyrics =
        has_track && width >= DOCK_LYRICS_FROM && s.media.music_elsewhere_device_id.is_none();
    if words_on {
        let has_more = width >= DOCK_MORE_FROM;
        let has_elsewhere = s.media.music_elsewhere_device_id.is_some();
        let extra_btns = [has_more, has_fs, has_lyrics]
            .into_iter()
            .filter(|visible| *visible)
            .count() as f32;
        let fixed_w = SPACE_12 * 2.0
            + TRANSPORT_BTN * (2.0 + extra_btns)
            + SPACE_2 * (2.0 + extra_btns + if has_elsewhere { 1.0 } else { 0.0 })
            + if has_elsewhere { 92.0 } else { 0.0 }
            + if show_art { DOCK_ART + SPACE_12 } else { 0.0 };
        let text_w = (width - fixed_w).max(0.0);
        let title_font = type_control();
        let title_w =
            (rune::text::measure(title, &[], title_font, None).0.ceil() + 1.0).min(text_w);
        let detail_w = text_w - title_w - MINI_TEXT_GAP;
        let show_detail = detail.is_some() && detail_w >= DOCK_DETAIL_MIN_W;
        let title_el = if show_detail {
            text(title.to_string())
                .key("music-bar-title")
                .font(title_font)
                .color(FG)
                .w(title_w)
                .truncate()
        } else {
            text(title.to_string())
                .key("music-bar-title")
                .font(title_font)
                .color(FG)
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .truncate()
        };
        left = left.child(
            row()
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .gap(MINI_TEXT_GAP)
                .center_y()
                .child(title_el)
                .children(show_detail.then(|| {
                    let (line, ink) = detail.expect("checked detail");
                    text(line)
                        .key("music-bar-detail")
                        .font(type_body())
                        .color(ink)
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .truncate()
                })),
        );
    }

    let idle = (!has_track).then_some("Nothing playing");
    let can_play_now = has_track || s.music_fallback_play_target().is_some();
    let play_label = if play_pending {
        "Starting playback…"
    } else if playing {
        "Pause music"
    } else if can_play_now {
        "Play music"
    } else {
        "Nothing to play"
    };
    let toggle_icon = if playing {
        icon_pause_filled(20.0, FG)
    } else {
        icon_play(20.0, FG)
    };
    let toggle = IconBtn::plain("music-toggle", play_label, toggle_icon)
        .icon_size(20.0)
        .answer(s.answers.get("music-toggle"))
        .ground(ground)
        .busy(play_pending)
        .disabled(!can_play_now)
        .on_press(|s: &mut AppState| s.music_transport_toggle());
    let toggle = if s.answers.get("music-toggle").is_some() {
        toggle
    } else if can_play_now {
        toggle.help(tip(s, play_label, Shortcut::Play))
    } else {
        toggle.help("Nothing to play. Choose something first")
    };
    let next = transport_button(
        TransportBtn {
            key: "music-next".into(),
            name: "Next",
            help: tip(s, "Next", Shortcut::Next),
            icons: (
                icon_skip_forward_filled(20.0, FG),
                icon_skip_forward_filled(20.0, FG),
            ),
            reason: idle,
            checked: None,
            ground,
        },
        |s: &mut AppState| s.music_control("next"),
    );

    let mut bar = row()
        .key("music-transport-bar")
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .h(DOCK_H)
        .pl(SPACE_12)
        .pr(SPACE_12)
        .gap(SPACE_2)
        .center_y()
        .hit()
        .cursor(Cursor::Default)
        .child(left);

    if let Some(ref device) = s.media.music_elsewhere_device_id {
        let id = device.clone();
        bar = bar.child(
            Btn::plain("music-play-here", "Play here")
                .compact()
                .ground(ground)
                .on_press(move |s: &mut AppState| s.music_transfer_device(&id)),
        );
    }
    bar = bar.child(toggle).child(next);
    if has_lyrics {
        bar = bar.child(
            IconBtn::plain(
                "music-dock-lyrics",
                "Open lyrics",
                exo_kit::icon_lyrics(20.0, FG),
            )
            .ground(ground)
            .on_press_tx(|s: &mut AppState, tx| {
                open_music_immersion(s, tx, "music-dock-lyrics");
            })
            .help("Open lyrics"),
        );
    }
    if has_fs {
        let fs_btn = IconBtn::plain(
            "music-dock-fullscreen",
            "Fullscreen player",
            icon_fullscreen(20.0, FG),
        )
        .ground(ground)
        .on_press_tx(|s: &mut AppState, tx| {
            enter_music_fullscreen(s, tx, "music-dock-fullscreen");
        })
        .help(tip(s, "Fullscreen player", Shortcut::Fullscreen));
        bar = bar.child(fs_btn);
    }
    if width >= DOCK_MORE_FROM {
        bar = bar.child(dock_more(s));
    }
    bar
}

pub(super) fn music_dock(s: &AppState, f: Frame) -> El {
    let _scope = GroundScope::enter(Ground::Glass);
    let (left, width) = dock_span_in(f.main_w(), f.gutter);
    let dock_gap = if width < DOCK_COMPACT_BELOW {
        CONTROL_GAP
    } else {
        DOCK_GAP
    };
    let pad = dock_tab_pad(width);
    let budget = dock_tabs_budget(width, dock_gap);
    let (visible_tabs, overflow_tabs, tabs_w) = dock_tabs_partition(s, pad, budget);
    let search_w = dock_search_w(width, tabs_w, dock_gap);
    let player_w = (width - tabs_w - search_w - dock_gap * 2.0).max(0.0);
    let dock_ground = dock_ground(s);
    let dock = row()
        .key("music-transport")
        .pin(Some(left), None, None, Some(DOCK_BOTTOM))
        .w(width)
        .h(DOCK_H)
        .gap(dock_gap)
        .center_y()
        .hit()
        .cursor(Cursor::Default);
    let tabs = if exo_kit::glass::liquid() && dock_ground != Ground::Void {
        exo_kit::glass::rounded_surface(
            row()
                .key("music-dock-tabs")
                .h(DOCK_H)
                .center_y()
                .radius(RADIUS_PILL),
            false,
        )
    } else {
        bar_capsule_sized("music-dock-tabs", DOCK_H, dock_ground)
    };
    let dock = dock
        .child(
            tabs.px(DOCK_PAD)
                .gap(0.0)
                .hit()
                .cursor(Cursor::Default)
                .child(dock_tabs(s, pad, &visible_tabs, !overflow_tabs.is_empty())),
        )
        .child(dock_player(s, f, player_w))
        .child(search_box(s, search_w));
    apply_sheet_motion(dock)
}
