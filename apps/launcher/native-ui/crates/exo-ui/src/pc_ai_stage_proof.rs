use crate::hw_sensors::LiveTelemetrySample;
use crate::image_cache::{CacheRoom, bucket_dim};
use crate::pc_state::{AutoTuneStageStatus, PcPartMenu, compute_initial_auto_tune_stages};
use crate::shell;
use crate::state::{AppState, HostStatus, Room};
use exo_kit::proof::{Proof, out_dir, settle};
use exo_rpc::{Game, remote_art};
use rune::{ImageCache, Runtime};

const SIZES: [(u32, u32); 2] = [(1280, 800), (1920, 1080)];

const SHADER_GAMES: [(&str, &str, u32, f64); 10] = [
    ("demo:cyberpunk", "Cyberpunk 2077", 1_091_500, 140.0),
    ("demo:elden", "Elden Ring", 1_245_620, 260.0),
    ("demo:rdr2", "Red Dead Redemption 2", 1_174_180, 610.0),
    ("demo:witcher", "The Witcher 3", 292_030, 900.0),
    ("demo:cs2", "Counter-Strike 2", 730, 70.0),
    ("demo:sekiro", "Sekiro: Shadows Die Twice", 814_380, 45.0),
    ("demo:apex", "Apex Legends", 1_172_470, 420.0),
    ("demo:ghost", "Ghost of Tsushima", 2_215_430, 1500.0),
    ("demo:gow", "God of War", 1_593_500, 380.0),
    ("demo:hogwarts", "Hogwarts Legacy", 990_080, 720.0),
];

fn synthetic_cover(seed: usize) -> Vec<u8> {
    let (w, h) = (300_u32, 450_u32);
    let base = [
        [96, 62, 40],
        [38, 74, 96],
        [84, 40, 92],
        [40, 90, 62],
        [110, 90, 44],
    ][seed % 5];
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let ty = y as f32 / h as f32;
        for x in 0..w {
            let tx = x as f32 / w as f32;
            let glow = (1.0 - ((tx - 0.62).powi(2) + (ty - 0.3).powi(2)).sqrt() * 1.7).max(0.0);
            let band = ((tx * 5.0 + ty * 3.0 + seed as f32).sin() * 0.5 + 0.5) * 22.0;
            for c in base {
                rgba.push((c as f32 * (1.15 - ty) + glow * 130.0 + band).min(255.0) as u8);
            }
            rgba.push(255);
        }
    }
    rgba
}

fn cover_pixels(cache: &ImageCache, seed: usize, appid: u32) -> rune::Image {
    let installed = std::env::var_os("LOCALAPPDATA")
        .map(|root| {
            std::path::PathBuf::from(root)
                .join("ExoLauncher")
                .join("covers")
                .join(format!("{appid}_2x.jpg"))
        })
        .and_then(|path| image::open(path).ok())
        .map(|art| {
            art.resize_exact(300, 450, image::imageops::FilterType::Triangle)
                .to_rgba8()
                .into_raw()
        });
    let image = cache.rgba(300, 450, installed.unwrap_or_else(|| synthetic_cover(seed)));
    let _ = image.wait();
    image
}

fn with_art(s: &mut AppState) {
    let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 128 << 20);
    for (i, (id, title, appid, _)) in SHADER_GAMES.iter().enumerate() {
        let url = format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{appid}/library_600x900_2x.jpg"
        );
        s.games.retain(|g| g.id != *id);
        s.games.push(Game {
            id: (*id).into(),
            title: (*title).into(),
            cover_url: Some(url.clone()),
            installed: true,
            ..Default::default()
        });
        let art = cover_pixels(&cache, i, *appid);
        for request in [256.0_f32, 480.0] {
            let dim = bucket_dim(request);
            let key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(&url));
            s.images
                .borrow_mut()
                .insert(key, Some(art.clone()), CacheRoom::Library, dim, 1.0);
        }
    }
    s.image_cache = Some(cache);
    for (id, ..) in SHADER_GAMES {
        let game = s.games.iter().find(|g| g.id == id).expect("proof game");
        assert!(
            s.cover_image(game, 1.0).is_some(),
            "{id} has no art: {:?}",
            game.portrait_art_candidates()
        );
    }
}

fn shader_snapshot(s: &mut AppState) {
    let games = SHADER_GAMES
        .iter()
        .map(
            |(id, title, _, seconds)| crate::shaders_board::ShaderSnapshotGame {
                id: (*id).into(),
                name: (*title).into(),
                status_text: Some("Ready to compile".into()),
                in_add_all_ready: true,
                estimate: Some(crate::shaders_board::ShaderEstimateInfo {
                    seconds: *seconds,
                    low_seconds: None,
                    learned: false,
                }),
                ..Default::default()
            },
        )
        .collect();
    s.apply_shaders_snapshot(
        &crate::shaders_board::ShaderSnapshot {
            rev: 0,
            status: Some("idle".into()),
            games: Some(games),
            ..Default::default()
        },
        None,
    );
}

fn sample(i: u32) -> LiveTelemetrySample {
    let wave = (f64::from(i) * 0.22).sin();
    LiveTelemetrySample {
        cpu_load_pct: Some(41.0 + wave * 11.0),
        cpu_temp_c: Some(54.0),
        cpu_clock_ghz: Some(4.62),
        gpu_load_pct: Some(52.0 + wave * 14.0),
        gpu_temp_c: Some(35.0),
        gpu_vram_used_gb: Some(2.4),
        gpu_vram_total_gb: Some(8.0),
        gpu_power_w: Some(30.0),
        gpu_power_limit_w: Some(220.0),
        gpu_clock_mhz: Some(1425),
        gpu_fan_rpm: Some(0),
        mem_used_gb: Some(5.7 + wave * 0.5),
        mem_total_gb: Some(16.0),
        mem_top_app: Some(("Chrome".into(), 1.8)),
        drive_free_gb: Some(483.0),
        drive_total_gb: Some(1843.0),
        drive_temp_c: Some(41.0),
        drive_read_mbs: Some(24.0 + wave.abs() * 40.0),
        drive_write_mbs: Some(6.0),
        net_down_mbps: Some(5.0 + wave * 2.0),
        net_up_mbps: Some(1.2),
        net_link_mbps: Some(1000.0),
        net_gateway_ms: Some(1.0),
        display_width: Some(1920),
        display_height: Some(1080),
        display_hz: Some(165),
        display_hdr: Some(false),
        fps: None,
        fps_low1: None,
    }
}

fn last_sample() -> LiveTelemetrySample {
    LiveTelemetrySample {
        cpu_load_pct: Some(41.0),
        gpu_load_pct: Some(52.0),
        mem_used_gb: Some(5.7),
        net_down_mbps: Some(5.0),
        ..sample(0)
    }
}

fn health_item(key: &str, label: &str, detail: &str, applied: bool) -> exo_rpc::PcHealthItem {
    exo_rpc::PcHealthItem {
        key: key.into(),
        label: label.into(),
        detail: detail.into(),
        applied,
        can_undo: applied,
        ..Default::default()
    }
}

fn audit(link_issue: bool) -> exo_sensors::adaptive::HardwareAudit {
    use exo_sensors::sentinel::{SentinelFinding, SentinelKind, SentinelSeverity};
    exo_sensors::adaptive::HardwareAudit {
        audit_duration_ms: 4.0,
        smbios: Some(exo_sensors::smbios::SmbiosReport {
            cpu_cores: Some(6),
            cpu_threads: Some(12),
            cpu_max_mhz: Some(4650),
            dimms: (0..2)
                .map(|i| exo_sensors::smbios::DimmInfo {
                    size_mb: 8192,
                    speed_mts: 3600,
                    configured_mts: 3600,
                    form_factor: 0x09,
                    memory_type: "DDR4".into(),
                    device_locator: format!("DIMM_{}2", if i == 0 { "A" } else { "B" }),
                    bank_locator: format!("Channel {}", if i == 0 { "A" } else { "B" }),
                })
                .collect(),
            ..Default::default()
        }),
        gpu: None,
        drives: Vec::new(),
        stability_24h: Default::default(),
        pawnio: exo_sensors::pawnio_imc::PawnIoStatus {
            installed: false,
            dll_loadable: false,
            note: String::new(),
            timings: None,
        },
        findings: if link_issue {
            vec![SentinelFinding {
                kind: SentinelKind::PcieLinkDrop,
                severity: SentinelSeverity::Warning,
                title: "Running below its top speed under load".into(),
                detail: String::new(),
                fix_hint: "Reseat the graphics card in the top slot, then check that the BIOS has the slot set to Auto.".into(),
            }]
        } else {
            Vec::new()
        },
    }
}

fn home() -> AppState {
    let mut s = AppState::default();
    s.switch_room(Room::ExoAi);
    s.pc.hw_sensors_ui.live.disable_os_sampler = true;
    with_art(&mut s);
    shader_snapshot(&mut s);
    s.pc.system_about = Some(exo_rpc::SystemAbout {
        processor: Some("AMD Ryzen 5 5600X".into()),
        graphics: Some("NVIDIA GeForce RTX 3070".into()),
        memory_gb: Some(16.0),
        memory_type: Some("DDR4".into()),
        motherboard: Some("ASUS TUF GAMING B550-PLUS WIFI II".into()),
        bios: Some("3607".into()),
        bios_date: Some("2024-03-22".into()),
        secure_boot: Some(true),
        tpm: Some("2.0".into()),
        memory_integrity: Some(false),
        network: Some("Ethernet".into()),
        network_adapter: Some("Intel Ethernet Controller I225-V".into()),
        network_mbps: Some(1000.0),
        windows: Some("Windows 11 Pro".into()),
        windows_version: Some("25H2".into()),
        ..Default::default()
    });
    if let Some(ref mut profile) = s.pc.gpu_profile {
        profile.gpu = Some("RTX 3070".into());
        profile.can_undo = true;
        profile.status = "applied".into();
    }
    s.pc.gpu_driver = None;
    s.pc.drivers_state = Some(exo_rpc::DriversState {
        ok: true,
        ..Default::default()
    });
    s.pc.auto_tune = Some(exo_rpc::AutoTuneState {
        ok: true,
        parts: vec![
            exo_rpc::TunePart {
                id: "nvidia".into(),
                state: "ready".into(),
                minutes: 15.0,
                ..Default::default()
            },
            exo_rpc::TunePart {
                id: "ryzen".into(),
                state: "ready".into(),
                minutes: 78.0,
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    s.pc.health = Some(exo_rpc::PcHealth {
        ok: true,
        items: vec![
            health_item("network", "Network", "DNS, adapter and game priority", true),
            health_item(
                "net-adapter",
                "Network adapter",
                "Power saving off, so the adapter answers right away",
                true,
            ),
            health_item("net-dns", "DNS", "Cloudflare 1.1.1.1", true),
            health_item("net-tcp", "Game priority", "Games go out first", false),
        ],
        ..Default::default()
    });
    s.pc.display_state = Some(exo_rpc::DisplayState {
        ok: true,
        displays: vec![exo_rpc::DisplayScreen {
            id: "d1".into(),
            name: "LG UltraGear 27GL850".into(),
            main: true,
            refresh: 165,
            hdr: false,
            hdr_supported: true,
            is_best: true,
            ..Default::default()
        }],
        ..Default::default()
    });
    s.pc.drives = Some(exo_rpc::DrivesReply {
        ok: true,
        drives: vec![
            exo_rpc::DriveInfo {
                id: "disk0".into(),
                model: "Samsung SSD 980 PRO 1TB".into(),
                kind: "NVMe SSD".into(),
                temperature: Some(exo_rpc::DriveTemp {
                    now: 41,
                    warn: Some(75),
                }),
                health: Some(exo_rpc::DriveHealth {
                    life_used: Some(4),
                    ..Default::default()
                }),
                volumes: vec![exo_rpc::DriveVolume {
                    letter: "C".into(),
                    total_gb: 931.0,
                    free_gb: 212.0,
                }],
                space: Some(exo_rpc::DriveSpaceBreakdown {
                    total: 1_000_000_000_000,
                    free: 227_600_000_000,
                    games: 512_000_000_000,
                    caches: 18_000_000_000,
                    other: 242_000_000_000,
                    ..Default::default()
                }),
                games: vec![
                    exo_rpc::DriveGameEntry {
                        title: "Cyberpunk 2077".into(),
                        bytes: 98_000_000_000,
                        ..Default::default()
                    },
                    exo_rpc::DriveGameEntry {
                        title: "Red Dead Redemption 2".into(),
                        bytes: 119_000_000_000,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            exo_rpc::DriveInfo {
                id: "disk1".into(),
                model: "Crucial MX500 1TB".into(),
                kind: "SATA SSD".into(),
                temperature: Some(exo_rpc::DriveTemp {
                    now: 34,
                    warn: Some(70),
                }),
                volumes: vec![exo_rpc::DriveVolume {
                    letter: "D".into(),
                    total_gb: 931.0,
                    free_gb: 271.0,
                }],
                ..Default::default()
            },
        ],
        fixes: vec![
            exo_rpc::DriveFix {
                key: "trim".into(),
                label: "Automatic TRIM".into(),
                detail: "Keeps SSD write speeds steady".into(),
                applied: false,
                restart: false,
            },
            exo_rpc::DriveFix {
                key: "cache".into(),
                label: "Write caching".into(),
                detail: "On for both drives".into(),
                applied: true,
                restart: false,
            },
        ],
        ..Default::default()
    });
    s.pc.autopilot = Some(exo_rpc::AutopilotState {
        on: true,
        reports: vec![
            exo_rpc::AutopilotReport {
                id: "r1".into(),
                title: "Cyberpunk 2077".into(),
                minutes: 52.0,
                fps: 118.0,
                low1: 92.0,
                low01: 71.0,
                stutters: 1,
                ..Default::default()
            },
            exo_rpc::AutopilotReport {
                id: "r2".into(),
                title: "Elden Ring".into(),
                minutes: 34.0,
                fps: 60.0,
                low1: 58.0,
                low01: 55.0,
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    s.pc.hw_sensors_ui.audit = Some(audit(true));
    s.pc.gpu_tuning_ui = crate::gpu_tuning::GpuManualTuningUiState::demo();
    for i in 0..299 {
        s.ingest_live_sample_for_test(sample(i), None);
    }
    s.ingest_live_sample_for_test(last_sample(), None);
    s
}

fn gaming() -> AppState {
    let mut s = home();
    s.pc.exo_ai = Some(exo_rpc::ExoAiState {
        gaming: exo_rpc::ExoAiGaming {
            active: true,
            game_title: Some("Cyberpunk 2077".into()),
            ..Default::default()
        },
        ..Default::default()
    });
    for i in 0..60 {
        let mut live = sample(i);
        live.gpu_load_pct = Some(97.0);
        live.gpu_temp_c = Some(84.0);
        live.gpu_power_w = Some(218.0);
        live.mem_used_gb = Some(14.2);
        live.drive_temp_c = Some(72.0);
        live.net_gateway_ms = Some(38.0);
        live.fps = Some(118.0 + f64::from(i % 7));
        live.fps_low1 = Some(92.0);
        s.ingest_live_sample_for_test(live, None);
    }
    s
}

fn running() -> AppState {
    let mut s = home();
    s.pc.auto_tune_running = true;
    s.pc.auto_tune_completed_at = None;
    s.pc.auto_tune_stages = compute_initial_auto_tune_stages(&s.pc, &s.settings);
    for (i, stage) in s.pc.auto_tune_stages.iter_mut().enumerate() {
        stage.status = match i {
            0 | 1 => AutoTuneStageStatus::Done,
            2 => AutoTuneStageStatus::Active,
            _ => AutoTuneStageStatus::Idle,
        };
    }
    s
}

fn busy_sections() -> AppState {
    let mut s = home();
    if let Some(ref mut tune) = s.pc.auto_tune {
        tune.parts[0].state = "testing".into();
        tune.parts[0].testing = Some("Testing +105 MHz".into());
        tune.parts[0].minutes_left = Some(6.0);
        tune.parts[1].state = "needs-driver".into();
    }
    s.pc.hw_sensors_ui.fix_open = Some("exo-ai-health-link");
    if let Some(ref mut health) = s.pc.health {
        health.items.push(health_item(
            "gpupref",
            "Graphics card for games",
            "Windows may start games on the integrated graphics",
            false,
        ));
    }
    s.pc.gpu_driver = Some(exo_rpc::DriverState {
        ok: true,
        vendor: Some("nvidia".into()),
        installed: Some("566.14".into()),
        update: true,
        latest: Some(exo_rpc::DriverLatest {
            version: "566.36".into(),
            released: Some("2026-11-18".into()),
            size: 742_000_000,
            kind: "game".into(),
            page: None,
        }),
        ..Default::default()
    });
    s.pc.drivers_state = Some(exo_rpc::DriversState {
        ok: true,
        items: vec![exo_rpc::DriverEntry {
            id: "audio".into(),
            kind: "audio".into(),
            name: "Realtek High Definition Audio".into(),
            how: "install".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    s.pc.runtimes = Some(vec![exo_rpc::RuntimeItem {
        id: "vc".into(),
        name: "Visual C++ 2015-2022".into(),
        state: "outdated".into(),
        installed: Some("14.40".into()),
        latest: "14.42".into(),
        size: 25_000_000,
        bulk: true,
        ..Default::default()
    }]);
    s
}

fn empty() -> AppState {
    let mut s = AppState::default();
    s.switch_room(Room::ExoAi);
    s.status = HostStatus::Connected;
    s.games.clear();
    s.pc = crate::pc_state::SettingsAndPcState::empty_for_host();
    s.pc.hw_sensors_ui.live.disable_os_sampler = true;
    s.set_shaders_addon(&crate::shaders_board::ShaderAddonNotice {
        present: false,
        ..Default::default()
    });
    s
}

fn menu(which: PcPartMenu) -> AppState {
    let mut s = home();
    s.pc.part_menu = Some(which);
    s.pc.hdr = Some(crate::pc_hdr::demo_hdr_internal_state());
    s
}

fn tuning_changed() -> AppState {
    let mut s = menu(PcPartMenu::Graphics);
    if let Some(ref mut draft) = s.pc.gpu_tuning_ui.draft {
        draft.core_clock_offset_mhz = Some(105);
        draft.power_limit_percent = Some(110);
        if let Some(ref mut curve) = draft.vf_curve {
            curve[2].offset_mhz = 120;
        }
    }
    s
}

fn compiling() -> AppState {
    let mut s = home();
    if let Some(game) = s.pc.shaders_board.core.games.get_mut(4) {
        game.queued = true;
    }
    let (id, name) = (SHADER_GAMES[5].0.to_string(), SHADER_GAMES[5].1.to_string());
    for (rev, done) in [(1_u64, 0_u64), (2, 420)] {
        s.apply_shaders_progress(
            &crate::shaders_board::ShaderProgressUpdate {
                rev,
                queue: crate::shaders_board::ShaderQueueSnapshot {
                    running: true,
                    compiling: true,
                    current: Some(crate::shaders_board::ShaderQueueCurrent {
                        id: id.clone(),
                        name: Some(name.clone()),
                        stage: Some("warming".into()),
                        stage_text: Some("Compiling".into()),
                        done: Some(done),
                        total: Some(1000),
                        percent: Some(done as f64 / 10.0),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            },
            None,
        );
    }
    s
}

fn checking() -> AppState {
    let mut s = busy_sections();
    s.pc.updates_checking = 2;
    s.pc.hw_sensors_ui.busy = true;
    s.pc.drivers_error = Some("Windows Update is busy. Try again in a few minutes.".into());
    s.pc.tune_errors.insert(
        "nvidia".into(),
        "The test didn’t start. Close running games and try again.".into(),
    );
    if let Some(ref mut tune) = s.pc.auto_tune {
        tune.parts[0].state = "ready".into();
    }
    s
}

struct Sheet {
    proof: Proof,
    dir: std::path::PathBuf,
}

impl Sheet {
    fn shot(
        &mut self,
        name: &str,
        state: impl Fn() -> AppState,
        prepare: impl Fn(&mut Runtime<AppState>),
    ) {
        for size in SIZES {
            self.shot_at(name, size, state(), &prepare);
        }
    }

    fn shot_scaled(&mut self, name: &str, state: AppState, scale: f32) {
        let (w, h) = SIZES[0];
        let logical = (w as f32 / scale, h as f32 / scale);
        let mut rt = Proof::runtime(state, shell::view, logical, scale);
        settle(&mut rt);
        settle(&mut rt);
        let path = self.dir.join(format!("{name}-{w}x{h}.png"));
        self.proof.save(&mut rt, (w, h), &path);
    }

    fn shot_at(
        &mut self,
        name: &str,
        (w, h): (u32, u32),
        state: AppState,
        prepare: &dyn Fn(&mut Runtime<AppState>),
    ) {
        let mut rt = Proof::runtime(state, shell::view, (w as f32, h as f32), 1.0);
        settle(&mut rt);
        settle(&mut rt);
        prepare(&mut rt);
        for i in 4..12 {
            rt.frame(f64::from(i) / 10.0);
            rt.settle_all();
        }
        let path = self.dir.join(format!("{name}-{w}x{h}.png"));
        self.proof.save(&mut rt, (w, h), &path);
    }
}

fn none(_: &mut Runtime<AppState>) {}

fn hover(key: &'static str) -> impl Fn(&mut Runtime<AppState>) {
    move |rt| {
        if let Some((r, _)) = rt.presented(key) {
            rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        }
    }
}

fn focus(key: &'static str) -> impl Fn(&mut Runtime<AppState>) {
    move |rt| rt.update(|_, tx| tx.focus(key, true))
}

fn wheel(key: &'static str, dy: f32) -> impl Fn(&mut Runtime<AppState>) {
    move |rt| rt.update(|_, tx| tx.scroll_to_instant(key, 0.0, dy))
}

#[test]
#[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
fn render_exo_ai_stage_proof() {
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(render_stage)
        .expect("stage proof thread")
        .join()
        .expect("stage proof render");
}

fn render_stage() {
    let mut sheet = Sheet {
        proof: Proof::new(),
        dir: out_dir("exo-ai-stage-proof"),
    };
    sheet.shot("home", home, none);
    sheet.shot_at("home-tall", (1280, 2100), home(), &none);
    sheet.shot_at("home-tall", (1920, 1700), home(), &none);
    sheet.shot_at("home-narrow", (920, 1500), home(), &none);
    sheet.shot("home-scrolled", home, wheel("exo-ai-scroll", 520.0));
    sheet.shot("home-gaming", gaming, none);
    sheet.shot("home-running", running, none);
    sheet.shot_at("home-sections", (1280, 2400), busy_sections(), &none);
    sheet.shot_at("home-sections", (1920, 2000), busy_sections(), &none);
    sheet.shot("home-empty", empty, none);
    sheet.shot("home-hover-metric", home, hover("live-tile-memory"));
    sheet.shot("home-focus-metric", home, focus("live-tile-gpu"));
    sheet.shot("home-focus-run", home, focus("ai-run-again"));
    sheet.shot_at(
        "home-hover-shader",
        (1280, 1500),
        home(),
        &hover("shader-game-demo:elden"),
    );
    sheet.shot_at(
        "home-focus-shader",
        (1280, 1500),
        home(),
        &focus("shader-game-demo:cyberpunk"),
    );
    sheet.shot(
        "home-large-text",
        || {
            let mut s = home();
            s.settings.text_size = Some("large".into());
            s
        },
        none,
    );
    sheet.shot_scaled("home-dpi125", home(), 1.25);
    sheet.shot_scaled("sheet-tuning-dpi125", tuning_changed(), 1.25);
    sheet.shot(
        "home-reduced-motion",
        || {
            let mut s = home();
            s.settings.reduce_motion = true;
            s
        },
        none,
    );

    for (name, which) in [
        ("pop-processor", PcPartMenu::Cpu),
        ("pop-graphics", PcPartMenu::GpuLive),
        ("pop-memory", PcPartMenu::Memory),
        ("pop-drives", PcPartMenu::Drives),
        ("pop-network", PcPartMenu::Network),
        ("pop-display", PcPartMenu::DisplayLive),
        ("sheet-board", PcPartMenu::Board),
        ("sheet-sessions", PcPartMenu::Sessions),
        ("sheet-network", PcPartMenu::NetworkReview),
        ("sheet-display", PcPartMenu::Display),
        ("sheet-tuning", PcPartMenu::Graphics),
        ("sheet-cpu-tuning", PcPartMenu::CpuTuning),
    ] {
        sheet.shot(name, move || menu(which), none);
    }
    sheet.shot(
        "pop-game",
        || {
            let mut s = gaming();
            s.pc.part_menu = Some(PcPartMenu::Fps);
            s
        },
        none,
    );
    sheet.shot("sheet-tuning-changed", tuning_changed, none);
    sheet.shot(
        "sheet-tuning-curves",
        tuning_changed,
        wheel("pc-part-menu-scroll", 620.0),
    );
    sheet.shot(
        "sheet-tuning-end",
        tuning_changed,
        wheel("pc-part-menu-scroll", 4000.0),
    );
    for (name, fixture) in [
        ("sheet-tuning-amd", 0),
        ("sheet-tuning-waiver", 1),
        ("sheet-tuning-locked", 2),
    ] {
        sheet.shot(
            name,
            move || {
                let mut s = menu(PcPartMenu::Graphics);
                let state = match fixture {
                    0 => crate::gpu_tuning::demo_amd_rdna3_state(),
                    1 => crate::gpu_tuning::demo_intel_arc_state(false),
                    _ => crate::gpu_tuning::demo_locked_laptop_state(),
                };
                s.pc.gpu_tuning_ui.sync_from_host(state, true);
                s
            },
            none,
        );
    }
    sheet.shot(
        "sheet-display-end",
        || menu(PcPartMenu::Display),
        wheel("pc-part-menu-scroll", 4000.0),
    );

    sheet.shot(
        "storage",
        || {
            let mut s = home();
            s.pc.exo_ai_storage_open = true;
            s.pc.compress_list = Some(exo_rpc::CompressList {
                ok: true,
                saved: 12_400_000_000,
                potential: 36_000_000_000,
                games: vec![
                    exo_rpc::CompressListGame {
                        id: "demo:cyberpunk".into(),
                        title: "Cyberpunk 2077".into(),
                        eligible: true,
                        compress: exo_rpc::CompressState {
                            state: "compressed".into(),
                            saved: 12_400_000_000,
                            ..Default::default()
                        },
                    },
                    exo_rpc::CompressListGame {
                        id: "demo:rdr2".into(),
                        title: "Red Dead Redemption 2".into(),
                        eligible: true,
                        compress: exo_rpc::CompressState {
                            state: "ready".into(),
                            size: Some(119_000_000_000),
                            ..Default::default()
                        },
                    },
                ],
                ..Default::default()
            });
            s
        },
        none,
    );
    let apps = || {
        let mut s = AppState::default();
        s.switch_room(Room::Apps);
        s
    };
    sheet.shot("apps", apps, none);
    sheet.shot("apps-focus-toggle", apps, focus("apps-parts-toggle"));
    sheet.shot("apps-focus-sort", apps, focus("apps-sort-size"));
    sheet.shot("sheet-tuning-focus-curve", tuning_changed, |rt| {
        wheel("pc-part-menu-scroll", 620.0)(rt);
        focus("gpu-vf-curve-plot")(rt);
    });
    sheet.shot(
        "apps-startup",
        move || {
            let mut s = apps();
            s.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Startup;
            s.pc.startup_bg_open = true;
            if let Some(id) =
                s.pc.startup_list
                    .as_ref()
                    .and_then(|l| l.items.first().map(|i| i.id.clone()))
            {
                s.pc.startup_details_open.insert(id);
            }
            s
        },
        none,
    );
    sheet.shot(
        "home-guard",
        || {
            let mut s = gaming();
            s.pc.power_guard_ui.live.shutdown_countdown_secs = Some(30);
            s.ingest_live_sample_for_test(sample(1), None);
            s
        },
        none,
    );
    sheet.shot_at("home-shaders-live", (1280, 1500), compiling(), &none);
    sheet.shot_at("home-checking", (1280, 1500), checking(), &none);
    sheet.shot("cinema-running", running, none);
    sheet.shot(
        "cinema-finished",
        || {
            let mut s = running();
            s.pc.auto_tune_running = false;
            s.pc.auto_tune_finished = true;
            for stage in s.pc.auto_tune_stages.iter_mut() {
                stage.status = AutoTuneStageStatus::Done;
            }
            s.pc.auto_tune_stages[3].status = AutoTuneStageStatus::Warn;
            s
        },
        none,
    );
    sheet.shot(
        "driver-consent",
        || {
            let mut s = busy_sections();
            s.pc.gpu_driver_consent_open = true;
            s
        },
        none,
    );
}
