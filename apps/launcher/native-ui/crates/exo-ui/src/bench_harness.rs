use crate::downloads::{DownloadLine, DownloadsList};
use crate::image_cache::{CacheRoom, bucket_dim};
use crate::media_state::MusicRoomState;
use crate::settings_state::SettingsSection;
use crate::shell;
use crate::state::{AppState, HostStatus, Room};
use exo_kit::proof::{as_window, settle, window_renderer};
use exo_rpc::remote_art::canonical_cache_key;
use exo_rpc::{
    CaptureItemDto, CaptureListReply, CaptureLiveState, CaptureSettingsDto, CaptureStatusReply,
    Game, InstallProgress, LyricsLine, LyricsWord, MusicPlayback,
};
use rune::render::{Gpu, Offscreen, Renderer};
use rune::{Env, ImageCache, Runtime};
use serde_json::{Value, json};
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

mod library_workload;

struct CountingAlloc;

static COUNT_ALLOCS: AtomicBool = AtomicBool::new(false);
static ALLOC_OPS: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static THREAD_ALLOCS: std::cell::Cell<Option<(u64, u64)>> = const { std::cell::Cell::new(None) };
}

#[inline]
fn count_alloc(size: usize) {
    if COUNT_ALLOCS.load(Ordering::Relaxed) {
        ALLOC_OPS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(size as u64, Ordering::Relaxed);
    }
    let _ = THREAD_ALLOCS.try_with(|counts| {
        if let Some((calls, bytes)) = counts.get() {
            counts.set(Some((
                calls.wrapping_add(1),
                bytes.wrapping_add(size as u64),
            )));
        }
    });
}

pub(crate) fn measure_thread_allocs<T>(f: impl FnOnce() -> T) -> (T, u64, u64) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            THREAD_ALLOCS.set(None);
        }
    }
    assert!(THREAD_ALLOCS.get().is_none());
    let _reset = Reset;
    THREAD_ALLOCS.set(Some((0, 0)));
    let result = f();
    let (calls, bytes) = THREAD_ALLOCS.get().unwrap();
    (result, calls, bytes)
}

#[test]
fn allocation_scope_ignores_work_on_other_threads() {
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            barrier.wait();
            drop(std::hint::black_box(vec![0u8; 4096]));
            barrier.wait();
        });
        let (data, calls, bytes) = measure_thread_allocs(|| {
            barrier.wait();
            let data = std::hint::black_box(Vec::<u8>::with_capacity(37));
            barrier.wait();
            data
        });
        assert_eq!(data.capacity(), 37);
        assert_eq!((calls, bytes), (1, 37));
    });
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_alloc(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count_alloc(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_alloc(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_ALLOC: CountingAlloc = CountingAlloc;

pub(crate) fn measure_allocs<T>(f: impl FnOnce() -> T) -> (T, u64, u64) {
    ALLOC_OPS.store(0, Ordering::Relaxed);
    ALLOC_BYTES.store(0, Ordering::Relaxed);
    COUNT_ALLOCS.store(true, Ordering::Relaxed);
    let out = f();
    COUNT_ALLOCS.store(false, Ordering::Relaxed);
    let ops = ALLOC_OPS.load(Ordering::Relaxed);
    let bytes = ALLOC_BYTES.load(Ordering::Relaxed);
    (out, ops, bytes)
}

#[cfg(windows)]
fn process_memory_mb() -> (f64, f64) {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            size,
        )
    };
    if ok.is_ok() {
        let ws = counters.WorkingSetSize as f64 / (1024.0 * 1024.0);
        let priv_mb = counters.PrivateUsage as f64 / (1024.0 * 1024.0);
        (ws, priv_mb)
    } else {
        (0.0, 0.0)
    }
}

#[cfg(not(windows))]
fn process_memory_mb() -> (f64, f64) {
    (0.0, 0.0)
}

#[derive(Clone, Copy)]
enum BenchMode {
    Rebuild,
    Scroll {
        target_key: &'static str,
        initial_dy: f32,
        flip_every: usize,
    },
}

struct SceneDef {
    name: &'static str,
    role: &'static str,
    size: (u32, u32),
    mode: BenchMode,
    build: fn() -> AppState,
}

fn synthetic_rgba(w: u32, h: u32, seed: usize) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    let r0 = ((seed * 67 + 29) % 180 + 30) as u8;
    let g0 = ((seed * 41 + 73) % 160 + 30) as u8;
    let b0 = ((seed * 97 + 17) % 180 + 40) as u8;
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            out[idx] = r0.wrapping_add(((x * 48) / w.max(1)) as u8);
            out[idx + 1] = g0.wrapping_add(((y * 48) / h.max(1)) as u8);
            out[idx + 2] = b0;
            out[idx + 3] = 255;
        }
    }
    out
}

fn make_library_games(count: usize) -> Vec<Game> {
    let stores = ["steam", "epic", "gog", "riot", "xbox"];
    let mut games = Vec::with_capacity(count);
    for i in 0..count {
        let store = stores[i % stores.len()];
        let installed = i % 3 != 2;
        games.push(Game {
            id: format!("{store}:bench-{i:04}"),
            title: format!("Bench Title {:03} Edition", i + 1),
            store: store.into(),
            stores: vec![store.into()],
            installed,
            owned: true,
            can_install: !installed,
            playtime_minutes: ((i * 37) % 900) as u64,
            last_played_utc: (i < 16).then(|| format!("2026-12-{:02}T18:00:00Z", 1 + (i % 7))),
            cover_url: Some(format!(
                "https://store-images.s-microsoft.com/exo-bench/covers/game-{i}.jpg"
            )),
            hero_url: (i < 12).then(|| {
                format!("https://store-images.s-microsoft.com/exo-bench/heroes/game-{i}.jpg")
            }),
            primary_action: Some(if installed { "play" } else { "install" }.into()),
            ..Default::default()
        });
    }
    games
}

fn seed_library_state(count: usize, all_games: bool) -> AppState {
    let mut s = AppState::default();
    s.status = HostStatus::Connected;
    s.settings.onboarding_complete = Some(true);
    s.chrome.window_focused = true;
    s.room = Room::Library;
    s.library_all_games = all_games;
    // Use permitted, seeded keys with disk and network fallback disabled.
    s.remote_cache_dir = None;
    s.games = make_library_games(count);
    s.recent_ids = s.games.iter().take(8).map(|g| g.id.clone()).collect();
    s.selected_game_id = s.games.first().map(|g| g.id.clone());

    let cache = ImageCache::new(Arc::new(|| {}));
    let mut cover_imgs = Vec::with_capacity(6);
    for seed in 0..6 {
        let img = cache.rgba(160, 240, synthetic_rgba(160, 240, seed));
        let _ = img.wait();
        cover_imgs.push(img);
    }
    let hero_img = cache.rgba(640, 240, synthetic_rgba(640, 240, 9));
    let _ = hero_img.wait();
    for (i, g) in s.games.iter().enumerate().rev() {
        if let Some(url) = g.cover_url.as_deref() {
            let img = cover_imgs[i % cover_imgs.len()].clone();
            s.images.borrow_mut().insert(
                format!("rem:{}@480", canonical_cache_key(url)),
                Some(img),
                CacheRoom::Library,
                480.0,
                1.0,
            );
        }
        if let Some(url) = g.hero_url.as_deref() {
            let d = bucket_dim(2560.0);
            s.images.borrow_mut().insert(
                format!("rem:{}@{d:.0}", canonical_cache_key(url)),
                Some(hero_img.clone()),
                CacheRoom::Library,
                d,
                1.0,
            );
        }
    }
    s.image_cache = Some(cache);
    s.bump_library_revision();
    let first = &s.games[0];
    assert_eq!(
        s.cover_image_sized(first, 48.0, 1.0)
            .and_then(|img| img.size()),
        Some([160, 240]),
        "benchmark must render prewarmed portrait art"
    );
    assert_eq!(
        s.hero_image_sized(first, 2012.0, 1.0)
            .and_then(|img| img.size()),
        Some([640, 240]),
        "benchmark must render prewarmed hero art"
    );
    s
}

fn scene_library_home() -> AppState {
    let mut s = seed_library_state(120, false);
    crate::typecast::home(&mut s);
    s
}

fn scene_library_list() -> AppState {
    let mut s = seed_library_state(200, true);
    s.lib.grouped = true;
    s
}

fn scene_game_page_installed() -> AppState {
    let mut s = seed_library_state(60, false);
    let id = s.games[0].id.clone();
    s.open_game_page(&id);
    s.game_props = Some(crate::game_actions::demo_game_properties());
    s
}

fn scene_game_page_not_installed() -> AppState {
    let mut s = seed_library_state(60, false);
    let id = s.games[2].id.clone();
    s.open_game_page(&id);
    s
}

fn seed_captures_state(count: usize) -> AppState {
    let mut s = AppState::default();
    s.status = HostStatus::Connected;
    s.settings.onboarding_complete = Some(true);
    s.chrome.window_focused = true;
    s.room = Room::Library;
    s.media.captures_ui.open = true;
    s.media.capture_status = Some(CaptureStatusReply {
        ok: true,
        present: true,
        state: Some(CaptureLiveState {
            present: true,
            running: true,
            ..Default::default()
        }),
        settings: Some(CaptureSettingsDto {
            replay_seconds: 30,
            replay_mode: "games".into(),
            ..Default::default()
        }),
        ..Default::default()
    });
    let games = [
        "Rocket League",
        "Hades II",
        "Deep Rock Galactic",
        "Cyberpunk 2077",
    ];
    let mut items = Vec::with_capacity(count);
    for i in 0..count {
        let shot = i % 3 == 2;
        items.push(CaptureItemDto {
            id: format!("{:016x}", 0x00c0_ffee_u64 + i as u64),
            kind: if shot { "screenshot" } else { "clip" }.into(),
            game: games[i % games.len()].into(),
            name: format!("Capture {i:03}"),
            duration_ms: (!shot).then_some(30_000.0),
            saved_at: if i < 12 {
                "2026-12-07T08:00:00.0000000Z"
            } else {
                "2026-12-06T18:00:00.0000000Z"
            }
            .into(),
            size_bytes: 42 << 20,
            thumb: Some(format!("{:016x}.jpg", 0x00c0_ffee_u64 + i as u64)),
            ..Default::default()
        });
    }
    let clips = items.iter().filter(|i| i.kind == "clip").count() as u32;
    let latest = items.first().cloned();
    let cache = ImageCache::new(Arc::new(|| {}));
    let mut thumbs = Vec::with_capacity(4);
    for seed in 0..4 {
        let img = cache.rgba(320, 180, synthetic_rgba(320, 180, seed + 11));
        let _ = img.wait();
        thumbs.push(img);
    }
    for (i, item) in items.iter().enumerate() {
        let img = thumbs[i % thumbs.len()].clone();
        s.images.borrow_mut().insert(
            format!("cap:{}", item.id),
            Some(img.clone()),
            CacheRoom::Global,
            320.0,
            1.0,
        );
        s.images.borrow_mut().insert(
            format!("cap:{}:tile", item.id),
            Some(img),
            CacheRoom::Global,
            320.0,
            1.0,
        );
    }
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        latest,
        total: count as u32,
        clips,
        screenshots: count as u32 - clips,
        total_bytes: (count as u64) * (42 << 20),
        thumbs_dir: Some("C:\\exo-bench\\thumbs".into()),
        items,
        ..Default::default()
    });
    s.image_cache = Some(cache);
    s
}

fn scene_captures_grid() -> AppState {
    seed_captures_state(48)
}

fn scene_captures_grid_scroll() -> AppState {
    seed_captures_state(96)
}

fn scene_downloads_active() -> AppState {
    let mut s = seed_library_state(40, false);
    s.downloads.open = true;
    s.downloads.list = Some(DownloadsList {
        lines: vec![
            DownloadLine {
                game_id: s.games[0].id.clone(),
                title: s.games[0].title.clone(),
                store: "steam".into(),
                state: "running".into(),
                can_pause: true,
                auto_update: true,
                ..Default::default()
            },
            DownloadLine {
                game_id: s.games[1].id.clone(),
                title: s.games[1].title.clone(),
                store: "steam".into(),
                state: "queued".into(),
                can_pause: false,
                auto_update: true,
                ..Default::default()
            },
            DownloadLine {
                game_id: s.games[2].id.clone(),
                title: s.games[2].title.clone(),
                store: "epic".into(),
                state: "paused".into(),
                can_pause: false,
                auto_update: false,
                ..Default::default()
            },
        ],
        paused_by_player: false,
        held: None,
    });
    s.install_progress = Some(InstallProgress {
        game_id: Some(s.games[0].id.clone()),
        is_active: true,
        phase: "downloading".into(),
        status: Some("Downloading".into()),
        percent: 58.0,
        bytes_downloaded: 5_800_000_000,
        bytes_to_download: 10_000_000_000,
        bytes_per_second: 64_000_000,
        can_cancel: true,
        can_pause: true,
        control: exo_rpc::TransferControl::Pause,
        store_url: None,
    });
    s
}

fn scene_downloads_empty() -> AppState {
    let mut s = seed_library_state(24, false);
    s.downloads.open = true;
    s.downloads.list = Some(DownloadsList {
        lines: Vec::new(),
        paused_by_player: false,
        held: None,
    });
    s
}

fn scene_shell_bar_rest() -> AppState {
    let mut s = seed_library_state(24, true);
    s.media.playback = None;
    s.media.music_track_uri.clear();
    s
}

fn scene_shell_bar_playing() -> AppState {
    let mut s = scene_shell_bar_rest();
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_track_uri = "spotify:track:bench-1".into();
    s.media.playback = Some(MusicPlayback {
        title: "Night Drive".into(),
        artist: "M. Vance".into(),
        status: "playing".into(),
        position_ms: Some(92_000),
        duration_ms: Some(238_000),
        can_play: true,
        can_pause: true,
        can_prev: true,
        can_next: true,
        can_seek: true,
        ..Default::default()
    });
    s
}

fn scene_shell_bar_in_call() -> AppState {
    let mut s = scene_shell_bar_playing();
    s.discord_host.apply_status(&serde_json::json!({
        "enabled": true, "running": true, "phase": "ready",
        "callStartedMs": crate::state::now_unix_ms() - 634_000, "callRevision": 1
    }));
    s
}

fn scene_shell_palette_open() -> AppState {
    let mut s = seed_library_state(60, false);
    s.palette_open = true;
    s
}

fn scene_shell_settings_library() -> AppState {
    let mut s = scene_shell_bar_rest();
    s.settings_open = true;
    s.pc.settings_section = SettingsSection::Library;
    s
}

fn scene_shell_settings_general() -> AppState {
    let mut s = scene_shell_bar_rest();
    s.settings_open = true;
    s.pc.settings_section = SettingsSection::General;
    s
}

fn scene_music_home() -> AppState {
    crate::music::stage_proof::base()
}

fn scene_music_album() -> AppState {
    crate::music::stage_proof::album_state(0)
}

fn scene_music_immersive() -> AppState {
    let mut s = crate::music::stage_proof::base();
    s.room = Room::Music;
    s.media.music_immersion = true;
    s.media.music_track_uri = "spotify:track:bench-imm".into();
    s.media.music_lyrics_uri = "spotify:track:bench-imm".into();
    s.media.music_lyrics_synced = true;
    s.media.music_lyrics_lines = (0..24)
        .map(|i| {
            let start = (i as f64) * 3500.0;
            let words = if i <= 3 {
                (0..6)
                    .map(|w| LyricsWord {
                        start: start + (w as f64) * 420.0,
                        end: start + ((w + 1) as f64) * 420.0,
                        text: format!("word{w}"),
                        bg: false,
                    })
                    .collect()
            } else {
                Vec::new()
            };
            LyricsLine {
                start,
                text: format!("Line {i} placeholder verse through the quiet night"),
                words,
                agent: None,
            }
        })
        .collect();
    if let Some(ref mut pb) = s.media.playback {
        pb.status = "playing".into();
        pb.position_ms = Some(4_000);
        pb.duration_ms = Some(240_000);
    }
    s
}

fn all_scenes() -> Vec<SceneDef> {
    vec![
        SceneDef {
            name: "library-home-1080",
            role: "core",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_library_home,
        },
        SceneDef {
            name: "library-home-1440",
            role: "core",
            size: (2560, 1440),
            mode: BenchMode::Rebuild,
            build: scene_library_home,
        },
        SceneDef {
            name: "library-list-scroll-1440",
            role: "core",
            size: (2560, 1440),
            mode: BenchMode::Scroll {
                target_key: "library-list",
                initial_dy: -160.0,
                flip_every: 40,
            },
            build: scene_library_list,
        },
        SceneDef {
            name: "game-page-installed-1080",
            role: "core",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_game_page_installed,
        },
        SceneDef {
            name: "game-page-installed-1440",
            role: "core",
            size: (2560, 1440),
            mode: BenchMode::Rebuild,
            build: scene_game_page_installed,
        },
        SceneDef {
            name: "game-page-not-installed-1080",
            role: "core",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_game_page_not_installed,
        },
        SceneDef {
            name: "captures-grid-1080",
            role: "core",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_captures_grid,
        },
        SceneDef {
            name: "captures-grid-scroll-1440",
            role: "core",
            size: (2560, 1440),
            mode: BenchMode::Scroll {
                target_key: "captures-view",
                initial_dy: -180.0,
                flip_every: 40,
            },
            build: scene_captures_grid_scroll,
        },
        SceneDef {
            name: "downloads-active-1080",
            role: "core",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_downloads_active,
        },
        SceneDef {
            name: "downloads-empty-1080",
            role: "core",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_downloads_empty,
        },
        SceneDef {
            name: "shell-bar-rest-1080",
            role: "shell",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_shell_bar_rest,
        },
        SceneDef {
            name: "shell-bar-playing-1080",
            role: "shell",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_shell_bar_playing,
        },
        SceneDef {
            name: "shell-bar-in-call-1080",
            role: "shell",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_shell_bar_in_call,
        },
        SceneDef {
            name: "shell-palette-open-1080",
            role: "shell",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_shell_palette_open,
        },
        SceneDef {
            name: "shell-settings-library-1080",
            role: "shell",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_shell_settings_library,
        },
        SceneDef {
            name: "shell-settings-general-1080",
            role: "shell",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_shell_settings_general,
        },
        SceneDef {
            name: "music-home-1080",
            role: "music",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_music_home,
        },
        SceneDef {
            name: "music-home-scroll-1440",
            role: "music",
            size: (2560, 1440),
            mode: BenchMode::Scroll {
                target_key: "music-main-scroll",
                initial_dy: -180.0,
                flip_every: 40,
            },
            build: scene_music_home,
        },
        SceneDef {
            name: "music-album-1080",
            role: "music",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_music_album,
        },
        SceneDef {
            name: "music-immersive-1080",
            role: "music",
            size: (1920, 1080),
            mode: BenchMode::Rebuild,
            build: scene_music_immersive,
        },
    ]
}

fn percentile_f64(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn percentile_u64(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn summarize_f64(mut vals: Vec<f64>) -> Value {
    vals.sort_by(|a, b| a.total_cmp(b));
    let mean = if vals.is_empty() {
        0.0
    } else {
        vals.iter().sum::<f64>() / vals.len() as f64
    };
    let max = vals.last().copied().unwrap_or(0.0);
    json!({
        "median_ms": round3(percentile_f64(&vals, 0.50)),
        "p99_ms": round3(percentile_f64(&vals, 0.99)),
        "max_ms": round3(max),
        "mean_ms": round3(mean),
    })
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn paint_frame(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Offscreen,
    rt: &mut Runtime<AppState>,
    size: (u32, u32),
) {
    renderer.set_srgb_blend(rt.srgb_blend());
    renderer.set_fade_stops(rt.fade_stops());
    renderer.set_backdrop_filters(rt.backdrop_filters());
    renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
    renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, size);
    renderer.prepare(
        &gpu.device,
        &gpu.queue,
        &mut rt.text.atlas,
        &rt.instances,
        size,
    );
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    renderer.draw(&mut enc, &target.view, rt.clear_color());
    gpu.queue.submit([enc.finish()]);
}

fn bench_scene(gpu: &Gpu, renderer: &mut Renderer, scene: &SceneDef, frames: usize) -> Value {
    let (w, h) = scene.size;
    let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
    let text_sys = rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
    let mut rt = Runtime::with_text(
        (scene.build)(),
        shell::view,
        (w as f32, h as f32),
        Env::new(true, 1.0),
        text_sys,
    );
    as_window(&mut rt);
    rt.poll = Some(crate::poll_state);
    settle(&mut rt);
    settle(&mut rt);
    paint_frame(gpu, renderer, &target, &mut rt, (w, h));

    let scroll_point = match scene.mode {
        BenchMode::Scroll { target_key, .. } => rt
            .presented(target_key)
            .map(|(r, _)| (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5))
            .unwrap_or_else(|| panic!("{}: missing scroll target {target_key}", scene.name)),
        BenchMode::Rebuild => (0.0, 0.0),
    };

    for _ in 0..8 {
        match scene.mode {
            BenchMode::Rebuild => {
                rt.invalidate();
                rt.frame(1.0 / 60.0);
            }
            BenchMode::Scroll { initial_dy, .. } => {
                rt.wheel_xy(scroll_point.0, scroll_point.1, 0.0, initial_dy);
                rt.frame(1.0 / 60.0);
            }
        }
        paint_frame(gpu, renderer, &target, &mut rt, (w, h));
    }

    let mut build_ms = Vec::with_capacity(frames);
    let mut paint_ms = Vec::with_capacity(frames);
    let mut total_ms = Vec::with_capacity(frames);
    let mut alloc_ops = Vec::with_capacity(frames);
    let mut alloc_bytes = Vec::with_capacity(frames);
    let mut shaped_counts = Vec::with_capacity(frames);

    for i in 0..frames {
        let ((b_ms, p_ms, shaped), ops, bytes) = measure_allocs(|| {
            let t0 = Instant::now();
            match scene.mode {
                BenchMode::Rebuild => {
                    rt.invalidate();
                    rt.frame(1.0 / 60.0);
                }
                BenchMode::Scroll {
                    initial_dy,
                    flip_every,
                    ..
                } => {
                    let sign = if (i / flip_every.max(1)) % 2 == 0 {
                        1.0
                    } else {
                        -1.0
                    };
                    rt.wheel_xy(scroll_point.0, scroll_point.1, 0.0, initial_dy * sign);
                    rt.frame(1.0 / 60.0);
                }
            }
            let t1 = Instant::now();
            paint_frame(gpu, renderer, &target, &mut rt, (w, h));
            let t2 = Instant::now();
            (
                (t1 - t0).as_secs_f64() * 1000.0,
                (t2 - t1).as_secs_f64() * 1000.0,
                u64::from(rt.stats.shaped),
            )
        });
        build_ms.push(b_ms);
        paint_ms.push(p_ms);
        total_ms.push(b_ms + p_ms);
        alloc_ops.push(ops);
        alloc_bytes.push(bytes);
        shaped_counts.push(shaped);
    }

    let (idle_active_frames, idle_commits, idle_has_wake_deadline) = match scene.mode {
        BenchMode::Rebuild => {
            settle(&mut rt);
            let commits_before = rt.stats.commits;
            let mut active = 0usize;
            for _ in 0..60 {
                if rt.frame(1.0 / 60.0) {
                    active += 1;
                }
            }
            (
                active,
                rt.stats.commits.saturating_sub(commits_before),
                rt.wake_deadline().is_some(),
            )
        }
        BenchMode::Scroll { .. } => (0, 0, false),
    };

    alloc_ops.sort_unstable();
    alloc_bytes.sort_unstable();
    shaped_counts.sort_unstable();
    let (ws_mb, priv_mb) = process_memory_mb();

    json!({
        "name": scene.name,
        "role": scene.role,
        "size": [w, h],
        "mode": match scene.mode {
            BenchMode::Rebuild => "rebuild",
            BenchMode::Scroll { .. } => "scroll",
        },
        "frames": frames,
        "build": summarize_f64(build_ms),
        "paint": summarize_f64(paint_ms),
        "total": summarize_f64(total_ms),
        "allocs_per_frame": {
            "median_ops": percentile_u64(&alloc_ops, 0.50),
            "p99_ops": percentile_u64(&alloc_ops, 0.99),
            "median_bytes": percentile_u64(&alloc_bytes, 0.50),
            "p99_bytes": percentile_u64(&alloc_bytes, 0.99),
        },
        "tree": {
            "layout_nodes": rt.stats.layout_nodes,
            "instances": rt.instances.len(),
            "glyphs": rt.stats.glyphs,
            "shaped_median": percentile_u64(&shaped_counts, 0.50),
        },
        "idle": {
            "active_frames_60": idle_active_frames,
            "commits_60": idle_commits,
            "has_wake_deadline": idle_has_wake_deadline,
        },
        "memory_after_mb": {
            "working_set": round3(ws_mb),
            "private": round3(priv_mb),
        },
    })
}

fn measure_startup(runs: usize) -> Value {
    let exe = std::env::current_exe().expect("current test exe");
    let mut wall_ms = Vec::with_capacity(runs);
    let mut internal_ms = Vec::with_capacity(runs);
    let mut last_detail = Value::Null;
    for _ in 0..runs {
        let t0 = Instant::now();
        let output = Command::new(&exe)
            .args([
                "--exact",
                "bench_harness::bench_startup_child",
                "--ignored",
                "--nocapture",
            ])
            .env("EXO_BENCH_STARTUP_CHILD", "1")
            .output()
            .expect("spawn startup bench child");
        let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(
            output.status.success(),
            "startup child failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            if let Some(payload) = line.strip_prefix("EXO_STARTUP_JSON:")
                && let Ok(val) = serde_json::from_str::<Value>(payload)
            {
                if let Some(ms) = val.get("first_frame_total_ms").and_then(Value::as_f64) {
                    internal_ms.push(ms);
                }
                last_detail = val;
            }
        }
        wall_ms.push(elapsed);
    }
    json!({
        "runs": runs,
        "process_start_to_exit": summarize_f64(wall_ms),
        "main_to_first_frame": summarize_f64(internal_ms),
        "last_breakdown": last_detail,
    })
}

fn git_head_short() -> String {
    Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

/// The bench only runs where proofs run; catch a scroll scene that lost its target here.
#[test]
fn every_scroll_scene_presents_its_scroll_target() {
    for scene in all_scenes() {
        let BenchMode::Scroll { target_key, .. } = scene.mode else {
            continue;
        };
        let (w, h) = scene.size;
        let mut rt =
            exo_kit::proof::Proof::runtime((scene.build)(), shell::view, (w as f32, h as f32), 1.0);
        settle(&mut rt);
        settle(&mut rt);
        assert!(
            rt.presented(target_key).is_some(),
            "{}: no {target_key} on screen",
            scene.name
        );
    }
}

#[test]
#[ignore = "allocation counters require a single test thread"]
fn library_return_does_not_copy_cold_music_cache_keys() {
    fn leave(covers: u8) -> u64 {
        let s = scene_music_album();
        s.images.borrow_mut().clear();
        let image = s
            .image_cache
            .as_ref()
            .unwrap()
            .rgba(64, 64, vec![0; 64 * 64 * 4]);
        let _ = image.wait();
        for i in 0..covers {
            s.images.borrow_mut().insert(
                format!("album-{i}"),
                Some(image.clone()),
                CacheRoom::Music,
                64.0,
                1.0,
            );
        }
        let mut rt = exo_kit::proof::Proof::runtime(s, shell::view, (1280.0, 720.0), 1.0);
        settle(&mut rt);
        assert!(rt.a11y_json().contains("Underworld Sessions"));
        let (x, y) = rt.find("nav-library").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        let (_, ops, _) = measure_allocs(|| {
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        });
        assert!(rt.presented("room-library").is_some());
        assert_eq!(rt.state.images.borrow().room_count(CacheRoom::Music), 40);
        ops
    }

    let small = leave(48);
    let large = leave(160);
    eprintln!("Library tab release with 48/160 covers: {small}/{large} allocations");
    assert!(large <= small + 8);
}

#[test]
#[ignore = "allocation counters require a single test thread"]
fn library_grid_and_list_scroll_allocations() {
    // Every scene is measured before any budget is judged, so one miss doesn't hide the others.
    let mut over = Vec::new();
    for (key, state) in [
        ("library-list", scene_library_list()),
        ("library-all-games-scroll", seed_library_state(200, true)),
    ] {
        let mut rt = exo_kit::proof::Proof::runtime(state, shell::view, (2560.0, 1440.0), 1.0);
        rt.poll = Some(crate::poll_state);
        settle(&mut rt);
        let (x, y) = rt.find(key).expect("scrollable library");
        let tile_prefix = if key == "library-list" {
            "tile-"
        } else {
            "grid-tile-"
        };
        let mounted = |rt: &Runtime<AppState>| {
            rt.elements()
                .into_iter()
                .filter_map(|e| e.key)
                .filter(|k| k.starts_with(tile_prefix))
                .collect::<Vec<_>>()
        };
        let before = mounted(&rt);
        assert!(!before.is_empty());
        let mut ops = 0;
        let mut bytes = 0;
        for _ in 0..40 {
            let (_, frame_ops, frame_bytes) = measure_allocs(|| {
                rt.wheel_xy(x, y, 0.0, -160.0);
                rt.frame(1.0 / 60.0);
            });
            ops += frame_ops;
            bytes += frame_bytes;
        }
        let after = mounted(&rt);
        assert!(!after.is_empty());
        assert_ne!(after, before);
        eprintln!("{key}: 40 wheel frames {ops} allocations, {bytes} bytes");
        let mut rebuilds = vec![];
        for _ in 0..8 {
            let (_, calls, _) = measure_allocs(|| {
                rt.invalidate();
                rt.frame(1.0 / 60.0);
            });
            rebuilds.push(calls);
        }
        eprintln!("{key}: rebuilds {rebuilds:?}");
        let tiles = after.iter().filter(|k| !before.contains(k)).count();
        eprintln!("{key}: {tiles} tiles on screen that were not before the scroll");
        let rebuild = rebuilds.into_iter().min().unwrap();
        // About 1.5% over what each scene measures. The list: 18,637 for the scroll (89 rows
        // pass, each keeping a small preview of its cover) and 1,141 to rebuild. All games, ten
        // posters across: 25,894 for the scroll (about 190 posters pass) and 1,284 to rebuild
        // the 50 on screen.
        let (wheel_cap, rebuild_cap) = if key == "library-list" {
            (18_900, 1_160)
        } else {
            (26_300, 1_305)
        };
        if rebuild > rebuild_cap {
            over.push(format!("{key} rebuild budget: {rebuild} > {rebuild_cap}"));
        }
        if ops > wheel_cap {
            over.push(format!("{key} wheel budget: {ops} > {wheel_cap}"));
        }
        if key == "library-list" {
            rt.try_click("all-games-groups").unwrap();
            settle(&mut rt);
            assert!(rt.presented("library-all-games-grid").is_some());
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}

#[test]
#[ignore = "child process helper for bench_harness startup measurement"]
fn bench_startup_child() {
    std::thread::Builder::new()
        .name("v4-startup-child".into())
        .stack_size(64 << 20)
        .spawn(|| {
            let t_start = Instant::now();
            let mut s = AppState::for_host_pipe();
            let t_state = Instant::now();
            s.status = HostStatus::Connected;
            s.settings.onboarding_complete = Some(true);
            s.chrome.window_focused = true;
            s.games = make_library_games(60);
            s.recent_ids = s.games.iter().take(6).map(|g| g.id.clone()).collect();
            s.selected_game_id = s.games.first().map(|g| g.id.clone());
            s.bump_library_revision();
            let t_stub = Instant::now();
            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = Runtime::with_text(
                s,
                shell::view,
                (1920.0, 1080.0),
                Env::new(true, 1.0),
                text_sys,
            );
            as_window(&mut rt);
            rt.poll = Some(crate::poll_state);
            crate::setup_state(&mut rt.state, Arc::new(|| {}));
            let t_rt = Instant::now();
            rt.frame(0.0);
            let t_build = Instant::now();
            let gpu = Gpu::headless();
            let mut renderer = window_renderer(&gpu);
            let target = Offscreen::with_format(&gpu.device, 1920, 1080, renderer.format());
            let t_gpu = Instant::now();
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            let t_paint = Instant::now();
            let (ws_mb, priv_mb) = process_memory_mb();
            let detail = json!({
                "state_init_ms": round3((t_state - t_start).as_secs_f64() * 1000.0),
                "stub_apply_ms": round3((t_stub - t_state).as_secs_f64() * 1000.0),
                "runtime_setup_ms": round3((t_rt - t_stub).as_secs_f64() * 1000.0),
                "first_build_ms": round3((t_build - t_rt).as_secs_f64() * 1000.0),
                "gpu_init_ms": round3((t_gpu - t_build).as_secs_f64() * 1000.0),
                "first_paint_ms": round3((t_paint - t_gpu).as_secs_f64() * 1000.0),
                "first_frame_total_ms": round3((t_paint - t_start).as_secs_f64() * 1000.0),
                "working_set_mb": round3(ws_mb),
                "private_mb": round3(priv_mb),
            });
            println!("EXO_STARTUP_JSON:{detail}");
        })
        .expect("spawn startup child thread")
        .join()
        .expect("startup child thread");
}

#[test]
#[ignore = "runs headless v4 frame and startup benchmark and writes JSON to EXO_BENCH_OUT"]
fn run_v4_bench() {
    std::thread::Builder::new()
        .name("v4-bench".into())
        .stack_size(64 << 20)
        .spawn(|| {
            library_workload::check_allocations();
            let role_filter = std::env::var("EXO_BENCH_ROLE").unwrap_or_else(|_| "all".into());
            let scene_filter = std::env::var("EXO_BENCH_SCENE").ok();
            let frames = std::env::var("EXO_BENCH_FRAMES")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(200)
                .max(200);
            let startup_runs = std::env::var("EXO_BENCH_STARTUP_RUNS")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(5);
            let out_path = std::env::var_os("EXO_BENCH_OUT")
                .map(PathBuf::from)
                .unwrap_or_else(|| std::env::temp_dir().join("exo-v4-bench.json"));

            let startup = if startup_runs > 0 {
                measure_startup(startup_runs)
            } else {
                Value::Null
            };

            let gpu = Gpu::headless();
            let mut renderer = window_renderer(&gpu);
            let mut results = Vec::new();
            for scene in all_scenes() {
                if role_filter != "all" && scene.role != role_filter {
                    continue;
                }
                if let Some(ref f) = scene_filter
                    && !scene.name.contains(f.as_str())
                {
                    continue;
                }
                let entry = bench_scene(&gpu, &mut renderer, &scene, frames);
                eprintln!(
                    "[bench] {} ({:?}): build p50={}ms p99={}ms | paint p50={}ms p99={}ms | total max={}ms | allocs p50={} ops",
                    scene.name,
                    scene.size,
                    entry["build"]["median_ms"],
                    entry["build"]["p99_ms"],
                    entry["paint"]["median_ms"],
                    entry["paint"]["p99_ms"],
                    entry["total"]["max_ms"],
                    entry["allocs_per_frame"]["median_ops"],
                );
                results.push(entry);
            }

            let report = json!({
                "commit": git_head_short(),
                "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
                "role_filter": role_filter,
                "frames": frames,
                "startup": startup,
                "scenes": results,
            });

            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent).expect("create bench output dir");
            }
            let text = serde_json::to_string_pretty(&report).expect("serialize bench json");
            std::fs::write(&out_path, text).expect("write bench json");
            eprintln!("[bench] wrote {}", out_path.display());
        })
        .expect("spawn bench thread")
        .join()
        .expect("bench thread");
}

fn memory_snapshot(stage: &str, rt: &Runtime<AppState>, renderer: &Renderer) -> Value {
    let (ws_mb, priv_mb) = process_memory_mb();
    let lru = rt.state.images.borrow();
    let mb = |b: usize| round3(b as f64 / (1024.0 * 1024.0));
    let lru_total_mb = mb(lru.total_bytes());
    let lru_global_mb = mb(lru.room_bytes(CacheRoom::Global));
    let lru_library_mb = mb(lru.room_bytes(CacheRoom::Library));
    let lru_music_mb = mb(lru.room_bytes(CacheRoom::Music));
    let lru_captures_mb = mb(lru.room_bytes(CacheRoom::Captures));
    let lru_entries = lru.len();
    drop(lru);

    let layer_stats = renderer.layer_stats();
    let layer_mb = round3(layer_stats.bytes as f64 / (1024.0 * 1024.0));

    let atlas_pages = rt.text.atlas.page_count();
    let atlas_bytes: usize = (0..atlas_pages)
        .filter_map(|p| rt.text.atlas.page_data(p).map(<[u8]>::len))
        .sum();
    let atlas_mb = mb(atlas_bytes);
    let glyph_entries = rt.text.atlas.glyph_entries();

    let music_sections = rt.state.media.music_home_sections.len();
    let music_library = rt.state.media.music_library.len();
    let captures_items = rt
        .state
        .media
        .captures_ui
        .list
        .as_ref()
        .map_or(0, |l| l.items.len());

    eprintln!(
        "[mem] {:<26} priv={:>7.2}MB ws={:>7.2}MB | lru={:>6.2}MB (G={:.2} L={:.2} M={:.2} C={:.2} n={}) | gpu_layers={:>5.2}MB ({}) | atlas={:.2}MB ({}p/{}g) mus_sec={} cap={}",
        stage,
        priv_mb,
        ws_mb,
        lru_total_mb,
        lru_global_mb,
        lru_library_mb,
        lru_music_mb,
        lru_captures_mb,
        lru_entries,
        layer_mb,
        layer_stats.targets,
        atlas_mb,
        atlas_pages,
        glyph_entries,
        music_sections,
        captures_items,
    );

    json!({
        "stage": stage,
        "private_mb": round3(priv_mb),
        "working_set_mb": round3(ws_mb),
        "image_lru": {
            "entries": lru_entries,
            "total_mb": lru_total_mb,
            "global_mb": lru_global_mb,
            "library_mb": lru_library_mb,
            "music_mb": lru_music_mb,
            "captures_mb": lru_captures_mb,
        },
        "gpu_layers": {
            "targets": layer_stats.targets,
            "mb": layer_mb,
        },
        "glyph_atlas": {
            "pages": atlas_pages,
            "glyphs": glyph_entries,
            "mb": atlas_mb,
        },
        "music": {
            "home_sections": music_sections,
            "library_items": music_library,
            "has_current_art": rt.state.media.current_art.is_some(),
        },
        "captures": {
            "items": captures_items,
        },
    })
}

#[test]
#[ignore = "measures headless room-tour memory before/after visiting all rooms and returning"]
fn bench_memory_tour() {
    std::thread::Builder::new()
        .name("v4-memory-tour".into())
        .stack_size(64 << 20)
        .spawn(|| {
            let gpu = Gpu::headless();
            let mut renderer = window_renderer(&gpu);
            let target = Offscreen::with_format(&gpu.device, 1920, 1080, renderer.format());
            let mut stages = Vec::new();
            let (ws0, priv0) = process_memory_mb();
            eprintln!(
                "[mem] {:<26} priv={:>7.2}MB ws={:>7.2}MB",
                "0_gpu_init", priv0, ws0
            );
            stages.push(json!({
                "stage": "0_gpu_init",
                "private_mb": round3(priv0),
                "working_set_mb": round3(ws0),
            }));

            let mut s = AppState::for_host_pipe();
            s.status = HostStatus::Connected;
            s.settings.onboarding_complete = Some(true);
            s.chrome.window_focused = true;
            s.games = make_library_games(80);
            s.recent_ids = s.games.iter().take(8).map(|g| g.id.clone()).collect();
            s.selected_game_id = s.games.first().map(|g| g.id.clone());
            s.bump_library_revision();

            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = Runtime::with_text(
                s,
                shell::view,
                (1920.0, 1080.0),
                Env::new(true, 1.0),
                text_sys,
            );
            as_window(&mut rt);
            rt.poll = Some(crate::poll_state);
            crate::setup_state(&mut rt.state, Arc::new(|| {}));

            for (i, g) in rt.state.games.iter().take(36).enumerate() {
                if let Some(url) = g.cover_url.as_deref() {
                    let img = rt.state.image_cache.as_ref().expect("image_cache").rgba(
                        240,
                        360,
                        synthetic_rgba(240, 360, i),
                    );
                    let _ = img.wait();
                    let d = bucket_dim(256.0);
                    rt.state.images.borrow_mut().insert(
                        format!("rem:{}@{d:.0}", canonical_cache_key(url)),
                        Some(img),
                        CacheRoom::Library,
                        d,
                        1.0,
                    );
                }
                if i < 6
                    && let Some(url) = g.hero_url.as_deref()
                {
                    let img = rt.state.image_cache.as_ref().expect("image_cache").rgba(
                        1280,
                        480,
                        synthetic_rgba(1280, 480, i + 100),
                    );
                    let _ = img.wait();
                    let d = bucket_dim(1920.0);
                    rt.state.images.borrow_mut().insert(
                        format!("rem:{}@{d:.0}", canonical_cache_key(url)),
                        Some(img),
                        CacheRoom::Library,
                        d,
                        1.0,
                    );
                }
            }

            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            stages.push(memory_snapshot("1_startup_library", &rt, &renderer));

            let mut music_seed = scene_music_immersive();
            rt.state.media.music_room_state = music_seed.media.music_room_state.clone();
            rt.state.media.music_home_sections =
                std::mem::take(&mut music_seed.media.music_home_sections);
            rt.state.media.music_recent = std::mem::take(&mut music_seed.media.music_recent);
            rt.state.media.music_library = std::mem::take(&mut music_seed.media.music_library);
            rt.state.media.playback = music_seed.media.playback.take();
            rt.state.media.music_track_uri = std::mem::take(&mut music_seed.media.music_track_uri);
            rt.state.media.music_lyrics_uri =
                std::mem::take(&mut music_seed.media.music_lyrics_uri);
            rt.state.media.music_lyrics_synced = music_seed.media.music_lyrics_synced;
            rt.state.media.music_lyrics_lines =
                std::mem::take(&mut music_seed.media.music_lyrics_lines);
            rt.state.switch_room(Room::Music);
            for i in 0..48 {
                let url = format!("https://i.scdn.co/image/mem-tour-music-{i}");
                let img = rt.state.image_cache.as_ref().expect("image_cache").rgba(
                    480,
                    480,
                    synthetic_rgba(480, 480, i + 200),
                );
                let _ = img.wait();
                let d = bucket_dim(360.0);
                let room = rt.state.current_cache_room();
                rt.state.images.borrow_mut().insert(
                    format!("rem:{}@{d:.0}", canonical_cache_key(&url)),
                    Some(img),
                    room,
                    d,
                    1.0,
                );
            }
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            rt.state.media.music_immersion = true;
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            rt.state.media.music_immersion = false;
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            stages.push(memory_snapshot("2_visit_music", &rt, &renderer));

            rt.state.switch_room(Room::Discord);
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            stages.push(memory_snapshot("3_visit_discord", &rt, &renderer));

            let mut cap_seed = seed_captures_state(36);
            rt.state.media.capture_status = cap_seed.media.capture_status.take();
            rt.state.media.captures_ui.list = cap_seed.media.captures_ui.list.take();
            let cap_room = CacheRoom::Captures;
            for i in 0..36 {
                let img = rt.state.image_cache.as_ref().expect("image_cache").rgba(
                    320,
                    180,
                    synthetic_rgba(320, 180, i + 500),
                );
                let _ = img.wait();
                rt.state.images.borrow_mut().insert(
                    format!("cap:{:016x}:tile", 0x00c0_ffee_u64 + i as u64),
                    Some(img),
                    cap_room,
                    320.0,
                    1.0,
                );
            }
            let full_shot = rt.state.image_cache.as_ref().expect("image_cache").rgba(
                1920,
                1080,
                synthetic_rgba(1920, 1080, 999),
            );
            let _ = full_shot.wait();
            rt.state.images.borrow_mut().insert(
                "cap:fullshot-0".into(),
                Some(full_shot),
                cap_room,
                1920.0,
                1.0,
            );
            rt.state.switch_room(Room::Library);
            rt.state.media.captures_ui.open = true;
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            stages.push(memory_snapshot("4_visit_captures", &rt, &renderer));

            rt.state.close_captures();
            rt.state.switch_room(Room::Library);
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            stages.push(memory_snapshot("5_return_library_imm", &rt, &renderer));

            rt.frame(35.0);
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            stages.push(memory_snapshot("6_return_library_35s", &rt, &renderer));

            let mut dummy_tx = rune::Tx::default();
            let _ = rt.state.on_rest(&mut dummy_tx);
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (1920, 1080));
            stages.push(memory_snapshot("7_return_library_rest", &rt, &renderer));

            if let Ok(out) = std::env::var("EXO_MEM_OUT") {
                let text = serde_json::to_string_pretty(&json!({
                    "commit": git_head_short(),
                    "stages": stages,
                }))
                .expect("serialize mem json");
                std::fs::write(out, text).expect("write mem json");
            }
        })
        .expect("spawn mem tour thread")
        .join()
        .expect("mem tour thread");
}

#[test]
#[ignore = "measures 2560x1440 full room tour (Library, Game, Music, Discord, Captures, Settings, Library)"]
fn bench_memory_tour_1440() {
    std::thread::Builder::new()
        .name("v5-memory-tour-1440".into())
        .stack_size(64 << 20)
        .spawn(|| {
            let scale: f32 = std::env::var("EXO_MEM_SCALE")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1.0);
            let policy = match std::env::var("EXO_GPU_POLICY").as_deref() {
                Ok("memory") => rune::GpuMemoryPolicy::MemoryUsage,
                Ok("perf") => rune::GpuMemoryPolicy::Performance,
                Ok("manual4") => rune::GpuMemoryPolicy::Manual {
                    block_size: (2 << 20)..(4 << 20),
                },
                _ => rune::GpuMemoryPolicy::Manual {
                    block_size: (512 << 10)..(2 << 20),
                },
            };
            rune::set_gpu_memory_policy(policy);
            let (pw, ph) = (2560u32, 1440u32);
            let (lw, lh) = (pw as f32 / scale, ph as f32 / scale);

            let gpu = Gpu::headless();
            let mut renderer = window_renderer(&gpu);
            let target = Offscreen::with_format(&gpu.device, pw, ph, renderer.format());
            let (ws0, priv0) = process_memory_mb();
            eprintln!(
                "[mem1440] {:<26} priv={:>7.2}MB ws={:>7.2}MB",
                "0_gpu_init_1440", priv0, ws0
            );

            let mut stages = Vec::new();
            stages.push(json!({
                "stage": "0_gpu_init_1440",
                "private_mb": round3(priv0),
                "working_set_mb": round3(ws0),
            }));

            let mut s = AppState::for_host_pipe();
            s.status = HostStatus::Connected;
            s.settings.onboarding_complete = Some(true);
            s.chrome.window_focused = true;
            s.games = make_library_games(120);
            for (i, g) in s.games.iter_mut().enumerate() {
                g.cover_url = Some(format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg", 10000 + i));
                if i < 12 {
                    g.hero_url = Some(format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/library_hero.jpg", 10000 + i));
                }
            }
            s.recent_ids = s.games.iter().take(10).map(|g| g.id.clone()).collect();
            s.selected_game_id = s.games.first().map(|g| g.id.clone());
            s.bump_library_revision();

            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt =
                Runtime::with_text(s, shell::view, (lw, lh), Env::new(true, scale), text_sys);
            as_window(&mut rt);
            rt.poll = Some(crate::poll_state);
            crate::setup_state(&mut rt.state, Arc::new(|| {}));
            rt.state.sync_budget_for_scale(scale);
            let seed_library_art = |rt: &mut Runtime<AppState>| {
                for (i, g) in rt.state.games.iter().take(24).enumerate() {
                    if let Some(url) = g.cover_url.as_deref() {
                        let d_sm = bucket_dim(48.0);
                        let px_sm = ((d_sm * scale).round() as u32).min(128);
                        let img = rt.state.image_cache.as_ref().unwrap().rgba(
                            px_sm * 2 / 3,
                            px_sm,
                            synthetic_rgba(px_sm * 2 / 3, px_sm, i),
                        );
                        let _ = img.wait();
                        rt.state.images.borrow_mut().insert(
                            format!("rem:{}@{d_sm:.0}", canonical_cache_key(url)),
                            Some(img),
                            CacheRoom::Library,
                            d_sm,
                            scale,
                        );
                    }
                    if i < 10
                        && let Some(url) = g.cover_url.as_deref()
                    {
                        let d_jp = bucket_dim(220.0);
                        let px_jp = ((d_jp * scale).round() as u32).min(384);
                        let img = rt.state.image_cache.as_ref().unwrap().rgba(
                            px_jp * 2 / 3,
                            px_jp,
                            synthetic_rgba(px_jp * 2 / 3, px_jp, i + 40),
                        );
                        let _ = img.wait();
                        rt.state.images.borrow_mut().insert(
                            format!("rem:{}@{d_jp:.0}", canonical_cache_key(url)),
                            Some(img),
                            CacheRoom::Library,
                            d_jp,
                            scale,
                        );
                    }
                    if i < 4
                        && let Some(url) = g.hero_url.as_deref()
                    {
                        let hero_slot_w = lw;
                        let d_h = AppState::hero_physical_dim(hero_slot_w, scale);
                        let hw = (d_h.round() as u32).min(2048);
                        let hh = ((hw as f32 * 0.5625).round() as u32).min(1152);
                        let img = rt.state.image_cache.as_ref().unwrap().rgba(
                            hw,
                            hh,
                            synthetic_rgba(hw, hh, i + 100),
                        );
                        let _ = img.wait();
                        rt.state.images.borrow_mut().insert(
                            format!("rem:{}@{d_h:.0}", canonical_cache_key(url)),
                            Some(img),
                            CacheRoom::Library,
                            d_h,
                            1.0,
                        );
                    }
                }
            };
            seed_library_art(&mut rt);
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
            stages.push(memory_snapshot("1_startup_library", &rt, &renderer));

            rt.rest();
            let mut idle_tx = rune::Tx::default();
            let _ = rt.state.on_rest(&mut idle_tx);
            stages.push(memory_snapshot("1b_library_home_idle", &rt, &renderer));
            seed_library_art(&mut rt);
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));

            let second_id = rt.state.games[1].id.clone();
            rt.state.select_game_in_library(&second_id, None);
            rt.state.start_new_folder(Some(second_id.clone()), None);
            rt.state.lib.folder_name_edit.text = "RPG".into();
            rt.state.lib.folder_name_edit.sync_invariants();
            rt.state.commit_folder_edit();
            if let Some(fid) = rt.state.library_folders().first().map(|f| f.id.clone()) {
                let extra: Vec<String> = rt
                    .state
                    .games
                    .iter()
                    .skip(2)
                    .take(3)
                    .map(|g| g.id.clone())
                    .collect();
                for id in extra {
                    rt.state.move_game_to_folder(&id, &fid);
                }
                rt.state.set_folder_collapsed(&fid, false);
            }
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
            stages.push(memory_snapshot("2_visit_game_page", &rt, &renderer));

            // 3. Music (Home + Immersive)
            if std::env::var("EXO_SKIP_MUSIC").is_err() {
                let mut music_seed = scene_music_immersive();
                rt.state.media.music_room_state = music_seed.media.music_room_state.clone();
                rt.state.media.music_home_sections =
                    std::mem::take(&mut music_seed.media.music_home_sections);
                rt.state.media.music_recent = std::mem::take(&mut music_seed.media.music_recent);
                rt.state.media.music_library = std::mem::take(&mut music_seed.media.music_library);
                rt.state.media.playback = music_seed.media.playback.take();
                rt.state.media.music_track_uri =
                    std::mem::take(&mut music_seed.media.music_track_uri);
                rt.state.media.music_lyrics_uri =
                    std::mem::take(&mut music_seed.media.music_lyrics_uri);
                rt.state.media.music_lyrics_synced = music_seed.media.music_lyrics_synced;
                rt.state.media.music_lyrics_lines =
                    std::mem::take(&mut music_seed.media.music_lyrics_lines);
                drop(music_seed);
                rt.state.switch_room(Room::Music);
                for i in 0..48 {
                    let url = format!("https://i.scdn.co/image/mem-tour-music-{i}");
                    let side = ((360.0 * scale).round() as u32).min(540);
                    let img = rt.state.image_cache.as_ref().unwrap().rgba(
                        side,
                        side,
                        synthetic_rgba(side, side, i + 200),
                    );
                    let _ = img.wait();
                    let d = bucket_dim(360.0);
                    rt.state.images.borrow_mut().insert(
                        format!("rem:{}@{d:.0}", canonical_cache_key(&url)),
                        Some(img),
                        CacheRoom::Music,
                        d,
                        scale,
                    );
                }
                settle(&mut rt);
                paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
                rt.state.media.music_immersion = true;
                settle(&mut rt);
                paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
                rt.state.media.music_immersion = false;
                settle(&mut rt);
                paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
                stages.push(memory_snapshot("3_visit_music", &rt, &renderer));
            }

            // 4. Discord
            rt.state.switch_room(Room::Discord);
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
            stages.push(memory_snapshot("4_visit_discord", &rt, &renderer));

            // 5. Captures
            let mut cap_seed = seed_captures_state(36);
            rt.state.media.capture_status = cap_seed.media.capture_status.take();
            rt.state.media.captures_ui.list = cap_seed.media.captures_ui.list.take();
            for i in 0..36 {
                let img = rt.state.image_cache.as_ref().unwrap().rgba(480, 270, synthetic_rgba(480, 270, i + 500));
                let _ = img.wait();
                rt.state.images.borrow_mut().insert(
                    format!("cap:{:016x}:tile", 0x00c0_ffee_u64 + i as u64),
                    Some(img),
                    CacheRoom::Captures,
                    480.0,
                    scale,
                );
            }
            let full_shot = rt.state.image_cache.as_ref().unwrap().rgba(1920, 1080, synthetic_rgba(1920, 1080, 999));
            let _ = full_shot.wait();
            rt.state.images.borrow_mut().insert(
                "cap:fullshot-0".into(),
                Some(full_shot),
                CacheRoom::Captures,
                1920.0,
                scale,
            );
            rt.state.switch_room(Room::Library);
            rt.state.media.captures_ui.open = true;
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
            stages.push(memory_snapshot("5_visit_captures", &rt, &renderer));
            rt.state.close_captures();

            // 6. Settings
            rt.state.open_settings();
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
            stages.push(memory_snapshot("6_visit_settings", &rt, &renderer));
            rt.state.hide_settings();

            // 7. Return to Library
            rt.state.switch_room(Room::Library);
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
            stages.push(memory_snapshot("7_return_library_imm", &rt, &renderer));

            // 8. Prune inactive rooms after 60s idle
            rt.frame(60.0);
            settle(&mut rt);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (pw, ph));
            stages.push(memory_snapshot("8_return_library_60s", &rt, &renderer));

            // 9. Rune runtime rest + app on_rest
            rt.rest();
            let mut dummy_tx = rune::Tx::default();
            let _ = rt.state.on_rest(&mut dummy_tx);
            stages.push(memory_snapshot("9_after_rt_and_app_rest", &rt, &renderer));

            if let Ok(out) = std::env::var("EXO_MEM_OUT") {
                let text = serde_json::to_string_pretty(&json!({
                    "commit": git_head_short(),
                    "scale": scale,
                    "stages": stages,
                }))
                .expect("serialize mem json");
                std::fs::write(out, text).expect("write mem json");
            }
        })
        .expect("spawn mem tour 1440 thread")
        .join()
        .expect("mem tour 1440 thread");
}

#[test]
#[ignore = "measures animation frame budgets at 2560x1440"]
fn bench_motion_frame_budget_1440() {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            let gpu = Gpu::headless();
            let mut renderer = window_renderer(&gpu);
            let (w, h) = (2560u32, 1440u32);
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());

            let measure_anim = |label: &str,
                                rt: &mut Runtime<AppState>,
                                renderer: &mut Renderer,
                                t0: &mut f64,
                                trigger: &mut dyn FnMut(&mut Runtime<AppState>)|
             -> (f64, f64, usize) {
                trigger(rt);
                let mut worst_ms = 0.0_f64;
                let mut p50_samples = Vec::with_capacity(24);
                for _ in 0..24 {
                    *t0 += 1.0 / 60.0;
                    let start = Instant::now();
                    let _ = rt.frame(*t0);
                    paint_frame(&gpu, renderer, &target, rt, (w, h));
                    let ms = start.elapsed().as_secs_f64() * 1000.0;
                    if ms > worst_ms {
                        worst_ms = ms;
                    }
                    p50_samples.push(ms);
                }
                for _ in 0..30 {
                    *t0 += 1.0 / 60.0;
                    let _ = rt.frame(*t0);
                }
                let mut idle_active = 0usize;
                for _ in 0..30 {
                    *t0 += 1.0 / 60.0;
                    if rt.frame(*t0) {
                        idle_active += 1;
                    }
                }
                p50_samples.sort_by(|a, b| a.total_cmp(b));
                let p50 = p50_samples[p50_samples.len() / 2];
                eprintln!(
                    "[motion-1440] {label:32} p50={p50:5.2}ms worst={worst_ms:5.2}ms idle_active={idle_active}"
                );
                (p50, worst_ms, idle_active)
            };

            let mut t = 0.0_f64;
            let mut rt = Runtime::new(
                scene_library_home(),
                crate::shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            rt.frame(t);
            rt.settle_all();
            t += 1.0 / 60.0;
            rt.frame(t);
            paint_frame(&gpu, &mut renderer, &target, &mut rt, (w, h));

            let gid0 = rt.state.games[0].id.clone();
            let gid1 = rt.state.games[1].id.clone();
            let mut results = Vec::new();
            results.push((
                "library_selection_pill",
                measure_anim("library_selection_pill", &mut rt, &mut renderer, &mut t, &mut |r| {
                    r.state.selected_game_id = Some(gid1.clone());
                }),
            ));
            results.push((
                "library_pane_crossfade",
                measure_anim("library_pane_crossfade", &mut rt, &mut renderer, &mut t, &mut |r| {
                    let id = gid0.clone();
                    r.update(move |s, tx| {
                        s.select_game_in_library(&id, Some(tx));
                        s.game_props = Some(crate::game_actions::demo_game_properties());
                    });
                }),
            ));
            results.push((
                "library_folder_toggle",
                measure_anim("library_folder_toggle", &mut rt, &mut renderer, &mut t, &mut |r| {
                    if r.state.library_folders().is_empty() {
                        r.state.start_new_folder(Some(gid0.clone()), None);
                        r.state.lib.folder_name_edit.text = "RPG".into();
                        r.state.lib.folder_name_edit.sync_invariants();
                        r.state.commit_folder_edit();
                    }
                    if let Some(fid) = r.state.library_folders().first().map(|f| f.id.clone()) {
                        r.state.toggle_folder_collapsed(&fid);
                    }
                }),
            ));
            {
                let mut arrow_state = seed_library_state(200, false);
                arrow_state.game_props = Some(crate::game_actions::demo_game_properties());
                let mut arrow_rt = Runtime::new(
                    arrow_state,
                    crate::shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                );
                let mut at = 0.0_f64;
                arrow_rt.frame(at);
                arrow_rt.settle_all();
                at += 1.0 / 60.0;
                arrow_rt.frame(at);
                paint_frame(&gpu, &mut renderer, &target, &mut arrow_rt, (w, h));
                let mut worst_ms = 0.0_f64;
                let mut p50_samples = Vec::with_capacity(60);
                let down = rune::KeyEvent {
                    key: rune::Key::Down,
                    mods: rune::Mods::default(),
                };
                for _ in 0..60 {
                    at += 1.0 / 60.0;
                    let start = Instant::now();
                    arrow_rt.update(|s, tx| {
                        let _ = crate::library_state::handle_library_key(s, &down, tx);
                        s.tick_library_with_tx(at, Some(tx));
                    });
                    let _ = arrow_rt.frame(at);
                    paint_frame(&gpu, &mut renderer, &target, &mut arrow_rt, (w, h));
                    let ms = start.elapsed().as_secs_f64() * 1000.0;
                    if ms > worst_ms {
                        worst_ms = ms;
                    }
                    p50_samples.push(ms);
                }
                at += 0.2;
                arrow_rt.update(|s, tx| {
                    s.tick_library_with_tx(at, Some(tx));
                    s.game_props = Some(crate::game_actions::demo_game_properties());
                });
                for _ in 0..90 {
                    at += 1.0 / 60.0;
                    let _ = arrow_rt.frame(at);
                }
                let mut idle_active = 0usize;
                for _ in 0..30 {
                    at += 1.0 / 60.0;
                    if arrow_rt.frame(at) {
                        idle_active += 1;
                    }
                }
                p50_samples.sort_by(|a, b| a.total_cmp(b));
                let p50 = p50_samples[p50_samples.len() / 2];
                eprintln!(
                    "[motion-1440] {:32} p50={p50:5.2}ms worst={worst_ms:5.2}ms idle_active={idle_active}",
                    "library_fast_arrow_200_rows"
                );
                results.push(("library_fast_arrow_200_rows", (p50, worst_ms, idle_active)));
            }
            results.push((
                "downloads_drawer_open",
                measure_anim("downloads_drawer_open", &mut rt, &mut renderer, &mut t, &mut |r| {
                    r.state.downloads.open = true;
                    r.state.downloads.list = Some(DownloadsList::default());
                }),
            ));
            results.push((
                "downloads_drawer_close",
                measure_anim("downloads_drawer_close", &mut rt, &mut renderer, &mut t, &mut |r| {
                    r.state.close_downloads();
                }),
            ));

            // Captures tabs + tile selection
            let mut cap_rt = Runtime::new(
                seed_captures_state(36),
                crate::shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            let mut ct = 0.0_f64;
            cap_rt.frame(ct);
            cap_rt.settle_all();
            ct += 1.0 / 60.0;
            cap_rt.frame(ct);
            paint_frame(&gpu, &mut renderer, &target, &mut cap_rt, (w, h));
            results.push((
                "captures_tab_pill_slide",
                measure_anim("captures_tab_pill_slide", &mut cap_rt, &mut renderer, &mut ct, &mut |r| {
                    r.state.captures_set_tab("clips");
                }),
            ));
            let next_cap = cap_rt
                .state
                .media
                .captures_ui
                .list
                .as_ref()
                .and_then(|l| l.items.get(1))
                .map(|i| i.id.clone())
                .unwrap_or_default();
            results.push((
                "captures_hero_crossfade",
                measure_anim("captures_hero_crossfade", &mut cap_rt, &mut renderer, &mut ct, &mut |r| {
                    r.state.capture_select(&next_cap);
                }),
            ));

            rt.state.settings.reduce_motion = true;
            results.push((
                "reduced_motion_game_select",
                measure_anim("reduced_motion_game_select", &mut rt, &mut renderer, &mut t, &mut |r| {
                    let id = gid0.clone();
                    r.update(move |s, tx| {
                        s.select_game_in_library(&id, Some(tx));
                        s.game_props = Some(crate::game_actions::demo_game_properties());
                    });
                }),
            ));

            for (name, (_p50, worst, idle)) in &results {
                assert_eq!(*idle, 0, "{name} must have 0 idle frames at rest, got {idle}");
                eprintln!("[motion-1440-summary] {name:32} worst={worst:.2}ms idle={idle}");
            }
        })
        .expect("spawn motion budget thread")
        .join()
        .expect("motion budget thread");
}

#[test]
fn bar_progress_only_rebuilds_the_seek_rail() {
    use crate::music::MINI_BUILDS;
    let mut s = scene_shell_bar_playing();
    s.settings.reduce_motion = true;
    let mut rt = exo_kit::proof::Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.frame(1.0 / 60.0);
    let start = rt.presented("mini-seek/thumb").unwrap().0;
    MINI_BUILDS.set([0; 6]);
    rt.update(|s, _| s.media.playback.as_mut().unwrap().position_ms = Some(142_000));
    settle(&mut rt);
    let [names, time, capsule, transport, volume, seek] = MINI_BUILDS.get();
    assert_eq!([names, time, capsule, transport, volume], [0; 5]);
    assert!(seek > 0 && rt.presented("mini-seek/thumb").unwrap().0[0] > start[0]);

    rt.update(|s, _| s.media.playback.as_mut().unwrap().status = "paused".into());
    settle(&mut rt);
    assert!(rt.presented("mini-volume").is_some());
    assert!(rt.presented("mini-seek/bar").unwrap().0[2] >= 200.0);
    MINI_BUILDS.set([0; 6]);
    rt.update(|s, _| {
        s.answers.stage(
            "music-volume",
            exo_kit::Answer::failed("Volume", "No device"),
        )
    });
    settle(&mut rt);
    let [names, time, capsule, transport, volume, _] = MINI_BUILDS.get();
    assert_eq!([names, time, capsule, transport], [0; 4]);
    assert!(volume > 0);
}
