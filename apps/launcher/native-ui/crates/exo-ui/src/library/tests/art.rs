use super::*;

#[test]
fn transparent_edge_hero_art_crops_to_visible_content_on_the_page() {
    let shows_art = |px: &[u8]| px[0] > 24 && px[0] > px[2] * 3;
    let layout = "page";
    let s = art_library(20, (1280, 480));
    let id = home_active_id(&s).expect("selected");
    let at = s.games.iter().position(|g| g.id == id).expect("game");
    let (w, h) = (2240u32, 620u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _y in 0..h {
        for x in 0..w {
            if x < 320 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                rgba.extend_from_slice(&[210, 96, 48, 255]);
            }
        }
    }
    let faded = s.image_cache.as_ref().expect("cache").rgba(w, h, rgba);
    let _ = faded.wait();
    let art_url = s.games[at].hero_url.clone().expect("art url");
    put(&s, &art_url, &[1920.0, 2048.0, 3840.0], &faded);

    let mut proof = Proof::new();
    let mut rt = runtime(s, (1920.0, 1080.0));
    rt.settle_all();
    let gp_media = rect(&rt, "gp2-hero-art-media");
    let gp_art = rect(&rt, "gp2-hero-art");
    assert!(
        (gp_media[2] / gp_media[3] - gp_art[2] / gp_art[3]).abs() < 0.04,
        "{layout:?}: inline game art media fills the stage frame cropped to visible content, got {gp_media:?} vs {gp_art:?}"
    );
    let gp_pixels = proof.render(&mut rt, (1920, 1080));
    let media = exo_kit::proof::to_device(&rt, gp_media);
    let gsx = (media[0] + 36.0).round() as usize;
    let gsy = (media[1] + media[3] / 6.0).round() as usize;
    let gpx = &gp_pixels[(gsy * 1920 + gsx) * 4..][..4];
    assert!(
        shows_art(gpx),
        "{layout:?}: inline art media left edge should show art, got {gpx:?}"
    );
}

#[test]
fn a_visible_virtual_row_keeps_its_cover_through_an_idle_redraw() {
    for grouped in [false, true] {
        let mut s = AppState::with_demo_games();
        s.window_visible = true;
        s.remote_cache_dir = None;
        s.install_waker(std::sync::Arc::new(|| {}));
        let image = s
            .image_cache
            .as_ref()
            .unwrap()
            .rgba(60, 90, [75, 75, 75, 255].repeat(60 * 90));
        image.wait().unwrap();
        for i in 0..s.games.len() {
            let url = format!(
                "https://shared.fastly.steamstatic.com/steam/apps/{i}/library_600x900_2x.jpg"
            );
            put(&s, &url, &[480.0], &image);
            s.games[i].cover_url = Some(url);
        }
        assert!(s.cover_image_sized(&s.games[0], 128.0, 1.0).is_some());
        s.open_all_games();
        s.lib.grouped = grouped;
        let mut rt = runtime(s, (1600., 900.));
        let target = if grouped {
            "library-list"
        } else {
            "library-all-games-scroll"
        };
        assert!(rt.presented(target).is_some());
        assert!(rt.state.images.borrow().room_count(CacheRoom::Library) > 0);
        rt.rest();
        rt.state.on_rest(&mut rune::Tx::default());
        let kept = rt.state.images.borrow().room_count(CacheRoom::Library);
        assert!(
            kept > 0,
            "grouped={grouped}: all mounted covers were evicted"
        );
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.presented(target).is_some());
        assert_eq!(
            rt.state.images.borrow().room_count(CacheRoom::Library),
            kept
        );
        rt.state.window_visible = false;
        rt.state.on_rest(&mut rune::Tx::default());
        assert_eq!(rt.state.images.borrow().room_count(CacheRoom::Library), 0);
    }
}

#[test]
fn fast_arrow_travel_skips_hero_art_decode_until_120ms_rest() {
    let mut s = AppState::with_demo_games();
    s.games.clear();
    for i in 0..200 {
        s.games.push(Game {
            id: format!("fast:{i:03}"),
            title: format!("Fast Game {i:03}"),
            store: "steam".into(),
            installed: true,
            owned: true,
            hero_url: Some(format!(
                "https://shared.fastly.steamstatic.com/fast_hero_{i}.jpg"
            )),
            ..Default::default()
        });
    }
    s.open_all_games();
    s.lib.grouped = true;
    s.selected_game_id = Some("fast:000".into());
    s.mark_pane_art_ready("fast:000");
    s.bump_library_revision();

    let mut rt = runtime(s, (1920.0, 1080.0));
    let down = rune::KeyEvent {
        key: rune::Key::Down,
        mods: rune::Mods::default(),
    };
    for step in 1..=50 {
        rt.update(|st, tx| {
            assert!(crate::library_state::handle_library_key(st, &down, tx));
        });
        let t = step as f64 * 0.016;
        rt.state.tick_library(t);
        rt.frame(t);
    }
    let landed = rt.state.selected_game_id.clone().expect("landed game");
    assert_ne!(landed, "fast:000");
    assert_eq!(
        rt.state.lib.pane_art_pending_id.as_deref(),
        Some(landed.as_str()),
        "pane art must remain deferred while arrow keys are still moving"
    );
    rt.state.tick_library(50.0 * 0.016 + 0.15);
    assert_eq!(
        rt.state.lib.pane_art_ready_id.as_deref(),
        Some(landed.as_str()),
        "pane art must become ready after 120 ms rest"
    );
}

#[test]
fn library_and_game_page_words_read_over_pure_white_and_pure_black_art() {
    let mut proof = Proof::new();
    let mut failures = Vec::new();
    for shade in [255_u8, 0] {
        for size in [(1280_u32, 800_u32), (1920, 1080)] {
            let s = art_library(shade, (1280, 480));
            let mut rt = runtime(s, (size.0 as f32, size.1 as f32));
            for (place, least) in [("top", 5), ("settings", 12)] {
                if place == "settings" {
                    rt.update(|s, _| s.props_open = true);
                    settle(&mut rt);
                }
                let texts: Vec<TextContrast> = proof.text_contrasts(&mut rt, size, 0.0);
                let ours: Vec<_> = texts
                    .into_iter()
                    .filter(|t| t.path.contains("/room-library"))
                    .filter(|t| t.rect[1] >= exo_kit::TOP_BAR_ROOM_INSET + 32.0)
                    .collect();
                assert!(
                    ours.len() > least,
                    "{place}: the room's words are measured, got {}",
                    ours.len()
                );
                for text in ours {
                    if text.ratio < text.needs {
                        failures.push(format!(
                                "art {shade} {size:?} {place}: {:?} {:.2}:1 needs {} on {:?} at {:?} {}",
                                text.words,
                                text.ratio,
                                text.needs,
                                text.ground,
                                text.rect,
                                text.path
                            ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn hero_art_decodes_the_banner_at_its_drawn_device_width_and_a_small_wash() {
    let dir = std::env::temp_dir().join(format!("exo-hero-res-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let img_buf = image::RgbImage::from_pixel(3840, 1240, image::Rgb([70, 110, 150]));
    let hero_path = dir.join("hero_steam_252950.jpg");
    img_buf.save(&hero_path).expect("save 3840x1240 hero");

    let mut s = AppState::with_demo_games();
    s.art_base.covers_dir = Some(dir.to_string_lossy().into_owned());
    s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
    s.games[0].id = "steam:252950".into();
    s.games[0].store = "steam".into();
    s.games[0].hero_url = None;
    s.games[0].cover_url = None;
    s.select_game_in_library("steam:252950", None);
    s.bump_library_revision();

    let mut rt = runtime(s, (2560.0, 1440.0));
    // The frame is present even while it still shows the placeholder.
    // Wait for the image at the drawn frame's bucket before measuring it.
    let (gp_art, gp_cached) = hero_decode_at_drawn_bucket(&mut rt, "steam:252950", "gp2-hero-art");
    assert!((exo_kit::proof::to_device(&rt, gp_art)[2] - 2560.0).abs() < 1.0);
    assert_eq!(
        gp_cached[0], 3840,
        "a 3.1:1 banner filling 1440 rows is drawn 4464 wide, so it decodes at the top size"
    );
    let wash = rt
        .state
        .images
        .borrow_mut()
        .get("hero:steam:252950#0@256", rt.state.image_cache.as_ref())
        .flatten()
        .expect("separate wash request");
    let _ = wash.wait();
    assert!(wash.size().is_some_and(|[w, h]| w.max(h) <= 256));
    assert!(
        gp_cached[0] as f32 + 0.5 >= gp_art[2] * rt.env().scale,
        "inline pane hero decoded {gp_cached:?} smaller than drawn {gp_art:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hero_art_stays_absent_until_its_decode_is_released_then_measures_correctly() {
    let dir = std::env::temp_dir().join(format!("exo-hero-hold-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let img_buf = image::RgbImage::from_pixel(2560, 1440, image::Rgb([70, 110, 150]));
    let hero_path = dir.join("hero_steam_252950.jpg");
    img_buf.save(&hero_path).expect("save 2560x1440 hero");

    let mut s = AppState::with_demo_games();
    s.art_base.covers_dir = Some(dir.to_string_lossy().into_owned());
    s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
    s.games[0].id = "steam:252950".into();
    s.games[0].store = "steam".into();
    s.games[0].hero_url = None;
    s.games[0].cover_url = None;
    s.select_game_in_library("steam:252950", None);
    s.bump_library_revision();
    // Hold the page's request itself: the node must not appear just
    // because a decoder happens to be fast.
    s.hold_hero_art = true;

    let mut rt = runtime(s, (2560.0, 1440.0));
    // The hero already holds the art's room before the art request, so
    // nothing below it moves when the picture arrives.
    let held = rt.presented("gp2-hero").expect("hero").0;
    assert!(
        held[3] >= crate::library::viewport(&rt.state).1 * 0.3,
        "a page waiting for wide art keeps the banner's room: {held:?}"
    );
    assert!(rt.presented("gp2-hero-art").is_none());
    for t in [1.0, 2.0] {
        rt.invalidate();
        rt.frame(t);
        rt.settle_all();
        assert!(
            rt.presented("gp2-hero-art-media").is_none(),
            "the art node must not exist before its decode is released"
        );
    }
    assert_eq!(
        rt.state.images.borrow().pending_len(),
        0,
        "a held hero must not have issued an image request"
    );

    rt.state.hold_hero_art = false;
    rt.invalidate();
    rt.frame(3.0);
    rt.settle_all();
    assert!(
        rt.state.images.borrow().pending_len() > 0,
        "releasing the hold must issue the page's image request"
    );
    let (gp_art, gp_cached) =
        hero_decode_at_drawn_bucket(&mut rt, "steam:252950", "gp2-hero-art-media");
    assert!(
        gp_cached[0] as f32 + 0.5 >= gp_art[2] * rt.env().scale,
        "inline pane hero decoded {gp_cached:?} smaller than drawn {gp_art:?}"
    );
    assert_eq!(
        rt.presented("gp2-hero").expect("hero").0,
        held,
        "the hero does not move when its art arrives"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
