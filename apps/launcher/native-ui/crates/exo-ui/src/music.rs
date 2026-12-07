use crate::media_state::{
    CoverPalette, MUSIC_LEVEL_BAR_COUNT, MUSIC_LEVEL_BAR_MAX_H, MUSIC_LEVEL_BAR_W, MusicMenu,
    MusicNav, MusicPanel, MusicRoomState, MusicService, NowPlayingTab, format_remaining_clock,
    format_time_clock,
};
use crate::music_pages::{
    artist_page, browse_page, discography_page, error_view, item_page, library_page,
    music_wait_room, playlist_sheet_overlay, room_state_replaces_chrome, search_page, sign_in_view,
    songs_page, wait_view,
};
use crate::music_sound::{
    devices_panel, lyrics_view, music_menus_overlay, queue_panel, side_panel, song_artists_row,
};
use crate::state::{AppState, Room};
use exo_kit::{
    ART_RING_GAP, ART_RING_WIDTH, Ambient, AmbientLayer, BG, Btn, COLUMN_GAP, CONTROL_GAP,
    CONTROL_H, CONTROL_ICON_GAP, CONTROL_PAD_X, DISABLED_ALPHA, ExoScrollBar, FG, Ground,
    GroundScope, IconBtn, MEDIA_COLUMN_MIN_W, MEDIA_ROW_OPEN_H, MEDIA_ROW_PAD_X, MEDIA_ROW_TALL_H,
    MEDIA_THUMB, MEDIA_THUMB_OPEN, MEDIA_TILE_GAP, MEDIA_TILE_INSET, MEDIA_TILE_PLAY,
    MOTION_FLIGHT, MOTION_IN, MOTION_OUT, Material, MediaRow, MediaTile, NAV_ICON, NavRow,
    PAGE_TOP, PAGE_X, PRESS_SCALE, PRIMARY_FG, RADIUS_COVER, RADIUS_FLOAT, RADIUS_PILL,
    RADIUS_SMALL, RADIUS_TAG, ROW_PRESS_SCALE, SelectTrigger, Slider, TOP_BAR_H, TRANSPARENT,
    art_ring, bad, bar_capsule, cover_min_w, divider_strong, fg_on_art, fg_secondary, fg_tertiary,
    fill_columns, focus_rings, glass_under, glass_under_tracker, hover_fill, icon_album,
    icon_album_filled, icon_chevron_down, icon_chevron_left, icon_chevron_up, icon_clock,
    icon_clock_filled, icon_folder, icon_fullscreen, icon_heart_outline, icon_home,
    icon_home_filled, icon_list_music, icon_lyrics, icon_lyrics_filled, icon_monitor,
    icon_monitor_filled, icon_more_horiz, icon_music, icon_music_filled, icon_pause, icon_pin,
    icon_play, icon_playlist_filled, icon_plus, icon_queue, icon_queue_filled, icon_radio,
    icon_radio_filled, icon_repeat, icon_repeat_filled, icon_repeat_one, icon_repeat_one_filled,
    icon_search, icon_search_filled, icon_shuffle, icon_shuffle_filled, icon_skip_back,
    icon_skip_forward, icon_sparkles, icon_sparkles_filled, icon_thumbs_down,
    icon_thumbs_down_filled, icon_user, icon_user_filled, icon_video, icon_video_filled,
    icon_volume, icon_volume_low, icon_volume_mute_filled, icon_volume_off, material, media_detail,
    media_section_head, nav_label, nav_row, placeholder_fill, playing_badge, playing_bars,
    pressed_fill, scrim_fill, search_field, section_action, select_trigger, selected_fill,
    slider_drag_fraction, text_field, track_fill, type_body, type_control, type_detail, type_label,
    type_page_title, type_row_title, type_title,
};
use exo_rpc::{PlayerCard, PlayerLink, PlayerSection, PlayerTrack};
use rune::{
    Anim, Color, Cursor, El, Key, KeyEvent, Live, Phase, ScrollFade, ScrollSpec, SpringPair,
    SurfaceFit, TextStyle, Transition, Tx, col, edit_access, el, oklch, row, text, text_input,
};
use serde_json::json;
use std::time::Duration;

pub(crate) const TRANSPORT_CLEARANCE: f32 = 116.0;
const TRANSPORT_H: f32 = 72.0;
const TRANSPORT_ART_H: f32 = 80.0;
const TRANSPORT_BOTTOM: f32 = 20.0;
const TRANSPORT_INSET_ART: f32 = 28.0;
const TRANSPORT_PAD: f32 = 16.0;
const TRANSPORT_PAD_ART: f32 = 22.0;
const TRANSPORT_GAP: f32 = 24.0;
const TRANSPORT_ART: f32 = 48.0;
const TRANSPORT_BTN: f32 = CONTROL_H;
const TRANSPORT_PLAY: f32 = 40.0;
const TRANSPORT_PLAY_ART: f32 = 44.0;
const TRANSPORT_PLAY_STAGE: f32 = 48.0;
const TRANSPORT_TIME_W: f32 = 40.0;
const TRANSPORT_TIME_GAP: f32 = 10.0;
const TRANSPORT_VOL_MIN: f32 = 56.0;
const TRANSPORT_VOL_MAX: f32 = 96.0;
const TRANSPORT_VOL_GAP: f32 = 4.0;
const TRANSPORT_TOOL_GAP: f32 = 6.0;
const TRANSPORT_LEFT_MIN: f32 = 260.0;
const TRANSPORT_TOOLS_MIN: f32 = 390.0;
pub(crate) const PANEL_W: f32 = 360.0;
pub(crate) const PANEL_WIDE_W: f32 = 400.0;
const PANEL_WIDE_FROM: f32 = 1380.0;
const HEAD_TOP: f32 = PAGE_TOP - 8.0;
const HEAD_H: f32 = 56.0;
const HEAD_GAP: f32 = 40.0;
const HEAD_SEARCH_W: f32 = 260.0;
const SECTIONS_GAP: f32 = 24.0;
const SHELF_HEAD_GAP: f32 = 12.0;
pub(crate) const SIDEBAR_MIN_W: f32 = 200.0;
pub(crate) const SIDEBAR_MAX_W: f32 = 252.0;
pub(crate) const SIDEBAR_RAIL_W: f32 = 64.0;
const SIDEBAR_RAIL_BELOW: f32 = 900.0;
const TOP_PICK_GAP: f32 = MEDIA_TILE_GAP;
const TOP_PICK_MIN_W: f32 = 232.0;
const TOP_PICK_MAX_W: f32 = 360.0;
const MINI_SEEK_HIT: f32 = 9.0;
const MINI_SEEK_TRACK: f32 = 2.0;
const MINI_SEEK_THUMB: f32 = 9.0;
const MINI_MAX_W: f32 = 520.0;
const MINI_FULL_MIN_W: f32 = 340.0;
const MINI_MEDIUM_MIN_W: f32 = 160.0;
const MINI_MEDIUM_TRANSPORT_MIN_W: f32 = 256.0;
const MINI_SMALL_MUTE_MIN_W: f32 = 92.0;
const MINI_SMALL_MIN_W: f32 = 64.0;
const MINI_TINY_MIN_W: f32 = 36.0;
const MINI_ART_SIZE: f32 = 28.0;
const MINI_BTN: f32 = 28.0;
const GAP: f32 = exo_kit::GAP;
const CORE_TABS: [(&str, &str); 3] = [
    ("albums", "Albums"),
    ("playlists", "Playlists"),
    ("artists", "Artists"),
];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub vw: f32,
    pub vh: f32,
    pub panel_w: f32,
    pub sidebar_w: f32,
    pub content_w: f32,
    pub scale: f32,
    pub ground: Ground,
}

impl Frame {
    pub(crate) fn of(s: &AppState, scale: f32, ground: Ground) -> Self {
        let (vw, vh) = viewport(s);
        let panel_w = match s.media.music_panel {
            Some(_) if vw < PANEL_WIDE_FROM => PANEL_W,
            Some(_) => PANEL_WIDE_W,
            None => 0.0,
        };
        let sidebar_w = sidebar_width(vw);
        Self {
            vw,
            vh,
            panel_w,
            sidebar_w,
            content_w: (vw - panel_w - sidebar_w - PAGE_X * 2.0).max(320.0),
            scale,
            ground,
        }
    }
}

impl Frame {
    pub(crate) fn main_w(&self) -> f32 {
        (self.vw - self.panel_w - self.sidebar_w).max(320.0)
    }
}

pub(crate) fn sidebar_width(vw: f32) -> f32 {
    if vw < SIDEBAR_RAIL_BELOW {
        SIDEBAR_RAIL_W
    } else {
        (vw * 0.095).clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
    }
}

pub(crate) fn sidebar_rail(vw: f32) -> bool {
    sidebar_width(vw) <= SIDEBAR_RAIL_W + 0.5
}

pub(crate) fn viewport(s: &AppState) -> (f32, f32) {
    let pick = |live: f32, fallback: f32| if live > 0.0 { live } else { fallback };
    (
        pick(s.chrome.top_bar_width, 1280.0),
        pick(s.chrome.window_height, 800.0),
    )
}

pub(crate) fn page_art(s: &AppState, scale: f32) -> Option<rune::Image> {
    if s.media.music_room_state != MusicRoomState::Running
        || !matches!(s.media.music_nav, MusicNav::Collection { .. })
    {
        return None;
    }
    let header = s.media.music_page_data.as_ref()?.header.as_ref()?;
    let url = header
        .banner
        .as_deref()
        .filter(|b| !b.is_empty())
        .unwrap_or(&header.image);
    if url.is_empty() {
        return None;
    }
    s.remote_image_sized(url, 720.0, scale)
        .filter(|img| img.is_ready() && img.error().is_none())
}

pub(crate) fn over_art(s: &AppState) -> bool {
    s.media.music_room_state == MusicRoomState::Running
        && (s.media.music_immersion || page_art(s, s.effective_scale()).is_some())
}

pub(crate) fn focus_search(s: &mut AppState, tx: &mut Tx) {
    if s.media.music_immersion {
        close_music_immersion(s, tx);
    }
    if is_detail_nav(&s.media.music_nav) {
        s.music_open_nav(MusicNav::Search);
    }
    tx.focus("music-search-input", true);
}

pub(crate) fn is_detail_nav(nav: &MusicNav) -> bool {
    matches!(
        nav,
        MusicNav::Collection { .. }
            | MusicNav::Discography { .. }
            | MusicNav::Browse { uri: Some(_), .. }
    )
}

pub(crate) fn open_music_immersion(s: &mut AppState, tx: &mut Tx, return_key: &str) {
    if !s.media.music_immersion {
        s.media.music_immersion = true;
        s.media.music_immersion_return_focus = Some(return_key.to_string());
        s.media.music_immersion_drawer = None;
        s.media.music_lyrics_scrolled_idx = None;
        s.media.music_menu = None;
        s.wake_immersion_controls(None);
        s.wake_top_bar_from_input();
        s.media.sync_live_music_progress();
        s.sync_music_level_watch();
        if !s.media.music_track_uri.is_empty() {
            let uri = s.media.music_track_uri.clone();
            s.load_music_lyrics(&uri);
        }
        if s.media.music_queue_data.is_none() {
            s.load_music_queue();
        }
        tx.focus("music-immersion-close", false);
    }
}

pub(crate) fn close_music_immersion(s: &mut AppState, tx: &mut Tx) {
    if s.media.music_immersion {
        s.media.music_immersion = false;
        s.media.music_immersion_drawer = None;
        s.media.music_lyrics_scrolled_idx = None;
        s.wake_immersion_controls(None);
        s.wake_top_bar_from_input();
        s.media.sync_live_music_progress();
        s.sync_music_level_watch();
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
    let glyph = if size >= TRANSPORT_PLAY_STAGE {
        20.0
    } else {
        16.0
    };
    let icon = if playing {
        icon_pause(glyph, PRIMARY_FG)
    } else {
        el().pl(1.0).child(icon_play(glyph, PRIMARY_FG))
    };
    IconBtn::primary(key, label, icon)
        .size_px(size)
        .disabled(disabled)
        .on_press(on_press)
}

#[derive(Clone, Copy)]
pub(crate) enum Shortcut {
    Play,
    Next,
    Previous,
    Shuffle,
    Repeat,
    Like,
    Dislike,
    Queue,
    Lyrics,
    Search,
    Create,
    Back,
    Immersive,
    Close,
}

pub(crate) fn tip(s: &AppState, name: &str, act: Shortcut) -> String {
    use MusicService::{Apple, Spotify, YouTube};
    let keys = match (act, s.media.music_service) {
        (Shortcut::Play, _) => "Space",
        (Shortcut::Next, _) => "Ctrl+Right",
        (Shortcut::Previous, _) => "Ctrl+Left",
        (Shortcut::Immersive, _) => "F",
        (Shortcut::Close, _) => "Esc",
        (Shortcut::Shuffle, Spotify) => "Ctrl+S",
        (Shortcut::Shuffle, YouTube) => "S",
        (Shortcut::Repeat, Spotify) => "Ctrl+R",
        (Shortcut::Repeat, YouTube) => "R",
        (Shortcut::Like, Spotify) => "Alt+Shift+B",
        (Shortcut::Like, YouTube) => "+",
        (Shortcut::Dislike, YouTube) => "-",
        (Shortcut::Queue, Spotify) => "Alt+Shift+Q",
        (Shortcut::Lyrics, Spotify) => "Alt+Shift+J",
        (Shortcut::Lyrics, Apple | YouTube) => "Ctrl+L",
        (Shortcut::Search, Spotify) => "Ctrl+L",
        (Shortcut::Search, Apple | YouTube) => "Ctrl+F",
        (Shortcut::Create, Spotify) => "Ctrl+N",
        (Shortcut::Back, Spotify) => "Alt+Left",
        (Shortcut::Back, Apple | YouTube) => "Ctrl+[",
        _ => return name.to_string(),
    };
    format!("{name} ({keys})")
}

fn control_ground(surface: Ground) -> Ground {
    if surface.is_art() {
        Ground::Glass
    } else {
        Ground::Raised
    }
}

pub(crate) fn icon_heart(size: f32, color: Color, filled: bool) -> El {
    if filled {
        exo_kit::icon_heart(size, color)
    } else {
        icon_heart_outline(size, color)
    }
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
    let glyph = if size.is_none_or(|v| v >= MEDIA_THUMB_OPEN * 2.0) {
        20.0
    } else {
        16.0
    };
    if let Some(loaded) = img {
        box_el.pixels_fit(loaded.pixels(), SurfaceFit::Fill)
    } else if is_liked {
        box_el
            .fill(selected_fill())
            .center()
            .child(icon_heart(glyph, FG, true))
    } else {
        box_el
            .fill(placeholder_fill())
            .center()
            .child(icon_music(glyph, fg_tertiary()))
    }
}

pub(crate) fn is_liked_card(s: &AppState, card: &PlayerCard) -> bool {
    card.kind == "collection" || card.title == s.media.music_service.liked_name()
}

pub(crate) fn card_art(s: &AppState, card: &PlayerCard, size: f32, radius: f32, scale: f32) -> El {
    if card.kind == "folder" {
        return el()
            .size(size, size)
            .radius(radius)
            .fill(placeholder_fill())
            .center()
            .child(icon_folder(16.0, fg_secondary()));
    }
    render_art(
        s,
        &card.image,
        Some(size),
        radius,
        is_liked_card(s, card),
        scale,
    )
}

pub(crate) fn card_is_playing(s: &AppState, card: &PlayerCard) -> bool {
    let Some(pb) = s.media.playback.as_ref().filter(|p| p.is_playing()) else {
        return false;
    };
    if card.uri.is_empty() {
        return false;
    }
    card.uri == s.media.music_track_uri
        || s.media.music_last_play_request.as_deref() == Some(card.uri.as_str())
        || (card.kind == "album" && !pb.album.is_empty() && card.title == pb.album)
}

fn open_card_press(card: &PlayerCard) -> impl Fn(&mut AppState) + 'static + use<> {
    let uri = card.uri.clone();
    let kind = card.kind.clone();
    let title = card.title.clone();
    move |s: &mut AppState| s.music_open_card(uri.clone(), kind.clone(), title.clone())
}

pub(crate) fn card_tile(
    s: &AppState,
    f: Frame,
    (key, play_key): (String, String),
    card: &PlayerCard,
    width: f32,
    more: Option<El>,
    on_secondary: Option<MusicMenu>,
) -> El {
    let round = card.kind == "artist";
    let radius = if round { RADIUS_PILL } else { RADIUS_COVER };
    let playing = card_is_playing(s, card);
    let targeted = matches!(
        s.media.music_menu,
        Some(MusicMenu::CardMore { card: ref open, .. }) if open.uri == card.uri
    );
    let sub = if !card.subtitle.is_empty() {
        card.subtitle.clone()
    } else if round {
        "Artist".to_string()
    } else {
        String::new()
    };
    let meta = match (playing, sub.is_empty()) {
        (true, false) => format!("Playing · {sub}"),
        (true, true) => "Playing".to_string(),
        (false, _) => sub,
    };
    let art = card_art(s, card, width, radius, f.scale);
    let mut tile = MediaTile::new(key.clone(), card.title.clone(), art, width)
        .round(round)
        .selected(targeted)
        .meta(meta)
        .meta_strong(playing)
        .badge(playing.then(playing_badge))
        .more(more);
    if card.kind != "folder" && !card.uri.is_empty() {
        let play = card.clone();
        tile = tile.play(
            IconBtn::primary(
                play_key,
                format!("Play {}", card.title),
                el().pl(1.0).child(icon_play(16.0, PRIMARY_FG)),
            )
            .size_px(MEDIA_TILE_PLAY)
            .on_press(move |s: &mut AppState| s.music_play_card(&play)),
        );
    }
    let open_art = open_card_press(card);
    let open_caption = open_card_press(card);
    let menu_card = card.clone();
    let secondary = move |menu: &Option<MusicMenu>, point: (f32, f32)| match menu {
        Some(menu) => menu.clone(),
        None => MusicMenu::CardMore {
            card: menu_card.clone(),
            point,
        },
    };
    let secondary_caption = secondary.clone();
    let art_menu = on_secondary.clone();
    tile.build_with(
        move |art| {
            art.press_on_down()
                .press_scale(PRESS_SCALE)
                .on_press(open_art)
                .on_secondary_press(move |s: &mut AppState, p, _| {
                    s.media.music_menu = Some(secondary(&art_menu, (p.x, p.y)));
                })
        },
        move |caption| {
            caption
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .on_press(open_caption)
                .on_secondary_press(move |s: &mut AppState, p, _| {
                    s.media.music_menu = Some(secondary_caption(&on_secondary, (p.x, p.y)));
                })
        },
    )
}

pub(crate) struct Shelf<'a> {
    pub id: String,
    pub key: String,
    pub title: &'a str,
    pub items: &'a [PlayerCard],
    pub more: Option<&'a PlayerLink>,
    pub whole: bool,
}

pub(crate) fn tile_columns(f: Frame) -> (usize, f32) {
    let (count, width) = fill_columns(f.content_w, cover_min_w(f.vw), MEDIA_TILE_GAP);
    (count, width.floor())
}

pub(crate) fn tile_rows(columns: usize, tiles: Vec<El>) -> El {
    let mut rows = col().w_full().gap(24.0);
    let mut line = Vec::with_capacity(columns);
    for tile in tiles {
        line.push(tile);
        if line.len() == columns {
            rows = rows.child(
                row()
                    .w_full()
                    .gap(MEDIA_TILE_GAP)
                    .items_start()
                    .children(std::mem::take(&mut line)),
            );
        }
    }
    if !line.is_empty() {
        rows = rows.child(
            row()
                .w_full()
                .gap(MEDIA_TILE_GAP)
                .items_start()
                .children(line),
        );
    }
    rows
}

pub(crate) fn shelf(s: &AppState, f: Frame, spec: Shelf<'_>) -> El {
    let (columns, width) = tile_columns(f);
    let overflow = spec.items.len() > columns;
    let expanded = spec.whole || s.media.music_open_shelves.contains(&spec.id);
    let action = if let Some(more) = spec.more {
        let uri = more.uri.clone();
        let kind = more.kind.clone();
        let title = spec.title.to_string();
        Some(
            section_action(
                format!("{}-more", spec.id),
                "See all",
                format!("See all, {}", spec.title),
            )
            .on_press(move |s: &mut AppState| {
                s.music_open_card(uri.clone(), kind.clone(), title.clone());
            }),
        )
    } else if overflow && !spec.whole {
        let id = spec.id.clone();
        let chevron = if expanded {
            icon_chevron_up(16.0, FG)
        } else {
            icon_chevron_down(16.0, FG)
        };
        Some(
            IconBtn::quiet(
                format!("{}-expand", spec.id),
                format!("Show all, {}", spec.title),
                chevron,
            )
            .compact()
            .expanded(expanded)
            .on_press(move |s: &mut AppState| {
                let open = &mut s.media.music_open_shelves;
                match open.iter().position(|o| o == &id) {
                    Some(at) => {
                        open.remove(at);
                    }
                    None => open.push(id.clone()),
                }
            }),
        )
    } else {
        None
    };
    let shown = if expanded {
        spec.items.len()
    } else {
        spec.items.len().min(columns)
    };
    let tiles = spec
        .items
        .iter()
        .take(shown)
        .enumerate()
        .map(|(j, card)| {
            card_tile(
                s,
                f,
                (
                    format!("{}-{j}", spec.key),
                    format!("{}-play-{j}", spec.key),
                ),
                card,
                width,
                None,
                None,
            )
        })
        .collect();
    let mut section = col().key(spec.id.clone()).w_full();
    if !spec.title.is_empty() {
        section = section
            .child(media_section_head(
                format!("{}-head", spec.id),
                spec.title,
                action,
            ))
            .child(el().h(SHELF_HEAD_GAP));
    }
    section.child(tile_rows(columns, tiles))
}

pub(crate) fn shelf_section(s: &AppState, f: Frame, idx: usize, section: &PlayerSection) -> El {
    shelf(
        s,
        f,
        Shelf {
            id: format!("music-shelf-{idx}"),
            key: format!("music-card-{idx}"),
            title: &section.title,
            items: &section.items,
            more: section.more.as_ref(),
            whole: false,
        },
    )
}

pub(crate) fn list_columns(width: f32) -> usize {
    (((width + COLUMN_GAP) / (MEDIA_COLUMN_MIN_W + COLUMN_GAP)).floor() as usize).max(1)
}

pub(crate) fn list_rows(columns: usize, rows: Vec<El>) -> El {
    let gap = COLUMN_GAP - MEDIA_ROW_PAD_X * 2.0;
    let mut grid = col().mx(-MEDIA_ROW_PAD_X);
    let mut line = Vec::with_capacity(columns);
    let cell = |node: El| el().grow(1.0).w(0.0).min_w(0.0).child(node);
    for node in rows {
        line.push(cell(node));
        if line.len() == columns {
            grid = grid.child(row().gap(gap).children(std::mem::take(&mut line)));
        }
    }
    if !line.is_empty() {
        while line.len() < columns {
            line.push(cell(el()));
        }
        grid = grid.child(row().gap(gap).children(line));
    }
    grid
}

pub(crate) fn row_play_button(key: String, card: &PlayerCard) -> El {
    let play = card.clone();
    IconBtn::plain(key, format!("Play {}", card.title), icon_play(16.0, FG))
        .size_px(TRANSPORT_BTN)
        .on_press(move |s: &mut AppState| s.music_play_card(&play))
}

pub(crate) fn library_row(s: &AppState, i: usize, card: &PlayerCard, home: bool, scale: f32) -> El {
    let prefix = if home { "music-home-lib" } else { "music-lib" };
    if !home && s.media.music_folder_naming.as_deref() == Some(card.uri.as_str()) {
        return folder_name_row(s, &format!("music-folder-rename-{i}"));
    }
    let artist = card.kind == "artist";
    let radius = if artist { RADIUS_PILL } else { RADIUS_SMALL };
    let key = format!("{prefix}-{i}");
    let more_key = format!("{prefix}-{i}-more");
    let folders = s.media.music_service.has_folders();
    let in_folder = !s.media.music_folder_stack.is_empty();
    let more_open = matches!(
        s.media.music_menu,
        Some(MusicMenu::LibraryRow { ref anchor_key, .. }) if anchor_key == &more_key
    );
    let playing = card_is_playing(s, card);
    let sub = if card.subtitle.is_empty() && artist {
        "Artist".to_string()
    } else {
        card.subtitle.clone()
    };
    let mut art = el()
        .size(MEDIA_THUMB_OPEN, MEDIA_THUMB_OPEN)
        .child(card_art(s, card, MEDIA_THUMB_OPEN, radius, scale));
    if playing {
        art = art.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(radius)
                .fill(scrim_fill())
                .center()
                .role("img")
                .label("Playing")
                .child(playing_bars(FG)),
        );
    }
    let pinned = card.pinned.then(|| {
        el().size(16.0, 16.0)
            .role("img")
            .label("Pinned")
            .center()
            .child(icon_pin(12.0, fg_secondary()))
    });
    let mut line = MediaRow::new(key, card.title.clone())
        .height(MEDIA_ROW_OPEN_H)
        .tag(pinned)
        .lead(art)
        .sub_text(sub);
    if card.kind != "folder" {
        line = line.trailing(el().group_opacity(0.0, 1.0).child(row_play_button(
            if home {
                format!("music-home-lib-play-{i}")
            } else {
                format!("music-lib-play-{i}")
            },
            card,
        )));
    }
    let menu_for = {
        let card = card.clone();
        let anchor = more_key.clone();
        move || MusicMenu::LibraryRow {
            card: card.clone(),
            in_folder,
            anchor_key: anchor.clone(),
        }
    };
    if folders {
        let open = menu_for.clone();
        let more = IconBtn::plain(
            more_key,
            format!("More for {}", card.title),
            icon_more_horiz(16.0, fg_secondary()),
        )
        .size_px(TRANSPORT_BTN)
        .expanded(more_open)
        .on_press(move |s: &mut AppState| s.media.music_menu = Some(open()));
        line = line.trailing(
            el().group_opacity(if more_open { 1.0 } else { 0.0 }, 1.0)
                .child(more),
        );
    }
    let open = open_card_press(card);
    let menu_card = card.clone();
    line.build_with(move |node| {
        node.on_press(open)
            .on_secondary_press(move |s: &mut AppState, p, _| {
                s.media.music_menu = Some(if folders {
                    menu_for()
                } else {
                    MusicMenu::CardMore {
                        card: menu_card.clone(),
                        point: (p.x, p.y),
                    }
                });
            })
    })
}

pub(crate) fn folder_name_row(s: &AppState, key: &str) -> El {
    row()
        .w_full()
        .h(MEDIA_ROW_OPEN_H)
        .px(MEDIA_ROW_PAD_X)
        .gap(14.0)
        .center_y()
        .child(
            el().size(MEDIA_THUMB_OPEN, MEDIA_THUMB_OPEN)
                .radius(RADIUS_SMALL)
                .fill(placeholder_fill())
                .center()
                .child(icon_folder(16.0, fg_secondary())),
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

#[derive(Clone)]
enum SideAct {
    Nav(MusicNav),
    Library(String),
    NewPlaylist,
}

impl SideAct {
    fn run(&self, s: &mut AppState) {
        match self {
            SideAct::Nav(nav) => s.music_open_nav(nav.clone()),
            SideAct::Library(filter) => s.music_show_library(Some(filter.clone())),
            SideAct::NewPlaylist => s.music_start_new_playlist(None),
        }
    }
}

fn sidebar_row(
    rail: bool,
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<(El, El)>,
    selected: bool,
    act: SideAct,
) -> El {
    let mut row = NavRow::new(key, label).selected(selected).compact(rail);
    if let Some((resting, filled)) = icon {
        row = row.icon(resting, filled);
    }
    nav_row(row, move |s: &mut AppState| act.run(s))
}

fn sidebar_pair(rest: fn(f32, Color) -> El, fill: fn(f32, Color) -> El) -> Option<(El, El)> {
    Some((rest(NAV_ICON, fg_secondary()), fill(NAV_ICON, FG)))
}

fn playlists_in_sidebar(s: &AppState) -> Vec<&PlayerCard> {
    s.media
        .music_library
        .iter()
        .filter(|c| matches!(c.kind.as_str(), "playlist" | "collection"))
        .collect()
}

fn library_row_selected(s: &AppState, filter: &str) -> bool {
    if !matches!(s.media.music_nav, MusicNav::Library) {
        return false;
    }
    let current = s.media.music_library_filter.as_str();
    current == filter || (current.is_empty() && filter == "playlists")
}

fn music_sidebar(s: &AppState, f: Frame) -> El {
    let rail = sidebar_rail(f.vw);
    let nav = &s.media.music_nav;
    let svc = s.media.music_service;
    let new_selected = matches!(nav, MusicNav::Browse { uri: None, title: Some(t) } if t == "New");
    let radio_selected =
        matches!(nav, MusicNav::Browse { uri: None, title: Some(t) } if t == "Radio");

    let mut rows: Vec<El> = Vec::new();
    rows.push(
        row()
            .w_full()
            .h(38.0)
            .center_y()
            .px(if rail { 0.0 } else { 10.0 })
            .children((!rail).then(|| service_select(s))),
    );
    rows.push(sidebar_row(
        rail,
        "music-side-search",
        "Search",
        sidebar_pair(icon_search, icon_search_filled),
        matches!(nav, MusicNav::Search),
        SideAct::Nav(MusicNav::Search),
    ));
    rows.push(sidebar_row(
        rail,
        "music-side-home",
        "Home",
        sidebar_pair(icon_home, icon_home_filled),
        matches!(nav, MusicNav::Home),
        SideAct::Nav(MusicNav::Home),
    ));
    rows.push(sidebar_row(
        rail,
        "music-side-new",
        "New",
        sidebar_pair(icon_sparkles, icon_sparkles_filled),
        new_selected,
        SideAct::Nav(MusicNav::Browse {
            uri: None,
            title: Some("New".into()),
        }),
    ));
    if svc == MusicService::Apple {
        rows.push(sidebar_row(
            rail,
            "music-side-radio",
            "Radio",
            sidebar_pair(icon_radio, icon_radio_filled),
            radio_selected,
            SideAct::Nav(MusicNav::Browse {
                uri: None,
                title: Some("Radio".into()),
            }),
        ));
    }
    if !rail {
        rows.push(nav_label("Library"));
    }
    if svc == MusicService::Apple {
        rows.push(sidebar_row(
            rail,
            "music-side-recent",
            "Recently added",
            sidebar_pair(icon_clock, icon_clock_filled),
            library_row_selected(s, "recent"),
            SideAct::Library("recent".into()),
        ));
    }
    rows.push(sidebar_row(
        rail,
        "music-side-artists",
        "Artists",
        sidebar_pair(icon_user, icon_user_filled),
        library_row_selected(s, "artists"),
        SideAct::Library("artists".into()),
    ));
    rows.push(sidebar_row(
        rail,
        "music-side-albums",
        "Albums",
        sidebar_pair(icon_album, icon_album_filled),
        library_row_selected(s, "albums"),
        SideAct::Library("albums".into()),
    ));
    rows.push(sidebar_row(
        rail,
        "music-side-songs",
        songs_label(s),
        sidebar_pair(icon_music, icon_music_filled),
        matches!(nav, MusicNav::Songs),
        SideAct::Nav(MusicNav::Songs),
    ));
    rows.push(sidebar_row(
        rail,
        "music-side-playlists",
        "Playlists",
        sidebar_pair(icon_list_music, icon_playlist_filled),
        library_row_selected(s, "playlists"),
        SideAct::Library("playlists".into()),
    ));
    if !rail {
        let lists = playlists_in_sidebar(s);
        if !lists.is_empty() {
            rows.push(nav_label("Your playlists"));
        }
        for (i, card) in lists.iter().enumerate() {
            let selected = matches!(
                nav,
                MusicNav::Collection { uri, .. } if uri == &card.uri
            );
            let act = SideAct::Nav(MusicNav::Collection {
                uri: card.uri.clone(),
                kind: card.kind.clone(),
                title: card.title.clone(),
                edit: false,
            });
            let thumb = card_art(s, card, 22.0, RADIUS_TAG, f.scale);
            rows.push(sidebar_row(
                false,
                format!("music-side-list-{i}"),
                card.title.clone(),
                Some((thumb.clone(), thumb)),
                selected,
                act,
            ));
        }
        rows.push(sidebar_row(
            false,
            "music-side-new-playlist",
            create_label(s),
            sidebar_pair(icon_plus, icon_plus),
            false,
            SideAct::NewPlaylist,
        ));
    }

    let pad = if rail { 8.0 } else { 12.0 };
    el().key("music-sidebar")
        .w(f.sidebar_w)
        .h_full()
        .min_h(0.0)
        .pt(TOP_BAR_H + 14.0)
        .pb(TRANSPORT_CLEARANCE)
        .px(pad)
        .child(
            col()
                .key("music-sidebar-scroll")
                .w_full()
                .h_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(ScrollFade::strength(0.0).with_end(ScrollFade::strength(20.0)))
                .child(col().w_full().gap(2.0).children(rows))
                .exo_scroll_bar(),
        )
}

pub(crate) fn top_pick_columns(f: Frame) -> (usize, f32) {
    let min_w = (f.content_w / 4.4).clamp(TOP_PICK_MIN_W, TOP_PICK_MAX_W);
    let (columns, width) = fill_columns(f.content_w, min_w, TOP_PICK_GAP);
    (columns, width.floor())
}

fn top_pick_card(
    s: &AppState,
    f: Frame,
    key: String,
    play_key: String,
    card: &PlayerCard,
    width: f32,
) -> El {
    let img = (!card.image.is_empty())
        .then(|| s.remote_image_sized(&card.image, 420.0, f.scale))
        .flatten();
    let palette = s
        .ensure_immersion_palette(&card.uri, img.as_ref())
        .unwrap_or_else(|| fallback_cover_palette(&card.title));
    let liked = is_liked_card(s, card);
    let art = el()
        .w_full()
        .h(width)
        .clip_rounded(0.0)
        .child(render_art_image(img, Some(width), 0.0, liked));
    let sub = if !card.subtitle.is_empty() {
        card.subtitle.clone()
    } else {
        String::new()
    };
    let play = IconBtn::primary(
        play_key,
        format!("Play {}", card.title),
        el().pl(1.0).child(icon_play(16.0, PRIMARY_FG)),
    )
    .size_px(MEDIA_TILE_PLAY)
    .on_press({
        let play = card.clone();
        move |s: &mut AppState| s.music_play_card(&play)
    });
    let art_box = el().w_full().child(art).child(
        el().pin(None, None, Some(MEDIA_TILE_INSET), Some(MEDIA_TILE_INSET))
            .group_opacity(0.0, 1.0)
            .child(play),
    );
    let caption = col()
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(3.0)
        .fill(palette.primary)
        .child(
            text(card.title.clone())
                .font(type_row_title())
                .color(FG)
                .w_full()
                .truncate(),
        )
        .children((!sub.is_empty()).then(|| {
            text(sub.clone())
                .font(type_detail())
                .color(fg_on_art())
                .w_full()
                .truncate()
        }));
    let hover_ring = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(RADIUS_COVER)
        .outline(ART_RING_WIDTH, ART_RING_GAP, art_ring())
        .group_opacity(0.0, 1.0)
        .inert()
        .a11y_hidden();
    let uri = card.uri.clone();
    let kind = card.kind.clone();
    let title = card.title.clone();
    let menu_card = card.clone();
    focus_rings(
        el().key(key)
            .role("button")
            .label(if sub.is_empty() {
                title.clone()
            } else {
                format!("{title}, {sub}")
            })
            .w(width)
            .radius(RADIUS_COVER)
            .clip_rounded(RADIUS_COVER)
            .hit()
            .cursor(Cursor::Pointer)
            .focusable(true)
            .hover_group()
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .on_press(move |s: &mut AppState| {
                s.music_open_card(uri.clone(), kind.clone(), title.clone())
            })
            .on_secondary_press(move |s: &mut AppState, p, _| {
                s.media.music_menu = Some(MusicMenu::CardMore {
                    card: menu_card.clone(),
                    point: (p.x, p.y),
                });
            })
            .child(col().w_full().child(art_box).child(caption)),
        RADIUS_COVER,
    )
    .child(hover_ring)
}

fn top_picks_section(s: &AppState, f: Frame, section: &PlayerSection, skip: usize) -> Option<El> {
    let items: Vec<&PlayerCard> = section.items.iter().skip(skip).collect();
    if items.is_empty() {
        return None;
    }
    let (columns, width) = top_pick_columns(f);
    let shown = items.len().min(columns);
    let tiles = items
        .iter()
        .take(shown)
        .enumerate()
        .map(|(j, card)| {
            top_pick_card(
                s,
                f,
                format!("music-pick-{j}"),
                format!("music-pick-play-{j}"),
                card,
                width,
            )
        })
        .collect();
    let action = section.more.as_ref().map(|more| {
        let uri = more.uri.clone();
        let kind = more.kind.clone();
        section_action(
            "music-picks-more",
            "See all",
            "See all, Top picks for you".into(),
        )
        .on_press(move |s: &mut AppState| {
            s.music_open_card(uri.clone(), kind.clone(), "Top picks for you".into())
        })
    });
    Some(
        col()
            .key("music-top-picks")
            .w_full()
            .child(media_section_head(
                "music-picks-head",
                "Top picks for you",
                action,
            ))
            .child(el().h(SHELF_HEAD_GAP))
            .child(tile_rows(columns, tiles)),
    )
}

fn recent_section(s: &AppState, f: Frame) -> El {
    shelf(
        s,
        f,
        Shelf {
            id: "music-recent-shelf".into(),
            key: "music-recent".into(),
            title: "Recently played",
            items: &s.media.music_recent,
            more: None,
            whole: false,
        },
    )
}

fn home_library_section(s: &AppState, f: Frame) -> Option<El> {
    if s.media.music_library.is_empty() {
        return None;
    }
    let lists: Vec<usize> = s
        .media
        .music_library
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            matches!(
                c.kind.as_str(),
                "playlist" | "collection" | "folder" | "episodes"
            )
        })
        .map(|(i, _)| i)
        .collect();
    let (title, shown, tab) = if lists.is_empty() {
        (
            "Your library",
            (0..s.media.music_library.len()).collect::<Vec<_>>(),
            None,
        )
    } else {
        ("Your playlists", lists, core_filter(s, "playlists"))
    };
    let columns = list_columns(f.content_w);
    let rows = shown
        .into_iter()
        .take(columns * 3)
        .filter_map(|i| {
            let card = s.media.music_library.get(i)?;
            Some(library_row(s, i, card, true, f.scale))
        })
        .collect();
    let target = tab.unwrap_or_default();
    let action = section_action(
        "music-home-library-all",
        "See all",
        format!("See all, {title}"),
    )
    .on_press(move |s: &mut AppState| s.music_show_library(Some(target.clone())));
    Some(
        col()
            .key("music-home-library")
            .w_full()
            .child(media_section_head(
                "music-home-library-head",
                title,
                Some(action),
            ))
            .child(list_rows(columns, rows)),
    )
}

pub(crate) fn library_notices(s: &AppState) -> Option<El> {
    if let Some(ref err) = s.media.music_library_error {
        return Some(
            row()
                .w_full()
                .gap(CONTROL_GAP * 1.5)
                .center_y()
                .child(
                    text(err.clone())
                        .font(type_detail())
                        .color(bad())
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    Btn::quiet("music-lib-retry", "Try again")
                        .compact()
                        .on_press(|s: &mut AppState| s.load_music_library()),
                ),
        );
    }
    if let Some(ref fail) = s.media.music_library_failed {
        return Some(text(fail.clone()).font(type_detail()).color(bad()).wrap());
    }
    s.media.music_library_said.as_ref().map(|(said, _)| {
        text(said.clone())
            .font(type_detail())
            .color(fg_secondary())
            .role("status")
    })
}

fn home_body(s: &AppState, f: Frame) -> El {
    if s.media.music_home_loading
        && s.media.music_home_sections.is_empty()
        && s.media.music_recent.is_empty()
    {
        return wait_view(s, f);
    }
    let mut body = col().w_full().gap(SECTIONS_GAP);
    body = body.children(library_notices(s));
    let mut has_content = false;
    let picks = s
        .media
        .music_home_sections
        .first()
        .filter(|section| !section.items.is_empty())
        .map_or(0, |section| {
            let (columns, _) = top_pick_columns(f);
            section.items.len().min(columns)
        });
    if picks > 0 {
        has_content = true;
        if let Some(section) = s.media.music_home_sections.first() {
            body = body.children(top_picks_section(s, f, section, 0));
        }
    }
    if !s.media.music_recent.is_empty() {
        has_content = true;
        body = body.child(recent_section(s, f));
    }
    for (idx, section) in s.media.music_home_sections.iter().enumerate() {
        let skip = if idx == 0 { picks } else { 0 };
        if section.items.len() > skip {
            has_content = true;
            if idx == 0 {
                let rest = PlayerSection {
                    title: section.title.clone(),
                    more: section.more.clone(),
                    items: section.items.iter().skip(picks).cloned().collect(),
                };
                body = body.child(shelf_section(s, f, 0, &rest));
            } else {
                body = body.child(shelf_section(s, f, idx, section));
            }
        }
    }
    if !has_content {
        let failed = s
            .media
            .music_home_error
            .as_deref()
            .filter(|m| !m.trim().is_empty());
        body = body.child(
            col()
                .key("music-home-empty-state")
                .w_full()
                .py(40.0)
                .gap(CONTROL_GAP * 2.0)
                .items_center()
                .child(
                    text(failed.unwrap_or("Nothing on Home yet.").to_string())
                        .font(type_body())
                        .color(if failed.is_some() {
                            bad()
                        } else {
                            fg_secondary()
                        })
                        .wrap(),
                )
                .child(
                    Btn::quiet("music-home-retry", "Try again")
                        .on_press(|s: &mut AppState| s.refresh_music_home()),
                ),
        );
    }
    body.children(home_library_section(s, f))
}

pub(crate) fn core_filter(s: &AppState, tab: &str) -> Option<String> {
    let options = if s.media.music_library_top_filters.is_empty() {
        &s.media.music_library_filters
    } else {
        &s.media.music_library_top_filters
    };
    let label = CORE_TABS.iter().find(|(id, _)| *id == tab)?.1;
    options
        .iter()
        .find(|o| o.name.eq_ignore_ascii_case(label) || o.id.eq_ignore_ascii_case(tab))
        .map(|o| o.id.clone())
}

pub(crate) fn songs_label(s: &AppState) -> &'static str {
    if s.media.music_songs_liked || s.media.music_service == MusicService::Spotify {
        s.media.music_service.liked_name()
    } else {
        "Songs"
    }
}

fn service_select(s: &AppState) -> El {
    let label = s.media.music_service.label();
    let open = matches!(s.media.music_menu, Some(MusicMenu::Service));
    select_trigger(
        SelectTrigger::new("music-service", format!("{label}, music service"), label).open(open),
        |s: &mut AppState, _| {
            s.media.music_menu = match s.media.music_menu {
                Some(MusicMenu::Service) => None,
                _ => Some(MusicMenu::Service),
            };
        },
    )
}

pub(crate) fn search_box(s: &AppState, width: f32) -> El {
    search_field(
        "music-search-input",
        &s.media.music_search_edit,
        "Search music",
    )
    .placeholder("Songs, albums, artists")
    .clear_key("music-search-clear")
    .width(width)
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
    .key("music-search-box")
}

fn create_label(s: &AppState) -> &'static str {
    if s.media.music_service.has_folders() {
        "Create"
    } else {
        "New playlist"
    }
}

fn create_button(s: &AppState) -> El {
    let folders = s.media.music_service.has_folders();
    let open = matches!(s.media.music_menu, Some(MusicMenu::LibraryCreate));
    let label = create_label(s);
    let mut button = IconBtn::quiet("music-lib-create", label, icon_plus(16.0, FG));
    if folders {
        button = button.expanded(open);
    }
    button
        .on_press(|s: &mut AppState| {
            if s.media.music_service.has_folders() {
                s.media.music_menu = match s.media.music_menu {
                    Some(MusicMenu::LibraryCreate) => None,
                    _ => Some(MusicMenu::LibraryCreate),
                };
            } else {
                s.music_start_new_playlist(None);
            }
        })
        .help(tip(s, label, Shortcut::Create))
}

pub(crate) fn nav_title(s: &AppState) -> String {
    match &s.media.music_nav {
        MusicNav::Home => "Home".into(),
        MusicNav::Library => crate::music_pages::library_title(s),
        MusicNav::Songs => songs_label(s).into(),
        MusicNav::Search => "Search".into(),
        MusicNav::Browse { title: Some(t), .. } => t.clone(),
        _ => "Music".into(),
    }
}

fn page_tools(s: &AppState, f: Frame) -> El {
    let search_w = (f.content_w * 0.24).clamp(200.0, HEAD_SEARCH_W).floor();
    let mut tools = row().h(HEAD_H).items_end().pb(9.0).gap(CONTROL_GAP);
    if f.vw >= 1500.0 {
        tools = tools.child(search_box(s, search_w));
    }
    if matches!(s.media.music_nav, MusicNav::Library)
        && let Some(select) = crate::music_pages::filter_select(s)
    {
        tools = tools.child(select);
    }
    tools.child(create_button(s))
}

fn page_head(s: &AppState, f: Frame) -> El {
    let title = nav_title(s);
    let head = row()
        .w(f.content_w)
        .h(HEAD_H)
        .justify_between()
        .items_end()
        .pb(9.0)
        .gap(HEAD_GAP)
        .child(
            text(title)
                .key("music-section-title")
                .font(type_page_title())
                .color(FG)
                .role("heading")
                .mb(-2.0),
        )
        .child(page_tools(s, f));
    el().key("music-head")
        .w_full()
        .sticky_top(TOP_BAR_H)
        .child(glass_under("music-head", true))
        .child(col().w_full().child(head).child(divider_strong()))
}

fn scroll_page(content: El) -> El {
    col()
        .key("music-main-scroll")
        .w_full()
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_scroll_offset(glass_under_tracker("music-head"))
        .scroll_fade(ScrollFade::strength(0.0).with_end(ScrollFade::strength(28.0)))
        .child(content)
        .exo_page_scroll_bar()
}

pub(crate) fn detail_message(words: String, ink: Color) -> El {
    text(words).font(type_body()).color(ink).py(24.0).wrap()
}

fn room_page(s: &AppState, f: Frame) -> El {
    let body = match &s.media.music_nav {
        MusicNav::Home => home_body(s, f),
        MusicNav::Library => library_page(s, f),
        MusicNav::Songs => songs_page(s, f),
        MusicNav::Search => {
            if let Some(ref err) = s.media.music_page_error {
                detail_message(err.clone(), bad())
            } else if let Some(ref data) = s.media.music_page_data {
                search_page(s, f, data)
            } else if s.media.music_search_edit.text.trim().is_empty() {
                detail_message(
                    format!("Search {}", s.media.music_service.label()),
                    fg_secondary(),
                )
            } else {
                crate::music_pages::rows_skeleton("music-search-wait", 6)
            }
        }
        MusicNav::Browse { .. } => {
            if let Some(ref err) = s.media.music_page_error {
                detail_message(err.clone(), bad())
            } else if let Some(ref data) = s.media.music_page_data {
                browse_page(s, f, data)
            } else {
                crate::music_pages::shelves_skeleton(f)
            }
        }
        MusicNav::Discography { .. } | MusicNav::Collection { .. } => el(),
    };
    let back = (!s.media.music_history.is_empty()).then(|| row().w_full().child(back_button(s)));
    scroll_page(
        col()
            .w_full()
            .pt(HEAD_TOP)
            .px(PAGE_X)
            .pb(TRANSPORT_CLEARANCE)
            .child(page_head(s, f))
            .child(
                col()
                    .w_full()
                    .pt(SECTIONS_GAP)
                    .gap(CONTROL_GAP * 2.0)
                    .children(back)
                    .child(body),
            ),
    )
}

pub(crate) fn back_label(s: &AppState) -> String {
    let words = match s.media.music_history.last() {
        None | Some(MusicNav::Home) => "Music".to_string(),
        Some(MusicNav::Library) => "Library".to_string(),
        Some(MusicNav::Songs) => songs_label(s).to_string(),
        Some(MusicNav::Search) => "Search".to_string(),
        Some(MusicNav::Browse { title, .. }) => title.clone().unwrap_or_else(|| "New".into()),
        Some(MusicNav::Discography { .. }) => "Discography".to_string(),
        Some(MusicNav::Collection { title, .. }) => title.clone(),
    };
    if words.chars().count() > 28 {
        let mut short: String = words.chars().take(27).collect();
        short.push('…');
        short
    } else {
        words
    }
}

pub(crate) fn go_back(s: &mut AppState) {
    if s.media.music_history.is_empty() {
        s.music_reset_nav(MusicNav::Home);
    } else {
        s.music_go_back();
    }
}

fn back_button(s: &AppState) -> El {
    let name = format!("Back to {}", back_label(s));
    IconBtn::quiet("music-back-btn", name.clone(), icon_chevron_left(16.0, FG))
        .on_press(|s: &mut AppState| go_back(s))
        .help(tip(s, &name, Shortcut::Back))
}

pub(crate) fn back_row(s: &AppState) -> El {
    row()
        .key("music-back-row")
        .w_full()
        .h(CONTROL_H)
        .center_y()
        .justify_between()
        .child(back_button(s))
        .child(
            IconBtn::quiet("music-search-open", "Search", icon_search(16.0, FG))
                .on_press_tx(|s: &mut AppState, tx| focus_search(s, tx))
                .help(tip(s, "Search", Shortcut::Search)),
        )
}

fn main_panel(s: &AppState, f: Frame) -> El {
    let content = match &s.media.music_nav {
        MusicNav::Collection { kind, .. } => match s.media.music_page_data.as_ref() {
            _ if s.media.music_page_error.is_some() => crate::music_pages::detail_shell(
                s,
                f,
                detail_message(s.media.music_page_error.clone().unwrap_or_default(), bad()),
            ),
            Some(data) if kind == "artist" => artist_page(s, f, data),
            Some(data) => item_page(s, f, data),
            None => crate::music_pages::item_skeleton(s, f),
        },
        MusicNav::Discography { .. } | MusicNav::Browse { uri: Some(_), .. } => {
            let body = match (&s.media.music_page_error, &s.media.music_page_data) {
                (Some(err), _) => detail_message(err.clone(), bad()),
                (None, Some(data)) => {
                    if matches!(s.media.music_nav, MusicNav::Discography { .. }) {
                        discography_page(s, f, data)
                    } else {
                        browse_page(s, f, data)
                    }
                }
                (None, None) => crate::music_pages::shelves_skeleton(f),
            };
            crate::music_pages::detail_shell(s, f, body)
        }
        _ if s.media.music_room_state == MusicRoomState::Loading
            && s.media.music_home_sections.is_empty()
            && s.media.music_recent.is_empty() =>
        {
            scroll_page(
                col()
                    .w_full()
                    .pt(HEAD_TOP)
                    .px(PAGE_X)
                    .pb(TRANSPORT_CLEARANCE)
                    .child(page_head(s, f))
                    .child(el().w_full().pt(SECTIONS_GAP).child(wait_view(s, f))),
            )
        }
        _ => room_page(s, f),
    };
    el().key("music-main-panel")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(content)
}

thread_local! {
    static MINI_SEEK_GROWTH: Live<f32> = Live::new(1.0);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

pub(crate) fn mini_fallback_width(top_bar_width: f32, slot: crate::state::MiniBarSlot) -> f32 {
    if top_bar_width > 0.0 {
        let nav_w = if top_bar_width < 1260.0 { 604.0 } else { 646.0 };
        let tools_w = 193.0;
        let nav_right = top_bar_width * 0.5 + nav_w * 0.5;
        let tools_left = top_bar_width - GAP - tools_w;
        (tools_left - nav_right - 12.0 - GAP).max(0.0)
    } else {
        match slot {
            crate::state::MiniBarSlot::Inline => 416.0,
            crate::state::MiniBarSlot::Medium => 196.0,
            crate::state::MiniBarSlot::Compact => 96.0,
            crate::state::MiniBarSlot::Hidden => 0.0,
        }
    }
}

fn mini_seek_track(
    width: f32,
    fraction: f32,
    dragging: bool,
    disabled: bool,
    reduced_motion: bool,
) -> El {
    let frac = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let len = width.max(MINI_SEEK_THUMB);
    let filled = len * frac;
    let r = MINI_SEEK_THUMB * 0.5;
    let thumb_at = filled.clamp(r, (len - r).max(r)) - r;
    let bar_at = (MINI_SEEK_HIT - MINI_SEEK_TRACK) * 0.5;
    let thumb_y = (MINI_SEEK_HIT - MINI_SEEK_THUMB) * 0.5;

    let fill = el()
        .radius(RADIUS_PILL)
        .fill(FG)
        .motion(MOTION_OUT)
        .w(filled)
        .h(MINI_SEEK_TRACK);
    let bar = el()
        .key("bar")
        .a11y_hidden()
        .absolute(0.0, bar_at)
        .w(len)
        .h(MINI_SEEK_TRACK)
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

    let growth = MINI_SEEK_GROWTH.with(Clone::clone);
    let thumb = el()
        .key("thumb")
        .a11y_hidden()
        .absolute(thumb_at, thumb_y)
        .size(MINI_SEEK_THUMB, MINI_SEEK_THUMB)
        .radius(RADIUS_PILL)
        .fill(FG)
        .motion(MOTION_OUT)
        .group_opacity(if dragging { 1.0 } else { 0.0 }, 1.0)
        .live_scale(growth.smooth_with(Anim::INSTANT).rest(MOTION_IN));

    focus_rings(root, RADIUS_PILL)
        .hover_group()
        .hover_motion(MOTION_IN, MOTION_OUT)
        .on_hover_change_any(move |inside, tx| {
            if inside && !reduced_motion {
                growth.pulse(0.6, 1.0, Duration::ZERO);
            }
            tx.live_only();
        })
        .child(bar)
        .child(thumb)
}

fn seek_value_text(pos_ms: Option<f64>, dur_ms: Option<i64>) -> String {
    format!(
        "{} of {}",
        format_time_clock(pos_ms),
        format_time_clock(dur_ms.map(|d| d as f64))
    )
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
    ground: Ground,
) -> El {
    if is_immersion {
        s.media.music_live_imm_width.set(width);
    } else {
        s.media.music_live_bar_width.set(width);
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
    let mut track = Slider::new(key, "Seek", width, frac)
        .live(live_fill, live_thumb)
        .reveal_thumb()
        .ground(track_ground(ground))
        .dragging(s.media.music_seek_dragging)
        .disabled(seekable.is_none())
        .build()
        .a11y_value(seek_value_text(pos_ms, dur_ms));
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

fn track_ground(surface: Ground) -> Ground {
    if surface.is_art() {
        Ground::Glass
    } else {
        surface
    }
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

fn volume_slider(s: &AppState, key_prefix: &str, width: f32, reveal: bool, ground: Ground) -> El {
    let pct = if s.media.music_muted {
        0.0
    } else {
        s.media.music_volume.clamp(0.0, 1.0) as f32
    };
    let words = volume_percent(s).map_or_else(|| "Unknown".to_string(), |v| format!("{v}%"));
    let mut slider = Slider::new(
        format!("{key_prefix}-vol-slider"),
        "Music volume",
        width,
        pct,
    )
    .ground(track_ground(ground))
    .dragging(s.media.music_volume_dragging);
    if reveal {
        slider = slider.reveal_thumb();
    }
    let slider = slider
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

#[allow(clippy::too_many_arguments)]
fn transport_button(
    key: String,
    name: &str,
    help: String,
    icons: (El, El),
    reason: Option<&str>,
    checked: Option<bool>,
    ground: Ground,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let mut button = IconBtn::quiet(key, name, icons.0)
        .checked_icon(icons.1)
        .ground(control_ground(ground))
        .disabled(reason.is_some());
    if let Some(on) = checked {
        button = button.checked(on);
    }
    let node = button.on_press(on_press);
    match reason {
        Some(reason) => node.help(format!("{name}. {reason}")),
        None => node.help(help),
    }
}

pub(crate) fn like_label(s: &AppState) -> String {
    format!("Save to {}", s.media.music_service.liked_name())
}

fn verdict_controls(s: &AppState, prefix: &str, ground: Ground) -> El {
    let mut r = row().gap(CONTROL_GAP).center_y();
    if !s.media.music_track_uri.is_empty() {
        let name = like_label(s);
        r = r.child(transport_button(
            format!("{prefix}-like"),
            &name,
            tip(s, &name, Shortcut::Like),
            (icon_heart_outline(16.0, FG), exo_kit::icon_heart(16.0, FG)),
            None,
            Some(s.media.music_liked),
            ground,
            |s: &mut AppState| s.music_toggle_like(),
        ));
        if s.media.music_service.has_dislike() {
            r = r.child(transport_button(
                format!("{prefix}-dislike"),
                "Dislike",
                tip(s, "Dislike", Shortcut::Dislike),
                (
                    icon_thumbs_down(16.0, FG),
                    icon_thumbs_down_filled(16.0, FG),
                ),
                None,
                Some(s.media.music_disliked),
                ground,
                |s: &mut AppState| s.music_toggle_dislike(),
            ));
        }
    }
    r
}

fn playback_controls(s: &AppState, prefix: &str, play_size: f32, ground: Ground) -> El {
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let has_track = pb.is_some();
    let playing = pb.is_some_and(|p| p.is_playing());
    let can_shuffle = s.media.music_can_shuffle || has_track;
    let can_repeat = s.media.music_can_repeat || has_track;
    let idle = (!has_track).then_some("Nothing playing");

    let shuffle = transport_button(
        format!("{prefix}-shuffle"),
        "Shuffle",
        tip(s, "Shuffle", Shortcut::Shuffle),
        (icon_shuffle(16.0, FG), icon_shuffle_filled(16.0, FG)),
        (!can_shuffle).then_some("Nothing to shuffle"),
        Some(s.media.music_shuffle),
        ground,
        |s: &mut AppState| s.music_toggle_shuffle(),
    );
    let previous = transport_button(
        format!("{prefix}-prev"),
        "Previous",
        tip(s, "Previous", Shortcut::Previous),
        (icon_skip_back(16.0, FG), icon_skip_back(16.0, FG)),
        idle,
        None,
        ground,
        |s: &mut AppState| s.music_control("previous"),
    );
    let can_play_now =
        has_track || (prefix != "music-immersion" && s.music_fallback_play_target().is_some());
    let play_label = if playing {
        "Pause music"
    } else if can_play_now {
        "Play music"
    } else {
        "Nothing to play"
    };
    let mut play = primary_circle_play_btn(
        format!("{prefix}-toggle"),
        play_label,
        play_size,
        playing,
        !can_play_now,
        |s: &mut AppState| s.music_transport_toggle(),
    );
    play = if can_play_now {
        play.help(tip(s, play_label, Shortcut::Play))
    } else {
        play.help("Nothing to play. Choose something first")
    };
    let next = transport_button(
        format!("{prefix}-next"),
        "Next",
        tip(s, "Next", Shortcut::Next),
        (icon_skip_forward(16.0, FG), icon_skip_forward(16.0, FG)),
        idle,
        None,
        ground,
        |s: &mut AppState| s.music_control("next"),
    );
    let repeat = s.media.music_repeat;
    let (plain, filled, state) = match repeat {
        2 => (
            icon_repeat_one(16.0, FG),
            icon_repeat_one_filled(16.0, FG),
            "This song",
        ),
        1 => (
            icon_repeat(16.0, FG),
            icon_repeat_filled(16.0, FG),
            "All songs",
        ),
        _ => (icon_repeat(16.0, FG), icon_repeat_filled(16.0, FG), "Off"),
    };
    let repeat_button = transport_button(
        format!("{prefix}-repeat"),
        "Repeat",
        tip(s, "Repeat", Shortcut::Repeat),
        (plain, filled),
        (!can_repeat).then_some("Nothing to repeat"),
        Some(repeat > 0),
        ground,
        |s: &mut AppState| s.music_cycle_repeat(),
    )
    .a11y_value(state);

    let mut center = row()
        .gap(CONTROL_GAP)
        .center_y()
        .child(shuffle)
        .child(previous)
        .child(play)
        .child(next)
        .child(repeat_button);

    if let Some(ref device) = s.media.music_elsewhere_device_id {
        let id = device.clone();
        center = center.child(
            Btn::quiet(format!("{prefix}-play-here"), "Play here")
                .ground(control_ground(ground))
                .on_press(move |s: &mut AppState| s.music_transfer_device(&id)),
        );
    }
    center
}

fn page_shows_playing_art(s: &AppState) -> bool {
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

fn playing_place(s: &AppState) -> Option<(usize, usize)> {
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

fn bar_word(
    key: &'static str,
    label: &str,
    icons: (El, El),
    checked: bool,
    ground: Ground,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Btn::quiet(key, label)
        .icon(icons.0)
        .checked_icon(icons.1)
        .checked(checked)
        .ground(control_ground(ground))
        .on_press(on_press)
}

fn bar_pill_width(label: &str) -> f32 {
    rune::text::advance(label, type_control()) + 16.0 + CONTROL_ICON_GAP + CONTROL_PAD_X * 2.0
}

fn mute_button(s: &AppState, key: String, ground: Ground) -> El {
    let icon = if s.media.music_volume < 0.5 {
        icon_volume_low(16.0, FG)
    } else {
        icon_volume(16.0, FG)
    };
    transport_button(
        key,
        "Mute music",
        "Mute music".into(),
        (icon, icon_volume_mute_filled(16.0, FG)),
        None,
        Some(s.media.music_muted),
        ground,
        |s: &mut AppState| {
            s.wake_immersion_controls(None);
            s.music_toggle_mute();
        },
    )
}

pub(crate) struct BarTools {
    pub device: bool,
    pub immersive: bool,
    pub video: bool,
    pub volume_w: f32,
    pub width: f32,
}

pub(crate) fn bar_tools(s: &AppState, vw: f32, room: f32) -> BarTools {
    let wants_video = s.media.music_can_video && s.media.music_service.has_video();
    let wants_device = s.media.music_service.has_devices();
    let volume_w = (vw * 0.05)
        .clamp(TRANSPORT_VOL_MIN, TRANSPORT_VOL_MAX)
        .round();
    let volume = TRANSPORT_BTN + TRANSPORT_VOL_GAP + volume_w;
    let mut width = TRANSPORT_BTN * 3.0 + volume + TRANSPORT_TOOL_GAP * 3.0;
    let mut take = |wanted: bool, extra: f32| {
        let fits = wanted && width + extra + TRANSPORT_TOOL_GAP <= room;
        if fits {
            width += extra + TRANSPORT_TOOL_GAP;
        }
        fits
    };
    let device = take(wants_device, bar_pill_width(&device_label(s)));
    let immersive = take(true, TRANSPORT_BTN);
    let video = take(wants_video, bar_pill_width("Video"));
    BarTools {
        device,
        immersive,
        video,
        volume_w,
        width,
    }
}

struct BarSizes {
    inset: f32,
    pad: f32,
    left_w: f32,
    center_w: f32,
    right_w: f32,
    tools: BarTools,
}

fn bar_sizes(s: &AppState, vw: f32, over_art: bool) -> BarSizes {
    let (inset, pad, share, center_max) = if over_art {
        (TRANSPORT_INSET_ART, TRANSPORT_PAD_ART, 0.33, 600.0)
    } else {
        (PAGE_X, TRANSPORT_PAD, 0.31, 560.0)
    };
    let inner = (vw - inset * 2.0 - pad * 2.0).max(480.0);
    let gaps = TRANSPORT_GAP * 2.0;
    let center_w = (vw * share)
        .clamp(300.0, center_max)
        .min(inner - gaps - TRANSPORT_LEFT_MIN - TRANSPORT_TOOLS_MIN)
        .max(240.0)
        .floor();
    let sides = (inner - center_w - gaps).max(240.0);
    let tools = bar_tools(s, vw, sides - TRANSPORT_LEFT_MIN);
    let right_w = (sides * 0.5).max(tools.width).ceil();
    BarSizes {
        inset,
        pad,
        left_w: (sides - right_w).max(120.0).floor(),
        center_w,
        right_w,
        tools,
    }
}

pub(crate) fn bar_tools_now(s: &AppState) -> BarTools {
    bar_sizes(s, viewport(s).0, over_art(s)).tools
}

fn transport_bar(s: &AppState, f: Frame) -> El {
    let art_ground = f.ground.is_art();
    let ground = if art_ground {
        Ground::Art
    } else {
        Ground::Void
    };
    let BarSizes {
        inset,
        pad,
        left_w,
        center_w,
        right_w,
        tools,
    } = bar_sizes(s, f.vw, art_ground);

    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let title = pb
        .map(|p| p.title.as_str())
        .or(s.media.music_player_title.as_deref())
        .unwrap_or("Nothing playing");
    let artist = pb.map(|p| p.artist.as_str()).unwrap_or("");
    let album = pb.map(|p| p.album.as_str()).unwrap_or("");
    let quiet = ground.muted_ink();
    let secondary = if art_ground {
        fg_on_art()
    } else {
        fg_secondary()
    };

    let detail = if let Some((ref err, _)) = s.media.music_bar_failed {
        Some((err.clone(), bad()))
    } else if s.media.music_elsewhere_device_id.is_some() {
        Some((format!("Playing on {}", device_label(s)), FG))
    } else {
        let second = match playing_place(s) {
            Some((at, total)) => format!("track {at} of {total}"),
            None => album.to_string(),
        };
        let words = [artist, second.as_str()]
            .into_iter()
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        (!words.is_empty()).then_some((words, secondary))
    };

    let show_art = !page_shows_playing_art(s);
    let like_w = if s.media.music_track_uri.is_empty() {
        0.0
    } else if s.media.music_service.has_dislike() {
        TRANSPORT_BTN * 2.0 + CONTROL_GAP + 12.0
    } else {
        TRANSPORT_BTN + 12.0
    };
    let art_w = if show_art { TRANSPORT_ART + 12.0 } else { 0.0 };
    let words_w = (left_w - art_w - like_w).max(60.0);
    let title_w = rune::text::advance(title, type_row_title())
        .ceil()
        .min(words_w);

    let track_key = if !s.media.music_track_uri.is_empty() {
        s.media.music_track_uri.as_str()
    } else {
        title
    };

    let words = col()
        .min_w(0.0)
        .max_w(words_w)
        .gap(2.0)
        .child(
            text(title.to_string())
                .font(type_row_title())
                .color(FG)
                .w(title_w)
                .truncate(),
        )
        .children(detail.map(|(line, ink)| {
            text(line)
                .key("music-bar-detail")
                .font(type_detail())
                .color(ink)
                .max_w(words_w)
                .truncate()
        }));

    let mut left = row().w(left_w).min_w(0.0).gap(12.0).center_y();
    if show_art {
        let mut art = el()
            .key("music-bar-art")
            .size(TRANSPORT_ART, TRANSPORT_ART)
            .radius(RADIUS_SMALL)
            .matched(format!("music-now-playing-art-{track_key}"))
            .motion(MOTION_FLIGHT)
            .child(render_art_image(
                s.current_playback_art(f.scale),
                Some(TRANSPORT_ART),
                RADIUS_SMALL,
                false,
            ));
        if pb.is_some() {
            let name = format!("{title}, open immersive view");
            art = focus_rings(
                art.role("button")
                    .label(name.clone())
                    .focusable(true)
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .hover(hover_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .help(name)
                    .on_press_tx(|s: &mut AppState, tx| {
                        open_music_immersion(s, tx, "music-bar-art")
                    }),
                RADIUS_SMALL,
            );
        }
        left = left.child(art);
    }
    let left = left
        .child(words)
        .child(verdict_controls(s, "music-bar", ground));

    let pos_ms = s.media.current_position_ms();
    let dur_ms = pb.and_then(|p| p.duration_ms);
    let can_seek = pb.is_some_and(|p| p.can_seek);
    let time_font = type_detail().features("'tnum' 1");
    let seek_w = center_w - (TRANSPORT_TIME_W + TRANSPORT_TIME_GAP) * 2.0;
    let progress = row()
        .gap(TRANSPORT_TIME_GAP)
        .center_y()
        .child(
            row().w(TRANSPORT_TIME_W).justify_end().child(
                text(format_time_clock(pos_ms))
                    .live_text(&s.media.music_live_pos_text)
                    .font(time_font)
                    .color(quiet),
            ),
        )
        .child(seek_slider(
            s,
            "music-bar-seek",
            seek_w,
            pos_ms,
            dur_ms,
            can_seek,
            false,
            ground,
        ))
        .child(
            text(format_time_clock(dur_ms.map(|d| d as f64)))
                .font(time_font)
                .color(quiet)
                .w(TRANSPORT_TIME_W),
        );
    let play_size = if art_ground {
        TRANSPORT_PLAY_ART
    } else {
        TRANSPORT_PLAY
    };
    let center = col()
        .w(center_w)
        .items_center()
        .child(playback_controls(s, "music", play_size, ground))
        .child(progress);

    let lyrics_on = s.media.music_panel == Some(MusicPanel::NowPlaying)
        && s.media.music_now_tab == NowPlayingTab::Lyrics;
    let queue_on = s.media.music_panel == Some(MusicPanel::Queue);
    let devices_on = s.media.music_panel == Some(MusicPanel::Devices);
    let mut right = row()
        .w(right_w)
        .min_w(0.0)
        .justify_end()
        .gap(TRANSPORT_TOOL_GAP)
        .center_y()
        .child(transport_button(
            "music-panel-np".into(),
            "Lyrics",
            tip(s, "Lyrics", Shortcut::Lyrics),
            (icon_lyrics(16.0, FG), icon_lyrics_filled(16.0, FG)),
            None,
            Some(lyrics_on),
            ground,
            move |s: &mut AppState| {
                if lyrics_on {
                    s.music_toggle_panel(MusicPanel::NowPlaying);
                } else {
                    s.media.music_now_tab = NowPlayingTab::Lyrics;
                    s.music_open_panel(MusicPanel::NowPlaying);
                }
            },
        ))
        .child(transport_button(
            "music-panel-queue".into(),
            "Queue",
            tip(s, "Queue", Shortcut::Queue),
            (icon_queue(16.0, FG), icon_queue_filled(16.0, FG)),
            None,
            Some(queue_on),
            ground,
            |s: &mut AppState| s.music_toggle_panel(MusicPanel::Queue),
        ));
    if tools.device {
        right = right.child(bar_word(
            "music-panel-devices",
            &device_label(s),
            (icon_monitor(16.0, FG), icon_monitor_filled(16.0, FG)),
            devices_on,
            ground,
            |s: &mut AppState| s.music_toggle_panel(MusicPanel::Devices),
        ));
    }
    if tools.video {
        right = right.child(
            bar_word(
                "music-video-toggle",
                "Video",
                (icon_video(16.0, FG), icon_video_filled(16.0, FG)),
                s.media.music_video,
                ground,
                |s: &mut AppState| s.music_toggle_video(),
            )
            .help("Play music video"),
        );
    }
    let more_active = matches!(
        s.media.music_panel,
        Some(MusicPanel::ListenAlong | MusicPanel::Sound)
    ) || (devices_on && !tools.device);
    let more_open = matches!(s.media.music_menu, Some(MusicMenu::MorePanels));
    let mut more = IconBtn::quiet("music-more", "More panels", icon_more_horiz(16.0, FG))
        .ground(control_ground(ground))
        .expanded(more_open);
    if more_active {
        more = more.checked(true);
    }
    right = right.child(more.on_press(|s: &mut AppState| {
        s.media.music_menu = match s.media.music_menu {
            Some(MusicMenu::MorePanels) => None,
            _ => Some(MusicMenu::MorePanels),
        };
    }));
    if tools.immersive {
        right = right.child(
            IconBtn::quiet(
                "music-immersion",
                "Immersive view",
                icon_fullscreen(16.0, FG),
            )
            .ground(control_ground(ground))
            .checked(s.media.music_immersion)
            .on_press_tx(|s: &mut AppState, tx| open_music_immersion(s, tx, "music-immersion"))
            .help(tip(s, "Immersive view", Shortcut::Immersive)),
        );
    }
    right = right.child(
        row()
            .gap(TRANSPORT_VOL_GAP)
            .center_y()
            .child(mute_button(s, "music-mute".into(), ground))
            .child(volume_slider(s, "music-bar", tools.volume_w, true, ground)),
    );

    let bar = material(
        row()
            .key("music-transport-bar")
            .w_full()
            .h(if art_ground {
                TRANSPORT_ART_H
            } else {
                TRANSPORT_H
            })
            .px(pad)
            .gap(TRANSPORT_GAP)
            .center_y()
            .justify_between()
            .hit()
            .cursor(Cursor::Default)
            .child(left)
            .child(center)
            .child(right),
        if art_ground {
            Material::Panel.shaped(Material::Panel.shape())
        } else {
            Material::Bar.shaped(exo_kit::Shape::Radius(RADIUS_FLOAT))
        },
        ground,
    );

    row()
        .key("music-transport")
        .pin(Some(inset), None, Some(inset), Some(TRANSPORT_BOTTOM))
        .child(bar)
}

fn fallback_cover_palette(title: &str) -> CoverPalette {
    let hue = crate::state::title_hue(title);
    CoverPalette {
        primary: oklch(0.24, 0.08, hue),
        accent: oklch(0.76, 0.11, hue),
    }
}

fn immersion_level_bars(s: &AppState, accent: Color) -> El {
    let mut bars = row()
        .key("music-immersion-eq")
        .a11y_hidden()
        .h(MUSIC_LEVEL_BAR_MAX_H)
        .gap(3.0)
        .items_end();
    for (i, live_bar) in s.media.music_live_bars.iter().enumerate() {
        let frac = (i as f32) / ((MUSIC_LEVEL_BAR_COUNT - 1) as f32);
        let alpha = 0.56 + 0.36 * frac;
        bars = bars.child(
            el().w(MUSIC_LEVEL_BAR_W).h(MUSIC_LEVEL_BAR_MAX_H).child(
                el().absolute(0.0, 0.0)
                    .radius(MUSIC_LEVEL_BAR_W * 0.5)
                    .fill(accent.alpha(alpha))
                    .live_rect(live_bar),
            ),
        );
    }
    bars
}

fn immersion_up_next_strip(s: &AppState, tracks: &[&PlayerTrack], scale: f32) -> El {
    let mut cards = row().w_full().gap(CONTROL_GAP).justify_center();
    for (i, track) in tracks.iter().enumerate() {
        let uri = track.uri.clone();
        let uid = track.uid.clone();
        let can_skip = !uri.is_empty() || !uid.is_empty();
        let item = MediaRow::new(format!("music-immersion-next-{i}"), track.title.clone())
            .label(format!(
                "{} by {}, play now",
                track.title,
                track.artist_line()
            ))
            .height(MEDIA_ROW_TALL_H)
            .divider(false)
            .lead(render_art(
                s,
                &track.image,
                Some(MEDIA_THUMB),
                RADIUS_SMALL,
                false,
                scale,
            ))
            .sub_text(track.artist_line());
        let node = if can_skip {
            item.build_with(move |node| {
                node.on_press(move |s: &mut AppState| {
                    s.wake_immersion_controls(None);
                    if !uid.is_empty() {
                        s.music_queue_edit("skipTo", json!({ "uri": uri, "uid": uid }));
                    } else {
                        s.music_play_uri(&uri, None, None);
                    }
                })
            })
        } else {
            item.passive()
        };
        cards = cards.child(el().grow(1.0).w(0.0).min_w(0.0).max_w(306.0).child(node));
    }

    col()
        .key("music-immersion-up-next")
        .w_full()
        .max_w(1010.0)
        .gap(CONTROL_GAP)
        .items_center()
        .child(text("Up next").font(type_label()).color(fg_on_art()))
        .child(cards)
}

fn immersion_drawer_panel(s: &AppState, panel: MusicPanel, avail_h: f32, scale: f32) -> El {
    let title = match panel {
        MusicPanel::Queue => "Queue",
        MusicPanel::Devices => "Play on",
        _ => panel.label(),
    };
    let ground = Ground::Glass;
    let _scope = GroundScope::enter(ground);
    let body = match panel {
        MusicPanel::Queue => queue_panel(s, scale),
        MusicPanel::Devices => devices_panel(s),
        _ => col(),
    };
    let drawer_h = avail_h.clamp(320.0, 900.0);
    let drawer_w = if viewport(s).0 >= PANEL_WIDE_FROM {
        PANEL_WIDE_W
    } else {
        PANEL_W
    };

    material(
        col()
            .key("music-immersion-drawer")
            .w(drawer_w)
            .h(drawer_h)
            .padding(14.0)
            .gap(10.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(text(title).font(type_title()).color(FG))
                    .child(
                        IconBtn::plain(
                            "music-immersion-drawer-close",
                            "Close panel",
                            exo_kit::icon_close(16.0, FG),
                        )
                        .on_press(|s: &mut AppState| {
                            s.media.music_immersion_drawer = None;
                            s.wake_immersion_controls(None);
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
                    .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(20.0)))
                    .child(body)
                    .exo_scroll_bar(),
            ),
        Material::Smoke,
        Ground::Art,
    )
    .transition(
        Transition::offset(0.0, 16.0)
            .combined(Transition::opacity())
            .springs(SpringPair::new(MOTION_IN, MOTION_OUT)),
    )
}

fn immersion_view(s: &AppState, scale: f32) -> El {
    s.sync_music_level_watch();
    let _scope = GroundScope::enter(Ground::Art);
    let pb = s.media.playback.as_ref().filter(|p| p.has_track());
    let playing = pb.is_some_and(|p| p.is_playing());
    let focused = s.chrome.window_focused;
    let reduced = s.effective_reduce_motion();
    let level_live = s.media.music_level_available
        && playing
        && focused
        && !reduced
        && s.media.music_elsewhere_device_id.is_none();

    let title = s
        .media
        .music_player_title
        .as_deref()
        .or_else(|| pb.map(|p| p.title.as_str()))
        .unwrap_or("Nothing playing");
    let album = pb.map(|p| p.album.as_str()).unwrap_or("");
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

    let art_img = s.current_playback_art(scale);
    let palette = s
        .ensure_immersion_palette(track_key, art_img.as_ref())
        .unwrap_or_else(|| fallback_cover_palette(title));

    let (vp_w, vp_h) = viewport(s);
    let stacked = has_lyrics && vp_w < 900.0;
    let stage_px = (vp_w * 0.05).clamp(28.0, 96.0);
    let stage_gap = (vp_w * 0.03).clamp(28.0, 88.0);
    let stage_pt = TOP_BAR_H + 16.0;
    let dock_h = 104.0;
    let dock_bottom = TRANSPORT_BOTTOM;
    let stage_pb = dock_h + dock_bottom + 24.0;
    let avail_h = (vp_h - stage_pt - stage_pb).max(320.0);

    let up_next: Vec<&PlayerTrack> = if !has_lyrics {
        s.media
            .music_queue_data
            .as_ref()
            .map(|q| q.queued.iter().chain(q.next.iter()).take(3).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let art_cap = if vp_h >= 1800.0 { 820.0 } else { 600.0 };
    let art_size: f32 = if stacked {
        (avail_h * 0.32).clamp(140.0, 260.0)
    } else if has_lyrics {
        (avail_h * 0.52).min(vp_w * 0.26).clamp(200.0, art_cap)
    } else {
        let reserve = if up_next.is_empty() { 168.0 } else { 262.0 };
        (avail_h - reserve).min(vp_w * 0.30).clamp(180.0, art_cap)
    }
    .round();
    let left_col_w = if stacked {
        (vp_w - stage_px * 2.0).clamp(320.0, 480.0)
    } else {
        art_size.max(340.0).min((vp_w - stage_px * 2.0) * 0.40)
    };
    let dock_w = (vp_w - stage_px * 2.0).clamp(620.0, 1080.0);

    let title_font = if avail_h < 500.0 {
        type_title()
    } else {
        type_page_title()
    };
    let time_font = type_detail().features("'tnum' 1");

    let mut backdrop = el()
        .key(format!("music-immerse-bg-{track_key}"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .a11y_hidden()
        .transition(Transition::opacity().springs(SpringPair::new(MOTION_IN, MOTION_IN)))
        .child(
            Ambient::new(
                format!("music-immersion-{track_key}"),
                art_img.as_ref().map(|img| img.pixels()),
            )
            .layer(AmbientLayer::Haze)
            .darken(0.56)
            .left_shade(0.0)
            .top_shade(0.3)
            .bottom_shade(0.4)
            .build(vp_h),
        );
    if level_live {
        backdrop = backdrop.child(
            el().key("music-immerse-bg-bloom")
                .a11y_hidden()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .linear_gradient(
                    std::f32::consts::PI * 0.85,
                    [
                        (0.0, palette.accent.alpha(0.24)),
                        (0.46, palette.primary.alpha(0.14)),
                        (1.0, TRANSPARENT),
                    ],
                )
                .live_opacity(&s.media.music_live_bg_glow),
        );
    }

    let art_radius = RADIUS_COVER;
    let art_content = if art_img.is_some() {
        render_art_image(art_img, Some(art_size), art_radius, false)
    } else {
        el().size(art_size, art_size)
            .radius(art_radius)
            .fill(placeholder_fill())
            .center()
            .child(icon_music(20.0, fg_on_art()))
    };

    let cover_transition = if reduced {
        Transition::opacity().springs(SpringPair::new(MOTION_OUT, MOTION_OUT))
    } else {
        Transition::asymmetric(
            Transition::offset(42.0, 0.0)
                .combined(Transition::scale(0.92))
                .combined(Transition::opacity()),
            Transition::offset(-42.0, 0.0)
                .combined(Transition::scale(0.92))
                .combined(Transition::opacity()),
        )
        .springs(SpringPair::new(MOTION_IN, MOTION_OUT))
    };

    let mut art_card = el()
        .key(format!("music-immerse-art-{track_key}"))
        .size(art_size, art_size)
        .radius(art_radius)
        .clip_rounded(art_radius)
        .matched(format!("music-now-playing-art-{track_key}"))
        .motion(MOTION_FLIGHT)
        .transition(cover_transition)
        .child(art_content);
    if !s.media.music_track_uri.is_empty() {
        art_card = art_card
            .hit()
            .cursor(Cursor::Pointer)
            .on_double_press(|s: &mut AppState| {
                s.wake_immersion_controls(None);
                s.music_toggle_like();
            });
    }

    let art_frame_size = art_size + 10.0;
    let mut art_frame = el().size(art_frame_size, art_frame_size).center();
    if level_live {
        art_frame = art_frame.child(
            el().key("music-immersion-glow-ring")
                .a11y_hidden()
                .absolute(0.0, 0.0)
                .size(art_frame_size, art_frame_size)
                .radius(art_radius + 5.0)
                .fill(palette.accent.alpha(0.18))
                .shadow(0.0, 44.0, palette.accent.alpha(0.72))
                .origin(0.5, 0.5)
                .live_opacity(&s.media.music_live_ring_opacity)
                .live_scale(&s.media.music_live_ring_scale),
        );
    }
    art_frame = art_frame.child(art_card);

    let stage = if has_lyrics {
        let mut meta_col = col()
            .w_full()
            .min_w(0.0)
            .gap(4.0)
            .child(text(title).font(title_font).color(FG).w_full().truncate())
            .child(song_artists_row(s, pb, true, true));
        if !album.is_empty() {
            meta_col = meta_col.child(media_detail(album));
        }
        let mut left_col = col()
            .w(left_col_w)
            .items_start()
            .gap(if avail_h < 520.0 { 12.0 } else { 16.0 })
            .child(art_frame)
            .child(meta_col);
        if level_live {
            left_col = left_col.child(immersion_level_bars(s, palette.accent));
        }

        let scroll_y_cell = s.media.music_lyrics_scroll_y.clone();
        let lyrics_viewport = col()
            .key("music-immersion-lyrics")
            .grow(1.0)
            .min_w(0.0)
            .max_w(920.0)
            .h_full()
            .min_h(0.0)
            .clip_fade(
                0.0,
                if stacked { 32.0 } else { 56.0 },
                0.0,
                if stacked { 32.0 } else { 56.0 },
            )
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_scroll_offset(move |pos| scroll_y_cell.set(pos.offset[1]))
            .on_layout_tx(|s: &mut AppState, r, tx| {
                s.media.music_lyrics_viewport_rect.set(r);
                tx.live_only();
            })
            .child(lyrics_view(s, true));

        if stacked {
            col()
                .w_full()
                .h_full()
                .pt(stage_pt)
                .pb(stage_pb)
                .px(stage_px)
                .gap(16.0)
                .items_center()
                .child(left_col)
                .child(lyrics_viewport.w_full())
        } else {
            row()
                .w_full()
                .h_full()
                .pt(stage_pt)
                .pb(stage_pb)
                .px(stage_px)
                .gap(stage_gap)
                .justify_center()
                .center_y()
                .child(left_col)
                .child(lyrics_viewport)
        }
    } else {
        let mut sub_row = row()
            .gap(CONTROL_GAP)
            .center_y()
            .justify_center()
            .child(song_artists_row(s, pb, true, true));
        if !album.is_empty() {
            sub_row = sub_row
                .child(text("·").font(type_body()).color(fg_on_art()))
                .child(text(album).font(type_body()).color(fg_on_art()).truncate());
        }
        let mut center_col = col()
            .w_full()
            .h_full()
            .pt(stage_pt)
            .pb(stage_pb)
            .px(stage_px)
            .gap(if avail_h < 520.0 { 14.0 } else { 20.0 })
            .items_center()
            .justify_center()
            .child(art_frame)
            .child(
                col()
                    .max_w(720.0)
                    .gap(6.0)
                    .items_center()
                    .child(text(title).font(title_font).color(FG).truncate())
                    .child(sub_row),
            );
        if level_live {
            center_col = center_col.child(immersion_level_bars(s, palette.accent));
        }
        if !up_next.is_empty() {
            center_col = center_col.child(immersion_up_next_strip(s, &up_next, scale));
        }
        center_col
    };

    let imm_ground = Ground::from_media(!crate::shell::modal_scrim_active(s));
    let seek_w = (dock_w - 40.0 - 120.0).max(200.0);
    let progress = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            row().w(48.0).child(
                text(format_time_clock(pos_ms))
                    .live_text(&s.media.music_live_pos_text)
                    .font(time_font)
                    .color(FG),
            ),
        )
        .child(seek_slider(
            s,
            "music-immersion-seek",
            seek_w,
            pos_ms,
            dur_ms,
            can_seek,
            true,
            imm_ground,
        ))
        .child(
            row().w(48.0).justify_end().child(
                text(format_remaining_clock(pos_ms, dur_ms))
                    .live_text(&s.media.music_live_rem_text)
                    .font(time_font)
                    .color(FG),
            ),
        );

    let queue_open = s.media.music_immersion_drawer == Some(MusicPanel::Queue);
    let devices_open = s.media.music_immersion_drawer == Some(MusicPanel::Devices);
    let words = dock_w >= 900.0;

    let queue_btn = transport_button(
        "music-immersion-queue".into(),
        "Queue",
        "Queue".into(),
        (icon_queue(16.0, FG), icon_queue_filled(16.0, FG)),
        None,
        Some(queue_open),
        imm_ground,
        |s: &mut AppState| {
            s.wake_immersion_controls(None);
            if s.media.music_immersion_drawer == Some(MusicPanel::Queue) {
                s.media.music_immersion_drawer = None;
            } else {
                s.media.music_immersion_drawer = Some(MusicPanel::Queue);
                s.load_music_queue();
            }
        },
    );

    let leave_btn = IconBtn::quiet(
        "music-immersion-close",
        "Exit immersive view",
        icon_chevron_down(16.0, FG),
    )
    .ground(control_ground(imm_ground))
    .on_press_tx(|s: &mut AppState, tx| close_music_immersion(s, tx))
    .help(tip(s, "Exit immersive view", Shortcut::Close));

    let volume_group = row()
        .key("music-immersion-volume")
        .gap(4.0)
        .center_y()
        .child(mute_button(s, "music-immersion-mute".into(), imm_ground))
        .child(volume_slider(
            s,
            "music-immersion",
            if words { 84.0 } else { 64.0 },
            false,
            imm_ground,
        ));

    let mut right_tools = row()
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .justify_end()
        .gap(4.0)
        .center_y()
        .child(queue_btn);
    if s.media.music_service.has_devices() {
        right_tools = right_tools.child(bar_word(
            "music-immersion-devices",
            &device_label(s),
            (icon_monitor(16.0, FG), icon_monitor_filled(16.0, FG)),
            devices_open,
            imm_ground,
            |s: &mut AppState| {
                s.wake_immersion_controls(None);
                if s.media.music_immersion_drawer == Some(MusicPanel::Devices) {
                    s.media.music_immersion_drawer = None;
                } else {
                    s.media.music_immersion_drawer = Some(MusicPanel::Devices);
                    s.load_music_devices();
                }
            },
        ));
    }
    right_tools = right_tools.child(volume_group).child(leave_btn);

    let controls_row = row()
        .key("music-immersion-controls")
        .w_full()
        .h(48.0)
        .gap(12.0)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .center_y()
                .child(verdict_controls(s, "music-immersion", imm_ground)),
        )
        .child(playback_controls(
            s,
            "music-immersion",
            TRANSPORT_PLAY_STAGE,
            imm_ground,
        ))
        .child(right_tools);

    let transport_dock = material(
        col()
            .key("music-immersion-dock")
            .hit()
            .cursor(Cursor::Default)
            .on_pointer_move_local(|s: &mut AppState, _, tx| {
                s.wake_immersion_controls(Some(tx));
            })
            .w(dock_w)
            .h(dock_h)
            .px(20.0)
            .py(10.0)
            .gap(6.0)
            .justify_center()
            .child(progress)
            .child(controls_row),
        Material::Panel,
        imm_ground,
    );

    let mut dock_layer = row()
        .pin(Some(stage_px), None, Some(stage_px), Some(dock_bottom))
        .justify_center();
    if imm_ground.is_art() {
        dock_layer = dock_layer.glass_group();
    }
    let dock_layer = dock_layer
        .live_opacity(s.media.music_live_imm_chrome_opacity.smooth(MOTION_IN))
        .child(transport_dock);

    let mut root = el()
        .key("music-immersion-room")
        .role("region")
        .label("Immersive player")
        .w_full()
        .h_full()
        .fill(BG)
        .hit()
        .on_pointer_move_local(|s: &mut AppState, p, tx| {
            let woke_bar = s.note_top_bar_pointer_move(p.window_y, tx);
            s.wake_immersion_controls(if woke_bar { None } else { Some(tx) });
        })
        .on_key(|s: &mut AppState, _, _| {
            s.wake_top_bar_from_input();
            false
        })
        .transition(Transition::scale(0.97).springs(SpringPair::new(MOTION_IN, MOTION_OUT)))
        .child(backdrop)
        .child(stage)
        .child(dock_layer);

    if let Some(drawer) = s.media.music_immersion_drawer {
        root = root.child(
            el().pin(
                None,
                None,
                Some(stage_px),
                Some(dock_h + dock_bottom + 12.0),
            )
            .child(immersion_drawer_panel(s, drawer, avail_h, scale)),
        );
    }

    root
}

pub fn view(s: &AppState, scale: f32) -> El {
    s.sync_music_level_watch();
    if room_state_replaces_chrome(&s.media.music_room_state) {
        let screen = match &s.media.music_room_state {
            MusicRoomState::SignedOut => sign_in_view(s, false),
            MusicRoomState::NotPremium => sign_in_view(s, true),
            MusicRoomState::Error(msg) => error_view(s, msg),
            _ => el(),
        };
        let mut root = el()
            .key("music-room")
            .w_full()
            .h_full()
            .pt(TOP_BAR_H)
            .fill(BG)
            .child(screen);
        root = root.children(music_menus_overlay(s));
        return root;
    }

    if s.media.music_room_state == MusicRoomState::Loading
        && s.media.music_panel.is_none()
        && !s.media.music_immersion
        && matches!(s.media.music_nav, MusicNav::Home)
        && s.media.music_library.is_empty()
        && s.media.music_home_sections.is_empty()
    {
        return music_wait_room(s, Frame::of(s, scale, Ground::Void));
    }

    if s.media.music_immersion {
        return immersion_view(s, scale).children(music_menus_overlay(s));
    }

    let art = page_art(s, scale);
    let ground = Ground::from_media(art.is_some() && !crate::shell::modal_scrim_active(s));
    let f = Frame::of(s, scale, ground);
    let mut root = el().key("music-room").w_full().h_full().fill(BG);
    if let Some(ref art) = art {
        root = root.child(
            Ambient::new("music-page", Some(art.pixels()))
                .layer(AmbientLayer::Haze)
                .darken(0.6)
                .left_shade(0.0)
                .top_shade(0.3)
                .bottom_shade(0.45)
                .build(f.vh),
        );
    }
    {
        let _scope = GroundScope::enter(ground);
        let mut columns = row()
            .w_full()
            .h_full()
            .child(music_sidebar(s, f))
            .child(main_panel(s, f));
        if let Some(panel) = s.media.music_panel {
            columns = columns.child(side_panel(s, panel, f));
        }
        root = root.child(columns).child(transport_bar(s, f));
    }

    if let Some(ref sheet) = s.media.music_playlist_sheet {
        root = root.child(playlist_sheet_overlay(s, sheet, scale));
    }

    root.children(music_menus_overlay(s))
}

pub fn mini_player(s: &AppState, scale: f32, available_w: f32) -> Option<El> {
    if s.room == Room::Music
        || s.setup.beat.is_some()
        || s.key_modal_open
        || s.downloads.open
        || s.whats_new.sheet_open
        || s.props_open
    {
        return None;
    }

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

    let toggle_key = match step {
        MiniStep::Full => "mini-toggle",
        MiniStep::Medium => "mini-toggle-medium",
        MiniStep::Small | MiniStep::Tiny => "mini-toggle-compact",
        MiniStep::Hidden => "mini-toggle",
    };
    let toggle_icon = if playing {
        icon_pause(16.0, FG)
    } else {
        icon_play(16.0, FG)
    };
    let mut toggle_btn = IconBtn::plain(
        toggle_key,
        if playing { "Pause music" } else { "Play music" },
        toggle_icon,
    )
    .size_px(MINI_BTN)
    .disabled(!can_toggle)
    .on_press(|s: &mut AppState| s.music_transport_toggle());
    if can_toggle {
        toggle_btn = toggle_btn.fill(selected_fill()).hover(track_fill());
    }

    if step == MiniStep::Tiny {
        return Some(
            bar_capsule("music-mini-player", top_bar_ground)
                .w(MINI_TINY_MIN_W)
                .px(4.0)
                .gap(0.0)
                .clip_rounded(RADIUS_PILL)
                .justify_center()
                .on_hover_change(|s: &mut AppState, inside, _| {
                    if inside {
                        s.warm_music();
                    }
                })
                .child(toggle_btn),
        );
    }

    let thumb = if let Some(img) = s.current_playback_art(scale) {
        el().size(MINI_ART_SIZE, MINI_ART_SIZE)
            .radius(RADIUS_SMALL)
            .clip_rounded(RADIUS_SMALL)
            .pixels_fit(img.pixels(), SurfaceFit::Fill)
    } else {
        el().size(MINI_ART_SIZE, MINI_ART_SIZE)
            .radius(RADIUS_SMALL)
            .fill(placeholder_fill())
            .center()
            .child(icon_music(16.0, fg_secondary()))
    };

    let open_label = if !track.artist.is_empty() {
        format!("{} by {}, open Music", track.title, track.artist)
    } else {
        format!("{}, open Music", track.title)
    };

    let muted = s.media.music_muted || s.media.music_volume <= 0.001;
    let vol_pct = if muted {
        0
    } else {
        (s.media.music_volume.clamp(0.0, 1.0) * 100.0).round() as i32
    };
    let vol_icon = if muted {
        icon_volume_off(16.0, FG)
    } else if vol_pct < 50 {
        icon_volume_low(16.0, FG)
    } else {
        icon_volume(16.0, FG)
    };

    let full = step == MiniStep::Full;
    let mut mute_btn = IconBtn::plain("mini-mute", "Mute music", vol_icon)
        .checked_icon(icon_volume_mute_filled(16.0, FG))
        .ground(if top_bar_ground.is_art() {
            Ground::Glass
        } else {
            Ground::Void
        })
        .size_px(MINI_BTN);
    if full {
        mute_btn = mute_btn.checked(muted);
    } else {
        mute_btn = mute_btn.expanded(s.chrome.mini_volume_open);
    }
    let mute_btn = mute_btn
        .on_press(move |s: &mut AppState| {
            if full {
                s.music_toggle_mute();
            } else {
                s.chrome.mini_volume_open = !s.chrome.mini_volume_open;
            }
        })
        .help(if full {
            format!("Mute music ({vol_pct}%)")
        } else {
            format!("Mute music. Volume {vol_pct}%")
        });

    if step == MiniStep::Small {
        let show_mute = available_w >= MINI_SMALL_MUTE_MIN_W;
        let pill_w = if show_mute {
            MINI_SMALL_MUTE_MIN_W
        } else {
            MINI_SMALL_MIN_W
        };
        let open_btn = focus_rings(el(), RADIUS_SMALL)
            .key("mini-open-music")
            .role("button")
            .label(open_label.clone())
            .help(open_label)
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .size(MINI_ART_SIZE, MINI_ART_SIZE)
            .radius(RADIUS_SMALL)
            .center()
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press(|s: &mut AppState| {
                s.switch_room(Room::Music);
                s.music_open_panel(MusicPanel::NowPlaying);
            })
            .child(thumb);

        return Some(
            bar_capsule("music-mini-player", top_bar_ground)
                .w(pill_w)
                .px(3.0)
                .gap(if show_mute { 1.0 } else { 2.0 })
                .clip_rounded(RADIUS_PILL)
                .on_hover_change(|s: &mut AppState, inside, _| {
                    if inside {
                        s.warm_music();
                    }
                })
                .child(open_btn)
                .child(toggle_btn)
                .children(show_mute.then_some(mute_btn)),
        );
    }

    let pill_w = available_w.min(MINI_MAX_W).floor();
    let show_skip = full || pill_w >= MINI_MEDIUM_TRANSPORT_MIN_W;
    let vol_slider_w = if full {
        let t = ((pill_w - MINI_FULL_MIN_W) / (MINI_MAX_W - MINI_FULL_MIN_W)).clamp(0.0, 1.0);
        (64.0 + t * 20.0).round()
    } else {
        0.0
    };
    let pad_l = 5.0;
    let pad_r = if full { 10.0 } else { 4.0 };
    let art_gap = if full { 8.0 } else { 6.0 };
    let transport_gap = if full { 6.0 } else { 4.0 };
    let transport_w = if show_skip { 28.0 * 3.0 + 4.0 } else { 28.0 };
    let vol_gap = if full { 4.0 } else { 2.0 };
    let vol_w = if full {
        28.0 + 4.0 + vol_slider_w
    } else {
        28.0
    };
    let fixed_w =
        pad_l + MINI_ART_SIZE + art_gap + transport_gap + transport_w + vol_gap + vol_w + pad_r;
    let text_w = (pill_w - fixed_w).max(44.0);
    let seek_w = (text_w - 8.0).max(MINI_SEEK_THUMB);

    let controls = if show_skip {
        let mut prev_btn = IconBtn::plain("mini-prev", "Previous song", icon_skip_back(16.0, FG))
            .size_px(MINI_BTN)
            .disabled(!can_prev)
            .on_press(|s: &mut AppState| s.music_control("previous"));
        if !can_prev {
            prev_btn = prev_btn.help("Previous song. Not available");
        }

        let mut next_btn = IconBtn::plain("mini-next", "Next song", icon_skip_forward(16.0, FG))
            .size_px(MINI_BTN)
            .disabled(!can_next)
            .on_press(|s: &mut AppState| s.music_control("next"));
        if !can_next {
            next_btn = next_btn.help("Next song. Not available");
        }

        row()
            .gap(2.0)
            .center_y()
            .child(prev_btn)
            .child(toggle_btn)
            .child(next_btn)
    } else {
        row().center_y().child(toggle_btn)
    };

    let mut seek_bar = mini_seek_track(
        seek_w,
        progress,
        s.chrome.mini_dragging_seek,
        !can_seek,
        s.effective_reduce_motion(),
    );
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

    let title_style = TextStyle {
        weight: 600.0,
        ..type_detail().lh(13.0)
    };
    let single_title_style = TextStyle {
        weight: 600.0,
        ..type_detail().lh(16.0)
    };
    let artist_style = type_detail().lh(12.0);

    let mut title_btn = focus_rings(col(), RADIUS_SMALL)
        .key("mini-open-music")
        .role("button")
        .label(open_label)
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .w(text_w)
        .h(26.0)
        .px(4.0)
        .justify_center()
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .on_press(|s: &mut AppState| s.switch_room(Room::Music));

    if full && !track.artist.is_empty() {
        title_btn = title_btn
            .child(
                text(track.title.clone())
                    .font(title_style)
                    .color(FG)
                    .w_full()
                    .truncate(),
            )
            .child(
                text(track.artist.clone())
                    .font(artist_style)
                    .color(crate::shell::top_bar_backdrop(s).detail_ink())
                    .w_full()
                    .truncate(),
            );
    } else {
        title_btn = title_btn.child(
            text(track.title.clone())
                .font(single_title_style)
                .color(FG)
                .w_full()
                .truncate(),
        );
    }

    let art_trigger = el()
        .key("mini-art")
        .a11y_hidden()
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(MINI_ART_SIZE, MINI_ART_SIZE)
        .radius(RADIUS_SMALL)
        .center()
        .motion(MOTION_OUT)
        .on_press(|s: &mut AppState| s.switch_room(Room::Music))
        .child(thumb);

    let text_and_seek = col()
        .w(text_w)
        .h(34.0)
        .gap(0.0)
        .child(title_btn)
        .child(el().w(text_w).h(MINI_SEEK_HIT).px(4.0).child(seek_bar));

    let volume = if full {
        let vol_slider = crate::shell::mini_volume_slider(s, "mini-volume-slider", vol_slider_w);
        row().gap(4.0).center_y().child(mute_btn).child(vol_slider)
    } else {
        row().center_y().child(mute_btn)
    };

    Some(
        bar_capsule("music-mini-player", top_bar_ground)
            .w(pill_w)
            .pl(pad_l)
            .pr(pad_r)
            .gap(0.0)
            .clip_rounded(RADIUS_PILL)
            .on_hover_change(|s: &mut AppState, inside, _| {
                if inside {
                    s.warm_music();
                }
            })
            .child(art_trigger)
            .child(el().w(art_gap))
            .child(text_and_seek)
            .child(el().w(transport_gap))
            .child(controls)
            .child(el().w(vol_gap))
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
    if s.media.music_immersion {
        s.wake_immersion_controls(None);
        s.wake_top_bar_from_input();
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
            if s.media.music_immersion_drawer.is_some() {
                s.media.music_immersion_drawer = None;
            } else {
                close_music_immersion(s, tx);
            }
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
            Key::Left => {
                s.music_seek_by_ms(-5000.0);
                return true;
            }
            Key::Right => {
                s.music_seek_by_ms(5000.0);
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
        s.music_transport_toggle();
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
                        focus_search(s, tx);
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
                        focus_search(s, tx);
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
                        focus_search(s, tx);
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
                        focus_search(s, tx);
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
#[path = "music_stage_proof.rs"]
pub(crate) mod stage_proof;

#[cfg(all(test, windows))]
#[path = "music_host_tests.rs"]
mod host_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell;
    use rune::{Env, Mods, Runtime};

    #[test]
    fn music_home_tiles_equal_width_and_shelf_cadence() {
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
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let rect = |rt: &Runtime<AppState>, key: String| {
            rt.presented(&key)
                .unwrap_or_else(|| panic!("missing {key}"))
                .0
        };
        let tiles: Vec<[f32; 4]> = (0..6)
            .map(|i| rect(&rt, format!("music-recent-{i}")))
            .collect();
        let pitch = tiles[1][0] - tiles[0][0];
        let gutter = sidebar_width(1920.0) + exo_kit::PAGE_X;
        assert!((tiles[0][0] - gutter).abs() <= 1.0, "{tiles:?}");
        for pair in tiles.windows(2) {
            assert!(
                (pair[1][2] - pair[0][2]).abs() <= 0.5
                    && (pair[1][3] - pair[0][3]).abs() <= 0.5
                    && (pair[1][1] - pair[0][1]).abs() <= 0.5
                    && (pair[1][0] - pair[0][0] - pitch).abs() <= 0.5,
                "recent tiles drifted: {tiles:?}"
            );
        }

        let picks: Vec<[f32; 4]> = (0..3)
            .map(|i| rect(&rt, format!("music-pick-{i}")))
            .collect();
        let c1 = rect(&rt, "music-card-1-0".into());
        let c2 = rect(&rt, "music-card-2-0".into());
        let shelf_12 = c2[1] - c1[1];
        let pick_pitch = picks[1][0] - picks[0][0];
        assert!(
            (picks[0][0] - tiles[0][0]).abs() <= 0.5
                && picks
                    .iter()
                    .all(|pick| (pick[1] - picks[0][1]).abs() <= 0.5)
                && picks.windows(2).all(|pair| {
                    (pair[1][0] - pair[0][0] - pick_pitch).abs() <= 0.5
                        && (pair[1][2] - pair[0][2]).abs() <= 0.5
                })
                && picks[0][3] > tiles[0][3],
            "top picks must start at the page edge and run taller than a shelf tile:              picks={picks:?} tiles={tiles:?}"
        );
        assert!(
            (c1[0] - tiles[0][0]).abs() <= 0.5 && shelf_12 > 200.0,
            "shelf alignment drifted: c1={c1:?} c2={c2:?} d12={shelf_12}"
        );
    }

    const ANY_RES: [(f32, f32); 9] = [
        (900.0, 720.0),
        (1280.0, 720.0),
        (1366.0, 768.0),
        (1600.0, 900.0),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3440.0, 1440.0),
        (3840.0, 2160.0),
        (900.0, 1400.0),
    ];

    fn home_frame_rects(rt: &Runtime<AppState>) -> (Vec<[f32; 4]>, usize) {
        let mut seen: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
        for e in rt.elements() {
            let Some(key) = e.key.as_deref() else {
                continue;
            };
            let Some(rest) = key.strip_prefix("music-pick-") else {
                continue;
            };
            if let Ok(index) = rest.parse::<usize>() {
                seen.insert(index);
            }
        }
        let picks = seen.len();
        let rects = [
            "music-sidebar",
            "music-main-scroll",
            "music-section-title",
            "music-lib-create",
            "music-side-home",
            "music-transport",
        ]
        .iter()
        .map(|k| rt.presented(k).unwrap_or_else(|| panic!("missing {k}")).0)
        .collect();
        (rects, picks)
    }

    #[test]
    fn music_home_fits_every_window_size_without_clipping_or_sideways_scroll() {
        let mut last_picks = 0;
        let mut last_width = 0.0;
        for (w, h) in ANY_RES {
            let mut rt = Runtime::new(
                stage_proof::base(),
                shell::view,
                (w, h),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let (rects, picks) = home_frame_rects(&rt);
            let [sidebar, scroll, title, create, home, bar] =
                [rects[0], rects[1], rects[2], rects[3], rects[4], rects[5]];
            assert!(
                sidebar[0] >= -0.5 && sidebar[0] + sidebar[2] <= scroll[0] + 0.5,
                "sidebar {sidebar:?} overlaps the page {scroll:?} at {w}x{h}"
            );
            assert!(
                title[0] >= scroll[0] + exo_kit::PAGE_X - 1.0
                    && title[0] + title[2] <= scroll[0] + scroll[2] + 0.5,
                "title {title:?} leaves the page at {w}x{h}: scroll={scroll:?}"
            );
            assert!(
                create[0] >= scroll[0] && create[0] + create[2] <= w + 0.5,
                "page tools {create:?} run past the window at {w}x{h}"
            );
            assert!(
                home[2] >= 28.0 && home[3] >= 28.0,
                "a nav row must stay a 28 px target at {w}x{h}: {home:?}"
            );
            assert!(
                bar[0] + bar[2] <= w + 0.5 && bar[1] + bar[3] <= h + 0.5,
                "the player bar leaves the window at {w}x{h}: {bar:?}"
            );
            assert!(picks >= 1, "no top picks at {w}x{h}");
            if w > last_width {
                assert!(
                    picks >= last_picks,
                    "top pick columns must grow with width: {picks} at {w} after {last_picks}"
                );
                last_picks = picks;
            }
            last_width = w;
            assert!(
                sidebar[2] >= SIDEBAR_MIN_W - 0.5,
                "the named sidebar keeps its minimum width at {w}x{h}: {sidebar:?}"
            );
        }
    }

    #[test]
    fn music_home_resizes_continuously_every_eighty_pixels() {
        let mut last_picks = 0;
        let mut w = 900.0;
        while w <= 3840.0 {
            let mut rt = Runtime::new(
                stage_proof::base(),
                shell::view,
                (w, 720.0),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let (rects, picks) = home_frame_rects(&rt);
            let [sidebar, scroll, title, create, ..] =
                [rects[0], rects[1], rects[2], rects[3], rects[4], rects[5]];
            assert!(
                sidebar[0] + sidebar[2] <= scroll[0] + 0.5 && scroll[0] + scroll[2] <= w + 0.5,
                "panes overlap or leave the window at {w}px: {sidebar:?} {scroll:?}"
            );
            assert!(
                title[0] + title[2] <= scroll[0] + scroll[2] + 0.5
                    && create[0] + create[2] <= w + 0.5,
                "header overflows at {w}px: {title:?} {create:?}"
            );
            assert!(
                picks >= last_picks,
                "picks shrank from {last_picks} to {picks} at {w}px"
            );
            last_picks = picks;
            w += 80.0;
        }
    }

    #[test]
    fn music_home_survives_display_scale_and_the_largest_text_size() {
        for (w, h, scale) in [(2560.0_f32, 1440.0_f32, 1.25_f32), (2560.0, 1440.0, 1.5)] {
            let logical = (w / scale, h / scale);
            let mut rt = Runtime::new(
                stage_proof::base(),
                shell::view,
                logical,
                Env::new(true, scale),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let (rects, picks) = home_frame_rects(&rt);
            assert!(
                rects[0][0] + rects[0][2] <= rects[1][0] + 0.5,
                "sidebar collides at {scale} scale"
            );
            assert!(picks >= 1);
            assert!(rects[3][0] + rects[3][2] <= logical.0 + 0.5);
        }
        let mut state = stage_proof::base();
        state.set_text_size("large");
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let title = rt.presented("music-section-title").expect("title").0;
        let scroll = rt.presented("music-main-scroll").expect("scroll").0;
        assert!(
            title[0] + title[2] <= scroll[0] + scroll[2] + 0.5,
            "the page title must stay inside the page at the largest text size: {title:?}"
        );
        exo_kit::set_text_scale(1.0);
    }

    #[test]
    fn music_loading_skeleton_keeps_the_home_layout_and_names_the_wait() {
        let mut state = AppState::default();
        state.room = Room::Music;
        state.media.music_service = MusicService::Apple;
        state.media.music_room_state = MusicRoomState::Loading;
        state.media.music_nav = MusicNav::Home;
        state.media.music_panel = None;
        state.media.music_immersion = false;
        state.media.music_home_sections.clear();
        state.media.music_recent.clear();
        state.media.music_library.clear();
        state.media.playback = None;
        let mut rt = Runtime::new(state, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let rect = |key: &str| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("missing {key}"))
                .0
        };
        let sidebar = rect("music-wait-sidebar");
        let main = rect("music-wait-main");
        let head = rect("music-wait-head");
        let picks = rect("music-wait-picks");
        assert!(
            sidebar[0] + sidebar[2] <= main[0] + 0.5,
            "the loading skeleton keeps the sidebar column: {sidebar:?} {main:?}"
        );
        assert!(
            head[0] >= main[0] && picks[0] >= main[0] + exo_kit::PAGE_X - 1.0,
            "the skeleton repeats the Home layout: head={head:?} picks={picks:?} main={main:?}"
        );
        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("Opening Apple Music…"),
            "the waiting skeleton must name what it is opening: {a11y}"
        );
        assert!(rt.presented("music-pick-0").is_none());
        assert!(rt.presented("music-sidebar").is_none());
    }

    #[test]
    fn music_immersion_fills_a_wide_window() {
        let mut state = stage_proof::base();
        state.media.music_immersion = true;
        state.media.music_lyrics_uri = state.media.music_track_uri.clone();
        let mut rt = Runtime::new(state, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let rect = |key: &str| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("missing {key}"))
                .0
        };
        let art = rect("music-immerse-art-spotify:track:3");
        let lyrics = rect("music-immersion-lyrics");
        let dock = rect("music-immersion-dock");
        assert!(
            art[3] >= 1440.0 * 0.34,
            "immersive art must be large on a 1440-tall window: {art:?}"
        );
        assert!(
            lyrics[0] >= art[0] + art[2] - 0.5,
            "lyrics sit to the right of the art: art={art:?} lyrics={lyrics:?}"
        );
        assert!(
            lyrics[0] + lyrics[2] <= 2560.0 - 48.0 + 0.5,
            "the lyrics column fills the stage: {lyrics:?}"
        );
        assert!(
            dock[2] >= 900.0,
            "the immersive dock widens with the window: {dock:?}"
        );
    }

    #[test]
    fn music_header_and_sidebar_share_page_edges() {
        for size in [(1280.0, 800.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
            let mut state = AppState::default();
            state.room = Room::Music;

            let mut rt = Runtime::new(state, shell::view, size, Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let rect = |key: &str| {
                rt.presented(key)
                    .unwrap_or_else(|| panic!("missing {key}"))
                    .0
            };
            let sidebar = rect("music-sidebar");
            let title = rect("music-section-title");
            let create = rect("music-lib-create");
            let service = rect("music-service");
            let mid = |r: [f32; 4]| r[1] + r[3] * 0.5;
            assert!(
                (title[0] - (sidebar[0] + sidebar[2] + exo_kit::PAGE_X)).abs() <= 1.0,
                "page title must start at the page gutter after the sidebar at {size:?}:                  sidebar={sidebar:?} title={title:?}"
            );
            assert!(
                (create[0] + create[2] - (size.0 - exo_kit::PAGE_X)).abs() <= 1.0,
                "the page tools must end on the right gutter at {size:?}: create={create:?}"
            );
            assert!(
                service[0] >= sidebar[0]
                    && service[0] + service[2] <= sidebar[0] + sidebar[2]
                    && (mid(service) - mid(service)).abs() <= 1.0,
                "the music service picker belongs in the sidebar at {size:?}:                  sidebar={sidebar:?} service={service:?}"
            );
            assert!(
                title[1] < service[1] + service[3],
                "the page title must sit on the header line above the shelves at {size:?}"
            );
            if size.0 >= 1500.0 {
                let search = rect("music-search-box");
                assert!(
                    title[0] + title[2] <= search[0] + 0.5
                        && search[0] + search[2] <= create[0] + 0.5
                        && (mid(search) - mid(create)).abs() <= 1.0,
                    "search and create share one line at {size:?}: {search:?} {create:?}"
                );
            }
            let first = rect("music-pick-0");
            assert!(
                (first[0] - title[0]).abs() <= 1.0,
                "shelves must align with the page title at {size:?}: title={title:?} first={first:?}"
            );
        }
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
            if capture {
                state.open_context_menu(
                    crate::state::ContextMenuTarget::CaptureButton,
                    1740.0,
                    30.0,
                );
            } else {
                state.library_more_open = true;
            }

            assert!(mini_player(&state, 1.0, 416.0).is_some());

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
            MINI_SEEK_TRACK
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

        rt.update(|st, _| st.music_open_nav(MusicNav::Library));
        rt.frame(5.0);
        rt.settle_all();
        rt.frame(6.0);
        let (lib_scroll, _) = rt.presented("music-main-scroll").expect("library scroll");
        for _ in 0..30 {
            rt.wheel_xy(
                lib_scroll[0] + lib_scroll[2] * 0.5,
                lib_scroll[1] + lib_scroll[3] * 0.5,
                0.0,
                -400.0,
            );
            rt.frame(6.0 + 1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(7.0);
        let (last_lib, _) = rt.presented("music-lib-24").expect("last library row");
        assert!(
            last_lib[1] + last_lib[3] <= bar[1] + 0.5,
            "last library row {last_lib:?} covered by transport bar {bar:?}"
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
            crate::settings_state::SettingsSection::General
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
        assert!(
            rt.presented("music-immersion-eq").is_none(),
            "level visual must stay hidden when no real audio level has arrived"
        );
        assert!(rt.presented("music-immersion-controls").is_some());
        assert!(rt.presented("music-lyric-0").is_some());

        let mounted = rt
            .state
            .apply_music_level(&serde_json::json!({ "peak": 0.68, "available": true }));
        assert!(mounted, "first available level sample should mount eq once");
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(rt.presented("music-immersion-eq").is_some());
        assert!(rt.presented("music-immersion-glow-ring").is_some());

        let steady_commit = rt
            .state
            .apply_music_level(&serde_json::json!({ "peak": 0.44, "available": true }));
        assert!(
            !steady_commit,
            "steady-state level ticks must update live bindings with zero view commits"
        );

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
            (1..=exo_kit::EXO_MAX_BACKDROP_BLURS).contains(&glass_count),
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
            .find("music-pick-play-0")
            .expect("music-pick-play-0 button");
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
            .find("music-pick-play-1")
            .expect("music-pick-play-1 button");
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

            let (dock, _) = rt
                .presented("music-immersion-dock")
                .expect("transport dock");
            let (controls, _) = rt
                .presented("music-immersion-controls")
                .expect("controls row");
            let (volume, _) = rt
                .presented("music-immersion-volume")
                .expect("volume group");
            let (lyrics, _) = rt
                .presented("music-immersion-lyrics")
                .expect("lyrics viewport");

            assert!(
                dock[0] >= 0.0
                    && dock[0] + dock[2] <= w + 0.5
                    && dock[1] >= 0.0
                    && dock[1] + dock[3] <= h + 0.5,
                "{w}x{h}: transport dock clipped outside viewport: {dock:?}"
            );
            assert!(
                controls[0] >= dock[0] - 0.5
                    && controls[0] + controls[2] <= dock[0] + dock[2] + 0.5
                    && controls[1] >= dock[1] - 0.5
                    && controls[1] + controls[3] <= dock[1] + dock[3] + 0.5,
                "{w}x{h}: controls row clipped outside dock: controls={controls:?} dock={dock:?}"
            );
            assert!(
                volume[0] >= controls[0] - 0.5
                    && volume[0] + volume[2] <= controls[0] + controls[2] + 0.5
                    && volume[1] >= controls[1] - 0.5
                    && volume[1] + volume[3] <= controls[1] + controls[3] + 0.5,
                "{w}x{h}: volume group clipped outside controls row: volume={volume:?} controls={controls:?}"
            );
            assert!(
                lyrics[0] >= 0.0
                    && lyrics[0] + lyrics[2] <= w + 0.5
                    && lyrics[1] >= TOP_BAR_H
                    && lyrics[1] + lyrics[3] <= dock[1] + 0.5
                    && lyrics[3] >= 360.0,
                "{w}x{h}: lyrics viewport mis-sized or clipped: lyrics={lyrics:?} dock={dock:?}"
            );

            let button_keys = [
                "music-immersion-like",
                "music-immersion-dislike",
                "music-immersion-shuffle",
                "music-immersion-prev",
                "music-immersion-toggle",
                "music-immersion-next",
                "music-immersion-repeat",
                "music-immersion-queue",
                "music-immersion-mute",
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
        use rune::render::{Gpu, Offscreen};
        use std::path::PathBuf;

        let out_dir = PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let mut capture = |name: &str, state: AppState, w: u32, h: u32| {
            let mut rt = Runtime::new(
                state,
                shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0);

            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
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
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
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
        s.media.music_recent.clear();
        s.media.music_home_sections.clear();
        s.media.music_library.clear();
        s.media.music_panel = Some(MusicPanel::ListenAlong);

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

        let target = |rt: &Runtime<AppState>, key: &str| {
            let info = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"));
            assert!(info.focusable, "{key} must be keyboard focusable");
            assert!(
                info.rect[2] >= 24.0 && info.rect[3] >= 24.0,
                "{key} target too small: {:?}",
                info.rect
            );
        };
        for key in [
            "music-song-row-artist-0",
            "music-song-row-album-0",
            "music-lyric-0",
        ] {
            target(&rt, key);
        }
        rt.update(|st, _| st.music_open_nav(MusicNav::Library));
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0);
        for key in ["music-lib-0", "music-lib-play-0", "music-lib-0-more"] {
            target(&rt, key);
        }
        rt.update(|st, _| st.media.music_nav = MusicNav::Songs);
        rt.frame(1.0 + 1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0);

        let elems = rt.elements();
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
        let mini_open = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("mini-open-music"))
            .expect("mini-open-music");
        assert!(
            mini_open.focusable,
            "mini player open button must be focusable"
        );
        assert!(
            mini_open.rect[2] >= 24.0 && mini_open.rect[3] >= 22.0,
            "mini player open button too small: {:?}",
            mini_open.rect
        );
        let (art_rect, _) = rt.presented("mini-art").expect("mini-art");
        assert!(
            art_rect[2] >= 28.0 && art_rect[3] >= 28.0,
            "mini player art too small: {art_rect:?}"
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
            .find(|e| e.key.as_deref() == Some("music-side-home"))
            .expect("music-side-home");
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
    fn music_library_and_track_lists_are_virtualized() {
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

        let mounted = |rt: &Runtime<AppState>, prefix: &str| {
            rt.elements()
                .iter()
                .filter(|e| {
                    e.key.as_deref().is_some_and(|k| {
                        k.strip_prefix(prefix)
                            .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
                    })
                })
                .count()
        };
        let mounted_songs = mounted(&rt, "music-song-row-");
        assert!(
            mounted_songs > 0 && mounted_songs < 80,
            "songs list should virtualize 200 items, mounted {mounted_songs}"
        );

        rt.update(|st, _| st.music_open_nav(MusicNav::Library));
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0);
        let lib: Vec<[f32; 4]> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                e.key.as_deref().is_some_and(|k| {
                    k.strip_prefix("music-lib-")
                        .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
                })
            })
            .map(|e| e.rect)
            .collect();
        let left = lib.iter().map(|r| r[0]).fold(f32::MAX, f32::min);
        let lines = lib.iter().filter(|r| (r[0] - left).abs() < 1.0).count();
        assert!(
            lines > 0 && lines < 80 && lib.len() <= 100,
            "library should virtualize 500 items, mounted {} in {lines} lines",
            lib.len()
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
            LyricsLine, LyricsWord, MusicPlayback, PlayerAlbumRef, PlayerArtist, PlayerDevice,
            PlayerHeader, PlayerTrack, PlayerViewData, SpotifyAudio, SpotifyEq, SpotifyEqFilter,
        };
        use rune::render::{Gpu, Offscreen};
        use std::path::PathBuf;

        let out_dir = PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let mut capture =
            |name: &str, state: Box<AppState>, w: u32, h: u32, scroll_bottom: bool| {
                let mut rt = Runtime::new(
                    *state,
                    shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                );
                exo_kit::proof::as_window(&mut rt);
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
                ..Default::default()
            });
            pl
        };

        for (tag, w, h) in [
            ("1080p", 1920u32, 1080u32),
            ("800p", 1280u32, 800u32),
            ("1440p", 2560u32, 1440u32),
        ] {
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

    #[test]
    #[ignore = "writes top bar mini player GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_topbar_mini_player_proof() {
        std::thread::Builder::new()
            .name("topbar-mini-proof".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(render_topbar_mini_player_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_topbar_mini_player_proof_inner() {
        use exo_rpc::MusicPlayback;
        use rune::render::{Gpu, Offscreen};
        use std::io::Cursor as IoCursor;
        use std::path::PathBuf;

        let out_dir = PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let prefix = std::env::var("EXO_PROOF_PREFIX").unwrap_or_default();

        let cover_img = {
            let mut rgba = image::RgbaImage::new(56, 56);
            for y in 0..56u32 {
                for x in 0..56u32 {
                    let fx = x as f32 / 55.0;
                    let fy = y as f32 / 55.0;
                    let r = (36.0 + 185.0 * fx * (1.0 - fy * 0.45)).round() as u8;
                    let g = (24.0 + 70.0 * (1.0 - fx) + 60.0 * fy).round() as u8;
                    let b = (92.0 + 140.0 * (1.0 - fx * 0.35)).round() as u8;
                    rgba.put_pixel(x, y, image::Rgba([r, g, b, 255]));
                }
            }
            let mut png_bytes = Vec::new();
            image::DynamicImage::ImageRgba8(rgba)
                .write_to(&mut IoCursor::new(&mut png_bytes), image::ImageFormat::Png)
                .expect("encode cover png");
            let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
            let img = cache.load(png_bytes);
            img.wait().expect("decode cover png");
            img
        };

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let mut capture = |name: &str, state: AppState, w: u32, h: u32| {
            let mut rt = Runtime::new(
                state,
                shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0);

            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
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
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(
                out_dir.join(format!("{prefix}{name}")),
                &pixels,
                w,
                h,
                image::ColorType::Rgba8,
            )
            .expect("save proof png");
        };

        let playing_state = || {
            let mut s = AppState::with_demo_games();
            s.room = Room::Library;
            s.media.music_service = MusicService::Spotify;
            s.media.music_room_state = MusicRoomState::Running;
            s.media.music_volume = 0.78;
            s.media.music_muted = false;
            s.media.current_art = Some(cover_img.clone());
            s.media.playback = Some(MusicPlayback {
                status: "playing".into(),
                title: "Midnight City".into(),
                artist: "M83".into(),
                album: "Hurry Up, We’re Dreaming".into(),
                position_ms: Some(102_000),
                duration_ms: Some(243_000),
                can_play: true,
                can_pause: true,
                can_prev: true,
                can_next: true,
                can_seek: true,
                ..Default::default()
            });
            s
        };

        for (w, h) in [(1280, 800), (1440, 900), (1920, 1080), (2560, 1440)] {
            capture(&format!("playing-{w}x{h}.png"), playing_state(), w, h);
        }

        let mut idle = AppState::with_demo_games();
        idle.room = Room::Library;
        idle.media.music_service = MusicService::Spotify;
        idle.media.music_room_state = MusicRoomState::Running;
        idle.media.music_volume = 0.78;
        idle.media.music_muted = false;
        idle.media.playback = None;
        idle.media.current_art = None;
        capture("nothing-playing-1920x1080.png", idle, 1920, 1080);
    }

    fn rects_intersect(a: [f32; 4], b: [f32; 4]) -> bool {
        let eps = 0.25;
        a[0] + a[2] > b[0] + eps
            && b[0] + b[2] > a[0] + eps
            && a[1] + a[3] > b[1] + eps
            && b[1] + b[3] > a[1] + eps
    }

    fn sample_playing_state() -> AppState {
        let mut s = AppState::with_demo_games();
        s.room = Room::Library;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_volume = 0.78;
        s.media.music_muted = false;
        s.media.playback = Some(exo_rpc::MusicPlayback {
            status: "playing".into(),
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We’re Dreaming".into(),
            position_ms: Some(102_000),
            duration_ms: Some(243_000),
            can_play: true,
            can_pause: true,
            can_prev: true,
            can_next: true,
            can_seek: true,
            ..Default::default()
        });
        s
    }

    #[test]
    fn top_bar_mini_player_layout_steps_and_non_overlap_across_widths() {
        let mut pill_w_1920 = 0.0_f32;
        let mut pill_w_2560 = 0.0_f32;
        let mut seen = Vec::new();

        for (vw, vh) in [
            (1180.0_f32, 800.0_f32),
            (1280.0, 800.0),
            (1440.0, 900.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
        ] {
            let mut rt = Runtime::new(
                sample_playing_state(),
                shell::view,
                (vw, vh),
                Env::new(true, 1.0),
            );
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0);

            let (search, _) = rt.presented("search-capsule").expect("search-capsule");
            let (nav, _) = rt.presented("nav-capsule").expect("nav-capsule");
            let (mini, _) = rt
                .presented("music-mini-player")
                .expect("music-mini-player");
            let (tools, _) = rt.presented("titlebar-tools").expect("titlebar-tools");

            let nav_center = nav[0] + nav[2] * 0.5;
            assert!(
                (nav_center - vw * 0.5).abs() < 1.5,
                "nav not centered at {vw}: center={nav_center}"
            );

            let capsules = [
                ("search", search),
                ("nav", nav),
                ("mini", mini),
                ("tools", tools),
            ];
            for i in 0..capsules.len() {
                for j in (i + 1)..capsules.len() {
                    assert!(
                        !rects_intersect(capsules[i].1, capsules[j].1),
                        "capsules {} {:?} and {} {:?} intersected at {vw}",
                        capsules[i].0,
                        capsules[i].1,
                        capsules[j].0,
                        capsules[j].1
                    );
                }
            }
            assert!(
                mini[0] >= nav[0] + nav[2] + 10.0,
                "mini too close to nav at {vw}: nav={nav:?} mini={mini:?}"
            );
            assert!(
                mini[0] + mini[2] <= tools[0] - GAP + 0.5,
                "mini too close to tools at {vw}: mini={mini:?} tools={tools:?}"
            );
            assert!((mini[3] - 36.0).abs() < 0.5, "mini h={} at {vw}", mini[3]);
            assert!(mini[1] + mini[3] <= 52.0, "mini exceeded top bar at {vw}");

            let has_percent_text = rt.elements().into_iter().any(|e| {
                let inside_mini = e.rect[0] >= mini[0] - 1.0
                    && e.rect[0] + e.rect[2] <= mini[0] + mini[2] + 1.0
                    && e.rect[1] >= mini[1] - 1.0
                    && e.rect[1] + e.rect[3] <= mini[1] + mini[3] + 1.0;
                inside_mini && e.text.as_deref().is_some_and(|t| t.contains('%'))
            });
            assert!(
                !has_percent_text,
                "volume percentage text must not appear in top bar mini player at {vw}"
            );

            let step = MiniStep::from_available(tools[0] - (nav[0] + nav[2]) - 12.0 - GAP);
            seen.push(step);
            if step == MiniStep::Full {
                let (title, _) = rt.presented("mini-open-music").expect("mini-open-music");
                let (seek, _) = rt.presented("mini-seek").expect("mini-seek");
                assert!(
                    !rects_intersect(title, seek) && title[1] + title[3] <= seek[1] + 0.1,
                    "title {title:?} overlapped seek {seek:?} at {vw}"
                );
                assert!(rt.presented("mini-prev").is_some());
                assert!(rt.presented("mini-toggle").is_some());
                assert!(rt.presented("mini-next").is_some());
                assert!(rt.presented("mini-mute").is_some());
                assert!(rt.presented("mini-volume-slider").is_some());
                let vol_el = rt
                    .elements()
                    .into_iter()
                    .find(|e| e.key.as_deref() == Some("mini-volume-slider"))
                    .expect("mini-volume-slider element");
                assert_eq!(vol_el.role, "slider");
                assert!(vol_el.focusable);
                assert_eq!(
                    vol_el.help.as_deref(),
                    Some("Volume 78%"),
                    "volume slider tooltip must report percent at {vw}"
                );
            } else if step == MiniStep::Medium {
                let (title, _) = rt.presented("mini-open-music").expect("mini-open-music");
                let (seek, _) = rt.presented("mini-seek").expect("mini-seek");
                assert!(
                    !rects_intersect(title, seek) && title[1] + title[3] <= seek[1] + 0.1,
                    "title {title:?} overlapped seek {seek:?} at {vw}"
                );
                assert!(rt.presented("mini-toggle-medium").is_some());
                assert!(rt.presented("mini-mute").is_some());
                assert!(rt.presented("mini-volume-slider").is_none());
            } else {
                assert!(rt.presented("mini-open-music").is_some());
                assert!(rt.presented("mini-toggle-compact").is_some());
                assert!(rt.presented("mini-mute").is_some());
                assert!(rt.presented("mini-seek").is_none());
                assert!(rt.presented("mini-volume-slider").is_none());
            }

            let glass_draws = rt
                .instances
                .iter()
                .filter(|i| i.params[1] == rune::render::KIND_LIQUID_GLASS)
                .count();
            assert!(
                glass_draws <= 9,
                "top bar glass budget exceeded at {vw}: {glass_draws}"
            );

            if (vw - 1920.0).abs() < 1.0 {
                pill_w_1920 = mini[2];
            }
            if (vw - 2560.0).abs() < 1.0 {
                pill_w_2560 = mini[2];
            }
        }

        for want in [MiniStep::Full, MiniStep::Medium] {
            assert!(seen.contains(&want), "no width reached {want:?}: {seen:?}");
        }
        assert!(
            pill_w_1920 > 400.0,
            "1920 pill width {pill_w_1920} must be wider than old fixed pill (~398px)"
        );
        assert!(
            pill_w_2560 <= MINI_MAX_W + 0.5 && pill_w_2560 >= pill_w_1920,
            "2560 pill width {pill_w_2560} expected between {pill_w_1920} and {MINI_MAX_W}"
        );
    }

    #[test]
    fn top_bar_mini_player_hides_below_the_compact_bar_and_nothing_playing_and_art_click() {
        let mut hidden_below = None;
        for vw in (880..=1260).rev().step_by(20) {
            let vw = vw as f32;
            let mut rt = Runtime::new(
                sample_playing_state(),
                shell::view,
                (vw, 800.0),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0);
            let Some((mini, _)) = rt.presented("music-mini-player") else {
                hidden_below.get_or_insert(vw);
                continue;
            };
            assert!(
                hidden_below.is_none(),
                "mini reappeared at {vw} after hiding at {hidden_below:?}"
            );
            let (nav, _) = rt.presented("nav-capsule").expect("nav");
            let (tools, _) = rt.presented("titlebar-tools").expect("tools");
            assert!(!rects_intersect(nav, mini), "nav/mini overlap at {vw}");
            assert!(!rects_intersect(mini, tools), "mini/tools overlap at {vw}");
        }
        assert!(
            hidden_below.is_some_and(|w| w >= 1160.0),
            "the mini player must hide once the bar drops below the compact width: {hidden_below:?}"
        );

        let mut idle = sample_playing_state();
        idle.media.playback = None;
        idle.media.music_recent.clear();
        idle.media.music_home_sections.clear();
        idle.media.music_library.clear();
        let mut rt_idle = Runtime::new(idle, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt_idle.frame(0.0);
        rt_idle.frame(1.0 / 60.0);
        rt_idle.settle_all();
        rt_idle.frame(1.0);
        assert!(
            rt_idle.presented("music-mini-player").is_none(),
            "empty player must not render top bar mini player capsule"
        );

        let mut disconnected = sample_playing_state();
        disconnected.media.playback = None;
        disconnected.media.music_room_state = MusicRoomState::Loading;
        let mut rt_disc = Runtime::new(
            disconnected,
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt_disc.frame(0.0);
        rt_disc.frame(1.0 / 60.0);
        assert!(rt_disc.presented("music-mini-player").is_none());

        let mut rt_art = Runtime::new(
            sample_playing_state(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt_art.frame(0.0);
        rt_art.frame(1.0 / 60.0);
        rt_art.settle_all();
        rt_art.frame(1.0);
        let (art_x, art_y) = rt_art.find("mini-art").expect("mini-art");
        rt_art.pointer_move(art_x, art_y);
        rt_art.pointer_down(art_x, art_y);
        rt_art.pointer_up(art_x, art_y);
        rt_art.frame(2.0);
        assert_eq!(rt_art.state.room, Room::Music);
    }

    #[test]
    fn immersion_cover_palette_follows_the_cover_for_its_glow() {
        use crate::media_state::extract_cover_palette;

        let w = 64u32;
        let h = 64u32;
        let mut vivid = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                if x < w / 2 {
                    vivid[idx] = 220;
                    vivid[idx + 1] = 36;
                    vivid[idx + 2] = 92;
                } else {
                    vivid[idx] = 28;
                    vivid[idx + 1] = 196;
                    vivid[idx + 2] = 232;
                }
                vivid[idx + 3] = 255;
            }
        }
        let pal = extract_cover_palette(w, h, &vivid);
        let flipped: Vec<u8> = vivid
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|px| [px[1], px[2], px[0], px[3]])
            .collect();
        let other = extract_cover_palette(w, h, &flipped);
        let apart = |a: rune::Color, b: rune::Color| {
            (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs()
        };
        assert!(
            apart(pal.primary, other.primary) > 0.05,
            "different covers must give different glow colours"
        );
        assert!(apart(pal.primary, pal.accent) > 0.15);

        let mono = vec![128u8; (w * h * 4) as usize];
        let grey = extract_cover_palette(w, h, &mono).primary;
        assert!(
            (grey.r - grey.g).abs() < 0.02 && (grey.g - grey.b).abs() < 0.02,
            "{grey:?}"
        );
    }

    #[test]
    fn immersion_level_watch_gates_strictly_on_open_focus_play_local_and_motion() {
        use exo_rpc::MusicPlayback;

        let mut state = AppState::default();
        state.room = Room::Music;
        state.media.music_room_state = MusicRoomState::Running;
        state.media.playback = Some(MusicPlayback {
            title: "Starlight".into(),
            artist: "Muse".into(),
            status: "playing".into(),
            position_ms: Some(10_000),
            duration_ms: Some(240_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            ..Default::default()
        });

        state.media.music_immersion = false;
        state.sync_music_level_watch();
        assert!(
            state.media.music_level_watch_log.borrow().is_empty(),
            "must not request level watch when immersive view is closed"
        );

        state.media.music_immersion = true;
        state.media.playback.as_mut().unwrap().status = "paused".into();
        state.sync_music_level_watch();
        assert!(
            state.media.music_level_watch_log.borrow().is_empty(),
            "must not request level watch when playback is paused"
        );

        state.media.playback.as_mut().unwrap().status = "playing".into();
        state.chrome.window_focused = false;
        state.sync_music_level_watch();
        assert!(
            state.media.music_level_watch_log.borrow().is_empty(),
            "must not request level watch when window is unfocused"
        );

        state.chrome.window_focused = true;
        state.media.music_elsewhere_device_id = Some("living-room".into());
        state.sync_music_level_watch();
        assert!(
            state.media.music_level_watch_log.borrow().is_empty(),
            "must not request level watch when playing on another device"
        );

        state.media.music_elsewhere_device_id = None;
        state.settings.reduce_motion = true;
        state.sync_music_level_watch();
        assert!(
            state.media.music_level_watch_log.borrow().is_empty(),
            "must not request level watch when Reduce motion is enabled"
        );

        state.settings.reduce_motion = false;
        state.sync_music_level_watch();
        assert_eq!(*state.media.music_level_watch_log.borrow(), vec![true]);

        state.media.playback.as_mut().unwrap().status = "paused".into();
        state.sync_music_level_watch();
        assert_eq!(
            *state.media.music_level_watch_log.borrow(),
            vec![true, false]
        );
        assert_eq!(state.media.music_live_bg_scale.get(), 1.0);
        assert_eq!(state.media.music_live_bg_glow.get(), 0.0);
        assert_eq!(state.media.music_live_ring_opacity.get(), 0.0);
    }

    #[test]
    fn immersion_pausing_reduce_motion_and_unavailable_stop_all_animation() {
        use exo_rpc::MusicPlayback;

        let mut state = AppState::default();
        state.room = Room::Music;
        state.media.music_room_state = MusicRoomState::Running;
        state.media.music_immersion = true;
        state.media.music_track_uri = "am:songs:1".into();
        state.media.playback = Some(MusicPlayback {
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            status: "playing".into(),
            position_ms: Some(30_000),
            duration_ms: Some(243_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            ..Default::default()
        });

        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.state
            .apply_music_level(&serde_json::json!({ "peak": 0.72, "available": true }));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0);
        assert!(rt.presented("music-immersion-eq").is_some());
        assert!(rt.presented("music-immersion-glow-ring").is_some());
        assert!(rt.presented("music-immerse-bg-bloom").is_some());
        assert!(rt.state.media.music_live_bg_scale.get() > 1.0);

        rt.state.music_control("pause");
        let redraw = rt.state.music_tick(2.0);
        assert!(!redraw);
        assert_eq!(rt.state.media.music_live_bg_scale.get(), 1.0);
        assert_eq!(rt.state.media.music_live_bg_glow.get(), 0.0);
        assert_eq!(rt.state.media.music_live_ring_opacity.get(), 0.0);
        rt.frame(2.0);
        rt.settle_all();
        rt.frame(3.0);
        assert!(
            rt.presented("music-immersion-eq").is_none(),
            "pausing must hide animated level visual"
        );
        assert!(
            rt.presented("music-immersion-glow-ring").is_none(),
            "pausing must hide animated cover glow ring"
        );

        rt.state.music_control("play");
        rt.state.settings.reduce_motion = true;
        rt.state.sync_music_level_watch();
        let rm_commit = rt
            .state
            .apply_music_level(&serde_json::json!({ "peak": 0.85, "available": true }));
        assert!(!rm_commit);
        assert_eq!(rt.state.media.music_live_bg_scale.get(), 1.0);
        rt.frame(4.0);
        rt.settle_all();
        rt.frame(5.0);
        assert!(
            rt.presented("music-immersion-eq").is_none(),
            "Reduce motion must show no animated level visual"
        );
        assert!(
            rt.presented("music-immersion-glow-ring").is_none(),
            "Reduce motion must show no animated cover glow ring"
        );
        assert!(
            rt.presented("music-immerse-bg-bloom").is_none(),
            "Reduce motion must show no animated backdrop bloom"
        );

        rt.state.settings.reduce_motion = false;
        rt.state.sync_music_level_watch();
        rt.state
            .apply_music_level(&serde_json::json!({ "peak": 0.60, "available": true }));
        let unavail_commit = rt
            .state
            .apply_music_level(&serde_json::json!({ "peak": 0.0, "available": false }));
        assert!(unavail_commit);
        rt.frame(6.0);
        rt.settle_all();
        rt.frame(7.0);
        assert!(
            rt.presented("music-immersion-eq").is_none(),
            "unavailable level must show no level visual"
        );
    }

    #[test]
    fn immersion_interactions_up_next_auto_fade_and_drawer_escape() {
        use exo_rpc::{MusicPlayback, PlayerArtist, PlayerTrack, PlayerViewData};

        let mut state = AppState::default();
        state.room = Room::Music;
        state.media.music_service = MusicService::Spotify;
        state.media.music_room_state = MusicRoomState::Running;
        state.media.music_immersion = true;
        state.media.music_track_uri = "spotify:track:t1".into();
        state.media.music_volume = 0.50;
        state.media.music_volume_known = true;
        state.media.music_clock_s = 1.0;
        state.media.music_immersion_last_activity_s.set(1.0);
        state.media.playback = Some(MusicPlayback {
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            status: "playing".into(),
            position_ms: Some(20_000),
            duration_ms: Some(243_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            ..Default::default()
        });
        state.media.music_queue_data = Some(PlayerViewData {
            queued: vec![
                PlayerTrack {
                    uri: "spotify:track:q1".into(),
                    uid: "u1".into(),
                    title: "Let It Happen".into(),
                    artists: vec![PlayerArtist {
                        name: "Tame Impala".into(),
                        uri: String::new(),
                    }],
                    ..Default::default()
                },
                PlayerTrack {
                    uri: "spotify:track:q2".into(),
                    uid: "u2".into(),
                    title: "Instant Crush".into(),
                    artists: vec![PlayerArtist {
                        name: "Daft Punk".into(),
                        uri: String::new(),
                    }],
                    ..Default::default()
                },
                PlayerTrack {
                    uri: "spotify:track:q3".into(),
                    uid: "u3".into(),
                    title: "Resonance".into(),
                    artists: vec![PlayerArtist {
                        name: "HOME".into(),
                        uri: String::new(),
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        });

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.on_key = Some(handle_key);
        rt.frame(1.0);
        rt.settle_all();
        rt.frame(1.1);

        assert!(rt.presented("music-immersion-up-next").is_some());
        assert!(rt.presented("music-immersion-next-0").is_some());
        assert!(rt.presented("music-immersion-next-2").is_some());
        assert!(rt.presented("music-immersion-devices").is_some());

        let redraw = rt.state.music_tick(6.0);
        assert!(!redraw, "controls fade must be live-only with zero redraw");
        assert!(rt.state.media.music_immersion_chrome_faded.get());
        assert_eq!(rt.state.media.music_live_imm_chrome_opacity.get(), 0.0);

        rt.check_live_only(false);
        let commits_before_move = rt.stats.commits;
        rt.pointer_move(400.0, 400.0);
        rt.frame(6.05);
        assert!(!rt.state.media.music_immersion_chrome_faded.get());
        assert_eq!(rt.state.media.music_live_imm_chrome_opacity.get(), 1.0);
        assert_eq!(
            rt.stats.commits, commits_before_move,
            "waking faded controls on pointer move must take zero commits"
        );

        let before_pos = rt.state.media.current_position_ms().unwrap();
        rt.key(KeyEvent {
            key: Key::Right,
            mods: rune::Mods::default(),
        });
        rt.frame(6.06);
        let after_right = rt.state.media.current_position_ms().unwrap();
        assert!((after_right - (before_pos + 5000.0)).abs() < 200.0);

        rt.key(KeyEvent {
            key: Key::Left,
            mods: rune::Mods::default(),
        });
        rt.frame(6.07);
        let after_left = rt.state.media.current_position_ms().unwrap();
        assert!((after_left - before_pos).abs() < 200.0);

        rt.key(KeyEvent {
            key: Key::Up,
            mods: rune::Mods::default(),
        });
        rt.frame(6.08);
        assert!((rt.state.media.music_volume - 0.55).abs() < 0.01);

        rt.key(KeyEvent {
            key: Key::Down,
            mods: rune::Mods::default(),
        });
        rt.frame(6.09);
        assert!((rt.state.media.music_volume - 0.50).abs() < 0.01);

        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: rune::Mods::default(),
        });
        rt.frame(6.10);
        assert!(!rt.state.media.playback.as_ref().unwrap().is_playing());

        let (art_x, art_y) = rt
            .find("music-immerse-art-spotify:track:t1")
            .expect("cover art");
        for _ in 0..2 {
            rt.pointer_move(art_x, art_y);
            rt.pointer_down(art_x, art_y);
            rt.frame(1.0 / 120.0);
            rt.pointer_up(art_x, art_y);
            rt.frame(1.0 / 120.0);
        }
        assert!(
            rt.state.media.music_liked,
            "double press on immersive cover should like the track"
        );

        let (qx, qy) = rt.find("music-immersion-queue").expect("queue button");
        rt.pointer_move(qx, qy);
        rt.pointer_down(qx, qy);
        rt.pointer_up(qx, qy);
        rt.frame(6.30);
        assert_eq!(
            rt.state.media.music_immersion_drawer,
            Some(MusicPanel::Queue)
        );
        assert!(rt.presented("music-immersion-drawer").is_some());

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(6.35);
        assert_eq!(rt.state.media.music_immersion_drawer, None);
        assert!(rt.state.media.music_immersion);

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(6.40);
        assert!(!rt.state.media.music_immersion);
    }

    #[test]
    #[ignore = "writes immersive music GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_immersive_proof() {
        std::thread::Builder::new()
            .name("immersive-proof".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(render_immersive_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_immersive_proof_inner() {
        use crate::image_cache::CacheRoom;
        use exo_rpc::{
            LyricsLine, LyricsWord, MusicPlayback, PlayerArtist, PlayerTrack, PlayerViewData,
        };
        use rune::render::{Gpu, Offscreen};
        use std::io::Cursor as IoCursor;
        use std::path::PathBuf;

        let out_dir = PathBuf::from(std::env::var("EXO_PROOF_DIR").unwrap_or_else(|_| {
            std::env::temp_dir()
                .join("exo-ui-review")
                .join("proof-immersive-d")
                .to_string_lossy()
                .into_owned()
        }));
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let make_cover =
            |c1: [f32; 3], c2: [f32; 3], accent: [f32; 3], ring: bool| -> rune::Image {
                let dim = 256u32;
                let mut img = image::RgbaImage::new(dim, dim);
                for y in 0..dim {
                    for x in 0..dim {
                        let fx = x as f32 / (dim - 1) as f32;
                        let fy = y as f32 / (dim - 1) as f32;
                        let diag = (fx * 0.55 + fy * 0.75).clamp(0.0, 1.0);
                        let mut r = c1[0] * (1.0 - diag) + c2[0] * diag;
                        let mut g = c1[1] * (1.0 - diag) + c2[1] * diag;
                        let mut b = c1[2] * (1.0 - diag) + c2[2] * diag;
                        let dx = fx - 0.5;
                        let dy = fy - 0.46;
                        let dist = (dx * dx + dy * dy).sqrt();
                        let disc = (1.0 - (dist / 0.30).powf(2.4)).clamp(0.0, 1.0);
                        if ring {
                            let wave = ((dist * 26.0 - fy * 6.0).sin() * 0.5 + 0.5).powf(2.0);
                            let blend = disc * (0.45 + 0.55 * wave);
                            r = r * (1.0 - blend) + accent[0] * blend;
                            g = g * (1.0 - blend) + accent[1] * blend;
                            b = b * (1.0 - blend) + accent[2] * blend;
                        } else {
                            let stripe = if fy > 0.48 && ((fy * 28.0) as i32) % 2 == 0 {
                                0.35
                            } else {
                                1.0
                            };
                            let blend = disc * stripe;
                            r = r * (1.0 - blend) + accent[0] * blend;
                            g = g * (1.0 - blend) + accent[1] * blend;
                            b = b * (1.0 - blend) + accent[2] * blend;
                        }
                        img.put_pixel(
                            x,
                            y,
                            image::Rgba([
                                (r.clamp(0.0, 1.0) * 255.0) as u8,
                                (g.clamp(0.0, 1.0) * 255.0) as u8,
                                (b.clamp(0.0, 1.0) * 255.0) as u8,
                                255,
                            ]),
                        );
                    }
                }
                let mut png = Vec::new();
                image::DynamicImage::ImageRgba8(img)
                    .write_to(&mut IoCursor::new(&mut png), image::ImageFormat::Png)
                    .expect("encode png");
                let loaded = cache.load(png);
                loaded.wait().expect("decode synthetic cover");
                loaded
            };

        let cover_a = make_cover(
            [0.14, 0.08, 0.34],
            [0.58, 0.12, 0.44],
            [0.22, 0.86, 0.96],
            false,
        );
        let cover_b = make_cover(
            [0.16, 0.05, 0.24],
            [0.68, 0.24, 0.12],
            [0.96, 0.68, 0.26],
            true,
        );
        let cover_q1 = make_cover(
            [0.06, 0.28, 0.34],
            [0.12, 0.52, 0.56],
            [0.76, 0.94, 0.88],
            true,
        );
        let cover_q2 = make_cover(
            [0.36, 0.12, 0.08],
            [0.72, 0.34, 0.14],
            [0.98, 0.82, 0.44],
            false,
        );
        let cover_q3 = make_cover(
            [0.10, 0.24, 0.16],
            [0.22, 0.52, 0.36],
            [0.78, 0.96, 0.68],
            true,
        );

        let seed_up_next_covers = |state: &mut AppState| {
            state.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
            for (url, img) in [
                ("https://demo.exo/q1.png", &cover_q1),
                ("https://demo.exo/q2.png", &cover_q2),
                ("https://demo.exo/q3.png", &cover_q3),
            ] {
                let canonical = exo_rpc::remote_art::canonical_cache_key(url);
                for dim in [36.0f32, 48.0, 64.0, 96.0, 128.0] {
                    state.images.borrow_mut().insert(
                        format!("rem:{canonical}@{dim:.0}"),
                        Some(img.clone()),
                        CacheRoom::Music,
                        dim,
                        1.0,
                    );
                }
            }
        };

        let feed_peaks = |state: &mut AppState| {
            let peaks = [
                0.22, 0.34, 0.28, 0.48, 0.62, 0.54, 0.40, 0.72, 0.86, 0.76, 0.58, 0.46, 0.66, 0.82,
                0.70, 0.78,
            ];
            for p in peaks {
                state.apply_music_level(&serde_json::json!({ "peak": p, "available": true }));
            }
        };

        let base_state = |playing: bool, with_lyrics: bool, cover: &rune::Image| -> AppState {
            let mut s = AppState::default();
            s.room = Room::Music;
            s.media.music_service = MusicService::Spotify;
            s.media.music_room_state = MusicRoomState::Running;
            s.media.music_immersion = true;
            s.media.music_can_shuffle = true;
            s.media.music_can_repeat = true;
            s.media.music_liked = true;
            s.media.music_volume = 0.74;
            s.media.music_volume_known = true;
            s.media.music_clock_s = 1.0;
            s.media.music_immersion_last_activity_s.set(1.0);
            s.media.music_playback_anchor_s = 1.0;
            s.media.current_art = Some(cover.clone());
            s.media.music_track_uri = if with_lyrics {
                "spotify:track:midnight-city".into()
            } else {
                "spotify:track:let-it-happen".into()
            };
            s.media.music_player_title = Some(if with_lyrics {
                "Midnight City".into()
            } else {
                "Let It Happen".into()
            });
            s.media.playback = Some(MusicPlayback {
                title: if with_lyrics {
                    "Midnight City".into()
                } else {
                    "Let It Happen".into()
                },
                artist: if with_lyrics {
                    "M83".into()
                } else {
                    "Tame Impala".into()
                },
                album: if with_lyrics {
                    "Hurry Up, We’re Dreaming".into()
                } else {
                    "Currents".into()
                },
                status: if playing { "playing" } else { "paused" }.into(),
                position_ms: Some(if with_lyrics { 68_500 } else { 142_000 }),
                duration_ms: Some(if with_lyrics { 243_000 } else { 467_000 }),
                can_seek: true,
                can_play: true,
                can_pause: true,
                can_prev: true,
                can_next: true,
                ..Default::default()
            });
            if with_lyrics {
                s.media.music_lyrics_synced = true;
                s.media.music_lyrics_lines = vec![
                    LyricsLine {
                        start: 52_000.0,
                        text: "Waiting in a car".into(),
                        words: vec![],
                        agent: None,
                    },
                    LyricsLine {
                        start: 58_000.0,
                        text: "Waiting for a ride in the dark".into(),
                        words: vec![],
                        agent: None,
                    },
                    LyricsLine {
                        start: 65_000.0,
                        text: "The night city grows".into(),
                        words: vec![
                            LyricsWord {
                                start: 65_000.0,
                                end: 66_000.0,
                                text: "The".into(),
                                bg: false,
                            },
                            LyricsWord {
                                start: 66_000.0,
                                end: 67_600.0,
                                text: "night".into(),
                                bg: false,
                            },
                            LyricsWord {
                                start: 67_600.0,
                                end: 69_200.0,
                                text: "city".into(),
                                bg: false,
                            },
                            LyricsWord {
                                start: 69_200.0,
                                end: 71_000.0,
                                text: "grows".into(),
                                bg: false,
                            },
                        ],
                        agent: None,
                    },
                    LyricsLine {
                        start: 72_000.0,
                        text: "Look at the horizon glow".into(),
                        words: vec![],
                        agent: None,
                    },
                    LyricsLine {
                        start: 79_000.0,
                        text: "Waiting in a car".into(),
                        words: vec![],
                        agent: None,
                    },
                    LyricsLine {
                        start: 85_000.0,
                        text: "Waiting for the right time".into(),
                        words: vec![],
                        agent: None,
                    },
                    LyricsLine {
                        start: 92_000.0,
                        text: "The city is my church".into(),
                        words: vec![],
                        agent: None,
                    },
                    LyricsLine {
                        start: 98_000.0,
                        text: "It wraps me in the sparkling twilight".into(),
                        words: vec![],
                        agent: None,
                    },
                    LyricsLine {
                        start: 105_000.0,
                        text: "Waiting in a car".into(),
                        words: vec![],
                        agent: None,
                    },
                    LyricsLine {
                        start: 112_000.0,
                        text: "Waiting for a ride in the dark".into(),
                        words: vec![],
                        agent: None,
                    },
                ];
            } else {
                seed_up_next_covers(&mut s);
                s.media.music_queue_data = Some(PlayerViewData {
                    queued: vec![
                        PlayerTrack {
                            uri: "spotify:track:q1".into(),
                            uid: "u1".into(),
                            title: "The Less I Know The Better".into(),
                            artists: vec![PlayerArtist {
                                name: "Tame Impala".into(),
                                uri: String::new(),
                            }],
                            image: "https://demo.exo/q1.png".into(),
                            ..Default::default()
                        },
                        PlayerTrack {
                            uri: "spotify:track:q2".into(),
                            uid: "u2".into(),
                            title: "Instant Crush".into(),
                            artists: vec![PlayerArtist {
                                name: "Daft Punk, Julian Casablancas".into(),
                                uri: String::new(),
                            }],
                            image: "https://demo.exo/q2.png".into(),
                            ..Default::default()
                        },
                        PlayerTrack {
                            uri: "spotify:track:q3".into(),
                            uid: "u3".into(),
                            title: "Resonance".into(),
                            artists: vec![PlayerArtist {
                                name: "HOME".into(),
                                uri: String::new(),
                            }],
                            image: "https://demo.exo/q3.png".into(),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                });
            }
            if playing {
                feed_peaks(&mut s);
            }
            s
        };

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let mut render_rt = |name: &str, rt: &mut Runtime<AppState>, w: u32, h: u32| {
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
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
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            let img = image::RgbaImage::from_raw(w, h, pixels).expect("rgba image");
            let path = out_dir.join(name);
            img.save(&path).expect("save png");
        };

        for (w, h, tag) in [
            (1920u32, 1080u32, "1920x1080"),
            (1280u32, 800u32, "1280x800"),
            (2560u32, 1440u32, "2560x1440"),
        ] {
            for (kind, state) in [
                ("immersive-lyrics", base_state(true, true, &cover_a)),
                ("immersive-no-lyrics", base_state(true, false, &cover_b)),
                ("immersive-paused", base_state(false, true, &cover_a)),
            ] {
                let mut rt = Runtime::new(
                    state,
                    shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                );
                exo_kit::proof::as_window(&mut rt);
                rt.frame(0.0);
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                rt.frame(1.0);
                render_rt(&format!("{kind}-{tag}.png"), &mut rt, w, h);
            }

            let mut rt = Runtime::new(
                base_state(true, true, &cover_a),
                shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0);

            rt.state.media.music_track_uri = "spotify:track:let-it-happen".into();
            rt.state.media.music_player_title = Some("Let It Happen".into());
            rt.state.media.current_art = Some(cover_b.clone());
            if let Some(ref mut pb) = rt.state.media.playback {
                pb.title = "Let It Happen".into();
                pb.artist = "Tame Impala".into();
                pb.album = "Currents".into();
                pb.position_ms = Some(12_000);
                pb.duration_ms = Some(467_000);
            }
            rt.state.media.sync_live_music_progress();
            rt.invalidate();
            for _ in 0..7 {
                rt.frame(1.0 / 60.0);
            }
            render_rt(&format!("immersive-track-change-{tag}.png"), &mut rt, w, h);
        }
    }

    #[test]
    fn music_transport_play_starts_sensible_item_or_disables_with_reason_when_empty() {
        let mut empty = AppState::default();
        empty.room = Room::Music;
        empty.media.music_service = MusicService::Spotify;
        empty.media.music_room_state = MusicRoomState::Running;
        empty.media.music_nav = MusicNav::Home;
        empty.media.playback = None;
        empty.media.music_recent.clear();
        empty.media.music_home_sections.clear();
        empty.media.music_library.clear();
        empty.media.music_songs_tracks.clear();
        empty.media.music_page_data = None;

        let mut rt_empty = Runtime::new(empty, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt_empty.frame(0.0);
        rt_empty.settle_all();
        rt_empty.frame(1.0 / 60.0);
        let toggle_info = rt_empty
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("music-toggle"))
            .expect("music-toggle");
        assert!(
            !toggle_info.focusable,
            "empty transport play must be disabled"
        );
        let tree = rt_empty.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Nothing to play")),
            "disabled transport play must expose Nothing to play label"
        );

        let mut populated = AppState::default();
        populated.room = Room::Music;
        populated.media.music_service = MusicService::Spotify;
        populated.media.music_room_state = MusicRoomState::Running;
        populated.media.music_nav = MusicNav::Home;
        populated.media.playback = None;
        populated.media.music_recent = vec![PlayerCard {
            uri: "spotify:playlist:focus".into(),
            title: "Deep Focus".into(),
            kind: "playlist".into(),
            ..Default::default()
        }];
        populated.media.music_home_sections.clear();
        populated.media.music_library.clear();

        let mut rt = Runtime::new(populated, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let toggle_ready = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("music-toggle"))
            .expect("music-toggle ready");
        assert!(
            toggle_ready.focusable,
            "transport play should be enabled when home has a playable card"
        );
        let (tx, ty) = rt.find("music-toggle").expect("music-toggle pos");
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        rt.frame(2.0 / 60.0);
        assert_eq!(
            rt.state.media.music_last_play_request.as_deref(),
            Some("spotify:playlist:focus")
        );
    }

    #[test]
    fn music_home_cards_open_context_menu_on_right_click() {
        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_nav = MusicNav::Home;
        s.media.music_recent = vec![PlayerCard {
            uri: "spotify:playlist:recent-0".into(),
            title: "Night Drive".into(),
            kind: "playlist".into(),
            ..Default::default()
        }];
        s.media.music_home_sections = vec![exo_rpc::PlayerSection {
            title: "Jump back in".into(),
            items: vec![PlayerCard {
                uri: "spotify:album:shelf-0".into(),
                title: "Currents".into(),
                kind: "album".into(),
                ..Default::default()
            }],
            ..Default::default()
        }];

        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (rx, ry) = rt.find("music-recent-0").expect("music-recent-0");
        rt.pointer_move(rx, ry);
        rt.secondary_down(rx, ry);
        rt.frame(2.0 / 60.0);
        rt.secondary_up(rx, ry);
        rt.frame(3.0 / 60.0);
        assert!(
            matches!(
                rt.state.media.music_menu,
                Some(crate::media_state::MusicMenu::CardMore { ref card, .. })
                    if card.uri == "spotify:playlist:recent-0"
            ),
            "right-clicking recent card must open CardMore menu"
        );

        rt.update(|st, _| st.media.music_menu = None);
        rt.frame(4.0 / 60.0);

        let (sx, sy) = rt.find("music-pick-0").expect("music-pick-0");
        rt.pointer_move(sx, sy);
        rt.secondary_down(sx, sy);
        rt.frame(5.0 / 60.0);
        rt.secondary_up(sx, sy);
        rt.frame(6.0 / 60.0);
        assert!(
            matches!(
                rt.state.media.music_menu,
                Some(crate::media_state::MusicMenu::CardMore { ref card, .. })
                    if card.uri == "spotify:album:shelf-0"
            ),
            "right-clicking shelf card must open CardMore menu"
        );
    }

    #[test]
    fn immersion_dock_and_sliders_stay_clipped_with_no_stray_edge_strokes() {
        use exo_rpc::MusicPlayback;

        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_immersion = true;
        s.media.music_volume = 0.75;
        s.media.music_volume_known = true;
        s.media.music_track_uri = "spotify:track:clip-check".into();
        s.media.playback = Some(MusicPlayback {
            title: "One More Time".into(),
            artist: "Daft Punk".into(),
            status: "playing".into(),
            position_ms: Some(128_000),
            duration_ms: Some(320_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            can_prev: true,
            can_next: true,
            ..Default::default()
        });

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.set_glass_policy(rune::GlassPolicy::Glass);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (dock, _) = rt
            .presented("music-immersion-dock")
            .expect("music-immersion-dock");
        let (seek_bar, _) = rt
            .presented("music-immersion-seek/bar")
            .expect("music-immersion-seek/bar");
        let (vol_bar, _) = rt
            .presented("music-immersion-vol-slider/bar")
            .expect("music-immersion-vol-slider/bar");

        assert!(
            seek_bar[1] >= dock[1] + 8.0 && seek_bar[1] + seek_bar[3] <= dock[1] + dock[3] - 8.0,
            "seek bar {seek_bar:?} must sit cleanly inside dock {dock:?}"
        );
        assert!(
            seek_bar[0] >= dock[0] + 16.0 && seek_bar[0] + seek_bar[2] <= dock[0] + dock[2] - 16.0,
            "seek bar {seek_bar:?} must not touch dock horizontal edges {dock:?}"
        );
        assert!(
            vol_bar[1] >= dock[1] + 8.0 && vol_bar[1] + vol_bar[3] <= dock[1] + dock[3] - 8.0,
            "volume bar {vol_bar:?} must sit cleanly inside dock {dock:?}"
        );
        assert!(
            vol_bar[0] >= dock[0] + 16.0 && vol_bar[0] + vol_bar[2] <= dock[0] + dock[2] - 16.0,
            "volume bar {vol_bar:?} must not touch dock horizontal edges {dock:?}"
        );

        let glass = rt.liquid_glass_frame();
        let dock_shapes: Vec<_> = glass
            .shapes
            .iter()
            .filter(|sh| sh.rect[1] > 500.0)
            .collect();
        assert_eq!(
            dock_shapes.len(),
            1,
            "immersive dock must be a single ClearMedia glass surface, not stacked pills"
        );
        assert!(
            dock_shapes[0].radii[0] <= exo_kit::RADIUS_RAISED + 0.5,
            "immersive dock radius must be RADIUS_RAISED, not RADIUS_PILL: {:?}",
            dock_shapes[0].radii
        );
    }

    #[test]
    fn shelf_card_hover_reveals_play_without_size_change() {
        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_home_sections = vec![PlayerSection {
            title: "New this week".into(),
            items: vec![PlayerCard {
                uri: "spotify:album:hover-0".into(),
                title: "Synth Horizon".into(),
                subtitle: "Demo Artist".into(),
                kind: "album".into(),
                ..Default::default()
            }],
            ..Default::default()
        }];

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let at = |rt: &Runtime<AppState>, key: &str| {
            rt.presented(key).unwrap_or_else(|| panic!("missing {key}"))
        };
        let (card_before, _) = at(&rt, "music-pick-0");
        let (play_rest, op_rest) = at(&rt, "music-pick-play-0");
        assert!(
            op_rest <= 0.01,
            "shelf card play must be hidden at rest, got {op_rest}"
        );

        let cx = card_before[0] + card_before[2] * 0.35;
        let cy = card_before[1] + card_before[3] * 0.35;
        rt.pointer_move(cx, cy);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }

        let (card_after, _) = at(&rt, "music-pick-0");
        let (play_lit, op_lit) = at(&rt, "music-pick-play-0");
        assert!(
            op_lit >= 0.99,
            "shelf card play must reach full opacity on hover, got {op_lit}"
        );
        assert_eq!(
            card_before, card_after,
            "hovering shelf card must not change card size or position"
        );
        assert_eq!(
            play_rest, play_lit,
            "the revealed play button must not move"
        );
        assert!(
            play_lit[0] >= card_after[0]
                && play_lit[1] >= card_after[1]
                && play_lit[0] + play_lit[2] <= card_after[0] + card_after[2]
                && play_lit[1] + play_lit[3] <= card_after[1] + card_after[3],
            "play must sit on the cover: {play_lit:?} {card_after:?}"
        );

        rt.pointer_down(cx, cy);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(cx, cy);
        rt.frame(1.0 / 60.0);
        assert!(
            matches!(
                rt.state.media.music_nav,
                MusicNav::Collection { ref uri, .. } if uri == "spotify:album:hover-0"
            ),
            "the hover reveal must not block pressing the shelf card"
        );
    }

    #[test]
    fn music_home_shelves_stay_stable_after_playback_starts() {
        let mut s = AppState::with_demo_games();
        s.room = Room::Music;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_home_sections = vec![PlayerSection {
            title: "Best New Songs".into(),
            items: vec![PlayerCard {
                uri: "spotify:track:orig-1".into(),
                title: "Original Song".into(),
                kind: "track".into(),
                ..Default::default()
            }],
            ..Default::default()
        }];
        s.music_play_uri("spotify:track:orig-1", None, None);
        assert!(s.media.music_home_frozen);

        let replacement = vec![PlayerSection {
            title: "Best New Songs".into(),
            items: vec![PlayerCard {
                uri: "spotify:track:new-1".into(),
                title: "Replaced Song".into(),
                kind: "track".into(),
                ..Default::default()
            }],
            ..Default::default()
        }];
        s.apply_music_home_sections(replacement.clone(), false);
        assert_eq!(
            s.media.music_home_sections[0].items[0].title, "Original Song",
            "background home refresh must not replace visible shelves after playback starts"
        );

        s.apply_music_home_sections(replacement, true);
        assert_eq!(
            s.media.music_home_sections[0].items[0].title, "Replaced Song",
            "explicit home refresh must update shelves"
        );
    }

    #[test]
    fn music_immersion_lyrics_scroll_smoothly_near_forty_percent_from_top() {
        let mut s = sample_playing_state();
        s.room = Room::Music;
        s.media.music_immersion = true;
        s.media.music_track_uri = "spotify:track:imm-1".into();
        s.media.music_lyrics_uri = "spotify:track:imm-1".into();
        s.media.music_lyrics_synced = true;
        s.media.music_lyrics_lines = (0..26)
            .map(|i| exo_rpc::LyricsLine {
                start: (i as f64) * 4000.0,
                text: format!("Lyric line number {i} with enough words to measure clearly"),
                ..Default::default()
            })
            .collect();
        if let Some(ref mut pb) = s.media.playback {
            pb.status = "playing".into();
            pb.position_ms = Some(58_000);
        }
        s.media.music_clock_s = 0.0;
        s.media.music_playback_anchor_s = 0.0;

        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.update(|st, tx| {
            st.music_tick_with_tx(0.1, Some(tx));
        });
        for i in 2..=90 {
            rt.frame(i as f64 / 60.0);
        }
        rt.settle_all();
        rt.frame(2.0);

        let (vp, _) = rt
            .presented("music-immersion-lyrics")
            .expect("music-immersion-lyrics");
        let (active_rect, _) = rt.presented("music-lyric-14").expect("music-lyric-14");
        let active_mid_ratio = ((active_rect[1] + active_rect[3] * 0.5) - vp[1]) / vp[3];
        assert!(
            (0.25..=0.55).contains(&active_mid_ratio),
            "active lyric must sit near ~40% from top of viewport, not bottom edge; got ratio={active_mid_ratio:.3}, vp={vp:?}, active={active_rect:?}"
        );
    }

    #[test]
    fn top_bar_mini_player_appears_only_when_track_is_loaded() {
        let mut s = sample_playing_state();
        s.room = Room::Music;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.playback = None;
        s.media.music_home_sections = vec![PlayerSection {
            title: "Quick Picks".into(),
            items: vec![PlayerCard {
                uri: "spotify:track:fallback-1".into(),
                title: "Fallback Track".into(),
                kind: "track".into(),
                ..Default::default()
            }],
            ..Default::default()
        }];
        s.switch_room(Room::Library);

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("music-mini-player").is_none(),
            "visiting Music and leaving with no loaded track must not show mini player capsule"
        );

        rt.update(|st, _| {
            st.apply_music_playback(Some(exo_rpc::MusicPlayback {
                status: "paused".into(),
                title: "Midnight City".into(),
                artist: "M83".into(),
                duration_ms: Some(243_000),
                position_ms: Some(45_000),
                can_play: true,
                can_pause: true,
                can_next: true,
                can_prev: true,
                can_seek: true,
                ..Default::default()
            }));
            st.on_music_playback_changed();
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("music-mini-player").is_some(),
            "loading a paused track must show the top bar mini player capsule"
        );
        assert!(
            rt.presented("mini-toggle").is_some(),
            "paused mini player must expose play control"
        );

        rt.update(|st, _| {
            st.chrome.mini_volume_open = true;
            st.apply_music_playback(None);
            st.on_music_playback_changed();
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("music-mini-player").is_none(),
            "clearing the track must hide the top bar mini player capsule"
        );
        assert!(
            !rt.state.chrome.mini_volume_open,
            "clearing the track must close any open mini volume popover"
        );

        rt.update(|st, _| {
            st.apply_music_playback(Some(exo_rpc::MusicPlayback {
                status: "none".into(),
                title: String::new(),
                ..Default::default()
            }));
            st.on_music_playback_changed();
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("music-mini-player").is_none(),
            "status=none playback must not show the top bar mini player capsule"
        );
    }

    #[test]
    fn music_home_skeleton_ends_in_plain_state_with_retry_when_live_data_never_arrives() {
        let mut s = AppState::default();
        s.status = crate::state::HostStatus::Connected;
        s.room = Room::Music;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_home_sections.clear();
        s.media.music_recent.clear();
        s.load_music_room();

        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| {
            st.music_tick_with_tx(now, Some(tx))
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("music-wait-bones").is_some(),
            "Music Home must show loading skeleton while waiting for first live data"
        );
        assert!(rt.presented("music-home-retry").is_none());

        rt.frame(crate::media_state::MUSIC_HOME_LOAD_TIMEOUT_S + 0.5);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("music-wait-bones").is_none(),
            "loading skeleton must not spin forever when live data never arrives"
        );
        assert!(
            rt.presented("music-home-empty-state").is_some(),
            "timed-out Home load must render plain one-line state"
        );
        assert!(
            rt.presented("music-home-retry").is_some(),
            "timed-out Home load must offer a retry button"
        );
        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("Couldn’t load Spotify Home."),
            "timed-out Home load must explain the failure plainly: {a11y}"
        );

        let (rx, ry) = rt.find("music-home-retry").expect("music-home-retry pos");
        rt.pointer_down(rx, ry);
        rt.pointer_up(rx, ry);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.media.music_home_loading,
            "clicking retry must restart loading"
        );
        assert!(rt.state.media.music_home_error.is_none());
        assert!(rt.presented("music-wait-bones").is_some());

        rt.update(|st, _| {
            let _ = crate::media_state::apply_music_start_reply(
                &mut st.media,
                true,
                Ok(exo_rpc::PlayerStartReply {
                    ok: false,
                    state: "signedOut".into(),
                    message: None,
                }),
                0,
            );
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.media.music_home_loading);
        assert!(rt.presented("music-signin-screen").is_some());

        rt.update(|st, _| {
            st.media.music_room_state = MusicRoomState::Loading;
            st.media.music_home_loading = true;
            let _ = crate::media_state::apply_music_start_reply(
                &mut st.media,
                true,
                Err("offline".into()),
                0,
            );
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.media.music_home_loading);
        assert!(rt.presented("music-error-screen").is_some());
        assert!(rt.presented("music-retry-btn").is_some());
    }

    #[test]
    fn music_home_opens_with_skeleton_freezes_first_real_data_and_applies_later_refresh_on_next_visit()
     {
        let mut s = AppState::default();
        s.status = crate::state::HostStatus::Connected;
        s.room = Room::Music;
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_home_sections.clear();
        s.media.music_recent.clear();

        s.load_music_room();
        assert!(
            s.media.music_home_loading,
            "opening Music Home with empty shelves must show loading skeleton"
        );
        assert!(s.media.music_home_sections.is_empty());
        assert!(!s.media.music_home_frozen);

        let first_real = vec![
            PlayerSection {
                title: "Jump back in".into(),
                items: vec![PlayerCard {
                    uri: "spotify:album:first-1".into(),
                    title: "First Real Album".into(),
                    kind: "album".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            PlayerSection {
                title: "New releases".into(),
                items: vec![],
                ..Default::default()
            },
        ];
        s.apply_music_home_sections(first_real, false);
        assert!(!s.media.music_home_loading);
        assert!(
            s.media.music_home_frozen,
            "first real Home shelves must freeze immediately"
        );
        assert_eq!(
            s.media.music_home_sections[0].items[0].title,
            "First Real Album"
        );

        let late_background = vec![
            PlayerSection {
                title: "Jump back in".into(),
                items: vec![PlayerCard {
                    uri: "spotify:album:late-1".into(),
                    title: "Late Swapped Album".into(),
                    kind: "album".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            PlayerSection {
                title: "New releases".into(),
                items: vec![PlayerCard {
                    uri: "spotify:album:fill-empty".into(),
                    title: "Filled Empty Shelf".into(),
                    kind: "album".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];
        s.apply_music_home_sections(late_background, false);
        assert_eq!(
            s.media.music_home_sections[0].items[0].title, "First Real Album",
            "background update must not replace already-populated shelf"
        );
        assert_eq!(
            s.media.music_home_sections[1].items.len(),
            1,
            "background update may fill an empty shelf"
        );
        assert_eq!(
            s.media.music_home_sections[1].items[0].title,
            "Filled Empty Shelf"
        );
        assert!(s.media.music_home_pending.is_some());

        s.load_music_room();
        assert_eq!(
            s.media.music_home_sections[0].items[0].title, "Late Swapped Album",
            "pending fresh Home shelves must apply on the next visit"
        );
        assert!(s.media.music_home_pending.is_none());
        assert!(s.media.music_home_frozen);

        let explicit = vec![PlayerSection {
            title: "Jump back in".into(),
            items: vec![PlayerCard {
                uri: "spotify:album:explicit-1".into(),
                title: "Explicit Refresh Album".into(),
                kind: "album".into(),
                ..Default::default()
            }],
            ..Default::default()
        }];
        s.apply_music_home_sections(explicit, true);
        assert_eq!(
            s.media.music_home_sections[0].items[0].title,
            "Explicit Refresh Album"
        );
    }

    #[test]
    fn music_immersion_five_seconds_playback_has_zero_per_frame_commits() {
        let mut s = sample_playing_state();
        s.room = Room::Music;
        s.media.music_immersion = true;
        s.media.music_track_uri = "spotify:track:imm-cpu".into();
        s.media.music_lyrics_uri = "spotify:track:imm-cpu".into();
        s.media.music_lyrics_synced = true;
        s.media.music_lyrics_lines = vec![
            exo_rpc::LyricsLine {
                start: 500.0,
                text: "Starlight I will be chasing a starlight tonight".into(),
                words: vec![
                    exo_rpc::LyricsWord {
                        start: 500.0,
                        end: 1400.0,
                        text: "Starlight".into(),
                        bg: false,
                    },
                    exo_rpc::LyricsWord {
                        start: 1400.0,
                        end: 2100.0,
                        text: "I".into(),
                        bg: false,
                    },
                    exo_rpc::LyricsWord {
                        start: 2100.0,
                        end: 2900.0,
                        text: "will".into(),
                        bg: false,
                    },
                    exo_rpc::LyricsWord {
                        start: 2900.0,
                        end: 3700.0,
                        text: "be".into(),
                        bg: false,
                    },
                    exo_rpc::LyricsWord {
                        start: 3700.0,
                        end: 4800.0,
                        text: "chasing".into(),
                        bg: false,
                    },
                    exo_rpc::LyricsWord {
                        start: 4800.0,
                        end: 5600.0,
                        text: "a".into(),
                        bg: false,
                    },
                    exo_rpc::LyricsWord {
                        start: 5600.0,
                        end: 6500.0,
                        text: "starlight".into(),
                        bg: false,
                    },
                    exo_rpc::LyricsWord {
                        start: 6500.0,
                        end: 7500.0,
                        text: "tonight".into(),
                        bg: false,
                    },
                ],
                agent: None,
            },
            exo_rpc::LyricsLine {
                start: 9000.0,
                text: "Next verse starts well after five seconds".into(),
                words: vec![],
                agent: None,
            },
        ];
        if let Some(ref mut pb) = s.media.playback {
            pb.status = "playing".into();
            pb.position_ms = Some(1000);
            pb.duration_ms = Some(240_000);
        }
        s.media.music_clock_s = 0.0;
        s.media.music_playback_anchor_s = 0.0;
        assert!(
            s.apply_music_level(&serde_json::json!({ "peak": 0.55, "available": true })),
            "initial audio level mounts eq once"
        );

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| {
            st.music_tick_with_tx(now, Some(tx))
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let commits_before = rt.stats.commits;
        let word4_before = rt.state.media.music_live_word_colors[4].get();
        let wall = std::time::Instant::now();
        for step in 1..=300 {
            if step % 6 == 0 {
                let peak = 0.25 + 0.55 * ((step as f64) * 0.21).sin().abs();
                let needs_commit = rt.state.apply_music_level(&serde_json::json!({
                    "peak": peak,
                    "available": true
                }));
                assert!(
                    !needs_commit,
                    "steady-state audio level packet must not request a view commit"
                );
            }
            rt.frame(1.0 / 60.0);
        }
        let elapsed_ms = wall.elapsed().as_secs_f64() * 1000.0;
        let commits_delta = rt.stats.commits.saturating_sub(commits_before);
        let word4_after = rt.state.media.music_live_word_colors[4].get();
        eprintln!("MUSIC_IMMERSION_5S commits={commits_delta} frames=300 wall_ms={elapsed_ms:.2}");
        assert_eq!(
            commits_delta, 0,
            "5s of immersive playback with karaoke words and audio levels must perform zero view commits"
        );
        assert_ne!(
            word4_before, word4_after,
            "live word color channel must still animate karaoke progress without committing views"
        );
    }

    #[cfg(windows)]
    fn bench_music_process_cpu_secs() -> f64 {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut create = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe {
            let _ = GetProcessTimes(
                GetCurrentProcess(),
                &mut create,
                &mut exit,
                &mut kernel,
                &mut user,
            );
        }
        let k = (u64::from(kernel.dwHighDateTime) << 32) | u64::from(kernel.dwLowDateTime);
        let u = (u64::from(user.dwHighDateTime) << 32) | u64::from(user.dwLowDateTime);
        (k.saturating_add(u)) as f64 * 1e-7
    }

    #[cfg(not(windows))]
    fn bench_music_process_cpu_secs() -> f64 {
        0.0
    }

    #[test]
    #[ignore]
    fn bench_music_immersion_playback_cpu() {
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let (cw, ch) = (300u32, 300u32);
        let mut cover_rgba = vec![0u8; (cw * ch * 4) as usize];
        for y in 0..ch {
            for x in 0..cw {
                let idx = ((y * cw + x) * 4) as usize;
                cover_rgba[idx] = ((x * 255) / cw) as u8;
                cover_rgba[idx + 1] = ((y * 200) / ch) as u8;
                cover_rgba[idx + 2] = 180;
                cover_rgba[idx + 3] = 255;
            }
        }
        let cover_img = cache.rgba(cw, ch, cover_rgba);
        let _ = cover_img.wait();

        let gpu = rune::render::Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);
        let (pw, ph) = (
            (1296.0_f32 * 1.5).round() as u32,
            (808.0_f32 * 1.5).round() as u32,
        );
        let target = rune::render::Offscreen::with_format(&gpu.device, pw, ph, renderer.format());

        let run_case = |label: &str,
                        chrome_faded: bool,
                        level_period_s: f64,
                        renderer: &mut rune::render::Renderer| {
            let mut s = sample_playing_state();
            s.settings.reduce_motion = false;
            s.chrome.window_focused = true;
            s.chrome.top_bar_width = 1296.0;
            s.chrome.window_height = 808.0;
            s.room = Room::Music;
            s.media.music_immersion = true;
            if chrome_faded {
                s.chrome.top_bar_auto.active_surface.set(true);
                s.chrome.top_bar_auto.last_input_s.set(-20.0);
                s.chrome.top_bar_auto.hidden = true;
            }
            s.media.music_track_uri = "spotify:track:bench-imm".into();
            s.media.music_lyrics_uri = "spotify:track:bench-imm".into();
            s.media.music_lyrics_synced = true;
            s.media.music_lyrics_lines = (0..24)
                .map(|i| {
                    let start = (i as f64) * 3500.0;
                    let words = if i <= 3 {
                        (0..7)
                            .map(|w| exo_rpc::LyricsWord {
                                start: start + (w as f64) * 420.0,
                                end: start + ((w + 1) as f64) * 420.0,
                                text: format!("word{w}"),
                                bg: false,
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    exo_rpc::LyricsLine {
                        start,
                        text: format!("Line {i} singing through the night sky tonight"),
                        words,
                        agent: None,
                    }
                })
                .collect();
            if let Some(ref mut pb) = s.media.playback {
                pb.status = "playing".into();
                pb.position_ms = Some(1000);
                pb.duration_ms = Some(240_000);
            }
            s.media.current_art = Some(cover_img.clone());
            s.media.music_clock_s = 0.0;
            s.media.music_playback_anchor_s = 0.0;
            s.media
                .music_immersion_last_activity_s
                .set(if chrome_faded { -20.0 } else { 100.0 });
            s.apply_music_level(&serde_json::json!({ "peak": 0.52, "available": true }));

            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = rune::Runtime::with_text(
                s,
                crate::shell::view,
                (1296.0, 808.0),
                rune::Env::new(true, 1.5),
                text_sys,
            );
            exo_kit::proof::as_window(&mut rt);
            rt.poll = Some(crate::poll_state);
            rt.set_system_reduced_motion(false);

            let draw_gpu = |rt: &mut rune::Runtime<AppState>,
                            renderer: &mut rune::render::Renderer|
             -> (f64, f64, f64, usize) {
                let t0 = std::time::Instant::now();
                renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
                let t1 = std::time::Instant::now();
                renderer.set_srgb_blend(rt.srgb_blend());
                renderer.set_fade_stops(rt.fade_stops());
                renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
                let glass = rt.liquid_glass_frame();
                let glass_n = glass.shapes.len();
                renderer.set_liquid_glass(glass);
                renderer.prepare(
                    &gpu.device,
                    &gpu.queue,
                    &mut rt.text.atlas,
                    &rt.instances,
                    (pw, ph),
                );
                let t2 = std::time::Instant::now();
                let mut enc = gpu.device.create_command_encoder(&Default::default());
                renderer.draw(&mut enc, &target.view, rt.clear_color());
                gpu.queue.submit([enc.finish()]);
                let t3 = std::time::Instant::now();
                (
                    (t1 - t0).as_secs_f64() * 1000.0,
                    (t2 - t1).as_secs_f64() * 1000.0,
                    (t3 - t2).as_secs_f64() * 1000.0,
                    glass_n,
                )
            };

            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let _ = draw_gpu(&mut rt, renderer);

            let commits_before = rt.stats.commits;
            let sim_start = rt.clock;
            let sim_end = sim_start + 5.0;
            let mut next_level_at = sim_start + level_period_s;
            let mut level_seq = 0usize;
            let mut frames = 0usize;
            let mut drawn_frames = 0usize;
            let mut glass_shapes_max = 0usize;
            let mut rt_ms = 0.0_f64;
            let mut upload_ms = 0.0_f64;
            let mut prep_ms = 0.0_f64;
            let mut draw_ms = 0.0_f64;
            let wall_0 = std::time::Instant::now();
            let cpu_0 = bench_music_process_cpu_secs();

            while rt.clock < sim_end {
                let wake_next = rt
                    .wake_deadline()
                    .map(|d| (d + 1e-6).max(rt.clock + 1.0 / 120.0));
                let target_t = match wake_next {
                    Some(w) => w.min(next_level_at),
                    None => next_level_at,
                }
                .min(sim_end);
                let dt = (target_t - rt.clock).max(1.0 / 120.0);
                let mut level_fired = false;
                if rt.clock + dt + 1e-6 >= next_level_at {
                    level_seq += 1;
                    let peak = 0.22 + 0.62 * ((level_seq as f64) * 0.27).sin().abs();
                    let _ = rt.state.apply_music_level(&serde_json::json!({
                        "peak": peak,
                        "available": true
                    }));
                    next_level_at += level_period_s;
                    level_fired = true;
                }
                let f0 = std::time::Instant::now();
                let active = rt.frame(dt);
                rt_ms += f0.elapsed().as_secs_f64() * 1000.0;
                if active || level_fired {
                    let (u, p, d, gn) = draw_gpu(&mut rt, renderer);
                    upload_ms += u;
                    prep_ms += p;
                    draw_ms += d;
                    drawn_frames += 1;
                    glass_shapes_max = glass_shapes_max.max(gn);
                }
                frames += 1;
                if frames > 2000 {
                    break;
                }
            }
            let mut sync_enc = gpu.device.create_command_encoder(&Default::default());
            target.copy(&mut sync_enc);
            gpu.queue.submit([sync_enc.finish()]);
            let _ = target.read(&gpu.device);
            let wall_ms = wall_0.elapsed().as_secs_f64() * 1000.0;
            let cpu_ms = (bench_music_process_cpu_secs() - cpu_0) * 1000.0;
            let commits_delta = rt.stats.commits.saturating_sub(commits_before);
            eprintln!(
                "BENCH_MUSIC_IMMERSION [{label}] 5s: frames={frames} drawn={drawn_frames} commits={commits_delta} glass_shapes={glass_shapes_max} | rt={rt_ms:.1}ms upload={upload_ms:.1}ms prep={prep_ms:.1}ms draw={draw_ms:.1}ms | wall={wall_ms:.1}ms cpu={cpu_ms:.1}ms"
            );
        };

        run_case("chrome_visible_30hz_level", false, 0.033, &mut renderer);
        run_case("chrome_visible_15hz_level", false, 0.066, &mut renderer);
        run_case("chrome_faded_15hz_level", true, 0.066, &mut renderer);
    }

    #[test]
    fn music_header_turns_to_glass_when_the_page_scrolls_under_it() {
        let mut s = AppState::default();
        s.room = Room::Music;
        let card = |i: usize| PlayerCard {
            uri: format!("spotify:playlist:{i}"),
            title: format!("Playlist {i}"),
            kind: "playlist".into(),
            ..Default::default()
        };
        s.media.music_home_sections = (0..6)
            .map(|n| PlayerSection {
                title: format!("Shelf {n}"),
                items: (0..4).map(card).collect(),
                ..Default::default()
            })
            .collect();
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let glass = |rt: &Runtime<AppState>| rt.presented("music-head-glass").map_or(0.0, |g| g.1);
        assert!(glass(&rt) <= 0.01, "no glass over plain Void at rest");
        let (before, _) = rt.presented("music-head").expect("header");
        for _ in 0..20 {
            rt.wheel_xy(640.0, 500.0, 0.0, -200.0);
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(2.0);
        assert!(glass(&rt) >= 0.99, "scrolled header must be glass");
        let (after, _) = rt.presented("music-head").expect("stuck header");
        assert!(
            after[1] <= before[1] && after[1] >= 0.0,
            "{before:?} {after:?}"
        );
    }

    #[test]
    fn every_music_control_has_a_name_and_icon_buttons_have_a_tooltip() {
        type Setup = fn(&mut AppState);
        let cases: [(&str, Setup); 8] = [
            ("home", |_| {}),
            ("library", |s| {
                s.media.music_nav = MusicNav::Library;
                s.media.music_panel = Some(MusicPanel::Queue);
            }),
            ("songs", |s| {
                s.media.music_nav = MusicNav::Songs;
                s.media.music_panel = Some(MusicPanel::Sound);
            }),
            ("search", |s| {
                s.media.music_nav = MusicNav::Search;
                s.media.music_panel = Some(MusicPanel::NowPlaying);
            }),
            ("album", |s| {
                s.media.music_panel = Some(MusicPanel::Devices);
                s.media.music_history = vec![MusicNav::Home];
                s.media.music_nav = MusicNav::Collection {
                    uri: "spotify:album:1".into(),
                    kind: "album".into(),
                    title: "Album".into(),
                    edit: false,
                };
                s.media.music_page_data = Some(exo_rpc::PlayerViewData {
                    header: Some(exo_rpc::PlayerHeader {
                        uri: "spotify:album:1".into(),
                        title: "Album".into(),
                        ..Default::default()
                    }),
                    tracks: vec![exo_rpc::PlayerTrack {
                        uri: "spotify:track:1".into(),
                        title: "Track".into(),
                        playable: true,
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            }),
            ("immersive", |s| s.media.music_immersion = true),
            ("mini player", |s| s.room = Room::Library),
            ("nothing playing", |s| s.media.playback = None),
        ];
        for (name, setup) in cases {
            for width in [1296.0, 1920.0] {
                let mut s = sample_playing_state();
                s.room = Room::Music;
                s.media.music_room_state = MusicRoomState::Running;
                s.media.music_track_uri = "spotify:track:1".into();
                setup(&mut s);
                s.chrome.top_bar_width = width;
                s.mini_bar_slot = crate::state::MiniBarSlot::from_width(width);
                let mut rt = Runtime::new(s, shell::view, (width, 900.0), Env::new(true, 1.0));
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(1.0 / 60.0);

                let elements = rt.elements();
                let mine = |key: &str| key.starts_with("music-") || key.starts_with("mini-");
                let mut worded = vec![false; elements.len()];
                for e in &elements {
                    if e.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
                        let mut up = e.parent;
                        while let Some(at) = up {
                            worded[at] = true;
                            up = elements[at].parent;
                        }
                    }
                }
                let mut icons = 0;
                for (at, e) in elements.iter().enumerate() {
                    if (!e.focusable && e.help.is_none()) || e.inert || e.exiting {
                        continue;
                    }
                    let label = e.label.as_deref().unwrap_or_default().trim().to_string();
                    assert!(!label.is_empty(), "{name} {width}: nameless {}", e.path);
                    let key = e.key.as_deref().unwrap_or_default();
                    let icon_only = e.role == "button"
                        && mine(key)
                        && !worded[at]
                        && e.rect[2].max(e.rect[3]) <= 48.5;
                    if icon_only {
                        icons += 1;
                        assert!(
                            e.help.as_deref().is_some_and(|h| h.starts_with(&label)),
                            "{name} {width}: {key} named {label:?} has tooltip {:?}",
                            e.help
                        );
                    }
                }
                assert!(icons >= 1, "{name} {width}: no icon buttons were checked");
            }
        }
    }

    #[test]
    fn music_tools_are_icons_and_the_primary_action_keeps_its_word() {
        let mut s = sample_playing_state();
        s.room = Room::Music;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_track_uri = "spotify:track:1".into();
        s.media.music_shuffle = true;
        s.media.music_history = vec![MusicNav::Home];
        s.media.music_nav = MusicNav::Collection {
            uri: "spotify:album:1".into(),
            kind: "album".into(),
            title: "Album".into(),
            edit: false,
        };
        s.media.music_page_data = Some(exo_rpc::PlayerViewData {
            header: Some(exo_rpc::PlayerHeader {
                uri: "spotify:album:1".into(),
                title: "Album".into(),
                saved: Some(true),
                ..Default::default()
            }),
            tracks: vec![exo_rpc::PlayerTrack {
                uri: "spotify:track:1".into(),
                title: "Track".into(),
                playable: true,
                ..Default::default()
            }],
            ..Default::default()
        });
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let words_in = |rt: &Runtime<AppState>, key: &str| {
            let elements = rt.elements();
            let at = elements
                .iter()
                .position(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"));
            elements
                .iter()
                .filter(|e| {
                    let mut up = e.parent;
                    while let Some(p) = up {
                        if p == at {
                            return true;
                        }
                        up = elements[p].parent;
                    }
                    false
                })
                .filter_map(|e| e.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(words_in(&rt, "music-page-play"), ["Play"]);
        for key in [
            "music-back-btn",
            "music-search-open",
            "music-page-shuffle-btn",
            "music-page-save",
            "music-page-more-btn",
            "music-shuffle",
            "music-prev",
            "music-toggle",
            "music-next",
            "music-repeat",
            "music-bar-like",
            "music-panel-np",
            "music-panel-queue",
            "music-more",
            "music-mute",
        ] {
            assert_eq!(words_in(&rt, key), Vec::<String>::new(), "{key}");
            let (rect, _) = rt.presented(key).unwrap_or_else(|| panic!("{key}"));
            assert!(rect[2] >= 34.0 && rect[3] >= 34.0, "{key} {rect:?}");
        }
        let elements = rt.elements();
        let fill = |key: &str| {
            elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("{key}"))
                .fill
        };
        for key in ["music-shuffle", "music-page-save"] {
            assert_eq!(
                fill(key),
                exo_kit::segment_selected(),
                "{key} is on, so it is filled grey"
            );
        }
        assert_ne!(fill("music-repeat"), exo_kit::segment_selected());
        let white: Vec<_> = elements
            .iter()
            .filter(|e| matches!(e.role, "button" | "switch") && e.fill == exo_kit::FG)
            .filter_map(|e| e.key.as_deref())
            .collect();
        assert_eq!(
            white,
            ["music-page-play", "music-toggle"],
            "only the album's Play and the player bar's own Play are white"
        );
    }

    #[test]
    fn item_page_actions_stay_above_the_player_on_short_windows_and_large_text() {
        for (size, text_size, panel) in [
            ((1280.0, 800.0), None, None),
            ((1280.0, 800.0), Some("large"), None),
            ((1280.0, 800.0), None, Some(MusicPanel::Queue)),
            ((1024.0, 640.0), None, None),
            ((1920.0, 1080.0), None, None),
        ] {
            let mut s = sample_playing_state();
            s.room = Room::Music;
            s.settings.text_size = text_size.map(str::to_string);
            s.media.music_service = MusicService::Spotify;
            s.media.music_room_state = MusicRoomState::Running;
            s.media.music_panel = panel;
            let uri = "spotify:album:1".to_string();
            s.media.music_nav = MusicNav::Collection {
                uri: uri.clone(),
                kind: "album".into(),
                title: "Underworld Sessions".into(),
                edit: false,
            };
            s.media.music_page_data = Some(exo_rpc::PlayerViewData {
                header: Some(exo_rpc::PlayerHeader {
                    uri,
                    title: "Underworld Sessions".into(),
                    artists: vec![exo_rpc::PlayerArtist {
                        uri: "spotify:artist:1".into(),
                        name: "Ember Foundry".into(),
                    }],
                    saved: Some(true),
                    ..Default::default()
                }),
                tracks: (0..18)
                    .map(|i| exo_rpc::PlayerTrack {
                        uri: format!("spotify:track:{i}"),
                        title: format!("Track {i}"),
                        playable: true,
                        duration_ms: 200_000.0,
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            });

            let mut rt = Runtime::new(s, shell::view, size, Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let rect = |key: &str| {
                rt.presented(key)
                    .unwrap_or_else(|| panic!("missing {key} at {size:?} {text_size:?}"))
                    .0
            };
            let bar = rect("music-transport-bar");
            let hero = rect("music-item-hero");
            for key in [
                "music-page-play",
                "music-page-shuffle-btn",
                "music-page-save",
                "music-page-more-btn",
            ] {
                let pill = rect(key);
                assert!(
                    pill[1] + pill[3] <= bar[1] + 0.5
                        && pill[0] + pill[2] <= hero[0] + hero[2] + 0.5,
                    "{key} {pill:?} is covered at {size:?} {text_size:?}: bar={bar:?} hero={hero:?}"
                );
            }
            let words = rect("music-item-words");
            let list = rect("music-main-scroll");
            if list[0] > words[0] {
                assert!(
                    words[0] + words[2] <= list[0] + 0.5,
                    "words run into the track list at {size:?}: {words:?} list={list:?}"
                );
            }
            let panel_w = if panel.is_some() {
                rect("music-side-panel")[2]
            } else {
                0.0
            };
            let word = rune::text::advance(
                "Underworld",
                exo_kit::type_item_title(size.0 - panel_w - sidebar_width(size.0)),
            );
            assert!(
                word <= words[2] + 0.5,
                "title clips at {size:?}: {word} in {words:?}"
            );
        }
        exo_kit::set_text_scale(1.0);
    }

    #[test]
    fn mini_player_mute_button_uses_mute_label_and_stays_visible_under_palette() {
        for (width, full) in [(1296.0_f32, false), (1920.0_f32, true)] {
            let mut s = sample_playing_state();
            s.settings.reduce_motion = true;
            s.room = Room::Library;
            s.chrome.top_bar_width = width;
            s.mini_bar_slot = crate::state::MiniBarSlot::from_width(width);

            let mut rt = Runtime::new(s, shell::view, (width, 900.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            assert!(rt.presented("music-mini-player").is_some());
            let tree = rt.accessibility_tree();
            assert!(
                tree.nodes.iter().any(|(_, n)| {
                    n.role() == rune::accesskit::Role::Button && n.label() == Some("Mute music")
                }),
                "mini-mute must be named Mute music at width={width}"
            );
            assert!(
                !tree.nodes.iter().any(|(_, n)| {
                    n.role() == rune::accesskit::Role::Button && n.label() == Some("Music volume")
                }),
                "mini-mute button must not be named Music volume at width={width}"
            );
            if full {
                assert!(
                    tree.nodes.iter().any(|(_, n)| {
                        n.role() == rune::accesskit::Role::Slider
                            && n.label() == Some("Music volume")
                    }),
                    "volume slider must keep Music volume label"
                );
            }

            rt.update(|st, _| st.media.music_muted = true);
            rt.frame(2.0 / 60.0);
            let muted_tree = rt.accessibility_tree();
            let mute = muted_tree
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == rune::accesskit::Role::Button && n.label() == Some("Mute music")
                })
                .map(|(_, n)| n.toggled())
                .unwrap_or_else(|| panic!("muted mini-mute keeps its name at width={width}"));
            if full {
                assert_eq!(
                    mute,
                    Some(rune::accesskit::Toggled::True),
                    "muted mini-mute must report pressed at width={width}"
                );
            }

            rt.update(|st, tx| st.open_palette(tx));
            rt.frame(3.0 / 60.0);
            rt.settle_all();
            rt.frame(4.0 / 60.0);
            assert!(rt.presented("palette-input").is_some());
            assert!(
                rt.presented("music-mini-player").is_some(),
                "mini player must remain visible (dimmed) while Ctrl+K palette is open at width={width}"
            );
        }
    }

    #[test]
    fn music_immersion_steady_playback_skips_redundant_live_dirtying() {
        let mut s = sample_playing_state();
        s.room = Room::Music;
        s.media.music_immersion = true;
        s.media.music_clock_s = 10.0;
        s.media.music_playback_anchor_s = 10.0;
        s.media.music_immersion_last_activity_s.set(-20.0);
        s.media.music_immersion_chrome_faded.set(true);
        s.media.music_live_imm_chrome_opacity.set(0.0);
        s.media.music_live_pos_text.set("0:05");
        s.media.music_live_rem_text.set("-3:55");

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.5));
        rt.poll = Some(crate::poll_state);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let before_pos = rt.state.media.music_live_pos_text.get();
        let before_fill = rt.state.media.music_live_imm_fill.get();
        for _ in 0..10 {
            rt.frame(0.15);
        }
        assert_eq!(
            rt.state.media.music_live_pos_text.get(),
            before_pos,
            "faded immersion chrome must not dirty hidden progress clock text"
        );
        assert_eq!(
            rt.state.media.music_live_imm_fill.get(),
            before_fill,
            "faded immersion chrome must not dirty hidden seek bar geometry"
        );

        rt.state.wake_immersion_controls(None);
        assert!(
            !rt.state.media.music_immersion_chrome_faded.get(),
            "waking immersion controls must clear faded state"
        );
        assert_ne!(
            rt.state.media.music_live_pos_text.get(),
            before_pos,
            "waking immersion controls must immediately refresh progress clock text"
        );
    }
}
