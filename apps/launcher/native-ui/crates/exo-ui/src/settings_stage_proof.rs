use crate::captures::ReelPhase;
use crate::downloads::{DownloadLine, DownloadsList};
use crate::image_cache::{CacheRoom, bucket_dim};
use crate::notice::{NoticeActionKind, NoticeActionSpec, RichNoticeSpec};
use crate::pc_state::SettingsSection;
use crate::settings_state::{BackupOp, StoreNote};
use crate::shell;
use crate::state::{AppState, ContextMenuTarget, HostStatus, NoticeTone, OpenDropdown};
use crate::whats_new::{WhatsNewMode, WhatsNewRelease};
use exo_kit::proof::{Proof, out_dir, settle};
use exo_rpc::remote_art;
use rune::{ImageCache, Runtime};

type Act = dyn Fn(&mut Runtime<AppState>) + 'static;

macro_rules! from {
    ($value:expr) => {
        serde_json::from_value($value).expect("proof fixture decodes")
    };
}

const SIZES: [(u32, u32); 2] = [(1280, 800), (1920, 1080)];

const GAMES: [(&str, u32); 12] = [
    ("Elden Ring", 1_245_620),
    ("Sekiro: Shadows Die Twice", 814_380),
    ("Cyberpunk 2077", 1_091_500),
    ("Hades II", 1_145_350),
    ("Baldur's Gate 3", 1_086_940),
    ("Control", 870_780),
    ("Death Stranding", 1_190_460),
    ("Alan Wake 2", 1_332_010),
    ("Ghost of Tsushima", 2_215_430),
    ("Red Dead Redemption 2", 1_174_180),
    ("The Witcher 3", 292_030),
    ("Hogwarts Legacy", 990_080),
];

fn synthetic(cache: &ImageCache, w: u32, h: u32, seed: usize) -> rune::Image {
    let base = [
        [96, 62, 40],
        [38, 74, 96],
        [84, 40, 92],
        [40, 90, 62],
        [150, 120, 50],
    ][seed % 5];
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let ty = y as f32 / h as f32;
        for x in 0..w {
            let tx = x as f32 / w as f32;
            let glow = (1.0 - ((tx - 0.68).powi(2) + (ty - 0.34).powi(2)).sqrt() * 1.8).max(0.0);
            let band = ((tx * 6.0 + ty * 4.0 + seed as f32).sin() * 0.5 + 0.5) * 24.0;
            for c in base {
                rgba.push((c as f32 * (1.2 - ty) + glow * 140.0 + band).min(255.0) as u8);
            }
            rgba.push(255);
        }
    }
    let image = cache.rgba(w, h, rgba);
    let _ = image.wait();
    image
}

fn installed_art(cache: &ImageCache, name: &str, dim: f32) -> Option<rune::Image> {
    let dir = std::env::var_os("LOCALAPPDATA")?;
    let bytes = std::fs::read(
        std::path::PathBuf::from(dir)
            .join("ExoLauncher")
            .join("covers")
            .join(name),
    )
    .ok()?;
    let image = cache.load_capped(bytes, dim, 1.0);
    image.wait().ok()?;
    Some(image)
}

fn art(s: &mut AppState) {
    let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 512 << 20);
    for (i, game) in s.games.iter_mut().enumerate() {
        let (title, app) = GAMES[i % GAMES.len()];
        if i < GAMES.len() {
            game.title = title.into();
        }
        let cover_url = format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app}/library_600x900_2x.jpg"
        );
        let hero_url = format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app}/library_hero.jpg"
        );
        game.cover_url = Some(cover_url.clone());
        game.hero_url = Some(hero_url.clone());
        let cover = installed_art(&cache, &format!("{app}_2x.jpg"), 480.0)
            .unwrap_or_else(|| synthetic(&cache, 300, 450, i));
        let hero = (i < 2).then(|| {
            installed_art(&cache, &format!("hero_steam_{app}.jpg"), 1920.0)
                .unwrap_or_else(|| synthetic(&cache, 960, 310, i))
        });
        let hero_buckets: &[f32] = if hero.is_some() { &[1920.0] } else { &[] };
        let hero = hero.unwrap_or_else(|| cover.clone());
        for (url, image, reqs) in [
            (&cover_url, &cover, &[64.0_f32, 192.0, 256.0, 480.0][..]),
            (&hero_url, &hero, hero_buckets),
        ] {
            for &req in reqs {
                let dim = bucket_dim(req);
                s.images.borrow_mut().insert(
                    format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(url)),
                    Some(image.clone()),
                    CacheRoom::Library,
                    dim,
                    1.0,
                );
            }
        }
    }
    s.image_cache = Some(cache);
    s.bump_library_revision();
}

fn host() -> AppState {
    let mut s = AppState::with_demo_games();
    art(&mut s);
    s.status = HostStatus::Connected;
    s.setup.open = false;
    s.settings.app_version = Some("4.2.0".into());
    s.settings.start_with_windows = true;
    s.settings.achievement_banners = true;
    s.settings.achievement_volume = Some(60);
    s.settings.auto_update_games = true;
    s.settings.default_install_root = Some("D:\\Games".into());
    s.settings.onboarding_complete = Some(true);
    s.settings.riot_id = Some("Moonpetal#EUW".into());
    s.settings.fps_counter = true;
    s.settings.fps_counter_items = vec!["low".into(), "gpu".into()];
    s.whats_new.current_version = Some("4.2.0".into());
    s.pc.update_check = Some(from!(serde_json::json!({
        "ok": true, "alreadyLatest": true, "current": "4.2.0"
    })));
    s.pc.system_about = Some(from!(serde_json::json!({
        "ok": true, "windows": "Windows 11 Pro", "build": "26100", "gpu": "GeForce RTX 3070"
    })));
    s.pc.backup = Some(from!(serde_json::json!({
        "ok": true, "last": { "day": "2026-11-30", "at": "2026-11-30T09:14:00Z" }
    })));
    s.wp4.stores = from!(serde_json::json!([
        {"store": "steam", "displayName": "Steam", "clientPresent": true, "agentPresent": true, "signedIn": true},
        {"store": "epic", "displayName": "Epic Games", "clientPresent": true, "backendPresent": true, "signedIn": false},
        {"store": "gog", "displayName": "GOG", "clientPresent": true, "backendPresent": true, "signedIn": true},
        {"store": "riot", "displayName": "Riot Games", "clientPresent": true, "signedIn": true}
    ]));
    s.wp4.store_accounts = Some(from!(serde_json::json!({
        "ok": true,
        "steam": {"current": "juniper", "canOffline": true, "offline": false, "accounts": [
            {"key": "u1", "name": "juniper", "current": true, "remembered": true},
            {"key": "u2", "name": "juniper_alt", "current": false, "remembered": true}
        ]},
        "riot": {"current": "Moonpetal", "accounts": [{"key": "r1", "name": "Moonpetal", "current": true, "saved": true}]},
        "epic": {"signedIn": false, "canImport": true},
        "gog": {"signedIn": true, "canSignOut": true},
        "amazon": {"signedIn": false}
    })));
    s.wp4.shaders_present = true;
    s.wp4.shaders_auto = true;
    s.media.capture_status = Some(from!(serde_json::json!({
        "ok": true, "present": true, "folder": "D:\\Videos\\Exo Captures",
        "state": {"present": true, "running": true, "buffering": true, "replayRetainedMs": 60000.0,
                  "hotkeys": {"saveReplay": true, "record": true, "snip": true, "printScreen": true}},
        "settings": {"replaySeconds": 60, "replayMode": "games", "saveReplayKeys": "Ctrl+Alt+F10",
                     "recordKeys": "Ctrl+Alt+F9", "snipKeys": "Ctrl+Alt+F8", "printScreen": false,
                     "folder": "D:\\Videos\\Exo Captures", "keepGb": 50, "keepDays": 0}
    })));
    s
}

fn at(section: SettingsSection) -> AppState {
    let mut s = host();
    s.pc.settings_section = section;
    s.open_settings();
    s.pc.settings_section = section;
    s
}

fn signed_in() -> AppState {
    let mut s = at(SettingsSection::Account);
    s.wp4.account_overview = Some(from!(serde_json::json!({
        "signedIn": true, "email": "juniper@example.com", "accountAsked": true,
        "sync": {"lastSyncAt": "2026-11-30T09:14:00Z"}
    })));
    s.wp4.account_passkeys = Some(from!(serde_json::json!({
        "supported": true, "platformAvailable": true,
        "passkeys": [{"id": "pk1", "label": "Windows Hello", "created": 1764000000, "lastUsed": 1764400000}]
    })));
    s.wp4.account_sessions_open = true;
    s.wp4.account_sessions = Some(from!(serde_json::json!([
        {"device": "d1", "name": "Desk PC", "thisPc": true, "current": true, "lastUsed": 1764400000},
        {"device": "d2", "name": "Travel laptop", "lastUsed": 1763900000}
    ])));
    s
}

fn sync_error() -> AppState {
    let mut s = signed_in();
    if let Some(o) = s.wp4.account_overview.as_mut() {
        o.sync.signed_out = true;
        o.sync.held = from!(serde_json::json!([{"key": "collections", "reason": "tooLarge"}]));
    }
    s.wp4.account_sessions_open = false;
    s.wp4.account_sync_error =
        Some("Exo couldn’t sync. Check your connection and try again.".into());
    s
}

fn signed_out() -> AppState {
    let mut s = at(SettingsSection::Account);
    s.wp4.account_overview = Some(from!(
        serde_json::json!({"signedIn": false, "accountAsked": true})
    ));
    s.wp4.account_later_this_run = true;
    s
}

fn no_stores() -> AppState {
    let mut s = at(SettingsSection::Library);
    s.wp4.stores.clear();
    s.wp4.store_accounts = None;
    s.settings.riot_id = None;
    s.wp4.store_check_copy = Some("Exo couldn’t check your stores. Try again.".into());
    s
}

fn busy_general() -> AppState {
    let mut s = at(SettingsSection::General);
    s.wp4.backup_busy = Some(BackupOp::Export);
    s
}

fn error_library() -> AppState {
    let mut s = at(SettingsSection::Library);
    s.wp4.store_notes.insert(
        "epic".into(),
        StoreNote {
            text: "Epic didn’t finish signing in. Try again.".into(),
            error: true,
        },
    );
    s.wp4.folder_error = Some("That folder can’t be written to. Choose another.".into());
    s
}

fn query(text: &str) -> AppState {
    let mut s = at(SettingsSection::General);
    s.pc.settings_query = rune::TextEdit::new(text);
    s
}

fn downloads(kind: u8) -> AppState {
    let mut s = host();
    s.downloads.open = true;
    let ids: Vec<String> = s.games.iter().map(|g| g.id.clone()).collect();
    let lines = vec![
        (ids[3].clone(), "Hades II", "steam", "running", true, true),
        (
            ids[4].clone(),
            "Baldur’s Gate 3",
            "steam",
            "queued",
            true,
            true,
        ),
        (
            ids[7].clone(),
            "Alan Wake 2",
            "epic",
            "queued",
            false,
            false,
        ),
        (ids[5].clone(), "Control", "gog", "paused", false, true),
    ];
    let running = ids[3].clone();
    let queued = ids[4].clone();
    let list = DownloadsList {
        lines: lines
            .into_iter()
            .map(
                |(id, title, store, state, can_pause, auto_update)| DownloadLine {
                    game_id: id,
                    title: title.into(),
                    store: store.into(),
                    state: state.into(),
                    can_pause,
                    auto_update,
                },
            )
            .collect(),
        paused_by_player: false,
        held: None,
    };
    match kind {
        0 => {
            s.downloads.list = Some(list);
            s.install_progress = Some(from!(serde_json::json!({
                "gameId": running, "percent": 62.0, "phase": "downloading",
                "status": "2.1 GB left", "bytesPerSecond": 44564480u64, "isActive": true
            })));
        }
        1 => s.downloads.list = Some(DownloadsList::default()),
        2 => s.downloads.loading = true,
        _ => {
            s.downloads.list = Some(list);
            s.downloads.error = Some("Unable to change the download. Try again.".into());
            s.downloads.busy_key = Some(queued);
        }
    }
    s
}

fn capture_items() -> Vec<exo_rpc::CaptureItem> {
    let names = [
        (
            "video",
            "Elden Ring",
            "Malenia, finally",
            "2026-11-30T19:15:00Z",
            true,
        ),
        (
            "image",
            "Cyberpunk 2077",
            "Night skyline",
            "2026-11-30T18:10:00Z",
            false,
        ),
        (
            "image",
            "Ghost of Tsushima",
            "Golden forest",
            "2026-11-30T17:02:00Z",
            false,
        ),
        (
            "video",
            "Hades II",
            "Clear run",
            "2026-11-30T16:40:00Z",
            false,
        ),
        (
            "image",
            "Control",
            "The Oldest House",
            "2026-11-30T16:00:00Z",
            false,
        ),
        (
            "video",
            "Elden Ring",
            "Parry streak",
            "2026-11-29T21:40:00Z",
            false,
        ),
        (
            "image",
            "Death Stranding",
            "Ridge line",
            "2026-11-29T20:12:00Z",
            true,
        ),
        (
            "image",
            "Alan Wake 2",
            "Cabin",
            "2026-11-29T18:00:00Z",
            false,
        ),
    ];
    names
        .iter()
        .enumerate()
        .map(|(i, (kind, game, name, created, fav))| {
            from!(serde_json::json!({
                "id": format!("cap-{i}"), "kind": kind, "game": game, "name": name,
                "created": created, "size": 4_200_000 + i as u64 * 9_000_000,
                "durationMs": (*kind == "video").then_some(32_000.0 + i as f64 * 4000.0),
                "favourite": fav,
                "url": format!("http://127.0.0.1/cap{i}.jpg"),
                "thumb": format!("http://127.0.0.1/thumb{i}.jpg")
            }))
        })
        .collect()
}

fn seed_capture(s: &mut AppState, url: &str, image: &rune::Image, viewed: bool) {
    if s.image_cache.is_none() {
        s.image_cache = Some(ImageCache::new(std::sync::Arc::new(|| {})));
    }
    let full = bucket_dim(1280.0);
    s.images.borrow_mut().insert(
        format!("cap:{url}"),
        Some(image.clone()),
        CacheRoom::Global,
        bucket_dim(320.0),
        1.0,
    );
    if !viewed {
        return;
    }
    s.images.borrow_mut().insert(
        format!("cap-full:{url}"),
        Some(image.clone()),
        CacheRoom::Library,
        full,
        1.0,
    );
    for dim in [320.0f32, 640.0, 1024.0, 1280.0, 1440.0, 1920.0] {
        let dim = bucket_dim(dim);
        s.images.borrow_mut().insert(
            format!("cap-full:{url}@{dim:.0}"),
            Some(image.clone()),
            CacheRoom::Library,
            dim,
            1.0,
        );
    }
}

fn captures_state() -> AppState {
    let mut s = host();
    s.media.captures_open = true;
    s.media.capture_items = capture_items();
    let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 128 << 20);
    for (i, item) in s.media.capture_items.clone().iter().enumerate() {
        let image = synthetic(&cache, 960, 540, i + 1);
        for url in [item.url.clone(), item.thumb.clone().unwrap_or_default()] {
            seed_capture(&mut s, &url, &image, i < 2);
        }
    }
    s
}

fn whats_new(upcoming: bool) -> AppState {
    let mut s = host();
    s.whats_new.mode = Some(WhatsNewMode::All);
    s.whats_new.current_version = Some("4.1.0".into());
    if upcoming {
        s.whats_new.latest = Some("4.2.0".into());
        s.whats_new.upcoming = WhatsNewRelease::from_json(&serde_json::json!({
            "version": "4.2.0",
            "items": [
                {"icon": "Scissors", "title": "Faster clip trimming", "detail": "Trim clips with keyboard handles and see the speed before you save."},
                {"icon": "Download", "title": "Clearer downloads", "detail": "One list with what is moving, what is next and what you paused."},
                {"icon": "Library", "title": "A new Library", "detail": "Your game’s art fills the window and the covers sit along the bottom."}
            ]
        }));
    }
    s
}

fn update_sheet(kind: u8) -> AppState {
    let mut s = host();
    s.whats_new.sheet_open = true;
    s.whats_new.latest = Some("4.2.0".into());
    s.whats_new.not_now = true;
    match kind {
        1 => {
            s.whats_new.host_state = "downloading".into();
            s.whats_new.status = "Downloading".into();
            s.whats_new.percent = Some(64.0);
        }
        2 => {
            s.whats_new.host_state = "failed".into();
            s.whats_new.message = Some("The update didn’t install. Try again.".into());
        }
        _ => {}
    }
    s
}

fn key_modal(kind: u8) -> AppState {
    let mut s = host();
    s.key_modal_open = true;
    if kind > 0 {
        s.key_input.text = "ABCDE-FGHIJ-KLMNO".into();
        s.key_input.sync_invariants();
    }
    if kind == 2 {
        s.key_modal.note = Some("Exo couldn’t open the redeem page. Try again.".into());
    }
    if kind == 3 {
        s.key_submitting = true;
    }
    s
}

fn palette(text: &str) -> AppState {
    let mut s = host();
    s.palette_open = true;
    s.palette_query.text = text.into();
    s.palette_query.sync_invariants();
    s
}

fn toasts() -> AppState {
    let mut s = host();
    s.push_rich_notice(RichNoticeSpec {
        key_id: Some("p1".into()),
        text: "Hades II is ready to play".into(),
        tone: NoticeTone::Good,
        sticky: Some(true),
        ..RichNoticeSpec::default()
    });
    s.push_rich_notice(RichNoticeSpec {
        key_id: Some("p2".into()),
        title: Some("Exo 4.2.0".into()),
        text: "Downloading · 64%".into(),
        progress: Some(Some(0.64)),
        sticky: Some(true),
        ..RichNoticeSpec::default()
    });
    s.push_rich_notice(RichNoticeSpec {
        key_id: Some("p3".into()),
        text: "Control didn’t sync".into(),
        tone: NoticeTone::Bad,
        sticky: Some(true),
        action: Some(NoticeActionSpec {
            label: "Retry".into(),
            primary: false,
            danger: false,
            busy: false,
            confirm: None,
            kind: NoticeActionKind::OpenSteamDownloads,
        }),
        ..RichNoticeSpec::default()
    });
    s
}

fn long_notices() -> AppState {
    let mut s = host();
    s.push_rich_notice(RichNoticeSpec {
        key_id: Some("dc:1".into()),
        title: Some("Juniper".into()),
        where_label: Some("#squad-up · Night Owls".into()),
        text: "Are we still on for the raid tonight? I can host if someone brings the second tank."
            .into(),
        count: 3,
        sticky: Some(true),
        avatar_initial: Some("J".into()),
        on_open: Some(crate::notice::NoticeOpenKind::OpenDiscord {
            guild_id: None,
            channel_id: "1".into(),
        }),
        ..RichNoticeSpec::default()
    });
    s.push_rich_notice(RichNoticeSpec {
        key_id: Some("outage:steam".into()),
        title: Some("Steam is having trouble".into()),
        text: "Your installed games still start in offline mode.".into(),
        sticky: Some(true),
        action: Some(NoticeActionSpec {
            label: "Play offline".into(),
            primary: false,
            danger: false,
            busy: false,
            confirm: Some("Restart Steam offline?".into()),
            kind: NoticeActionKind::OpenSteamDownloads,
        }),
        ..RichNoticeSpec::default()
    });
    s
}

fn music(mut s: AppState) -> AppState {
    s.media.playback = Some(from!(serde_json::json!({
        "provider": "apple", "status": "playing", "title": "Nightcall", "artist": "Kavinsky",
        "album": "OutRun", "positionMs": 64000, "durationMs": 258000,
        "canPlay": true, "canPause": true, "canPrev": true, "canNext": true, "canSeek": true
    })));
    s
}

fn focus(key: &'static str) -> impl Fn(&mut Runtime<AppState>) {
    move |rt| rt.update(|_, tx| tx.focus(key, true))
}

fn hover(key: &'static str) -> impl Fn(&mut Runtime<AppState>) {
    move |rt| {
        if let Some((x, y)) = rt.find(key) {
            rt.pointer_move(x, y);
        }
    }
}

fn wheel(key: &'static str, by: f32) -> impl Fn(&mut Runtime<AppState>) {
    move |rt| {
        if let Some((r, _)) = rt.presented(key) {
            let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
            rt.pointer_move(x, y);
            rt.wheel(x, y, -by);
        }
    }
}

fn none(_: &mut Runtime<AppState>) {}

fn open_at(key: &'static str, open: fn(&mut AppState)) -> impl Fn(&mut Runtime<AppState>) {
    move |rt| {
        rt.update(|_, tx| tx.scroll_key_to(key, 420.0));
        for i in 0..30 {
            rt.frame(1.0 + f64::from(i) / 60.0);
        }
        rt.settle_all();
        rt.update(move |s, _| open(s));
    }
}

struct Sheet {
    proof: Proof,
    dir: std::path::PathBuf,
    only: Option<String>,
}

impl Sheet {
    fn render(&mut self, name: &str, size: (u32, u32), scale: f32, state: AppState, act: &Act) {
        let logical = (size.0 as f32, size.1 as f32);
        let mut state = state;
        state.chrome.top_bar_width = logical.0;
        state.chrome.window_height = logical.1;
        state.settings.reduce_motion = true;
        let mut rt = Proof::runtime(state, shell::view, logical, scale);
        settle(&mut rt);
        act(&mut rt);
        for i in 4..90 {
            rt.frame(f64::from(i) / 60.0);
        }
        rt.settle_all();
        rt.frame(2.0);
        let physical = (
            (logical.0 * scale).round() as u32,
            (logical.1 * scale).round() as u32,
        );
        let suffix = if scale > 1.0 {
            format!("-{}pct", (scale * 100.0).round() as u32)
        } else {
            String::new()
        };
        let path = self
            .dir
            .join(format!("{name}-{}x{}{suffix}.png", size.0, size.1));
        self.proof.save(&mut rt, physical, &path);
    }

    fn wanted(&self, name: &str) -> bool {
        self.only
            .as_deref()
            .is_none_or(|only| only.split(',').any(|part| name.starts_with(part)))
    }

    fn shot(
        &mut self,
        name: &str,
        state: impl Fn() -> AppState,
        act: impl Fn(&mut Runtime<AppState>) + 'static,
    ) {
        if !self.wanted(name) {
            return;
        }
        for size in SIZES {
            self.render(name, size, 1.0, state(), &act);
        }
    }

    fn variants(&mut self, name: &str, state: impl Fn() -> AppState) {
        let large = format!("{name}-large-text");
        if self.wanted(&large) {
            let mut s = state();
            s.settings.text_size = Some("large".into());
            self.render(&large, (1280, 800), 1.0, s, &none);
        }
        if self.wanted(name) {
            self.render(name, (1280, 800), 1.25, state(), &none);
        }
    }
}

#[test]
#[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
fn render_settings_stage_proof() {
    std::thread::Builder::new()
        .name("settings-stage-proof".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(render_all)
        .expect("spawn settings proof thread")
        .join()
        .expect("settings proof render");
}

fn render_all() {
    let mut sheet = Sheet {
        proof: Proof::new(),
        dir: out_dir("exo-settings-proof"),
        only: std::env::var("EXO_PROOF_ONLY").ok(),
    };
    let general = || at(SettingsSection::General);
    let library = || at(SettingsSection::Library);
    let ingame = || at(SettingsSection::InGame);
    let about = || at(SettingsSection::About);
    sheet.shot("set-general", general, none);
    sheet.shot("set-general-end", general, wheel("settings-scroll", 4000.0));
    sheet.shot("set-general-hover", general, hover("set-backup-now"));
    sheet.shot("set-general-focus", general, focus("set-start-win"));
    sheet.shot("set-general-focus-nav", general, focus("set-sec-library"));
    sheet.shot("set-general-busy", busy_general, none);
    sheet.shot("set-library", library, none);
    sheet.shot("set-library-mid", library, wheel("settings-scroll", 420.0));
    sheet.shot("set-library-end", library, wheel("settings-scroll", 4000.0));
    sheet.shot("set-library-none", no_stores, none);
    sheet.shot("set-library-error", error_library, none);
    sheet.shot(
        "set-library-steam-qr",
        || {
            let mut s = library();
            s.wp4.steam_panel_open = true;
            s.wp4.steam_step = Some(from!(serde_json::json!({
                "state": "waiting", "challengeUrl": "https://s.team/q/1/1234567890123456"
            })));
            s
        },
        none,
    );
    sheet.shot(
        "set-library-steam-password",
        || {
            let mut s = library();
            s.wp4.steam_panel_open = true;
            s.wp4.steam_mode = crate::settings_state::SteamSignInMode::Password;
            s
        },
        none,
    );
    sheet.shot(
        "set-library-riot-hours",
        || {
            let mut s = library();
            s.wp4.riot_hours_editing = true;
            s
        },
        wheel("settings-scroll", 320.0),
    );
    sheet.shot("set-ingame", ingame, none);
    sheet.shot("set-ingame-mid", ingame, wheel("settings-scroll", 420.0));
    sheet.shot("set-ingame-end", ingame, wheel("settings-scroll", 4000.0));
    sheet.shot(
        "set-ingame-disabled",
        || {
            let mut s = ingame();
            if let Some(c) = s.media.capture_status.as_mut() {
                c.settings = None;
            }
            s
        },
        wheel("settings-scroll", 4000.0),
    );
    sheet.shot("set-account-signed-in", signed_in, none);
    sheet.shot(
        "set-account-signed-in-end",
        signed_in,
        wheel("settings-scroll", 4000.0),
    );
    sheet.shot("set-account-sync-error", sync_error, none);
    sheet.shot("set-account-signed-out", signed_out, none);
    sheet.shot(
        "set-account-offline",
        || {
            let mut s = signed_out();
            s.wp4.account_form_offline = true;
            s.wp4.account_form_error = Some("Can’t reach Exo’s account service.".into());
            s
        },
        none,
    );
    sheet.shot(
        "set-account-busy",
        || {
            let mut s = signed_out();
            s.wp4.account_email = rune::TextEdit::new("juniper@example.com");
            s.wp4.account_password = rune::TextEdit::new("correct horse battery");
            s.wp4.account_password.set_revealed(false);
            s.wp4.account_form_busy = true;
            s
        },
        none,
    );
    sheet.shot(
        "set-account-recovery",
        || {
            let mut s = signed_in();
            s.wp4.account_recovery_code = Some("K7QM-2F4D-9XWP-HT3N-6RBC-V8YA".into());
            s
        },
        none,
    );
    sheet.shot(
        "set-account-delete",
        || {
            let mut s = signed_in();
            s.wp4.account_delete_open = true;
            s.wp4.account_sessions_open = false;
            s
        },
        wheel("settings-scroll", 4000.0),
    );
    sheet.shot("set-about", about, none);
    sheet.shot("set-about-end", about, wheel("settings-scroll", 4000.0));
    sheet.shot(
        "set-about-updating",
        || {
            let mut s = about();
            s.pc.update_check = Some(from!(serde_json::json!({
                "ok": true, "updateAvailable": true, "current": "4.2.0", "latest": "4.3.0"
            })));
            s.wp4.privacy_viewing = true;
            s.wp4.privacy_payloads = Some(vec![
                "{\"event\":\"room.open\",\"room\":\"library\",\"install\":\"1f0c9d\"}".into(),
            ]);
            s
        },
        none,
    );
    sheet.shot("set-search", || query("update"), none);
    sheet.shot("set-search-none", || query("zzzz"), none);
    sheet.variants("set-general", general);
    sheet.variants("set-library", library);
    sheet.variants("set-ingame", ingame);
    sheet.variants("set-account-signed-in", signed_in);
    sheet.variants("set-about", about);

    sheet.shot("sheet-downloads", || downloads(0), none);
    sheet.shot("sheet-downloads-empty", || downloads(1), none);
    sheet.shot("sheet-downloads-loading", || downloads(2), none);
    sheet.shot("sheet-downloads-error", || downloads(3), none);
    sheet.shot("sheet-captures", captures_state, none);
    sheet.shot(
        "sheet-captures-hover",
        captures_state,
        hover("cap-card-cap-1"),
    );
    sheet.shot(
        "sheet-captures-focus",
        captures_state,
        focus("cap-card-cap-1"),
    );
    sheet.shot(
        "sheet-captures-select",
        || {
            let mut s = captures_state();
            s.media.captures_ui.selection = Some(
                ["cap-0".to_string(), "cap-3".to_string()]
                    .into_iter()
                    .collect(),
            );
            s.media.captures_ui.reel.phase = ReelPhase::Idle;
            s
        },
        none,
    );
    sheet.shot(
        "sheet-captures-empty",
        || {
            let mut s = captures_state();
            s.media.capture_items.clear();
            s
        },
        none,
    );
    sheet.shot(
        "sheet-captures-loading",
        || {
            let mut s = captures_state();
            s.media.capture_items.clear();
            s.media.captures_loading = true;
            s
        },
        none,
    );
    sheet.shot(
        "sheet-captures-failed",
        || {
            let mut s = captures_state();
            s.media.captures_ui.list_failed = true;
            s
        },
        none,
    );
    let viewer = || {
        let mut s = captures_state();
        s.open_capture_item("cap-1");
        s.media.captures_ui.viewer_info_open = true;
        s
    };
    sheet.shot("sheet-viewer", viewer, none);
    sheet.shot(
        "menu-viewer-more",
        move || {
            let mut s = viewer();
            s.media.captures_ui.viewer_more_open = true;
            s
        },
        none,
    );
    sheet.shot(
        "sheet-viewer-send",
        || {
            let mut s = captures_state();
            s.open_capture_item("cap-1");
            s.capture_open_send_dialog("cap-1");
            s.media.captures_ui.send_dialog.loading = false;
            s.media.captures_ui.send_dialog.targets = Some(vec![
                crate::captures::SendTarget {
                    id: "dm-1".into(),
                    name: "Juniper".into(),
                    place: None,
                    dm: true,
                },
                crate::captures::SendTarget {
                    id: "ch-1".into(),
                    name: "clips".into(),
                    place: Some("Night Owls".into()),
                    dm: false,
                },
            ]);
            s.media.captures_ui.send_dialog.picked = vec!["dm-1".into()];
            s
        },
        none,
    );
    sheet.shot(
        "sheet-clip-editor",
        || {
            let mut s = captures_state();
            s.open_capture_item("cap-0");
            s.media.clip_editor_open = true;
            s.media.trim_start_pct = 0.15;
            s.media.trim_end_pct = 0.78;
            s
        },
        none,
    );
    sheet.shot("sheet-whats-new", || whats_new(false), none);
    sheet.shot("sheet-whats-new-update", || whats_new(true), none);
    sheet.shot("sheet-update", || update_sheet(0), none);
    sheet.shot("sheet-update-busy", || update_sheet(1), none);
    sheet.shot("sheet-update-failed", || update_sheet(2), none);
    sheet.shot("sheet-key-empty", || key_modal(0), none);
    sheet.shot("sheet-key", || key_modal(1), none);
    sheet.shot("sheet-key-error", || key_modal(2), none);
    sheet.shot("sheet-key-busy", || key_modal(3), none);
    sheet.shot(
        "sheet-report",
        || {
            let mut s = host();
            s.wp4.report_open = true;
            s.wp4.report_attach_logs = true;
            s.wp4.report_showing_excerpt = true;
            s.wp4.report_excerpt =
                Some("2026-11-30 INFO Launcher started\n2026-11-30 INFO Connected to host".into());
            s
        },
        none,
    );
    sheet.shot(
        "sheet-account",
        || {
            let mut s = host();
            s.wp4.account_overview = Some(from!(serde_json::json!({"signedIn": false})));
            s
        },
        none,
    );
    sheet.shot(
        "sheet-account-signin",
        || {
            let mut s = host();
            s.wp4.account_overview = Some(from!(serde_json::json!({"signedIn": false})));
            s.wp4.flow.screen = crate::settings_state::AccountScreen::SignIn;
            s.wp4.flow_form_error = Some("That email and password don’t match.".into());
            s
        },
        none,
    );

    sheet.shot(
        "menu-capture",
        || {
            let mut s = host();
            s.capture_menu_open = true;
            s
        },
        none,
    );
    sheet.shot(
        "menu-capture-recording",
        || {
            let mut s = host();
            if let Some(c) = s
                .media
                .capture_status
                .as_mut()
                .and_then(|c| c.state.as_mut())
            {
                c.recording = true;
                c.buffering = false;
            }
            s.capture_menu_open = true;
            s
        },
        focus("cap-menu-record"),
    );
    sheet.shot(
        "menu-volume",
        || {
            let mut s = music(host());
            s.chrome.mini_volume_open = true;
            s
        },
        none,
    );
    sheet.shot("bar-music", || music(host()), hover("mini-open-music"));
    sheet.shot("bar-search-focus", host, focus("search-capsule"));
    sheet.shot(
        "menu-account",
        || {
            let mut s = library();
            s.wp4.account_menu_store = Some("steam".into());
            s
        },
        none,
    );
    sheet.shot(
        "menu-account-confirm",
        || {
            let mut s = library();
            s.wp4.account_menu_store = Some("steam".into());
            s.wp4.account_menu_confirm_id = Some("forget:u2".into());
            s
        },
        none,
    );
    for (name, dropdown, section) in [
        (
            "menu-text-size",
            OpenDropdown::TextSize,
            SettingsSection::General,
        ),
        (
            "menu-music-service",
            OpenDropdown::MusicService,
            SettingsSection::General,
        ),
        (
            "menu-fps-position",
            OpenDropdown::FpsPosition,
            SettingsSection::InGame,
        ),
    ] {
        sheet.shot(
            name,
            move || {
                let mut s = at(section);
                s.open_dropdown = Some(dropdown);
                s
            },
            none,
        );
    }
    for (name, target, x, y) in [
        (
            "menu-ctx-search",
            ContextMenuTarget::SearchCapsule,
            60.0,
            30.0,
        ),
        (
            "menu-ctx-capture",
            ContextMenuTarget::CaptureButton,
            1180.0,
            30.0,
        ),
        (
            "menu-ctx-settings",
            ContextMenuTarget::SettingsButton,
            1200.0,
            30.0,
        ),
        (
            "menu-ctx-nav",
            ContextMenuTarget::NavTab(crate::state::Room::Library),
            0.0,
            0.0,
        ),
    ] {
        sheet.shot(
            name,
            move || {
                let mut s = host();
                s.open_context_menu(target.clone(), x, y);
                s
            },
            none,
        );
    }
    sheet.shot("palette", || palette(""), none);
    sheet.shot("palette-query", || palette("el"), none);
    sheet.shot("palette-none", || palette("zzzz"), none);
    sheet.shot(
        "confirm-import",
        || {
            let mut s = at(SettingsSection::General);
            s.wp4.backup_confirm_import = true;
            s
        },
        none,
    );
    sheet.shot(
        "confirm-delete-data",
        || {
            let mut s = at(SettingsSection::About);
            s.wp4.privacy_confirming = true;
            s
        },
        none,
    );
    sheet.shot(
        "confirm-remove-epic",
        || {
            let mut s = at(SettingsSection::Library);
            s.wp4.store_accounts = Some(from!(serde_json::json!({
                "ok": true,
                "epic": {"signedIn": true, "added": [{"key": "e1", "name": "juniper_epic"}]}
            })));
            s.wp4.epic_confirm_remove = Some("e1".into());
            s
        },
        wheel("settings-scroll", 120.0),
    );
    sheet.shot(
        "confirm-sign-out",
        || {
            let mut s = signed_in();
            s.wp4.account_sign_out_confirm = true;
            s
        },
        none,
    );
    sheet.shot(
        "confirm-sign-out-pc",
        || {
            let mut s = signed_in();
            s.wp4.account_session_confirm_remove = Some("d2".into());
            s
        },
        none,
    );
    sheet.shot(
        "menu-download-hours",
        library,
        open_at("set-download-hours-select", |s| {
            s.wp4.download_hours_open = true;
        }),
    );
    sheet.shot(
        "menu-capture-length",
        ingame,
        open_at("cap-set-ch-length", |s| {
            s.media.captures_ui.settings_open_choice = Some("length".into());
        }),
    );
    sheet.shot(
        "menu-capture-days",
        ingame,
        open_at("cap-set-ch-days", |s| {
            s.media.captures_ui.settings_open_choice = Some("days".into());
        }),
    );
    sheet.shot(
        "menu-island-person",
        || {
            let mut s = host();
            s.discord.voice.state = "connected".into();
            s.discord.voice.guild_id = Some("g1".into());
            s.discord.voice.channel_id = Some("c1".into());
            s.island_open_person_menu("u-2".into(), "Juniper".into(), 900.0, 60.0);
            s
        },
        none,
    );
    sheet.shot("tooltip", || music(host()), hover("mini-mute"));
    sheet.shot("toast", toasts, none);
    sheet.shot("notice", long_notices, none);
}
