use crate::settings_state::SettingsSection;
use crate::state::{AppState, PaletteItem, PaletteTarget, Room};
use exo_kit::{
    BAR_FOCUS_RING_OFFSET, ExoScrollBar, FG, Ground, IconBtn, MOTION_FAST, PALETTE_TOP_GAP,
    RADIUS_PILL, SPACE_8, TOP_BAR_H, apply_sheet_motion, fg_secondary, fg_tertiary, focus_rings_at,
    icon_camera, icon_chat, icon_close, icon_download, icon_folder_plus, icon_gamepad, icon_key,
    icon_library, icon_minimize, icon_music, icon_pause, icon_pin, icon_play, icon_queue,
    icon_refresh, icon_settings, icon_skip_back, icon_skip_forward, icon_sliders, icon_sparkles,
    palette_cover, palette_row_with_action, palette_section_label, palette_sheet, palette_tile,
    scaled, scrim_fill, type_detail,
};
use rune::{El, Key, KeyEvent, ScrollFade, ScrollSpec, Tx, col, edit_access, el, text, text_input};
use std::rc::{Rc, Weak};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaletteFilterMode {
    All,
    Actions,
}

pub(crate) fn parse_palette_query(raw: &str) -> (PaletteFilterMode, &str) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('>') {
        (PaletteFilterMode::Actions, rest.trim())
    } else {
        (PaletteFilterMode::All, trimmed)
    }
}

fn is_word_start(chars: &[char], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = chars[idx - 1];
    let cur = chars[idx];
    !prev.is_alphanumeric() || (prev.is_lowercase() && cur.is_uppercase())
}

pub(crate) fn fuzzy_score(candidate: &str, part: &str) -> Option<i32> {
    if part.is_empty() {
        return Some(0);
    }
    if candidate.is_ascii() && part.is_ascii() {
        let chars = candidate.as_bytes();
        let needle = part.as_bytes();
        return score_letters(
            candidate,
            part,
            chars.len(),
            needle.len(),
            |i, j| chars[i].eq_ignore_ascii_case(&needle[j]),
            |i| {
                i == 0
                    || !chars[i - 1].is_ascii_alphanumeric()
                    || (chars[i - 1].is_ascii_lowercase() && chars[i].is_ascii_uppercase())
            },
        );
    }
    let original: Vec<_> = candidate.chars().collect();
    let chars: Vec<_> = original.iter().flat_map(|c| c.to_lowercase()).collect();
    let needle: Vec<_> = part.chars().flat_map(char::to_lowercase).collect();
    score_letters(
        candidate,
        part,
        chars.len(),
        needle.len(),
        |i, j| chars[i] == needle[j],
        |i| {
            if i < original.len() {
                is_word_start(&original, i)
            } else {
                i == 0 || !chars[i - 1].is_alphanumeric()
            }
        },
    )
}

fn score_letters(
    candidate: &str,
    part: &str,
    len: usize,
    count: usize,
    matches: impl Fn(usize, usize) -> bool,
    boundary: impl Fn(usize) -> bool,
) -> Option<i32> {
    const EXACT: i32 = 1000;
    if count > len {
        return None;
    }
    if (0..count).all(|i| matches(i, i)) {
        return Some(if len == count {
            EXACT
        } else {
            750 - (len - count).min(120) as i32
        });
    }
    if starts_a_word(candidate, part) {
        return Some(600 - len.min(120) as i32);
    }
    if count == 1 {
        return None;
    }

    let mut best = 0i64;
    'candidate: for start in 0..=len - count {
        if !matches(start, 0) {
            continue;
        }
        let at_boundary = boundary(start);
        if !at_boundary && count < 3 {
            continue;
        }
        let mut pos = start;
        let mut score = if at_boundary { 280 } else { 80 };
        for part_pos in 1..count {
            if pos + 1 == len {
                continue 'candidate;
            }
            if matches(pos + 1, part_pos) {
                pos += 1;
                score += 48;
                continue;
            }
            if !at_boundary {
                continue 'candidate;
            }
            let mut found = None;
            for j in pos + 2..len {
                if matches(j, part_pos) {
                    if boundary(j) {
                        found = Some(j);
                        break;
                    }
                    found.get_or_insert(j);
                }
            }
            let Some(next) = found else {
                continue 'candidate;
            };
            if boundary(next) {
                score += 110;
            } else {
                score -= (next - pos - 1).min(16) as i64 * 10;
            }
            pos = next;
        }
        best = best.max(score - start.min(40) as i64 * 2);
    }
    (best > 0).then_some(best.min(i64::from(EXACT - 1)) as i32)
}

fn score_title(query: &str, title: &str) -> Option<i32> {
    let name = title.trim();
    if name.eq_ignore_ascii_case(query)
        || ((!name.is_ascii() || !query.is_ascii()) && name.to_lowercase() == query.to_lowercase())
    {
        return Some(i32::MAX);
    }
    score_query_against(query, title)
}

fn score_query_against(query: &str, word: &str) -> Option<i32> {
    let (_, clean) = parse_palette_query(query);
    clean.split_whitespace().try_fold(0i32, |total, part| {
        Some(total.saturating_add(fuzzy_score(word, part)?))
    })
}

fn matches_words<'a>(query: &str, words: impl Iterator<Item = &'a str> + Clone) -> bool {
    let (_, clean) = parse_palette_query(query);
    clean
        .split_whitespace()
        .all(|part| words.clone().any(|word| fuzzy_score(word, part).is_some()))
}

pub(crate) fn matches_query(query: &str, words: &[&str]) -> bool {
    matches_words(query, words.iter().copied())
}

pub(crate) fn matches_title_and_keywords(query: &str, title: &str, keywords: &[&str]) -> bool {
    matches_words(
        query,
        std::iter::once(title).chain(keywords.iter().copied()),
    )
}

fn starts_a_word(words: &str, part: &str) -> bool {
    let prefix = part.as_bytes();
    let starts = |word: &[u8]| {
        word.len() >= prefix.len() && word[..prefix.len()].eq_ignore_ascii_case(prefix)
    };
    if words.is_ascii() && part.is_ascii() {
        return words
            .as_bytes()
            .split(|c| !c.is_ascii_alphanumeric())
            .any(starts);
    }
    words.split(|c: char| !c.is_alphanumeric()).any(|word| {
        if word.is_ascii() && part.is_ascii() {
            starts(word.as_bytes())
        } else {
            word.to_lowercase().starts_with(&part.to_lowercase())
        }
    })
}

fn settings_page_keywords(sec: SettingsSection) -> &'static [&'static str] {
    match sec {
        SettingsSection::General => &[
            "text size",
            "startup",
            "start with windows",
            "tray",
            "backup",
            "restore",
            "discord",
            "notifications",
            "window",
            "music service",
            "spotify",
            "apple music",
            "youtube music",
        ],
        SettingsSection::Library => &[
            "game stores",
            "sign in",
            "steam",
            "epic",
            "gog",
            "amazon",
            "riot",
            "ea",
            "ubisoft",
            "battle.net",
            "xbox",
            "offline mode",
            "soundtracks",
            "free games",
        ],
        SettingsSection::Downloads => &[
            "downloads",
            "install folder",
            "download hours",
            "automatic updates",
            "pause downloads",
        ],
        SettingsSection::InGame => &[
            "in game",
            "achievements",
            "pop-ups",
            "quieter",
            "fps",
            "overlay",
            "monitor",
            "frame pacing",
            "upscaler",
            "frame generation",
            "dlss",
            "performance",
        ],
        SettingsSection::Capture => &[
            "capture",
            "exo capture",
            "instant replay",
            "replay",
            "record",
            "recording",
            "clips",
            "snip",
            "screenshot",
            "print screen",
            "hotkeys",
            "voice chat",
        ],

        SettingsSection::About => &[
            "about",
            "version",
            "updates",
            "caches",
            "privacy",
            "app data",
            "telemetry",
            "crash reports",
            "logs",
            "delete data",
            "report",
        ],
    }
}

fn matches_settings_section(query: &str, sec: SettingsSection) -> bool {
    let label = crate::settings::nav_label(sec.tab());
    let keywords = settings_page_keywords(sec);
    matches_words(
        query,
        [label, "settings"]
            .into_iter()
            .chain(keywords.iter().copied()),
    )
}

pub(crate) fn append_settings_pages(query: &str, items: &mut Vec<PaletteItem>) {
    let monitor = &crate::settings_state::MONITOR;
    if matches_title_and_keywords(query, monitor.label, monitor.keywords) {
        items.push(PaletteItem {
            id: "pal-set-overlay-monitor".into(),
            group: "Go to",
            title: monitor.label.into(),
            detail: Some("Settings".into()),
            target: PaletteTarget::OverlayMonitor,
        });
    }
    for tab in SettingsSection::TABS {
        let target = if matches_settings_section(query, tab) {
            Some(tab)
        } else {
            SettingsSection::ALL
                .into_iter()
                .find(|&sec| sec != tab && sec.tab() == tab && matches_settings_section(query, sec))
        };
        if let Some(target) = target {
            items.push(PaletteItem {
                id: format!("pal-set-{}", tab.key()),
                group: "Go to",
                title: crate::settings::nav_label(tab).into(),
                detail: Some("Settings".into()),
                target: PaletteTarget::SettingsSection(target),
            });
        }
    }
}

pub(crate) struct PaletteResults {
    query: String,
    library: Weak<crate::state::LibrarySnapshot>,
    selected: Option<String>,
    version: Option<String>,
    pub items: Vec<PaletteItem>,
    game_indices: Vec<Option<usize>>,
}

impl AppState {
    pub(crate) fn append_palette_games(&self, query: &str, items: &mut Vec<PaletteItem>) {
        const LIMIT: usize = 50;
        let (mode, clean) = parse_palette_query(query);
        if mode == PaletteFilterMode::Actions {
            return;
        }
        let snap = self.library_snapshot();
        let parts = clean.split_whitespace();
        let mut seen = std::collections::HashSet::new();
        let mut hits = Vec::new();
        let mut aliases = Vec::new();
        for &i in &snap.title_sorted_indices {
            let game = &self.games[i];
            if !game.includes.is_empty()
                && let Some((_, name)) = crate::library_state::included_titles(game)
                    .chain(std::iter::once(game.title.as_str()))
                    .filter_map(|name| Some((score_title(clean, name)?, name)))
                    .max_by_key(|&(score, _)| score)
                && name != game.title
            {
                aliases.push((i, name, name.to_lowercase()));
                continue;
            }
            let title = &snap.title_lower[i];
            let key = title.trim();
            if (key == clean || parts.clone().all(|part| fuzzy_score(title, part).is_some()))
                && seen.insert(key)
            {
                hits.push((i, game.title.as_str()));
            }
        }
        for (i, name, lower) in &aliases {
            if seen.insert(lower) {
                hits.push((*i, *name));
            }
        }
        if hits.len() > LIMIT {
            hits.sort_by_cached_key(|&(_, name)| std::cmp::Reverse(score_title(clean, name)));
        }
        for (idx, title) in hits.into_iter().take(LIMIT) {
            let game = &self.games[idx];
            items.push(PaletteItem {
                id: format!("pal-game-{}", game.id),
                group: "Library",
                title: title.to_owned(),
                detail: (title != game.title).then(|| game.title.clone()),
                target: PaletteTarget::OpenGame(game.id.clone()),
            });
        }
    }

    pub fn append_palette_extras(&self, query: &str, items: &mut Vec<PaletteItem>) {
        if let Some(sel) = self.selected_game() {
            if matches_query(query, &["play", sel.title.as_str()]) {
                items.push(PaletteItem {
                    id: "pal-action-play-selected".into(),
                    group: "Actions",
                    title: format!("Play {}", sel.title),
                    detail: None,
                    target: PaletteTarget::PlaySelected(sel.id.clone()),
                });
            }
            if !sel.installed && matches_query(query, &["install", sel.title.as_str()]) {
                items.push(PaletteItem {
                    id: "pal-action-install-selected".into(),
                    group: "Actions",
                    title: format!("Install {}", sel.title),
                    detail: None,
                    target: PaletteTarget::InstallSelected(sel.id.clone()),
                });
            }
            let pinned = self.is_pinned_game(&sel.id);
            let pin_title = if pinned {
                format!("Unpin {}", sel.title)
            } else {
                format!("Pin {}", sel.title)
            };
            if matches_title_and_keywords(query, &pin_title, &["pin", "unpin", "favorite"]) {
                items.push(PaletteItem {
                    id: "pal-action-pin-selected".into(),
                    group: "Actions",
                    title: pin_title,
                    detail: None,
                    target: PaletteTarget::TogglePinSelected(sel.id.clone()),
                });
            }
        }

        if matches_title_and_keywords(
            query,
            "New folder",
            &["folder", "group", "library", "create"],
        ) {
            items.push(PaletteItem {
                id: "pal-action-new-folder".into(),
                group: "Actions",
                title: "New folder".into(),
                detail: None,
                target: PaletteTarget::NewFolder,
            });
        }

        let music_cmds: [(&str, &str, &[&str], PaletteTarget); 6] = [
            (
                "pal-music-toggle",
                "Play or pause",
                &["music", "song", "audio"],
                PaletteTarget::MusicToggle,
            ),
            (
                "pal-music-next",
                "Next song",
                &["music", "skip", "track"],
                PaletteTarget::MusicNext,
            ),
            (
                "pal-music-prev",
                "Previous song",
                &["music", "back", "track"],
                PaletteTarget::MusicPrevious,
            ),
            (
                "pal-music-open",
                "Open Music",
                &["player", "spotify", "songs"],
                PaletteTarget::MusicOpen,
            ),
            (
                "pal-music-sound",
                "Music sound",
                &["sound", "eq", "equalizer", "audio", "crossfade", "music"],
                PaletteTarget::MusicSound,
            ),
            (
                "pal-music-queue",
                "Music queue",
                &["queue", "up next", "tracks", "music"],
                PaletteTarget::MusicQueue,
            ),
        ];
        for (id, title, keywords, target) in music_cmds {
            if matches_title_and_keywords(query, title, keywords) {
                items.push(PaletteItem {
                    id: id.into(),
                    group: "Music",
                    title: title.into(),
                    detail: None,
                    target,
                });
            }
        }
    }

    pub fn execute_palette_extra(&mut self, target: PaletteTarget, tx: &mut Tx) {
        match target {
            PaletteTarget::PlaySelected(id) => self.launch_game(&id),
            PaletteTarget::InstallSelected(id) => self.install_game(&id),
            PaletteTarget::TogglePinSelected(id) => self.toggle_pin_game(&id),
            PaletteTarget::NewFolder => {
                self.request_destination(
                    crate::captures_viewer::Destination::Nav(
                        crate::captures_viewer::PendingNav::LibraryNewFolder,
                    ),
                    Some(tx),
                );
            }
            PaletteTarget::OpenCaptures => self.open_captures_tx(Some(tx)),
            PaletteTarget::OpenDownloads => self.open_downloads(),
            PaletteTarget::MusicToggle => self.music_control("toggle"),
            PaletteTarget::MusicNext => self.music_control("next"),
            PaletteTarget::MusicPrevious => self.music_control("previous"),
            PaletteTarget::MusicOpen => {
                self.switch_room_guarded(Room::Music, false, Some(tx));
            }
            PaletteTarget::MusicSound => {
                self.request_destination(
                    crate::captures_viewer::Destination::Nav(
                        crate::captures_viewer::PendingNav::MusicPanel {
                            panel: crate::media_state::MusicPanel::Sound,
                        },
                    ),
                    Some(tx),
                );
            }
            PaletteTarget::MusicQueue => {
                self.request_destination(
                    crate::captures_viewer::Destination::Nav(
                        crate::captures_viewer::PendingNav::MusicPanel {
                            panel: crate::media_state::MusicPanel::Queue,
                        },
                    ),
                    Some(tx),
                );
            }
            _ => {}
        }
    }
}

fn palette_icon(target: &PaletteTarget) -> El {
    let ink = FG;
    match target {
        PaletteTarget::Room(Room::Library) => icon_library(20.0, ink),
        PaletteTarget::Room(Room::Discord) => icon_chat(20.0, ink),
        PaletteTarget::Room(Room::Music) => icon_music(20.0, ink),
        PaletteTarget::Room(Room::Settings)
        | PaletteTarget::SettingsSection(_)
        | PaletteTarget::OverlayMonitor => icon_settings(20.0, ink),
        PaletteTarget::OpenGame(_) | PaletteTarget::AddGame => icon_gamepad(20.0, ink),
        PaletteTarget::RefreshLibrary | PaletteTarget::CheckUpdates => icon_refresh(20.0, ink),
        PaletteTarget::ActivateKey => icon_key(20.0, ink),
        PaletteTarget::StartTour => icon_sparkles(20.0, ink),
        PaletteTarget::MinimizeWindow => icon_minimize(20.0, ink),
        PaletteTarget::CloseWindow => icon_close(20.0, ink),
        PaletteTarget::ReportProblem => icon_settings(20.0, ink),
        PaletteTarget::PlaySelected(_) => icon_play(20.0, ink),
        PaletteTarget::TogglePinSelected(_) => icon_pin(20.0, ink),
        PaletteTarget::NewFolder => icon_folder_plus(20.0, ink),
        PaletteTarget::OpenCaptures => icon_camera(20.0, ink),
        PaletteTarget::InstallSelected(_) | PaletteTarget::OpenDownloads => {
            icon_download(20.0, ink)
        }
        PaletteTarget::MusicToggle => icon_pause(20.0, ink),
        PaletteTarget::MusicNext => icon_skip_forward(20.0, ink),
        PaletteTarget::MusicPrevious => icon_skip_back(20.0, ink),
        PaletteTarget::MusicOpen => icon_music(20.0, ink),
        PaletteTarget::MusicSound => icon_sliders(20.0, ink),
        PaletteTarget::MusicQueue => icon_queue(20.0, ink),
        PaletteTarget::ReloadInterface => icon_refresh(20.0, ink),
    }
}

fn palette_item_matches_mode(item: &PaletteItem, mode: PaletteFilterMode) -> bool {
    match mode {
        PaletteFilterMode::All => true,
        PaletteFilterMode::Actions => matches!(item.group, "Actions" | "Go to" | "Music"),
    }
}

fn rank_palette_items(query: &str, mut items: Vec<PaletteItem>) -> Vec<PaletteItem> {
    let (mode, clean) = parse_palette_query(query);
    if mode != PaletteFilterMode::All {
        items.retain(|item| palette_item_matches_mode(item, mode));
    }
    if clean.is_empty() {
        return items;
    }
    items.sort_by_cached_key(|item| {
        let title = score_title(clean, &item.title).unwrap_or(0);
        let detail = item
            .detail
            .as_deref()
            .and_then(|d| score_query_against(clean, d))
            .map_or(0, |s| s / 2);
        std::cmp::Reverse(title.max(detail))
    });
    let mut group_order = Vec::new();
    for item in &items {
        if !group_order.contains(&item.group) {
            group_order.push(item.group);
        }
    }
    items.sort_by_key(|item| group_order.iter().position(|&group| group == item.group));
    items
}

pub(crate) fn ranked_palette_results(s: &AppState) -> Vec<PaletteItem> {
    rank_palette_items(&s.palette_query.text, s.palette_results())
}

pub(crate) fn cached_palette_results(s: &AppState) -> Rc<PaletteResults> {
    let library = s.library_snapshot();
    let version = crate::handover::current_app_version(s);
    let mut slot = s.palette_cache.borrow_mut();
    if let Some(cached) = slot.as_ref()
        && cached.query == s.palette_query.text
        && cached.selected == s.selected_game_id
        && cached.version.as_deref() == version
        && cached.library.as_ptr() == Rc::as_ptr(&library)
        && cached
            .items
            .iter()
            .find(|row| matches!(row.target, PaletteTarget::ReloadInterface))
            .is_none_or(|row| row.detail.as_deref() == Some(crate::handover::reload_row_detail(s)))
    {
        return Rc::clone(cached);
    }

    let items = ranked_palette_results(s);
    let game_indices = items
        .iter()
        .map(|item| match &item.target {
            PaletteTarget::OpenGame(id) => s.games.iter().position(|g| &g.id == id),
            _ => None,
        })
        .collect();
    let result = Rc::new(PaletteResults {
        query: s.palette_query.text.clone(),
        library: Rc::downgrade(&library),
        selected: s.selected_game_id.clone(),
        version: version.map(str::to_owned),
        items,
        game_indices,
    });
    *slot = Some(Rc::clone(&result));
    result
}

fn game_cover_icon(s: &AppState, game_idx: Option<usize>, scale: f32) -> Option<El> {
    let game = s.games.get(game_idx?)?;
    let cover = s.cover_image_sized(game, exo_kit::PALETTE_COVER_H, scale)?;
    Some(
        el().size(exo_kit::PALETTE_TILE, exo_kit::PALETTE_TILE)
            .center()
            .child(palette_cover(cover.pixels())),
    )
}

fn action_verb(target: &PaletteTarget) -> Option<&'static str> {
    match target {
        PaletteTarget::PlaySelected(_) => Some("Play"),
        PaletteTarget::InstallSelected(_) => Some("Install"),
        PaletteTarget::OpenGame(_)
        | PaletteTarget::Room(_)
        | PaletteTarget::SettingsSection(_)
        | PaletteTarget::OverlayMonitor
        | PaletteTarget::OpenCaptures
        | PaletteTarget::OpenDownloads
        | PaletteTarget::MusicOpen
        | PaletteTarget::MusicSound
        | PaletteTarget::MusicQueue => Some("Open"),
        _ => None,
    }
}

fn game_state_words(s: &AppState, game_idx: Option<usize>) -> Option<&'static str> {
    let game = s.games.get(game_idx?)?;
    Some(if game.installed {
        "Installed"
    } else {
        "Not installed"
    })
}

fn focused_palette_index(items: &[PaletteItem], focused: Option<&str>) -> Option<usize> {
    let key = focused?;
    let id = key.strip_prefix("command-palette-")?;
    items.iter().position(|item| item.id == id)
}

pub(crate) fn resolved_palette_index(
    items: &[PaletteItem],
    focused: Option<&str>,
    stored: usize,
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    Some(focused_palette_index(items, focused).unwrap_or_else(|| stored.min(items.len() - 1)))
}

fn result_row(
    item: &PaletteItem,
    index: usize,
    selected: bool,
    cover: Option<El>,
    state: Option<&'static str>,
) -> El {
    let target = item.target.clone();
    let leading = cover.unwrap_or_else(|| palette_tile(palette_icon(&target)));
    let detail: Option<String> = match (&item.detail, state) {
        (Some(d), _) => Some(d.clone()),
        (None, Some(st)) => Some(st.to_string()),
        (None, None) => None,
    };
    let label = match detail {
        Some(ref detail) => format!("{}, {}", item.title, detail),
        None => item.title.clone(),
    };
    let row = palette_row_with_action(
        format!("command-palette-{}", item.id),
        leading,
        item.title.clone(),
        detail,
        action_verb(&target),
        selected,
    )
    .label(label)
    .focus_selected(selected)
    .focusable(true)
    .press_on_down()
    .motion(MOTION_FAST)
    .on_press(move |s: &mut AppState, tx: &mut Tx| {
        s.palette_index = index;
        s.execute_palette_target(target.clone(), tx);
    });
    focus_rings_at(row, RADIUS_PILL, BAR_FOCUS_RING_OFFSET)
}

fn execute_secondary_target(s: &mut AppState, target: PaletteTarget, tx: &mut Tx) {
    match target {
        PaletteTarget::OpenGame(id) => {
            s.close_palette();
            let installed = s.games.iter().any(|g| g.id == id && g.installed);
            if installed {
                s.launch_game(&id);
            } else {
                s.install_game(&id);
            }
        }
        PaletteTarget::PlaySelected(id) | PaletteTarget::InstallSelected(id) => {
            s.execute_palette_target(PaletteTarget::OpenGame(id), tx);
        }
        other => s.execute_palette_target(other, tx),
    }
}

pub(crate) fn move_highlight(s: &mut AppState, tx: &mut Tx, forward: bool) {
    let items = &cached_palette_results(s).items;
    if items.is_empty() {
        return;
    }
    let row_focused = focused_palette_index(items, tx.focused());
    let cur = row_focused.unwrap_or(s.palette_index.min(items.len() - 1));
    s.palette_index = if forward {
        (cur + 1) % items.len()
    } else {
        (cur + items.len() - 1) % items.len()
    };
    let key = format!("command-palette-{}", items[s.palette_index].id);
    if row_focused.is_some() {
        tx.focus(key.clone(), true);
    }
    tx.scroll_into_view(key);
}

pub(crate) fn activate_highlight(s: &mut AppState, tx: &mut Tx, secondary: bool) -> bool {
    let items = &cached_palette_results(s).items;
    let Some(idx) = resolved_palette_index(items, tx.focused(), s.palette_index) else {
        return false;
    };
    s.palette_index = idx;
    let target = items[idx].target.clone();
    if secondary {
        execute_secondary_target(s, target, tx);
    } else {
        s.execute_palette_target(target, tx);
    }
    true
}

pub fn handle_palette_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Escape => {
            s.close_palette();
            true
        }
        Key::Down | Key::Up => {
            move_highlight(s, tx, ev.key == Key::Down);
            true
        }
        Key::Enter => {
            if !activate_highlight(s, tx, ev.mods.shift) {
                s.close_palette();
            }
            true
        }
        Key::Text(ref t)
            if t == " "
                && !ev.mods.ctrl
                && !ev.mods.cmd
                && !ev.mods.alt
                && tx.focused() != Some("palette-input") =>
        {
            let items = &cached_palette_results(s).items;
            if let Some(idx) = focused_palette_index(items, tx.focused()) {
                s.palette_index = idx;
                s.execute_palette_target(items[idx].target.clone(), tx);
                return true;
            }
            false
        }
        Key::Text(ref t)
            if !ev.mods.ctrl
                && !ev.mods.cmd
                && !ev.mods.alt
                && tx.focused() != Some("palette-input") =>
        {
            s.palette_query.text.push_str(t);
            let len = s.palette_query.text.len();
            s.palette_query.focus = len;
            s.palette_query.anchor = len;
            s.palette_query.sync_invariants();
            s.palette_index = 0;
            tx.focus("palette-input", false);
            true
        }
        Key::Backspace if tx.focused() != Some("palette-input") => {
            s.palette_query.text.pop();
            let len = s.palette_query.text.len();
            s.palette_query.focus = len;
            s.palette_query.anchor = len;
            s.palette_query.sync_invariants();
            s.palette_index = 0;
            tx.focus("palette-input", false);
            true
        }
        _ => false,
    }
}

pub fn layers(s: &AppState, scale: f32) -> Vec<El> {
    let results = cached_palette_results(s);
    let items = &results.items;
    let (pal_w, sheet_h) =
        exo_kit::palette_sheet_size(s.chrome.top_bar_width, s.chrome.window_height);
    let row_h = exo_kit::palette_row_height();
    let avail_h = exo_kit::palette_list_room(sheet_h);
    let body = {
        let clamped = if items.is_empty() {
            0
        } else {
            s.palette_index.min(items.len() - 1)
        };
        if items.is_empty() {
            el().key("command-palette-empty")
                .w_full()
                .h(scaled(72.0).min(avail_h))
                .center()
                .child(
                    text("No matches. Try another search.")
                        .font(type_detail())
                        .color(exo_kit::glass::floating_ink(fg_secondary())),
                )
        } else {
            let mut rows: Vec<El> = Vec::with_capacity(items.len() + 6);
            let mut last_group: Option<&'static str> = None;
            for (i, item) in items.iter().enumerate() {
                if last_group != Some(item.group) {
                    rows.push(
                        palette_section_label(item.group).key(format!("pal-grp-{}", item.group)),
                    );
                    last_group = Some(item.group);
                }
                let idx = results.game_indices[i];
                let cover = game_cover_icon(s, idx, scale);
                let state = game_state_words(s, idx);
                rows.push(result_row(item, i, i == clamped, cover, state));
            }
            let list_max_h =
                exo_kit::palette_results_height(avail_h, items.iter().map(|i| i.group));
            col()
                .key("command-palette-list")
                .role("listbox")
                .label("Search results")
                .focus_group()
                .w_full()
                .max_h(list_max_h)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(ScrollFade::strength(8.0).with_end(ScrollFade::strength(10.0)))
                .child(
                    col()
                        .key("command-palette-rows")
                        .w_full()
                        .px(SPACE_8)
                        .growth(rune::GrowthSpec::default())
                        .virtualize(row_h)
                        .reveal_selected(true)
                        .children(rows),
                )
                .exo_scroll_bar()
        }
    };

    let input_style = exo_kit::type_palette_query();
    let input = text_input(&s.palette_query, input_style)
        .key("palette-input")
        .label("Search")
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .color(FG)
        .placeholder(
            "Search games, rooms, actions",
            exo_kit::glass::floating_ink(fg_tertiary()),
        )
        .on_edit(edit_access(|s: &mut AppState| &mut s.palette_query))
        .on_input_change(|s: &mut AppState, _| s.palette_index = 0)
        .on_input_key(handle_palette_key)
        .on_submit(|s: &mut AppState, tx| {
            activate_highlight(s, tx, false);
        });

    let clear_btn = (!s.palette_query.text.trim().is_empty()).then(|| {
        IconBtn::plain(
            "palette-input-clear",
            "Clear search",
            icon_close(16.0, exo_kit::glass::floating_ink(fg_secondary())),
        )
        .compact()
        .ground(Ground::Glass)
        .on_press_tx(|s: &mut AppState, tx| {
            s.palette_query.text.clear();
            s.palette_query.sync_invariants();
            s.palette_index = 0;
            tx.focus("palette-input", false);
        })
    });
    let query = exo_kit::palette_query::<AppState>("palette-input", input, clear_btn);
    let card = apply_sheet_motion(
        palette_sheet("command-palette", pal_w, query, body)
            .max_h(sheet_h)
            .label("Search")
            .continuous_corners()
            .focus_return("search-capsule")
            .modal_tx(true, |s: &mut AppState, _| {
                s.close_palette();
            })
            .modal_live(["top-bar"])
            .modal_scrim(scrim_fill()),
    );

    let host = col()
        .key("palette-host")
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .pt(PALETTE_TOP_GAP)
        .items_center()
        .transition(exo_kit::glass_host_transition())
        .motion_intent(rune::MotionIntent::CUT)
        .child(card);

    vec![host]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_included_title_finds_one_hub_without_becoming_a_launch_target() {
        use exo_rpc::types::GameInclude;
        let mut s = AppState::for_host_pipe();
        let titles = [
            "Northlight",
            "Aster Vale",
            "旧城",
            "ÜBERGANG",
            "南港",
            "ΟΔΟΣ - ΚΟΣΜΟΣ",
        ];
        for prefix in 1..=titles.len() {
            let mut hub = exo_rpc::Game {
                id: "steam:800".into(),
                title: titles[0].into(),
                store: "steam".into(),
                owned: true,
                installed: true,
                ..Default::default()
            };
            hub.includes = titles[..prefix]
                .iter()
                .enumerate()
                .map(|(i, t)| GameInclude {
                    app_id: Some((900 + i).to_string()),
                    title: Some(t.to_string()),
                })
                .collect();
            hub.includes.push(GameInclude::default());
            s.games = vec![hub];
            s.bump_library_revision();
            for (i, title) in titles.iter().enumerate() {
                let expected = usize::from(i < prefix);
                s.library_search.text = title.to_lowercase();
                let snap = s.library_snapshot();
                assert_eq!(snap.view_tiles.len(), expected, "grid: {title} in {prefix}");
                assert_eq!(
                    snap.filtered_indices.len(),
                    expected,
                    "filter: {title} in {prefix}"
                );
                assert_eq!(snap.landing_indices, [0]);
                s.palette_query.text = title.to_lowercase();
                let results = ranked_palette_results(&s);
                let hits: Vec<_> = results
                    .iter()
                    .filter(|item| item.group == "Library")
                    .collect();
                assert_eq!(hits.len(), expected, "search: {title} in {prefix}");
                if let Some(hit) = hits.first() {
                    assert!(
                        matches!(&hit.target, PaletteTarget::OpenGame(id) if id == "steam:800")
                    );
                    assert!(hit.title == *title || hit.detail.as_deref() == Some(*title));
                }
            }
            for invalid in ["Northlight Vale", "Northlight over 2 hours", "900"] {
                s.library_search.text = invalid.into();
                assert!(s.library_snapshot().view_tiles.is_empty(), "{invalid}");
            }
        }
    }

    #[test]
    fn a_complete_name_beats_partial_matches_even_with_symbols_or_repeated_words() {
        for name in [
            "Blue - Hope",
            "Blue & Hope",
            "Blue Blue",
            "Ära + Ñandú",
            "北 / 南",
        ] {
            let mut s = AppState::for_host_pipe();
            for n in 0..=60 {
                s.games.push(exo_rpc::Game {
                    id: format!("local:{n}"),
                    title: if n == 60 {
                        name.to_owned()
                    } else {
                        format!("Blue {n}")
                    },
                    installed: true,
                    ..Default::default()
                });
            }
            s.palette_query.text = format!("  {}  ", name.to_uppercase());
            s.bump_library_revision();
            let results = ranked_palette_results(&s);
            let hit = results.iter().find(|r| r.group == "Library");
            assert_eq!(hit.map(|r| r.title.as_str()), Some(name));
        }
    }

    #[test]
    fn a_named_copy_takes_priority_over_a_hub_alias_without_wasting_a_slot() {
        let mut s = AppState::for_host_pipe();
        for n in 0..52 {
            let mut game = exo_rpc::Game {
                id: format!("local:{n}"),
                title: match n {
                    0 | 1 => format!("Archive {n}"),
                    2 => "North".into(),
                    _ => format!("North {n}"),
                },
                installed: true,
                ..Default::default()
            };
            if n < 2 {
                game.includes.push(exo_rpc::types::GameInclude {
                    title: Some(" NORTH ".into()),
                    ..Default::default()
                });
            }
            s.games.push(game);
        }
        s.bump_library_revision();
        s.palette_query.text = "north".into();
        let results = ranked_palette_results(&s);
        let hits: Vec<_> = results
            .iter()
            .filter(|row| row.group == "Library")
            .collect();
        assert_eq!(hits.len(), 50);
        assert!(matches!(&hits[0].target, PaletteTarget::OpenGame(id) if id == "local:2"));
        assert_eq!(
            hits.iter()
                .filter(|r| r.title.eq_ignore_ascii_case("north"))
                .count(),
            1
        );
    }

    #[tear_pbt::test(runs = 48)]
    fn an_exact_game_survives_the_result_limit_and_duplicate_copies() {
        use tear_pbt::prelude::*;

        property(r#gen::u8_range(1..=75), |_, count| {
            let mut s = AppState::for_host_pipe();
            s.palette_query.text = "zeta".into();
            for i in 0..=count {
                let title = if i == count {
                    "Zeta".to_owned()
                } else {
                    format!("A{i:02} Zeta")
                };
                for store in ["steam", "epic"] {
                    s.games.push(exo_rpc::Game {
                        id: format!("{store}:{i}"),
                        title: title.clone(),
                        installed: true,
                        ..Default::default()
                    });
                }
            }
            s.bump_library_revision();
            let items = ranked_palette_results(&s);
            let hits: Vec<_> = items
                .iter()
                .filter(|item| item.group == "Library")
                .map(|item| item.title.as_str())
                .collect();
            assert_eq!(
                hits.first(),
                Some(&"Zeta"),
                "exact game was lost at {count}"
            );
            let unique: std::collections::HashSet<_> = hits.iter().collect();
            assert_eq!(hits.len(), unique.len());
            assert_eq!(hits.len(), (usize::from(count) + 1).min(50));
        })
        .example(25)
        .example(50)
        .check();
    }

    #[test]
    fn controller_moves_and_confirms_the_highlight_after_search_shrinks() {
        use crate::gamepad::GamepadAction::{Confirm, Down, Left, Right, Up};

        let mut s = AppState::for_host_pipe();
        s.chrome.window_focused = true;
        s.palette_open = true;
        let items = ranked_palette_results(&s);
        let n = items.len();
        assert!(n > 1);
        assert!(matches!(items[n - 1].target, PaletteTarget::OpenDownloads));
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        for stored in 0..=2 * n {
            let current = stored.min(n - 1);
            for (key, expected) in [
                (Down, (current + 1) % n),
                (Right, (current + 1) % n),
                (Up, (current + n - 1) % n),
                (Left, (current + n - 1) % n),
            ] {
                rt.update(|s, tx| {
                    s.palette_index = stored;
                    s.apply_gamepad_action(key, tx);
                });
                assert_eq!(rt.state.palette_index, expected, "{stored} {key:?}");
            }
        }
        rt.update(|s, tx| {
            s.palette_index = n;
            s.apply_gamepad_action(Confirm, tx);
        });
        assert!(rt.state.downloads.open);
        assert!(!rt.state.palette_open);
    }

    #[tear_pbt::test(runs = 96)]
    fn exact_titles_outrank_matching_initials_and_interior_runs() {
        use tear_pbt::prelude::*;

        property(r#gen::vec(r#gen::u8_range(0..=25), 3..=36), |_, letters| {
            let word: String = letters.iter().map(|x| char::from(b'a' + x)).collect();
            let initials: String = word.chars().flat_map(|c| [c, ' ']).collect();
            let exact = fuzzy_score(&word.to_uppercase(), &word).unwrap();
            for other in [initials, format!("x{word}y")] {
                let partial = fuzzy_score(&other, &word).unwrap();
                assert!(partial < exact, "{partial} >= {exact}");
            }
        })
        .example((0..8).collect())
        .check();
    }

    #[tear_pbt::test(runs = 96)]
    fn visible_search_rows_follow_the_library_and_reload_availability() {
        use tear_pbt::prelude::*;

        property(r#gen::vec(r#gen::u8_range(0..=9), 1..=16), |_, steps| {
            let mut s = AppState::with_demo_games();
            s.palette_open = true;
            let id = s.games[0].id.clone();
            for op in steps {
                match op {
                    0 => s.palette_query.text = "reload".into(),
                    1 => s.uninstall_confirm = !s.uninstall_confirm,
                    2 => s.palette_query.text.clear(),
                    3 => s.toggle_hide_game(&id),
                    4 => s.toggle_pin_game(&id),
                    5 => s.palette_query.text = "play".into(),
                    6 => s.selected_game_id = Some(s.games[1].id.clone()),
                    7 => s.edit_game(|g| g.id == id, |g| g.installed = !g.installed),
                    8 => s.palette_query.text = "demo".into(),
                    _ => s.settings.show_library_tools = !s.settings.show_library_tools,
                }
                let displayed = cached_palette_results(&s);
                assert!(Rc::ptr_eq(&displayed, &cached_palette_results(&s)));
                for (row, idx) in displayed.items.iter().zip(&displayed.game_indices) {
                    match &row.target {
                        PaletteTarget::OpenGame(id) => assert_eq!(&s.games[idx.unwrap()].id, id),
                        _ => assert!(idx.is_none()),
                    }
                }
                let rows: Vec<_> = displayed
                    .items
                    .iter()
                    .map(|item| (item.id.clone(), item.title.clone(), item.detail.clone()))
                    .collect();
                let expected: Vec<_> = ranked_palette_results(&s)
                    .into_iter()
                    .map(|item| (item.id, item.title, item.detail))
                    .collect();
                assert_eq!(rows, expected);
            }
        })
        .example(vec![0, 1, 1, 2, 3, 5, 6, 7, 8, 9])
        .check();
    }

    #[test]
    fn palette_settings_pages_follow_the_settings_nav() {
        let mut s = AppState::default();
        s.palette_query.text = "sett".into();
        s.palette_query.sync_invariants();
        let pages: Vec<String> = s
            .palette_results()
            .into_iter()
            .filter(|i| matches!(i.target, PaletteTarget::SettingsSection(_)))
            .map(|i| i.title)
            .collect();
        let nav: Vec<String> = SettingsSection::TABS
            .into_iter()
            .map(|sec| crate::settings::nav_label(sec).to_string())
            .collect();
        assert_eq!(pages, nav);
        assert!(pages.iter().any(|t| t == "In game and capture"));

        let mut items = Vec::new();
        append_settings_pages("instant replay", &mut items);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "pal-set-set-sec-ingame");
        assert!(matches!(
            items[0].target,
            PaletteTarget::SettingsSection(SettingsSection::Capture)
        ));

        let mut items = Vec::new();
        append_settings_pages("discord layout", &mut items);
        assert!(items.is_empty());
    }

    #[test]
    fn palette_fuzzy_search_supports_one_char_acronyms_prefixes_and_ranking() {
        assert!(matches_query("ab", &["About and privacy"]));
        assert!(matches_query("ab pri", &["About and privacy"]));
        assert!(matches_query("", &["About"]));
        assert!(matches_query("c", &["Cyberpunk 2077"]));
        assert!(!matches_query("b", &["About"]));
        assert!(matches_query("cs2", &["Counter-Strike 2"]));
        assert!(matches_query("gtav", &["Grand Theft Auto V"]));
        assert!(matches_query("dl", &["Downloads"]));
        assert!(matches_query("cyber", &["Cyberpunk 2077"]));
        assert!(matches_query("punk", &["Cyberpunk 2077"]));
        assert!(!matches_query("ab zzz", &["About and privacy"]));
        assert!(!matches_query("zzzz", &["About and privacy"]));
        assert!(
            fuzzy_score("Cyberpunk 2077", "cyber").unwrap()
                > fuzzy_score("Cyberpunk 2077", "punk").unwrap()
        );
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_palette_query_proof() {
        use exo_kit::proof::{Proof, out_dir, settle};
        let dir = out_dir("exo-palette-proof");
        let mut proof = Proof::new();
        for (name, query) in [("palette-ab", "ab"), ("palette-bt", "bt")] {
            for size in [
                (640.0f32, 400.0f32),
                (900.0, 1400.0),
                (1280.0, 800.0),
                (1920.0, 1080.0),
                (2560.0, 1440.0),
                (3440.0, 1440.0),
                (3840.0, 2160.0),
            ] {
                let mut s = AppState::with_demo_games();
                s.chrome.top_bar_width = size.0;
                s.chrome.window_height = size.1;
                s.settings.reduce_motion = true;
                s.palette_open = true;
                s.palette_index = 0;
                s.palette_query.text = query.into();
                s.palette_query.sync_invariants();
                let mut rt = Proof::runtime(s, crate::shell::view, size, 1.0);
                settle(&mut rt);
                rt.frame(1.0);
                let path = dir.join(format!("{name}-{}x{}.png", size.0 as u32, size.1 as u32));
                proof.save(&mut rt, (size.0 as u32, size.1 as u32), &path);
            }
        }
    }

    #[test]
    fn palette_filters_actions_and_rejects_nonsense_queries() {
        let mut s = AppState::default();
        for query in ["zzzz", "qxj"] {
            s.palette_query.text = query.into();
            s.palette_query.sync_invariants();
            assert!(
                ranked_palette_results(&s).is_empty(),
                "{query:?} must find nothing: {:?}",
                ranked_palette_results(&s)
                    .iter()
                    .map(|i| i.title.as_str())
                    .collect::<Vec<_>>()
            );
        }
        s.palette_query.text = "ab".into();
        s.palette_query.sync_invariants();
        assert!(
            ranked_palette_results(&s)
                .iter()
                .any(|i| i.title == "About and privacy")
        );
        s.palette_query.text = ">ref".into();
        s.palette_query.sync_invariants();
        let acts = ranked_palette_results(&s);
        assert!(acts.iter().any(|i| i.title == "Refresh library"));
        assert!(
            acts.iter()
                .all(|i| matches!(i.group, "Actions" | "Go to" | "Music"))
        );
    }

    #[test]
    fn palette_empty_state_lists_rooms_then_jump_back_in_and_keeps_placeholder_while_focused() {
        let mut s = AppState::with_demo_games();
        s.palette_open = true;
        s.palette_query.focused = true;
        let items = s.palette_results();
        let groups: Vec<&'static str> = items.iter().map(|i| i.group).collect();
        let destinations = [
            "Library",
            "Discord",
            "Music",
            "Settings",
            "Captures",
            "Downloads",
        ];
        assert_eq!(
            items
                .iter()
                .take_while(|i| i.group == "Go to")
                .map(|i| i.title.as_str())
                .collect::<Vec<_>>(),
            destinations
        );
        assert!(matches!(
            items[3].target,
            PaletteTarget::Room(Room::Settings)
        ));
        let rest = &items[destinations.len()..];
        assert!(!rest.is_empty(), "empty palette should list Jump back in");
        assert!(
            rest.len() <= 5,
            "Jump back in is capped, got {}",
            rest.len()
        );
        assert!(
            rest.iter().all(|i| i.group == "Jump back in"),
            "empty palette must only show Go to and Jump back in: {groups:?}"
        );

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1440.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.update(|_, tx| tx.focus("palette-input", false));
        rt.frame(0.0);
        let (input_rect, _) = rt
            .presented("palette-input")
            .expect("palette-input presented");
        let placeholder_glyphs = rt
            .instances
            .iter()
            .filter(|i| {
                i.params[1] == rune::render::KIND_GLYPH
                    && i.rect[0] >= input_rect[0] - 1.0
                    && i.rect[0] <= input_rect[0] + input_rect[2] + 1.0
                    && i.rect[1] >= input_rect[1] - 1.0
                    && i.rect[1] <= input_rect[1] + input_rect[3] + 1.0
            })
            .count();
        assert!(
            placeholder_glyphs >= 10,
            "empty focused palette input must draw its placeholder glyphs (got {placeholder_glyphs})"
        );
    }

    #[test]
    fn opening_palette_closes_settings_before_showing_palette() {
        let mut s = AppState::with_demo_games();
        s.open_settings();
        assert!(s.settings_open);

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.presented("settings-modal").is_some());

        rt.update(|st, tx| st.open_palette(tx));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        assert!(rt.state.palette_open);
        assert!(!rt.state.settings_open);
        assert!(rt.presented("command-palette").is_some());
        assert!(rt.presented("settings-modal").is_none());
    }

    #[test]
    fn palette_add_game_runs_program_picker_instead_of_key_modal() {
        let mut s = AppState::with_demo_games();
        let mut tx = rune::Tx::default();
        s.execute_palette_target(PaletteTarget::AddGame, &mut tx);
        assert!(!s.key_modal_open, "Add a game must not open Activate a key");
        assert_eq!(s.room, Room::Library);
        assert!(s.library_all_games);
        assert!(
            s.answers
                .get("home-add-btn")
                .and_then(exo_kit::Answer::reason)
                .is_some_and(|r| r.contains("file picker"))
        );
    }

    #[test]
    fn palette_renders_still_sheet_above_void_with_zero_liquid_glass_over_black() {
        let mut s = AppState::with_demo_games();
        s.palette_open = true;
        s.palette_needs_focus = true;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1440.0, 900.0),
            rune::Env::new(true, 2.0),
        );
        rt.update(|s, tx| {
            s.palette_needs_focus = false;
            tx.focus("palette-input", false);
        });
        rt.frame(0.0);
        let rect = rt
            .presented("command-palette")
            .map(|(r, _)| r)
            .expect("command-palette presented");
        assert!(
            rect[2] > 500.0 && rect[3] > 200.0,
            "command-palette collapsed: {rect:?}"
        );
        let palette_glass: Vec<_> = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR)
            .filter(|i| {
                let b = i.rect;
                let r = [rect[0] * 2.0, rect[1] * 2.0, rect[2] * 2.0, rect[3] * 2.0];
                b[0] < r[0] + r[2] && b[0] + b[2] > r[0] && b[1] < r[1] + r[3] && b[1] + b[3] > r[1]
            })
            .collect();
        assert!(
            palette_glass.is_empty(),
            "command-palette sheet must not use backdrop blur, got {} overlapping shapes",
            palette_glass.len()
        );
        let sheet = exo_kit::smoke_still();
        let sheet_fills: Vec<[f32; 4]> = rt
            .instances
            .iter()
            .filter(|i| {
                (i.rect[0] - rect[0] * 2.0).abs() <= 4.0
                    && (i.rect[1] - rect[1] * 2.0).abs() <= 4.0
                    && (i.rect[2] - rect[2] * 2.0).abs() <= 4.0
                    && (i.rect[3] - rect[3] * 2.0).abs() <= 4.0
            })
            .map(|i| i.fill)
            .collect();
        assert!(
            sheet_fills.iter().any(|f| {
                (f[0] - sheet.r * sheet.a).abs() <= 1e-3
                    && (f[1] - sheet.g * sheet.a).abs() <= 1e-3
                    && (f[2] - sheet.b * sheet.a).abs() <= 1e-3
                    && (f[3] - sheet.a).abs() <= 1e-3
                    && f[3] >= 0.95
            }),
            "command-palette must paint its own solid quad above Void: {sheet_fills:?}"
        );
    }

    #[test]
    fn palette_dialog_a11y_and_tab_focus_enter_sync() {
        let mut s = AppState::with_demo_games();
        s.palette_open = true;
        s.palette_index = 0;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| format!("{:?}", n.role()) == "Dialog" && n.label() == Some("Search")),
            "palette must expose dialog role and Search label"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Search results")),
            "palette list must expose Search results label"
        );
        let items = rt.state.palette_results();
        let target_idx = items
            .iter()
            .position(|it| matches!(it.target, PaletteTarget::Room(Room::Discord)))
            .expect("Discord room entry in palette");
        assert_ne!(target_idx, 0);
        let target_key = format!("command-palette-{}", items[target_idx].id);
        rt.update(|_, tx| tx.focus(target_key, true));
        rt.frame(2.0 / 60.0);

        let mut handled = false;
        rt.update(|s, tx| {
            handled = handle_palette_key(
                s,
                &KeyEvent {
                    key: Key::Enter,
                    mods: rune::Mods::default(),
                },
                tx,
            );
        });
        assert!(handled);
        assert_eq!(rt.state.room, Room::Discord);
        assert!(!rt.state.palette_open);

        rt.update(|s, _| {
            s.palette_open = true;
            s.palette_query.text = "settings".into();
        });
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        rt.frame(4.0 / 60.0);
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label().is_some_and(|l| l.contains(", Settings"))),
            "palette rows with details must separate title and detail"
        );
    }

    proptest::proptest! {
        #[test]
        fn prop_shell11_palette_matches_query_utf8_and_monotone_commit_704069ce(
            query in ".*",
            title in ".*",
            keywords in proptest::collection::vec(".*", 0..6),
            extra_kw in ".*",
        ) {
            let kw_refs: Vec<&str> = keywords.iter().map(String::as_str).collect();
            let base = matches_title_and_keywords(&query, &title, &kw_refs);
            let _ = matches_query(&query, &kw_refs);
            if query.trim().is_empty() {
                proptest::prop_assert!(base, "SHELL-11 empty/whitespace query must match");
            }
            let mut more = kw_refs.clone();
            more.push(&extra_kw);
            let extended = matches_title_and_keywords(&query, &title, &more);
            if base {
                proptest::prop_assert!(extended, "SHELL-11 adding keywords turned true match into false");
            }
            let (mode, clean) = parse_palette_query(&query);
            let _ = (mode, fuzzy_score(&title, clean));
        }

        #[test]
        fn prop_v5_fuzzy_exact_match_always_beats_partial(
            word in "[A-Za-z0-9]{4,14}",
            tail in "[A-Za-z0-9]{2,8}",
        ) {
            let exact = fuzzy_score(&word, &word);
            let longer = format!("{word} {tail}");
            let partial = fuzzy_score(&longer, &word);
            proptest::prop_assert!(exact.is_some() && partial.is_some());
            proptest::prop_assert!(
                exact.unwrap() > partial.unwrap(),
                "exact {exact:?} must outrank partial {partial:?}"
            );
        }

        #[test]
        fn prop_shell11_ascii_word_prefix_matches_any_case_commit_704069ce(
            word in "[A-Za-z0-9]{2,16}",
            prefix_len in 2usize..16usize,
            upper in proptest::bool::ANY,
        ) {
            let n = prefix_len.min(word.len());
            let mut q = word[..n].to_string();
            if upper {
                q.make_ascii_uppercase();
            } else {
                q.make_ascii_lowercase();
            }
            proptest::prop_assert!(
                matches_title_and_keywords(&q, &word, &[]),
                "SHELL-11 prefix {q:?} failed to match word {word:?}"
            );
        }

        #[test]
        fn prop_s07_resolved_palette_index_clamps_to_valid_range(
            count in 0usize..24usize,
            stored in 0usize..100usize,
            focus_valid in proptest::bool::ANY,
        ) {
            let items: Vec<PaletteItem> = (0..count)
                .map(|i| PaletteItem {
                    id: format!("id-{i}"),
                    group: "Go to",
                    title: format!("Item {i}"),
                    detail: None,
                    target: PaletteTarget::Room(Room::Library),
                })
                .collect();
            let focused_key = (focus_valid && count > 0).then(|| format!("command-palette-id-{}", stored % count));
            let res = resolved_palette_index(&items, focused_key.as_deref(), stored);
            if count == 0 {
                proptest::prop_assert_eq!(res, None);
            } else {
                let idx = res.expect("non-empty items must resolve an index");
                proptest::prop_assert!(idx < count, "S-07 resolved idx={idx} >= count={count}");
                if focused_key.is_none() {
                    proptest::prop_assert_eq!(idx, stored.min(count - 1));
                }
            }
        }
    }

    #[test]
    fn s07_palette_enter_with_shrunk_list_activates_last_highlighted_item() {
        let mut s = AppState::default();
        s.palette_open = true;
        s.palette_index = 999;
        let items = s.palette_results();
        assert!(!items.is_empty());
        let expected_target = items.last().unwrap().target.clone();
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.update(|st, tx| {
            handle_palette_key(
                st,
                &KeyEvent {
                    key: Key::Enter,
                    mods: rune::Mods::default(),
                },
                tx,
            );
        });
        assert!(!rt.state.palette_open);
        match expected_target {
            PaletteTarget::Room(Room::Settings) => assert!(rt.state.settings_open),
            PaletteTarget::Room(room) => assert_eq!(rt.state.room, room),
            PaletteTarget::OpenDownloads => assert!(rt.state.downloads.open),
            PaletteTarget::OpenCaptures => assert!(rt.state.media.captures_ui.open),
            _ => {}
        }
    }

    fn open_rendered_palette(rt: &mut rune::Runtime<AppState>, query: &str) {
        rt.update(|state, tx| {
            assert!(crate::on_key(
                state,
                &KeyEvent {
                    key: Key::Command('k'),
                    mods: rune::Mods {
                        ctrl: true,
                        ..Default::default()
                    },
                },
                tx,
            ));
        });
        exo_kit::proof::settle(rt);
        assert!(rt.presented("palette-input").is_some());
        if !query.is_empty() {
            rt.key(Key::Text(query.into()).into());
            exo_kit::proof::settle(rt);
        }
    }

    fn palette_pointer_down(rt: &mut rune::Runtime<AppState>, id: &str, label: &str) -> (f32, f32) {
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some(label)),
            "the palette must show {label}"
        );
        let key = format!("command-palette-{id}");
        let (x, y) = rt
            .find(&key)
            .unwrap_or_else(|| panic!("missing {label} row"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.016);
        assert!(
            !rt.state.palette_open,
            "{label} should close on pointer down"
        );
        (x, y)
    }

    fn press_palette_row(rt: &mut rune::Runtime<AppState>, id: &str, label: &str) {
        let (x, y) = palette_pointer_down(rt, id, label);
        rt.pointer_up(x, y);
        exo_kit::proof::settle(rt);
        assert!(
            !rt.state.palette_open,
            "{label} should stay closed on release"
        );
    }

    #[tear_pbt::test(runs = 16)]
    fn rendered_palette_pin_and_unpin_track_the_selected_game() {
        use tear_pbt::prelude::*;

        property(r#gen::i32_range(2..=5), |_, presses| {
            let mut s = AppState::with_demo_games();
            s.settings.reduce_motion = true;
            let game = s.selected_game().expect("selected game");
            let (id, title) = (game.id.clone(), game.title.clone());
            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1920.0, 1080.0),
                rune::Env::new(true, 1.0),
            );
            exo_kit::proof::settle(&mut rt);
            assert!(!rt.state.is_pinned_game(&id));

            for step in 0..presses {
                let (query, action, pinned) = if step % 2 == 0 {
                    ("pin", "Pin", true)
                } else {
                    ("unpin", "Unpin", false)
                };
                open_rendered_palette(&mut rt, query);
                let (x, y) = palette_pointer_down(
                    &mut rt,
                    "pal-action-pin-selected",
                    &format!("{action} {title}"),
                );
                assert_eq!(rt.state.is_pinned_game(&id), pinned, "{action} on down");
                rt.pointer_up(x, y);
                exo_kit::proof::settle(&mut rt);
                assert!(!rt.state.palette_open);
                assert_eq!(
                    rt.state.is_pinned_game(&id),
                    pinned,
                    "{action} changed the selected game's pinned state"
                );
            }
        })
        .check();
    }

    #[test]
    fn rendered_palette_opens_captures_downloads_folder_and_music_panels() {
        use crate::media_state::{MusicPanel, MusicRoomState};

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.room = Room::Music;
        s.media.music_room_state = MusicRoomState::Running;
        s.library_all_games = true;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        exo_kit::proof::settle(&mut rt);

        assert_ne!(rt.state.room, Room::Library);
        open_rendered_palette(&mut rt, "new folder");
        press_palette_row(&mut rt, "pal-action-new-folder", "New folder");
        assert_eq!(rt.state.room, Room::Library);
        assert!(rt.state.library_all_games && rt.state.lib.grouped);
        assert!(rt.state.lib.folder_edit.is_some());
        assert!(rt.presented("folder-rename-input").is_some());

        let sound = Some(MusicPanel::Sound);
        for (prior_panel, panel, key, title) in [
            (None, MusicPanel::Sound, "music-sound", "Music sound"),
            (sound, MusicPanel::Sound, "music-sound", "Music sound"),
            (sound, MusicPanel::Queue, "music-queue", "Music queue"),
        ] {
            rt.update(|s, _| {
                s.switch_room(Room::Music);
                s.media.music_immersion = true;
                s.media.music_panel = prior_panel;
            });
            exo_kit::proof::settle(&mut rt);
            assert!(rt.presented("music-immersion-room").is_some());

            open_rendered_palette(&mut rt, title);
            press_palette_row(&mut rt, &format!("pal-{key}"), title);
            assert_eq!(rt.state.room, Room::Music);
            assert!(!rt.state.media.music_immersion);
            assert_eq!(rt.state.media.music_panel, Some(panel));
            assert!(rt.presented(key).is_some(), "{title} must be visible");
        }

        open_rendered_palette(&mut rt, "");
        assert!(rt.presented("command-palette-pal-place-captures").is_some());
        press_palette_row(&mut rt, "pal-place-downloads", "Downloads");
        assert!(rt.presented("downloads-sheet").is_some());

        open_rendered_palette(&mut rt, "");
        press_palette_row(&mut rt, "pal-place-captures", "Captures");
        assert!(rt.state.media.captures_ui.open);
        assert!(rt.presented("downloads-sheet").is_none());
    }

    #[test]
    fn palette_ranks_one_contiguous_group_per_kind_and_ends_on_whole_row() {
        let mut s = AppState::with_demo_games();
        s.palette_open = true;
        s.palette_query.text = "sett".into();
        s.palette_query.sync_invariants();

        let ranked = ranked_palette_results(&s);
        let mut seen: Vec<&'static str> = Vec::new();
        let mut prev: Option<&'static str> = None;
        for item in &ranked {
            if prev != Some(item.group) {
                assert!(
                    !seen.contains(&item.group),
                    "group '{}' appeared twice in ranked palette results: {:?}",
                    item.group,
                    ranked
                        .iter()
                        .map(|i| (i.group, &i.title))
                        .collect::<Vec<_>>()
                );
                seen.push(item.group);
                prev = Some(item.group);
            }
        }

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let list = rt
            .presented("command-palette-list")
            .expect("palette list")
            .0;
        let list_bottom = list[1] + list[3];
        for el in rt.elements() {
            if let Some(ref key) = el.key
                && key.starts_with("command-palette-")
                && key != "command-palette-list"
                && key != "command-palette-rows"
                && key != "command-palette-empty"
            {
                let top = el.rect[1];
                let bottom = el.rect[1] + el.rect[3];
                if top < list_bottom - 1.0 {
                    assert!(
                        bottom <= list_bottom + 1.5,
                        "visible palette row {key} was cut in half at list bottom ({list_bottom}): row={:?}",
                        el.rect
                    );
                }
            }
        }
    }
}
