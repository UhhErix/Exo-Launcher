use super::*;

fn first_upload_artist_art(key: &str) {
    let s = stage_proof::artist_state();
    let canonical = exo_rpc::remote_art::canonical_cache_key(&stage_proof::art_url(2));
    crate::state::first_upload_frame(s, key, [(720, 360), (1440, 720)], |s, image| {
        s.media.music_revision += 1;
        for dim in [720, 1280, 1920, 2048, 2560] {
            s.images.borrow_mut().insert(
                format!("rem:{canonical}@{dim}"),
                Some(image.clone()),
                crate::image_cache::CacheRoom::Music,
                dim as f32,
                1.,
            );
        }
    });
}

#[test]
fn first_upload_artist_banner() {
    first_upload_artist_art("music-artist-banner");
}

#[test]
fn first_upload_ambient_page() {
    first_upload_artist_art("ambient-music-page");
}

fn check_track_exit(reduced: bool) {
    use exo_kit::proof::Proof;

    let mut s = stage_proof::base();
    s.settings.reduce_motion = reduced;
    s.media.music_immersion = true;
    s.media.current_art_key = Some("inline:Silver Path".into());
    let cache = s.image_cache.as_ref().unwrap();
    let old = cache.rgba(192, 192, [30, 190, 55, 255].repeat(192 * 192));
    let next = cache.rgba(400, 400, [180, 20, 130, 255].repeat(400 * 400));
    let _ = old.wait();
    let _ = next.wait();
    s.media.current_art = Some(old.clone());
    s.art_uploader = Some(true);
    let mut rt = Proof::runtime(s, shell::view, (1920., 1080.), 1.);
    rt.track_marks = true;
    rt.set_system_reduced_motion(false);
    let drawn = |rt: &Runtime<AppState>, mark| {
        rt.instances
            .iter()
            .zip(rt.marks())
            .any(|(i, &m)| m == mark && i.params[1] == rune::render::KIND_IMAGE)
    };
    let keys = [
        (
            "music-immerse-art-spotify:track:3",
            "music-immerse-art-spotify:track:4",
        ),
        (
            "music-immerse-bg-spotify:track:3",
            "music-immerse-bg-spotify:track:4",
        ),
    ];
    exo_kit::proof::settle(&mut rt);
    rt.frame(1. / 60.);
    for (outgoing, _) in keys {
        assert!(
            drawn(&rt, track_art_mark(outgoing, &old)),
            "missing initial {outgoing}"
        );
    }
    rt.update(|s, _| {
        s.media.current_art_key = Some("inline:Second Track".into());
        s.media.music_track_uri = "spotify:track:4".into();
        s.media.current_art = Some(next.clone());
    });
    rt.frame(1. / 60.);
    let preview = rt
        .state
        .images
        .borrow()
        .preview(&next, rt.state.image_cache.as_ref().unwrap())
        .unwrap()
        .0;
    let elements = rt.elements();
    for (outgoing, incoming) in keys {
        let exits: Vec<_> = elements
            .iter()
            .filter(|e| e.key.as_deref() == Some(outgoing))
            .collect();
        assert_eq!(exits.len(), 1, "missing exit for {outgoing}");
        assert!(exits[0].exiting, "{outgoing} is still live");
        assert!(
            elements
                .iter()
                .any(|e| e.key.as_deref() == Some(incoming) && !e.exiting)
        );
        assert!(
            !drawn(&rt, track_art_mark(incoming, &old)),
            "{incoming} drew the previous track"
        );
        assert!(
            drawn(&rt, track_art_mark(incoming, &preview)),
            "missing first-frame preview for {incoming}"
        );
        assert!(
            drawn(&rt, track_art_mark(outgoing, &old)),
            "missing outgoing {outgoing}"
        );
    }
    for frame in 1..=120 {
        rt.frame(1. / 60.);
        for (outgoing, incoming) in keys {
            assert!(
                !drawn(&rt, track_art_mark(incoming, &old)),
                "{incoming} drew the previous track"
            );
            if drawn(&rt, track_art_mark(outgoing, &old)) {
                assert!(
                    rt.elements()
                        .iter()
                        .any(|e| e.key.as_deref() == Some(outgoing) && e.exiting)
                );
            }
            if frame == 2 || frame == 120 {
                assert!(
                    drawn(&rt, track_art_mark(incoming, &preview)),
                    "missing preview for {incoming}"
                );
            }
        }
    }
    for (outgoing, _) in keys {
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(outgoing))
        );
        assert!(!drawn(&rt, track_art_mark(outgoing, &old)));
    }
    assert!(!drawn(&rt, crate::state::art_mark(&old)));
}

#[test]
fn track_exit_keeps_old_art_on_outgoing_elements_only() {
    check_track_exit(false);
}

#[test]
fn track_exit_keeps_old_art_on_outgoing_elements_only_reduced() {
    check_track_exit(true);
}

#[test]
fn first_upload_immersion() {
    let mut s = stage_proof::base();
    s.media.music_immersion = true;
    s.media.current_art_key = Some("inline:Silver Path".into());
    crate::state::first_upload_frame(
        s,
        "music-immerse-art-spotify:track:3",
        [(320, 320), (640, 640)],
        |s, image| {
            s.media.current_art = Some(image);
        },
    );
}

#[test]
fn first_upload_music_cover() {
    let s = stage_proof::base();
    let canonical =
        exo_rpc::remote_art::canonical_cache_key(&s.media.music_home_sections[0].items[0].image);
    crate::state::first_upload_frame(
        s,
        "music-pick-art-0",
        [(384, 384), (640, 640)],
        |s, image| {
            for dim in [128, 192, 256, 384, 480, 720] {
                s.images.borrow_mut().insert(
                    format!("rem:{canonical}@{dim}"),
                    Some(image.clone()),
                    crate::image_cache::CacheRoom::Music,
                    dim as f32,
                    1.,
                );
            }
            s.media.music_home_sections[0].title.push('!');
        },
    );
}

fn upload_scene(animated: bool) -> (AppState, rune::Image) {
    use crate::image_cache::{CacheRoom, bucket_dim};
    let mut s = stage_proof::base();
    s.images.borrow_mut().clear();
    s.remote_cache_dir = None;
    s.art_uploader = Some(animated);
    let cache = s.image_cache.as_ref().unwrap();
    let image = if animated {
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
        for v in [30, 200] {
            encoder
                .encode_frame(image::Frame::new(image::RgbaImage::from_pixel(
                    320,
                    320,
                    image::Rgba([v, 100, 20, 255]),
                )))
                .unwrap();
        }
        drop(encoder);
        cache.load(bytes)
    } else {
        cache.rgba(320, 320, vec![180; 320 * 320 * 4])
    };
    assert_eq!(image.wait().unwrap(), [320, 320]);
    assert_eq!(image.is_animated(), animated);
    let url = &s.media.music_home_sections[0].items[0].image;
    let key = exo_rpc::remote_art::canonical_cache_key(url);
    for dim in [48., 100., 180., 256., 360., 480., 640., 1024.] {
        s.images.borrow_mut().insert(
            format!("rem:{key}@{:.0}", bucket_dim(dim)),
            Some(image.clone()),
            CacheRoom::Music,
            bucket_dim(dim),
            1.0,
        );
    }
    (s, image)
}

fn assert_full_first_cover(animated: bool) {
    let (s, image) = upload_scene(animated);
    let mut rt = Runtime::new(
        s,
        |s, _| {
            render_art(
                s,
                &s.media.music_home_sections[0].items[0].image,
                Some(320.),
                0.,
                false,
                1.,
            )
        },
        (320., 320.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    assert!(
        rt.instances
            .iter()
            .any(|i| i.params[1] == rune::render::KIND_IMAGE)
    );
    assert!(
        rt.images.has_slot(image.pixels(), 0),
        "first frame must use original"
    );
    assert!(!rt.state.media.music_art_pending.get());
}

#[test]
fn upload_animated_cover_draws_itself() {
    assert_full_first_cover(true);
}

#[test]
fn upload_absent_draws_full_still() {
    assert_full_first_cover(false);
}

#[test]
fn upload_absent_home_builds_once_in_thirty_frames() {
    let (mut s, _) = upload_scene(false);
    s.chrome.top_bar_width = 1920.;
    s.chrome.window_height = 1080.;
    let mut rt = Runtime::new(s, |s, _| view(s, 1.), (1920., 1080.), Env::new(true, 1.));
    for _ in 0..30 {
        rt.invalidate();
        rt.frame(1. / 60.);
    }
    assert!(!rt.state.media.music_art_pending.get());
    assert_eq!(rt.state.media.music_home_art_gate.builds.get(), 1);
}

#[test]
fn v6_music_art_decode_bucket_never_smaller_than_drawn_pixels() {
    use crate::image_cache::bucket_dim;
    for (w, h) in [(1920.0_f32, 1080.0_f32), (2560.0, 1440.0)] {
        for scale in [1.0_f32, 1.25, 1.5] {
            let mut s = stage_proof::base();
            s.chrome.top_bar_width = w;
            s.chrome.window_height = h;
            let f = Frame::of(&s, scale, Ground::Void);
            let (_, pick_w) = pick_columns(f);
            assert!(
                bucket_dim(pick_w * scale) >= pick_w * scale - 0.5,
                "pick cover bucket smaller than drawn at {w}x{h}@{scale}"
            );
            let (_, tile_w) = tile_columns(f);
            assert!(
                bucket_dim(tile_w * scale) >= tile_w * scale - 0.5,
                "shelf cover bucket smaller than drawn at {w}x{h}@{scale}"
            );
            let item_art = exo_kit::item_art_size(f.main_w(), f.vh);
            assert!(
                bucket_dim(item_art * scale) >= item_art * scale - 0.5,
                "album art bucket smaller than drawn at {w}x{h}@{scale}"
            );
            let imm_art = STAGE_ART * window_fit(w, h);
            assert!(
                bucket_dim(imm_art * scale) >= imm_art * scale - 0.5,
                "immersive art bucket smaller than drawn at {w}x{h}@{scale}"
            );
        }
    }
}
