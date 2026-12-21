use super::*;

impl MediaState {
    #[inline(never)]
    fn default_extra_music() -> Self {
        Self {
            inner: Box::new(MediaStateInner {
                music_service: MusicService::Spotify,
                music_room_state: MusicRoomState::Loading,
                music_room_message: None,
                music_nav: MusicNav::Home,
                music_nav_dir: 0.0,
                music_history: Vec::new(),
                music_panel: None,
                music_immersion: false,
                music_fullscreen: false,
                music_fullscreen_opened_immersion: false,
                music_fullscreen_exit_pending: false,
                music_fullscreen_prev_game_running: false,
                music_fullscreen_os_observed: Cell::new(false),
                music_fullscreen_os_confirmed: Cell::new(false),
                music_fullscreen_external_exit: Cell::new(false),
                music_fullscreen_last_sent: Cell::new(None),
                #[cfg(test)]
                music_fullscreen_requests: Vec::new(),
                music_immersion_return_focus: None,
                music_immersion_drawer: None,
                playback: None,
                music_playback_anchor_s: 0.0,
                music_clock_s: 0.0,
                music_live_pos_text: LiveText::new("0:00"),
                music_live_rem_text: LiveText::new("–:––"),
                music_live_imm_fill: Live::new([0.0, 0.0, 0.0, exo_kit::SLIDER_TRACK]),
                music_live_imm_thumb: Live::new([
                    0.0,
                    (exo_kit::SLIDER_HIT - exo_kit::SLIDER_THUMB) * 0.5,
                ]),
                music_live_imm_width: Cell::new(264.0),
                music_live_imm_chrome_opacity: Live::new(1.0),
                music_immersion_last_activity_s: Cell::new(0.0),
                music_immersion_chrome_faded: Cell::new(false),
                current_art_key: None,
                current_art: None,
                music_volume: 0.75,
                music_volume_gen: 0,
                music_last_audible_volume: 0.75,
                music_volume_known: false,
                music_volume_source: None,
                music_volume_dragging: false,
                music_muted: false,
                music_seek_dragging: false,
                music_seek_preview_ms: None,
                music_shuffle: false,
                music_repeat: 0,
                music_can_shuffle: false,
                music_can_repeat: false,
                music_liked: false,
                music_disliked: false,
                music_can_video: false,
                music_video: false,
                music_speed: 1.0,
                music_track_uri: String::new(),
                music_player_title: None,
                music_player_image: None,
                music_player_artists: Vec::new(),
                music_elsewhere_device_id: None,
                music_bar_failed: None,
                music_play_pending: None,
                music_library: Vec::new(),
                music_library_filters: Vec::new(),
                music_library_top_filters: Vec::new(),
                music_library_filter: String::new(),
                music_library_sorts: Vec::new(),
                music_library_sort: String::new(),
                music_library_loaded: false,
                music_library_loaded_query: None,
                music_library_inflight: None,
                music_session: 0,
                music_play_gen: 0,
                music_library_revision: 0,
                music_queue_revision: 0,
                music_player_inflight: false,
                music_playback_inflight: false,
                music_library_error: None,
                music_library_failed: None,
                music_folder_stack: Vec::new(),
                music_folder_ref: None,
                music_folder_naming: None,
                music_folder_name_edit: TextEdit::new(""),
                music_recent: Vec::new(),
                music_home_sections: Vec::new(),
                music_browse_sections: None,
                music_radio_sections: None,
                music_browse_has_tracks: false,
                music_radio_has_tracks: false,
                music_browse_duplicate: None,
                music_radio_duplicate: None,
                music_browse_probe_sent: false,
                music_radio_probe_sent: false,
                music_home_frozen: false,
                music_home_cached: false,
                music_home_has_library: None,
                music_home_library_reserved: false,
                music_recent_cached: false,
                music_home_pending: None,
                music_recent_pending: None,
                music_page_data: None,
                music_page_loading: false,
                music_page_error: None,
                music_page_more_loading: false,
                music_page_removed: Vec::new(),
                music_page_saved: None,
                music_page_failed: None,
                music_track_feedback: None,
                music_track_likes: HashMap::new(),
                music_track_less: HashMap::new(),
                music_track_in_lib: HashMap::new(),
                music_songs_sort: String::new(),
                music_songs_sorts: Vec::new(),
                music_songs_filter: TextEdit::new(""),
                music_songs_applied_filter: String::new(),
                music_songs_tracks: Vec::new(),
                music_songs_total: 0,
                music_songs_context_uri: String::new(),
                music_songs_liked: false,
                music_songs_loaded: false,
                music_songs_loading_more: false,
                music_songs_error: None,
                music_songs_removed: Vec::new(),
                music_search_edit: TextEdit::new(""),
                music_search_filter: String::new(),
                music_search_only: String::new(),
                music_search_query_loaded: String::new(),
                music_queue_data: None,
                music_queue_history: Vec::new(),
                music_queue_error: None,
                music_queue_failed: false,
                music_now_tab: NowPlayingTab::Lyrics,
                music_lyrics_uri: String::new(),
                music_lyrics_revision: 0,
                music_lyrics_lines: Vec::new(),
                music_lyrics_synced: false,
                music_lyrics_loading: false,
                music_lyrics_error: None,
                music_lyrics_active_idx: None,
                music_lyrics_scrolled_idx: None,
                music_lyrics_scroll_pending: false,
                music_lyrics_active_at: Cell::new(None),
                music_lyrics_followed_y: Cell::new(0.0),
                music_lyrics_viewport_rect: Live::new([0.0; 4]),
                music_lyrics_scroll_y: std::rc::Rc::new(Cell::new(0.0)),
                music_live_word_colors: (0..MUSIC_LIVE_WORD_CAP)
                    .map(|_| Live::new(exo_kit::FG))
                    .collect(),
                music_last_play_request: None,
                music_last_play_retry: None,
                music_engine_notice: None,
                music_related_uri: String::new(),
                music_related_sections: Vec::new(),
                music_related_loading: false,
                music_related_error: None,
                music_devices: Vec::new(),
                music_devices_loaded: false,
                music_devices_error: None,
                music_sound_spotify: None,
                music_sound_qualities: Vec::new(),
                music_sound_quality: String::new(),
                music_sound_loading: false,
                music_sound_error: None,
                music_sound_failed: None,
                music_sleep_deadline_ms: None,
                music_sleep_minutes: None,
                music_user_playlists: Vec::new(),
                music_user_playlists_rev: 0,
                music_playlist_sheet: None,
                music_menu: None,
                music_hover_card: None,
                music_hover_control: None,
                music_delete_confirm_uri: None,
                music_start_gen: 0,
                music_revision: 0,
                music_sign_in_pending: false,
                music_sign_in_busy: false,
                music_sign_in_message: None,
                music_sign_in_status: None,
                music_home_loading: false,
                music_home_loading_since_s: 0.0,
                music_home_error: None,
                music_art_pending: Cell::new(false),
                music_home_art_gate: ArtMemoGate::default(),
                music_item_art_gate: ArtMemoGate::default(),
                music_imm_art_gate: ArtMemoGate::default(),
                music_warmed_at_s: -10.0,
                music_restarts_s: Vec::new(),
                music_signed_in_services: [false; 3],
                music_start_time_s: 0.0,
                #[cfg(windows)]
                music_nav_req: None,
                #[cfg(test)]
                test_updates: None,
                capture_status: None,
                captures_ui: crate::captures::CapturesUiState::default(),
            }),
        }
    }

    #[cfg(any(test, feature = "dev-preview"))]
    pub fn demo() -> Self {
        let mut s = Self::default_extra_music();
        s.music_service = MusicService::Apple;
        s.music_room_state = MusicRoomState::Running;
        s.playback = Some(MusicPlayback {
            provider: "apple".into(),
            source: "session".into(),
            status: "playing".into(),
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            position_ms: Some(114_000),
            duration_ms: Some(243_000),
            rate: Some(1.0),
            can_play: true,
            can_pause: true,
            can_prev: true,
            can_next: true,
            can_seek: true,
            ..Default::default()
        });
        s.music_volume = 0.78;
        s.music_last_audible_volume = 0.78;
        s.music_volume_known = true;
        s.music_can_shuffle = true;
        s.music_can_repeat = true;
        s.music_library_loaded = true;
        s.music_library = vec![
            PlayerCard {
                uri: "am:liked".into(),
                kind: "collection".into(),
                title: "Liked songs".into(),
                subtitle: String::new(),
                image: String::new(),
                url: None,
                pinned: false,
                owned: true,
            },
            PlayerCard {
                uri: "am:playlist:demo1".into(),
                kind: "playlist".into(),
                title: "peak".into(),
                subtitle: String::new(),
                image: String::new(),
                url: None,
                pinned: false,
                owned: true,
            },
            PlayerCard {
                uri: "am:playlist:demo2".into(),
                kind: "playlist".into(),
                title: "Peak".into(),
                subtitle: String::new(),
                image: String::new(),
                url: None,
                pinned: false,
                owned: true,
            },
        ];
        s.music_library_filters = vec![
            PlayerOption {
                id: "playlists".into(),
                name: "Playlists".into(),
                detail: None,
            },
            PlayerOption {
                id: "albums".into(),
                name: "Albums".into(),
                detail: None,
            },
            PlayerOption {
                id: "artists".into(),
                name: "Artists".into(),
                detail: None,
            },
        ];
        s.music_library_top_filters = s.music_library_filters.clone();
        s.music_recent = vec![
            PlayerCard {
                uri: "am:album:r1".into(),
                kind: "album".into(),
                title: "Peak".into(),
                ..Default::default()
            },
            PlayerCard {
                uri: "am:album:r2".into(),
                kind: "album".into(),
                title: "The Way I Are".into(),
                ..Default::default()
            },
            PlayerCard {
                uri: "am:album:r3".into(),
                kind: "album".into(),
                title: "Liked songs".into(),
                ..Default::default()
            },
            PlayerCard {
                uri: "am:album:r4".into(),
                kind: "album".into(),
                title: "The Eminem Show".into(),
                ..Default::default()
            },
            PlayerCard {
                uri: "am:album:r5".into(),
                kind: "album".into(),
                title: "Hurry Up, We're Dreaming".into(),
                ..Default::default()
            },
            PlayerCard {
                uri: "am:album:r6".into(),
                kind: "album".into(),
                title: "Currents".into(),
                ..Default::default()
            },
            PlayerCard {
                uri: "am:album:r7".into(),
                kind: "album".into(),
                title: "Random Access Memories".into(),
                ..Default::default()
            },
            PlayerCard {
                uri: "am:album:r8".into(),
                kind: "album".into(),
                title: "Discovery".into(),
                ..Default::default()
            },
        ];
        s.music_home_sections = vec![PlayerSection {
            title: "Best new songs".into(),
            more: None,
            items: vec![
                PlayerCard {
                    uri: "am:album:s1".into(),
                    kind: "album".into(),
                    title: "Midnight City".into(),
                    subtitle: "M83".into(),
                    ..Default::default()
                },
                PlayerCard {
                    uri: "am:album:s2".into(),
                    kind: "album".into(),
                    title: "Let It Happen".into(),
                    subtitle: "Tame Impala".into(),
                    ..Default::default()
                },
                PlayerCard {
                    uri: "am:album:s3".into(),
                    kind: "album".into(),
                    title: "Instant Crush".into(),
                    subtitle: "Daft Punk".into(),
                    ..Default::default()
                },
                PlayerCard {
                    uri: "am:album:s4".into(),
                    kind: "album".into(),
                    title: "Resonance".into(),
                    subtitle: "HOME".into(),
                    ..Default::default()
                },
            ],
        }];
        s.capture_status = Some(CaptureStatusReply {
            ok: true,
            present: true,
            folder: Some("Videos\\Exo Captures".into()),
            message: None,
            state: Some(CaptureLiveState {
                replay: true,
                running: true,
                buffering: true,
                recording: false,
                recording_ms: None,
                present: true,
                hotkeys: exo_rpc::CaptureHotkeys {
                    save_replay: true,
                    record: true,
                    snip: true,
                    print_screen: true,
                },
                ..Default::default()
            }),
            settings: Some(CaptureSettingsDto {
                replay_seconds: 60,
                replay_mode: "games".into(),
                cursor: true,
                save_replay_keys: "Ctrl+Alt+F10".into(),
                record_keys: "Ctrl+Alt+F9".into(),
                snip_keys: "Ctrl+Alt+F8".into(),
                print_screen: false,
                after_snip: "edit".into(),
                folder: "Videos\\Exo Captures".into(),
                keep_gb: 50,
                keep_days: 30,
                auto_shrink: true,
                call_voices: false,
                ..Default::default()
            }),
        });
        s
    }

    pub fn empty_for_host() -> Self {
        Self::default_extra_music()
    }
}
