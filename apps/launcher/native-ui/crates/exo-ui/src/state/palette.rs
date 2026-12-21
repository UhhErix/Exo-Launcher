use super::*;

#[derive(Clone, Debug)]
pub enum PaletteTarget {
    Room(Room),
    SettingsSection(crate::settings_state::SettingsSection),
    OverlayMonitor,
    OpenGame(String),
    AddGame,
    RefreshLibrary,
    ActivateKey,
    StartTour,
    CheckUpdates,
    MinimizeWindow,
    CloseWindow,
    ReportProblem,
    PlaySelected(String),
    InstallSelected(String),
    TogglePinSelected(String),
    NewFolder,
    OpenCaptures,
    OpenDownloads,
    MusicToggle,
    MusicNext,
    MusicPrevious,
    MusicOpen,
    MusicSound,
    MusicQueue,
    ReloadInterface,
}

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub id: String,
    pub group: &'static str,
    pub title: String,
    pub detail: Option<String>,
    pub target: PaletteTarget,
}

impl AppState {
    pub fn open_palette(&mut self, tx: &mut Tx) {
        // The snip editor sits above the palette: opening it would put the
        // input behind a modal the user cannot see. Every opener (the Search
        // capsule, the controller, a shortcut) is refused here, exactly as
        // Ctrl+K already was.
        if self.capture_overlay_open() {
            return;
        }
        if self.settings_open {
            self.close_settings();
        }
        if self.downloads.open {
            self.close_downloads();
        }
        crate::music::exit_music_fullscreen(self, tx);
        self.palette_open = true;
        self.palette_needs_focus = false;
        self.palette_index = 0;
        self.palette_query.text.clear();
        self.palette_query.sync_invariants();
        self.sync_chrome_layout();
        tx.focus("palette-input", false);
    }

    pub fn close_palette(&mut self) {
        self.palette_open = false;
        self.palette_needs_focus = false;
        self.palette_index = 0;
        self.sync_chrome_layout();
    }

    pub fn palette_results(&self) -> Vec<PaletteItem> {
        let query = self.palette_query.text.trim().to_lowercase();
        let mut items = Vec::new();

        const PALETTE_ROOMS: [(Room, &[&str]); 4] = [
            (Room::Library, &[]),
            (Room::Discord, &["official", "hosted", "app"]),
            (Room::Music, &[]),
            (Room::Settings, &[]),
        ];

        for (room, keywords) in PALETTE_ROOMS {
            let label = room.label();
            if crate::palette::matches_title_and_keywords(&query, label, keywords) {
                items.push(PaletteItem {
                    id: format!("pal-room-{}", room.key()),
                    group: "Go to",
                    title: label.into(),
                    detail: None,
                    target: PaletteTarget::Room(room),
                });
            }
        }
        let extra_places: [(&str, &str, &[&str], PaletteTarget); 2] = [
            (
                "pal-place-captures",
                "Captures",
                &["screenshots", "clips", "recordings", "photos"],
                PaletteTarget::OpenCaptures,
            ),
            (
                "pal-place-downloads",
                "Downloads",
                &["queue", "install", "updates", "pause"],
                PaletteTarget::OpenDownloads,
            ),
        ];
        for (id, title, keywords, target) in extra_places {
            if crate::palette::matches_title_and_keywords(&query, title, keywords) {
                items.push(PaletteItem {
                    id: id.into(),
                    group: "Go to",
                    title: title.into(),
                    detail: None,
                    target,
                });
            }
        }

        if query.is_empty() {
            let snap = self.library_snapshot();
            let (played_ms, recent_rank) = (&snap.played_ms, &snap.recent_rank);
            let mut candidates: Vec<usize> = snap
                .library_indices
                .iter()
                .copied()
                .filter(|&i| {
                    let g = &self.games[i];
                    g.is_running
                        || played_ms[i] > 0
                        || recent_rank[i] != usize::MAX
                        || g.playtime_minutes > 0
                })
                .collect();
            if candidates.is_empty() {
                candidates = snap
                    .library_indices
                    .iter()
                    .copied()
                    .filter(|&i| self.games[i].installed)
                    .collect();
            }
            candidates.sort_by(|&ia, &ib| {
                let a = &self.games[ia];
                let b = &self.games[ib];
                b.is_running
                    .cmp(&a.is_running)
                    .then_with(|| played_ms[ib].cmp(&played_ms[ia]))
                    .then_with(|| recent_rank[ia].cmp(&recent_rank[ib]))
                    .then_with(|| b.playtime_minutes.cmp(&a.playtime_minutes))
                    .then_with(|| snap.title_lower[ia].cmp(&snap.title_lower[ib]))
            });
            let mut seen = std::collections::HashSet::new();
            let mut added = 0usize;
            for idx in candidates {
                if added >= 5 {
                    break;
                }
                let game = &self.games[idx];
                let norm = snap.title_lower[idx].trim();
                if !seen.insert(norm) {
                    continue;
                }
                added += 1;
                items.push(PaletteItem {
                    id: format!("pal-game-{}", game.id),
                    group: "Jump back in",
                    title: game.title.clone(),
                    detail: None,
                    target: PaletteTarget::OpenGame(game.id.clone()),
                });
            }
            return items;
        }

        crate::palette::append_settings_pages(&query, &mut items);
        self.append_palette_games(&query, &mut items);

        let actions: [(&str, &str, &[&str], PaletteTarget); 8] = [
            (
                "pal-action-add-game",
                "Add a game",
                &["exe", "portable"],
                PaletteTarget::AddGame,
            ),
            (
                "pal-action-key",
                "Activate a key",
                &["redeem", "code"],
                PaletteTarget::ActivateKey,
            ),
            (
                "pal-action-refresh",
                "Refresh library",
                &["scan", "rescan"],
                PaletteTarget::RefreshLibrary,
            ),
            (
                "pal-action-tour",
                "Take the tour",
                &[
                    "guide",
                    "walkthrough",
                    "onboarding",
                    "help",
                    "intro",
                    "setup",
                    "welcome",
                ],
                PaletteTarget::StartTour,
            ),
            (
                "pal-action-update",
                "Check for updates",
                &["upgrade"],
                PaletteTarget::CheckUpdates,
            ),
            (
                "pal-action-report",
                "Report a problem",
                &["bug", "issue", "feedback", "support", "logs"],
                PaletteTarget::ReportProblem,
            ),
            (
                "pal-action-minimize",
                "Minimize window",
                &[],
                PaletteTarget::MinimizeWindow,
            ),
            (
                "pal-action-close",
                "Close window",
                &["quit", "exit"],
                PaletteTarget::CloseWindow,
            ),
        ];
        for (id, title, keywords, target) in actions {
            if crate::palette::matches_title_and_keywords(&query, title, keywords) {
                items.push(PaletteItem {
                    id: id.into(),
                    group: "Actions",
                    title: title.into(),
                    detail: None,
                    target,
                });
            }
        }

        if crate::handover::reload_interface_available(self)
            && crate::palette::matches_title_and_keywords(
                &query,
                "Reload interface",
                &["reload", "restart", "swap", "interface"],
            )
        {
            items.push(PaletteItem {
                id: "pal-action-reload-interface".into(),
                group: "Actions",
                title: "Reload interface".into(),
                detail: Some(crate::handover::reload_row_detail(self).into()),
                target: PaletteTarget::ReloadInterface,
            });
        }

        self.append_palette_extras(&query, &mut items);

        items
    }

    pub fn execute_palette_target(&mut self, target: PaletteTarget, tx: &mut Tx) {
        if matches!(target, PaletteTarget::ReloadInterface) {
            if crate::handover::request_reload_interface(self) {
                self.close_palette();
            } else {
                let items = &crate::palette::cached_palette_results(self).items;
                if let Some(idx) = items
                    .iter()
                    .position(|item| matches!(item.target, PaletteTarget::ReloadInterface))
                {
                    self.palette_index = idx;
                }
            }
            return;
        }
        if self.palette_open && matches!(&target, PaletteTarget::OpenGame(_)) {
            self.lib.palette_return = Some((
                self.palette_query.text.clone(),
                self.palette_index,
                self.room,
            ));
        }
        self.close_palette();
        match target {
            PaletteTarget::Room(room) => {
                self.switch_room(room);
            }
            PaletteTarget::OverlayMonitor => {
                if self.switch_room(Room::Settings) {
                    self.wp4_jump_to_setting(&crate::settings_state::MONITOR);
                }
            }
            PaletteTarget::SettingsSection(sec) => {
                self.pc.settings_section = sec;
                self.switch_room(Room::Settings);
            }
            PaletteTarget::OpenGame(id) => self.select_game_in_library(&id, Some(tx)),
            PaletteTarget::AddGame => {
                self.request_destination(
                    crate::captures_viewer::Destination::Nav(
                        crate::captures_viewer::PendingNav::LibraryAddGame,
                    ),
                    Some(tx),
                );
            }
            PaletteTarget::RefreshLibrary => {
                self.request_destination(
                    crate::captures_viewer::Destination::Nav(
                        crate::captures_viewer::PendingNav::LibraryRefresh,
                    ),
                    Some(tx),
                );
            }
            PaletteTarget::ActivateKey => self.open_key_modal(tx),
            PaletteTarget::StartTour => self.start_tour(),
            PaletteTarget::CheckUpdates => self.manual_check_update(),
            PaletteTarget::MinimizeWindow => tx.minimize(),
            PaletteTarget::CloseWindow => tx.close_window(),
            PaletteTarget::ReportProblem => self.wp4_open_report(),
            PaletteTarget::ReloadInterface => {}
            other => self.execute_palette_extra(other, tx),
        }
    }
}
