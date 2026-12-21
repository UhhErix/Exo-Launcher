use crate::captures_view::{
    TILE_GAP, badge_label, fit_inside, fit_whole, length_words, metrics, replay_length_phrase,
    replay_length_words, thumb_bucket_dim,
};
use crate::image_cache::CacheRoom;
use crate::shell;
use crate::state::{AppState, Room};
#[allow(unused_imports)]
use exo_kit::PixelsExt;
use exo_kit::proof::{Proof, out_dir, settle};
use exo_rpc::{
    ActionResult, CaptureItemDto, CaptureListReply, CaptureLiveState, CaptureSettingsDto,
    CaptureStatusReply,
};
use rune::{ImageCache, Runtime};

#[cfg(windows)]
mod clip_jobs;

const SIZES: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)];

type SceneBuilder = fn() -> AppState;
type CapturesScene = (&'static str, SceneBuilder);
const GAMES: [&str; 4] = ["Rocket League", "Hades II", "Deep Rock Galactic", ""];
const COVERS: [u32; 6] = [252_950, 1_145_350, 548_430, 275_850, 1_245_620, 292_030];

fn item(i: usize) -> CaptureItemDto {
    let shot = i % 3 == 2;
    CaptureItemDto {
        id: format!("{:016x}", 0x00c0_ffee_u64 + i as u64),
        kind: if shot { "screenshot" } else { "clip" }.into(),
        game: GAMES[i % GAMES.len()].into(),
        name: format!("Capture {i}"),
        duration_ms: (!shot).then_some(if i % 4 == 3 { 60_000.0 } else { 30_000.0 }),
        saved_at: if i < 6 {
            "2026-12-07T08:00:00.0000000Z"
        } else {
            "2026-12-06T18:00:00.0000000Z"
        }
        .into(),
        size_bytes: 48 << 20,
        thumb: Some(format!("{:016x}.jpg", 0x00c0_ffee_u64 + i as u64)),
        ..Default::default()
    }
}

fn filled_list(count: usize) -> CaptureListReply {
    let items: Vec<_> = (0..count).map(item).collect();
    let clips = items.iter().filter(|i| i.kind == "clip").count() as u32;
    CaptureListReply {
        ok: true,
        present: true,
        latest: items.first().cloned(),
        total: count as u32,
        clips,
        screenshots: count as u32 - clips,
        total_bytes: 3 << 30,
        thumbs_dir: Some("C:\\exo-proof\\thumbs".into()),
        items,
        ..Default::default()
    }
}

fn status(present: bool) -> CaptureStatusReply {
    CaptureStatusReply {
        ok: true,
        present,
        state: Some(CaptureLiveState {
            present,
            running: present,
            hotkeys: exo_rpc::CaptureHotkeys {
                save_replay: true,
                record: true,
                snip: true,
                print_screen: false,
            },
            ..Default::default()
        }),
        settings: Some(CaptureSettingsDto {
            replay_seconds: 30,
            replay_mode: "games".into(),
            save_replay_keys: "Ctrl+Alt+F10".into(),
            record_keys: "Ctrl+Alt+F9".into(),
            snip_keys: "Ctrl+Alt+F8".into(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn base(present: bool) -> AppState {
    let mut s = AppState::default();
    s.room = Room::Library;
    s.chrome.window_focused = true;
    s.media.capture_status = Some(status(present));
    s.media.captures_ui.open = true;
    s
}

fn filled() -> AppState {
    let mut s = base(true);
    s.media.captures_ui.list = Some(filled_list(12));
    s
}

fn empty() -> AppState {
    let mut s = base(true);
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        ..Default::default()
    });
    s
}

fn missing() -> AppState {
    let mut s = base(false);
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: false,
        ..Default::default()
    });
    s
}

fn runtime(state: AppState, size: (u32, u32)) -> Runtime<AppState> {
    let mut rt = Proof::runtime(state, shell::view, (size.0 as f32, size.1 as f32), 1.0);
    settle(&mut rt);
    settle(&mut rt);
    rt
}

fn reply_to_capture_visit(rt: &mut Runtime<AppState>, count: usize) {
    assert!(
        rt.state.media.captures_ui.visit_highlight_after.is_some(),
        "a displayed visit must precede the host reply"
    );
    rt.update(|s, _| s.set_test_host_unseen_count(count));
    settle(rt);
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("no element {key}"))
        .0
}

/// The zoomed layout snaps to the device grid, a few thousandths off the design's points.
fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 0.05)
}

fn frame(seed: usize) -> (u32, u32, Vec<u8>) {
    let cover = std::env::var_os("LOCALAPPDATA")
        .map(|root| {
            std::path::PathBuf::from(root)
                .join("ExoLauncher")
                .join("covers")
                .join(format!("{}_2x.jpg", COVERS[seed % COVERS.len()]))
        })
        .and_then(|path| image::open(path).ok());
    if let Some(art) = cover {
        let rgba = art.to_rgba8();
        return (rgba.width(), rgba.height(), rgba.into_raw());
    }
    let (w, h) = (1280_u32, 720_u32);
    let base = [[150, 66, 40], [38, 94, 128], [104, 40, 112], [40, 112, 72]][seed % 4];
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let ty = y as f32 / h as f32;
        for x in 0..w {
            let tx = x as f32 / w as f32;
            let glow = (1.0 - ((tx - 0.6).powi(2) + (ty - 0.35).powi(2)).sqrt() * 1.6).max(0.0);
            for c in base {
                rgba.push((c as f32 * (1.15 - ty) + glow * 120.0).min(255.0) as u8);
            }
            rgba.push(255);
        }
    }
    (w, h, rgba)
}

fn with_thumbs(s: &mut AppState) {
    let cache = ImageCache::new(std::sync::Arc::new(|| {}));
    let items = s
        .media
        .captures_ui
        .list
        .as_ref()
        .map(|l| l.items.clone())
        .unwrap_or_default();
    for (i, it) in items.iter().enumerate() {
        let (w, h, rgba) = frame(i);
        let image = cache.rgba(w, h, rgba);
        let _ = image.wait();
        s.images.borrow_mut().insert(
            format!("cap:{}", it.id),
            Some(image),
            CacheRoom::Global,
            w.max(h) as f32,
            1.0,
        );
    }
    s.image_cache = Some(cache);
}

#[test]
fn the_view_matches_the_design_at_1920() {
    let rt = runtime(filled(), (1920, 1080));
    assert_eq!(rt.viewport(), (1920.0, 1080.0));
    let view_w = rt.viewport().0;
    let m = metrics(view_w);
    let hero = rect(&rt, "captures-hero");
    let want = [m.side, crate::captures_view::PAGE_TOP, m.hero_w, m.hero_h];
    assert!(near(hero, want), "{hero:?} wants {want:?}");
    let side = rect(&rt, "captures-side");
    assert!(
        (side[0] - (m.side + m.hero_w + m.hero_gap)).abs() <= 1.0,
        "{side:?}"
    );
    assert!(
        (side[0] + side[2] - (m.side + m.hero_avail)).abs() <= 1.0,
        "{side:?}"
    );
    let play = rect(&rt, "captures-hero-play");
    assert!(
        (play[2] - 44.0).abs() <= 0.05 && (play[3] - 44.0).abs() <= 0.05,
        "{play:?}"
    );
    assert!((play[0] - (m.side + 24.0)).abs() <= 1.0, "{play:?}");
    assert!(
        ((play[1] + play[3]) - (hero[1] + hero[3] - 24.0)).abs() <= 1.0,
        "{play:?}"
    );
    let open = rect(&rt, "captures-open");
    assert!((open[3] - 44.0).abs() <= 0.05, "{open:?}");
    let rows = rect(&rt, "captures-rows");
    assert!(
        rows[1] >= open[1] + open[3] + 24.0 && rows[1] <= open[1] + open[3] + 40.0,
        "facts row must sit SPACE_32 below actions without vertical void: open={open:?} rows={rows:?}"
    );
    let tabs = rect(&rt, "captures-tabs");
    assert!(
        (tabs[1] - (hero[1] + hero[3] + 32.0)).abs() <= 1.0,
        "tabs must sit 32 px below preview card bottom: hero={hero:?} tabs={tabs:?}"
    );
    assert!((tabs[3] - 36.0).abs() <= 1.0, "{tabs:?}");
    let first = rect(&rt, &format!("cap-tile-{}", item(0).id));
    assert!((first[0] - m.side).abs() <= 0.05, "{first:?}");
    assert!(
        (first[2] - m.tile_w).abs() <= 1.0 && (first[3] - m.tile_h).abs() <= 1.0,
        "{first:?} wants {m:?}"
    );
    let sixth = rect(&rt, &format!("cap-tile-{}", item(5).id));
    assert!(
        (sixth[0] + sixth[2] - (view_w - 64.0)).abs() <= 4.0,
        "{sixth:?}"
    );
    assert_eq!(sixth[1], first[1]);
    let seventh = rect(&rt, &format!("cap-tile-{}", item(6).id));
    assert_eq!(seventh[0], first[0]);
    assert!(seventh[1] > first[1] + first[3] + TILE_GAP);
}

#[test]
fn the_view_fits_every_window_size() {
    for size in SIZES {
        let rt = runtime(filled(), size);
        let (w, _) = rt.viewport();
        let m = metrics(w);
        let hero = rect(&rt, "captures-hero");
        let side = rect(&rt, "captures-side");
        assert!(
            hero[0] >= m.side - 0.5 && hero[0] + hero[2] < side[0],
            "{size:?}"
        );
        assert!(side[0] + side[2] <= w - m.side + 1.0, "{size:?} {side:?}");
        assert!(side[2] >= 300.0, "{size:?} side column {side:?}");
        for key in ["captures-open", "captures-reveal", "captures-delete"] {
            let r = rect(&rt, key);
            assert!(
                r[0] >= side[0] - 0.5 && r[0] + r[2] <= w - m.side + 1.0,
                "{size:?} {key} {r:?}"
            );
        }
        let tabs = rect(&rt, "captures-tabs");
        assert!(tabs[1] >= hero[1] + hero[3], "{size:?}");
        let mut last: Option<[f32; 4]> = None;
        for i in 0..m.cols {
            let r = rect(&rt, &format!("cap-tile-{}", item(i).id));
            assert!(r[1] >= tabs[1] + tabs[3], "{size:?}");
            assert!((r[2] * 9.0 / 16.0 - r[3]).abs() <= 1.0, "{size:?} {r:?}");
            assert!(r[0] + r[2] <= w - m.side + 0.5, "{size:?} {r:?}");
            if let Some(prev) = last {
                assert!(
                    (r[0] - (prev[0] + prev[2] + TILE_GAP)).abs() <= 0.5,
                    "{size:?}"
                );
            }
            last = Some(r);
        }
    }
}

#[test]
fn empty_and_missing_say_so_at_every_size() {
    for size in SIZES {
        let rt = runtime(empty(), size);
        assert!(rt.presented("captures-empty").is_some(), "{size:?}");
        assert!(rt.presented("captures-hero").is_none());
        let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(words.iter().any(|t| t == "No captures yet"), "{words:?}");
        assert!(
            words
                .iter()
                .any(|t| t.contains("Ctrl+Alt+F10") || t.contains("Ctrl Alt F10")),
            "{words:?}"
        );
        let rt = runtime(missing(), size);
        assert!(rt.presented("captures-missing").is_some(), "{size:?}");
        let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(
            words.iter().any(|t| t == "Exo Capture is missing"),
            "{words:?}"
        );
    }
}

#[test]
fn the_rows_show_real_values() {
    let rt = runtime(filled(), (1920, 1080));
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    for want in [
        "Replay length",
        "30 sec",
        "Ctrl Alt F10",
        "3.0 GB",
        "Rocket League",
        "0:30",
    ] {
        assert!(words.iter().any(|t| t == want), "missing {want}: {words:?}");
    }
    assert!(
        !words.iter().any(|t| t == "Photo"),
        "screenshot tiles must omit Photo badge: {words:?}"
    );
    assert!(!words.iter().any(|t| t == "Favorites"));
}

#[test]
fn either_camera_click_opens_the_anchored_menu_with_open_captures_first() {
    for secondary in [false, true] {
        let mut s = filled();
        s.media.captures_ui.open = false;
        let mut rt = runtime(s, (1920, 1080));
        let camera = rect(&rt, "top-capture-btn");
        assert!(rt.a11y_json().contains("Open capture menu"));
        let watermark = rt.state.captures_last_seen_100ns();
        let unseen = rt.state.unseen_capture_count();
        let x = camera[0] + 5.0;
        let y = camera[1] + 5.0;
        if secondary {
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
        } else {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        }
        settle(&mut rt);
        assert!(!rt.state.media.captures_ui.open);
        assert_eq!(rt.state.captures_last_seen_100ns(), watermark);
        assert_eq!(rt.state.unseen_capture_count(), unseen);
        assert!(rt.presented("top-capture-badge").is_none());
        let first = rect(&rt, "ctx-cap-all");
        assert!(rt.a11y_json().contains("Open captures"));
        let menu = rect(&rt, "exo-ctx-menu");
        assert!((menu[0] + menu[2] - camera[0] - camera[2]).abs() <= 1.0);
        assert!(first[1] >= camera[1] + camera[3]);
        for key in [
            "ctx-cap-replay",
            "ctx-cap-record",
            "ctx-cap-snip",
            "ctx-cap-settings",
        ] {
            assert!(
                rect(&rt, key)[1] > first[1],
                "{key} must follow Open captures"
            );
        }
        click_element(&mut rt, "ctx-cap-all");
        assert!(rt.state.media.captures_ui.open);
    }
}

#[test]
fn opening_goes_to_the_view_and_escape_or_a_room_closes_it() {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.open_captures();
    assert!(s.media.captures_ui.open);
    assert_eq!(s.room, Room::Library);
    s.switch_room(Room::Music);
    assert!(!s.media.captures_ui.open);

    let mut rt = runtime(filled(), (1280, 800));
    let first_id = item(0).id;
    rt.update(move |s, _| s.capture_open(&first_id));
    assert!(rt.state.capture_viewer_open());
    rt.update(|s, tx| assert!(s.dismiss_top_layer_tx(tx)));
    assert!(rt.state.media.captures_ui.open && !rt.state.capture_viewer_open());
    rt.update(|s, tx| assert!(s.dismiss_top_layer_tx(tx)));
    assert!(!rt.state.media.captures_ui.open);
}

#[test]
fn delete_is_direct_without_more_menu_and_confirms_in_place() {
    let mut rt = runtime(filled(), (1920, 1080));
    assert!(rt.presented("captures-more").is_none());
    assert!(rt.presented("captures-delete").is_some());
    let first_id = item(0).id;
    let second_id = item(1).id;
    let (dx, dy) = rt.find("captures-delete").expect("Delete button");
    rt.pointer_down(dx, dy);
    rt.pointer_up(dx, dy);
    settle(&mut rt);
    assert!(
        rt.state
            .is_confirm_armed(&AppState::capture_delete_confirm_key(&first_id))
    );
    assert!(rt.presented(&format!("cap-tile-{first_id}")).is_some());

    advance_confirm_dwell(&mut rt);
    let (dx2, dy2) = rt.find("captures-delete").expect("Confirm delete button");
    rt.pointer_down(dx2, dy2);
    rt.pointer_up(dx2, dy2);
    settle(&mut rt);
    assert!(rt.presented(&format!("cap-tile-{first_id}")).is_none());
    assert_eq!(
        rt.state.media.captures_ui.selected_id.as_deref(),
        Some(second_id.as_str())
    );
    assert!(
        rt.presented("notice-stack").is_none(),
        "deleting a capture must not show a notification or undo toast"
    );
}

#[test]
fn a_reply_for_another_tab_is_dropped_and_a_failure_is_kept_apart() {
    let mut s = base(true);
    s.media.captures_ui.tab = "clips".into();
    s.media.captures_ui.loading = true;
    s.captures_loaded("all", Some(filled_list(3)));
    assert!(s.media.captures_ui.list.is_none() && s.media.captures_ui.loading);
    s.captures_loaded("clips", None);
    assert!(s.media.captures_ui.list_failed && !s.media.captures_ui.loading);
    s.captures_loaded("clips", Some(filled_list(3)));
    assert!(!s.media.captures_ui.list_failed);
    assert_eq!(
        s.media.captures_ui.list.as_ref().map(|l| l.items.len()),
        Some(3)
    );
}

#[cfg(windows)]
#[test]
fn answer_failed_delete_returns_to_its_tile_and_allows_retry() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == exo_rpc::METHOD_CAPTURE_DELETE).then(|| {
            Ok(serde_json::json!({
                "ok": false, "message": "File is locked."
            }))
        })
    });
    let mut rt = runtime(filled(), (1920, 1080));
    host.attach(&mut rt.state);
    let id = item(0).id;
    rt.try_click("captures-delete").unwrap();
    settle(&mut rt);
    advance_confirm_dwell(&mut rt);
    rt.try_click("captures-delete").unwrap();
    host.receive(&mut rt);
    crate::answer_tests::inspect(
        &mut rt,
        2.0,
        Some(("Couldn't delete", rune::LiveRegion::Assertive)),
    );
    assert!(rt.presented(&format!("cap-failed-{id}")).is_some());
    assert!(
        rt.presented(&format!("cap-failed-{}", item(1).id))
            .is_none()
    );
    rt.try_click(&format!("cap-tile-{id}")).unwrap();
    crate::answer_tests::inspect(&mut rt, 2.1, None);
    assert!(rt.state.capture_viewer_open());
    rt.update(|s, tx| s.close_capture_overlay(Some(tx)));
    crate::answer_tests::inspect(&mut rt, 2.2, None);
    assert!(rt.presented("captures-delete-warning").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("captures-delete")
                && e.help.as_deref() == Some("File is locked."))
    );
    crate::answer_tests::inspect(&mut rt, 6.2, None);
    assert!(rt.presented("captures-delete-warning").is_none());
    assert!(rt.presented(&format!("cap-failed-{id}")).is_some());
    rt.try_click("captures-delete").unwrap();
    crate::answer_tests::inspect(&mut rt, 6.3, None);
    assert!(
        rt.state
            .is_confirm_armed(&AppState::capture_delete_confirm_key(&id))
    );
}

#[test]
fn a_thumbnail_is_never_drawn_larger_than_its_pixels() {
    assert_eq!(fit_inside(345.0, 194.0, [1280.0, 720.0], 1.0), None);
    assert_eq!(
        fit_inside(345.0, 194.0, [200.0, 100.0], 1.0),
        Some([200.0, 100.0])
    );
    assert_eq!(
        fit_inside(1140.0, 520.0, [960.0, 540.0], 1.0),
        Some([924.0, 520.0])
    );
    assert_eq!(
        fit_inside(345.0, 194.0, [600.0, 338.0], 2.0),
        Some([300.0, 169.0])
    );
}

fn first_upload_capture(index: usize, key: &str) {
    let mut s = filled();
    s.install_waker(std::sync::Arc::new(|| {}));
    let m = metrics(1920.);
    let width = if index == 0 { m.hero_w } else { m.tile_w };
    let dim = crate::captures_view::thumb_bucket_dim(width);
    crate::state::first_upload_frame(s, key, [(448, 252), (896, 504)], |s, image| {
        s.images.borrow_mut().insert(
            format!("cap:{}@{dim:.0}@s0", item(index).id),
            Some(image),
            CacheRoom::Captures,
            dim,
            1.,
        );
    });
}

#[test]
fn first_upload_capture_hero() {
    first_upload_capture(0, "captures-hero-media");
}

#[test]
fn first_upload_capture_tile() {
    first_upload_capture(1, &format!("cap-tile-media-{}", item(1).id));
}

#[test]
fn large_preview_fits_whole_image_without_cropping() {
    assert_eq!(
        fit_whole(896.0, 504.0, [1200.0, 1800.0], 1.0),
        Some([336.0, 504.0])
    );
    assert_eq!(
        fit_whole(896.0, 504.0, [2560.0, 1080.0], 1.0),
        Some([896.0, 378.0])
    );
    assert_eq!(
        fit_whole(896.0, 504.0, [1920.0, 1080.0], 1.0),
        Some([896.0, 504.0])
    );
    let mut s = filled();
    let cache = ImageCache::new(std::sync::Arc::new(|| {}));
    let portrait = cache.rgba(1200, 1800, vec![120; 1200 * 1800 * 4]);
    let _ = portrait.wait();
    s.images.borrow_mut().insert(
        format!("cap:{}", item(0).id),
        Some(portrait),
        CacheRoom::Global,
        1800.0,
        1.0,
    );
    s.image_cache = Some(cache);
    let rt = runtime(s, (1920, 1080));
    let m = metrics(rt.viewport().0);
    let card = rect(&rt, "captures-hero");
    let media = rect(&rt, "captures-hero-media");
    let want = [m.side, crate::captures_view::PAGE_TOP, m.hero_w, m.hero_h];
    assert!(near(card, want), "{card:?} wants {want:?}");
    let want_w = (m.hero_h * (1200.0 / 1800.0)).floor();
    assert!((media[2] - want_w).abs() <= 1.0, "{media:?}");
    assert!((media[3] - m.hero_h).abs() <= 1.0, "{media:?}");
    assert!(media[0] > card[0] && media[0] + media[2] < card[0] + card[2]);
}

fn screenshot_preview_scene() -> (AppState, CaptureItemDto) {
    let mut s = base(true);
    let small_shot = CaptureItemDto {
        id: "shot-small".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "Small snip".into(),
        duration_ms: None,
        saved_at: "2026-12-07T08:00:00.0000000Z".into(),
        size_bytes: 64 * 1024,
        thumb: Some("shot-small.jpg".into()),
        ..Default::default()
    };
    let portrait_shot = CaptureItemDto {
        id: "shot-portrait".into(),
        kind: "screenshot".into(),
        game: "Rocket League".into(),
        name: "Tall shot".into(),
        duration_ms: None,
        saved_at: "2026-12-07T08:00:00.0000000Z".into(),
        size_bytes: 2 << 20,
        thumb: Some("shot-portrait.jpg".into()),
        ..Default::default()
    };
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        latest: Some(small_shot.clone()),
        items: vec![small_shot.clone(), portrait_shot.clone()],
        total: 2,
        clips: 0,
        screenshots: 2,
        total_bytes: (2 << 20) + (64 * 1024),
        thumbs_dir: Some("C:\\exo-proof\\thumbs".into()),
        ..Default::default()
    });
    let cache = ImageCache::new(std::sync::Arc::new(|| {}));
    let small_img = cache.rgba(320, 200, vec![120; 320 * 200 * 4]);
    let _ = small_img.wait();
    let portrait_img = cache.rgba(1200, 1800, vec![140; 1200 * 1800 * 4]);
    let _ = portrait_img.wait();
    s.images.borrow_mut().insert(
        format!("cap:{}", small_shot.id),
        Some(small_img),
        CacheRoom::Global,
        320.0,
        1.0,
    );
    s.images.borrow_mut().insert(
        format!("cap:{}", portrait_shot.id),
        Some(portrait_img),
        CacheRoom::Global,
        1800.0,
        1.0,
    );
    s.image_cache = Some(cache);
    (s, portrait_shot)
}

#[test]
fn screenshot_preview_omits_play_shows_photo_facts_sizes_card_and_letterboxes_tiles() {
    let (s, portrait_shot) = screenshot_preview_scene();
    let rt = runtime(s, (1920, 1080));
    let m = metrics(rt.viewport().0);
    assert!(
        rt.presented("captures-hero-play").is_none(),
        "screenshot must not show a play button"
    );
    let card = rect(&rt, "captures-hero");
    let media = rect(&rt, "captures-hero-media");
    assert!(
        near(
            card,
            [m.side, crate::captures_view::PAGE_TOP, m.hero_w, m.hero_h]
        ),
        "screenshot preview keeps the fixed 16:9 card size: {card:?}"
    );
    // One image pixel per device pixel: 320x200 over the window's scale and zoom.
    let natural = fit_whole(card[2], card[3], [320.0, 200.0], rt.env().scale).expect("fit");
    assert!(
        (media[2] - natural[0]).abs() <= 1.0 && (media[3] - natural[1]).abs() <= 1.0,
        "small screenshot is not upscaled: {media:?} wants {natural:?}"
    );
    assert!(
        ((media[0] + media[2] * 0.5) - (card[0] + card[2] * 0.5)).abs() <= 1.0
            && ((media[1] + media[3] * 0.5) - (card[1] + card[3] * 0.5)).abs() <= 1.0,
        "small screenshot is centered inside card: card={card:?} media={media:?}"
    );
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    for want in [
        "Size",
        "320 \u{00d7} 200",
        "File size",
        "64 KB",
        "Space used",
    ] {
        assert!(words.iter().any(|t| t == want), "missing {want}: {words:?}");
    }
    for bad in ["Replay length", "Clip key"] {
        assert!(
            !words.iter().any(|t| t == bad),
            "unexpected {bad}: {words:?}"
        );
    }
    let tile = rect(&rt, &format!("cap-tile-{}", portrait_shot.id));
    let tile_media = rect(&rt, &format!("cap-tile-media-{}", portrait_shot.id));
    assert!(
        tile_media[2] < tile[2] - 10.0 && (tile_media[3] - tile[3]).abs() <= 1.0,
        "portrait tile should letterbox whole image: tile={tile:?} media={tile_media:?}"
    );
    assert!(
        (tile_media[2] / tile_media[3] - (1200.0 / 1800.0)).abs() < 0.03,
        "tile media aspect distorted: {tile_media:?}"
    );
}

#[test]
fn mixed_aspect_tiles_share_one_16_9_card_with_centered_media_and_corner_badge() {
    let mut s = base(true);
    let specs: [(&str, u32, u32); 3] = [
        ("mix-land", 1920, 1080),
        ("mix-port", 600, 1000),
        ("mix-tiny", 205, 124),
    ];
    let items: Vec<CaptureItemDto> = specs
        .iter()
        .enumerate()
        .map(|(i, (id, _, _))| CaptureItemDto {
            id: (*id).into(),
            kind: if i == 0 { "clip" } else { "screenshot" }.into(),
            game: "Rocket League".into(),
            name: (*id).into(),
            duration_ms: (i == 0).then_some(30_000.0),
            saved_at: "2026-12-07T08:00:00.0000000Z".into(),
            size_bytes: 128 * 1024,
            thumb: Some(format!("{id}.png")),
            ..Default::default()
        })
        .collect();
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        latest: items.first().cloned(),
        items,
        total: 3,
        clips: 1,
        screenshots: 2,
        total_bytes: 384 * 1024,
        thumbs_dir: Some("C:\\exo-proof\\thumbs".into()),
        ..Default::default()
    });
    let cache = ImageCache::new(std::sync::Arc::new(|| {}));
    for (id, w, h) in specs {
        let img = cache.rgba(w, h, vec![120; (w * h * 4) as usize]);
        let _ = img.wait();
        s.images.borrow_mut().insert(
            format!("cap:{id}"),
            Some(img),
            CacheRoom::Global,
            w.max(h) as f32,
            1.0,
        );
    }
    s.image_cache = Some(cache);

    let mut rt = runtime(s, (2560, 1440));
    let m = metrics(rt.viewport().0);
    let k = rt.env().scale;
    for (i, (id, pw, ph)) in specs.into_iter().enumerate() {
        let tile = rect(&rt, &format!("cap-tile-{id}"));
        let media = rect(&rt, &format!("cap-tile-media-{id}"));
        assert!(
            (tile[2] - m.tile_w).abs() <= 0.5 && (tile[3] - m.tile_h).abs() <= 0.5,
            "{id}: tile must be uniform 16:9 card {m:?}, got {tile:?}"
        );
        let want = fit_whole(m.tile_w, m.tile_h, [pw as f32, ph as f32], k).expect("fit");
        assert!(
            (media[2] - want[0]).abs() <= 1.0 && (media[3] - want[1]).abs() <= 1.0,
            "{id}: media must fit whole without upscale: got {media:?} want {want:?}"
        );
        assert!(
            ((media[0] + media[2] * 0.5) - (tile[0] + tile[2] * 0.5)).abs() <= 1.0
                && ((media[1] + media[3] * 0.5) - (tile[1] + tile[3] * 0.5)).abs() <= 1.0,
            "{id}: media must center in tile: tile={tile:?} media={media:?}"
        );
        if i == 0 {
            let bdg = rect(&rt, &format!("cap-tile-badge-{id}"));
            assert!(
                ((tile[0] + tile[2]) - (bdg[0] + bdg[2]) - 8.0).abs() <= 1.0
                    && ((tile[1] + tile[3]) - (bdg[1] + bdg[3]) - 8.0).abs() <= 1.0,
                "{id}: clip badge must sit at bottom-right inside card: tile={tile:?} badge={bdg:?}"
            );
        } else {
            assert!(
                rt.presented(&format!("cap-tile-badge-{id}")).is_none(),
                "{id}: screenshot tile must omit corner badge"
            );
        }
    }
    let mut proof = Proof::new();
    let px = proof.render(&mut rt, (2560, 1440));
    let unselected = exo_kit::proof::to_device(&rt, rect(&rt, "cap-tile-mix-tiny"));
    let ex = unselected[0].round() as usize;
    let ey = (unselected[1] + unselected[3] * 0.5).round() as usize;
    let edge_peak = (ex..=(ex + 2))
        .map(|x| {
            let i = (ey * 2560 + x) * 4;
            px[i].max(px[i + 1]).max(px[i + 2])
        })
        .max()
        .unwrap_or(0);
    assert!(
        edge_peak >= 12,
        "unselected dark tile must show a hairline edge on black, got peak={edge_peak}"
    );
}

#[test]
fn small_screenshot_preview_centers_unscaled_inside_gutter_card_with_hairline() {
    for scale in [1.0_f32, 1.25, 1.5] {
        let mut s = base(true);
        let tiny = CaptureItemDto {
            id: "shot-tiny".into(),
            kind: "screenshot".into(),
            game: String::new(),
            name: "Tiny snip".into(),
            duration_ms: None,
            saved_at: "2026-12-07T08:00:00.0000000Z".into(),
            size_bytes: 2048,
            thumb: Some("shot-tiny.png".into()),
            ..Default::default()
        };
        s.media.captures_ui.list = Some(CaptureListReply {
            ok: true,
            present: true,
            latest: Some(tiny.clone()),
            items: vec![tiny.clone()],
            total: 1,
            clips: 0,
            screenshots: 1,
            total_bytes: 2048,
            thumbs_dir: Some("C:\\exo-proof\\thumbs".into()),
            ..Default::default()
        });
        let cache = ImageCache::new(std::sync::Arc::new(|| {}));
        let mut rgba = vec![0u8; 205 * 124 * 4];
        for y in 0..124usize {
            for x in 0..205usize {
                let idx = (y * 205 + x) * 4;
                rgba[idx + 3] = 255;
                if x < 120 && y < 96 {
                    rgba[idx] = 24;
                    rgba[idx + 1] = 24;
                    rgba[idx + 2] = 24;
                }
            }
        }
        let img = cache.rgba(205, 124, rgba);
        let _ = img.wait();
        s.images.borrow_mut().insert(
            format!("cap:{}", tiny.id),
            Some(img),
            CacheRoom::Global,
            205.0,
            scale,
        );
        s.image_cache = Some(cache);

        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), scale);
        settle(&mut rt);
        settle(&mut rt);
        let card = rect(&rt, "captures-hero");
        let media = rect(&rt, "captures-hero-media");
        let k = rt.env().scale;
        let expected = fit_whole(card[2], card[3], [205.0, 124.0], k).expect("fitted");
        let m = metrics(rt.viewport().0);
        assert!(
            (card[0] - 64.0).abs() <= 0.5,
            "preview card must start at the 64 px gutter at scale {scale}: {card:?}"
        );
        assert!(
            (card[2] - m.hero_w).abs() <= 0.5 && (card[3] - m.hero_h).abs() <= 0.5,
            "tiny screenshot must keep fixed 16:9 card size {m:?} at scale {scale}: {card:?}"
        );
        assert!(
            (media[2] - expected[0]).abs() <= 1.0 && (media[3] - expected[1]).abs() <= 1.0,
            "tiny screenshot must not upscale at scale {scale}: media={media:?} expected={expected:?}"
        );
        assert!(
            ((media[0] + media[2] * 0.5) - (card[0] + card[2] * 0.5)).abs() <= 1.0
                && ((media[1] + media[3] * 0.5) - (card[1] + card[3] * 0.5)).abs() <= 1.0,
            "tiny screenshot must stay centered in card at scale {scale}: card={card:?} media={media:?}"
        );
        if (scale - 1.0).abs() < 0.01 {
            let mut proof = Proof::new();
            let px = proof.render(&mut rt, (1920, 1080));
            let pad_x = ((card[0] + 16.0) * k).round() as usize;
            let pad_y = ((card[1] + 16.0) * k).round() as usize;
            let pi = (pad_y * 1920 + pad_x) * 4;
            assert!(
                px[pi] <= 2 && px[pi + 1] <= 2 && px[pi + 2] <= 2,
                "matting around small screenshot must be pure black, got ({},{},{})",
                px[pi],
                px[pi + 1],
                px[pi + 2]
            );
            let edge_x = (card[0] * k).round() as usize;
            let edge_y = ((card[1] + card[3] * 0.5) * k).round() as usize;
            let edge_peak = (edge_x..=(edge_x + 2))
                .map(|x| {
                    let i = (edge_y * 1920 + x) * 4;
                    px[i].max(px[i + 1]).max(px[i + 2])
                })
                .max()
                .unwrap_or(0);
            assert!(
                edge_peak >= 12,
                "preview card left edge must show a hairline on black, got peak={edge_peak}"
            );
        }
    }
}

#[test]
fn clicking_a_tile_selects_it_into_preview_with_white_ring_and_pure_black_matting() {
    let mut s = filled();
    with_thumbs(&mut s);
    let mut rt = runtime(s, (1920, 1080));

    let first_id = item(0).id;
    let second_id = item(1).id;
    let title_words = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("captures-title"))
            .and_then(|e| e.text)
    };
    assert_eq!(title_words(&rt).as_deref(), Some("Rocket League"));

    let (tx, ty) = rt
        .find(&format!("cap-tile-{second_id}"))
        .expect("second tile");
    rt.pointer_down(tx, ty);
    rt.pointer_up(tx, ty);
    settle(&mut rt);
    assert!(
        rt.state.capture_viewer_open(),
        "clicking a tile must open the in-app viewer"
    );
    rt.update(|s, tx| s.close_capture_overlay(Some(tx)));
    settle(&mut rt);
    assert_eq!(
        rt.state.media.captures_ui.selected_id.as_deref(),
        Some(second_id.as_str())
    );
    assert_eq!(title_words(&rt).as_deref(), Some("Hades II"));
    assert_ne!(first_id, second_id);

    let mut proof = Proof::new();
    let pixels = proof.render(&mut rt, (1920, 1080));
    let k = rt.env().scale;
    let tile_rect = rect(&rt, &format!("cap-tile-{second_id}"));
    let rx = ((tile_rect[0] + tile_rect[2] * 0.5) * k).round() as usize;
    let ry_in = ((tile_rect[1] + 1.0) * k).round() as usize;
    let ring_px = &pixels[(ry_in * 1920 + rx) * 4..][..4];
    assert!(
        ring_px[0] >= 220 && ring_px[1] >= 220 && ring_px[2] >= 220,
        "selected tile must show inset white 2px selection ring inside bounds, got {ring_px:?}"
    );
    let ry_out = ((tile_rect[1] - 4.0) * k).round() as usize;
    let outer_px = &pixels[(ry_out * 1920 + rx) * 4..][..4];
    assert!(
        outer_px[0] <= 2 && outer_px[1] <= 2 && outer_px[2] <= 2,
        "selection ring must stay inside tile bounds and not protrude into gutter, got {outer_px:?}"
    );
    let tile_media = rect(&rt, &format!("cap-tile-media-{second_id}"));
    if tile_media[0] > tile_rect[0] + 6.0 {
        let bx = ((tile_rect[0] + 4.0) * k).round() as usize;
        let by = ((tile_rect[1] + tile_rect[3] * 0.5) * k).round() as usize;
        let bar_px = &pixels[(by * 1920 + bx) * 4..][..4];
        assert!(
            bar_px[0] <= 2 && bar_px[1] <= 2 && bar_px[2] <= 2,
            "tile pillarbox bar must be pure black, got {bar_px:?}"
        );
    }
}

#[test]
fn words_for_lengths_and_badges() {
    assert_eq!(length_words(30_000.0), "30 sec");
    assert_eq!(length_words(120_000.0), "2 min");
    assert_eq!(length_words(95_000.0), "1 min 35 sec");
    assert_eq!(badge_label(&item(0)).as_deref(), Some("0:30"));
    assert_eq!(badge_label(&item(2)), None);
    let mut s = base(true);
    assert_eq!(replay_length_words(&s), "30 sec");
    if let Some(c) = s
        .media
        .capture_status
        .as_mut()
        .and_then(|st| st.settings.as_mut())
    {
        c.replay_seconds = 120;
    }
    assert_eq!(replay_length_words(&s), "2 min");
    if let Some(c) = s
        .media
        .capture_status
        .as_mut()
        .and_then(|st| st.settings.as_mut())
    {
        c.replay_mode = "off".into();
    }
    assert_eq!(replay_length_words(&s), "Off");
    // In a sentence: "save the last minute", never "the last 1 min".
    assert_eq!(replay_length_phrase(60), "minute");
    assert_eq!(replay_length_phrase(30), "30 seconds");
    assert_eq!(replay_length_phrase(120), "2 minutes");
    assert_eq!(replay_length_phrase(90), "90 seconds");
}

#[test]
fn the_grid_drops_columns_before_tiles_get_small() {
    assert_eq!(metrics(1920.0).cols, 6);
    assert_eq!(metrics(2560.0).cols, 6);
    assert_eq!(metrics(1280.0).cols, 5);
    assert_eq!(metrics(1280.0).side, 64.0);
    assert_eq!(metrics(1024.0).cols, 4);
    assert_eq!(metrics(800.0).cols, 3);
    assert!(metrics(800.0).tile_w >= 200.0);
    assert!(metrics(2560.0).hero_w <= 1040.0);
}

#[test]
fn capture_folder_names_match_titles_without_punctuation() {
    assert!(crate::captures_view::capture_matches_game(
        "Call of Duty\u{ae}  Modern Warfare\u{ae} 4",
        "Call of Duty\u{ae}: Modern Warfare\u{ae} 4"
    ));
    assert!(crate::captures_view::capture_matches_game(
        "elden ring",
        "Elden Ring"
    ));
    assert!(!crate::captures_view::capture_matches_game(
        "",
        "Elden Ring"
    ));
    assert!(!crate::captures_view::capture_matches_game(
        "Desktop",
        "Elden Ring"
    ));
    assert!(!crate::captures_view::capture_matches_game(
        "Elden Ring II",
        "Elden Ring"
    ));
}

#[test]
fn empty_filtered_tab_hides_mismatched_hero_and_game_filter_scopes_captures() {
    let mut s = base(true);
    let shot = CaptureItemDto {
        id: "only-shot".into(),
        kind: "screenshot".into(),
        game: "Rocket League".into(),
        name: "RL Shot".into(),
        duration_ms: None,
        saved_at: "2026-12-07T08:00:00.0000000Z".into(),
        size_bytes: 512 * 1024,
        thumb: Some("only-shot.jpg".into()),
        ..Default::default()
    };
    let other = CaptureItemDto {
        id: "other-clip".into(),
        kind: "clip".into(),
        game: "Hades II".into(),
        name: "Hades Clip".into(),
        duration_ms: Some(30_000.0),
        saved_at: "2026-12-07T07:00:00.0000000Z".into(),
        size_bytes: 20 << 20,
        thumb: Some("other-clip.jpg".into()),
        ..Default::default()
    };
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        latest: Some(shot.clone()),
        items: vec![shot.clone()],
        total: 1,
        clips: 0,
        screenshots: 1,
        total_bytes: 512 * 1024,
        thumbs_dir: Some("C:\\exo-proof\\thumbs".into()),
        ..Default::default()
    });
    s.media.captures_ui.tab = "clips".into();
    let rt = runtime(s, (1920, 1080));
    assert!(
        rt.presented("captures-hero").is_none(),
        "empty Clips tab must not display a screenshot hero"
    );
    assert!(rt.presented("captures-tab-empty").is_some());

    let mut gs = base(true);
    gs.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        latest: Some(shot.clone()),
        items: vec![shot.clone(), other.clone()],
        total: 2,
        clips: 1,
        screenshots: 1,
        total_bytes: 21 << 20,
        thumbs_dir: Some("C:\\exo-proof\\thumbs".into()),
        ..Default::default()
    });
    gs.open_captures_for_game("Hades II");
    let mut grt = runtime(gs, (1920, 1080));
    assert!(grt.presented("captures-game-filter").is_some());
    assert!(grt.presented("cap-tile-other-clip").is_some());
    assert!(grt.presented("cap-tile-only-shot").is_none());
    let (cx, cy) = grt
        .find("captures-clear-game-filter")
        .expect("clear filter button");
    grt.pointer_down(cx, cy);
    grt.pointer_up(cx, cy);
    settle(&mut grt);
    assert!(grt.state.media.captures_ui.game_filter.is_none());
    assert!(grt.presented("cap-tile-only-shot").is_some());
}

fn write_real_capture_image(
    path: &std::path::Path,
    w: u32,
    h: u32,
    seed: usize,
    bright_corner: bool,
) {
    let cover = std::env::var_os("LOCALAPPDATA")
        .map(|root| {
            std::path::PathBuf::from(root)
                .join("ExoLauncher")
                .join("covers")
                .join(format!("{}_2x.jpg", COVERS[seed % COVERS.len()]))
        })
        .and_then(|p| image::open(p).ok())
        .map(|im| {
            im.resize_exact(w, h, image::imageops::FilterType::Triangle)
                .to_rgb8()
        });
    let mut img = cover.unwrap_or_else(|| {
        let mut fallback = image::RgbImage::new(w, h);
        for y in 0..h {
            let ty = y as f32 / h.max(1) as f32;
            for x in 0..w {
                let tx = x as f32 / w.max(1) as f32;
                let cell = ((x / 48) + (y / 48)) % 2 == 0;
                let base_r = (36.0 + tx * 110.0 + if cell { 18.0 } else { 0.0 }) as u8;
                let base_g = (44.0 + (1.0 - ty) * 90.0 + if cell { 14.0 } else { 0.0 }) as u8;
                let base_b = (72.0 + ty * 120.0) as u8;
                fallback.put_pixel(x, y, image::Rgb([base_r, base_g, base_b]));
            }
        }
        fallback
    });
    let band = (w.min(h) / 14).clamp(6, 36);
    for y in 0..h {
        let ty = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let tx = x as f32 / w.max(1) as f32;
            if y < band {
                img.put_pixel(x, y, image::Rgb([24, 220, 110]));
            } else if y >= h - band {
                img.put_pixel(x, y, image::Rgb([230, 48, 210]));
            } else if x < band {
                img.put_pixel(x, y, image::Rgb([40, 210, 240]));
            } else if x >= w - band {
                img.put_pixel(x, y, image::Rgb([245, 190, 35]));
            } else if bright_corner && tx > 0.62 && ty > 0.62 {
                img.put_pixel(x, y, image::Rgb([242, 244, 248]));
            }
        }
    }
    img.save(path).expect("save real capture fixture image");
}

fn real_decoded_three_scene(dir: &std::path::Path, selected: Option<&str>) -> AppState {
    std::fs::create_dir_all(dir).expect("create real capture fixture dir");
    let specs: [(&str, &str, u32, u32, u64, bool); 3] = [
        ("real-205", "real-205.png", 205, 124, 2 * 1024, false),
        ("real-1249", "real-1249.jpg", 1249, 1188, 2 << 20, false),
        if selected == Some("real-1170") {
            ("real-1170", "real-1170.jpg", 1170, 650, 1_400_000, true)
        } else {
            ("real-1047", "real-1047.jpg", 1047, 756, 792 * 1024, true)
        },
    ];
    let mut items = Vec::with_capacity(3);
    for (i, (id, file, w, h, bytes, bright_corner)) in specs.into_iter().enumerate() {
        let p = dir.join(file);
        if !p.is_file() {
            write_real_capture_image(&p, w, h, i, bright_corner);
        }
        items.push(CaptureItemDto {
            id: id.into(),
            kind: "screenshot".into(),
            game: String::new(),
            name: format!("Screenshot {i}"),
            duration_ms: None,
            saved_at: "2026-12-06T18:00:00.0000000Z".into(),
            size_bytes: bytes,
            thumb: Some(file.into()),
            ..Default::default()
        });
    }
    let mut s = base(true);
    s.media.captures_ui.selected_id = selected.map(str::to_string);
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        latest: items.first().cloned(),
        items,
        total: 3,
        clips: 0,
        screenshots: 3,
        total_bytes: 2 << 20,
        thumbs_dir: Some(dir.to_string_lossy().into_owned()),
        ..Default::default()
    });
    s.image_cache = Some(ImageCache::new(std::sync::Arc::new(|| {})));
    s
}

fn settle_decoded_images(rt: &mut Runtime<AppState>) {
    for _ in 0..600 {
        settle(rt);
        let (settled, waiting) = rt.state.images.borrow_mut().settle_pending();
        if !waiting {
            if settled {
                settle(rt);
                settle(rt);
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timed out waiting for real capture files to decode");
}

#[test]
fn capture_proof_rejects_preview_and_previous_full_hero() {
    let mut s = filled();
    s.install_waker(std::sync::Arc::new(|| {}));
    s.art_uploader = Some(false);
    let cache = s.image_cache.as_ref().unwrap();
    let full = cache.rgba(512, 288, vec![190; 512 * 288 * 4]);
    let other = cache.rgba(512, 288, vec![140; 512 * 288 * 4]);
    let preview = cache.rgba(32, 18, vec![190; 32 * 18 * 4]);
    let mut rt = Proof::runtime(s, shell::view, (1920., 1080.), 1.);
    rt.track_marks = true;
    let dim = thumb_bucket_dim(metrics(1920.).hero_w);
    for image in [&preview, &other, &full] {
        image.wait().unwrap();
        rt.state.images.borrow_mut().insert(
            format!("cap:{}@{dim:.0}@s0", item(0).id),
            Some(image.clone()),
            CacheRoom::Captures,
            dim,
            1.,
        );
        rt.invalidate();
        settle(&mut rt);
        assert_eq!(
            drawn_media(&rt, "captures-hero-media", &full),
            image.id() == full.id()
        );
    }
}

fn drawn_media(rt: &Runtime<AppState>, key: &str, full: &rune::Image) -> bool {
    let Some((media, _)) = rt.presented(key) else {
        return false;
    };
    let rect = exo_kit::proof::to_device(rt, media);
    rt.instances.iter().zip(rt.marks()).any(|(i, &mark)| {
        mark == crate::state::art_mark(full)
            && i.params[1] == rune::render::KIND_IMAGE
            && i.rect[0] < rect[0] + rect[2]
            && rect[0] < i.rect[0] + i.rect[2]
            && i.rect[1] < rect[1] + rect[3]
            && rect[1] < i.rect[1] + i.rect[3]
    })
}

fn settle_drawn_media(
    rt: &mut Runtime<AppState>,
    proof: &mut Proof,
    size: (u32, u32),
    key: &str,
    id: &str,
) {
    for _ in 0..600 {
        settle_decoded_images(rt);
        let s = &rt.state;
        let item = s
            .media
            .captures_ui
            .list
            .as_ref()
            .unwrap()
            .items
            .iter()
            .find(|i| i.id == id)
            .unwrap();
        let width = metrics(s.media.captures_ui.view_width).hero_w;
        if let Some(full) = crate::captures_view::thumb_image(s, item, width, rt.env().scale)
            && full.is_ready()
            && full.error().is_none()
            && drawn_media(rt, key, &full)
        {
            proof.render(rt, size);
            return;
        }
        settle(rt);
        proof.render(rt, size);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timed out waiting for {key} to draw {id}");
}

#[test]
fn real_decoded_captures_fit_contain_centered_without_clipping_in_tiles_and_hero() {
    let dir = std::env::temp_dir().join(format!("exo-captures-real-fit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let specs: [(&str, u32, u32); 3] = [
        ("real-205", 205, 124),
        ("real-1249", 1249, 1188),
        ("real-1047", 1047, 756),
    ];

    for (w, h) in [(1920u32, 1080u32), (2560u32, 1440u32)] {
        let mut rt = Proof::runtime(
            real_decoded_three_scene(&dir, None),
            shell::view,
            (w as f32, h as f32),
            1.0,
        );
        rt.track_marks = true;
        settle_decoded_images(&mut rt);

        let m = metrics(rt.viewport().0);
        let k = rt.env().scale;
        let mut proof = Proof::new();
        let px_initial = proof.render(&mut rt, (w, h));
        let has_color = |buf: &[u8], r: [f32; 4], pred: fn(u8, u8, u8) -> bool| -> bool {
            let x0 = (r[0].floor().max(0.0) as u32).min(w.saturating_sub(1));
            let y0 = (r[1].floor().max(0.0) as u32).min(h.saturating_sub(1));
            let x1 = ((r[0] + r[2]).ceil().max(0.0) as u32).min(w);
            let y1 = ((r[1] + r[3]).ceil().max(0.0) as u32).min(h);
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = ((yy * w + xx) * 4) as usize;
                    if pred(buf[i], buf[i + 1], buf[i + 2]) {
                        return true;
                    }
                }
            }
            false
        };
        let is_top = |r: u8, g: u8, b: u8| g > 150 && r < 90 && b < 160;
        let is_bot = |r: u8, g: u8, b: u8| r > 150 && b > 140 && g < 100;
        let is_left = |r: u8, g: u8, b: u8| g > 140 && b > 170 && r < 100;
        let is_right = |r: u8, g: u8, b: u8| r > 170 && g > 130 && b < 90;

        for (id, pw, ph) in specs {
            let tile = rect(&rt, &format!("cap-tile-{id}"));
            let media = rect(&rt, &format!("cap-tile-media-{id}"));
            let want = fit_whole(m.tile_w, m.tile_h, [pw as f32, ph as f32], k).expect("fit");
            assert!(
                (media[2] - want[0]).abs() <= 1.0 && (media[3] - want[1]).abs() <= 1.0,
                "{w}x{h} tile {id}: got {media:?}, want {want:?}"
            );
            assert!(
                ((media[0] + media[2] * 0.5) - (tile[0] + tile[2] * 0.5)).abs() <= 1.0
                    && ((media[1] + media[3] * 0.5) - (tile[1] + tile[3] * 0.5)).abs() <= 1.0,
                "{w}x{h} tile {id} not centered: tile={tile:?} media={media:?}"
            );
            assert!(
                media[0] >= tile[0] - 0.5
                    && media[1] >= tile[1] - 0.5
                    && media[0] + media[2] <= tile[0] + tile[2] + 0.5
                    && media[1] + media[3] <= tile[1] + tile[3] + 0.5,
                "{w}x{h} tile {id} overflows card: tile={tile:?} media={media:?}"
            );
            assert!(
                rt.presented(&format!("cap-tile-badge-{id}")).is_none(),
                "{w}x{h} screenshot tile {id} must omit badge"
            );
            let drawn = exo_kit::proof::to_device(&rt, media);
            assert!(
                has_color(&px_initial, drawn, is_top)
                    && has_color(&px_initial, drawn, is_bot)
                    && has_color(&px_initial, drawn, is_left)
                    && has_color(&px_initial, drawn, is_right),
                "{w}x{h} tile {id} clipped one of its four edges"
            );
        }

        let initial_card = rect(&rt, "captures-hero");
        let initial_rows = rect(&rt, "captures-rows");
        let initial_tabs = rect(&rt, "captures-tabs");
        assert!(
            (initial_card[2] - m.hero_w).abs() <= 0.5 && (initial_card[3] - m.hero_h).abs() <= 0.5,
            "{w}x{h} hero must be fixed 16:9 {m:?}, got {initial_card:?}"
        );

        for (id, pw, ph) in specs {
            let (tx, ty) = rt
                .find(&format!("cap-tile-{id}"))
                .expect("tile click point");
            rt.pointer_down(tx, ty);
            rt.pointer_up(tx, ty);
            settle_decoded_images(&mut rt);
            assert!(rt.state.capture_viewer_open());
            rt.update(|s, tx| s.close_capture_overlay(Some(tx)));
            settle_drawn_media(&mut rt, &mut proof, (w, h), "captures-hero-media", id);

            let card = rect(&rt, "captures-hero");
            let rows = rect(&rt, "captures-rows");
            let tabs = rect(&rt, "captures-tabs");
            let media = rect(&rt, "captures-hero-media");
            assert!(
                near(card, initial_card),
                "{w}x{h} preview card moved or resized on {id}: got {card:?}, expected {initial_card:?}"
            );
            assert!(
                (rows[1] - initial_rows[1]).abs() <= 0.5
                    && (tabs[1] - initial_tabs[1]).abs() <= 0.5,
                "{w}x{h} content below preview shifted on {id}: rows={rows:?} tabs={tabs:?} initial=({initial_rows:?}, {initial_tabs:?})"
            );
            let want = fit_whole(card[2], card[3], [pw as f32, ph as f32], k).expect("fit");
            assert!(
                (media[2] - want[0]).abs() <= 1.0 && (media[3] - want[1]).abs() <= 1.0,
                "{w}x{h} hero {id}: got {media:?}, want {want:?} (card={card:?})"
            );
            assert!(
                ((media[0] + media[2] * 0.5) - (card[0] + card[2] * 0.5)).abs() <= 1.0
                    && ((media[1] + media[3] * 0.5) - (card[1] + card[3] * 0.5)).abs() <= 1.0,
                "{w}x{h} hero {id} not centered: card={card:?} media={media:?}"
            );
            let px = proof.render(&mut rt, (w, h));
            let drawn = exo_kit::proof::to_device(&rt, media);
            assert!(
                has_color(&px, drawn, is_top)
                    && has_color(&px, drawn, is_bot)
                    && has_color(&px, drawn, is_left)
                    && has_color(&px, drawn, is_right),
                "{w}x{h} hero {id} clipped one of its four edges"
            );
            let hero_bucket = thumb_bucket_dim(m.hero_w.max(m.hero_h)) as u32;
            let scale_bucket = crate::image_cache::scale_bucket(k);
            let hero_cached = rt
                .state
                .images
                .borrow_mut()
                .get(
                    &format!("cap:{id}@{hero_bucket}@s{scale_bucket}"),
                    rt.state.image_cache.as_ref(),
                )
                .flatten()
                .and_then(|im| im.size())
                .expect("hero must decode in its own hero bucket, not tile-capped size");
            assert!(
                hero_cached[0] >= drawn[2].floor() as u32
                    && hero_cached[1] >= drawn[3].floor() as u32,
                "{w}x{h} hero {id} decoded {hero_cached:?} smaller than drawn {media:?}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn preview_and_every_tile_have_fixed_16_9_bounds_and_visible_edge() {
    let dir = std::env::temp_dir().join(format!("exo-captures-card-edge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ids = ["real-205", "real-1249", "real-1047"];
    let peak_in_strip = |buf: &[u8], w: u32, x0: u32, y0: u32, x1: u32, y1: u32| -> u8 {
        let mut peak = 0u8;
        for yy in y0..y1 {
            for xx in x0..x1 {
                let i = ((yy * w + xx) * 4) as usize;
                peak = peak.max(buf[i]).max(buf[i + 1]).max(buf[i + 2]);
            }
        }
        peak
    };

    for (w, h) in [(1920u32, 1080u32), (2560u32, 1440u32)] {
        let mut proof = Proof::new();
        for selected in ids {
            let mut rt = Proof::runtime(
                real_decoded_three_scene(&dir, Some(selected)),
                shell::view,
                (w as f32, h as f32),
                1.0,
            );
            settle_decoded_images(&mut rt);
            let px = proof.render(&mut rt, (w, h));
            // Layout is in view points; the pixels are the window's, at the zoom.
            let view_w = rt.viewport().0;
            let m = metrics(view_w);
            let k = rt.env().scale;
            let at = |v: f32| (v * k).round() as u32;

            let want_x = ((view_w - m.avail) * 0.5).max(m.side);
            let hero = rect(&rt, "captures-hero");
            assert!(
                (hero[0] - want_x).abs() <= 1.0
                    && (hero[2] - m.hero_w).abs() <= 0.5
                    && (hero[3] - m.hero_h).abs() <= 0.5
                    && (hero[2] * 9.0 / 16.0 - hero[3]).abs() <= 1.0,
                "{w}x{h} ({selected}) hero must keep fixed 16:9 bounds at column start {want_x}: {hero:?}"
            );
            let tabs = rect(&rt, "captures-tabs");
            assert!(
                (tabs[1] - (hero[1] + hero[3] + 32.0)).abs() <= 1.0,
                "{w}x{h} ({selected}) tabs must sit 32 px below hero bottom: hero={hero:?} tabs={tabs:?}"
            );
            let rows = rect(&rt, "captures-rows");
            let open = rect(&rt, "captures-open");
            assert!(
                rows[1] >= open[1] + open[3] + 24.0 && rows[1] <= open[1] + open[3] + 40.0,
                "{w}x{h} ({selected}) facts row must stack SPACE_32 below actions: open={open:?} rows={rows:?}"
            );

            let hx = at(hero[0]);
            let hy = at(hero[1]);
            let h_mid_y = at(hero[1] + hero[3] * 0.5);
            let hero_left_edge = peak_in_strip(&px, w, hx, h_mid_y - 2, hx + 2, h_mid_y + 2);
            assert!(
                hero_left_edge >= 12,
                "{w}x{h} ({selected}) hero preview card left edge must be visible: peak={hero_left_edge}"
            );
            if selected == "real-205" {
                let hero_top_edge = peak_in_strip(&px, w, hx + 32, hy, hx + 64, hy + 2);
                assert!(
                    hero_top_edge >= 12,
                    "{w}x{h} hero top edge must be visible on small screenshot: peak={hero_top_edge}"
                );
                let inner_mat = peak_in_strip(&px, w, hx + 16, hy + 16, hx + 32, hy + 32);
                assert!(
                    inner_mat <= 2,
                    "{w}x{h} hero card matting must be pure black, not ground light: peak={inner_mat}"
                );
            }

            for id in ids {
                let tile = rect(&rt, &format!("cap-tile-{id}"));
                assert!(
                    (tile[2] - m.tile_w).abs() <= 0.5
                        && (tile[3] - m.tile_h).abs() <= 0.5
                        && (tile[2] * 9.0 / 16.0 - tile[3]).abs() <= 1.0,
                    "{w}x{h} ({selected}) tile {id} must keep fixed 16:9 bounds: {tile:?}"
                );
                let tx = at(tile[0]);
                let t_mid_y = at(tile[1] + tile[3] * 0.5);
                let tile_left_edge = peak_in_strip(&px, w, tx, t_mid_y - 2, tx + 2, t_mid_y + 2);
                let tile_right_x = at(tile[0] + tile[2]);
                let tile_right_edge = peak_in_strip(
                    &px,
                    w,
                    tile_right_x.saturating_sub(2),
                    t_mid_y - 2,
                    tile_right_x,
                    t_mid_y + 2,
                );
                assert!(
                    tile_left_edge >= 12 && tile_right_edge >= 12,
                    "{w}x{h} ({selected}) tile {id} card must have visible left/right hairline edge: left={tile_left_edge} right={tile_right_edge}"
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn more_menu_and_load_more_footer_and_capped_stat_columns_work() {
    let mut s = filled();
    if let Some(ref mut list) = s.media.captures_ui.list {
        list.total = 75;
    }
    let mut rt = runtime(s, (2560, 1440));
    let rows_rect = rect(&rt, "captures-rows");
    assert!(
        rows_rect[2] <= 224.0 * 3.0 + 48.0 + 2.0,
        "stat columns must stay bounded at 2560x1440: {rows_rect:?}"
    );
    assert!(rt.presented("captures-load-more").is_some());
    assert!(rt.presented("captures-open-folder").is_some());

    assert!(rt.presented("captures-more").is_none());
    assert!(rt.presented("captures-delete").is_some());

    rt.update(|s, _| {
        s.captures_more_loaded(
            "all",
            Some(CaptureListReply {
                ok: true,
                present: true,
                total: 75,
                items: vec![item(99)],
                ..Default::default()
            }),
        );
    });
    assert_eq!(
        rt.state
            .media
            .captures_ui
            .list
            .as_ref()
            .map(|l| l.items.len()),
        Some(13)
    );
}

pub(crate) fn video_viewer(size: (u32, u32)) -> Runtime<AppState> {
    let mut state = filled();
    state.status = crate::state::HostStatus::Connected;
    with_thumbs(&mut state);
    state.capture_open(&item(0).id);
    runtime(state, size)
}

fn render_all() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let dir = out_dir("exo-captures-proofs");
    let mut proof = Proof::new();
    let scenes: [CapturesScene; 4] = [
        ("captures-screenshot", || screenshot_preview_scene().0),
        ("captures-filled", || {
            let mut s = filled();
            with_thumbs(&mut s);
            s
        }),
        ("captures-empty", empty),
        ("captures-addon-missing", missing),
    ];
    for (name, build) in scenes {
        for size in SIZES {
            let mut rt = runtime(build(), size);
            proof.save(
                &mut rt,
                size,
                &dir.join(format!("{name}-{}x{}.png", size.0, size.1)),
            );
        }
    }
    let extra: [CapturesScene; 5] = [
        ("captures-topbar-unseen", || {
            let mut s = AppState::with_demo_games();
            s.room = Room::Library;
            s.chrome.window_focused = true;
            let items: Vec<CaptureItemDto> = (0..3)
                .map(|i| CaptureItemDto {
                    id: format!("badge-{i}"),
                    kind: "screenshot".into(),
                    game: "Hades II".into(),
                    name: format!("badge-{i}"),
                    saved_at: format!("2026-12-09T12:0{i}:00.0000000Z"),
                    size_bytes: 1024,
                    rel_path: format!(r"Hades II\badge-{i}.png"),
                    ..Default::default()
                })
                .collect();
            s.captures_loaded(
                "all",
                Some(CaptureListReply {
                    ok: true,
                    present: true,
                    latest: items.first().cloned(),
                    total: items.len() as u32,
                    screenshots: items.len() as u32,
                    items,
                    ..Default::default()
                }),
            );
            s
        }),
        ("captures-new-highlighted", || {
            let mut s = filled();
            with_thumbs(&mut s);
            if let Some(ref mut l) = s.media.captures_ui.list {
                for (i, it) in l.items.iter_mut().enumerate().take(2) {
                    it.saved_at = format!("2026-12-08T12:0{i}:00.0000000Z");
                }
                l.latest = l.items.first().cloned();
            }
            s.media.captures_ui.open = false;
            s.set_captures_last_seen("2026-12-07T12:00:00.0000000Z");
            s.open_captures();
            s
        }),
        ("captures-selected", || {
            let mut s = filled();
            with_thumbs(&mut s);
            s.media.captures_ui.selected_id = Some(item(1).id);
            s
        }),
        ("captures-viewer", || {
            let mut s = filled();
            with_thumbs(&mut s);
            let id = item(0).id;
            s.capture_open(&id);
            s
        }),
        ("captures-tab-empty", || {
            let mut s = base(true);
            let shot = CaptureItemDto {
                id: "only-shot".into(),
                kind: "screenshot".into(),
                game: "Rocket League".into(),
                name: "RL Shot".into(),
                duration_ms: None,
                saved_at: "2026-12-07T08:00:00.0000000Z".into(),
                size_bytes: 512 * 1024,
                thumb: Some("only-shot.jpg".into()),
                ..Default::default()
            };
            s.media.captures_ui.list = Some(CaptureListReply {
                ok: true,
                present: true,
                latest: Some(shot.clone()),
                items: vec![shot],
                total: 1,
                clips: 0,
                screenshots: 1,
                total_bytes: 512 * 1024,
                thumbs_dir: Some("C:\\exo-proof\\thumbs".into()),
                ..Default::default()
            });
            s.media.captures_ui.tab = "clips".into();
            s
        }),
    ];
    for (name, build) in extra {
        for size in [(1920u32, 1080u32), (2560, 1440)] {
            let mut rt = runtime(build(), size);
            proof.save(
                &mut rt,
                size,
                &dir.join(format!("{name}-{}x{}.png", size.0, size.1)),
            );
        }
    }
    let real_dir =
        std::env::temp_dir().join(format!("exo-captures-proof-real-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&real_dir);
    for (name, selected) in [
        ("captures-real-205", Some("real-205")),
        ("captures-real-1249", Some("real-1249")),
        ("captures-real-1047", Some("real-1047")),
        ("captures-real-1170", Some("real-1170")),
    ] {
        for size in SIZES {
            let mut rt = Proof::runtime(
                real_decoded_three_scene(&real_dir, selected),
                shell::view,
                (size.0 as f32, size.1 as f32),
                1.0,
            );
            settle_decoded_images(&mut rt);
            proof.save(
                &mut rt,
                size,
                &dir.join(format!("{name}-{}x{}.png", size.0, size.1)),
            );
        }
    }
    let _ = std::fs::remove_dir_all(&real_dir);

    let overlay_dir = std::env::temp_dir().join(format!(
        "exo-captures-proof-overlays-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&overlay_dir);
    let shot_path = overlay_dir.join("Hades II").join("proof-shot.png");
    let (fw, fh, frgba) = frame(2);
    let _ = std::fs::create_dir_all(shot_path.parent().unwrap());
    let shot_png = rune::encode_png_rgba8(fw, fh, &frgba).expect("encode proof shot");
    std::fs::write(&shot_path, &shot_png).expect("write proof shot");
    let overlay_sizes: [(u32, u32); 2] = [(2576, 1456), (1280, 720)];

    for size in overlay_sizes {
        let mut s_img = filled();
        with_thumbs(&mut s_img);
        if let Some(ref mut l) = s_img.media.captures_ui.list {
            l.folder = Some(overlay_dir.to_string_lossy().to_string());
            l.items[2].rel_path = r"Hades II\proof-shot.png".into();
        }
        s_img.capture_open(&item(2).id);
        let mut rt_img = runtime(s_img, size);
        settle_capture_decode(&mut rt_img);
        proof.save(
            &mut rt_img,
            size,
            &dir.join(format!("captures-viewer-image-{}x{}.png", size.0, size.1)),
        );

        let mut s_vid = filled();
        with_thumbs(&mut s_vid);
        s_vid.capture_open(&item(0).id);
        let mut rt_vid = runtime(s_vid, size);
        proof.save(
            &mut rt_vid,
            size,
            &dir.join(format!("captures-viewer-video-{}x{}.png", size.0, size.1)),
        );

        let mut rt_trim = video_viewer(size);
        rt_trim.update(|s, _| s.preview_trim_selection());
        settle(&mut rt_trim);
        proof.save(
            &mut rt_trim,
            size,
            &dir.join(format!("captures-viewer-trim-{}x{}.png", size.0, size.1)),
        );

        let mut s_clean = state_with_capture_folder(&overlay_dir);
        s_clean.apply_capture_saved(exo_rpc::CaptureSavedEvent {
            name: "proof-shot".into(),
            id: Some(item(2).id),
            kind: "snip".into(),
            game: "Hades II".into(),
            rel_path: Some(r"Hades II\proof-shot.png".into()),
            in_game: false,
            saved_at: Some("2026-12-09T12:00:00.0000000Z".into()),
            size_bytes: shot_png.len() as u64,
        });
        let mut rt_clean = runtime(s_clean, size);
        settle_capture_decode(&mut rt_clean);
        proof.save(
            &mut rt_clean,
            size,
            &dir.join(format!("captures-editor-clean-{}x{}.png", size.0, size.1)),
        );

        let mut s_ann = state_with_capture_folder(&overlay_dir);
        s_ann.apply_capture_saved(exo_rpc::CaptureSavedEvent {
            name: "proof-shot".into(),
            id: Some(item(2).id),
            kind: "snip".into(),
            game: "Hades II".into(),
            rel_path: Some(r"Hades II\proof-shot.png".into()),
            in_game: false,
            saved_at: Some("2026-12-09T12:00:00.0000000Z".into()),
            size_bytes: shot_png.len() as u64,
        });
        let mut rt_ann = runtime(s_ann, size);
        settle_capture_decode(&mut rt_ann);
        rt_ann.update(|st, _| {
            if let Some(crate::captures_viewer::CaptureOverlay::Editor(ref mut ed)) =
                st.media.captures_ui.overlay
            {
                ed.push_annotation_bounded(exo_kit::image_canvas::CanvasAnnotation::Stroke {
                    points: vec![
                        [180.0, 220.0],
                        [340.0, 170.0],
                        [520.0, 240.0],
                        [680.0, 190.0],
                    ],
                    color: rune::Color {
                        r: 0.96,
                        g: 0.24,
                        b: 0.20,
                        a: 1.0,
                    },
                    width: 6.0,
                });
                ed.push_annotation_bounded(exo_kit::image_canvas::CanvasAnnotation::Arrow {
                    from: [260.0, 500.0],
                    to: [620.0, 340.0],
                    color: rune::Color {
                        r: 0.96,
                        g: 0.24,
                        b: 0.20,
                        a: 1.0,
                    },
                    width: 6.0,
                });
                ed.push_annotation_bounded(exo_kit::image_canvas::CanvasAnnotation::Rect {
                    x: 680.0,
                    y: 260.0,
                    w: 360.0,
                    h: 220.0,
                    color: rune::Color {
                        r: 1.0,
                        g: 0.88,
                        b: 0.12,
                        a: 0.85,
                    },
                    width: 5.0,
                    fill: None,
                });
            }
        });
        settle(&mut rt_ann);
        proof.save(
            &mut rt_ann,
            size,
            &dir.join(format!(
                "captures-editor-annotated-{}x{}.png",
                size.0, size.1
            )),
        );

        let mut s_del = filled();
        with_thumbs(&mut s_del);
        if let Some(ref mut l) = s_del.media.captures_ui.list {
            l.folder = Some(overlay_dir.to_string_lossy().to_string());
            l.items[2].rel_path = r"Hades II\proof-shot.png".into();
        }
        s_del.capture_open(&item(2).id);
        let mut rt_del = runtime(s_del, size);
        settle_capture_decode(&mut rt_del);
        rt_del.key(rune::Key::Delete.into());
        settle(&mut rt_del);
        proof.save(
            &mut rt_del,
            size,
            &dir.join(format!("captures-delete-armed-{}x{}.png", size.0, size.1)),
        );
    }
    let _ = std::fs::remove_dir_all(&overlay_dir);
}

#[test]
fn confirm_delete_and_keyboard_stepping_work_cleanly() {
    let mut rt = runtime(filled(), (1920, 1080));
    let first_id = item(0).id;
    let second_id = item(1).id;
    assert!(rt.presented(&format!("cap-tile-{first_id}")).is_some());

    assert!(rt.state.capture_step_selection(1));
    assert_eq!(
        rt.state.media.captures_ui.selected_id.as_deref(),
        Some(second_id.as_str())
    );
    assert!(rt.state.capture_step_selection(-1));
    assert_eq!(
        rt.state.media.captures_ui.selected_id.as_deref(),
        Some(first_id.as_str())
    );

    let del_id = first_id.clone();
    rt.update(move |s, tx| assert!(!s.capture_arm_or_delete(&del_id, tx)));
    settle(&mut rt);
    assert!(
        rt.presented(&format!("cap-tile-{first_id}")).is_some(),
        "first press must arm confirmation without deleting"
    );
    advance_confirm_dwell(&mut rt);
    let del_id2 = first_id.clone();
    rt.update(move |s, tx| assert!(s.capture_arm_or_delete(&del_id2, tx)));
    settle(&mut rt);
    assert!(
        rt.presented(&format!("cap-tile-{first_id}")).is_none(),
        "second press must confirm delete immediately"
    );
    assert_eq!(
        rt.state.media.captures_ui.selected_id.as_deref(),
        Some(second_id.as_str())
    );
    assert!(
        rt.presented("notice-stack").is_none(),
        "confirm delete must not emit any notice or undo toast"
    );
}

#[test]
fn v7_captures_generic_title_scale_keyboard_nav_and_inset_ring() {
    let mut s = filled();
    if let Some(list) = s.media.captures_ui.list.as_mut() {
        list.items[0].kind = "screenshot".into();
        list.items[0].game = String::new();
        list.items[0].name = "Screenshot 2026-12-07".into();
        list.items[0].duration_ms = None;
        list.items[1].game = "Hades II".into();
        list.items[2].game = "A Very Long Game Title That Exceeds Twenty Two Characters".into();
    }
    let mut rt = runtime(s, (1920, 1080));
    let generic_h = rect(&rt, "captures-title")[3];

    let first = item(0).id;
    let second = item(1).id;
    let third = item(2).id;
    rt.update(move |s, tx| {
        s.capture_select(&first);
        tx.focus(format!("cap-tile-{first}"), false);
    });
    settle(&mut rt);

    rt.key(rune::Key::Right.into());
    settle(&mut rt);
    assert_eq!(
        rt.state.media.captures_ui.selected_id.as_deref(),
        Some(second.as_str())
    );
    let short_h = rect(&rt, "captures-title")[3];
    assert!(
        short_h > generic_h + 12.0,
        "generic Screenshot title should use smaller scale than short game title: generic={generic_h} short={short_h}"
    );

    rt.key(rune::Key::Right.into());
    settle(&mut rt);
    assert_eq!(
        rt.state.media.captures_ui.selected_id.as_deref(),
        Some(third.as_str())
    );
    let long_h = rect(&rt, "captures-title")[3];
    assert!(
        long_h < short_h || long_h <= 80.0,
        "long game title should step down cleanly: long={long_h}"
    );

    rt.key(rune::Key::Down.into());
    settle(&mut rt);
    let expected_down = item(8).id;
    assert_eq!(
        rt.state.media.captures_ui.selected_id.as_deref(),
        Some(expected_down.as_str())
    );

    rt.key(rune::Key::Up.into());
    settle(&mut rt);
    assert_eq!(
        rt.state.media.captures_ui.selected_id.as_deref(),
        Some(third.as_str())
    );
}

#[test]
#[ignore = "writes Captures GPU proof PNGs to EXO_PROOF_DIR"]
fn render_captures_proofs() {
    std::thread::Builder::new()
        .name("captures-proof".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(render_all)
        .expect("spawn proof thread")
        .join()
        .expect("proof thread panicked");
}

fn write_solid_png(path: &std::path::Path, w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut raw = vec![0u8; (w * h * 4) as usize];
    for px in raw.as_chunks_mut::<4>().0 {
        *px = rgba;
    }
    let png = rune::encode_png_rgba8(w, h, &raw).expect("encode test png");
    std::fs::write(path, &png).expect("write test png");
    png
}

fn temp_capture_dir(tag: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("exo-captures-viewer-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp capture dir");
    dir
}

#[test]
fn viewer_opens_image_in_app_with_zoom_pan_100pct_toggle_metadata_and_escape() {
    let dir = temp_capture_dir("img-viewer");
    let shot_path = dir.join("Hades II").join("boss-win.png");
    write_solid_png(&shot_path, 2400, 1350, [48, 120, 210, 255]);

    let shot = CaptureItemDto {
        id: "img-0001".into(),
        kind: "screenshot".into(),
        game: "Hades II".into(),
        name: "boss-win".into(),
        duration_ms: None,
        saved_at: "2026-12-09T10:00:00.0000000Z".into(),
        size_bytes: 1_500_000,
        thumb: None,
        rel_path: "Hades II\\boss-win.png".into(),
    };
    let mut s = base(true);
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        latest: Some(shot.clone()),
        items: vec![shot],
        total: 1,
        clips: 0,
        screenshots: 1,
        total_bytes: 1_500_000,
        ..Default::default()
    });
    let clipboard = rune::clipboard::memory();
    let mut rt = runtime(s, (1280, 720));
    rt.use_clipboard(&clipboard);

    let (ox, oy) = rt.find("captures-open").expect("Open button");
    rt.pointer_down(ox, oy);
    rt.pointer_up(ox, oy);
    settle_capture_decode(&mut rt);

    assert!(
        rt.state.capture_viewer_open(),
        "Open must open in-app viewer"
    );
    assert!(rt.presented("cap-viewer").is_some());
    assert!(rt.presented("cap-viewer-image").is_some());
    assert!(rt.presented("cap-viewer-reveal").is_some());
    assert!(rt.presented("cap-viewer-delete").is_some());

    let name_text = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-viewer-name"))
        .and_then(|e| e.text)
        .unwrap_or_default();
    let meta_text = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-viewer-meta"))
        .and_then(|e| e.text)
        .unwrap_or_default();
    assert_eq!(name_text, "boss-win");
    assert!(
        meta_text.contains("Hades II"),
        "meta missing game: {meta_text}"
    );
    assert!(meta_text.contains("2400"), "meta missing dims: {meta_text}");

    let fit_rect = rect(&rt, "cap-viewer-image");
    assert!(
        fit_rect[2] < 2400.0 && fit_rect[2] > 200.0,
        "should zoom to fit: {fit_rect:?}"
    );

    let (sx, sy) = rt.find("cap-viewer-stage").expect("stage");
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    settle(&mut rt);

    let zoomed_rect = rect(&rt, "cap-viewer-image");
    assert!(
        (zoomed_rect[2] - 2400.0).abs() <= 4.0,
        "double-click must toggle to 100% (2400px), got {zoomed_rect:?}"
    );

    rt.pointer_down(sx, sy);
    rt.pointer_move(sx + 80.0, sy + 40.0);
    rt.pointer_up(sx + 80.0, sy + 40.0);
    settle(&mut rt);
    let pan = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => v.lightbox.pan(),
        _ => panic!("viewer closed unexpectedly"),
    };
    assert!(
        pan[0].abs() > 10.0 || pan[1].abs() > 10.0,
        "dragging while zoomed must pan: {pan:?}"
    );

    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    settle(&mut rt);
    let back_to_fit = rect(&rt, "cap-viewer-image");
    assert!(
        (back_to_fit[2] - fit_rect[2]).abs() <= 2.0,
        "second double-click must toggle back to fit: {back_to_fit:?} vs {fit_rect:?}"
    );

    rt.wheel_event(rune::WheelEvent::new(0.0, 80.0).at(sx, sy));
    settle(&mut rt);
    let wheel_zoom = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => v.lightbox.zoom(),
        _ => panic!("viewer closed"),
    };
    assert!(wheel_zoom > 1.1, "wheel must zoom image, got {wheel_zoom}");

    rt.key(rune::KeyEvent {
        key: rune::Key::Text("c".into()),
        mods: rune::Mods {
            ctrl: true,
            ..Default::default()
        },
    });
    settle(&mut rt);
    assert!(
        clipboard
            .content()
            .and_then(|c| c.image().cloned())
            .is_some(),
        "Ctrl+C in viewer must copy image to clipboard"
    );

    rt.key(rune::Key::Text("0".into()).into());
    settle(&mut rt);
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(!rt.state.capture_viewer_open(), "Escape must close viewer");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewer_opens_video_with_playback_scrub_volume_mute_fullscreen_controls() {
    let clip = CaptureItemDto {
        id: "vid-0001".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "Overtime Goal".into(),
        duration_ms: Some(30_000.0),
        saved_at: "2026-12-09T09:00:00.0000000Z".into(),
        size_bytes: 28 << 20,
        thumb: None,
        rel_path: String::new(),
    };
    let mut s = base(true);
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        latest: Some(clip.clone()),
        items: vec![clip],
        total: 1,
        clips: 1,
        screenshots: 0,
        total_bytes: 28 << 20,
        ..Default::default()
    });
    let mut rt = runtime(s, (1280, 720));

    let (ox, oy) = rt.find("captures-open").expect("Open button");
    rt.pointer_down(ox, oy);
    rt.pointer_up(ox, oy);
    settle(&mut rt);

    assert!(rt.state.capture_viewer_open());
    for key in [
        "cap-viewer-video",
        "cap-viewer-play",
        "cap-viewer-time",
        "cap-viewer-scrub",
        "cap-viewer-mute",
        "cap-viewer-volume",
        "cap-viewer-fullscreen",
        "cap-viewer-reveal",
        "cap-viewer-delete",
    ] {
        assert!(rt.presented(key).is_some(), "video viewer missing {key}");
    }

    let (px, py) = rt.find("cap-viewer-play").expect("play button");
    rt.pointer_down(px, py);
    rt.pointer_up(px, py);
    settle(&mut rt);
    let playing_after_click = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => v.video_playing,
        _ => panic!("viewer missing"),
    };
    assert!(!playing_after_click, "clicking pause must pause clip");

    rt.key(rune::Key::Text(" ".into()).into());
    settle(&mut rt);
    let playing_after_space = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => v.video_playing,
        _ => panic!("viewer missing"),
    };
    assert!(playing_after_space, "Space must resume clip");

    let scrub_r = rect(&rt, "cap-viewer-scrub");
    let mid_x = scrub_r[0] + scrub_r[2] * 0.5;
    let mid_y = scrub_r[1] + scrub_r[3] * 0.5;
    rt.pointer_down(mid_x, mid_y);
    rt.pointer_move(mid_x, mid_y);
    rt.pointer_up(mid_x, mid_y);
    settle(&mut rt);
    let scrubbed_t = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => v.video_time,
        _ => panic!("viewer missing"),
    };
    assert!(
        (scrubbed_t - 15.0).abs() <= 2.5,
        "scrubbing midpoint of 30s clip should seek near 15s, got {scrubbed_t}"
    );

    let (mx, my) = rt.find("cap-viewer-mute").expect("mute button");
    rt.pointer_down(mx, my);
    rt.pointer_up(mx, my);
    settle(&mut rt);
    let muted = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => v.video_muted,
        _ => panic!("viewer missing"),
    };
    assert!(muted, "Mute button must mute video");

    let (fx, fy) = rt.find("cap-viewer-fullscreen").expect("fullscreen button");
    rt.pointer_down(fx, fy);
    rt.pointer_up(fx, fy);
    settle(&mut rt);
    assert!(rt.state.capture_viewer_fullscreen());
    let fs_frame = rect(&rt, "cap-viewer-frame");
    assert!(
        fs_frame[1] <= 1.0,
        "fullscreen frame should start at top=0, got {fs_frame:?}"
    );

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(
        !rt.state.capture_viewer_fullscreen(),
        "first Escape exits fullscreen"
    );
    assert!(rt.state.capture_viewer_open());

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(
        !rt.state.capture_viewer_open(),
        "second Escape closes viewer"
    );
}

#[test]
fn viewer_steps_next_and_previous_via_keys_arrows_and_gamepad() {
    let mut rt = runtime(filled(), (1280, 720));
    let id0 = item(0).id;
    let id1 = item(1).id;
    let id2 = item(2).id;

    let (tx, ty) = rt.find(&format!("cap-tile-{id0}")).expect("tile 0");
    rt.pointer_down(tx, ty);
    rt.pointer_up(tx, ty);
    settle(&mut rt);
    assert!(rt.state.capture_viewer_open());

    let current_id = |rt: &Runtime<AppState>| match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => v.item.id.clone(),
        _ => String::new(),
    };
    assert_eq!(current_id(&rt), id0);

    let (nx, ny) = rt.find("cap-viewer-next").expect("next arrow");
    rt.pointer_down(nx, ny);
    rt.pointer_up(nx, ny);
    settle(&mut rt);
    assert_eq!(current_id(&rt), id1);

    rt.key(rune::Key::Right.into());
    settle(&mut rt);
    assert_eq!(current_id(&rt), id2);
    assert!(
        rt.presented("cap-viewer-image").is_some(),
        "item 2 is screenshot"
    );

    rt.update(|s, tx| s.apply_gamepad_action(crate::gamepad::GamepadAction::Left, tx));
    settle(&mut rt);
    assert_eq!(current_id(&rt), id1);

    let (px, py) = rt.find("cap-viewer-prev").expect("prev arrow");
    rt.pointer_down(px, py);
    rt.pointer_up(px, py);
    settle(&mut rt);
    assert_eq!(current_id(&rt), id0);

    rt.update(|s, tx| s.apply_gamepad_action(crate::gamepad::GamepadAction::Back, tx));
    settle(&mut rt);
    assert!(
        !rt.state.capture_viewer_open(),
        "Gamepad Back must close viewer"
    );
}

#[test]
fn snip_opens_editor_immediately_fast_single_decode_with_all_quick_controls() {
    let dir = temp_capture_dir("snip-fast");
    let snip_path = dir.join("Desktop").join("2026-12-09 12.00.00.png");
    let bytes = write_solid_png(&snip_path, 1280, 720, [24, 150, 96, 255]);

    let s = state_with_capture_folder(&dir);
    let mut rt = runtime(s, (1280, 720));

    let started = std::time::Instant::now();
    rt.update({
        let sz = bytes.len() as u64;
        move |st, _| {
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "2026-12-09 12.00.00".into(),
                id: Some("snip-fast-0001".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\2026-12-09 12.00.00.png".into()),
                in_game: false,
                saved_at: Some("2026-12-09T12:00:00.0000000Z".into()),
                size_bytes: sz,
            });
        }
    });
    settle_capture_decode(&mut rt);
    let elapsed = started.elapsed();

    assert!(
        rt.state.snip_editor_open(),
        "snip must open editor immediately"
    );
    assert!(
        !rt.state.media.captures_ui.open,
        "snip must open editor directly without tripping to All captures"
    );
    assert!(
        elapsed.as_millis() < 2000,
        "snip-to-editor painted took too long: {elapsed:?}"
    );

    let decode_count = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.image.decode_count,
        _ => panic!("editor not open"),
    };
    assert_eq!(
        decode_count, 1,
        "full snip image must be decoded once, not twice"
    );

    let editor_controls = [
        "cap-editor-copy",
        "cap-editor-copy-text",
        "cap-editor-save",
        "cap-editor-tool-crop",
        "cap-editor-tool-pen",
        "cap-editor-tool-highlighter",
        "cap-editor-tool-arrow",
        "cap-editor-tool-rect",
        "cap-editor-undo",
        "cap-editor-redo",
        "cap-editor-delete",
        "cap-editor-done",
    ];
    for key in ["cap-editor", "cap-editor-canvas"] {
        assert!(rt.presented(key).is_some(), "snip editor missing {key}");
    }
    let elems = rt.elements();
    for key in editor_controls {
        assert!(
            rt.presented(key).is_some(),
            "snip editor missing control {key}"
        );
        let el = elems
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing element {key}"));
        assert!(
            el.label.as_deref().is_some_and(|l| !l.is_empty()),
            "control {key} must have an accessible label"
        );
    }

    let save_text = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-editor-save"))
        .and_then(|e| e.label);
    assert_eq!(
        save_text.as_deref(),
        Some("Already saved"),
        "clean snip must clearly indicate it is already saved"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snip_editor_edit_undo_redo_copy_and_save_produces_changed_png_keeping_original() {
    let dir = temp_capture_dir("snip-edit-save");
    let snip_path = dir.join("Desktop").join("2026-12-09 12.10.00.png");
    let orig_bytes = write_solid_png(&snip_path, 320, 200, [30, 80, 200, 255]);

    let s = state_with_capture_folder(&dir);
    let clipboard = rune::clipboard::memory();
    let mut rt = runtime(s, (1280, 720));
    rt.use_clipboard(&clipboard);

    rt.update({
        let sz = orig_bytes.len() as u64;
        move |st, _| {
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "2026-12-09 12.10.00".into(),
                id: Some("snip-edit-0001".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\2026-12-09 12.10.00.png".into()),
                in_game: false,
                saved_at: Some("2026-12-09T12:10:00.0000000Z".into()),
                size_bytes: sz,
            });
        }
    });
    settle_capture_decode(&mut rt);
    assert!(rt.state.snip_editor_open());

    rt.key(rune::Key::Text("a".into()).into());
    settle(&mut rt);
    let tool = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.tool,
        _ => panic!("editor missing"),
    };
    assert_eq!(tool, crate::captures_viewer::SnipTool::Arrow);

    let stage_r = rect(&rt, "cap-editor-canvas-stage");
    let x0 = stage_r[0] + stage_r[2] * 0.2;
    let y0 = stage_r[1] + stage_r[3] * 0.2;
    let x1 = stage_r[0] + stage_r[2] * 0.8;
    let y1 = stage_r[1] + stage_r[3] * 0.8;
    rt.pointer_down(x0, y0);
    rt.pointer_move(x1, y1);
    rt.pointer_up(x1, y1);
    settle(&mut rt);

    let is_dirty = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.is_dirty(),
        _ => panic!("editor missing"),
    };
    assert!(is_dirty, "drawing an arrow must mark editor dirty");

    rt.key(rune::KeyEvent {
        key: rune::Key::Text("z".into()),
        mods: rune::Mods {
            ctrl: true,
            ..Default::default()
        },
    });
    settle(&mut rt);
    let after_undo = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.is_dirty(),
        _ => panic!("editor missing"),
    };
    assert!(!after_undo, "Ctrl+Z must undo the arrow");

    rt.key(rune::KeyEvent {
        key: rune::Key::Text("y".into()),
        mods: rune::Mods {
            ctrl: true,
            ..Default::default()
        },
    });
    settle(&mut rt);
    let after_redo = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.is_dirty(),
        _ => panic!("editor missing"),
    };
    assert!(after_redo, "Ctrl+Y must redo the arrow");

    rt.key(rune::KeyEvent {
        key: rune::Key::Text("c".into()),
        mods: rune::Mods {
            ctrl: true,
            ..Default::default()
        },
    });
    settle(&mut rt);
    assert!(
        clipboard
            .content()
            .and_then(|c| c.image().cloned())
            .is_some(),
        "Ctrl+C in editor must copy edited image to clipboard"
    );

    let (dx, dy) = rt.find("cap-editor-done").expect("Done button");
    rt.pointer_down(dx, dy);
    rt.pointer_up(dx, dy);
    settle(&mut rt);
    finish_save_work(&mut rt);

    assert!(!rt.state.snip_editor_open(), "Done must close editor");
    let edited_path = dir.join("Desktop").join("2026-12-09 12.10.00 edited.png");
    assert!(
        edited_path.is_file(),
        "Done must save edited PNG beside original"
    );
    let edited_bytes = std::fs::read(&edited_path).expect("read edited png");
    let orig_after = std::fs::read(&snip_path).expect("read original png");
    assert_eq!(
        orig_after, orig_bytes,
        "original snip PNG must remain untouched and recoverable"
    );
    assert_ne!(
        edited_bytes, orig_bytes,
        "edited PNG must differ from original"
    );
    let decoded = rune::Pixels::from_png(&edited_bytes).expect("edited PNG must decode cleanly");
    assert_eq!(decoded.size(), (320, 200));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delete_confirm_flow_in_viewer_and_editor_with_no_notice_no_undo_and_focus_advance() {
    let mut rt = runtime(filled(), (1280, 720));
    let first_id = item(0).id;
    let second_id = item(1).id;

    let (ox, oy) = rt.find("captures-open").expect("Open button");
    rt.pointer_down(ox, oy);
    rt.pointer_up(ox, oy);
    settle(&mut rt);
    assert!(rt.state.capture_viewer_open());

    let (dx, dy) = rt.find("cap-viewer-delete").expect("viewer delete");
    rt.pointer_down(dx, dy);
    rt.pointer_up(dx, dy);
    settle(&mut rt);
    assert!(
        rt.state
            .is_confirm_armed(&AppState::capture_delete_confirm_key(&first_id))
    );

    advance_confirm_dwell(&mut rt);
    let (dx2, dy2) = rt.find("cap-viewer-delete").expect("viewer delete confirm");
    rt.pointer_down(dx2, dy2);
    rt.pointer_up(dx2, dy2);
    settle(&mut rt);

    assert!(
        rt.state.capture_viewer_open(),
        "viewer stays open on next capture"
    );
    let now_id = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => v.item.id.clone(),
        _ => String::new(),
    };
    assert_eq!(
        now_id, second_id,
        "viewer must advance to next capture after delete"
    );
    assert!(
        rt.presented("notice-stack").is_none(),
        "no post-delete notice or undo toast"
    );

    let dir = temp_capture_dir("editor-del");
    let snip_path = dir.join("Desktop").join("del-snip.png");
    let bytes = write_solid_png(&snip_path, 200, 120, [90, 90, 90, 255]);
    rt.update(|s, tx| s.close_capture_overlay(Some(tx)));
    rt.update({
        let folder = dir.to_string_lossy().to_string();
        let sz = bytes.len() as u64;
        move |st, _| {
            if let Some(ref mut l) = st.media.captures_ui.list {
                l.folder = Some(folder);
            }
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "del-snip".into(),
                id: Some(second_id.clone()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\del-snip.png".into()),
                in_game: false,
                saved_at: None,
                size_bytes: sz,
            });
        }
    });
    settle_capture_decode(&mut rt);
    assert!(rt.state.snip_editor_open());

    rt.key(rune::Key::Delete.into());
    settle(&mut rt);
    assert!(
        rt.state.snip_editor_open(),
        "first Delete only arms confirmation"
    );
    rt.key_up(rune::Key::Delete.into());
    advance_confirm_dwell(&mut rt);
    rt.key(rune::Key::Delete.into());
    settle(&mut rt);
    assert!(
        !rt.state.snip_editor_open(),
        "second Delete confirms and closes editor"
    );
    assert!(
        rt.presented("notice-stack").is_none(),
        "no post-delete notice in editor either"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_snip_opens_by_itself_only_when_exo_is_in_front_and_no_editor_holds_work() {
    let dir = temp_capture_dir("snip-ingame");
    let snip_path = dir.join("Hades II").join("boss-snip.png");
    let bytes = write_solid_png(&snip_path, 640, 360, [180, 40, 60, 255]);

    let mut s = state_with_capture_folder(&dir);
    s.any_game_running = true;
    s.chrome.window_focused = false;
    let mut rt = runtime(s, (1280, 720));

    rt.update({
        let sz = bytes.len() as u64;
        move |st, _| {
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "boss-snip".into(),
                id: Some("ingame-snip-1".into()),
                kind: "snip".into(),
                game: "Hades II".into(),
                rel_path: Some(r"Hades II\boss-snip.png".into()),
                in_game: true,
                saved_at: Some("2026-12-09T12:20:00.0000000Z".into()),
                size_bytes: sz,
            });
            push_library_capture(
                st,
                CaptureItemDto {
                    id: "ingame-snip-1".into(),
                    kind: "screenshot".into(),
                    game: "Hades II".into(),
                    name: "boss-snip".into(),
                    saved_at: "2026-12-09T12:20:00.0000000Z".into(),
                    size_bytes: sz,
                    rel_path: r"Hades II\boss-snip.png".into(),
                    ..Default::default()
                },
            );
        }
    });
    settle(&mut rt);

    assert!(
        !rt.state.snip_editor_open(),
        "must not steal focus or open the editor while in a full-screen game"
    );
    assert!(
        rt.presented("notice-stack").is_none(),
        "a capture must never create a toast/notice card"
    );
    assert_eq!(rt.state.unseen_capture_count(), 1);

    // Nothing auto-opens later: coming back to Exo keeps the captures unseen until the
    // user visits Captures.
    rt.update(|st, _| st.set_window_focused(true));
    settle(&mut rt);
    assert!(
        !rt.state.snip_editor_open(),
        "a snip that arrived while Exo was not in front never opens by itself"
    );
    assert_eq!(rt.state.unseen_capture_count(), 1);

    // Populate the Captures list and select Open captures in the camera menu: it opens
    // Captures, highlights the new capture, and advances the watermark.
    rt.update(|st, _| {
        let dto = CaptureItemDto {
            id: "ingame-snip-1".into(),
            kind: "screenshot".into(),
            game: "Hades II".into(),
            name: "boss-snip".into(),
            rel_path: r"Hades II\boss-snip.png".into(),
            saved_at: "2026-12-09T12:20:00.0000000Z".into(),
            ..Default::default()
        };
        st.captures_loaded(
            "all",
            Some(CaptureListReply {
                ok: true,
                present: true,
                latest: Some(dto.clone()),
                items: vec![dto],
                total: 1,
                screenshots: 1,
                ..Default::default()
            }),
        );
        st.set_test_host_unseen_count(1);
    });
    visit_captures_from_bar(&mut rt);
    assert!(rt.state.media.captures_ui.open);
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);
    assert!(
        rt.presented("cap-tile-new-ingame-snip-1").is_some(),
        "visiting Captures highlights the new unseen capture"
    );

    // A desktop snip that arrives while Exo is not in front stays unseen instead of auto-opening, even with a game in the background.
    rt.update({
        let sz = bytes.len() as u64;
        move |st, _| {
            st.close_captures();
            st.chrome.window_focused = false;
            st.any_game_running = true;
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "desk-snip".into(),
                id: Some("desk-snip-2".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\boss-snip.png".into()),
                in_game: false,
                saved_at: Some("2026-12-09T12:21:00.0000000Z".into()),
                size_bytes: sz,
            });
            push_library_capture(
                st,
                CaptureItemDto {
                    id: "desk-snip-2".into(),
                    kind: "screenshot".into(),
                    name: "desk-snip".into(),
                    saved_at: "2026-12-09T12:21:00.0000000Z".into(),
                    size_bytes: sz,
                    rel_path: r"Desktop\boss-snip.png".into(),
                    ..Default::default()
                },
            );
        }
    });
    settle(&mut rt);
    assert!(
        !rt.state.snip_editor_open(),
        "an unfocused desktop snip stays unseen instead of opening itself"
    );
    assert!(rt.presented("notice-stack").is_none());
    assert_eq!(rt.state.unseen_capture_count(), 1);

    // With Exo in front and nothing in the way the new snip opens at once,
    // without touching the earlier unseen count.
    rt.update({
        let sz = bytes.len() as u64;
        move |st, _| {
            st.close_capture_overlay(None);
            st.chrome.window_focused = true;
            st.any_game_running = false;
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "front-snip".into(),
                id: Some("front-snip-3".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\boss-snip.png".into()),
                in_game: false,
                saved_at: None,
                size_bytes: sz,
            });
        }
    });
    settle(&mut rt);
    assert!(
        rt.state.snip_editor_open(),
        "a snip arriving with Exo in front and no editor opens immediately"
    );
    assert_eq!(rt.state.unseen_capture_count(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewer_and_editor_layouts_hold_from_640x400_to_3840x2160() {
    let dir = temp_capture_dir("responsive");
    let shot_path = dir.join("Desktop").join("wide-shot.png");
    let bytes = write_solid_png(&shot_path, 1920, 1080, [40, 160, 180, 255]);

    for (w, h) in [
        (640u32, 400u32),
        (860, 540),
        (960, 600),
        (1024, 640),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
    ] {
        let mut s = filled();
        if let Some(ref mut l) = s.media.captures_ui.list {
            l.folder = Some(dir.to_string_lossy().to_string());
            l.items[2].rel_path = "Desktop\\wide-shot.png".into();
        }
        let shot_id = item(2).id;
        s.capture_open(&shot_id);
        let mut rt_img = runtime(s, (w, h));
        settle_capture_decode(&mut rt_img);
        for key in [
            "cap-viewer-close",
            "cap-viewer-delete",
            "cap-viewer-reveal",
            "cap-viewer-image",
        ] {
            let r = rect(&rt_img, key);
            assert!(
                r[0] >= -1.0
                    && r[1] >= -1.0
                    && r[0] + r[2] <= w as f32 + 1.0
                    && r[1] + r[3] <= h as f32 + 1.0
                    && r[2] > 0.0
                    && r[3] > 0.0,
                "image viewer {key} out of bounds at {w}x{h}: {r:?}"
            );
        }

        let mut sv = filled();
        if let Some(ref mut l) = sv.media.captures_ui.list {
            l.items[0].duration_ms = Some(5_400_000.0);
        }
        let clip_id = item(0).id;
        sv.capture_open(&clip_id);
        if let Some(crate::captures_viewer::CaptureOverlay::Viewer(ref mut vw)) =
            sv.media.captures_ui.overlay
        {
            vw.video_time = 3_723.0;
        }
        let rt_vid = runtime(sv, (w, h));
        for key in [
            "cap-viewer-play",
            "cap-viewer-scrub",
            "cap-viewer-mute",
            "cap-viewer-volume",
            "cap-viewer-fullscreen",
        ] {
            let r = rect(&rt_vid, key);
            assert!(
                r[0] >= -1.0
                    && r[1] >= -1.0
                    && r[0] + r[2] <= w as f32 + 1.0
                    && r[1] + r[3] <= h as f32 + 1.0
                    && r[2] > 0.0
                    && r[3] > 0.0,
                "video viewer {key} out of bounds at {w}x{h}: {r:?}"
            );
        }

        let mut se = state_with_capture_folder(&dir);
        se.apply_capture_saved(exo_rpc::CaptureSavedEvent {
            name: "A very long desktop capture title with an unusually long game name 2026-12-09 12.00.00".into(),
            id: Some("resp-snip".into()),
            kind: "snip".into(),
            game: String::new(),
            rel_path: Some(r"Desktop\wide-shot.png".into()),
            in_game: false,
            saved_at: None,
            size_bytes: bytes.len() as u64,
        });
        let mut rt_ed = runtime(se, (w, h));
        settle_capture_decode(&mut rt_ed);
        let nav = rect(&rt_ed, "nav-capsule");
        let tools = rect(&rt_ed, "titlebar-tools");
        assert!(
            nav[0] + nav[2] <= tools[0],
            "room tabs overlap the capture controls at {w}x{h}: {nav:?}, {tools:?}"
        );
        for key in [
            "cap-editor-tool-crop",
            "cap-editor-tool-pen",
            "cap-editor-tool-highlighter",
            "cap-editor-tool-arrow",
            "cap-editor-tool-rect",
            "cap-editor-undo",
            "cap-editor-redo",
            "cap-editor-copy",
            "cap-editor-copy-text",
            "cap-editor-save",
            "cap-editor-delete",
            "cap-editor-done",
            "cap-editor-canvas",
        ] {
            let r = rect(&rt_ed, key);
            assert!(
                r[0] >= -1.0
                    && r[1] >= -1.0
                    && r[0] + r[2] <= w as f32 + 1.0
                    && r[1] + r[3] <= h as f32 + 1.0
                    && r[2] > 0.0
                    && r[3] > 0.0,
                "snip editor {key} out of bounds at {w}x{h}: {r:?}"
            );
        }
        if (w, h) == (640, 400) {
            rt_ed.key(rune::Key::Delete.into());
            settle(&mut rt_ed);
            for key in [
                "cap-editor-tool-crop",
                "cap-editor-delete",
                "cap-editor-done",
                "cap-editor-canvas",
            ] {
                let r = rect(&rt_ed, key);
                assert!(
                    r[0] >= -1.0
                        && r[1] >= -1.0
                        && r[0] + r[2] <= w as f32 + 1.0
                        && r[1] + r[3] <= h as f32 + 1.0
                        && r[2] > 0.0
                        && r[3] > 0.0,
                    "armed delete snip editor {key} out of bounds at 640x400: {r:?}"
                );
            }
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}

fn settle_capture_decode(rt: &mut Runtime<AppState>) {
    settle(rt);
    rt.update(|s, _| {
        s.wait_for_capture_decode_in_tests();
    });
    settle(rt);
}

#[test]
fn flipping_fifty_captures_decodes_one_image_at_a_time_and_only_the_last() {
    let dir = temp_capture_dir("decode-pressure");
    let count = 50usize;
    let first = dir.join("Desktop").join("flip-0.png");
    // One real 4K PNG, copied: decoding it is slow enough that a thread per
    // request would visibly overlap, while a bounded worker drops stale jobs.
    let png = write_solid_png(&first, 3840, 2160, [44, 96, 154, 255]);
    let mut items = Vec::with_capacity(count);
    for i in 0..count {
        let rel = format!("Desktop\\flip-{i}.png");
        let path = dir.join("Desktop").join(format!("flip-{i}.png"));
        if i > 0 {
            std::fs::write(&path, &png).expect("write copied png");
        }
        items.push(CaptureItemDto {
            id: format!("flip-{i:02}"),
            kind: "screenshot".into(),
            game: String::new(),
            name: format!("flip {i:02}"),
            duration_ms: None,
            saved_at: String::new(),
            size_bytes: png.len() as u64,
            thumb: None,
            rel_path: rel,
        });
    }
    let mut s = state_with_capture_folder(&dir);
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        latest: items.last().cloned(),
        items,
        total: count as u32,
        clips: 0,
        screenshots: count as u32,
        total_bytes: png.len() as u64 * count as u64,
        ..Default::default()
    });
    s.capture_open("flip-00");
    let mut rt = runtime(s, (1280, 720));

    for _ in 0..(count - 1) {
        rt.key(rune::Key::Right.into());
    }
    settle(&mut rt);
    rt.update(|st, _| {
        st.wait_for_capture_decode_in_tests();
    });
    settle(&mut rt);

    let (starts, skipped, peak) = match rt.state.media.captures_ui.decode_worker.as_ref() {
        Some(worker) => (worker.starts(), worker.skipped(), worker.peak_concurrency()),
        None => panic!("decode worker should exist after opening a capture"),
    };
    assert_eq!(
        peak, 1,
        "decoding must never overlap: {starts} started, {skipped} skipped, {peak} at once"
    );
    assert!(
        skipped > 0,
        "flipping through 50 captures must cancel queued decodes before reading them, but none were skipped"
    );

    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => {
            assert_eq!(
                v.item.name, "flip 49",
                "the viewer must land on the last slide"
            );
            let image = v.image.as_ref().expect("last slide decoded");
            assert_eq!(image.size, [3840, 2160]);
            assert_eq!(image.decode_count, 1, "the real decode must be applied");
        }
        _ => panic!("viewer should still be open"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

fn finish_save_work(rt: &mut Runtime<AppState>) {
    rt.update(|st, tx| st.wait_for_save_jobs_in_tests(tx));
    settle(rt);
}

fn advance_confirm_dwell(rt: &mut Runtime<AppState>) {
    rt.update(|s, tx| {
        let next = s.clock_secs_now().max(tx.clock()) + 0.35;
        s.tick_ui(next, tx);
    });
    settle(rt);
}

fn state_with_capture_folder(dir: &std::path::Path) -> AppState {
    let mut s = AppState::with_demo_games();
    s.chrome.window_focused = true;
    s.any_game_running = false;
    s.media.capture_status = Some(CaptureStatusReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        ..Default::default()
    });
    s
}

#[test]
fn connected_mode_save_resets_dirty_and_prevents_edited_edited_duplicate() {
    let dir = temp_capture_dir("connected-save");
    let snip_path = dir.join("Desktop").join("2026-12-09 15.00.00.png");
    let orig_bytes = write_solid_png(&snip_path, 320, 200, [40, 90, 180, 255]);

    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Connected;
    let mut rt = runtime(s, (1280, 720));

    rt.update({
        let sz = orig_bytes.len() as u64;
        move |st, _| {
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "2026-12-09 15.00.00".into(),
                id: Some("0123456789abcdef".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some("Desktop\\2026-12-09 15.00.00.png".into()),
                in_game: false,
                saved_at: Some("2026-12-09T15:00:00.0000000Z".into()),
                size_bytes: sz,
            });
        }
    });
    settle_capture_decode(&mut rt);

    let stage_r = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage_r[0] + 40.0, stage_r[1] + 40.0);
    rt.pointer_move(stage_r[0] + 120.0, stage_r[1] + 90.0);
    rt.pointer_up(stage_r[0] + 120.0, stage_r[1] + 90.0);
    settle(&mut rt);

    let status_dirty = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-editor-status"))
        .and_then(|e| e.text)
        .unwrap_or_default();
    assert_eq!(status_dirty, "Unsaved edits");

    let (sx, sy) = rt.find("cap-editor-save").expect("Save button");
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    settle(&mut rt);
    finish_save_work(&mut rt);
    assert_eq!(
        rt.state.media.captures_ui.save_uploads.len(),
        1,
        "Save must upload the exported PNG through the host bridge"
    );
    let recorded = rt
        .state
        .media
        .captures_ui
        .test_save_uploads
        .last()
        .cloned()
        .expect("recorded host upload");
    assert_eq!(
        recorded["relPath"].as_str(),
        Some("Desktop\\2026-12-09 15.00.00.png")
    );

    let op = rt.state.media.captures_ui.save_uploads[0].op();
    rt.update(|st, tx| {
        st.capture_save_edit_replied(
            op,
            Ok(exo_rpc::CaptureSaveEditReply {
                ok: true,
                message: None,
                item: Some(CaptureItemDto {
                    id: "fedcba9876543210".into(),
                    kind: "screenshot".into(),
                    game: String::new(),
                    name: "2026-12-09 15.00.00 edited".into(),
                    rel_path: "Desktop\\2026-12-09 15.00.00 edited.png".into(),
                    size_bytes: 12_345,
                    ..Default::default()
                }),
                token: None,
            }),
            Some(tx),
        );
    });
    settle(&mut rt);

    let (dirty_after, orig_id, orig_rel) = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => (
            ed.is_dirty(),
            ed.original_item_id.clone(),
            ed.original_rel_path.clone(),
        ),
        _ => panic!("editor should remain open after Save"),
    };
    assert!(!dirty_after, "connected Save must reset dirty state");
    assert_eq!(orig_id, "0123456789abcdef");
    assert_eq!(orig_rel, "Desktop\\2026-12-09 15.00.00.png");

    let save_label = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-editor-save"))
        .and_then(|e| e.label);
    assert_eq!(
        rt.state
            .answers
            .get("cap-editor-save")
            .map(exo_kit::Answer::words),
        Some("Saved")
    );
    assert_eq!(save_label.as_deref(), Some("Saved"));
    let status_clean = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-editor-status"))
        .and_then(|e| e.text)
        .unwrap_or_default();
    assert_eq!(status_clean, "Saved · Copied");

    let (dx, dy) = rt.find("cap-editor-done").expect("Done button");
    rt.pointer_down(dx, dy);
    rt.pointer_up(dx, dy);
    settle(&mut rt);
    assert!(
        !rt.state.snip_editor_open(),
        "Done after Save must close cleanly without writing a duplicate"
    );

    let mut sa = state_with_capture_folder(&dir);
    sa.apply_capture_saved(exo_rpc::CaptureSavedEvent {
        name: "2026-12-09 15.00.00".into(),
        id: Some("0123456789abcdef".into()),
        kind: "snip".into(),
        game: String::new(),
        rel_path: Some("Desktop\\2026-12-09 15.00.00.png".into()),
        in_game: false,
        saved_at: None,
        size_bytes: orig_bytes.len() as u64,
    });
    let mut rt_sa = runtime(sa, (1280, 720));
    settle_capture_decode(&mut rt_sa);
    let r1 = rect(&rt_sa, "cap-editor-canvas-stage");
    rt_sa.pointer_down(r1[0] + 30.0, r1[1] + 30.0);
    rt_sa.pointer_move(r1[0] + 100.0, r1[1] + 80.0);
    rt_sa.pointer_up(r1[0] + 100.0, r1[1] + 80.0);
    settle(&mut rt_sa);
    let (sx, sy) = rt_sa.find("cap-editor-save").expect("Save button");
    rt_sa.pointer_down(sx, sy);
    rt_sa.pointer_up(sx, sy);
    settle(&mut rt_sa);
    finish_save_work(&mut rt_sa);
    assert!(
        dir.join("Desktop")
            .join("2026-12-09 15.00.00 edited.png")
            .is_file()
    );

    rt_sa.pointer_down(r1[0] + 120.0, r1[1] + 40.0);
    rt_sa.pointer_move(r1[0] + 180.0, r1[1] + 110.0);
    rt_sa.pointer_up(r1[0] + 180.0, r1[1] + 110.0);
    settle(&mut rt_sa);
    let (sx2, sy2) = rt_sa.find("cap-editor-save").expect("Save button 2");
    rt_sa.pointer_down(sx2, sy2);
    rt_sa.pointer_up(sx2, sy2);
    settle(&mut rt_sa);
    finish_save_work(&mut rt_sa);
    assert!(
        dir.join("Desktop")
            .join("2026-12-09 15.00.00 edited 2.png")
            .is_file(),
        "second save after further edits must create edited 2.png"
    );
    assert!(
        !dir.join("Desktop")
            .join("2026-12-09 15.00.00 edited edited.png")
            .exists(),
        "must never create edited edited.png"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn held_ctrl_s_saves_once_and_a_late_reply_never_touches_a_reopened_editor() {
    let dir = temp_capture_dir("save-reentry");
    let first = dir.join("Desktop").join("first.png");
    let second = dir.join("Desktop").join("second.png");
    let b1 = write_solid_png(&first, 240, 160, [30, 90, 160, 255]);
    let b2 = write_solid_png(&second, 240, 160, [160, 60, 40, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Connected;
    let mut rt = runtime(s, (1280, 720));

    rt.update({
        let sz = b1.len() as u64;
        move |st, _| {
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "first".into(),
                id: Some("save-first".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\first.png".into()),
                in_game: false,
                saved_at: None,
                size_bytes: sz,
            });
        }
    });
    settle_capture_decode(&mut rt);
    let stage = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage[0] + 20.0, stage[1] + 20.0);
    rt.pointer_move(stage[0] + 90.0, stage[1] + 70.0);
    rt.pointer_up(stage[0] + 90.0, stage[1] + 70.0);
    settle(&mut rt);

    let ctrl_s = rune::KeyEvent {
        key: rune::Key::Text("s".into()),
        mods: rune::Mods {
            ctrl: true,
            ..Default::default()
        },
    };
    rt.key(ctrl_s.clone());
    for _ in 0..6 {
        rt.repeat_key(ctrl_s.clone());
    }
    // A second distinct Ctrl+S while saving is already in flight must also be rejected.
    rt.key(ctrl_s.clone());
    settle(&mut rt);
    assert_eq!(
        rt.state.media.captures_ui.save_gen, 1,
        "holding Ctrl+S must start exactly one save"
    );
    assert!(matches!(
        rt.state.media.captures_ui.overlay,
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) if ed.saving
    ));
    assert!(
        rt.state.media.captures_ui.save_jobs.len() <= 1,
        "key repeats must not queue extra exports"
    );

    finish_save_work(&mut rt);
    assert_eq!(
        rt.state.media.captures_ui.test_save_uploads.len(),
        1,
        "a held Ctrl+S must not upload the PNG more than once"
    );
    let stale_op = rt.state.media.captures_ui.save_uploads[0].op();

    // The save is still in flight, so Escape is a leave attempt too: it asks
    // instead of dropping the editor under an unanswered save.
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-discard");
    assert!(!rt.state.snip_editor_open());

    rt.update({
        let sz = b2.len() as u64;
        move |st, _| {
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "second".into(),
                id: Some("save-second".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\second.png".into()),
                in_game: false,
                saved_at: None,
                size_bytes: sz,
            });
        }
    });
    settle_capture_decode(&mut rt);
    let stage2 = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage2[0] + 30.0, stage2[1] + 30.0);
    rt.pointer_move(stage2[0] + 100.0, stage2[1] + 80.0);
    rt.pointer_up(stage2[0] + 100.0, stage2[1] + 80.0);
    settle(&mut rt);
    let annotations_before = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.annotations_len(),
        _ => panic!("second editor must be open"),
    };

    rt.update(move |st, tx| {
        st.capture_save_edit_replied(
            stale_op,
            Ok(exo_rpc::CaptureSaveEditReply {
                ok: true,
                message: None,
                item: Some(CaptureItemDto {
                    id: "first-edited".into(),
                    kind: "screenshot".into(),
                    game: String::new(),
                    name: "first edited".into(),
                    rel_path: r"Desktop\first edited.png".into(),
                    size_bytes: 100,
                    ..Default::default()
                }),
                token: None,
            }),
            Some(tx),
        );
    });
    settle(&mut rt);

    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert_eq!(
                ed.item.name, "second",
                "a stale reply must not rename the editor"
            );
            assert!(
                ed.is_dirty(),
                "a stale reply must not clear a newer editor's unsaved edits"
            );
            assert_eq!(ed.annotations_len(), annotations_before);
            assert!(!ed.saving);
            assert!(
                ed.saved_edited_path.is_none(),
                "a stale reply must not mark the newer editor as saved"
            );
        }
        _ => panic!("the newer editor must still be open"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_done_reply_from_a_closed_editor_never_closes_a_newer_one() {
    let dir = temp_capture_dir("done-stale");
    let shot = dir.join("Desktop").join("done.png");
    let bytes = write_solid_png(&shot, 240, 160, [60, 110, 60, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Connected;
    let mut rt = runtime(s, (1280, 720));

    fn open_snip(st: &mut AppState, sz: u64) {
        st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
            name: "done".into(),
            id: Some("done-snip".into()),
            kind: "snip".into(),
            game: String::new(),
            rel_path: Some(r"Desktop\done.png".into()),
            in_game: false,
            saved_at: None,
            size_bytes: sz,
        });
    }
    let sz = bytes.len() as u64;
    rt.update(move |st, _| open_snip(st, sz));
    settle_capture_decode(&mut rt);
    let stage = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage[0] + 20.0, stage[1] + 20.0);
    rt.pointer_move(stage[0] + 80.0, stage[1] + 60.0);
    rt.pointer_up(stage[0] + 80.0, stage[1] + 60.0);
    settle(&mut rt);

    rt.key(rune::Key::Enter.into());
    settle(&mut rt);
    assert!(
        matches!(
            rt.state.media.captures_ui.overlay,
            Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) if ed.saving
        ),
        "Done must start the save instead of closing first"
    );
    finish_save_work(&mut rt);
    let done_op = rt.state.media.captures_ui.save_uploads[0].op();

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(
        rt.presented("cap-editor-replace-prompt").is_some(),
        "Escape while a save is in flight asks the one question"
    );
    click_element(&mut rt, "cap-editor-replace-discard");
    assert!(
        !rt.state.snip_editor_open(),
        "Discard & close leaves the editor while the save is in flight"
    );

    rt.update(move |st, _| open_snip(st, sz));
    settle_capture_decode(&mut rt);
    let stage2 = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage2[0] + 30.0, stage2[1] + 30.0);
    rt.pointer_move(stage2[0] + 110.0, stage2[1] + 90.0);
    rt.pointer_up(stage2[0] + 110.0, stage2[1] + 90.0);
    settle(&mut rt);

    rt.update(move |st, tx| {
        st.capture_save_edit_replied(
            done_op,
            Ok(exo_rpc::CaptureSaveEditReply {
                ok: true,
                message: None,
                item: Some(CaptureItemDto {
                    id: "done-edited".into(),
                    kind: "screenshot".into(),
                    game: String::new(),
                    name: "done edited".into(),
                    rel_path: r"Desktop\done edited.png".into(),
                    size_bytes: 100,
                    ..Default::default()
                }),
                token: None,
            }),
            Some(tx),
        );
    });
    settle(&mut rt);
    assert!(
        rt.state.snip_editor_open(),
        "an old Done reply must never close the newer editor"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(ed.is_dirty(), "the newer editor's edits must survive");
        }
        _ => panic!("newer editor missing"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_save_exports_and_encodes_on_the_worker_so_the_editor_stays_responsive() {
    let dir = temp_capture_dir("save-async");
    let shot = dir.join("Desktop").join("big.png");
    let bytes = write_solid_png(&shot, 2560, 1440, [20, 120, 200, 255]);
    let s = state_with_capture_folder(&dir);
    assert_eq!(s.status, crate::state::HostStatus::Standalone);
    let mut rt = runtime(s, (1280, 720));
    rt.update({
        let sz = bytes.len() as u64;
        move |st, _| {
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "big".into(),
                id: Some("async-snip".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\big.png".into()),
                in_game: false,
                saved_at: None,
                size_bytes: sz,
            });
        }
    });
    settle_capture_decode(&mut rt);
    let stage = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage[0] + 30.0, stage[1] + 30.0);
    rt.pointer_move(stage[0] + 140.0, stage[1] + 100.0);
    rt.pointer_up(stage[0] + 140.0, stage[1] + 100.0);
    settle(&mut rt);

    let out = dir.join("Desktop").join("big edited.png");
    assert!(!out.exists());
    let ctrl_s = rune::KeyEvent {
        key: rune::Key::Text("s".into()),
        mods: rune::Mods {
            ctrl: true,
            ..Default::default()
        },
    };
    rt.key(ctrl_s);
    settle(&mut rt);
    assert!(
        matches!(
            rt.state.media.captures_ui.overlay,
            Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) if ed.saving
        ),
        "the save must still be in flight right after the key press"
    );
    assert!(
        !out.exists(),
        "export and PNG encoding must run off the UI thread, not inside the key press"
    );
    let saved_now = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-editor-save"))
        .and_then(|e| e.label);
    assert_eq!(saved_now.as_deref(), Some("Saving…"));

    rt.key(rune::Key::Text("c".into()).into());
    settle(&mut rt);
    let tool = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.tool,
        _ => panic!("editor missing"),
    };
    assert_eq!(
        tool,
        crate::captures_viewer::SnipTool::Crop,
        "the editor must keep responding while the save worker runs"
    );

    finish_save_work(&mut rt);
    assert!(
        out.is_file(),
        "the worker's PNG must land beside the original"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(!ed.saving);
            assert!(!ed.is_dirty(), "a finished save must reset dirty state");
            assert!(ed.saved_edited_path.is_some());
        }
        _ => panic!("editor missing after save"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_worker_failure_reports_error_and_keeps_dirty_edits_intact() {
    let dir = temp_capture_dir("save-worker-fail");
    let shot = dir.join("Desktop").join("fail.png");
    let bytes = write_solid_png(&shot, 240, 160, [80, 40, 120, 255]);
    let s = state_with_capture_folder(&dir);
    let mut rt = runtime(s, (1280, 720));
    rt.update({
        let sz = bytes.len() as u64;
        move |st, _| {
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "fail".into(),
                id: Some("fail-snip".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\fail.png".into()),
                in_game: false,
                saved_at: None,
                size_bytes: sz,
            });
        }
    });
    settle_capture_decode(&mut rt);
    let stage = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage[0] + 20.0, stage[1] + 20.0);
    rt.pointer_move(stage[0] + 100.0, stage[1] + 80.0);
    rt.pointer_up(stage[0] + 100.0, stage[1] + 80.0);
    settle(&mut rt);
    let annotations_before = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.annotations_len(),
        _ => panic!("editor missing"),
    };

    rt.update(|st, _| st.install_dead_save_worker_in_tests());
    let (sx, sy) = rt.find("cap-editor-save").expect("Save button");
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    settle(&mut rt);

    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(!ed.saving, "worker failure must clear saving state");
            assert!(ed.is_dirty(), "worker failure must keep dirty edits intact");
            assert_eq!(ed.annotations_len(), annotations_before);
        }
        _ => panic!("editor must stay open after worker failure"),
    }
    assert!(
        rt.state
            .answers
            .get("cap-editor-save")
            .and_then(exo_kit::Answer::reason)
            .is_some(),
        "worker failure must reach Save"
    );

    // Dead worker was cleared, so a subsequent save spawns a fresh worker and succeeds.
    let (sx2, sy2) = rt.find("cap-editor-save").expect("Save button retry");
    rt.pointer_down(sx2, sy2);
    rt.pointer_up(sx2, sy2);
    settle(&mut rt);
    finish_save_work(&mut rt);
    assert!(dir.join("Desktop").join("fail edited.png").is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn large_connected_save_uploads_chunks_sequentially_with_token() {
    let dir = temp_capture_dir("save-chunks");
    let shot = dir.join("Desktop").join("noisy.png");
    // Build a noisy 1024x1024 PNG (> 400 KB) so SAVE_EDIT_CHUNK_BYTES (384 KB) splits into >= 2 chunks.
    let mut rgba = vec![0u8; 1024 * 1024 * 4];
    let mut seed: u32 = 0x1234_5678;
    for px in rgba.as_chunks_mut::<4>().0 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        px[0] = (seed >> 24) as u8;
        px[1] = (seed >> 16) as u8;
        px[2] = (seed >> 8) as u8;
        px[3] = 255;
    }
    let png = rune::encode_png_rgba8(1024, 1024, &rgba).expect("encode noisy png");
    assert!(png.len() > 384 * 1024, "test PNG must span multiple chunks");
    std::fs::create_dir_all(shot.parent().unwrap()).unwrap();
    std::fs::write(&shot, &png).unwrap();

    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Connected;
    let mut rt = runtime(s, (1280, 720));
    rt.update({
        let sz = png.len() as u64;
        move |st, _| {
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "noisy".into(),
                id: Some("noisy-id".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some(r"Desktop\noisy.png".into()),
                in_game: false,
                saved_at: None,
                size_bytes: sz,
            });
        }
    });
    settle_capture_decode(&mut rt);
    let stage = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage[0] + 20.0, stage[1] + 20.0);
    rt.pointer_move(stage[0] + 90.0, stage[1] + 60.0);
    rt.pointer_up(stage[0] + 90.0, stage[1] + 60.0);
    settle(&mut rt);

    let (sx, sy) = rt.find("cap-editor-save").expect("Save button");
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    settle(&mut rt);
    finish_save_work(&mut rt);

    assert_eq!(
        rt.state.media.captures_ui.test_save_uploads.len(),
        1,
        "only chunk 0 may be sent before the host replies with a token"
    );
    let first_chunk = &rt.state.media.captures_ui.test_save_uploads[0];
    let total_chunks = first_chunk["totalChunks"].as_u64().expect("totalChunks");
    assert!(total_chunks >= 2, "must split into multiple chunks");
    assert_eq!(first_chunk["chunkIndex"].as_u64(), Some(0));
    let op = rt.state.media.captures_ui.save_uploads[0].op();

    for idx in 0..total_chunks {
        let is_last = idx + 1 == total_chunks;
        rt.update(move |st, tx| {
            st.capture_save_edit_replied(
                op,
                Ok(exo_rpc::CaptureSaveEditReply {
                    ok: true,
                    message: None,
                    item: is_last.then(|| CaptureItemDto {
                        id: "noisy-edited".into(),
                        kind: "screenshot".into(),
                        game: String::new(),
                        name: "noisy edited".into(),
                        rel_path: r"Desktop\noisy edited.png".into(),
                        size_bytes: 100,
                        ..Default::default()
                    }),
                    token: (!is_last).then(|| "0123456789abcdef0123456789abcdef".into()),
                }),
                Some(tx),
            );
        });
        settle(&mut rt);
    }

    assert_eq!(
        rt.state.media.captures_ui.test_save_uploads.len(),
        total_chunks as usize,
        "every chunk must upload sequentially in order"
    );
    let last_chunk = rt.state.media.captures_ui.test_save_uploads.last().unwrap();
    assert_eq!(
        last_chunk["token"].as_str(),
        Some("0123456789abcdef0123456789abcdef")
    );
    assert_eq!(last_chunk["id"].as_str(), Some("noisy-id"));
    assert!(matches!(
        rt.state.media.captures_ui.overlay,
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) if !ed.saving && !ed.is_dirty()
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn decode_worker_channel_failure_shows_on_stage_error_instead_of_hanging() {
    let dir = temp_capture_dir("decode-fail");
    let shot = dir.join("Desktop").join("shot.png");
    let bytes = write_solid_png(&shot, 240, 160, [40, 90, 140, 255]);
    let mut s = state_with_capture_folder(&dir);
    let dto = CaptureItemDto {
        id: "shot-1".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "shot".into(),
        duration_ms: None,
        saved_at: String::new(),
        size_bytes: bytes.len() as u64,
        thumb: None,
        rel_path: r"Desktop\shot.png".into(),
    };
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        latest: Some(dto.clone()),
        items: vec![dto],
        total: 1,
        clips: 0,
        screenshots: 1,
        total_bytes: bytes.len() as u64,
        ..Default::default()
    });
    s.install_dead_decode_worker_in_tests();
    s.capture_open("shot-1");
    let mut rt = runtime(s, (1280, 720));
    settle(&mut rt);

    assert!(
        rt.presented("cap-viewer-error-text").is_some(),
        "a failed decode channel must display an on-stage error message"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => {
            assert!(!v.decoding, "decoding must not remain pending forever");
            assert!(v.decode_error.is_some());
        }
        _ => panic!("viewer missing"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pointer_double_click_confirms_delete_without_third_click_and_viewer_delete_activates_on_return()
{
    // Note C: two deliberate pointer clicks on Delete confirm on the second
    // click even under 250ms (no artificial third click needed).
    let mut rt = runtime(filled(), (1280, 720));
    let first_id = item(0).id;
    let del_key = AppState::capture_delete_confirm_key(&first_id);
    let (dx, dy) = rt.find("captures-delete").expect("hero Delete button");
    rt.pointer_down(dx, dy);
    rt.pointer_up(dx, dy);
    settle(&mut rt);
    assert!(
        rt.state.is_confirm_armed(&del_key),
        "first pointer click must arm delete"
    );
    let (dx2, dy2) = rt
        .find("captures-delete")
        .expect("armed hero Delete button");
    rt.pointer_down(dx2, dy2);
    rt.pointer_up(dx2, dy2);
    settle(&mut rt);
    assert!(
        rt.presented(&format!("cap-tile-{first_id}")).is_none(),
        "second distinct pointer click must confirm delete immediately without waiting 250ms"
    );

    // Note D: normal-width (1280x720) Capture Viewer Delete button activates
    // on Return (Tab+Enter), while held Return repeat never confirms.
    let mut sv = filled();
    let target_id = item(0).id;
    sv.capture_open(&target_id);
    let mut rt_v = runtime(sv, (1280, 720));
    assert!(
        rt_v.find("cap-viewer-delete").is_some(),
        "normal-width viewer Delete button must render"
    );
    rt_v.update(|_, tx| tx.focus("cap-viewer-delete", false));
    settle(&mut rt_v);

    rt_v.key(rune::Key::Enter.into());
    settle(&mut rt_v);
    assert!(
        rt_v.state
            .is_confirm_armed(&AppState::capture_delete_confirm_key(&target_id)),
        "Enter on focused normal-width viewer Delete button must arm delete"
    );
    rt_v.repeat_key(rune::Key::Enter.into());
    settle(&mut rt_v);
    assert!(
        rt_v.state
            .media
            .captures_ui
            .list
            .as_ref()
            .unwrap()
            .items
            .iter()
            .any(|it| it.id == target_id),
        "held Enter repeat on focused Delete button must not confirm delete"
    );

    rt_v.key(rune::Key::Enter.into());
    settle(&mut rt_v);
    assert!(
        rt_v.state
            .media
            .captures_ui
            .list
            .as_ref()
            .unwrap()
            .items
            .iter()
            .all(|it| it.id != target_id),
        "second Enter on focused normal-width viewer Delete button must confirm delete"
    );
}

#[test]
fn resolve_capture_path_rejects_absolute_and_traversal_paths() {
    let dir = temp_capture_dir("rel-path-guard");
    let s = state_with_capture_folder(&dir);
    for bad in [
        "C:\\Windows\\win.ini",
        "\\\\server\\share\\x.png",
        "/etc/passwd",
        "..\\outside.png",
        "Desktop\\..\\outside.png",
        "Desktop\\shot.png:evil",
        "Desktop\\trailing.",
    ] {
        let dto = CaptureItemDto {
            rel_path: bad.into(),
            ..Default::default()
        };
        assert!(
            crate::captures_viewer::resolve_capture_path(&s, &dto).is_none(),
            "must reject unsafe rel_path: {bad}"
        );
    }
    let ok = CaptureItemDto {
        rel_path: "Desktop\\safe.png".into(),
        ..Default::default()
    };
    assert_eq!(
        crate::captures_viewer::resolve_capture_path(&s, &ok),
        Some(dir.join("Desktop\\safe.png"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delete_key_repeat_held_key_rapid_double_tap_and_blur_never_delete() {
    let mut rt = runtime(filled(), (1280, 720));
    let first_id = item(0).id;
    let focus_tile = first_id.clone();
    rt.update(move |_, tx| tx.focus(format!("cap-tile-{focus_tile}"), false));
    settle(&mut rt);

    rt.key(rune::Key::Delete.into());
    settle(&mut rt);
    assert!(
        rt.state
            .is_confirm_armed(&AppState::capture_delete_confirm_key(&first_id))
    );
    assert!(rt.presented(&format!("cap-tile-{first_id}")).is_some());

    for _ in 0..5 {
        rt.repeat_key(rune::Key::Delete.into());
        settle(&mut rt);
    }
    assert!(
        rt.presented(&format!("cap-tile-{first_id}")).is_some(),
        "key repeats must never confirm delete"
    );

    advance_confirm_dwell(&mut rt);
    rt.key(rune::Key::Delete.into());
    settle(&mut rt);
    assert!(
        rt.presented(&format!("cap-tile-{first_id}")).is_some(),
        "second Delete without key-up must never confirm delete"
    );

    rt.update(|s, _| s.set_window_focused(false));
    settle(&mut rt);
    assert!(
        !rt.state
            .is_confirm_armed(&AppState::capture_delete_confirm_key(&first_id)),
        "window blur must disarm delete confirm"
    );
    rt.update(|s, _| s.set_window_focused(true));
    settle(&mut rt);

    rt.key(rune::Key::Delete.into());
    rt.key_up(rune::Key::Delete.into());
    rt.key(rune::Key::Delete.into());
    settle(&mut rt);
    assert!(
        rt.presented(&format!("cap-tile-{first_id}")).is_some(),
        "rapid double-tap under 250ms dwell must not confirm delete"
    );

    rt.key_up(rune::Key::Delete.into());
    advance_confirm_dwell(&mut rt);
    rt.key(rune::Key::Delete.into());
    settle(&mut rt);
    assert!(
        rt.presented(&format!("cap-tile-{first_id}")).is_none(),
        "distinct press after key-up and dwell must delete"
    );

    let second_id = item(1).id;
    let mut s_rollback = filled();
    s_rollback.status = crate::state::HostStatus::Connected;
    let removed = s_rollback.remove_capture_locally(&second_id);
    assert!(
        s_rollback
            .media
            .captures_ui
            .list
            .as_ref()
            .unwrap()
            .items
            .iter()
            .all(|it| it.id != second_id)
    );
    s_rollback.capture_delete_settled(
        Some(ActionResult {
            ok: false,
            message: Some("File is locked.".into()),
            ..Default::default()
        }),
        "fallback",
        removed,
    );
    assert!(
        s_rollback
            .media
            .captures_ui
            .list
            .as_ref()
            .unwrap()
            .items
            .iter()
            .any(|it| it.id == second_id),
        "failed host delete must roll back the optimistically removed capture"
    );

    let dir = temp_capture_dir("empty-id-del");
    let snip_path = dir.join("Desktop").join("noid.png");
    let bytes = write_solid_png(&snip_path, 120, 80, [50, 50, 50, 255]);
    let mut s_noid = state_with_capture_folder(&dir);
    s_noid.apply_capture_saved(exo_rpc::CaptureSavedEvent {
        name: "noid".into(),
        id: None,
        kind: "snip".into(),
        game: String::new(),
        rel_path: Some("Desktop\\noid.png".into()),
        in_game: false,
        saved_at: None,
        size_bytes: bytes.len() as u64,
    });
    let mut rt_noid = runtime(s_noid, (1280, 720));
    settle_capture_decode(&mut rt_noid);
    rt_noid.key(rune::Key::Delete.into());
    rt_noid.key_up(rune::Key::Delete.into());
    advance_confirm_dwell(&mut rt_noid);
    rt_noid.key(rune::Key::Delete.into());
    settle(&mut rt_noid);
    assert!(
        rt_noid.state.snip_editor_open(),
        "editor delete with empty item id must not silently close without deleting"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn focused_button_enter_space_precedence_and_no_global_shortcut_leak() {
    let dir = temp_capture_dir("kbd-precedence");
    let snip_path = dir.join("Desktop").join("kbd.png");
    let bytes = write_solid_png(&snip_path, 320, 200, [80, 120, 160, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.apply_capture_saved(exo_rpc::CaptureSavedEvent {
        name: "kbd".into(),
        id: Some("kbd-snip-1".into()),
        kind: "snip".into(),
        game: String::new(),
        rel_path: Some("Desktop\\kbd.png".into()),
        in_game: false,
        saved_at: None,
        size_bytes: bytes.len() as u64,
    });
    let mut rt = runtime(s, (1280, 720));
    settle_capture_decode(&mut rt);

    rt.update(|_, tx| tx.focus("cap-editor-tool-crop", true));
    settle(&mut rt);
    rt.key(rune::Key::Enter.into());
    settle(&mut rt);
    assert!(
        rt.state.snip_editor_open(),
        "Enter on focused Crop button must activate Crop, not close via Done"
    );
    let tool = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.tool,
        _ => panic!("editor missing"),
    };
    assert_eq!(tool, crate::captures_viewer::SnipTool::Crop);

    rt.key(rune::KeyEvent {
        key: rune::Key::Text("p".into()),
        mods: rune::Mods {
            shift: true,
            ..Default::default()
        },
    });
    settle(&mut rt);
    let tool_after_shift = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.tool,
        _ => panic!("editor missing"),
    };
    assert_eq!(
        tool_after_shift,
        crate::captures_viewer::SnipTool::Crop,
        "Shift+P must not trigger single-letter Pen shortcut"
    );

    rt.key(rune::Key::Text("?".into()).into());
    rt.key(rune::Key::Text("/".into()).into());
    settle(&mut rt);
    assert!(!rt.state.chrome.shortcuts_open, "? must not leak to shell");
    assert!(!rt.state.palette_open, "/ must not leak to shell");

    rt.update(|st, tx| {
        let ev_k = rune::KeyEvent {
            key: rune::Key::Command('k'),
            mods: rune::Mods {
                ctrl: true,
                ..Default::default()
            },
        };
        let ev_2 = rune::KeyEvent {
            key: rune::Key::Command('2'),
            mods: rune::Mods {
                ctrl: true,
                ..Default::default()
            },
        };
        let _ = crate::on_key(st, &ev_k, tx);
        let _ = crate::on_key(st, &ev_2, tx);
    });
    settle(&mut rt);
    assert!(
        !rt.state.palette_open,
        "Ctrl+K must not open palette over editor"
    );
    assert_eq!(
        rt.state.room,
        Room::Library,
        "Ctrl+2 must not switch room behind editor"
    );

    rt.update(|_, tx| tx.focus("cap-editor", false));
    settle(&mut rt);
    rt.key(rune::Key::Enter.into());
    settle(&mut rt);
    assert!(
        !rt.state.snip_editor_open(),
        "Enter on container itself must trigger Done"
    );

    let mut sv = filled();
    let clip_id = item(0).id;
    sv.capture_open(&clip_id);
    let mut rt_v = runtime(sv, (1280, 720));
    rt_v.update(|_, tx| tx.focus("cap-viewer-close", true));
    settle(&mut rt_v);
    rt_v.key(rune::Key::Text(" ".into()).into());
    settle(&mut rt_v);
    assert!(
        !rt_v.state.capture_viewer_open(),
        "Space on focused Close button must press Close, not toggle play/pause"
    );

    let mut rt_list = runtime(filled(), (1280, 720));
    rt_list.update(|_, tx| tx.focus("captures-delete", true));
    settle(&mut rt_list);
    rt_list.key(rune::Key::Enter.into());
    settle(&mut rt_list);
    assert!(
        !rt_list.state.capture_viewer_open(),
        "Enter on focused Delete button in All captures must arm Delete, not open viewer"
    );
    assert!(
        rt_list
            .state
            .is_confirm_armed(&AppState::capture_delete_confirm_key(&item(0).id))
    );

    rt_list.update(|st, _| {
        st.capture_open(&item(0).id);
        st.switch_room(Room::Discord);
    });
    settle(&mut rt_list);
    assert!(
        !rt_list.state.capture_overlay_open(),
        "switch_room must close capture overlay cleanly"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snip_unfocused_activates_window_guards_dirty_dialog_and_z_order_escape() {
    let dir = temp_capture_dir("snip-focus-guards");
    let p1 = dir.join("Desktop").join("s1.png");
    let p2 = dir.join("Desktop").join("s2.png");
    let b1 = write_solid_png(&p1, 200, 120, [20, 120, 200, 255]);
    let b2 = write_solid_png(&p2, 200, 120, [200, 60, 40, 255]);

    let mut s = state_with_capture_folder(&dir);
    s.chrome.window_focused = false;
    s.any_game_running = false;
    s.apply_capture_saved(exo_rpc::CaptureSavedEvent {
        name: "s1".into(),
        id: Some("id-s1".into()),
        kind: "snip".into(),
        game: String::new(),
        rel_path: Some("Desktop\\s1.png".into()),
        in_game: false,
        saved_at: Some("2026-12-09T12:00:00.0000000Z".into()),
        size_bytes: b1.len() as u64,
    });
    push_library_capture(
        &mut s,
        CaptureItemDto {
            id: "id-s1".into(),
            kind: "screenshot".into(),
            name: "s1".into(),
            saved_at: "2026-12-09T12:00:00.0000000Z".into(),
            size_bytes: b1.len() as u64,
            rel_path: "Desktop\\s1.png".into(),
            ..Default::default()
        },
    );
    assert!(
        !s.snip_editor_open(),
        "a desktop snip that arrives while Exo is not in front waits in Captures"
    );

    s.chrome.window_focused = true;
    assert_eq!(s.unseen_capture_count(), 1);
    assert!(s.answers.get("top-capture-btn").is_some());
    s.chrome.window_focused = true;
    let p1 = dir.join("Desktop").join("s1.png");
    s.open_snip_editor(
        CaptureItemDto {
            id: "id-s1".into(),
            kind: "screenshot".into(),
            name: "s1".into(),
            rel_path: r"Desktop\s1.png".into(),
            ..Default::default()
        },
        Some(p1),
        None,
        None,
    );
    let mut rt = runtime(s, (1280, 720));
    settle_capture_decode(&mut rt);
    let stage_r = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage_r[0] + 20.0, stage_r[1] + 20.0);
    rt.pointer_move(stage_r[0] + 80.0, stage_r[1] + 60.0);
    rt.pointer_up(stage_r[0] + 80.0, stage_r[1] + 60.0);
    settle(&mut rt);

    rt.update({
        let sz = b2.len() as u64;
        move |st, _| {
            st.chrome.window_focused = true;
            st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
                name: "s2".into(),
                id: Some("id-s2".into()),
                kind: "snip".into(),
                game: String::new(),
                rel_path: Some("Desktop\\s2.png".into()),
                in_game: false,
                saved_at: Some("2026-12-09T12:01:00.0000000Z".into()),
                size_bytes: sz,
            });
            push_library_capture(
                st,
                CaptureItemDto {
                    id: "id-s2".into(),
                    kind: "screenshot".into(),
                    name: "s2".into(),
                    saved_at: "2026-12-09T12:01:00.0000000Z".into(),
                    size_bytes: sz,
                    rel_path: "Desktop\\s2.png".into(),
                    ..Default::default()
                },
            );
        }
    });
    settle(&mut rt);
    let current_name = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.item.name.clone(),
        _ => String::new(),
    };
    assert_eq!(
        current_name, "s1",
        "new snip must never discard unsaved edits in open dirty editor"
    );
    assert_eq!(rt.state.unseen_capture_count(), 2);
    assert!(rt.presented("notice-stack").is_none());

    rt.update(|st, tx| {
        st.close_capture_overlay(Some(tx));
        st.open_settings();
        st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
            name: "s3".into(),
            id: Some("id-s3".into()),
            kind: "snip".into(),
            game: String::new(),
            rel_path: Some("Desktop\\s2.png".into()),
            in_game: false,
            saved_at: Some("2026-12-09T12:02:00.0000000Z".into()),
            size_bytes: b2.len() as u64,
        });
        push_library_capture(
            st,
            CaptureItemDto {
                id: "id-s3".into(),
                kind: "screenshot".into(),
                name: "s3".into(),
                saved_at: "2026-12-09T12:02:00.0000000Z".into(),
                size_bytes: b2.len() as u64,
                rel_path: "Desktop\\s2.png".into(),
                ..Default::default()
            },
        );
    });
    settle(&mut rt);
    assert!(
        !rt.state.snip_editor_open(),
        "snip must defer when Settings dialog is open"
    );
    assert_eq!(rt.state.unseen_capture_count(), 3);

    rt.update(|st, _| st.set_window_focused(true));
    settle(&mut rt);
    assert!(
        !rt.state.snip_editor_open(),
        "a refocus never opens a capture that arrived behind a modal"
    );

    rt.update(|st, _| {
        st.open_snip_editor(
            CaptureItemDto {
                id: "z-test".into(),
                kind: "screenshot".into(),
                name: "z-test".into(),
                ..Default::default()
            },
            None,
            None,
            None,
        );
    });
    settle(&mut rt);
    assert!(rt.state.settings_open && rt.state.snip_editor_open());
    assert!(rt.presented("cap-editor").is_some());
    rt.update(|st, tx| {
        st.dismiss_top_layer_tx(tx);
    });
    settle(&mut rt);
    assert!(
        !rt.state.snip_editor_open() && rt.state.settings_open,
        "Escape must close capture overlay first because it sits above Settings"
    );

    let mut sv = filled();
    sv.capture_open(&item(0).id);
    let mut rt_fs = runtime(sv, (1280, 720));
    rt_fs.update(|st, tx| {
        st.capture_viewer_toggle_fullscreen(tx);
        st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
            name: "s2".into(),
            id: Some("id-s2".into()),
            kind: "snip".into(),
            game: String::new(),
            rel_path: Some("Desktop\\s2.png".into()),
            in_game: false,
            saved_at: None,
            size_bytes: b2.len() as u64,
        });
    });
    settle(&mut rt_fs);
    assert!(
        rt_fs.state.capture_viewer_fullscreen(),
        "new snip must not interrupt fullscreen video viewer"
    );
    assert!(
        !rt_fs.state.snip_editor_open(),
        "a snip that arrived over fullscreen video stays in Captures"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn video_fullscreen_syncs_on_double_click_and_exits_on_slide_switch() {
    let mut sv = filled();
    let clip_id = item(0).id;
    sv.capture_open(&clip_id);
    let mut rt = runtime(sv, (1280, 720));

    let (vx, vy) = rt.find("cap-viewer-video").expect("video stage");
    rt.pointer_down(vx, vy);
    rt.pointer_up(vx, vy);
    rt.pointer_down(vx, vy);
    rt.pointer_up(vx, vy);
    settle(&mut rt);
    assert!(
        rt.state.capture_viewer_fullscreen(),
        "double-clicking video must enter fullscreen via toggle_fullscreen"
    );

    rt.key(rune::Key::Right.into());
    settle(&mut rt);
    rt.key(rune::Key::Right.into());
    settle(&mut rt);
    assert!(
        !rt.state.capture_viewer_fullscreen(),
        "switching from fullscreen video to screenshot must exit fullscreen"
    );
}

#[test]
fn undo_history_bounded_crop_plus_annotate_export_oversized_decode_and_copied_timer() {
    let dir = temp_capture_dir("mem-crop-cap");
    let shot_path = dir.join("Desktop").join("combo.png");
    let bytes = write_solid_png(&shot_path, 400, 300, [30, 60, 120, 255]);

    let mut s = state_with_capture_folder(&dir);
    s.apply_capture_saved(exo_rpc::CaptureSavedEvent {
        name: "combo".into(),
        id: Some("combo-1".into()),
        kind: "snip".into(),
        game: String::new(),
        rel_path: Some("Desktop\\combo.png".into()),
        in_game: false,
        saved_at: None,
        size_bytes: bytes.len() as u64,
    });
    let clipboard = rune::clipboard::memory();
    let mut rt = runtime(s, (1280, 720));
    rt.use_clipboard(&clipboard);
    settle_capture_decode(&mut rt);

    rt.update(|st, _| {
        if let Some(crate::captures_viewer::CaptureOverlay::Editor(ref mut ed)) =
            st.media.captures_ui.overlay
        {
            for i in 0..80 {
                let x = 20.0 + (i % 10) as f32 * 5.0;
                ed.push_annotation_bounded(exo_kit::image_canvas::CanvasAnnotation::Stroke {
                    points: vec![[x, 20.0], [x + 10.0, 30.0]],
                    color: rune::Color {
                        r: 0.96,
                        g: 0.24,
                        b: 0.20,
                        a: 1.0,
                    },
                    width: 4.0,
                });
            }
            assert_eq!(ed.undo_len(), crate::captures_viewer::MAX_UNDO_STEPS);
            assert!(
                ed.canvas.annotations().is_empty(),
                "live ImageCanvasState must not duplicate committed history"
            );
        }
    });

    rt.update(|st, _| {
        if let Some(crate::captures_viewer::CaptureOverlay::Editor(ref mut ed)) =
            st.media.captures_ui.overlay
        {
            ed.set_crop_bounded(Some(exo_kit::image_canvas::CropRect {
                x: 10.0,
                y: 10.0,
                w: 200.0,
                h: 150.0,
            }));
        }
    });
    settle(&mut rt);

    let (cx, cy) = rt.find("cap-editor-copy").expect("Copy button");
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    settle(&mut rt);
    let copied_label = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-editor-copy"))
        .and_then(|e| e.label);
    assert_eq!(copied_label.as_deref(), Some("Copied"));

    rt.update(|st, tx| {
        st.tick_ui(3.0, tx);
        st.capture_viewer_tick(3.0, tx);
    });
    settle(&mut rt);
    let copy_reverted = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-editor-copy"))
        .and_then(|e| e.label);
    assert_eq!(copy_reverted.as_deref(), Some("Copy image"));

    let (dx, dy) = rt.find("cap-editor-done").expect("Done button");
    rt.pointer_down(dx, dy);
    rt.pointer_up(dx, dy);
    settle(&mut rt);
    finish_save_work(&mut rt);

    let edited_bytes = std::fs::read(dir.join("Desktop").join("combo edited.png")).expect("edited");
    let decoded = rune::Pixels::from_png(&edited_bytes).expect("decode crop+annotate png");
    assert_eq!(
        decoded.size(),
        (200, 150),
        "cropped dimensions must be 200x150"
    );
    let has_red = decoded
        .with_rgba(|_, _, rgba| {
            rgba.as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] > 200 && px[1] < 80 && px[2] < 80)
        })
        .unwrap_or(false);
    assert!(has_red, "cropped output PNG must contain drawn red stroke");

    let big_path = dir.join("Desktop").join("huge.png");
    let mut big_hdr = Vec::new();
    big_hdr.extend_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
    big_hdr.extend_from_slice(&13u32.to_be_bytes());
    big_hdr.extend_from_slice(b"IHDR");
    big_hdr.extend_from_slice(&20_000u32.to_be_bytes());
    big_hdr.extend_from_slice(&20_000u32.to_be_bytes());
    big_hdr.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&big_path, &big_hdr).expect("write huge header");

    let mut s_big = state_with_capture_folder(&dir);
    s_big.apply_capture_saved(exo_rpc::CaptureSavedEvent {
        name: "huge".into(),
        id: Some("huge-1".into()),
        kind: "snip".into(),
        game: String::new(),
        rel_path: Some("Desktop\\huge.png".into()),
        in_game: false,
        saved_at: None,
        size_bytes: big_hdr.len() as u64,
    });
    let mut rt_big = runtime(s_big, (1280, 720));
    settle_capture_decode(&mut rt_big);
    let err_text = rt_big
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("cap-editor-error-text"))
        .and_then(|e| e.text)
        .unwrap_or_default();
    assert!(
        err_text.contains("too large"),
        "oversized image must show clear too-large message, got: {err_text}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewer_attaches_and_drops_real_mp4_player_and_ignores_delete_repeat_in_viewer_and_editor() {
    let dir = temp_capture_dir("mp4-player-repeat");
    let mp4_path = dir.join("Rocket League").join("tiny-clip.mp4");
    std::fs::create_dir_all(mp4_path.parent().unwrap()).expect("create mp4 dir");
    let mut mp4 = Vec::new();
    let write_box = |buf: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]| {
        buf.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
        buf.extend_from_slice(kind);
        buf.extend_from_slice(body);
    };
    write_box(&mut mp4, b"ftyp", b"isom\0\0\x02\0isomiso2mp41");
    let mut mvhd = vec![0u8; 100];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&5000u32.to_be_bytes());
    let mut moov = Vec::new();
    write_box(&mut moov, b"mvhd", &mvhd);
    write_box(&mut mp4, b"moov", &moov);
    write_box(&mut mp4, b"mdat", &[0u8; 16]);
    std::fs::write(&mp4_path, &mp4).expect("write tiny mp4");

    let clip = CaptureItemDto {
        id: "real-mp4-0001".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "tiny-clip".into(),
        duration_ms: Some(5_000.0),
        saved_at: "2026-12-09T12:00:00.0000000Z".into(),
        size_bytes: mp4.len() as u64,
        thumb: None,
        rel_path: r"Rocket League\tiny-clip.mp4".into(),
    };
    let mut s = base(true);
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        latest: Some(clip.clone()),
        items: vec![clip],
        total: 1,
        clips: 1,
        screenshots: 0,
        total_bytes: mp4.len() as u64,
        ..Default::default()
    });
    s.capture_open("real-mp4-0001");
    let mut rt = runtime(s, (1280, 720));

    let has_player = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => v.player.is_some(),
        _ => false,
    };
    assert!(has_player, "real mp4 file must attach rune::Player");
    assert!(rt.presented("cap-viewer-video").is_some());

    rt.key(rune::Key::Delete.into());
    settle(&mut rt);
    for _ in 0..4 {
        rt.repeat_key(rune::Key::Delete.into());
        settle(&mut rt);
    }
    assert!(
        rt.state.capture_viewer_open(),
        "repeat_key(Delete) in Viewer must not delete or close"
    );

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(
        !rt.state.capture_viewer_open(),
        "Escape must close viewer and drop Player cleanly"
    );

    let shot_path = dir.join("Desktop").join("rep-snip.png");
    let shot_bytes = write_solid_png(&shot_path, 160, 120, [70, 90, 110, 255]);
    let mut se = state_with_capture_folder(&dir);
    se.apply_capture_saved(exo_rpc::CaptureSavedEvent {
        name: "rep-snip".into(),
        id: Some("rep-snip-1".into()),
        kind: "snip".into(),
        game: String::new(),
        rel_path: Some(r"Desktop\rep-snip.png".into()),
        in_game: false,
        saved_at: None,
        size_bytes: shot_bytes.len() as u64,
    });
    let mut rt_ed = runtime(se, (1280, 720));
    settle_capture_decode(&mut rt_ed);
    rt_ed.key(rune::Key::Delete.into());
    settle(&mut rt_ed);
    for _ in 0..4 {
        rt_ed.repeat_key(rune::Key::Delete.into());
        settle(&mut rt_ed);
    }
    assert!(
        rt_ed.state.snip_editor_open(),
        "repeat_key(Delete) in Snip Editor must not delete or close"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn editor_stroke(rt: &mut Runtime<AppState>) {
    let stage = rect(rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage[0] + 20.0, stage[1] + 20.0);
    rt.pointer_move(stage[0] + 90.0, stage[1] + 70.0);
    rt.pointer_up(stage[0] + 90.0, stage[1] + 70.0);
    settle(rt);
}

fn click_element(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn visit_captures_from_bar(rt: &mut Runtime<AppState>) {
    click_element(rt, "top-capture-btn");
    click_element(rt, "ctx-cap-all");
}

fn saved_event(
    name: &str,
    id: &str,
    kind: &str,
    rel: Option<&str>,
    in_game: bool,
    size: u64,
) -> exo_rpc::CaptureSavedEvent {
    exo_rpc::CaptureSavedEvent {
        name: name.into(),
        id: Some(id.into()),
        kind: kind.into(),
        game: String::new(),
        rel_path: rel.map(str::to_string),
        in_game,
        saved_at: None,
        size_bytes: size,
    }
}

#[test]
fn a_standalone_capture_is_seen_only_when_the_grid_opens_after_music() {
    let mut state = base(true);
    state.media.captures_ui.open = false;
    let mut rt = runtime(state, (1280, 720));
    let mut shot = item(2);
    shot.thumb = None;
    let badge = format!("cap-tile-new-{}", shot.id);
    let saved_at = crate::captures::parse_iso_utc_100ns(&shot.saved_at).unwrap();
    rt.update(move |s, _| push_library_capture(s, shot));
    settle(&mut rt);
    click_element(&mut rt, "nav-music");
    assert_eq!(rt.state.room, Room::Music);
    assert_eq!(rt.state.unseen_capture_count(), 1);
    assert_eq!(rt.state.captures_last_seen_100ns(), None);

    visit_captures_from_bar(&mut rt);
    assert!(rt.presented(&badge).is_some());
    assert_eq!(rt.state.captures_last_seen_100ns(), Some(saved_at));
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);
}

#[tear_pbt::test(runs = 12)]
fn background_screenshots_wait_for_focus_before_advancing_the_watermark() {
    use tear_pbt::prelude::*;
    property(
        r#gen::vec(r#gen::constant_from([true, false]), 1..=4),
        |_, focus| {
            let mut s = empty();
            s.chrome.window_focused = false;
            let mut rt = runtime(s, (1280, 720));
            for (i, focused) in [false, true].into_iter().chain(focus).enumerate() {
                let mut shot = item(2 + i * 3);
                shot.saved_at = format!("2026-12-07T08:00:{i:02}.0000000Z");
                let before = rt.state.captures_last_seen_100ns();
                let after = crate::captures::parse_iso_utc_100ns(&shot.saved_at);
                rt.update(|s, _| {
                    s.set_window_focused(focused);
                    push_library_capture(s, shot);
                });
                settle(&mut rt);
                assert!(rt.presented("captures-view").is_some());
                assert_eq!(
                    rt.state.captures_last_seen_100ns(),
                    if focused { after } else { before },
                    "only a foreground screenshot is seen"
                );
                if !focused {
                    rt.update(|s, _| s.set_window_focused(true));
                    settle(&mut rt);
                    assert_eq!(
                        rt.state.captures_last_seen_100ns(),
                        after,
                        "acknowledge on return"
                    );
                }
            }
        },
    )
    .check();
}

fn push_library_capture(st: &mut AppState, item: CaptureItemDto) {
    let mut items = st
        .media
        .captures_ui
        .list
        .as_ref()
        .map(|l| l.items.clone())
        .unwrap_or_default();
    items.insert(0, item);
    let clips = items.iter().filter(|i| i.kind != "screenshot").count() as u32;
    let screenshots = items.len() as u32 - clips;
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();
    let unseen = items
        .iter()
        .filter(|it| {
            crate::captures::parse_iso_utc_100ns(&it.saved_at)
                .is_some_and(|ts| st.captures_last_seen_100ns().is_none_or(|ls| ts > ls))
        })
        .count();
    st.captures_loaded(
        "all",
        Some(CaptureListReply {
            ok: true,
            present: true,
            latest: items.first().cloned(),
            total: items.len() as u32,
            clips,
            screenshots,
            total_bytes,
            items,
            ..Default::default()
        }),
    );
    st.set_test_host_unseen_count(unseen);
}

#[test]
fn a_settled_save_clears_the_replace_prompt_and_wait_even_when_the_revision_moved() {
    let dir = temp_capture_dir("settled-prompt");
    let one = dir.join("Desktop").join("one.png");
    let b1 = write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    let mut rt = runtime(s, (1280, 720));

    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "one",
            "one-id",
            "snip",
            Some(r"Desktop\one.png"),
            false,
            b1.len() as u64,
        ))
    });
    settle_capture_decode(&mut rt);
    editor_stroke(&mut rt);
    click_element(&mut rt, "nav-music");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());

    click_element(&mut rt, "cap-editor-replace-save");
    assert!(
        matches!(
            rt.state.media.captures_ui.overlay,
            Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) if ed.saving
        ),
        "Save & leave must start a save"
    );
    // The user keeps drawing while the save runs: the revision the save
    // captured is no longer the editor's, so it cannot apply.
    editor_stroke(&mut rt);
    assert!(rt.state.media.captures_ui.open_pending_after_save.is_some());

    finish_save_work(&mut rt);
    assert!(
        dir.join("Desktop").join("one edited.png").is_file(),
        "the save itself must still write the edited PNG"
    );
    assert!(
        !rt.state.media.captures_ui.prompt_open(),
        "a settled save must not leave the prompt claiming unsaved edits"
    );
    assert!(
        rt.state.media.captures_ui.open_pending_after_save.is_none(),
        "a settled save must clear the waiting-to-open marker"
    );
    assert_eq!(rt.state.room, Room::Library);
    assert!(rt.state.snip_editor_open());

    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn done_on_an_editor_without_a_resolvable_file_keeps_it_open_and_says_why() {
    let dir = temp_capture_dir("no-source-done");
    let shot = dir.join("Desktop").join("away.png");
    write_solid_png(&shot, 220, 150, [40, 120, 90, 255]);
    let decoded = match crate::captures_viewer::decode_capture_image_checked(&shot) {
        crate::captures_viewer::DecodeOutcome::Ok(decoded) => decoded,
        _ => panic!("decode the fixture"),
    };
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    let mut rt = runtime(s, (1280, 720));
    let item = CaptureItemDto {
        id: "no-file".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "away".into(),
        rel_path: String::new(),
        ..Default::default()
    };
    rt.update(move |st, _| st.open_snip_editor(item, None, Some(decoded), None));
    settle(&mut rt);
    editor_stroke(&mut rt);

    click_element(&mut rt, "cap-editor-done");
    finish_save_work(&mut rt);

    assert!(
        rt.state.snip_editor_open(),
        "Done must not close an editor whose save wrote nothing"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(
                ed.is_dirty(),
                "the annotations must stay dirty and recoverable"
            );
        }
        _ => panic!("editor must stay open"),
    }
    assert!(
        rt.state
            .answers
            .get("cap-editor-save")
            .and_then(exo_kit::Answer::reason)
            .is_some_and(|r| r.contains("couldn’t find the original capture"))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctrl_s_while_the_replace_prompt_is_up_flushes_the_prompt_and_the_queue() {
    let dir = temp_capture_dir("prompt-ctrl-s");
    let one = dir.join("Desktop").join("one.png");
    let b1 = write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    let mut rt = runtime(s, (1280, 720));

    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "one",
            "one-id",
            "snip",
            Some(r"Desktop\one.png"),
            false,
            b1.len() as u64,
        ))
    });
    settle_capture_decode(&mut rt);
    editor_stroke(&mut rt);
    visit_captures_from_bar(&mut rt);
    assert!(rt.presented("cap-editor-replace-prompt").is_some());

    // The user saves with Ctrl+S instead of "Save & leave".
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("s".into()),
        mods: rune::Mods {
            ctrl: true,
            ..Default::default()
        },
    });
    settle(&mut rt);
    finish_save_work(&mut rt);

    assert!(
        !rt.state.media.captures_ui.prompt_open(),
        "a settled save must not keep claiming there are unsaved edits"
    );
    assert!(
        rt.state.media.captures_ui.open_pending_after_save.is_none(),
        "the settled save must not leave the waiting marker behind"
    );
    assert!(
        rt.state.media.captures_ui.open,
        "Ctrl+S on the prompt must complete the Captures navigation"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

const REAL_MP4: &[u8] = include_bytes!("../tests/fixtures/rgbw.mp4");

fn write_real_mp4(path: &std::path::Path) -> usize {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, REAL_MP4).expect("write real mp4");
    REAL_MP4.len()
}

fn mp4_has_a_video_track(bytes: &[u8]) -> bool {
    let find = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    find(b"ftyp")
        && find(b"moov")
        && find(b"trak")
        && find(b"stbl")
        && find(b"avc1")
        && find(b"mdat")
}

fn dirty_snip_editor(rt: &mut Runtime<AppState>, dir: &std::path::Path) -> usize {
    let one = dir.join("Desktop").join("one.png");
    let bytes = write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "one",
            "one-id",
            "snip",
            Some(r"Desktop\one.png"),
            false,
            bytes.len() as u64,
        ))
    });
    settle_capture_decode(rt);
    editor_stroke(rt);
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.annotations_len(),
        _ => panic!("the snip must open the editor"),
    }
}

#[test]
fn a_late_save_reply_never_clears_another_editors_decision_prompt() {
    let dir = temp_capture_dir("stale-reply-prompt");
    let second_path = dir.join("Desktop").join("second.png");
    let second_bytes = write_solid_png(&second_path, 220, 150, [40, 150, 90, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Connected;
    let mut rt = runtime(s, (1280, 720));

    // Editor A: save it, then close it while the upload is still in flight.
    let first = dir.join("Desktop").join("first.png");
    let first_bytes = write_solid_png(&first, 220, 150, [30, 80, 150, 255]);
    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "first",
            "first-id",
            "snip",
            Some(r"Desktop\first.png"),
            false,
            first_bytes.len() as u64,
        ))
    });
    settle_capture_decode(&mut rt);
    editor_stroke(&mut rt);
    click_element(&mut rt, "cap-editor-done");
    finish_save_work(&mut rt);
    let stale_op = rt.state.media.captures_ui.save_uploads[0].op();
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-discard");
    assert!(!rt.state.snip_editor_open());

    // Editor B: annotate it, then the Discord tab asks B what to do.
    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "second",
            "second-id",
            "snip",
            Some(r"Desktop\second.png"),
            false,
            second_bytes.len() as u64,
        ))
    });
    settle_capture_decode(&mut rt);
    editor_stroke(&mut rt);
    let strokes_b = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.annotations_len(),
        _ => panic!("second editor must be open"),
    };
    click_element(&mut rt, "nav-discord");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    assert!(matches!(
        rt.state.media.captures_ui.prompt_nav(),
        Some(crate::captures_viewer::PendingNav::Room {
            room: Room::Discord,
            ..
        })
    ));

    // A's upload finally succeeds; it owns neither B nor B's prompt.
    rt.update(move |st, tx| {
        st.capture_save_edit_replied(
            stale_op,
            Ok(exo_rpc::CaptureSaveEditReply {
                ok: true,
                message: None,
                item: Some(CaptureItemDto {
                    id: "first-edited".into(),
                    kind: "screenshot".into(),
                    game: String::new(),
                    name: "first edited".into(),
                    rel_path: r"Desktop\first edited.png".into(),
                    size_bytes: 100,
                    ..Default::default()
                }),
                token: None,
            }),
            Some(tx),
        );
    });
    settle(&mut rt);
    assert!(
        rt.presented("cap-editor-replace-prompt").is_some(),
        "a stale reply must not take away B's Save / Discard choice"
    );
    assert!(matches!(
        rt.state.media.captures_ui.prompt_nav(),
        Some(crate::captures_viewer::PendingNav::Room {
            room: Room::Discord,
            ..
        })
    ));
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert_eq!(ed.item.name, "second");
            assert_eq!(ed.annotations_len(), strokes_b);
            assert!(ed.is_dirty());
        }
        _ => panic!("B must still be open and dirty"),
    }

    // B's Save & leave must still work after the stale reply.
    click_element(&mut rt, "cap-editor-replace-save");
    finish_save_work(&mut rt);
    let b_op = rt.state.media.captures_ui.save_uploads[0].op();
    rt.update(move |st, tx| {
        st.capture_save_edit_replied(
            b_op,
            Ok(exo_rpc::CaptureSaveEditReply {
                ok: true,
                message: None,
                item: Some(CaptureItemDto {
                    id: "second-edited".into(),
                    kind: "screenshot".into(),
                    game: String::new(),
                    name: "second edited".into(),
                    rel_path: r"Desktop\second edited.png".into(),
                    size_bytes: 100,
                    ..Default::default()
                }),
                token: None,
            }),
            Some(tx),
        );
    });
    settle(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Discord,
        "B's Save & leave must still navigate to Discord"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_beside_original_write_clears_the_wait_and_keeps_the_editor() {
    let dir = temp_capture_dir("failed-write-marker");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    let mut rt = runtime(s, (1280, 720));

    // The snip points at a folder that does not exist, so its edited copy
    // cannot be written, but the editor still decodes from the thumbnail-less
    // fallback and can be annotated.
    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "gone",
            "gone-id",
            "snip",
            Some(r"Gone\missing.png"),
            false,
            10,
        ))
    });
    settle_capture_decode(&mut rt);
    editor_stroke(&mut rt);
    click_element(&mut rt, "nav-music");
    click_element(&mut rt, "cap-editor-replace-save");
    assert!(
        rt.state.media.captures_ui.open_pending_after_save.is_some(),
        "Save & leave must wait for the failed save to settle"
    );
    finish_save_work(&mut rt);

    assert!(
        rt.state.media.captures_ui.open_pending_after_save.is_none(),
        "a failed write must clear the waiting marker"
    );
    assert!(
        rt.state.snip_editor_open(),
        "a failed write must keep the editor open"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(ed.is_dirty(), "the strokes must stay recoverable");
        }
        _ => panic!("editor must stay open"),
    }
    assert!(
        rt.state
            .answers
            .get("cap-editor-save")
            .and_then(exo_kit::Answer::reason)
            .is_some_and(|reason| reason.contains("Couldn’t write the edited PNG")),
        "the failed write must be said"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn drawing_before_the_decode_lands_never_pins_the_placeholder_canvas() {
    let dir = temp_capture_dir("decode-guard");
    let big = dir.join("Desktop").join("big.png");
    write_solid_png(&big, 4096, 4096, [40, 90, 150, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    let mut rt = runtime(s, (1280, 720));
    let item = CaptureItemDto {
        id: "big-1".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "big".into(),
        rel_path: r"Desktop\big.png".into(),
        size_bytes: 1024,
        ..Default::default()
    };
    let path = big.clone();
    // Hold the decode reply so the placeholder is up however fast this
    // machine is: the proof is that the canvas is guarded, not that a 4K
    // file happens to decode slowly enough.
    rt.update(|st, _| st.media.captures_ui.hold_decode_in_tests = true);
    rt.update(move |st, _| st.open_snip_editor(item, Some(path), None, None));
    settle(&mut rt);

    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(
                ed.decoding,
                "the held 4K snip must still be decoding for this proof"
            );
            assert_eq!(ed.canvas.natural_size(), [2, 2]);
        }
        _ => panic!("the 4K editor must be open"),
    }
    // A drag while the placeholder is up must not become a stroke.
    let stage = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage[0] + 20.0, stage[1] + 20.0);
    rt.pointer_move(stage[0] + 90.0, stage[1] + 70.0);
    rt.pointer_up(stage[0] + 90.0, stage[1] + 70.0);
    settle(&mut rt);
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(!ed.is_dirty(), "a placeholder must never accept a stroke");
        }
        _ => panic!("editor must stay open"),
    }

    rt.update(|st, _| st.media.captures_ui.hold_decode_in_tests = false);
    settle_capture_decode(&mut rt);
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(!ed.decoding);
            assert_eq!(
                ed.canvas.natural_size(),
                [4096, 4096],
                "the canvas must end up full resolution"
            );
            assert!(!ed.is_dirty(), "an idle editor must not be dirty");
        }
        _ => panic!("editor must still be open after decode"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deleting_a_fullscreen_video_leaves_the_os_window_windowed() {
    let dir = temp_capture_dir("delete-fullscreen-video");
    let clip_path = dir.join("Rocket League").join("run.mp4");
    write_real_mp4(&clip_path);
    let shot_path = dir.join("Desktop").join("after.png");
    let shot_bytes = write_solid_png(&shot_path, 120, 90, [50, 120, 60, 255]);
    let mp4_len = std::fs::metadata(&clip_path).expect("mp4 length").len();
    let clip = CaptureItemDto {
        id: "clip-1".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "run".into(),
        duration_ms: Some(5_000.0),
        saved_at: String::new(),
        size_bytes: mp4_len,
        thumb: None,
        rel_path: r"Rocket League\run.mp4".into(),
    };
    let shot = CaptureItemDto {
        id: "shot-1".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "after".into(),
        saved_at: String::new(),
        size_bytes: shot_bytes.len() as u64,
        rel_path: r"Desktop\after.png".into(),
        ..Default::default()
    };
    let mut s = state_with_capture_folder(&dir);
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        latest: Some(clip.clone()),
        items: vec![clip.clone(), shot],
        total: 2,
        clips: 1,
        screenshots: 1,
        total_bytes: mp4_len + shot_bytes.len() as u64,
        ..Default::default()
    });
    s.capture_open("clip-1");
    let mut rt = runtime(s, (1280, 720));
    assert!(matches!(
        rt.state.media.captures_ui.overlay,
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) if v.player.is_some()
    ));

    rt.key(rune::Key::Text("f".into()).into());
    settle(&mut rt);
    assert!(rt.state.capture_viewer_fullscreen());
    let before = rt.state.media.captures_ui.fullscreen_exit_requests;

    rt.key(rune::Key::Delete.into());
    settle(&mut rt);
    rt.key_up(rune::Key::Delete.into());
    advance_confirm_dwell(&mut rt);
    rt.key(rune::Key::Delete.into());
    settle(&mut rt);

    assert!(
        !rt.state.capture_viewer_fullscreen(),
        "deleting the fullscreen video must leave fullscreen"
    );
    assert_eq!(
        rt.state.media.captures_ui.fullscreen_exit_requests,
        before + 1,
        "the OS window must be told to leave fullscreen exactly once"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => {
            assert_eq!(v.item.name, "after");
            assert!(!v.video_fullscreen);
        }
        _ => panic!("the next capture must remain open in the viewer"),
    }
    assert!(rt.state.capture_viewer_open());

    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn a_disconnected_save_worker_reports_and_asks_for_a_redraw() {
    let mut s = base(true);
    s.install_disconnected_save_worker_in_tests();
    let mut rt = runtime(s, (1280, 720));
    let mut changed = false;
    rt.update(|st, tx| changed = st.capture_viewer_tick(0.0, tx));
    assert!(
        changed,
        "a worker that disconnects must schedule a redraw, not wait for one"
    );
    assert!(
        rt.state
            .answers
            .get("cap-editor-save")
            .and_then(exo_kit::Answer::reason)
            .is_some_and(|reason| reason.contains("couldn’t finish saving")),
        "the disconnect must be said"
    );
    assert!(rt.state.media.captures_ui.save_worker.is_none());
    assert!(rt.state.media.captures_ui.save_jobs.is_empty());
}

#[test]
fn the_replace_prompt_keeps_one_primary_action_and_cuts_no_words_at_640() {
    let dir = temp_capture_dir("prompt-layout-640");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    let mut rt = runtime(s, (640, 400));
    dirty_snip_editor(&mut rt, &dir);

    click_element(&mut rt, "nav-discord");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());

    let elements = rt.elements();
    let fill = |key: &str| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .fill
    };
    assert_ne!(
        fill("cap-editor-done"),
        fill("cap-editor-replace-save"),
        "Done must not stay a second white primary beside Save & leave"
    );

    for words in ["Unsaved edits", "Save or discard these edits to leave."] {
        let found = elements
            .iter()
            .find(|e| e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("missing prompt words {words}"));
        assert!(
            !found.text_cut,
            "at 640x400 the prompt must not clip {words:?}"
        );
    }

    let heading = elements
        .iter()
        .find(|e| e.text.as_deref() == Some("Unsaved edits"))
        .expect("prompt heading")
        .rect;
    let first_action = rect(&rt, "cap-editor-replace-cancel");
    assert!(
        first_action[1] >= heading[1] + heading[3] - 1.0,
        "the compact prompt must stack its actions under the words, heading {heading:?} action {first_action:?}"
    );

    for key in [
        "cap-editor-replace-cancel",
        "cap-editor-replace-discard",
        "cap-editor-replace-save",
    ] {
        let r = rect(&rt, key);
        assert!(
            r[0] >= -1.0 && r[1] >= -1.0 && r[0] + r[2] <= 641.0 && r[1] + r[3] <= 401.0,
            "{key} must stay inside a 640x400 window, got {r:?}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_hosted_discord_tab_waits_for_the_editor_decision() {
    let dir = temp_capture_dir("discord-tab-editor");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);
    assert_eq!(rt.state.room, Room::Library);

    click_element(&mut rt, "nav-discord");

    assert_eq!(
        rt.state.room,
        Room::Library,
        "clicking the Discord tab must not leave the room under a dirty editor"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert_eq!(ed.annotations_len(), annotations);
        }
        _ => panic!("the dirty editor must survive the room request"),
    }
    assert!(rt.presented("cap-editor-replace-prompt").is_some());

    // Keep editing: the prompt and the held destination go, the editor stays.
    click_element(&mut rt, "cap-editor-replace-cancel");
    assert!(rt.state.snip_editor_open());
    assert!(!rt.state.media.captures_ui.prompt_open());
    assert!(rt.state.media.captures_ui.prompt_nav().is_none());
    assert_eq!(rt.state.room, Room::Library);

    // The explicit choice navigates to the official Discord room.
    click_element(&mut rt, "nav-discord");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-discard");
    assert_eq!(rt.state.room, Room::Discord);
    assert!(!rt.state.snip_editor_open());
    assert!(rt.presented("discord-host-stage").is_some());
    assert!(rt.state.media.captures_ui.prompt_nav().is_none());
    // The same must hold when the user saves and leaves instead of discarding.
    rt.update(|st, _| {
        st.switch_room(Room::Library);
    });
    settle(&mut rt);
    dirty_snip_editor(&mut rt, &dir);
    click_element(&mut rt, "nav-discord");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-save");
    finish_save_work(&mut rt);
    assert_eq!(rt.state.room, Room::Discord);
    assert!(rt.presented("discord-host-stage").is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_hosted_discord_tab_from_fullscreen_video_restores_the_window() {
    let dir = temp_capture_dir("discord-over-fullscreen");
    let clip_path = dir.join("Rocket League").join("run.mp4");
    write_real_mp4(&clip_path);
    let mp4_len = std::fs::metadata(&clip_path).expect("mp4 length").len();
    let clip = CaptureItemDto {
        id: "clip-1".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "run".into(),
        duration_ms: Some(5_000.0),
        saved_at: String::new(),
        size_bytes: mp4_len,
        thumb: None,
        rel_path: r"Rocket League\run.mp4".into(),
    };
    let mut s = state_with_capture_folder(&dir);
    s.room = Room::Library;
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        latest: Some(clip.clone()),
        items: vec![clip],
        total: 1,
        clips: 1,
        screenshots: 0,
        total_bytes: mp4_len,
        ..Default::default()
    });
    s.capture_open("clip-1");
    let mut rt = runtime(s, (1280, 720));
    rt.key(rune::Key::Text("f".into()).into());
    settle(&mut rt);
    assert!(rt.state.capture_viewer_fullscreen());
    let before = rt.state.media.captures_ui.fullscreen_exit_requests;

    rt.pointer_move(500.0, 1.0);
    settle(&mut rt);
    click_element(&mut rt, "nav-discord");

    assert_eq!(rt.state.room, Room::Discord);
    assert_eq!(
        rt.state.media.captures_ui.fullscreen_exit_requests,
        before + 1,
        "leaving a fullscreen video for Discord must restore the OS window"
    );
    assert!(
        !rt.state.capture_viewer_fullscreen(),
        "the video viewer must not stay fullscreen after navigating away"
    );
    assert!(!rt.state.capture_viewer_open());
    assert!(rt.presented("discord-host-stage").is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

fn ctrl_key(rt: &mut Runtime<AppState>, key: &str) {
    rt.key(rune::KeyEvent {
        key: rune::Key::Text(key.into()),
        mods: rune::Mods {
            ctrl: true,
            ..Default::default()
        },
    });
    settle(rt);
}

fn editor_tool(rt: &Runtime<AppState>) -> crate::captures_viewer::SnipTool {
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.tool,
        _ => panic!("editor must be open"),
    }
}

#[test]
fn escape_on_the_discord_room_prompt_cancels_the_navigation() {
    let dir = temp_capture_dir("escape-discord-prompt");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);

    click_element(&mut rt, "nav-discord");
    assert!(
        rt.presented("cap-editor-replace-prompt").is_some(),
        "the dirty editor must ask before switching rooms"
    );

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(
        rt.state.snip_editor_open(),
        "Escape must cancel the prompt, not close the editor"
    );
    assert!(
        !rt.state.media.captures_ui.prompt_open(),
        "Escape must take the question away"
    );
    assert!(
        rt.state.media.captures_ui.prompt_nav().is_none(),
        "Escape must cancel the held destination exactly like Keep editing"
    );
    assert_eq!(rt.state.room, Room::Library);

    // Done saves and closes; the dismissed decision must not navigate.
    click_element(&mut rt, "cap-editor-done");
    finish_save_work(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Library,
        "a prompt cancelled with Escape must never yank the user to Discord later"
    );
    assert!(
        !rt.state.snip_editor_open(),
        "Done must close the saved editor"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_snip_arriving_during_a_discord_room_save_and_leave_never_steals_the_destination() {
    let dir = temp_capture_dir("chosen-destination-saving");
    let later = dir.join("Desktop").join("later.png");
    let later_bytes = write_solid_png(&later, 220, 150, [150, 70, 40, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);

    click_element(&mut rt, "nav-discord");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-save");
    assert!(
        matches!(
            rt.state.media.captures_ui.overlay,
            Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) if ed.saving
        ),
        "Save & leave must start the save"
    );

    // The snip arrives while the save is still in flight.
    let later_len = later_bytes.len() as u64;
    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "later",
            "later-id",
            "snip",
            Some(r"Desktop\later.png"),
            false,
            later_len,
        ));
        push_library_capture(
            st,
            CaptureItemDto {
                id: "later-id".into(),
                kind: "screenshot".into(),
                name: "later".into(),
                saved_at: "2026-12-09T12:05:00.0000000Z".into(),
                size_bytes: later_len,
                rel_path: r"Desktop\later.png".into(),
                ..Default::default()
            },
        );
    });
    settle(&mut rt);
    assert_eq!(rt.state.unseen_capture_count(), 1);

    finish_save_work(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Discord,
        "the accepted Save & leave must reach Discord, not the late snip"
    );
    assert_eq!(
        rt.state.unseen_capture_count(),
        1,
        "the late snip remains unseen"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn a_room_tab_click_over_dirty_edits_asks_before_discarding() {
    let dir = temp_capture_dir("room-tab-dirty");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);
    assert!(annotations > 0, "the editor must hold a stroke");

    click_element(&mut rt, "nav-music");
    assert_eq!(
        rt.state.room,
        Room::Library,
        "a tab click must not leave the room under unsaved strokes"
    );
    assert!(rt.state.snip_editor_open());
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert_eq!(ed.annotations_len(), annotations, "the stroke must survive");
        }
        _ => panic!("the dirty editor must stay open"),
    }
    assert!(
        rt.presented("cap-editor-replace-prompt").is_some(),
        "the tab click must offer the same Save / Discard / Keep editing choice"
    );
    assert_eq!(
        rt.state.media.captures_ui.prompt_nav().map(|nav| matches!(
            nav,
            crate::captures_viewer::PendingNav::Room {
                room: Room::Music,
                ..
            }
        )),
        Some(true),
        "the requested room must be remembered, not dropped"
    );

    click_element(&mut rt, "cap-editor-replace-discard");
    assert_eq!(
        rt.state.room,
        Room::Music,
        "Discard & open must go to the room the tab asked for"
    );
    assert!(!rt.state.snip_editor_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_room_tab_click_over_fullscreen_video_leaves_fullscreen_once() {
    let dir = temp_capture_dir("room-tab-fullscreen");
    let clip_path = dir.join("Rocket League").join("run.mp4");
    let mp4_len = write_real_mp4(&clip_path);
    let clip = CaptureItemDto {
        id: "clip-1".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "run".into(),
        duration_ms: Some(5_000.0),
        saved_at: String::new(),
        size_bytes: mp4_len as u64,
        thumb: None,
        rel_path: r"Rocket League\run.mp4".into(),
    };
    let mut s = state_with_capture_folder(&dir);
    s.room = Room::Library;
    let total_bytes = mp4_len as u64;
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        latest: Some(clip.clone()),
        items: vec![clip],
        total: 1,
        clips: 1,
        screenshots: 0,
        total_bytes,
        ..Default::default()
    });
    s.capture_open("clip-1");
    let mut rt = runtime(s, (1280, 720));
    rt.key(rune::Key::Text("f".into()).into());
    settle(&mut rt);
    assert!(rt.state.capture_viewer_fullscreen());
    let before = rt.state.media.captures_ui.fullscreen_exit_requests;

    // A snip that arrives over the fullscreen video only marks Captures: the
    // room switch must not open it and must not eat its card.
    let late = dir.join("Desktop").join("late.png");
    let late_bytes = write_solid_png(&late, 120, 90, [30, 120, 80, 255]);
    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "late",
            "late-id",
            "snip",
            Some(r"Desktop\late.png"),
            false,
            late_bytes.len() as u64,
        ));
        push_library_capture(
            st,
            CaptureItemDto {
                id: "late-id".into(),
                kind: "screenshot".into(),
                name: "late".into(),
                saved_at: "2026-12-09T12:06:00.0000000Z".into(),
                size_bytes: late_bytes.len() as u64,
                rel_path: r"Desktop\late.png".into(),
                ..Default::default()
            },
        );
    });
    settle(&mut rt);
    assert!(
        !rt.state.snip_editor_open(),
        "a snip arriving over fullscreen video must not interrupt it"
    );
    assert_eq!(rt.state.unseen_capture_count(), 1);
    assert!(rt.presented("notice-stack").is_none());

    // Reveal the bar the way the player does: moving into the top edge.
    rt.pointer_move(200.0, 12.0);
    settle(&mut rt);
    assert!(
        rt.presented("nav-music").is_some(),
        "the revealed bar must offer the room tabs"
    );
    click_element(&mut rt, "nav-music");

    assert_eq!(rt.state.room, Room::Music);
    assert!(
        !rt.state.capture_viewer_fullscreen(),
        "leaving the viewer for a room must leave video fullscreen"
    );
    assert!(!rt.state.capture_viewer_open());
    assert_eq!(
        rt.state.media.captures_ui.fullscreen_exit_requests,
        before + 1,
        "the OS window must be told to leave fullscreen exactly once"
    );
    assert_eq!(rt.state.unseen_capture_count(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dismissed_decision_never_executes_on_a_later_ordinary_save() {
    let dir = temp_capture_dir("dismissed-decision-save");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);

    // Discord room prompt, dismissed with Escape, then an ordinary Ctrl+S.
    click_element(&mut rt, "nav-discord");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(rt.state.media.captures_ui.prompt_nav().is_none());
    ctrl_key(&mut rt, "s");
    finish_save_work(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Library,
        "Ctrl+S after Escape must stay in Library"
    );
    assert!(
        rt.state.snip_editor_open(),
        "an ordinary save keeps the editor"
    );

    // Music tab prompt over fresh strokes, Keep editing, then Ctrl+S.
    let exec_before = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.exec_id,
        _ => panic!("editor must be open"),
    };
    editor_stroke(&mut rt);
    click_element(&mut rt, "nav-music");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-cancel");

    ctrl_key(&mut rt, "s");
    finish_save_work(&mut rt);
    assert!(
        rt.state.snip_editor_open(),
        "an ordinary save must not act on a decision the user dismissed"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert_eq!(
                ed.exec_id, exec_before,
                "the same editor must stay open after an ordinary save"
            );
        }
        _ => panic!("the editor must stay open after an ordinary save"),
    }
    assert_eq!(rt.state.room, Room::Library);

    // A real focus loss and return must not act on the dismissed decision.
    rt.update(|st, _| st.set_window_focused(false));
    settle(&mut rt);
    rt.update(|st, _| st.set_window_focused(true));
    settle(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Library,
        "a refocus must not navigate for a decision the user dismissed"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undo_to_clean_drops_the_replace_prompt_and_restores_primary_done() {
    let dir = temp_capture_dir("undo-to-clean");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);

    click_element(&mut rt, "nav-music");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());

    // Undo the only stroke: the editor is clean, so there is nothing to save.
    ctrl_key(&mut rt, "z");
    assert!(
        !rt.state.media.captures_ui.prompt_open(),
        "a clean editor must not keep claiming unsaved edits"
    );
    assert!(
        rt.presented("cap-editor-replace-prompt").is_none(),
        "the Save / Discard question must go once there is nothing to save"
    );
    let elements = rt.elements();
    let fill = |key: &str| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .fill
    };
    assert_ne!(
        fill("cap-editor-done"),
        fill("cap-editor-save"),
        "Done must be the primary action again once the editor is clean"
    );
    assert!(rt.state.media.captures_ui.prompt_nav().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn a_held_decode_keeps_every_export_control_off_and_done_disabled() {
    let dir = temp_capture_dir("held-decode-guards");
    let path = dir.join("Desktop").join("big.png");
    write_solid_png(&path, 512, 512, [40, 90, 150, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    let mut rt = runtime(s, (1280, 720));

    // Hold the reply on the state, not on a race with the decoder: the
    // placeholder is still up however fast the machine decodes the file.
    rt.update(|st, _| st.media.captures_ui.hold_decode_in_tests = true);
    let item = CaptureItemDto {
        id: "big-1".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "big".into(),
        rel_path: r"Desktop\big.png".into(),
        size_bytes: 1024,
        ..Default::default()
    };
    let open_path = path.clone();
    rt.update(move |st, _| st.open_snip_editor(item, Some(open_path), None, None));
    settle(&mut rt);
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(ed.decoding, "the test must hold the decode reply");
            assert_eq!(ed.canvas.natural_size(), [2, 2]);
        }
        _ => panic!("editor must be open"),
    }

    // A drag must not become a stroke on the 2x2 placeholder.
    let stage = rect(&rt, "cap-editor-canvas-stage");
    rt.pointer_down(stage[0] + 20.0, stage[1] + 20.0);
    rt.pointer_move(stage[0] + 90.0, stage[1] + 70.0);
    rt.pointer_up(stage[0] + 90.0, stage[1] + 70.0);
    settle(&mut rt);
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(!ed.is_dirty(), "a placeholder must never accept a stroke");
        }
        _ => panic!("editor must stay open"),
    }
    assert_eq!(
        editor_tool(&rt),
        crate::captures_viewer::SnipTool::Pen,
        "the crop shortcut must be ignored while decoding"
    );
    rt.key(rune::Key::Text("c".into()).into());
    settle(&mut rt);
    assert_eq!(
        editor_tool(&rt),
        crate::captures_viewer::SnipTool::Pen,
        "the tool shortcut must not switch to crop while decoding"
    );

    ctrl_key(&mut rt, "c");
    ctrl_key(&mut rt, "s");
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(
                ed.copied_feedback_until.is_none(),
                "Copy must refuse to export the placeholder"
            );
            assert!(!ed.saving, "Save must refuse to export the placeholder");
        }
        _ => panic!("editor must stay open"),
    }
    assert!(
        rt.state.media.captures_ui.save_jobs.is_empty(),
        "no save may start during the decode"
    );

    // Press the disabled buttons themselves, not only their shortcuts: a
    // tool, Copy or Save click during the decode must be a real no-op.
    for key in [
        "cap-editor-tool-crop",
        "cap-editor-copy",
        "cap-editor-copy-text",
        "cap-editor-save",
    ] {
        click_element(&mut rt, key);
    }
    assert!(
        rt.state.media.captures_ui.text_read.is_none(),
        "text recognition must not see placeholder pixels"
    );
    assert_eq!(
        editor_tool(&rt),
        crate::captures_viewer::SnipTool::Pen,
        "a disabled crop button must not switch the tool while decoding"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(
                ed.copied_feedback_until.is_none(),
                "the Copy button must refuse to export the placeholder"
            );
            assert!(!ed.saving, "the Save button must refuse the placeholder");
        }
        _ => panic!("editor must stay open"),
    }
    assert!(
        rt.state.media.captures_ui.save_jobs.is_empty(),
        "a Save click during the decode must not queue a save"
    );

    // Done is rendered disabled, so it cannot be a silent no-op.
    let done_ink = |rt: &Runtime<AppState>| -> Option<rune::Color> {
        rt.elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some("Done"))
            .and_then(|e| e.text_color)
    };
    assert_eq!(
        done_ink(&rt),
        Some(exo_kit::fg_tertiary()),
        "Done must look disabled while the decode is running"
    );
    click_element(&mut rt, "cap-editor-done");
    assert!(
        rt.state.snip_editor_open(),
        "a disabled Done must do nothing"
    );

    // Let the decode land: the same controls recover, and Done closes.
    rt.update(|st, _| st.media.captures_ui.hold_decode_in_tests = false);
    settle_capture_decode(&mut rt);
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(!ed.decoding);
            assert_eq!(ed.canvas.natural_size(), [512, 512]);
        }
        _ => panic!("editor must still be open after decode"),
    }
    assert_ne!(
        done_ink(&rt),
        Some(exo_kit::fg_tertiary()),
        "Done must look enabled once the real pixels are in"
    );
    click_element(&mut rt, "cap-editor-done");
    assert!(
        !rt.state.snip_editor_open(),
        "Done closes a clean, decoded editor"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn sample_pixel(pixels: &[u8], width: u32, x: f32, y: f32) -> [u8; 4] {
    let px = x.max(0.0) as u32;
    let py = y.max(0.0) as u32;
    exo_kit::proof::pixel(pixels, width, px, py)
}

fn luma(rgba: [u8; 4]) -> f32 {
    exo_kit::proof::luminance([rgba[0], rgba[1], rgba[2]])
}

#[test]
fn the_crop_scrim_and_handles_do_not_darken_when_an_annotation_is_added() {
    let dir = temp_capture_dir("crop-scrim-once");
    let path = dir.join("Desktop").join("crop.png");
    write_solid_png(&path, 200, 200, [235, 235, 235, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    let mut rt = runtime(s, (1280, 720));
    let item = CaptureItemDto {
        id: "crop-1".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "crop".into(),
        rel_path: r"Desktop\crop.png".into(),
        size_bytes: 1024,
        ..Default::default()
    };
    let open_path = path.clone();
    rt.update(move |st, _| st.open_snip_editor(item, Some(open_path), None, None));
    settle_capture_decode(&mut rt);

    // Crop the bottom-right 40% away by dragging its corner handle.
    rt.key(rune::Key::Text("c".into()).into());
    settle(&mut rt);
    let stage = rect(&rt, "cap-editor-canvas-stage");
    let k = stage[2] / 200.0;
    rt.pointer_down(stage[0] + stage[2] - 2.0, stage[1] + stage[3] - 2.0);
    rt.pointer_move(stage[0] + 120.0 * k, stage[1] + 120.0 * k);
    rt.pointer_up(stage[0] + 120.0 * k, stage[1] + 120.0 * k);
    rt.frame(3.0);
    rt.settle_all();
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert!(ed.is_dirty(), "the crop must have been committed");
        }
        _ => panic!("editor must be open"),
    }

    let mut proof = Proof::new();
    let size = (1280u32, 720u32);
    let at = |image: [f32; 2]| [stage[0] + image[0] * k, stage[1] + image[1] * k];
    let cropped_out = at([160.0, 60.0]);
    let kept = at([60.0, 60.0]);
    let handle = at([120.0, 120.0]);
    let before = proof.render(&mut rt, size);
    let before_out = sample_pixel(&before, size.0, cropped_out[0], cropped_out[1]);
    let before_kept = sample_pixel(&before, size.0, kept[0], kept[1]);
    let before_handle = sample_pixel(&before, size.0, handle[0], handle[1]);
    assert!(
        luma(before_out) < luma(before_kept) - 0.15,
        "the cropped-out area must be dimmed exactly once: out {before_out:?}, kept {before_kept:?}"
    );
    assert!(
        luma(before_handle) > 0.9,
        "the crop handles must be painted at the crop corner, got {before_handle:?}"
    );

    // Draw a stroke in the bottom band, far from every sampled point.
    let before_annotations = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.annotations_len(),
        _ => panic!("editor must be open"),
    };
    rt.key(rune::Key::Text("p".into()).into());
    settle(&mut rt);
    let from = at([20.0, 150.0]);
    let to = at([80.0, 185.0]);
    rt.pointer_down(from[0], from[1]);
    rt.pointer_move(to[0], to[1]);
    rt.pointer_up(to[0], to[1]);
    rt.frame(3.0);
    rt.settle_all();
    // The stroke must really be committed: unchanged pixels would also pass
    // if the drag never became an annotation.
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert_eq!(
                ed.annotations_len(),
                before_annotations + 1,
                "the drag must commit one annotation before the pixels are compared"
            );
        }
        _ => panic!("editor must be open"),
    }
    // Show the handles again and render the same frame.
    rt.key(rune::Key::Text("c".into()).into());
    settle(&mut rt);
    rt.frame(3.0);
    rt.settle_all();

    let after = proof.render(&mut rt, size);
    let after_out = sample_pixel(&after, size.0, cropped_out[0], cropped_out[1]);
    let after_handle = sample_pixel(&after, size.0, handle[0], handle[1]);
    assert_eq!(
        after_out, before_out,
        "an annotation must not paint a second scrim over the cropped-out area"
    );
    assert_eq!(
        after_handle, before_handle,
        "an annotation must not dim the crop handles"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_real_mp4_fixture_attaches_the_player_with_its_controls() {
    assert!(
        mp4_has_a_video_track(REAL_MP4),
        "the fixture must be a real H.264 MP4 with a video track and sample tables"
    );
    let dir = temp_capture_dir("real-mp4-controls");
    let clip_path = dir.join("Rocket League").join("run.mp4");
    let mp4_len = write_real_mp4(&clip_path);
    let clip = CaptureItemDto {
        id: "clip-1".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "run".into(),
        duration_ms: Some(5_000.0),
        saved_at: String::new(),
        size_bytes: mp4_len as u64,
        thumb: None,
        rel_path: r"Rocket League\run.mp4".into(),
    };
    let mut s = state_with_capture_folder(&dir);
    let total_bytes = mp4_len as u64;
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        latest: Some(clip.clone()),
        items: vec![clip],
        total: 1,
        clips: 1,
        screenshots: 0,
        total_bytes,
        ..Default::default()
    });
    s.capture_open("clip-1");
    let mut rt = runtime(s, (1280, 720));
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => {
            assert_eq!(v.item.kind, "clip");
            assert!(
                v.player.is_some(),
                "an existing real MP4 must attach the player"
            );
        }
        _ => panic!("the recording must open in the viewer"),
    }
    for key in ["cap-viewer-video", "cap-viewer-play", "cap-viewer-scrub"] {
        assert!(
            rt.presented(key).is_some(),
            "{key} must be a real, identified player control"
        );
    }
    // The play control is wired to the player state, not a decorative icon.
    let label = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("cap-viewer-play"))
            .and_then(|e| e.label)
            .expect("the play control must have a label")
    };
    assert_eq!(label(&rt), "Pause", "a playing clip offers Pause");
    click_element(&mut rt, "cap-viewer-play");
    assert_eq!(label(&rt), "Play", "pressing Play must pause the clip");

    let _ = std::fs::remove_dir_all(&dir);
}

// ---- One decision path for every leave-or-replace action ----------------

fn rendered_words(rt: &Runtime<AppState>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

/// A dirty editor whose original file cannot be resolved, so a save really
/// fails the way a vanished capture does.
fn stranded_editor(rt: &mut Runtime<AppState>, dir: &std::path::Path) {
    let path = dir.join("Desktop").join("away.png");
    write_solid_png(&path, 220, 150, [40, 120, 90, 255]);
    let decoded = match crate::captures_viewer::decode_capture_image_checked(&path) {
        crate::captures_viewer::DecodeOutcome::Ok(decoded) => decoded,
        _ => panic!("decode the fixture"),
    };
    let item = CaptureItemDto {
        id: "away-1".into(),
        kind: "screenshot".into(),
        game: String::new(),
        name: "away".into(),
        rel_path: String::new(),
        ..Default::default()
    };
    rt.update(move |st, _| st.open_snip_editor(item, None, Some(decoded), None));
    settle(rt);
    editor_stroke(rt);
    assert!(
        rt.state.snip_editor_open(),
        "the stranded editor must be open and dirty"
    );
}

#[test]
fn undo_to_clean_cancels_a_held_room_or_discord_destination() {
    // The hosted Discord room held behind a dirty editor.
    let dir = temp_capture_dir("undo-held-discord");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    click_element(&mut rt, "nav-discord");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    assert!(matches!(
        rt.state.media.captures_ui.prompt_nav(),
        Some(crate::captures_viewer::PendingNav::Room {
            room: Room::Discord,
            ..
        })
    ));

    // Undo the only stroke: the editor is clean, so nothing may stay armed.
    ctrl_key(&mut rt, "z");
    assert!(!rt.state.media.captures_ui.prompt_open());
    assert!(
        rt.presented("cap-editor-replace-prompt").is_none(),
        "a clean editor must not keep asking"
    );
    assert!(
        rt.state.media.captures_ui.prompt_nav().is_none(),
        "undoing to clean must cancel the held Discord destination"
    );

    click_element(&mut rt, "cap-editor-done");
    assert_eq!(
        rt.state.room,
        Room::Library,
        "Done after undo-to-clean must not yank the user into Discord"
    );
    assert!(!rt.state.snip_editor_open());

    let _ = std::fs::remove_dir_all(&dir);

    // The same with a room tab.
    let dir = temp_capture_dir("undo-held-room");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    click_element(&mut rt, "nav-music");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    assert!(matches!(
        rt.state.media.captures_ui.prompt_nav(),
        Some(crate::captures_viewer::PendingNav::Room {
            room: Room::Music,
            ..
        })
    ));

    ctrl_key(&mut rt, "z");
    assert!(rt.presented("cap-editor-replace-prompt").is_none());
    assert!(
        rt.state.media.captures_ui.prompt_nav().is_none(),
        "undoing to clean must cancel the held room destination"
    );

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Library,
        "Escape after undo-to-clean must not go to Music"
    );
    assert!(!rt.state.snip_editor_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_save_and_open_never_navigates_on_a_later_escape() {
    // A room destination whose save fails.
    let dir = temp_capture_dir("failed-save-open-room");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    stranded_editor(&mut rt, &dir);
    click_element(&mut rt, "nav-music");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-save");
    finish_save_work(&mut rt);
    assert!(
        rt.state
            .answers
            .get("cap-editor-save")
            .and_then(exo_kit::Answer::reason)
            .is_some_and(|reason| reason.contains("find the original capture")),
        "the save must really have failed for this proof"
    );
    assert!(!rt.state.media.captures_ui.prompt_open());
    assert!(
        rt.state.media.captures_ui.prompt_nav().is_none(),
        "a failed Save & leave must forget the room it never reached"
    );
    assert!(rt.state.snip_editor_open());
    assert_eq!(rt.state.room, Room::Library);

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Library,
        "the later Escape must not navigate for a save that never happened"
    );
    assert!(
        rt.presented("cap-editor-replace-prompt").is_some(),
        "Escape on the still-dirty editor asks the one question"
    );
    click_element(&mut rt, "cap-editor-replace-discard");
    assert_eq!(
        rt.state.room,
        Room::Library,
        "discarding after the failed save must still not navigate"
    );
    assert!(!rt.state.snip_editor_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_save_and_leave_for_the_discord_room_never_navigates_on_a_later_escape() {
    let dir = temp_capture_dir("failed-save-open-discord");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    stranded_editor(&mut rt, &dir);
    click_element(&mut rt, "nav-discord");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-save");
    finish_save_work(&mut rt);
    assert!(
        rt.state
            .answers
            .get("cap-editor-save")
            .and_then(exo_kit::Answer::reason)
            .is_some_and(|reason| reason.contains("find the original capture")),
        "the save must really have failed for this proof"
    );
    assert!(
        rt.state.media.captures_ui.prompt_nav().is_none(),
        "a failed Save & leave must forget the Discord destination"
    );

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Library,
        "the later Escape must not go to Discord for a save that never happened"
    );
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-discard");
    assert_eq!(
        rt.state.room,
        Room::Library,
        "discarding after the failed save must still not go to Discord"
    );
    assert!(!rt.state.snip_editor_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bumper_room_switch_over_dirty_edits_asks_and_keeps_the_stroke() {
    let dir = temp_capture_dir("bumper-dirty");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);

    // Deliver NextRoom through the production gamepad handler, exactly like
    // the poller does.
    rt.update(|s, tx| s.apply_gamepad_action(crate::gamepad::GamepadAction::NextRoom, tx));
    settle(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Library,
        "a bumper must not leave the room under unsaved strokes"
    );
    assert!(rt.state.snip_editor_open());
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert_eq!(ed.annotations_len(), annotations, "the stroke must survive");
        }
        _ => panic!("the dirty editor must stay open"),
    }
    assert!(
        rt.presented("cap-editor-replace-prompt").is_some(),
        "the bumper must offer the same Save / Discard / Keep editing choice"
    );
    assert!(matches!(
        rt.state.media.captures_ui.prompt_nav(),
        Some(crate::captures_viewer::PendingNav::Room {
            room: Room::Discord,
            ..
        })
    ));

    // The other bumper is navigation input too: while the one question is up
    // it is ignored, so the destination the user can see is not replaced.
    rt.update(|s, tx| s.apply_gamepad_action(crate::gamepad::GamepadAction::PrevRoom, tx));
    settle(&mut rt);
    assert_eq!(rt.state.room, Room::Library);
    assert!(matches!(
        rt.state.media.captures_ui.prompt_nav(),
        Some(crate::captures_viewer::PendingNav::Room {
            room: Room::Discord,
            ..
        })
    ));

    click_element(&mut rt, "cap-editor-replace-discard");
    assert_eq!(
        rt.state.room,
        Room::Discord,
        "Discard & leave must run the room the one question asked about"
    );
    assert!(!rt.state.snip_editor_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bumper_room_switch_from_fullscreen_video_leaves_it_once() {
    let dir = temp_capture_dir("bumper-fullscreen");
    let clip_path = dir.join("Rocket League").join("run.mp4");
    let mp4_len = write_real_mp4(&clip_path);
    let clip = CaptureItemDto {
        id: "clip-1".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "run".into(),
        duration_ms: Some(5_000.0),
        saved_at: String::new(),
        size_bytes: mp4_len as u64,
        thumb: None,
        rel_path: r"Rocket League\run.mp4".into(),
    };
    let mut s = state_with_capture_folder(&dir);
    s.room = Room::Library;
    let total_bytes = mp4_len as u64;
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        folder: Some(dir.to_string_lossy().to_string()),
        latest: Some(clip.clone()),
        items: vec![clip],
        total: 1,
        clips: 1,
        screenshots: 0,
        total_bytes,
        ..Default::default()
    });
    s.capture_open("clip-1");
    let mut rt = runtime(s, (1280, 720));
    rt.key(rune::Key::Text("f".into()).into());
    settle(&mut rt);
    assert!(rt.state.capture_viewer_fullscreen());
    let before = rt.state.media.captures_ui.fullscreen_exit_requests;

    rt.update(|s, tx| s.apply_gamepad_action(crate::gamepad::GamepadAction::PrevRoom, tx));
    settle(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Music,
        "previous from Library wraps to Music"
    );
    assert!(
        !rt.state.capture_viewer_fullscreen(),
        "a bumper leaving the viewer must leave video fullscreen"
    );
    assert!(!rt.state.capture_viewer_open());
    assert_eq!(
        rt.state.media.captures_ui.fullscreen_exit_requests,
        before + 1,
        "the OS window must be told to leave fullscreen exactly once"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_ordinary_save_reply_never_accepts_a_destination_clicked_during_it() {
    let dir = temp_capture_dir("ordinary-save-late-tab");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    let exec = match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => ed.exec_id,
        _ => panic!("editor must be open"),
    };

    // An ordinary Ctrl+S starts with no question on screen.
    ctrl_key(&mut rt, "s");
    assert!(
        matches!(
            rt.state.media.captures_ui.overlay,
            Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) if ed.saving
        ),
        "Ctrl+S must start a save"
    );
    assert!(rt.presented("cap-editor-replace-prompt").is_none());

    // The user clicks Music while the save reply is still out.
    click_element(&mut rt, "nav-music");
    assert!(
        rt.presented("cap-editor-replace-prompt").is_some(),
        "a room click during a save must still ask"
    );
    finish_save_work(&mut rt);

    assert_eq!(
        rt.state.room,
        Room::Library,
        "a save begun with no question cannot answer one that appeared during it"
    );
    assert!(
        rt.state.snip_editor_open(),
        "the same editor must stay open after the ordinary save"
    );
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
            assert_eq!(ed.exec_id, exec, "the same editor session must remain");
        }
        _ => panic!("the editor must stay open"),
    }
    assert!(!rt.state.media.captures_ui.prompt_open());
    assert!(
        rt.state.media.captures_ui.prompt_nav().is_none(),
        "the unanswered destination must not stay armed"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_destination_clicked_during_save_and_open_never_replaces_the_answered_one() {
    let dir = temp_capture_dir("save-open-then-b");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);

    // The user answers Music with Save & leave.
    click_element(&mut rt, "nav-music");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-save");
    assert!(
        matches!(
            rt.state.media.captures_ui.overlay,
            Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) if ed.saving
        ),
        "Save & leave must start the save"
    );

    // A second tab click while the save runs is not an answer.
    click_element(&mut rt, "nav-library");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    finish_save_work(&mut rt);

    assert_eq!(
        rt.state.room,
        Room::Music,
        "only the destination the user answered for may run"
    );
    assert!(!rt.state.snip_editor_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_replace_prompt_words_match_its_buttons() {
    // A room destination: the body and the buttons both say leave.
    let dir = temp_capture_dir("prompt-copy-room");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    click_element(&mut rt, "nav-music");
    let words = rendered_words(&rt);
    assert!(
        words
            .iter()
            .any(|t| t == "Save or discard these edits to leave."),
        "the room prompt must say what the answer does: {words:?}"
    );
    assert!(
        words.iter().any(|t| t == "Discard & leave"),
        "the room discard action must say leave: {words:?}"
    );
    assert!(
        words.iter().any(|t| t == "Save & leave"),
        "the room save action must say leave: {words:?}"
    );
    assert!(
        !words.iter().any(|t| t == "Discard & open"),
        "a room is not opened: {words:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // Escape closes the editor: the body and the buttons say close, not leave
    // or open.
    let dir = temp_capture_dir("prompt-copy-close");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    let words = rendered_words(&rt);
    assert!(
        words
            .iter()
            .any(|t| t == "Save or discard these edits to close."),
        "the Escape prompt must say what the answer does: {words:?}"
    );
    assert!(words.iter().any(|t| t == "Discard & close"));
    assert!(words.iter().any(|t| t == "Save & close"));
    assert!(
        !words
            .iter()
            .any(|t| t == "Discard & leave" || t == "Discard & open"),
        "closing the editor leaves no room and opens no capture: {words:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The editor session that is open now, if it is an editor.
fn open_editor_exec(rt: &Runtime<AppState>) -> Option<u64> {
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => Some(ed.exec_id),
        _ => None,
    }
}

fn prompt_room(rt: &Runtime<AppState>) -> Option<Room> {
    match rt.state.media.captures_ui.prompt_nav() {
        Some(crate::captures_viewer::PendingNav::Room { room, .. }) => Some(*room),
        _ => None,
    }
}

#[test]
fn a_declined_automatic_snip_never_reopens_over_the_saved_editor() {
    let dir = temp_capture_dir("declined-auto-snip");
    let one = dir.join("Desktop").join("one.png");
    let two = dir.join("Desktop").join("two.png");
    let _b1 = write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let b2 = write_solid_png(&two, 220, 150, [150, 70, 40, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the snip editor must be open");

    // An automatic snip arrives while the editor holds unsaved strokes: it
    // increments the unseen count and emits no notice card.
    let two_len = b2.len() as u64;
    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "two",
            "two-id",
            "snip",
            Some(r"Desktop\two.png"),
            false,
            two_len,
        ));
        push_library_capture(
            st,
            CaptureItemDto {
                id: "two-id".into(),
                kind: "screenshot".into(),
                name: "two".into(),
                saved_at: "2026-12-09T12:07:00.0000000Z".into(),
                size_bytes: two_len,
                rel_path: r"Desktop\two.png".into(),
                ..Default::default()
            },
        );
    });
    settle(&mut rt);
    assert!(rt.presented("notice-stack").is_none());
    assert_eq!(rt.state.unseen_capture_count(), 1);

    // One leave attempt: one prompt, for the room the user asked for.
    click_element(&mut rt, "nav-music");
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    assert_eq!(prompt_room(&rt), Some(Room::Music));

    // A second navigation attempt while the prompt is open is ignored: the
    // question keeps its one destination.
    visit_captures_from_bar(&mut rt);
    assert!(
        rt.presented("cap-editor-replace-prompt").is_some(),
        "the one prompt must stay up"
    );
    assert_eq!(
        prompt_room(&rt),
        Some(Room::Music),
        "a capture button click while the question is up must not replace the destination"
    );

    click_element(&mut rt, "cap-editor-replace-cancel");
    assert!(
        rt.presented("cap-editor-replace-prompt").is_none(),
        "Keep editing drops the one question"
    );
    assert_eq!(rt.state.room, Room::Library);

    // The ordinary save makes the editor clean; a later refocus must not open
    // the automatic snip that arrived while busy.
    ctrl_key(&mut rt, "s");
    finish_save_work(&mut rt);
    assert!(
        dir.join("Desktop").join("one edited.png").is_file(),
        "the ordinary Ctrl+S must still write the edited PNG"
    );
    rt.update(|st, _| st.set_window_focused(false));
    settle(&mut rt);
    rt.update(|st, _| st.set_window_focused(true));
    settle(&mut rt);
    assert_eq!(
        open_editor_exec(&rt),
        Some(exec),
        "a refocus must keep the editor the user saved, not open the earlier snip"
    );
    assert_eq!(rt.state.unseen_capture_count(), 1);

    // Closing the editor must close it, not swap it for the earlier snip.
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(
        !rt.state.capture_overlay_open(),
        "closing the saved editor must not reopen the earlier snip"
    );
    assert_eq!(rt.state.unseen_capture_count(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keep_editing_revokes_a_save_and_leave_the_user_already_answered() {
    let dir = temp_capture_dir("keep-editing-revokes-save");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the snip editor must be open");

    // The user answers Music with Save & leave.
    click_element(&mut rt, "nav-music");
    click_element(&mut rt, "cap-editor-replace-save");
    assert!(
        rt.state.media.captures_ui.open_pending_after_save.is_some(),
        "Save & leave must remember the answered room until the save settles"
    );

    // Before the reply they click another tab, then explicitly keep editing.
    click_element(&mut rt, "nav-library");
    assert!(
        rt.presented("cap-editor-replace-prompt").is_some(),
        "the second tab click asks again while the save is in flight"
    );
    click_element(&mut rt, "cap-editor-replace-cancel");

    finish_save_work(&mut rt);
    assert!(
        dir.join("Desktop").join("one edited.png").is_file(),
        "Keep editing must not cancel the file save"
    );
    assert_eq!(
        rt.state.room,
        Room::Library,
        "an explicit Keep editing revokes the navigation the save would have run"
    );
    assert_eq!(
        open_editor_exec(&rt),
        Some(exec),
        "an explicit Keep editing keeps the editor open"
    );
    assert!(
        rt.state.media.captures_ui.open_pending_after_save.is_none(),
        "the revoked destination must not stay armed"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unseen_captures_without_wire_id_and_with_distinct_rel_paths_increment_unseen() {
    let dir = temp_capture_dir("anonymous-unseen");
    let a = dir.join("Desktop").join("run-a.png");
    let b = dir.join("Desktop").join("run-b.png");
    let _a = write_solid_png(&a, 220, 150, [40, 150, 90, 255]);
    let _b = write_solid_png(&b, 220, 150, [150, 70, 40, 255]);
    let mp4 = dir.join("Rocket League").join("run.mp4");
    let mp4_len = write_real_mp4(&mp4);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);

    rt.update(move |st, _| {
        st.set_captures_last_seen("2026-12-09T11:00:00.0000000Z");
        st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
            name: "run".into(),
            id: None,
            kind: "recording".into(),
            game: String::new(),
            rel_path: None,
            in_game: false,
            saved_at: None,
            size_bytes: mp4_len as u64,
        });
        st.apply_capture_saved(saved_event(
            "run",
            "",
            "snip",
            Some(r"Desktop\run-a.png"),
            false,
            1_024,
        ));
        st.apply_capture_saved(saved_event(
            "run",
            "",
            "snip",
            Some(r"Desktop\run-b.png"),
            false,
            1_024,
        ));
        let items = vec![
            CaptureItemDto {
                id: "lib-run-mp4".into(),
                kind: "clip".into(),
                game: "Rocket League".into(),
                name: "run".into(),
                saved_at: "2026-12-09T12:03:00.0000000Z".into(),
                size_bytes: mp4_len as u64,
                rel_path: r"Rocket League\run.mp4".into(),
                ..Default::default()
            },
            CaptureItemDto {
                id: "lib-run-a".into(),
                kind: "screenshot".into(),
                name: "run-a".into(),
                saved_at: "2026-12-09T12:02:00.0000000Z".into(),
                size_bytes: 1_024,
                rel_path: r"Desktop\run-a.png".into(),
                ..Default::default()
            },
            CaptureItemDto {
                id: "lib-run-b".into(),
                kind: "screenshot".into(),
                name: "run-b".into(),
                saved_at: "2026-12-09T12:01:00.0000000Z".into(),
                size_bytes: 1_024,
                rel_path: r"Desktop\run-b.png".into(),
                ..Default::default()
            },
            CaptureItemDto {
                id: "old-same-stem".into(),
                kind: "clip".into(),
                game: "Rocket League".into(),
                name: "run".into(),
                saved_at: "2026-12-09T10:00:00.0000000Z".into(),
                size_bytes: mp4_len as u64,
                rel_path: r"Rocket League\run-old.mp4".into(),
                ..Default::default()
            },
        ];
        st.captures_loaded(
            "all",
            Some(CaptureListReply {
                ok: true,
                present: true,
                latest: items.first().cloned(),
                total: items.len() as u32,
                clips: 2,
                screenshots: 2,
                items,
                ..Default::default()
            }),
        );
        st.set_test_host_unseen_count(3);
    });
    settle(&mut rt);

    assert!(rt.presented("notice-stack").is_none());
    assert_eq!(rt.state.unseen_capture_count(), 3);

    visit_captures_from_bar(&mut rt);
    click_element(&mut rt, "cap-editor-replace-discard");
    assert!(rt.state.media.captures_ui.open);
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);
    assert!(rt.presented("cap-tile-new-lib-run-mp4").is_some());
    assert!(rt.presented("cap-tile-new-lib-run-a").is_some());
    assert!(rt.presented("cap-tile-new-lib-run-b").is_some());
    assert!(rt.presented("cap-tile-new-old-same-stem").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_accepted_bumper_room_switch_focuses_its_destination_tab() {
    let dir = temp_capture_dir("bumper-focus");
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    rt.update(|_, tx| tx.focus("nav-library", true));
    settle(&mut rt);

    // Discard & leave.
    rt.update(|s, tx| s.apply_gamepad_action(crate::gamepad::GamepadAction::NextRoom, tx));
    settle(&mut rt);
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    assert_eq!(rt.state.room, Room::Library);
    assert_ne!(
        rt.presented_focus_key(),
        Some("nav-discord"),
        "showing the question must not move focus to the destination tab"
    );
    click_element(&mut rt, "cap-editor-replace-discard");
    assert_eq!(rt.state.room, Room::Discord);
    assert_eq!(
        rt.presented_focus_key(),
        Some("nav-discord"),
        "an accepted bumper switch must focus the destination tab"
    );

    // Save & leave, after the save reply.
    rt.update(|s, _| {
        s.switch_room(Room::Library);
    });
    settle(&mut rt);
    dirty_snip_editor(&mut rt, &dir);
    rt.update(|_, tx| tx.focus("nav-library", true));
    settle(&mut rt);
    rt.update(|s, tx| s.apply_gamepad_action(crate::gamepad::GamepadAction::NextRoom, tx));
    settle(&mut rt);
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-save");
    finish_save_work(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Discord,
        "Save & leave must reach the room the bumper asked for"
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("nav-discord"),
        "the destination tab must be focused after a room switch that waited for a save"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Round 8: one guard for every room request -------------------------

fn focused_standalone(dir: &std::path::Path) -> AppState {
    let mut s = state_with_capture_folder(dir);
    s.status = crate::state::HostStatus::Standalone;
    s.room = Room::Library;
    s.chrome.window_focused = true;
    s
}

fn prompt_destination(rt: &Runtime<AppState>) -> Option<String> {
    rt.state
        .media
        .captures_ui
        .prompt
        .as_ref()
        .map(|p| match &p.destination {
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::Room { room, .. },
            ) => format!("room:{:?}", room),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::History { room, .. },
            ) => format!("history:{:?}", room),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::Captures { .. },
            ) => "captures".into(),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::Tour { .. },
            ) => "tour".into(),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::SpotifyUri { uri, .. },
            ) => format!("spotify:{uri}"),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::MusicPanel { .. },
            ) => "music-panel".into(),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::LibraryGame { id, .. },
            ) => format!("game:{id}"),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::LibraryNewFolder,
            ) => "new-folder".into(),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::LibraryAddGame,
            ) => "add-game".into(),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::LibraryRefresh,
            ) => "refresh".into(),
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::DiscordMessage { id, .. },
            ) => format!("message:{id}"),
            crate::captures_viewer::Destination::Close => "close".into(),
        })
}

fn editor_strokes(rt: &Runtime<AppState>) -> Option<usize> {
    match rt.state.media.captures_ui.overlay {
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => Some(ed.annotations_len()),
        _ => None,
    }
}

#[test]
fn a_music_deep_link_asks_before_it_leaves_a_dirty_snip_editor() {
    let dir = temp_capture_dir("deeplink-leave");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");

    rt.update(|st, _| {
        st.apply_app_open(&serde_json::json!({ "room": "music" }));
    });
    settle(&mut rt);

    assert_eq!(rt.state.room, Room::Library);
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert_eq!(editor_strokes(&rt), Some(annotations));
    assert_eq!(prompt_destination(&rt).as_deref(), Some("room:Music"));
    assert!(rt.presented("cap-editor-replace-prompt").is_some());

    click_element(&mut rt, "cap-editor-replace-save");
    finish_save_work(&mut rt);

    assert!(dir.join("Desktop").join("one edited.png").is_file());
    assert_eq!(rt.state.room, Room::Music);
    assert!(!rt.state.snip_editor_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_deep_link_cannot_replace_the_question_escape_is_asking() {
    let dir = temp_capture_dir("deeplink-close-prompt");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert_eq!(prompt_destination(&rt).as_deref(), Some("close"));

    rt.update(|st, _| {
        st.apply_app_open(&serde_json::json!({ "room": "music" }));
    });
    settle(&mut rt);

    assert_eq!(rt.state.room, Room::Library);
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert_eq!(editor_strokes(&rt), Some(annotations));
    assert_eq!(prompt_destination(&rt).as_deref(), Some("close"));

    click_element(&mut rt, "cap-editor-replace-cancel");
    assert_eq!(rt.state.room, Room::Library);
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert_eq!(editor_strokes(&rt), Some(annotations));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_palette_room_command_asks_the_dirty_editor_before_it_navigates() {
    let dir = temp_capture_dir("palette-leave");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");

    rt.update(|st, tx| {
        st.execute_palette_target(crate::state::PaletteTarget::Room(Room::Music), tx);
    });
    settle(&mut rt);

    assert_eq!(rt.state.room, Room::Library);
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert_eq!(editor_strokes(&rt), Some(annotations));
    assert_eq!(prompt_destination(&rt).as_deref(), Some("room:Music"));
    assert!(rt.presented("cap-editor-replace-prompt").is_some());

    click_element(&mut rt, "cap-editor-replace-discard");
    assert_eq!(rt.state.room, Room::Music);
    assert!(!rt.state.capture_overlay_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_search_capsule_cannot_open_the_palette_behind_the_editor() {
    let dir = temp_capture_dir("search-behind-editor");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);

    let (x, y) = rt
        .find("search-capsule")
        .expect("the search capsule is live");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);

    assert!(!rt.state.palette_open, "the palette must stay closed");
    assert!(rt.presented("palette-input").is_none());
    assert_eq!(editor_strokes(&rt), Some(annotations));
    assert!(rt.state.snip_editor_open());

    rt.update(|st, tx| {
        st.apply_gamepad_action_if(crate::gamepad::GamepadAction::Search, tx);
    });
    settle(&mut rt);
    assert!(!rt.state.palette_open);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tour_waits_for_the_dirty_editor_instead_of_switching_rooms() {
    let dir = temp_capture_dir("tour-leave");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut s = focused_standalone(&dir);
    s.room = Room::Music;
    let mut rt = runtime(s, (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");

    rt.update(|st, _| st.start_tour());
    settle(&mut rt);

    assert_eq!(rt.state.room, Room::Music);
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert_eq!(editor_strokes(&rt), Some(annotations));
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    assert_eq!(rt.state.setup.beat, None);
    assert!(rt.presented("exo-tour-card").is_none());

    // Negative control: Keep editing cancels the tour request completely.
    click_element(&mut rt, "cap-editor-replace-cancel");
    assert_eq!(rt.state.room, Room::Music);
    assert_eq!(rt.state.setup.beat, None);
    assert!(rt.presented("exo-tour-card").is_none());
    assert_eq!(editor_strokes(&rt), Some(annotations));

    // Request tour again, then accept with Save & leave.
    rt.update(|st, _| st.start_tour());
    settle(&mut rt);
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-save");
    finish_save_work(&mut rt);

    assert!(dir.join("Desktop").join("one edited.png").is_file());
    assert!(!rt.state.capture_overlay_open());
    assert_eq!(rt.state.room, Room::Library);
    assert_eq!(rt.state.setup.beat, Some(0));
    assert!(
        rt.presented("exo-tour-card").is_some(),
        "Save & leave must run the whole tour command and present the first tour card"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolved_spotify_album_uri_waits_for_dirty_editor_then_opens_album() {
    let dir = temp_capture_dir("spotify-album-leave");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");

    let album_uri = "spotify:album:4aawyAB9vmqN3uQ7FjRGTy";
    rt.update(|st, _| st.music_handle_resolved_spotify_uri(album_uri));
    settle(&mut rt);

    assert_eq!(rt.state.room, Room::Library);
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert_eq!(editor_strokes(&rt), Some(annotations));
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    assert_eq!(rt.state.media.music_nav, crate::media_state::MusicNav::Home);

    // Negative control: Keep editing executes none of it.
    click_element(&mut rt, "cap-editor-replace-cancel");
    assert_eq!(rt.state.room, Room::Library);
    assert_eq!(rt.state.media.music_nav, crate::media_state::MusicNav::Home);
    assert_eq!(editor_strokes(&rt), Some(annotations));

    // Request again, then Discard & leave.
    rt.update(|st, _| st.music_handle_resolved_spotify_uri(album_uri));
    settle(&mut rt);
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    click_element(&mut rt, "cap-editor-replace-discard");

    assert!(!rt.state.capture_overlay_open());
    assert_eq!(rt.state.room, Room::Music);
    assert_eq!(
        rt.state.media.music_nav,
        crate::media_state::MusicNav::Collection {
            uri: album_uri.to_string(),
            kind: "album".to_string(),
            title: String::new(),
            edit: false,
        },
        "Discard & leave must open the exact requested Spotify album"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_captures_page_waits_for_a_dirty_editor_in_another_room() {
    let dir = temp_capture_dir("captures-leave");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");
    rt.state.room = Room::Music;

    rt.update(|st, _| st.open_captures());
    settle(&mut rt);

    assert_eq!(rt.state.room, Room::Music);
    assert!(!rt.state.media.captures_ui.open);
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert_eq!(editor_strokes(&rt), Some(annotations));
    assert_eq!(prompt_destination(&rt).as_deref(), Some("captures"));

    rt.update(|st, _| st.close_capture_overlay(None));
    assert!(!rt.state.capture_overlay_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn top_capture_btn_menu_over_library_editor_asks_first_then_opens_captures() {
    let dir = temp_capture_dir("badge-library");
    let shot = dir.join("Desktop").join("shot.png");
    let bytes = write_solid_png(&shot, 220, 150, [40, 150, 90, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    let annotations = dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");

    let sz = bytes.len() as u64;
    let mut list_items = Vec::new();
    for i in 0..3 {
        list_items.push(CaptureItemDto {
            id: format!("unseen-{i}"),
            kind: "screenshot".into(),
            name: format!("unseen {i}"),
            saved_at: format!("2026-12-09T12:0{i}:00.0000000Z"),
            size_bytes: sz,
            rel_path: r"Desktop\shot.png".into(),
            ..Default::default()
        });
    }
    list_items.push(CaptureItemDto {
        id: "old-existing".into(),
        kind: "screenshot".into(),
        name: "old existing".into(),
        saved_at: "2026-12-09T11:00:00.0000000Z".into(),
        size_bytes: sz,
        rel_path: r"Desktop\shot.png".into(),
        ..Default::default()
    });
    rt.update(move |st, _| {
        st.set_captures_last_seen("2026-12-09T11:00:00.0000000Z");
        st.captures_loaded(
            "all",
            Some(CaptureListReply {
                ok: true,
                present: true,
                latest: list_items.first().cloned(),
                total: list_items.len() as u32,
                screenshots: list_items.len() as u32,
                items: list_items,
                ..Default::default()
            }),
        );
        st.set_test_host_unseen_count(3);
    });
    settle(&mut rt);

    assert!(rt.presented("notice-stack").is_none());
    assert_eq!(rt.state.unseen_capture_count(), 3);

    visit_captures_from_bar(&mut rt);

    assert_eq!(rt.state.room, Room::Library);
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    assert_eq!(prompt_destination(&rt).as_deref(), Some("captures"));
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert_eq!(editor_strokes(&rt), Some(annotations));
    assert!(!rt.state.media.captures_ui.open);
    assert_eq!(rt.state.unseen_capture_count(), 3);

    click_element(&mut rt, "cap-editor-replace-cancel");
    assert_eq!(rt.state.unseen_capture_count(), 3);
    assert!(!rt.state.media.captures_ui.open);

    visit_captures_from_bar(&mut rt);
    click_element(&mut rt, "cap-editor-replace-save");
    finish_save_work(&mut rt);

    assert!(dir.join("Desktop").join("one edited.png").is_file());
    assert!(!rt.state.capture_overlay_open());
    assert_eq!(rt.state.room, Room::Library);
    assert!(rt.state.media.captures_ui.open);
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);
    for i in 0..3 {
        assert!(
            rt.presented(&format!("cap-tile-new-unseen-{i}")).is_some(),
            "new capture unseen-{i} must be highlighted on the Captures page"
        );
    }
    assert!(
        rt.presented("cap-tile-new-old-existing").is_none(),
        "already-seen capture sharing rel_path must not be highlighted"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn top_capture_btn_from_music_lands_on_the_captures_page() {
    let dir = temp_capture_dir("badge-music");
    let shot = dir.join("Desktop").join("shot.png");
    let bytes = write_solid_png(&shot, 220, 150, [40, 150, 90, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    rt.state.room = Room::Music;
    let sz = bytes.len() as u64;
    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "mus-cap",
            "mus-cap-id",
            "screenshot",
            Some(r"Desktop\shot.png"),
            false,
            sz,
        ));
        push_library_capture(
            st,
            CaptureItemDto {
                id: "mus-cap-id".into(),
                kind: "screenshot".into(),
                name: "mus-cap".into(),
                saved_at: "2026-12-09T12:08:00.0000000Z".into(),
                size_bytes: sz,
                rel_path: r"Desktop\shot.png".into(),
                ..Default::default()
            },
        );
    });
    settle(&mut rt);
    assert_eq!(rt.state.unseen_capture_count(), 1);

    visit_captures_from_bar(&mut rt);

    assert_eq!(rt.state.room, Room::Music);
    assert!(rt.presented("cap-editor-replace-prompt").is_some());
    assert!(!rt.state.media.captures_ui.open);
    assert_eq!(rt.state.unseen_capture_count(), 1);

    click_element(&mut rt, "cap-editor-replace-discard");

    assert_eq!(rt.state.room, Room::Library);
    assert!(rt.state.media.captures_ui.open);
    assert!(!rt.state.capture_overlay_open());
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_history_move_waits_for_the_dirty_editor_and_leaves_the_index_alone() {
    let dir = temp_capture_dir("history-leave");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    rt.update(|st, _| {
        st.switch_room(Room::Music);
    });
    rt.update(|st, _| {
        st.switch_room(Room::Library);
    });
    let index_before = rt.state.chrome.room_history_index;
    assert!(index_before >= 1);
    let annotations = dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");

    let mut moved = false;
    rt.update(|st, _| {
        moved = st.navigate_history(-1);
    });
    assert!(moved);
    settle(&mut rt);

    assert_eq!(rt.state.room, Room::Library);
    assert_eq!(rt.state.chrome.room_history_index, index_before);
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert_eq!(editor_strokes(&rt), Some(annotations));
    assert_eq!(prompt_destination(&rt).as_deref(), Some("history:Music"));

    click_element(&mut rt, "cap-editor-replace-discard");
    assert_eq!(rt.state.room, Room::Music);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keep_editing_revokes_the_close_done_asked_for() {
    let dir = temp_capture_dir("done-keep-editing");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");

    click_element(&mut rt, "cap-editor-done");
    assert!(matches!(
        rt.state.media.captures_ui.overlay,
        Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) if ed.saving
    ));

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert_eq!(prompt_destination(&rt).as_deref(), Some("close"));
    click_element(&mut rt, "cap-editor-replace-cancel");
    assert!(!rt.state.media.captures_ui.prompt_open());

    finish_save_work(&mut rt);

    assert!(dir.join("Desktop").join("one edited.png").is_file());
    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert!(!rt.state.snip_editor_dirty_or_saving());
    assert!(rt.state.media.captures_ui.open_pending_after_save.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn done_still_closes_the_editor_when_nobody_keeps_editing() {
    let dir = temp_capture_dir("done-closes");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    dirty_snip_editor(&mut rt, &dir);

    click_element(&mut rt, "cap-editor-done");
    finish_save_work(&mut rt);

    assert!(dir.join("Desktop").join("one edited.png").is_file());
    assert!(!rt.state.capture_overlay_open());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keep_editing_revokes_done_close_on_the_connected_reply_path() {
    let dir = temp_capture_dir("done-keep-editing-connected");
    let one = dir.join("Desktop").join("one.png");
    write_solid_png(&one, 220, 150, [30, 80, 150, 255]);
    let mut s = state_with_capture_folder(&dir);
    s.status = crate::state::HostStatus::Connected;
    s.room = Room::Library;
    s.chrome.window_focused = true;
    let mut rt = runtime(s, (1280, 720));
    dirty_snip_editor(&mut rt, &dir);
    let exec = open_editor_exec(&rt).expect("the dirty editor is open");

    click_element(&mut rt, "cap-editor-done");
    finish_save_work(&mut rt);
    let op = rt.state.media.captures_ui.save_uploads[0].op();

    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert_eq!(prompt_destination(&rt).as_deref(), Some("close"));
    click_element(&mut rt, "cap-editor-replace-cancel");

    rt.update(move |st, tx| {
        st.capture_save_edit_replied(
            op,
            Ok(exo_rpc::CaptureSaveEditReply {
                ok: true,
                message: None,
                item: Some(CaptureItemDto {
                    id: "one-edited".into(),
                    kind: "screenshot".into(),
                    game: String::new(),
                    name: "one edited".into(),
                    rel_path: r"Desktop\one edited.png".into(),
                    size_bytes: 100,
                    ..Default::default()
                }),
                token: None,
            }),
            Some(tx),
        );
    });
    settle(&mut rt);

    assert_eq!(open_editor_exec(&rt), Some(exec));
    assert!(rt.state.capture_overlay_open());
    assert!(!rt.state.snip_editor_dirty_or_saving());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_snips_in_a_fullscreen_game_increment_unseen_without_cards() {
    let dir = temp_capture_dir("two-ingame-badge");
    let shot = dir.join("Desktop").join("shot.png");
    let bytes = write_solid_png(&shot, 220, 150, [40, 150, 90, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    let sz = bytes.len() as u64;

    rt.update(move |st, _| {
        st.apply_capture_saved(saved_event(
            "a",
            "id-a",
            "snip",
            Some(r"Desktop\shot.png"),
            true,
            sz,
        ));
        st.apply_capture_saved(saved_event(
            "b",
            "id-b",
            "snip",
            Some(r"Desktop\shot.png"),
            true,
            sz,
        ));
        push_library_capture(
            st,
            CaptureItemDto {
                id: "id-a".into(),
                kind: "screenshot".into(),
                name: "a".into(),
                saved_at: "2026-12-09T12:01:00.0000000Z".into(),
                size_bytes: sz,
                rel_path: r"Desktop\shot.png".into(),
                ..Default::default()
            },
        );
        push_library_capture(
            st,
            CaptureItemDto {
                id: "id-b".into(),
                kind: "screenshot".into(),
                name: "b".into(),
                saved_at: "2026-12-09T12:02:00.0000000Z".into(),
                size_bytes: sz,
                rel_path: r"Desktop\shot.png".into(),
                ..Default::default()
            },
        );
    });
    settle(&mut rt);

    assert!(!rt.state.capture_overlay_open());
    assert!(rt.presented("notice-stack").is_none());
    assert_eq!(rt.state.unseen_capture_count(), 2);

    rt.update(|st, _| st.set_window_focused(false));
    settle(&mut rt);
    rt.update(|st, _| st.set_window_focused(true));
    settle(&mut rt);
    assert!(!rt.state.capture_overlay_open());
    assert_eq!(rt.state.unseen_capture_count(), 2);

    visit_captures_from_bar(&mut rt);
    assert!(rt.state.media.captures_ui.open);
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nine_snips_alongside_repairs_increment_unseen_and_highlight_on_visit() {
    let dir = temp_capture_dir("nine-badge");
    let shot = dir.join("Desktop").join("shot.png");
    let bytes = write_solid_png(&shot, 220, 150, [40, 150, 90, 255]);
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));

    for game in ["steam:730", "steam:440", "riot:rl"] {
        let game = game.to_string();
        let dep = format!("dep-{game}");
        rt.update(move |st, _| {
            st.apply_host_event(exo_rpc::HostEvent::Raw {
                event: "anticheat.missing".into(),
                data: serde_json::json!({
                    "gameId": game,
                    "title": format!("Game {game}"),
                    "name": "Anti-Cheat",
                    "removed": "Apex Legends",
                    "dependencyId": dep,
                }),
            });
        });
    }
    settle(&mut rt);
    for game in ["steam:730", "steam:440", "riot:rl"] {
        assert_eq!(rt.state.launch_problem(game, "").unwrap().0, "Repair");
    }

    let sz = bytes.len() as u64;
    let mut list_items = Vec::new();
    for i in 0..9 {
        let id = format!("nine-{i}");
        let name = format!("nine {}", i % 3);
        rt.update(move |st, _| {
            st.apply_capture_saved(saved_event(
                &name,
                &id,
                "snip",
                Some(r"Desktop\shot.png"),
                true,
                sz,
            ));
        });
        list_items.push(CaptureItemDto {
            id: format!("nine-{i}"),
            kind: "screenshot".into(),
            name: format!("nine {}", i % 3),
            saved_at: format!("2026-12-09T12:{i:02}:00.0000000Z"),
            size_bytes: sz,
            rel_path: r"Desktop\shot.png".into(),
            ..Default::default()
        });
    }
    rt.update(move |st, _| {
        st.media.captures_ui.list = Some(CaptureListReply {
            ok: true,
            present: true,
            latest: list_items.first().cloned(),
            total: list_items.len() as u32,
            screenshots: list_items.len() as u32,
            items: list_items,
            ..Default::default()
        });
        st.set_test_host_unseen_count(9);
    });
    settle(&mut rt);

    for game in ["steam:730", "steam:440", "riot:rl"] {
        assert_eq!(rt.state.launch_problem(game, "").unwrap().0, "Repair");
    }
    assert!(rt.presented("notice-stack").is_none());
    assert_eq!(rt.state.unseen_capture_count(), 9);

    visit_captures_from_bar(&mut rt);
    assert!(rt.state.media.captures_ui.open);
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);
    for i in 0..9 {
        assert!(
            rt.presented(&format!("cap-tile-new-nine-{i}")).is_some(),
            "nine-{i} must be highlighted when visiting Captures"
        );
    }

    rt.update(|st, _| st.capture_open("nine-0"));
    settle(&mut rt);
    assert!(rt.state.capture_viewer_open());
    assert_eq!(rt.state.unseen_capture_count(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn visiting_captures_advances_the_watermark_and_opening_a_capture_dismisses_its_new_pill() {
    let dir = temp_capture_dir("open-clears-badge");
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    let item_dto = CaptureItemDto {
        id: "open-1".into(),
        kind: "screenshot".into(),
        name: "open-1".into(),
        saved_at: "2026-12-09T12:10:00.0000000Z".into(),
        ..Default::default()
    };
    rt.update(move |st, _| {
        st.media.captures_ui.list = Some(CaptureListReply {
            ok: true,
            present: true,
            latest: Some(item_dto.clone()),
            total: 1,
            screenshots: 1,
            items: vec![item_dto],
            ..Default::default()
        });
        st.apply_capture_saved(saved_event(
            "open-1",
            "open-1",
            "screenshot",
            None,
            false,
            100,
        ));
        st.set_test_host_unseen_count(1);
    });
    settle(&mut rt);
    assert_eq!(rt.state.unseen_capture_count(), 1);

    visit_captures_from_bar(&mut rt);
    assert!(rt.state.media.captures_ui.open);
    assert!(rt.presented("cap-tile-new-open-1").is_some());
    rt.update(|st, _| st.capture_open("open-1"));
    settle(&mut rt);
    assert!(rt.presented("cap-tile-new-open-1").is_none());
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_screenshots_restart_recycle_visit_and_seq_only_arrival() {
    let dir = temp_capture_dir("k2-persisted-badge");
    let shot1_path = dir.join("Desktop").join("shot1.png");
    let shot2_path = dir.join("Desktop").join("shot2.png");
    let mp4_path = dir.join("Rocket League").join("run.mp4");
    let b1 = write_solid_png(&shot1_path, 220, 150, [40, 150, 90, 255]);
    let b2 = write_solid_png(&shot2_path, 220, 150, [150, 70, 40, 255]);
    let mp4_len = write_real_mp4(&mp4_path) as u64;

    let shot1 = CaptureItemDto {
        id: "shot-1".into(),
        kind: "screenshot".into(),
        name: "shot1".into(),
        saved_at: "2026-12-09T12:00:00.0000000Z".into(),
        size_bytes: b1.len() as u64,
        rel_path: r"Desktop\shot1.png".into(),
        ..Default::default()
    };
    let shot2 = CaptureItemDto {
        id: "shot-2".into(),
        kind: "screenshot".into(),
        name: "shot2".into(),
        saved_at: "2026-12-09T12:01:00.0000000Z".into(),
        size_bytes: b2.len() as u64,
        rel_path: r"Desktop\shot2.png".into(),
        ..Default::default()
    };
    let list_two = CaptureListReply {
        ok: true,
        present: true,
        latest: Some(shot2.clone()),
        total: 2,
        screenshots: 2,
        items: vec![shot2.clone(), shot1.clone()],
        ..Default::default()
    };

    // 1. Two screenshots arrive, restart Exo -> unseen count = 2.
    let mut rt = runtime(focused_standalone(&dir), (1280, 720));
    rt.update({
        let list_two = list_two.clone();
        move |st, _| {
            st.captures_loaded("all", Some(list_two));
            st.set_test_host_unseen_count(2);
        }
    });
    settle(&mut rt);
    assert_eq!(rt.state.unseen_capture_count(), 2);

    let persisted_settings = rt.state.settings.clone();
    drop(rt);
    let mut restarted = focused_standalone(&dir);
    restarted.apply_settings(persisted_settings);
    let mut rt = runtime(restarted, (1280, 720));
    rt.update({
        let list_two = list_two.clone();
        move |st, _| {
            st.captures_loaded("all", Some(list_two));
            st.set_test_host_unseen_count(2);
        }
    });
    settle(&mut rt);
    assert_eq!(rt.state.unseen_capture_count(), 2);

    // 2. Recycle one -> unseen count = 1.
    let _ = std::fs::remove_file(&shot1_path);
    let list_one = CaptureListReply {
        ok: true,
        present: true,
        latest: Some(shot2.clone()),
        total: 1,
        screenshots: 1,
        items: vec![shot2.clone()],
        ..Default::default()
    };
    rt.update(move |st, _| {
        st.captures_loaded("all", Some(list_one));
        st.set_test_host_unseen_count(1);
    });
    settle(&mut rt);
    assert_eq!(rt.state.unseen_capture_count(), 1);

    // 3. With both screenshots present, visit Captures -> unseen count = 0, both highlighted,
    // and captures_last_seen advances to the newest entry's created time.
    let _ = write_solid_png(&shot1_path, 220, 150, [40, 150, 90, 255]);
    rt.update({
        let list_two = list_two.clone();
        move |st, _| {
            st.captures_loaded("all", Some(list_two));
            st.set_test_host_unseen_count(2);
        }
    });
    settle(&mut rt);
    assert_eq!(rt.state.unseen_capture_count(), 2);

    visit_captures_from_bar(&mut rt);
    assert!(rt.state.media.captures_ui.open);
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);
    assert!(rt.presented("cap-tile-new-shot-1").is_some());
    assert!(rt.presented("cap-tile-new-shot-2").is_some());
    assert_eq!(
        rt.state
            .settings
            .ui_prefs
            .get(crate::captures::CAPTURES_LAST_SEEN_PREF)
            .and_then(|v| v.as_str()),
        Some("2026-12-09T12:01:00.0000000Z")
    );

    // 4. Restart again with persisted captures_last_seen -> unseen count = 0 and nothing highlighted.
    let persisted_after_visit = rt.state.settings.clone();
    drop(rt);
    let mut restarted2 = focused_standalone(&dir);
    restarted2.apply_settings(persisted_after_visit);
    let mut rt = runtime(restarted2, (1280, 720));
    rt.update({
        let list_two = list_two.clone();
        move |st, _| st.captures_loaded("all", Some(list_two))
    });
    settle(&mut rt);
    assert_eq!(rt.state.unseen_capture_count(), 0);

    // 5. Seq-only arrival (no wire id or rel_path on the event) is counted and highlighted
    // when the library lists the new file.
    let seq_item = CaptureItemDto {
        id: "lib-run-mp4".into(),
        kind: "clip".into(),
        game: "Rocket League".into(),
        name: "run".into(),
        saved_at: "2026-12-09T12:02:00.0000000Z".into(),
        size_bytes: mp4_len,
        rel_path: r"Rocket League\run.mp4".into(),
        ..Default::default()
    };
    rt.update(move |st, _| {
        st.apply_capture_saved(exo_rpc::CaptureSavedEvent {
            name: "run".into(),
            id: None,
            kind: "recording".into(),
            game: String::new(),
            rel_path: None,
            in_game: false,
            saved_at: Some("2026-12-09T12:02:00.0000000Z".into()),
            size_bytes: mp4_len,
        });
        st.captures_loaded(
            "all",
            Some(CaptureListReply {
                ok: true,
                present: true,
                latest: Some(seq_item.clone()),
                total: 3,
                clips: 1,
                screenshots: 2,
                items: vec![seq_item, shot2, shot1],
                ..Default::default()
            }),
        );
        st.set_test_host_unseen_count(1);
    });
    settle(&mut rt);
    assert_eq!(rt.state.unseen_capture_count(), 1);

    visit_captures_from_bar(&mut rt);
    reply_to_capture_visit(&mut rt, 0);
    assert_eq!(rt.state.unseen_capture_count(), 0);
    assert!(rt.presented("cap-tile-new-lib-run-mp4").is_some());
    assert!(rt.presented("cap-tile-new-shot-1").is_none());
    assert!(rt.presented("cap-tile-new-shot-2").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

// ---- C4: tear model for the simplified design -------------------------

mod tear_decisions {
    use super::*;
    use serde_json::json;
    use tear_pbt::prelude::*;

    #[derive(Clone, Copy, Debug)]
    enum Act {
        Edit,
        Undo,
        SaveStart,
        SaveReply,
        TabClick,
        TabClickDiscord,
        Bumper,
        CaptureBtnClick,
        StartTour,
        SpotifyAlbum,
        Arrive,
        FocusOut,
        FocusIn,
        SaveAndOpen,
        DiscardAndOpen,
        CancelPrompt,
        EscapeKey,
        SaveReplyFail,
        SaveThenTab,
        Done,
        DeepLink,
        PaletteRoom,
        OpenPalette,
        RecycleCapture,
    }

    fn act(i: i32) -> Act {
        match i.rem_euclid(24) {
            0 => Act::Edit,
            1 => Act::Undo,
            2 => Act::SaveStart,
            3 => Act::SaveReply,
            4 => Act::TabClick,
            5 => Act::TabClickDiscord,
            6 => Act::Bumper,
            7 => Act::CaptureBtnClick,
            8 => Act::StartTour,
            9 => Act::SpotifyAlbum,
            10 => Act::Arrive,
            11 => Act::FocusOut,
            12 => Act::FocusIn,
            13 => Act::SaveAndOpen,
            14 => Act::DiscardAndOpen,
            15 => Act::CancelPrompt,
            16 => Act::EscapeKey,
            17 => Act::SaveReplyFail,
            18 => Act::SaveThenTab,
            19 => Act::Done,
            20 => Act::DeepLink,
            21 => Act::PaletteRoom,
            22 => Act::OpenPalette,
            _ => Act::RecycleCapture,
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Kind {
        None,
        Editor,
        Viewer,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum DestKind {
        Room(Room),
        Captures,
        TourStart,
        SpotifyAlbum(String),
        Close,
    }

    #[derive(Clone, Debug)]
    struct Seen {
        room: Room,
        captures_open: bool,
        tour_beat: Option<usize>,
        spotify_album: Option<String>,
        prompt: bool,
        pending_dest: Option<DestKind>,
        exec: Option<u64>,
        strokes: usize,
        saving: bool,
        kind: Kind,
        capture: Option<String>,
        unseen_count: usize,
        badge_presented: bool,
    }

    fn dest_kind(dest: &crate::captures_viewer::Destination) -> DestKind {
        match dest {
            crate::captures_viewer::Destination::Nav(nav) => match nav {
                crate::captures_viewer::PendingNav::DiscordMessage { .. } => {
                    DestKind::Room(Room::Discord)
                }
                crate::captures_viewer::PendingNav::Room { room, .. }
                | crate::captures_viewer::PendingNav::History { room, .. } => DestKind::Room(*room),
                crate::captures_viewer::PendingNav::Captures { .. } => DestKind::Captures,
                crate::captures_viewer::PendingNav::Tour { .. } => DestKind::TourStart,
                crate::captures_viewer::PendingNav::SpotifyUri { uri, .. } => {
                    DestKind::SpotifyAlbum(uri.clone())
                }
                crate::captures_viewer::PendingNav::MusicPanel { .. } => {
                    DestKind::Room(Room::Music)
                }
                crate::captures_viewer::PendingNav::LibraryGame { .. }
                | crate::captures_viewer::PendingNav::LibraryNewFolder
                | crate::captures_viewer::PendingNav::LibraryAddGame
                | crate::captures_viewer::PendingNav::LibraryRefresh => {
                    DestKind::Room(Room::Library)
                }
            },
            crate::captures_viewer::Destination::Close => DestKind::Close,
        }
    }

    fn content(rt: &Runtime<AppState>) -> Option<crate::captures_viewer::EditorSnapshot> {
        match &rt.state.media.captures_ui.overlay {
            Some(crate::captures_viewer::CaptureOverlay::Editor(ed)) => Some(ed.snapshot()),
            _ => None,
        }
    }

    fn seen(rt: &Runtime<AppState>) -> Seen {
        let ui = &rt.state.media.captures_ui;
        let (exec, strokes, saving, kind) = match ui.overlay {
            Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => (
                Some(ed.exec_id),
                ed.annotations_len(),
                ed.saving,
                Kind::Editor,
            ),
            Some(crate::captures_viewer::CaptureOverlay::Viewer(_)) => {
                (None, 0, false, Kind::Viewer)
            }
            None => (None, 0, false, Kind::None),
        };
        let spotify_album = match &rt.state.media.music_nav {
            crate::media_state::MusicNav::Collection { uri, .. } => Some(uri.clone()),
            _ => None,
        };
        Seen {
            room: rt.state.room,
            captures_open: ui.open,
            tour_beat: rt.state.setup.beat,
            spotify_album,
            prompt: ui.prompt_open(),
            pending_dest: ui.prompt.as_ref().map(|p| dest_kind(&p.destination)),
            exec,
            strokes,
            saving,
            kind,
            capture: overlay_capture(rt),
            unseen_count: rt.state.unseen_capture_count(),
            badge_presented: rt.presented("top-capture-badge").is_some(),
        }
    }

    fn overlay_capture(rt: &Runtime<AppState>) -> Option<String> {
        match rt.state.media.captures_ui.overlay {
            Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
                Some(ed.item.id.clone())
            }
            Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) => Some(v.item.id.clone()),
            None => None,
        }
    }

    fn fresh_editor(dir: &std::path::Path) -> Runtime<AppState> {
        let mut s = state_with_capture_folder(dir);
        s.status = crate::state::HostStatus::Standalone;
        s.room = Room::Library;
        let mut rt = runtime(s, (1280, 720));
        dirty_snip_editor(&mut rt, dir);
        rt
    }

    #[test]
    fn done_after_undo_only_closes_for_the_exact_saved_content() {
        for replace in [false, true] {
            let dir = temp_capture_dir(if replace {
                "save-replaced"
            } else {
                "save-undone"
            });
            write_solid_png(
                &dir.join("Desktop").join("one.png"),
                220,
                150,
                [30, 80, 150, 255],
            );
            let mut rt = fresh_editor(&dir);
            click_element(&mut rt, "cap-editor-done");
            editor_stroke(&mut rt);
            ctrl_key(&mut rt, "z");
            if replace {
                ctrl_key(&mut rt, "z");
                let stage = rect(&rt, "cap-editor-canvas-stage");
                rt.pointer_down(stage[0] + 50.0, stage[1] + 45.0);
                rt.pointer_move(stage[0] + 120.0, stage[1] + 65.0);
                rt.pointer_up(stage[0] + 120.0, stage[1] + 65.0);
                settle(&mut rt);
            }
            assert_eq!(seen(&rt).strokes, 1);
            assert!(seen(&rt).saving);
            finish_save_work(&mut rt);
            assert_eq!(rt.state.snip_editor_open(), replace);
            assert_eq!(rt.state.snip_editor_dirty_or_saving(), replace);
        }
    }

    #[test]
    fn done_undo_music_edit_then_save_reply_keeps_the_replacement_stroke() {
        let dir = temp_capture_dir("done-undo-music-edit");
        let mut rt = fresh_editor(&dir);
        let saved = content(&rt);
        click_element(&mut rt, "cap-editor-done");
        ctrl_key(&mut rt, "z");
        click_element(&mut rt, "nav-music");
        editor_stroke(&mut rt);
        let edited = content(&rt);
        assert_eq!(seen(&rt).strokes, 1);
        assert!(seen(&rt).saving);
        assert!(saved != edited);
        finish_save_work(&mut rt);
        assert_eq!(seen(&rt).kind, Kind::Editor);
        assert_eq!(seen(&rt).room, Room::Library);
        assert!(content(&rt) == edited);
    }

    #[tear_pbt::test(runs = 120)]
    fn the_decision_path_never_loses_strokes_or_consumes_a_capture() {
        let dir = temp_capture_dir("tear-decisions");
        write_solid_png(
            &dir.join("Desktop").join("one.png"),
            220,
            150,
            [30, 80, 150, 255],
        );
        let two = dir.join("Desktop").join("two.png");
        write_solid_png(&two, 220, 150, [150, 70, 40, 255]);
        let choices = r#gen::frequency([
            (4, r#gen::constant(0)),   // Edit
            (8, r#gen::constant(1)),   // Undo
            (5, r#gen::constant(2)),   // SaveStart
            (8, r#gen::constant(3)),   // SaveReply
            (7, r#gen::constant(4)),   // TabClick
            (5, r#gen::constant(5)),   // TabClickDiscord
            (4, r#gen::constant(6)),   // Bumper
            (8, r#gen::constant(7)),   // CaptureBtnClick
            (6, r#gen::constant(8)),   // StartTour
            (6, r#gen::constant(9)),   // SpotifyAlbum
            (10, r#gen::constant(10)), // Arrive
            (2, r#gen::constant(11)),  // FocusOut
            (2, r#gen::constant(12)),  // FocusIn
            (8, r#gen::constant(13)),  // SaveAndOpen
            (8, r#gen::constant(14)),  // DiscardAndOpen
            (5, r#gen::constant(15)),  // CancelPrompt
            (8, r#gen::constant(16)),  // EscapeKey
            (4, r#gen::constant(17)),  // SaveReplyFail
            (7, r#gen::constant(18)),  // SaveThenTab
            (6, r#gen::constant(19)),  // Done
            (5, r#gen::constant(20)),  // DeepLink
            (5, r#gen::constant(21)),  // PaletteRoom
            (3, r#gen::constant(22)),  // OpenPalette
            (4, r#gen::constant(23)),
        ]);
        let walks = r#gen::vec(choices, 0..=9);
        let starts = r#gen::constant_from([0, 1, 2]);
        let report = property(r#gen::tuple((walks, starts)), {
            let dir = dir.clone();
            move |_cx, (steps, start): (Vec<i32>, i32)| {
                let mut rt = fresh_editor(&dir);
                match start {
                    1 => {
                        ctrl_key(&mut rt, "z");
                        settle(&mut rt);
                        assert!(!rt.state.snip_editor_dirty_or_saving());
                    }
                    2 => {
                        rt.update(|st, _| st.set_window_focused(false));
                        settle(&mut rt);
                    }
                    _ => {}
                }
                let mut save_owes: Option<DestKind> = None;
                let mut save_content = None;
                let mut library_items: Vec<CaptureItemDto> = Vec::new();
                let mut last_seen_100ns: Option<i128> = None;

                for (step, choice) in steps.iter().enumerate() {
                    let before = seen(&rt);
                    let what = act(*choice);
                    let name = format!("{what:?}");
                    let mut may_dest: Option<DestKind> = None;
                    let mut expected_armed_dest: Option<DestKind> = None;
                    let mut may_capture: Option<String> = None;
                    let mut reply_settled_an_answer = false;
                    let mut arrived_snip = false;
                    let mut arrived_focused = true;
                    let mut reply_matches = false;
                    let before_content = content(&rt);
                    let album_uri = "spotify:album:tear-alb-1";

                    match what {
                        Act::Edit => {
                            let can_draw = matches!(
                                rt.state.media.captures_ui.overlay,
                                Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed))
                                    if !ed.decoding && ed.decode_error.is_none()
                            );
                            if can_draw {
                                editor_stroke(&mut rt);
                            }
                        }
                        Act::Undo => {
                            if before.exec.is_some() {
                                ctrl_key(&mut rt, "z");
                            }
                        }
                        Act::SaveStart => {
                            if before.exec.is_some() && before.strokes > 0 && !before.saving {
                                if before.prompt {
                                    save_owes = before.pending_dest.clone();
                                }
                                ctrl_key(&mut rt, "s");
                                save_content = before_content.clone();
                            }
                        }
                        Act::SaveReply => {
                            let owed = save_owes.take();
                            if before.saving {
                                reply_matches = save_content.take().is_some_and(|saved| Some(&saved) == before_content.as_ref());
                            }
                            if before.saving
                                && reply_matches
                                && let Some(o) = owed
                            {
                                may_dest = Some(o);
                                reply_settled_an_answer = true;
                            }
                            finish_save_work(&mut rt);
                        }
                        Act::SaveReplyFail => {
                            if before.exec.is_some() && before.strokes > 0 && !before.saving {
                                save_owes = None;
                                let mut saved_paths = None;
                                rt.update(|st, _| {
                                    if let Some(crate::captures_viewer::CaptureOverlay::Editor(
                                        ref mut ed,
                                    )) = st.media.captures_ui.overlay
                                    {
                                        saved_paths = Some((
                                            ed.path.take(),
                                            ed.saved_edited_path.take(),
                                            ed.original_source_path.take(),
                                            std::mem::take(&mut ed.original_rel_path),
                                            std::mem::take(&mut ed.item.rel_path),
                                        ));
                                    }
                                });
                                ctrl_key(&mut rt, "s");
                                finish_save_work(&mut rt);
                                rt.update(|st, _| {
                                    if let Some((p, sep, osp, orp, irp)) = saved_paths.take()
                                        && let Some(crate::captures_viewer::CaptureOverlay::Editor(
                                            ref mut ed,
                                        )) = st.media.captures_ui.overlay
                                    {
                                        ed.path = p;
                                        ed.saved_edited_path = sep;
                                        ed.original_source_path = osp;
                                        ed.original_rel_path = orp;
                                        ed.item.rel_path = irp;
                                    }
                                });
                                assert!(
rt.state.answers.get("cap-editor-save").and_then(exo_kit::Answer::reason).is_some(),"{name} at step {step} dropped the save failure"
                                );
                            }
                        }
                        Act::CancelPrompt => {
                            if before.prompt
                                && rt.presented("cap-editor-replace-cancel").is_some()
                            {
                                save_owes = None;
                                click_element(&mut rt, "cap-editor-replace-cancel");
                            }
                        }
                        Act::TabClick => {
                            if before.tour_beat.is_none() && rt.presented("nav-music").is_some() {
                                if !before.prompt && !before.saving && before.strokes == 0 {
                                    may_dest = Some(DestKind::Room(Room::Music));
                                }
                                click_element(&mut rt, "nav-music");
                            }
                        }
                        Act::TabClickDiscord => {
                            if before.tour_beat.is_none() && rt.presented("nav-discord").is_some() {
                                if !before.prompt && !before.saving && before.strokes == 0 {
                                    may_dest = Some(DestKind::Room(Room::Discord));
                                }
                                click_element(&mut rt, "nav-discord");
                            }
                        }
                        Act::Bumper => {
                            let cur = Room::NAV_TABS
                                .iter()
                                .position(|&r| r == before.room)
                                .unwrap_or(0);
                            if rt.state.chrome.window_focused
                                && !before.prompt
                                && !before.saving
                                && before.strokes == 0
                            {
                                may_dest = Some(DestKind::Room(
                                    Room::NAV_TABS[(cur + 1) % Room::NAV_TABS.len()],
                                ));
                            }
                            rt.update(|s, tx| {
                                s.apply_gamepad_action_if(
                                    crate::gamepad::GamepadAction::NextRoom,
                                    tx,
                                );
                            });
                            settle(&mut rt);
                        }
                        Act::CaptureBtnClick => {
                            if before.tour_beat.is_none()
                                && rt.presented("top-capture-btn").is_some()
                            {
                                if !before.prompt && !before.saving && before.strokes == 0 {
                                    may_dest = Some(DestKind::Captures);
                                } else if !before.prompt {
                                    expected_armed_dest = Some(DestKind::Captures);
                                }
                                visit_captures_from_bar(&mut rt);
                            }
                        }
                        Act::StartTour => {
                            if !before.prompt && !before.saving && before.strokes == 0 {
                                may_dest = Some(DestKind::TourStart);
                            } else if !before.prompt {
                                expected_armed_dest = Some(DestKind::TourStart);
                            }
                            rt.update(|st, _| st.start_tour());
                            settle(&mut rt);
                        }
                        Act::SpotifyAlbum => {
                            if !before.prompt && !before.saving && before.strokes == 0 {
                                may_dest = Some(DestKind::SpotifyAlbum(album_uri.into()));
                            } else if !before.prompt {
                                expected_armed_dest = Some(DestKind::SpotifyAlbum(album_uri.into()));
                            }
                            rt.update(move |st, _| st.music_handle_resolved_spotify_uri(album_uri));
                            settle(&mut rt);
                        }
                        Act::Arrive => {
                            let id = format!("tear-{step}");
                            let kind = if step % 2 == 0 { "snip" } else { "screenshot" };
                            let rel = r"Desktop\two.png";
                            let saved_at = format!("2026-12-09T12:{step:02}:00.0000000Z");
                            let ts_100ns = crate::captures::parse_iso_utc_100ns(&saved_at).unwrap();
                            let size = std::fs::metadata(dir.join("Desktop").join("two.png"))
                                .map(|m| m.len())
                                .unwrap_or(1);
                            let mut ev = saved_event(&format!("tear {step}"), &id, kind, Some(rel), false, size);
                            ev.saved_at = Some(saved_at.clone());
                            arrived_snip = kind == "snip";
                            arrived_focused = rt.state.chrome.window_focused;
                            let dto = CaptureItemDto {
                                id: id.clone(),
                                kind: "screenshot".into(),
                                name: format!("tear {step}"),
                                saved_at,
                                size_bytes: size,
                                rel_path: rel.into(),
                                ..Default::default()
                            };
                            library_items.insert(0, dto);
                            let list_items = library_items.clone();
                            rt.update(move |st, _| {
                                st.apply_capture_saved(ev);
                                st.captures_loaded(
                                    "all",
                                    Some(CaptureListReply {
                                        ok: true,
                                        present: true,
                                        latest: list_items.first().cloned(),
                                        total: list_items.len() as u32,
                                        screenshots: list_items.len() as u32,
                                        items: list_items,
                                        ..Default::default()
                                    }),
                                );
                            });
                            settle(&mut rt);
                            let auto_opened = arrived_snip
                                && !before.prompt
                                && !before.saving
                                && before.kind != Kind::Editor
                                && arrived_focused
                                && before.tour_beat.is_none();
                            if auto_opened {
                                may_capture = Some(id);
                            }
                            if rt.state.captures_page_visible()
                                && last_seen_100ns.is_none_or(|ls| ts_100ns > ls)
                            {
                                last_seen_100ns = Some(ts_100ns);
                            }
                        }
                        Act::RecycleCapture => {
                            if !library_items.is_empty() {
                                library_items.pop();
                                let list_items = library_items.clone();
                                rt.update(move |st, _| {
                                    st.captures_loaded(
                                        "all",
                                        Some(CaptureListReply {
                                            ok: true,
                                            present: true,
                                            latest: list_items.first().cloned(),
                                            total: list_items.len() as u32,
                                            screenshots: list_items.len() as u32,
                                            items: list_items,
                                            ..Default::default()
                                        }),
                                    );
                                });
                                settle(&mut rt);
                            }
                        }
                        Act::FocusOut => {
                            rt.update(|st, _| st.set_window_focused(false));
                            settle(&mut rt);
                        }
                        Act::FocusIn => {
                            rt.update(|st, _| st.set_window_focused(true));
                            settle(&mut rt);
                        }
                        Act::SaveAndOpen => {
                            if before.prompt && rt.presented("cap-editor-replace-save").is_some() {
                                save_owes = before.pending_dest.clone();
                                click_element(&mut rt, "cap-editor-replace-save");
                                if !before.saving {
                                    save_content = before_content.clone();
                                }
                            }
                        }
                        Act::DiscardAndOpen => {
                            if before.prompt
                                && rt.presented("cap-editor-replace-discard").is_some()
                            {
                                may_dest = before.pending_dest.clone();
                                click_element(&mut rt, "cap-editor-replace-discard");
                            }
                        }
                        Act::SaveThenTab => {
                            if before.tour_beat.is_none()
                                && before.exec.is_some()
                                && before.strokes > 0
                                && !before.saving
                                && !before.prompt
                            {
                                ctrl_key(&mut rt, "s");
                                save_content = before_content.clone();
                                if rt.presented("nav-music").is_some() {
                                    click_element(&mut rt, "nav-music");
                                }
                            }
                        }
                        Act::Done => {
                            if before.exec.is_some()
                                && before.strokes > 0
                                && !before.saving
                                && !before.prompt
                                && rt.presented("cap-editor-done").is_some()
                            {
                                click_element(&mut rt, "cap-editor-done");
                                save_owes = Some(DestKind::Close);
                                save_content = before_content.clone();
                            }
                        }
                        Act::DeepLink => {
                            if !before.prompt && !before.saving && before.strokes == 0 {
                                may_dest = Some(DestKind::Room(Room::Music));
                            }
                            rt.update(|st, _| {
                                st.apply_app_open(&json!({ "room": "music" }));
                            });
                            settle(&mut rt);
                        }
                        Act::PaletteRoom => {
                            if !before.prompt && !before.saving && before.strokes == 0 {
                                may_dest = Some(DestKind::Room(Room::Music));
                            }
                            rt.update(|st, tx| {
                                st.execute_palette_target(
                                    crate::state::PaletteTarget::Room(Room::Music),
                                    tx,
                                );
                            });
                            settle(&mut rt);
                        }
                        Act::OpenPalette => {
                            if !before.prompt {
                                rt.update(|st, tx| st.open_palette(tx));
                                settle(&mut rt);
                                assert!(
                                    before.kind == Kind::None || !rt.state.palette_open,
                                    "{name} at step {step} opened the palette behind a capture overlay"
                                );
                                rt.update(|st, _| st.close_palette());
                                settle(&mut rt);
                            }
                        }
                        Act::EscapeKey => {
                            if before.prompt {
                                save_owes = None;
                            }
                            if before.prompt || before.kind != Kind::None {
                                rt.key(rune::Key::Escape.into());
                                settle(&mut rt);
                            }
                        }
                    }

                    let after = seen(&rt);
                    if matches!(what, Act::SaveReply) && before.saving && !reply_matches {
                        assert_eq!(after.exec, before.exec, "stale save closed the editor at step {step}");
                        assert!(content(&rt) == before_content, "stale save changed edits at step {step}");
                    }
                    let had_strokes = before.exec.is_some() && before.strokes > 0;
                    let dropped_by_answer = (matches!(what, Act::DiscardAndOpen) && before.prompt)
                        || (matches!(what, Act::SaveReply) && reply_settled_an_answer);
                    if after.exec != before.exec {
                        save_owes = None;
                        save_content = None;
                    }

                    if (rt.state.captures_page_visible()
                        || (may_dest == Some(DestKind::Captures) && rt.state.chrome.window_focused))
                        && let Some(newest) = library_items
                            .iter()
                            .filter_map(|it| crate::captures::parse_iso_utc_100ns(&it.saved_at))
                            .max()
                        && last_seen_100ns.is_none_or(|ls| newest > ls)
                    {
                        last_seen_100ns = Some(newest);
                    }
                    let unseen_expected = library_items
                        .iter()
                        .filter(|it| {
                            crate::captures::parse_iso_utc_100ns(&it.saved_at)
                                .is_some_and(|t| last_seen_100ns.is_none_or(|ls| t > ls))
                        })
                        .count();
                    let requested_since = rt.state.captures_last_seen_100ns();
                    let host_count = library_items
                        .iter()
                        .filter(|it| {
                            crate::captures::parse_iso_utc_100ns(&it.saved_at)
                                .is_some_and(|t| requested_since.is_none_or(|s| t > s))
                        })
                        .count();
                    rt.update(|st, _| st.set_test_host_unseen_count(host_count));
                    settle(&mut rt);
                    let after = seen(&rt);

                    // Invariant 1: strokes never lost without an explicit Discard / matching SaveReply / Undo.
                    assert!(
                        !had_strokes || after.exec == before.exec || dropped_by_answer,
                        "{name} at step {step} lost {} strokes without an explicit Discard or accepted Save",
                        before.strokes
                    );
                    if before.exec.is_some()
                        && after.exec == before.exec
                        && after.strokes < before.strokes
                    {
                        assert!(
                            (matches!(what, Act::Undo) && before.strokes - after.strokes == 1)
                                || (matches!(what, Act::SaveReply) && reply_matches),
                            "{name} at step {step} cleared {} strokes without Undo or matching SaveReply",
                            before.strokes - after.strokes
                        );
                    }

                    // Invariant 2: no room change / compound nav while dirty without an answered prompt;
                    // one prompt at a time and never replaced while open.
                    if arrived_snip
                        && (before.kind == Kind::Editor
                            || !arrived_focused
                            || before.tour_beat.is_some())
                    {
                        assert_eq!(
                            after.capture, before.capture,
                            "{name} at step {step} opened a snip that had to remain unseen"
                        );
                    }
                    if matches!(what, Act::FocusIn) {
                        assert_eq!(
                            after.capture, before.capture,
                            "{name} at step {step} opened a capture on refocus"
                        );
                    }
                    assert!(
                        !after.prompt
                            || (after.exec.is_some() && (after.strokes > 0 || after.saving)),
                        "{name} at step {step} left a prompt with nothing to ask"
                    );
                    if after.prompt {
                        assert!(
                            after.pending_dest.is_some(),
                            "{name} at step {step} left a prompt with no destination"
                        );
                        if let Some(ref exp) = expected_armed_dest {
                            assert_eq!(
                                after.pending_dest.as_ref(),
                                Some(exp),
                                "{name} at step {step} dropped the compound destination when arming prompt"
                            );
                        }
                    } else if expected_armed_dest.is_some() {
                        panic!("{name} at step {step} ignored a guarded request without arming a prompt");
                    }
                    let answered_prompt = before.prompt
                        && matches!(
                            what,
                            Act::SaveStart
                                | Act::SaveAndOpen
                                | Act::DiscardAndOpen
                                | Act::EscapeKey
                                | Act::CancelPrompt
                        );
                    if before.prompt && after.prompt && !answered_prompt {
                        assert_eq!(
                            after.pending_dest, before.pending_dest,
                            "{name} at step {step} replaced the destination the prompt asks about"
                        );
                    }
                    if after.room != before.room {
                        let allowed_room = match may_dest {
                            Some(DestKind::Room(r)) => Some(r),
                            Some(DestKind::Captures | DestKind::TourStart) => Some(Room::Library),
                            Some(DestKind::SpotifyAlbum(_)) => Some(Room::Music),
                            _ => None,
                        };
                        assert_eq!(
                            allowed_room,
                            Some(after.room),
                            "{name} at step {step} changed room {:?} -> {:?} without an accepted prompt",
                            before.room,
                            after.room
                        );
                    }
                    if after.capture != before.capture {
                        match after.capture.as_deref() {
                            Some(id) => assert_eq!(
                                may_capture.as_deref(),
                                Some(id),
                                "{name} at step {step} opened {id} unexpectedly"
                            ),
                            None => assert!(
                                !had_strokes || dropped_by_answer || before.kind == Kind::Viewer,
                                "{name} at step {step} closed the editor over {} strokes",
                                before.strokes
                            ),
                        }
                    }

                    // Invariant 3: after accept (or clean request), the exact requested action runs.
                    if let Some(ref dest) = may_dest {
                        match dest {
                            DestKind::Room(r) => {
                                assert_eq!(after.room, *r, "{name} at step {step} missed room");
                                assert!(!after.captures_open, "{name} at step {step} left Captures open");
                                assert_eq!(after.kind, Kind::None, "{name} at step {step} kept overlay open");
                            }
                            DestKind::Captures => {
                                assert_eq!(after.room, Room::Library);
                                assert!(after.captures_open, "{name} at step {step} failed to open Captures");
                                assert_eq!(after.kind, Kind::None);
                            }
                            DestKind::TourStart => {
                                assert_eq!(after.room, Room::Library);
                                assert_eq!(after.tour_beat, Some(0), "{name} at step {step} failed to start Tour");
                                assert!(!after.captures_open);
                                assert_eq!(after.kind, Kind::None);
                            }
                            DestKind::SpotifyAlbum(uri) => {
                                assert_eq!(after.room, Room::Music);
                                assert_eq!(
                                    after.spotify_album.as_deref(),
                                    Some(uri.as_str()),
                                    "{name} at step {step} failed to open Spotify album"
                                );
                                assert_eq!(after.kind, Kind::None);
                            }
                            DestKind::Close => {
                                assert_eq!(after.kind, Kind::None, "{name} at step {step} failed to close editor");
                            }
                        }
                    } else {
                        if !before.captures_open {
                            assert!(
                                !after.captures_open,
                                "{name} at step {step} opened Captures without accept"
                            );
                        }
                        if before.tour_beat.is_none() {
                            assert!(
                                after.tour_beat.is_none(),
                                "{name} at step {step} started Tour without accept"
                            );
                        }
                        if before.spotify_album != after.spotify_album {
                            assert_eq!(
                                after.spotify_album, before.spotify_album,
                                "{name} at step {step} changed Spotify album without accept"
                            );
                        }
                    }

                    // Invariant 4: unseen count == number of capture-library entries created after captures_last_seen.
                    assert_eq!(
                        after.unseen_count, unseen_expected,
                        "{name} at step {step}: unseen count {} != expected {unseen_expected}",
                        after.unseen_count
                    );
                    assert!(
                        !after.badge_presented,
                        "{name} at step {step}: the camera must never render a badge"
                    );
                    assert_eq!(
                        rt.state.captures_last_seen_100ns(),
                        last_seen_100ns,
                        "{name} at step {step}: captures_last_seen diverged from oracle"
                    );
assert!(rt.presented("notice-stack").is_none());
                }
            }
        })
        .example((vec![19, 1, 4, 0, 3], 0))
        .example((vec![19, 16, 15, 3], 0))
        .example((vec![19, 16, 3], 0))
        .example((vec![18, 4, 3], 0))
        .example((vec![8, 13, 3], 0))
        .example((vec![9, 14], 0))
        .example((vec![10, 7, 13, 3], 0))
        .example((vec![10, 10, 26, 7, 13, 3], 0))
        .slow_case_ms(Some(10_000))
        .total_generation_timeout_ms(Some(1_200_000))
        .check();
        eprintln!("decision cases: {}", report.runs);
    }
}

#[cfg(windows)]
mod live_host_badge_tests {
    use super::*;
    use exo_rpc::{RpcClient, WirePreference};
    use serde_json::{Value, json};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
        PeekNamedPipe,
    };

    struct CatalogHost {
        items: Arc<Mutex<Vec<CaptureItemDto>>>,
        next_folder: Arc<Mutex<Option<String>>>,
        hold_list: Arc<AtomicBool>,
        held_lists: Arc<Mutex<Vec<String>>>,
        outbound_events: Arc<Mutex<Vec<String>>>,
        closed: Arc<AtomicBool>,
        calls: Arc<Mutex<Vec<(String, Value)>>>,
        client: Arc<RpcClient>,
        rt: Runtime<AppState>,
    }

    impl CatalogHost {
        fn start(
            dir: &std::path::Path,
            initial_items: Vec<CaptureItemDto>,
            last_seen: Option<&str>,
        ) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let name = format!(
                "exo-cap-host-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let wide: Vec<u16> = OsStr::new(&format!(r"\\.\pipe\{name}"))
                .encode_wide()
                .chain(Some(0))
                .collect();
            let handle = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    256 * 1024,
                    256 * 1024,
                    0,
                    null(),
                )
            };
            assert_ne!(handle, INVALID_HANDLE_VALUE);
            let outbound_events: Arc<Mutex<Vec<String>>> = Arc::default();
            let closed = Arc::new(AtomicBool::new(false));
            let items = Arc::new(Mutex::new(initial_items));
            let mut folder = dir.to_string_lossy().to_string();
            let next_folder: Arc<Mutex<Option<String>>> = Arc::default();
            let hold_list = Arc::new(AtomicBool::new(false));
            let held_lists: Arc<Mutex<Vec<String>>> = Arc::default();
            let calls: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();

            let next_folder_thread = Arc::clone(&next_folder);
            let hold_list_thread = Arc::clone(&hold_list);
            let held_lists_thread = Arc::clone(&held_lists);
            let outbound_thread = Arc::clone(&outbound_events);
            let closed_thread = Arc::clone(&closed);
            let items_thread = Arc::clone(&items);
            let calls_thread = Arc::clone(&calls);
            let address = handle as usize;
            std::thread::spawn(move || {
                let pipe = address as HANDLE;
                unsafe {
                    ConnectNamedPipe(pipe, null_mut());
                }
                let mut pending = Vec::new();
                let mut chunk = [0u8; 4096];
                while !closed_thread.load(Ordering::Acquire) {
                    let events: Vec<String> = {
                        let mut guard = outbound_thread.lock().unwrap();
                        std::mem::take(&mut *guard)
                    };
                    for ev_line in events {
                        let mut written = 0u32;
                        unsafe {
                            WriteFile(
                                pipe,
                                ev_line.as_ptr(),
                                ev_line.len() as u32,
                                &mut written,
                                null_mut(),
                            );
                        }
                    }
                    let mut avail = 0u32;
                    let peek_ok = unsafe {
                        PeekNamedPipe(pipe, null_mut(), 0, null_mut(), &mut avail, null_mut())
                    };
                    if peek_ok == 0 {
                        break;
                    }
                    if avail == 0 {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    let to_read = (avail as usize).min(chunk.len()) as u32;
                    let mut read = 0u32;
                    let ok = unsafe {
                        ReadFile(pipe, chunk.as_mut_ptr(), to_read, &mut read, null_mut())
                    };
                    if ok == 0 || read == 0 {
                        break;
                    }
                    pending.extend_from_slice(&chunk[..read as usize]);
                    while let Some(end) = pending.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = pending.drain(..=end).collect();
                        let Ok(req) = serde_json::from_slice::<Value>(&line) else {
                            continue;
                        };
                        let id = req["id"].as_str().unwrap_or("0").to_string();
                        let method = req["method"].as_str().unwrap_or_default().to_string();
                        let params = req["params"].clone();
                        calls_thread
                            .lock()
                            .unwrap()
                            .push((method.clone(), params.clone()));
                        let result = match method.as_str() {
                            "shell.pickFolder" => json!({
                                "ok": true, "path": *next_folder_thread.lock().unwrap(),
                            }),
                            "capture.status" | "capture.settings" => {
                                if let Some(chosen) = params["folder"].as_str() {
                                    folder = chosen.to_string();
                                }
                                json!({
                                "ok": true,
                                "present": true,
                                "folder": folder,
                                "state": { "present": true, "running": true },
                                    "settings": { "folder": folder, "replayMode": "games" }
                                })
                            }
                            "capture.list" => {
                                let offset =
                                    params.get("offset").and_then(|v| v.as_u64()).unwrap_or(0)
                                        as usize;
                                let limit =
                                    params.get("limit").and_then(|v| v.as_u64()).unwrap_or(60)
                                        as usize;
                                let guard = items_thread.lock().unwrap();
                                let page: Vec<Value> = guard
                                    .iter()
                                    .skip(offset)
                                    .take(limit)
                                    .map(|it| {
                                        json!({
                                            "id": it.id,
                                            "kind": it.kind,
                                            "game": it.game,
                                            "name": it.name,
                                            "durationMs": it.duration_ms,
                                            "savedAt": it.saved_at,
                                            "sizeBytes": it.size_bytes,
                                            "thumb": it.thumb,
                                            "relPath": it.rel_path,
                                        })
                                    })
                                    .collect();
                                let latest = guard.first().map(|it| {
                                    json!({
                                        "id": it.id,
                                        "kind": it.kind,
                                        "game": it.game,
                                        "name": it.name,
                                        "durationMs": it.duration_ms,
                                        "savedAt": it.saved_at,
                                        "sizeBytes": it.size_bytes,
                                        "thumb": it.thumb,
                                        "relPath": it.rel_path,
                                    })
                                });
                                json!({
                                    "ok": true,
                                    "present": true,
                                    "folder": folder,
                                    "items": page,
                                    "latest": latest,
                                    "total": guard.len(),
                                    "clips": 0,
                                    "screenshots": guard.len(),
                                    "totalBytes": 1024,
                                    "offset": offset,
                                    "thumbsDir": "",
                                    "thumbsPending": 0,
                                    "thumbsPaused": false
                                })
                            }
                            "capture.unseenCount" => {
                                let since_100ns = params
                                    .get("since")
                                    .and_then(|v| v.as_str())
                                    .and_then(crate::captures::parse_iso_utc_100ns);
                                let guard = items_thread.lock().unwrap();
                                let count = guard
                                    .iter()
                                    .filter(|it| {
                                        crate::captures::parse_iso_utc_100ns(&it.saved_at)
                                            .is_some_and(|t| since_100ns.is_none_or(|s| t > s))
                                    })
                                    .count();
                                json!({ "ok": true, "count": count })
                            }
                            _ => json!({ "ok": true }),
                        };
                        let reply = format!(
                            "{}\n",
                            json!({ "version": 1, "id": id, "ok": true, "result": result })
                        );
                        if matches!(method.as_str(), "capture.list" | "capture.status")
                            && hold_list_thread.load(Ordering::Acquire)
                        {
                            held_lists_thread.lock().unwrap().push(reply);
                            continue;
                        }
                        let mut written = 0u32;
                        unsafe {
                            WriteFile(
                                pipe,
                                reply.as_ptr(),
                                reply.len() as u32,
                                &mut written,
                                null_mut(),
                            );
                        }
                    }
                }
                unsafe {
                    CloseHandle(pipe);
                }
            });

            let mut init_state = state_with_capture_folder(dir);
            init_state.status = crate::state::HostStatus::Connected;
            init_state.room = Room::Library;
            init_state.chrome.window_focused = true;
            if let Some(ts) = last_seen {
                init_state.set_captures_last_seen(ts);
            }
            let app = rune::App::new(rune::AppSpec::new(
                "Exo capture host test",
                (1280.0, 720.0),
                AppState::default,
                shell::view,
            ));
            let handle = app.handle();
            let ev_handle = handle.clone();
            let client = RpcClient::connect_with_preference(
                &name,
                Duration::from_secs(3),
                WirePreference::Json,
                move |ev| {
                    ev_handle.update_if(move |s, tx| s.apply_host_event_with_tx(ev, Some(tx)));
                },
            )
            .expect("connect to capture test host");
            let mut rt = app.headless_runtime((1280.0, 720.0), rune::Env::new(true, 1.0));
            rt.set_system_reduced_motion(true);
            rt.update(|s, _| {
                *s = init_state;
                s.rpc = Some(Arc::clone(&client));
                s.handle = Some(handle);
                s.load_shell_chrome_state();
            });
            settle(&mut rt);
            Self {
                items,
                next_folder,
                hold_list,
                held_lists,
                outbound_events,
                closed,
                calls,
                client,
                rt,
            }
        }

        fn emit_event(&self, event: &str, data: Value) {
            let line = format!("{}\n", json!({ "event": event, "data": data }));
            self.outbound_events.lock().unwrap().push(line);
        }

        fn pump_until(&mut self, check: impl Fn(&AppState) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                self.rt.frame(1.0 / 60.0);
                self.rt.settle_all();
                if check(&self.rt.state) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("timed out waiting for host state condition");
        }
    }

    impl Drop for CatalogHost {
        fn drop(&mut self) {
            self.closed.store(true, Ordering::Release);
            self.client.close();
        }
    }

    #[test]
    fn unseen_count_uses_host_count_past_page_limit_and_survives_lock_unlock() {
        let dir = temp_capture_dir("host-61-unseen");
        let shot = dir.join("Desktop").join("shot.png");
        let sz = write_solid_png(&shot, 160, 90, [40, 120, 200, 255]).len() as u64;
        let watermark = "2026-12-09T11:00:00.0000000Z";
        let mut items = Vec::new();
        for i in (1..=61).rev() {
            items.push(CaptureItemDto {
                id: format!("unseen-{i:02}"),
                kind: "screenshot".into(),
                name: format!("shot-{i:02}"),
                saved_at: format!("2026-12-09T12:{:02}:{:02}.0000000Z", i / 60, i % 60),
                size_bytes: sz,
                rel_path: r"Desktop\shot.png".into(),
                ..Default::default()
            });
        }
        items.push(CaptureItemDto {
            id: "older-00".into(),
            kind: "screenshot".into(),
            name: "older".into(),
            saved_at: "2026-12-09T10:00:00.0000000Z".into(),
            size_bytes: sz,
            rel_path: r"Desktop\shot.png".into(),
            ..Default::default()
        });

        let mut host = CatalogHost::start(&dir, items, Some(watermark));
        host.pump_until(|s| s.media.captures_ui.list.is_some() && s.unseen_capture_count() == 61);
        settle(&mut host.rt);

        assert!(!host.rt.state.media.captures_ui.open);
        assert_eq!(
            host.rt
                .state
                .media
                .captures_ui
                .list
                .as_ref()
                .unwrap()
                .items
                .len(),
            60,
            "UI page cache is capped at 60 rows"
        );
        assert_eq!(host.rt.state.unseen_capture_count(), 61);
        assert!(host.rt.presented("top-capture-badge").is_none());
        assert!(!rendered_words(&host.rt).iter().any(|w| w == "61"));
        assert!(host.rt.a11y_json().contains("Open capture menu"));

        drop(host);
        let two_items = vec![
            CaptureItemDto {
                id: "lock-b".into(),
                kind: "screenshot".into(),
                name: "lock-b".into(),
                saved_at: "2026-12-09T12:02:00.0000000Z".into(),
                size_bytes: sz,
                rel_path: r"Desktop\shot.png".into(),
                ..Default::default()
            },
            CaptureItemDto {
                id: "lock-a".into(),
                kind: "screenshot".into(),
                name: "lock-a".into(),
                saved_at: "2026-12-09T12:01:00.0000000Z".into(),
                size_bytes: sz,
                rel_path: r"Desktop\shot.png".into(),
                ..Default::default()
            },
        ];
        let mut host2 = CatalogHost::start(&dir, two_items, Some(watermark));
        host2.pump_until(|s| s.media.captures_ui.list.is_some() && s.unseen_capture_count() == 2);
        settle(&mut host2.rt);

        let unseen_calls_before_unlock = host2
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == exo_rpc::METHOD_CAPTURE_UNSEEN_COUNT)
            .count();

        host2
            .rt
            .update(|s, tx| s.on_power(rune::PowerEvent::ScreenLocked, tx));
        settle(&mut host2.rt);
        assert!(host2.rt.state.media.captures_ui.list.is_none());
        assert_eq!(host2.rt.state.unseen_capture_count(), 2);

        host2
            .rt
            .update(|s, tx| s.on_power(rune::PowerEvent::ScreenUnlocked, tx));
        let calls_ref = Arc::clone(&host2.calls);
        host2.pump_until(|_| {
            calls_ref
                .lock()
                .unwrap()
                .iter()
                .filter(|(m, _)| m == exo_rpc::METHOD_CAPTURE_UNSEEN_COUNT)
                .count()
                > unseen_calls_before_unlock
        });
        settle(&mut host2.rt);
        assert_eq!(host2.rt.state.unseen_capture_count(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retention_recycle_updates_closed_library_count_without_saved_event_and_visit_highlights_only_survivor()
     {
        let dir = temp_capture_dir("host-retention");
        let path_a = dir.join("Desktop").join("a.png");
        let path_b = dir.join("Desktop").join("b.png");
        let sz_a = write_solid_png(&path_a, 160, 90, [40, 120, 200, 255]).len() as u64;
        let sz_b = write_solid_png(&path_b, 160, 90, [200, 120, 40, 255]).len() as u64;
        let watermark = "2026-12-09T11:00:00.0000000Z";
        let item_a = CaptureItemDto {
            id: "ret-a".into(),
            kind: "screenshot".into(),
            name: "a".into(),
            saved_at: "2026-12-09T12:00:00.0000000Z".into(),
            size_bytes: sz_a,
            rel_path: r"Desktop\a.png".into(),
            ..Default::default()
        };
        let item_b = CaptureItemDto {
            id: "ret-b".into(),
            kind: "screenshot".into(),
            name: "b".into(),
            saved_at: "2026-12-09T12:01:00.0000000Z".into(),
            size_bytes: sz_b,
            rel_path: r"Desktop\b.png".into(),
            ..Default::default()
        };

        let mut host =
            CatalogHost::start(&dir, vec![item_b.clone(), item_a.clone()], Some(watermark));
        host.pump_until(|s| s.media.captures_ui.list.is_some() && s.unseen_capture_count() == 2);
        settle(&mut host.rt);
        assert_eq!(host.rt.state.unseen_capture_count(), 2);

        let _ = std::fs::remove_file(&path_a);
        *host.items.lock().unwrap() = vec![item_b.clone()];
        host.hold_list.store(true, Ordering::Release);
        let held = Arc::clone(&host.held_lists);
        host.emit_event("capture.libraryChanged", json!({ "reason": "retention" }));

        host.pump_until(|s| s.unseen_capture_count() == 1);
        settle(&mut host.rt);
        assert!(!host.rt.state.media.captures_ui.open);
        assert_eq!(host.rt.state.unseen_capture_count(), 1);

        visit_captures_from_bar(&mut host.rt);
        assert!(host.rt.presented("cap-tile-new-ret-a").is_none());
        host.pump_until(|_| held.lock().unwrap().len() >= 2);
        host.hold_list.store(false, Ordering::Release);
        host.outbound_events
            .lock()
            .unwrap()
            .extend(std::mem::take(&mut *held.lock().unwrap()));
        host.pump_until(|s| {
            s.media.captures_ui.open
                && s.unseen_capture_count() == 0
                && s.media
                    .captures_ui
                    .list
                    .as_ref()
                    .is_some_and(|l| l.items.len() == 1 && l.items[0].id == "ret-b")
        });
        settle(&mut host.rt);
        assert!(host.rt.presented("cap-tile-new-ret-b").is_some());
        assert!(host.rt.presented("cap-tile-new-ret-a").is_none());
        assert_eq!(host.rt.state.unseen_capture_count(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_change_in_settings_invalidates_old_catalog_and_opens_new_root_snip() {
        let dir_a = temp_capture_dir("folder-a");
        let dir_b = temp_capture_dir("folder-b");
        let shot_a = dir_a.join("Desktop").join("same.png");
        let shot_b = dir_b.join("Desktop").join("same.png");
        write_solid_png(&shot_a, 120, 80, [20, 60, 220, 255]);
        let b_bytes = write_solid_png(&shot_b, 240, 160, [220, 40, 30, 255]);
        let folder_b = dir_b.to_string_lossy().to_string();

        let mut host = CatalogHost::start(
            &dir_a,
            vec![CaptureItemDto {
                id: "old-a".into(),
                kind: "screenshot".into(),
                name: "same".into(),
                saved_at: "2026-12-09T12:00:00.0000000Z".into(),
                rel_path: r"Desktop\same.png".into(),
                ..Default::default()
            }],
            None,
        );
        host.pump_until(|s| s.media.captures_ui.list.is_some());
        host.hold_list.store(true, Ordering::Release);
        let held = Arc::clone(&host.held_lists);
        host.rt.update(|s, _| {
            s.captures_load();
            s.load_capture_status();
        });
        host.pump_until(|_| held.lock().unwrap().len() >= 2);

        host.next_folder.lock().unwrap().replace(folder_b.clone());
        click_element(&mut host.rt, "nav-settings");
        click_element(&mut host.rt, "set-sec-ingame");
        assert!(host.rt.accessibility_action(
            "cap-set-folder-change",
            rune::rune_a11y::Action::Click,
            None
        ));
        host.pump_until(|s| {
            crate::captures_viewer::current_capture_status_folder(s) == Some(folder_b.as_str())
        });
        assert!(host.rt.state.media.captures_ui.list.is_none());
        assert_eq!(
            host.rt.state.media.captures_ui.catalog_folder.as_deref(),
            Some(folder_b.as_str())
        );
        click_element(&mut host.rt, "settings-back");

        // The stale A replies arrive, but none of the held B replies has arrived yet.
        let late_a: Vec<_> = host.held_lists.lock().unwrap().drain(..2).collect();
        host.outbound_events.lock().unwrap().extend(late_a);
        host.emit_event(
            "capture.saved",
            json!({
                "name": "same", "id": "new-b", "kind": "snip", "game": "",
                "relPath": r"Desktop\same.png", "inGame": false,
                "savedAt": "2026-12-09T12:05:00Z", "sizeBytes": b_bytes.len(),
            }),
        );
        host.pump_until(|s| s.snip_editor_open());
        settle_capture_decode(&mut host.rt);
        assert!(
            host.rt.state.media.captures_ui.list.is_none(),
            "stale A replies must be rejected"
        );
        assert!(host.rt.presented("cap-editor-canvas").is_some());

        match host.rt.state.media.captures_ui.overlay {
            Some(crate::captures_viewer::CaptureOverlay::Editor(ref ed)) => {
                assert!(
                    ed.decode_error.is_none(),
                    "decode error: {:?}",
                    ed.decode_error
                );
                assert_eq!(
                    ed.image.size,
                    [240, 160],
                    "must decode B's 240x160 image, not A's 120x80"
                );
                assert_eq!(ed.image.path.as_deref(), Some(shot_b.as_path()));
                let (pw, ph, px) = ed.image.pixels.to_rgba8();
                assert_eq!((pw, ph), (240, 160));
                assert_eq!(&px[0..4], &[220, 40, 30, 255], "must decode B's red pixels");
                assert_eq!(
                    ed.original_source_path.as_deref(),
                    Some(shot_b.as_path()),
                    "must retain B's source path"
                );
                assert_eq!(ed.path.as_deref(), Some(shot_b.as_path()));
            }
            _ => panic!("expected snip editor to open for B's capture"),
        }

        let _ = std::fs::remove_dir_all(&dir_a);

        drop(host);
        let _ = std::fs::remove_dir_all(dir_a);
        let _ = std::fs::remove_dir_all(dir_b);
    }

    #[test]
    fn held_list_then_focused_snip_and_hidden_page_under_dirty_editor_keep_unseen() {
        let dir = temp_capture_dir("blocker3-watermark");
        let t0 = "2026-12-09T11:00:00.0000000Z";
        let t1 = "2026-12-09T12:00:00.0000000Z";
        let t2 = "2026-12-09T12:05:00.0000000Z";
        let t3 = "2026-12-09T12:10:00.0000000Z";
        let capture = |id: &str, saved_at: &str| {
            let rel_path = format!("Desktop\\{id}.png");
            let size_bytes =
                write_solid_png(&dir.join(&rel_path), 180, 120, [30, 140, 90, 255]).len() as u64;
            CaptureItemDto {
                id: id.into(),
                kind: "screenshot".into(),
                name: id.into(),
                saved_at: saved_at.into(),
                size_bytes,
                rel_path,
                ..Default::default()
            }
        };
        let a = capture("id-a", t1);
        let b = capture("id-b", t2);
        let screenshot = capture("id-s", t3);
        let mut host = CatalogHost::start(&dir, vec![], Some(t0));
        host.pump_until(|s| s.media.captures_ui.list.is_some());
        host.hold_list.store(true, Ordering::Release);
        let emit_save = |host: &CatalogHost, item: &CaptureItemDto, kind: &str, in_game| {
            host.items.lock().unwrap().insert(0, item.clone());
            host.emit_event(
                "capture.saved",
                json!({
                    "name": item.name, "id": item.id, "kind": kind, "game": "",
                    "relPath": item.rel_path, "inGame": in_game,
                    "savedAt": item.saved_at, "sizeBytes": item.size_bytes,
                }),
            );
            host.emit_event("capture.libraryChanged", json!({ "reason": "saved" }));
        };

        emit_save(&host, &a, "screenshot", true);
        let held = Arc::clone(&host.held_lists);
        host.pump_until(|_| !held.lock().unwrap().is_empty());
        emit_save(&host, &b, "snip", false);
        host.pump_until(|s| s.snip_editor_open());
        settle_capture_decode(&mut host.rt);
        assert!(host.rt.presented("cap-editor-canvas").is_some());
        assert_eq!(
            host.rt.state.captures_last_seen_100ns(),
            crate::captures::parse_iso_utc_100ns(t0)
        );
        host.pump_until(|s| s.unseen_capture_count() == 2 && held.lock().unwrap().len() >= 2);

        let replies = std::mem::take(&mut *host.held_lists.lock().unwrap());
        host.hold_list.store(false, Ordering::Release);
        host.outbound_events.lock().unwrap().extend(replies);
        host.pump_until(|s| {
            s.media
                .captures_ui
                .list
                .as_ref()
                .is_some_and(|l| l.items.len() == 2)
        });
        host.rt.key(rune::Key::Escape.into());
        settle(&mut host.rt);
        assert!(!host.rt.state.capture_overlay_open());
        assert_eq!(host.rt.state.unseen_capture_count(), 2);
        visit_captures_from_bar(&mut host.rt);
        host.pump_until(|s| s.unseen_capture_count() == 0);
        assert!(host.rt.presented("cap-tile-new-id-a").is_some());
        assert!(host.rt.presented("cap-tile-new-id-b").is_some());

        dirty_snip_editor(&mut host.rt, &dir);
        assert!(host.rt.state.media.captures_ui.open);
        assert!(host.rt.state.snip_editor_dirty_or_saving());
        emit_save(&host, &screenshot, "screenshot", false);
        host.pump_until(|s| {
            s.unseen_capture_count() == 1
                && s.media
                    .captures_ui
                    .list
                    .as_ref()
                    .is_some_and(|l| l.items.len() == 3)
        });
        assert_eq!(
            host.rt.state.captures_last_seen_100ns(),
            crate::captures::parse_iso_utc_100ns(t2)
        );

        click_element(&mut host.rt, "nav-library");
        assert!(host.rt.presented("cap-editor-replace-prompt").is_some());
        click_element(&mut host.rt, "cap-editor-replace-discard");
        assert!(!host.rt.state.media.captures_ui.open);
        assert_eq!(host.rt.state.room, Room::Library);
        visit_captures_from_bar(&mut host.rt);
        assert!(host.rt.presented("cap-tile-new-id-s").is_some());

        drop(host);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(windows)]
#[test]
fn opening_a_conversation_waits_for_save_or_discard_and_cancel_keeps_it_unread() {
    use serde_json::json;
    for answer in ["cancel", "discard", "save"] {
        let dir = temp_capture_dir(&format!("guarded-message-{answer}"));
        let host = crate::host_recorder::RecordingHost::start();
        let mut s = state_with_capture_folder(&dir);
        host.attach(&mut s);
        s.status = crate::state::HostStatus::Standalone;
        s.room = Room::Library;
        let mut rt = runtime(s, (1920, 1080));
        dirty_snip_editor(&mut rt, &dir);
        let channels = || {
            host.sent()
                .into_iter()
                .filter(|(m, _)| m == "discord.host.channel")
                .map(|(_, p)| p)
                .collect::<Vec<_>>()
        };
        rt.update(|s, _| {
            assert!(s.today_discord_note(&json!({
            "id":"guarded","channelId":"1234567890123456789","title":"Mika","body":"Ready?","at":5
        })))
        });
        settle(&mut rt);
        click_element(&mut rt, "today-banner-open");
        click_element(&mut rt, "message-row-discord-guarded");
        assert!(rt.presented("cap-editor-replace-prompt").is_some());
        assert!(rt.presented("message-card").is_none());
        assert!(matches!(
            rt.state.media.captures_ui.prompt_nav(),
            Some(crate::captures_viewer::PendingNav::DiscordMessage {id,channel})
                if id=="discord-guarded" && channel=="1234567890123456789"
        ));
        assert!(rt.state.today.notes[0].unread && channels().is_empty());
        assert_eq!(rt.state.room, Room::Library);
        click_element(&mut rt, &format!("cap-editor-replace-{answer}"));
        if answer == "save" {
            assert!(rt.state.today.notes[0].unread && channels().is_empty());
            finish_save_work(&mut rt);
        }
        settle(&mut rt);
        assert!(
            rt.presented("cap-editor-replace-prompt").is_none(),
            "{answer}"
        );
        if answer == "cancel" {
            assert!(rt.presented(crate::today::BELL_KEY).is_some());
            assert!(rt.state.today.notes[0].unread && channels().is_empty());
            assert!(rt.state.snip_editor_dirty_or_saving());
            assert_eq!(rt.state.room, Room::Library);
        } else {
            assert_eq!(rt.state.room, Room::Discord, "{answer}");
            assert!(!rt.state.today.notes[0].unread);
            assert_eq!(channels(), [json!({"channelId":"1234567890123456789"})]);
        }
        settle(&mut rt);
        assert!(channels().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
