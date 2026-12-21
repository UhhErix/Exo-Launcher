use super::*;

impl AppState {
    pub fn apply_gamepad_action_if(&mut self, action: GamepadAction, tx: &mut Tx) -> bool {
        if !matches!(action, GamepadAction::Connected(_))
            && (self.chrome.gamepad_paused || !self.chrome.window_focused)
        {
            return false;
        }
        if let GamepadAction::Connected(on) = action
            && self.gamepad_connected == on
        {
            return false;
        }
        self.apply_gamepad_action(action, tx);
        true
    }

    pub fn apply_gamepad_action(&mut self, action: GamepadAction, tx: &mut Tx) {
        self.arriving_by(crate::library_state::Arrival::Controller, |s| {
            s.gamepad_action(action, tx);
        });
    }

    fn gamepad_action(&mut self, action: GamepadAction, tx: &mut Tx) {
        if !matches!(action, GamepadAction::Connected(_)) {
            if self.chrome.gamepad_paused || !self.chrome.window_focused {
                return;
            }
            self.input_mode = InputMode::Gamepad;
        }
        let slider = matches!(tx.focused(), Some("mini-seek" | "mini-volume-slider"));
        if self.today.messages_open
            || tx.focus_within("top-bar")
            || (slider && matches!(action, GamepadAction::Left | GamepadAction::Right))
        {
            use GamepadAction::*;
            if action == Down
                && !self.today.messages_open
                && !self.settings_open
                && !self.downloads.open
                && !self.game_page_sheet_open()
                && !self.capture_overlay_open()
            {
                if self.room == Room::Library && !self.media.captures_ui.open {
                    let key = if self.game_overview_visible() {
                        "gp2-back".to_string()
                    } else if let Some(id) = crate::library::home_active_id(self) {
                        if crate::typecast::active(self) {
                            format!("typecast-card-{id}")
                        } else if self.lib.grouped {
                            format!("tile-{id}")
                        } else {
                            format!("grid-tile-{id}")
                        }
                    } else {
                        "library-filter-all".to_owned()
                    };
                    tx.scroll_into_view(key.clone());
                    tx.focus(key, true);
                } else {
                    tx.focus(self.room_stage_key(), true);
                }
                return;
            }
            let key = match action {
                Back if self.today.messages_open => Some(rune::Key::Escape),
                Confirm => Some(rune::Key::Text(" ".into())),
                Up if self.today.messages_open => Some(rune::Key::Up),
                Down if self.today.messages_open => Some(rune::Key::Down),
                Left if slider => Some(rune::Key::Left),
                Right if slider => Some(rune::Key::Right),
                Left | Right | Up => Some(rune::Key::Tab),
                _ => None,
            };
            if let Some(key) = key {
                let shift = key == rune::Key::Tab && matches!(action, Left | Up);
                tx.send_key(rune::KeyEvent {
                    key,
                    mods: rune::Mods {
                        shift,
                        ..Default::default()
                    },
                });
                return;
            }
            if self.today.messages_open && !matches!(action, Connected(_)) {
                return;
            }
        }
        match action {
            GamepadAction::Connected(on) => {
                self.gamepad_connected = on;
                if !on {
                    self.input_mode = InputMode::Pointer;
                }
            }
            GamepadAction::PrevTab => {
                if self.capture_viewer_open() {
                    self.capture_viewer_switch_slide(-1, Some(tx));
                } else if let Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) =
                    self.media.captures_ui.overlay
                {
                    let next = ed.tool.step(-1);
                    self.snip_editor_set_tool(next);
                } else {
                    crate::gamepad::cycle_room_subtab(self, -1);
                }
            }
            GamepadAction::NextTab => {
                if self.capture_viewer_open() {
                    self.capture_viewer_switch_slide(1, Some(tx));
                } else if let Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) =
                    self.media.captures_ui.overlay
                {
                    let next = ed.tool.step(1);
                    self.snip_editor_set_tool(next);
                } else {
                    crate::gamepad::cycle_room_subtab(self, 1);
                }
            }
            GamepadAction::Settings => {
                let module = tx.focused().is_some_and(|key| {
                    matches!(
                        key,
                        "top-today" | "today-bell" | "today-banner-open" | "discord-open"
                    ) || key.starts_with("mini-")
                });
                if module
                    || self.room == Room::Library
                        && self.browsing_games()
                        && !self.lib.selecting
                        && !self.settings_open
                        && !self.downloads.open
                        && !self.palette_open
                        && !self.media.captures_ui.open
                        && !self.key_modal_open
                        && tx.focused().is_some_and(|key| {
                            key.starts_with("grid-tile-")
                                || key.starts_with("tile-")
                                || key.starts_with("folder-row-")
                        })
                {
                    tx.send_key(rune::KeyEvent {
                        key: rune::Key::ContextMenu,
                        mods: rune::Mods::default(),
                    });
                } else {
                    self.toggle_settings();
                }
            }
            GamepadAction::PrevRoom => {
                let len = Room::NAV_TABS.len();
                let cur = Room::NAV_TABS
                    .iter()
                    .position(|&r| r == self.room)
                    .unwrap_or(0);
                let target = Room::NAV_TABS[(cur + len - 1) % len];
                // The bumper is a real room tab: the same guarded decision as
                // a click, with the Tx so a fullscreen video is restored. The
                // tab it asked for travels with the decision and is focused
                // only when the switch really runs, save reply included.
                self.switch_room_guarded_focus(
                    target,
                    Some(crate::captures_viewer::FocusTarget {
                        key: target.key().to_string(),
                        ring: true,
                    }),
                    Some(tx),
                );
            }
            GamepadAction::NextRoom => {
                let len = Room::NAV_TABS.len();
                let cur = Room::NAV_TABS
                    .iter()
                    .position(|&r| r == self.room)
                    .unwrap_or(0);
                let target = Room::NAV_TABS[(cur + 1) % len];
                self.switch_room_guarded_focus(
                    target,
                    Some(crate::captures_viewer::FocusTarget {
                        key: target.key().to_string(),
                        ring: true,
                    }),
                    Some(tx),
                );
            }
            GamepadAction::Search => {
                if self.palette_open {
                    self.close_palette();
                } else {
                    self.open_palette(tx);
                }
            }
            GamepadAction::Back => {
                if !self.dismiss_top_layer_tx(tx) && self.room == Room::Library {
                    crate::typecast::back(self, tx);
                }
            }
            GamepadAction::QuickPlay => {
                if self.capture_viewer_open() {
                    self.capture_viewer_toggle_play();
                } else if self.room == Room::Music {
                    self.music_control("toggle");
                } else if crate::library::quick_play::allowed(self) {
                    if self.browsing_games() {
                        crate::library::quick_play::quick_play(self, tx);
                    } else if crate::typecast::active(self) {
                        if let Some(game) =
                            crate::typecast::featured(self, &self.library_snapshot())
                        {
                            let game = self.active_game_view(game);
                            if crate::game_actions::resolve_primary_action(&game)
                                == crate::game_actions::PrimaryActionKind::Play
                                && !self.game_page.primary_busy
                            {
                                let id = game.id.clone();
                                self.launch_game(&id);
                            }
                        }
                    } else if let Some(id) = self
                        .selected_game()
                        .map(|g| self.active_game_view(g).id.clone())
                        && !self.game_page.primary_busy
                    {
                        self.launch_game(&id);
                    }
                }
            }
            GamepadAction::Confirm => {
                if self.capture_viewer_open() {
                    let is_shot = matches!(
                        self.media.captures_ui.overlay,
                        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v))
                            if v.item.kind == "screenshot"
                    );
                    if is_shot {
                        self.capture_viewer_toggle_fit_100();
                    } else {
                        self.capture_viewer_toggle_play();
                    }
                } else if self.snip_editor_open() {
                    self.snip_editor_save(tx, true);
                } else if self.setup.beat.is_some() {
                    self.setup_beat_skip();
                } else if self.palette_open {
                    crate::palette::activate_highlight(self, tx, false);
                } else if self.media.captures_ui.open && !self.settings_open && !self.downloads.open
                {
                    let target = self.media.captures_ui.selected_id.clone().or_else(|| {
                        self.media
                            .captures_ui
                            .list
                            .as_ref()
                            .and_then(|l| l.items.first().map(|it| it.id.clone()))
                    });
                    if let Some(id) = target {
                        self.capture_open(&id);
                    }
                } else if self.room == Room::Library
                    && self.lib.grouped
                    && self.browsing_games()
                    && !self.settings_open
                    && !self.downloads.open
                    && self.context_menu.is_none()
                    && self.open_dropdown.is_none()
                    && let Some(id) = tx
                        .focused()
                        .and_then(|key| key.strip_prefix("tile-"))
                        .map(str::to_owned)
                {
                    self.select_game_in_library(&id, Some(tx));
                } else if self.room == Room::Library
                    && !self.media.captures_ui.open
                    && !self.settings_open
                    && !self.downloads.open
                    && !self.game_page_sheet_open()
                    && crate::typecast::active(self)
                    && !tx
                        .focused()
                        .is_some_and(|key| key.starts_with("gp-") || key.starts_with("gp2-"))
                {
                    if let Some(id) = crate::library::home_active_id(self) {
                        self.select_game_in_library(&id, Some(tx));
                    }
                } else {
                    tx.send_key(rune::KeyEvent {
                        key: rune::Key::Enter,
                        mods: rune::Mods::default(),
                    });
                }
            }
            GamepadAction::Left
            | GamepadAction::Right
            | GamepadAction::Up
            | GamepadAction::Down => {
                if self.capture_viewer_open() {
                    match action {
                        GamepadAction::Left => {
                            self.capture_viewer_switch_slide(-1, Some(tx));
                        }
                        GamepadAction::Right => {
                            self.capture_viewer_switch_slide(1, Some(tx));
                        }
                        _ => {}
                    }
                    return;
                }
                if let Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) =
                    self.media.captures_ui.overlay
                {
                    let delta = match action {
                        GamepadAction::Left => -1,
                        GamepadAction::Right => 1,
                        _ => 0,
                    };
                    if delta != 0 {
                        let next = ed.tool.step(delta);
                        self.snip_editor_set_tool(next);
                    }
                    return;
                }
                if self.setup.beat.is_some() {
                    match action {
                        GamepadAction::Left => self.tour_back(),
                        GamepadAction::Right => self.tour_next(),
                        _ => {}
                    }
                    return;
                }
                if self.palette_open {
                    let forward = matches!(action, GamepadAction::Down | GamepadAction::Right);
                    crate::palette::move_highlight(self, tx, forward);
                    return;
                }
                if self.open_dropdown.is_some() {
                    let key = match action {
                        GamepadAction::Up => rune::Key::Up,
                        GamepadAction::Down => rune::Key::Down,
                        _ => return,
                    };
                    tx.send_key(rune::KeyEvent {
                        key,
                        mods: rune::Mods::default(),
                    });
                    return;
                }
                if self.media.captures_ui.open && !self.settings_open && !self.downloads.open {
                    let cols: isize = if self.chrome.top_bar_width >= 2200.0 {
                        6
                    } else if self.chrome.top_bar_width >= 1600.0 {
                        5
                    } else {
                        4
                    };
                    let delta = match action {
                        GamepadAction::Left => -1,
                        GamepadAction::Right => 1,
                        GamepadAction::Up => -cols,
                        GamepadAction::Down => cols,
                        _ => 0,
                    };
                    if self.capture_step_selection(delta)
                        && let Some(id) = self.media.captures_ui.selected_id.clone()
                    {
                        tx.scroll_into_view(format!("cap-tile-{id}"));
                    }
                    return;
                }
                if self.game_page_sheet_open()
                    && self.game_page.achievements_open
                    && matches!(action, GamepadAction::Up | GamepadAction::Down)
                {
                    tx.scroll_page(
                        "gp2-achievements-sheet-scroll",
                        if action == GamepadAction::Up { -1 } else { 1 },
                    );
                    return;
                }
                if self.game_page_sheet_open() {
                    // Keep the d-pad inside the page's visible sheet.
                    let backward = matches!(action, GamepadAction::Left | GamepadAction::Up);
                    tx.send_key(rune::KeyEvent {
                        key: rune::Key::Tab,
                        mods: rune::Mods {
                            shift: backward,
                            ..rune::Mods::default()
                        },
                    });
                    return;
                }
                if self.room == Room::Library
                    && !self.media.captures_ui.open
                    && !self.settings_open
                    && !self.downloads.open
                    && !self.game_page_sheet_open()
                {
                    if self.browsing_games() {
                        let key = match action {
                            GamepadAction::Left => rune::Key::Left,
                            GamepadAction::Right => rune::Key::Right,
                            GamepadAction::Up => rune::Key::Up,
                            _ => rune::Key::Down,
                        };
                        tx.send_key(rune::KeyEvent {
                            key,
                            mods: rune::Mods::default(),
                        });
                        return;
                    }

                    if crate::typecast::active(self) {
                        let previous = matches!(action, GamepadAction::Left | GamepadAction::Up);
                        crate::typecast::step(self, if previous { -1 } else { 1 }, tx);
                        return;
                    }
                }
                if self.game_overview_visible()
                    && matches!(action, GamepadAction::Up | GamepadAction::Down)
                    && crate::game_page_v2::walk(action == GamepadAction::Down, tx)
                {
                    return;
                }
                if self.game_overview_visible()
                    && tx
                        .focused()
                        .is_some_and(|key| key.starts_with("gp-") || key.starts_with("props-"))
                {
                    let key = match action {
                        GamepadAction::Left => rune::Key::Left,
                        GamepadAction::Right => rune::Key::Right,
                        GamepadAction::Up => rune::Key::Up,
                        _ => rune::Key::Down,
                    };
                    tx.send_key(rune::KeyEvent {
                        key,
                        mods: rune::Mods::default(),
                    });
                    return;
                }
                let backward = matches!(action, GamepadAction::Left | GamepadAction::Up);
                tx.send_key(rune::KeyEvent {
                    key: rune::Key::Tab,
                    mods: rune::Mods {
                        shift: backward,
                        ..rune::Mods::default()
                    },
                });
            }
        }
    }
}
