use super::*;

pub(super) const MAX_MUSIC_HISTORY: usize = 64;
pub(super) const MAX_MUSIC_QUEUE_HISTORY: usize = 200;

impl AppState {
    /// Proof fixtures load all their art up front: hold a budget that fits it all (one picture
    /// shared by several sizes counts once per size), so neither the fixture's own inserts nor a
    /// shot at a larger zoom evict art the shot then draws.
    #[cfg(test)]
    pub(crate) fn hold_proof_image_budget(&self) {
        self.last_scale_bucket.set(u8::MAX);
        self.images.borrow_mut().set_budget(1 << 30, 512);
    }

    pub fn sync_budget_for_scale(&self, scale: f32) {
        if scale.is_finite() && scale > self.display_scale.get() {
            self.display_scale.set(scale);
        }
        let bucket = scale_bucket(scale);
        if bucket > self.last_scale_bucket.get() {
            self.last_scale_bucket.set(bucket);
            self.images.borrow_mut().set_budget_for_scale(scale);
        }
    }

    pub fn cache_room_for(room: Room) -> CacheRoom {
        match room {
            Room::Library => CacheRoom::Library,
            Room::Discord => CacheRoom::Global,
            Room::Music => CacheRoom::Music,
            Room::Settings => CacheRoom::Global,
        }
    }

    pub fn current_cache_room(&self) -> CacheRoom {
        if self.media.captures_ui.open {
            CacheRoom::Captures
        } else {
            Self::cache_room_for(self.room)
        }
    }

    #[cfg(test)]
    pub fn cache_stats(&self) -> (usize, usize, usize, usize) {
        let mut images = self.images.borrow_mut();
        images.refresh_sizes_and_evict();
        (
            images.len(),
            images.total_bytes(),
            images.len(),
            images.total_bytes(),
        )
    }

    pub fn preload_visible_covers_sync(&self, scale: f32) {
        self.startup_disk_art.set(true);
        let mut images: Vec<Image> = Vec::new();
        if self.room == Room::Library
            && self.art_base.covers_dir.is_some()
            && !self.games.is_empty()
        {
            let snap = self.library_snapshot();
            if crate::typecast::active(self) {
                if let Some(game) = crate::typecast::featured(self, &snap) {
                    let width = crate::typecast::hero_width(self);
                    images.extend(self.hero_image_sized(game, width, scale));
                }
            } else if self.game_overview_visible()
                && let Some(sel) = self.selected_game()
                && self.lib.pane_art_pending_id.as_deref() != Some(&sel.id)
            {
                let (vw, _) = crate::library::viewport(self);
                images.extend(self.hero_image_sized(sel, vw, scale));
                images.extend(self.logo_image(sel, scale, CacheRoom::Library));
            }
        }
        self.startup_disk_art.set(false);
        for img in images {
            let _ = img.wait();
        }
    }

    pub fn enforce_cache_bounds(&mut self) {
        if self.media.music_history.len() > MAX_MUSIC_HISTORY {
            let excess = self.media.music_history.len() - MAX_MUSIC_HISTORY;
            self.media.music_history.drain(..excess);
        }
        if self.media.music_queue_history.len() > MAX_MUSIC_QUEUE_HISTORY {
            let excess = self.media.music_queue_history.len() - MAX_MUSIC_QUEUE_HISTORY;
            self.media.music_queue_history.drain(..excess);
        }
    }

    pub(super) fn discard_capture_list(&mut self) {
        let ui = &mut self.media.captures_ui;
        ui.list = None;
        ui.list_kind.clear();
        ui.list_gen = ui.list_gen.wrapping_add(1);
        ui.loading = false;
        ui.loading_more = false;
    }

    pub(super) fn trim_music_art(&self) {
        self.images
            .borrow_mut()
            .evict_room_to_budget(CacheRoom::Music, 16 << 20, 40);
    }

    fn reclaim_memory_caches(&mut self, clear_all_images: bool) {
        self.enforce_cache_bounds();
        *self.library_snapshot.borrow_mut() = None;
        if clear_all_images
            || !self
                .media
                .playback
                .as_ref()
                .is_some_and(MusicPlayback::is_playing)
        {
            self.media.current_art = None;
            self.images.borrow_mut().clear_inline_art();
            self.media.current_art_key = None;
        }
        crate::library_look::clear_art_bounds_cache();
        crate::typecast::clear_cache();
        crate::captures_view::clear_photo_dim_cache();
        self.lib.clear_portrait_sources();
        self.remote_disk_ready.borrow_mut().shrink_to_fit();
        self.media.music_history.shrink_to_fit();
        if clear_all_images && !self.media.captures_ui.open {
            self.discard_capture_list();
        }
        {
            let mut images = self.images.borrow_mut();
            if clear_all_images {
                images.clear();
            } else {
                images.refresh_sizes_and_evict();
                let active = self.current_cache_room();
                if active != CacheRoom::Music {
                    images.evict_room(CacheRoom::Music);
                }
                images.evict_room_to_budget(active, 16 << 20, 40);
            }
            images.shrink_to_fit();
        }
    }

    pub fn tick_memory_sweep(&mut self, now: f64, tx: &mut Tx) {
        if self.memory_sweep.should_sweep_low_memory(now) {
            self.reclaim_memory_caches(false);
            tx.request_cold_trim();
            self.memory_sweep.reclaim_process_memory();
        }
    }

    /// A window that is on screen draws again at the next clock minute, so it keeps the pictures
    /// its last frame used; a hidden or covered one frees everything.
    pub fn on_rest(&mut self, _tx: &mut Tx) -> bool {
        if self.window_visible && !self.window_hidden_to_tray {
            self.enforce_cache_bounds();
            let mut images = self.images.borrow_mut();
            images.retain_last_view();
            images.shrink_to_fit();
        } else {
            self.reclaim_memory_caches(true);
        }
        self.memory_sweep.reclaim_process_memory();
        false
    }

    pub fn on_power(&mut self, event: rune::PowerEvent, _tx: &mut Tx) {
        if matches!(
            event,
            rune::PowerEvent::WillSleep
                | rune::PowerEvent::ScreenLocked
                | rune::PowerEvent::SessionInactive
        ) {
            self.media.captures_ui.screen_inactive = true;
            self.reclaim_memory_caches(true);
            self.memory_sweep.reclaim_process_memory();
        } else if matches!(
            event,
            rune::PowerEvent::ScreenUnlocked
                | rune::PowerEvent::DidWake { .. }
                | rune::PowerEvent::SessionActive
        ) {
            self.media.captures_ui.screen_inactive = false;
            self.refresh_capture_unseen_count();
        }
    }
}
