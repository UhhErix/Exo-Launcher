use super::*;

pub(super) fn render_v3_library_proofs_inner() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let dir = exo_kit::proof::out_dir("exo-proof-v3-library");
    let mut proof = Proof::new();
    let mut shot = |name: &str, s: AppState, size: (u32, u32)| {
        let mut rt = runtime(s, (size.0 as f32, size.1 as f32));
        if name == "game-cancel-armed" {
            let (x, y) = rt.find("gp-transfer").expect("active transfer");
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
            settle(&mut rt);
            assert!(rt.presented("ctx-transfer-cancel").is_some());
            assert!(rt.state.is_confirm_armed("gp-cancel-transfer"));
        }
        proof.save(
            &mut rt,
            size,
            &dir.join(format!("{name}-{}x{}.png", size.0, size.1)),
        );
    };
    for size in [(1920u32, 1080u32), (1280, 720), (2560, 1440)] {
        let mut landing = proof_state();
        crate::typecast::home(&mut landing);
        shot("typecast", landing, size);

        let mut refreshing = proof_state();
        refreshing.lib.refresh_all_active = true;
        refreshing.open_all_games();
        shot("refreshing", refreshing, size);
        let mut retry = proof_state();
        retry.library_all_games = true;
        retry.lib.store_status.push(exo_rpc::StoreStatus {
            display_name: "Epic Games".into(),
            check_code: Some("scan_failed".into()),
            ..Default::default()
        });
        retry.answer_store_sync();
        retry.open_all_games();
        shot("refresh-store-failed", retry, size);
        let mut statuses = grid_status_fixture();
        statuses.library_all_games = true;
        statuses.gamepad_connected = true;
        shot("grid-status", statuses, size);
        let mut context = grid_status_fixture();
        context.library_all_games = true;
        context.open_context_menu_at_element(
            ContextMenuTarget::GameCard("steam:1".into()),
            "grid-tile-steam:1",
        );
        shot("grid-context", context, size);
        shot("home", proof_state(), size);

        let mut page = proof_state();
        let id = page.games[2].id.clone();
        page.open_game_page(&id);
        shot("game-installed", page, size);

        let mut missing = proof_state();
        let at = missing
            .games
            .iter()
            .position(|g| !g.installed && !g.is_add_portable)
            .unwrap_or(1);
        let id = missing.games[at].id.clone();
        missing.games[at].can_install = true;
        missing.games[at].owned = true;
        missing.games[at].entitlement_state = None;
        missing.games[at].primary_action = Some("install".into());
        missing.open_game_page(&id);
        shot("game-not-installed", missing, size);
    }
    let mut updating = proof_state();
    let id = updating.games[5].id.clone();
    updating.games[5].update_available = true;
    updating.selected_game_id = Some(id.clone());
    updating.install_progress = Some(exo_rpc::InstallProgress {
        game_id: Some(id),
        phase: "downloading".into(),
        percent: 64.0,
        bytes_downloaded: 6_400_000_000,
        bytes_to_download: 10_000_000_000,
        bytes_per_second: 48_000_000,
        can_cancel: true,
        is_active: true,
        ..Default::default()
    });
    shot("home-updating", updating, (1920, 1080));

    let mut paused = proof_state();
    let game = &paused.games[2];
    paused.selected_game_id = Some(game.id.clone());
    paused.install_queue = Some(exo_rpc::events::InstallQueueEvent {
        paused_downloads: vec![exo_rpc::events::PausedDownloadItem {
            game_id: game.id.clone(),
            reason: "Waiting for your store account".into(),
            can_resume: false,
            ..Default::default()
        }],
        ..Default::default()
    });
    shot("home-paused", paused, (1920, 1080));

    for (phase, grid) in [("verifying", true), ("patching", false)] {
        let mut state = proof_state();
        let id = state.games[0].id.clone();
        state.library_all_games = grid;
        state.selected_game_id = Some(id.clone());
        state.install_progress = Some(InstallProgress {
            game_id: Some(id),
            phase: phase.into(),
            is_active: true,
            ..Default::default()
        });
        shot(phase, state, (1920, 1080));
    }

    let mut empty = proof_state();
    empty.games.clear();
    empty.bump_library_revision();
    shot("home-empty", empty, (1920, 1080));

    let mut armed = proof_state();
    let id = armed.games[2].id.clone();
    armed.install_progress = Some(exo_rpc::InstallProgress {
        game_id: Some(id.clone()),
        phase: "downloading".into(),
        percent: 42.0,
        bytes_downloaded: 4_200_000_000,
        bytes_to_download: 10_000_000_000,
        bytes_per_second: 48_000_000,
        can_cancel: true,
        is_active: true,
        ..Default::default()
    });
    armed.open_game_page(&id);
    armed.armed_confirm = Some(("gp-cancel-transfer".into(), 999.0));
    shot("game-cancel-armed", armed, (1920, 1080));
    shot("home-narrow", proof_state(), (900, 720));
    let mut groups = proof_state();
    groups.open_all_games();
    groups.lib.grouped = true;
    shot("home-groups", groups, (880, 720));
}

pub(super) fn render_v6_library_proofs_inner() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let dir = exo_kit::proof::out_dir("exo-proof-v6-library");
    let mut proof = Proof::new();
    let mut shot = |name: &str, s: AppState, size: (u32, u32)| {
        let mut rt = runtime(s, (size.0 as f32, size.1 as f32));
        for i in 0..40 {
            rt.frame(1.0 + f64::from(i) / 60.0);
        }
        rt.settle_all();
        let pixels = proof.render(&mut rt, size);
        image::save_buffer(
            dir.join(format!("{name}-{}x{}.png", size.0, size.1)),
            &pixels,
            size.0,
            size.1,
            image::ColorType::Rgba8,
        )
        .expect("save proof png");
    };
    let seed_two_folders = |s: &mut AppState| {
        s.open_all_games();
        s.lib.grouped = true;
        let ids: Vec<String> = s.games.iter().map(|g| g.id.clone()).collect();
        s.start_new_folder(None, None);
        s.lib.folder_name_edit.text = "Soulslikes".into();
        s.lib.folder_name_edit.sync_invariants();
        s.commit_folder_edit();
        let f1 = s.library_folders()[0].id.clone();
        for id in ids.iter().skip(3).take(4) {
            s.move_game_to_folder(id, &f1);
        }
        s.start_new_folder(None, None);
        s.lib.folder_name_edit.text = "Co-op".into();
        s.lib.folder_name_edit.sync_invariants();
        s.commit_folder_edit();
        let f2 = s.library_folders()[1].id.clone();
        for id in ids.iter().skip(7).take(2) {
            s.move_game_to_folder(id, &f2);
        }
        s.set_folder_collapsed(&f2, true);
    };

    let proof_cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let make_pattern = |cache: &rune::ImageCache,
                        w: u32,
                        h: u32,
                        top: [u8; 3],
                        bottom: [u8; 3],
                        disc: [u8; 3],
                        disc_right: bool|
     -> rune::Image {
        let (cx, cy, r) = if disc_right {
            (w as f32 * 0.74, h as f32 * 0.34, w.min(h) as f32 * 0.22)
        } else {
            (w as f32 * 0.3, h as f32 * 0.3, w.min(h) as f32 * 0.24)
        };
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let t = y as f32 / h as f32;
            let row: [u8; 3] = std::array::from_fn(|i| {
                (f32::from(top[i]) * (1.0 - t) + f32::from(bottom[i]) * t).round() as u8
            });
            let horizon = y > h * 2 / 3;
            for x in 0..w {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let px = if dx * dx + dy * dy < r * r {
                    disc
                } else if horizon {
                    row.map(|c| (f32::from(c) * 0.55) as u8)
                } else {
                    row
                };
                rgba.extend(px);
                rgba.push(255);
            }
        }
        let img = cache.rgba(w, h, rgba);
        let _ = img.wait();
        img
    };
    for size in [(1280u32, 720u32), (1530, 865), (1920, 1080), (2560, 1440)] {
        let installed = proof_state();
        shot("01-installed", installed, size);

        let mut missing = proof_state();
        let at = missing
            .games
            .iter()
            .position(|g| !g.installed && !g.is_add_portable)
            .unwrap_or(1);
        let id = missing.games[at].id.clone();
        missing.games[at].can_install = true;
        missing.games[at].owned = true;
        missing.games[at].entitlement_state = None;
        missing.games[at].primary_action = Some("install".into());
        missing.select_game_in_library(&id, None);
        missing.game_extras = Some(exo_rpc::GameExtras {
            coverage_revision: 0,
            account_revision: missing.lib.account_revision,
            ok: true,
            achievements_unlocked: None,
            achievements_total: None,
            message: None,
            achievements: Vec::new(),
            download_bytes: Some(46_400_000_000),
            install_location: Some(r"C:\Program Files (x86)\Steam\steamapps\common".into()),
        });
        shot("02-not-installed", missing, size);

        let mut ach = proof_state();
        ach.game_extras = Some(exo_rpc::GameExtras {
            coverage_revision: 0,
            account_revision: ach.lib.account_revision,
            ok: true,
            achievements_unlocked: Some(61),
            achievements_total: Some(88),
            message: None,
            achievements: vec![
                exo_rpc::GameAchievementRow {
                    id: "ach-1".into(),
                    name: "Lord of Frenzied Flame".into(),
                    description: "Achieved the Lord of Frenzied Flame ending.".into(),
                    icon_url: None,
                    unlocked: true,
                    hidden: false,
                    ..Default::default()
                },
                exo_rpc::GameAchievementRow {
                    id: "ach-2".into(),
                    name: "Shardbearer Malenia".into(),
                    description: "Defeated Shardbearer Malenia.".into(),
                    icon_url: None,
                    unlocked: true,
                    hidden: false,
                    ..Default::default()
                },
                exo_rpc::GameAchievementRow {
                    id: "ach-3".into(),
                    name: "Dragonlord Placidusax".into(),
                    description: "Defeated Dragonlord Placidusax.".into(),
                    icon_url: None,
                    unlocked: false,
                    hidden: false,
                    ..Default::default()
                },
                exo_rpc::GameAchievementRow {
                    id: "ach-4".into(),
                    name: "Legendary Armaments".into(),
                    description: "Acquired all legendary armaments.".into(),
                    icon_url: None,
                    unlocked: false,
                    hidden: false,
                    ..Default::default()
                },
            ],
            download_bytes: None,
            install_location: None,
        });
        let ach_game_title = ach.games[2].title.clone();
        ach.media.captures_ui.list = Some(exo_rpc::CaptureListReply {
            ok: true,
            present: true,
            total: 3,
            clips: 1,
            screenshots: 2,
            items: vec![
                exo_rpc::CaptureItemDto {
                    id: "ach-clip-1".into(),
                    kind: "clip".into(),
                    game: ach_game_title.clone(),
                    name: "Goal clip".into(),
                    duration_ms: Some(30_000.0),
                    saved_at: "2026-12-07T08:00:00Z".into(),
                    size_bytes: 12 << 20,
                    thumb: None,
                    ..Default::default()
                },
                exo_rpc::CaptureItemDto {
                    id: "ach-shot-1".into(),
                    kind: "screenshot".into(),
                    game: ach_game_title.clone(),
                    name: "Victory screen".into(),
                    duration_ms: None,
                    saved_at: "2026-12-07T07:00:00Z".into(),
                    size_bytes: 2 << 20,
                    thumb: None,
                    ..Default::default()
                },
                exo_rpc::CaptureItemDto {
                    id: "ach-shot-2".into(),
                    kind: "screenshot".into(),
                    game: ach_game_title,
                    name: "Arena view".into(),
                    duration_ms: None,
                    saved_at: "2026-12-07T06:00:00Z".into(),
                    size_bytes: 2 << 20,
                    thumb: None,
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        shot("03-achievements", ach, size);

        let mut no_art = proof_state();
        let id = no_art.games[2].id.clone();
        no_art.games[2].hero_url = None;
        no_art.games[2].cover_url = None;
        no_art.images.borrow_mut().clear();
        no_art.select_game_in_library(&id, None);
        shot("04-no-art", no_art, size);

        let kill_steam_hero = |state: &AppState| {
            let hero_url = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1245620/library_hero.jpg";
            for dim in [720.0_f32, 1280.0, 1920.0, 2048.0, 2560.0, 3840.0] {
                state.images.borrow_mut().insert(
                    format!("rem:{}@{dim:.0}", canonical_cache_key(hero_url)),
                    None,
                    CacheRoom::Library,
                    dim,
                    1.0,
                );
            }
        };
        let mut portrait_only = proof_state();
        {
            portrait_only.games[2].id = "steam:1245620".into();
            portrait_only.games[2].hero_url = None;
            kill_steam_hero(&portrait_only);
            let url = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1245620/library_600x900_2x.jpg";
            portrait_only.games[2].cover_url = Some(url.into());
            let img = make_pattern(
                &proof_cache,
                600,
                900,
                [150, 80, 64],
                [52, 30, 40],
                [238, 196, 120],
                false,
            );
            put(&portrait_only, url, &[480.0, 720.0, 1280.0], &img);
            let gid = portrait_only.games[2].id.clone();
            portrait_only.select_game_in_library(&gid, None);
        }
        shot("15-art-portrait-only", portrait_only, size);

        let mut icon_only = proof_state();
        {
            icon_only.games[2].hero_url = None;
            let url = "https://cdn.akamai.steamstatic.com/gp_proof_icon.jpg";
            icon_only.games[2].cover_url = Some(url.into());
            let img = make_pattern(
                &proof_cache,
                256,
                256,
                [64, 140, 120],
                [30, 70, 66],
                [235, 240, 220],
                true,
            );
            put(&icon_only, url, &[480.0, 720.0, 1280.0], &img);
        }
        shot("16-art-small-icon-only", icon_only, size);

        let mut logo_only = proof_state();
        {
            logo_only.games[2].id = "steam:1245620".into();
            logo_only.games[2].hero_url = None;
            kill_steam_hero(&logo_only);
            logo_only.games[2].cover_url = None;
            logo_only.images.borrow_mut().clear();
            kill_steam_hero(&logo_only);
            let url = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1245620/logo.png";
            let img = make_pattern(
                &proof_cache,
                900,
                260,
                [225, 225, 220],
                [178, 178, 173],
                [40, 40, 44],
                true,
            );
            put(&logo_only, url, &[640.0, 720.0], &img);
            let gid = logo_only.games[2].id.clone();
            logo_only.select_game_in_library(&gid, None);
        }
        shot("17-art-logo-only", logo_only, size);

        let mut bright = proof_state();
        {
            let url = "https://shared.fastly.steamstatic.com/gp_proof_bright.jpg";
            bright.games[2].hero_url = Some(url.into());
            bright.games[2].cover_url = None;
            let img = make_pattern(
                &proof_cache,
                1600,
                900,
                [242, 238, 230],
                [196, 190, 178],
                [52, 54, 66],
                true,
            );
            put(&bright, url, &[1280.0, 1920.0, 2560.0], &img);
        }
        shot("18-art-bright-wide", bright, size);

        let mut dark = proof_state();
        {
            let url = "https://shared.fastly.steamstatic.com/gp_proof_dark.jpg";
            dark.games[2].hero_url = Some(url.into());
            dark.games[2].cover_url = None;
            let img = make_pattern(
                &proof_cache,
                1600,
                900,
                [34, 40, 58],
                [12, 14, 24],
                [118, 138, 178],
                true,
            );
            put(&dark, url, &[1280.0, 1920.0, 2560.0], &img);
        }
        shot("19-art-dark-wide", dark, size);

        let mut loading = proof_state();
        {
            loading.games[2].hero_url =
                Some("https://shared.fastly.steamstatic.com/gp_proof_loading.jpg".into());
            loading.games[2].cover_url = None;
        }
        shot("20-art-loading", loading, size);

        let mut pinned = proof_state();
        for i in [2, 0, 5] {
            let id = pinned.games[i].id.clone();
            pinned.toggle_pin_game(&id);
        }
        pinned.open_all_games();
        pinned.lib.grouped = true;
        shot("05-pinned-3", pinned, size);

        let mut folders = proof_state();
        seed_two_folders(&mut folders);
        shot("06-folders", folders, size);

        let mut renaming = proof_state();
        seed_two_folders(&mut renaming);
        let f1 = renaming.library_folders()[0].id.clone();
        renaming.start_rename_folder(&f1, None);
        shot("07-folder-rename", renaming, size);

        let mut ctx_menu = proof_state();
        seed_two_folders(&mut ctx_menu);
        let target_gid = ctx_menu.games[5].id.clone();
        ctx_menu.open_context_menu(ContextMenuTarget::GameCard(target_gid), 220.0, 280.0);
        if let Some(ref mut cm) = ctx_menu.context_menu {
            cm.open_submenu = Some(3);
        }
        shot("08-context-move-folder", ctx_menu, size);

        let mut add_menu = proof_state();
        add_menu.library_add_open = true;
        add_menu.open_all_games();
        shot("09-add-menu", add_menu, size);

        let mut dragging = proof_state();
        seed_two_folders(&mut dragging);
        let drag_gid = dragging.games[0].id.clone();
        let f2 = dragging.library_folders()[1].id.clone();
        dragging.lib.drag.payload = Some(LibraryDragPayload::Game {
            id: drag_gid,
            from_pinned: false,
            from_folder: None,
        });
        dragging.lib.drag.target = Some(LibraryDropTarget::IntoFolder(f2));
        shot("10-drag-over-folder", dragging, size);

        let mut search = proof_state();
        seed_two_folders(&mut search);
        search.library_search.text = "w".into();
        search.library_search.sync_invariants();
        search.bump_library_revision();
        shot("11-search-active", search, size);

        let mut empty = proof_state();
        empty.games.clear();
        empty.bump_library_revision();
        shot("12-empty", empty, size);
    }

    for narrow_size in [(1280u32, 720u32), (1040, 720), (640, 400)] {
        let mut narrow = proof_state();
        seed_two_folders(&mut narrow);
        shot("13-narrow-stacked", narrow, narrow_size);
    }

    let compact_installed = proof_state();
    shot("01-installed", compact_installed, (1280u32, 720u32));

    for ag_size in [
        (820u32, 720u32),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3440, 1440),
    ] {
        let mut ag = proof_state();
        ag.library_all_games = true;
        shot("14-all-games", ag, ag_size);
    }

    let ultrawide = (3440u32, 1440u32);
    let uw_installed = proof_state();
    shot("01-installed", uw_installed, ultrawide);

    let mut uw_folders = proof_state();
    seed_two_folders(&mut uw_folders);
    shot("06-folders", uw_folders, ultrawide);
}
