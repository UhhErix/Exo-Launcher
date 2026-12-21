use super::groups::LEDGER;
use super::model::GroupKind;
use super::*;
use crate::image_cache::{CacheRoom, bucket_dim};
use exo_kit::proof::{Proof, TextContrast, settle};
use exo_rpc::remote_art::canonical_cache_key;
use local_proofs::render_round6_real_library_proofs_inner;
use proofs::{render_v3_library_proofs_inner, render_v6_library_proofs_inner};
use rune::Runtime;

fn put(s: &AppState, url: &str, dims: &[f32], img: &rune::Image) {
    for &req in dims {
        let dim = bucket_dim(req);
        s.images.borrow_mut().insert(
            format!("rem:{}@{dim:.0}", canonical_cache_key(url)),
            Some(img.clone()),
            CacheRoom::Library,
            dim,
            1.0,
        );
    }
}

fn art_library(shade: u8, wide: (u32, u32)) -> AppState {
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let mut s = AppState::with_demo_games();
    s.sync_budget_for_scale(1.0);
    s.hold_proof_image_budget();
    let solid = |w: u32, h: u32| {
        let img = cache.rgba(w, h, [shade, shade, shade, 255].repeat((w * h) as usize));
        let _ = img.wait();
        img
    };
    let (hero, cover) = (solid(wide.0, wide.1), solid(60, 90));
    for i in 0..s.games.len() {
        let hero_url = format!("https://shared.fastly.steamstatic.com/proof_hero_{i}.jpg");
        let cover_url = format!("https://shared.fastly.steamstatic.com/proof_cover_{i}.jpg");
        put(&s, &hero_url, &[2048.0, 3840.0], &hero);
        put(&s, &cover_url, &[480.0, 1280.0], &cover);
        s.games[i].hero_url = Some(hero_url);
        s.games[i].cover_url = Some(cover_url);
    }
    s.image_cache = Some(cache);
    s
}

pub(super) fn runtime(mut s: AppState, size: (f32, f32)) -> Runtime<AppState> {
    s.chrome.top_bar_width = size.0;
    s.chrome.window_height = size.1;
    let mut rt = Proof::runtime(s, crate::shell::view, size, 1.0);
    settle(&mut rt);
    settle(&mut rt);
    rt
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key}")).0
}

/// Wait on the page's own image requests and drive its redraw until the
/// node is presented. Bounded from before the first geometry read, and it
/// says whether the request is pending, failed, never made, or ready but
/// not redrawn, instead of racing a sleep against a slow decode.
fn present_after_decode(rt: &mut Runtime<AppState>, key: &str) -> [f32; 4] {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        rt.state.images.borrow_mut().wait_pending();
        rt.invalidate();
        // One frame forward from wherever the caller left the clock, never
        // a whole second: a poll must not age animations by more than the
        // frame it renders.
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        if let Some((bounds, _)) = rt.presented(key) {
            return bounds;
        }
        let (pending, failed, cached) = {
            let images = rt.state.images.borrow_mut();
            (images.pending_len(), images.failed_len(), images.len())
        };
        let why = if pending > 0 {
            "the image is still decoding"
        } else if failed > 0 {
            "the decode failed"
        } else if cached == 0 {
            "the page never requested the image"
        } else {
            "the page did not redraw the ready image"
        };
        assert!(
            std::time::Instant::now() < deadline,
            "{key} was never presented: {why} (pending={pending} failed={failed} cached={cached})"
        );
        std::thread::yield_now();
    }
}

/// The drawn bounds of `measured` and the size of the hero's decode at the bucket those
/// bounds need. A first decode can land for an earlier layout's size before the page asks
/// for the drawn size's bucket, so this waits for that bucket rather than the first image
/// shown. It never requests anything itself: a bucket the page never asked for still fails.
fn hero_decode_at_drawn_bucket(
    rt: &mut Runtime<AppState>,
    id: &str,
    measured: &str,
) -> ([f32; 4], [u32; 2]) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        present_after_decode(rt, "gp2-hero-art-media");
        let art = rect(rt, measured);
        let drawn = art[2].max(crate::typecast::hero_width(&rt.state));
        let bucket = AppState::hero_physical_dim(drawn, rt.env().scale) as u32;
        let key = format!("hero:{id}#0@{bucket}");
        let decoded = rt
            .state
            .images
            .borrow_mut()
            .get(&key, rt.state.image_cache.as_ref())
            .flatten()
            .filter(|im| im.is_ready() && im.error().is_none())
            .and_then(|im| im.size());
        if let Some(size) = decoded {
            return (art, size);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the hero must be decoded at the bucket the pane drew ({key})"
        );
        rt.state.images.borrow_mut().wait_pending();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        std::thread::yield_now();
    }
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

struct LibraryFilterForTest;
impl LibraryFilterForTest {
    fn installed() -> crate::library_state::LibraryFilter {
        crate::library_state::LibraryFilter::Installed
    }
}

fn grid_status_fixture() -> AppState {
    let mut s = AppState::with_demo_games();
    s.games.truncate(5);
    for (i, g) in s.games.iter_mut().enumerate() {
        g.id = format!("steam:{i}");
        g.installed = i == 0;
        g.can_install = true;
        g.update_available = false;
        g.playtime_minutes = 100;
    }
    s.apply_host_event(exo_rpc::HostEvent::GameRunState(
        exo_rpc::GameRunStateEvent {
            id: "steam:0".into(),
            is_running: true,
            can_stop: true,
        },
    ));
    s.apply_host_event(exo_rpc::HostEvent::InstallProgress(InstallProgress {
        game_id: Some("steam:1".into()),
        is_active: true,
        phase: "downloading".into(),
        bytes_to_download: 100,
        bytes_downloaded: 42,
        ..Default::default()
    }));
    s.apply_host_event(exo_rpc::HostEvent::InstallQueue(
        exo_rpc::InstallQueueEvent {
            queued_game_ids: vec!["steam:2".into()],
            paused_downloads: vec![exo_rpc::events::PausedDownloadItem {
                game_id: "steam:3".into(),
                can_resume: true,
                ..Default::default()
            }],
            ..Default::default()
        },
    ));
    s
}

const PROOF_GAMES: [(&str, Option<&str>); 12] = [
    ("Cyberpunk 2077", Some("1091500")),
    ("Counter-Strike 2", Some("730")),
    ("Elden Ring", Some("1245620")),
    ("Valorant", None),
    ("Ghost of Tsushima", Some("2215430")),
    ("Sekiro: Shadows Die Twice", Some("814380")),
    ("Apex Legends", Some("1172470")),
    ("The Witcher 3: Wild Hunt", Some("292030")),
    ("Red Dead Redemption 2", Some("1174180")),
    ("God of War", Some("1593500")),
    ("Black Myth: Wukong", Some("2358720")),
    ("Rocket League", Some("252950")),
];

pub(crate) fn proof_state() -> AppState {
    let covers = std::env::var_os("LOCALAPPDATA").map(|l| {
        std::path::PathBuf::from(l)
            .join("ExoLauncher")
            .join("covers")
    });
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let mut s = AppState::with_demo_games();
    s.sync_budget_for_scale(1.0);
    s.hold_proof_image_budget();
    let load = |name: String, dim: f32| -> Option<rune::Image> {
        let bytes = std::fs::read(covers.as_deref()?.join(name)).ok()?;
        let img = cache.load_scaled(bytes, dim, 1.0);
        img.wait().ok()?;
        Some(img)
    };
    let synthetic = |w: u32, h: u32, seed: usize| -> rune::Image {
        let hue = [[34u8, 48, 86], [76, 36, 28], [24, 68, 64], [54, 28, 72]][seed % 4];
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let k = 1.2 - y as f32 / h as f32;
            for _ in 0..w {
                rgba.extend(hue.map(|c| (f32::from(c) * k) as u8));
                rgba.push(255);
            }
        }
        let img = cache.rgba(w, h, rgba);
        let _ = img.wait();
        img
    };
    for i in 0..s.games.len() {
        let Some(&(title, app)) = PROOF_GAMES.get(i) else {
            continue;
        };
        s.games[i].title = title.into();
        let (cover_url, hero_url, cover_file, hero_file) = match app {
            Some(id) => (
                format!(
                    "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900_2x.jpg"
                ),
                format!(
                    "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/library_hero.jpg"
                ),
                format!("{id}_2x.jpg"),
                format!("hero_steam_{id}.jpg"),
            ),
            None => (
                format!("https://shared.fastly.steamstatic.com/proof_cover_{i}.jpg"),
                format!("https://shared.fastly.steamstatic.com/proof_hero_{i}.jpg"),
                "riot_valorant_17b82b318fd17cfc.jpg".to_string(),
                "hero_riot_valorant.jpg".to_string(),
            ),
        };
        let loaded_cover = load(cover_file, 480.0);
        let loaded_hero = load(hero_file, 3840.0);
        let cover = loaded_cover
            .clone()
            .unwrap_or_else(|| synthetic(300, 450, i));
        // Every size a row, tile or page asks for, from list thumbnails up.
        put(
            &s,
            &cover_url,
            &[64.0, 128.0, 192.0, 256.0, 384.0, 480.0, 720.0, 1280.0],
            &cover,
        );
        s.games[i].cover_url = Some(cover_url);
        if let Some(hero) = loaded_hero {
            put(&s, &hero_url, &[2048.0, 2560.0, 3840.0], &hero);
            s.games[i].hero_url = Some(hero_url);
        } else if loaded_cover.is_some() {
            for dim in [2048.0_f32, 2560.0, 3840.0] {
                s.images.borrow_mut().insert(
                    format!("rem:{}@{dim:.0}", canonical_cache_key(&hero_url)),
                    None,
                    CacheRoom::Library,
                    dim,
                    1.0,
                );
            }
            s.games[i].hero_url = None;
        } else {
            let hero = synthetic(1920, 620, i);
            put(&s, &hero_url, &[2048.0, 2560.0, 3840.0], &hero);
            s.games[i].hero_url = Some(hero_url);
        }
    }
    for (i, when) in [
        (2, "2026-12-07T09:00:00Z"),
        (0, "2026-12-06T20:00:00Z"),
        (5, "2026-12-04T20:00:00Z"),
        (9, "2026-12-01T20:00:00Z"),
        (7, "2026-11-28T20:00:00Z"),
        (4, "2026-11-20T20:00:00Z"),
    ] {
        if let Some(g) = s.games.get_mut(i) {
            g.last_played_utc = Some(when.into());
            g.installed = true;
        }
    }
    s.recent_ids = [2usize, 0, 5, 9, 7, 4]
        .iter()
        .filter_map(|&i| s.games.get(i).map(|g| g.id.clone()))
        .collect();
    s.selected_game_id = s.games.get(2).map(|g| g.id.clone());
    s.image_cache = Some(cache);
    s.bump_library_revision();
    s
}

#[test]
#[ignore = "writes the CI Library and game-page PNGs to EXO_PROOF_DIR"]
fn render_v3_library_proofs() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(render_v3_library_proofs_inner)
        .expect("spawn")
        .join()
        .expect("render");
}

#[test]
#[ignore = "writes v6 library proof PNGs to EXO_PROOF_DIR"]
fn render_v6_library_proofs() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(render_v6_library_proofs_inner)
        .expect("spawn")
        .join()
        .expect("render");
}

#[test]
#[ignore = "writes round6 real-library proof PNGs when EXO_PROOF_REAL_DATA points at the owner data folder"]
fn render_round6_real_library_proofs() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(render_round6_real_library_proofs_inner)
        .expect("spawn")
        .join()
        .expect("render");
}

mod art;
mod grid;
mod grouping;
mod local_proofs;
mod proofs;
mod refresh;
