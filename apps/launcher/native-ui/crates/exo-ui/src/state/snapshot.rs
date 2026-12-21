use super::*;

fn refresh_group_history(card: &mut Game) {
    refresh_card_playtime(card);
    card.last_played_utc = card
        .variants
        .iter()
        .filter_map(|v| v.last_played_utc.as_deref())
        .max_by_key(|utc| parse_iso_utc_ms(utc))
        .map(str::to_owned);
}

fn refresh_card_playtime(card: &mut Game) {
    let mut total = 0_u64;
    for (i, source) in card.variants.iter().enumerate() {
        if source.store.eq_ignore_ascii_case("riot")
            || card.variants[..i]
                .iter()
                .any(|v| v.store.eq_ignore_ascii_case(&source.store))
        {
            continue;
        }
        let best = card.variants[i..]
            .iter()
            .filter(|v| v.store.eq_ignore_ascii_case(&source.store))
            .filter_map(|v| v.playtime_minutes)
            .max()
            .unwrap_or_default();
        total = total.saturating_add(best);
    }
    if let Some(primary) = card.variants.iter().find(|v| v.id == card.id) {
        card.playtime_seed_minutes = primary.playtime_seed_minutes;
        card.playtime_kind = if total == 0 {
            primary.playtime_kind
        } else {
            exo_rpc::PlaytimeKind::Exact
        };
        if total == 0 {
            total = primary.playtime_minutes.unwrap_or_default();
        }
    }
    card.playtime_minutes = total.min(i32::MAX as u64);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibrarySort {
    #[default]
    LastLaunched,
    Installed,
    Playtime,
    Title,
    Size,
    Store,
}

impl LibrarySort {
    pub const ALL: [Self; 6] = [
        Self::Title,
        Self::Installed,
        Self::LastLaunched,
        Self::Playtime,
        Self::Size,
        Self::Store,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Title => "name",
            Self::Installed => "installed",
            Self::LastLaunched => "recent",
            Self::Playtime => "played",
            Self::Size => "size",
            Self::Store => "store",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "installed" => Self::Installed,
            "recent" => Self::LastLaunched,
            "played" => Self::Playtime,
            "size" => Self::Size,
            "store" => Self::Store,
            _ => Self::Title,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Title => "Name",
            Self::Installed => "Installed first",
            Self::LastLaunched => "Last launched",
            Self::Playtime => "Time played",
            Self::Size => "Size",
            Self::Store => "Store",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LibrarySnapshotKey {
    revision: u64,
    games_len: usize,
    games_ptr: usize,
    sort: LibrarySort,
    show_tools: bool,
    show_hidden: bool,
    transfer_id: Option<String>,
    hidden: Vec<String>,
    recent: Vec<String>,
    search: String,
    pins: Option<serde_json::Value>,
    filters: crate::library_state::LibraryFilters,
    selected_source: Option<String>,
    preferred_sources: HashMap<String, String>,
}

#[derive(Clone, Copy, Debug)]
struct LibrarySource {
    store: &'static str,
    installed: bool,
}

#[derive(Clone, Debug)]
pub struct LibrarySnapshot {
    key: LibrarySnapshotKey,
    pub library_indices: Vec<usize>,
    /// The Library landing's games: installed ones, pins first, then most recently played first.
    pub landing_indices: Vec<usize>,
    /// Where in `landing_indices` the most recently played game sits: the Stage opens on it
    /// when nothing is selected, even with pins ahead of it in the strip.
    pub landing_front: usize,
    pub(crate) played_ms: Vec<i64>,
    pub(crate) recent_rank: Vec<usize>,
    pub hidden_indices: Vec<usize>,
    pin_order: Option<Vec<usize>>,
    pinned: Vec<bool>,
    sources: Vec<LibrarySource>,
    pub(crate) stores: Vec<&'static str>,
    matches: Option<Vec<usize>>,
    grid_order: std::cell::OnceCell<(Rc<[usize]>, u64)>,
    pub view_tiles: Vec<usize>,
    pub title_lower: Vec<String>,
    unquoted: Vec<Option<Box<str>>>,
    pub filtered_indices: Vec<usize>,
    pub title_sorted_indices: Vec<usize>,
}

impl LibrarySnapshot {
    pub(crate) fn visible_tiles(&self) -> &[usize] {
        self.matches.as_deref().unwrap_or(&self.view_tiles)
    }

    pub(crate) fn grid_order(&self) -> (Rc<[usize]>, u64) {
        use std::hash::{DefaultHasher, Hash, Hasher};

        self.grid_order
            .get_or_init(|| {
                let tiles = self.visible_tiles();
                let mut version = DefaultHasher::new();
                (self.key.revision, self.key.games_ptr, tiles).hash(&mut version);
                (Rc::from(tiles), version.finish())
            })
            .clone()
    }

    pub(crate) fn installed(&self, index: usize) -> bool {
        self.sources[index].installed
    }

    fn filter_tiles(&mut self, filters: &crate::library_state::LibraryFilters) {
        self.grid_order.take();
        self.key.filters.clone_from(filters);
        if !filters.active() {
            self.matches = None;
            return;
        }
        let matches = self.matches.get_or_insert_with(Vec::new);
        matches.clear();
        matches.extend(self.view_tiles.iter().copied().filter(|&i| {
            (!filters.installed || self.sources[i].installed)
                && (!filters.pinned || self.pinned.get(i) == Some(&true))
                && filters
                    .store
                    .as_deref()
                    .is_none_or(|store| self.sources[i].store == store)
        }));
    }

    fn update_view(&mut self, games: &[Game], search: &str, hidden: bool) {
        use crate::library_state::{
            included_titles, matches_parsed_query, parse_library_query, search_text,
        };

        search.clone_into(&mut self.key.search);
        self.key.show_hidden = hidden;
        let indices = if hidden {
            &self.hidden_indices
        } else {
            &self.library_indices
        };
        let lower = search_text(search.trim());
        if !lower.is_empty() && self.unquoted.is_empty() {
            self.unquoted.extend(self.title_lower.iter().map(|title| {
                (title.contains('\'') || title.contains('’'))
                    .then(|| search_text(title).into_boxed_str())
            }));
        }
        let title = |i: usize| self.unquoted[i].as_deref().unwrap_or(&self.title_lower[i]);
        self.filtered_indices.clear();
        if lower.is_empty() {
            self.filtered_indices.extend_from_slice(indices);
        } else {
            self.filtered_indices
                .extend(indices.iter().copied().filter(|&i| {
                    title(i).contains(&lower)
                        || included_titles(&games[i]).any(|name| search_text(name).contains(&lower))
                }));
        }
        self.view_tiles.clear();
        let parsed = parse_library_query(&lower);
        if parsed.is_empty() {
            let order = if hidden {
                indices
            } else {
                self.pin_order.as_ref().unwrap_or(indices)
            };
            self.view_tiles.extend_from_slice(order);
        } else if parsed.words.len() == 1 && parsed.words[0] == lower {
            self.view_tiles.extend_from_slice(&self.filtered_indices);
        } else {
            self.view_tiles.extend(indices.iter().copied().filter(|&i| {
                let matches = |name: &str| {
                    matches_parsed_query(&games[i], name, &parsed) || name.trim() == lower
                };
                matches(title(i))
                    || included_titles(&games[i]).any(|name| matches(&search_text(name)))
            }));
        }
    }
}

const MARKETPLACE_TITLES: &[&str] = &[
    "actor locker",
    "actorlocker",
    "auto footstep",
    "autofootstep",
    "async loading",
    "ai for npc",
    "metahuman",
    "unreal engine",
    "c++",
    "sequence manager",
    "montage sequence",
    "electric dreams",
    "code flow",
    "quixel",
    "megascan",
    "twinmotion",
    "lyra starter",
    "city sample",
    "content example",
    "starter content",
    "vehicle variety",
    "fab plugin",
    "unreal marketplace",
];

const EXACT_DROP_TITLES: &[&str] = &["discord", "epiconlineservices", "eosoverlay"];

const TOOL_TITLES: &[&str] = &["soundtrack", "dedicated server", "software development kit"];

fn has_word_demo(title: &str) -> bool {
    let bytes = title.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    bytes.windows(4).enumerate().any(|(i, part)| {
        part.eq_ignore_ascii_case(b"demo")
            && (i == 0 || !word(bytes[i - 1]))
            && (i + 4 == bytes.len() || !word(bytes[i + 4]))
    })
}

fn is_playable_library_game(game: &Game, lower: &str, show_tools: bool) -> bool {
    if game.is_add_portable || game.id == "local:add" {
        return false;
    }
    if !show_tools
        && (TOOL_TITLES.iter().any(|needle| lower.contains(needle)) || has_word_demo(&game.title))
    {
        return false;
    }
    let store = game.id.split_once(':').map_or("", |(store, _)| store);
    if store.eq_ignore_ascii_case("steam") {
        return true;
    }
    let mut packed = String::with_capacity(game.title.len());
    packed.extend(
        game.title
            .bytes()
            .filter(u8::is_ascii_alphanumeric)
            .map(|c| char::from(c.to_ascii_lowercase())),
    );
    static COMPACT: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
        MARKETPLACE_TITLES
            .iter()
            .map(|title| title.replace(' ', ""))
            .collect()
    });
    !EXACT_DROP_TITLES.contains(&packed.as_str())
        && !(store.eq_ignore_ascii_case("epic") && packed == "emergence")
        && !MARKETPLACE_TITLES
            .iter()
            .any(|needle| lower.contains(needle))
        && !COMPACT.iter().any(|needle| packed.contains(needle))
}

fn is_shelf_game(game: &Game, lower: &str, transfer_id: Option<&str>, show_tools: bool) -> bool {
    (game.installed || game.owned || game.store == "local" || is_installing_game(game, transfer_id))
        && is_playable_library_game(game, lower, show_tools)
}

pub fn parse_iso_utc_ms(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 10 || !s.is_ascii() {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let parse_digits = |slice: &str| -> Option<i64> {
        if slice.is_empty() || !slice.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        slice.parse().ok()
    };
    let year: i32 = parse_digits(&s[0..4])?.try_into().ok()?;
    let month: u32 = parse_digits(&s[5..7])?.try_into().ok()?;
    let day: u32 = parse_digits(&s[8..10])?.try_into().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let max_day = exo_rpc::local_time::days_in_month(year, month);
    if !(1..=max_day).contains(&day) {
        return None;
    }
    let days = exo_rpc::local_time::civil_to_days(year, month, day);
    if s.len() == 10 {
        return days.checked_mul(86_400_000);
    }
    if !matches!(bytes[10], b'T' | b't' | b' ') || s.len() < 19 {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let hour = parse_digits(&s[11..13])?;
    let min = parse_digits(&s[14..16])?;
    let sec = parse_digits(&s[17..19])?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&min) || !(0..=60).contains(&sec) {
        return None;
    }
    let mut rest = &s[19..];
    let mut ms: i64 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_len = after_dot.bytes().take_while(|b| b.is_ascii_digit()).count();
        let frac = &after_dot[..frac_len];
        if !frac.is_empty() {
            let mut scaled = 0i64;
            for idx in 0..3 {
                let digit = frac
                    .as_bytes()
                    .get(idx)
                    .map(|b| i64::from(b - b'0'))
                    .unwrap_or(0);
                scaled = scaled * 10 + digit;
            }
            ms = scaled;
        }
        rest = &after_dot[frac_len..];
    }
    let tz_offset_ms: i64 = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else if let Some(sign_byte) = rest.as_bytes().first().copied()
        && (sign_byte == b'+' || sign_byte == b'-')
    {
        let sign = if sign_byte == b'+' { 1i64 } else { -1i64 };
        let tz = &rest[1..];
        let (th, tm) = if let Some((h, m)) = tz.split_once(':') {
            (parse_digits(h)?, parse_digits(m)?)
        } else if tz.len() == 4 {
            (parse_digits(&tz[0..2])?, parse_digits(&tz[2..4])?)
        } else {
            return None;
        };
        if !(0..=23).contains(&th) || !(0..=59).contains(&tm) {
            return None;
        }
        sign.checked_mul(th.checked_mul(3600)?.checked_add(tm.checked_mul(60)?)?)?
            .checked_mul(1000)?
    } else {
        return None;
    };
    let day_ms = days.checked_mul(86_400_000)?;
    let time_ms = (hour * 3600 + min * 60 + sec).checked_mul(1000)?;
    day_ms
        .checked_add(time_ms)?
        .checked_add(ms)?
        .checked_sub(tz_offset_ms)
}

impl AppState {
    pub fn apply_library(&mut self, payload: LibraryPayload) -> bool {
        self.replace_library(payload, true)
    }

    pub(crate) fn apply_library_event(&mut self, payload: LibraryPayload) -> bool {
        self.replace_library(payload, false)
    }

    #[cfg(windows)]
    pub(crate) fn apply_late_library(&mut self, result: Result<LibraryPayload, String>) {
        if let Ok(payload) = result
            && payload.sequence != 0
        {
            self.apply_library_event(payload);
        }
    }

    fn replace_library(&mut self, payload: LibraryPayload, report: bool) -> bool {
        if !self.lib.accepts_library(&payload) {
            return false;
        }
        self.lib.library_sequence = payload.sequence;
        let player_changed = payload.account_revision != self.lib.account_revision;
        if player_changed {
            self.clear_player_page_data();
            self.lib.account_revision = payload.account_revision;
        }
        let old_selected = self.selected_game_id.clone();
        let old_open = self.current_open_game_id();
        let page_was_visible = self.game_overview_visible();
        let previous = std::mem::take(&mut self.games);
        let siblings = previous
            .iter()
            .find(|g| Some(&g.id) == old_selected.as_ref())
            .into_iter()
            .flat_map(|g| &g.variants)
            .map(|copy| &copy.id);
        self.games = payload
            .games
            .into_iter()
            .filter(|g| !g.is_add_portable)
            .collect();
        self.index_library_copies();
        self.remap_library_picks(&previous);
        self.recent_ids = payload.recent;
        if let Some(ids) = payload.queued_game_ids {
            self.install_queue
                .get_or_insert_with(Default::default)
                .queued_game_ids = ids;
        }
        if let Some(paused) = payload.paused_downloads {
            self.install_queue
                .get_or_insert_with(Default::default)
                .paused_downloads = paused;
        }
        let new_check = self.lib.update_store_checks(payload.stores);
        if new_check {
            self.settle_late_store_check();
        }
        let report_check = new_check
            && !self.refreshing
            && self.lib.library_error.is_none()
            && self.lib.refresh_error.is_none();
        if (report || report_check) && !self.lib.refresh_all_active {
            self.lib.refresh_error = None;
            self.answer_store_sync();
        }
        if let Some(p) = payload.progress {
            self.install_progress = p.is_active.then_some(p);
        }
        self.sync_any_game_running();
        self.bump_library_revision();
        if report {
            self.refreshing = self.lib.refresh_all_active;
        } else if !self.games.is_empty()
            && let Some(error) = self.lib.library_error.take()
        {
            self.lib.refresh_error = Some(error);
        }
        self.status = HostStatus::Connected;
        let surviving = old_open
            .iter()
            .chain(old_selected.iter())
            .chain(siblings)
            .find_map(|id| {
                let mapped = self.library_id(id);
                self.games
                    .iter()
                    .find(|g| g.id == mapped)
                    .map(|g| g.id.clone())
            });
        if let Some(id) = surviving {
            if let Some(previous) = &old_selected
                && previous != &id
            {
                self.remap_library_selection(previous, &id);
            }
            if self
                .game_page
                .selected_variant_id
                .as_ref()
                .is_some_and(|source| self.library_id(source) != id)
            {
                self.game_page.selected_variant_id = None;
            }
            self.reload_changed_copy(if player_changed { None } else { old_open });
        } else {
            self.game_page.draft_variant_id = None;
            self.game_page.selected_variant_id = None;
            let snap = self.library_snapshot();
            self.selected_game_id = snap
                .landing_indices
                .get(snap.landing_front)
                .map(|&i| self.games[i].id.clone())
                .or_else(|| crate::library::default_selection_id(self))
                .or_else(|| self.games.first().map(|g| g.id.clone()));
            if let Some(id) = self.selected_game_id.clone() {
                self.mark_pane_art_ready(&id);
                self.record_game_history(&id);
                self.load_game_page_data(&id);
            }
            if page_was_visible && old_selected.is_some() {
                self.restore_origin_after_page_removal();
            }
        }
        true
    }

    fn index_library_copies(&mut self) {
        self.lib.card_ids.clear();
        for game in &self.games {
            for copy in &game.variants {
                if !copy.id.is_empty() && !copy.id.eq_ignore_ascii_case(&game.id) {
                    self.lib
                        .card_ids
                        .insert(copy.id.to_ascii_lowercase(), game.id.clone());
                }
            }
        }
    }

    pub fn bump_library_revision(&mut self) {
        self.library_revision = self.library_revision.wrapping_add(1);
        *self.library_snapshot.borrow_mut() = None;
    }

    // A poll can run every frame. Update the aggregate where the game changes,
    // including late game.get replies, instead of walking the library on each poll.
    pub(crate) fn edit_game(
        &mut self,
        matches: impl Fn(&Game) -> bool,
        edit: impl FnOnce(&mut Game),
    ) {
        let Some(game) = self.games.iter_mut().find(|g| matches(g)) else {
            return;
        };
        let was_running = game.is_running;
        edit(game);
        if was_running != game.is_running {
            self.sync_any_game_running();
        }
        self.bump_library_revision();
    }

    pub(crate) fn edit_source_playtime(
        &mut self,
        id: &str,
        update: impl FnOnce(&str, u64, Option<u64>) -> (u64, exo_rpc::PlaytimeKind, Option<u64>),
    ) {
        let Some(card) = self.games.iter_mut().find(|card| {
            card.id.eq_ignore_ascii_case(id)
                || card.variants.iter().any(|v| v.id.eq_ignore_ascii_case(id))
        }) else {
            return;
        };
        if let Some(copy) = card
            .variants
            .iter_mut()
            .find(|v| v.id.eq_ignore_ascii_case(id))
        {
            let (minutes, kind, seed) = update(
                &copy.store,
                copy.playtime_minutes.unwrap_or_default(),
                copy.playtime_seed_minutes,
            );
            copy.playtime_minutes = Some(minutes);
            copy.playtime_kind = kind;
            copy.playtime_seed_minutes = seed;
            refresh_card_playtime(card);
        } else {
            (
                card.playtime_minutes,
                card.playtime_kind,
                card.playtime_seed_minutes,
            ) = update(
                &card.store,
                card.playtime_minutes,
                card.playtime_seed_minutes,
            );
        }
        self.bump_library_revision();
    }

    pub(crate) fn apply_game_refresh(&mut self, fresh: Game) {
        let Some(card) = self
            .games
            .iter_mut()
            .find(|card| card.id == fresh.id || card.variants.iter().any(|v| v.id == fresh.id))
        else {
            return;
        };
        if card.id == fresh.id && (card.variants.is_empty() || !fresh.variants.is_empty()) {
            let regrouped = !fresh.variants.is_empty();
            *card = fresh;
            if regrouped {
                refresh_group_history(card);
                self.index_library_copies();
            }
        } else if let Some(index) = card.variants.iter().position(|v| v.id == fresh.id) {
            let primary = card.id == fresh.id;
            let exact = fresh.variants.iter().find(|v| v.id == fresh.id).cloned();
            card.variants[index] = exact.unwrap_or_else(|| fresh.into());
            if primary {
                *card = card.for_copy(&card.variants[index]);
            }
            refresh_group_history(card);
        } else {
            return;
        }
        self.sync_any_game_running();
        self.bump_library_revision();
    }

    pub(crate) fn mark_game_stopped(&mut self, id: &str) {
        self.set_copy_running(id, false, false);
    }

    pub(super) fn set_copy_running(&mut self, id: &str, running: bool, can_stop: bool) {
        let mut found = false;
        for game in &mut self.games {
            if game.id.eq_ignore_ascii_case(id) {
                game.is_running = running;
                game.can_stop = can_stop;
                found = true;
            }
            for copy in &mut game.variants {
                if copy.id.eq_ignore_ascii_case(id) {
                    copy.is_running = running;
                    copy.can_stop = can_stop;
                    found = true;
                }
            }
        }
        if found {
            self.sync_any_game_running();
            self.bump_library_revision();
        }
    }

    pub(super) fn sync_any_game_running(&mut self) {
        self.any_game_running = self
            .games
            .iter()
            .any(|g| g.is_running || g.variants.iter().any(|v| v.is_running));
    }

    pub(crate) fn library_recent(&self) -> &[String] {
        if self.recent_ids.is_empty() {
            &self.settings.recent
        } else {
            &self.recent_ids
        }
    }

    fn play_history(&self) -> (Vec<i64>, Vec<usize>) {
        let recent = self.library_recent();
        let mut positions = HashMap::with_capacity(recent.len());
        for (i, id) in recent.iter().enumerate() {
            positions
                .entry(self.library_id(id).to_lowercase())
                .or_insert(i);
        }
        self.games
            .iter()
            .map(|game| {
                let played = game
                    .last_played_utc
                    .as_deref()
                    .and_then(parse_iso_utc_ms)
                    .unwrap_or(0);
                let rank = if positions.is_empty() {
                    usize::MAX
                } else {
                    positions
                        .get(&game.id.to_lowercase())
                        .copied()
                        .unwrap_or(usize::MAX)
                };
                (played, rank)
            })
            .unzip()
    }

    pub fn library_snapshot(&self) -> Rc<LibrarySnapshot> {
        let transfer_id = self
            .install_progress
            .as_ref()
            .filter(|p| p.is_active)
            .and_then(|p| p.game_id.as_deref());
        let show_tools = self.settings.show_library_tools;
        let recent = self.library_recent();
        let search_text = self.library_search.text.as_str();
        let pins = self
            .settings
            .ui_prefs
            .get(crate::library_state::FAVORITES_PREF);
        let games_len = self.games.len();
        let games_ptr = self.games.as_ptr() as usize;

        if let Some(cached) = self.library_snapshot.borrow_mut().as_mut()
            && cached.key.revision == self.library_revision
            && cached.key.games_len == games_len
            && cached.key.games_ptr == games_ptr
            && cached.key.sort == self.sort
            && cached.key.show_tools == show_tools
            && cached.key.pins.as_ref() == pins
            && cached.key.transfer_id.as_deref() == transfer_id
            && cached.key.hidden == self.settings.hidden_games
            && cached.key.recent == recent
            && cached.key.selected_source == self.game_page.selected_variant_id
            && cached.key.preferred_sources == self.settings.preferred_game_sources
        {
            let changed = cached.key.search != search_text
                || cached.key.show_hidden != self.library_show_hidden;
            if changed || cached.key.filters != self.lib.filter {
                let snapshot = Rc::make_mut(cached);
                if changed {
                    snapshot.update_view(&self.games, search_text, self.library_show_hidden);
                }
                snapshot.filter_tiles(&self.lib.filter);
            }
            return Rc::clone(cached);
        }
        let key = LibrarySnapshotKey {
            revision: self.library_revision,
            games_len,
            games_ptr,
            sort: self.sort,
            show_tools,
            show_hidden: self.library_show_hidden,
            transfer_id: transfer_id.map(str::to_string),
            hidden: self.settings.hidden_games.clone(),
            recent: recent.to_vec(),
            search: String::new(),
            pins: pins.cloned(),
            filters: Default::default(),
            selected_source: self.game_page.selected_variant_id.clone(),
            preferred_sources: self.settings.preferred_game_sources.clone(),
        };

        #[cfg(test)]
        self.library_snapshot_builds
            .set(self.library_snapshot_builds.get() + 1);

        let title_lower: Vec<String> = self.games.iter().map(|g| g.title.to_lowercase()).collect();
        let sources: Vec<_> = self
            .games
            .iter()
            .map(|game| {
                let chosen = self.selected_variant(game);
                let name = chosen
                    .map(|v| v.store.as_str())
                    .filter(|store| !store.is_empty())
                    .unwrap_or(&game.store);
                LibrarySource {
                    store: exo_rpc::types::store_label(name),
                    installed: chosen.map_or(game.installed, |v| v.installed),
                }
            })
            .collect();
        let store_lower: Vec<_> = if self.sort == LibrarySort::Store {
            self.games
                .iter()
                .map(|game| {
                    self.selected_variant(game)
                        .map(|v| v.store.as_str())
                        .filter(|store| !store.is_empty())
                        .unwrap_or(&game.store)
                        .to_lowercase()
                })
                .collect()
        } else {
            Vec::new()
        };
        let (played_ms, recent_rank) = self.play_history();

        let cmp_by_sort = |ia: usize, ib: usize, sort: LibrarySort| {
            let a = &self.games[ia];
            let b = &self.games[ib];
            let cmp_title = || {
                title_lower[ia]
                    .cmp(&title_lower[ib])
                    .then_with(|| a.title.cmp(&b.title))
            };
            match sort {
                LibrarySort::LastLaunched => played_ms[ib]
                    .cmp(&played_ms[ia])
                    .then_with(|| recent_rank[ia].cmp(&recent_rank[ib]))
                    .then_with(cmp_title),
                LibrarySort::Installed => sources[ib]
                    .installed
                    .cmp(&sources[ia].installed)
                    .then_with(cmp_title),
                LibrarySort::Playtime => b
                    .playtime_minutes
                    .cmp(&a.playtime_minutes)
                    .then_with(cmp_title),
                LibrarySort::Title => cmp_title(),
                LibrarySort::Size => b
                    .size_bytes
                    .unwrap_or(0)
                    .cmp(&a.size_bytes.unwrap_or(0))
                    .then_with(cmp_title),
                LibrarySort::Store => store_lower[ia].cmp(&store_lower[ib]).then_with(cmp_title),
            }
        };

        let mut all_indices: Vec<usize> = (0..self.games.len())
            .filter(|&i| is_shelf_game(&self.games[i], &title_lower[i], transfer_id, show_tools))
            .collect();
        all_indices.sort_by(|&a, &b| cmp_by_sort(a, b, self.sort));

        let hidden_set: HashSet<String> = self
            .settings
            .hidden_games
            .iter()
            .map(|id| self.library_id(id).to_lowercase())
            .collect();
        let mut library_indices = Vec::with_capacity(all_indices.len());
        let mut hidden_indices = Vec::new();
        for idx in all_indices {
            if !hidden_set.is_empty() && hidden_set.contains(&self.games[idx].id.to_lowercase()) {
                hidden_indices.push(idx);
            } else {
                library_indices.push(idx);
            }
        }

        // A pinned game leads every view, in the order the pins were made: the filmstrip and
        // All games as well as the list's Pinned section.
        let pins: HashMap<_, _> = self
            .pinned_games()
            .into_iter()
            .enumerate()
            .map(|(rank, id)| (id.to_ascii_lowercase(), rank))
            .collect();
        let pin_rank: Vec<usize> = if pins.is_empty() {
            Vec::new()
        } else {
            self.games
                .iter()
                .map(|g| {
                    let lower;
                    let id = if g.id.bytes().any(|c| c.is_ascii_uppercase()) {
                        lower = g.id.to_ascii_lowercase();
                        lower.as_str()
                    } else {
                        g.id.as_str()
                    };
                    pins.get(id).copied().unwrap_or(usize::MAX)
                })
                .collect()
        };
        let pin_of = |i: usize| pin_rank.get(i).copied().unwrap_or(usize::MAX);

        let mut landing_indices: Vec<usize> = library_indices
            .iter()
            .copied()
            .filter(|&i| {
                let game = &self.games[i];
                sources[i].installed || is_installing_game(game, transfer_id)
            })
            .collect();
        if !pin_rank.is_empty() || self.sort != LibrarySort::LastLaunched {
            landing_indices.sort_by(|&a, &b| {
                pin_of(a)
                    .cmp(&pin_of(b))
                    .then_with(|| cmp_by_sort(a, b, LibrarySort::LastLaunched))
            });
        }
        let landing_front = if pin_rank.is_empty() {
            0
        } else {
            landing_indices
                .iter()
                .enumerate()
                .min_by(|a, b| cmp_by_sort(*a.1, *b.1, LibrarySort::LastLaunched))
                .map_or(0, |(at, _)| at)
        };

        let mut title_sorted_indices: Vec<usize> = library_indices
            .iter()
            .chain(hidden_indices.iter())
            .copied()
            .collect();
        title_sorted_indices.sort_by(|&a, &b| title_lower[a].cmp(&title_lower[b]));

        let pin_order = (!pin_rank.is_empty()).then(|| {
            let mut tiles = library_indices.clone();
            tiles.sort_by_key(|&i| pin_of(i));
            tiles
        });

        let mut stores = Vec::new();
        for &idx in &library_indices {
            let name = sources[idx].store;
            if !name.is_empty() && name != "Store" && !stores.contains(&name) {
                stores.push(name);
            }
        }
        stores.sort_unstable();
        let mut snap = LibrarySnapshot {
            key,
            library_indices,
            landing_indices,
            landing_front,
            played_ms,
            recent_rank,
            hidden_indices,
            pin_order,
            pinned: pin_rank.iter().map(|&rank| rank != usize::MAX).collect(),
            sources,
            stores,
            matches: None,
            grid_order: Default::default(),
            view_tiles: Vec::new(),
            unquoted: Vec::with_capacity(title_lower.len()),
            title_lower,
            filtered_indices: Vec::new(),
            title_sorted_indices,
        };
        snap.update_view(&self.games, search_text, self.library_show_hidden);
        snap.filter_tiles(&self.lib.filter);
        let snap = Rc::new(snap);
        *self.library_snapshot.borrow_mut() = Some(Rc::clone(&snap));
        snap
    }

    #[cfg(any(test, feature = "dev-preview"))]
    pub fn filtered_games(&self) -> Vec<&Game> {
        let snap = self.library_snapshot();
        snap.filtered_indices
            .iter()
            .map(|&idx| &self.games[idx])
            .collect()
    }

    pub fn selected_game(&self) -> Option<&Game> {
        if let Some(id) = self.selected_game_id.as_deref()
            && let Some(found) = self.games.iter().find(|g| g.id == id)
        {
            return Some(found);
        }
        self.library_snapshot()
            .filtered_indices
            .first()
            .map(|&i| &self.games[i])
    }
}
