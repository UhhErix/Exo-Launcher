use crate::media_state::{
    MusicMenu, MusicNav, MusicPanel, MusicRoomState, MusicService, format_remaining_clock,
    format_time_clock,
};
use crate::music_look::{
    DOCK_ART, DOCK_BOTTOM, DOCK_COMPACT_BELOW, DOCK_FULLSCREEN_FROM, DOCK_GAP, DOCK_H,
    DOCK_LYRICS_FROM, DOCK_MAX_W, DOCK_MORE_FROM, DOCK_PAD, DOCK_PLAYER_TARGET_W, DOCK_RESERVE,
    DOCK_SEARCH_FLOOR_W, DOCK_SEARCH_MIN_W, DOCK_SEARCH_W, DOCK_WORDS_FROM, MUSIC_ROW_ART,
    MUSIC_TILE_GAP, PICK_BAND_H, PICK_LABEL_H, PICK_MIN_W, STAGE_ART_SHARE, STAGE_CAPSULE_H,
    STAGE_CAPSULE_MIN_W, STAGE_CAPSULE_PAD_X, STAGE_CAPSULE_W, TILE_ROW_GAP, header_under_dock,
    pick_bleed_darken, pick_bleed_wash, stage_wash,
};
use crate::music_pages::{
    artist_page, browse_page, discography_page, error_view, item_page, library_page,
    music_wait_room, play_error_banner, playlist_sheet_overlay, room_state_replaces_chrome,
    search_page, sign_in_view, songs_page, wait_view,
};
use crate::music_sound::{
    devices_panel, lyrics_view, music_menus_overlay, queue_panel, side_panel, song_artists_row,
};
use crate::state::{AppState, Room};
use exo_kit::{
    ACTION_GAP, ANIM_FAST, Ambient, AmbientLayer, BG, Btn, CARD_PAD, COLUMN_GAP, CONTROL_GAP,
    CONTROL_H, DISABLED_ALPHA, EmptyState, ExoScrollBar, FG, Ground, GroundScope, IconBtn,
    IdlePlaceholder, MEDIA_COLUMN_MIN_W, MEDIA_ROW_PAD_X, MEDIA_THUMB_OPEN, MEDIA_TILE_PLAY,
    MOTION_FAST, MOTION_SHEET, MOTION_STANDARD, Material, MediaRow, MediaTile, PAGE_TITLE_H,
    PAGE_TITLE_TOP, PRIMARY_FG, PageBottom, PageScaffold, PageTitle, PillTabs, RADIUS_COVER,
    RADIUS_PILL, RADIUS_RAISED, RADIUS_SMALL_ART, READING_MAX_W, ROW_H, SECTION_GAP, SHEET_PAD,
    SHELF_HEAD_TO_CONTENT, SPACE_2, SPACE_4, SPACE_8, SPACE_12, SPACE_16, SPACE_24, SPACE_32,
    SPACE_48, SPACE_96, SelectTrigger, Slider, Space, TITLE_TO_CONTENT_GAP, TOP_BAR_ROOM_INSET,
    apply_page_motion, apply_sheet_motion, art_disc, bad, bar_capsule_sized, compact_scroll_fade,
    cover_min_w, fg_on_art, fg_on_art_body, fg_secondary, fg_tertiary, fill_columns, focus_rings,
    focus_within_rings, glass, hairline_strong, hero_flight, icon_chevron_down, icon_chevron_left,
    icon_close, icon_folder, icon_fullscreen, icon_heart_outline, icon_monitor, icon_more_horiz,
    icon_music, icon_pause_filled, icon_pin, icon_play, icon_plus, icon_repeat, icon_repeat_filled,
    icon_repeat_one_filled, icon_search, icon_shuffle, icon_shuffle_filled, icon_skip_back_filled,
    icon_skip_forward_filled, icon_thumbs_down, icon_thumbs_down_filled, icon_volume,
    icon_volume_low, icon_volume_mute_filled, material, motion_reduced, playing_badge,
    playing_bars, reduced_fade_transition, room_gutter, scaled, scrim_fill, select_trigger,
    shadow_cover_lifted, shelf_head as kit_shelf_head, shelf_head_link, slider_drag_fraction,
    text_field_for, track_fill, type_body, type_control, type_detail, type_page_title,
    type_row_title, type_tabular, type_title,
};
use exo_rpc::{PlayerCard, PlayerLink, PlayerSection};
use rune::{
    Color, Cursor, El, Key, KeyEvent, Phase, ScrollSpec, SpringPair, SurfaceFit, Transition, Tx,
    col, edit_access, el, row, text, text_input,
};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

mod cards;
mod dock;
mod fullscreen;
mod home;
mod immersion;
mod mini;
mod transport;

pub(crate) use cards::{
    CardRef, Shelf, card_tile_ref, folder_name_row, hash_card, hash_frame, is_liked_card,
    library_row, list_columns, list_rows, lookup_art_image, render_art, render_art_image, shelf,
    shelf_section, tile_columns, tile_line, tile_rows,
};
use dock::music_dock;
pub(crate) use dock::{activate_dock_tab, dock_overflow_tabs, dock_tab_items, dock_tab_selected};
pub(crate) use fullscreen::{
    close_music_immersion, enter_music_fullscreen, exit_music_fullscreen, open_music_immersion,
};
use fullscreen::{handle_fullscreen_key, toggle_music_fullscreen};
use home::home_body;
pub(crate) use home::{library_notices, pick_columns, said_on_item};
#[cfg(test)]
pub(crate) use immersion::track_art_mark;
use immersion::{
    immersion_devices_drawer, immersion_dock_layout, immersion_space, immersion_view,
    show_immersion_queue,
};
#[cfg(test)]
pub(crate) use mini::MINI_BUILDS;
pub(crate) use mini::{MINI_H, MINI_MAX_W, MiniMeasurements, bar_module, mini_player};
pub(crate) use transport::{VolumePlace, like_label, volume_popover};

const REFERENCE_W: f32 = 1920.0;
const REFERENCE_H: f32 = 1080.0;
const TRANSPORT_BTN: f32 = CONTROL_H;
const TRANSPORT_PLAY_STAGE: f32 = 52.0;
const TRANSPORT_TIME_W: f32 = 40.0;
const TRANSPORT_TIME_GAP: f32 = SPACE_12;
const STAGE_ART: f32 = 600.0;
const STAGE_SIDE: f32 = 144.0;
const STAGE_QUEUE_MAX_W: f32 = 520.0;
const STAGE_VOLUME_W: f32 = 140.0;
const STAGE_STACK_BELOW: f32 = 900.0;
pub(crate) const PANEL_W: f32 = 360.0;
pub(crate) const PANEL_WIDE_W: f32 = 400.0;
const PANEL_WIDE_FROM: f32 = 1380.0;
const MINI_BTN: f32 = 24.0;
const MINI_TEXT_GAP: f32 = SPACE_12;
const CORE_TABS: [(&str, &str); 3] = [
    ("albums", "Albums"),
    ("playlists", "Playlists"),
    ("artists", "Artists"),
];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub vw: f32,
    pub vh: f32,
    pub gutter: f32,
    pub panel_w: f32,
    pub content_w: f32,
    pub scale: f32,
    pub ground: Ground,
}

impl Frame {
    pub(crate) fn of(s: &AppState, scale: f32, ground: Ground) -> Self {
        let (vw, vh) = viewport(s);
        let gutter = room_gutter(vw);
        let panel_w = match s.media.music_panel {
            Some(_) if vw < PANEL_WIDE_FROM => PANEL_W,
            Some(_) => PANEL_WIDE_W,
            None => 0.0,
        };
        Self {
            vw,
            vh,
            gutter,
            panel_w,
            content_w: (vw - panel_w - gutter * 2.0).max(320.0),
            scale,
            ground,
        }
    }
}

impl Frame {
    pub(crate) fn main_w(&self) -> f32 {
        (self.vw - self.panel_w).max(320.0)
    }
}

pub(crate) fn window_fit(vw: f32, vh: f32) -> f32 {
    (vw / REFERENCE_W).min(vh / REFERENCE_H).clamp(0.5, 2.0)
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
    lookup_art_image(s, url, 720.0, scale)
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
        icon_pause_filled(glyph, PRIMARY_FG)
    } else {
        icon_play(glyph, PRIMARY_FG)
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
    Create,
    Back,
    Immersive,
    Fullscreen,
    Close,
}

pub(crate) fn tip(s: &AppState, name: &str, act: Shortcut) -> String {
    use MusicService::{Apple, Spotify, YouTube};
    let keys = match (act, s.media.music_service) {
        (Shortcut::Play, _) => "Space",
        (Shortcut::Next, _) => "Ctrl+Right",
        (Shortcut::Previous, _) => "Ctrl+Left",
        (Shortcut::Immersive, _) => "F",
        (Shortcut::Fullscreen, _) => "F11",
        (Shortcut::Close, _) => "Esc",
        (Shortcut::Shuffle, Spotify) => "Ctrl+S",
        (Shortcut::Shuffle, YouTube) => "S",
        (Shortcut::Repeat, Spotify) => "Ctrl+R",
        (Shortcut::Repeat, YouTube) => "R",
        (Shortcut::Like, Spotify) => "Alt+Shift+B",
        (Shortcut::Like, YouTube) => "+",
        (Shortcut::Dislike, YouTube) => "-",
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

pub(crate) fn dock_over_content(s: &AppState) -> bool {
    over_art(s) && !crate::shell::modal_scrim_active(s)
}

/// What the dock floats over. A page with art behind it is art. Every other page still scrolls
/// its covers under the dock, so with Liquid Glass on the dock is glass there too (black over
/// black) and only a modal scrim makes it solid.
pub(crate) fn dock_ground(s: &AppState) -> Ground {
    if dock_over_content(s) {
        Ground::Art
    } else if exo_kit::glass::liquid() && !crate::shell::modal_scrim_active(s) {
        Ground::Glass
    } else {
        Ground::Void
    }
}

pub(crate) fn search_box(s: &AppState, width: f32) -> El {
    let ground = dock_ground(s);
    let has_text = !s.media.music_search_edit.text.trim().is_empty();
    // Covers pass under glass as well as under art's frost, so the hint keeps the stronger ink.
    let hint_ink = if ground == Ground::Void {
        fg_tertiary()
    } else if exo_kit::glass::liquid() {
        exo_kit::inactive_ink_on_glass()
    } else {
        fg_on_art_body()
    };
    let hint = if width < 220.0 {
        "Search"
    } else {
        "Songs, albums, artists"
    };
    let input = text_input(&s.media.music_search_edit, type_body())
        .key("music-search-input")
        .label("Search music")
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .color(FG)
        .placeholder_when_idle(&s.media.music_search_edit, hint, hint_ink)
        .on_edit(edit_access(|s: &mut AppState| {
            &mut s.media.music_search_edit
        }))
        .on_submit(|s: &mut AppState, _| s.music_submit_search());

    let clear = has_text.then(|| {
        IconBtn::plain("music-search-clear", "Clear search", icon_close(16.0, FG))
            .ground(ground)
            .compact()
            .on_press(|s: &mut AppState| {
                s.media.music_search_edit.text.clear();
                s.media.music_search_edit.sync_invariants();
                s.media.music_search_only.clear();
                if matches!(s.media.music_nav, MusicNav::Search) {
                    s.media.music_page_data = None;
                    s.media.music_page_error = None;
                }
            })
    });
    let mut bar = row()
        .h(DOCK_H)
        .pl(SPACE_16)
        .pr(if has_text { SPACE_8 } else { SPACE_16 })
        .gap(SPACE_12)
        .center_y()
        .hit()
        .on_background_press(|_: &mut AppState, tx: &mut Tx| tx.focus("music-search-input", false))
        .cursor(Cursor::Text);
    bar = if exo_kit::glass::liquid() && ground != Ground::Void {
        exo_kit::glass::rounded_surface(bar.radius(RADIUS_PILL), false)
    } else {
        material(bar, Material::Bar, ground)
    }
    .child(icon_search(20.0, FG))
    .child(input);
    if let Some(btn) = clear {
        bar = bar.child(btn);
    }
    focus_within_rings(row().w(width), bar, RADIUS_PILL).key("music-search-box")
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
    let mut button = IconBtn::plain("music-lib-create", label, icon_plus(16.0, FG));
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

fn page_title(s: &AppState) -> String {
    match &s.media.music_nav {
        MusicNav::Songs => songs_label(s).into(),
        MusicNav::Library => {
            let cur = s.media.music_library_filter.as_str();
            let options = if s.media.music_library_top_filters.is_empty() {
                &s.media.music_library_filters
            } else {
                &s.media.music_library_top_filters
            };
            if let Some(found) = options.iter().find(|o| o.id == cur) {
                found.name.clone()
            } else if cur.is_empty() || cur.eq_ignore_ascii_case("playlists") {
                "Playlists".into()
            } else if cur.eq_ignore_ascii_case("albums") {
                "Albums".into()
            } else if cur.eq_ignore_ascii_case("artists") {
                "Artists".into()
            } else if cur.eq_ignore_ascii_case("recent") {
                "Recently added".into()
            } else {
                "Library".into()
            }
        }
        MusicNav::Search => "Search".into(),
        MusicNav::Browse {
            title: Some(title), ..
        } => title.clone(),
        MusicNav::Browse { .. } => "New".into(),
        _ => "Home".into(),
    }
}

fn page_title_spec(s: &AppState, f: Frame) -> PageTitle {
    let mut tool_items: Vec<El> = Vec::new();
    if matches!(s.media.music_nav, MusicNav::Library)
        && let Some(select) = crate::music_pages::filter_select(s)
    {
        tool_items.push(select);
    }
    if matches!(s.media.music_nav, MusicNav::Library | MusicNav::Songs) {
        tool_items.push(create_button(s));
    }
    let mut spec = PageTitle::new(page_title(s))
        .key("music-head")
        .title_key("music-page-title")
        .for_width(f.content_w);
    if !tool_items.is_empty() {
        spec = spec.action(
            row()
                .key("music-head-tools")
                .gap(CONTROL_GAP)
                .center_y()
                .children(tool_items),
        );
    }
    spec
}

pub(crate) fn detail_message(words: String, ink: Color) -> El {
    text(words).font(type_body()).color(ink).py(SPACE_24).wrap()
}

fn room_page(s: &AppState, f: Frame, bottom: PageBottom) -> El {
    let body = match &s.media.music_nav {
        MusicNav::Home => home_body(s, f),
        MusicNav::Library => library_page(s, f),
        MusicNav::Songs => songs_page(s, f),
        MusicNav::Search => {
            if let Some(ref err) = s.media.music_page_error {
                el().w_full().py(SPACE_48).center().child(
                    el().w_full().max_w(READING_MAX_W).child(
                        EmptyState::new("Couldn’t search right now", err.clone())
                            .key("music-search-error")
                            .error(true)
                            .action(
                                Btn::primary("music-search-retry", "Try again")
                                    .on_press(|s: &mut AppState| s.music_submit_search()),
                            )
                            .build(),
                    ),
                )
            } else if let Some(ref data) = s.media.music_page_data {
                search_page(s, f, data)
            } else if s.media.music_search_edit.text.trim().is_empty() {
                el().w_full().py(SPACE_48).center().child(
                    el().w_full().max_w(READING_MAX_W).child(
                        EmptyState::new(
                            format!("Search {}", s.media.music_service.label()),
                            "Find songs, albums, artists, and playlists.",
                        )
                        .key("music-search-prompt")
                        .action(
                            Btn::primary("music-search-prompt-focus", "Start searching")
                                .on_press_tx(|s: &mut AppState, tx| focus_search(s, tx)),
                        )
                        .build(),
                    ),
                )
            } else {
                crate::music_pages::rows_skeleton("music-search-wait", 6)
            }
        }
        MusicNav::Browse { .. } => {
            if let Some(ref err) = s.media.music_page_error {
                el().w_full().py(SPACE_48).center().child(
                    el().w_full().max_w(READING_MAX_W).child(
                        EmptyState::new("Couldn’t load this page", err.clone())
                            .key("music-browse-error")
                            .error(true)
                            .action(
                                Btn::primary("music-browse-retry", "Back to Home")
                                    .on_press(|s: &mut AppState| s.music_reset_nav(MusicNav::Home)),
                            )
                            .build(),
                    ),
                )
            } else if let Some(ref data) = s.media.music_page_data {
                browse_page(s, f, data)
            } else {
                crate::music_pages::shelves_skeleton(f)
            }
        }
        MusicNav::Discography { .. } | MusicNav::Collection { .. } => el(),
    };
    let back = (matches!(s.media.music_nav, MusicNav::Search) && !s.media.music_history.is_empty())
        .then(|| row().w_full().child(back_button(s)));
    let folder = matches!(s.media.music_nav, MusicNav::Library)
        .then(|| crate::music_pages::folder_title(s))
        .flatten()
        .map(|title| {
            text(title)
                .key("music-section-title")
                .role("heading")
                .font(type_row_title())
                .color(fg_secondary())
                .w_full()
                .truncate()
        });
    PageScaffold::new(f.vw)
        .scroll_key("music-main-scroll")
        .track_scroll_y(s.chrome.music_y.clone())
        .title(page_title_spec(s, f))
        .bottom(bottom)
        .scroll_margin(if bottom == PageBottom::Dock {
            DOCK_RESERVE
        } else {
            TOP_BAR_ROOM_INSET
        })
        .gap(Space::S16)
        .children(back)
        .children(folder)
        .child(body)
        .build()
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
    let dest = back_label(s);
    let name = format!("Back to {dest}");
    Btn::plain("music-back-btn", dest)
        .aria_label(name.clone())
        .pad_x(0.0)
        .icon(icon_chevron_left(16.0, FG))
        .on_press(|s: &mut AppState| go_back(s))
        .help(tip(s, &name, Shortcut::Back))
}

pub(crate) fn back_row(s: &AppState) -> El {
    row()
        .key("music-back-row")
        .w_full()
        .h(CONTROL_H)
        .center_y()
        .child(back_button(s))
}

fn music_nav_stage_key(s: &AppState) -> String {
    match &s.media.music_nav {
        MusicNav::Home => "music-stage-home".into(),
        MusicNav::Library => "music-stage-library".into(),
        MusicNav::Songs => "music-stage-songs".into(),
        MusicNav::Search => "music-stage-search".into(),
        MusicNav::Browse { uri, title } => format!(
            "music-stage-browse-{}-{}",
            uri.as_deref().unwrap_or("root"),
            title.as_deref().unwrap_or("")
        ),
        MusicNav::Discography { uri, .. } => format!("music-stage-discog-{uri}"),
        MusicNav::Collection { uri, kind, .. } => {
            let phase = if s.media.music_page_data.is_some() {
                "ready"
            } else if s.media.music_page_error.is_some() {
                "err"
            } else {
                "wait"
            };
            format!("music-stage-{kind}-{uri}-{phase}")
        }
    }
}

fn main_panel(s: &AppState, f: Frame, dock_ready: bool) -> El {
    let bottom = if dock_ready {
        PageBottom::Dock
    } else {
        PageBottom::Standard
    };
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
            && s.media.music_home_sections.is_empty() =>
        {
            PageScaffold::new(f.vw)
                .scroll_key("music-main-scroll")
                .title(page_title_spec(s, f))
                .bottom(bottom)
                .scroll_margin(if dock_ready {
                    DOCK_RESERVE
                } else {
                    TOP_BAR_ROOM_INSET
                })
                .child(wait_view(s, f))
                .build()
        }
        _ => room_page(s, f, bottom),
    };
    let stage = apply_page_motion(
        el().key(music_nav_stage_key(s))
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(content),
        s.media.music_nav_dir,
    );
    el().key("music-main-panel")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .hold_landing_width()
        .child(stage)
}

pub fn overlay_layers(s: &AppState, cx: &rune::Cx<AppState>, scale: f32) -> Vec<El> {
    if room_state_replaces_chrome(&s.media.music_room_state) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if s.media.music_immersion && s.media.music_immersion_drawer == Some(MusicPanel::Devices) {
        let (vp_w, vp_h) = viewport(s);
        let fit = window_fit(vp_w, vp_h);
        let dock_layout = immersion_dock_layout(vp_w, vp_h, 0.0);
        let space = immersion_space(vp_h, fit, s.is_music_fullscreen());
        let bottom = space.dock_bottom + STAGE_CAPSULE_H + SPACE_12;
        let max_h = (vp_h - space.head_top - bottom).max(0.0);
        let drawer = immersion_devices_drawer(s, space.avail_h.clamp(320.0, 900.0).min(max_h))
            .pin(
                Some(((vp_w - dock_layout.capsule_w) * 0.5).max(20.0)),
                None,
                None,
                Some(bottom),
            )
            .raise()
            .role("dialog")
            .label("Output devices")
            .focus_group()
            .focus_return("music-immersion-devices")
            .modal_tx(true, |s: &mut AppState, tx| {
                s.media.music_immersion_drawer = None;
                s.wake_immersion_controls(Some(tx));
            })
            .modal_live(["top-bar"])
            .modal_wheel_outside(true);
        out.push(drawer);
    }
    if !s.media.music_immersion
        && !room_state_replaces_chrome(&s.media.music_room_state)
        && let Some(ref sheet) = s.media.music_playlist_sheet
    {
        out.push(playlist_sheet_overlay(s, sheet, scale));
    }
    out.extend(music_menus_overlay(s, cx));
    out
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
            .child(screen)
            .child(exo_kit::glass::frame_capture());
    }

    let dock_ready = !(s.media.music_room_state == MusicRoomState::Loading
        && s.media.music_home_sections.is_empty()
        && s.media.music_recent.is_empty()
        && s.media.music_library.is_empty()
        && !s.media.playback.as_ref().is_some_and(|p| p.has_track()));

    if !dock_ready
        && s.media.music_panel.is_none()
        && !s.media.music_immersion
        && matches!(s.media.music_nav, MusicNav::Home)
    {
        return music_wait_room(s, Frame::of(s, scale, Ground::Void))
            .child(exo_kit::glass::frame_capture());
    }

    if s.media.music_immersion {
        return immersion_view(s, scale);
    }

    let art = page_art(s, scale);
    let ground = Ground::from_media(art.is_some() && !crate::shell::modal_scrim_active(s));
    let f = Frame::of(s, scale, ground);
    let mut root = el().key("music-room").w_full().h_full();
    if let Some(ref art) = art {
        let ambient = Ambient::new("music-page", Some(art.pixels()))
            .layer(AmbientLayer::Haze)
            .darken(0.6)
            .left_shade(0.0)
            .top_shade(0.3)
            .bottom_shade(0.45)
            .build(f.vh);
        #[cfg(test)]
        let ambient = ambient.mark(!crate::state::art_mark(art));
        root = root.child(ambient);
    }
    {
        let _scope = GroundScope::enter(ground);
        let mut columns = row().w_full().h_full().child(main_panel(s, f, dock_ready));
        if let Some(panel) = s.media.music_panel {
            columns = columns.child(side_panel(s, panel, f));
        }
        root = root.child(columns);
        root = root.child(exo_kit::glass::frame_capture());
        if dock_ready {
            root = root.child(music_dock(s, f));
        }
    }

    root
}

pub fn handle_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if handle_fullscreen_key(s, ev, tx) {
        return true;
    }
    if s.room != Room::Music || s.media.music_room_state != MusicRoomState::Running {
        return false;
    }
    if ev.mods.logo {
        return false;
    }
    if s.media.music_immersion {
        s.wake_immersion_controls(Some(tx));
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
            if s.media.music_immersion_drawer == Some(MusicPanel::Queue) {
                show_immersion_queue(s, tx, false);
            } else if s.media.music_immersion_drawer.is_some() {
                s.media.music_immersion_drawer = None;
                s.refresh_visible_lyrics();
            } else if s.media.music_fullscreen {
                exit_music_fullscreen(s, tx);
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

    if s.media.music_immersion
        && !ctrl
        && !alt
        && !shift
        && (upper == Some('Q') || (upper == Some('L') && !s.media.music_track_uri.is_empty()))
    {
        if !tx.key_repeat() {
            let queue = s.media.music_immersion_drawer != Some(MusicPanel::Queue);
            show_immersion_queue(s, tx, queue);
        }
        return true;
    }

    if !s.media.music_immersion
        && ((alt && !ctrl && !shift && ev.key == Key::Left)
            || (!ctrl
                && !alt
                && !shift
                && ev.key == Key::Backspace
                && is_detail_nav(&s.media.music_nav)))
    {
        go_back(s);
        return true;
    }

    if !ctrl && !alt && !shift && text_char == Some(' ') {
        s.music_transport_toggle();
        return true;
    }

    if !ctrl && !alt && text_char == Some('/') {
        focus_search(s, tx);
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
mod tests;
