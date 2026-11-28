use crate::media_state::{
    MUSIC_BAR_SEEK_W, MusicMenu, MusicNav, MusicPanel, MusicRoomState, MusicService,
    format_time_clock,
};
use crate::music_pages::{
    browse_page, discography_page, error_view, list_page, music_wait_room, playlist_sheet_overlay,
    room_state_replaces_chrome, search_page, sign_in_view, songs_page, wait_view,
};
use crate::music_sound::{lyrics_view, music_menus_overlay, side_panel, song_artists_row};
use crate::state::{AppState, Room};
use exo_kit::{
    BG, Btn, DISABLED_ALPHA, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, GAP,
    GLASS_CONTAINER_SPACING, IconBtn, PRESS_SCALE, PRIMARY_FG, RADIUS_CARD, RADIUS_PANEL,
    RADIUS_PILL, RADIUS_SHEET, RADIUS_SMALL, ROW_PRESS_SCALE, SEARCH_FIELD_H, SLIDER_HIT,
    SLIDER_THUMB, SLIDER_TRACK, SPRING_BASE, SPRING_FLIGHT, SPRING_QUICK, SPRING_SMOOTH,
    SelectTrigger, TITLEBAR_HEIGHT, TRANSPARENT, apply_glass, art_surface_fill, bad, card_border,
    fg_faint, fg_muted, float_line, focus_ring_color, glass_capsule, good, hover_fill, icon_back,
    icon_chevron_left, icon_compass, icon_disc, icon_folder, icon_four_point_sparkle, icon_home,
    icon_list_music, icon_maximize, icon_more_horiz, icon_music, icon_pause, icon_pin, icon_play,
    icon_plus, icon_queue, icon_radio, icon_repeat, icon_shuffle, icon_skip_back,
    icon_skip_forward, icon_video, icon_volume, icon_volume_low, icon_volume_off, pressed_fill,
    scrim_fill, search_field, section_head, select_trigger, selected_fill, slider_drag_fraction,
    slider_track, surface_card, text_field, track_fill, type_body, type_control, type_page,
    type_small, type_title,
};
use exo_rpc::{PlayerCard, PlayerLink, PlayerSection};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, Live, Phase, ScrollSpec, SpringPair, SurfaceFit,
    Transition, Tx, col, edit_access, el, oklch, row, text, text_input,
};
use std::borrow::Cow;

const SIDEBAR_W: f32 = 272.0;
const TRANSPORT_BAR_CLEARANCE: f32 = 116.0;
const MINI_SEEK_HIT: f32 = SLIDER_THUMB;

pub(crate) fn glass_secondary() -> Color {
    FG.alpha(0.84)
}

pub(crate) fn open_music_immersion(s: &mut AppState, tx: &mut Tx, return_key: &str) {
    if !s.media.music_immersion {
        s.media.music_immersion = true;
        s.media.music_immersion_return_focus = Some(return_key.to_string());
        s.media.music_lyrics_scrolled_idx = None;
        s.media.sync_live_music_progress();
        if !s.media.music_track_uri.is_empty() {
            let uri = s.media.music_track_uri.clone();
            s.load_music_lyrics(&uri);
        }
        tx.focus("music-immersion-close", false);
    }
}

pub(crate) fn close_music_immersion(s: &mut AppState, tx: &mut Tx) {
    if s.media.music_immersion {
        s.media.music_immersion = false;
        s.media.music_lyrics_scrolled_idx = None;
        s.media.sync_live_music_progress();
        let target = s
            .media
            .music_immersion_return_focus
            .take()
            .unwrap_or_else(|| "music-immersion".to_string());
        tx.focus(target, false);
    }
}

pub(crate) fn primary_circle_play_btn(
    key: impl Into<String>,
    label: impl Into<String>,
    size: f32,
    playing: bool,
    disabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let icon = if playing {
        icon_pause(size * 0.45, PRIMARY_FG)
    } else {
        el().pl(1.5).child(icon_play(size * 0.45, PRIMARY_FG))
    };
    IconBtn::primary(key, label, icon)
        .size_px(size)
        .disabled(disabled)
        .on_press(on_press)
}

const ICON_REPEAT_ONE_SVG: rune::Icon = rune::Icon {
    name: "exo-repeat-one-130",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12V9C3 7.34315 4.34315 6 6 6H21M18 3L21 6L18 9M21 12V15C21 16.65685 19.65685 18 18 18H3M6 21L3 18L6 15M12 9.5V14.5M10.7 10.6L12 9.5"/></g>"#,
};

fn icon_repeat_one(size: f32, color: Color) -> El {
    rune::icon(&ICON_REPEAT_ONE_SVG, size).color(color)
}

const ICON_HEART_OUTLINE_SVG: rune::Icon = rune::Icon {
    name: "exo-heart-outline-130",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20.2C12 20.2 3.5 14.9 3.5 8.9C3.5 6.1 5.7 4 8.3 4C10 4 11.4 4.9 12 6.2C12.6 4.9 14 4 15.7 4C18.3 4 20.5 6.1 20.5 8.9C20.5 14.9 12 20.2 12 20.2Z"/></g>"#,
};

pub(crate) fn icon_heart(size: f32, color: Color, filled: bool) -> El {
    if filled {
        exo_kit::icon_heart(size, color)
    } else {
        rune::icon(&ICON_HEART_OUTLINE_SVG, size).color(color)
    }
}

const ICON_THUMBS_DOWN_OUTLINE_SVG: rune::Icon = rune::Icon {
    name: "exo-thumbs-down-outline-130",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><path d="M17 14V4H8.2C7.2 4 6.3 4.6 6 5.6L4.2 11.4C3.8 12.7 4.8 14 6.1 14H11L10.3 18.4C10.1 19.3 10.8 20.2 11.7 20.2C12.3 20.2 12.8 19.9 13.1 19.4L17 14ZM20 4V14"/></g>"#,
};

const ICON_THUMBS_DOWN_SOLID_SVG: rune::Icon = rune::Icon {
    name: "exo-thumbs-down-solid",
    view: 24.0,
    body: r#"<g fill="currentColor" stroke="none"><path d="M17 14V4H8.2C7.2 4 6.3 4.6 6 5.6L4.2 11.4C3.8 12.7 4.8 14 6.1 14H11L10.3 18.4C10.1 19.3 10.8 20.2 11.7 20.2C12.3 20.2 12.8 19.9 13.1 19.4L17 14Z"/><path d="M19.2 4C19.2 3.55 19.55 3.2 20 3.2C20.45 3.2 20.8 3.55 20.8 4V14C20.8 14.45 20.45 14.8 20 14.8C19.55 14.8 19.2 14.45 19.2 14V4Z"/></g>"#,
};

fn icon_thumbs_down(size: f32, color: Color, filled: bool) -> El {
    let glyph = if filled {
        &ICON_THUMBS_DOWN_SOLID_SVG
    } else {
        &ICON_THUMBS_DOWN_OUTLINE_SVG
    };
    rune::icon(glyph, size).color(color)
}

pub(crate) fn render_art(
    s: &AppState,
    url: &str,
    size: Option<f32>,
    radius: f32,
    is_liked: bool,
    scale: f32,
) -> El {
    let img = if url.is_empty() {
        None
    } else {
        s.remote_image_sized(url, size.unwrap_or(360.0), scale)
    };
    render_art_image(img, size, radius, is_liked)
}

pub(crate) fn render_art_image(
    img: Option<rune::Image>,
    size: Option<f32>,
    radius: f32,
    is_liked: bool,
) -> El {
    let mut box_el = el().radius(radius).clip_rounded(radius);
    if let Some(px) = size {
        box_el = box_el.size(px, px);
    } else {
        box_el = box_el.w_full().aspect_ratio(1.0);
    }
    if let Some(loaded) = img {
        box_el.pixels_fit(loaded.pixels(), SurfaceFit::Fill)
    } else if is_liked {
        box_el.fill(selected_fill()).center().child(icon_heart(
            size.map_or(28.0, |v| (v * 0.42).max(14.0)),
            FG,
            true,
        ))
    } else {
        box_el.fill(art_surface_fill()).center().child(icon_music(
            size.map_or(20.0, |v| (v * 0.36).clamp(14.0, 22.0)),
            fg_faint(),
        ))
    }
}

fn nav_row(key: &str, label: &str, icon: El, active: bool, target: MusicNav) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .checked(active)
        .focus_selected(active)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .w_full()
        .min_h(44.0)
        .px(8.0)
        .py(4.0)
        .gap(10.0)
        .radius(RADIUS_SMALL)
        .fill(if active { selected_fill() } else { TRANSPARENT })
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .center_y()
        .on_press(move |s: &mut AppState| s.music_reset_nav(target.clone()))
        .child(el().size(36.0, 36.0).center().child(icon))
        .child(
            col()
                .key(format!("{key}-text"))
                .grow(1.0)
                .min_w(0.0)
                .child(text(label).font(type_body()).color(FG).truncate()),
        )
}

fn mini_seek_track(width: f32, fraction: f32, dragging: bool, disabled: bool) -> El {
    let frac = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let len = width.max(SLIDER_THUMB);
    let filled = len * frac;
    let r = SLIDER_THUMB * 0.5;
    let thumb_at = filled.clamp(r, (len - r).max(r)) - r;
    let bar_at = (MINI_SEEK_HIT - SLIDER_TRACK) * 0.5;

    let fill = el()
        .radius(RADIUS_PILL)
        .fill(FG)
        .motion(SPRING_QUICK)
        .w(filled)
        .h(SLIDER_TRACK);
    let bar = el()
        .key("bar")
        .a11y_hidden()
        .absolute(0.0, bar_at)
        .w(len)
        .h(SLIDER_TRACK)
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
        .w(len)
        .h(MINI_SEEK_HIT);

    if disabled {
        return root.child(bar.dim(DISABLED_ALPHA));
    }

    let thumb = el()
        .key("thumb")
        .a11y_hidden()
        .absolute(thumb_at, 0.0)
        .size(SLIDER_THUMB, SLIDER_THUMB)
        .radius(RADIUS_PILL)
        .fill(FG)
        .border(1.0, float_line())
        .motion(SPRING_QUICK)
        .group_opacity(if dragging { 1.0 } else { 0.0 }, 1.0);

    root.hover_group()
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .child(bar)
        .child(thumb)
}

fn library_item_row(s: &AppState, i: usize, scale: f32) -> El {
    let Some(card) = s.media.music_library.get(i) else {
        return col();
    };
    let svc = s.media.music_service;
    let active_uri = match &s.media.music_nav {
        MusicNav::Collection { uri, .. } => Some(uri.as_str()),
        _ => None,
    };
    let in_folder = !s.media.music_folder_stack.is_empty();
    let is_folder = card.kind == "folder";
    if s.media.music_folder_naming.as_deref() == Some(card.uri.as_str()) {
        return folder_name_row(s, &format!("music-folder-rename-{i}"));
    }
    let is_artist = card.kind == "artist";
    let is_liked = card.kind == "collection" || card.title == svc.liked_name();
    let selected = active_uri == Some(card.uri.as_str());
    let art_r = if is_artist { RADIUS_PILL } else { RADIUS_SMALL };
    let uri = card.uri.clone();
    let kind = card.kind.clone();
    let title = card.title.clone();
    let card_menu = card.clone();
    let more_key = format!("music-lib-{i}-more");
    let more_key_r = more_key.clone();
    let card_play = card.clone();

    let art_el = if is_folder {
        el().size(36.0, 36.0)
            .radius(RADIUS_SMALL)
            .fill(art_surface_fill())
            .center()
            .child(icon_folder(16.0, fg_muted()))
    } else {
        el().size(36.0, 36.0)
            .radius(art_r)
            .clip_rounded(art_r)
            .child(render_art(
                s,
                &card.image,
                Some(36.0),
                art_r,
                is_liked,
                scale,
            ))
            .child(
                el().key(format!("music-lib-play-{i}"))
                    .role("button")
                    .label(format!("Play {}", card.title))
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(art_r)
                    .fill(scrim_fill())
                    .hover(scrim_fill())
                    .press(pressed_fill())
                    .center()
                    .group_opacity(0.0, 1.0)
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .motion(SPRING_QUICK)
                    .on_press(move |s: &mut AppState| s.music_play_card(&card_play))
                    .child(icon_play(13.0, FG)),
            )
    };

    let mut text_col = col()
        .key(format!("music-lib-{i}-text"))
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(card.title.clone())
                .font(type_body())
                .color(FG)
                .truncate(),
        );
    if !is_artist && !card.subtitle.is_empty() {
        text_col = text_col.child(
            text(card.subtitle.clone())
                .font(type_small())
                .color(fg_muted())
                .truncate(),
        );
    }

    let mut item_row = row()
        .key(format!("music-lib-{i}"))
        .hover_group()
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .role("button")
        .label(card.title.clone())
        .checked(selected)
        .focus_selected(selected)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .w_full()
        .min_h(44.0)
        .px(8.0)
        .py(4.0)
        .gap(10.0)
        .radius(RADIUS_SMALL)
        .fill(if selected {
            selected_fill()
        } else {
            TRANSPARENT
        })
        .hover(hover_fill())
        .press(pressed_fill())
        .center_y()
        .motion(SPRING_QUICK)
        .on_press(move |s: &mut AppState| {
            s.music_open_card(uri.clone(), kind.clone(), title.clone());
        })
        .child(art_el)
        .child(text_col);

    if card.pinned {
        item_row = item_row.child(icon_pin(12.0, fg_muted()));
    }

    if svc.has_folders() {
        let cm1 = card_menu.clone();
        let cm2 = card_menu;
        let more_open = matches!(
            s.media.music_menu,
            Some(MusicMenu::LibraryRow { ref anchor_key, .. }) if anchor_key == &more_key
        );
        item_row = item_row
            .on_secondary_press(move |s: &mut AppState, _, _| {
                s.media.music_menu = Some(MusicMenu::LibraryRow {
                    card: cm1.clone(),
                    in_folder,
                    anchor_key: more_key_r.clone(),
                });
            })
            .child(
                IconBtn::quiet(
                    more_key.clone(),
                    format!("More for {}", card.title),
                    icon_more_horiz(14.0, fg_muted()),
                )
                .compact()
                .expanded(more_open)
                .on_press(move |s: &mut AppState| {
                    s.media.music_menu = Some(MusicMenu::LibraryRow {
                        card: cm2.clone(),
                        in_folder,
                        anchor_key: more_key.clone(),
                    });
                }),
            );
    }

    item_row
}

fn library_sidebar(s: &AppState, scale: f32) -> El {
    let svc = s.media.music_service;
    let mut nav = col().w_full().gap(4.0).child(nav_row(
        "music-nav-home",
        "Home",
        icon_home(16.0, FG),
        s.media.music_nav == MusicNav::Home,
        MusicNav::Home,
    ));
    nav = nav.child(nav_row(
        "music-nav-songs",
        "Songs",
        icon_list_music(16.0, FG),
        s.media.music_nav == MusicNav::Songs,
        MusicNav::Songs,
    ));
    if svc.has_explore() {
        nav = nav.child(nav_row(
            "music-nav-explore",
            "Explore",
            icon_compass(16.0, FG),
            s.media.music_nav == MusicNav::Explore,
            MusicNav::Explore,
        ));
    }
    if svc.has_browse() {
        nav = nav.child(nav_row(
            "music-nav-new",
            "New",
            icon_four_point_sparkle(16.0, FG),
            matches!(s.media.music_nav, MusicNav::Browse { uri: None, .. }),
            MusicNav::Browse {
                uri: None,
                title: None,
            },
        ));
    }
    if svc.has_radio() {
        nav = nav.child(nav_row(
            "music-nav-radio",
            "Radio",
            icon_radio(16.0, FG),
            s.media.music_nav == MusicNav::Radio,
            MusicNav::Radio,
        ));
    }

    let filters = if s.media.music_library_top_filters.is_empty() {
        &s.media.music_library_filters
    } else {
        &s.media.music_library_top_filters
    };
    let shown = filters
        .iter()
        .find(|f| f.id == s.media.music_library_filter)
        .map(|f| f.name.as_str());
    let order = s
        .media
        .music_library_sorts
        .iter()
        .find(|so| so.id == s.media.music_library_sort)
        .map(|so| so.name.as_str());
    let filter_label = match (shown, order) {
        (Some(a), Some(b)) => format!("{a} · {b}"),
        (Some(a), None) => a.to_string(),
        (None, Some(b)) => b.to_string(),
        (None, None) => "All".to_string(),
    };

    let filter_open = matches!(s.media.music_menu, Some(MusicMenu::LibraryShowSort));
    let filter_btn = select_trigger(
        SelectTrigger::new(
            "music-lib-filter",
            "Show and sort your library",
            filter_label,
        )
        .flat(true)
        .open(filter_open),
        |s: &mut AppState, _| {
            s.media.music_menu = if matches!(s.media.music_menu, Some(MusicMenu::LibraryShowSort)) {
                None
            } else {
                Some(MusicMenu::LibraryShowSort)
            };
        },
    )
    .max_w(204.0);

    let create_open = matches!(s.media.music_menu, Some(MusicMenu::LibraryCreate));
    let mut plus_btn = IconBtn::secondary(
        "music-lib-create",
        if svc.has_folders() {
            "Create"
        } else {
            "New playlist"
        },
        icon_plus(14.0, FG),
    )
    .compact();
    if svc.has_folders() {
        plus_btn = plus_btn.expanded(create_open);
    }
    let plus_btn = plus_btn.on_press(|s: &mut AppState| {
        if s.media.music_service.has_folders() {
            s.media.music_menu = if matches!(s.media.music_menu, Some(MusicMenu::LibraryCreate)) {
                None
            } else {
                Some(MusicMenu::LibraryCreate)
            };
        } else {
            s.music_start_new_playlist(None);
        }
    });

    let side_head = row()
        .w_full()
        .mt(12.0)
        .px(8.0)
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(filter_btn)
        .child(plus_btn);

    let mut lib_top: Vec<El> = Vec::new();
    if let Some(ref err) = s.media.music_library_error {
        lib_top.push(
            col()
                .w_full()
                .px(8.0)
                .py(6.0)
                .gap(6.0)
                .child(text(err.clone()).font(type_small()).color(bad()).wrap())
                .child(
                    Btn::secondary("music-lib-retry", "Try again")
                        .compact()
                        .on_press(|s: &mut AppState| s.load_music_library()),
                ),
        );
    } else if let Some(ref fail) = s.media.music_library_failed {
        lib_top.push(
            text(fail.clone())
                .font(type_small())
                .color(bad())
                .px(8.0)
                .py(4.0)
                .wrap(),
        );
    } else if let Some((ref said, _)) = s.media.music_library_said {
        lib_top.push(
            text(said.clone())
                .font(type_small())
                .color(good())
                .px(8.0)
                .py(4.0),
        );
    }

    if let Some(top_folder) = s.media.music_folder_stack.last() {
        let folder_title = s
            .media
            .music_folder_ref
            .as_ref()
            .map(|f| f.title.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or(top_folder.title.as_str())
            .to_string();
        lib_top.push(
            row()
                .key("music-folder-back")
                .role("button")
                .label(folder_title.clone())
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .press_scale(ROW_PRESS_SCALE)
                .w_full()
                .min_h(40.0)
                .px(8.0)
                .gap(8.0)
                .radius(RADIUS_SMALL)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .motion(SPRING_QUICK)
                .center_y()
                .on_press(|s: &mut AppState| s.music_folder_back())
                .child(icon_chevron_left(16.0, FG))
                .child(text(folder_title).font(type_body()).color(FG).truncate()),
        );
    }

    if s.media.music_folder_naming.as_deref() == Some("new") {
        lib_top.push(folder_name_row(s, "music-folder-new-input"));
    }

    let lib_count = s.media.music_library.len();
    let mut scroll_inner = col().w_full().pb(TRANSPORT_BAR_CLEARANCE).children(lib_top);
    if lib_count > 0 {
        scroll_inner = scroll_inner.child(
            col()
                .key("music-library-rows")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    lib_count,
                    44.0,
                    |_s: &AppState, i| Cow::Owned(format!("music-lib-{i}")),
                    move |s: &AppState, i| library_item_row(s, i, scale),
                ),
        );
    }

    let lib_list = col()
        .key("music-library-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(scroll_inner);

    col()
        .key("music-sidebar")
        .w(SIDEBAR_W)
        .h_full()
        .min_h(0.0)
        .radius(RADIUS_PANEL)
        .continuous_corners()
        .clip_rounded(RADIUS_PANEL)
        .fill(surface_card())
        .border(1.0, card_border())
        .px(8.0)
        .pt(12.0)
        .gap(8.0)
        .child(nav)
        .child(side_head)
        .child(lib_list)
}

fn folder_name_row(s: &AppState, key: &str) -> El {
    row()
        .w_full()
        .min_h(44.0)
        .px(8.0)
        .py(4.0)
        .gap(10.0)
        .center_y()
        .child(
            el().size(36.0, 36.0)
                .radius(RADIUS_SMALL)
                .fill(art_surface_fill())
                .center()
                .child(icon_folder(16.0, fg_muted())),
        )
        .child(
            el().grow(1.0).min_w(0.0).child(text_field(
                text_input(&s.media.music_folder_name_edit, type_body())
                    .key(key)
                    .label("Folder name")
                    .autofocus()
                    .single_line()
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.media.music_folder_name_edit
                    }))
                    .on_submit(|s: &mut AppState, _| s.music_commit_folder_name()),
            )),
        )
}

fn card_play_button(key: String, card: &PlayerCard) -> El {
    let play = card.clone();
    IconBtn::secondary(
        key,
        format!("Play {}", card.title),
        el().pl(1.5).child(icon_play(13.0, FG)),
    )
    .on_press(move |s: &mut AppState| s.music_play_card(&play))
}

fn recent_grid(s: &AppState, scale: f32) -> El {
    let svc = s.media.music_service;
    let items: Vec<&PlayerCard> = s.media.music_recent.iter().take(8).collect();
    let side_w = if s.media.music_panel.is_some() {
        if s.chrome.top_bar_width > 0.0 && s.chrome.top_bar_width < 1380.0 {
            360.0 + GAP
        } else {
            400.0 + GAP
        }
    } else {
        0.0
    };
    let cols = if s.chrome.top_bar_width > 0.0
        && (s.chrome.top_bar_width - SIDEBAR_W - side_w - GAP * 3.0 - 52.0) < 740.0
    {
        2
    } else {
        4
    };
    el().w_full()
        .mb(28.0)
        .equal_columns(cols)
        .gap(12.0)
        .children(items.into_iter().enumerate().map(|(i, card)| {
            let is_artist = card.kind == "artist";
            let is_liked = card.kind == "collection" || card.title == svc.liked_name();
            let art_r = if is_artist { RADIUS_PILL } else { RADIUS_SMALL };
            let uri = card.uri.clone();
            let kind = card.kind.clone();
            let title = card.title.clone();
            el().hover_group()
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .w_full()
                .min_w(0.0)
                .h(56.0)
                .child(
                    row()
                        .key(format!("music-recent-{i}"))
                        .role("button")
                        .label(card.title.clone())
                        .focusable(true)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                        .hit()
                        .cursor(Cursor::Pointer)
                        .press_on_down()
                        .press_scale(ROW_PRESS_SCALE)
                        .w_full()
                        .min_w(0.0)
                        .h(56.0)
                        .pl(6.0)
                        .pr(50.0)
                        .py(6.0)
                        .gap(12.0)
                        .radius(RADIUS_CARD)
                        .continuous_corners()
                        .fill(surface_card())
                        .border(1.0, card_border())
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(SPRING_QUICK, SPRING_BASE)
                        .center_y()
                        .motion(SPRING_QUICK)
                        .on_press(move |s: &mut AppState| {
                            s.music_open_card(uri.clone(), kind.clone(), title.clone());
                        })
                        .child(render_art(
                            s,
                            &card.image,
                            Some(44.0),
                            art_r,
                            is_liked,
                            scale,
                        ))
                        .child(
                            text(card.title.clone())
                                .font(type_body())
                                .color(FG)
                                .truncate()
                                .grow(1.0)
                                .min_w(0.0),
                        ),
                )
                .child(
                    el().pin(None, Some(12.0), Some(10.0), None)
                        .child(card_play_button(format!("music-recent-play-{i}"), card)),
                )
        }))
}

pub(crate) fn shelf_section(s: &AppState, idx: usize, section: &PlayerSection, scale: f32) -> El {
    let more_btn = section.more.as_ref().map(|more| {
        let uri = more.uri.clone();
        let kind = more.kind.clone();
        let title = section.title.clone();
        Btn::quiet(format!("music-shelf-more-{idx}"), "Show all")
            .compact()
            .on_press(move |s: &mut AppState| {
                s.music_open_card(uri.clone(), kind.clone(), title.clone());
            })
    });
    let head = el()
        .w_full()
        .mb(12.0)
        .child(section_head(&section.title, more_btn));

    let cols = if section.items.len() >= 6 { 6 } else { 5 };
    let mut cards: Vec<El> = section
        .items
        .iter()
        .take(cols)
        .enumerate()
        .map(|(j, card)| shelf_card(s, idx, j, card, scale))
        .collect();

    while cards.len() < cols {
        cards.push(el().w_full().min_w(0.0));
    }

    col().w_full().mb(28.0).child(head).child(
        el().w_full()
            .pt(4.0)
            .pb(6.0)
            .equal_columns(cols)
            .gap(20.0)
            .children(cards),
    )
}

pub(crate) fn shelf_grid(
    s: &AppState,
    idx: usize,
    title: &str,
    items: &[PlayerCard],
    more: Option<&PlayerLink>,
    scale: f32,
) -> El {
    let mut container = col().w_full().mb(28.0);
    if !title.is_empty() {
        let more_btn = more.map(|m| {
            let uri = m.uri.clone();
            let kind = m.kind.clone();
            let t = title.to_string();
            Btn::quiet(format!("music-grid-more-{idx}"), "Show all")
                .compact()
                .on_press(move |s: &mut AppState| {
                    s.music_open_card(uri.clone(), kind.clone(), t.clone());
                })
        });
        container = container.child(el().w_full().mb(12.0).child(section_head(title, more_btn)));
    }
    let cards: Vec<El> = items
        .iter()
        .enumerate()
        .map(|(j, card)| shelf_card(s, idx, j, card, scale))
        .collect();
    container.child(el().w_full().equal_columns(6).gap(24.0).children(cards))
}

fn shelf_card(s: &AppState, idx: usize, j: usize, card: &PlayerCard, scale: f32) -> El {
    let is_artist = card.kind == "artist";
    let is_liked = card.kind == "collection" || card.title == s.media.music_service.liked_name();
    let art_r = if is_artist { RADIUS_PILL } else { RADIUS_CARD };
    let uri = card.uri.clone();
    let kind = card.kind.clone();
    let title = card.title.clone();
    let uri_meta = card.uri.clone();
    let kind_meta = card.kind.clone();
    let title_meta = card.title.clone();
    let sub = if !card.subtitle.is_empty() {
        card.subtitle.as_str()
    } else if is_artist {
        "Artist"
    } else {
        ""
    };
    let mut meta = col()
        .a11y_hidden()
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .w_full()
        .min_w(0.0)
        .min_h(24.0)
        .gap(4.0)
        .on_press(move |s: &mut AppState| {
            s.music_open_card(uri_meta.clone(), kind_meta.clone(), title_meta.clone());
        })
        .child(
            text(card.title.clone())
                .font(type_body())
                .color(FG)
                .truncate(),
        );
    if !sub.is_empty() {
        meta = meta.child(text(sub).font(type_small()).color(fg_muted()).truncate());
    }
    col()
        .key(format!("music-card-{idx}-{j}"))
        .hover_group()
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .radius(RADIUS_CARD)
        .child(
            el().w_full()
                .child(
                    el().role("button")
                        .label(card.title.clone())
                        .focusable(true)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                        .hit()
                        .cursor(Cursor::Pointer)
                        .press_on_down()
                        .press_scale(PRESS_SCALE)
                        .w_full()
                        .radius(art_r)
                        .press(pressed_fill())
                        .motion(SPRING_QUICK)
                        .on_press(move |s: &mut AppState| {
                            s.music_open_card(uri.clone(), kind.clone(), title.clone());
                        })
                        .child(render_art(s, &card.image, None, art_r, is_liked, scale)),
                )
                .child(
                    el().pin(None, None, Some(10.0), Some(10.0))
                        .child(card_play_button(format!("music-card-play-{idx}-{j}"), card)),
                ),
        )
        .child(meta)
}

fn main_panel_body(s: &AppState, scale: f32) -> El {
    if s.media.music_room_state == MusicRoomState::Loading
        && s.media.music_home_sections.is_empty()
        && s.media.music_recent.is_empty()
    {
        return wait_view(s);
    }

    match &s.media.music_nav {
        MusicNav::Home => {
            if s.media.music_home_loading
                && s.media.music_home_sections.is_empty()
                && s.media.music_recent.is_empty()
            {
                return wait_view(s);
            }
            let mut body = col().w_full();
            let mut has_content = false;
            if !s.media.music_recent.is_empty() {
                has_content = true;
                body = body.child(recent_grid(s, scale));
            }
            for (idx, section) in s.media.music_home_sections.iter().enumerate() {
                if !section.items.is_empty() {
                    has_content = true;
                    body = body.child(shelf_section(s, idx, section, scale));
                }
            }
            if !has_content {
                body = body.child(
                    text("Nothing on Home yet")
                        .font(type_body())
                        .color(fg_muted())
                        .py(24.0),
                );
            }
            body
        }
        MusicNav::Songs => songs_page(s, scale),
        MusicNav::Search => {
            if let Some(ref err) = s.media.music_page_error {
                return text(err.clone()).font(type_small()).color(bad()).py(16.0);
            }
            if let Some(ref data) = s.media.music_page_data {
                search_page(s, data, scale)
            } else if s.media.music_search_edit.text.trim().is_empty() {
                text(format!("Search {}", s.media.music_service.label()))
                    .font(type_body())
                    .color(fg_muted())
                    .py(24.0)
            } else {
                text("Searching…")
                    .font(type_body())
                    .color(fg_muted())
                    .py(24.0)
            }
        }
        MusicNav::Explore | MusicNav::Browse { .. } | MusicNav::Radio => {
            if let Some(ref err) = s.media.music_page_error {
                return text(err.clone()).font(type_small()).color(bad()).py(16.0);
            }
            if let Some(ref data) = s.media.music_page_data {
                browse_page(s, data, scale)
            } else {
                text("Loading…")
                    .font(type_body())
                    .color(fg_muted())
                    .py(24.0)
            }
        }
        MusicNav::Discography { .. } => {
            if let Some(ref err) = s.media.music_page_error {
                return text(err.clone()).font(type_small()).color(bad()).py(16.0);
            }
            if let Some(ref data) = s.media.music_page_data {
                discography_page(s, data, scale)
            } else {
                text("Loading…")
                    .font(type_body())
                    .color(fg_muted())
                    .py(24.0)
            }
        }
        MusicNav::Collection { .. } => {
            if let Some(ref err) = s.media.music_page_error {
                return text(err.clone()).font(type_small()).color(bad()).py(16.0);
            }
            if let Some(ref data) = s.media.music_page_data {
                list_page(s, data, scale)
            } else {
                text("Loading…")
                    .font(type_body())
                    .color(fg_muted())
                    .py(24.0)
            }
        }
    }
}

fn section_title(s: &AppState) -> Option<&str> {
    match &s.media.music_nav {
        MusicNav::Home => Some("Home"),
        MusicNav::Songs => None,
        MusicNav::Browse { uri: None, .. } => Some("New"),
        MusicNav::Browse { uri: Some(_), .. } => None,
        MusicNav::Radio => Some("Radio"),
        MusicNav::Explore => Some("Explore"),
        MusicNav::Search => Some("Search"),
        MusicNav::Discography { .. } => None,
        MusicNav::Collection { .. } => None,
    }
}

fn main_panel(s: &AppState, scale: f32) -> El {
    let search_box = search_field(
        "music-search-input",
        &s.media.music_search_edit,
        "Search music",
    )
    .placeholder("Search")
    .clear_key("music-search-clear")
    .width(260.0)
    .on_submit(|s: &mut AppState| s.music_submit_search())
    .on_edit_with_clear(
        |s: &mut AppState| &mut s.media.music_search_edit,
        |s: &mut AppState| {
            s.media.music_search_edit.text.clear();
            s.media.music_search_edit.sync_invariants();
            s.media.music_search_only.clear();
            if matches!(s.media.music_nav, MusicNav::Search) {
                s.media.music_page_data = None;
                s.media.music_page_error = None;
            }
        },
    )
    .key("music-search-box");

    let mut head = row()
        .w_full()
        .h(SEARCH_FIELD_H)
        .mb(18.0)
        .gap(12.0)
        .center_y();
    if !s.media.music_history.is_empty() {
        head = head.child(
            IconBtn::secondary("music-back-btn", "Back", icon_back(16.0, FG))
                .on_press(|s: &mut AppState| s.music_go_back()),
        );
    }
    if let Some(title) = section_title(s) {
        head = head.child(
            text(title)
                .key("music-section-title")
                .font(type_title())
                .color(FG)
                .truncate(),
        );
    }
    head = head.child(el().grow(1.0)).child(search_box);

    el().key("music-main-panel")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .radius(RADIUS_PANEL)
        .continuous_corners()
        .clip_rounded(RADIUS_PANEL)
        .fill(surface_card())
        .border(1.0, card_border())
        .child(
            col()
                .key("music-main-scroll")
                .w_full()
                .h_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .w_full()
                        .pt(22.0)
                        .px(26.0)
                        .pb(TRANSPORT_BAR_CLEARANCE)
                        .child(head)
                        .child(main_panel_body(s, scale)),
                ),
        )
}

fn bar_icon_btn(
    key: &str,
    label: &str,
    icon: El,
    compact: bool,
    checked: Option<bool>,
    disabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let mut b = IconBtn::quiet(key, label, icon).disabled(disabled);
    if compact {
        b = b.compact();
    }
    if let Some(on) = checked {
        b = b.checked(on);
    }
    let node = b.on_press(on_press);
    if checked == Some(true) && !disabled {
        node.fill(selected_fill())
    } else {
        node
    }
}

fn bar_icon_btn_tx(
    key: &str,
    label: &str,
    icon: El,
    compact: bool,
    checked: Option<bool>,
    disabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let mut b = IconBtn::quiet(key, label, icon).disabled(disabled);
    if compact {
        b = b.compact();
    }
    if let Some(on) = checked {
        b = b.checked(on);
    }
    let node = b.on_press_tx(on_press);
    if checked == Some(true) && !disabled {
        node.fill(selected_fill())
    } else {
        node
    }
}

fn bar_menu_btn(
    key: &str,
    label: &str,
    icon: El,
    active: bool,
    expanded: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let node = IconBtn::quiet(key, label, icon)
        .expanded(expanded)
        .on_press(on_press);
    if active || expanded {
        node.fill(selected_fill())
    } else {
        node
    }
}

fn volume_slider(s: &AppState, key_prefix: &str, width: f32) -> El {
    let pct = if s.media.music_muted {
        0.0
    } else {
        s.media.music_volume.clamp(0.0, 1.0) as f32
    };
    let slider = slider_track(
        format!("{key_prefix}-vol-slider"),
        "Music volume",
        width,
        pct,
        s.media.music_volume_dragging,
        false,
    )
    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
    .on_drag(move |s: &mut AppState, d, _| {
        let frac = f64::from(slider_drag_fraction(d, pct));
        s.media.music_volume_dragging = d.phase != Phase::Up;
        if !d.cancelled() {
            s.music_set_volume(frac, None);
        }
    })
    .on_wheel(|s: &mut AppState, w, _| {
        if w.dy.abs() > 0.01 && !w.mods.ctrl {
            s.music_step_volume_pct(if w.dy > 0.0 { 2 } else { -2 });
            return true;
        }
        false
    });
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

fn live_seek_track(
    key: &str,
    width: f32,
    fraction: f32,
    dragging: bool,
    disabled: bool,
    live_fill: &Live<[f32; 4]>,
    live_thumb: &Live<[f32; 2]>,
) -> El {
    let frac = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let len = width.max(SLIDER_THUMB);
    let filled = len * frac;
    let bar_at = (SLIDER_HIT - SLIDER_TRACK) * 0.5;

    let fill = el()
        .absolute(0.0, 0.0)
        .w(filled)
        .h(SLIDER_TRACK)
        .radius(RADIUS_PILL)
        .fill(FG)
        .live_rect(live_fill);
    let bar = el()
        .key("bar")
        .a11y_hidden()
        .absolute(0.0, bar_at)
        .w(len)
        .h(SLIDER_TRACK)
        .radius(RADIUS_PILL)
        .clip_rounded(RADIUS_PILL)
        .fill(track_fill())
        .child(fill);

    let root = el()
        .key(key)
        .role("slider")
        .label("Seek")
        .focusable(!disabled)
        .disabled(disabled)
        .hit()
        .radius(RADIUS_PILL)
        .cursor(if disabled {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .w(len)
        .h(SLIDER_HIT);

    if disabled {
        return root.child(bar.dim(DISABLED_ALPHA));
    }

    let thumb = el()
        .key("thumb")
        .a11y_hidden()
        .absolute(0.0, 0.0)
        .live_offset(live_thumb)
        .size(SLIDER_THUMB, SLIDER_THUMB)
        .radius(RADIUS_PILL)
        .fill(FG)
        .border(1.0, float_line())
        .motion(SPRING_QUICK)
        .group_opacity(if dragging { 1.0 } else { 0.0 }, 1.0);

    root.hover_group()
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .child(bar)
        .child(thumb)
}

#[allow(clippy::too_many_arguments)]
fn seek_slider(
    s: &AppState,
    key: &str,
    width: f32,
    pos_ms: Option<f64>,
    dur_ms: Option<i64>,
    enabled: bool,
    is_immersion: bool,
) -> El {
    if is_immersion {
        s.media.music_live_imm_width.set(width);
    }
    s.media.sync_live_music_progress();
    let frac = match (pos_ms, dur_ms) {
        (Some(p), Some(d)) if d > 0 => (p as f32 / d as f32).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let seekable = dur_ms.filter(|&d| enabled && d > 0);
    let (live_fill, live_thumb) = if is_immersion {
        (&s.media.music_live_imm_fill, &s.media.music_live_imm_thumb)
    } else {
        (&s.media.music_live_bar_fill, &s.media.music_live_bar_thumb)
    };
    let mut s_el = live_seek_track(
        key,
        width,
        frac,
        s.media.music_seek_dragging,
        seekable.is_none(),
        live_fill,
        live_thumb,
    );
    if let Some(dur) = seekable {
        s_el = s_el.on_drag(move |s: &mut AppState, d, tx| {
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
        s_el = exo_kit::slider_range(
            s_el,
            pos_ms.unwrap_or(0.0).clamp(0.0, dur as f64),
            0.0,
            dur as f64,
            5000.0,
            true,
            |s: &mut AppState, v| s.music_seek_ms(v),
        );
    }
    s_el
}

fn verdict_controls(s: &AppState, prefix: &str) -> El {
    let mut r = row().gap(4.0).center_y();
    if !s.media.music_track_uri.is_empty() {
        let liked = s.media.music_liked;
        let lbl = if liked {
            format!("Remove from {}", s.media.music_service.liked_name())
        } else {
            format!("Save to {}", s.media.music_service.liked_name())
        };
        r = r.child(bar_icon_btn(
            &format!("{prefix}-like"),
            &lbl,
            icon_heart(15.0, if liked { FG } else { glass_secondary() }, liked),
            true,
            Some(liked),
            false,
            |s: &mut AppState| s.music_toggle_like(),
        ));
        if s.media.music_service.has_dislike() {
            let disliked = s.media.music_disliked;
            r = r.child(bar_icon_btn(
                &format!("{prefix}-dislike"),
                if disliked {
                    "Remove dislike"
                } else {
                    "Dislike"
                },
                icon_thumbs_down(
                    15.0,
                    if disliked { FG } else { glass_secondary() },
                    disliked,
                ),
                true,
                Some(disliked),
                false,
                |s: &mut AppState| s.music_toggle_dislike(),
            ));
        }
    }
    r
}

fn playback_controls(s: &AppState, prefix: &str) -> El {
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let has_track = pb.is_some();
    let playing = pb.is_some_and(|p| p.is_playing());
    let can_shuffle = s.media.music_can_shuffle || has_track;
    let can_repeat = s.media.music_can_repeat || has_track;

    let shuffle_btn = bar_icon_btn(
        &format!("{prefix}-shuffle"),
        "Shuffle",
        icon_shuffle(
            16.0,
            if s.media.music_shuffle {
                FG
            } else {
                glass_secondary()
            },
        ),
        false,
        Some(s.media.music_shuffle),
        !can_shuffle,
        |s: &mut AppState| s.music_toggle_shuffle(),
    );

    let prev_btn = bar_icon_btn(
        &format!("{prefix}-prev"),
        "Previous",
        icon_skip_back(18.0, FG),
        false,
        None,
        !has_track,
        |s: &mut AppState| s.music_control("previous"),
    );

    let play_size = if prefix == "music-immersion" {
        44.0
    } else {
        40.0
    };
    let play_btn = primary_circle_play_btn(
        format!("{prefix}-toggle"),
        if playing { "Pause" } else { "Play" },
        play_size,
        playing,
        !has_track,
        |s: &mut AppState| s.music_control("toggle"),
    );

    let next_btn = bar_icon_btn(
        &format!("{prefix}-next"),
        "Next",
        icon_skip_forward(18.0, FG),
        false,
        None,
        !has_track,
        |s: &mut AppState| s.music_control("next"),
    );

    let repeat = s.media.music_repeat;
    let repeat_on = repeat > 0;
    let repeat_btn = bar_icon_btn(
        &format!("{prefix}-repeat"),
        if repeat == 2 {
            "Repeat this song"
        } else if repeat == 1 {
            "Repeat"
        } else {
            "Repeat off"
        },
        if repeat == 2 {
            icon_repeat_one(16.0, FG)
        } else {
            icon_repeat(16.0, if repeat_on { FG } else { glass_secondary() })
        },
        false,
        Some(repeat_on),
        !can_repeat,
        |s: &mut AppState| s.music_cycle_repeat(),
    );

    let mut center = row()
        .gap(8.0)
        .center_y()
        .child(shuffle_btn)
        .child(prev_btn)
        .child(play_btn)
        .child(next_btn)
        .child(repeat_btn);

    if let Some(ref dev_id) = s.media.music_elsewhere_device_id {
        let id = dev_id.clone();
        center = center.child(
            Btn::secondary(format!("{prefix}-play-here"), "Play here")
                .glass(true)
                .on_press(move |s: &mut AppState| s.music_transfer_device(&id)),
        );
    }
    center
}

fn transport_bar(s: &AppState, scale: f32) -> El {
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let title = pb
        .map(|p| p.title.as_str())
        .or(s.media.music_player_title.as_deref())
        .unwrap_or("Nothing playing");
    let artist = pb.map(|p| p.artist.as_str()).unwrap_or("");

    let mut song_text = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(title).font(type_control()).color(FG).truncate());
    if let Some((ref err, _)) = s.media.music_bar_failed {
        song_text = song_text.child(text(err.clone()).font(type_small()).color(bad()).truncate());
    } else if !artist.is_empty() {
        song_text = song_text.child(
            text(artist)
                .font(type_small())
                .color(glass_secondary())
                .truncate(),
        );
    }

    let left = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .center_y()
        .child(
            el().key("music-bar-art")
                .size(48.0, 48.0)
                .radius(RADIUS_SMALL)
                .continuous_corners()
                .clip_rounded(RADIUS_SMALL)
                .matched("music-now-playing-art")
                .motion(SPRING_FLIGHT)
                .child(render_art_image(
                    s.current_playback_art(scale),
                    Some(48.0),
                    RADIUS_SMALL,
                    false,
                )),
        )
        .child(song_text)
        .child(verdict_controls(s, "music-bar"));

    let pos_ms = s.media.current_position_ms();
    let dur_ms = pb.and_then(|p| p.duration_ms);
    let can_seek = pb.is_some_and(|p| p.can_seek);
    let time_font = type_small().features("'tnum' 1");
    let bar_progress = row()
        .gap(8.0)
        .center_y()
        .child(
            text(format_time_clock(pos_ms))
                .live_text(&s.media.music_live_pos_text)
                .font(time_font)
                .color(glass_secondary())
                .w(36.0),
        )
        .child(seek_slider(
            s,
            "music-bar-seek",
            MUSIC_BAR_SEEK_W,
            pos_ms,
            dur_ms,
            can_seek,
            false,
        ))
        .child(
            text(format_time_clock(dur_ms.map(|d| d as f64)))
                .font(time_font)
                .color(glass_secondary())
                .w(36.0),
        );
    let center = col()
        .items_center()
        .gap(3.0)
        .child(playback_controls(s, "music"))
        .child(bar_progress);

    let muted = s.media.music_muted;
    let mute_btn = bar_icon_btn(
        "music-mute",
        if muted { "Unmute music" } else { "Mute music" },
        if muted {
            icon_volume_off(16.0, glass_secondary())
        } else {
            icon_volume(16.0, glass_secondary())
        },
        true,
        Some(muted),
        false,
        |s: &mut AppState| s.music_toggle_mute(),
    );

    let vol_pct = if !s.media.music_volume_known && s.status != crate::state::HostStatus::Standalone
    {
        "—".to_string()
    } else {
        format!(
            "{}%",
            if muted {
                0
            } else {
                (s.media.music_volume * 100.0).round() as i32
            }
        )
    };
    let vol_group = row()
        .gap(4.0)
        .center_y()
        .child(mute_btn)
        .child(volume_slider(s, "music-bar", 88.0))
        .child(
            text(vol_pct)
                .font(time_font)
                .color(glass_secondary())
                .w(36.0),
        );

    let np_on = s.media.music_panel == Some(MusicPanel::NowPlaying);
    let np_btn = bar_icon_btn(
        "music-panel-np",
        "Now playing",
        icon_disc(16.0, if np_on { good() } else { glass_secondary() }),
        false,
        Some(np_on),
        false,
        |s: &mut AppState| s.music_toggle_panel(MusicPanel::NowPlaying),
    );

    let queue_on = s.media.music_panel == Some(MusicPanel::Queue);
    let queue_btn = bar_icon_btn(
        "music-panel-queue",
        "Queue",
        icon_queue(16.0, if queue_on { good() } else { glass_secondary() }),
        false,
        Some(queue_on),
        false,
        |s: &mut AppState| s.music_toggle_panel(MusicPanel::Queue),
    );

    let immerse_btn = bar_icon_btn_tx(
        "music-immersion",
        "Immersive",
        icon_maximize(
            16.0,
            if s.media.music_immersion {
                good()
            } else {
                glass_secondary()
            },
        ),
        false,
        Some(s.media.music_immersion),
        false,
        |s: &mut AppState, tx| {
            if s.media.music_immersion {
                close_music_immersion(s, tx);
            } else {
                open_music_immersion(s, tx, "music-immersion");
            }
        },
    );

    let more_active = matches!(
        s.media.music_panel,
        Some(
            MusicPanel::Jam
                | MusicPanel::Friends
                | MusicPanel::Devices
                | MusicPanel::Sound
                | MusicPanel::Credits
        )
    );
    let more_open = matches!(s.media.music_menu, Some(MusicMenu::MorePanels));
    let more_btn = bar_menu_btn(
        "music-more",
        "More panels",
        icon_more_horiz(
            16.0,
            if more_active {
                good()
            } else {
                glass_secondary()
            },
        ),
        more_active,
        more_open,
        |s: &mut AppState| {
            s.media.music_menu = if matches!(s.media.music_menu, Some(MusicMenu::MorePanels)) {
                None
            } else {
                Some(MusicMenu::MorePanels)
            };
        },
    );

    let mut right = row()
        .grow(1.0)
        .min_w(0.0)
        .justify_end()
        .gap(6.0)
        .center_y()
        .child(vol_group);

    if s.media.music_can_video && s.media.music_service.has_video() {
        let on = s.media.music_video;
        right = right.child(bar_icon_btn(
            "music-video-toggle",
            if on {
                "Play the song"
            } else {
                "Play the music video"
            },
            icon_video(15.0, if on { good() } else { glass_secondary() }),
            false,
            Some(on),
            false,
            |s: &mut AppState| s.music_toggle_video(),
        ));
    }

    right = right
        .child(np_btn)
        .child(queue_btn)
        .child(immerse_btn)
        .child(more_btn);

    let pill = apply_glass(
        row()
            .key("music-transport-bar")
            .w_full()
            .max_w(1080.0)
            .h(76.0)
            .pl(14.0)
            .pr(16.0)
            .gap(18.0)
            .radius(RADIUS_SHEET)
            .continuous_corners()
            .center_y()
            .child(left)
            .child(center)
            .child(right),
        ExoGlass::Bar,
    );

    row()
        .pin(Some(SIDEBAR_W + 2.0 * GAP), None, Some(GAP), Some(18.0))
        .justify_center()
        .px(14.0)
        .child(pill)
}

fn immersion_eq_bars(playing: bool) -> El {
    const HEIGHTS: [f32; 4] = [8.0, 14.0, 11.0, 7.0];
    row()
        .key("music-immersion-eq")
        .a11y_hidden()
        .h(16.0)
        .gap(3.0)
        .items_end()
        .children(HEIGHTS.into_iter().map(|h| {
            el().w(3.0)
                .h(if playing { h } else { 3.5 })
                .radius(1.5)
                .fill(if playing {
                    FG.alpha(0.90)
                } else {
                    FG.alpha(0.55)
                })
                .motion(SPRING_QUICK)
        }))
}

fn immersion_view(s: &AppState, scale: f32) -> El {
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let playing = pb.is_some_and(|p| p.is_playing());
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
    let has_lyrics = !s.media.music_track_uri.is_empty()
        && (!s.media.music_lyrics_lines.is_empty() || s.media.music_lyrics_loading);

    let vp_w = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let vp_h = if s.chrome.window_height > 0.0 {
        s.chrome.window_height
    } else {
        720.0
    };
    let stacked = has_lyrics && vp_w < 880.0;
    let stage_px = if vp_w < 1100.0 { 28.0 } else { 56.0 };
    let stage_gap = if vp_w < 1100.0 { 32.0 } else { 56.0 };
    let stage_pt = TITLEBAR_HEIGHT + 20.0;
    let stage_pb = 28.0;
    let avail_h = (vp_h - stage_pt - stage_pb).max(360.0);
    let max_art_for_h = (avail_h - 224.0).max(160.0);
    let art_size: f32 = if stacked {
        (avail_h * 0.28).clamp(140.0, 200.0)
    } else if has_lyrics {
        max_art_for_h.min(vp_w * 0.27).clamp(180.0, 360.0)
    } else {
        max_art_for_h.min(vp_w * 0.34).clamp(200.0, 420.0)
    };
    let control_w: f32 = if stacked {
        (vp_w - stage_px * 2.0).clamp(340.0, 460.0)
    } else if has_lyrics {
        ((vp_w - stage_px * 2.0 - stage_gap) * 0.44)
            .clamp(368.0, 460.0)
            .max(art_size)
    } else {
        (vp_w - stage_px * 2.0).min(500.0).max(art_size.max(380.0))
    };

    let title_font = if avail_h < 580.0 {
        type_title()
    } else {
        type_page()
    };
    let time_font = type_small().features("'tnum' 1");
    let hue = crate::state::title_hue(title);
    let art_img = s.current_playback_art(scale);

    let backdrop = el()
        .key(format!("music-immerse-bg-{track_key}"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .linear_gradient(
            std::f32::consts::PI * 0.78,
            [
                (0.0, oklch(0.16, 0.07, hue)),
                (0.36, oklch(0.09, 0.038, (hue + 22.0) % 360.0)),
                (0.70, oklch(0.038, 0.016, (hue + 48.0) % 360.0)),
                (1.0, BG),
            ],
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .linear_gradient(
                    std::f32::consts::PI,
                    [
                        (0.0, oklch(0.24, 0.08, hue).alpha(0.16)),
                        (0.48, BG.alpha(0.24)),
                        (1.0, BG.alpha(0.84)),
                    ],
                ),
        )
        .transition(Transition::opacity().springs(SpringPair::new(SPRING_SMOOTH, SPRING_SMOOTH)));

    let leave_btn = bar_icon_btn_tx(
        "music-immersion-close",
        "Leave full window",
        icon_maximize(16.0, FG.alpha(0.90)),
        false,
        None,
        false,
        |s: &mut AppState, tx| close_music_immersion(s, tx),
    );

    let progress = row()
        .w(control_w)
        .gap(12.0)
        .center_y()
        .child(
            text(format_time_clock(pos_ms))
                .live_text(&s.media.music_live_pos_text)
                .font(time_font)
                .color(glass_secondary())
                .w(40.0),
        )
        .child(seek_slider(
            s,
            "music-immersion-seek",
            (control_w - 104.0).max(160.0),
            pos_ms,
            dur_ms,
            can_seek,
            true,
        ))
        .child(
            text(format_time_clock(dur_ms.map(|d| d as f64)))
                .font(time_font)
                .color(glass_secondary())
                .w(40.0),
        );

    let muted = s.media.music_muted;
    let vol_pct = format!(
        "{}%",
        if muted {
            0
        } else {
            (s.media.music_volume * 100.0).round() as i32
        }
    );

    let controls_dock = apply_glass(
        row()
            .key("music-immersion-controls")
            .w(control_w)
            .h(56.0)
            .px(14.0)
            .gap(8.0)
            .radius(RADIUS_PILL)
            .center_y()
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .center_y()
                    .child(verdict_controls(s, "music-immersion")),
            )
            .child(playback_controls(s, "music-immersion"))
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .justify_end()
                    .center_y()
                    .child(leave_btn),
            ),
        ExoGlass::ClearMedia,
    );

    let volume_dock = apply_glass(
        row()
            .key("music-immersion-volume")
            .h(36.0)
            .px(12.0)
            .gap(8.0)
            .radius(RADIUS_PILL)
            .center_y()
            .child(bar_icon_btn(
                "music-immersion-mute",
                if muted { "Unmute music" } else { "Mute music" },
                if muted {
                    icon_volume_off(15.0, glass_secondary())
                } else {
                    icon_volume(15.0, FG.alpha(0.90))
                },
                true,
                Some(muted),
                false,
                |s: &mut AppState| s.music_toggle_mute(),
            ))
            .child(volume_slider(s, "music-immersion", 116.0))
            .child(
                text(vol_pct)
                    .font(time_font)
                    .color(glass_secondary())
                    .w(36.0),
            ),
        ExoGlass::ClearMedia,
    );

    let art_radius = RADIUS_SHEET;
    let art_content = if art_img.is_some() {
        render_art_image(art_img, Some(art_size), art_radius, false)
    } else {
        el().size(art_size, art_size)
            .radius(art_radius)
            .continuous_corners()
            .linear_gradient(
                std::f32::consts::PI * 0.85,
                [
                    (0.0, oklch(0.20, 0.08, hue)),
                    (0.65, oklch(0.09, 0.035, (hue + 28.0) % 360.0)),
                    (1.0, BG),
                ],
            )
            .center()
            .child(icon_music(56.0, FG.alpha(0.42)))
    };
    let art_card = el()
        .key(format!("music-immerse-art-{track_key}"))
        .size(art_size, art_size)
        .radius(art_radius)
        .continuous_corners()
        .clip_rounded(art_radius)
        .matched("music-now-playing-art")
        .scale(if playing { 1.0 } else { 0.94 })
        .motion(SPRING_FLIGHT)
        .transition(Transition::scale(0.95).springs(SpringPair::new(SPRING_SMOOTH, SPRING_QUICK)))
        .child(art_content);

    let title_row = row()
        .w(control_w)
        .gap(16.0)
        .justify_between()
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(title).font(title_font).color(FG).truncate())
                .child(song_artists_row(s, pb, false, true)),
        )
        .child(immersion_eq_bars(playing));

    let song_col = col()
        .w(control_w)
        .items_center()
        .gap(if avail_h < 580.0 { 14.0 } else { 18.0 })
        .glass_container(GLASS_CONTAINER_SPACING)
        .child(art_card)
        .child(col().w_full().gap(10.0).child(title_row).child(progress))
        .child(controls_dock)
        .child(volume_dock);

    let stage = if stacked {
        let mut stacked_stage = col()
            .w_full()
            .h_full()
            .pt(stage_pt)
            .pb(stage_pb)
            .px(stage_px)
            .gap(20.0)
            .items_center()
            .child(song_col);
        if has_lyrics {
            stacked_stage = stacked_stage.child(
                col()
                    .key("music-immersion-lyrics")
                    .w_full()
                    .max_w(640.0)
                    .grow(1.0)
                    .min_h(0.0)
                    .clip_fade(0.0, 36.0, 0.0, 36.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(lyrics_view(s, true)),
            );
        }
        stacked_stage
    } else {
        let mut wide_stage = row()
            .w_full()
            .h_full()
            .pt(stage_pt)
            .pb(stage_pb)
            .px(stage_px)
            .gap(stage_gap)
            .justify_center()
            .center_y()
            .child(song_col);
        if has_lyrics {
            wide_stage = wide_stage.child(
                col()
                    .key("music-immersion-lyrics")
                    .grow(1.0)
                    .min_w(0.0)
                    .max_w(640.0)
                    .h_full()
                    .min_h(0.0)
                    .clip_fade(0.0, 56.0, 0.0, 56.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(lyrics_view(s, true)),
            );
        }
        wide_stage
    };

    el().key("music-immersion-room")
        .role("region")
        .label("Immersive player")
        .w_full()
        .h_full()
        .fill(BG)
        .transition(Transition::scale(0.97).springs(SpringPair::new(SPRING_SMOOTH, SPRING_QUICK)))
        .child(backdrop)
        .child(stage)
}

pub fn view(s: &AppState, scale: f32) -> El {
    if room_state_replaces_chrome(&s.media.music_room_state) {
        let screen = match &s.media.music_room_state {
            MusicRoomState::SignedOut => sign_in_view(s, false),
            MusicRoomState::NotPremium => sign_in_view(s, true),
            MusicRoomState::Error(msg) => error_view(s, msg),
            _ => el(),
        };
        return el()
            .key("music-room")
            .w_full()
            .h_full()
            .pt(TITLEBAR_HEIGHT)
            .fill(BG)
            .child(screen);
    }

    if s.media.music_room_state == MusicRoomState::Loading
        && s.media.music_panel.is_none()
        && !s.media.music_immersion
        && matches!(s.media.music_nav, MusicNav::Home)
        && s.media.music_library.is_empty()
        && s.media.music_home_sections.is_empty()
    {
        return music_wait_room();
    }

    if s.media.music_immersion {
        return immersion_view(s, scale);
    }

    let mut columns = row()
        .w_full()
        .h_full()
        .pt(TITLEBAR_HEIGHT)
        .px(GAP)
        .pb(GAP)
        .gap(GAP)
        .child(library_sidebar(s, scale))
        .child(main_panel(s, scale));

    if let Some(panel) = s.media.music_panel {
        columns = columns.child(side_panel(s, panel, scale));
    }

    let mut root = el()
        .key("music-room")
        .w_full()
        .h_full()
        .fill(BG)
        .child(columns)
        .child(transport_bar(s, scale));

    if let Some(ref sheet) = s.media.music_playlist_sheet {
        root = root.child(playlist_sheet_overlay(s, sheet, scale));
    }

    root = root.children(music_menus_overlay(s));
    root
}

pub fn mini_player(s: &AppState, scale: f32, slot: crate::state::MiniBarSlot) -> Option<El> {
    use crate::state::MiniBarSlot;

    if slot == MiniBarSlot::Hidden
        || s.room == Room::Music
        || s.setup.beat.is_some()
        || s.palette_open
        || s.key_modal_open
        || s.downloads.open
        || s.whats_new.mode.is_some()
        || s.whats_new.sheet_open
        || s.props_open
        || s.media.open_capture_id.is_some()
    {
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

    let toggle_key = match slot {
        MiniBarSlot::Compact => "mini-toggle-compact",
        MiniBarSlot::Medium => "mini-toggle-medium",
        _ => "mini-toggle",
    };
    let toggle_btn = IconBtn::quiet(
        toggle_key,
        if playing { "Pause music" } else { "Play music" },
        if playing {
            icon_pause(15.0, FG)
        } else {
            icon_play(15.0, FG)
        },
    )
    .compact()
    .disabled(!can_toggle)
    .on_press(|s: &mut AppState| s.music_control("toggle"));

    let thumb = if let Some(img) = s.current_playback_art(scale) {
        el().size(24.0, 24.0)
            .radius(RADIUS_SMALL)
            .clip_rounded(RADIUS_SMALL)
            .pixels_fit(img.pixels(), SurfaceFit::Fill)
    } else {
        el().size(24.0, 24.0)
            .radius(RADIUS_SMALL)
            .fill(art_surface_fill())
            .center()
            .child(icon_music(12.0, glass_secondary()))
    };

    if slot == MiniBarSlot::Compact {
        let open_btn = el()
            .key("mini-open-music")
            .role("button")
            .label("Open Music")
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .size(28.0, 28.0)
            .radius(RADIUS_SMALL)
            .center()
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press(|s: &mut AppState| {
                s.switch_room(Room::Music);
                s.music_open_panel(MusicPanel::NowPlaying);
            })
            .child(thumb);

        return Some(
            glass_capsule("music-mini-player")
                .px(4.0)
                .gap(4.0)
                .on_hover_change(|s: &mut AppState, inside, _| {
                    if inside {
                        s.warm_music();
                    }
                })
                .child(toggle_btn)
                .child(open_btn),
        );
    }

    let full = slot == MiniBarSlot::Inline;
    let muted = s.media.music_muted || s.media.music_volume <= 0.001;
    let vol_pct = (s.media.music_volume.clamp(0.0, 1.0) * 100.0).round() as i32;
    let vol_icon = if muted {
        icon_volume_off(15.0, glass_secondary())
    } else if vol_pct < 50 {
        icon_volume_low(15.0, glass_secondary())
    } else {
        icon_volume(15.0, glass_secondary())
    };

    let mut mute_btn = IconBtn::quiet(
        "mini-mute",
        if muted { "Unmute music" } else { "Mute music" },
        vol_icon,
    )
    .compact();
    if full {
        mute_btn = mute_btn.checked(muted);
    } else {
        mute_btn = mute_btn.expanded(s.chrome.mini_volume_open);
    }
    let mute_btn = mute_btn.on_press(move |s: &mut AppState| {
        if full {
            s.music_toggle_mute();
        } else {
            s.chrome.mini_volume_open = !s.chrome.mini_volume_open;
        }
    });

    let controls = if full {
        let prev_btn = IconBtn::quiet("mini-prev", "Previous song", icon_skip_back(15.0, FG))
            .compact()
            .disabled(!can_prev)
            .on_press(|s: &mut AppState| s.music_control("previous"));

        let next_btn = IconBtn::quiet("mini-next", "Next song", icon_skip_forward(15.0, FG))
            .compact()
            .disabled(!can_next)
            .on_press(|s: &mut AppState| s.music_control("next"));

        row()
            .gap(2.0)
            .center_y()
            .child(prev_btn)
            .child(toggle_btn)
            .child(next_btn)
    } else {
        row().center_y().child(toggle_btn)
    };

    let lcd_w: f32 = if full { 132.0 } else { 80.0 };
    let mut seek_bar = mini_seek_track(lcd_w, progress, s.chrome.mini_dragging_seek, !can_seek);
    if can_seek {
        seek_bar = seek_bar.on_drag(move |s: &mut AppState, d, _| {
            let frac = slider_drag_fraction(d, progress);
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

    let track_btn = row()
        .key("mini-open-music")
        .role("button")
        .label(format!("Open Music: {} by {}", track.title, track.artist))
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .h(18.0)
        .w(lcd_w)
        .gap(6.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .on_press(|s: &mut AppState| s.switch_room(Room::Music))
        .child(
            text(track.title.clone())
                .font(type_control())
                .color(FG)
                .truncate(),
        )
        .children((full && !track.artist.is_empty()).then(|| {
            text(track.artist.clone())
                .font(type_small())
                .color(glass_secondary())
                .truncate()
                .grow(1.0)
                .min_w(0.0)
        }));

    let art_btn = el()
        .key("mini-open-music-art")
        .role("button")
        .label("Open Music")
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(24.0, 24.0)
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .center()
        .on_press(|s: &mut AppState| s.switch_room(Room::Music))
        .child(thumb);

    let lcd = row()
        .h(32.0)
        .gap(8.0)
        .pr(if full { 6.0 } else { 4.0 })
        .center_y()
        .child(art_btn)
        .child(col().w(lcd_w).gap(0.0).child(track_btn).child(seek_bar));

    let volume = if full {
        let vol_slider = crate::shell::mini_volume_slider(s, "mini-volume-slider", 52.0);
        row()
            .gap(4.0)
            .center_y()
            .child(mute_btn)
            .child(vol_slider)
            .child(
                text(format!("{vol_pct}%"))
                    .font(type_small().features("'tnum' 1"))
                    .color(glass_secondary())
                    .w(28.0),
            )
    } else {
        row().center_y().child(mute_btn)
    };

    Some(
        glass_capsule("music-mini-player")
            .px(if full { 6.0 } else { 5.0 })
            .gap(6.0)
            .on_hover_change(|s: &mut AppState, inside, _| {
                if inside {
                    s.warm_music();
                }
            })
            .child(controls)
            .child(lcd)
            .child(volume),
    )
}

pub fn handle_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.room != Room::Music || s.media.music_room_state != MusicRoomState::Running {
        return false;
    }
    if ev.mods.logo {
        return false;
    }
    if ev.key == Key::Escape {
        if s.media.music_menu.is_some() {
            s.media.music_menu = None;
            return true;
        }
        if s.media.music_playlist_sheet.is_some() {
            s.media.music_playlist_sheet = None;
            return true;
        }
        if s.media.music_folder_naming.is_some() {
            s.media.music_folder_naming = None;
            return true;
        }
        if s.media.music_immersion {
            close_music_immersion(s, tx);
            return true;
        }
        if s.media.music_panel.is_some() {
            s.media.music_panel = None;
            return true;
        }
        return false;
    }
    if s.media.music_playlist_sheet.is_some()
        || s.media.music_folder_naming.is_some()
        || s.media.music_menu.is_some()
    {
        return false;
    }

    if s.media.music_immersion && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.shift {
        match ev.key {
            Key::Up => {
                s.music_step_volume_pct(5);
                return true;
            }
            Key::Down => {
                s.music_step_volume_pct(-5);
                return true;
            }
            _ => {}
        }
    }

    let ctrl = ev.mods.ctrl || ev.mods.cmd;
    let alt = ev.mods.alt;
    let shift = ev.mods.shift;
    let text_char = match &ev.key {
        Key::Text(t) if t.chars().count() == 1 => t.chars().next(),
        Key::Command(c) => Some(*c),
        _ => None,
    };
    let upper = text_char.map(|c| c.to_ascii_uppercase());

    if !ctrl && !alt && !shift && upper == Some('F') {
        if s.media.music_immersion {
            close_music_immersion(s, tx);
        } else {
            open_music_immersion(s, tx, "music-immersion");
        }
        return true;
    }

    if !ctrl && !alt && !shift && text_char == Some(' ') {
        s.music_control("toggle");
        return true;
    }

    if ctrl && !alt && !shift {
        match ev.key {
            Key::Right => {
                s.music_control("next");
                return true;
            }
            Key::Left => {
                s.music_control("previous");
                return true;
            }
            _ => {}
        }
    }

    match s.media.music_service {
        MusicService::Spotify => {
            if shift && !ctrl && !alt {
                match ev.key {
                    Key::Right => return s.music_seek_by_ms(5000.0),
                    Key::Left => return s.music_seek_by_ms(-5000.0),
                    _ => {}
                }
            }
            if ctrl && !alt && !shift {
                match ev.key {
                    Key::Up => {
                        s.music_step_volume_pct(10);
                        return true;
                    }
                    Key::Down => {
                        s.music_step_volume_pct(-10);
                        return true;
                    }
                    _ => {}
                }
                match upper {
                    Some('S') => {
                        s.music_toggle_shuffle();
                        return true;
                    }
                    Some('R') => {
                        s.music_cycle_repeat();
                        return true;
                    }
                    Some('N') => {
                        s.music_start_new_playlist(None);
                        return true;
                    }
                    Some('L') => {
                        tx.focus("music-search-input", true);
                        return true;
                    }
                    _ => {}
                }
            }
            if ctrl && shift && !alt && upper == Some('N') {
                s.music_start_create_folder();
                return true;
            }
            if alt && shift && !ctrl {
                match upper {
                    Some('B') => {
                        s.music_toggle_like();
                        return true;
                    }
                    Some('H') => {
                        s.music_reset_nav(MusicNav::Home);
                        return true;
                    }
                    Some('S') => {
                        s.music_reset_nav(MusicNav::Songs);
                        return true;
                    }
                    Some('Q') => {
                        s.music_open_panel(MusicPanel::Queue);
                        return true;
                    }
                    Some('J') => {
                        s.music_open_panel(MusicPanel::NowPlaying);
                        return true;
                    }
                    Some('D') => {
                        s.music_open_panel(MusicPanel::Devices);
                        return true;
                    }
                    _ => {}
                }
            }
            if alt && !ctrl && !shift && ev.key == Key::Left {
                s.music_go_back();
                return true;
            }
        }
        MusicService::Apple => {
            if ctrl && !alt && !shift {
                match upper {
                    Some('F') => {
                        tx.focus("music-search-input", true);
                        return true;
                    }
                    Some('L') => {
                        s.music_open_panel(MusicPanel::NowPlaying);
                        return true;
                    }
                    Some('[') => {
                        s.music_go_back();
                        return true;
                    }
                    _ => {}
                }
            }
        }
        MusicService::YouTube => {
            if ctrl && !alt && !shift {
                match upper {
                    Some('F') => {
                        tx.focus("music-search-input", true);
                        return true;
                    }
                    Some('L') => {
                        s.music_open_panel(MusicPanel::NowPlaying);
                        return true;
                    }
                    Some('[') => {
                        s.music_go_back();
                        return true;
                    }
                    _ => {}
                }
            }
            if !ctrl && !alt {
                match text_char {
                    Some('+' | '=') => {
                        s.music_toggle_like();
                        return true;
                    }
                    Some('-' | '_') => {
                        s.music_toggle_dislike();
                        return true;
                    }
                    Some('/') => {
                        tx.focus("music-search-input", true);
                        return true;
                    }
                    _ => {}
                }
                if !shift {
                    match upper {
                        Some('K') => {
                            s.music_control("toggle");
                            return true;
                        }
                        Some('N') => {
                            s.music_control("next");
                            return true;
                        }
                        Some('P') => {
                            s.music_control("previous");
                            return true;
                        }
                        Some('J') => return s.music_seek_by_ms(-10_000.0),
                        Some('L') => return s.music_seek_by_ms(10_000.0),
                        Some('S') => {
                            s.music_toggle_shuffle();
                            return true;
                        }
                        Some('R') => {
                            s.music_cycle_repeat();
                            return true;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell;
    use rune::{Env, Mods, Runtime};

    #[test]
    fn music_home_pills_equal_width_and_shelf_cadence() {
        let mut state = AppState::default();
        state.room = Room::Music;
        state.settings.text_size = Some("small".into());
        if let Some(pill) = state.media.music_recent.get_mut(5) {
            pill.title = "Ultimate Pitch Perfect (Original Motion Picture Soundtrack)".into();
        }
        let sample_section = state.media.music_home_sections[0].clone();
        state.media.music_home_sections = vec![
            PlayerSection {
                title: "Best new songs".into(),
                ..sample_section.clone()
            },
            PlayerSection {
                title: "New this week".into(),
                ..sample_section.clone()
            },
            PlayerSection {
                title: "Recent releases".into(),
                ..sample_section
            },
        ];

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let p0 = rt.find("music-recent-0").expect("pill 0");
        let p1 = rt.find("music-recent-1").expect("pill 1");
        let p2 = rt.find("music-recent-2").expect("pill 2");
        let p3 = rt.find("music-recent-3").expect("pill 3");
        let pitch_01 = p1.0 - p0.0;
        let pitch_12 = p2.0 - p1.0;
        let pitch_23 = p3.0 - p2.0;
        assert!(
            (p0.0 - 508.5).abs() <= 1.5
                && (pitch_01 - 395.0).abs() <= 1.5
                && (pitch_12 - 395.0).abs() <= 1.5
                && (pitch_23 - 395.0).abs() <= 1.5,
            "pills drifted horizontally: p0={p0:?} p1={p1:?} p2={p2:?} p3={p3:?}"
        );

        let c0 = rt.find("music-card-0-0").expect("shelf 0 card 0");
        let c1 = rt.find("music-card-1-0").expect("shelf 1 card 0");
        let c2 = rt.find("music-card-2-0").expect("shelf 2 card 0");
        let shelf_01 = c1.1 - c0.1;
        let shelf_12 = c2.1 - c1.1;
        assert!(
            (c0.0 - c1.0).abs() <= 1.0
                && (c1.0 - c2.0).abs() <= 1.0
                && shelf_01 > 200.0
                && (shelf_12 - shelf_01).abs() <= 1.0,
            "shelf vertical alignment drifted: c0={c0:?} c1={c1:?} c2={c2:?} d01={shelf_01} d12={shelf_12}"
        );
    }

    #[test]
    fn music_sidebar_labels_align_and_toolbar_shows_section_title() {
        let mut state = AppState::default();
        state.room = Room::Music;

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let nav_text = rt.find("music-nav-home-text").expect("nav home text");
        let lib_text = rt.find("music-lib-0-text").expect("library item 0 text");
        assert!(
            (nav_text.0 - lib_text.0).abs() <= 0.5,
            "sidebar text column jumped: nav={nav_text:?} lib={lib_text:?}"
        );

        let title = rt.find("music-section-title").expect("section title");
        let search = rt.find("music-search-box").expect("search box");
        assert!(
            title.0 < search.0 && (title.1 - search.1).abs() <= 4.0,
            "toolbar title not aligned with search: title={title:?} search={search:?}"
        );
    }

    #[test]
    fn mini_player_stays_visible_when_capture_or_library_menu_opens() {
        for capture in [true, false] {
            let mut state = AppState::default();
            state.room = Room::Library;
            state.mini_bar_slot = crate::state::MiniBarSlot::Inline;
            state.media.playback = Some(exo_rpc::MusicPlayback {
                status: "playing".into(),
                title: "Track".into(),
                artist: "Artist".into(),
                ..Default::default()
            });
            state.capture_menu_open = capture;
            state.library_more_open = !capture;

            assert!(mini_player(&state, 1.0, crate::state::MiniBarSlot::Inline).is_some());

            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.frame(0.0);
            assert!(rt.find("music-mini-player").is_some());
            let glass_draws = rt
                .instances
                .iter()
                .filter(|i| i.params[1] == rune::render::KIND_LIQUID_GLASS)
                .count();
            assert!(
                glass_draws <= 10,
                "mini-player with a menu open: {glass_draws} Liquid Glass draws, bound 10"
            );
        }
    }

    #[test]
    fn mini_player_sliders_rest_as_bars_and_reveal_the_thumb_on_hover() {
        let mut state = AppState::default();
        state.room = Room::Library;
        state.mini_bar_slot = crate::state::MiniBarSlot::Inline;
        state.media.music_volume = 0.5;
        state.media.playback = Some(exo_rpc::MusicPlayback {
            status: "playing".into(),
            title: "Track".into(),
            artist: "Artist".into(),
            position_ms: Some(60_000),
            duration_ms: Some(240_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            ..Default::default()
        });
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        let settle = |rt: &mut Runtime<AppState>| {
            for _ in 0..40 {
                rt.frame(1.0 / 60.0);
            }
        };
        settle(&mut rt);

        let (seek, _) = rt.presented("mini-seek").expect("mini seek");
        assert_eq!(seek[3], MINI_SEEK_HIT);
        assert_eq!(rt.presented("mini-seek/thumb").expect("seek thumb").1, 0.0);
        assert_eq!(
            rt.presented("mini-seek/bar").expect("seek bar").0[3],
            SLIDER_TRACK
        );
        if rt.find("mini-volume-slider").is_some() {
            assert_eq!(
                rt.presented("mini-volume-slider/thumb")
                    .expect("volume thumb")
                    .1,
                0.0
            );
        }
        let title_before = rt.presented("mini-open-music").expect("title").0;
        assert!(
            title_before[1] + title_before[3] <= seek[1] + 0.1,
            "mini-seek {seek:?} overlapped mini-open-music {title_before:?}"
        );

        let y = seek[1] + seek[3] * 0.5;
        rt.pointer_move(seek[0] + seek[2] * 0.75, y);
        settle(&mut rt);
        assert!((rt.presented("mini-seek/thumb").expect("seek thumb").1 - 1.0).abs() < 1e-3);
        assert_eq!(
            rt.presented("mini-open-music").expect("title").0,
            title_before
        );
        assert_eq!(rt.presented("mini-seek").expect("mini seek").0, seek);

        rt.pointer_down(seek[0] + seek[2] * 0.75, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(seek[0] + seek[2] * 0.75, y);
        settle(&mut rt);
        let pos = rt
            .state
            .media
            .playback
            .as_ref()
            .and_then(|p| p.position_ms)
            .expect("position");
        assert!((pos - 180_000).abs() <= 1_000, "seeked to {pos}");

        let tx = title_before[0] + 10.0;
        let ty = title_before[1] + title_before[3] - 2.0;
        rt.pointer_move(tx, ty);
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        rt.frame(2.0);
        assert_eq!(rt.state.room, Room::Music);
        let pos_after_title_click = rt
            .state
            .media
            .playback
            .as_ref()
            .and_then(|p| p.position_ms)
            .expect("position after title click");
        assert_eq!(pos_after_title_click, pos);
    }

    #[test]
    fn music_scroll_containers_clear_floating_transport_bar() {
        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_nav = MusicNav::Songs;
        s.media.music_songs_loaded = true;
        s.media.music_songs_total = 30;
        let tracks: Vec<exo_rpc::PlayerTrack> = (0..30)
            .map(|i| exo_rpc::PlayerTrack {
                uri: format!("spotify:track:{i}"),
                uid: format!("uid-{i}"),
                title: format!("Track {i}"),
                artists: vec![exo_rpc::PlayerArtist {
                    uri: "spotify:artist:0".into(),
                    name: "Artist".into(),
                }],
                duration_ms: 200_000.0,
                playable: true,
                ..Default::default()
            })
            .collect();
        s.media.music_songs_tracks = tracks.clone();
        s.media.music_library_loaded = true;
        s.media.music_library = (0..25)
            .map(|i| exo_rpc::PlayerCard {
                uri: format!("spotify:playlist:{i}"),
                title: format!("Playlist {i}"),
                kind: "playlist".into(),
                ..Default::default()
            })
            .collect();
        s.media.music_panel = Some(MusicPanel::Queue);
        s.media.music_queue_data = Some(exo_rpc::PlayerViewData {
            queued: tracks,
            ..Default::default()
        });

        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (bar, _) = rt.presented("music-transport-bar").expect("transport bar");
        let (main_scroll, _) = rt.presented("music-main-scroll").expect("main scroll");
        for _ in 0..30 {
            rt.wheel_xy(
                main_scroll[0] + main_scroll[2] * 0.5,
                main_scroll[1] + main_scroll[3] * 0.5,
                0.0,
                -400.0,
            );
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(2.0);
        let (last_track, _) = rt.presented("music-song-row-29").expect("last track row");
        assert!(
            last_track[1] + last_track[3] <= bar[1] + 0.5,
            "last main row {last_track:?} covered by transport bar {bar:?}"
        );

        let (lib_scroll, _) = rt.presented("music-library-scroll").expect("lib scroll");
        for _ in 0..30 {
            rt.wheel_xy(
                lib_scroll[0] + lib_scroll[2] * 0.5,
                lib_scroll[1] + lib_scroll[3] * 0.5,
                0.0,
                -400.0,
            );
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(3.0);
        let (last_lib, _) = rt.presented("music-lib-24").expect("last sidebar playlist");
        assert!(
            last_lib[1] + last_lib[3] <= bar[1] + 0.5,
            "last sidebar row {last_lib:?} covered by transport bar height {bar:?}"
        );

        let (side_panel, _) = rt.presented("music-side-panel").expect("side panel");
        assert!(
            side_panel[1] + side_panel[3] <= bar[1] + 0.5,
            "side panel {side_panel:?} overlapped transport bar {bar:?}"
        );
        let (panel_scroll, _) = rt.presented("music-panel-scroll").expect("panel scroll");
        for _ in 0..30 {
            rt.wheel_xy(
                panel_scroll[0] + panel_scroll[2] * 0.5,
                panel_scroll[1] + panel_scroll[3] * 0.5,
                0.0,
                -400.0,
            );
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(4.0);
        let (last_q, _) = rt.presented("music-q-item-29").expect("last queue item");
        assert!(
            last_q[1] + last_q[3] <= side_panel[1] + side_panel[3] + 0.5
                && last_q[1] + last_q[3] <= bar[1] + 0.5,
            "last queue row {last_q:?} covered by side panel {side_panel:?} or bar {bar:?}"
        );
    }

    #[test]
    fn music_shortcuts_cover_spotify_youtube_and_immersive() {
        let mut state = AppState::default();
        state.room = Room::Music;
        state.media.music_service = MusicService::Spotify;
        state.media.music_room_state = MusicRoomState::Running;
        state.media.music_can_shuffle = true;
        state.media.music_can_repeat = true;

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.on_key = Some(handle_key);
        rt.frame(0.0);

        rt.key(KeyEvent {
            key: Key::Text("f".into()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.media.music_immersion);

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.media.music_immersion);

        rt.key(KeyEvent {
            key: Key::Command('s'),
            mods: Mods {
                ctrl: true,
                cmd: true,
                ..Mods::default()
            },
        });
        rt.frame(3.0 / 60.0);
        assert!(rt.state.media.music_shuffle);

        rt.key(KeyEvent {
            key: Key::Text("q".into()),
            mods: Mods {
                alt: true,
                shift: true,
                ..Mods::default()
            },
        });
        rt.frame(4.0 / 60.0);
        assert_eq!(rt.state.media.music_panel, Some(MusicPanel::Queue));

        rt.state.media.music_service = MusicService::YouTube;
        rt.key(KeyEvent {
            key: Key::Text("r".into()),
            mods: Mods::default(),
        });
        rt.frame(5.0 / 60.0);
        assert_eq!(rt.state.media.music_repeat, 1);
    }

    #[test]
    fn signed_out_music_room_shows_signin_and_change_service() {
        let mut state = AppState::default();
        state.room = Room::Music;
        state.media.music_service = MusicService::Apple;
        state.media.music_room_state = MusicRoomState::SignedOut;

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("music-sign-in-btn").is_some());
        assert!(rt.find("music-change-service").is_some());

        let (x, y) = rt.find("music-change-service").expect("change service");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.settings_open);
        assert_eq!(rt.state.room, Room::Music);
        assert_eq!(
            rt.state.pc.settings_section,
            crate::pc_state::SettingsSection::General
        );
    }

    #[test]
    fn immersion_view_renders_living_eq_karaoke_and_zero_backdrop_blur() {
        use exo_rpc::{LyricsLine, LyricsWord, MusicPlayback};
        use rune::render::KIND_BACKDROP_BLUR;

        let mut state = AppState::default();
        state.room = Room::Music;
        state.media.music_room_state = MusicRoomState::Running;
        state.media.music_immersion = true;
        state.media.music_track_uri = "am:songs:1".into();
        state.media.music_player_title = Some("Starlight".into());
        state.media.music_clock_s = 1.5;
        state.media.music_playback_anchor_s = 0.0;
        state.media.playback = Some(MusicPlayback {
            title: "Starlight".into(),
            artist: "Muse".into(),
            status: "playing".into(),
            position_ms: Some(2500),
            duration_ms: Some(240_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            ..Default::default()
        });
        state.media.music_lyrics_synced = true;
        state.media.music_lyrics_lines = vec![
            LyricsLine {
                start: 1000.0,
                text: "Far away".into(),
                words: vec![
                    LyricsWord {
                        start: 1000.0,
                        end: 2000.0,
                        text: "Far".into(),
                        bg: false,
                    },
                    LyricsWord {
                        start: 2000.0,
                        end: 3500.0,
                        text: "away".into(),
                        bg: false,
                    },
                ],
                agent: None,
            },
            LyricsLine {
                start: 6000.0,
                text: "This ship is taking me".into(),
                words: vec![],
                agent: None,
            },
        ];

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.presented("music-immersion-room").is_some());
        assert!(rt.presented("music-immersion-eq").is_some());
        assert!(rt.presented("music-immersion-controls").is_some());
        assert!(rt.presented("music-lyric-0").is_some());
        let blurs = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
            .count();
        assert_eq!(
            blurs, 0,
            "immersive music player should use zero backdrop blurs"
        );
        let glass_count = rt.liquid_glass_frame().shapes.len();
        assert!(
            (2..=exo_kit::EXO_MAX_BACKDROP_BLURS).contains(&glass_count),
            "expected real Liquid Glass controls in immersive mode, got {glass_count}"
        );
    }

    #[test]
    fn home_card_play_buttons_play_without_opening_card() {
        let mut state = AppState::default();
        state.room = Room::Music;
        state.media.music_room_state = MusicRoomState::Running;
        state.media.music_nav = MusicNav::Home;
        state.media.music_recent = vec![PlayerCard {
            uri: "am:playlists:pl.recent-0".into(),
            kind: "playlist".into(),
            title: "Midnight Focus".into(),
            subtitle: "Playlist".into(),
            image: String::new(),
            ..Default::default()
        }];
        state.media.music_home_sections = vec![PlayerSection {
            title: "Made for you".into(),
            more: None,
            items: vec![
                PlayerCard {
                    uri: "am:albums:1440935467".into(),
                    kind: "album".into(),
                    title: "Currents".into(),
                    subtitle: "Tame Impala".into(),
                    image: String::new(),
                    ..Default::default()
                },
                PlayerCard {
                    uri: "am:stations:ra.12345".into(),
                    kind: "station".into(),
                    title: "Discovery Station".into(),
                    subtitle: "Station".into(),
                    image: String::new(),
                    ..Default::default()
                },
            ],
        }];

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (rx, ry) = rt
            .find("music-recent-play-0")
            .expect("music-recent-play-0 button");
        rt.pointer_move(rx, ry);
        rt.pointer_down(rx, ry);
        rt.pointer_up(rx, ry);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.media.music_nav, MusicNav::Home);
        assert_eq!(
            rt.state.media.music_last_play_request.as_deref(),
            Some("am:playlists:pl.recent-0")
        );

        let (cx, cy) = rt
            .find("music-card-play-0-0")
            .expect("music-card-play-0-0 button");
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(3.0 / 60.0);
        assert_eq!(rt.state.media.music_nav, MusicNav::Home);
        assert_eq!(
            rt.state.media.music_last_play_request.as_deref(),
            Some("am:albums:1440935467")
        );

        let (sx, sy) = rt
            .find("music-card-play-0-1")
            .expect("music-card-play-0-1 button");
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(4.0 / 60.0);
        assert_eq!(rt.state.media.music_nav, MusicNav::Home);
        assert_eq!(
            rt.state.media.music_last_play_request.as_deref(),
            Some("am:stations:ra.12345")
        );

        let (rect, _) = rt.presented("music-recent-0").expect("music-recent-0 rect");
        let open_x = rect[0] + 24.0;
        let open_y = rect[1] + rect[3] * 0.5;
        rt.pointer_move(open_x, open_y);
        rt.pointer_down(open_x, open_y);
        rt.pointer_up(open_x, open_y);
        rt.frame(5.0 / 60.0);
        assert!(
            matches!(rt.state.media.music_nav, MusicNav::Collection { ref uri, .. } if uri == "am:playlists:pl.recent-0"),
            "clicking recent tile body should open collection, got {:?}",
            rt.state.media.music_nav
        );
    }

    #[test]
    fn immersion_view_never_clips_buttons_or_lyrics_at_720p_and_1080p() {
        use exo_rpc::{LyricsLine, MusicPlayback};

        for (w, h) in [(1280.0f32, 720.0f32), (1920.0f32, 1080.0f32)] {
            let mut state = AppState::default();
            state.room = Room::Music;
            state.media.music_service = MusicService::YouTube;
            state.media.music_room_state = MusicRoomState::Running;
            state.media.music_immersion = true;
            state.media.music_can_shuffle = true;
            state.media.music_can_repeat = true;
            state.media.music_track_uri = "yt:video:abc123".into();
            state.media.music_player_title = Some("A Very Long Immersive Track Title".into());
            state.media.playback = Some(MusicPlayback {
                title: "A Very Long Immersive Track Title".into(),
                artist: "Artist Name".into(),
                status: "playing".into(),
                position_ms: Some(15_000),
                duration_ms: Some(210_000),
                can_seek: true,
                can_play: true,
                can_pause: true,
                can_prev: true,
                can_next: true,
                ..Default::default()
            });
            state.media.music_lyrics_synced = true;
            state.media.music_lyrics_lines = (0..18)
                .map(|i| LyricsLine {
                    start: (i as f64) * 4000.0,
                    text: format!(
                        "Line {i}: This is a longer lyric line that wraps cleanly inside the lyrics column without clipping"
                    ),
                    words: vec![],
                    agent: None,
                })
                .collect();

            let mut rt = Runtime::new(state, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0);

            let (controls, _) = rt
                .presented("music-immersion-controls")
                .expect("controls dock");
            let (volume, _) = rt.presented("music-immersion-volume").expect("volume dock");
            let (lyrics, _) = rt
                .presented("music-immersion-lyrics")
                .expect("lyrics viewport");

            assert!(
                controls[0] >= 0.0
                    && controls[0] + controls[2] <= w + 0.5
                    && controls[1] + controls[3] <= h + 0.5,
                "{w}x{h}: controls dock clipped outside viewport: {controls:?}"
            );
            assert!(
                volume[0] >= 0.0
                    && volume[0] + volume[2] <= w + 0.5
                    && volume[1] + volume[3] <= h + 0.5,
                "{w}x{h}: volume dock clipped outside viewport: {volume:?}"
            );
            assert!(
                volume[1] >= controls[1] + controls[3] - 0.5,
                "{w}x{h}: volume dock overlaps controls dock: controls={controls:?} volume={volume:?}"
            );
            assert!(
                lyrics[0] >= controls[0] + controls[2] - 0.5
                    && lyrics[0] + lyrics[2] <= w + 0.5
                    && lyrics[1] >= TITLEBAR_HEIGHT
                    && lyrics[1] + lyrics[3] <= h + 0.5
                    && lyrics[3] >= 360.0,
                "{w}x{h}: lyrics viewport mis-sized or clipped: lyrics={lyrics:?} controls={controls:?}"
            );

            let button_keys = [
                "music-immersion-like",
                "music-immersion-dislike",
                "music-immersion-shuffle",
                "music-immersion-prev",
                "music-immersion-toggle",
                "music-immersion-next",
                "music-immersion-repeat",
                "music-immersion-close",
            ];
            let mut rects = Vec::new();
            for key in button_keys {
                let (r, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{w}x{h}: missing button {key}"));
                assert!(
                    r[0] >= controls[0] - 0.5
                        && r[0] + r[2] <= controls[0] + controls[2] + 0.5
                        && r[1] >= controls[1] - 0.5
                        && r[1] + r[3] <= controls[1] + controls[3] + 0.5,
                    "{w}x{h}: button {key} clipped outside controls pill: btn={r:?} pill={controls:?}"
                );
                rects.push((key, r));
            }
            for pair in rects.windows(2) {
                let (k0, r0) = pair[0];
                let (k1, r1) = pair[1];
                assert!(
                    r0[0] + r0[2] <= r1[0] + 0.5,
                    "{w}x{h}: buttons overlap: {k0}={r0:?} vs {k1}={r1:?}"
                );
            }

            let (lyric0, _) = rt.presented("music-lyric-0").expect("music-lyric-0");
            assert!(
                lyric0[0] >= lyrics[0] - 0.5
                    && lyric0[0] + lyric0[2] <= lyrics[0] + lyrics[2] + 0.5,
                "{w}x{h}: lyric row clipped horizontally: row={lyric0:?} viewport={lyrics:?}"
            );
        }
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_visual_proof_screenshots() {
        use exo_rpc::{LyricsLine, LyricsWord, MusicPlayback};
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        use std::path::PathBuf;

        let out_dir = PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

        let mut capture = |name: &str, state: AppState, w: u32, h: u32| {
            let mut rt = Runtime::new(
                state,
                shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(rune::GlassPolicy::Glass);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0);

            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                .expect("save proof png");
        };

        capture(
            "proof-v4-library-home.png",
            AppState::with_demo_games(),
            1280,
            720,
        );

        let mut game_state = AppState::with_demo_games();
        game_state.games[0].last_played_utc = Some("2026-11-25T18:00:00Z".into());
        game_state.open_game_page("demo:cyberpunk");
        capture("proof-v4-game-page.png", game_state, 1280, 900);

        let mut music_home = AppState::default();
        music_home.room = Room::Music;
        music_home.media.music_room_state = MusicRoomState::Running;
        music_home.media.music_nav = MusicNav::Home;
        music_home.media.playback = Some(MusicPlayback {
            title: "Starlight".into(),
            artist: "Muse".into(),
            status: "playing".into(),
            position_ms: Some(48_000),
            duration_ms: Some(240_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            can_prev: true,
            can_next: true,
            ..Default::default()
        });
        capture("proof-v4-music-home.png", music_home, 1280, 720);

        let make_immersion = || {
            let mut st = AppState::default();
            st.room = Room::Music;
            st.media.music_service = MusicService::YouTube;
            st.media.music_room_state = MusicRoomState::Running;
            st.media.music_immersion = true;
            st.media.music_can_shuffle = true;
            st.media.music_can_repeat = true;
            st.media.music_track_uri = "yt:video:starlight".into();
            st.media.music_player_title = Some("Starlight".into());
            st.media.music_clock_s = 1.5;
            st.media.music_playback_anchor_s = 0.0;
            st.media.playback = Some(MusicPlayback {
                title: "Starlight".into(),
                artist: "Muse".into(),
                status: "playing".into(),
                position_ms: Some(12_500),
                duration_ms: Some(240_000),
                can_seek: true,
                can_play: true,
                can_pause: true,
                can_prev: true,
                can_next: true,
                ..Default::default()
            });
            st.media.music_lyrics_synced = true;
            st.media.music_lyrics_lines = vec![
                LyricsLine {
                    start: 2000.0,
                    text: "Far away, this ship is taking me far away".into(),
                    words: vec![],
                    agent: None,
                },
                LyricsLine {
                    start: 7000.0,
                    text: "Far away from the memories of the people who care if I live or die"
                        .into(),
                    words: vec![],
                    agent: None,
                },
                LyricsLine {
                    start: 11_000.0,
                    text: "Starlight, I will be chasing a starlight".into(),
                    words: vec![
                        LyricsWord {
                            start: 11_000.0,
                            end: 12_000.0,
                            text: "Starlight,".into(),
                            bg: false,
                        },
                        LyricsWord {
                            start: 12_000.0,
                            end: 12_400.0,
                            text: "I".into(),
                            bg: false,
                        },
                        LyricsWord {
                            start: 12_400.0,
                            end: 12_800.0,
                            text: "will".into(),
                            bg: false,
                        },
                        LyricsWord {
                            start: 12_800.0,
                            end: 13_100.0,
                            text: "be".into(),
                            bg: false,
                        },
                        LyricsWord {
                            start: 13_100.0,
                            end: 13_800.0,
                            text: "chasing".into(),
                            bg: false,
                        },
                        LyricsWord {
                            start: 13_800.0,
                            end: 14_100.0,
                            text: "a".into(),
                            bg: false,
                        },
                        LyricsWord {
                            start: 14_100.0,
                            end: 15_000.0,
                            text: "starlight".into(),
                            bg: false,
                        },
                    ],
                    agent: None,
                },
                LyricsLine {
                    start: 16_000.0,
                    text: "Until the end of my life, I don't know if it's worth it anymore".into(),
                    words: vec![],
                    agent: None,
                },
                LyricsLine {
                    start: 22_000.0,
                    text: "Hold you in my arms, I just wanted to hold you in my arms".into(),
                    words: vec![],
                    agent: None,
                },
                LyricsLine {
                    start: 28_000.0,
                    text: "My life, you electrify my life".into(),
                    words: vec![],
                    agent: None,
                },
            ];
            st
        };
        capture(
            "proof-v4-music-immersion-720p.png",
            make_immersion(),
            1280,
            720,
        );
        capture(
            "proof-v4-music-immersion-1080p.png",
            make_immersion(),
            1920,
            1080,
        );
    }

    #[test]
    fn disabled_music_controls_ignore_clicks() {
        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.playback = None;
        s.media.music_can_shuffle = false;
        s.media.music_can_repeat = false;
        s.media.music_nav = MusicNav::Songs;
        s.media.music_songs_loaded = true;
        s.media.music_songs_tracks.clear();
        s.media.music_panel = Some(MusicPanel::Jam);
        s.media.music_jam_loaded = true;
        s.media.music_jam_busy = true;

        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        for key in [
            "music-shuffle",
            "music-prev",
            "music-toggle",
            "music-next",
            "music-repeat",
            "music-songs-play",
            "music-jam-start",
        ] {
            let (x, y) = rt
                .find(key)
                .unwrap_or_else(|| panic!("expected disabled control {key}"));
            let info = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing element info for {key}"));
            assert!(
                !info.focusable,
                "{key} should not be focusable when disabled"
            );
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.state.media.music_shuffle);
        assert_eq!(rt.state.media.music_repeat, 0);
        assert!(rt.state.media.music_last_play_request.is_none());

        rt.state.media.music_playlist_sheet = Some(crate::media_state::PlaylistSheetState {
            uri: None,
            orig_title: String::new(),
            orig_desc: String::new(),
            orig_privacy: None,
            name_edit: rune::TextEdit::new("   "),
            desc_edit: rune::TextEdit::new(""),
            privacy: None,
            image_url: String::new(),
            cover_data_url: None,
            cover_preview: None,
            track_uri: None,
            folder_uri: None,
            return_focus: Some("music-lib-create".into()),
            busy: false,
            error: None,
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let save_info = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("music-sheet-save"))
            .expect("music-sheet-save");
        assert!(
            !save_info.focusable,
            "blank-name save button should be disabled"
        );
        let (sx, sy) = rt.find("music-sheet-save").expect("save pos");
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state
                .media
                .music_playlist_sheet
                .as_ref()
                .is_some_and(|sh| !sh.busy),
            "clicking disabled save button must not start saving"
        );
    }

    #[test]
    fn music_toggles_menus_and_keyboard_targets() {
        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_track_uri = "spotify:track:1".into();
        s.media.music_liked = true;
        s.media.music_shuffle = true;
        s.media.music_repeat = 1;
        s.media.music_muted = true;
        s.media.music_can_shuffle = true;
        s.media.music_can_repeat = true;
        s.media.music_panel = Some(MusicPanel::NowPlaying);
        s.media.music_nav = MusicNav::Songs;
        s.media.music_songs_loaded = true;
        s.media.music_songs_total = 1;
        s.media.music_songs_sorts = vec![exo_rpc::PlayerOption {
            id: "recent".into(),
            name: "Recently added".into(),
            ..Default::default()
        }];
        s.media.music_songs_sort = "recent".into();
        s.media.music_songs_tracks = vec![exo_rpc::PlayerTrack {
            uri: "spotify:track:1".into(),
            uid: "u1".into(),
            title: "Starlight".into(),
            artists: vec![exo_rpc::PlayerArtist {
                uri: "spotify:artist:1".into(),
                name: "Muse".into(),
            }],
            album: Some(exo_rpc::PlayerAlbumRef {
                uri: "spotify:album:1".into(),
                name: "Black Holes".into(),
            }),
            duration_ms: 240_000.0,
            playable: true,
            ..Default::default()
        }];
        s.media.music_library = vec![PlayerCard {
            uri: "spotify:playlist:0".into(),
            title: "Focus".into(),
            kind: "playlist".into(),
            ..Default::default()
        }];
        s.media.music_lyrics_synced = true;
        s.media.music_lyrics_lines = vec![exo_rpc::LyricsLine {
            start: 1000.0,
            text: "Far away".into(),
            words: vec![],
            agent: None,
        }];
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "Starlight".into(),
            artist: "Muse".into(),
            status: "playing".into(),
            position_ms: Some(1500),
            duration_ms: Some(240_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            ..Default::default()
        });

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let elems = rt.elements();
        for key in [
            "music-lib-play-0",
            "music-lib-0-more",
            "music-song-row-artist-0",
            "music-song-row-album-0",
            "music-lyric-0",
        ] {
            let info = elems
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"));
            assert!(info.focusable, "{key} must be keyboard focusable");
            assert!(
                info.rect[2] >= 24.0 && info.rect[3] >= 24.0,
                "{key} target too small: {:?}",
                info.rect
            );
        }

        let more_closed = elems
            .iter()
            .find(|e| e.key.as_deref() == Some("music-more"))
            .expect("music-more");
        assert_eq!(more_closed.expanded, Some(false));

        let a11y_str = rt.a11y_json();
        for key in [
            "music-bar-like",
            "music-shuffle",
            "music-repeat",
            "music-mute",
            "music-panel-np",
        ] {
            let needle = format!("{key}\",\"pr\":\"true\"");
            assert!(
                a11y_str.contains(&needle),
                "expected pressed/checked a11y state for {key}: {a11y_str}"
            );
        }
        for key in ["music-panel-queue", "music-immersion"] {
            let needle = format!("{key}\",\"pr\":\"false\"");
            assert!(
                a11y_str.contains(&needle),
                "expected unchecked a11y state for {key}: {a11y_str}"
            );
        }

        let (mx, my) = rt.find("music-more").expect("music-more pos");
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(1.0 / 60.0);
        let more_open = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("music-more"))
            .expect("music-more open");
        assert_eq!(more_open.expanded, Some(true));

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.media.music_menu.is_none());
        let more_after = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("music-more"))
            .expect("music-more after escape");
        assert_eq!(more_after.expanded, Some(false));
        assert!(
            more_after.focused,
            "closing music menu should return focus to its trigger"
        );

        rt.update(|st, _| {
            st.room = Room::Library;
            st.mini_bar_slot = crate::state::MiniBarSlot::Inline;
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0);
        let mini_art = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("mini-open-music-art"))
            .expect("mini-open-music-art");
        assert!(mini_art.focusable, "mini player art must be focusable");
        assert!(
            mini_art.rect[2] >= 24.0 && mini_art.rect[3] >= 24.0,
            "mini player art too small: {:?}",
            mini_art.rect
        );
    }

    #[test]
    fn playlist_sheet_is_modal_with_autofocus_and_escape_close() {
        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_service = MusicService::YouTube;
        s.media.music_room_state = MusicRoomState::Running;
        s.music_start_new_playlist(None);

        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.on_key = Some(handle_key);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let elems = rt.elements();
        let dialog = elems
            .iter()
            .find(|e| e.key.as_deref() == Some("music-playlist-sheet"))
            .expect("music-playlist-sheet");
        assert_eq!(dialog.role, "dialog");
        let name_input = elems
            .iter()
            .find(|e| e.key.as_deref() == Some("music-sheet-name-input"))
            .expect("music-sheet-name-input");
        assert!(
            name_input.focused,
            "playlist sheet name field should autofocus"
        );
        let bg_nav = elems
            .iter()
            .find(|e| e.key.as_deref() == Some("music-nav-home"))
            .expect("music-nav-home");
        assert!(
            bg_nav.inert,
            "background controls should be inert under modal"
        );

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.media.music_playlist_sheet.is_none());
    }

    #[test]
    fn immersion_focus_matched_flight_and_zero_idle_redraws() {
        let mut s = AppState::default();
        s.room = Room::Music;
        s.chrome.window_focused = true;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_track_uri = "spotify:track:starlight".into();
        s.media.music_player_title = Some("Starlight".into());
        s.media.music_panel = Some(MusicPanel::NowPlaying);
        s.media.music_playback_anchor_s = 0.0;
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "Starlight".into(),
            artist: "Muse".into(),
            status: "playing".into(),
            position_ms: Some(30_000),
            duration_ms: Some(240_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            ..Default::default()
        });

        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.on_key = Some(handle_key);
        rt.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.music_tick_with_tx(now, Some(tx)));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let before_pos = rt.state.media.music_live_pos_text.get();
        let before_fill = rt.state.media.music_live_bar_fill.get();
        let commits_before = rt.stats.commits;
        rt.frame(2.0);
        assert_eq!(
            rt.stats.commits, commits_before,
            "NowPlaying playback progress tick must update live bindings without rebuilding the view"
        );
        assert_ne!(rt.state.media.music_live_pos_text.get(), before_pos);
        assert!(rt.state.media.music_live_bar_fill.get()[2] > before_fill[2]);
        assert!(rt.wake_deadline().is_some());

        let (ix, iy) = rt.find("music-immersion").expect("music-immersion btn");
        rt.pointer_down(ix, iy);
        rt.pointer_up(ix, iy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.media.music_immersion);
        assert!(
            !rt.matched_handovers().is_empty(),
            "expected shared-element matched handover for music cover art"
        );
        let elems = rt.elements();
        assert!(
            elems.iter().all(|e| e.blur == 0.0),
            "immersion view must not use blur(64) that disables partial redraw"
        );
        let close_el = elems
            .iter()
            .find(|e| e.key.as_deref() == Some("music-immersion-close"))
            .expect("music-immersion-close");
        assert!(
            close_el.focused,
            "immersion open should move focus into immersion"
        );

        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.state.chrome.window_focused = false;
        let commits_unfocused = rt.stats.commits;
        rt.frame(1.0);
        assert_eq!(
            rt.stats.commits, commits_unfocused,
            "unfocused immersion must not rebuild the view"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "unfocused immersion must not schedule wakes"
        );

        rt.state.chrome.window_focused = true;
        if let Some(ref mut pb) = rt.state.media.playback {
            pb.status = "paused".into();
        }
        let commits_paused = rt.stats.commits;
        rt.frame(1.0);
        assert_eq!(
            rt.stats.commits, commits_paused,
            "paused immersion must not rebuild the view"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "paused immersion must not schedule wakes"
        );

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.media.music_immersion);
        let trigger_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("music-immersion"))
            .expect("music-immersion trigger");
        assert!(
            trigger_el.focused,
            "closing immersion should restore focus to its trigger"
        );
    }

    #[test]
    fn music_sidebar_and_track_lists_are_virtualized() {
        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_nav = MusicNav::Songs;
        s.media.music_songs_loaded = true;
        s.media.music_songs_total = 200;
        s.media.music_library_loaded = true;
        s.media.music_library = (0..500)
            .map(|i| PlayerCard {
                uri: format!("spotify:playlist:{i}"),
                title: format!("Playlist {i}"),
                kind: "playlist".into(),
                ..Default::default()
            })
            .collect();
        s.media.music_songs_tracks = (0..200)
            .map(|i| exo_rpc::PlayerTrack {
                uri: format!("spotify:track:{i}"),
                uid: format!("uid-{i}"),
                title: format!("Track {i}"),
                duration_ms: 180_000.0,
                playable: true,
                ..Default::default()
            })
            .collect();

        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let elems = rt.elements();
        let mounted_lib = elems
            .iter()
            .filter(|e| {
                e.key.as_deref().is_some_and(|k| {
                    k.strip_prefix("music-lib-")
                        .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
                })
            })
            .count();
        let mounted_songs = elems
            .iter()
            .filter(|e| {
                e.key.as_deref().is_some_and(|k| {
                    k.strip_prefix("music-song-row-")
                        .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
                })
            })
            .count();
        assert!(
            mounted_lib > 0 && mounted_lib < 80,
            "sidebar should virtualize 500 items, mounted {mounted_lib}"
        );
        assert!(
            mounted_songs > 0 && mounted_songs < 80,
            "songs list should virtualize 200 items, mounted {mounted_songs}"
        );
    }

    #[test]
    fn music_timers_schedule_wakes_and_wording_is_consistent() {
        assert_eq!(MusicService::Spotify.liked_name(), "Liked songs");
        assert_eq!(MusicService::Apple.liked_name(), "Liked songs");
        assert_eq!(MusicService::YouTube.liked_name(), "Liked songs");
        let default_state = AppState::default();
        assert_eq!(
            default_state.media.music_home_sections[0].title,
            "Best new songs"
        );

        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_bar_failed = Some(("Couldn’t skip. Try again.".into(), 25.0));
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.music_tick_with_tx(now, Some(tx)));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0);
        assert!(
            rt.wake_deadline().is_some(),
            "toast expiry must schedule a wake_at"
        );

        let mut s2 = AppState::default();
        s2.room = Room::Music;
        s2.media.music_room_state = MusicRoomState::Running;
        s2.media.music_sleep_deadline_ms = Some(crate::media_state::now_epoch_ms() + 60_000);
        let mut rt2 = Runtime::new(s2, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt2.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.music_tick_with_tx(now, Some(tx)));
        rt2.frame(0.0);
        rt2.settle_all();
        rt2.frame(1.0);
        assert!(
            rt2.wake_deadline().is_some(),
            "sleep timer must schedule a wake_at"
        );

        let mut s3 = AppState::default();
        s3.room = Room::Music;
        s3.media.music_room_state = MusicRoomState::Running;
        s3.media.music_listen_along.status = crate::media_state::ListenAlongStatus::Playing;
        s3.media.music_listen_along.away_deadline_ms =
            Some(crate::media_state::now_epoch_ms() + 10_000);
        let mut rt3 = Runtime::new(s3, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt3.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.music_tick_with_tx(now, Some(tx)));
        rt3.frame(0.0);
        rt3.settle_all();
        rt3.frame(1.0);
        assert!(
            rt3.wake_deadline().is_some(),
            "listen-along timer must schedule a wake_at"
        );

        let mut s4 = AppState::default();
        s4.room = Room::Music;
        s4.media.music_room_state = MusicRoomState::Running;
        s4.media.music_nav = MusicNav::Collection {
            uri: "spotify:artist:solo".into(),
            kind: "artist".into(),
            title: "Solo".into(),
            edit: false,
        };
        s4.media.music_page_data = Some(exo_rpc::PlayerViewData {
            header: Some(exo_rpc::PlayerHeader {
                uri: "spotify:artist:solo".into(),
                title: "Solo".into(),
                ..Default::default()
            }),
            about: Some(exo_rpc::ArtistAbout {
                listeners: 1,
                followers: 1,
                cities: vec![exo_rpc::ArtistAboutCity {
                    city: "London".into(),
                    country: "GB".into(),
                    listeners: 1,
                }],
                ..Default::default()
            }),
            ..Default::default()
        });
        let mut rt4 = Runtime::new(s4, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt4.frame(0.0);
        let texts: Vec<String> = rt4.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(texts.iter().any(|t| t == "1 monthly listener"));
        assert!(texts.iter().any(|t| t == "1 follower"));
        assert!(texts.iter().any(|t| t == "1 listener"));
    }

    #[test]
    #[ignore = "writes Phase B Music GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_music_phase_b_proof() {
        std::thread::Builder::new()
            .name("music-proof".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(render_music_phase_b_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_music_phase_b_proof_inner() {
        use exo_rpc::{
            ArtistAbout, ArtistAboutCity, ArtistAboutLink, CreditGroup, CreditPerson, JamMember,
            JamSession, LyricsLine, LyricsWord, MusicPlayback, PlayerAlbumRef, PlayerArtist,
            PlayerDevice, PlayerFriend, PlayerFriendContext, PlayerFriendTrack, PlayerFriendUser,
            PlayerHeader, PlayerTrack, PlayerViewData, SpotifyAudio, SpotifyEq, SpotifyEqFilter,
        };
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        use std::path::PathBuf;

        let out_dir = PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

        let mut capture =
            |name: &str, state: Box<AppState>, w: u32, h: u32, scroll_bottom: bool| {
                let mut rt = Runtime::new(
                    *state,
                    shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                );
                rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
                rt.set_glass_policy(rune::GlassPolicy::Glass);
                rt.frame(0.0);
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                rt.frame(1.0);

                if scroll_bottom && let Some((main_scroll, _)) = rt.presented("music-main-scroll") {
                    for _ in 0..35 {
                        rt.wheel_xy(
                            main_scroll[0] + main_scroll[2] * 0.5,
                            main_scroll[1] + main_scroll[3] * 0.5,
                            0.0,
                            -450.0,
                        );
                        rt.frame(1.0 / 60.0);
                    }
                    rt.settle_all();
                    rt.frame(3.0);
                }

                renderer.set_srgb_blend(rt.srgb_blend());
                renderer.set_fade_stops(rt.fade_stops());
                renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
                renderer.set_liquid_glass(rt.liquid_glass_frame());
                renderer.prepare(
                    &gpu.device,
                    &gpu.queue,
                    &mut rt.text.atlas,
                    &rt.instances,
                    (w, h),
                );
                let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
                let mut enc = gpu.device.create_command_encoder(&Default::default());
                renderer.draw(&mut enc, &target.view, rt.clear_color());
                target.copy(&mut enc);
                gpu.queue.submit([enc.finish()]);
                let pixels = target.read(&gpu.device);
                image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                    .expect("save proof png");
            };

        let sample_tracks = |count: usize| -> Vec<PlayerTrack> {
            (0..count)
                .map(|i| PlayerTrack {
                    uri: format!("spotify:track:{i}"),
                    uid: format!("uid-{i}"),
                    title: if i == 0 {
                        "Starlight".into()
                    } else {
                        format!("Track {}", i + 1)
                    },
                    artists: vec![PlayerArtist {
                        uri: "spotify:artist:muse".into(),
                        name: "Muse".into(),
                    }],
                    album: Some(PlayerAlbumRef {
                        uri: "spotify:album:bhar".into(),
                        name: "Black Holes and Revelations".into(),
                    }),
                    duration_ms: 215_000.0 + (i as f64) * 4000.0,
                    playable: i != 3,
                    explicit: i % 4 == 1,
                    liked: Some(i == 0),
                    ..Default::default()
                })
                .collect()
        };

        let base_music = || -> Box<AppState> {
            let mut st = Box::new(AppState::default());
            st.room = Room::Music;
            st.media.music_service = MusicService::Spotify;
            st.media.music_room_state = MusicRoomState::Running;
            st.media.music_can_shuffle = true;
            st.media.music_can_repeat = true;
            st.media.music_track_uri = "spotify:track:0".into();
            st.media.music_player_title = Some("Starlight".into());
            st.media.music_player_artists = vec![PlayerArtist {
                uri: "spotify:artist:muse".into(),
                name: "Muse".into(),
            }];
            st.media.music_liked = true;
            st.media.music_volume = 0.72;
            st.media.music_volume_known = true;
            st.media.music_playback_anchor_s = 0.0;
            st.media.music_clock_s = 0.0;
            let sample_shelf = |title: &str, prefix: &str| PlayerSection {
                title: title.into(),
                items: (0..5)
                    .map(|i| PlayerCard {
                        uri: format!("spotify:album:{prefix}-{i}"),
                        kind: "album".into(),
                        title: format!("{title} {}", i + 1),
                        subtitle: "Demo Artist".into(),
                        ..Default::default()
                    })
                    .collect(),
                more: None,
            };
            st.media
                .music_home_sections
                .push(sample_shelf("New this week", "ntw"));
            st.media
                .music_home_sections
                .push(sample_shelf("Recent releases", "rel"));
            st.media.playback = Some(MusicPlayback {
                title: "Starlight".into(),
                artist: "Muse".into(),
                status: "playing".into(),
                position_ms: Some(54_000),
                duration_ms: Some(240_000),
                can_seek: true,
                can_play: true,
                can_pause: true,
                can_prev: true,
                can_next: true,
                ..Default::default()
            });
            st.media.music_lyrics_synced = true;
            st.media.music_lyrics_lines = vec![
                LyricsLine {
                    start: 2000.0,
                    text: "Far away, this ship is taking me far away".into(),
                    words: vec![],
                    agent: None,
                },
                LyricsLine {
                    start: 50_000.0,
                    text: "Starlight, I will be chasing a starlight".into(),
                    words: vec![
                        LyricsWord {
                            start: 50_000.0,
                            end: 53_000.0,
                            text: "Starlight,".into(),
                            bg: false,
                        },
                        LyricsWord {
                            start: 53_000.0,
                            end: 55_000.0,
                            text: "I will be".into(),
                            bg: false,
                        },
                        LyricsWord {
                            start: 55_000.0,
                            end: 59_000.0,
                            text: "chasing a starlight".into(),
                            bg: false,
                        },
                    ],
                    agent: None,
                },
                LyricsLine {
                    start: 62_000.0,
                    text: "Until the end of my life".into(),
                    words: vec![],
                    agent: None,
                },
                LyricsLine {
                    start: 70_000.0,
                    text: "Hold you in my arms, I just wanted to hold you in my arms".into(),
                    words: vec![],
                    agent: None,
                },
            ];
            st.media.sync_live_music_progress();
            st
        };

        let make_playlist = || {
            let mut pl = base_music();
            pl.media.music_nav = MusicNav::Collection {
                uri: "spotify:playlist:focus".into(),
                kind: "playlist".into(),
                title: "Night drive".into(),
                edit: false,
            };
            pl.media.music_page_data = Some(PlayerViewData {
                header: Some(PlayerHeader {
                    uri: "spotify:playlist:focus".into(),
                    title: "Night drive".into(),
                    subtitle: "Curated by Exo · 28 songs".into(),
                    description: Some(
                        "Late night synthwave and alt rock for long sessions.".into(),
                    ),
                    saved: Some(true),
                    editable: Some(true),
                    ..Default::default()
                }),
                tracks: sample_tracks(28),
                total: Some(28),
                about: Some(ArtistAbout {
                    listeners: 1,
                    followers: 1,
                    bio: "Single-count plural verification.".into(),
                    cities: vec![ArtistAboutCity {
                        city: "London".into(),
                        country: "GB".into(),
                        listeners: 1,
                    }],
                    links: vec![ArtistAboutLink {
                        name: "Website".into(),
                        url: "https://example.com".into(),
                    }],
                    ..Default::default()
                }),
                ..Default::default()
            });
            pl
        };

        for (tag, w, h) in [("1080p", 1920u32, 1080u32), ("800p", 1280u32, 800u32)] {
            capture(&format!("music-home-{tag}.png"), base_music(), w, h, false);
            capture(
                &format!("music-home-bottom-{tag}.png"),
                base_music(),
                w,
                h,
                true,
            );
            capture(
                &format!("music-playlist-{tag}.png"),
                make_playlist(),
                w,
                h,
                false,
            );
            capture(
                &format!("music-playlist-bottom-{tag}.png"),
                make_playlist(),
                w,
                h,
                true,
            );

            let mut srch = base_music();
            srch.media.music_nav = MusicNav::Search;
            srch.media.music_search_edit = rune::TextEdit::new("Muse");
            srch.media.music_page_data = Some(PlayerViewData {
                top: vec![PlayerCard {
                    uri: "spotify:artist:muse".into(),
                    kind: "artist".into(),
                    title: "Muse".into(),
                    subtitle: "15,400,000 monthly listeners".into(),
                    ..Default::default()
                }],
                tracks: sample_tracks(6),
                albums: vec![
                    PlayerCard {
                        uri: "spotify:album:1".into(),
                        kind: "album".into(),
                        title: "Black Holes and Revelations".into(),
                        subtitle: "2006".into(),
                        ..Default::default()
                    },
                    PlayerCard {
                        uri: "spotify:album:2".into(),
                        kind: "album".into(),
                        title: "Origin of Symmetry".into(),
                        subtitle: "2001".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            });
            capture(&format!("music-search-{tag}.png"), srch, w, h, false);

            let mut p_np = base_music();
            p_np.media.music_panel = Some(MusicPanel::NowPlaying);
            capture(
                &format!("music-panel-nowplaying-{tag}.png"),
                p_np,
                w,
                h,
                false,
            );

            let mut p_q = base_music();
            p_q.media.music_panel = Some(MusicPanel::Queue);
            p_q.media.music_queue_data = Some(PlayerViewData {
                current: sample_tracks(1).into_iter().next(),
                queued: sample_tracks(8),
                next: sample_tracks(6),
                autoplay: Some(true),
                ..Default::default()
            });
            capture(&format!("music-panel-queue-{tag}.png"), p_q, w, h, false);

            let mut p_dev = base_music();
            p_dev.media.music_panel = Some(MusicPanel::Devices);
            p_dev.media.music_devices_loaded = true;
            p_dev.media.music_devices = vec![
                PlayerDevice {
                    id: "d1".into(),
                    name: "This computer".into(),
                    r#type: "Computer".into(),
                    active: true,
                    local: true,
                },
                PlayerDevice {
                    id: "d2".into(),
                    name: "Living room speaker".into(),
                    r#type: "Speaker".into(),
                    active: false,
                    local: false,
                },
            ];
            capture(
                &format!("music-panel-devices-{tag}.png"),
                p_dev,
                w,
                h,
                false,
            );

            let mut p_fr = base_music();
            p_fr.media.music_panel = Some(MusicPanel::Friends);
            p_fr.media.music_friends_loaded = true;
            p_fr.media.music_friends = vec![PlayerFriend {
                user: PlayerFriendUser {
                    uri: "spotify:user:alex".into(),
                    name: "Alex".into(),
                    image: String::new(),
                },
                track: PlayerFriendTrack {
                    uri: "spotify:track:sbh".into(),
                    title: "Supermassive Black Hole".into(),
                    image: String::new(),
                    artist: Some(PlayerArtist {
                        uri: "spotify:artist:muse".into(),
                        name: "Muse".into(),
                    }),
                    context: Some(PlayerFriendContext {
                        uri: "spotify:playlist:focus".into(),
                        name: "Night drive".into(),
                    }),
                },
                at: crate::media_state::now_epoch_ms() - 120_000,
            }];
            capture(&format!("music-panel-friends-{tag}.png"), p_fr, w, h, false);

            let mut p_jam = base_music();
            p_jam.media.music_panel = Some(MusicPanel::Jam);
            p_jam.media.music_jam_loaded = true;
            p_jam.media.music_jam_session = Some(JamSession {
                owner: true,
                link: "https://spotify.link/demo-jam".into(),
                can_remove: true,
                guests_play: Some(true),
                guest_volume: Some(true),
                members: vec![
                    JamMember {
                        id: "m1".into(),
                        name: "Erix".into(),
                        image: String::new(),
                        me: true,
                        host: true,
                    },
                    JamMember {
                        id: "m2".into(),
                        name: "Sam".into(),
                        image: String::new(),
                        me: false,
                        host: false,
                    },
                ],
            });
            capture(&format!("music-panel-jam-{tag}.png"), p_jam, w, h, false);

            let mut p_snd = base_music();
            p_snd.media.music_panel = Some(MusicPanel::Sound);
            p_snd.media.music_sound_spotify = Some(SpotifyAudio {
                quality: Some(4),
                lossless: false,
                crossfade: true,
                crossfade_ms: 6000,
                gapless: true,
                auto_mix: true,
                normalize: true,
                mono: false,
                exclusive: Some(false),
                smart_shuffle: Some(true),
                equalizer: SpotifyEq {
                    supported: true,
                    enabled: Some(true),
                    filters: Some(vec![
                        SpotifyEqFilter {
                            key: "0".into(),
                            frequency: 60.0,
                            gain: 2.0,
                        },
                        SpotifyEqFilter {
                            key: "1".into(),
                            frequency: 150.0,
                            gain: 1.0,
                        },
                        SpotifyEqFilter {
                            key: "2".into(),
                            frequency: 400.0,
                            gain: 0.0,
                        },
                        SpotifyEqFilter {
                            key: "3".into(),
                            frequency: 1000.0,
                            gain: 1.5,
                        },
                        SpotifyEqFilter {
                            key: "4".into(),
                            frequency: 2400.0,
                            gain: 3.0,
                        },
                        SpotifyEqFilter {
                            key: "5".into(),
                            frequency: 15000.0,
                            gain: 2.5,
                        },
                    ]),
                },
            });
            capture(&format!("music-panel-sound-{tag}.png"), p_snd, w, h, false);

            let mut p_cred = base_music();
            p_cred.media.music_panel = Some(MusicPanel::Credits);
            p_cred.media.music_credits_uri = "spotify:track:0".into();
            p_cred.media.music_credits_data = Some(PlayerViewData {
                groups: vec![
                    CreditGroup {
                        role: "Performed by".into(),
                        people: vec![CreditPerson {
                            name: "Muse".into(),
                            uri: "spotify:artist:muse".into(),
                            roles: Some("Main artist".into()),
                        }],
                    },
                    CreditGroup {
                        role: "Written by".into(),
                        people: vec![CreditPerson {
                            name: "Matthew Bellamy".into(),
                            uri: String::new(),
                            roles: None,
                        }],
                    },
                ],
                sources: Some("Warner Records".into()),
                ..Default::default()
            });
            capture(
                &format!("music-panel-credits-{tag}.png"),
                p_cred,
                w,
                h,
                false,
            );

            let mut imm = base_music();
            imm.media.music_immersion = true;
            capture(&format!("music-immersive-{tag}.png"), imm, w, h, false);

            let mut mini = Box::new(AppState::with_demo_games());
            mini.room = Room::Library;
            mini.mini_bar_slot = crate::state::MiniBarSlot::Inline;
            mini.media.music_volume = 0.65;
            mini.media.playback = base_music().media.playback.clone();
            capture(&format!("music-mini-player-{tag}.png"), mini, w, h, false);

            let mut sheet = base_music();
            sheet.media.music_service = MusicService::YouTube;
            sheet.music_start_new_playlist(None);
            capture(
                &format!("music-playlist-sheet-{tag}.png"),
                sheet,
                w,
                h,
                false,
            );
        }
    }
}
