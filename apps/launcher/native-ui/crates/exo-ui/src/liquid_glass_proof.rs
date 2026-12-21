//! Liquid Glass as the window draws it: shared proof scenes, the headless GPU shot, and the
//! structural glass checks. Pixel material checks and the r4 proof sheets live in
//! glass_r4_proof.rs.

use crate::AppState;
use crate::image_cache::CacheRoom;
#[allow(unused_imports)]
use exo_kit::PixelsExt;
use exo_kit::glass;
use rune::tooling::{HeadlessStepperConfig, RgbaFrame};
use rune::{App, AppSpec};
use std::sync::OnceLock;

/// Puts the frosted material back on this thread when a proof ends, even on a failed assert.
pub(crate) struct Frost;

impl Drop for Frost {
    fn drop(&mut self) {
        exo_kit::glass::follow_system(false);
        exo_kit::glass::uninstall();
        exo_kit::glass::set_adaptive_override(None);
        exo_kit::set_motion_reduced(false);
    }
}

pub(crate) const GLASS_SCENES: [&str; 15] = [
    "music-home-scrolled",
    "music-dock-dark",
    "music-dock-white",
    "all-games-scrolled",
    "all-games-select",
    "home",
    "typecast",
    "typecast-bright",
    "game-page",
    "all-games",
    "music-home",
    "music-album",
    "music-library",
    "music-now-playing",
    "settings",
];

pub(crate) fn force_synthetic(on: bool) {
    SYNTHETIC.with(|flag| flag.set(on));
}

thread_local! {
    static SYNTHETIC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
static COVER_PATHS: OnceLock<Vec<std::path::PathBuf>> = OnceLock::new();
static COVER_IMAGES: OnceLock<std::sync::Mutex<(usize, Vec<image::RgbaImage>)>> = OnceLock::new();

fn cover_paths() -> &'static [std::path::PathBuf] {
    COVER_PATHS.get_or_init(|| {
        let Some(dir) = std::env::var_os("EXO_PROOF_COVERS_DIR") else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut paths: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                matches!(
                    path.extension()
                        .and_then(|e| e.to_str())
                        .map(str::to_ascii_lowercase)
                        .as_deref(),
                    Some("jpg" | "jpeg" | "png" | "webp")
                )
            })
            .collect();
        paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        paths
    })
}

pub(crate) fn has_covers() -> bool {
    !SYNTHETIC.with(std::cell::Cell::get) && !cover_paths().is_empty()
}

fn cover_pixels(index: usize, w: u32, h: u32) -> Option<Vec<u8>> {
    if SYNTHETIC.with(std::cell::Cell::get) || cover_paths().is_empty() {
        return None;
    }
    let store = COVER_IMAGES.get_or_init(|| std::sync::Mutex::new((0, Vec::new())));
    let mut store = store.lock().unwrap_or_else(|e| e.into_inner());
    while store.1.len() <= index && store.0 < cover_paths().len() {
        let path = &cover_paths()[store.0];
        store.0 += 1;
        if let Ok(image) = image::open(path) {
            store.1.push(image.to_rgba8());
        }
    }
    if store.1.is_empty() {
        return None;
    }
    let source = &store.1[index % store.1.len()];
    let resized = image::imageops::resize(source, w, h, image::imageops::FilterType::Triangle);
    Some(resized.into_raw())
}

fn print_art(seed: usize, w: u32, h: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    let colours = [
        [253., 213., 54.],
        [67., 191., 219.],
        [230., 94., 89.],
        [203., 144., 246.],
        [48., 195., 146.],
    ];
    let ink = colours[seed % colours.len()];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / h as f32, y as f32 / h as f32);
            let r = (u - 0.37 * w as f32 / h as f32).hypot(v - 0.46);
            let wave = (r * 64.0 + seed as f32 * 3.0).cos();
            let band = ((u * 0.32 + v) * 48.0).sin();
            let tone = if w > h {
                0.85 + wave * 0.12 + band * 0.05
            } else {
                0.65 + wave * 0.25 + band * 0.10
            };
            pixels.extend(ink.map(|c| (c * tone) as u8));
            pixels.push(255);
        }
    }
    pixels
}

pub(crate) fn seed_solid_art(s: &AppState, url: &str, rgb: [u8; 3], (w, h): (u32, u32)) {
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..w * h {
        pixels.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    let image = s.image_cache.as_ref().unwrap().rgba(w, h, pixels);
    image.wait().expect("solid art");
    let key = exo_rpc::remote_art::canonical_cache_key(url);
    for request in [
        64., 100., 128., 180., 192., 256., 360., 384., 480., 640., 720., 1024., 1280., 1920.,
        2048., 2560., 3840.,
    ] {
        let dim = crate::image_cache::bucket_dim(request);
        s.images.borrow_mut().insert(
            format!("rem:{key}@{dim:.0}"),
            Some(image.clone()),
            cache_room::Room::Global.into(),
            dim,
            1.,
        );
    }
}

fn seed_art(s: &AppState, url: &str, seed: usize, size: (u32, u32), room: cache_room::Room) {
    let (w, h) = size;
    let pixels = cover_pixels(seed, w, h).unwrap_or_else(|| print_art(seed, w, h));
    let image = s.image_cache.as_ref().unwrap().rgba(w, h, pixels);
    image.wait().expect("fixture art");
    let key = exo_rpc::remote_art::canonical_cache_key(url);
    for request in [
        64., 100., 128., 180., 192., 256., 360., 384., 480., 640., 720., 1024., 1280., 1920.,
        2048., 2560., 3840.,
    ] {
        let dim = crate::image_cache::bucket_dim(request);
        s.images.borrow_mut().insert(
            format!("rem:{key}@{dim:.0}"),
            Some(image.clone()),
            room.into(),
            dim,
            1.,
        );
    }
}

mod cache_room {
    use crate::image_cache::CacheRoom;
    #[derive(Clone, Copy)]
    pub enum Room {
        Global,
        Library,
    }
    impl From<Room> for CacheRoom {
        fn from(room: Room) -> Self {
            match room {
                Room::Global => CacheRoom::Global,
                Room::Library => CacheRoom::Library,
            }
        }
    }
}
use cache_room::Room as ProofRoom;

fn seed_music_art(s: &AppState) {
    for i in 0..14usize {
        let url = crate::music::stage_proof::art_url(i);
        if has_covers() {
            seed_art(s, &url, i, (320, 320), ProofRoom::Global);
        } else {
            let image = s
                .image_cache
                .as_ref()
                .unwrap()
                .rgba(320, 320, print_art(i, 320, 320));
            image.wait().expect("fixture art");
            let key = exo_rpc::remote_art::canonical_cache_key(&url);
            for request in [
                64., 100., 128., 180., 192., 256., 360., 384., 480., 640., 720., 1024., 1280.,
                1920., 2048., 2560., 3840.,
            ] {
                let dim = crate::image_cache::bucket_dim(request);
                s.images.borrow_mut().insert(
                    format!("rem:{key}@{dim:.0}"),
                    Some(image.clone()),
                    CacheRoom::Global,
                    dim,
                    1.,
                );
            }
        }
    }
}

fn music_home(art: Option<usize>) -> AppState {
    let mut s = crate::music::stage_proof::base();
    let shelves = s.media.music_home_sections.clone();
    for _ in 0..3 {
        s.media.music_home_sections.extend_from_slice(&shelves);
    }
    let cards = &mut s.media.music_home_sections[6].items;
    *cards = cards.iter().cycle().take(32).cloned().collect();
    seed_music_art(&s);
    if let Some(art) = art {
        let url = crate::music::stage_proof::art_url(art);
        if art == 90 {
            seed_solid_art(&s, &url, [255, 255, 255], (320, 320));
        } else if art == 91 {
            seed_solid_art(&s, &url, [0, 0, 0], (320, 320));
        }
        for section in &mut s.media.music_home_sections {
            for card in &mut section.items {
                card.image = url.clone();
            }
        }
        for card in &mut s.media.music_recent {
            card.image = url.clone();
        }
        for card in &mut s.media.music_library {
            card.image = url.clone();
        }
        if let Some(pb) = s.media.playback.as_mut() {
            pb.artwork_url = Some(url.clone());
        }
        s.media.music_player_image = Some(url);
    }
    s
}

pub(crate) fn scene(name: &str) -> AppState {
    let mut s = match name {
        "music-home" | "music-home-scrolled" | "music-library" => music_home(None),
        "music-home-top" => music_home(None),
        "music-dock-dark" => music_home(Some(91)),
        "music-dock-white" => music_home(Some(90)),
        "music-albums" => {
            let s = crate::music::stage_proof::library_albums();
            seed_music_art(&s);
            s
        }
        "music-album" | "music-album-real" | "music-album-real-playing" => {
            let mut s = crate::music::stage_proof::album_state(0);
            if name == "music-album-real" {
                s.media.playback = None;
                s.media.music_track_uri.clear();
                s.media.music_player_title = None;
                s.media.music_player_image = None;
                s.media.music_player_artists.clear();
                s.media.music_shuffle = false;
                s.media.music_liked = false;
                s.media.music_can_shuffle = false;
                s.media.music_can_repeat = false;
            }
            seed_music_art(&s);
            s
        }
        "empty" => {
            let mut s = crate::library::tests::proof_state();
            s.games.clear();
            s.bump_library_revision();
            s
        }
        "music-now-playing" => {
            let s = crate::music::stage_proof::now_playing_state(true);
            seed_music_art(&s);
            s
        }
        "welcome-note" => {
            let mut s = crate::library::tests::proof_state();
            s.setup.welcome = true;
            s
        }
        "captures" => {
            let mut s = AppState::default();
            s.media.captures_ui.open = true;
            let clip = exo_rpc::CaptureItemDto {
                id: "0000000000c0ffee".into(),
                kind: "clip".into(),
                name: "Replay".into(),
                duration_ms: Some(30_000.),
                ..Default::default()
            };
            s.media.captures_ui.list = Some(exo_rpc::CaptureListReply {
                ok: true,
                present: true,
                total: 1,
                clips: 1,
                latest: Some(clip.clone()),
                items: vec![clip],
                ..Default::default()
            });
            s
        }
        _ => crate::library::tests::proof_state(),
    };
    match name {
        "music-library" => {
            s.media.music_nav = crate::media_state::MusicNav::Library;
            s.media.music_library_filter.clear();
        }
        "game-page" => {
            let id = s.games[2].id.clone();
            if let Some(url) = s.games[2].cover_url.clone() {
                seed_art(&s, &url, 0, (600, 900), ProofRoom::Library);
            }
            if let Some(url) = s.games[2].hero_url.clone() {
                seed_art(&s, &url, 0, (600, 900), ProofRoom::Library);
            }
            s.bump_library_revision();
            s.open_game_page(&id);
        }
        "typecast" => crate::typecast::home(&mut s),
        "typecast-bright" => {
            let url = s.games[0].hero_url.as_ref().expect("hero");
            seed_art(&s, url, 0, (1536, 512), ProofRoom::Library);
            s.games[0].last_played_utc = Some("2026-12-08T09:00:00Z".into());
            let first = s.games[0].id.clone();
            s.recent_ids.retain(|id| *id != first);
            s.recent_ids.insert(0, first.clone());
            s.selected_game_id = Some(first);
            s.bump_library_revision();
            crate::typecast::home(&mut s);
        }
        "all-games-scrolled" | "all-games-select" => {
            let n = s.games.len().min(10);
            for (i, game) in s.games.iter().take(n).enumerate() {
                if let Some(url) = &game.cover_url {
                    seed_art(&s, url, i, (300, 450), ProofRoom::Library);
                }
            }
            for i in 0..80 {
                let mut game = s.games[i % n].clone();
                game.id = format!("proof-{i}");
                game.title = format!("{} {}", game.title, i + 1);
                s.games.push(game);
            }
            s.library_all_games = true;
            s.bump_library_revision();
            if name == "all-games-select" {
                s.enter_select_mode();
            }
        }
        "all-games" => s.library_all_games = true,
        "settings" => {
            s.switch_room(crate::state::Room::Settings);
        }
        _ => {}
    }
    s
}

pub(crate) struct Shot {
    pub frame: RgbaFrame,
    pub comparison: Option<[f32; 4]>,
    pub captures: u32,
    pub render_passes: u8,
    pub fallback: u32,
    pub blur_passes: u32,
    pub ink_rects: Vec<[f32; 4]>,
}

pub(crate) fn shoot(name: &str, size: (u32, u32), glass_on: bool) -> Shot {
    shoot_with_scroll(name, size, glass_on, 0.0)
}

/// Renders any state through the installed compositor and returns the compositor's real
/// capture and fallback draw counts for the last frame.
pub(crate) fn probe_compositor_state(
    state: AppState,
    (w, h): (u32, u32),
) -> (u32, u32, usize, bool) {
    let mut spec = AppSpec::new(
        "Exo Launcher",
        (w as f32, h as f32),
        AppState::default,
        crate::shell::view,
    );
    spec.fonts = exo_kit::FONTS;
    spec.families = exo_kit::FONT_FAMILIES;
    let app = App::new(spec).effect_compositor(exo_kit::glass::compositor());
    let mut stepper = app
        .headless_stepper(HeadlessStepperConfig {
            size: Some((w as f32, h as f32)),
            scale: 1.0,
            gpu_timestamps: false,
            ..HeadlessStepperConfig::default()
        })
        .expect("headless stepper");
    *stepper.state_mut() = state;
    for _ in 0..4 {
        stepper.step_frame().expect("step");
        stepper.runtime_mut().settle_all();
        stepper.runtime_mut().invalidate();
    }
    stepper.step_frame().expect("final step");
    let rt = stepper.runtime();
    let slots = rt.effect_slots().filter(|s| s.backdrop).count();
    let has_glass = rt.effect_slots().any(|s| glass::is_glass_surface(s));
    (
        exo_kit::glass::backdrop_captures_last_frame(),
        exo_kit::glass::fallback_draws_last_frame(),
        slots,
        has_glass,
    )
}

pub(crate) fn shoot_with_scroll(
    name: &str,
    size: (u32, u32),
    glass_on: bool,
    scroll_extra: f32,
) -> Shot {
    shoot_scaled(name, size, glass_on, scroll_extra, 1.)
}

pub(crate) fn shoot_scaled(
    name: &str,
    (w, h): (u32, u32),
    glass_on: bool,
    scroll_extra: f32,
    scale: f32,
) -> Shot {
    let mut state = scene(name);
    state.art_uploader = Some(false);
    let solid = crate::shell::top_bar_backdrop(&state) == exo_kit::Ground::Void;
    state.chrome.top_bar_width = w as f32;
    state.chrome.window_height = h as f32;
    let mut spec = AppSpec::new(
        "Exo Launcher",
        (w as f32, h as f32),
        AppState::default,
        crate::shell::view,
    );
    spec.fonts = exo_kit::FONTS;
    spec.families = exo_kit::FONT_FAMILIES;
    let mut app = App::new(spec);
    if glass_on {
        app = app.effect_compositor(exo_kit::glass::compositor());
    } else {
        exo_kit::glass::uninstall();
    }
    let mut stepper = app
        .headless_stepper(HeadlessStepperConfig {
            size: Some((w as f32, h as f32)),
            scale,
            gpu_timestamps: false,
            ..HeadlessStepperConfig::default()
        })
        .expect("headless stepper");
    *stepper.state_mut() = state;
    for i in 0..8 {
        stepper.step_frame().expect("step");
        let rt = stepper.runtime_mut();
        rt.state.images.borrow_mut().wait_pending();
        rt.settle_all();
        if i == 3 {
            match name {
                "music-home" | "music-home-scrolled" | "music-dock-white" | "music-dock-dark" => {
                    let card = rt
                        .presented("music-card-6-0")
                        .expect("cover on the comparison shelf")
                        .0;
                    let dock = rt.presented("music-transport").expect("music dock").0;
                    let offset = card[1] + card[3] * 0.5 - dock[1] - dock[3] * 0.5 + scroll_extra;
                    rt.update(|_, tx| tx.scroll_to_instant("music-main-scroll", 0., offset));
                }
                "all-games-scrolled" => {
                    let nav = rt.presented("nav-capsule").expect("room tabs").0;
                    let card = rt
                        .elements()
                        .into_iter()
                        .filter_map(|e| e.key)
                        .filter(|key| key.starts_with("grid-cover-"))
                        .filter_map(|key| rt.presented(&key).map(|v| v.0))
                        .min_by(|a, b| a[1].total_cmp(&b[1]))
                        .expect("first row of All games posters");
                    let offset = card[1] + card[3] * 0.5 - nav[1] - nav[3] * 0.5;
                    rt.update(|_, tx| tx.scroll_to_instant("library-all-games-scroll", 0., offset));
                }
                "music-library" => {
                    if let Some((card, _)) = rt.presented("music-lib-1") {
                        rt.pointer_move(card[0] + card[2] * 0.5, card[1] + card[3] * 0.5);
                    }
                }
                _ => {}
            }
        }
        if i == 5 && name == "music-library" {
            let rt = stepper.runtime_mut();
            if let Some((card, _)) = rt.presented("music-lib-1") {
                rt.pointer_move(card[0] + card[2] * 0.5, card[1] + card[3] * 0.5);
            }
        }
        stepper.runtime_mut().invalidate();
    }
    stepper.renderer().reset_frame_draw_stats();
    stepper.step_frame().expect("final step");
    let render_passes = stepper.renderer().take_frame_draw_stats().render_passes;
    let rt = stepper.runtime();
    if name.starts_with("music-album-real") {
        rt.presented("music-back-layer").expect("album back row");
        rt.presented("music-page-actions").expect("album actions");
    }
    let nav = rt
        .presented("nav-capsule")
        .map(|(r, _)| exo_kit::proof::to_device(rt, r));
    let dock = rt
        .presented("music-dock-tabs")
        .map(|(r, _)| exo_kit::proof::to_device(rt, r));
    let comparison = match name {
        "typecast-bright" => rt
            .presented("typecast-prev")
            .map(|(r, _)| exo_kit::proof::to_device(rt, r)),
        "all-games-select" => rt
            .presented("library-select-bar")
            .map(|(r, _)| exo_kit::proof::to_device(rt, r)),
        "game-page" => rt
            .presented("gp2-action-icons")
            .map(|(r, _)| exo_kit::proof::to_device(rt, r)),
        "music-album" | "music-album-real" | "music-album-real-playing" => rt
            .presented("music-page-actions")
            .map(|(r, _)| exo_kit::proof::to_device(rt, r)),
        "music-library" => rt
            .presented("music-lib-1")
            .map(|(r, _)| exo_kit::proof::to_device(rt, r)),
        "music-home-scrolled" | "music-dock-dark" | "music-dock-white" => dock,
        _ => nav,
    };
    if matches!(
        name,
        "music-home" | "music-home-scrolled" | "music-dock-white" | "music-dock-dark"
    ) {
        let scroll = rt.presented("music-main-scroll").unwrap().0;
        let dock = rt.presented("music-transport").expect("real dock").0;
        assert!(
            scroll[1] + scroll[3] >= dock[1] + dock[3],
            "covers clipped above dock"
        );
        let mut covers = Vec::new();
        for i in 0..32 {
            if let Some((card, _)) = rt.presented(&format!("music-card-6-{i}")) {
                covers.push(card);
            }
        }
        for key in ["music-dock-tabs", "music-transport-bar", "music-search-box"] {
            let pill = rt.presented(key).expect("dock capsule").0;
            assert!(
                covers.iter().any(|card| {
                    card[1] <= pill[1]
                        && card[1] + card[3] >= pill[1] + pill[3]
                        && overlap(*card, pill)
                }),
                "{key} {pill:?} has no cover behind it"
            );
        }
    }
    if name == "all-games-scrolled" {
        let nav = nav.expect("top bar over the grid");
        assert!(
            rt.elements()
                .into_iter()
                .filter_map(|e| e.key)
                .filter(|key| key.starts_with("grid-cover-"))
                .filter_map(|key| rt
                    .presented(&key)
                    .map(|v| exo_kit::proof::to_device(rt, v.0)))
                .any(|r| overlap(r, nav)),
            "the top bar must actually cross a poster"
        );
    }
    let captures = if glass_on {
        exo_kit::glass::backdrop_captures_last_frame()
    } else {
        0
    };
    let fallback = if glass_on {
        exo_kit::glass::fallback_draws_last_frame()
    } else {
        0
    };
    let blur_passes = if glass_on {
        exo_kit::glass::blur_passes_last_frame()
    } else {
        0
    };
    let scale = rt.env().scale;
    let mut ink_rects = Vec::new();
    for item in rt.instances() {
        let kind = item.params[1];
        let [l, t, width, height] = item.rect;
        let bright = item.fill[0].max(item.fill[1]).max(item.fill[2]);
        let kind_ink = kind == rune::render::KIND_GLYPH
            || ((kind == rune::render::KIND_IMAGE
                || kind == rune::render::KIND_SEGMENT
                || kind == rune::render::KIND_TRIANGLE)
                && width.max(height) <= 64.0 * scale)
            || ((kind == rune::render::KIND_RECT || kind == rune::render::KIND_GRADIENT)
                && width.max(height) <= 32.0 * scale
                && item.fill[3] > 0.0
                && bright > 0.4)
            || ((kind == rune::render::KIND_RECT || kind == rune::render::KIND_GRADIENT)
                && item.fill[3] > 0.0
                && item.fill[0].min(item.fill[1]).min(item.fill[2]) > 0.65)
            || (kind == rune::render::KIND_RECT
                && width.min(height) <= 4.0 * scale
                && item.fill[3] > 0.0
                && bright > 0.3);
        if kind_ink {
            ink_rects.push([
                l - 2.0 * scale,
                t - 2.0 * scale,
                width + 4.0 * scale,
                height + 4.0 * scale,
            ]);
        }
    }
    let _ = (&nav, &dock, &solid);
    let frame = stepper.read_rgba_buffer().expect("read back");
    Shot {
        frame,
        comparison,
        captures,
        render_passes,
        fallback,
        blur_passes,
        ink_rects,
    }
}

/// Two rects (window pixels) that are the same box, give or take a pixel of rounding.
pub(crate) fn same([ax, ay, aw, ah]: [f32; 4], [bx, by, bw, bh]: [f32; 4]) -> bool {
    [ax - bx, ay - by, aw - bw, ah - bh]
        .iter()
        .all(|d| d.abs() <= 1.5)
}

/// Whether two rects share more than a hairline of area.
pub(crate) fn overlap([ax, ay, aw, ah]: [f32; 4], [bx, by, bw, bh]: [f32; 4]) -> bool {
    let w = (ax + aw).min(bx + bw) - ax.max(bx);
    let h = (ay + ah).min(by + bh) - ay.max(by);
    w > 1.0 && h > 1.0
}

#[test]
fn glass_toolbars_dismiss_on_their_own_pages_and_share_the_music_capture() {
    let _frost = Frost;
    let _compositor = glass::compositor();
    for (name, key) in [
        ("all-games", "select-bar-done"),
        ("captures", "cap-select-cancel"),
        ("music-home", "music-tab-new"),
    ] {
        let mut state = scene(name);
        match name {
            "all-games" => state.enter_select_mode(),
            "captures" => {
                state.media.captures_ui.open = true;
                state.choose_clips();
            }
            _ => {}
        }
        state.chrome.top_bar_width = 1280.;
        state.chrome.window_height = 720.;
        let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1280., 720.), 1.);
        exo_kit::proof::settle(&mut rt);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        let on_glass = |x: f32, y: f32| {
            rt.effect_slots()
                .filter(|slot| glass::is_glass_surface(*slot))
                .filter(|s| {
                    let [l, t, w, h] = s.rect;
                    (l..l + w).contains(&x) && (t..t + h).contains(&y)
                })
                .count()
        };
        assert_eq!(on_glass(x, y), 1, "{key} should have one pane behind it");
        if name == "music-home" {
            for key in ["music-transport-bar", "music-search-box"] {
                let r = rt.presented(key).unwrap().0;
                assert_eq!(on_glass(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5), 1, "{key}");
            }
        }
        assert_eq!(
            rt.effect_slots().filter(|s| s.backdrop).count(),
            1,
            "{name}: one backdrop capture for the whole window"
        );
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        exo_kit::proof::settle(&mut rt);
        if name == "music-home" {
            assert_eq!(crate::music::dock_tab_selected(&rt.state), "new");
        } else {
            assert!(
                rt.presented(key).is_none(),
                "{key} closes the floating toolbar"
            );
        }
    }
}

pub(crate) fn assert_lens<S: 'static>(rt: &rune::Runtime<S>, key: &str) {
    let rect = exo_kit::proof::to_device(
        rt,
        rt.presented(key)
            .unwrap_or_else(|| panic!("missing glass control {key}"))
            .0,
    );
    assert!(
        rt.effect_slots()
            .any(|s| same(s.rect, rect) && glass::is_glass_surface(s)),
        "no glass at {key} {rect:?}; slots that touch it: {:?}",
        rt.effect_slots()
            .filter(|s| overlap(s.rect, rect))
            .map(|s| (s.rect, glass::is_glass_surface(s)))
            .collect::<Vec<_>>()
    );
}

#[test]
fn glass_cover_play_and_immersion_controls_still_act_on_music() {
    let _frost = Frost;
    let _compositor = glass::compositor();
    for key in ["music-pick-play-0", "music-recent-play-0"] {
        let mut rt = exo_kit::proof::Proof::runtime(
            scene("music-home"),
            crate::shell::view,
            (1920., 1080.),
            1.,
        );
        exo_kit::proof::settle(&mut rt);
        rt.update(|_, tx| tx.scroll_into_view(key));
        exo_kit::proof::settle(&mut rt);
        let (x, y) = rt.find(key).expect("cover play");
        rt.pointer_move(x, y);
        exo_kit::proof::settle(&mut rt);
        assert_lens(&rt, key);
        assert_eq!(rt.effect_slots().filter(|s| s.backdrop).count(), 1);
        rt.click(key);
        assert!(rt.state.media.music_last_play_request.is_some());
    }
    for key in ["music-immersion-close", "music-immersion-fullscreen"] {
        let mut rt = exo_kit::proof::Proof::runtime(
            scene("music-now-playing"),
            crate::shell::view,
            (1920., 1080.),
            1.,
        );
        exo_kit::proof::settle(&mut rt);
        assert_lens(&rt, key);
        assert_lens(&rt, "music-immersion-dock");
        assert_eq!(
            rt.effect_slots().filter(|s| s.backdrop).count(),
            1,
            "the whole window shares one capture"
        );
        rt.click(key);
        if key == "music-immersion-close" {
            assert!(!rt.state.media.music_immersion);
        } else {
            assert!(rt.state.is_music_fullscreen());
        }
    }
}

#[test]
fn glass_capture_play_opens_the_clip_and_the_welcome_note_closes_on_done() {
    let _frost = Frost;
    let _compositor = glass::compositor();
    let mut state = AppState::default();
    state.media.captures_ui.open = true;
    let clip = exo_rpc::CaptureItemDto {
        id: "0000000000c0ffee".into(),
        kind: "clip".into(),
        name: "Replay".into(),
        duration_ms: Some(30_000.),
        ..Default::default()
    };
    state.media.captures_ui.list = Some(exo_rpc::CaptureListReply {
        ok: true,
        present: true,
        total: 1,
        clips: 1,
        latest: Some(clip.clone()),
        items: vec![clip],
        ..Default::default()
    });
    let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1920., 1080.), 1.);
    exo_kit::proof::settle(&mut rt);
    assert_lens(&rt, "captures-hero-play");
    rt.click("captures-hero-play");
    assert!(rt.state.capture_viewer_open());

    let mut state = scene("home");
    state.setup.welcome = true;
    let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1920., 1080.), 1.);
    exo_kit::proof::settle(&mut rt);
    assert_lens(&rt, "welcome-note");
    rt.click("welcome-done");
    assert!(!rt.state.setup.welcome);
}

#[test]
fn glass_music_more_opens_on_covers_and_in_the_album_hero() {
    use crate::media_state::{MusicMenu, MusicNav};
    let _frost = Frost;
    let _compositor = glass::compositor();
    for (name, key) in [
        ("music-home", "music-lib-1-more"),
        ("music-album", "music-page-more-btn"),
    ] {
        let mut state = scene(name);
        if name == "music-home" {
            state.media.music_nav = MusicNav::Library;
            state.media.music_library_filter.clear();
        }
        let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1920., 1080.), 1.);
        exo_kit::proof::settle(&mut rt);
        if name == "music-home" {
            let (x, y) = rt.find("music-lib-1").expect("playlist cover");
            rt.pointer_move(x, y);
            exo_kit::proof::settle(&mut rt);
        }
        let (x, y) = rt.find(key).expect("More");
        rt.pointer_move(x, y);
        exo_kit::proof::settle(&mut rt);
        let rect = rt.presented(key).expect("visible More").0;
        assert!(
            rt.effect_slots()
                .any(|slot| glass::is_glass_surface(slot) && same(slot.rect, rect)),
            "{key} floats on its own lens"
        );
        assert_eq!(
            rt.effect_slots().filter(|s| s.backdrop).count(),
            1,
            "{name}: one backdrop capture for the whole window"
        );
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        exo_kit::proof::settle(&mut rt);
        assert!(
            matches!((name, &rt.state.media.music_menu),
                ("music-home", Some(MusicMenu::LibraryRow { anchor_key, .. })) |
                ("music-album", Some(MusicMenu::PageMore { anchor_key })) if anchor_key == key
            ),
            "{key} opens its own menu"
        );
        crate::floating_glass::check_surface(
            &rt,
            if name == "music-home" {
                "music-menu-lib-row-menu"
            } else {
                "music-menu-page-more-menu"
            },
        );
    }
}

#[test]
fn glass_docks_follow_increased_contrast_flag() {
    use tear_pbt::{PropCx, r#gen, property};
    let _frost = Frost;
    let _compositor = glass::compositor();
    property(
        r#gen::vec(r#gen::u8_range(0..=3), 2..=5),
        |_: &mut PropCx<'_>, steps: Vec<u8>| {
            let mut rt = exo_kit::proof::Proof::runtime(
                scene("music-home"),
                crate::shell::view,
                (1280., 720.),
                1.,
            );
            for flags in steps {
                let contrast = flags & 1 != 0;
                let reduced = flags & 2 != 0;
                rt.set_system_increased_contrast(contrast);
                rt.set_system_reduced_motion(reduced);
                exo_kit::proof::settle(&mut rt);
                for key in ["music-dock-tabs", "music-transport-bar", "music-search-box"] {
                    let rect = rt.presented(key).expect("visible Music capsule").0;
                    assert_eq!(
                        rt.effect_slots()
                            .any(|s| glass::is_glass_surface(s) && same(s.rect, rect)),
                        !contrast,
                        "capsule-follows-contrast: {key} flags={flags}"
                    );
                }
            }
        },
    )
    .seed(0x1214)
    .runs(8)
    .failure_dir("C:/Exo Projects/Exo Launcher/swarm/glass-v2-proofs/r4")
    .check();
}

#[test]
fn glass_takes_one_capture_per_paint_plane() {
    let _frost = Frost;
    let _compositor = glass::compositor();
    glass::set_adaptive_override(Some(false));
    let mut cases: Vec<(&str, AppState)> = Vec::new();
    for name in GLASS_SCENES {
        if name == "settings" || name == "home" {
            continue;
        }
        let mut state = scene(name);
        if name == "all-games" {
            state.enter_select_mode();
        }
        cases.push((name, state));
    }
    let mut captures = scene("captures");
    captures.media.captures_ui.open = true;
    cases.push(("captures", captures));
    let mut welcome = scene("home");
    welcome.setup.welcome = true;
    cases.push(("welcome-note", welcome));
    let mut options = scene("game-page");
    options.game_page.manage_open = true;
    cases.push(("options", options));
    let mut palette = scene("home");
    palette.palette_open = true;
    cases.push(("palette", palette));
    let mut downloads = scene("home");
    downloads.downloads.open = true;
    cases.push(("downloads", downloads));
    let mut tour = scene("home");
    tour.setup.beat = Some(0);
    cases.push(("tour", tour));
    let mut viewer = AppState::default();
    viewer.media.captures_ui.open = true;
    let clip = exo_rpc::CaptureItemDto {
        id: "0000000000c0ffee".into(),
        kind: "clip".into(),
        name: "Replay".into(),
        duration_ms: Some(30_000.),
        ..Default::default()
    };
    viewer.media.captures_ui.list = Some(exo_rpc::CaptureListReply {
        ok: true,
        present: true,
        total: 1,
        clips: 1,
        latest: Some(clip.clone()),
        items: vec![clip],
        ..Default::default()
    });
    viewer.capture_open("0000000000c0ffee");
    cases.push(("viewer", viewer));
    for (name, mut state) in cases {
        state.chrome.top_bar_width = 1280.0;
        state.chrome.window_height = 720.0;
        let (captures, fallback, slots, has_glass) = probe_compositor_state(state, (1280, 720));
        // The palette and the Downloads drawer float as glass over the page: each takes its own
        // capture of what's behind it.
        let planes = if matches!(name, "palette" | "downloads") {
            2
        } else {
            1
        };
        assert_eq!(slots, planes, "{name}: page and any dimmed backdrop");
        assert!(has_glass, "{name}: the frame carries glass");
        assert_eq!(
            captures, planes as u32,
            "{name}: compositor made {captures} real captures"
        );
        assert_eq!(fallback, 0, "{name}: compositor drew {fallback} fallbacks");
    }
}

#[test]
fn glass_host_error_report_and_game_page_icons_are_glass() {
    let _frost = Frost;
    let _compositor = glass::compositor();
    fn host_error_probe(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        crate::settings::set_btn("host-error-report", "Report a problem", None)
    }
    let mut rt = exo_kit::proof::Proof::runtime((), host_error_probe, (320., 96.), 1.);
    exo_kit::proof::settle(&mut rt);
    assert_lens(&rt, "host-error-report");
    let mut state = scene("game-page");
    state.chrome.top_bar_width = 1920.0;
    state.chrome.window_height = 1080.0;
    let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1920., 1080.), 1.);
    exo_kit::proof::settle(&mut rt);
    assert_lens(&rt, "gp2-action-icons");
    let facts = exo_kit::proof::to_device(&rt, rt.presented("gp2-details-card").unwrap().0);
    assert!(
        !rt.effect_slots()
            .any(|s| same(s.rect, facts) && glass::is_glass_surface(s)),
        "the facts read straight off the page, not from a glass card"
    );
    assert_eq!(rt.effect_slots().filter(|s| s.backdrop).count(), 1);
}
