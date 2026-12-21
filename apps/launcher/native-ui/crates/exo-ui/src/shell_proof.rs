use crate::settings_state::SettingsSection;
use crate::shell;
use crate::state::{AppState, Room};
use exo_kit::proof::{Proof, out_dir, settle};
use exo_kit::{FG, Ground, TOP_BAR_CAPSULE_H, glass, type_control};
use rune::{Color, Cx, El, Runtime, el, row, text};

const SIZES: [(u32, u32); 2] = [(1920, 1080), (1280, 720)];

fn rest() -> AppState {
    let mut s = AppState::default();
    s.room = Room::Discord;
    s.switch_room(Room::Library);
    s.library_all_games = true;
    s.media.playback = None;
    s.media.music_track_uri.clear();
    s.chrome.window_focused = true;
    s
}

fn playing() -> AppState {
    let mut s = rest();
    s.media.music_room_state = crate::media_state::MusicRoomState::Running;
    s.media.music_track_uri = "spotify:track:1".into();
    s.media.playback = Some(exo_rpc::MusicPlayback {
        title: "Night Drive".into(),
        artist: "M. Vance".into(),
        status: "playing".into(),
        position_ms: Some(92_000),
        duration_ms: Some(238_000),
        can_play: true,
        can_pause: true,
        can_prev: true,
        can_next: true,
        can_seek: true,
        ..Default::default()
    });
    s
}

fn recording() -> AppState {
    let mut s = playing();
    s.media.captures_ui.recording_since = Some((std::time::Instant::now(), 42_000.0));
    s.media.capture_status = Some(exo_rpc::CaptureStatusReply {
        ok: true,
        present: true,
        state: Some(exo_rpc::CaptureLiveState {
            present: true,
            running: true,
            recording: true,
            ..Default::default()
        }),
        ..Default::default()
    });
    s
}

fn downloading() -> AppState {
    let mut s = playing();
    s.install_progress = Some(
        serde_json::from_value(serde_json::json!({
            "gameId": "exo:demo-1",
            "title": "Solar Drift",
            "percent": 64.0,
            "isActive": true
        }))
        .expect("install progress"),
    );
    s
}

fn palette() -> AppState {
    let mut s = AppState::with_demo_games();
    s.chrome.window_focused = true;
    s.palette_open = true;
    s
}

fn settings() -> AppState {
    let mut s = rest();
    s.settings_open = true;
    s.pc.settings_section = SettingsSection::Library;
    s
}

fn glass_view(under: &Color, _: &mut Cx<Color>) -> El {
    let capsule = |label: &str| {
        glass(
            row()
                .h(TOP_BAR_CAPSULE_H)
                .px(16.0)
                .center_y()
                .child(text(label.to_string()).font(type_control()).color(FG)),
            Ground::Art,
        )
    };
    el().w_full().h_full().fill(*under).child(
        row()
            .padding(12.0)
            .gap(8.0)
            .child(capsule("Search"))
            .child(capsule("Library  Discord  Music"))
            .child(capsule("0:42")),
    )
}

#[test]
fn bar_glass_keeps_white_words_at_4_5_over_a_white_backdrop() {
    let mut proof = Proof::new();
    let mut rt = Proof::runtime(Color::WHITE, glass_view, (640.0, 68.0), 1.0);
    settle(&mut rt);
    let contrasts = proof.text_contrasts(&mut rt, (640, 68), 0.0);
    assert_eq!(contrasts.len(), 3);
    for c in contrasts {
        assert!(
            c.ratio >= 4.5,
            "white on bar glass over white: {:.2}",
            c.ratio
        );
    }
}

#[test]
#[ignore = "writes shell GPU proof PNGs to EXO_PROOF_DIR"]
fn render_shell_proofs() {
    std::thread::Builder::new()
        .name("shell-proof".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(render_all)
        .expect("spawn proof thread")
        .join()
        .expect("proof thread panicked");
}

type ProofScene = (&'static str, fn() -> AppState);

fn render_all() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let dir = out_dir("exo-shell-proof");
    let mut proof = Proof::new();
    let scenes: [ProofScene; 6] = [
        ("bar-rest", rest),
        ("bar-playing", playing),
        ("bar-recording", recording),
        ("bar-downloading", downloading),
        ("palette", palette),
        ("settings", settings),
    ];
    for (name, build) in scenes {
        for size in SIZES {
            let mut rt = Proof::runtime(build(), shell::view, (size.0 as f32, size.1 as f32), 1.0);
            settle(&mut rt);
            settle(&mut rt);
            proof.save(
                &mut rt,
                size,
                &dir.join(format!("{name}-{}x{}.png", size.0, size.1)),
            );
        }
    }
    for (name, under) in [
        ("bar-glass-over-white", Color::WHITE),
        ("bar-glass-over-orange", exo_kit::srgb(255, 150, 40, 1.0)),
    ] {
        let mut rt: Runtime<Color> = Proof::runtime(under, glass_view, (640.0, 68.0), 1.0);
        settle(&mut rt);
        proof.save(&mut rt, (640, 68), &dir.join(format!("{name}.png")));
    }
}

#[test]
#[ignore = "writes window button livefix proof PNGs to EXO_PROOF_DIR"]
fn render_v3_livefix_bar_proofs() {
    std::thread::Builder::new()
        .name("livefix-bar-proof".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
            let dir = out_dir("exo-proof-v3-livefix");
            let mut proof = Proof::new();
            for (label, size, scale, maximized) in [
                ("livefix-bar-100pct", (1920u32, 1080u32), 1.0_f32, false),
                ("livefix-bar-100pct", (2560, 1440), 1.0, false),
                ("livefix-bar-125pct-max", (1920, 1080), 1.25, true),
                ("livefix-bar-150pct-max", (2560, 1440), 1.5, true),
            ] {
                let mut s = rest();
                s.chrome.window_maximized = maximized;
                let logical = (size.0 as f32 / scale, size.1 as f32 / scale);
                let mut rt = Proof::runtime(s, shell::view, logical, scale);
                settle(&mut rt);
                settle(&mut rt);
                proof.save(
                    &mut rt,
                    size,
                    &dir.join(format!("{label}-{}x{}.png", size.0, size.1)),
                );
            }
        })
        .expect("spawn proof thread")
        .join()
        .expect("proof thread panicked");
}

fn settings_library_populated() -> AppState {
    let mut s = settings();
    s.wp4.stores = [
        ("steam", "Steam", true),
        ("epic", "Epic Games", true),
        ("riot", "Riot Games", true),
        ("msstore", "Microsoft Store", true),
        ("gog", "GOG", false),
        ("xbox", "Xbox", false),
        ("ea", "EA", false),
        ("ubisoft", "Ubisoft", false),
        ("battlenet", "Battle.net", false),
        ("amazon", "Amazon Games", false),
        ("rockstar", "Rockstar", false),
        ("itch", "itch.io", false),
        ("paradox", "Paradox", false),
        ("wargaming", "Wargaming", false),
    ]
    .into_iter()
    .map(|(id, name, present)| exo_rpc::StoreStatus {
        store: id.into(),
        display_name: name.into(),
        client_present: Some(present),
        signed_in: present,
        ..Default::default()
    })
    .collect();
    s.wp4.store_accounts = Some(exo_rpc::StoreAccounts {
        ok: true,
        steam: Some(exo_rpc::SteamAccountsInfo {
            current: Some("Erix".into()),
            can_offline: true,
            offline: false,
            accounts: vec![exo_rpc::SteamAccountEntry {
                key: "u1".into(),
                name: "Erix".into(),
                current: true,
                remembered: true,
            }],
        }),
        ..Default::default()
    });
    s
}

fn settings_get_store_menu() -> AppState {
    let mut s = settings_library_populated();
    s.wp4.get_store_menu_open = true;
    s
}

fn palette_typing() -> AppState {
    let mut s = palette();
    s.palette_query.text = "ha".into();
    s.palette_query.sync_invariants();
    s
}

fn recording_and_downloading() -> AppState {
    let mut s = recording();
    s.install_progress = Some(
        serde_json::from_value(serde_json::json!({
            "gameId": "exo:demo-1",
            "title": "Solar Drift",
            "percent": 64.0,
            "isActive": true
        }))
        .expect("install progress"),
    );
    s
}

fn capture_saved() -> AppState {
    let mut s = rest();
    s.clip_saved("Saved");
    s
}

#[test]
#[ignore = "writes v3 auditfix shell GPU proof PNGs to EXO_PROOF_DIR"]
fn render_v3_auditfix_shell_proofs() {
    std::thread::Builder::new()
        .name("auditfix-shell-proof".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
            let dir = out_dir("proof-v3-auditfix-shell");
            let mut proof = Proof::new();

            let three_sizes: [(u32, u32); 3] = [(1920, 1080), (1280, 720), (2560, 1440)];
            let two_sizes: [(u32, u32); 2] = [(1920, 1080), (2560, 1440)];

            let save_scene = |proof: &mut Proof,
                              name: &str,
                              build: fn() -> AppState,
                              sizes: &[(u32, u32)],
                              focus_key: Option<&str>,
                              windows_insets: bool,
                              scroll_down: bool| {
                for &(w, h) in sizes {
                    let mut s = build();
                    s.chrome.top_bar_width = w as f32;
                    s.chrome.window_height = h as f32;
                    let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
                    if windows_insets {
                        let buttons_w =
                            3.0 * exo_kit::CAPTION_BUTTON_WIDTH + 2.0 * exo_kit::CAPTION_BUTTON_GAP;
                        let mut insets = rune::ChromeInsets::default();
                        insets.trailing = exo_kit::CAPTION_TRAILING_INSET + buttons_w;
                        insets.height = exo_kit::TOP_BAR_H;
                        rt.set_chrome_insets(insets);
                    }
                    settle(&mut rt);
                    if let Some(fk) = focus_key {
                        let k = fk.to_string();
                        rt.update(move |_, tx| tx.focus(k.clone(), false));
                        settle(&mut rt);
                    }
                    if scroll_down {
                        rt.wheel_xy(120.0, 400.0, 0.0, -140.0);
                        settle(&mut rt);
                    }
                    settle(&mut rt);
                    proof.save(&mut rt, (w, h), &dir.join(format!("{name}-{w}x{h}.png")));
                }
            };

            save_scene(
                &mut proof,
                "bar-rest",
                rest,
                &three_sizes,
                None,
                false,
                false,
            );
            save_scene(
                &mut proof,
                "bar-windows-insets",
                rest,
                &two_sizes,
                None,
                true,
                false,
            );
            save_scene(
                &mut proof,
                "bar-glass-scroll",
                || {
                    let mut s = AppState::with_demo_games();
                    s.library_all_games = true;
                    s.chrome.window_focused = true;
                    s
                },
                &two_sizes,
                None,
                false,
                true,
            );
            save_scene(
                &mut proof,
                "bar-recording-downloading",
                recording_and_downloading,
                &two_sizes,
                None,
                false,
                false,
            );
            save_scene(
                &mut proof,
                "palette-empty",
                palette,
                &three_sizes,
                Some("palette-input"),
                false,
                false,
            );
            save_scene(
                &mut proof,
                "palette-typing",
                palette_typing,
                &two_sizes,
                Some("palette-input"),
                false,
                false,
            );
            save_scene(
                &mut proof,
                "settings-library",
                settings_library_populated,
                &three_sizes,
                None,
                false,
                false,
            );
            save_scene(
                &mut proof,
                "settings-get-store-menu",
                settings_get_store_menu,
                &two_sizes,
                None,
                false,
                false,
            );
            save_scene(
                &mut proof,
                "capture-saved",
                capture_saved,
                &two_sizes,
                None,
                false,
                false,
            );
        })
        .expect("spawn proof thread")
        .join()
        .expect("proof thread panicked");
}

fn proof_cover_rgba(seed: usize, w: u32, h: u32) -> Vec<u8> {
    const COVERS: [u32; 6] = [252_950, 1_145_350, 548_430, 275_850, 1_245_620, 292_030];
    if let Some(art) = std::env::var_os("LOCALAPPDATA")
        .map(|root| {
            std::path::PathBuf::from(root)
                .join("ExoLauncher")
                .join("covers")
                .join(format!("{}_2x.jpg", COVERS[seed % COVERS.len()]))
        })
        .and_then(|path| image::open(path).ok())
    {
        return art
            .resize_exact(w, h, image::imageops::FilterType::Triangle)
            .to_rgba8()
            .into_raw();
    }
    let palette = [
        [150u8, 66, 40],
        [38, 94, 128],
        [104, 40, 112],
        [40, 112, 72],
        [140, 108, 44],
        [72, 76, 128],
    ][seed % 6];
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let ty = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let tx = x as f32 / w.max(1) as f32;
            let glow = (1.0 - ((tx - 0.55).powi(2) + (ty - 0.35).powi(2)).sqrt() * 1.6).max(0.0);
            for c in palette {
                rgba.push((c as f32 * (1.15 - ty * 0.6) + glow * 110.0).min(255.0) as u8);
            }
            rgba.push(255);
        }
    }
    rgba
}

pub(crate) fn attach_demo_covers(s: &mut AppState) {
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    for (i, g) in s.games.iter_mut().enumerate() {
        let url = format!("https://cdn.akamai.steamstatic.com/proof/cover-{i}.jpg");
        g.cover_url = Some(url.clone());
        let img = cache.rgba(300, 450, proof_cover_rgba(i, 300, 450));
        let _ = img.wait();
        for cand in g.portrait_art_candidates() {
            let canonical = exo_rpc::remote_art::canonical_cache_key(&cand.url);
            for dim in [64.0_f32, 128.0, 192.0, 256.0, 384.0, 480.0] {
                let cov_key = if (dim - 480.0).abs() < 0.5 {
                    format!("cov-url:{}", cand.url)
                } else {
                    format!("cov-url:{}@{dim:.0}", cand.url)
                };
                s.images.borrow_mut().insert(
                    cov_key,
                    Some(img.clone()),
                    crate::image_cache::CacheRoom::Library,
                    dim,
                    1.0,
                );
                s.images.borrow_mut().insert(
                    format!("rem:{canonical}@{dim:.0}"),
                    Some(img.clone()),
                    crate::image_cache::CacheRoom::Library,
                    dim,
                    1.0,
                );
            }
        }
    }
    s.image_cache = Some(cache);
}

fn drawer_empty_scene() -> AppState {
    let mut s = AppState::with_demo_games();
    s.library_all_games = false;
    s.chrome.window_focused = true;
    s.downloads.open = true;
    s.downloads.loading = false;
    s.downloads.list = Some(crate::downloads::DownloadsList::default());
    s.downloads.finished.clear();
    attach_demo_covers(&mut s);
    s
}

fn verifying_scene() -> AppState {
    let mut s = drawer_active_scene();
    if let Some(p) = &mut s.install_progress {
        p.phase = "verifying".into();
        p.status = Some("Verifying files…".into());
        p.percent = 0.0;
        p.bytes_to_download = 0;
        p.bytes_downloaded = 0;
        p.bytes_per_second = 0;
        p.can_pause = false;
        p.control = exo_rpc::TransferControl::OpenStore;
    }
    let list = s.downloads.list.as_mut().unwrap();
    list.lines[0].can_pause = false;
    list.lines[1].state = "allocating".into();
    list.lines[1].phase = Some("allocating".into());
    list.lines[1].external = true;
    s
}

fn drawer_paused_scene() -> AppState {
    let mut s = drawer_active_scene();
    s.install_progress = None;
    let list = s.downloads.list.as_mut().unwrap();
    for (line, (reason, can_resume, needs_account)) in list.lines.iter_mut().zip([
        ("Waiting for your Epic account", false, true),
        ("Paused by you", true, false),
        ("Waiting for game to close", false, false),
    ]) {
        line.store = "epic".into();
        line.state = "paused".into();
        line.pause_reason = Some(reason.into());
        line.can_pause = false;
        line.can_resume = Some(can_resume);
        line.needs_account = needs_account;
        if !can_resume && !needs_account {
            line.pause_setting = Some("downloads-pause-playing".into());
        }
    }
    s
}

fn drawer_steam_scene() -> AppState {
    let mut s = drawer_active_scene();
    let list = s.downloads.list.as_mut().unwrap();
    list.lines.truncate(2);
    list.lines[0].can_pause = false;
    let second = &mut list.lines[1];
    second.state = "downloading".into();
    second.external = true;
    second.phase = Some("downloading".into());
    second.percent = 33.0;
    if let Some(p) = &mut s.install_progress {
        p.can_pause = false;
        p.control = exo_rpc::TransferControl::OpenStore;
    }
    s
}

fn drawer_active_scene() -> AppState {
    let mut s = AppState::with_demo_games();
    s.library_all_games = false;
    s.chrome.window_focused = true;
    let ids: Vec<(String, String)> = s
        .games
        .iter()
        .take(5)
        .map(|g| (g.id.clone(), g.title.clone()))
        .collect();
    let (id0, title0) = ids
        .first()
        .cloned()
        .unwrap_or_else(|| ("demo:0".into(), "Wuthering Waves".into()));
    let (id1, title1) = ids
        .get(1)
        .cloned()
        .unwrap_or_else(|| ("demo:1".into(), "God of War".into()));
    let (id2, title2) = ids
        .get(2)
        .cloned()
        .unwrap_or_else(|| ("demo:2".into(), "Sekiro: Shadows Die Twice".into()));
    let (id3, title3) = ids
        .get(3)
        .cloned()
        .unwrap_or_else(|| ("demo:3".into(), "Rocket League".into()));
    let (id4, title4) = ids
        .get(4)
        .cloned()
        .unwrap_or_else(|| ("demo:4".into(), "Hades II".into()));
    s.install_progress = Some(exo_rpc::InstallProgress {
        game_id: Some(id0.clone()),
        phase: "downloading".into(),
        percent: 64.0,
        bytes_downloaded: 33_500_744_909,
        bytes_to_download: 52_291_227_648,
        bytes_per_second: 44_669_338,
        status: Some("Downloading".into()),
        can_cancel: true,
        can_pause: true,
        control: exo_rpc::TransferControl::Pause,
        store_url: None,
        is_active: true,
    });
    s.downloads.open = true;
    s.downloads.loading = false;
    s.downloads.list = Some(crate::downloads::DownloadsList {
        lines: vec![
            crate::downloads::DownloadLine {
                game_id: id0,
                title: title0,
                store: "steam".into(),
                state: "running".into(),
                can_pause: true,
                auto_update: true,
                ..Default::default()
            },
            crate::downloads::DownloadLine {
                game_id: id1,
                title: title1,
                store: "steam".into(),
                state: "queued".into(),
                can_pause: false,
                auto_update: true,
                ..Default::default()
            },
            crate::downloads::DownloadLine {
                game_id: id2,
                title: title2,
                store: "epic".into(),
                state: "queued".into(),
                can_pause: false,
                auto_update: true,
                ..Default::default()
            },
        ],
        paused_by_player: false,
        held: None,
    });
    s.downloads.finished = vec![
        crate::downloads::FinishedDownload {
            game_id: id3,
            title: title3,
            completed_at_secs: -720.0,
        },
        crate::downloads::FinishedDownload {
            game_id: id4,
            title: title4,
            completed_at_secs: -7200.0,
        },
    ];
    attach_demo_covers(&mut s);
    s
}

fn captures_base_scene() -> AppState {
    let mut s = AppState::default();
    s.room = Room::Library;
    s.chrome.window_focused = true;
    s.media.capture_status = Some(exo_rpc::CaptureStatusReply {
        ok: true,
        present: true,
        state: Some(exo_rpc::CaptureLiveState {
            present: true,
            running: true,
            ..Default::default()
        }),
        settings: Some(exo_rpc::CaptureSettingsDto {
            replay_seconds: 30,
            replay_mode: "games".into(),
            save_replay_keys: "Alt+F10".into(),
            record_keys: "Alt+F9".into(),
            snip_keys: "Alt+F8".into(),
            ..Default::default()
        }),
        ..Default::default()
    });
    s.media.captures_ui.open = true;
    s
}

fn captures_small_screenshot_scene() -> AppState {
    let mut s = captures_base_scene();
    let tiny = exo_rpc::CaptureItemDto {
        id: "tiny-shot".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "Tiny snip".into(),
        duration_ms: None,
        saved_at: "2026-12-07T08:00:00.0000000Z".into(),
        size_bytes: 2 * 1024,
        thumb: Some("tiny-shot.png".into()),
        ..Default::default()
    };
    let square = exo_rpc::CaptureItemDto {
        id: "sq-shot".into(),
        kind: "screenshot".into(),
        game: "Rocket League".into(),
        name: "Square shot".into(),
        duration_ms: None,
        saved_at: "2026-12-07T07:30:00.0000000Z".into(),
        size_bytes: 512 * 1024,
        thumb: Some("sq-shot.png".into()),
        ..Default::default()
    };
    let wide = exo_rpc::CaptureItemDto {
        id: "wide-shot".into(),
        kind: "screenshot".into(),
        game: "Hades II".into(),
        name: "Wide shot".into(),
        duration_ms: None,
        saved_at: "2026-12-07T07:00:00.0000000Z".into(),
        size_bytes: 1_400_000,
        thumb: Some("wide-shot.png".into()),
        ..Default::default()
    };
    s.media.captures_ui.list = Some(exo_rpc::CaptureListReply {
        ok: true,
        present: true,
        latest: Some(tiny.clone()),
        items: vec![tiny.clone(), square.clone(), wide.clone()],
        total: 3,
        clips: 0,
        screenshots: 3,
        total_bytes: 2 << 20,
        thumbs_dir: Some("C:\\exo-proof\\thumbs".into()),
        ..Default::default()
    });
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let mut tiny_rgba = vec![0u8; 205 * 124 * 4];
    for y in 0..124usize {
        for x in 0..205usize {
            let i = (y * 205 + x) * 4;
            let border = !(3..202).contains(&x) || !(3..121).contains(&y);
            if border {
                tiny_rgba[i..i + 4].copy_from_slice(&[90, 90, 96, 255]);
            } else {
                tiny_rgba[i..i + 4].copy_from_slice(&[28, 30, 38, 255]);
            }
        }
    }
    let tiny_img = cache.rgba(205, 124, tiny_rgba);
    let _ = tiny_img.wait();
    let sq_img = cache.rgba(600, 600, proof_cover_rgba(0, 600, 600));
    let _ = sq_img.wait();
    let wide_img = cache.rgba(1280, 720, proof_cover_rgba(1, 1280, 720));
    let _ = wide_img.wait();
    for (id, img, dim) in [
        (tiny.id, tiny_img, 205.0),
        (square.id, sq_img, 600.0),
        (wide.id, wide_img, 1280.0),
    ] {
        s.images.borrow_mut().insert(
            format!("cap:{id}"),
            Some(img),
            crate::image_cache::CacheRoom::Global,
            dim,
            1.0,
        );
    }
    s.image_cache = Some(cache);
    s
}

fn captures_mixed_grid_scene() -> AppState {
    let mut s = captures_base_scene();
    let land = exo_rpc::CaptureItemDto {
        id: "mix-land".into(),
        kind: "screenshot".into(),
        game: "Rocket League".into(),
        name: "Landscape".into(),
        duration_ms: None,
        saved_at: "2026-12-07T08:00:00.0000000Z".into(),
        size_bytes: 2 << 20,
        thumb: Some("mix-land.png".into()),
        ..Default::default()
    };
    let port = exo_rpc::CaptureItemDto {
        id: "mix-port".into(),
        kind: "screenshot".into(),
        game: "Hades II".into(),
        name: "Portrait".into(),
        duration_ms: None,
        saved_at: "2026-12-07T07:40:00.0000000Z".into(),
        size_bytes: 1_200_000,
        thumb: Some("mix-port.png".into()),
        ..Default::default()
    };
    let tiny = exo_rpc::CaptureItemDto {
        id: "mix-tiny".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "Tiny".into(),
        duration_ms: None,
        saved_at: "2026-12-07T07:20:00.0000000Z".into(),
        size_bytes: 4 * 1024,
        thumb: Some("mix-tiny.png".into()),
        ..Default::default()
    };
    let clip = exo_rpc::CaptureItemDto {
        id: "mix-clip".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "Clip".into(),
        duration_ms: Some(30_000.0),
        saved_at: "2026-12-07T07:00:00.0000000Z".into(),
        size_bytes: 42 << 20,
        thumb: Some("mix-clip.jpg".into()),
        ..Default::default()
    };
    s.media.captures_ui.list = Some(exo_rpc::CaptureListReply {
        ok: true,
        present: true,
        latest: Some(land.clone()),
        items: vec![land.clone(), port.clone(), tiny.clone(), clip.clone()],
        total: 4,
        clips: 1,
        screenshots: 3,
        total_bytes: 46 << 20,
        thumbs_dir: Some("C:\\exo-proof\\thumbs".into()),
        ..Default::default()
    });
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let land_img = cache.rgba(1280, 720, proof_cover_rgba(0, 1280, 720));
    let _ = land_img.wait();
    let port_img = cache.rgba(480, 800, proof_cover_rgba(2, 480, 800));
    let _ = port_img.wait();
    let tiny_img = cache.rgba(205, 124, proof_cover_rgba(3, 205, 124));
    let _ = tiny_img.wait();
    let clip_img = cache.rgba(1280, 720, proof_cover_rgba(4, 1280, 720));
    let _ = clip_img.wait();
    for (id, img, dim) in [
        (land.id, land_img, 1280.0),
        (port.id, port_img, 800.0),
        (tiny.id, tiny_img, 205.0),
        (clip.id, clip_img, 1280.0),
    ] {
        s.images.borrow_mut().insert(
            format!("cap:{id}"),
            Some(img),
            crate::image_cache::CacheRoom::Global,
            dim,
            1.0,
        );
    }
    s.image_cache = Some(cache);
    s
}

#[test]
#[ignore = "writes v3 downloads and captures GPU proof PNGs to EXO_PROOF_DIR"]
fn render_v3_downloads_captures_proofs() {
    std::thread::Builder::new()
        .name("v3-downloads-captures-proof".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
            let dir = out_dir("exo-proof-v3-downloads");
            let mut proof = Proof::new();
            let sizes: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)];
            let scenes: [ProofScene; 9] = [
                ("bar-rest", rest),
                ("bar-downloading", downloading),
                ("drawer-verifying", verifying_scene),
                ("drawer-paused", drawer_paused_scene),
                ("drawer-steam", drawer_steam_scene),
                ("drawer-empty", drawer_empty_scene),
                ("drawer-active", drawer_active_scene),
                ("captures-small-screenshot", captures_small_screenshot_scene),
                ("captures-mixed-grid", captures_mixed_grid_scene),
            ];
            for (name, build) in scenes {
                for (w, h) in sizes {
                    let mut rt = Proof::runtime(build(), shell::view, (w as f32, h as f32), 1.0);
                    settle(&mut rt);
                    settle(&mut rt);
                    proof.save(&mut rt, (w, h), &dir.join(format!("{name}-{w}x{h}.png")));
                }
            }
            for (w, h) in sizes {
                let mut rt = Proof::runtime(
                    crate::music::stage_proof::base(),
                    shell::view,
                    (w as f32, h as f32),
                    1.0,
                );
                settle(&mut rt);
                settle(&mut rt);
                if let Some((scroll, _)) = rt.presented("music-main-scroll") {
                    for _ in 0..60 {
                        rt.wheel_xy(
                            scroll[0] + scroll[2] * 0.5,
                            scroll[1] + scroll[3] * 0.5,
                            0.0,
                            -450.0,
                        );
                        rt.frame(1.0 / 60.0);
                    }
                    settle(&mut rt);
                    rt.frame(3.0);
                }
                proof.save(
                    &mut rt,
                    (w, h),
                    &dir.join(format!("music-home-bottom-{w}x{h}.png")),
                );
            }
        })
        .expect("spawn proof thread")
        .join()
        .expect("proof thread panicked");
}

fn v7_base() -> AppState {
    let mut s = AppState::with_demo_games();
    attach_demo_covers(&mut s);
    s.status = crate::state::HostStatus::Connected;
    s.chrome.window_focused = true;
    s.settings.app_version = Some("0.1.0".into());
    s.settings.start_with_windows = true;
    s.settings.achievement_banners = true;
    s.settings.achievement_volume = Some(60);
    s.settings.auto_update_games = true;
    s.settings.default_install_root = Some("D:\\Games".into());
    s.settings.onboarding_complete = Some(true);
    s.pc.update_check = Some(
        serde_json::from_value(serde_json::json!({
            "ok": true, "alreadyLatest": true, "current": "0.1.0"
        }))
        .expect("update_check"),
    );
    s.pc.backup = Some(
        serde_json::from_value(serde_json::json!({
            "ok": true, "last": { "day": "2026-11-30", "at": "2026-11-30T09:14:00Z" }
        }))
        .expect("backup"),
    );
    s.wp4.stores = serde_json::from_value(serde_json::json!([
        {"store": "steam", "displayName": "Steam", "clientPresent": true, "agentPresent": true, "signedIn": true},
        {"store": "epic", "displayName": "Epic Games", "clientPresent": true, "backendPresent": true, "signedIn": false},
        {"store": "gog", "displayName": "GOG", "clientPresent": true, "backendPresent": true, "signedIn": true},
        {"store": "riot", "displayName": "Riot Games", "clientPresent": true, "signedIn": true}
    ]))
    .expect("stores");
    s.wp4.store_accounts = Some(
        serde_json::from_value(serde_json::json!({
            "ok": true,
            "steam": {"current": "Erix", "canOffline": true, "offline": false, "accounts": [
                {"key": "u1", "name": "Erix", "current": true, "remembered": true}
            ]},
            "riot": {"current": "Erix", "accounts": [{"key": "r1", "name": "Erix", "current": true, "saved": true}]},
            "epic": {"signedIn": false, "canImport": true},
            "gog": {"signedIn": true, "canSignOut": true}
        }))
        .expect("store_accounts"),
    );
    s.media.capture_status = Some(
        serde_json::from_value(serde_json::json!({
            "ok": true, "present": true, "folder": "D:\\Videos\\Exo Captures",
            "state": {"present": true, "running": true, "buffering": true, "replayRetainedMs": 60000.0,
                      "hotkeys": {"saveReplay": true, "record": true, "snip": true, "printScreen": true}},
            "settings": {"replaySeconds": 60, "replayMode": "games", "saveReplayKeys": "Ctrl+Alt+F10",
                         "recordKeys": "Ctrl+Alt+F9", "snipKeys": "Ctrl+Alt+F8", "printScreen": false,
                         "folder": "D:\\Videos\\Exo Captures", "keepGb": 50, "keepDays": 0}
        }))
        .expect("capture_status"),
    );
    s
}

fn v7_settings(sec: SettingsSection) -> AppState {
    let mut s = v7_base();
    s.open_settings();
    s.pc.settings_section = sec;
    s
}

fn v7_set_general() -> AppState {
    v7_settings(SettingsSection::General)
}

fn v7_set_library() -> AppState {
    v7_settings(SettingsSection::Library)
}

fn v7_set_ingame() -> AppState {
    v7_settings(SettingsSection::InGame)
}

fn v7_set_about() -> AppState {
    v7_settings(SettingsSection::About)
}

fn v7_set_search() -> AppState {
    let mut s = v7_settings(SettingsSection::General);
    s.pc.settings_query = rune::TextEdit::new("update");
    s
}

fn v7_update_sheet() -> AppState {
    let mut s = v7_base();
    s.whats_new.sheet_open = true;
    s.whats_new.latest = Some("0.1.0".into());
    s.whats_new.not_now = true;
    let notes: serde_json::Value =
        serde_json::from_str(include_str!("../../../../contracts/whats-new.json"))
            .expect("whats-new.json");
    s.whats_new.upcoming = crate::whats_new::WhatsNewRelease::from_json(&notes[0]);
    s
}

fn v7_key_modal() -> AppState {
    let mut s = v7_base();
    s.key_modal_open = true;
    s.key_input.text = "ABCDE-FGHIJ-KLMNO".into();
    s.key_input.sync_invariants();
    s
}

fn v7_report_modal() -> AppState {
    let mut s = v7_base();
    s.wp4.report_open = true;
    s.wp4.report_attach_logs = true;
    s.wp4.report_showing_excerpt = true;
    s.wp4.report_excerpt =
        Some("2026-11-30 INFO Launcher started\n2026-11-30 INFO Connected to host".into());
    s
}

fn v7_control_states() -> AppState {
    let mut s = v7_base();
    s.feedback.download_failed = true;
    s.feedback.capture_saving = true;
    s
}

fn v7_clients_gate() -> AppState {
    let mut s = v7_base();
    s.pc.clients = Some(exo_rpc::ClientsStatus {
        ok: true,
        needs_fix: true,
        problem: None,
        steam: exo_rpc::ClientsSteam {
            channel: "stable".into(),
        },
        epic: exo_rpc::ClientsEpic {
            layout: "old".into(),
            ..Default::default()
        },
    });
    s
}

#[test]
#[ignore = "writes v7 shell GPU proof PNGs to EXO_PROOF_DIR"]
fn render_v7_shell_proofs() {
    std::thread::Builder::new()
        .name("v7-shell-proof".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
            let dir = out_dir("exo-v7-shell-proof");
            let mut proof = Proof::new();
            let sizes: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)];
            let scenes: [ProofScene; 18] = [
                ("bar-rest", rest),
                ("bar-playing", playing),
                ("bar-downloading", downloading),
                ("bar-recording", recording),
                ("drawer-active", drawer_active_scene),
                ("drawer-empty", drawer_empty_scene),
                ("set-general", v7_set_general),
                ("set-library", v7_set_library),
                ("set-ingame", v7_set_ingame),
                ("set-about", v7_set_about),
                ("set-search", v7_set_search),
                ("palette-empty", palette),
                ("palette-query", palette_typing),
                ("sheet-update", v7_update_sheet),
                ("sheet-key", v7_key_modal),
                ("sheet-report", v7_report_modal),
                ("answers", v7_control_states),
                ("clients-gate", v7_clients_gate),
            ];
            for (name, build) in scenes {
                for &(w, h) in &sizes {
                    let mut s = build();
                    s.chrome.top_bar_width = w as f32;
                    s.chrome.window_height = h as f32;
                    s.settings.reduce_motion = true;
                    let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
                    settle(&mut rt);
                    settle(&mut rt);
                    proof.save(&mut rt, (w, h), &dir.join(format!("{name}-{w}x{h}.png")));
                }
            }
        })
        .expect("spawn proof thread")
        .join()
        .expect("proof thread panicked");
}

#[test]
#[ignore = "writes v7 onboarding GPU proof PNGs to EXO_PROOF_DIR"]
fn render_v7_onboarding_proofs() {
    std::thread::Builder::new()
        .name("v7-onboarding-proof".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
            let dir = out_dir("exo-v7-onboarding-proof");
            let mut proof = Proof::new();
            let sizes: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)];
            for &(w, h) in &sizes {
                let mut s = v7_base();
                s.chrome.top_bar_width = w as f32;
                s.chrome.window_height = h as f32;
                s.settings.reduce_motion = true;
                s.setup.welcome = true;
                let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
                settle(&mut rt);
                settle(&mut rt);
                proof.save(&mut rt, (w, h), &dir.join(format!("welcome-{w}x{h}.png")));
            }
            for step in 0..16 {
                let mut probe = v7_base();
                probe.start_tour();
                for _ in 0..step {
                    probe.tour_next();
                }
                if probe.setup.beat.is_none() {
                    break;
                }
                for &(w, h) in &sizes {
                    let mut s = v7_base();
                    s.chrome.top_bar_width = w as f32;
                    s.chrome.window_height = h as f32;
                    s.settings.reduce_motion = true;
                    s.start_tour();
                    for _ in 0..step {
                        s.tour_next();
                    }
                    let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
                    settle(&mut rt);
                    settle(&mut rt);
                    proof.save(
                        &mut rt,
                        (w, h),
                        &dir.join(format!("tour-step-{step}-{w}x{h}.png")),
                    );
                }
            }
        })
        .expect("spawn proof thread")
        .join()
        .expect("proof thread panicked");
}

#[test]
#[ignore = "writes top-bar gap centering GPU proof PNGs to EXO_PROOF_DIR"]
fn render_top_bar_gaps_proofs() {
    std::thread::Builder::new()
        .name("top-bar-gaps-proof".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
            let dir = out_dir("exo-top-bar-gaps-proof");
            let mut proof = Proof::new();
            let sizes: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (2576, 1456), (3440, 1440)];

            let make_art = |s: &AppState| -> Option<rune::Image> {
                let cache = s.image_cache.as_ref()?;
                let (w, h) = (72u32, 72u32);
                let mut rgba = vec![0u8; (w * h * 4) as usize];
                for y in 0..h {
                    for x in 0..w {
                        let i = ((y * w + x) * 4) as usize;
                        let fx = x as f32 / w as f32;
                        let fy = y as f32 / h as f32;
                        rgba[i] = (40.0 + 180.0 * fx) as u8;
                        rgba[i + 1] = (24.0 + 90.0 * (1.0 - fy)) as u8;
                        rgba[i + 2] = (120.0 + 110.0 * fy) as u8;
                        rgba[i + 3] = 255;
                    }
                }
                let img = cache.rgba(w, h, rgba);
                let _ = img.wait();
                Some(img)
            };

            let build_scene = |with_music: bool| -> AppState {
                let mut s = v7_base();
                s.room = Room::Library;
                s.library_all_games = true;
                if with_music {
                    s.media.music_room_state = crate::media_state::MusicRoomState::Running;
                    s.media.music_track_uri = "spotify:track:midnight".into();
                    s.media.current_art = make_art(&s);
                    s.media.playback = Some(exo_rpc::MusicPlayback {
                        title: "Midnight City (Extended)".into(),
                        artist: "M83 & Anthony Gonzalez".into(),
                        album: "Hurry Up, We're Dreaming".into(),
                        status: "playing".into(),
                        position_ms: Some(102_000),
                        duration_ms: Some(243_000),
                        can_play: true,
                        can_pause: true,
                        can_prev: true,
                        can_next: true,
                        can_seek: true,
                        ..Default::default()
                    });
                } else {
                    s.media.playback = None;
                    s.media.music_track_uri.clear();
                    s.media.current_art = None;
                }
                s
            };

            for (name, with_music) in [("music", true)] {
                for &(w, h) in &sizes {
                    let mut s = build_scene(with_music);
                    s.chrome.top_bar_width = w as f32;
                    s.chrome.window_height = h as f32;
                    s.settings.reduce_motion = true;
                    let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
                    settle(&mut rt);
                    settle(&mut rt);
                    proof.save(&mut rt, (w, h), &dir.join(format!("{name}-{w}x{h}.png")));
                }
            }
        })
        .expect("spawn proof thread")
        .join()
        .expect("proof thread panicked");
}

#[test]
#[ignore = "writes Exo-only desktop interaction frames to EXO_PROOF_DIR"]
fn render_desktop_states() {
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
            let dir = out_dir("exo-desktop");
            let mut proof = Proof::new();
            for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)] {
                let mut s = AppState::with_demo_games();
                s.settings.reduce_motion = false;
                s.chrome.top_bar_width = w as f32;
                s.chrome.window_height = h as f32;
                attach_demo_covers(&mut s);
                s.open_all_games();
                s.lib.grouped = true;
                let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
                rt.set_system_reduced_motion(false);
                let path = |name: &str| dir.join(format!("{name}-{w}x{h}.png"));
                settle(&mut rt);
                let (x, y) = rt
                    .state
                    .games
                    .iter()
                    .filter(|game| Some(&game.id) != rt.state.selected_game_id.as_ref())
                    .find_map(|game| rt.find(&format!("tile-{}", game.id)))
                    .expect("visible unselected game");
                rt.pointer_move(x, y);
                rt.frame(0.1);
                rt.frame(0.3);
                proof.save(&mut rt, (w, h), &path("library-hover"));
                rt.update(|s, _| {
                    s.discord_host.apply_status(&serde_json::json!({
                        "enabled": true, "phase": "starting"
                    }))
                });
                let start_x = rt.presented("nav-active-pill").unwrap().0[0];
                let target_x = rt.presented("nav-discord").unwrap().0[0];
                let (x, y) = rt.find("nav-discord").expect("Exo tab");
                rt.pointer_move(x, y);
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                let mut middle = false;
                for frame in 1..=24 {
                    rt.frame(1.0 / 60.0);
                    assert!(rt.presented("room-library").is_none());
                    assert!(rt.presented("discord-host-starting").is_some());
                    let left = rt.presented("nav-active-pill").unwrap().0[0];
                    middle |= left > start_x + 2.0 && left < target_x - 2.0;
                    if let Some(name) = match frame {
                        1 => Some("start"),
                        4 => Some("slide"),
                        24 => Some("end"),
                        _ => None,
                    } {
                        proof.save(&mut rt, (w, h), &path(name));
                    }
                }
                assert!(middle, "tab jumped from {start_x} to {target_x} at {w}x{h}");
                for phase in ["guestQuit", "notInstalled", "failed", "off"] {
                    rt.update(|s, _| {
                        s.discord_host.apply_status(&serde_json::json!({
                            "enabled": phase != "off", "phase": phase
                        }))
                    });
                    rt.frame(1.0 / 60.0);
                    rt.settle_all();
                    rt.frame(1.0 / 60.0);
                    assert!(rt.presented(&format!("discord-host-{phase}")).is_some());
                    proof.save(&mut rt, (w, h), &path(phase));
                }
            }
        })
        .expect("spawn desktop proof thread")
        .join()
        .expect("desktop proofs");
}
