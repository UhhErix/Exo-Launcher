use super::*;

#[cfg(any(windows, test))]
#[derive(Clone, Debug, Default)]
pub(super) struct Requests {
    player: u64,
    revision: u64,
    reading: Option<u64>,
    writes: HashMap<String, Writes>,
    moves: HashMap<String, Option<u64>>,
    next_move_check: f64,
    #[cfg(windows)]
    picked_view: std::rc::Weak<crate::state::LibrarySnapshot>,
    #[cfg(windows)]
    picked_moves: Vec<String>,
    failures: HashMap<String, HashMap<String, RowNote>>,
}

#[cfg(any(windows, test))]
#[derive(Clone, Debug, Default)]
struct Writes {
    rows: Vec<(String, u64)>,
    overlapping: bool,
    reload: bool,
}

#[cfg(any(windows, test))]
impl Requests {
    pub(super) fn clear_player(&mut self) {
        self.player = self.player.wrapping_add(1);
        self.reading = None;
        self.failures.clear();
    }

    pub(super) fn enter(&mut self, id: &str) -> HashMap<String, RowNote> {
        self.reading = None;
        if let Some(check) = self.moves.get_mut(id) {
            *check = None;
        }
        if let Some(writes) = self.writes.get_mut(id) {
            writes.reload = true;
        }
        self.failures.get(id).cloned().unwrap_or_default()
    }

    fn track_move(&mut self, id: &str) {
        if self.moves.insert(id.to_owned(), None).is_none() {
            self.invalidate_picks();
        }
    }

    fn release_move(&mut self, id: &str) -> bool {
        if self.moves.remove(id).is_none() {
            return false;
        }
        self.invalidate_picks();
        true
    }

    fn invalidate_picks(&mut self) {
        #[cfg(windows)]
        {
            self.picked_view = std::rc::Weak::new();
            self.picked_moves.clear();
        }
    }

    fn read(&mut self, id: &str) -> Option<u64> {
        if let Some(writes) = self.writes.get_mut(id) {
            writes.reload = true;
            return None;
        }
        self.revision = self.revision.wrapping_add(1);
        self.reading = Some(self.revision);
        self.reading
    }

    fn accept(&mut self, revision: u64) -> bool {
        if self.reading != Some(revision) {
            return false;
        }
        self.reading = None;
        true
    }

    fn save(&mut self, id: &str, row: &str) -> bool {
        let writes = self.writes.entry(id.to_owned()).or_default();
        if writes.rows.iter().any(|(pending, _)| pending == row) {
            return false;
        }
        if let Some(notes) = self.failures.get_mut(id) {
            notes.remove(row);
            if notes.is_empty() {
                self.failures.remove(id);
            }
        }
        writes.overlapping |= !writes.rows.is_empty();
        writes.reload |= self.reading.take().is_some() || writes.overlapping;
        writes.rows.push((row.to_owned(), self.player));
        if row == "folder" {
            self.track_move(id);
        }
        true
    }

    fn saved(&mut self, id: &str, row: &str) -> Option<Completion> {
        let writes = self.writes.get_mut(id)?;
        let index = writes.rows.iter().position(|(pending, _)| pending == row)?;
        let (_, player) = writes.rows.remove(index);
        let done = Completion {
            retired: player != self.player,
            last: writes.rows.is_empty(),
            overlapping: writes.overlapping,
            reload: writes.reload && writes.rows.is_empty(),
        };
        if writes.rows.is_empty() {
            self.writes.remove(id);
        }
        Some(done)
    }
}

#[cfg(any(windows, test))]
struct Completion {
    retired: bool,
    last: bool,
    overlapping: bool,
    reload: bool,
}

impl PendingChoice {
    pub(crate) fn move_to(props: &GameProperties, value: &str) -> Option<Self> {
        let current = props.folder.as_deref()?;
        if value.is_empty()
            || value == current
            || props.running
            || props.moving.is_some()
            || !props.folder_choices.iter().any(|c| c.value == current)
        {
            return None;
        }
        let destination = props
            .folder_choices
            .iter()
            .find(|c| c.value == value)?
            .label
            .trim();
        if destination.is_empty() {
            return None;
        }
        Some(Self {
            row: "folder".into(),
            key: "folder".into(),
            value: value.to_owned(),
            question: format!("Move to {destination}"),
            danger: false,
        })
    }
}

impl GamePageState {
    pub(crate) fn picked_games_changed(&mut self) {
        #[cfg(any(windows, test))]
        self.property_requests.invalidate_picks();
    }

    pub(crate) fn move_in_progress(&self, id: &str) -> bool {
        #[cfg(any(windows, test))]
        if self.property_requests.moves.contains_key(id) {
            return true;
        }
        self.props_cache.get(id).is_some_and(|p| p.moving.is_some())
    }

    pub(crate) fn busy_property(&self, id: &str) -> Option<&str> {
        if let Some(task) = self.pending_tasks.get(id) {
            return Some(task);
        }
        #[cfg(any(windows, test))]
        if let Some(writes) = self.property_requests.writes.get(id) {
            return writes.rows.last().map(|(key, _)| key.as_str());
        }
        None
    }

    pub(crate) fn can_save_property(&self, id: &str, row: &str) -> bool {
        !self.pending_tasks.contains_key(id)
            && !self.saving_property(id, row)
            && !(self.move_in_progress(id)
                && (matches!(row, "folder" | "language" | "beta" | "betaCode" | "shaders")
                    || row.starts_with("content:")))
    }

    pub(crate) fn saving_property(&self, id: &str, row: &str) -> bool {
        #[cfg(any(windows, test))]
        if let Some(writes) = self.property_requests.writes.get(id)
            && writes.rows.iter().any(|(pending, _)| pending == row)
        {
            return true;
        }
        self.pending_tasks.get(id).copied() == Some(row)
    }
}

#[cfg(any(windows, test))]
fn merge_property(
    key: &str,
    row: &str,
    mut shown: GameProperties,
    fresh: GameProperties,
) -> GameProperties {
    match key {
        "steamOverlay" | "throughSteam" => {
            shown.steam_overlay = fresh.steam_overlay;
            shown.steam_overlay_note = fresh.steam_overlay_note;
            shown.through_steam = fresh.through_steam;
            shown.steam_pending_note = fresh.steam_pending_note;
            shown.steam_pending_value = fresh.steam_pending_value;
            shown.store_properties = fresh.store_properties;
        }
        "launchOptions" => {
            shown.launch_options = fresh.launch_options;
            shown.launch_options_note = fresh.launch_options_note;
        }
        "language" => {
            shown.language = fresh.language;
            shown.language_choices = fresh.language_choices;
        }
        "beta" => shown.beta = fresh.beta,
        "betaCode" => {
            shown.beta_choices = fresh.beta_choices;
            shown.beta_code = fresh.beta_code;
        }
        "folder" => {
            shown.folder = fresh.folder;
            shown.folder_choices = fresh.folder_choices;
            shown.moving = fresh.moving;
            shown.move_checked = fresh.move_checked;
        }
        "content" => {
            if let Some(id) = row.strip_prefix("content:")
                && let Some(items) = shown.content.as_mut()
                && let Some(item) = items.iter_mut().find(|i| i.id == id)
                && let Some(updated) = fresh.content.into_iter().flatten().find(|i| i.id == id)
            {
                *item = updated;
            }
        }
        "cloudSync" => shown.cloud_sync = fresh.cloud_sync,
        "antiCheatLaunch" => shown.anti_cheat_launch = fresh.anti_cheat_launch,
        "shaders" => shown.shader_cache_bytes = fresh.shader_cache_bytes,
        _ => {}
    }
    shown
}

#[cfg(any(windows, test))]
fn failure_message(message: Option<String>) -> String {
    message
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| "Exo couldn’t make that change. Try again.".into())
}

impl AppState {
    pub(crate) fn can_move_files(&self, id: &str) -> bool {
        !self.game_page.primary_busy
            && self
                .game_props
                .as_ref()
                .is_some_and(|props| !props.running && props.moving.is_none())
            && self
                .selected_game()
                .and_then(|game| self.removal_target(game))
                .is_some_and(|target| target.id == id && !target.busy)
    }

    #[cfg(windows)]
    pub(crate) fn cancel_property_requests(&mut self) {
        let mut moves = std::mem::take(&mut self.game_page.property_requests.moves);
        moves.values_mut().for_each(|reading| *reading = None);
        self.game_page.property_requests = Requests {
            moves,
            ..Default::default()
        };
        self.game_page.move_poll_due = None;
        self.game_page.pending_tasks.clear();
        self.game_page.props_cache.clear();
    }

    pub(crate) fn steam_settings_applied(&mut self, data: &serde_json::Value) -> bool {
        let Some(ids) = data.get("ids").and_then(serde_json::Value::as_array) else {
            return false;
        };
        let affected = |id: &str| {
            ids.iter()
                .filter_map(serde_json::Value::as_str)
                .any(|changed| id.eq_ignore_ascii_case(changed))
        };
        self.game_page.props_cache.retain(|id, _| !affected(id));
        if !self.current_open_game_id().as_deref().is_some_and(affected) {
            return false;
        }
        if !self.game_overview_visible()
            && !self
                .game_props
                .as_ref()
                .is_some_and(|p| p.steam_pending_note.is_some())
        {
            return false;
        }
        self.reload_game_properties();
        true
    }

    #[cfg(any(windows, test))]
    fn observe_move(&mut self, id: &str, props: &GameProperties) {
        let now = self.now_secs();
        let page = &mut self.game_page;
        if let Some(moving) = &props.moving {
            page.property_requests.track_move(id);
            page.move_poll_interval = if page.move_last_done == Some(moving.done) {
                (page.move_poll_interval * 2.0).min(MOVE_POLL_MAX_SECS)
            } else {
                MOVE_POLL_BASE_SECS
            };
            page.move_last_done = Some(moving.done);
            page.move_poll_due = Some(now + page.move_poll_interval);
        } else if !props.move_checked && page.property_requests.moves.contains_key(id) {
            page.move_poll_due = Some(now + MOVE_POLL_MAX_SECS);
        } else {
            if page.property_requests.release_move(id)
                && page.props_notes.get("folder").is_some_and(|note| !note.bad)
            {
                page.props_notes.remove("folder");
            }
            page.move_poll_due = None;
            page.move_last_done = None;
            page.move_poll_interval = MOVE_POLL_BASE_SECS;
        }
    }

    #[cfg(windows)]
    fn picked_moves(&mut self) -> &[String] {
        let view = self.library_snapshot();
        let weak = std::rc::Rc::downgrade(&view);
        let requests = &self.game_page.property_requests;
        if !requests.picked_view.ptr_eq(&weak) {
            let ids = self
                .picked_visible_games()
                .0
                .into_iter()
                .map(|card| self.selected_variant(card).map_or(&card.id, |v| &v.id))
                .filter(|id| requests.moves.contains_key(*id))
                .cloned()
                .collect();
            let requests = &mut self.game_page.property_requests;
            requests.picked_view = weak;
            requests.picked_moves = ids;
        }
        &self.game_page.property_requests.picked_moves
    }

    #[cfg(windows)]
    pub(super) fn poll_picked_moves(&mut self, now: f64, tx: &mut Tx) {
        let requests = &self.game_page.property_requests;
        if requests.moves.is_empty()
            || !self.lib.selecting
            || !self.library_all_games
            || self.lib.picked.is_empty()
            || self.rpc.is_none()
            || self.handle.is_none()
        {
            return;
        }
        if self.picked_moves().is_empty() {
            return;
        }
        let requests = &self.game_page.property_requests;
        if requests.next_move_check > now {
            tx.wake_at(requests.next_move_check);
            return;
        }
        let ids: Vec<_> = requests
            .picked_moves
            .iter()
            .filter(|id| {
                matches!(requests.moves.get(*id), Some(None))
                    && self.game_page.busy_property(id).is_none()
            })
            .cloned()
            .collect();
        if ids.is_empty() {
            return;
        }
        let open = self.current_open_game_id();
        self.game_page.property_requests.next_move_check = now + MOVE_POLL_MAX_SECS;
        tx.wake_at(self.game_page.property_requests.next_move_check);
        for id in ids {
            if open.as_deref() == Some(&id) {
                if self.game_page.property_requests.reading.is_none() {
                    self.fetch_game_properties_rpc(&id, self.game_page.generation);
                }
                continue;
            }
            let requests = &mut self.game_page.property_requests;
            requests.revision = requests.revision.wrapping_add(1);
            let revision = requests.revision;
            requests.moves.insert(id.clone(), Some(revision));
            self.call_current_host::<GameProperties, _>(
                METHOD_GAME_PROPERTIES,
                json!({ "id": id }),
                move |s, response| {
                    let Some(reading) = s.game_page.property_requests.moves.get_mut(&id) else {
                        return;
                    };
                    if *reading != Some(revision) {
                        return;
                    }
                    *reading = None;
                    if s.current_open_game_id().as_deref() == Some(&id)
                        || s.game_page.busy_property(&id).is_some()
                    {
                        return;
                    }
                    if let Ok(props) = response
                        && props.ok
                        && props.move_checked
                        && props.moving.is_none()
                    {
                        s.game_page.property_requests.release_move(&id);
                        s.game_page.props_cache.remove(&id);
                    }
                },
            );
        }
    }

    #[cfg(any(windows, test))]
    pub(crate) fn show_game_properties(&mut self, id: &str, props: GameProperties) {
        self.apply_property_values(id, props);
        self.finish_copy_draft();
    }

    #[cfg(any(windows, test))]
    fn apply_property_values(&mut self, id: &str, props: GameProperties) {
        const NO_DRIVES: &str = "Steam isn’t showing any other drives.";
        let has_destination = props.folder.as_ref().is_some_and(|current| {
            props.folder_choices.iter().any(|c| &c.value == current)
                && props
                    .folder_choices
                    .iter()
                    .any(|c| &c.value != current && !c.value.is_empty())
        });
        if has_destination
            && self
                .game_page
                .props_notes
                .get("folder")
                .is_some_and(|note| note.text == NO_DRIVES)
        {
            self.game_page.props_notes.remove("folder");
        }
        if self.open_dropdown == Some(crate::state::OpenDropdown::GameFolder)
            && (props.running || props.moving.is_some() || !has_destination)
        {
            self.close_dropdown();
            if !props.running
                && props.moving.is_none()
                && !self.game_page.props_notes.contains_key("folder")
            {
                self.game_page.set_note("folder", NO_DRIVES, true);
            }
        }
        if let Some(pick) = &self.game_page.pending_choice
            && pick.row == "folder"
            && PendingChoice::move_to(&props, &pick.value).as_ref() != Some(pick)
        {
            self.game_page.pending_choice = None;
            if props.moving.is_none() && !props.running {
                self.game_page.set_note(
                    "folder",
                    "Steam’s library folders changed. Choose a drive again.",
                    true,
                );
            }
        }
        self.observe_move(id, &props);
        self.game_page.props_load_error = None;
        if !self.game_page.launch_opts_editing
            && !self.game_page.saving_property(id, "launchOptions")
        {
            self.props_launch_opts.text = props.launch_options.clone().unwrap_or_default();
            self.props_launch_opts.sync_invariants();
        }
        GamePageState::cache_put(
            &mut self.game_page.props_cache,
            id.to_string(),
            props.clone(),
        );
        self.game_props = Some(props);
    }

    #[cfg(any(windows, test))]
    pub(crate) fn property_reply(
        &mut self,
        id: &str,
        key: &str,
        row: &str,
        reply: GamePropertySetReply,
    ) {
        let mut message = reply.message.filter(|m| !m.trim().is_empty());
        let steam = matches!(key, "steamOverlay" | "throughSteam");
        let mut fresh = reply.properties.filter(|p| p.ok);
        if steam && reply.ok && fresh.is_none() {
            fresh = self.game_props.clone();
            if let Some(props) = &mut fresh {
                props.steam_pending_note = None;
                props.steam_pending_value = None;
            }
        }
        if let Some(mut props) = fresh {
            if steam && reply.ok && reply.pending {
                props.steam_pending_note = message
                    .take()
                    .or(props.steam_pending_note)
                    .or_else(|| Some("Saved. Waiting for Steam.".into()));
            }
            if props.moving.is_none() && self.game_page.move_in_progress(id) {
                props.move_checked = false;
            }
            self.apply_property_values(id, props);
        }
        if reply.ok {
            if key == "betaCode" && !self.game_page.beta_code_changed_since_submit {
                self.game_page.beta_code = TextEdit::default();
            }
            self.game_page
                .set_note(row, message.unwrap_or_default(), false);
        } else {
            self.game_page.set_note(row, failure_message(message), true);
        }
        self.finish_copy_draft();
    }

    #[cfg(any(windows, test))]
    fn finish_property_save(
        &mut self,
        id: &str,
        key: &str,
        row: &str,
        epoch: u64,
        mut reply: GamePropertySetReply,
    ) -> bool {
        let Some(done) = self.game_page.property_requests.saved(id, row) else {
            return false;
        };
        self.game_page.props_cache.remove(id);
        let current = self.current_open_game_id().as_deref() == Some(id);
        if key == "folder" {
            if !reply.ok && !reply.pending {
                self.game_page.property_requests.release_move(id);
            } else if current {
                self.game_page.move_poll_due = Some(self.now_secs() + MOVE_POLL_BASE_SECS);
            }
        }
        if done.retired {
            return current && done.last;
        }
        if key == "folder" && !reply.ok && reply.pending {
            if current && let Some(message) = reply.message.filter(|m| !m.trim().is_empty()) {
                self.game_page.set_note(row, message, false);
            }
            return current && done.reload;
        }
        if !reply.ok {
            let message = failure_message(reply.message.take());
            let failures = &mut self.game_page.property_requests.failures;
            let mut notes = failures.remove(id).unwrap_or_default();
            notes.insert(
                row.to_owned(),
                RowNote {
                    text: message.clone(),
                    bad: true,
                },
            );
            GamePageState::cache_put(failures, id.to_owned(), notes);
            if current {
                self.game_page.set_note(row, message, true);
            }
            return current
                && (done.reload
                    || (done.last && (key == "folder" || self.game_page.generation != epoch)));
        }
        if !current || self.game_page.generation != epoch {
            if reply
                .properties
                .as_ref()
                .is_some_and(|props| props.ok && props.moving.is_some())
            {
                self.game_page.property_requests.track_move(id);
            }
            return current && done.last;
        }
        if done.overlapping
            && let Some(shown) = &self.game_props
            && let Some(fresh) = reply.properties.take().filter(|p| p.ok)
        {
            reply.properties = Some(merge_property(key, row, shown.clone(), fresh));
        }
        self.property_reply(id, key, row, reply);
        done.reload
    }

    #[cfg(windows)]
    pub fn fetch_game_properties_rpc(&mut self, game_id: &str, epoch: u64) {
        if self.rpc.is_none() || self.handle.is_none() {
            return;
        }
        let Some(revision) = self.game_page.property_requests.read(game_id) else {
            return;
        };
        let gid = game_id.to_string();
        self.call_current_host::<GameProperties, _>(
            METHOD_GAME_PROPERTIES,
            json!({ "id": gid }),
            move |s, res| {
                if s.game_page.generation != epoch
                    || !s.game_page.property_requests.accept(revision)
                    || s.current_open_game_id().as_deref() != Some(gid.as_str())
                {
                    return;
                }
                if s.game_page.move_in_progress(&gid) {
                    s.game_page.move_poll_due = Some(s.now_secs() + MOVE_POLL_MAX_SECS);
                }
                match res {
                    Ok(props) if props.ok => s.show_game_properties(&gid, props),
                    Ok(props) => {
                        let msg = props
                            .message
                            .filter(|m| !m.trim().is_empty())
                            .unwrap_or_else(|| {
                                "Exo couldn’t read this game’s properties. Try again.".into()
                            });
                        s.game_page.props_load_error = Some(msg);
                    }
                    Err(e) => {
                        eprintln!("game.properties failed: {e}");
                        s.game_page.props_load_error =
                            Some("Exo couldn’t read this game’s properties. Try again.".into());
                    }
                }
            },
        );
    }

    pub fn reload_game_properties(&mut self) {
        let Some(gid) = self.current_open_game_id() else {
            return;
        };
        self.game_page.props_load_error = None;
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        self.fetch_game_properties_rpc(&gid, epoch);
        #[cfg(not(windows))]
        let _ = (gid, epoch);
    }

    pub fn set_game_property_ex(
        &mut self,
        id: &str,
        key: &str,
        value: &str,
        secret: Option<&str>,
        row: &str,
    ) {
        if !self.game_page.can_save_property(id, row) {
            return;
        }
        if self
            .game_page
            .pending_choice
            .as_ref()
            .is_some_and(|p| p.row == row)
        {
            self.game_page.pending_choice = None;
        }
        self.write_game_property(id, key, value, secret, row);
        self.finish_copy_draft();
    }

    fn write_game_property(
        &mut self,
        id: &str,
        key: &str,
        value: &str,
        secret: Option<&str>,
        row: &str,
    ) {
        self.game_page.set_note(row, "", false);
        if self.status == HostStatus::Standalone {
            if let Some(ref mut p) = self.game_props {
                match key {
                    "launchOptions" => p.launch_options = Some(value.to_string()),
                    "steamOverlay" => p.steam_overlay = Some(value == "on" || value == "true"),
                    "throughSteam" => p.through_steam = Some(value == "on" || value == "true"),
                    "language" => p.language = Some(value.to_string()),
                    "beta" => p.beta = Some(value.to_string()),
                    "folder" => p.folder = Some(value.to_string()),
                    "antiCheatLaunch" => {
                        if let Some(ref mut ac) = p.anti_cheat_launch {
                            ac.value = value.to_string();
                        }
                    }
                    "content" => {
                        if let Some((cid, state)) = value.rsplit_once(':')
                            && let Some(ref mut list) = p.content
                            && let Some(item) = list.iter_mut().find(|i| i.id == cid)
                        {
                            item.enabled = state == "on";
                        }
                    }
                    "shaders" => p.shader_cache_bytes = Some(0),
                    "betaCode" => {
                        self.game_page.beta_code = TextEdit::default();
                    }
                    _ => {}
                }
            }
            self.game_page.set_note(row, "Saved.", false);
            return;
        }
        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            let gid = id.to_string();
            let k = key.to_string();
            let row_key = row.to_string();
            if !self.game_page.property_requests.save(id, row) {
                return;
            }
            if key == "betaCode" {
                self.game_page.beta_code_changed_since_submit = false;
            }
            let params = match secret {
                Some(sec) if !sec.is_empty() => {
                    json!({ "id": gid, "key": k, "value": value, "secret": sec })
                }
                _ => json!({ "id": gid, "key": k, "value": value }),
            };
            self.call_current_host::<GamePropertySetReply, _>(
                METHOD_GAME_PROPERTIES_SET,
                params,
                move |s, res| {
                    let reply = res.unwrap_or_else(|_| GamePropertySetReply {
                        pending: k == "folder",
                        ..Default::default()
                    });
                    if s.finish_property_save(&gid, &k, &row_key, epoch, reply) {
                        s.reload_game_properties();
                    }
                },
            );
            return;
        }
        #[cfg(not(windows))]
        let _ = (id, key, value, secret, row, epoch);
        self.game_page
            .set_note(row, "Exo couldn’t make that change. Try again.", true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::HostEvent;

    #[tear_pbt::test(runs = 100)]
    fn fresh_properties_supersede_older_reads_and_coalesce_during_a_save() {
        use tear_pbt::prelude::*;
        property(r#gen::vec(r#gen::u8_range(0..=5), 1..=10), |_, bursts| {
            let mut requests = Requests::default();
            let id = "steam:10";
            for burst in bursts {
                let prior = requests.read(id).unwrap();
                assert!(requests.save(id, "steamOverlay"));
                assert!(!requests.save(id, "steamOverlay"));
                for _ in 0..burst {
                    assert_eq!(requests.read(id), None);
                }
                assert!(requests.saved(id, "steamOverlay").unwrap().reload);
                assert!(
                    !requests.accept(prior),
                    "a pre-save reply replaced a newer choice"
                );
                let first = requests.read(id).unwrap();
                let latest = requests.read(id).unwrap();
                assert!(
                    !requests.accept(first),
                    "an older refresh replaced the current properties"
                );
                assert!(requests.accept(latest));
                assert!(!requests.accept(latest));
                assert!(requests.saved(id, "steamOverlay").is_none());
                assert!(requests.save(id, "betaCode"));
                assert!(!requests.saved(id, "betaCode").unwrap().reload);
            }
        })
        .check();
    }

    fn page() -> (AppState, String) {
        let mut state = AppState::with_demo_games();
        let id = state.selected_game_id.clone().unwrap();
        state.open_game_page(&id);
        let id = state.current_open_game_id().unwrap();
        state.show_game_properties(&id, demo_game_properties());
        (state, id)
    }

    #[cfg(windows)]
    #[test]
    fn move_polling_tracks_only_the_current_visible_copies() {
        let (mut state, id) = page();
        state.enter_select_mode();
        state.toggle_pick_game(&state.games[0].id.clone(), false);
        let selected = state.picked_visible_games().0[0];
        let source = state
            .selected_variant(selected)
            .map_or(&selected.id, |v| &v.id)
            .clone();
        state
            .game_page
            .property_requests
            .track_move("steam:unrelated");
        assert!(state.picked_moves().is_empty());
        let cached = state.game_page.property_requests.picked_view.clone();
        assert!(state.picked_moves().is_empty());
        assert!(cached.ptr_eq(&state.game_page.property_requests.picked_view));
        state.game_page.property_requests.track_move(&source);
        assert_eq!(state.picked_moves(), [source.as_str()]);
        state.library_search.text = format!("hidden by search {id} no matches");
        assert!(state.picked_moves().is_empty());
        state.library_search.text.clear();
        assert_eq!(state.picked_moves(), [source.as_str()]);
        state.clear_picked();
        assert!(state.picked_moves().is_empty());
        state.pick_all_visible();
        assert_eq!(state.picked_moves(), [source.as_str()]);
        state.game_page.property_requests.release_move(&source);
        assert!(state.picked_moves().is_empty());
    }

    #[test]
    fn a_settlement_refresh_interrupted_by_a_rejected_save_is_reissued() {
        let (mut state, id) = page();
        let epoch = state.game_page.generation;
        let before = state.game_page.property_requests.read(&id).unwrap();
        assert!(state.game_page.property_requests.save(&id, "betaCode"));
        assert!(state.finish_property_save(
            &id,
            "betaCode",
            "betaCode",
            epoch,
            GamePropertySetReply::default()
        ));
        assert!(state.game_page.props_notes["betaCode"].bad);
        let after = state.game_page.property_requests.read(&id).unwrap();
        assert!(!state.game_page.property_requests.accept(before));
        assert!(state.game_page.property_requests.accept(after));
    }

    #[test]
    fn overlapping_fields_keep_both_outcomes_and_read_once_after_the_last_response() {
        for steam_first in [true, false] {
            let (mut state, id) = page();
            let epoch = state.game_page.generation;
            for row in ["steamOverlay", "launchOptions"] {
                assert!(state.game_page.property_requests.save(&id, row));
            }
            let mut steam = demo_game_properties();
            steam.steam_overlay = Some(true);
            steam.launch_options = Some("wrong".into());
            let waiting = GamePropertySetReply {
                ok: true,
                pending: true,
                message: Some("Waiting.".into()),
                properties: Some(steam),
            };
            let mut replies = [
                ("steamOverlay", waiting),
                ("launchOptions", GamePropertySetReply::default()),
            ];
            if !steam_first {
                replies.reverse();
            }
            for (i, (row, reply)) in replies.into_iter().enumerate() {
                assert_eq!(
                    state.finish_property_save(&id, row, row, epoch, reply),
                    i == 1
                );
                assert_eq!(state.game_page.busy_property(&id).is_none(), i == 1);
            }
            let props = state.game_props.as_ref().unwrap();
            assert_eq!(props.steam_pending_note.as_deref(), Some("Waiting."));
            assert!(state.game_page.props_notes["launchOptions"].bad);
            assert_ne!(state.props_launch_opts.text, "wrong");
            assert!(state.game_page.property_requests.writes.is_empty());
        }
    }

    #[test]
    fn an_old_players_late_failure_cannot_populate_the_new_players_notes() {
        let (mut state, id) = page();
        let epoch = state.game_page.generation;
        assert!(state.game_page.property_requests.save(&id, "steamOverlay"));
        state.clear_player_page_data();
        state.lib.account_revision += 1;
        state.game_page.clear_for_game(&id, "steam");
        assert!(state.game_page.property_requests.save(&id, "language"));
        let failed = |text: &str| GamePropertySetReply {
            message: Some(text.into()),
            ..Default::default()
        };
        assert!(!state.finish_property_save(
            &id,
            "steamOverlay",
            "steamOverlay",
            epoch,
            failed("Old account")
        ));
        assert!(!state.game_page.props_notes.contains_key("steamOverlay"));
        let current = state.game_page.generation;
        assert!(state.finish_property_save(
            &id,
            "language",
            "language",
            current,
            failed("Current account")
        ));
        assert!(state.game_page.property_requests.writes.is_empty());
        state.game_page.clear_for_game(&id, "steam");
        assert!(!state.game_page.props_notes.contains_key("steamOverlay"));
        assert_eq!(
            state.game_page.props_notes["language"].text,
            "Current account"
        );
    }

    #[test]
    fn an_error_received_off_page_is_returned_only_to_its_own_game() {
        let (mut state, id) = page();
        let epoch = state.game_page.generation;
        assert!(state.game_page.property_requests.save(&id, "steamOverlay"));
        state.selected_game_id = Some("epic:other".into());
        state.game_page.clear_for_game("epic:other", "epic");
        let failed = GamePropertySetReply {
            message: Some("Settings were locked.".into()),
            ..Default::default()
        };
        assert!(!state.finish_property_save(&id, "steamOverlay", "steamOverlay", epoch, failed));
        assert!(state.game_page.props_notes.is_empty());
        state.game_page.clear_for_game(&id, "steam");
        assert_eq!(
            state.game_page.props_notes["steamOverlay"].text,
            "Settings were locked."
        );
        state.game_page.clear_for_game(&id, "steam");
        assert!(state.game_page.props_notes["steamOverlay"].bad);
        assert!(state.game_page.property_requests.save(&id, "steamOverlay"));
        state.game_page.clear_for_game(&id, "steam");
        assert!(state.game_page.props_notes.is_empty());
    }

    #[test]
    fn a_concurrent_start_option_does_not_undo_a_move_or_an_unlocked_branch() {
        for other in ["folder", "betaCode", "language", "content"] {
            let (mut state, id) = page();
            let epoch = state.game_page.generation;
            let row = if other == "content" {
                "content:2138330"
            } else {
                other
            };
            let mut props = demo_game_properties();
            props.folder = Some("E:".into());
            props.moving = Some(exo_rpc::game_types::MovingProgress { done: 1, total: 2 });
            props.beta_choices.push(PropertyChoice {
                value: "private".into(),
                ..Default::default()
            });
            props.language = Some("french".into());
            props.content.as_mut().unwrap()[0].enabled = false;
            let mut options = demo_game_properties();
            options.launch_options = Some("--new".into());
            assert!(state.game_page.property_requests.save(&id, row));
            assert!(state.game_page.property_requests.save(&id, "launchOptions"));
            let success = |p| GamePropertySetReply {
                ok: true,
                properties: Some(p),
                ..Default::default()
            };
            assert!(!state.finish_property_save(&id, other, row, epoch, success(props)));
            assert!(state.finish_property_save(
                &id,
                "launchOptions",
                "launchOptions",
                epoch,
                success(options)
            ));
            let shown = state.game_props.as_ref().unwrap();
            assert_eq!(shown.launch_options.as_deref(), Some("--new"));
            match other {
                "folder" => {
                    assert_eq!(shown.folder.as_deref(), Some("E:"));
                    assert_eq!(shown.moving.as_ref().unwrap().done, 1);
                    assert!(state.game_page.move_poll_due.is_some());
                }
                "betaCode" => assert!(shown.beta_choices.iter().any(|b| b.value == "private")),
                "language" => assert_eq!(shown.language.as_deref(), Some("french")),
                "content" => assert!(!shown.content.as_ref().unwrap()[0].enabled),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn overlapping_successes_keep_their_own_fields_even_when_the_final_read_fails() {
        for steam_first in [true, false] {
            let (mut state, id) = page();
            let epoch = state.game_page.generation;
            for row in ["steamOverlay", "launchOptions"] {
                assert!(state.game_page.property_requests.save(&id, row));
            }
            state.props_launch_opts.text = "--new".into();
            state
                .game_page
                .pending_tasks
                .insert(id.clone(), "startingHours");
            assert!(state.game_page.saving_property(&id, "launchOptions"));
            state.game_page.pending_tasks.remove(&id);
            assert!(state.game_page.saving_property(&id, "launchOptions"));
            let mut overlay = demo_game_properties();
            overlay.steam_overlay = Some(true);
            let mut options = demo_game_properties();
            options.launch_options = Some("--new".into());
            let mut replies = [("steamOverlay", overlay), ("launchOptions", options)];
            if !steam_first {
                replies.reverse();
            }
            for (i, (row, props)) in replies.into_iter().enumerate() {
                let reply = GamePropertySetReply {
                    ok: true,
                    properties: Some(props),
                    ..Default::default()
                };
                assert_eq!(
                    state.finish_property_save(&id, row, row, epoch, reply),
                    i == 1
                );
                assert_eq!(state.props_launch_opts.text, "--new");
            }
            state.game_page.props_load_error = Some("Refresh failed".into());
            let props = &state.game_page.props_cache[&id];
            assert_eq!(props.launch_options.as_deref(), Some("--new"));
            assert_eq!(props.steam_overlay, Some(true));
            assert!(!state.game_page.saving_property(&id, "launchOptions"));
        }
    }

    #[test]
    fn returning_to_a_game_during_a_save_reloads_after_commit_without_replaying_the_old_page() {
        let (mut state, id) = page();
        let epoch = state.game_page.generation;
        assert!(state.game_page.property_requests.save(&id, "steamOverlay"));
        state.game_page.clear_for_game("other", "epic");
        assert!(state.game_page.busy_property("other").is_none());
        assert!(state.game_page.property_requests.read("other").is_some());
        state.game_page.clear_for_game(&id, "steam");
        assert_eq!(state.game_page.busy_property(&id), Some("steamOverlay"));
        assert!(state.game_page.property_requests.read(&id).is_none());
        state.game_page.launch_opts_editing = true;
        state.props_launch_opts.text = "new draft".into();
        assert!(state.finish_property_save(
            &id,
            "steamOverlay",
            "steamOverlay",
            epoch,
            GamePropertySetReply::default()
        ));
        assert!(!state.game_page.props_cache.contains_key(&id));
        assert!(state.game_page.props_notes["steamOverlay"].bad);
        assert!(state.game_page.busy_property(&id).is_none());
        assert_eq!(state.props_launch_opts.text, "new draft");
    }

    #[test]
    fn only_an_applied_choice_for_the_current_source_refreshes_this_page() {
        let mut state = AppState::with_demo_games();
        let id = state.selected_game_id.clone().unwrap();
        state.open_game_page(&id);
        let id = state.current_open_game_id().unwrap();
        let mut props = demo_game_properties();
        props.steam_pending_note = Some("Waiting.".into());
        state.show_game_properties(&id, props.clone());
        state
            .game_page
            .props_cache
            .insert("epic:other".into(), props);
        let applied = |ids| HostEvent::Raw {
            event: "steam.settingsApplied".into(),
            data: json!({ "ids": ids }),
        };
        assert!(!state.apply_host_event(applied(vec!["epic:other"])));
        assert!(!state.game_page.props_cache.contains_key("epic:other"));
        assert!(state.game_page.props_cache.contains_key(&id));
        assert!(state.apply_host_event(applied(vec![id.as_str()])));
        assert!(!state.game_page.props_cache.contains_key(&id));
        assert!(state.game_props.unwrap().steam_pending_note.is_some());
    }
}
