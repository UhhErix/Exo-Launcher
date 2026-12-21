use super::*;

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

fn emit_window_full_screen(s: &mut AppState, tx: &mut Tx, on: bool) {
    s.media.music_fullscreen_last_sent.set(Some(on));
    tx.set_full_screen(on);
    #[cfg(test)]
    s.media.music_fullscreen_requests.push(on);
}

impl AppState {
    pub(crate) fn music_fullscreen_blocked_by_overlay(&self) -> bool {
        self.settings_open
            || self.palette_open
            || self.downloads.open
            || self.key_modal_open
            || self.chrome.shortcuts_open
            || self.whats_new.sheet_open
            || self.wp4.report_open
            || self.props_open
            || self.setup.beat.is_some()
            || self.web_host.is_open()
            || self.media.captures_ui.open
            || self.context_menu.is_some()
            || self.open_dropdown.is_some()
            || self.library_more_open
            || self.library_add_open
            || self.media.music_playlist_sheet.is_some()
            || self.media.music_folder_naming.is_some()
            || self.media.music_delete_confirm_uri.is_some()
            || self.wp4_is_clients_gate_open()
            || matches!(self.status, crate::state::HostStatus::Error(_))
    }

    pub(crate) fn music_fullscreen_valid(&self) -> bool {
        self.room == Room::Music
            && self.media.music_immersion
            && self.media.music_room_state == MusicRoomState::Running
            && !self.music_fullscreen_blocked_by_overlay()
    }

    pub(crate) fn is_music_fullscreen(&self) -> bool {
        self.media.music_fullscreen
            && self.music_fullscreen_valid()
            && !self.media.music_fullscreen_external_exit.get()
    }

    fn music_fullscreen_needs_restore(&self) -> bool {
        self.media.music_fullscreen
            && self.window_visible
            && self.chrome.window_focused
            && !self.media.music_fullscreen_os_observed.get()
            && self.media.music_fullscreen_last_sent.get().is_none()
    }

    pub(crate) fn sync_observed_os_fullscreen(&self, os_fs: bool) -> bool {
        let prev_os = self.media.music_fullscreen_os_observed.replace(os_fs);
        if prev_os != os_fs {
            self.media.music_fullscreen_last_sent.set(None);
        }
        if !self.chrome.window_focused || !self.window_visible {
            self.media.music_fullscreen_os_confirmed.set(false);
        } else if os_fs {
            if self.media.music_fullscreen {
                self.media.music_fullscreen_os_confirmed.set(true);
                self.media.music_fullscreen_external_exit.set(false);
            }
        } else if self.media.music_fullscreen && self.media.music_fullscreen_os_confirmed.get() {
            self.media.music_fullscreen_os_confirmed.set(false);
            self.media.music_fullscreen_external_exit.set(true);
        }
        let invalid_while_on = self.media.music_fullscreen && !self.music_fullscreen_valid();
        let game_started = self.media.music_fullscreen
            && !self.media.music_fullscreen_prev_game_running
            && self.any_game_running;
        let external_exit =
            self.media.music_fullscreen && self.media.music_fullscreen_external_exit.get();
        let os_stuck_on = !self.media.music_fullscreen
            && os_fs
            && self.media.music_fullscreen_last_sent.get() != Some(false);
        let pending_exit = self.media.music_fullscreen_exit_pending
            && self.media.music_fullscreen_last_sent.get() != Some(false);
        invalid_while_on
            || game_started
            || external_exit
            || os_stuck_on
            || pending_exit
            || self.music_fullscreen_needs_restore()
    }

    pub(crate) fn reconcile_music_fullscreen(&mut self, tx: &mut Tx) -> bool {
        let game_started = !self.media.music_fullscreen_prev_game_running && self.any_game_running;
        self.media.music_fullscreen_prev_game_running = self.any_game_running;
        let external_exit =
            self.media.music_fullscreen && self.media.music_fullscreen_external_exit.get();
        let invalid =
            self.media.music_fullscreen && (!self.music_fullscreen_valid() || game_started);
        let os_stuck = !self.media.music_fullscreen
            && self.media.music_fullscreen_os_observed.get()
            && self.media.music_fullscreen_last_sent.get() != Some(false);
        let pending = self.media.music_fullscreen_exit_pending
            && self.media.music_fullscreen_last_sent.get() != Some(false);
        let mut changed = false;
        if external_exit || invalid || os_stuck || pending {
            set_music_fullscreen_inner(self, tx, false, "", external_exit && !os_stuck && !pending);
            changed = true;
        } else if self.music_fullscreen_needs_restore() {
            emit_window_full_screen(self, tx, true);
            changed = true;
        }
        changed
    }
}

fn set_music_fullscreen_inner(
    s: &mut AppState,
    tx: &mut Tx,
    on: bool,
    return_key: &str,
    os_already_exited: bool,
) {
    if on {
        if s.room != Room::Music
            || s.media.music_room_state != MusicRoomState::Running
            || s.music_fullscreen_blocked_by_overlay()
        {
            return;
        }
        let opened_immersion = !s.media.music_immersion;
        if opened_immersion {
            open_music_immersion(s, tx, return_key);
        }
        s.media.music_fullscreen = true;
        s.media.music_fullscreen_opened_immersion = opened_immersion;
        s.media.music_fullscreen_exit_pending = false;
        s.media.music_fullscreen_external_exit.set(false);
        s.media
            .music_fullscreen_os_confirmed
            .set(s.media.music_fullscreen_os_observed.get());
        s.media.music_menu = None;
        s.wake_immersion_controls(None);
        tx.request_poll();
        emit_window_full_screen(s, tx, true);
        s.sync_chrome_layout();
    } else {
        let was_fs = s.media.music_fullscreen;
        let was_os = s.media.music_fullscreen_os_observed.get();
        let was_pending = s.media.music_fullscreen_exit_pending;
        let close_imm = s.media.music_fullscreen_opened_immersion;
        s.media.music_fullscreen = false;
        s.media.music_fullscreen_opened_immersion = false;
        s.media.music_fullscreen_exit_pending = false;
        s.media.music_fullscreen_os_confirmed.set(false);
        s.media.music_fullscreen_external_exit.set(false);
        s.wake_immersion_controls(None);
        s.wake_top_bar_from_input();
        if !os_already_exited && (was_fs || was_os || was_pending) {
            emit_window_full_screen(s, tx, false);
        }
        if close_imm && s.media.music_immersion {
            close_music_immersion(s, tx);
        }
        s.sync_chrome_layout();
    }
}

pub(crate) fn set_music_fullscreen(s: &mut AppState, tx: &mut Tx, on: bool, return_key: &str) {
    set_music_fullscreen_inner(s, tx, on, return_key, false);
}

pub(crate) fn enter_music_fullscreen(s: &mut AppState, tx: &mut Tx, return_key: &str) {
    set_music_fullscreen(s, tx, true, return_key);
}

pub(crate) fn exit_music_fullscreen(s: &mut AppState, tx: &mut Tx) {
    set_music_fullscreen(s, tx, false, "");
}

pub(crate) fn toggle_music_fullscreen(s: &mut AppState, tx: &mut Tx, return_key: &str) {
    let next = !s.media.music_fullscreen;
    set_music_fullscreen(s, tx, next, return_key);
}

pub(crate) fn close_music_immersion(s: &mut AppState, tx: &mut Tx) {
    s.media.music_fullscreen_opened_immersion = false;
    if s.media.music_fullscreen || s.media.music_fullscreen_os_observed.get() {
        set_music_fullscreen(s, tx, false, "");
    }
    if s.media.music_immersion {
        s.media.music_immersion = false;
        s.media.music_immersion_drawer = None;
        s.refresh_visible_lyrics();
        s.media.music_lyrics_scrolled_idx = None;
        s.wake_immersion_controls(None);
        s.wake_top_bar_from_input();
        s.media.sync_live_music_progress();
        s.sync_chrome_layout();
        let target = s
            .media
            .music_immersion_return_focus
            .take()
            .unwrap_or_else(|| "music-immersion".to_string());
        tx.focus(target, false);
    }
}

pub(crate) fn handle_fullscreen_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.logo || ev.mods.ctrl || ev.mods.alt || ev.mods.cmd {
        return false;
    }
    if ev.key == Key::Escape && !ev.mods.shift {
        if s.media.music_fullscreen || s.media.music_fullscreen_os_observed.get() {
            if s.room == Room::Music && s.media.music_room_state == MusicRoomState::Running {
                if s.media.music_menu.is_some() {
                    s.media.music_menu = None;
                    s.wake_immersion_controls(Some(tx));
                    return true;
                }
                if s.media.music_immersion_drawer == Some(MusicPanel::Devices) {
                    s.media.music_immersion_drawer = None;
                    s.wake_immersion_controls(Some(tx));
                    return true;
                }
            }
            close_music_immersion(s, tx);
            return true;
        }
        return false;
    }
    if ev.key == Key::Function(11) && !ev.mods.shift {
        if tx.text_focused()
            || s.media.music_playlist_sheet.is_some()
            || s.media.music_folder_naming.is_some()
            || s.media.music_menu.is_some()
        {
            return false;
        }
        if s.media.music_fullscreen {
            set_music_fullscreen(s, tx, false, "");
            return true;
        }
        if s.room == Room::Music
            && s.media.music_room_state == MusicRoomState::Running
            && !s.music_fullscreen_blocked_by_overlay()
            && s.media.music_menu.is_none()
            && (s.media.music_immersion || s.media.has_music_track())
        {
            set_music_fullscreen(s, tx, true, "music-dock-fullscreen");
            return true;
        }
        return false;
    }
    false
}
