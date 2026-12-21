use super::*;
use exo_rpc::{MusicPlayback, MusicPlaybackReply};

#[test]
fn transfer_membership_depends_only_on_card_and_copy_ids() {
    use exo_rpc::types::{GameInclude, GameVariant};

    let mut s = AppState::for_host_pipe();
    for owned in [false, true] {
        for installed in [false, true] {
            let mut game = Game {
                id: "epic:base".into(),
                title: "Sunset".into(),
                store: "epic".into(),
                owned,
                installed,
                cover_url: Some(
                    "https://cdn.akamai.steamstatic.com/steam/apps/32/header.jpg".into(),
                ),
                launch_target: Some("steam://rungameid/33".into()),
                variants: vec![
                    GameVariant {
                        id: "steam:31".into(),
                        ..Default::default()
                    },
                    GameVariant::default(),
                ],
                ..Default::default()
            };
            for hub in [false, true] {
                if hub {
                    game.includes.push(GameInclude {
                        app_id: Some("34".into()),
                        title: Some("Sunset II".into()),
                    });
                }
                s.games = vec![game.clone()];
                s.bump_library_revision();
                for (id, matches) in [
                    ("steam:32", false),
                    ("steam:33", false),
                    ("steam:34", false),
                    ("steam:31:other", false),
                    ("steam:310", false),
                    ("steam:31", true),
                    ("StEaM:31", true),
                    ("epic:base", true),
                    ("EPIC:BASE", true),
                    ("", false),
                ] {
                    for active in [false, true] {
                        s.install_progress = Some(InstallProgress {
                            is_active: active,
                            game_id: Some(id.into()),
                            ..Default::default()
                        });
                        let transferring = active && matches;
                        let snapshot = s.library_snapshot();
                        assert_eq!(
                            crate::game_actions::transfer_for_game(
                                s.install_progress.as_ref(),
                                &game
                            )
                            .is_some(),
                            transferring
                        );
                        assert_eq!(
                            snapshot.library_indices.len(),
                            usize::from(owned || installed || transferring),
                            "library {id} active={active}, hub={hub}"
                        );
                        assert_eq!(
                            snapshot.landing_indices.len(),
                            usize::from(installed || transferring),
                            "stage {id} active={active}, hub={hub}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn transfer_indicator_counts_each_copy_once_during_queue_transitions() {
    let mut s = AppState::for_host_pipe();
    for mask in 0..64 {
        let mut queue = InstallQueueEvent::default();
        s.install_progress = (mask & 1 != 0).then(|| InstallProgress {
            game_id: Some("STEAM:1".into()),
            is_active: true,
            percent: 25.0,
            ..Default::default()
        });
        for (i, id) in ["steam:1", "epic:2"].into_iter().enumerate() {
            if mask & (2 << (i * 2)) != 0 {
                queue.queued_game_ids.push(id.into());
            }
            if mask & (4 << (i * 2)) != 0 {
                queue
                    .paused_downloads
                    .push(exo_rpc::events::PausedDownloadItem {
                        game_id: id.to_ascii_uppercase(),
                        ..Default::default()
                    });
            }
        }
        s.apply_install_queue(queue);
        if mask & 32 != 0 {
            s.apply_action_queue(
                "EPIC:2",
                &mut ActionResult {
                    queued: true,
                    ..Default::default()
                },
            );
        }
        let distinct = u32::from(mask & 7 != 0) + u32::from(mask & 56 != 0);
        assert_eq!(
            s.transfer_indicator(),
            (distinct, (mask & 1 != 0).then_some(25)),
            "mask {mask}"
        );
    }
}

#[test]
fn achievement_unlocked_pulses_the_game_count() {
    let mut s = AppState::with_demo_games();
    s.settings.achievement_banners = true;
    let ev = exo_rpc::AchievementUnlockedEvent {
        game: "Hades".into(),
        name: "Escaped".into(),
        description: "Made it out alive".into(),
        tier: "rare".into(),
        unlocked: 3,
        total: 49,
        ..Default::default()
    };
    assert!(s.handle_achievement_unlocked(ev.clone()));
    assert_eq!(s.answers.get("achievement:Hades").unwrap().words(), "+1");
    s.answers.clear("achievement:Hades");
    let nameless = exo_rpc::AchievementUnlockedEvent {
        name: "  ".into(),
        ..ev.clone()
    };
    assert!(!s.handle_achievement_unlocked(nameless));
    assert!(s.answers.get("achievement:Hades").is_none());
}

#[test]
fn a_held_achievement_waits_for_the_game_to_end_or_exo_to_come_forward() {
    let mut s = AppState::with_demo_games();
    let ev = |name: &str| exo_rpc::AchievementUnlockedEvent {
        game: "Hades".into(),
        name: name.into(),
        held: true,
        ..Default::default()
    };
    assert!(!s.handle_achievement_unlocked(ev("One")));
    assert!(!s.handle_achievement_unlocked(ev("Two")));
    assert!(
        s.answers.get("achievement:Hades").is_none(),
        "nothing is drawn while it is held"
    );
    assert_eq!(s.feedback.held_achievements.len(), 2);

    let id = s.games[0].id.clone();
    let run = |is_running| exo_rpc::GameRunStateEvent {
        id: id.clone(),
        is_running,
        can_stop: is_running,
    };
    s.apply_game_run_state(run(true));
    assert!(
        s.answers.get("achievement:Hades").is_none(),
        "still held while the game runs"
    );
    s.apply_game_run_state(run(false));
    assert_eq!(s.answers.get("achievement:Hades").unwrap().words(), "+1");
    assert!(s.feedback.held_achievements.is_empty());

    s.answers.clear("achievement:Hades");
    assert!(!s.handle_achievement_unlocked(ev("Three")));
    s.set_window_focused(false);
    assert!(s.answers.get("achievement:Hades").is_none());
    s.set_window_focused(true);
    assert_eq!(s.answers.get("achievement:Hades").unwrap().words(), "+1");
    s.answers.clear("achievement:Hades");
    s.set_window_focused(true);
    assert!(s.answers.get("achievement:Hades").is_none());

    for i in 0..20 {
        s.handle_achievement_unlocked(ev(&format!("n{i}")));
    }
    assert_eq!(
        s.feedback.held_achievements.len(),
        crate::achievement_overlay::QUEUE_MAX
    );
}

#[test]
fn apply_bootstrap_populates_library_and_music() {
    let mut s = AppState::for_host_pipe();
    let boot = ShellBootstrap {
        ok: true,
        art_base: ArtBase {
            covers: "https://covers.exo-launcher.local/".into(),
            ..Default::default()
        },
        settings: LauncherSettings {
            achievement_banners: true,
            ..Default::default()
        },
        library: LibraryPayload {
            games: vec![Game {
                id: "steam:10".into(),
                title: "Half-Life".into(),
                ..Default::default()
            }],
            count: 1,
            recent: vec!["steam:10".into()],
            ..Default::default()
        },
        music_playback: MusicPlaybackReply {
            ok: true,
            playback: Some(MusicPlayback {
                status: "playing".into(),
                title: "Still Alive".into(),
                ..Default::default()
            }),
        },
    };

    s.apply_bootstrap(boot);
    assert_eq!(s.games.len(), 1);
    assert!(s.settings.achievement_banners);
    assert_eq!(
        s.media.playback.as_ref().map(|p| p.title.as_str()),
        Some("Still Alive")
    );
}

#[test]
fn push_event_handlers_update_state_without_roundtrip() {
    let mut s = AppState::with_demo_games();
    s.apply_music_volume(MusicVolumeEvent {
        level: 0.35,
        source: "app".into(),
    });
    assert!((s.media.music_volume - 0.35).abs() < 1e-6);
    assert!(!s.media.music_muted);

    s.apply_capture_state(CaptureLiveState {
        present: true,
        buffering: true,
        recording: true,
        recording_ms: Some(4200.0),
        replay: true,
        ..Default::default()
    });
    assert!(
        s.media
            .capture_status
            .as_ref()
            .and_then(|c| c.state.as_ref())
            .is_some_and(|st| st.recording)
    );

    let clip_dto = exo_rpc::CaptureItemDto {
        id: "af63dc4c8601ec8c".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "Clutch Clip".into(),
        saved_at: "2026-12-09T12:00:00.0000000Z".into(),
        ..Default::default()
    };
    s.apply_capture_saved(CaptureSavedEvent {
        name: "Clutch Clip".into(),
        id: Some("af63dc4c8601ec8c".into()),
        kind: "clip".into(),
        game: "Rocket League".into(),
        saved_at: Some("2026-12-09T12:00:00.0000000Z".into()),
        ..Default::default()
    });
    s.captures_loaded(
        "all",
        Some(exo_rpc::CaptureListReply {
            ok: true,
            present: true,
            latest: Some(clip_dto.clone()),
            total: 1,
            clips: 1,
            items: vec![clip_dto],
            ..Default::default()
        }),
    );
    s.set_test_host_unseen_count(1);
    assert!(s.answers.get("top-capture-btn").is_some());
    assert_eq!(s.unseen_capture_count(), 1);

    s.apply_game_run_state(GameRunStateEvent {
        id: "demo:cs2".into(),
        is_running: true,
        can_stop: true,
    });
    let cs2 = s.games.iter().find(|g| g.id == "demo:cs2").unwrap();
    assert!(cs2.is_running && cs2.can_stop);

    s.apply_launch_status(LaunchStatusEvent {
        game_id: "demo:cs2".into(),
        ok: false,
        message: Some("Launch failed".into()),
        phase: "failed".into(),
        ..Default::default()
    });
    let cs2 = s.games.iter().find(|g| g.id == "demo:cs2").unwrap();
    assert!(!cs2.is_running);
    assert_eq!(
        s.game_answer("demo:cs2").unwrap().reason(),
        Some("Launch failed")
    );

    s.apply_app_update_state(AppUpdateStateEvent {
        state: "downloading".into(),
    });
    assert!(s.pc.installing_update);
    assert_eq!(s.app_update_state, "downloading");
}

#[test]
fn library_sort_ids_are_the_host_contract_ids() {
    let ids: Vec<&str> = LibrarySort::ALL.iter().map(|sort| sort.id()).collect();
    assert_eq!(ids, exo_rpc::exo_wire::generated::LIBRARY_SORT_IDS);
    for sort in LibrarySort::ALL {
        assert_eq!(LibrarySort::from_id(sort.id()), sort);
    }
    assert_eq!(LibrarySort::from_id("name"), LibrarySort::Title);
    assert_eq!(LibrarySort::from_id("recent"), LibrarySort::LastLaunched);
    assert_eq!(LibrarySort::from_id("played"), LibrarySort::Playtime);
    assert_eq!(LibrarySort::from_id("nonsense"), LibrarySort::Title);
}

#[test]
fn library_sort_saves_the_id_the_host_keeps() {
    let mut s = AppState::with_demo_games();
    s.set_library_sort(LibrarySort::LastLaunched);
    assert_eq!(s.settings.sort_mode.as_deref(), Some("recent"));
    assert_eq!(LibrarySort::from_id("recent"), s.sort);
    s.set_library_sort(LibrarySort::Playtime);
    assert_eq!(s.settings.sort_mode.as_deref(), Some("played"));
    assert_eq!(LibrarySort::from_id("played"), s.sort);
}

#[test]
fn search_finds_a_title_included_with_any_copy_of_a_grouped_game() {
    use exo_rpc::types::{GameInclude, GameVariant};

    let mut s = AppState::for_host_pipe();
    s.games = vec![Game {
        id: "epic:base".into(),
        title: "Sunset".into(),
        store: "epic".into(),
        owned: true,
        installed: true,
        variants: vec![
            GameVariant {
                id: "epic:base".into(),
                store: "epic".into(),
                installed: true,
                ..Default::default()
            },
            GameVariant {
                id: "steam:31".into(),
                store: "steam".into(),
                owned: true,
                includes: vec![GameInclude {
                    app_id: Some("34".into()),
                    title: Some("Moonrise Chapter".into()),
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    }];
    s.bump_library_revision();
    s.library_search.text = "moonrise".into();
    s.library_search.sync_invariants();
    assert_eq!(s.library_snapshot().filtered_indices, [0]);
}
