use super::*;
use crate::game_actions::{PrimaryActionKind, demo_game_properties};
use crate::image_cache::CacheRoom;
use crate::shell;
use crate::state::HostStatus;
use exo_kit::proof::{Proof, settle};
use exo_rpc::{
    GameAchievementRow, GameDetailAchievement, GameExtras, InstallProgress, PlaytimeKind,
    TransferControl,
};
use rune::{Key, KeyEvent, Mods, Runtime};

const LONG_DESCRIPTION: &str = "DESCRIPTION_SENTINEL The city hangs above a bright abyss, and every road home crosses a ruin guarded by old machines. Explore its towers with a small band of unlikely allies, master a precise combat system, and uncover the choices that shaped this world. Beyond the outer wall are forests, frozen observatories, buried stations, and a sea that reflects two moons. Every region adds new quests, equipment, characters, and reasons to return. Traverse flooded aqueducts and wind-carved bridges where each faction remembers the last expedition differently, and every shortcut you unlock reshapes the route back to camp.\n\nCraft modular relics from salvaged automata cores, tune stances between heavy parries and agile dashes, and recruit scouts who chart hidden sanctuaries across the highlands. Dynamic weather shifts visibility across the salt flats, turning familiar ruins into fresh tactical puzzles at dusk. Challenge ancient wardens in optional gauntlets, decode archived telemetry logs left by earlier surveyors, and follow branching companion stories that carry across acts into the final ascent.\n\nWhether you linger over every side contract, chase rare discoveries across the outer archipelago, or push straight through the central spire on higher difficulty tiers, the world responds to the alliances you build and the monuments you restore. This deliberately long store description exercises multi-line wrapping at every supported window size up to 2576x1456, keeps the More control visible whenever text is clipped, and opens the complete in-page reading sheet without ever forcing the game page itself to scroll.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Everything,
    NoAchievementsOrNews,
    PortraitNoDetails,
    Pending,
    NotInstalled,
    Updating,
}

impl Case {
    const ALL: [Self; 6] = [
        Self::Everything,
        Self::NoAchievementsOrNews,
        Self::PortraitNoDetails,
        Self::Pending,
        Self::NotInstalled,
        Self::Updating,
    ];

    /// The four page states the redesign proofs cover.
    const PROOF: [Self; 4] = [
        Self::Everything,
        Self::NotInstalled,
        Self::Updating,
        Self::NoAchievementsOrNews,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Everything => "installed-full",
            Self::NoAchievementsOrNews => "sparse-data",
            Self::PortraitNoDetails => "portrait-art",
            Self::Pending => "details-pending",
            Self::NotInstalled => "not-installed",
            Self::Updating => "updating",
        }
    }
}

fn put(s: &AppState, url: &str, img: &rune::Image) {
    for dim in [
        192.0, 256.0, 320.0, 384.0, 480.0, 720.0, 1280.0, 1920.0, 2560.0,
    ] {
        s.images.borrow_mut().insert(
            format!(
                "rem:{}@{dim:.0}",
                exo_rpc::remote_art::canonical_cache_key(url)
            ),
            Some(img.clone()),
            CacheRoom::Library,
            dim,
            1.0,
        );
    }
}

fn scene_pixels(w: u32, h: u32, portrait: bool) -> Vec<u8> {
    let mut rgba = vec![0; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let sky = y as f32 / h as f32;
            rgba[i] = (24.0 + 80.0 * sky + 50.0 * x as f32 / w as f32) as u8;
            rgba[i + 1] = (50.0 + 90.0 * (1.0 - sky)) as u8;
            rgba[i + 2] = (100.0 + 110.0 * (1.0 - sky)) as u8;
            rgba[i + 3] = 255;
        }
    }
    // A simple traveller in the upper third makes crop/focal mistakes visible.
    let (cx, cy, radius) = if portrait {
        (w / 2, h / 3, w / 7)
    } else {
        (w * 2 / 3, h / 3, h / 10)
    };
    for y in cy.saturating_sub(radius)..(cy + radius * 3).min(h) {
        for x in cx.saturating_sub(radius)..(cx + radius).min(w) {
            let head = (x as i64 - cx as i64).pow(2) + (y as i64 - cy as i64).pow(2)
                < (radius * radius) as i64;
            let shoulders =
                y > cy + radius / 2 && (x as i64 - cx as i64).abs() < (radius * 3 / 4) as i64;
            if head || shoulders {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(if head {
                    &[230, 178, 140, 255]
                } else {
                    &[35, 40, 65, 255]
                });
            }
        }
    }
    rgba
}

fn details(id: &str, case: Case) -> GameDetails {
    let empty = matches!(case, Case::Pending | Case::PortraitNoDetails);
    let sparse = case == Case::NoAchievementsOrNews;
    let rich = matches!(case, Case::Everything | Case::Updating);
    GameDetails {
        ok: true,
        id: id.into(),
        pending: case == Case::Pending,
        description: (!empty).then(|| LONG_DESCRIPTION.into()),
        developer: (!empty).then(|| "Exo Example Studio".into()),
        publisher: (!empty).then(|| "Example Publishing".into()),
        release_date: (!empty).then(|| "2025-04-18".into()),
        genres: if empty || sparse || case == Case::NotInstalled {
            Vec::new()
        } else {
            vec!["Action RPG".into(), "Adventure".into(), "Open world".into()]
        },
        rating_summary: (!empty).then(|| "Very Positive".into()),
        achievements_unlocked: rich.then_some(12),
        achievements_total: rich.then_some(42),
        recent_achievements: if rich {
            (0..6)
                .map(|i| GameDetailAchievement {
                    name: format!("Recent unlock {i}"),
                    global_unlock_percent: Some(18.5),
                    unlocked_at_utc: Some(format!("2026-11-2{}T00:00:00Z", i + 1)),
                })
                .collect()
        } else {
            Vec::new()
        },
        playtime_weeks: if rich {
            vec![30, 90, 0, 45, 120, 60, 180, 240]
        } else {
            Vec::new()
        },
        first_played_utc: (!empty).then(|| "2025-05-01T00:00:00Z".into()),
        last_played_utc: rich.then(|| "2026-12-07T00:00:00Z".into()),
        install_folder: Some("C:\\Games\\Example".into()),
        install_size_bytes: Some(84_000_000_000),
        ..Default::default()
    }
}

fn fixture(case: Case, size: (f32, f32)) -> AppState {
    let id = if case == Case::PortraitNoDetails {
        "gog:portrait"
    } else {
        "steam:730"
    };
    fixture_with_id(case, size, id)
}

/// The same page for a host record whose id is the one in the response.
fn fixture_with_id(case: Case, size: (f32, f32), id: &str) -> AppState {
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let mut s = AppState::with_demo_games();
    s.status = HostStatus::Standalone;
    s.chrome.top_bar_width = size.0;
    s.chrome.window_height = size.1;
    s.sync_budget_for_scale(2.0);
    s.images.borrow_mut().set_budget(512 << 20, 512);
    let hero_url = if case == Case::PortraitNoDetails {
        "https://art.example/portrait.jpg"
    } else {
        "https://art.example/wide.jpg"
    };
    let portrait = case == Case::PortraitNoDetails;
    let (w, h) = if portrait { (600, 900) } else { (1600, 900) };
    let hero = cache.rgba(w, h, scene_pixels(w, h, portrait));
    let _ = hero.wait();
    if portrait {
        s.games[0].cover_url = Some(hero_url.into());
        s.games[0].hero_url = None;
    } else {
        s.games[0].hero_url = Some(hero_url.into());
    }
    put(&s, hero_url, &hero);
    s.games[0].id = id.into();
    // The real hero lookup is keyed by game id and bucket, not by URL.
    for bucket in [256.0, 720.0, 1280.0, 1920.0, 2048.0, 2560.0, 3840.0] {
        s.images.borrow_mut().insert(
            format!("hero:{id}#0@{bucket:.0}"),
            Some(hero.clone()),
            CacheRoom::Library,
            bucket,
            1.0,
        );
    }
    s.games[0].title = if portrait {
        "Portrait Quest".into()
    } else {
        "The Last Expedition".into()
    };
    s.games[0].store = if portrait { "gog" } else { "steam" }.into();
    let installed = case != Case::NotInstalled;
    s.games[0].installed = installed;
    s.games[0].can_install = !installed;
    s.games[0].owned = true;
    s.games[0].update_available = case == Case::Updating;
    s.games[0].playtime_minutes = if matches!(
        case,
        Case::PortraitNoDetails | Case::NoAchievementsOrNews | Case::NotInstalled
    ) {
        0
    } else {
        7_845
    };
    s.games[0].playtime_kind = PlaytimeKind::Exact;
    s.games[0].last_played_utc =
        (matches!(case, Case::Everything | Case::Updating)).then(|| "2026-12-07T00:00:00Z".into());
    s.games[0].size_bytes = installed.then_some(84_000_000_000);
    s.game_page.details_cache.clear();
    s.game_details = None;
    s.game_extras = None;
    s.open_game_page(id);
    let record = (case != Case::PortraitNoDetails).then(|| details(id, case));
    s.game_details = record.clone();
    if let Some(record) = record {
        s.game_page.details_cache.insert(id.into(), record);
    }
    s.game_page.details_busy = (case == Case::Pending).then(|| id.into());
    s.game_extras = Some(GameExtras {
        ok: true,
        achievements_unlocked: (case == Case::Everything).then_some(12),
        achievements_total: (case == Case::Everything).then_some(42),
        achievements: if case == Case::Everything {
            (0..6)
                .map(|i| GameAchievementRow {
                    id: format!("ach-{i}"),
                    name: format!("Recent unlock {i}"),
                    description: "A recent unlock.".into(),
                    icon_url: None,
                    unlocked: true,
                    hidden: false,
                    ..Default::default()
                })
                .collect()
        } else {
            Vec::new()
        },
        install_location: Some("C:\\Games\\Example".into()),
        ..Default::default()
    });
    s.game_props = (case != Case::PortraitNoDetails).then(demo_game_properties);
    if case == Case::Updating {
        s.install_progress = Some(active_transfer());
    }
    s.image_cache = Some(cache);
    s
}

fn runtime(case: Case, size: (f32, f32), scale: f32) -> Runtime<AppState> {
    let mut rt = Proof::runtime(fixture(case, size), shell::view, size, scale);
    settle(&mut rt);
    settle(&mut rt);
    rt
}

const ART_CASES: [(&str, u32, u32); 8] = [
    ("banner-4k", 3840, 1240),
    ("banner-hd", 1920, 620),
    ("wide-hd", 1920, 1080),
    ("wide-4k", 3840, 2160),
    ("capsule", 460, 215),
    ("small", 1024, 768),
    ("portrait", 0, 0),
    ("none", 0, 0),
];

fn art_fixture_with_cover(
    name: &str,
    size: (u32, u32),
    scale: f32,
    source: Option<&rune::Image>,
    cover_px: (u32, u32),
) -> Runtime<AppState> {
    let dims = (size.0 as f32, size.1 as f32);
    let mut s = fixture_with_id(Case::Everything, dims, "local:art");
    s.images.borrow_mut().clear();
    s.games[0].variants.clear();
    s.games[0].store = "local".into();
    s.games[0].launch_target = None;
    s.games[0].hero_url = None;
    s.games[0].cover_url = None;
    let cache = s.image_cache.as_ref().unwrap();
    if let Some(img) = source {
        let dim = AppState::hero_physical_dim(crate::typecast::hero_width(&s).max(dims.0), scale);
        s.images.borrow_mut().insert(
            format!("hero:local:art#0@{dim:.0}"),
            Some(img.clone()),
            CacheRoom::Library,
            dim,
            1.0,
        );
    }
    if name != "none" {
        let url = "https://shared.fastly.steamstatic.com/game-page/library_600x900.jpg";
        let cover = cache.rgba(
            cover_px.0,
            cover_px.1,
            scene_pixels(cover_px.0, cover_px.1, true),
        );
        let _ = cover.wait();
        put(&s, url, &cover);
        s.games[0].cover_url = Some(url.into());
    }
    s.bump_library_revision();
    let mut rt = Proof::runtime(s, shell::view, dims, scale);
    settle(&mut rt);
    settle(&mut rt);
    rt
}

fn art_fixture(
    name: &str,
    size: (u32, u32),
    scale: f32,
    source: Option<&rune::Image>,
) -> Runtime<AppState> {
    art_fixture_with_cover(name, size, scale, source, (120, 180))
}

fn key_source(w: u32, h: u32) -> Option<rune::Image> {
    (w > 0).then(|| {
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let img = cache.rgba(w, h, scene_pixels(w, h, false));
        let _ = img.wait();
        img
    })
}

#[test]
#[ignore = "manual PNG proofs"]
fn render_game_page_native_art() {
    let mut proof = Proof::new();
    let dir = exo_kit::proof::out_dir("exo-proof-game-page-v2");
    for (name, w, h) in ART_CASES {
        let source = key_source(w, h);
        for size in crate::library::return_tests::proof_sizes() {
            let mut rt = art_fixture(name, size, 1.0, source.as_ref());
            proof.save(
                &mut rt,
                size,
                &dir.join(format!("{name}-{}x{}.png", size.0, size.1)),
            );
        }
    }
}

fn store_options(store: &str, size: (u32, u32)) -> Runtime<AppState> {
    let dims = (size.0 as f32, size.1 as f32);
    let id = format!("{store}:730");
    let mut s = fixture_with_id(Case::Everything, dims, &id);
    s.games[0].store = store.into();
    s.games[0].variants.clear();
    s.games[0].family_shared = store == "steam";
    s.games[0].cover_source = None;
    s.game_page.auto_update = Some(true);
    let p = s.game_props.as_mut().unwrap();
    p.store = store.into();
    p.cloud_sync = (store == "epic").then_some(true);
    if store == "steam" {
        p.store_properties = Some("Steam".into());
        p.anti_cheat_launch = Some(exo_rpc::game_types::AntiCheatLaunch {
            value: "with".into(),
            detail: "Online play".into(),
        });
        p.shader_cache_bytes = Some(524_288_000);
    } else {
        p.language = None;
        p.language_choices.clear();
        p.steam_overlay = None;
        p.folder = None;
        p.folder_choices.clear();
        p.beta = None;
        p.beta_choices.clear();
        p.beta_code = false;
        if store == "epic" {
            p.through_steam = Some(true);
            p.content_label = "Add-ons".into();
            p.verify_label = Some("Repair".into());
            p.content.as_mut().unwrap()[0].name = "High resolution textures".into();
        } else {
            p.content = None;
            p.verify_label = None;
            p.launch_options = None;
            p.launch_options_note = Some("Managed by Riot".into());
        }
    }
    s.apply_upscalers_status(&id, host_upscaler_status(&id));
    s.bump_library_revision();
    let mut rt = Proof::runtime(s, shell::view, dims, 1.0);
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    open_settings(&mut rt);
    settle(&mut rt);
    rt
}

#[test]
#[ignore = "manual PNG proofs"]
fn render_game_page_store_options() {
    let mut proof = Proof::new();
    let dir = exo_kit::proof::out_dir("exo-proof-game-page-v2");
    for size in crate::library::return_tests::proof_sizes() {
        for store in ["steam", "epic", "riot"] {
            let mut rt = store_options(store, size);
            proof.save(
                &mut rt,
                size,
                &dir.join(format!("options-{store}-{}x{}.png", size.0, size.1)),
            );
        }
    }
}

fn show_groups(rt: &mut Runtime<AppState>, show: bool) {
    rt.update(|s, _| {
        s.library_all_games = show;
        s.lib.grouped = show;
    });
    settle(rt);
    assert_eq!(rt.presented("library-list").is_some(), show);
}

fn primary_fixture(case: Case) -> Runtime<AppState> {
    let mut rt = runtime(case, (1600.0, 900.0), 1.0);
    rt.update(|s, _| {
        s.install_progress = None;
        s.games[0].can_install = true;
    });
    settle(&mut rt);
    rt
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0
}

fn count_key(rt: &Runtime<AppState>, key: &str) -> usize {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| e.key.as_deref() == Some(key))
        .count()
}

fn texts(rt: &Runtime<AppState>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

/// The elements under one rail row (the tile with this game id and all its
/// descendants), so a check can say what that row shows rather than what
/// the whole window says.
fn tile_scope(rt: &Runtime<AppState>, game_id: &str) -> Vec<rune::ElementInfo> {
    // Parent links index the unfiltered list, so keep every element and
    // let the readers skip the ones that are exiting.
    let elements = rt.elements();
    let Some(root) = elements
        .iter()
        .position(|e| e.key.as_deref() == Some(&format!("tile-{game_id}")))
    else {
        panic!("the rail has no row for {game_id}");
    };
    let mut inside = vec![root];
    let mut grew = true;
    while grew {
        grew = false;
        for (i, e) in elements.iter().enumerate() {
            if inside.contains(&i) || !e.parent.is_some_and(|p| inside.contains(&p)) {
                continue;
            }
            inside.push(i);
            grew = true;
        }
    }
    inside.into_iter().map(|i| elements[i].clone()).collect()
}

fn tile_texts(rt: &Runtime<AppState>, game_id: &str) -> Vec<String> {
    tile_scope(rt, game_id)
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn tile_subtitle(rt: &Runtime<AppState>, game_id: &str) -> Option<String> {
    let statuses: Vec<String> = tile_scope(rt, game_id)
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k == format!("row-status-{game_id}"))
        })
        .filter_map(|e| e.text)
        .collect();
    assert!(
        statuses.len() <= 1,
        "the rail row carries at most one subtitle: {statuses:?}"
    );
    statuses.into_iter().next()
}

fn tile_dots(rt: &Runtime<AppState>, game_id: &str) -> usize {
    tile_scope(rt, game_id)
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with(&format!("row-activity-{game_id}")))
        })
        .count()
}

fn assert_page(case: Case, size: (f32, f32), scale: f32) {
    let rt = runtime(case, size, scale);
    let context = format!("{} {size:?} scale={scale}", case.name());
    assert!(
        rt.presented("library-detail-scroll").is_none(),
        "{context}: old page scroll returned"
    );
    let page = rect(&rt, "gp2-page");
    assert!(
        page[1] >= 0.0 && page[1] + page[3] <= size.1 + 0.5,
        "{context}: page {page:?}"
    );
    let hero = rect(&rt, "gp2-hero");
    let title = rect(&rt, "gp2-hero-title");
    let actions = rect(&rt, "gp2-action-row");
    let body = rect(&rt, "gp2-body");
    assert!(
        title[1] >= hero[1] - 0.5 && title[1] + title[3] <= actions[1] + 0.5,
        "{context}: the title sits in the hero above the actions: {title:?} {actions:?}"
    );
    assert!(
        actions[1] + actions[3] <= hero[1] + hero[3] + 0.5 && hero[1] + hero[3] < page[1] + page[3],
        "{context}: the actions close the hero and the page shows below it: {actions:?} {hero:?}"
    );
    assert!(
        (body[1] - (hero[1] + hero[3])).abs() <= 0.5,
        "{context}: the body follows the hero: {body:?} after {hero:?}"
    );
    if matches!(case, Case::PortraitNoDetails) {
        assert!(
            rt.presented("gp2-hero-portrait").is_some(),
            "{context}: portrait-only game needs its cover"
        );
    } else {
        let art = rect(&rt, "gp2-hero-art");
        assert!(
            art[1] <= page[1] + 0.5 && art[1] + art[3] >= page[1] + page[3] - 0.5,
            "{context}: wide art stands behind the whole page: {art:?} in {page:?}"
        );
    }
    assert!(
        rt.presented("gp2-pin-button").is_some()
            && rt.presented("gp2-captures-button").is_some()
            && rt.presented("gp2-options").is_some(),
        "{context}: the page needs Pin, Screenshots and clips and its settings"
    );
    for key in [
        "gp2-hero-facts",
        "gp2-hero-stats",
        "gp2-news",
        "gp2-screenshots",
        "gp2-screenshot-grid",
        "gp2-manage-summary",
        "gp2-manage-open",
        "gp2-options-back",
        "gp2-your-play-card",
        "gp2-achievements-card",
        "gp2-achievements-ring",
        "gp2-tile-genres",
        "gp2-top-right-pending",
        "gp2-transfer-bar",
        "gp2-transfer-meta",
    ] {
        assert!(
            rt.presented(key).is_none(),
            "{context}: removed {key} is back on the page"
        );
    }
    let allowed = [
        "gp-actions",
        "gp-play",
        "gp-install",
        "gp-update",
        "gp-resume",
        "gp-stop",
        "gp-buy",
        "gp-unavailable",
        "gp-queued",
        "gp-transfer",
        "gp-transfer-fill",
    ];
    let stray = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| !e.path.split('/').any(|part| part == "gp2-options"))
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with("gp-") && !allowed.contains(&k.as_str()))
        .collect::<Vec<_>>();
    assert!(
        stray.is_empty(),
        "{context}: settings controls drew outside the Settings section: {stray:?}"
    );
    let all = texts(&rt);
    for note in [
        "Not reported by the host",
        "Never played",
        "No description from the store yet.",
    ] {
        assert!(
            all.iter().all(|t| !t.contains(note)),
            "{context}: grey note {note:?} is back: {all:?}"
        );
    }
    match case {
        Case::Everything | Case::Updating => {
            let desc = rect(&rt, "gp2-about-text");
            assert!(
                desc[3] > 0.0
                    && desc[3]
                        <= ABOUT_LINES as f32 * about_font(scaled(CONTENT_MAX)).line_px() + 1.0,
                "{context}: description escapes its {ABOUT_LINES} lines: {desc:?}"
            );
            assert!(
                all.iter().any(|t| t.contains("DESCRIPTION_SENTINEL")),
                "{context}: description data missing"
            );
            assert!(
                rt.presented("gp2-about-more").is_some(),
                "{context}: long description has no More control"
            );
            for key in [
                "gp2-tile-playtime",
                "gp2-tile-last-played",
                "gp2-tile-size",
                "gp2-tile-released",
                "gp2-tile-credit",
                "gp2-tile-publisher",
                "gp2-see-all",
                "gp2-hero-meta",
            ] {
                assert!(
                    rt.presented(key).is_some(),
                    "{context}: known data must show {key}"
                );
            }
            assert!(
                all.iter()
                    .any(|t| t == "Action RPG · Adventure · Open world"),
                "{context}: genres read as one line over the title: {all:?}"
            );
            assert!(
                all.iter().any(|t| t == "29%"),
                "{context}: the achievements percent must read unlocked of total: {all:?}"
            );
            assert!(
                all.iter().any(|t| t == "12 of 42 unlocked"),
                "{context}: the count must match the record: {all:?}"
            );
            let awards = rect(&rt, "gp2-achievements");
            for key in [
                "gp2-achievements-percent",
                "gp2-achievements-bar",
                "gp2-unlock-0",
            ] {
                let r = rect(&rt, key);
                assert!(
                    r[0] >= awards[0] - 0.5
                        && r[0] + r[2] <= awards[0] + awards[2] + 0.5
                        && r[1] >= awards[1] - 0.5
                        && r[1] + r[3] <= awards[1] + awards[3] + 0.5,
                    "{context}: {key} belongs to the achievements block: {r:?} in {awards:?}"
                );
            }
            assert!(all.iter().any(|t| t == "Recent unlock 0"));
            assert!(all.iter().any(|t| t == "18.5% of players"));
            assert_eq!(
                count_key(&rt, "gp2-transfer-detail"),
                usize::from(case == Case::Updating),
                "{context}: one detail line exactly while transferring"
            );
            assert_eq!(
                count_key(&rt, "gp-transfer"),
                usize::from(case == Case::Updating),
                "{context}: one progress control exactly while transferring"
            );
        }
        Case::NoAchievementsOrNews | Case::NotInstalled => {
            for key in [
                "gp2-achievements",
                "gp2-see-all",
                "gp2-hero-meta",
                "gp2-tile-playtime",
            ] {
                assert!(
                    rt.presented(key).is_none(),
                    "{context}: unknown data must not draw {key}"
                );
            }
            assert!(
                rt.presented("gp2-tile-last-played").is_none(),
                "{context}: an unplayed game has no last-played fact"
            );
            assert!(
                rt.presented("gp2-about-text").is_some(),
                "{context}: the description still shows"
            );
            assert!(
                all.iter().all(|t| !t.contains("Unknown")),
                "{context}: no placeholder values: {all:?}"
            );
            let card = rect(&rt, "gp2-details-card");
            let first = if case == Case::NotInstalled {
                rect(&rt, "gp2-tile-released")
            } else {
                rect(&rt, "gp2-tile-size")
            };
            assert!(
                (first[0] - card[0]).abs() <= 0.5 && (first[1] - card[1]).abs() <= 0.5,
                "{context}: missing facts leave no empty cell at the start: {first:?} in {card:?}"
            );
        }
        Case::PortraitNoDetails => {
            assert!(
                rt.presented("gp2-about").is_none(),
                "{context}: no description means no empty About section"
            );
            assert!(
                rt.presented("gp2-details-card").is_some(),
                "{context}: the facts it does have still show"
            );
        }
        Case::Pending => {
            assert!(
                rt.presented("gp2-about-skeleton").is_some(),
                "{context}: About skeleton missing"
            );
            assert!(
                rt.presented("gp2-details-card").is_some(),
                "{context}: the facts keep their place while details load"
            );
        }
    }
    assert!(
        rt.presented("gp2-page").is_some() && rt.presented("top-bar").is_some(),
        "{context}: page or top bar missing"
    );
}

#[test]
#[ignore = "writes rendered game-page chrome proofs to EXO_TOPBAR_PROOFS"]
fn render_topbar_game_page_proofs() {
    let path =
        std::path::PathBuf::from(std::env::var_os("EXO_TOPBAR_PROOFS").expect("proof directory"));
    std::fs::create_dir_all(&path).unwrap();
    let mut proof = Proof::new();
    for size in [(1280, 720), (1920, 1080), (2560, 1440)] {
        let stem = format!("game-page-{}x{}", size.0, size.1);
        let mut rt = runtime(Case::Everything, (size.0 as f32, size.1 as f32), 1.0);
        let rgba = proof.save(&mut rt, size, &path.join(format!("{stem}.png")));
        let tile = rect(&rt, "gp2-tile-playtime");
        let image = image::RgbaImage::from_raw(size.0, size.1, rgba).unwrap();
        let crop = image::imageops::crop_imm(
            &image,
            tile[0] as u32,
            tile[1] as u32,
            tile[2] as u32,
            tile[3] as u32,
        );
        let crop = crop.to_image();
        image::imageops::resize(
            &crop,
            crop.width() * 4,
            crop.height() * 4,
            image::imageops::FilterType::Nearest,
        )
        .save(path.join(format!("{stem}-playtime-4x.png")))
        .unwrap();
    }
}

fn achievement_rows() -> serde_json::Value {
    use serde_json::json;
    let mut entries = vec![
        json!({"name":"Common award","globalUnlockPercent":80.0}),
        json!({"name":"Old unlock","unlocked":true,"unlockedAtUtc":"2025-01-01T08:30:00Z"}),
        json!({"name":"Hidden achievement","hidden":true,"description":"Hidden achievement","globalUnlockPercent":8.5}),
        json!({"name":"New unlock","unlocked":true,"unlockedAtUtc":"2026-12-09T10:00:00Z","globalUnlockPercent":2.4}),
        json!({"name":"Rare award","globalUnlockPercent":1.2}),
    ];
    entries.extend((5..36).map(|i|json!({"name":format!("Award {i:02}"),"description":"Find a new route through the mountains."})));
    json!({"ok":true,"achievementsUnlocked":2,"achievementsTotal":36,"achievements":entries})
}

fn open_settings(rt: &mut Runtime<AppState>) {
    rt.update(|s, _| s.game_page.manage_open = true);
    rt.settle_all();
}

fn click_key(rt: &mut Runtime<AppState>, key: &str) {
    let target = key.to_owned();
    rt.update(|_, tx| tx.scroll_key_to(target, 240.0));
    settle(rt);
    let r = rect(rt, key);
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.settle_all();
}

/// Focus the Discord tab before sending its shell shortcut.
fn shortcuts_open_in_discord(rt: &mut Runtime<AppState>, t: f64) {
    assert!(rt.presented("discord-host-stage").is_some());
    rt.update(|_, tx| tx.focus("nav-discord", true));
    rt.frame(t);
    rt.key(KeyEvent {
        key: Key::Text("?".into()),
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(t + 0.1);
    assert!(
        rt.state.chrome.shortcuts_open,
        "?' must open shortcuts in Discord once the page sheet is gone"
    );
    rt.state.chrome.shortcuts_open = false;
}

fn from_freetogame(mut s: AppState) -> AppState {
    if let Some(d) = s.game_details.as_mut() {
        d.source = Some("FreeToGame".into());
    }
    if let Some(d) = s.game_page.details_cache.get_mut("steam:730") {
        d.source = Some("FreeToGame".into());
    }
    s
}

fn host_upscaler_status(game_id: &str) -> exo_rpc::GameUpscalersStatus {
    exo_rpc::GameUpscalersStatus {
        ok: true,
        game_id: game_id.into(),
        has_upscalers: true,
        up_to_date: false,
        has_updates: true,
        can_restore: false,
        anti_cheat_class: exo_rpc::AntiCheatClass::OfflineAntiCheat,
        policy: "allowed".into(),
        files: vec![exo_rpc::GameUpscalerFile {
            file_name: "nvngx_dlss.dll".into(),
            relative_path: "nvngx_dlss.dll".into(),
            display_name: "DLSS".into(),
            family: "DLSS".into(),
            current_version: Some("3.7.0".into()),
            latest_version: Some("4.2.0".into()),
            latest_release: Some("dlss-4.2".into()),
            state: "outdated".into(),
            can_update: true,
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// The host after an interrupted pair update: the first file was replaced
/// and can be put back, the second still has an update waiting.
fn host_upscaler_status_interrupted_pair(game_id: &str) -> exo_rpc::GameUpscalersStatus {
    exo_rpc::GameUpscalersStatus {
        ok: true,
        game_id: game_id.into(),
        has_upscalers: true,
        up_to_date: false,
        has_updates: true,
        can_restore: true,
        anti_cheat_class: exo_rpc::AntiCheatClass::OfflineAntiCheat,
        policy: "allowed".into(),
        files: vec![
            exo_rpc::GameUpscalerFile {
                file_name: "nvngx_dlss.dll".into(),
                relative_path: "nvngx_dlss.dll".into(),
                display_name: "DLSS".into(),
                family: "DLSS".into(),
                current_version: Some("4.2.0".into()),
                latest_version: Some("4.2.0".into()),
                state: "updated".into(),
                can_restore: true,
                ..Default::default()
            },
            exo_rpc::GameUpscalerFile {
                file_name: "libxess.dll".into(),
                relative_path: "libxess.dll".into(),
                display_name: "XeSS".into(),
                family: "XeSS".into(),
                current_version: Some("1.0.0".into()),
                latest_version: Some("1.3.0".into()),
                latest_release: Some("xess-1.3".into()),
                state: "outdated".into(),
                can_update: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

fn page_with_upscalers(props_loaded: bool) -> Runtime<AppState> {
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.apply_upscalers_status("steam:730", host_upscaler_status("steam:730"));
    if !props_loaded {
        s.game_props = None;
    }
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);
    rt
}

fn ctrl_key(rt: &mut Runtime<AppState>, ch: char) {
    rt.key(KeyEvent {
        key: Key::Command(ch),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
}

/// Runs one of the page exits that does not go through the shell's scrim.
fn exit_page(rt: &mut Runtime<AppState>, action: &str) {
    match action {
        "all games" => rt.update(|s, _| s.open_all_games()),
        "select mode" => rt.update(|s, _| s.enter_select_mode()),
        _ => rt.update(|s, _| s.select_game_in_library("demo:cs2", None)),
    }
    rt.frame(0.3);
}

/// Steam's own update: Exo did not start it, so the host hands the user to
/// Steam's downloads page instead of a Pause it cannot perform.
fn active_transfer() -> InstallProgress {
    InstallProgress {
        game_id: Some("steam:730".into()),
        phase: "downloading".into(),
        percent: 50.0,
        bytes_downloaded: 1_073_741_824,
        bytes_to_download: 2_147_483_648,
        bytes_per_second: 10_485_760,
        status: None,
        can_cancel: false,
        can_pause: false,
        control: TransferControl::OpenStore,
        store_url: Some("steam://open/downloads".into()),
        is_active: true,
    }
}

/// A job Exo runs itself (Epic through legendary): Pause stops it.
fn active_transfer_pausable(game_id: &str) -> InstallProgress {
    InstallProgress {
        game_id: Some(game_id.into()),
        phase: "downloading".into(),
        percent: 50.0,
        bytes_downloaded: 1_073_741_824,
        bytes_to_download: 2_147_483_648,
        bytes_per_second: 10_485_760,
        status: None,
        can_cancel: true,
        can_pause: true,
        control: TransferControl::Pause,
        store_url: None,
        is_active: true,
    }
}

/// A job no one on this PC can pause from here: a Riot install Exo started,
/// or a local copy. Neither Pause nor Steam can manage it.
fn active_transfer_unmanageable(game_id: &str) -> InstallProgress {
    InstallProgress {
        game_id: Some(game_id.into()),
        phase: "installing".into(),
        percent: 40.0,
        bytes_downloaded: 0,
        bytes_to_download: 0,
        bytes_per_second: 0,
        status: None,
        can_cancel: false,
        can_pause: false,
        control: TransferControl::None,
        store_url: None,
        is_active: true,
    }
}

fn shot_png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(w, h, scene_pixels(w, h, false))
        .expect("rgba pixels")
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode png");
    out.into_inner()
}

fn gamepad(rt: &mut Runtime<AppState>, action: crate::gamepad::GamepadAction, t: f64) {
    rt.update(|s, tx| {
        let _ = s.apply_gamepad_action_if(action, tx);
    });
    rt.settle_all();
    rt.frame(t);
}

#[test]
#[ignore = "writes the real-page GPU proofs under swarm/game-page-v2"]
fn render_game_page_v2_proofs() {
    let root = std::env::var_os("EXO_PROOF_DIR")
        .or_else(|| std::env::var_os("EXO_GAME_PAGE_V2_PROOF_DIR"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:/Exo Projects/Exo Launcher/swarm/game-page-v2".into());
    let sizes = [(2576.0, 1456.0), (1920.0, 1080.0), (1280.0, 720.0)];
    let mut proof = Proof::new();
    // The four page states the redesign covers.
    let redesign = root.join("proofs-redesign-r2");
    std::fs::create_dir_all(&redesign).expect("create the redesign proof directory");
    for (case, kind, name) in [
        (Case::Everything, PrimaryActionKind::Play, "starting"),
        (Case::NotInstalled, PrimaryActionKind::Install, "installing"),
        (Case::Updating, PrimaryActionKind::Update, "updating"),
        (Case::NotInstalled, PrimaryActionKind::None, "requirements"),
    ] {
        let mut rt = primary_fixture(case);
        rt.update(|s, _| {
            if kind == PrimaryActionKind::None {
                s.offer_requirements(
                    "steam:730".into(),
                    vec![exo_rpc::MissingRequirement {
                        id: "dx".into(),
                        name: "DirectX".into(),
                        can_offer_install: true,
                    }],
                );
            } else {
                s.game_page.pending_actions.insert("steam:730".into(), kind);
            }
        });
        settle(&mut rt);
        proof.save(
            &mut rt,
            (1600, 900),
            &redesign.join(format!("primary-{name}.png")),
        );
    }
    let mut rt = Proof::runtime(
        from_freetogame(fixture(Case::Everything, (1600.0, 900.0))),
        shell::view,
        (1600.0, 900.0),
        1.0,
    );
    settle(&mut rt);
    settle(&mut rt);
    proof.save(&mut rt, (1600, 900), &redesign.join("about-freetogame.png"));
    for name in ["loading", "refresh", "all"] {
        let mut rt = runtime(Case::Everything, (1600., 900.), 1.);
        rt.update(|s, _| {
            if name == "loading" {
                s.game_extras = None;
                s.game_page.extras_loading = true;
            } else {
                s.apply_game_extras(
                    "steam:730".into(),
                    serde_json::from_value(achievement_rows()).unwrap(),
                );
                s.game_page.achievements_open = name == "all";
                s.game_page.extras_loading = name == "refresh";
            }
        });
        settle(&mut rt);
        proof.save(
            &mut rt,
            (1600, 900),
            &redesign.join(format!("achievements-{name}.png")),
        );
    }
    for case in Case::PROOF {
        for size in sizes {
            for scale in [1.0, 1.5] {
                let mut rt = runtime(case, size, scale);
                proof.save(
                    &mut rt,
                    ((size.0 * scale) as u32, (size.1 * scale) as u32),
                    &redesign.join(format!(
                        "{}-{}x{}-scale-{scale}.png",
                        case.name(),
                        size.0 as u32,
                        size.1 as u32
                    )),
                );
            }
        }
    }
    // Mid-transfer, whole window: the page's one progress control, the top
    // bar standing down and the rail's quiet dot.
    let progress = root.join("proofs-progress-once");
    std::fs::create_dir_all(&progress).expect("create the progress proof directory");
    for size in sizes {
        let mut rt = runtime(Case::Updating, size, 1.0);
        proof.save(
            &mut rt,
            (size.0 as u32, size.1 as u32),
            &progress.join(format!("updating-{}x{}.png", size.0 as u32, size.1 as u32)),
        );
    }
}

mod actions;
mod art;
mod editing;
mod layout;
mod navigation;
mod options;
#[cfg(windows)]
mod removal;
mod stats;
mod transfers;
mod upscalers;
