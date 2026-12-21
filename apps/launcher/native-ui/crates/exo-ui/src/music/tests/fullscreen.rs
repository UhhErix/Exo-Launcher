use super::*;

#[test]
fn music_fullscreen_mode_toggles_via_buttons_f11_art_double_click_escape_and_fades_cursor() {
    fn click_key(rt: &mut Runtime<AppState>, t: &mut f64, key: &str) {
        let (r, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing element {key}"));
        let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        *t += 1.0 / 60.0;
        rt.frame(*t);
        rt.settle_all();
    }

    let mut s = stage_proof::base();
    s.media.music_service = MusicService::Apple;
    let mut rt = Runtime::new(s, shell::view, (2576.0, 1456.0), Env::new(true, 1.0));
    rt.on_key = Some(handle_key);
    rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.music_tick_with_tx(now, Some(tx)));
    let mut t = 1.0;
    rt.frame(t);
    rt.settle_all();

    assert!(rt.presented("top-bar").is_some());
    assert!(
        rt.presented("music-dock-fullscreen").is_some(),
        "dock exposes fullscreen button"
    );

    click_key(&mut rt, &mut t, "music-dock-fullscreen");
    assert!(rt.state.media.music_immersion && rt.state.media.music_fullscreen);
    rt.set_full_screen(true);
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert!(
        rt.presented("top-bar").is_none(),
        "top bar hides in music fullscreen mode"
    );
    assert!(
        rt.presented("music-immersion-fullscreen").is_none(),
        "Back is the only fullscreen exit button"
    );

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.set_full_screen(false);
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert!(
        !rt.state.media.music_fullscreen && !rt.state.media.music_immersion,
        "Escape exits fullscreen and returns to room when opened from dock"
    );
    assert!(
        rt.presented("top-bar").is_some(),
        "top bar restores after leaving fullscreen"
    );

    rt.key(KeyEvent {
        key: Key::Function(11),
        mods: Mods::default(),
    });
    rt.set_full_screen(true);
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert!(rt.state.media.music_fullscreen && rt.state.media.music_immersion);
    assert!(rt.presented("top-bar").is_none());

    rt.key(KeyEvent {
        key: Key::Function(11),
        mods: Mods::default(),
    });
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert!(!rt.state.media.music_fullscreen, "F11 leaves fullscreen");
    assert!(rt.presented("top-bar").is_some());
    // The host honours the exit only after the request: mirror it now.
    rt.set_full_screen(false);
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();

    click_key(&mut rt, &mut t, "music-bar-art");
    assert!(rt.state.media.music_immersion && !rt.state.media.music_fullscreen);
    assert!(rt.presented("top-bar").is_some());

    click_key(&mut rt, &mut t, "music-immersion-fullscreen");
    rt.set_full_screen(true);
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert!(rt.state.media.music_fullscreen);
    assert!(rt.presented("top-bar").is_none());

    let art_key = format!("music-immerse-art-{}", rt.state.media.music_track_uri);
    let (art_r, _) = rt.presented(&art_key).expect("immersive art");
    let (ax, ay) = (art_r[0] + art_r[2] * 0.5, art_r[1] + art_r[3] * 0.5);
    for _ in 0..2 {
        rt.pointer_move(ax, ay);
        rt.pointer_down(ax, ay);
        rt.frame(1.0 / 120.0);
        rt.pointer_up(ax, ay);
        rt.frame(1.0 / 120.0);
    }
    rt.settle_all();
    assert!(
        !rt.state.media.music_fullscreen && rt.state.media.music_immersion,
        "double-clicking art toggles fullscreen off back to windowed immersive"
    );

    let (art_r2, _) = rt.presented(&art_key).expect("immersive art windowed");
    let (ax2, ay2) = (art_r2[0] + art_r2[2] * 0.5, art_r2[1] + art_r2[3] * 0.5);
    for _ in 0..2 {
        rt.pointer_move(ax2, ay2);
        rt.pointer_down(ax2, ay2);
        rt.frame(1.0 / 120.0);
        rt.pointer_up(ax2, ay2);
        rt.frame(1.0 / 120.0);
    }
    rt.settle_all();
    assert!(
        rt.state.media.music_fullscreen,
        "double-clicking art toggles fullscreen back on"
    );

    rt.pointer_move(100.0, 200.0);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(crate::media_state::MUSIC_IMMERSION_CHROME_IDLE_S + 1.0);
    rt.settle_all();
    assert_eq!(rt.state.media.music_live_imm_chrome_opacity.get(), 0.0);
    assert_eq!(
        rt.cursor(),
        Cursor::Hidden,
        "pointer hides when fullscreen controls fade after idle"
    );

    rt.pointer_move(120.0, 220.0);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(rt.state.media.music_live_imm_chrome_opacity.get(), 1.0);
    assert_ne!(
        rt.cursor(),
        Cursor::Hidden,
        "pointer returns immediately on movement in fullscreen"
    );
}

fn player_window() -> Runtime<AppState> {
    let size = (1600.0, 900.0);
    let mut spec = rune::AppSpec::new(
        "Player",
        size,
        || {
            let mut s = sample_playing_state();
            s.room = Room::Music;
            s.settings.reduce_motion = true;
            s
        },
        shell::view,
    );
    spec.on_key = Some(crate::on_key);
    let mut rt = rune::App::new(spec)
        .on_focus(|s, focused, _| s.set_window_focused(focused))
        .on_visibility(crate::on_window_visibility)
        .headless_runtime(size, Env::new(true, 1.0));
    rt.window_focus(true);
    exo_kit::proof::settle(&mut rt);
    rt
}

fn only_back(rt: &Runtime<AppState>, fullscreen: bool) {
    let tree = rt.accessibility_tree();
    let labels: Vec<_> = tree
        .nodes
        .iter()
        .filter_map(|(_, node)| node.label())
        .collect();
    let exits: Vec<_> = labels
        .iter()
        .copied()
        .filter(|l| *l == "Back" || l.starts_with("Exit "))
        .collect();
    assert_eq!(exits, ["Back"]);
    assert_eq!(labels.contains(&"Full screen"), !fullscreen);
    assert!(rt.presented("music-immersion-close").is_some());
    assert_eq!(
        rt.presented("music-immersion-fullscreen").is_some(),
        !fullscreen
    );
    assert_eq!(rt.presented("top-bar").is_none(), fullscreen);
}

#[test]
fn top_bar_player_has_one_back_after_window_deactivation_and_escape() {
    for escape in [false, true] {
        let mut rt = player_window();
        let mut t = 1.0;
        fs_click_key(&mut rt, &mut t, "music-bar-art");
        only_back(&rt, false);
        rt.window_focus(false);
        rt.set_live_visible(false);
        rt.set_live_visible(true);
        rt.window_focus(true);
        fs_frame(&mut rt, &mut t);
        only_back(&rt, false);
        fs_click_key(&mut rt, &mut t, "music-immersion-fullscreen");
        fs_sync_host(&mut rt);
        fs_frame(&mut rt, &mut t);
        only_back(&rt, true);
        rt.window_focus(false);
        rt.set_live_visible(false);
        rt.set_full_screen(false);
        rt.set_live_visible(true);
        rt.window_focus(true);
        fs_frame(&mut rt, &mut t);
        assert_eq!(rt.state.media.music_fullscreen_requests, [true, true]);
        fs_sync_host(&mut rt);
        fs_frame(&mut rt, &mut t);
        only_back(&rt, true);
        if escape {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            fs_frame(&mut rt, &mut t);
        } else {
            fs_click_key(&mut rt, &mut t, "music-immersion-close");
        }
        assert_eq!(
            rt.state.media.music_fullscreen_requests.last(),
            Some(&false)
        );
        fs_sync_host(&mut rt);
        fs_frame(&mut rt, &mut t);
        assert!(rt.presented("music-immersion-room").is_none());
        assert!(rt.presented("music-transport").is_some());
    }
}

#[test]
fn top_bar_player_survives_generated_focus_cover_and_os_transitions() {
    use tear_pbt::{PropCx, r#gen, property};
    property(
        r#gen::vec(r#gen::u8_range(0..=7), 1..=6),
        |_: &mut PropCx<'_>, steps: Vec<u8>| {
            let mut rt = player_window();
            let mut t = 1.0;
            fs_enter(&mut rt, &mut t);
            for flags in steps {
                let covered = flags & 1 != 0;
                let drop_fullscreen = flags & 2 != 0;
                let draw_inactive = flags & 4 != 0;
                let mark = rt.state.media.music_fullscreen_requests.len();
                rt.window_focus(false);
                if covered {
                    rt.set_live_visible(false);
                }
                if drop_fullscreen {
                    rt.set_full_screen(false);
                }
                if draw_inactive {
                    fs_frame(&mut rt, &mut t);
                }
                if covered {
                    rt.set_live_visible(true);
                }
                rt.window_focus(true);
                fs_frame(&mut rt, &mut t);
                assert!(
                    rt.presented("music-immersion-close").is_some(),
                    "player-survives-deactivation"
                );
                assert_eq!(
                    &rt.state.media.music_fullscreen_requests[mark..],
                    if drop_fullscreen { &[true][..] } else { &[] },
                    "restore-only-lost-fullscreen"
                );
                fs_sync_host(&mut rt);
                fs_frame(&mut rt, &mut t);
                assert!(
                    rt.presented("top-bar").is_none(),
                    "restored-player-covers-bar"
                );
            }
        },
    )
    .seed(0x1213)
    .runs(16)
    .failure_dir("none")
    .check();
}

fn fs_runtime() -> Runtime<AppState> {
    let mut s = stage_proof::base();
    s.media.music_service = MusicService::Apple;
    let mut rt = Runtime::new(s, shell::view, (1600.0, 900.0), Env::new(true, 1.0));
    rt.on_key = Some(crate::on_key);
    rt.poll = Some(crate::poll_state);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    rt
}

fn fs_click_key(rt: &mut Runtime<AppState>, t: &mut f64, key: &str) {
    let (r, _) = rt
        .presented(key)
        .unwrap_or_else(|| panic!("missing element {key}"));
    let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    fs_frame(rt, t);
}

/// Emulates a host that honours the last fullscreen request, so the fake window's state
/// follows what the page asked for, exactly as the OS would.
fn fs_sync_host(rt: &mut Runtime<AppState>) {
    if let Some(&want) = rt.state.media.music_fullscreen_requests.last() {
        rt.set_full_screen(want);
    }
}

fn fs_enter(rt: &mut Runtime<AppState>, t: &mut f64) {
    fs_click_key(rt, t, "music-dock-fullscreen");
    fs_sync_host(rt);
    fs_frame(rt, t);
    assert!(
        rt.state.media.music_fullscreen,
        "the dock fullscreen button enters fullscreen"
    );
    assert!(
        rt.presented("top-bar").is_none(),
        "the top bar leaves in fullscreen"
    );
}

fn fs_assert_left(rt: &mut Runtime<AppState>, label: &str, mark: usize) {
    fs_sync_host(rt);
    let mut t = 100.0;
    fs_frame(rt, &mut t);
    assert!(
        rt.state.media.music_fullscreen_requests[mark..].contains(&false),
        "{label}: asked the window to leave fullscreen (requests={:?})",
        rt.state.media.music_fullscreen_requests
    );
    assert!(
        !rt.state.media.music_fullscreen,
        "{label}: fullscreen state is cleared"
    );
    assert!(
        rt.presented("top-bar").is_some(),
        "{label}: the top bar is back"
    );
    assert_ne!(
        rt.cursor(),
        Cursor::Hidden,
        "{label}: the cursor is not left hidden"
    );
}

#[test]
fn music_fullscreen_exits_on_every_route_and_restores_the_top_bar() {
    macro_rules! case {
            ($label:expr, |$rt:ident, $t:ident| $body:block) => {{
                let mut $rt = fs_runtime();
                let mut $t = 1.0_f64;
                fs_enter(&mut $rt, &mut $t);
                let mark = $rt.state.media.music_fullscreen_requests.len();
                $body
                fs_assert_left(&mut $rt, $label, mark);
            }};
        }

    case!("F11", |rt, t| {
        rt.key(KeyEvent {
            key: Key::Function(11),
            mods: Mods::default(),
        });
        fs_frame(&mut rt, &mut t);
    });
    case!("Escape", |rt, t| {
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        fs_frame(&mut rt, &mut t);
    });
    case!("Ctrl+1 room switch", |rt, t| {
        rt.key(KeyEvent {
            key: Key::Command('1'),
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        fs_frame(&mut rt, &mut t);
        assert_eq!(rt.state.room, Room::Library);
    });
    case!("artist link", |rt, t| {
        fs_click_key(&mut rt, &mut t, "music-song-artist-0");
    });
    case!("Go to artist", |rt, t| {
        fs_click_key(&mut rt, &mut t, "music-immersion-more");
        fs_click_key(&mut rt, &mut t, "music-tr-artist");
    });
    case!("Settings", |rt, t| {
        rt.key(KeyEvent {
            key: Key::Command(','),
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        fs_frame(&mut rt, &mut t);
    });
    case!("command palette", |rt, t| {
        rt.key(KeyEvent {
            key: Key::Command('k'),
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        fs_frame(&mut rt, &mut t);
    });
    case!("service change", |rt, t| {
        rt.update(|s, _| {
            s.settings
                .ui_prefs
                .insert("exo.musicWebService".into(), serde_json::json!("spotify"));
            s.sync_music_service_from_settings();
        });
        fs_frame(&mut rt, &mut t);
    });
    case!("signed out", |rt, t| {
        rt.update(|s, _| {
            let _ = crate::media_state::apply_music_start_reply(
                &mut s.media,
                true,
                Ok(exo_rpc::PlayerStartReply {
                    ok: true,
                    state: "signedOut".into(),
                    message: None,
                    ..Default::default()
                }),
                0,
            );
        });
        fs_frame(&mut rt, &mut t);
        assert_eq!(rt.state.media.music_room_state, MusicRoomState::SignedOut);
        assert!(rt.presented("music-signin-screen").is_some());
        assert!(rt.presented("music-sign-in-btn").is_some());
    });
    case!("not premium", |rt, t| {
        rt.update(|s, _| {
            let _ = crate::media_state::apply_music_start_reply(
                &mut s.media,
                true,
                Ok(exo_rpc::PlayerStartReply {
                    ok: true,
                    state: "notPremium".into(),
                    message: None,
                    ..Default::default()
                }),
                0,
            );
        });
        fs_frame(&mut rt, &mut t);
        assert_eq!(rt.state.media.music_room_state, MusicRoomState::NotPremium);
        assert!(rt.presented("music-signin-screen").is_some());
        assert!(rt.presented("music-switch-acct").is_some());
    });
    case!("player error", |rt, t| {
        rt.update(|s, _| {
            let _ = crate::media_state::apply_music_start_reply(
                &mut s.media,
                true,
                Ok(exo_rpc::PlayerStartReply {
                    ok: true,
                    state: "error".into(),
                    message: Some("stopped".into()),
                    ..Default::default()
                }),
                0,
            );
        });
        fs_frame(&mut rt, &mut t);
    });
    case!("game launch", |rt, t| {
        rt.update(|s, _| s.launch_game("game-1"));
        fs_frame(&mut rt, &mut t);
    });
    case!("external game running", |rt, t| {
        rt.update(|s, _| {
            s.games.push(exo_rpc::Game {
                id: "ext-game-1".into(),
                title: "External Game".into(),
                ..Default::default()
            });
            s.apply_game_run_state(exo_rpc::GameRunStateEvent {
                id: "ext-game-1".into(),
                is_running: true,
                can_stop: false,
            });
        });
        fs_frame(&mut rt, &mut t);
    });
    case!("captures", |rt, t| {
        rt.update(|s, _| s.media.captures_ui.open = true);
        fs_frame(&mut rt, &mut t);
    });
    case!("close to tray", |rt, t| {
        rt.update(crate::close_to_tray);
        fs_frame(&mut rt, &mut t);
    });
    case!("tray hide and reopen", |rt, t| {
        rt.update(crate::close_to_tray);
        rt.update(|s, tx| crate::on_window_visibility(s, false, tx));
        fs_frame(&mut rt, &mut t);
        rt.update(|s, tx| crate::on_window_visibility(s, true, tx));
        fs_frame(&mut rt, &mut t);
    });

    // The OS leaving fullscreen on its own (Win+Down, monitor unplugged) is mirrored
    // back into the page instead of leaving the top bar hidden on a windowed app.
    let mut rt = fs_runtime();
    let mut t = 1.0;
    fs_enter(&mut rt, &mut t);
    rt.set_full_screen(false);
    fs_frame(&mut rt, &mut t);
    fs_frame(&mut rt, &mut t);
    assert!(
        !rt.state.media.music_fullscreen,
        "an external fullscreen exit clears the page's fullscreen state"
    );
    assert!(
        rt.presented("top-bar").is_some(),
        "an external fullscreen exit brings the top bar back"
    );
}

#[test]
fn fullscreen_keeps_the_top_bar_out_for_menus_drawer_and_focus_loss() {
    let mut rt = fs_runtime();
    let mut t = 1.0;
    fs_enter(&mut rt, &mut t);

    rt.update(|s, _| s.media.music_immersion_drawer = Some(MusicPanel::Devices));
    fs_frame(&mut rt, &mut t);
    assert!(
        rt.state.media.music_immersion_drawer == Some(MusicPanel::Devices),
        "the Devices drawer opens over the fullscreen player"
    );
    assert!(
        rt.presented("top-bar").is_none(),
        "the Devices drawer must not pull the top bar over the fullscreen header"
    );
    assert!(rt.state.media.music_fullscreen);
    fs_click_key(&mut rt, &mut t, "music-immersion-drawer-close");
    assert!(rt.state.media.music_immersion_drawer.is_none());

    fs_click_key(&mut rt, &mut t, "music-immersion-more");
    assert!(
        rt.state.media.music_menu.is_some(),
        "the Track More menu opens over the fullscreen player"
    );
    assert!(
        rt.presented("top-bar").is_none(),
        "the Track More menu must not pull the top bar over the fullscreen header"
    );
    assert!(rt.state.media.music_fullscreen);

    rt.update(|s, _| s.set_window_focused(false));
    fs_frame(&mut rt, &mut t);
    assert!(
        rt.presented("top-bar").is_none(),
        "losing focus (Alt+Tab) keeps the top bar out of fullscreen"
    );
    rt.update(|s, _| s.set_window_focused(true));
    fs_frame(&mut rt, &mut t);
    assert!(
        rt.presented("top-bar").is_none() && rt.state.media.music_fullscreen,
        "returning focus keeps the fullscreen chrome"
    );
}

#[test]
fn f11_never_toggles_while_typing_or_in_music_sheets() {
    let mut rt = fs_runtime();
    let mut t = 1.0;
    rt.update(|_, tx| tx.focus("music-search-input", false));
    fs_frame(&mut rt, &mut t);
    assert_eq!(
        "music-search-input",
        focused_key(&rt).as_deref().unwrap_or("")
    );
    rt.key(KeyEvent {
        key: Key::Function(11),
        mods: Mods::default(),
    });
    fs_frame(&mut rt, &mut t);
    assert!(
        !rt.state.media.music_fullscreen,
        "F11 while typing in Music search must not throw the app into fullscreen"
    );

    let mut rt = fs_runtime();
    let mut t = 1.0;
    rt.update(|s, _| s.music_start_new_playlist(None));
    fs_frame(&mut rt, &mut t);
    assert!(rt.state.media.music_playlist_sheet.is_some());
    rt.key(KeyEvent {
        key: Key::Function(11),
        mods: Mods::default(),
    });
    fs_frame(&mut rt, &mut t);
    assert!(
        !rt.state.media.music_fullscreen,
        "F11 must not toggle under a Music modal sheet"
    );

    let mut rt = fs_runtime();
    let mut t = 1.0;
    fs_click_key(&mut rt, &mut t, "music-bar-art");
    assert!(rt.state.media.music_immersion);
    fs_click_key(&mut rt, &mut t, "music-immersion-more");
    assert!(rt.state.media.music_menu.is_some());
    rt.key(KeyEvent {
        key: Key::Function(11),
        mods: Mods::default(),
    });
    fs_frame(&mut rt, &mut t);
    assert!(
        !rt.state.media.music_fullscreen,
        "F11 must not toggle with the Track More menu open"
    );
}

#[test]
fn non_running_music_drops_stale_menus_drawer_and_fullscreen() {
    let mut rt = fs_runtime();
    let mut t = 1.0;
    fs_enter(&mut rt, &mut t);
    fs_click_key(&mut rt, &mut t, "music-immersion-more");
    assert!(rt.state.media.music_menu.is_some());
    rt.update(|s, _| {
        let _ = crate::media_state::apply_music_start_reply(
            &mut s.media,
            true,
            Ok(exo_rpc::PlayerStartReply {
                ok: true,
                state: "signedOut".into(),
                message: None,
                ..Default::default()
            }),
            0,
        );
    });
    fs_frame(&mut rt, &mut t);
    assert_eq!(rt.state.media.music_room_state, MusicRoomState::SignedOut);
    assert!(rt.state.media.music_menu.is_none(), "the menu is gone");
    assert!(rt.state.media.music_playlist_sheet.is_none());
    assert!(!rt.state.media.music_immersion, "immersion is closed");
    assert!(rt.state.media.music_immersion_drawer.is_none());
    assert!(
        !rt.state.media.music_fullscreen,
        "signed out drops fullscreen"
    );
    assert!(
        rt.presented("music-signin-screen").is_some(),
        "the sign-in screen replaces the player"
    );
    assert!(rt.presented("music-sign-in-btn").is_some());

    // Same cleanup when the host reports a non-premium account.
    let mut rt = fs_runtime();
    let mut t = 1.0;
    fs_enter(&mut rt, &mut t);
    fs_click_key(&mut rt, &mut t, "music-immersion-more");
    rt.update(|s, _| s.media.music_immersion_drawer = Some(MusicPanel::Devices));
    fs_frame(&mut rt, &mut t);
    assert!(rt.state.media.music_menu.is_some());
    assert_eq!(
        rt.state.media.music_immersion_drawer,
        Some(MusicPanel::Devices)
    );
    rt.update(|s, _| {
        let _ = crate::media_state::apply_music_start_reply(
            &mut s.media,
            true,
            Ok(exo_rpc::PlayerStartReply {
                ok: true,
                state: "notPremium".into(),
                message: None,
                ..Default::default()
            }),
            0,
        );
    });
    fs_frame(&mut rt, &mut t);
    assert_eq!(rt.state.media.music_room_state, MusicRoomState::NotPremium);
    assert!(rt.state.media.music_menu.is_none(), "the menu is gone");
    assert!(rt.state.media.music_playlist_sheet.is_none());
    assert!(!rt.state.media.music_immersion, "immersion is closed");
    assert!(rt.state.media.music_immersion_drawer.is_none());
    assert!(
        !rt.state.media.music_fullscreen,
        "notPremium drops fullscreen"
    );
    assert!(
        rt.presented("music-signin-screen").is_some(),
        "the non-premium screen replaces the player"
    );
    assert!(rt.presented("music-switch-acct").is_some());

    // Escape and F11 can still leave fullscreen if the OS reports fullscreen on a
    // non-Running screen.
    for key in [Key::Escape, Key::Function(11)] {
        let mut rt = fs_runtime();
        let mut t = 1.0;
        rt.update(|s, _| {
            s.media.music_room_state = MusicRoomState::SignedOut;
            s.media.music_fullscreen = true;
        });
        rt.set_full_screen(true);
        rt.key(KeyEvent {
            key: key.clone(),
            mods: Mods::default(),
        });
        fs_frame(&mut rt, &mut t);
        assert!(
            !rt.state.media.music_fullscreen
                && rt.state.media.music_fullscreen_last_sent.get() == Some(false)
                && rt.presented("top-bar").is_some(),
            "{key:?} must leave fullscreen even from a non-Running state"
        );
    }

    rt.update(|s, _| {
        s.media.music_room_state = MusicRoomState::Error("stopped".into());
        s.media.music_menu = Some(MusicMenu::SongsSort);
    });
    fs_frame(&mut rt, &mut t);
    assert!(
        rt.presented("music-menu-songs-sort-menu").is_none(),
        "no Music menu may stay mounted over a non-running screen"
    );
}
