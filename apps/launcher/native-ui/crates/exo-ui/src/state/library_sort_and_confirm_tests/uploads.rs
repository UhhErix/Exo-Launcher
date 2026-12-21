use super::*;

fn art_test_state(
    tag: &str,
) -> (
    AppState,
    std::path::PathBuf,
    Arc<std::sync::Mutex<Vec<String>>>,
) {
    let cache_dir = std::env::temp_dir().join(format!("exo-ui-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache_dir);
    std::fs::create_dir_all(&cache_dir).expect("cache dir");
    let fetched: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let log = Arc::clone(&fetched);
    let png = tiny_png();
    let mut s = AppState::with_demo_games();
    s.remote_cache_dir = Some(cache_dir.clone());
    s.install_waker(Arc::new(|| {}));
    s.room = Room::Discord;
    s.test_remote_fetcher = Some(Arc::new(move |url, dir| {
        log.lock().expect("lock").push(url.to_string());
        let path = remote_art::cache_path_for(dir, url);
        let _ = std::fs::write(&path, &png);
        Some(path)
    }));
    (s, cache_dir, fetched)
}

fn steam_game(s: &AppState, app: &str) -> Game {
    let mut g = s.games[0].clone();
    g.id = format!("demo:art-{app}");
    g.includes.clear();
    g.variants.clear();
    g.cover_url = None;
    g.hero_url = None;
    g.launch_target = Some(format!("steam://rungameid/{app}"));
    g
}

#[test]
fn evicted_covers_are_visible_on_the_first_frames_back_in_library_and_music() {
    use crate::music::stage_proof;
    use exo_kit::proof::{Proof, pixel, settle};

    let mut proof = Proof::new();
    let (_, dir, _) = art_test_state("room-return");
    let mut s = stage_proof::base();
    s.images.borrow_mut().clear();
    s.remote_cache_dir = Some(dir.clone());
    s.settings.onboarding_complete = Some(true);
    s.library_all_games = true;
    s.media.playback = None;
    let album = "https://i.scdn.co/image/return-album";
    let cover = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/9100007/library_600x900_2x.jpg";
    s.media.music_home_sections[0].items[0].image = album.into();
    let mut game = mk_game("steam:9100007", "Silver Path", true, true, None);
    game.cover_url = Some(cover.into());
    s.games = vec![game];
    for url in [album, cover] {
        let path = remote_art::cache_path_for(&dir, url);
        image::RgbImage::from_pixel(1024, 1024, image::Rgb([30, 225, 85]))
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
    }
    s.startup_disk_art.set(true);
    let mut rt = Proof::runtime(s, crate::shell::view, (1280.0, 720.0), 1.0);
    let mut green = |rt: &mut rune::Runtime<AppState>, (x, y): (f32, f32)| {
        let pixels = proof.render(rt, (1280, 720));
        let rgba = pixel(&pixels, 1280, x as u32, y as u32);
        rgba[1] > 155 && rgba[0] < 100
    };
    let music = "music-pick-art-0";
    let library = "grid-cover-steam:9100007";
    let mut missing = vec![];
    let mut centers = [(0.0, 0.0); 2];
    for (i, (nav, key)) in [
        ("nav-music", music),
        ("nav-library", library),
        ("nav-music", music),
        ("nav-library", library),
    ]
    .into_iter()
    .enumerate()
    {
        if i != 0 {
            let (x, y) = rt.find(nav).unwrap();
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        }
        for frame in 0..3 {
            rt.frame(1.0 / 60.0);
            if i >= 2 && !green(&mut rt, centers[i % 2]) {
                missing.push((key, frame));
            }
        }
        rt.state.images.borrow_mut().wait_pending();
        rt.invalidate();
        settle(&mut rt);
        let center = rt.find(key).expect("rendered artwork");
        assert!(green(&mut rt, center), "settled {key}");
        if i < 2 {
            centers[i] = center;
        }
        if i == 1 {
            rt.state.startup_disk_art.set(false);
        }
        if i < 3 {
            let image = rt
                .state
                .image_cache
                .as_ref()
                .unwrap()
                .rgba(64, 64, vec![0; 64 * 64 * 4]);
            let mut images = rt.state.images.borrow_mut();
            if i == 1 {
                assert_eq!(images.room_count(CacheRoom::Music), 40);
                assert!(images.room_bytes(CacheRoom::Music) <= 16 << 20);
            }
            let active = rt.state.current_cache_room();
            let limit = if i == 0 { 40 } else { 8 };
            if i != 0 {
                images.set_budget(80 << 20, limit);
            }
            for n in 0..limit {
                images.insert(
                    format!("other-{i}-{n}"),
                    Some(image.clone()),
                    active,
                    64.0,
                    1.0,
                );
            }
            if i != 0 {
                let away = if i == 1 {
                    CacheRoom::Music
                } else {
                    CacheRoom::Library
                };
                assert_eq!(images.room_count(away), 0);
            }
            images.set_budget_for_scale(1.0);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
    assert!(missing.is_empty(), "placeholder frames: {missing:?}");
}

#[test]
fn last_drawable_is_scoped_to_source_and_room() {
    let mut s = crate::music::stage_proof::base();
    s.images.borrow_mut().clear();
    let cache = s.image_cache.as_ref().unwrap();
    let small = cache.rgba(96, 96, [50, 20, 130, 255].repeat(96 * 96));
    let large = cache.rgba(480, 480, [100, 20, 130, 255].repeat(480 * 480));
    let _ = small.wait();
    let _ = large.wait();
    s.art_uploader = Some(true);
    let install = |key: &str, image: &Image| {
        let mut lru = s.images.borrow_mut();
        lru.insert(key.into(), Some(image.clone()), CacheRoom::Music, 480., 1.);
        lru.get(key, Some(cache)).unwrap().unwrap()
    };
    s.drawable_art(install("rem:a@96", &small), None).unwrap();
    let requested = install("rem:a@480", &large);
    s.images.borrow_mut().forget_previews();
    assert_eq!(s.drawable_art(requested, None).unwrap().0.id(), small.id());
    s.images.borrow_mut().remove("rem:a@480");
    let other = install("rem:b@480", &large);
    s.images.borrow_mut().forget_previews();
    assert!(s.drawable_art(other, None).is_none());
    s.images.borrow_mut().evict_room(CacheRoom::Music);
    let requested = install("rem:a@480", &large);
    s.images.borrow_mut().forget_previews();
    assert!(s.drawable_art(requested, None).is_none());
}

#[test]
fn first_upload_library_cover() {
    let mut s = crate::music::stage_proof::base();
    s.room = Room::Library;
    s.settings.onboarding_complete = Some(true);
    s.library_all_games = true;
    let mut game = mk_game("steam:9100007", "Silver Path", true, true, None);
    let url = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/9100007/library_600x900_2x.jpg";
    game.cover_url = Some(url.into());
    s.games = vec![game];
    let canonical = remote_art::canonical_cache_key(url);
    first_upload_frame(
        s,
        "grid-cover-steam:9100007",
        [(320, 480), (640, 960)],
        |s, image| {
            let mut images = s.images.borrow_mut();
            for dim in [256, 384, 480, 720] {
                images.insert(
                    format!("rem:{canonical}@{dim}"),
                    Some(image.clone()),
                    CacheRoom::Library,
                    dim as f32,
                    1.,
                );
            }
        },
    );
}

#[test]
fn a_cover_waiting_for_its_first_gpu_upload_still_shows_on_the_first_frame() {
    use crate::music::stage_proof;
    use exo_kit::proof::{Proof, pixel};

    let (_, dir, _) = art_test_state("room-return-upload");
    let mut s = stage_proof::base();
    s.images.borrow_mut().clear();
    s.remote_cache_dir = Some(dir.clone());
    s.settings.onboarding_complete = Some(true);
    s.library_all_games = true;
    s.media.playback = None;
    s.room = Room::Library;
    s.startup_disk_art.set(true);
    let cover = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/9100007/library_600x900_2x.jpg";
    let mut game = mk_game("steam:9100007", "Silver Path", true, true, None);
    game.cover_url = Some(cover.into());
    s.games = vec![game];
    let path = remote_art::cache_path_for(&dir, cover);
    image::RgbImage::from_pixel(1024, 1024, image::Rgb([30, 225, 85]))
        .save_with_format(&path, image::ImageFormat::Png)
        .unwrap();
    let key = format!("rem:{}@384", remote_art::canonical_cache_key(cover));
    s.cover_image_sized(&s.games[0], 384.0, 1.0)
        .expect("cover decode");
    s.images.borrow_mut().wait_pending();
    let held = s
        .images
        .borrow_mut()
        .get(&key, s.image_cache.as_ref())
        .flatten()
        .expect("cover cached");
    assert!(held.is_ready() && !held.is_resident());
    assert!(held.decoded_bytes() > 0);
    let mut proof = Proof::new();
    let mut rt = Proof::runtime(s, crate::shell::view, (1280.0, 720.0), 1.0);
    proof.render(&mut rt, (1280, 720));
    rt.frame(1.0 / 60.0);
    let (x, y) = rt.find("grid-cover-steam:9100007").expect("grid cover");
    let drawn = rt.instances.iter().any(|i| {
        i.params[1] == rune::render::KIND_IMAGE
            && i.rect[0] <= x
            && x <= i.rect[0] + i.rect[2]
            && i.rect[1] <= y
            && y <= i.rect[1] + i.rect[3]
    });
    let pixels = proof.render(&mut rt, (1280, 720));
    let rgba = pixel(&pixels, 1280, x as u32, y as u32);
    let _ = std::fs::remove_dir_all(dir);
    assert!(
        drawn,
        "the first frame must draw the cover, not leave it blank"
    );
    assert!(
        rgba[1] > 155 && rgba[0] < 100,
        "first frame cover pixel {rgba:?}"
    );
}

#[test]
fn looking_up_cached_art_reads_no_file_and_starts_no_download() {
    let (mut s, dir, fetched) = art_test_state("lookup-only");
    let mut game = steam_game(&s, "730");
    game.hero_url = Some(
        "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/730/library_hero.jpg"
            .into(),
    );
    s.games.push(game.clone());
    assert!(s.hero_image_cached(&game, 1920.0, 1.0).is_none());
    assert!(fetched.lock().unwrap().is_empty());
    assert_eq!(
        (s.images.borrow().len(), s.images.borrow().failed_len()),
        (0, 0),
        "a lookup leaves no entry and no failure behind"
    );
    let _ = s.hero_image_sized(&game, 1920.0, 1.0);
    assert!(
        !fetched.lock().unwrap().is_empty() || s.images.borrow().failed_len() > 0,
        "the same request without the lookup goes out to load"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn late_music_cover_waits_for_a_visible_home_card() {
    use crate::music::stage_proof;

    let (art, dir, fetched) = art_test_state("late-music-art");
    let mut s = stage_proof::base();
    let url = "https://i.scdn.co/image/late-cover";
    s.media.music_home_sections[0].items[0].image = url.into();
    s.remote_cache_dir = Some(dir.clone());
    s.test_remote_fetcher = art.test_remote_fetcher.clone();
    s.settings.onboarding_complete = Some(true);
    let mut rt = exo_kit::proof::Proof::runtime(s, crate::shell::view, (1280.0, 720.0), 1.0);
    exo_kit::proof::settle(&mut rt);
    assert!(rt.a11y_json().contains("Boss fights"));
    let requests = || fetched.lock().unwrap().iter().filter(|u| *u == url).count();
    assert_eq!(requests(), 1);
    rt.try_click("nav-library").unwrap();
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("room-library").is_some());
    rt.update(|s, tx| {
        s.tick_art(1.0, tx);
    });
    assert_eq!(rt.state.images.borrow().room_count(CacheRoom::Music), 0);
    rt.try_click("nav-music").unwrap();
    exo_kit::proof::settle(&mut rt);
    assert!(rt.a11y_json().contains("Boss fights"));
    assert!(rt.state.images.borrow().room_count(CacheRoom::Music) > 0);
    assert_eq!(requests(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tile_art_uses_disk_art_first_and_fetches_one_candidate_at_a_time() {
    let (mut s, cache_dir, fetched) = art_test_state("tile-art");
    let covers = cache_dir.join("covers");
    std::fs::create_dir_all(&covers).expect("covers");
    s.art_base.covers_dir = Some(covers.to_string_lossy().into_owned());
    let on_disk = steam_game(&s, "570");
    let hero = s.art_base.hero_paths(&on_disk)[0].clone();
    std::fs::write(&hero, tiny_png()).expect("hero on disk");
    let room = s.current_cache_room();
    assert!(matches!(
        s.game_art_in(Some(&on_disk), None, true, 640.0, 1.0, room),
        RemoteImageStatus::Loaded
    ));
    assert!(
        fetched.lock().expect("lock").is_empty(),
        "art already on disk is never fetched"
    );

    let mut remote = steam_game(&s, "1091500");
    remote.hero_url = Some("https://shared.fastly.steamstatic.com/assets/tile/hero.png".into());
    let album = "https://i.scdn.co/image/album";
    for _ in 0..3 {
        assert!(matches!(
            s.game_art_in(Some(&remote), Some(album), true, 640.0, 1.0, room),
            RemoteImageStatus::Loading
        ));
    }
    assert_eq!(
        fetched.lock().expect("lock").as_slice(),
        ["https://shared.fastly.steamstatic.com/assets/tile/hero.png"],
        "only the first candidate is in flight"
    );
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn tile_art_with_no_candidates_reports_failed_not_loading() {
    let (s, cache_dir, fetched) = art_test_state("tile-none");
    let room = s.current_cache_room();
    assert!(matches!(
        s.game_art_in(None, None, true, 640.0, 1.0, room),
        RemoteImageStatus::Failed
    ));
    assert!(fetched.lock().expect("lock").is_empty());
    let _ = std::fs::remove_dir_all(&cache_dir);
}
