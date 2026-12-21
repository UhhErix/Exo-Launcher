use super::*;

pub(crate) fn art_mark(image: &Image) -> u32 {
    u32::from_le_bytes(image.id()[..4].try_into().unwrap())
}

pub(crate) fn first_upload_frame(
    mut s: AppState,
    key: &str,
    dims: [(u32, u32); 2],
    install: impl Fn(&mut AppState, Image),
) {
    use exo_kit::proof::Proof;
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    // Rune warms every live device in the process. Count wakes with just this proof's GPU.
    if std::env::var_os("EXO_SINGLE_UPLOAD_PROOF").is_none() {
        let thread = std::thread::current();
        let test = thread.name().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--test-threads=1"])
            .env("EXO_SINGLE_UPLOAD_PROOF", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed; 0 failed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    s.remote_cache_dir = None;
    s.images.borrow_mut().clear();
    s.hold_proof_image_budget();
    s.chrome.top_bar_width = 1920.;
    s.chrome.window_height = 1080.;
    let mut proof = Proof::new();
    let mut rt = Proof::runtime(s, crate::shell::view, (1920., 1080.), 1.);
    rt.track_marks = true;
    proof.render(&mut rt, (1920, 1080));
    let drawn = |rt: &rune::Runtime<AppState>, key: &str, expected: &Image| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        let mut wanted = art_mark(expected);
        if key.starts_with("music-immerse-art-") {
            wanted = crate::music::track_art_mark(key, expected);
        }
        if key == "ambient-music-page" {
            wanted = !wanted;
        }
        rt.instances.iter().zip(rt.marks()).any(|(i, &mark)| {
            mark == wanted
                && i.params[1] == rune::render::KIND_IMAGE
                && (i.rect[0]..=i.rect[0] + i.rect[2]).contains(&x)
                && (i.rect[1]..=i.rect[1] + i.rect[3]).contains(&y)
        })
    };
    let mut previous = None;
    for (w, h) in dims {
        let (wake, wakes) = mpsc::channel();
        let cache = ImageCache::new(Arc::new(move || {
            let _ = wake.send(());
        }));
        let full = cache.rgba(w, h, [30, 190, 55, 255].repeat((w * h) as usize));
        let receive = || {
            wakes
                .recv_timeout(Duration::from_secs(10))
                .expect("image wake")
        };
        receive();
        assert!(full.is_ready() && !full.is_resident());
        rt.state.art_uploader = Some(true);
        rt.state.images.borrow_mut().forget_previews();
        install(&mut rt.state, full.clone());
        rt.invalidate();
        rt.frame(1. / 60.);
        if let Some(old) = &previous {
            assert!(drawn(&rt, key, old), "{key} lost its last drawable");
        } else {
            let preview = rt
                .state
                .images
                .borrow()
                .preview(&full, rt.state.image_cache.as_ref().unwrap())
                .unwrap_or_else(|| panic!("no ordinary preview for {key}"))
                .0;
            assert!(drawn(&rt, key, &preview), "{key} did not paint its preview");
        }

        receive();
        assert!(full.is_resident(), "{key} woke before adoption");
        rt.state.art_uploader = None;
        rt.invalidate();
        rt.frame(2. / 60.);
        assert!(
            drawn(&rt, key, &full),
            "{key} did not adopt on the wake frame"
        );
        assert!(wakes.try_recv().is_err(), "{key} scheduled a second redraw");
        previous = Some(full);
    }
}
