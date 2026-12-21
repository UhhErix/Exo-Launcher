use super::*;

impl Default for AppState {
    fn default() -> Self {
        #[cfg(any(test, feature = "dev-preview"))]
        {
            Self::with_demo_games()
        }
        #[cfg(not(any(test, feature = "dev-preview")))]
        {
            Self::for_host_pipe()
        }
    }
}

#[cfg(any(test, feature = "dev-preview"))]
fn demo_games() -> Vec<Game> {
    let raw = [
        (
            "demo:cyberpunk",
            "Cyberpunk 2077",
            "steam",
            true,
            8520,
            Some(68_000_000_000),
        ),
        (
            "demo:cs2",
            "Counter-Strike 2",
            "steam",
            true,
            37080,
            Some(42_500_000_000),
        ),
        (
            "demo:elden",
            "Elden Ring",
            "steam",
            true,
            5640,
            Some(66_200_000_000),
        ),
        (
            "demo:valorant",
            "Valorant",
            "riot",
            true,
            18720,
            Some(34_800_000_000),
        ),
        (
            "demo:hades2",
            "Hades II",
            "steam",
            true,
            2760,
            Some(10_400_000_000),
        ),
        (
            "demo:bg3",
            "Baldur's Gate 3",
            "steam",
            true,
            11280,
            Some(144_000_000_000),
        ),
        (
            "demo:apex",
            "Apex Legends",
            "steam",
            true,
            12600,
            Some(74_000_000_000),
        ),
        (
            "demo:hollow",
            "Hollow Knight",
            "steam",
            true,
            3480,
            Some(9_100_000_000),
        ),
        ("demo:aw2", "Alan Wake 2", "epic", false, 1740, None),
        (
            "demo:hd2",
            "Helldivers 2",
            "steam",
            true,
            4440,
            Some(82_000_000_000),
        ),
        ("demo:fh5", "Forza Horizon 5", "xbox", false, 3780, None),
        ("demo:doom", "Doom Eternal", "steam", false, 2460, None),
    ];
    raw.into_iter()
        .map(
            |(id, title, store, installed, playtime_minutes, size_bytes)| Game {
                id: id.into(),
                title: title.into(),
                store: store.into(),
                stores: vec![store.into()],
                installed,
                owned: true,
                playtime_minutes,
                size_bytes,
                tags: vec!["Action".into(), "Singleplayer".into()],
                ..Default::default()
            },
        )
        .collect()
}

impl AppState {
    #[cfg(any(test, feature = "dev-preview"))]
    pub fn with_demo_games() -> Self {
        let games = demo_games();
        let selected_game_id = games.first().map(|g| g.id.clone());
        let mut s = Self {
            room: Room::Library,
            settings_open: false,
            window_visible: true,
            window_hidden_to_tray: false,
            room_dir: 1.0,
            library_all_games: false,
            library_search_open: false,
            library_search: TextEdit::default(),
            library_more_open: false,
            library_add_open: false,
            library_show_hidden: false,
            context_menu: None,
            open_dropdown: None,
            lib: crate::library_state::LibraryExtraState::default(),
            sort: LibrarySort::LastLaunched,
            status: HostStatus::Standalone,
            reconnecting: false,
            reconnect_trigger: None,
            rpc_generation: 0,
            #[cfg(all(test, windows))]
            test_updates: None,
            games,
            recent_ids: vec![
                "demo:cyberpunk".into(),
                "demo:cs2".into(),
                "demo:elden".into(),
            ],
            selected_game_id,
            game_extras: Some(GameExtras {
                account_revision: 0,
                coverage_revision: 0,
                ok: true,
                achievements_unlocked: Some(34),
                achievements_total: Some(57),
                message: None,
                achievements: Vec::new(),
                download_bytes: None,
                install_location: None,
            }),
            game_details: Some(crate::game_actions::demo_game_details()),
            game_props: Some(crate::game_actions::demo_game_properties()),
            game_page: crate::game_actions::GamePageState::demo(),
            props_open: false,
            game_props_tab: 0,
            props_launch_opts: TextEdit::default(),
            uninstall_confirm: false,
            armed_confirm: None,
            armed_confirm_at: None,
            delete_key_held: false,
            install_progress: None,
            install_queue: None,
            app_update_state: "idle".into(),
            key_modal_open: false,
            key_input: TextEdit::default(),
            key_preview: None,
            key_submitting: false,
            setup: SetupFlow::default(),
            gamepad_connected: false,
            input_mode: InputMode::Pointer,
            settings: LauncherSettings {
                start_with_windows: true,
                show_library_tools: true,
                pause_downloads_while_playing: true,
                keep_awake_downloads: true,
                achievement_banners: true,
                ..LauncherSettings::default()
            },
            pc: SettingsHostState::demo(),
            wp4: crate::settings_state::SettingsUiState::default(),
            media: MediaState::demo(),
            discord_host: crate::discord_host::HostedDiscord::default(),
            discord_voice: crate::discord_voice::DiscordVoice::default(),
            today: crate::today::TodayState::demo(),
            art_base: ArtBase::default(),
            answers: Default::default(),
            feedback: Default::default(),
            fps_reading_invalid: false,
            clock_secs: 0.0,
            refreshing: false,
            palette_open: false,
            palette_needs_focus: false,
            palette_query: TextEdit::default(),
            palette_index: 0,
            image_cache: None,
            remote_cache_dir: remote_art::default_cache_dir(),
            images: RefCell::new(ImageLruCache::default()),
            memory_sweep: crate::memory_reclaim::MemorySweep::new(),
            last_scale_bucket: Cell::new(0),
            display_scale: Cell::new(1.0),
            art_settle_dirty: false,
            art_upload_waiting: Cell::new(false),
            art_lookup_only: Cell::new(false),
            art_upload_looks: 0,
            last_art_commit: f64::NEG_INFINITY,
            remote_inflight: RefCell::new(HashSet::new()),
            remote_disk_ready: RefCell::new(HashSet::new()),
            logo_tone_checked: RefCell::new(HashSet::new()),
            startup_disk_art: Cell::new(false),
            any_game_running: false,
            library_revision: 1,
            library_snapshot: RefCell::new(None),
            #[cfg(test)]
            library_snapshot_builds: Cell::new(0),
            #[cfg(test)]
            test_remote_fetcher: None,
            #[cfg(test)]
            test_remote_completions: RefCell::new(VecDeque::new()),
            #[cfg(test)]
            test_remote_log: RefCell::new(Vec::new()),
            #[cfg(test)]
            art_uploader: None,
            #[cfg(test)]
            hold_hero_art: false,
            events: Rc::new(EventRegistry::with_defaults()),
            placement: Default::default(),
            handover: Default::default(),
            chrome: ShellChromeState::default(),
            downloads: DownloadsState::default(),
            whats_new: WhatsNewState::default(),
            boot: BootState::default(),
            key_modal: KeyModalState::default(),
            palette_cache: RefCell::default(),
            ui_discard_edit: TextEdit::default(),
            web_host: Box::default(),
            #[cfg(windows)]
            rpc: None,
            #[cfg(windows)]
            handle: None,

            #[cfg(windows)]
            #[cfg(all(test, windows))]
            test_host_updates: None,
        };
        s.sync_any_game_running();
        if let Some(id) = crate::library::default_selection_id(&s) {
            s.select_game_in_library(&id, None);
        }
        s
    }

    pub fn for_host_pipe() -> Self {
        Self {
            room: Room::Library,
            settings_open: false,
            window_visible: true,
            window_hidden_to_tray: false,
            room_dir: 1.0,
            library_all_games: false,
            library_search_open: false,
            library_search: TextEdit::default(),
            library_more_open: false,
            library_add_open: false,
            library_show_hidden: false,
            context_menu: None,
            open_dropdown: None,
            lib: crate::library_state::LibraryExtraState::default(),
            sort: LibrarySort::LastLaunched,
            status: HostStatus::Connecting,
            reconnecting: false,
            reconnect_trigger: None,
            rpc_generation: 0,
            #[cfg(all(test, windows))]
            test_updates: None,
            games: Vec::new(),
            recent_ids: Vec::new(),
            selected_game_id: None,
            game_extras: None,
            game_details: None,
            game_props: None,
            game_page: crate::game_actions::GamePageState::new(),
            props_open: false,
            game_props_tab: 0,
            props_launch_opts: TextEdit::default(),
            uninstall_confirm: false,
            armed_confirm: None,
            armed_confirm_at: None,
            delete_key_held: false,
            install_progress: None,
            install_queue: None,
            app_update_state: "idle".into(),
            key_modal_open: false,
            key_input: TextEdit::default(),
            key_preview: None,
            key_submitting: false,
            setup: SetupFlow::default(),
            gamepad_connected: false,
            input_mode: InputMode::Pointer,
            settings: LauncherSettings::default(),
            pc: SettingsHostState::empty_for_host(),
            wp4: crate::settings_state::SettingsUiState::default(),
            media: MediaState::empty_for_host(),
            discord_host: crate::discord_host::HostedDiscord::default(),
            discord_voice: crate::discord_voice::DiscordVoice::default(),
            today: crate::today::TodayState::live(),
            art_base: ArtBase::default(),
            answers: Default::default(),
            feedback: Default::default(),
            fps_reading_invalid: false,
            clock_secs: 0.0,
            refreshing: true,
            palette_open: false,
            palette_needs_focus: false,
            palette_query: TextEdit::default(),
            palette_index: 0,
            image_cache: None,
            remote_cache_dir: remote_art::default_cache_dir(),
            images: RefCell::new(ImageLruCache::default()),
            memory_sweep: crate::memory_reclaim::MemorySweep::new(),
            last_scale_bucket: Cell::new(0),
            display_scale: Cell::new(1.0),
            art_settle_dirty: false,
            art_upload_waiting: Cell::new(false),
            art_lookup_only: Cell::new(false),
            art_upload_looks: 0,
            last_art_commit: f64::NEG_INFINITY,
            remote_inflight: RefCell::new(HashSet::new()),
            remote_disk_ready: RefCell::new(HashSet::new()),
            logo_tone_checked: RefCell::new(HashSet::new()),
            startup_disk_art: Cell::new(false),
            any_game_running: false,
            library_revision: 1,
            library_snapshot: RefCell::new(None),
            #[cfg(test)]
            library_snapshot_builds: Cell::new(0),
            #[cfg(test)]
            test_remote_fetcher: None,
            #[cfg(test)]
            test_remote_completions: RefCell::new(VecDeque::new()),
            #[cfg(test)]
            test_remote_log: RefCell::new(Vec::new()),
            #[cfg(test)]
            art_uploader: None,
            #[cfg(test)]
            hold_hero_art: false,
            events: Rc::new(EventRegistry::with_defaults()),
            placement: Default::default(),
            handover: Default::default(),
            chrome: ShellChromeState::default(),
            downloads: DownloadsState::default(),
            whats_new: WhatsNewState::for_host_pipe(),
            boot: BootState::default(),
            key_modal: KeyModalState::default(),
            palette_cache: RefCell::default(),
            ui_discard_edit: TextEdit::default(),
            web_host: Box::default(),
            #[cfg(windows)]
            rpc: None,
            #[cfg(windows)]
            handle: None,

            #[cfg(windows)]
            #[cfg(all(test, windows))]
            test_host_updates: None,
        }
    }
}
