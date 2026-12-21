use crate::image_cache::CacheRoom;
use crate::state::{AppState, HostStatus, LibrarySort, Room};
use exo_kit::Answer;
use exo_rpc::{
    ActionResult, Game, LibraryPayload, LibraryRefreshAllReply, METHOD_ACCOUNTS_LIST,
    METHOD_ACCOUNTS_SWITCH, METHOD_GAME_INSTALL, METHOD_GAME_LAUNCH, METHOD_LIBRARY_GET,
    METHOD_LIBRARY_REFRESH_ALL, METHOD_SETTINGS_SET, METHOD_SHELL_PICK_PROGRAM, PickPathReply,
    RiotSavedAccount, StoreAccountsReply,
};
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

pub const RESCAN_SECS: f64 = 30.0 * 60.0;
pub const REFRESH_ALL_DEADLINE_SECS: f64 = 90.0;
pub const PANE_ART_DEBOUNCE_SECS: f64 = 0.045;
pub const FAVORITES_PREF: &str = "favoriteGames";
pub const FOLDERS_PREF: &str = "libraryFolders";
const MAX_GAME_HISTORY: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryFolder {
    pub id: String,
    pub name: String,
    pub game_ids: Vec<String>,
    pub collapsed: bool,
}

impl LibraryFolder {
    pub fn from_json(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let id = obj.get("id")?.as_str()?.trim().to_string();
        let name = obj.get("name")?.as_str()?.trim().to_string();
        let raw_games = obj.get("gameIds").or_else(|| obj.get("games"));
        let game_ids = raw_games
            .and_then(|g| g.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let collapsed = obj
            .get("collapsed")
            .and_then(|c| c.as_bool())
            .unwrap_or(false);
        Some(Self {
            id,
            name,
            game_ids,
            collapsed,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "gameIds": self.game_ids,
            "collapsed": self.collapsed,
        })
    }
}

pub fn folders_to_json(folders: &[LibraryFolder]) -> Value {
    Value::Array(folders.iter().map(LibraryFolder::to_json).collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderEditState {
    pub folder_id: String,
    pub is_new: bool,
    pub move_game_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedFolderUndo {
    pub index: usize,
    pub folder: LibraryFolder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryDragPayload {
    Game {
        id: String,
        from_pinned: bool,
        from_folder: Option<String>,
    },
    Folder {
        id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryDropTarget {
    PinnedAt { anchor: String, after: bool },
    FolderAt { anchor: String, after: bool },
    IntoFolder(String),
    RemoveFromFolder,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LibraryDragState {
    pub payload: Option<LibraryDragPayload>,
    pub target: Option<LibraryDropTarget>,
}

impl LibraryDragState {
    pub fn clear(&mut self) {
        self.payload = None;
        self.target = None;
    }
}

fn pin_ids(ui_prefs: &HashMap<String, Value>) -> impl Iterator<Item = &str> {
    ui_prefs
        .get(FAVORITES_PREF)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

pub fn parse_pins_from_prefs(ui_prefs: &HashMap<String, Value>) -> Vec<String> {
    pin_ids(ui_prefs).map(str::to_owned).collect()
}

pub fn parse_folders_from_prefs(ui_prefs: &HashMap<String, Value>) -> Vec<LibraryFolder> {
    ui_prefs
        .get(FOLDERS_PREF)
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(LibraryFolder::from_json).collect())
        .unwrap_or_default()
}

pub fn normalize_pins_and_folders(
    pins: Vec<String>,
    folders: Vec<LibraryFolder>,
) -> (Vec<String>, Vec<LibraryFolder>) {
    let mut seen_games: HashSet<String> = HashSet::new();
    let mut clean_pins: Vec<String> = Vec::with_capacity(pins.len());
    for raw in pins {
        let id = raw.trim();
        if id.is_empty() {
            continue;
        }
        if seen_games.insert(id.to_ascii_lowercase()) {
            clean_pins.push(id.to_string());
        }
    }
    let mut seen_folders: HashSet<String> = HashSet::new();
    let mut clean_folders: Vec<LibraryFolder> = Vec::with_capacity(folders.len());
    for f in folders {
        let fid = f.id.trim();
        let name = f.name.trim();
        if fid.is_empty() || name.is_empty() {
            continue;
        }
        if !seen_folders.insert(fid.to_ascii_lowercase()) {
            continue;
        }
        let mut game_ids: Vec<String> = Vec::with_capacity(f.game_ids.len());
        for raw in f.game_ids {
            let gid = raw.trim();
            if gid.is_empty() {
                continue;
            }
            if seen_games.insert(gid.to_ascii_lowercase()) {
                game_ids.push(gid.to_string());
            }
        }
        clean_folders.push(LibraryFolder {
            id: fid.to_string(),
            name: name.to_string(),
            game_ids,
            collapsed: f.collapsed,
        });
    }
    (clean_pins, clean_folders)
}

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
struct PortraitSources {
    cover_url: Option<String>,
    revision: Option<u64>,
    steam_id: Option<String>,
    candidates: std::rc::Rc<[exo_rpc::types::ArtCandidate]>,
}

impl LibraryExtraState {
    pub(crate) fn accepts_library(&self, payload: &LibraryPayload) -> bool {
        (self.library_sequence == 0 || payload.sequence > self.library_sequence)
            && payload.account_revision >= self.account_revision
    }

    pub(crate) fn update_store_checks(&mut self, checks: Vec<exo_rpc::StoreStatus>) -> bool {
        let Some(incoming) = checks.first() else {
            return false;
        };
        if self.store_checks_after != 0 && incoming.check_sequence <= self.store_checks_after {
            return false;
        }
        if let Some(current) = self.store_status.first() {
            if incoming.check_sequence != 0 || current.check_sequence != 0 {
                if incoming.check_sequence <= current.check_sequence {
                    return false;
                }
            } else if incoming.checked_at_utc < current.checked_at_utc
                || checks == self.store_status
            {
                return false;
            }
        }
        self.store_status = checks;
        true
    }

    pub(crate) fn portrait_sources(
        &self,
        game: &Game,
    ) -> std::rc::Rc<[exo_rpc::types::ArtCandidate]> {
        let steam_id = game.art_steam_app_id();
        let mut cache = self.portraits.borrow_mut();
        if let Some(saved) = cache.get(&game.id)
            && saved.cover_url == game.cover_url
            && saved.revision == game.art_revision
            && saved.steam_id.as_deref() == steam_id
        {
            return saved.candidates.clone();
        }
        if cache.len() >= 256 {
            cache.clear();
        }
        let entry = PortraitSources {
            cover_url: game.cover_url.clone(),
            revision: game.art_revision,
            steam_id: steam_id.map(str::to_owned),
            candidates: game.portrait_art_candidates().into(),
        };
        let sources = entry.candidates.clone();
        cache.insert(game.id.clone(), entry);
        sources
    }

    pub(crate) fn clear_portrait_sources(&mut self) {
        self.portraits.get_mut().clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GameOrigin {
    Filmstrip,
    AllGamesGrid,
    AllGamesGroups,
    Search,
    GamePage,
}

#[derive(Clone, Debug)]
struct GameReturn {
    kind: GameOrigin,
    all_games: bool,
    search: bool,
    scroll: f32,
    focus: String,
    previous: Option<String>,
    palette: Option<(String, usize, Room)>,
    page_scroll: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Arrival {
    #[default]
    Input,
    Pointer,
    Controller,
}

#[derive(Clone, Debug)]
pub struct LibraryExtraState {
    pub(crate) arrival: Arrival,
    pub(crate) page_scroll_restore: Option<f32>,
    game_return: Option<GameReturn>,
    pub(crate) palette_return: Option<(String, usize, Room)>,
    pub(crate) grouped: bool,
    portraits: std::cell::RefCell<HashMap<String, PortraitSources>>,
    pub(crate) saving_sort: bool,
    pub(crate) collection_entry_id: Option<String>,
    pub library_file_hover: bool,
    pub selecting: bool,
    pub picked: HashSet<String>,
    confirmed_removals: Vec<String>,
    removal_results: HashMap<String, removal::Outcome>,
    #[cfg(windows)]
    removal_seq: u64,
    pub pick_anchor: Option<String>,
    pub riot_other_accounts: Vec<RiotSavedAccount>,
    pub riot_current_account: Option<String>,
    pub accounts_loaded: bool,
    pub game_holds: HashMap<String, GameHoldEntry>,
    pub library_error: Option<String>,
    pub refresh_error: Option<String>,
    pub(crate) store_warning: Option<String>,
    pub store_status: Vec<exo_rpc::StoreStatus>,
    pub(crate) store_checks_after: u64,
    pub(crate) refresh_request: u64,
    pub(crate) library_sequence: u64,
    pub(crate) account_revision: u64,
    pub refresh_all_active: bool,
    pub refresh_all_deadline: f64,
    pub last_rescan_secs: f64,
    pub adding_portable: bool,
    pub filter: LibraryFilters,
    pub folder_edit: Option<FolderEditState>,
    pub folder_name_edit: TextEdit,
    pub folder_edit_error: Option<String>,
    pub last_deleted_folder: Option<DeletedFolderUndo>,
    pub focused_folder_id: Option<String>,
    pub drag: LibraryDragState,
    pub(crate) drag_geometry: std::cell::RefCell<crate::library::DragGeometry>,
    pub(crate) stage_art: std::cell::RefCell<crate::typecast::StageArt>,
    pub(crate) stage_warm_id: Option<String>,
    pub pane_art_ready_id: Option<String>,
    pub pane_art_pending_id: Option<String>,
    pub pane_art_due_secs: f64,
    pub last_tick_secs: f64,

    pub game_history: Vec<String>,
    pub game_history_index: usize,
    pub(crate) card_ids: HashMap<String, String>,
    pub next_folder_seq: u64,
}

mod filters;
mod removal;
pub use filters::{LibraryFilter, LibraryFilters};
pub(crate) use removal::Removal;

impl Default for LibraryExtraState {
    fn default() -> Self {
        Self {
            saving_sort: false,
            arrival: Arrival::Input,
            page_scroll_restore: None,
            game_return: None,
            palette_return: None,
            grouped: false,
            collection_entry_id: None,
            library_file_hover: false,
            selecting: false,
            picked: HashSet::new(),
            confirmed_removals: Vec::new(),
            removal_results: HashMap::new(),
            #[cfg(windows)]
            removal_seq: 0,
            pick_anchor: None,
            riot_other_accounts: Vec::new(),
            riot_current_account: None,
            accounts_loaded: false,
            game_holds: HashMap::new(),
            library_error: None,
            refresh_error: None,
            store_warning: None,
            store_status: Vec::new(),
            store_checks_after: 0,
            refresh_request: 0,
            library_sequence: 0,
            account_revision: 0,
            refresh_all_active: false,
            refresh_all_deadline: 0.0,
            last_rescan_secs: 0.0,
            adding_portable: false,
            filter: LibraryFilters::default(),
            folder_edit: None,
            folder_name_edit: TextEdit::default(),
            folder_edit_error: None,
            last_deleted_folder: None,
            focused_folder_id: None,
            drag_geometry: Default::default(),
            portraits: Default::default(),
            drag: LibraryDragState::default(),
            stage_art: Default::default(),
            stage_warm_id: None,
            pane_art_ready_id: None,
            pane_art_pending_id: None,
            pane_art_due_secs: 0.0,
            last_tick_secs: 0.0,

            game_history: Vec::new(),
            game_history_index: 0,
            card_ids: HashMap::new(),
            next_folder_seq: 1,
        }
    }
}

pub fn press_outcome(held: Option<GameHold>, title: &str) -> Result<(), String> {
    match held {
        None => Ok(()),
        Some(GameHold::Starting) => Err(format!("{title} is already starting.")),
    }
}

pub fn is_installing_game(game: &Game, transfer_id: Option<&str>) -> bool {
    let Some(tid) = transfer_id.filter(|id| !id.is_empty()) else {
        return false;
    };
    game.id.eq_ignore_ascii_case(tid)
        || game.variants.iter().any(|v| v.id.eq_ignore_ascii_case(tid))
}

pub(crate) fn search_text(raw: &str) -> String {
    let mut text = raw.to_lowercase();
    text.retain(|c| !matches!(c, '\'' | '’'));
    text
}

pub fn parse_library_query(raw: &str) -> ParsedLibraryQuery {
    let mut out = ParsedLibraryQuery::default();
    let cleaned = search_text(raw);
    let tokens: Vec<_> = cleaned
        .split(|c: char| !c.is_alphanumeric() && c != '.')
        .filter(|word| !word.is_empty())
        .collect();
    let mut i = 0;
    while i < tokens.len() {
        let w = tokens[i];
        if (w == "over" || w == "under" || w == "more" || w == "less") && i + 1 < tokens.len() {
            let mut num_idx = i + 1;
            if (tokens[num_idx] == "than") && num_idx + 1 < tokens.len() {
                num_idx += 1;
            }
            if let Ok(val) = tokens[num_idx].parse::<f64>()
                && num_idx + 1 < tokens.len()
                && matches!(tokens[num_idx + 1], "h" | "hr" | "hrs" | "hour" | "hours")
            {
                if w == "over" || w == "more" {
                    out.min_hours = Some(val);
                } else {
                    out.max_hours = Some(val);
                }
                i = num_idx + 2;
                continue;
            }
        }
        if matches!(w, "big" | "large" | "huge") {
            out.big = true;
            i += 1;
            continue;
        }
        if matches!(w, "small" | "tiny" | "light") {
            out.small = true;
            i += 1;
            continue;
        }

        if is_filler_word(w) {
            i += 1;
            continue;
        }

        out.words.push(w.to_owned());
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

pub(crate) fn included_titles(game: &Game) -> impl Iterator<Item = &str> {
    game.includes
        .iter()
        .chain(game.variants.iter().flat_map(|copy| copy.includes.iter()))
        .filter_map(|entry| entry.title.as_deref())
        .map(str::trim)
        .filter(|title| !title.is_empty() && *title != game.title)
}

pub fn matches_parsed_query(game: &Game, title_lower: &str, parsed: &ParsedLibraryQuery) -> bool {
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
    parsed.words.iter().all(|word| title_lower.contains(word))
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
    pub fn is_game_held(&self, game_id: &str) -> Option<GameHold> {
        self.lib.game_holds.get(game_id).map(|h| h.kind)
    }

    pub fn set_library_sort(&mut self, sort: LibrarySort) {
        if self.reconnecting || matches!(self.status, HostStatus::Error(_)) {
            self.answers.stage(
                "home-sort",
                Answer::failed(
                    "Couldn't save sort",
                    "Reconnect to Exo to change the sort order.",
                ),
            );
            return;
        }
        let previous = self.sort;
        self.sort = sort;
        self.settings.sort_mode = Some(sort.id().to_owned());
        self.bump_library_revision();
        #[cfg(windows)]
        if self.rpc.is_some() && !self.lib.saving_sort {
            self.save_library_sort(previous);
        }
    }

    #[cfg(windows)]
    fn save_library_sort(&mut self, confirmed: LibrarySort) {
        let requested = self.sort;
        self.lib.saving_sort = true;
        self.next_settings_write_seq();
        self.call_current_host(
            METHOD_SETTINGS_SET,
            json!({ "sortMode": requested.id() }),
            move |s, result: Result<exo_rpc::LauncherSettings, _>| {
                s.lib.saving_sort = false;
                s.next_settings_write_seq();
                let saved =
                    result.is_ok_and(|reply| reply.sort_mode.as_deref() == Some(requested.id()));
                if s.sort != requested {
                    s.save_library_sort(if saved { requested } else { confirmed });
                    return;
                }
                if !saved {
                    s.sort = confirmed;
                    s.bump_library_revision();
                    s.answers.stage(
                        "home-sort",
                        Answer::failed(
                            "Couldn't save sort",
                            "Couldn’t save the sort order. Try again.",
                        ),
                    );
                }
                s.settings.sort_mode = Some(s.sort.id().to_owned());
            },
        );
    }

    pub(crate) fn library_id<'a>(&'a self, id: &'a str) -> &'a str {
        if self.lib.card_ids.is_empty() {
            return id;
        }
        let lower;
        let lookup = if id.bytes().any(|b| b.is_ascii_uppercase()) {
            lower = id.to_ascii_lowercase();
            lower.as_str()
        } else {
            id
        };
        self.lib.card_ids.get(lookup).map_or(id, String::as_str)
    }

    pub(crate) fn resolved_game_ids(&self, ids: Vec<String>) -> Vec<String> {
        let mut unique = HashSet::new();
        ids.into_iter()
            .filter_map(|id| {
                let mapped = self.library_id(id.trim());
                (!mapped.is_empty() && unique.insert(mapped.to_ascii_lowercase()))
                    .then(|| mapped.to_owned())
            })
            .collect()
    }

    pub(crate) fn is_hidden_game(&self, id: &str) -> bool {
        let card = self.library_id(id);
        self.settings
            .hidden_games
            .iter()
            .any(|h| self.library_id(h).eq_ignore_ascii_case(card))
    }

    pub(crate) fn hidden_cards(&self) -> Vec<String> {
        self.resolved_game_ids(self.settings.hidden_games.clone())
    }

    pub fn pinned_games(&self) -> Vec<String> {
        self.resolved_game_ids(parse_pins_from_prefs(&self.settings.ui_prefs))
    }

    pub fn is_pinned_game(&self, id: &str) -> bool {
        let card = self.library_id(id);
        pin_ids(&self.settings.ui_prefs).any(|pin| self.library_id(pin).eq_ignore_ascii_case(card))
    }

    fn save_pinned_games(&mut self, next: Vec<String>) {
        self.save_organization(self.resolved_game_ids(next), self.library_folders());
    }

    pub(crate) fn library_organization(&self) -> (Vec<String>, Vec<LibraryFolder>) {
        let mut folders = parse_folders_from_prefs(&self.settings.ui_prefs);
        for folder in &mut folders {
            for id in &mut folder.game_ids {
                if let Some(primary) = self.lib.card_ids.get(&id.to_ascii_lowercase()) {
                    id.clone_from(primary);
                }
            }
        }
        normalize_pins_and_folders(self.pinned_games(), folders)
    }

    pub fn library_folders(&self) -> Vec<LibraryFolder> {
        self.library_organization().1
    }

    pub fn folder_for_game(&self, game_id: &str) -> Option<String> {
        let game_id = self.library_id(game_id);
        self.library_folders().into_iter().find_map(|f| {
            f.game_ids
                .iter()
                .any(|g| g.eq_ignore_ascii_case(game_id))
                .then_some(f.id)
        })
    }

    fn save_library_folders(&mut self, next: Vec<LibraryFolder>) {
        self.save_organization(self.pinned_games(), next);
    }

    pub fn toggle_pin_game(&mut self, id: &str) {
        let id = self.library_id(id);
        let mut next_pins = self.pinned_games();
        let before = next_pins.len();
        next_pins.retain(|pin| !pin.eq_ignore_ascii_case(id));
        if next_pins.len() == before {
            next_pins.push(id.to_owned());
        }
        self.save_pinned_games(next_pins);
    }

    pub fn move_pinned_game(&mut self, id: &str, delta: isize) {
        let id = self.library_id(id);
        let mut pins = self.pinned_games();
        let Some(pos) = pins.iter().position(|p| p.eq_ignore_ascii_case(id)) else {
            return;
        };
        let next_pos =
            (pos as isize + delta).clamp(0, pins.len().saturating_sub(1) as isize) as usize;
        if next_pos == pos {
            return;
        }
        let item = pins.remove(pos);
        pins.insert(next_pos, item);
        self.save_pinned_games(pins);
    }

    pub fn reorder_pinned_game(&mut self, id: &str, target_idx: usize) {
        let id = self.library_id(id);
        let mut pins = self.pinned_games();
        let Some(pos) = pins.iter().position(|p| p.eq_ignore_ascii_case(id)) else {
            return;
        };
        let item = pins.remove(pos);
        let dst = target_idx.min(pins.len());
        pins.insert(dst, item);
        self.save_pinned_games(pins);
    }

    pub fn alloc_folder_id(&mut self) -> String {
        let existing: HashSet<String> = self
            .library_folders()
            .into_iter()
            .map(|f| f.id.to_ascii_lowercase())
            .chain(self.reserved_folder_ids().map(str::to_ascii_lowercase))
            .collect();
        loop {
            let seq = self.lib.next_folder_seq;
            self.lib.next_folder_seq = self.lib.next_folder_seq.wrapping_add(1).max(1);
            let candidate = format!("folder-{seq}");
            if !existing.contains(&candidate) {
                return candidate;
            }
        }
    }

    pub fn start_new_folder(&mut self, move_game_id: Option<String>, tx: Option<&mut Tx>) {
        let keep_view =
            self.room == Room::Library && (self.library_all_games || self.library_search_open);
        if !keep_view {
            self.close_all_games();
            self.open_all_games();
            self.lib.grouped = true;
        }
        self.context_menu = None;
        let id = self.alloc_folder_id();
        self.lib.folder_edit = Some(FolderEditState {
            folder_id: id,
            is_new: true,
            move_game_id,
        });
        self.lib.folder_name_edit = TextEdit::default();
        self.lib.folder_edit_error = None;
        if let Some(t) = tx {
            t.focus_when_shown("folder-rename-input", false);
        }
    }

    pub fn start_rename_folder(&mut self, folder_id: &str, tx: Option<&mut Tx>) {
        let Some(folder) = self
            .library_folders()
            .into_iter()
            .find(|f| f.id.eq_ignore_ascii_case(folder_id))
        else {
            return;
        };
        self.context_menu = None;
        self.lib.folder_edit = Some(FolderEditState {
            folder_id: folder.id,
            is_new: false,
            move_game_id: None,
        });
        self.lib.folder_name_edit = TextEdit::default();
        self.lib.folder_name_edit.text = folder.name;
        self.lib.folder_name_edit.sync_invariants();
        let end = self.lib.folder_name_edit.text.len();
        self.lib.folder_name_edit.set_caret(end);
        self.lib.folder_edit_error = None;
        if let Some(t) = tx {
            t.focus_when_shown("folder-rename-input", false);
        }
    }

    pub fn commit_folder_edit(&mut self) -> bool {
        let Some(edit) = self.lib.folder_edit.clone() else {
            return false;
        };
        let name = self.lib.folder_name_edit.text.trim().to_string();
        if name.is_empty() {
            self.lib.folder_edit_error = Some("Enter a folder name.".into());
            return false;
        }
        let mut folders = self.library_folders();
        if edit.is_new {
            let id = if folders
                .iter()
                .any(|f| f.id.eq_ignore_ascii_case(&edit.folder_id))
            {
                self.alloc_folder_id()
            } else {
                edit.folder_id.clone()
            };
            let mut pins = self.pinned_games();
            let mut game_ids = Vec::new();
            if let Some(gid) = edit.move_game_id.as_deref() {
                let id = self.library_id(gid);
                pins.retain(|p| !p.eq_ignore_ascii_case(id));
                for folder in &mut folders {
                    folder.game_ids.retain(|g| !g.eq_ignore_ascii_case(id));
                }
                game_ids.push(id.to_owned());
            }
            folders.push(LibraryFolder {
                id,
                name,
                game_ids,
                collapsed: false,
            });
            self.save_organization(pins, folders);
        } else if let Some(f) = folders
            .iter_mut()
            .find(|f| f.id.eq_ignore_ascii_case(&edit.folder_id))
        {
            f.name = name;
            self.save_library_folders(folders);
        }
        self.lib.folder_edit = None;
        self.lib.folder_edit_error = None;
        self.lib.folder_name_edit = TextEdit::default();
        true
    }

    pub fn cancel_folder_edit(&mut self) {
        self.lib.folder_edit = None;
        self.lib.folder_edit_error = None;
        self.lib.folder_name_edit = TextEdit::default();
    }

    pub fn toggle_folder_collapsed(&mut self, folder_id: &str) {
        let mut folders = self.library_folders();
        if let Some(f) = folders
            .iter_mut()
            .find(|f| f.id.eq_ignore_ascii_case(folder_id))
        {
            f.collapsed = !f.collapsed;
            self.save_library_folders(folders);
        }
    }

    pub fn set_folder_collapsed(&mut self, folder_id: &str, collapsed: bool) -> bool {
        let mut folders = self.library_folders();
        if let Some(f) = folders
            .iter_mut()
            .find(|f| f.id.eq_ignore_ascii_case(folder_id))
            && f.collapsed != collapsed
        {
            f.collapsed = collapsed;
            self.save_library_folders(folders);
            return true;
        }
        false
    }

    pub fn move_game_to_folder(&mut self, game_id: &str, folder_id: &str) {
        let mut folders = self.library_folders();
        if !folders.iter().any(|f| f.id.eq_ignore_ascii_case(folder_id)) {
            return;
        }
        let mut pins = self.pinned_games();
        let game_id = self.library_id(game_id);
        pins.retain(|p| !p.eq_ignore_ascii_case(game_id));
        for f in &mut folders {
            f.game_ids.retain(|g| !g.eq_ignore_ascii_case(game_id));
        }
        if let Some(target) = folders
            .iter_mut()
            .find(|f| f.id.eq_ignore_ascii_case(folder_id))
        {
            target.game_ids.push(game_id.to_string());
            target.collapsed = false;
        }
        self.save_organization(pins, folders);
    }

    pub fn remove_game_from_folder(&mut self, game_id: &str) {
        let game_id = self.library_id(game_id);
        let mut folders = self.library_folders();
        let mut changed = false;
        for f in &mut folders {
            let len = f.game_ids.len();
            f.game_ids.retain(|g| !g.eq_ignore_ascii_case(game_id));
            changed |= f.game_ids.len() != len;
        }
        if changed {
            self.save_library_folders(folders);
        }
    }

    pub fn move_folder(&mut self, folder_id: &str, delta: isize) {
        let mut folders = self.library_folders();
        let Some(pos) = folders
            .iter()
            .position(|f| f.id.eq_ignore_ascii_case(folder_id))
        else {
            return;
        };
        let next_pos =
            (pos as isize + delta).clamp(0, folders.len().saturating_sub(1) as isize) as usize;
        if next_pos == pos {
            return;
        }
        let item = folders.remove(pos);
        folders.insert(next_pos, item);
        self.save_library_folders(folders);
    }

    pub fn reorder_folder(&mut self, folder_id: &str, target_idx: usize) {
        let mut folders = self.library_folders();
        let Some(pos) = folders
            .iter()
            .position(|f| f.id.eq_ignore_ascii_case(folder_id))
        else {
            return;
        };
        let item = folders.remove(pos);
        let dst = target_idx.min(folders.len());
        folders.insert(dst, item);
        self.save_library_folders(folders);
    }

    pub fn delete_folder(&mut self, folder_id: &str) {
        let mut folders = self.library_folders();
        let Some(pos) = folders
            .iter()
            .position(|f| f.id.eq_ignore_ascii_case(folder_id))
        else {
            return;
        };
        let removed = folders.remove(pos);
        if self.lib.focused_folder_id.as_deref() == Some(removed.id.as_str()) {
            self.lib.focused_folder_id = None;
        }
        if self
            .lib
            .folder_edit
            .as_ref()
            .is_some_and(|e| e.folder_id.eq_ignore_ascii_case(&removed.id))
        {
            self.cancel_folder_edit();
        }
        self.lib.last_deleted_folder = Some(DeletedFolderUndo {
            index: pos,
            folder: removed,
        });
        self.save_library_folders(folders);
    }

    pub fn undo_delete_folder(&mut self) {
        let Some(undo) = self.lib.last_deleted_folder.take() else {
            return;
        };
        let mut folders = self.library_folders();
        if folders
            .iter()
            .any(|f| f.id.eq_ignore_ascii_case(&undo.folder.id))
        {
            return;
        }
        let idx = undo.index.min(folders.len());
        folders.insert(idx, undo.folder);
        self.save_library_folders(folders);
    }

    pub(crate) fn browsing_games(&self) -> bool {
        self.library_all_games
            || self.library_search_open
            || self.lib.folder_edit.is_some()
            || (self.lib.collection_entry_id.is_none()
                && self.setup.beat.is_none()
                && !crate::typecast::active(self))
    }

    pub(crate) fn game_overview_visible(&self) -> bool {
        self.room == Room::Library
            && !self.media.captures_ui.open
            && !self.browsing_games()
            && !crate::typecast::active(self)
    }

    pub(crate) fn game_settings_draft(&self) -> bool {
        self.game_overview_visible()
            && (self.game_page.launch_opts_editing || self.game_page.pending_choice.is_some())
    }

    pub(crate) fn game_settings_typing(&self, tx: &Tx) -> bool {
        self.game_overview_visible()
            && tx.focused().is_some_and(|key| {
                (key.starts_with("gp-") || key.starts_with("props-")) && key.ends_with("-input")
            })
    }

    pub(crate) fn arrival_ring(&self, tx: &Tx) -> bool {
        match self.lib.arrival {
            Arrival::Pointer => false,
            Arrival::Controller => true,
            Arrival::Input => tx.by_keys() || tx.focus_visible(),
        }
    }

    pub(crate) fn arriving_by<R>(&mut self, by: Arrival, act: impl FnOnce(&mut Self) -> R) -> R {
        let before = std::mem::replace(&mut self.lib.arrival, by);
        let out = act(self);
        self.lib.arrival = before;
        out
    }

    pub(crate) fn back_from_game(&mut self, tx: &mut Tx) -> bool {
        if !self.game_overview_visible() {
            return false;
        }
        if self.game_settings_draft() {
            self.close_manage_sheet();
            return true;
        }
        let ring = self.arrival_ring(tx);
        if self.lib.collection_entry_id.is_some()
            && self.lib.collection_entry_id != self.selected_game_id
            && self.navigate_game_history(-1, Some(tx))
        {
            return true;
        }
        let origin = self.lib.game_return.take();
        if origin
            .as_ref()
            .is_some_and(|o| o.kind == GameOrigin::GamePage)
        {
            let previous = origin.as_ref().and_then(|o| o.previous.clone());
            let page_scroll = origin.as_ref().map_or(0.0, |o| o.page_scroll);
            if let Some(id) = previous {
                self.lib.collection_entry_id = Some(id.clone());
                self.selected_game_id = Some(id.clone());
                self.lib.focused_folder_id = None;
                self.close_game_page_sheets();
                self.mark_pane_art_ready(&id);
                self.load_game_page_data(&id);
                self.lib.page_scroll_restore = Some(page_scroll);
            } else {
                self.lib.collection_entry_id = None;
            }
            if let Some((query, index, room)) = origin.and_then(|o| o.palette) {
                if room != self.room {
                    self.switch_room_tx(room, Some(tx));
                }
                self.open_palette(tx);
                self.palette_query.text = query;
                self.palette_query.sync_invariants();
                self.palette_index = index;
                tx.focus_when_shown("palette-input", false);
            }
            return true;
        }
        if let Some(previous) = origin
            .as_ref()
            .filter(|o| o.palette.is_some())
            .and_then(|o| o.previous.clone())
        {
            self.select_game_in_library_deferred(&previous, Some(tx));
        }
        self.close_game_page_sheets();
        self.lib.collection_entry_id = None;
        if let Some(origin) = origin.as_ref().filter(|o| o.all_games || o.search) {
            self.library_all_games = origin.all_games;
            self.library_search_open = origin.search;
            let scroll = if self.lib.grouped {
                self.chrome.library_list_y.set(origin.scroll);
                "library-list"
            } else {
                self.chrome.library_grid_y.set(origin.scroll);
                "library-all-games-scroll"
            };
            tx.scroll_to_instant(scroll, 0.0, origin.scroll);
            if origin.palette.is_none() {
                tx.focus_when_shown(origin.focus.clone(), ring);
            }
        } else {
            crate::typecast::home(self);
            if let Some(id) = self.selected_game_id.as_deref() {
                tx.focus_when_shown(format!("typecast-card-{id}"), ring);
            }
        }
        if let Some((query, index, room)) = origin.and_then(|o| o.palette) {
            if room != self.room {
                self.switch_room_tx(room, Some(tx));
            }
            self.open_palette(tx);
            self.palette_query.text = query;
            self.palette_query.sync_invariants();
            self.palette_index = index;
            tx.focus_when_shown("palette-input", false);
        }
        true
    }

    pub(crate) fn restore_origin_after_page_removal(&mut self) {
        let origin = self.lib.game_return.take();
        self.close_game_page_sheets();
        self.lib.collection_entry_id = None;
        self.props_open = false;
        self.uninstall_confirm = false;
        self.armed_confirm = None;
        self.game_page.pending_choice = None;
        if let Some(origin) = origin {
            if origin.kind == GameOrigin::GamePage
                && let Some(prev) = origin
                    .previous
                    .filter(|id| self.games.iter().any(|g| &g.id == id))
            {
                self.lib.collection_entry_id = Some(prev.clone());
                self.selected_game_id = Some(prev.clone());
                self.lib.focused_folder_id = None;
                self.mark_pane_art_ready(&prev);
                self.load_game_page_data(&prev);
                self.lib.page_scroll_restore = Some(origin.page_scroll);
                return;
            }
            if origin.all_games || origin.search {
                self.library_all_games = origin.all_games;
                self.library_search_open = origin.search;
                if self.lib.grouped {
                    self.chrome.library_list_y.set(origin.scroll);
                } else {
                    self.chrome.library_grid_y.set(origin.scroll);
                }
                return;
            }
        }
        crate::typecast::home(self);
    }

    pub(crate) fn remap_library_picks(&mut self, previous: &[Game]) {
        if self.lib.picked.is_empty() && self.lib.pick_anchor.is_none() {
            return;
        }
        let current: HashSet<_> = self.games.iter().map(|game| game.id.as_str()).collect();
        let find = |id: &str| current.get(self.library_id(id)).map(|id| (*id).to_owned());
        let mut replacements = HashMap::new();
        for card in previous {
            if !self.lib.picked.contains(&card.id)
                && self.lib.pick_anchor.as_deref() != Some(&card.id)
            {
                continue;
            }
            if let Some(id) =
                find(&card.id).or_else(|| card.variants.iter().find_map(|copy| find(&copy.id)))
            {
                replacements.insert(card.id.as_str(), id);
            }
        }
        let picked = self
            .lib
            .picked
            .iter()
            .filter_map(|id| replacements.get(id.as_str()).cloned())
            .collect();
        self.lib.pick_anchor = self
            .lib
            .pick_anchor
            .as_deref()
            .and_then(|id| replacements.get(id).cloned());
        if self.lib.picked != picked {
            self.lib.picked = picked;
            self.cancel_removal_confirmation();
        }
    }

    pub(crate) fn remap_library_selection(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        let remap = |id: &mut Option<String>| {
            if id.as_deref() == Some(from) {
                *id = Some(to.to_owned());
            }
        };
        remap(&mut self.selected_game_id);
        remap(&mut self.lib.collection_entry_id);
        remap(&mut self.lib.pane_art_ready_id);
        remap(&mut self.lib.pane_art_pending_id);
        if let Some(origin) = &mut self.lib.game_return {
            remap(&mut origin.previous);
            if let Some(prefix) = origin.focus.strip_suffix(from)
                && matches!(prefix, "grid-tile-" | "tile-")
            {
                origin.focus = format!("{prefix}{to}");
            }
        }
        for id in &mut self.lib.game_history {
            if id == from {
                *id = to.to_owned();
            }
        }
    }

    fn has_copy_draft(&self) -> bool {
        self.game_page.launch_opts_editing
            || self.game_page.pending_choice.is_some()
            || !self.game_page.beta_code.text.is_empty()
            || self.game_page.starting_hours.text
                != crate::game_actions::format_seed_hours(self.game_page.saved_seed_minutes)
    }

    pub(crate) fn finish_copy_draft(&mut self) {
        if self.game_page.draft_variant_id.is_some() && !self.has_copy_draft() {
            self.release_draft_copy();
        }
    }

    pub(crate) fn release_draft_copy(&mut self) {
        let Some(copy) = self.game_page.draft_variant_id.as_ref() else {
            return;
        };
        let before = self.current_open_game_id();
        let shown = before.as_ref() == Some(copy);
        self.game_page.draft_variant_id = None;
        if shown
            && before != self.current_open_game_id()
            && let Some(id) = self.selected_game_id.clone()
        {
            self.disarm_confirm();
            self.cancel_removal_confirmation();
            self.load_game_page_data(&id);
        }
    }

    pub(crate) fn reload_changed_copy(&mut self, before: Option<String>) {
        if before != self.current_open_game_id()
            && let Some(id) = self.selected_game_id.clone()
        {
            if let Some(copy) = before.as_ref()
                && self.game_overview_visible()
                && self.game_page.selected_variant_id.is_none()
                && self
                    .games
                    .iter()
                    .any(|game| game.id == id && game.variants.iter().any(|v| v.id == *copy))
                && self.has_copy_draft()
            {
                self.game_page.draft_variant_id = before;
                return;
            }
            self.game_page.draft_variant_id = None;
            self.disarm_confirm();
            self.cancel_removal_confirmation();
            self.load_game_page_data(&id);
        }
    }

    pub fn record_game_history(&mut self, id: &str) {
        if self
            .lib
            .game_history
            .get(self.lib.game_history_index)
            .is_some_and(|cur| cur == id)
        {
            return;
        }
        if !self.lib.game_history.is_empty() {
            let next_idx = self.lib.game_history_index + 1;
            self.lib.game_history.truncate(next_idx);
        }
        self.lib.game_history.push(id.to_string());
        if self.lib.game_history.len() > MAX_GAME_HISTORY {
            self.lib.game_history.remove(0);
        }
        self.lib.game_history_index = self.lib.game_history.len().saturating_sub(1);
    }

    pub fn navigate_game_history(&mut self, delta: isize, mut tx: Option<&mut Tx>) -> bool {
        if delta == -1
            && self.game_overview_visible()
            && self.lib.collection_entry_id == self.selected_game_id
            && let Some(t) = tx.as_deref_mut()
        {
            return self.back_from_game(t);
        }
        if self.lib.game_history.is_empty() {
            return false;
        }
        let cur = self.lib.game_history_index as isize;
        let next = cur + delta;
        if next < 0 || next as usize >= self.lib.game_history.len() {
            return false;
        }
        self.lib.game_history_index = next as usize;
        let target = self
            .library_id(&self.lib.game_history[self.lib.game_history_index])
            .to_owned();
        if !self.games.iter().any(|g| g.id == target) {
            return false;
        }
        self.select_game_in_library_inner(&target, false, tx);
        true
    }

    pub fn mark_pane_art_ready(&mut self, id: &str) {
        self.lib.pane_art_ready_id = Some(id.to_string());
        self.lib.pane_art_pending_id = None;
        self.lib.pane_art_due_secs = 0.0;
    }

    pub(crate) fn settle_pane_art(&mut self) {
        if let Some(id) = self.lib.pane_art_pending_id.take() {
            self.lib.pane_art_due_secs = 0.0;
            self.lib.pane_art_ready_id = Some(id.clone());
            self.record_game_history(&id);
            self.load_game_page_data(&id);
        }
    }

    pub fn schedule_pane_art(&mut self, id: String, tx: Option<&mut Tx>) {
        if self.lib.pane_art_ready_id.as_deref() == Some(id.as_str()) {
            self.lib.pane_art_pending_id = None;
            self.lib.pane_art_due_secs = 0.0;
            return;
        }
        let now = self.clock_secs_now().max(self.lib.last_tick_secs);
        let due = now + PANE_ART_DEBOUNCE_SECS;
        self.lib.pane_art_pending_id = Some(id);
        self.lib.pane_art_due_secs = due;
        if let Some(t) = tx {
            t.wake_at(due);
        }
    }

    pub fn select_game_in_library(&mut self, id: &str, tx: Option<&mut Tx>) {
        self.select_game_in_library_inner(id, true, tx);
    }

    pub fn select_game_in_library_deferred(&mut self, id: &str, tx: Option<&mut Tx>) {
        self.lib.focused_folder_id = None;
        let changed = self.selected_game_id.as_deref() != Some(id);
        self.selected_game_id = Some(id.to_string());
        self.close_game_page_sheets();
        self.props_open = false;
        self.uninstall_confirm = false;
        self.armed_confirm = None;
        self.game_page.pending_choice = None;
        self.game_page.selected_variant_id = None;
        if changed {
            self.schedule_pane_art(id.to_string(), tx);
        }
    }

    fn select_game_in_library_inner(
        &mut self,
        id: &str,
        record_history: bool,
        tx: Option<&mut Tx>,
    ) {
        if self.room != Room::Library || self.capture_overlay_open() {
            self.request_destination(
                crate::captures_viewer::Destination::Nav(
                    crate::captures_viewer::PendingNav::LibraryGame {
                        id: id.to_string(),
                        record_history,
                    },
                ),
                tx,
            );
            return;
        }
        self.apply_select_game_in_library(id, record_history, tx);
    }

    pub(crate) fn apply_select_game_in_library(
        &mut self,
        id: &str,
        record_history: bool,
        mut tx: Option<&mut Tx>,
    ) {
        if self.settings_open {
            self.hide_settings();
        }
        if self.downloads.open {
            self.close_downloads();
        }
        self.close_captures();
        let page_origin = self.game_overview_visible();
        let page_scroll = if page_origin {
            self.chrome.game_page_y.get()
        } else {
            0.0
        };
        if self.browsing_games()
            || self.lib.collection_entry_id.is_none()
            || self.lib.palette_return.is_some()
        {
            let in_collection = self.browsing_games();
            let focus = if self.lib.grouped {
                format!("tile-{id}")
            } else {
                format!("grid-tile-{id}")
            };
            let kind = if page_origin {
                GameOrigin::GamePage
            } else if self.library_search_open {
                GameOrigin::Search
            } else if self.library_all_games || in_collection {
                if self.lib.grouped {
                    GameOrigin::AllGamesGroups
                } else {
                    GameOrigin::AllGamesGrid
                }
            } else {
                GameOrigin::Filmstrip
            };
            self.lib.game_return = Some(GameReturn {
                kind,
                all_games: self.library_all_games || (in_collection && !self.library_search_open),
                search: self.library_search_open,
                scroll: if self.lib.grouped {
                    self.chrome.library_list_y.get()
                } else {
                    self.chrome.library_grid_y.get()
                },
                focus,
                previous: self.selected_game_id.clone(),
                palette: self.lib.palette_return.take(),
                page_scroll,
            });
            self.lib.collection_entry_id = Some(id.to_owned());
        }
        self.library_all_games = false;
        self.library_search_open = false;
        self.lib.focused_folder_id = None;
        let changed = self.selected_game_id.as_deref() != Some(id);
        let previous_copy = self.current_open_game_id();
        let needs_data = changed
            || self.lib.pane_art_pending_id.as_deref() == Some(id)
            || self.game_props.is_none();
        self.selected_game_id = Some(id.to_string());
        self.close_game_page_sheets();
        self.props_open = false;
        self.game_props_tab = 0;
        self.uninstall_confirm = false;
        self.armed_confirm = None;
        self.exit_select_mode();
        self.game_page.pending_choice = None;
        self.game_page.selected_variant_id = None;
        if page_origin && changed && !record_history {
            self.schedule_pane_art(id.to_string(), tx.as_deref_mut());
        } else {
            self.mark_pane_art_ready(id);
        }
        if record_history {
            self.record_game_history(id);
        }
        if needs_data || previous_copy != self.current_open_game_id() {
            self.load_game_page_data(id);
        }
        if let Some(t) = tx {
            let ring = self.arrival_ring(t);
            t.focus_when_shown("gp2-back", ring);
        }
    }

    /// Opens the All games grid, taking down the game page's own overlays first
    /// so a sheet opened from the page cannot hang over a grid that has no page.
    pub fn open_all_games(&mut self) {
        self.lib.game_return = None;
        self.lib.collection_entry_id = None;
        self.close_game_page_sheets();
        self.library_all_games = true;
    }

    pub fn enter_select_mode(&mut self) {
        self.library_more_open = false;
        self.library_add_open = false;
        self.context_menu = None;
        self.open_all_games();
        self.lib.grouped = false;
        self.lib.selecting = true;
        self.clear_picked();
    }

    pub(crate) fn clear_picked(&mut self) {
        self.cancel_removal_confirmation();
        self.lib.picked.clear();
        self.lib.pick_anchor = None;
    }

    /// Escape, Backspace and the Back button leave All games the same way: to the Stage when
    /// the window has one, with the keyboard on the control that opened the list.
    pub(crate) fn leave_all_games(&mut self, tx: &mut Tx) {
        if !crate::typecast::home_reachable(self) {
            self.close_all_games();
            return;
        }
        crate::typecast::home(self);
        let ring = self.arrival_ring(tx);
        tx.focus_when_shown("home-all-games", ring);
    }

    pub fn close_all_games(&mut self) {
        self.lib.game_return = None;
        self.lib.palette_return = None;
        self.lib.grouped = false;
        self.lib.collection_entry_id = None;
        self.library_search_open = false;
        self.lib.focused_folder_id = None;
        self.library_all_games = false;
        self.library_show_hidden = false;
        self.library_more_open = false;
        self.library_add_open = false;
        self.exit_select_mode();
        self.library_search.text.clear();
        self.library_search.sync_invariants();
        self.set_library_filter(LibraryFilter::All);
    }

    pub fn exit_select_mode(&mut self) {
        self.lib.selecting = false;
        self.clear_picked();
        self.lib.removal_results.clear();
        self.disarm_confirm();
    }

    fn visible_indices(&self) -> impl Iterator<Item = usize> {
        let snap = self.library_snapshot();
        (0..snap.visible_tiles().len()).map(move |pos| snap.visible_tiles()[pos])
    }

    fn visible_games(&self) -> impl Iterator<Item = &Game> {
        self.visible_indices().map(|i| &self.games[i])
    }

    pub fn toggle_pick_game(&mut self, game_id: &str, range: bool) {
        self.cancel_removal_confirmation();
        let index = |id: &str| self.visible_games().position(|game| game.id == id);
        let Some(to) = index(game_id) else {
            return;
        };
        if range && let Some(from) = self.lib.pick_anchor.as_deref().and_then(index) {
            let ids: Vec<_> = self
                .visible_games()
                .skip(from.min(to))
                .take(from.abs_diff(to) + 1)
                .map(|game| game.id.clone())
                .collect();
            self.lib.picked.extend(ids);
        } else {
            self.lib.pick_anchor = Some(game_id.to_string());
            if !self.lib.picked.remove(game_id) {
                self.lib.picked.insert(game_id.to_string());
            }
        }
    }

    pub fn pick_all_visible(&mut self) {
        self.cancel_removal_confirmation();
        self.lib.picked = self.visible_games().map(|game| game.id.clone()).collect();
    }

    pub fn picked_visible_games(&self) -> (Vec<&Game>, usize) {
        let mut total = 0;
        let picked = self
            .visible_games()
            .inspect(|_| total += 1)
            .filter(|game| self.lib.picked.contains(&game.id))
            .collect();
        (picked, total)
    }

    pub fn bulk_hide_picked(&mut self) {
        let (picked_games, _) = self.picked_visible_games();
        if picked_games.is_empty() {
            return;
        }
        let ids: HashSet<String> = picked_games.iter().map(|g| g.id.clone()).collect();
        let next = if self.library_show_hidden {
            self.hidden_cards()
                .into_iter()
                .filter(|id| !ids.contains(id))
                .collect()
        } else {
            let mut list = self.hidden_cards();
            for id in ids {
                if !list.iter().any(|existing| existing == &id) {
                    list.push(id);
                }
            }
            list
        };
        self.exit_select_mode();
        self.save_hidden_games(next);
    }

    pub fn warm_library_on_startup(&mut self) {
        self.load_riot_accounts();
        self.warm_home_deck_extras();
    }

    pub fn on_library_room_enter(&mut self) {
        self.warm_home_deck_extras();
    }

    pub fn warm_home_deck_extras(&mut self) {
        if self.room != Room::Library || self.library_all_games {
            return;
        }
        let focused = crate::library::default_selection_id(self);
        if let Some(id) = focused {
            if self.selected_game_id.as_deref() != Some(id.as_str()) {
                self.selected_game_id = Some(id.clone());
            }
            self.mark_pane_art_ready(&id);
            self.record_game_history(&id);
            if self.game_props.is_none() {
                self.load_game_page_data(&id);
            } else if !crate::typecast::active(self)
                && self.game_extras.as_ref().is_none_or(|ex| !ex.ok)
            {
                self.reload_achievements();
            }
        }
    }

    pub fn load_riot_accounts(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, StoreAccountsReply>(METHOD_ACCOUNTS_LIST, &json!({}), move |res| {
                if let Ok(reply) = res {
                    let current = reply.riot.as_ref().and_then(|r| r.current.clone());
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
                        s.lib.riot_current_account = current;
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
        _account_name: &str,
    ) {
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
                            s.game_failed(
                                &gid,
                                "Couldn't sign in",
                                reply
                                    .message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| {
                                        "Exo couldn’t switch the Riot account. Try again.".into()
                                    }),
                            );
                        }
                        Err(_) => {
                            s.game_failed(
                                &gid,
                                "Couldn't sign in",
                                "Exo couldn’t switch the Riot account. Try again.",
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
                            s.answers.stage(
                                "home-add-btn",
                                Answer::failed(
                                    "Couldn't open picker",
                                    pick.message
                                        .filter(|m| !m.trim().is_empty())
                                        .unwrap_or_else(|| {
                                            "The file picker didn’t open. Try again.".into()
                                        }),
                                ),
                            );
                        }
                        Err(_) => {
                            s.answers.stage(
                                "home-add-btn",
                                Answer::failed(
                                    "Couldn't open picker",
                                    "The file picker didn’t open. Try again.",
                                ),
                            );
                        }
                    }
                });
            });
            return;
        }
        self.lib.adding_portable = false;
        self.answers.stage(
            "home-add-btn",
            Answer::failed(
                "Couldn't open picker",
                "The file picker didn’t open. Try again.",
            ),
        );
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
                            s.answers.stage("home-add-btn", Answer::done("Added"));
                            s.refresh_library();
                        }
                        Ok(r) => {
                            s.answers.stage(
                                "home-add-btn",
                                Answer::failed(
                                    "Couldn't add game",
                                    r.message.filter(|m| !m.trim().is_empty()).unwrap_or_else(
                                        || "Could not add the game. Try again.".into(),
                                    ),
                                ),
                            );
                        }
                        Err(_) => {
                            s.answers.stage(
                                "home-add-btn",
                                Answer::failed(
                                    "Couldn't add game",
                                    "Could not add the game. Try again.",
                                ),
                            );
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
        self.lib.store_warning = None;
        self.lib.refresh_all_deadline = self.clock_secs_now() + REFRESH_ALL_DEADLINE_SECS;
        self.lib.refresh_error = None;
        self.lib.library_error = None;
        self.answers.clear("library-refresh");
        self.refreshing = true;
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.lib.refresh_request = self.lib.refresh_request.wrapping_add(1);
            let request = self.lib.refresh_request;
            self.call_current_host(
                METHOD_LIBRARY_REFRESH_ALL,
                json!({}),
                move |s, res: Result<LibraryRefreshAllReply, String>| {
                    if !s.lib.refresh_all_active || s.lib.refresh_request != request {
                        return;
                    }
                    let reply = match res {
                        Ok(reply) if reply.ok => reply,
                        Ok(_) => {
                            return s.refresh_failed(
                                "Couldn't refresh",
                                "Unable to refresh the library.".into(),
                            );
                        }
                        Err(err) => return s.refresh_failed("Couldn't refresh", err),
                    };
                    if reply.store_checks_after > s.lib.store_checks_after {
                        s.lib.store_checks_after = reply.store_checks_after;
                        if s.lib
                            .store_status
                            .first()
                            .is_some_and(|check| check.check_sequence <= reply.store_checks_after)
                        {
                            s.lib.store_status.clear();
                        }
                    }
                    if s.lib.update_store_checks(reply.stores) {
                        s.settle_late_store_check();
                    }
                    s.images.borrow_mut().evict_room(CacheRoom::Library);
                    s.call_current_host(
                        METHOD_LIBRARY_GET,
                        json!({}),
                        move |s, res: Result<LibraryPayload, String>| {
                            if !s.lib.refresh_all_active || s.lib.refresh_request != request {
                                s.apply_late_library(res);
                                return;
                            }
                            match res {
                                Ok(lib) => {
                                    s.lib.refresh_all_active = false;
                                    s.refreshing = false;
                                    if !s.apply_library(lib) {
                                        s.answer_store_sync();
                                    }
                                }
                                Err(err) => s.refresh_failed("Couldn't refresh", err),
                            }
                        },
                    );
                },
            );
            return;
        }
        self.lib.refresh_all_active = false;
        self.refreshing = false;
    }

    pub(crate) fn answer_store_sync(&mut self) {
        let failed: Vec<_> = self
            .lib
            .store_status
            .iter()
            .filter(|store| {
                matches!(
                    store.check_code.as_deref(),
                    Some("scan_failed" | "probe_failed")
                ) || store
                    .detail
                    .as_deref()
                    .is_some_and(|detail| detail.contains("Scan unavailable"))
            })
            .map(|store| {
                if store.display_name.is_empty() {
                    crate::library_look::store_display_name(&store.store)
                } else {
                    store.display_name.clone()
                }
            })
            .collect();
        if let Some(first) = failed.first() {
            let words = if failed.len() == 1 {
                format!("Retry {first}")
            } else {
                format!("Retry {first} + {}", failed.len() - 1)
            };
            let reason = format!("Couldn’t sync {}. Retry refresh.", failed.join(", "));
            self.lib.store_warning = Some(reason.clone());
            self.answers
                .stage("library-refresh", Answer::failed(&words, reason));
        } else {
            self.lib.store_warning = None;
            self.answers.clear("library-refresh");
        }
    }

    fn refresh_failed(&mut self, words: &str, reason: String) {
        self.refreshing = false;
        self.lib.refresh_all_active = false;
        self.lib.refresh_error = Some(reason.clone());
        self.answers
            .stage("library-refresh", Answer::failed(words, reason));
    }

    pub fn launch_game_held(&mut self, id: &str) {
        let title = self
            .games
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.title.clone())
            .unwrap_or_else(|| id.to_string());
        if self.primary_blocked(id) {
            return;
        }
        if let Err(say) = press_outcome(self.is_game_held(id), &title) {
            self.game_failed(id, "Couldn't start", say);
            return;
        }
        self.lib.game_holds.insert(
            id.to_string(),
            GameHoldEntry {
                kind: GameHold::Starting,
                release_at: None,
            },
        );
        self.answers.clear(&format!("game:{id}"));
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            let_a_started_game_come_forward();
            let gid = id.to_string();
            self.game_page
                .pending_actions
                .insert(gid.clone(), crate::game_actions::PrimaryActionKind::Play);
            self.call_current_host(
                METHOD_GAME_LAUNCH,
                json!({ "id": gid }),
                move |s, mut res: Result<exo_rpc::LaunchResponse, String>| {
                    s.game_page.pending_actions.remove(&gid);
                    if let Ok(r) = &mut res {
                        s.apply_action_queue(&gid, r);
                    }
                    match res {
                        Ok(r) if r.ok => {
                            let_a_started_game_come_forward();
                            s.clear_requirements(&gid);
                            let release_at = s.clock_secs_now() + 1.5;
                            s.lib.game_holds.insert(
                                gid,
                                GameHoldEntry {
                                    kind: GameHold::Starting,
                                    release_at: Some(release_at),
                                },
                            );
                        }
                        Ok(r) if r.needs_dependencies && !r.missing_dependencies.is_empty() => {
                            s.lib.game_holds.remove(&gid);
                            s.offer_requirements(gid, r.missing_dependencies);
                        }
                        Ok(r) => {
                            s.lib.game_holds.remove(&gid);
                            let msg = r
                                .message
                                .filter(|m| !m.trim().is_empty())
                                .unwrap_or_else(|| "Could not start the game. Try again.".into());
                            s.game_failed(&gid, "Couldn't start", msg);
                        }
                        Err(e) => {
                            eprintln!("game.launch failed: {e}");
                            s.lib.game_holds.remove(&gid);
                            s.game_failed(
                                &gid,
                                "Couldn't start",
                                "Could not start the game. Try again.",
                            );
                        }
                    }
                },
            );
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
        self.lib.last_tick_secs = now;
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
        if self.lib.refresh_all_active {
            if now >= self.lib.refresh_all_deadline {
                self.refresh_failed(
                    "Refresh timed out",
                    "The library took too long to refresh. Try again.".into(),
                );
                changed = true;
            } else {
                schedule(self.lib.refresh_all_deadline);
            }
        }
        if self.lib.pane_art_due_secs > 0.0 {
            if now >= self.lib.pane_art_due_secs && self.lib.pane_art_pending_id.is_some() {
                self.settle_pane_art();
                changed = true;
            } else if self.lib.pane_art_pending_id.is_some() {
                schedule(self.lib.pane_art_due_secs);
            }
        }
        if let Some(ref msg) = self.game_page.status_msg {
            if now >= msg.expires_at_s {
                self.game_page.status_msg = None;
                changed = true;
            } else {
                schedule(msg.expires_at_s);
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
        self.refresh_library_all();
    }
}

pub fn handle_library_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.room != Room::Library {
        return false;
    }

    let modal_blocked = s.settings_open
        || s.downloads.open
        || s.media.captures_ui.open
        || s.context_menu.is_some()
        || s.open_dropdown.is_some()
        || s.library_more_open
        || s.library_add_open
        || s.key_modal_open
        || s.palette_open
        || s.lib.folder_edit.is_some()
        || s.game_page.launch_opts_editing
        || s.game_page_sheet_open()
        || s.game_settings_draft()
        || s.game_settings_typing(tx);
    if modal_blocked {
        return false;
    }

    if ev.is_command('f') && !ev.mods.shift && !ev.mods.alt {
        s.library_search_open = true;
        tx.focus_when_shown("library-search-input", false);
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

    let focused_key = tx.focused().map(str::to_string);
    let in_search = focused_key.as_deref() == Some("library-search-input");
    let in_grid = s.browsing_games() && !s.lib.grouped;
    let focused_game = focused_key.as_deref().and_then(|k| {
        k.strip_prefix("grid-tile-")
            .or_else(|| k.strip_prefix("tile-"))
    });
    if ev.key == Key::Enter
        && (ev.mods.ctrl || ev.mods.cmd)
        && !ev.mods.alt
        && !ev.mods.shift
        && s.browsing_games()
        && focused_game.is_some()
    {
        crate::library::quick_play::quick_play(s, tx);
        return true;
    }
    if s.game_overview_visible() {
        if matches!(ev.key, Key::Escape | Key::Backspace) {
            return s.dismiss_top_layer_tx(tx);
        }
        if matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("p"))
            && ev.mods == rune::Mods::default()
            && let Some(id) = s.selected_game_id.clone()
        {
            s.toggle_pin_game(&id);
            return true;
        }
        if ev.mods == rune::Mods::default() && matches!(ev.key, Key::PageUp | Key::PageDown) {
            tx.scroll_page("gp2-scroll", if ev.key == Key::PageDown { 1 } else { -1 });
            return true;
        }
        return false;
    }

    if ev.key == Key::Escape {
        if !s.library_search.text.is_empty() {
            s.library_search.text.clear();
            s.library_search.sync_invariants();
            return true;
        }
        if s.library_all_games || s.library_show_hidden || s.lib.filter.active() {
            s.leave_all_games(tx);
            return true;
        }
        return false;
    }

    if ev.mods == rune::Mods::default()
        && !s.settings_open
        && !s.downloads.open
        && !s.media.captures_ui.open
        && crate::typecast::active(s)
        && crate::typecast::arrow(s, &ev.key, tx)
    {
        return true;
    }

    if ev.key == Key::Enter
        && ev.mods == rune::Mods::default()
        && in_grid
        && !s.settings_open
        && !s.media.captures_ui.open
        && !s.downloads.open
        && let Some(id) = focused_key
            .as_deref()
            .and_then(|key| key.strip_prefix("grid-tile-"))
    {
        if s.lib.selecting {
            s.toggle_pick_game(id, false);
        } else {
            s.select_game_in_library(id, Some(tx));
        }
        return true;
    }

    if in_grid
        && !in_search
        && !ev.mods.alt
        && matches!(ev.key, Key::Up | Key::Down | Key::Left | Key::Right)
    {
        return false;
    }

    let focused_folder = match focused_key.as_deref() {
        Some(key) => key.strip_prefix("folder-row-"),
        None => s.lib.focused_folder_id.as_deref(),
    };
    let on_library_row =
        focused_key.is_none() || focused_game.is_some() || focused_folder.is_some();
    if on_library_row
        && ev.mods.alt
        && !ev.mods.ctrl
        && !ev.mods.cmd
        && matches!(ev.key, Key::Up | Key::Down)
    {
        let delta = if ev.key == Key::Up { -1 } else { 1 };
        if let Some(fid) = focused_folder.map(str::to_owned) {
            s.move_folder(&fid, delta);
            tx.focus_when_shown(format!("folder-row-{fid}"), true);
            s.lib.focused_folder_id = Some(fid);
            return true;
        }
        if let Some(gid) = focused_game
            .map(str::to_owned)
            .or_else(|| s.selected_game_id.clone())
            && s.is_pinned_game(&gid)
        {
            s.move_pinned_game(&gid, delta);
            if let Some(key) = focused_key {
                tx.focus_when_shown(key, true);
            }
            return true;
        }
    }

    if !in_search && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt {
        if let Key::Text(ref t) = ev.key
            && (t == "p" || t == "P")
            && focused_key
                .as_deref()
                .is_none_or(|k| k.starts_with("tile-") || k.starts_with("grid-tile-"))
            && focused_folder.is_none()
            && let Some(id) = focused_game
                .map(str::to_owned)
                .or_else(|| crate::library::home_active_id(s))
        {
            s.toggle_pin_game(&id);
            return true;
        }

        if matches!(ev.key, Key::Left | Key::Right) && on_library_row {
            if let Some(fid) = focused_folder.map(str::to_owned) {
                let collapse = ev.key == Key::Left;
                s.set_folder_collapsed(&fid, collapse);
                return true;
            }
            if ev.key == Key::Right
                && s.lib.grouped
                && let Some(gid) = focused_game
                    .map(str::to_owned)
                    .or_else(|| crate::library::home_active_id(s))
            {
                s.select_game_in_library(&gid, Some(tx));
                return true;
            }
            if ev.key == Key::Left
                && let Some(gid) = focused_game.or(s.selected_game_id.as_deref())
                && let Some(fid) = s.folder_for_game(gid)
            {
                s.lib.focused_folder_id = Some(fid.clone());
                tx.focus_when_shown(format!("folder-row-{fid}"), true);
                tx.scroll_into_view(format!("folder-row-{fid}"));
                return true;
            }
        }
    }

    let navigate = matches!(
        ev.key,
        Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown
    ) && !ev.mods.alt
        && on_library_row
        && (!in_search || matches!(ev.key, Key::Up | Key::Down));
    let enter = ev.key == Key::Enter
        && ev.mods == rune::Mods::default()
        && focused_key.as_deref().is_none_or(|key| {
            key == "play-selected"
                || key == "library-search-input"
                || key.starts_with("tile-")
                || key.starts_with("folder-row-")
        });
    let typed = match &ev.key {
        Key::Text(t)
            if !in_search && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && on_library_row =>
        {
            t.chars()
                .next()
                .filter(|c| c.len_utf8() == t.len() && c.is_alphanumeric())
        }
        _ => None,
    };
    if !navigate && !enter && typed.is_none() {
        return false;
    }
    let rows = if in_grid {
        s.visible_indices()
            .map(crate::library::NavRow::Game)
            .collect()
    } else {
        crate::library::visible_nav_rows(s)
    };
    if rows.is_empty() {
        return false;
    }
    if let Some(ch) = typed {
        s.library_search_open = true;
        s.library_search.text.push(ch);
        s.library_search.sync_invariants();
        s.library_search.set_caret(s.library_search.text.len());
        tx.focus_when_shown("library-search-input", false);
        return true;
    }
    if navigate {
        let cur = if let Some(fid) = focused_folder {
            rows.iter()
                .position(|r| matches!(r, crate::library::NavRow::Folder(id) if id == fid))
        } else {
            focused_game
                .or(s.selected_game_id.as_deref())
                .and_then(|gid| {
                    rows.iter().position(
                        |r| matches!(r, crate::library::NavRow::Game(i) if s.games[*i].id == gid),
                    )
                })
        };

        let last = rows.len() - 1;
        let next = match (cur, &ev.key) {
            (None, _) => 0,
            (Some(c), Key::Down) => (c + 1).min(last),
            (Some(c), Key::Up) => c.saturating_sub(1),
            (Some(c), Key::PageDown) => (c + 8).min(last),
            (Some(c), Key::PageUp) => c.saturating_sub(8),
            (Some(_), Key::Home) => 0,
            _ => last,
        };
        if Some(next) == cur {
            return matches!(ev.key, Key::Up | Key::Down);
        }
        match &rows[next] {
            crate::library::NavRow::Folder(fid) => {
                s.lib.focused_folder_id = Some(fid.clone());
                tx.focus_when_shown(format!("folder-row-{fid}"), true);
                tx.scroll_into_view(format!("folder-row-{fid}"));
            }
            crate::library::NavRow::Game(i) => {
                let gid = s.games[*i].id.clone();
                s.select_game_in_library_deferred(&gid, Some(tx));
                let prefix = if in_grid { "grid-tile" } else { "tile" };
                let key = format!("{prefix}-{gid}");
                tx.focus_when_shown(key.clone(), true);
                tx.scroll_into_view(key);
            }
        }
        return true;
    }

    if enter {
        if let Some(fid) = focused_folder.map(str::to_owned) {
            s.toggle_folder_collapsed(&fid);
            return true;
        }
        if let Some(id) = crate::library::home_active_id(s) {
            if let Some(tile_id) = focused_game
                && s.lib.grouped
            {
                if s.lib.selecting {
                    s.toggle_pick_game(tile_id, false);
                } else {
                    s.select_game_in_library(tile_id, Some(tx));
                }
                return true;
            }
            if crate::typecast::active(s) || (in_search && !s.lib.selecting) {
                let target = if in_search {
                    rows.iter()
                        .find_map(|row| match row {
                            crate::library::NavRow::Game(i) => Some(s.games[*i].id.clone()),
                            _ => None,
                        })
                        .unwrap_or(id)
                } else {
                    id
                };
                s.select_game_in_library(&target, Some(tx));
            } else if s.lib.selecting {
                s.toggle_pick_game(&id, false);
            } else {
                crate::library::launch_or_install(s, &id);
            }
            return true;
        }
    }

    false
}

#[cfg(windows)]
fn let_a_started_game_come_forward() {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
            windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_candidates_follow_cover_edits_and_store_rematches_for_the_same_game() {
        let state = LibraryExtraState::default();
        let mut game = Game {
            id: "local:42".into(),
            ..Default::default()
        };
        assert!(state.portrait_sources(&game).is_empty());
        game.cover_url = Some("https://covers.exo-launcher.local/custom_42.jpg".into());
        game.art_revision = Some(1);
        assert!(state.portrait_sources(&game)[0].url.ends_with("?rev=1"));
        game.art_revision = Some(2);
        assert!(state.portrait_sources(&game)[0].url.ends_with("?rev=2"));
        game.cover_url = None;
        game.launch_target = Some("StEaM://runGameId/412".into());
        assert!(
            state
                .portrait_sources(&game)
                .iter()
                .any(|c| c.url.contains("/apps/412/"))
        );
        game.launch_target = Some("steam://launch/876".into());
        let next = state.portrait_sources(&game);
        assert!(next.iter().any(|c| c.url.contains("/apps/876/")));
        assert!(!next.iter().any(|c| c.url.contains("412")));
    }

    #[test]
    fn a_refresh_the_host_never_answers_ends_with_the_retry_banner() {
        let mut s = AppState::with_demo_games();
        s.lib.refresh_all_active = true;
        s.lib.refresh_all_deadline = REFRESH_ALL_DEADLINE_SECS;
        s.refreshing = true;

        s.tick_library_with_tx(REFRESH_ALL_DEADLINE_SECS - 1.0, None);
        assert!(s.lib.refresh_all_active);
        assert!(s.lib.refresh_error.is_none());

        assert!(s.tick_library_with_tx(REFRESH_ALL_DEADLINE_SECS, None));
        assert!(!s.lib.refresh_all_active);
        assert!(!s.refreshing);
        assert!(s.lib.refresh_error.is_some());
    }

    #[test]
    fn title_punctuation_and_size_words_do_not_hide_a_literal_match() {
        let mut s = AppState::for_host_pipe();
        for quote in ["'", "’", ""] {
            for qualifier in ["Light", "Big", "Small", "Tiny", "Huge"] {
                for size in [None, Some(1), Some(100 * 1024 * 1024 * 1024)] {
                    let title = format!("Keeper{quote}s {qualifier} Star");
                    s.games = vec![Game {
                        id: "steam:17".into(),
                        title: title.clone(),
                        installed: true,
                        size_bytes: size,
                        ..Default::default()
                    }];
                    s.bump_library_revision();
                    for q in [
                        "Keeper's",
                        "Keeper’s",
                        "keepers",
                        &title,
                        &format!("Keepers {qualifier} Star"),
                    ] {
                        s.library_search.text = q.into();
                        assert_eq!(
                            s.library_snapshot().filtered_indices,
                            [0],
                            "{q} in {title}, {size:?}"
                        );
                        assert_eq!(
                            s.library_snapshot().view_tiles,
                            [0],
                            "{q} in {title}, {size:?}"
                        );
                    }
                    s.library_search.text = "keepers over 4 hours".into();
                    assert!(s.library_snapshot().view_tiles.is_empty());
                    s.library_search.text = "keepers under 4 hours".into();
                    assert_eq!(s.library_snapshot().view_tiles, [0]);
                }
            }
        }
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
    fn escape_leaves_all_games_like_the_back_button() {
        let mut s = AppState::with_demo_games();
        s.room = crate::state::Room::Library;
        s.library_all_games = true;
        s.library_show_hidden = true;
        s.lib.filter = LibraryFilter::Installed.into();
        s.lib.grouped = true;
        assert!(s.dismiss_top_layer());
        assert!(!s.library_all_games);
        assert!(!s.library_show_hidden);
        assert_eq!(s.lib.filter, LibraryFilter::All.into());
        assert!(!s.lib.grouped);
        assert!(s.lib.game_return.is_none());
    }

    #[test]
    fn type_to_find_and_escape_leave_the_library_and_row_order_intact() {
        for grouped in [false, true] {
            for ch in ['A', '6', 'é', '界'] {
                let mut s = AppState::with_demo_games();
                s.open_all_games();
                s.lib.grouped = grouped;
                let pin = s.games[2].id.clone();
                s.toggle_pin_game(&pin);
                let order = s.library_snapshot().view_tiles.clone();
                let revision = s.library_revision;
                let mut rt = rune::Runtime::new(
                    s,
                    crate::shell::view,
                    (1280.0, 800.0),
                    rune::Env::new(true, 1.0),
                );
                rt.update(|s, tx| {
                    assert!(handle_library_key(s, &Key::Text(ch.to_string()).into(), tx));
                    assert_eq!(s.library_search.text, ch.to_string());
                    let filtered = s.library_snapshot();
                    assert!(filtered.view_tiles.iter().all(|i| order.contains(i)));
                    assert!(handle_library_key(s, &Key::Escape.into(), tx));
                    assert!(s.library_search.text.is_empty());
                    assert_eq!(s.library_snapshot().view_tiles, order);
                    assert_eq!(s.library_revision, revision);
                });
            }
        }
    }

    #[tear_pbt::test(runs = 128)]
    fn selection_stays_in_visible_order_across_filters_and_shift_ranges() {
        use tear_pbt::prelude::*;

        property(r#gen::vec(r#gen::u8_range(0..=15), 1..=24), |_, steps| {
            let mut s = AppState::with_demo_games();
            s.enter_select_mode();
            s.settings.hidden_games = vec![s.games[1].id.clone()];
            s.settings.ui_prefs.insert(
                FAVORITES_PREF.into(),
                json!([" DEMO:CS2 ", "demo:bg3", null, "demo:BG3", "demo:elden"]),
            );
            s.bump_library_revision();
            let mut picked = HashSet::new();
            let mut anchor: Option<String> = None;
            for op in steps {
                match op {
                    0 => s.set_library_filter(LibraryFilter::All),
                    1 => s.set_library_filter(LibraryFilter::Installed),
                    2 => s.set_library_filter(LibraryFilter::Store("Steam".into())),
                    3 => s.set_library_filter(LibraryFilter::Favorites),
                    4 => s.library_show_hidden = !s.library_show_hidden,
                    5 => {
                        s.library_search.text = if s.library_search.text.is_empty() {
                            "e".into()
                        } else {
                            String::new()
                        }
                    }
                    _ => {}
                }
                let pins = s.pinned_games();
                let visible: Vec<_> = s
                    .library_snapshot()
                    .view_tiles
                    .iter()
                    .map(|&i| &s.games[i])
                    .filter(|g| {
                        let f = &s.lib.filter;
                        (!f.installed || g.installed)
                            && (!f.pinned || pins.iter().any(|p| p.eq_ignore_ascii_case(&g.id)))
                            && f.store
                                .as_ref()
                                .is_none_or(|name| g.store_display() == name)
                    })
                    .map(|g| g.id.clone())
                    .collect();
                if op == 6 {
                    s.pick_all_visible();
                    picked = visible.iter().cloned().collect();
                } else if op >= 7 {
                    let id = &s.games[usize::from(op - 7) % 4].id.clone();
                    let shift = op >= 11;
                    s.toggle_pick_game(id, shift);
                    if let Some(to) = visible.iter().position(|x| x == id) {
                        let from = visible.iter().position(|x| Some(x) == anchor.as_ref());
                        if shift && let Some(from) = from {
                            picked.extend(visible[from.min(to)..=from.max(to)].iter().cloned());
                        } else {
                            anchor = Some(id.clone());
                            if !picked.insert(id.clone()) {
                                picked.remove(id);
                            }
                        }
                    }
                }
                let (games, total) = s.picked_visible_games();
                assert_eq!(total, visible.len());
                assert_eq!(s.lib.picked, picked);
                assert_eq!(s.lib.pick_anchor, anchor);
                assert!(
                    games
                        .iter()
                        .map(|g| &g.id)
                        .eq(visible.iter().filter(|id| picked.contains(*id)))
                );
                assert!(
                    games
                        .iter()
                        .all(|g| s.games.iter().any(|original| std::ptr::eq(*g, original)))
                );
            }
        })
        .example(vec![7, 13, 1, 6, 4, 8, 0, 4, 3, 11, 2, 5, 14])
        .check();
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
    fn pane_art_debounce_flushes_after_debounce() {
        let mut s = AppState::with_demo_games();
        s.schedule_pane_art("demo:elden".into(), None);
        assert_eq!(s.lib.pane_art_pending_id.as_deref(), Some("demo:elden"));
        assert!(!s.tick_library(0.03));
        assert_eq!(s.lib.pane_art_pending_id.as_deref(), Some("demo:elden"));
        assert!(s.tick_library(0.06));
        assert!(s.lib.pane_art_pending_id.is_none());
        assert_eq!(s.lib.pane_art_due_secs, 0.0);
        assert_eq!(s.lib.pane_art_ready_id.as_deref(), Some("demo:elden"));
    }

    #[test]
    fn keyboard_shortcuts_pin_toggle_folders_rename_and_undo_delete() {
        let mut s = AppState::with_demo_games();
        s.room = Room::Library;
        let gid = s.games[0].id.clone();
        s.select_game_in_library(&gid, None);
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();

        let press_p = KeyEvent {
            key: Key::Text("p".into()),
            mods: rune::Mods::default(),
        };
        rt.update(|st, tx| assert!(handle_library_key(st, &press_p, tx)));
        assert!(rt.state.is_pinned_game(&gid), "P pins focused game");
        rt.update(|st, tx| assert!(handle_library_key(st, &press_p, tx)));
        assert!(!rt.state.is_pinned_game(&gid), "P unpins focused game");

        rt.update(|st, tx| {
            st.start_new_folder(Some(gid.clone()), Some(tx));
            st.lib.folder_name_edit.text = "   ".into();
            st.lib.folder_name_edit.sync_invariants();
            assert!(
                !st.commit_folder_edit(),
                "empty folder name must be refused"
            );
            st.lib.folder_name_edit.text = "RPG".into();
            st.lib.folder_name_edit.sync_invariants();
            assert!(st.commit_folder_edit());
        });
        let fid = rt.state.library_folders()[0].id.clone();
        assert_eq!(
            rt.state.folder_for_game(&gid).as_deref(),
            Some(fid.as_str())
        );

        rt.state.lib.focused_folder_id = Some(fid.clone());
        let left = KeyEvent {
            key: Key::Left,
            mods: rune::Mods::default(),
        };
        let right = KeyEvent {
            key: Key::Right,
            mods: rune::Mods::default(),
        };
        rt.update(|st, tx| assert!(handle_library_key(st, &left, tx)));
        assert!(
            rt.state.library_folders()[0].collapsed,
            "Left closes folder"
        );
        rt.update(|st, tx| assert!(handle_library_key(st, &right, tx)));
        assert!(
            !rt.state.library_folders()[0].collapsed,
            "Right opens folder"
        );

        rt.state.delete_folder(&fid);
        assert!(rt.state.library_folders().is_empty());
        assert!(
            rt.state.lib.last_deleted_folder.is_some(),
            "deleting a folder keeps Undo available"
        );
        rt.state.undo_delete_folder();
        assert_eq!(rt.state.library_folders().len(), 1);
        assert_eq!(rt.state.library_folders()[0].name, "RPG");
        assert_eq!(
            rt.state.folder_for_game(&gid).as_deref(),
            Some(fid.as_str())
        );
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
            assert!(!handle_library_key(
                st,
                &KeyEvent {
                    key: Key::Escape,
                    mods: rune::Mods::default(),
                },
                tx
            ));
        });
        assert!(rt.state.library_search.text.is_empty());

        rt.update(|st, _| {
            st.library_search.text = "cyber".into();
            st.library_search.sync_invariants();
            st.lib.filter = LibraryFilter::Installed.into();
        });
        let escape = KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        };
        rt.update(|st, tx| assert!(handle_library_key(st, &escape, tx)));
        assert!(rt.state.library_search.text.is_empty());
        assert_eq!(rt.state.lib.filter, LibraryFilter::Installed.into());

        rt.update(|st, tx| assert!(handle_library_key(st, &escape, tx)));
        assert_eq!(rt.state.lib.filter, LibraryFilter::All.into());
    }

    #[derive(Clone, Debug)]
    enum LibOp {
        PinToggle(usize),
        MovePin(usize, bool),
        ReorderPin(usize, usize),
        CreateFolder(String, Option<usize>),
        RenameFolder(usize, String),
        MoveGameToFolder(usize, usize),
        RemoveGameFromFolder(usize),
        ToggleFolderCollapsed(usize),
        MoveFolder(usize, bool),
        ReorderFolder(usize, usize),
        DeleteFolder(usize),
        UndoDelete,
    }

    fn lib_op_strategy() -> impl proptest::strategy::Strategy<Value = LibOp> {
        use proptest::prelude::*;
        prop_oneof![
            (0usize..10).prop_map(LibOp::PinToggle),
            (0usize..10, any::<bool>()).prop_map(|(i, up)| LibOp::MovePin(i, up)),
            (0usize..10, 0usize..10).prop_map(|(i, dst)| LibOp::ReorderPin(i, dst)),
            ("[A-Za-z0-9 ]{0,12}", prop::option::of(0usize..10))
                .prop_map(|(name, g)| LibOp::CreateFolder(name, g)),
            (0usize..6, "[A-Za-z0-9 ]{0,12}").prop_map(|(f, name)| LibOp::RenameFolder(f, name)),
            (0usize..10, 0usize..6).prop_map(|(g, f)| LibOp::MoveGameToFolder(g, f)),
            (0usize..10).prop_map(LibOp::RemoveGameFromFolder),
            (0usize..6).prop_map(LibOp::ToggleFolderCollapsed),
            (0usize..6, any::<bool>()).prop_map(|(f, up)| LibOp::MoveFolder(f, up)),
            (0usize..6, 0usize..6).prop_map(|(f, dst)| LibOp::ReorderFolder(f, dst)),
            (0usize..6).prop_map(LibOp::DeleteFolder),
            Just(LibOp::UndoDelete),
        ]
    }

    fn assert_pins_and_folders_invariants(s: &AppState) {
        let pins = s.pinned_games();
        let folders = s.library_folders();
        let mut seen: HashSet<String> = HashSet::new();
        for p in &pins {
            assert!(
                seen.insert(p.to_ascii_lowercase()),
                "duplicate pin {p} in {pins:?}"
            );
        }
        let mut seen_fids: HashSet<String> = HashSet::new();
        for f in &folders {
            assert!(!f.id.trim().is_empty(), "folder id must be non-empty");
            assert!(!f.name.trim().is_empty(), "folder name must be non-empty");
            assert!(
                seen_fids.insert(f.id.to_ascii_lowercase()),
                "duplicate folder id {}",
                f.id
            );
            for gid in &f.game_ids {
                assert!(
                    seen.insert(gid.to_ascii_lowercase()),
                    "game {gid} appears in both Pinned or multiple folders: pins={pins:?} folders={folders:?}"
                );
            }
        }
        let known: HashSet<String> = s.games.iter().map(|g| g.id.to_ascii_lowercase()).collect();
        let mut placed: Vec<String> = Vec::new();
        for p in &pins {
            if known.contains(&p.to_ascii_lowercase()) {
                placed.push(p.to_ascii_lowercase());
            }
        }
        for f in &folders {
            for gid in &f.game_ids {
                if known.contains(&gid.to_ascii_lowercase()) {
                    placed.push(gid.to_ascii_lowercase());
                }
            }
        }
        for g in &s.games {
            let low = g.id.to_ascii_lowercase();
            if !seen.contains(&low) {
                placed.push(low);
            }
        }
        let mut uniq = placed.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(
            uniq.len(),
            placed.len(),
            "no game duplicated across sections"
        );
        assert_eq!(uniq.len(), s.games.len(), "no game lost across sections");
    }

    #[test]
    fn pins_and_folders_property_invariants_and_json_round_trip() {
        use proptest::prelude::*;
        let mut runner =
            proptest::test_runner::TestRunner::new(proptest::test_runner::Config::with_cases(128));
        let strat = prop::collection::vec(lib_op_strategy(), 1..48);
        runner
            .run(&strat, |ops| {
                let mut s = AppState::with_demo_games();
                s.games.truncate(8);
                s.settings
                    .ui_prefs
                    .insert(FAVORITES_PREF.into(), json!(["ghost:unknown-pin"]));
                s.settings.ui_prefs.insert(
                    FOLDERS_PREF.into(),
                    json!([{
                        "id": "seed-folder",
                        "name": "Seed",
                        "gameIds": ["ghost:unknown-folder-game"],
                        "collapsed": false
                    }]),
                );
                s.bump_library_revision();

                for op in ops {
                    let game_count = s.games.len();
                    match op {
                        LibOp::PinToggle(gi) => {
                            let id = s.games[gi % game_count].id.clone();
                            s.toggle_pin_game(&id);
                        }
                        LibOp::MovePin(pi, up) => {
                            let pins = s.pinned_games();
                            if !pins.is_empty() {
                                let id = pins[pi % pins.len()].clone();
                                s.move_pinned_game(&id, if up { -1 } else { 1 });
                            }
                        }
                        LibOp::ReorderPin(pi, dst) => {
                            let pins = s.pinned_games();
                            if !pins.is_empty() {
                                let id = pins[pi % pins.len()].clone();
                                s.reorder_pinned_game(&id, dst);
                            }
                        }
                        LibOp::CreateFolder(name, move_g) => {
                            let gid = move_g.map(|i| s.games[i % game_count].id.clone());
                            s.start_new_folder(gid, None);
                            s.lib.folder_name_edit.text = name.clone();
                            s.lib.folder_name_edit.sync_invariants();
                            let committed = s.commit_folder_edit();
                            prop_assert_eq!(committed, !name.trim().is_empty());
                            if !committed {
                                s.cancel_folder_edit();
                            }
                        }
                        LibOp::RenameFolder(fi, name) => {
                            let folders = s.library_folders();
                            if !folders.is_empty() {
                                let fid = folders[fi % folders.len()].id.clone();
                                s.start_rename_folder(&fid, None);
                                s.lib.folder_name_edit.text = name.clone();
                                s.lib.folder_name_edit.sync_invariants();
                                let committed = s.commit_folder_edit();
                                prop_assert_eq!(committed, !name.trim().is_empty());
                                if !committed {
                                    s.cancel_folder_edit();
                                }
                            }
                        }
                        LibOp::MoveGameToFolder(gi, fi) => {
                            let folders = s.library_folders();
                            if !folders.is_empty() {
                                let gid = s.games[gi % game_count].id.clone();
                                let fid = folders[fi % folders.len()].id.clone();
                                s.move_game_to_folder(&gid, &fid);
                            }
                        }
                        LibOp::RemoveGameFromFolder(gi) => {
                            let gid = s.games[gi % game_count].id.clone();
                            s.remove_game_from_folder(&gid);
                        }
                        LibOp::ToggleFolderCollapsed(fi) => {
                            let folders = s.library_folders();
                            if !folders.is_empty() {
                                let fid = folders[fi % folders.len()].id.clone();
                                s.toggle_folder_collapsed(&fid);
                            }
                        }
                        LibOp::MoveFolder(fi, up) => {
                            let folders = s.library_folders();
                            if !folders.is_empty() {
                                let fid = folders[fi % folders.len()].id.clone();
                                s.move_folder(&fid, if up { -1 } else { 1 });
                            }
                        }
                        LibOp::ReorderFolder(fi, dst) => {
                            let folders = s.library_folders();
                            if !folders.is_empty() {
                                let fid = folders[fi % folders.len()].id.clone();
                                s.reorder_folder(&fid, dst);
                            }
                        }
                        LibOp::DeleteFolder(fi) => {
                            let folders = s.library_folders();
                            if !folders.is_empty() {
                                let fid = folders[fi % folders.len()].id.clone();
                                s.delete_folder(&fid);
                            }
                        }
                        LibOp::UndoDelete => {
                            s.undo_delete_folder();
                        }
                    }
                    assert_pins_and_folders_invariants(&s);
                }

                let prefs_json = serde_json::to_string(&s.settings.ui_prefs).expect("serialize");
                let restored_prefs: HashMap<String, Value> =
                    serde_json::from_str(&prefs_json).expect("deserialize");
                let (rt_pins, rt_folders) = normalize_pins_and_folders(
                    parse_pins_from_prefs(&restored_prefs),
                    parse_folders_from_prefs(&restored_prefs),
                );
                prop_assert_eq!(rt_pins, s.pinned_games());
                prop_assert_eq!(rt_folders, s.library_folders());
                Ok(())
            })
            .expect("pins and folders property tests pass");
    }

    #[test]
    fn unknown_ids_and_legacy_games_key_are_handled_without_errors() {
        let mut ui_prefs = HashMap::new();
        ui_prefs.insert(
            FAVORITES_PREF.into(),
            json!(["ghost:1", "demo:cyberpunk", "", "DEMO:CYBERPUNK"]),
        );
        ui_prefs.insert(
            FOLDERS_PREF.into(),
            json!([
                { "id": "f1", "name": "RPG", "games": ["demo:cyberpunk", "ghost:2", "demo:elden"], "collapsed": true },
                { "id": "f2", "name": "   ", "gameIds": ["demo:hades"] },
                "corrupt-entry"
            ]),
        );
        let (pins, folders) = normalize_pins_and_folders(
            parse_pins_from_prefs(&ui_prefs),
            parse_folders_from_prefs(&ui_prefs),
        );
        assert_eq!(pins, vec!["ghost:1", "demo:cyberpunk"]);
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].id, "f1");
        assert_eq!(folders[0].name, "RPG");
        assert!(folders[0].collapsed);
        assert_eq!(folders[0].game_ids, vec!["ghost:2", "demo:elden"]);
    }
}
