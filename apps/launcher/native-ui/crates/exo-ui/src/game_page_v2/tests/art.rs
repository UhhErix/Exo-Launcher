use super::*;

#[test]
fn first_upload_game_hero() {
    let mut s = fixture_with_id(Case::Everything, (1920., 1080.), "local:art");
    s.images.borrow_mut().clear();
    s.games[0].variants.clear();
    s.bump_library_revision();
    crate::state::first_upload_frame(
        s,
        "gp2-hero-art-media",
        [(1280, 420), (1920, 620)],
        |s, image| {
            let mut images = s.images.borrow_mut();
            images.remove("hero:local:art#0@3840");
            images.insert(
                "hero:local:art#0@3840".into(),
                Some(image),
                CacheRoom::Library,
                3840.,
                1.,
            );
        },
    );
}

#[test]
fn wide_art_fills_the_page_and_smaller_art_stands_beside_the_title() {
    for (name, w, h) in ART_CASES {
        let source = key_source(w, h);
        for size in [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)] {
            for scale in [1.0, 1.5] {
                let rt = art_fixture(name, size, scale, source.as_ref());
                let context = format!("{name} {size:?} scale={scale}");
                let requested = AppState::hero_physical_dim(size.0 as f32, scale);
                assert!(
                    requested >= (size.0 as f32 * scale).min(3840.0) - 1.0,
                    "{context}: bucket {requested} below drawn width"
                );
                let (_, view_h) = crate::library::viewport(&rt.state);
                let page = rect(&rt, "gp2-page");
                let hero = rect(&rt, "gp2-hero");
                let title = rect(&rt, "gp2-hero-title");
                let actions = rect(&rt, "gp2-action-row");
                let back = rect(&rt, "gp2-back");
                assert!(back[1] + back[3] <= title[1] + 0.5, "{context}");
                assert!(actions[1] >= title[1] + title[3] - 0.5, "{context}");
                assert!(
                    actions[1] + actions[3] <= hero[1] + hero[3] + 0.5,
                    "{context}"
                );
                if name == "none" {
                    for key in [
                        "gp2-hero-art",
                        "gp2-hero-art-blur",
                        "gp2-hero-art-media",
                        "gp2-hero-portrait",
                    ] {
                        assert!(rt.presented(key).is_none(), "{context}: {key}");
                    }
                    assert!(
                        hero[3] < view_h * 0.6,
                        "{context}: a page without art starts near the top: {hero:?}"
                    );
                    continue;
                }
                assert!(
                    hero[3] >= view_h * 0.25 && hero[3] < view_h * 0.9,
                    "{context}: the banner leaves the page in view: {hero:?}"
                );
                if w < 1920 {
                    let blur = rect(&rt, "gp2-hero-art-blur");
                    let blur_dev = exo_kit::proof::to_device(&rt, blur);
                    assert!(blur[0].abs() < 0.5, "{context}");
                    assert!(
                        (blur_dev[2] - size.0 as f32 * scale).abs() < 1.0,
                        "{context}"
                    );
                    assert!((blur[3] - page[3]).abs() < 1.0, "{context}");
                    assert!(rt.presented("gp2-hero-art-wide").is_none(), "{context}");
                    let cover = rect(&rt, "gp2-hero-portrait");
                    let cover_dev = exo_kit::proof::to_device(&rt, cover);
                    assert!(cover_dev[2] <= 121.0 && cover_dev[3] <= 181.0, "{context}");
                    assert!(cover[0] + cover[2] <= title[0] + 0.5, "{context}");
                    assert!(cover[0] + cover[2] <= actions[0] + 0.5, "{context}");
                    assert!(
                        (cover[1] + cover[3] - (actions[1] + actions[3])).abs() <= 1.0
                            || cover[1] + cover[3] <= hero[1] + hero[3] + 0.5,
                        "{context}: the cover stands on the lockup's base line"
                    );
                    assert!(back[1] + back[3] <= cover[1] + 0.5, "{context}");
                    continue;
                }
                let art = rect(&rt, "gp2-hero-art");
                let art_dev = exo_kit::proof::to_device(&rt, art);
                assert!(art[0].abs() < 0.5 && art[1].abs() < 0.5, "{context}");
                assert!(
                    (art_dev[2] - size.0 as f32 * scale).abs() < 1.0,
                    "{context}"
                );
                assert!((art[3] - page[3]).abs() < 1.0, "{context}");
                let media = rect(&rt, "gp2-hero-art-media");
                assert!(
                    media[0] <= art[0] + 0.5
                        && media[1] <= art[1] + 0.5
                        && media[0] + media[2] >= art[0] + art[2] - 0.5
                        && media[1] + media[3] >= art[1] + art[3] - 0.5,
                    "{context}: wide art covers the whole page: {media:?} in {art:?}"
                );
                assert!(rt.presented("gp2-hero-portrait").is_none(), "{context}");
                assert!(rt.presented("gp2-hero-art-blur").is_none(), "{context}");
            }
        }
    }
}

#[test]
fn tall_covers_cap_at_200_at_720p_and_300_elsewhere() {
    for size in [(1280u32, 720u32), (1920, 1080), (2560, 1440), (3440, 1440)] {
        let rt = art_fixture_with_cover("portrait", size, 1.0, None, (600, 900));
        let cover = rect(&rt, "gp2-hero-portrait");
        let cover_dev = exo_kit::proof::to_device(&rt, cover);
        assert!(cover_dev[2] <= 601.0 && cover_dev[3] <= 901.0);
        let max_h = if size.0 <= 1280 { 200.0 } else { 300.0 };
        assert!((cover[3] - max_h).abs() <= 1.0, "{size:?}: {cover:?}");
        let body = rect(&rt, "gp2-details-card");
        let title = rect(&rt, "gp2-hero-title");
        assert!(
            (cover[0] - body[0]).abs() <= 0.5 && cover[0] + cover[2] <= title[0] + 0.5,
            "{size:?}: the cover starts on the page's left edge: {cover:?} {body:?}"
        );
    }
}

#[test]
fn small_art_class_uses_full_source_dimensions_not_trimmed_bounds() {
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let mut small = scene_pixels(1024, 768, false);
    for y in 0..768usize {
        if !(24..744).contains(&y) {
            for x in 0..1024usize {
                small[(y * 1024 + x) * 4 + 3] = 0;
            }
        }
    }
    let small = cache.rgba(1024, 768, small);
    let _ = small.wait();
    let rt = art_fixture_with_cover("small-trimmed", (1920, 1080), 1.0, Some(&small), (120, 180));
    assert!(
        rt.presented("gp2-hero-art-wide").is_none(),
        "a 1024x768 source stays in the cover class even when its bounds trim to 1024x720"
    );
    assert!(rt.presented("gp2-hero-portrait").is_some());

    let mut wide = vec![0u8; 1920 * 620 * 4];
    for y in 0..620usize {
        for x in 560..1360usize {
            let i = (y * 1920 + x) * 4;
            wide[i] = 60;
            wide[i + 1] = 110;
            wide[i + 2] = 160;
            wide[i + 3] = 255;
        }
    }
    let wide = cache.rgba(1920, 620, wide);
    let _ = wide.wait();
    let rt = art_fixture_with_cover(
        "wide-dark-margins",
        (1920, 1080),
        1.0,
        Some(&wide),
        (120, 180),
    );
    assert!(
        rt.presented("gp2-hero-art-wide").is_some(),
        "a 1920x620 source stays key art even when dark side margins trim below 1000 px"
    );
    assert!(rt.presented("gp2-hero-portrait").is_none());
}

#[test]
fn the_hero_keeps_its_words_on_the_art_and_the_facts_in_view_below() {
    for case in Case::ALL {
        for size in [(2576.0, 1456.0), (1920.0, 1080.0), (1280.0, 720.0)] {
            let s = fixture(case, size);
            let mut rt = Proof::runtime(s, shell::view, size, 1.0);
            settle(&mut rt);
            settle(&mut rt);
            let context = format!("{} {size:?}", case.name());
            let page = rect(&rt, "gp2-page");
            let (right, bottom) = (page[0] + page[2], page[1] + page[3]);
            if matches!(case, Case::PortraitNoDetails) {
                assert!(
                    rt.presented("gp2-hero-portrait").is_some(),
                    "{context}: a game without wide art keeps its cover"
                );
            } else {
                let art = rect(&rt, "gp2-hero-art");
                assert!(
                    art[0] <= page[0] + 0.5
                        && art[1] <= 0.5
                        && art[0] + art[2] >= right - 0.5
                        && art[1] + art[3] >= bottom - 0.5,
                    "{context}: the art fills the window behind the bar: {art:?} page {page:?}"
                );
            }
            let hero = rect(&rt, "gp2-hero");
            let title = rect(&rt, "gp2-hero-title");
            let actions = rect(&rt, "gp2-action-row");
            let card = rect(&rt, "gp2-details-card");
            for (name, r) in [("title", title), ("actions", actions)] {
                assert!(
                    r[0] >= page[0]
                        && r[1] >= hero[1] - 0.5
                        && r[0] + r[2] <= right + 0.5
                        && r[1] + r[3] <= hero[1] + hero[3] + 0.5,
                    "{context}: {name} sits inside the hero: {r:?} in {hero:?}"
                );
            }
            assert!(
                title[1] + title[3] <= actions[1] + 0.5,
                "{context}: the title sits above the actions: {title:?} {actions:?}"
            );
            assert!(
                card[1] >= hero[1] + hero[3] - 0.5 && card[1] + scaled(SPACE_32) <= bottom,
                "{context}: the facts start under the hero and show without scrolling: {card:?} hero {hero:?}"
            );
            assert!(
                (card[0] - title[0]).abs() <= 0.5 || rt.presented("gp2-hero-portrait").is_some(),
                "{context}: the facts share the title's left edge: {card:?} {title:?}"
            );
        }
    }
}

#[test]
fn hero_rects_do_not_move_when_details_arrive() {
    for size in [(2576.0, 1456.0), (1920.0, 1080.0), (1280.0, 720.0)] {
        for scale in [1.0, 1.5] {
            let pending = runtime(Case::Pending, size, scale);
            let loaded = runtime(Case::Everything, size, scale);
            for key in ["gp2-hero-title", "gp2-action-row", "gp-play"] {
                assert_eq!(
                    rect(&pending, key),
                    rect(&loaded, key),
                    "{key} moved at {size:?} scale={scale}"
                );
            }
            // The strip is as tall as its tiles, so its height follows the
            // data; it must still start where the page put it.
            assert_eq!(
                rect(&pending, "gp2-details-card")[..2],
                rect(&loaded, "gp2-details-card")[..2],
                "the details strip moved when details arrived at {size:?} scale={scale}"
            );
        }
    }
}

#[test]
fn the_page_keeps_one_left_edge_and_full_width_art_at_every_size() {
    for size in [(2576.0, 1456.0), (1920.0, 1080.0), (1280.0, 720.0)] {
        for scale in [1.0, 1.5] {
            let rt = runtime(Case::Everything, size, scale);
            let context = format!("{size:?} scale={scale}");
            for key in ["gp2-left-column", "gp2-right-column", "gp2-content"] {
                assert!(
                    rt.presented(key).is_none(),
                    "{context}: the old centred column is gone ({key})"
                );
            }
            let page = rect(&rt, "gp2-page");
            let art = rect(&rt, "gp2-hero-art");
            assert!(
                (art[0] - page[0]).abs() <= 1.0 && (art[2] - page[2]).abs() <= 1.0,
                "{context}: the art reaches both edges of the pane: {art:?} vs {page:?}"
            );
            let left = rect(&rt, "gp2-hero-title")[0];
            let right = page[0] + page[2] - (left - page[0]);
            for key in [
                "gp2-action-row",
                "gp2-details-card",
                "gp2-about",
                "gp2-options",
                "gp2-options-heading",
            ] {
                let r = rect(&rt, key);
                assert!(
                    (r[0] - left).abs() <= 0.5,
                    "{context}: {key} starts on the title's left edge {left}: {r:?}"
                );
                assert!(
                    r[0] + r[2] <= right + 0.5,
                    "{context}: {key} keeps the same margin on the right: {r:?} past {right}"
                );
            }
            let body = rect(&rt, "gp2-body");
            let strip = rect(&rt, "gp2-details-card");
            assert!(
                strip[1] >= body[1] - 0.5 && strip[3] < body[3] - 1.0,
                "{context}: the facts are one short strip at the top of the body: {strip:?} in {body:?}"
            );
            let about = rect(&rt, "gp2-about");
            let awards = rect(&rt, "gp2-achievements");
            assert!(
                awards[0] >= about[0] + about[2] - 0.5 && (awards[1] - about[1]).abs() <= 0.5,
                "{context}: achievements stand beside About: {awards:?} {about:?}"
            );
        }
    }
}

#[test]
fn the_page_frames_wide_art_exactly_as_stage_does() {
    let size = (1280.0, 1024.0);
    let stripe_at = |on_stage: bool| {
        let mut s = fixture(Case::Everything, size);
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let (w, h) = (1600u32, 900u32);
        let mut rgba = [20u8, 28, 40, 255].repeat((w * h) as usize);
        for y in 0..h {
            for x in 1080..1120 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let art = cache.rgba(w, h, rgba);
        let _ = art.wait();
        for bucket in [256.0, 720.0, 1280.0, 1920.0, 2048.0, 2560.0, 3840.0] {
            s.images.borrow_mut().insert(
                format!("hero:steam:730#0@{bucket:.0}"),
                Some(art.clone()),
                CacheRoom::Library,
                bucket,
                1.0,
            );
        }
        s.art_uploader = Some(false);
        if on_stage {
            crate::typecast::home(&mut s);
        }
        let mut rt = Proof::runtime(s, shell::view, size, 1.0);
        settle(&mut rt);
        assert_eq!(rt.presented("gp2-page").is_none(), on_stage);
        let frame = Proof::new().render(&mut rt, (1280, 1024));
        let light = |x: u32| {
            exo_kit::proof::pixel(&frame, 1280, x, 120)
                .iter()
                .take(3)
                .map(|&c| u32::from(c))
                .sum::<u32>()
        };
        let brightest = (0..1280).map(light).max().unwrap();
        let lit: Vec<u32> = (0..1280).filter(|&x| light(x) + 40 >= brightest).collect();
        (lit[0], lit[lit.len() - 1])
    };
    let (stage, page) = (stripe_at(true), stripe_at(false));
    assert!(
        stage.0.abs_diff(page.0) <= 1 && stage.1.abs_diff(page.1) <= 1,
        "opening the page must not move the picture: stage {stage:?}, page {page:?}"
    );
    assert!(
        stage.0 > 640,
        "the fixture's subject must sit off centre for this to mean anything: {stage:?}"
    );
}

#[test]
fn portrait_art_keeps_a_crisp_cover_over_the_full_wash() {
    let rt = runtime(Case::PortraitNoDetails, (1920.0, 1080.0), 1.0);
    assert!(
        rt.presented("gp2-hero-art-blur").is_some(),
        "portrait art must be drawn as a blurred band"
    );
    assert!(
        rt.presented("gp2-hero-art-wide").is_none(),
        "portrait art must never be stretched across the wide band"
    );
    let page = rect(&rt, "gp2-page");
    let blur = rect(&rt, "gp2-hero-art-blur");
    assert!(rt.presented("gp2-hero-portrait").is_some());
    assert!(
        (blur[2] - page[2]).abs() < 1.0 && (blur[3] - page[3]).abs() < 1.0,
        "the blurred portrait covers the whole page {blur:?} vs {page:?}"
    );
}

#[test]
fn rapid_library_travel_does_not_request_each_games_hero() {
    let mut s = AppState::with_demo_games();
    s.games.clear();
    for i in 0..40 {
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
    s.selected_game_id = Some("fast:000".into());
    s.mark_pane_art_ready("fast:000");
    s.bump_library_revision();
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    s.image_cache = Some(cache);
    let dir = std::env::temp_dir().join(format!("exo-gp2-hero-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("hero cache dir");
    let served = dir.join("hero.png");
    std::fs::write(&served, shot_png(1280, 720)).expect("write hero png");
    s.remote_cache_dir = Some(dir.clone());
    let served_path = served.clone();
    s.test_remote_fetcher = Some(std::sync::Arc::new(move |_, _| Some(served_path.clone())));
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    settle(&mut rt);
    let _ = rt.state.take_test_remote_probes();
    show_groups(&mut rt, true);
    let down = KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    };
    // The first press starts the travel; the page may still be painting the
    // game it is leaving for that frame. Measure the held run after it.
    rt.key(down.clone());
    rt.state.tick_library(0.016);
    rt.frame(0.016);
    let _ = rt.state.take_test_remote_probes();
    for step in 2..=30 {
        rt.key(down.clone());
        let t = step as f64 * 0.016;
        rt.state.tick_library(t);
        rt.frame(t);
    }
    let travelled: Vec<(String, f32)> = rt
        .state
        .take_test_remote_probes()
        .into_iter()
        .filter(|(url, dim)| url.contains("fast_hero_") && *dim >= 720.0)
        .collect();
    assert!(
        travelled.is_empty(),
        "held arrows must not ask for each game's hero art: {travelled:?}"
    );
    let landed = rt.state.selected_game_id.clone().expect("landed game");
    assert_ne!(landed, "fast:000");

    // The selection comes to rest past the pane-art debounce: only now does
    // the page ask for the current game's hero and draw it.
    let _ = rt.state.take_test_remote_probes();
    rt.state.tick_library(30.0 * 0.016 + 0.15);
    settle(&mut rt);
    let key = format!("tile-{landed}");
    assert_eq!(rt.presented_focus_key(), Some(key.as_str()));
    rt.try_click(&key).expect("open the settled selection");
    rt.frame(30.0 * 0.016 + 0.16);
    settle(&mut rt);
    rt.frame(30.0 * 0.016 + 0.2);
    assert_eq!(rt.state.selected_game_id.as_ref(), Some(&landed));
    assert!(rt.presented("gp2-page").is_some());
    let after: Vec<(String, f32)> = rt
        .state
        .take_test_remote_probes()
        .into_iter()
        .filter(|(url, dim)| url.contains("fast_hero_") && *dim >= 720.0)
        .collect();
    let index: u32 = landed
        .trim_start_matches("fast:")
        .parse()
        .expect("landed game index");
    let expected = format!("https://shared.fastly.steamstatic.com/fast_hero_{index}.jpg");
    assert!(
        after.iter().any(|(url, _)| url == &expected),
        "the landed game's hero must be fetched after the debounce: {after:?} wanted {expected}"
    );
    assert!(
        after.iter().all(|(url, _)| url == &expected),
        "no other game's hero may be fetched once the rest is over: {after:?}"
    );
    // The fetched file decodes off-thread, so give the real page its frames
    // until it paints the landed hero.
    let mut drawn = false;
    for i in 0..1200 {
        let now = 40.0 + f64::from(i) / 60.0;
        rt.update(move |st, tx| {
            let _ = st.tick_art(now, tx);
        });
        rt.frame(now);
        if rt.presented("gp2-hero-art-wide").is_some() {
            drawn = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(
        drawn,
        "the landed game's hero must be drawn once it arrives"
    );
    let late: Vec<(String, f32)> = rt
        .state
        .take_test_remote_probes()
        .into_iter()
        .filter(|(url, dim)| url.contains("fast_hero_") && *dim >= 720.0)
        .collect();
    assert!(
        late.iter().all(|(url, _)| url == &expected),
        "drawing the landed hero must not fetch another game's art: {late:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn page_history_travel_debounces_hero_requests_until_the_selection_rests() {
    let mut s = AppState::with_demo_games();
    s.settings.reduce_motion = true;
    s.games.clear();
    for i in 0..12 {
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
    s.selected_game_id = Some("fast:011".into());
    s.lib.game_history = (0..12).map(|i| format!("fast:{i:03}")).collect();
    s.lib.game_history_index = 11;
    s.lib.collection_entry_id = Some("origin:page".into());
    s.lib.pane_art_ready_id = Some("fast:011".into());
    s.bump_library_revision();
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    s.image_cache = Some(cache);
    let dir = std::env::temp_dir().join(format!("exo-gp2-history-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("history cache dir");
    let served = dir.join("hero.png");
    std::fs::write(&served, shot_png(1280, 720)).expect("write hero png");
    s.remote_cache_dir = Some(dir.clone());
    let served_path = served.clone();
    s.test_remote_fetcher = Some(std::sync::Arc::new(move |_, _| Some(served_path.clone())));
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    settle(&mut rt);
    rt.frame(0.1);
    let _ = rt.state.take_test_remote_probes();
    let alt_left = KeyEvent {
        key: Key::Left,
        mods: Mods {
            alt: true,
            ..Default::default()
        },
    };
    for step in 1..=10 {
        rt.key(alt_left.clone());
        let t = step as f64 * 0.016;
        rt.state.tick_library(t);
        rt.frame(t);
    }
    let travelled: Vec<(String, f32)> = rt
        .state
        .take_test_remote_probes()
        .into_iter()
        .filter(|(url, dim)| url.contains("fast_hero_") && *dim >= 720.0)
        .collect();
    assert!(
        travelled.is_empty(),
        "stepping through page history must not request each game's hero: {travelled:?}"
    );
    assert_eq!(rt.state.lib.game_history_index, 1);
    let landed = rt.state.selected_game_id.clone().expect("landed game");
    assert_eq!(landed, "fast:001");
    let t = 0.6;
    rt.state.tick_library(t);
    rt.frame(t);
    settle(&mut rt);
    rt.frame(0.7);
    settle(&mut rt);
    let after: Vec<(String, f32)> = rt
        .state
        .take_test_remote_probes()
        .into_iter()
        .filter(|(url, dim)| url.contains("fast_hero_") && *dim >= 720.0)
        .collect();
    assert!(
        after.iter().any(|(url, _)| url.contains("fast_hero_1.jpg")),
        "the rested selection's hero is fetched after the debounce: {after:?}"
    );
    assert!(
        after.iter().all(|(url, _)| url.contains("fast_hero_1.jpg")),
        "no other history game's hero may be fetched: {after:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
