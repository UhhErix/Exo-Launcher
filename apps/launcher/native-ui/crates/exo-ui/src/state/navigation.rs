use super::*;

impl AppState {
    pub fn arm_confirm_key(&mut self, key: &str, tx: &mut Tx) {
        const ARMED_SECS: f64 = 4.0;
        let now = self.clock_secs.max(tx.clock());
        let deadline = now + ARMED_SECS;
        self.armed_confirm = Some((key.to_string(), deadline));
        self.armed_confirm_at = Some(now);
        tx.wake_after_key(WAKE_CONFIRM_ARM, Duration::from_secs_f64(ARMED_SECS));
    }

    pub fn is_confirm_ready(&self, key: &str, tx: &Tx, from_key: bool) -> bool {
        const CONFIRM_MIN_DWELL_SECS: f64 = 0.25;
        if !self.is_confirm_armed(key) {
            return false;
        }
        // Two distinct pointer clicks should confirm on the second click
        // without requiring a third; still reject held key repeats on focused
        // buttons and keep key-up + dwell protection for keyboard Delete.
        if !from_key {
            return !tx.key_repeat();
        }
        if self.delete_key_held {
            return false;
        }
        let now = self.clock_secs.max(tx.clock());
        self.armed_confirm_at
            .is_none_or(|armed_at| now >= armed_at + CONFIRM_MIN_DWELL_SECS)
    }

    pub fn note_delete_key_up(&mut self) {
        self.delete_key_held = false;
    }

    /// The one way a room changes. Every caller — a tab, a bumper, a deep
    /// link, a palette command, the tour — lands here, so none of
    /// them can drop unsaved strokes: while the editor holds work this records
    /// the destination (only if no question is already showing) and asks.
    /// Returns false when the editor intercepted the request.
    pub fn switch_room(&mut self, room: Room) -> bool {
        self.switch_room_guarded(room, false, None)
    }

    /// A room-tab click. Keep the requested room and let the editor ask about
    /// unsaved strokes before switching.
    /// With nothing to lose this is an ordinary switch that hands the close a
    /// real Tx, so leaving a fullscreen video restores the OS window. Returns
    /// false when the editor is asking and the room did not change yet.
    pub fn switch_room_guarded(&mut self, room: Room, ring: bool, tx: Option<&mut Tx>) -> bool {
        self.switch_room_guarded_focus(
            room,
            Some(crate::captures_viewer::FocusTarget {
                key: room.key().to_string(),
                ring,
            }),
            tx,
        )
    }

    /// A guarded room switch that also carries the tab focus must land on when
    /// the switch really runs, however late that is. A bumper names the tab it
    /// asked for, so the controller reaches it even after a save reply.
    pub fn switch_room_guarded_focus(
        &mut self,
        room: Room,
        focus: Option<crate::captures_viewer::FocusTarget>,
        tx: Option<&mut Tx>,
    ) -> bool {
        if room == Room::Settings {
            self.open_settings();
            return true;
        }
        self.request_destination(
            crate::captures_viewer::Destination::Nav(crate::captures_viewer::PendingNav::Room {
                room,
                focus,
            }),
            tx,
        )
    }

    /// A history move is a leave request like any other: the index and the
    /// room change only once the editor has been answered, in open_pending_nav.
    pub fn switch_room_history(&mut self, room: Room, index: usize, tx: Option<&mut Tx>) -> bool {
        if room == Room::Settings {
            self.open_settings();
            return true;
        }
        self.request_destination(
            crate::captures_viewer::Destination::Nav(crate::captures_viewer::PendingNav::History {
                room,
                index,
            }),
            tx,
        )
    }

    /// Switches rooms, giving the close a Tx so leaving a fullscreen video
    /// restores the OS window instead of leaving it stuck fullscreen. Only an
    /// accepted destination runs this; every request goes through switch_room.
    pub(crate) fn switch_room_tx(&mut self, room: Room, tx: Option<&mut Tx>) {
        if room == Room::Settings {
            self.open_settings();
            return;
        }
        self.record_room_history(room);
        self.switch_room_without_history(room, tx);
    }

    /// Runs a room change that has already been accepted. Private to the crate
    /// so nothing can skip the guard in switch_room.
    pub(crate) fn switch_room_without_history(&mut self, room: Room, tx: Option<&mut Tx>) {
        self.chrome.navigation_epoch = self.chrome.navigation_epoch.wrapping_add(1);
        if self.palette_open {
            self.close_palette();
        }
        if room == Room::Settings {
            self.open_settings();
            return;
        }
        if self.settings_open {
            self.hide_settings();
        }
        self.close_captures();
        let prev_room = self.room;
        let prev_cache_room = Self::cache_room_for(self.room);
        let next_cache_room = Self::cache_room_for(room);
        if prev_cache_room != next_cache_room {
            if prev_cache_room == CacheRoom::Music || next_cache_room == CacheRoom::Music {
                self.set_music_room_visible(next_cache_room == CacheRoom::Music);
            }
            if prev_cache_room == CacheRoom::Music {
                self.trim_music_art();
            }
            if prev_cache_room == CacheRoom::Library {
                if self.status != HostStatus::Standalone {
                    self.discard_capture_list();
                }
                self.images.borrow_mut().evict_room(CacheRoom::Captures);
            }
            self.images
                .borrow_mut()
                .clear_failed_for_room(next_cache_room);
        }
        if room != self.room {
            self.room_dir = if room.tab_index() >= self.room.tab_index() {
                1.0
            } else {
                -1.0
            };
        }
        if room != self.room
            && self
                .web_host
                .active
                .as_ref()
                .is_some_and(|k| k.is_ephemeral_on_room_leave())
        {
            self.close_web_surface();
        }
        if self.room == Room::Music && room != Room::Music {
            self.media.music_home_library_reserved = false;
            self.media.music_menu = None;
            self.media.music_playlist_sheet = None;
            self.media.music_folder_naming = None;
            self.media.music_delete_confirm_uri = None;
            self.media.music_immersion_drawer = None;
            self.media.request_exit_music_fullscreen();
        }
        if self.room == Room::Discord && room != Room::Discord {
            self.hide_discord_stage();
        }
        self.close_capture_overlay_for_navigation(tx);
        self.room = room;
        if room == Room::Discord {
            self.read_discord_messages();
        }
        self.props_open = false;
        self.disarm_confirm();
        self.close_game_page_sheets();
        self.library_more_open = false;
        self.library_add_open = false;
        if room != Room::Library {
            self.exit_select_mode();
        }
        self.context_menu = None;
        self.open_dropdown = None;
        match room {
            Room::Library => self.on_library_room_enter(),
            Room::Music => self.enter_music_room(),
            Room::Discord | Room::Settings => {}
        }
        self.on_room_switched(prev_room, room);
    }

    pub fn open_context_menu(&mut self, target: ContextMenuTarget, x: f32, y: f32) {
        self.open_context_menu_anchored(target, x, y, None);
    }

    pub fn open_context_menu_at_element(&mut self, target: ContextMenuTarget, key: &str) {
        self.open_context_menu_anchored(target, 0.0, 0.0, Some(key.to_string()));
    }

    fn open_context_menu_anchored(
        &mut self,
        target: ContextMenuTarget,
        x: f32,
        y: f32,
        anchor_key: Option<String>,
    ) {
        self.library_more_open = false;
        self.library_add_open = false;
        self.open_dropdown = None;
        if let ContextMenuTarget::GameCard(ref gid) = target
            && self
                .active_card(gid)
                .is_some_and(|g| g.store == "riot" && g.installed && !g.is_running)
        {
            self.load_riot_accounts();
        }
        self.context_menu = Some(ContextMenuState {
            target,
            x,
            y,
            open_submenu: None,
            anchor_key,
        });
    }

    pub fn close_context_menu(&mut self) {
        self.context_menu = None;
    }

    pub fn toggle_library_add(&mut self) {
        let next = !self.library_add_open;
        self.library_more_open = false;
        self.context_menu = None;
        self.open_dropdown = None;
        self.library_add_open = next;
    }

    pub fn toggle_hide_game(&mut self, id: &str) {
        let id = self.library_id(id);
        let mut hidden = self.hidden_cards();
        if let Some(pos) = hidden.iter().position(|g| g.eq_ignore_ascii_case(id)) {
            hidden.remove(pos);
        } else {
            hidden.push(id.to_owned());
        }
        self.save_hidden_games(hidden);
    }

    pub fn toggle_dropdown(&mut self, which: OpenDropdown) {
        self.library_more_open = false;
        self.library_add_open = false;
        self.context_menu = None;
        if self.open_dropdown == Some(which) {
            self.open_dropdown = None;
        } else {
            self.open_dropdown = Some(which);
        }
    }

    pub fn close_dropdown(&mut self) {
        self.open_dropdown = None;
    }

    /// Leaving a game dismisses its sheets and cancels drafts in Options.
    pub fn close_game_page_sheets(&mut self) {
        self.game_page.description_open = false;
        self.game_page.achievements_open = false;
        self.cancel_manage_sheet();
    }

    /// Every way back from Options discards an uncommitted start-options draft; Enter saves it.
    pub fn close_manage_sheet(&mut self) {
        self.dismiss_manage_sheet();
    }

    /// Escape, Back, mouse Back, controller B and switching away all discard the draft.
    pub fn cancel_manage_sheet(&mut self) {
        self.dismiss_manage_sheet();
    }

    fn dismiss_manage_sheet(&mut self) {
        self.game_page.manage_open = false;
        self.props_open = false;
        self.game_page.pending_choice = None;
        if self.game_page.launch_opts_editing {
            self.game_page.launch_opts_editing = false;
            let saved = self
                .game_props
                .as_ref()
                .and_then(|p| p.launch_options.clone())
                .unwrap_or_default();
            if self.props_launch_opts.text != saved {
                self.props_launch_opts.text = saved;
                self.props_launch_opts.sync_invariants();
            }
        }
        if self.manage_confirm_armed() {
            self.disarm_confirm();
        }
        self.release_draft_copy();
    }

    /// Whether a settings row's confirmation is waiting for its second press.
    fn manage_confirm_armed(&self) -> bool {
        self.uninstall_confirm
            || self.armed_confirm.as_ref().is_some_and(|(key, _)| {
                matches!(
                    key.as_str(),
                    "gp-uninstall"
                        | "gp-verify"
                        | "gp-rebuild-shaders"
                        | "gp-cancel-transfer"
                        | "gp-dequeue-transfer"
                )
            })
    }

    pub fn game_page_sheet_open(&self) -> bool {
        (self.game_page.description_open || self.game_page.achievements_open)
            && self.game_overview_visible()
    }

    pub fn open_settings(&mut self) {
        if self.settings_open {
            return;
        }
        self.context_menu = None;
        self.open_dropdown = None;
        self.close_game_page_sheets();
        self.library_more_open = false;
        self.media.music_menu = None;
        self.media.music_playlist_sheet = None;
        self.media.music_folder_naming = None;
        self.media.music_immersion_drawer = None;
        self.media.music_delete_confirm_uri = None;
        self.media.request_exit_music_fullscreen();
        self.library_add_open = false;
        self.settings_open = true;
        self.on_settings_opened();
        self.wp4_load_settings_all();
    }

    pub(crate) fn hide_settings(&mut self) {
        if self.wp4.steam_panel_open {
            self.wp4_steam_close_panel();
        }
        self.media.captures_ui.stop_listening();
        self.settings_open = false;
        self.chrome.settings_opened_at.set(None);
        self.open_dropdown = None;
        self.wp4.reveal = None;
        self.wp4.reveal_focus = None;
        self.dismiss_settings_dialog();
        self.wp4.download_hours_open = false;
        self.wp4.monitor.menu = false;
        self.wp4.monitor.size_menu = false;
        self.wp4.get_store_menu_open = false;
        self.wp4.account_menu_store = None;
        self.wp4.account_menu_confirm_id = None;
        self.media.captures_ui.settings_open_choice = None;
        self.pc.settings_section = self.pc.settings_section.tab();
        self.pc.settings_query.text.clear();
        self.pc.settings_query.sync_invariants();
    }

    pub fn close_settings(&mut self) {
        if self.settings_open {
            self.hide_settings();
            self.show_pending_music_service();
            self.track_room_telemetry(self.room);
        }
    }

    pub fn toggle_settings(&mut self) {
        if self.settings_open {
            self.close_settings();
        } else {
            self.pc.settings_section = match self.room {
                Room::Library => crate::settings_state::SettingsSection::Library,
                _ => crate::settings_state::SettingsSection::General,
            };
            self.open_settings();
        }
    }

    #[cfg(test)]
    pub fn open_game_page(&mut self, id: &str) {
        self.select_game_in_library(id, None);
    }

    pub fn is_confirm_armed(&self, key: &str) -> bool {
        self.armed_confirm.as_ref().is_some_and(|(k, _)| k == key)
    }

    pub fn disarm_confirm(&mut self) -> bool {
        let was_armed = self.armed_confirm.take().is_some() || self.uninstall_confirm;
        self.armed_confirm_at = None;
        self.delete_key_held = false;
        self.uninstall_confirm = false;
        was_armed
    }

    #[cfg(test)]
    pub fn arm_or_confirm_game_uninstall(&mut self, id: &str, tx: &mut Tx) {
        const KEY: &str = "gp-uninstall";
        const ARMED_SECS: f64 = 4.0;
        if self.is_confirm_armed(KEY) {
            self.disarm_confirm();
            self.uninstall_game(id);
        } else {
            let deadline = self.clock_secs + ARMED_SECS;
            self.armed_confirm = Some((KEY.to_string(), deadline));
            self.uninstall_confirm = true;
            tx.wake_after_key(WAKE_CONFIRM_ARM, Duration::from_secs_f64(ARMED_SECS));
        }
    }

    pub fn open_key_modal(&mut self, tx: &mut Tx) {
        self.key_modal_open = true;
        self.key_submitting = false;
        self.key_input.text.clear();
        self.key_input.sync_invariants();
        self.key_preview = None;
        self.reset_key_modal_fields();
        tx.focus("activate-key-input", false);
        self.preview_clipboard_key();
    }

    pub fn close_key_modal(&mut self) {
        self.key_modal_open = false;
        self.key_submitting = false;
    }

    #[cfg(test)]
    pub fn dismiss_top_layer(&mut self) -> bool {
        let mut tx = Tx::default();
        self.dismiss_top_layer_tx(&mut tx)
    }

    pub fn dismiss_top_layer_tx(&mut self, _tx: &mut Tx) -> bool {
        if self.today.messages_open {
            self.close_messages(_tx);
            return true;
        }
        if self.today.open {
            self.today_close();
            return true;
        }
        if self.whats_new.sheet_open {
            if self.whats_new.not_now && !self.whats_new.busy() {
                self.set_aside_update_sheet();
            }
            return true;
        }
        if self.chrome.gamepad_paused {
            self.chrome.gamepad_paused = false;
            return true;
        }
        if self.dismiss_clip_dialog() || self.disarm_confirm() {
            return true;
        }
        if self.capture_overlay_open() {
            return self.dismiss_capture_overlay_escape(_tx);
        }
        if self.web_host.is_open() {
            self.close_web_surface();
            return true;
        }
        if self.context_menu.is_some() {
            self.close_context_menu();
            return true;
        }
        if self.open_dropdown.is_some() {
            self.open_dropdown = None;
            return true;
        }
        if self.wp4.get_store_menu_open {
            self.wp4.get_store_menu_open = false;
            return true;
        }
        if self.wp4.account_menu_store.take().is_some() {
            self.wp4.account_menu_confirm_id = None;
            return true;
        }
        if self.library_more_open {
            self.library_more_open = false;
            return true;
        }
        if self.library_add_open {
            self.library_add_open = false;
            return true;
        }
        if self.room == Room::Music && self.media.music_menu.is_some() {
            self.media.music_menu = None;
            self.media.music_delete_confirm_uri = None;
            return true;
        }
        if self.lib.selecting {
            self.exit_select_mode();
            return true;
        }
        if self.downloads.open {
            self.close_downloads();
            return true;
        }
        if self.palette_open {
            self.close_palette();
            return true;
        }
        if self.wp4.report_open {
            self.wp4_close_report();
            return true;
        }
        if self.key_modal_open {
            self.close_key_modal();
            return true;
        }
        // Settings paints above the game page, so Escape must close it before
        // reaching a sheet that is still fading underneath.
        if self.settings_open {
            self.dismiss_settings_escape();
            return true;
        }
        if self.game_page_sheet_open() {
            if self.game_page.achievements_open {
                self.game_page.achievements_open = false;
            } else {
                self.game_page.description_open = false;
            }
            return true;
        }
        if self.game_settings_draft() {
            self.cancel_manage_sheet();
            return true;
        }
        if self.media.captures_ui.open {
            if self.media.captures_ui.clips.picked.is_some() {
                self.media.captures_ui.clips.reset_selection();
                return true;
            }
            self.close_captures();
            return true;
        }
        if self.setup.beat.is_some() {
            self.finish_tour();
            return true;
        }
        if self.props_open {
            self.props_open = false;
            return true;
        }
        if self.lib.folder_edit.is_some() {
            self.cancel_folder_edit();
            return true;
        }
        if self.back_from_game(_tx) {
            return true;
        }
        if self.room == Room::Library {
            if !self.library_search.text.is_empty() {
                self.library_search.text.clear();
                self.library_search.sync_invariants();
                return true;
            }
            if !self.library_all_games && self.library_search_open {
                self.library_search_open = false;
                return true;
            }
        }
        if self.room == Room::Library
            && (self.library_all_games || self.library_show_hidden || self.lib.filter.active())
        {
            self.leave_all_games(_tx);
            return true;
        }
        false
    }

    pub fn dismiss_settings_escape(&mut self) {
        if self.dismiss_settings_dialog() {
            return;
        }
        if self.open_dropdown.is_some() {
            self.close_dropdown();
            return;
        }
        if self.media.captures_ui.settings_open_choice.take().is_some() {
            return;
        }
        if self.media.captures_ui.stop_listening() {
            return;
        }
        if std::mem::take(&mut self.wp4.monitor.menu)
            | std::mem::take(&mut self.wp4.monitor.size_menu)
        {
            return;
        }
        if self.wp4.download_hours_open {
            self.wp4.download_hours_open = false;
            return;
        }
        if self.wp4.get_store_menu_open {
            self.wp4.get_store_menu_open = false;
            return;
        }
        if self.wp4.account_menu_store.take().is_some() {
            return;
        }
        self.close_settings();
    }
}
