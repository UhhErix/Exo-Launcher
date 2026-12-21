use super::*;

impl AppState {
    #[cfg(windows)]
    pub fn call_host_async<R, F>(&self, method: &str, params: serde_json::Value, on_done: F)
    where
        R: exo_rpc::DeserializeOwned + Send + 'static,
        F: FnOnce(&mut AppState, Result<R, String>) + Send + 'static,
    {
        #[cfg(test)]
        if let (Some(rpc), Some(queue)) = (self.rpc.clone(), self.test_host_updates.clone()) {
            rpc.call::<_, R>(method, &params, move |res| {
                let mapped = res.map_err(|e| e.to_string());
                queue
                    .lock()
                    .expect("test_host_updates")
                    .push(Box::new(move |s: &mut AppState| on_done(s, mapped)));
            });
            return;
        }
        #[cfg(test)]
        let test_updates = self.test_updates.clone();
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, R>(method, &params, move |res| {
                let mapped = res.map_err(|e| e.to_string());
                #[cfg(test)]
                if let Some(queue) = test_updates {
                    if let Ok(mut guard) = queue.lock() {
                        guard.push(Box::new(move |s, _| {
                            on_done(s, mapped);
                            true
                        }));
                    }
                    return;
                }
                handle.update(move |s, _| on_done(s, mapped));
            });
        }
    }

    #[cfg(windows)]
    pub(crate) fn call_current_host<R, F>(&self, method: &str, params: serde_json::Value, done: F)
    where
        R: exo_rpc::DeserializeOwned + Send + 'static,
        F: FnOnce(&mut AppState, Result<R, String>) + Send + 'static,
    {
        let generation = self.rpc_generation;
        self.call_host_async(method, params, move |s, result| {
            if s.rpc_generation == generation && s.rpc.is_some() {
                done(s, result);
            }
        });
    }

    pub fn apply_music_playback(&mut self, pb: Option<MusicPlayback>) -> bool {
        let Some(mut next) = pb else {
            let had = self.media.playback.take().is_some();
            #[cfg(windows)]
            if had {
                self.update_music_taskbar();
            }
            self.images.borrow_mut().clear_inline_art();
            self.media.current_art_key = None;
            self.media.current_art = None;
            return had;
        };
        let inline_data = next.artwork_data_url.take();
        let allowed_url = next
            .artwork_url
            .as_deref()
            .filter(|u| !u.is_empty() && remote_art::is_allowed_https(u))
            .map(remote_art::canonical_cache_key);
        let art_key = if let Some(ref u) = allowed_url {
            format!("url:{u}")
        } else if inline_data.as_deref().is_some_and(|d| !d.is_empty()) {
            format!("inline:{}|{}|{}", next.title, next.artist, next.album)
        } else {
            String::new()
        };
        let next_art_key = (!art_key.is_empty()).then_some(art_key);
        let track_art_changed = self.media.current_art_key != next_art_key;
        if track_art_changed {
            self.images.borrow_mut().clear_inline_art();
            self.media.current_art_key = next_art_key;
            self.media.current_art = None;
            if allowed_url.is_none()
                && let Some(ref data_url) = inline_data
                && let Some(cache) = self.image_cache.as_ref()
                && let Some(b64) = data_url.split_once("base64,").map(|(_, b)| b)
                && let Some(bytes) = exo_rpc::base64::decode(b64)
            {
                let scale = self.effective_scale();
                self.media.current_art = Some(cache.load_scaled_with_limits(
                    bytes,
                    960.0,
                    scale,
                    rune::ImageLimits::new().with_first_frame_only(true),
                ));
            }
        }
        let redraw = match self.media.playback.as_ref() {
            None => true,
            Some(prev) => {
                let meta_changed = prev.provider != next.provider
                    || prev.source != next.source
                    || prev.status != next.status
                    || prev.title != next.title
                    || prev.artist != next.artist
                    || prev.album != next.album
                    || prev.duration_ms != next.duration_ms
                    || prev.can_play != next.can_play
                    || prev.can_pause != next.can_pause
                    || prev.can_next != next.can_next
                    || prev.can_prev != next.can_prev;
                let progress = |p: &MusicPlayback| match (p.position_ms, p.duration_ms) {
                    (Some(pos), Some(dur)) if dur > 0 => (pos as f32 / dur as f32).clamp(0.0, 1.0),
                    _ => 0.0,
                };
                if meta_changed || track_art_changed {
                    true
                } else if !next.is_playing() {
                    false
                } else if self.room == Room::Music {
                    let prev_sec = prev.position_ms.unwrap_or(0) / 1000;
                    let next_sec = next.position_ms.unwrap_or(0) / 1000;
                    let prev_bar = (progress(prev) * 300.0).round() as i32;
                    let next_bar = (progress(&next) * 300.0).round() as i32;
                    prev_sec != next_sec || prev_bar != next_bar
                } else {
                    let prev_bar = (progress(prev) * 164.0).round() as i32;
                    let next_bar = (progress(&next) * 164.0).round() as i32;
                    prev_bar != next_bar
                }
            }
        };
        let cleared_pending = if next.is_playing() {
            let was = self.media.music_play_pending.take().is_some();
            if was {
                self.media.music_bar_failed = None;
                self.media.music_page_failed = None;
            }
            was
        } else {
            false
        };
        #[cfg(windows)]
        let buttons_changed = crate::taskbar::Buttons::for_playback(self.media.playback.as_ref())
            != crate::taskbar::Buttons::for_playback(Some(&next));
        self.media.playback = Some(next);
        #[cfg(windows)]
        if buttons_changed {
            self.update_music_taskbar();
        }
        redraw || cleared_pending
    }

    pub fn apply_host_event_with_tx(&mut self, ev: HostEvent, tx: Option<&mut rune::Tx>) -> bool {
        // The first host event after an idle stretch can precede the next clock poll.
        let Some(tx) = tx else {
            return self.apply_host_event(ev);
        };
        let downloads = matches!(
            ev,
            HostEvent::InstallProgress(_) | HostEvent::InstallQueue(_)
        );
        let was_visible = downloads && self.show_downloads_button();
        let message = matches!(&ev, HostEvent::Raw { event, .. } if event == exo_rpc::EVENT_DISCORD_NOTIFICATION);
        if matches!(ev, HostEvent::AchievementUnlocked(_)) || message {
            self.clock_secs = self.clock_secs.max(tx.clock());
        }
        let changed = self.apply_host_event(ev);
        let toggle = downloads && was_visible != self.show_downloads_button();
        if (toggle || (message && changed)) && !self.effective_reduce_motion() {
            tx.animated();
        }
        changed || toggle
    }

    pub fn apply_host_event(&mut self, ev: HostEvent) -> bool {
        let registry = Rc::clone(&self.events);
        let redrew = registry.dispatch(self, ev);
        self.enforce_cache_bounds();
        redrew
    }

    pub fn handle_achievement_unlocked(&mut self, ev: exo_rpc::AchievementUnlockedEvent) -> bool {
        if ev.name.trim().is_empty() {
            return false;
        }
        if ev.held {
            let held = &mut self.feedback.held_achievements;
            if held.len() >= crate::achievement_overlay::QUEUE_MAX {
                held.remove(0);
            }
            held.push(ev);
            return false;
        }
        // Exo in front with the unlock in its top bar: that banner is the notification, and the
        // standalone popup stays for games.
        let busy_island = self.window_visible
            && self.chrome.window_focused
            && (self.discord_host.can_draw_call() || crate::today::discord_waiting(self));
        if busy_island || self.today_shows_unlock(&ev) {
            self.pulse_achievement(&ev);
            return true;
        }
        let popup = crate::achievement_overlay::Popup {
            name: ev.name.trim().to_string(),
            game: ev.game.trim().to_string(),
            percent: ev.percent,
            icon: ev
                .icon
                .as_deref()
                .and_then(crate::achievement_overlay::decode_icon),
        };
        let look = crate::achievement_overlay::Look {
            reduce_motion: self.settings.reduce_motion,
            text_scale: self.text_scale(),
            in_clips: self.settings.achievement_in_clips,
        };
        if crate::achievement_overlay::present(popup, look) {
            return false;
        }
        self.pulse_achievement(&ev);
        true
    }

    fn pulse_achievement(&mut self, ev: &exo_rpc::AchievementUnlockedEvent) {
        self.answers.stage(
            format!("achievement:{}", ev.game.trim()),
            exo_kit::Answer::done("+1"),
        );
    }

    pub fn show_held_achievements(&mut self) -> bool {
        let held = std::mem::take(&mut self.feedback.held_achievements);
        for ev in &held {
            self.pulse_achievement(ev);
        }
        !held.is_empty()
    }

    pub fn apply_bootstrap(&mut self, boot: ShellBootstrap) {
        self.apply_art_base(boot.art_base);
        self.apply_settings(boot.settings);
        self.apply_library(boot.library);
        self.apply_music_playback(boot.music_playback.playback);
        self.warm_library_on_startup();
        if self.room == Room::Music {
            self.load_music_room();
        }
        self.load_shell_chrome_state();
        crate::handover::reapply_restored_after_bootstrap(self);
    }

    pub fn apply_music_volume(&mut self, ev: MusicVolumeEvent) {
        let clamped = ev.level.clamp(0.0, 1.0);
        self.media.music_volume = clamped;
        self.media.music_muted = clamped <= 0.0001;
    }

    pub fn apply_capture_state(&mut self, live: CaptureLiveState) {
        self.note_capture_state(&live);
        if let Some(ref mut st) = self.media.capture_status {
            st.state = Some(live);
        } else {
            self.media.capture_status = Some(CaptureStatusReply {
                ok: true,
                state: Some(live),
                ..Default::default()
            });
        }
    }

    pub fn apply_capture_saved(&mut self, ev: CaptureSavedEvent) {
        if ev.name.is_empty() {
            return;
        }
        let is_snip = ev.kind == "snip";
        // A snip opens itself only if there is nothing in the way right now:
        // no editor holds work, no modal owns the screen, the game is not
        // covering Exo, and Exo is the window in front. Anything else only
        // increments the top-bar capture badge and never opens on its own.
        let can_open_now = is_snip
            && self.chrome.window_focused
            && !self.snip_editor_open()
            && !self.media.captures_ui.prompt_open()
            && !self.is_in_fullscreen_game(ev.in_game)
            && !self.has_blocking_modal_for_snip()
            && !self.capture_overlay_blocks_snip();
        if can_open_now {
            self.open_snip_editor_from_event(&ev, None);
        } else {
            self.feedback.capture_saving = false;
            self.answers
                .stage("top-capture-btn", exo_kit::Answer::done("Saved"));
        }
    }

    pub fn apply_capture_failed(&mut self, message: &str) {
        let text = if message.trim().is_empty() {
            "Exo Capture couldn’t do that. Try again."
        } else {
            message
        };
        self.capture_error("top-capture-btn", "Couldn't capture", text);
    }

    pub fn apply_install_queue(&mut self, ev: InstallQueueEvent) {
        self.install_queue = Some(ev);
    }

    pub fn apply_game_run_state(&mut self, ev: GameRunStateEvent) {
        self.set_copy_running(&ev.id, ev.is_running, ev.can_stop);
        self.on_game_run_state(&ev.id);
        if !self.any_game_running {
            self.show_held_achievements();
        }
    }

    pub fn apply_launch_status(&mut self, ev: LaunchStatusEvent) {
        match ev.phase.as_str() {
            "running" => self.set_copy_running(&ev.game_id, true, !ev.handoff_only),
            "stopped" | "failed" => self.mark_game_stopped(&ev.game_id),
            _ => {}
        }
        if (!ev.ok || matches!(ev.phase.as_str(), "failed" | "stopFailed"))
            && let Some(msg) = ev.message.filter(|m| !m.trim().is_empty())
        {
            self.game_failed(
                &ev.game_id,
                if ev.phase == "stopFailed" {
                    "Couldn't stop"
                } else {
                    "Couldn't start"
                },
                msg,
            );
        }
    }

    pub fn apply_app_update_state(&mut self, ev: AppUpdateStateEvent) {
        self.pc.checking_update = ev.state == "checking";
        self.pc.installing_update =
            matches!(ev.state.as_str(), "downloading" | "applying" | "restarting");
        if matches!(ev.state.as_str(), "idle" | "failed") {
            self.pc.update_progress = None;
        }
        self.app_update_state = ev.state;
    }

    /// Puts a live, bootstrapped connection in place: the first start and every reconnection reach the shell the same
    /// way, with the host's bootstrap answer applied to this state and the same warm-up calls made afterwards.
    #[cfg(windows)]
    pub fn adopt_connection(
        &mut self,
        client: Arc<RpcClient>,
        boot: ShellBootstrap,
        handle: rune::AppHandle<AppState>,
        generation: u64,
    ) {
        self.handle = Some(handle);
        self.rpc_generation = generation;
        if client.is_closed() {
            self.host_disconnected("Exo closed the connection.".into());
            return;
        }
        self.adopt_connected_state(client, boot, generation);
    }

    /// The state half of `adopt_connection`: installs the connection, applies `ShellBootstrap`, warms host rooms,
    /// and restores whichever room/selection/sheet the user was viewing before a transient pipe drop.
    #[cfg(windows)]
    pub fn adopt_connected_state(
        &mut self,
        client: Arc<RpcClient>,
        boot: ShellBootstrap,
        generation: u64,
    ) {
        let is_reconnect = self.boot.bootstrapped_frames.is_some();
        let prior_room = self.room;
        let prior_settings_open = self.settings_open;
        let prior_selected_game = self.selected_game_id.clone();

        self.rpc_generation = generation;
        self.rpc = Some(client);
        self.lib.library_sequence = 0;
        self.lib.account_revision = 0;
        self.lib.store_status.clear();
        self.lib.store_checks_after = 0;
        self.retire_store_requests();
        self.retire_game_page_requests();
        self.retire_settings_writes();
        self.lib.library_error = None;
        self.lib.refresh_request = self.lib.refresh_request.wrapping_add(1);
        self.lib.refresh_all_active = false;
        self.handover.ready_sent.set(false);
        self.status = HostStatus::Connected;
        self.reconnecting = false;
        self.boot.room_crash.take();
        self.boot.update_controls_ok = false;
        self.boot.launch_token = None;
        self.boot.healthy_in_flight = false;
        self.boot.bootstrapped_frames = Some(crate::render_progress::frames());
        self.chrome.pending_open_requested = false;
        if self.wp4.web_prefs_saving {
            self.wp4.web_prefs_saving = false;
            self.wp4.web_prefs = self.pc.web_preferences.clone();
        }
        let page_before_boot = self.game_page.generation;
        self.apply_bootstrap(boot);
        self.update_music_taskbar();
        self.wp4_warm_startup();
        self.discord_voice_refresh();

        if is_reconnect {
            // Keep the restored room uncovered while background update check completes after a transient pipe drop.
            self.whats_new.boot_hold_active = false;
            self.room = prior_room;
            self.refresh_visible_lyrics();
            self.settings_open = prior_settings_open;
            if let Some(ref gid) = prior_selected_game
                && self.game_page.generation == page_before_boot
                && self.games.iter().any(|g| &g.id == gid)
            {
                self.selected_game_id = Some(gid.clone());
                self.load_game_page_data(gid);
            }
            if prior_settings_open || prior_room == Room::Settings {
                self.load_monitor();
                self.wp4_reload_settings();
            }
        }
    }

    /// The pipe under an established connection ended. The window keeps showing the shell with a non-blocking
    /// `"Reconnecting…"` status line while a backoff reconnect runs behind it.
    #[cfg(windows)]
    pub fn host_disconnected(&mut self, why: String) {
        self.rpc = None;
        self.retire_store_requests();
        self.retire_game_page_requests();
        self.retire_settings_writes();
        self.today_disconnected();
        self.reset_music_requests();
        self.media.music_start_gen = self.media.music_start_gen.wrapping_add(1);
        self.cancel_capture_writes();
        self.lib.game_holds.clear();
        if self.lib.refresh_all_active {
            self.lib.refresh_all_active = false;
            self.lib.refresh_error = Some("Connection lost. Retry refresh.".into());
        }
        self.game_page.pending_actions.clear();
        self.game_page.extras_loading = false;
        self.game_page.primary_busy = false;
        if let Some(id) = self.feedback.installing.take() {
            self.game_failed(&id, "Setup interrupted", "Press Play to check again.");
        }
        self.wp4.picking_folder = false;
        self.cancel_achievement_volume_drag();
        if self.media.music_lyrics_loading {
            self.invalidate_lyrics();
            self.media.music_lyrics_error = Some("Reconnecting to Exo…".into());
        }
        self.refreshing = false;
        self.chrome.shell_ready_sent = false;
        self.boot.healthy_in_flight = false;
        self.boot.update_controls_ok = false;
        self.boot.launch_token = None;
        if self.status == HostStatus::Connected {
            self.reconnecting = true;
            self.update_music_taskbar();
        }
        let _ = why;
    }

    /// The host process is gone (or never answered). This is the screen that offers a restart, not a transient drop.
    #[cfg(windows)]
    pub fn host_unavailable(&mut self, why: String) {
        self.refreshing = false;
        self.reconnecting = false;
        self.status = HostStatus::Error(why.clone());
        self.update_music_taskbar();
    }
}
