use super::*;

#[test]
fn disk_cached_remote_art_loads_off_thread_after_startup() {
    const TINY_PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGP4DwQACfsD/fteaysAAAAASUVORK5CYII=";
    let tiny_png = exo_rpc::base64::decode(TINY_PNG_B64).expect("valid png");
    let cache_dir =
        std::env::temp_dir().join(format!("exo-ui-disk-art-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache_dir);
    std::fs::create_dir_all(&cache_dir).expect("cache dir");

    let mut s = AppState::with_demo_games();
    s.remote_cache_dir = Some(cache_dir.clone());
    s.install_waker(Arc::new(|| {}));
    let url = "https://shared.fastly.steamstatic.com/avatars/7/a.png?ex=1&is=1&hm=a";
    let path = remote_art::cache_path_for(&cache_dir, url);
    std::fs::write(&path, &tiny_png).expect("write cached art");

    assert!(s.remote_image_sized(url, 128.0, 1.0).is_none());
    let room = s.current_cache_room();
    assert!(s.land_remote_image(url, 128.0, 1.0, room, path).is_some());
    let resigned = "https://shared.fastly.steamstatic.com/avatars/7/a.png?ex=2&is=2&hm=b";
    assert!(s.remote_image_sized(resigned, 128.0, 1.0).is_some());

    let other = "https://shared.fastly.steamstatic.com/avatars/8/b.png";
    std::fs::write(remote_art::cache_path_for(&cache_dir, other), &tiny_png)
        .expect("write cached art");
    s.startup_disk_art.set(true);
    assert!(s.remote_image_sized(other, 128.0, 1.0).is_some());
    s.startup_disk_art.set(false);

    let _ = std::fs::remove_dir_all(&cache_dir);
}

fn local_art_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("exo-ui-local-art-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("art dir");
    dir
}

#[test]
fn local_art_steps_past_missing_candidates_as_the_decoder_reports_them() {
    let dir = local_art_dir("steps");
    let present = dir.join("c.png");
    std::fs::write(&present, tiny_png()).expect("write");
    let paths = vec![dir.join("a.png"), dir.join("b.png"), present];
    let mut s = AppState::default();
    s.install_waker(Arc::new(|| {}));
    let key = "test-art:steps".to_string();

    let mut asks = 0;
    let found = loop {
        asks += 1;
        assert!(asks <= paths.len(), "each ask moves past a candidate");
        let candidate = s
            .local_file_image(key.clone(), &paths, 128.0, 1.0, CacheRoom::Library)
            .expect("a candidate while the file that exists is ahead");
        if candidate.wait().is_ok() {
            break candidate;
        }
        assert!(s.images.borrow().stage(&key) < 2);
    };
    assert_eq!(s.images.borrow().stage(&key), 2);
    let again = s
        .local_file_image(key.clone(), &paths, 128.0, 1.0, CacheRoom::Library)
        .expect("cached");
    assert_eq!(again.id(), found.id());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cover_that_finishes_decoding_asks_for_the_view_again() {
    let dir = local_art_dir("settle");
    let present = dir.join("c.png");
    std::fs::write(&present, tiny_png()).expect("write");
    let mut s = AppState::default();
    s.install_waker(Arc::new(|| {}));
    assert_eq!(s.images.borrow_mut().settle_pending(), (false, false));
    let img = s
        .local_file_image(
            "test-art:settle".into(),
            &[present],
            128.0,
            1.0,
            CacheRoom::Library,
        )
        .expect("pending cover");
    img.wait().expect("decodes");
    assert!(!s.images.borrow_mut().settle_pending().1);
    assert_eq!(s.images.borrow_mut().settle_pending(), (false, false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dark_logo_becomes_a_white_silhouette_and_a_light_one_is_left_alone() {
    let png = |rgb: [u8; 3]| {
        let mut out = std::io::Cursor::new(Vec::new());
        let mut img = image::RgbaImage::from_pixel(8, 4, image::Rgba([0, 0, 0, 0]));
        for x in 0..6 {
            img.put_pixel(x, 1, image::Rgba([rgb[0], rgb[1], rgb[2], 255]));
        }
        img.write_to(&mut out, image::ImageFormat::Png)
            .expect("png");
        out.into_inner()
    };
    let (w, h, rgba) = light_logo_rgba(&png([12, 12, 14])).expect("dark logo is relit");
    assert_eq!((w, h), (8, 4));
    assert_eq!(&rgba[4 * 8..4 * 8 + 4], &[255, 255, 255, 255]);
    assert_eq!(rgba[3], 0);
    assert!(light_logo_rgba(&png([240, 240, 240])).is_none());
    assert!(light_logo_rgba(b"not an image").is_none());
}

#[test]
fn local_art_with_no_file_on_disk_ends_as_a_cached_miss() {
    let dir = local_art_dir("miss");
    let paths = vec![dir.join("a.png"), dir.join("b.png")];
    let mut s = AppState::default();
    s.install_waker(Arc::new(|| {}));
    let key = "test-art:miss".to_string();
    while let Some(img) = s.local_file_image(key.clone(), &paths, 128.0, 1.0, CacheRoom::Library) {
        assert!(img.wait().is_err());
    }
    assert!(s.images.borrow().is_failed(&key));
    assert!(
        s.local_file_image(key, &paths, 128.0, 1.0, CacheRoom::Library)
            .is_none()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn local_art_before_the_first_frame_picks_the_existing_file_at_once() {
    let dir = local_art_dir("startup");
    let present = dir.join("c.png");
    std::fs::write(&present, tiny_png()).expect("write");
    let paths = vec![dir.join("a.png"), dir.join("b.png"), present];
    let mut s = AppState::default();
    s.install_waker(Arc::new(|| {}));
    s.startup_disk_art.set(true);
    let img = s
        .local_file_image(
            "test-art:startup".into(),
            &paths,
            128.0,
            1.0,
            CacheRoom::Library,
        )
        .expect("existing file");
    s.startup_disk_art.set(false);
    img.wait().expect("decodes");
    assert_eq!(s.images.borrow().stage("test-art:startup"), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_rest_keeps_the_pictures_on_screen_and_frees_them_when_the_window_is_not() {
    let fill = |s: &AppState| {
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        for key in ["hero:shown", "hero:warmed"] {
            let img = cache.rgba(2, 2, vec![7; 16]);
            let _ = img.wait();
            s.images.borrow_mut().insert(
                key.into(),
                Some(img),
                crate::image_cache::CacheRoom::Library,
                64.0,
                1.0,
            );
        }
        let _view = crate::image_cache::ViewBuild::begin(&s.images);
        let _ = s.images.borrow_mut().get("hero:shown", Some(&cache));
    };
    let mut s = AppState::with_demo_games();
    s.window_visible = true;
    fill(&s);
    s.on_rest(&mut Tx::default());
    assert_eq!(s.cache_stats().0, 1, "the picture on screen stays");

    for (visible, tray) in [(false, false), (true, true)] {
        let mut s = AppState::with_demo_games();
        s.window_visible = visible;
        s.window_hidden_to_tray = tray;
        fill(&s);
        s.on_rest(&mut Tx::default());
        assert_eq!(s.cache_stats().0, 0, "visible={visible} tray={tray}");
    }
}

#[test]
fn the_shell_marks_every_view_build_on_the_image_cache() {
    let mut s = AppState::with_demo_games();
    s.window_visible = true;
    let mut rt = rune::Runtime::new(
        s,
        crate::shell::view,
        (1280.0, 720.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.016);
    let first = rt.state.images.borrow().view_builds();
    assert!(first.0 > 0 && !first.1, "{first:?}");
    rt.update(|s, _| s.room = Room::Music);
    rt.frame(0.032);
    assert!(rt.state.images.borrow().view_builds().0 > first.0);
}

#[test]
fn art_waiting_on_its_upload_is_looked_at_again_until_it_lands_then_the_app_rests() {
    let mut s = AppState::with_demo_games();
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let big = cache.rgba(512, 512, [9u8; 4].repeat(512 * 512));
    let _ = big.wait();
    s.image_cache = Some(cache);
    s.art_uploader = Some(true);
    let mut tx = Tx::default();
    assert!(!s.tick_art(1.0, &mut tx), "nothing is waiting yet");

    let mut now = 1.0;
    let mut looks = 0;
    for _ in 0..ART_UPLOAD_LOOKS as usize + 20 {
        let _ = s.drawable_art(big.clone(), None);
        now += ART_SETTLE_POLL_SECS;
        if s.tick_art(now, &mut tx) {
            looks += 1;
        }
    }
    assert!(
        looks >= 3,
        "a picture still uploading must be looked at again"
    );
    assert!(
        looks <= ART_UPLOAD_LOOKS as usize,
        "an upload that never lands must not keep the app awake: {looks} looks"
    );

    s.art_uploader = Some(false);
    assert!(
        s.drawable_art(big.clone(), None)
            .is_some_and(|a| a.0.id() == big.id())
    );
    now += ART_SETTLE_POLL_SECS;
    assert!(
        !s.tick_art(now, &mut tx),
        "a drawn picture asks for nothing more"
    );
}

#[test]
fn m1_m6_m17_art_settling_scale_budget_logo_lru_and_chain() {
    let mut s = AppState::with_demo_games();
    s.install_waker(Arc::new(|| {}));
    s.room = Room::Library;

    s.sync_budget_for_scale(2.0);
    let hidpi_budget = s.images.borrow().max_bytes();
    assert_eq!(hidpi_budget, crate::image_cache::budget_for_scale(2.0).0);
    assert_eq!(s.effective_scale(), 2.0);
    s.sync_budget_for_scale(1.0);
    assert_eq!(s.images.borrow().max_bytes(), hidpi_budget);
    assert_eq!(s.effective_scale(), 2.0);

    let (store_img, lib_a, lib_b, fallback_img) = {
        let ic = s.image_cache.as_ref().expect("image cache");
        let store_img = ic.rgba(2, 2, vec![1; 16]);
        let lib_a = ic.rgba(2, 2, vec![2; 16]);
        let lib_b = ic.rgba(2, 2, vec![3; 16]);
        let fallback_img = ic.rgba(2, 2, vec![9; 16]);
        (store_img, lib_a, lib_b, fallback_img)
    };
    let _ = store_img.wait();
    s.images.borrow_mut().insert(
        "store-1".into(),
        Some(store_img),
        CacheRoom::Music,
        64.0,
        2.0,
    );
    let mut tx = Tx::default();
    assert!(!s.tick_art(1.0, &mut tx));

    let _ = lib_a.wait();
    let _ = lib_b.wait();
    s.images
        .borrow_mut()
        .insert("lib-a".into(), Some(lib_a), CacheRoom::Library, 64.0, 2.0);
    s.images
        .borrow_mut()
        .insert("lib-b".into(), Some(lib_b), CacheRoom::Library, 64.0, 2.0);
    assert!(s.tick_art(1.0, &mut tx));
    assert!(!s.tick_art(1.05, &mut tx));

    let mut opaque_png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 10, 10, 255]))
        .write_to(&mut opaque_png, image::ImageFormat::Png)
        .expect("png");
    assert!(light_logo_rgba(&opaque_png.into_inner()).is_none());

    let url1 = "https://cdn.cloudflare.steamstatic.com/steam/apps/1/library_hero.jpg";
    let url2 = "https://cdn.cloudflare.steamstatic.com/steam/apps/1/library_hero_2x.jpg";
    let c1 = remote_art::canonical_cache_key(url1);
    let c2 = remote_art::canonical_cache_key(url2);
    let k1 = format!("rem:{c1}@480");
    let k2 = format!("rem:{c2}@480");
    assert!(
        s.remote_image_chain(&[url1, url2], 480.0, 1.0, CacheRoom::Library)
            .is_none()
    );
    assert!(!s.images.borrow().is_failed(&k2));
    s.images
        .borrow_mut()
        .insert(k1, None, CacheRoom::Library, 480.0, 1.0);
    let _ = fallback_img.wait();
    s.images.borrow_mut().insert(
        k2,
        Some(fallback_img.clone()),
        CacheRoom::Library,
        480.0,
        1.0,
    );
    let landed = s
        .remote_image_chain(&[url1, url2], 480.0, 1.0, CacheRoom::Library)
        .expect("advances to second candidate after first fails");
    assert_eq!(landed.id(), fallback_img.id());

    let url3 = "https://cdn.cloudflare.steamstatic.com/steam/apps/1/errored.jpg";
    let c3 = remote_art::canonical_cache_key(url3);
    let k3 = format!("rem:{c3}@480");
    let bad_img =
        s.image_cache
            .as_ref()
            .expect("image cache")
            .load_scaled(vec![0, 1, 2, 3], 480.0, 1.0);
    let _ = bad_img.wait();
    assert!(bad_img.error().is_some());
    s.images
        .borrow_mut()
        .insert(k3.clone(), Some(bad_img), CacheRoom::Library, 480.0, 1.0);
    assert!(
        s.remote_image_in_room(url3, 480.0, 1.0, CacheRoom::Library)
            .is_none()
    );
    assert!(s.images.borrow().is_failed(&k3));
}
