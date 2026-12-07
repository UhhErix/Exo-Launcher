use crate::image_cache::CacheRoom;
use crate::library::all_grid_metrics;
use crate::notice::notice_tone_for_reason;
use crate::state::{AppState, HostStatus, LibrarySort, NoticeTone, Room, parse_iso_utc_ms};
use exo_rpc::{
    ActionResult, Game, GameExtras, LibraryPayload, LibraryRefreshAllReply, METHOD_ACCOUNTS_LIST,
    METHOD_ACCOUNTS_SWITCH, METHOD_GAME_EXTRAS, METHOD_GAME_INSTALL, METHOD_GAME_LAUNCH,
    METHOD_GAME_UNINSTALL, METHOD_LIBRARY_REFRESH, METHOD_LIBRARY_REFRESH_ALL, METHOD_SETTINGS_SET,
    METHOD_SHELL_PICK_PROGRAM, PickPathReply, RiotSavedAccount, StoreAccountsReply, UninstallReply,
};
use rune::{Key, KeyEvent, ScrollPos, Tx};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const CONTINUE_MAX: usize = 20;
pub const RESCAN_SECS: f64 = 30.0 * 60.0;
pub const SHINE_SWEEP_SECS: f64 = 1.9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameHold {
    Starting,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameHoldEntry {
    pub kind: GameHold,
    pub release_at: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedLibraryQuery {
    pub min_hours: Option<f64>,
    pub max_hours: Option<f64>,
    pub big: bool,
    pub small: bool,
    pub words: Vec<String>,
    pub understood: Vec<String>,
}

impl ParsedLibraryQuery {
    pub fn is_empty(&self) -> bool {
        self.min_hours.is_none()
            && self.max_hours.is_none()
            && !self.big
            && !self.small
            && self.words.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct LibraryExtraState {
    pub library_file_hover: bool,
    pub selecting: bool,
    pub picked: HashSet<String>,
    pub pick_anchor: Option<String>,
    pub riot_other_accounts: Vec<RiotSavedAccount>,
    pub accounts_loaded: bool,
    pub game_holds: HashMap<String, GameHoldEntry>,
    pub library_error: Option<String>,
    pub refresh_error: Option<String>,
    pub refresh_all_active: bool,
    pub covers_shining_until: f64,
    pub last_rescan_secs: f64,
    pub grid_focused_id: Option<String>,
    pub grid_intended_col: Option<usize>,
    pub grid_width: f32,
    pub type_find: String,
    pub type_find_at: f64,
    pub adding_portable: bool,
    pub home_extras_pending_id: Option<String>,
    pub home_extras_due_secs: f64,
    pub filter: LibraryFilter,
    pub store_filter: Option<String>,
    pub first_seen: HashMap<String, u64>,
    pub first_seen_baseline: u64,
    pub first_seen_revision: u64,
    pub shelf_scroll: RefCell<HashMap<String, Rc<Cell<ScrollPos>>>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LibraryFilter {
    #[default]
    All,
    Installed,
    Played,
    Unplayed,
}

impl LibraryFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Installed, Self::Played, Self::Unplayed];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Installed => "Installed",
            Self::Played => "Played",
            Self::Unplayed => "Unplayed",
        }
    }

    pub fn matches(self, game: &Game) -> bool {
        match self {
            Self::All => true,
            Self::Installed => game.installed,
            Self::Played => game.playtime_minutes > 0,
            Self::Unplayed => game.playtime_minutes == 0,
        }
    }

    pub fn active(self) -> bool {
        self != Self::All
    }
}

impl Default for LibraryExtraState {
    fn default() -> Self {
        Self {
            library_file_hover: false,
            selecting: false,
            picked: HashSet::new(),
            pick_anchor: None,
            riot_other_accounts: Vec::new(),
            accounts_loaded: false,
            game_holds: HashMap::new(),
            library_error: None,
            refresh_error: None,
            refresh_all_active: false,
            covers_shining_until: 0.0,
            last_rescan_secs: 0.0,
            grid_focused_id: None,
            grid_intended_col: None,
            grid_width: 0.0,
            type_find: String::new(),
            type_find_at: 0.0,
            adding_portable: false,
            home_extras_pending_id: None,
            home_extras_due_secs: 0.0,
            filter: LibraryFilter::All,
            store_filter: None,
            first_seen: HashMap::new(),
            first_seen_baseline: 0,
            first_seen_revision: u64::MAX,
            shelf_scroll: RefCell::new(HashMap::new()),
        }
    }
}

pub fn register_library_wp2_events(_state: &mut AppState) {}

pub fn press_outcome(held: Option<GameHold>, title: &str) -> Result<(), String> {
    match held {
        None => Ok(()),
        Some(GameHold::Starting) => Err(format!("{title} is already starting.")),
    }
}

pub fn is_installing_game(game: &Game, transfer_id: Option<&str>) -> bool {
    let Some(tid) = transfer_id else {
        return false;
    };
    game.id.eq_ignore_ascii_case(tid)
        || game.variants.iter().any(|v| v.id.eq_ignore_ascii_case(tid))
}

#[allow(dead_code)]
fn cmp_title_ascii(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

#[allow(dead_code)]
pub fn sort_games_list(games: &mut [Game], sort: LibrarySort, recent: &[String]) {
    let recent_rank = |id: &str| -> usize {
        recent
            .iter()
            .position(|r| r.eq_ignore_ascii_case(id))
            .unwrap_or(9999)
    };
    games.sort_by(|a, b| match sort {
        LibrarySort::LastLaunched => {
            let pa = a
                .last_played_utc
                .as_deref()
                .and_then(parse_iso_utc_ms)
                .unwrap_or(0);
            let pb = b
                .last_played_utc
                .as_deref()
                .and_then(parse_iso_utc_ms)
                .unwrap_or(0);
            pb.cmp(&pa)
                .then_with(|| recent_rank(&a.id).cmp(&recent_rank(&b.id)))
                .then_with(|| cmp_title_ascii(&a.title, &b.title))
        }
        LibrarySort::Installed => b
            .installed
            .cmp(&a.installed)
            .then_with(|| cmp_title_ascii(&a.title, &b.title)),
        LibrarySort::Playtime => b
            .playtime_minutes
            .cmp(&a.playtime_minutes)
            .then_with(|| cmp_title_ascii(&a.title, &b.title)),
        LibrarySort::Title => cmp_title_ascii(&a.title, &b.title),
        LibrarySort::Size => b
            .size_bytes
            .unwrap_or(0)
            .cmp(&a.size_bytes.unwrap_or(0))
            .then_with(|| cmp_title_ascii(&a.title, &b.title)),
        LibrarySort::Store => a
            .store
            .to_lowercase()
            .cmp(&b.store.to_lowercase())
            .then_with(|| cmp_title_ascii(&a.title, &b.title)),
    });
}

#[allow(dead_code)]
pub fn continue_order(games: &[Game], transfer_id: Option<&str>, recent: &[String]) -> Vec<Game> {
    let played = |g: &Game| -> i64 {
        g.last_played_utc
            .as_deref()
            .and_then(parse_iso_utc_ms)
            .unwrap_or(0)
    };
    let recent_rank = |id: &str| -> usize {
        recent
            .iter()
            .position(|r| r.eq_ignore_ascii_case(id))
            .unwrap_or(usize::MAX)
    };
    let rank = |g: &Game| -> u8 {
        if g.is_running {
            0
        } else if is_installing_game(g, transfer_id) {
            1
        } else if g.installed && (played(g) > 0 || recent_rank(&g.id) != usize::MAX) {
            2
        } else if g.installed {
            3
        } else {
            4
        }
    };
    let mut out = games.to_vec();
    out.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| played(b).cmp(&played(a)))
            .then_with(|| recent_rank(&a.id).cmp(&recent_rank(&b.id)))
            .then_with(|| b.playtime_minutes.cmp(&a.playtime_minutes))
            .then_with(|| cmp_title_ascii(&a.title, &b.title))
    });
    out.truncate(CONTINUE_MAX);
    out
}

pub fn parse_library_query(raw: &str) -> ParsedLibraryQuery {
    let mut out = ParsedLibraryQuery::default();
    let cleaned: String = raw
        .to_lowercase()
        .chars()
        .map(|c| {
            if c == '\'' || c == '\u{2019}' {
                '\0'
            } else if c.is_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                ' '
            }
        })
        .filter(|&c| c != '\0')
        .collect();
    let normalized = cleaned
        .replace('-', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if normalized.is_empty() {
        return out;
    }

    let rest = format!(" {normalized} ");

    let tokens: Vec<String> = rest.split_whitespace().map(str::to_string).collect();
    let mut i = 0;
    while i < tokens.len() {
        let w = tokens[i].as_str();
        if (w == "over" || w == "under" || w == "more" || w == "less") && i + 1 < tokens.len() {
            let mut num_idx = i + 1;
            if (tokens[num_idx] == "than") && num_idx + 1 < tokens.len() {
                num_idx += 1;
            }
            if let Ok(val) = tokens[num_idx].parse::<f64>()
                && num_idx + 1 < tokens.len()
                && matches!(
                    tokens[num_idx + 1].as_str(),
                    "h" | "hr" | "hrs" | "hour" | "hours"
                )
            {
                if w == "over" || w == "more" {
                    out.min_hours = Some(val);
                    out.understood.push(format!("Over {val} hr"));
                } else {
                    out.max_hours = Some(val);
                    out.understood.push(format!("Under {val} hr"));
                }
                i = num_idx + 2;
                continue;
            }
        }
        if matches!(w, "big" | "large" | "huge") {
            out.big = true;
            if !out.understood.iter().any(|u| u == "Big") {
                out.understood.push("Big".into());
            }
            i += 1;
            continue;
        }
        if matches!(w, "small" | "tiny" | "light") {
            out.small = true;
            if !out.understood.iter().any(|u| u == "Small") {
                out.understood.push("Small".into());
            }
            i += 1;
            continue;
        }

        if is_filler_word(w) {
            i += 1;
            continue;
        }

        out.words.push(tokens[i].clone());
        i += 1;
    }

    out
}

fn is_filler_word(word: &str) -> bool {
    matches!(
        word,
        "a" | "an"
            | "the"
            | "my"
            | "me"
            | "i"
            | "im"
            | "ive"
            | "id"
            | "show"
            | "find"
            | "list"
            | "all"
            | "any"
            | "some"
            | "games"
            | "game"
            | "that"
            | "which"
            | "what"
            | "with"
            | "and"
            | "or"
            | "are"
            | "is"
            | "on"
            | "in"
            | "from"
            | "of"
            | "to"
            | "for"
            | "yet"
            | "still"
            | "havent"
            | "have"
            | "got"
            | "own"
            | "owned"
            | "library"
            | "please"
            | "by"
            | "whats"
            | "thats"
            | "can"
            | "play"
            | "titles"
            | "stuff"
    )
}

pub fn matches_parsed_query(game: &Game, parsed: &ParsedLibraryQuery) -> bool {
    let hours = game.playtime_minutes as f64 / 60.0;
    if let Some(min_h) = parsed.min_hours
        && hours < min_h
    {
        return false;
    }
    if let Some(max_h) = parsed.max_hours
        && hours > max_h
    {
        return false;
    }
    const BIG_BYTES: u64 = 50 * 1024 * 1024 * 1024;
    const SMALL_BYTES: u64 = 10 * 1024 * 1024 * 1024;
    if parsed.big && game.size_bytes.unwrap_or(0) < BIG_BYTES {
        return false;
    }
    if parsed.small {
        let size = game.size_bytes.unwrap_or(0);
        if size == 0 || size > SMALL_BYTES {
            return false;
        }
    }
    if !parsed.words.is_empty() {
        let hay = game.title.to_lowercase();
        for w in &parsed.words {
            if !hay.contains(w.as_str()) {
                return false;
            }
        }
    }
    true
}

pub fn next_by_initial(tiles: &[Game], from: Option<usize>, ch: char) -> Option<usize> {
    if tiles.is_empty() {
        return None;
    }
    let want: String = ch.to_lowercase().collect();
    let base = from.map(|i| i as isize).unwrap_or(-1);
    let len = tiles.len() as isize;
    for step in 1..=len {
        let idx = (base + step).rem_euclid(len) as usize;
        if tiles[idx].title.trim().to_lowercase().starts_with(&want) {
            return Some(idx);
        }
    }
    None
}

pub const TYPE_FIND_SECS: f64 = 1.0;

pub fn type_find_query(prev: &str, last_at: f64, now: f64, ch: char) -> String {
    let mut query = if now - last_at <= TYPE_FIND_SECS {
        prev.to_string()
    } else {
        String::new()
    };
    query.extend(ch.to_lowercase());
    query
}

pub fn next_by_prefix(tiles: &[Game], from: Option<usize>, query: &str) -> Option<usize> {
    let mut chars = query.chars();
    let first = chars.next()?;
    if chars.all(|c| c == first) {
        return next_by_initial(tiles, from, first);
    }
    let len = tiles.len();
    let start = from.unwrap_or(0);
    (0..len)
        .map(|step| (start + step) % len)
        .find(|&idx| tiles[idx].title.trim().to_lowercase().starts_with(query))
}

pub fn move_grid_focus_index(
    current: usize,
    item_count: usize,
    cols: usize,
    page_rows: usize,
    key: &Key,
    ctrl: bool,
    intended_col: Option<usize>,
) -> Option<(usize, Option<usize>)> {
    if item_count == 0 || cols == 0 {
        return None;
    }
    let cur = current.min(item_count - 1);
    let col = intended_col.unwrap_or(cur % cols).min(cols - 1);
    let row = cur / cols;
    let max_idx = item_count - 1;
    let next = match key {
        Key::Left => cur.saturating_sub(1),
        Key::Right => (cur + 1).min(max_idx),
        Key::Up => {
            if row == 0 {
                cur
            } else {
                ((row - 1) * cols + col).min(max_idx)
            }
        }
        Key::Down => {
            let candidate = (row + 1) * cols + col;
            if (row + 1) * cols > max_idx {
                cur
            } else {
                candidate.min(max_idx)
            }
        }
        Key::Home => {
            if ctrl {
                0
            } else {
                row * cols
            }
        }
        Key::End => {
            if ctrl {
                max_idx
            } else {
                ((row + 1) * cols - 1).min(max_idx)
            }
        }
        Key::PageUp => {
            let target_row = row.saturating_sub(page_rows.max(1));
            (target_row * cols + col).min(max_idx)
        }
        Key::PageDown => {
            let max_row = max_idx / cols;
            let target_row = (row + page_rows.max(1)).min(max_row);
            (target_row * cols + col).min(max_idx)
        }
        _ => return None,
    };
    let next_intended = match key {
        Key::Up | Key::Down | Key::PageUp | Key::PageDown => Some(col),
        _ => Some(next % cols),
    };
    Some((next, next_intended))
}

pub fn format_bytes_short(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= GB {
        let gb = bytes as f64 / GB;
        if gb >= 100.0 {
            format!("{gb:.0} GB")
        } else {
            format!("{gb:.1} GB")
        }
    } else if bytes as f64 >= MB {
        format!("{:.0} MB", bytes as f64 / MB)
    } else if bytes > 0 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        String::new()
    }
}

impl AppState {
    pub fn home_deck_games(&self) -> Vec<Game> {
        let snap = self.library_snapshot();
        snap.home_deck_indices
            .iter()
            .map(|&i| self.games[i].clone())
            .collect()
    }

    pub fn all_games_view_model(
        &self,
    ) -> (
        String,
        Vec<Game>,
        Option<String>,
        usize,
        Option<usize>,
        ParsedLibraryQuery,
    ) {
        let snap = self.library_snapshot();
        let tiles = snap
            .view_tiles
            .iter()
            .map(|&i| self.games[i].clone())
            .collect();
        (
            snap.view_heading.to_string(),
            tiles,
            snap.view_note.map(str::to_string),
            snap.library_indices.len(),
            snap.view_found_count,
            snap.parsed_query.clone(),
        )
    }
    pub fn is_game_held(&self, game_id: &str) -> Option<GameHold> {
        self.lib.game_holds.get(game_id).map(|h| h.kind)
    }

    pub fn covers_are_shining(&self) -> bool {
        self.lib.refresh_all_active || self.lib.covers_shining_until > self.clock_secs_now()
    }

    pub fn save_hidden_games(&mut self, next: Vec<String>) {
        self.settings.hidden_games = next.clone();
        self.bump_library_revision();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, exo_rpc::LauncherSettings>(
                METHOD_SETTINGS_SET,
                &json!({ "hiddenGames": next }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(set) => {
                            s.settings = set;
                            s.bump_library_revision();
                        }
                        Err(_) => {
                            s.push_notice(
                                "Could not save hidden games. Try again.",
                                NoticeTone::Bad,
                            );
                        }
                    });
                },
            );
        }
    }

    pub fn set_library_sort(&mut self, sort: LibrarySort) {
        self.sort = sort;
        self.settings.sort_mode = Some(sort.id().to_string());
        self.bump_library_revision();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let mode = sort.id().to_string();
            rpc.call::<_, exo_rpc::LauncherSettings>(
                METHOD_SETTINGS_SET,
                &json!({ "sortMode": mode }),
                move |res| {
                    if let Ok(set) = res {
                        handle.update(move |s, _| {
                            s.settings = set;
                            s.bump_library_revision();
                        });
                    }
                },
            );
        }
    }

    pub fn enter_select_mode(&mut self) {
        self.library_more_open = false;
        self.library_add_open = false;
        self.context_menu = None;
        self.library_all_games = true;
        self.lib.selecting = true;
        self.lib.picked.clear();
        self.lib.pick_anchor = None;
    }

    pub fn close_all_games(&mut self) {
        self.library_all_games = false;
        self.library_show_hidden = false;
        self.library_more_open = false;
        self.library_add_open = false;
        self.exit_select_mode();
        self.library_search.text.clear();
        self.library_search.sync_invariants();
        self.lib.type_find.clear();
        self.lib.type_find_at = 0.0;
        self.lib.grid_focused_id = None;
        self.lib.store_filter = None;
        self.lib.filter = LibraryFilter::All;
    }

    pub fn exit_select_mode(&mut self) {
        self.lib.selecting = false;
        self.lib.picked.clear();
        self.lib.pick_anchor = None;
        self.disarm_confirm();
    }

    pub fn toggle_pick_game(&mut self, game_id: &str, range: bool) {
        let (_, tiles, _, _, _, _) = self.all_games_view_model();
        let pickable: Vec<String> = tiles.into_iter().map(|g| g.id).collect();
        let Some(to) = pickable.iter().position(|id| id == game_id) else {
            return;
        };
        let from = if range {
            self.lib
                .pick_anchor
                .as_deref()
                .and_then(|a| pickable.iter().position(|id| id == a))
        } else {
            None
        };
        if from.is_none() {
            self.lib.pick_anchor = Some(game_id.to_string());
        }
        if let Some(start) = from {
            let (lo, hi) = if start <= to {
                (start, to)
            } else {
                (to, start)
            };
            for id in &pickable[lo..=hi] {
                self.lib.picked.insert(id.clone());
            }
        } else if !self.lib.picked.remove(game_id) {
            self.lib.picked.insert(game_id.to_string());
        }
    }

    pub fn pick_all_visible(&mut self) {
        let (_, tiles, _, _, _, _) = self.all_games_view_model();
        self.lib.picked = tiles.into_iter().map(|g| g.id).collect();
    }

    pub fn picked_visible_games(&self) -> (Vec<Game>, usize) {
        let (_, tiles, _, _, _, _) = self.all_games_view_model();
        let total = tiles.len();
        let out = tiles
            .into_iter()
            .filter(|g| self.lib.picked.contains(&g.id))
            .collect();
        (out, total)
    }

    pub fn bulk_hide_picked(&mut self) {
        let (picked_games, _) = self.picked_visible_games();
        if picked_games.is_empty() {
            return;
        }
        let ids: HashSet<String> = picked_games.iter().map(|g| g.id.clone()).collect();
        let next = if self.library_show_hidden {
            self.settings
                .hidden_games
                .iter()
                .filter(|id| !ids.contains(*id))
                .cloned()
                .collect()
        } else {
            let mut list = self.settings.hidden_games.clone();
            for id in ids {
                if !list.iter().any(|existing| existing == &id) {
                    list.push(id);
                }
            }
            list
        };
        let count = picked_games.len();
        let noun = if count == 1 { "game" } else { "games" };
        let label = if self.library_show_hidden {
            format!("{count} {noun} shown in Library")
        } else {
            format!("{count} {noun} hidden")
        };
        self.exit_select_mode();
        self.save_hidden_games(next);
        self.push_notice(label, NoticeTone::Neutral);
    }

    pub fn bulk_uninstall_picked(&mut self) {
        let (picked_games, _) = self.picked_visible_games();
        if picked_games.is_empty() {
            return;
        }
        let all_local = picked_games.iter().all(|g| g.store == "local");
        let (doing, done) = if all_local {
            ("Removing", "Removed.")
        } else {
            ("Uninstalling", "Uninstalled.")
        };
        let msg = if picked_games.len() == 1 {
            format!("{doing} {}…", picked_games[0].title)
        } else {
            format!("{doing} {} games…", picked_games.len())
        };
        self.push_notice(msg, NoticeTone::Neutral);
        let ids: Vec<(String, String, bool)> = picked_games
            .into_iter()
            .map(|g| (g.id, g.title, g.store == "local"))
            .collect();
        self.exit_select_mode();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let done_word = done.to_string();
            std::thread::spawn(move || {
                let mut failed: Option<String> = None;
                let mut handoff = false;
                let mut queued = false;
                for (id, title, is_local) in ids {
                    let verb = if is_local { "remove" } else { "uninstall" };
                    match rpc.call_blocking::<_, UninstallReply>(
                        METHOD_GAME_UNINSTALL,
                        &json!({ "id": id }),
                        Duration::from_secs(120),
                    ) {
                        Ok(r) => {
                            if !r.ok && failed.is_none() {
                                failed = Some(
                                    r.message.filter(|m| !m.trim().is_empty()).unwrap_or_else(
                                        || format!("Exo couldn’t {verb} {title}. Try again."),
                                    ),
                                );
                            }
                            handoff |= r.handoff_only;
                            queued |= r.queued;
                        }
                        Err(_) if failed.is_none() => {
                            failed = Some(format!("Exo couldn’t {verb} {title}. Try again."));
                        }
                        Err(_) => {}
                    }
                }
                handle.update(move |s, _| {
                    if let Some(err) = failed {
                        s.push_notice(err, NoticeTone::Bad);
                    } else if handoff {
                        s.push_notice("Finish uninstalling in the store app.", NoticeTone::Neutral);
                    } else if queued {
                        s.push_notice("Uninstall queued.", NoticeTone::Neutral);
                    } else {
                        s.push_notice(done_word, NoticeTone::Good);
                    }
                    s.refresh_library();
                });
            });
        }
    }

    pub fn warm_library_on_startup(&mut self) {
        self.load_riot_accounts();
        self.warm_home_deck_extras();
    }

    pub fn on_library_room_enter(&mut self) {
        self.note_library_first_seen();
        self.warm_home_deck_extras();
    }

    pub fn schedule_home_deck_extras(&mut self, id: String) {
        self.lib.home_extras_pending_id = Some(id);
        self.lib.home_extras_due_secs = self.clock_secs_now() + 0.24;
    }

    pub fn warm_home_deck_extras(&mut self) {
        if self.room != Room::Library || self.library_all_games || self.open_game_id.is_some() {
            return;
        }
        let deck = self.home_deck_games();
        let focused = self
            .selected_game_id
            .as_deref()
            .and_then(|id| deck.iter().find(|g| g.id == id))
            .or_else(|| deck.first())
            .map(|g| g.id.clone());
        if let Some(id) = focused {
            self.fetch_home_deck_extras(&id);
        }
    }

    fn fetch_home_deck_extras(&mut self, id: &str) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            rpc.call::<_, GameExtras>(METHOD_GAME_EXTRAS, &json!({ "id": gid }), move |res| {
                if let Ok(extras) = res {
                    handle.update(move |s, _| {
                        if s.open_game_id.as_deref() == Some(gid.as_str()) {
                            s.game_extras = Some(extras);
                        }
                    });
                }
            });
        }
        #[cfg(not(windows))]
        let _ = id;
    }

    pub fn load_riot_accounts(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, StoreAccountsReply>(METHOD_ACCOUNTS_LIST, &json!({}), move |res| {
                if let Ok(reply) = res {
                    let others: Vec<RiotSavedAccount> = reply
                        .riot
                        .map(|r| {
                            r.accounts
                                .into_iter()
                                .filter(|a| a.saved && !a.current)
                                .collect()
                        })
                        .unwrap_or_default();
                    handle.update(move |s, _| {
                        s.lib.riot_other_accounts = others;
                        s.lib.accounts_loaded = true;
                    });
                }
            });
        }
    }

    pub fn play_game_as_riot_account(
        &mut self,
        game_id: &str,
        account_key: &str,
        account_name: &str,
    ) {
        self.push_notice(
            format!("Signing in as {account_name}…"),
            NoticeTone::Neutral,
        );
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = game_id.to_string();
            let key = account_key.to_string();
            rpc.call::<_, ActionResult>(
                METHOD_ACCOUNTS_SWITCH,
                &json!({ "store": "riot", "key": key }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(reply) if reply.ok => {
                            s.launch_game_held(&gid);
                        }
                        Ok(reply) => {
                            s.push_notice(
                                reply
                                    .message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| {
                                        "Exo couldn’t switch the Riot account. Try again.".into()
                                    }),
                                NoticeTone::Bad,
                            );
                        }
                        Err(_) => {
                            s.push_notice(
                                "Exo couldn’t switch the Riot account. Try again.",
                                NoticeTone::Bad,
                            );
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (game_id, account_key);
    }

    pub fn add_portable_program(&mut self) {
        self.library_add_open = false;
        if self.lib.adding_portable {
            return;
        }
        self.lib.adding_portable = true;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, PickPathReply>(METHOD_SHELL_PICK_PROGRAM, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.lib.adding_portable = false;
                    match res {
                        Ok(pick) if pick.cancelled => {}
                        Ok(pick) if pick.ok => {
                            if let Some(path) = pick.path.filter(|p| !p.trim().is_empty()) {
                                s.add_portable_path(&path);
                            }
                        }
                        Ok(pick) => {
                            s.push_notice(
                                pick.message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| {
                                        "The file picker didn’t open. Try again.".into()
                                    }),
                                NoticeTone::Bad,
                            );
                        }
                        Err(_) => {
                            s.push_notice(
                                "The file picker didn’t open. Try again.",
                                NoticeTone::Bad,
                            );
                        }
                    }
                });
            });
            return;
        }
        self.lib.adding_portable = false;
        self.push_notice("The file picker didn’t open. Try again.", NoticeTone::Bad);
    }

    pub fn add_portable_path(&mut self, path: &str) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let p = path.to_string();
            rpc.call::<_, ActionResult>(
                METHOD_GAME_INSTALL,
                &json!({ "id": "local:add", "path": p }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(r) if r.ok => {
                            s.push_notice(
                                r.message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| "Game added.".into()),
                                NoticeTone::Good,
                            );
                            s.refresh_library();
                        }
                        Ok(r) => {
                            s.push_notice(
                                r.message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| "Could not add the game. Try again.".into()),
                                NoticeTone::Bad,
                            );
                        }
                        Err(_) => {
                            s.push_notice("Could not add the game. Try again.", NoticeTone::Bad);
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = path;
    }

    pub fn refresh_library_all(&mut self) {
        if self.lib.refresh_all_active {
            return;
        }
        self.lib.refresh_all_active = true;
        self.lib.refresh_error = None;
        self.lib.covers_shining_until = self.clock_secs_now() + SHINE_SWEEP_SECS;
        self.refreshing = true;

        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let rpc_ref = rpc.clone();
            let handle_ref = handle.clone();
            rpc.call::<_, LibraryPayload>(
                METHOD_LIBRARY_REFRESH,
                &json!({ "force": true }),
                move |res| {
                    handle_ref.update(move |s, _| match res {
                        Ok(lib) => {
                            s.lib.library_error = None;
                            s.apply_library(lib);
                        }
                        Err(err) => {
                            s.lib.refresh_error = Some(err.to_string());
                            s.refreshing = false;
                        }
                    });
                },
            );
            rpc_ref.call::<_, LibraryRefreshAllReply>(
                METHOD_LIBRARY_REFRESH_ALL,
                &json!({}),
                move |res| {
                    handle.update(move |s, _| {
                        s.lib.refresh_all_active = false;
                        match res {
                            Ok(reply) if reply.ok => {
                                s.lib.refresh_error = None;
                                s.images.borrow_mut().evict_room(CacheRoom::Library);
                                s.refresh_library();
                            }
                            Ok(_) => {
                                s.lib.refresh_error = Some("Unable to refresh the library.".into());
                                s.refreshing = false;
                            }
                            Err(err) => {
                                s.lib.refresh_error = Some(err.to_string());
                                s.refreshing = false;
                            }
                        }
                    });
                },
            );
            return;
        }
        self.lib.refresh_all_active = false;
        self.refreshing = false;
    }

    pub fn launch_game_held(&mut self, id: &str) {
        let title = self
            .games
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.title.clone())
            .unwrap_or_else(|| id.to_string());
        if let Err(say) = press_outcome(self.is_game_held(id), &title) {
            self.push_notice(say, NoticeTone::Neutral);
            return;
        }
        self.lib.game_holds.insert(
            id.to_string(),
            GameHoldEntry {
                kind: GameHold::Starting,
                release_at: None,
            },
        );
        self.notice = Some(format!("Starting {title}…"));
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = id.to_string();
            rpc.call::<_, ActionResult>(METHOD_GAME_LAUNCH, &json!({ "id": gid }), move |res| {
                handle.update(move |s, _| match res {
                    Ok(r) if r.ok => {
                        if let Some(msg) = r.message.filter(|m| !m.trim().is_empty()) {
                            s.notice = Some(msg);
                        }
                        let release_at = s.clock_secs_now() + 1.5;
                        s.lib.game_holds.insert(
                            gid,
                            GameHoldEntry {
                                kind: GameHold::Starting,
                                release_at: Some(release_at),
                            },
                        );
                    }
                    Ok(r) => {
                        s.lib.game_holds.remove(&gid);
                        let msg = r
                            .message
                            .filter(|m| !m.trim().is_empty())
                            .unwrap_or_else(|| "Could not start the game. Try again.".into());
                        let tone = notice_tone_for_reason(r.reason.as_deref(), NoticeTone::Bad);
                        s.push_notice(msg, tone);
                    }
                    Err(e) => {
                        eprintln!("game.launch failed: {e}");
                        s.lib.game_holds.remove(&gid);
                        s.push_notice("Could not start the game. Try again.", NoticeTone::Bad);
                    }
                });
            });
            return;
        }
        let release_at = self.clock_secs_now() + 1.5;
        self.lib.game_holds.insert(
            id.to_string(),
            GameHoldEntry {
                kind: GameHold::Starting,
                release_at: Some(release_at),
            },
        );
    }

    #[cfg(test)]
    pub fn tick_library(&mut self, now: f64) -> bool {
        self.tick_library_with_tx(now, None)
    }

    pub fn tick_library_with_tx(&mut self, now: f64, tx: Option<&mut rune::Tx>) -> bool {
        self.note_library_first_seen();
        let mut changed = false;
        let mut next_wake: Option<f64> = None;
        let mut schedule = |due: f64| {
            if due > now && next_wake.is_none_or(|cur| due < cur) {
                next_wake = Some(due);
            }
        };
        let expired: Vec<String> = self
            .lib
            .game_holds
            .iter()
            .filter_map(|(id, entry)| {
                let deadline = entry.release_at?;
                if now >= deadline {
                    Some(id.clone())
                } else {
                    schedule(deadline);
                    None
                }
            })
            .collect();
        for id in expired {
            self.lib.game_holds.remove(&id);
            changed = true;
        }
        if self.lib.covers_shining_until > 0.0 {
            if now >= self.lib.covers_shining_until {
                self.lib.covers_shining_until = 0.0;
                changed = true;
            } else {
                schedule(self.lib.covers_shining_until);
            }
        }
        if self.lib.home_extras_due_secs > 0.0 {
            if now >= self.lib.home_extras_due_secs
                && let Some(id) = self.lib.home_extras_pending_id.take()
            {
                self.lib.home_extras_due_secs = 0.0;
                self.fetch_home_deck_extras(&id);
                changed = true;
            } else if self.lib.home_extras_pending_id.is_some() {
                schedule(self.lib.home_extras_due_secs);
            }
        }
        if self.status == HostStatus::Connected && !self.refreshing && !self.any_game_running {
            if self.lib.last_rescan_secs == 0.0 {
                self.lib.last_rescan_secs = now;
                schedule(now + RESCAN_SECS);
            } else if now - self.lib.last_rescan_secs >= RESCAN_SECS {
                self.lib.last_rescan_secs = now;
                self.refresh_library();
                schedule(now + RESCAN_SECS);
                changed = true;
            } else {
                schedule(self.lib.last_rescan_secs + RESCAN_SECS);
            }
        }
        if let (Some(due), Some(t)) = (next_wake, tx) {
            t.wake_at(due);
        }
        changed
    }

    pub fn open_store_settings_from_empty(&mut self) {
        self.pc.settings_section = crate::settings_state::SettingsSection::Library;
        self.switch_room(Room::Settings);
    }

    pub fn retry_library_load(&mut self) {
        self.lib.library_error = None;
        self.lib.refresh_error = None;
        self.refresh_library();
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl AppState {
    pub fn shelf_scroll(&self, key: &str) -> Rc<Cell<ScrollPos>> {
        if let Some(cell) = self.lib.shelf_scroll.borrow().get(key) {
            return Rc::clone(cell);
        }
        let cell = Rc::new(Cell::new(ScrollPos::default()));
        self.lib
            .shelf_scroll
            .borrow_mut()
            .insert(key.to_string(), Rc::clone(&cell));
        cell
    }

    pub fn shelf_can_page(&self, key: &str) -> (bool, bool) {
        let pos = self.shelf_scroll(key).get();
        let can_prev = pos.offset[0] > 2.0;
        let can_next = pos.max[0] > 2.0 && pos.offset[0] + 2.0 < pos.max[0];
        (can_prev, can_next)
    }

    pub fn page_shelf(&mut self, key: &str, dir: f32, tx: &mut Tx) {
        let cell = self.shelf_scroll(key);
        let pos = cell.get();
        let viewport = pos.viewport[0].max(320.0);
        let step = (viewport * 0.82).max(320.0);
        let target = (pos.offset[0] + dir * step).clamp(0.0, pos.max[0].max(0.0));
        let track = format!("{key}-track");
        if self.effective_reduce_motion() {
            tx.scroll_to_instant(track, target, 0.0);
        } else {
            tx.scroll_to_with(track, target, 0.0, rune::Spring::new(0.18, 0.0));
        }
    }

    pub fn set_library_filter(&mut self, filter: LibraryFilter) {
        if self.lib.filter != filter {
            self.lib.filter = filter;
            self.lib.grid_focused_id = None;
            self.bump_library_revision();
        }
    }

    pub fn set_store_filter(&mut self, store: Option<String>) {
        if self.lib.store_filter != store {
            self.lib.store_filter = store;
            self.lib.grid_focused_id = None;
            self.bump_library_revision();
        }
    }

    pub fn note_library_first_seen(&mut self) {
        if self.lib.first_seen_revision == self.library_revision {
            return;
        }
        self.lib.first_seen_revision = self.library_revision;
        let now = unix_seconds();
        if self.lib.first_seen_baseline == 0 {
            self.lib.first_seen_baseline = now;
        }
        self.lib
            .first_seen
            .retain(|id, _| self.games.iter().any(|g| &g.id == id));
        for game in &self.games {
            self.lib
                .first_seen
                .entry(game.id.clone())
                .or_insert(now);
        }
    }

    pub fn recently_added_ids(&self) -> Vec<String> {
        let mut added: Vec<(&String, &u64)> = self
            .lib
            .first_seen
            .iter()
            .filter(|(_, at)| **at > self.lib.first_seen_baseline)
            .collect();
        added.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        added.into_iter().map(|(id, _)| id.clone()).collect()
    }
}

pub fn handle_library_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.room != Room::Library || s.open_game_id.is_some() {
        return false;
    }

    let modal_blocked = s.context_menu.is_some()
        || s.open_dropdown.is_some()
        || s.library_more_open
        || s.library_add_open
        || s.key_modal_open
        || s.palette_open;
    if modal_blocked {
        return false;
    }

    if ev.is_command('f') && !ev.mods.shift && !ev.mods.alt {
        if !s.library_all_games && !s.library_show_hidden {
            s.library_search_open = true;
            tx.focus("library-search-input", false);
        } else {
            s.library_show_hidden = false;
            s.library_all_games = true;
            tx.focus("all-games-search-input", false);
        }
        return true;
    }

    if s.lib.selecting {
        if ev.key == Key::Escape {
            if !s.disarm_confirm() {
                s.exit_select_mode();
            }
            return true;
        }
        if ev.is_command('a') && !ev.mods.shift && !ev.mods.alt {
            s.pick_all_visible();
            return true;
        }
    }

    if !s.library_all_games && !s.library_show_hidden {
        if ev.key == Key::Escape && (s.library_search_open || !s.library_search.text.is_empty()) {
            if !s.library_search.text.is_empty() {
                s.library_search.text.clear();
                s.library_search.sync_invariants();
                tx.focus("library-search-input", false);
            } else {
                s.library_search_open = false;
            }
            return true;
        }
        if matches!(ev.key, Key::Left | Key::Right) && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt
        {
            let deck = s.home_deck_games();
            if deck.len() >= 2 {
                let cur = s
                    .selected_game_id
                    .as_deref()
                    .and_then(|id| deck.iter().position(|g| g.id == id))
                    .unwrap_or(0);
                let delta: isize = if ev.key == Key::Right { 1 } else { -1 };
                let next_idx = (cur as isize + delta).rem_euclid(deck.len() as isize) as usize;
                let next_id = deck[next_idx].id.clone();
                s.selected_game_id = Some(next_id.clone());
                s.schedule_home_deck_extras(next_id.clone());
                tx.scroll_into_view(format!("tile-{next_id}"));
                return true;
            }
        }
        return false;
    }

    if ev.key == Key::Escape && !s.library_search.text.is_empty() {
        s.library_search.text.clear();
        s.library_search.sync_invariants();
        tx.focus("all-games-search-input", false);
        return true;
    }

    let (_, tiles, _, _, _, _) = s.all_games_view_model();
    if tiles.is_empty() {
        return false;
    }

    if !ev.mods.ctrl
        && !ev.mods.cmd
        && !ev.mods.alt
        && let Key::Text(ref t) = ev.key
        && t.chars().count() == 1
        && let Some(ch) = t.chars().next()
        && ch.is_alphanumeric()
    {
        let from = s
            .lib
            .grid_focused_id
            .as_deref()
            .and_then(|id| tiles.iter().position(|g| g.id == id));
        let now = tx.clock();
        let query = type_find_query(&s.lib.type_find, s.lib.type_find_at, now, ch);
        s.lib.type_find_at = now;
        s.lib.type_find = query.clone();
        if let Some(next_idx) = next_by_prefix(&tiles, from, &query) {
            let (grid_cols, _, _) = all_grid_metrics(s.lib.grid_width);
            let key_id = tiles[next_idx].id.clone();
            s.lib.grid_focused_id = Some(key_id.clone());
            s.lib.grid_intended_col = Some(next_idx % grid_cols);
            let dom_key = format!("tile-{key_id}");
            tx.scroll_into_view(dom_key.clone());
            tx.focus(dom_key, true);
            return true;
        }
        return false;
    }

    if matches!(
        ev.key,
        Key::Left
            | Key::Right
            | Key::Up
            | Key::Down
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
    ) && !ev.mods.alt
    {
        let (grid_cols, _, _) = all_grid_metrics(s.lib.grid_width);
        let cur = tx
            .focused()
            .and_then(|k| k.strip_prefix("tile-"))
            .or(s.lib.grid_focused_id.as_deref())
            .and_then(|id| tiles.iter().position(|g| g.id == id))
            .unwrap_or(0);
        if let Some((next_idx, intended)) = move_grid_focus_index(
            cur,
            tiles.len(),
            grid_cols,
            3,
            &ev.key,
            ev.mods.ctrl || ev.mods.cmd,
            s.lib.grid_intended_col,
        ) {
            let key_id = tiles[next_idx].id.clone();
            s.lib.grid_focused_id = Some(key_id.clone());
            s.lib.grid_intended_col = intended;
            let dom_key = format!("tile-{key_id}");
            tx.scroll_into_view(dom_key.clone());
            tx.focus(dom_key, true);
            return true;
        }
    }

    if ev.key == Key::Enter {
        let focused_id = match tx.focused() {
            Some(key) => key.strip_prefix("tile-").map(str::to_string),
            None => s.lib.grid_focused_id.clone(),
        };
        if let Some(focused_id) = focused_id
            && let Some(game) = tiles.iter().find(|g| g.id == focused_id)
        {
            s.lib.grid_focused_id = Some(focused_id);
            if s.lib.selecting {
                s.toggle_pick_game(&game.id, ev.mods.shift);
            } else {
                s.open_game_page_from(&game.id, Some(format!("grid:{}", game.id)), tx);
            }
            return true;
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_game(id: &str, title: &str, store: &str, installed: bool) -> Game {
        Game {
            id: id.into(),
            title: title.into(),
            store: store.into(),
            installed,
            owned: true,
            ..Default::default()
        }
    }

    #[test]
    fn continue_order_ranks_running_installing_played_installed_rest() {
        let mut g_run = sample_game("run", "Running", "steam", true);
        g_run.is_running = true;
        let g_inst = sample_game("inst", "Installing", "steam", false);
        let mut g_played = sample_game("played", "Played", "steam", true);
        g_played.last_played_utc = Some("2026-11-20T12:00:00Z".into());
        let g_ready = sample_game("ready", "Ready", "steam", true);
        let g_uninst = sample_game("uninst", "Uninstalled", "steam", false);
        let ordered = continue_order(
            &[g_uninst, g_ready, g_played, g_inst, g_run],
            Some("inst"),
            &[],
        );
        let ids: Vec<&str> = ordered.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["run", "inst", "played", "ready", "uninst"]);
    }

    #[test]
    fn natural_language_query_parses_hours_and_words() {
        let parsed = parse_library_query("games over 10 hours");
        assert_eq!(parsed.min_hours, Some(10.0));
        assert_eq!(parsed.max_hours, None);
        assert!(parsed.words.is_empty());

        let parsed2 = parse_library_query("cyberpunk big");
        assert!(parsed2.big);
        assert_eq!(parsed2.words, vec!["cyberpunk"]);
    }

    #[test]
    fn press_outcome_matches_game_hold_table() {
        assert!(press_outcome(None, "Hades").is_ok());
        assert_eq!(
            press_outcome(Some(GameHold::Starting), "Hades").unwrap_err(),
            "Hades is already starting."
        );
    }

    #[test]
    fn grid_navigation_and_typeahead_work() {
        let tiles = vec![
            sample_game("g1", "Apex Legends", "steam", true),
            sample_game("g2", "Balatro", "steam", true),
            sample_game("g3", "Cyberpunk", "steam", true),
        ];
        assert_eq!(next_by_initial(&tiles, None, 'a'), Some(0));
        assert_eq!(next_by_initial(&tiles, Some(0), 'b'), Some(1));
        assert_eq!(next_by_initial(&tiles, Some(1), 'a'), Some(0));

        let named = vec![
            sample_game("n1", "EOS", "steam", true),
            sample_game("n2", "Satisfactory", "steam", true),
            sample_game("n3", "Sekiro", "steam", true),
            sample_game("n4", "Kena", "steam", true),
        ];
        let mut query = String::new();
        let mut at = 0.0;
        let mut focus = None;
        for (ch, now) in [('s', 10.0), ('E', 10.3), ('k', 10.6)] {
            query = type_find_query(&query, at, now, ch);
            at = now;
            focus = next_by_prefix(&named, focus, &query).or(focus);
        }
        assert_eq!(query, "sek");
        assert_eq!(focus, Some(2));
        assert_eq!(type_find_query("sek", 10.6, 12.0, 'k'), "k");
        assert_eq!(next_by_prefix(&named, Some(1), "ss"), Some(2));
        assert_eq!(next_by_prefix(&named, Some(2), "sss"), Some(1));

        let (down, col) = move_grid_focus_index(0, 12, 5, 2, &Key::Down, false, None).unwrap();
        assert_eq!(down, 5);
        assert_eq!(col, Some(0));
        let (end, _) = move_grid_focus_index(0, 12, 5, 2, &Key::End, true, None).unwrap();
        assert_eq!(end, 11);
    }

    #[test]
    fn escape_leaves_all_games_like_the_back_button() {
        let mut s = AppState::with_demo_games();
        s.room = crate::state::Room::Library;
        s.library_all_games = true;
        s.library_show_hidden = true;
        s.lib.type_find = "sek".into();
        s.lib.type_find_at = 10.6;
        s.lib.grid_focused_id = Some(s.games[0].id.clone());
        assert!(s.dismiss_top_layer());
        assert!(!s.library_all_games);
        assert!(!s.library_show_hidden);
        assert!(s.lib.type_find.is_empty());
        assert_eq!(s.lib.grid_focused_id, None);
    }

    #[test]
    fn select_mode_shift_range_picks_a_run() {
        let mut s = AppState::with_demo_games();
        s.enter_select_mode();
        let first = s.games[0].id.clone();
        let third = s.games[2].id.clone();
        s.toggle_pick_game(&first, false);
        assert!(s.lib.picked.contains(&first));
        s.toggle_pick_game(&third, true);
        assert!(s.lib.picked.len() >= 3);
        s.exit_select_mode();
        assert!(!s.lib.selecting);
        assert!(s.lib.picked.is_empty());
    }
    #[test]
    fn home_deck_extras_debounce_flushes_after_240ms() {
        let mut s = AppState::with_demo_games();
        s.schedule_home_deck_extras("demo:cyberpunk".into());
        assert_eq!(
            s.lib.home_extras_pending_id.as_deref(),
            Some("demo:cyberpunk")
        );
        assert!(!s.tick_library(0.10));
        assert_eq!(
            s.lib.home_extras_pending_id.as_deref(),
            Some("demo:cyberpunk")
        );
        assert!(s.tick_library(0.30));
        assert!(s.lib.home_extras_pending_id.is_none());
        assert_eq!(s.lib.home_extras_due_secs, 0.0);
    }

    #[test]
    fn escape_in_library_search_clears_text_first_then_closes() {
        let mut s = AppState::with_demo_games();
        s.room = Room::Library;
        s.library_search_open = true;
        s.library_search.text = "elden".into();
        s.library_search.sync_invariants();
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        rt.update(|st, tx| {
            assert!(handle_library_key(
                st,
                &KeyEvent {
                    key: Key::Escape,
                    mods: rune::Mods::default(),
                },
                tx
            ));
        });
        assert!(rt.state.library_search.text.is_empty());
        assert!(rt.state.library_search_open);

        rt.update(|st, tx| {
            assert!(handle_library_key(
                st,
                &KeyEvent {
                    key: Key::Escape,
                    mods: rune::Mods::default(),
                },
                tx
            ));
        });
        assert!(!rt.state.library_search_open);

        rt.update(|st, _| {
            st.library_all_games = true;
            st.library_search.text = "cyber".into();
            st.library_search.sync_invariants();
        });
        rt.update(|st, tx| {
            assert!(st.dismiss_top_layer_tx(tx));
        });
        assert!(rt.state.library_search.text.is_empty());
        assert!(rt.state.library_all_games);

        rt.update(|st, tx| {
            assert!(st.dismiss_top_layer_tx(tx));
        });
        assert!(!rt.state.library_all_games);
    }
}
