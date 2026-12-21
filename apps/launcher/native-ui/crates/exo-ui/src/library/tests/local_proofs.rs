use super::*;

// Fixture details modeled on the recorded store answers in the host
// GameDetails tests, used only when the owner data folder has no
// cached record for the game yet. Sparse games (Riot, Fortnite)
// stay sparse on purpose: that is the data the page must hold.
fn round6_fixture_details(game: &Game) -> exo_rpc::GameDetails {
    let base = |game: &Game| exo_rpc::GameDetails {
        ok: true,
        id: game.id.clone(),
        ..Default::default()
    };
    match game.id.as_str() {
            "steam:1938090" => exo_rpc::GameDetails {
                description: Some(
                    "Task Force 141 returns to a fractured world, cutting through occupied cities and black sites in a campaign built on close-quarters fights and night raids."
                        .into(),
                ),
                developer: Some("Infinity Ward".into()),
                publisher: Some("Activision".into()),
                release_date: Some("2026-10-23".into()),
                store_url: Some("https://store.steampowered.com/app/1938090".into()),
                genres: vec!["Action".into(), "Shooter".into()],
                modes: vec!["multiplayer".into(), "online".into(), "co-op".into()],
                metacritic_score: Some(88),
                rating_source: Some("Metacritic".into()),
                controller_support: Some("full".into()),
                cloud_saves: Some(true),
                added_to_library_utc: Some("2025-11-30T00:00:00Z".into()),
                install_last_updated_utc: Some("2026-12-01T00:00:00Z".into()),
                build_id: Some("18725410".into()),
                source: Some("Steam store".into()),
                ..base(game)
            },
            "steam:3513350" => exo_rpc::GameDetails {
                description: Some(
                    "Roam a vast open world of floating islands and ruined cities, gathering companions as you unravel why the lament has silenced a once-living civilization."
                        .into(),
                ),
                developer: Some("Kuro Games".into()),
                publisher: Some("Kuro Games".into()),
                release_date: Some("2024-05-23".into()),
                store_url: Some("https://store.steampowered.com/app/3513350".into()),
                genres: vec!["Action".into(), "RPG".into()],
                modes: vec!["single-player".into()],
                steam_review_label: Some("Very Positive".into()),
                steam_review_positive: Some(9204),
                steam_review_total: Some(10000),
                rating_source: Some("Steam reviews".into()),
                controller_support: Some("partial".into()),
                cloud_saves: Some(false),
                added_to_library_utc: Some("2025-06-14T00:00:00Z".into()),
                source: Some("Steam store".into()),
                ..base(game)
            },
            "steam:244210" => exo_rpc::GameDetails {
                description: Some(
                    "Laser-scanned circuits, dynamic weather and a garage of GT machinery: a simulation-first racing game built for long sessions and clean laps."
                        .into(),
                ),
                developer: Some("Kunos Simulazioni".into()),
                publisher: Some("505 Games".into()),
                release_date: Some("2014-12-19".into()),
                store_url: Some("https://store.steampowered.com/app/244210".into()),
                genres: vec!["Racing".into(), "Simulation".into()],
                modes: vec!["single-player".into(), "multiplayer".into(), "online".into()],
                controller_support: Some("full".into()),
                cloud_saves: Some(true),
                added_to_library_utc: Some("2023-08-21T00:00:00Z".into()),
                source: Some("Steam store".into()),
                ..base(game)
            },
            "epic:Sugar" => exo_rpc::GameDetails {
                description: Some(
                    "Rocket-powered soccer with full drift physics: chase the boost, read the bounce, and bury the shot before the clock runs out."
                        .into(),
                ),
                developer: Some("Psyonix".into()),
                publisher: Some("Epic Games".into()),
                release_date: Some("2015-07-07".into()),
                genres: vec!["Sports".into(), "Racing".into()],
                modes: vec!["multiplayer".into(), "online".into(), "co-op".into()],
                metacritic_score: Some(86),
                rating_source: Some("Metacritic".into()),
                controller_support: Some("full".into()),
                cloud_saves: Some(true),
                added_to_library_utc: Some("2023-02-11T00:00:00Z".into()),
                source: Some("Epic Games Store".into()),
                ..base(game)
            },
            "riot:valorant" => exo_rpc::GameDetails {
                developer: Some("Riot Games".into()),
                publisher: Some("Riot Games".into()),
                release_date: Some("2020-06-02".into()),
                genres: vec!["Shooter".into()],
                modes: vec!["multiplayer".into(), "online".into()],
                added_to_library_utc: Some("2024-01-19T00:00:00Z".into()),
                ..base(game)
            },
            "riot:league_of_legends" => exo_rpc::GameDetails {
                developer: Some("Riot Games".into()),
                publisher: Some("Riot Games".into()),
                release_date: Some("2009-10-27".into()),
                genres: vec!["Strategy".into()],
                added_to_library_utc: Some("2024-01-19T00:00:00Z".into()),
                ..base(game)
            },
            "riot:lion" => exo_rpc::GameDetails {
                developer: Some("Riot Games".into()),
                added_to_library_utc: Some("2025-05-02T00:00:00Z".into()),
                ..base(game)
            },
            "steam:2149010" => exo_rpc::GameDetails {
                description: Some(
                    "Escape the Maw with a friend at your side in a hand-crafted world of hungry rooms, long shadows and things that listen harder than they look."
                        .into(),
                ),
                developer: Some("Tarsier Studios".into()),
                publisher: Some("Bandai Namco Entertainment".into()),
                release_date: Some("2017-04-28".into()),
                store_url: Some("https://store.steampowered.com/app/2149010".into()),
                genres: vec!["Adventure".into(), "Puzzle".into()],
                modes: vec!["single-player".into(), "co-op".into()],
                metacritic_score: Some(81),
                rating_source: Some("Metacritic".into()),
                controller_support: Some("full".into()),
                cloud_saves: Some(true),
                added_to_library_utc: Some("2024-09-08T00:00:00Z".into()),
                source: Some("Steam store".into()),
                ..base(game)
            },
            "riot:bacon" => exo_rpc::GameDetails {
                developer: Some("Riot Games".into()),
                publisher: Some("Riot Games".into()),
                release_date: Some("2020-04-30".into()),
                genres: vec!["Strategy".into()],
                added_to_library_utc: Some("2024-07-27T00:00:00Z".into()),
                ..base(game)
            },
            "epic:Fortnite" => exo_rpc::GameDetails {
                developer: Some("Epic Games".into()),
                publisher: Some("Epic Games".into()),
                release_date: Some("2017-07-25".into()),
                genres: vec!["Action".into(), "Shooter".into()],
                modes: vec!["multiplayer".into(), "online".into()],
                ..base(game)
            },
            _ => base(game),
        }
}

pub(super) fn render_round6_real_library_proofs_inner() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let Some(root) = std::env::var_os("EXO_PROOF_REAL_DATA").map(std::path::PathBuf::from) else {
        return;
    };
    let dir = exo_kit::proof::out_dir("exo-proof-round6-real");
    let mut proof = Proof::new();

    let cache_bytes = std::fs::read(root.join("library-cache.json")).expect("library-cache.json");
    let cache: serde_json::Value =
        serde_json::from_slice(&cache_bytes).expect("parse library-cache.json");
    let games: Vec<Game> = cache["games"]
        .as_array()
        .expect("games array")
        .iter()
        .map(|g| serde_json::from_value(g.clone()).expect("parse real game"))
        .collect();

    // Cached details records from the owner data folder when the
    // details service has run there; fixtures otherwise (said per
    // game in the log). Reading only: proofs never write AppData.
    let mut cached_details: std::collections::HashMap<String, exo_rpc::GameDetails> =
        std::collections::HashMap::new();
    if let Ok(entries) = std::fs::read_dir(root.join("game-details")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().map(|e| e != "json").unwrap_or(true) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path)
                && let Ok(rec) = serde_json::from_slice::<exo_rpc::GameDetails>(&bytes)
                && !rec.id.is_empty()
            {
                cached_details.insert(rec.id.clone(), rec);
            }
        }
    }
    eprintln!(
        "round6 cached details records on disk: {}",
        cached_details.len()
    );

    // Achievements per game from the on-disk achievement store, shaped
    // like the host extras reply (counts plus recent/next rows).
    let ach_value: serde_json::Value = std::fs::read(root.join("achievements.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(serde_json::Value::Null);
    let path_by_id: std::collections::HashMap<String, String> = cache["games"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|g| {
                    let id = g["id"].as_str()?;
                    let path = g["path"].as_str().filter(|p| !p.trim().is_empty())?;
                    Some((id.to_string(), path.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    let extras_for = |game_id: &str| -> exo_rpc::GameExtras {
        let mut extras = exo_rpc::GameExtras {
            ok: true,
            install_location: path_by_id.get(game_id).cloned(),
            ..Default::default()
        };
        let Some(entry) = ach_value["games"]
            .as_object()
            .and_then(|m| m.values().find(|v| v["gameId"].as_str() == Some(game_id)))
        else {
            return extras;
        };
        let total = entry["reportedTotal"].as_u64().unwrap_or(0) as u32;
        let unlocked_count = entry["reportedUnlocked"].as_u64().unwrap_or(0) as u32;
        if total == 0 {
            return extras;
        }
        extras.achievements_total = Some(total);
        extras.achievements_unlocked = Some(unlocked_count);
        let mut rows: Vec<(String, String, bool, String, bool, String)> = Vec::new();
        if let Some(entries) = entry["entries"].as_object() {
            for (id, e) in entries {
                let def = &e["definition"];
                let st = &e["state"];
                let unlocked = st["unlocked"].as_bool().unwrap_or(false);
                let hidden = def["hidden"].as_bool().unwrap_or(false);
                let desc = if hidden && !unlocked {
                    "Hidden achievement".to_string()
                } else {
                    def["description"].as_str().unwrap_or("").to_string()
                };
                rows.push((
                    id.clone(),
                    def["name"].as_str().unwrap_or("").to_string(),
                    unlocked,
                    st["unlockedAtUtc"].as_str().unwrap_or("").to_string(),
                    hidden,
                    desc,
                ));
            }
        }
        let mut unlocked_rows: Vec<_> = rows.iter().filter(|r| r.2).collect();
        unlocked_rows.sort_by(|a, b| b.3.cmp(&a.3).then(a.1.cmp(&b.1)));
        let mut locked_rows: Vec<_> = rows.iter().filter(|r| !r.2).collect();
        locked_rows.sort_by(|a, b| a.4.cmp(&b.4).then(a.1.cmp(&b.1)));
        let mut picked: Vec<&(String, String, bool, String, bool, String)> =
            unlocked_rows.into_iter().take(6).collect();
        picked.extend(locked_rows.into_iter().take(6));
        let entries = entry["entries"].as_object().cloned().unwrap_or_default();
        extras.achievements = picked
            .into_iter()
            .map(|r| {
                let e = &entries[r.0.as_str()];
                let def = &e["definition"];
                let icon = if r.2 {
                    def["iconUnlockedUrl"]
                        .as_str()
                        .or_else(|| def["iconLockedUrl"].as_str())
                } else {
                    def["iconLockedUrl"]
                        .as_str()
                        .or_else(|| def["iconUnlockedUrl"].as_str())
                };
                exo_rpc::GameAchievementRow {
                    id: r.0.clone(),
                    name: r.1.clone(),
                    description: r.5.clone(),
                    icon_url: icon.map(str::to_string),
                    unlocked: r.2,
                    hidden: r.4,
                    ..Default::default()
                }
            })
            .collect();
        extras
    };

    // Real captures as the host lists them: one folder per game under
    // the captures folder, thumbnails named by FNV-1a of the full path.
    let fnv_id = |p: &std::path::Path| -> String {
        let mut h: u64 = 14695981039346656037;
        for &b in p.to_string_lossy().as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        format!("{h:016x}")
    };
    let settings_folder = std::fs::read(root.join("capture").join("settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v["folder"].as_str().map(str::to_string))
        .filter(|f| !f.trim().is_empty());
    let captures_root = settings_folder
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(std::path::PathBuf::from)
                .map(|p| p.join("Videos").join("Exo Captures"))
                .unwrap_or_else(|| root.join("Videos"))
        });
    let thumbs_dir = root.join("capture").join("thumbs");
    let mut cap_items: Vec<exo_rpc::CaptureItemDto> = Vec::new();
    if let Ok(folders) = std::fs::read_dir(&captures_root) {
        for folder in folders.flatten() {
            let folder_name = folder.file_name().to_string_lossy().into_owned();
            let Ok(files) = std::fs::read_dir(folder.path()) else {
                continue;
            };
            for file in files.flatten() {
                let p = file.path();
                let ext = p
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if ext != "png" && ext != "mp4" {
                    continue;
                }
                let id = fnv_id(&p);
                let thumb = format!("{id}.jpg");
                cap_items.push(exo_rpc::CaptureItemDto {
                    rel_path: String::new(),
                    id,
                    kind: if ext == "png" { "screenshot" } else { "clip" }.into(),
                    game: if folder_name.eq_ignore_ascii_case("Desktop") {
                        String::new()
                    } else {
                        folder_name.clone()
                    },
                    name: p
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    duration_ms: None,
                    saved_at: String::new(),
                    size_bytes: file.metadata().map(|m| m.len()).unwrap_or(0),
                    thumb: thumbs_dir.join(&thumb).is_file().then_some(thumb),
                });
            }
        }
    }
    let captures_total = cap_items.len() as u32;
    let captures_reply = exo_rpc::CaptureListReply {
        ok: true,
        present: true,
        items: cap_items,
        total: captures_total,
        thumbs_dir: Some(thumbs_dir.to_string_lossy().into_owned()),
        ..Default::default()
    };
    eprintln!(
        "round6 real captures: {} item(s) under {}",
        captures_reply.items.len(),
        captures_root.display()
    );

    let targets: [(&str, &str); 10] = [
        ("steam:1938090", "cod-modern-warfare-4"),
        ("steam:3513350", "wuthering-waves"),
        ("steam:244210", "assetto-corsa-portrait-only"),
        ("epic:Sugar", "rocket-league"),
        ("riot:valorant", "valorant"),
        ("riot:league_of_legends", "league-of-legends-never-played"),
        ("riot:lion", "2xko-no-art"),
        ("steam:2149010", "little-nightmares-not-installed"),
        ("riot:bacon", "legends-of-runeterra-sparse-riot"),
        ("epic:Fortnite", "fortnite-sparse-unmatched"),
    ];
    let big = (2576.0_f32, 1456.0_f32);
    let full_hd = (1920.0_f32, 1080.0_f32);
    type ProofCase<'a> = (&'a str, &'a str, &'a str, bool, (f32, f32));
    let mut cases: Vec<ProofCase<'_>> = Vec::new();
    for (game_id, slug) in targets {
        for (variant, pending) in [("cached", false), ("pending", true)] {
            cases.push((game_id, slug, variant, pending, big));
        }
    }
    // The owner's everyday 1080p window for one normal game.
    cases.push((
        "steam:1938090",
        "cod-modern-warfare-4",
        "cached",
        false,
        full_hd,
    ));
    cases.push((
        "riot:valorant",
        "valorant",
        "cached",
        false,
        (1280.0, 720.0),
    ));
    let only = std::env::var("EXO_PROOF_ONLY").ok();
    for (game_id, slug, variant, pending, size) in cases {
        let (width, height) = (size.0 as u32, size.1 as u32);
        let name = format!("{slug}-{variant}");
        if only
            .as_deref()
            .is_some_and(|only| !only.split(',').any(|part| name.contains(part)))
        {
            continue;
        }
        {
            let mut s = AppState::with_demo_games();
            s.sync_budget_for_scale(1.0);
            s.hold_proof_image_budget();
            s.games = games.clone();
            s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
            s.art_base.covers_dir = Some(root.join("covers").to_string_lossy().into_owned());
            s.game_extras = Some(extras_for(game_id));
            s.media.captures_ui.list = Some(captures_reply.clone());
            let game = s
                .games
                .iter()
                .find(|g| g.id == game_id)
                .unwrap_or_else(|| panic!("{game_id} in real library"))
                .clone();

            let (mut details, details_source) = if pending {
                (
                    exo_rpc::GameDetails {
                        ok: true,
                        id: game_id.to_string(),
                        pending: true,
                        ..Default::default()
                    },
                    "pending",
                )
            } else if let Some(rec) = cached_details.get(game_id) {
                (rec.clone(), "owner cache")
            } else {
                (round6_fixture_details(&game), "fixture")
            };
            details.pending = pending;

            // No network in proofs: if no hero file is on disk, fail the
            // remote hero so the portrait cover path is what renders.
            let has_local_hero = s.art_base.hero_paths(&game).iter().any(|p| p.is_file());
            if !has_local_hero {
                let mut urls: Vec<String> = Vec::new();
                if let Some(u) = game.steam_hero_url() {
                    urls.push(u);
                }
                if let Some(u) = game.hero_url.clone()
                    && !urls.contains(&u)
                {
                    urls.push(u);
                }
                for url in &urls {
                    for dim in [720.0_f32, 1280.0, 1920.0, 2048.0, 2560.0, 3840.0] {
                        s.images.borrow_mut().insert(
                            format!("rem:{}@{dim:.0}", canonical_cache_key(url)),
                            None,
                            CacheRoom::Library,
                            dim,
                            1.0,
                        );
                    }
                }
            }

            s.game_page
                .details_cache
                .insert(details.id.clone(), details.clone());
            s.selected_game_id = Some(game_id.to_string());
            s.bump_library_revision();
            s.select_game_in_library(game_id, None);
            s.game_extras = Some(extras_for(game_id));
            s.media.captures_ui.list = Some(captures_reply.clone());
            s.game_details = Some(details.clone());
            if pending {
                s.game_page.details_busy = Some(game_id.to_string());
            }
            // Standalone demo properties would otherwise leak a fake size
            // and launch options into Manage; use this game's real size.
            if let Some(p) = s.game_props.as_mut() {
                p.size_bytes = game.size_bytes;
                p.launch_options = None;
            }
            s.props_launch_opts.text.clear();
            s.props_launch_opts.sync_invariants();
            eprintln!(
                "round6 {slug} {variant} {width}x{height}: title={:?} installed={} playmin={} details={details_source}",
                game.title, game.installed, game.playtime_minutes
            );

            let mut rt = runtime(s, size);
            for i in 0..40 {
                rt.frame(1.0 + f64::from(i) / 60.0);
            }
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let play_key = [
                "gp-play",
                "gp-install",
                "gp-update",
                "gp-transfer",
                "gp-unavailable",
            ]
            .iter()
            .find_map(|k| rt.presented(k).map(|p| (*k, p.0)));
            if !pending {
                let ach_list = rt.presented("gp-ach-list").map(|p| p.0[3]);
                eprintln!(
                    "round6 {slug} rects: banner={:?} title={:?} play={:?} about={:?} settings={:?} ach_list_h={:?} facts={:?} achievements={:?}",
                    rt.presented("gp2-hero-art").map(|p| p.0),
                    rt.presented("gp2-hero-title").map(|p| p.0),
                    play_key,
                    rt.presented("gp2-about").map(|p| p.0),
                    rt.presented("gp2-options").map(|p| p.0),
                    ach_list,
                    rt.presented("gp2-details-card").map(|p| p.0),
                    rt.presented("gp2-achievements").map(|p| p.0)
                );
                let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
                eprintln!(
                    "round6 {slug} texts: {:?}",
                    texts
                        .iter()
                        .filter(|t| {
                            !t.is_empty()
                                && !["About", "Screenshots", "News", "Game details"]
                                    .contains(&t.as_str())
                                && t.contains(['·', '%'])
                        })
                        .collect::<Vec<_>>()
                );
            }
            for i in 0..60 {
                std::thread::sleep(std::time::Duration::from_millis(60));
                rt.frame(2.0 + f64::from(i) / 60.0);
            }
            rt.update(|s, _| s.bump_library_revision());
            rt.settle_all();
            rt.frame(4.0);
            rt.settle_all();
            let pixels = proof.render(&mut rt, (width, height));
            image::save_buffer(
                dir.join(format!("round6-{slug}-{variant}-{width}x{height}.png")),
                &pixels,
                width,
                height,
                image::ColorType::Rgba8,
            )
            .expect("save round6 real proof png");
            for step in 1..=4 {
                rt.wheel(size.0 * 0.5, size.1 * 0.6, -size.1 * 0.8);
                rt.settle_all();
                rt.frame(2.0 + f64::from(step));
                rt.settle_all();
                let pixels = proof.render(&mut rt, (width, height));
                image::save_buffer(
                    dir.join(format!(
                        "round6-{slug}-{variant}-{width}x{height}-s{step}.png"
                    )),
                    &pixels,
                    width,
                    height,
                    image::ColorType::Rgba8,
                )
                .expect("save round6 scrolled proof png");
            }
        }
    }
    // Icon-only fixture proof: confirms the dominant-colour dark
    // gradient backdrop behind a small square icon.
    {
        let mut s = AppState::with_demo_games();
        s.sync_budget_for_scale(1.0);
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let (iw, ih) = (128u32, 128u32);
        let mut rgba = Vec::with_capacity((iw * ih * 4) as usize);
        for y in 0..ih {
            for x in 0..iw {
                let dx = (x as i32 - 64).abs();
                let dy = (y as i32 - 64).abs();
                let px = if dx < 36 && dy < 36 {
                    [210u8, 120, 48, 255]
                } else {
                    [52, 118, 134, 255]
                };
                rgba.extend_from_slice(&px);
            }
        }
        let icon = cache.rgba(iw, ih, rgba);
        let _ = icon.wait();
        let icon_url = "https://cdn.akamai.steamstatic.com/gp_round6_icon_fixture.png";
        let room = s.current_cache_room();
        for dim in [128.0_f32, 480.0, 720.0, 1280.0, 1920.0] {
            s.images.borrow_mut().insert(
                format!("rem:{}@{dim:.0}", canonical_cache_key(icon_url)),
                Some(icon.clone()),
                room,
                dim,
                1.0,
            );
        }
        s.image_cache = Some(cache);
        if let Some(g) = s.games.get_mut(2) {
            g.hero_url = None;
            g.cover_url = Some(icon_url.into());
            g.last_played_utc = Some("2026-12-07T09:00:00Z".into());
        }
        let id = s.games[2].id.clone();
        s.select_game_in_library(&id, None);
        s.mark_pane_art_ready(&id);
        let mut rt = Proof::runtime(s, crate::shell::view, big, 1.0);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let pixels = proof.render(&mut rt, (2576, 1456));
        image::save_buffer(
            dir.join("round6-icon-only-fixture-2576x1456.png"),
            &pixels,
            2576,
            1456,
            image::ColorType::Rgba8,
        )
        .expect("save round6 icon fixture png");
    }
}
