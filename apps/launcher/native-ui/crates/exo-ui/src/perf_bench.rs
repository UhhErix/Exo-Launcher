use crate::discord_md;
use crate::image_cache::{CacheRoom, ImageLruCache};
use crate::shell;
use crate::state::{AppState, Room};
use exo_rpc::{DiscordUser, Game, LibraryFolder};
use rune::{Env, ImageCache, Runtime};
use std::collections::HashMap;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

fn make_synthetic_games(count: usize) -> Vec<Game> {
    (0..count)
        .map(|i| Game {
            id: format!("steam:{}", 100_000 + i),
            title: format!("Benchmark Title {i:04}"),
            store: "steam".into(),
            stores: vec!["steam".into()],
            installed: i % 3 == 0,
            owned: true,
            entitlement_state: Some("owned".into()),
            primary_action: Some(if i % 3 == 0 { "play" } else { "install" }.into()),
            playtime_minutes: (i as u64 * 17) % 12_000,
            size_bytes: Some(25_000_000_000 + (i as u64) * 1_000_000),
            last_played_utc: Some("2026-11-28T12:00:00Z".into()),
            ..Default::default()
        })
        .collect()
}

fn make_synthetic_folders(
    games: &[Game],
    folder_count: usize,
    per_folder: usize,
) -> Vec<LibraryFolder> {
    (0..folder_count)
        .map(|f| {
            let start = f * per_folder;
            let end = (start + per_folder).min(games.len());
            LibraryFolder {
                id: format!("folder-{f}"),
                name: format!("Folder {f}"),
                color: Some("cobalt".into()),
                sort: None,
                art: None,
                games: games[start..end].iter().map(|g| g.id.clone()).collect(),
            }
        })
        .collect()
}

#[test]
#[ignore]
fn bench_exo_ui_all_games_grid() {
    for &(n_games, n_folders, per_folder, frames) in &[
        (500usize, 10usize, 20usize, 20usize),
        (1200usize, 15usize, 25usize, 12usize),
    ] {
        let mut s = AppState::default();
        s.games = make_synthetic_games(n_games);
        s.settings.library_folders = make_synthetic_folders(&s.games, n_folders, per_folder);
        s.room = Room::Library;
        s.library_all_games = true;
        s.visible_limit = n_games;
        s.bump_library_revision();

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);

        let mut times_us = Vec::with_capacity(frames);
        for i in 0..frames {
            let t0 = Instant::now();
            rt.frame((i + 2) as f64 / 60.0);
            times_us.push(t0.elapsed().as_secs_f64() * 1_000_000.0);
        }
        times_us.sort_by(|a, b| a.total_cmp(b));
        let median_ms = times_us[times_us.len() / 2] / 1000.0;
        let min_ms = times_us[0] / 1000.0;
        let instances = rt.instances.len();
        println!(
            "[BENCH] all_games_grid(games={n_games}, folders={n_folders}x{per_folder}): median={median_ms:.3} ms/frame, min={min_ms:.3} ms/frame, instances={instances}"
        );
    }
}

#[test]
#[ignore]
fn bench_image_lru_cache_churn() {
    let ic = ImageCache::new(Arc::new(|| {}));
    let sample_imgs: Vec<_> = (0..16)
        .map(|i| {
            let img = ic.rgba(4, 4, vec![(i * 15) as u8; 64]);
            let _ = img.wait();
            img
        })
        .collect();

    let t0 = Instant::now();
    let mut lru = ImageLruCache::new(256 << 20, 384);
    for i in 0..4_000usize {
        let key = format!("cov:game-{i}");
        let img = sample_imgs[i % sample_imgs.len()].clone();
        lru.insert(key, Some(img), CacheRoom::Library, 256.0, 1.0);
        if i % 3 == 0 && i >= 10 {
            let probe = format!("cov:game-{}", i - 5);
            black_box(lru.get(&probe, None));
        }
    }
    let churn_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    lru.set_budget(64 << 20, 32);
    let shrink_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    for i in 0..6_000usize {
        lru.mark_failed(format!("fail:url-{i}"), CacheRoom::Store);
    }
    let failed_ms = t2.elapsed().as_secs_f64() * 1000.0;

    println!(
        "[BENCH] image_lru_cache: churn_4000={churn_ms:.3} ms, shrink_384_to_32={shrink_ms:.3} ms, fail_6000={failed_ms:.3} ms, total={:.3} ms",
        churn_ms + shrink_ms + failed_ms
    );
}

#[test]
#[ignore]
fn bench_discord_md_parse() {
    let mentions = vec![
        DiscordUser {
            id: "123456789012345678".into(),
            username: "erix".into(),
            global_name: Some("Erix".into()),
            ..Default::default()
        },
        DiscordUser {
            id: "987654321098765432".into(),
            username: "squad".into(),
            global_name: Some("SquadLead".into()),
            ..Default::default()
        },
    ];
    let mut channels = HashMap::new();
    channels.insert("555555555555555555".to_string(), "general".to_string());
    channels.insert("&777777777777777777".to_string(), "Mods".to_string());

    // 1) Pathological unclosed markdown (4 KB)
    let mut patho = String::with_capacity(4200);
    for _ in 0..180 {
        patho.push_str("alpha `beta *gamma **delta ||eps ~~zeta __eta <theta [iota :kappa ");
    }
    let t0 = Instant::now();
    let mut total_plain = 0usize;
    for _ in 0..40 {
        let p =
            discord_md::parse_inline_with_channels(black_box(&patho), &mentions, &channels, false);
        total_plain += p.plain.len();
    }
    let patho_ms = t0.elapsed().as_secs_f64() * 1000.0;

    // 2) Realistic rich chat messages (200 messages x 40 passes = 8,000 parses)
    let rich_samples = [
        "Hey <@123456789012345678> check out <#555555555555555555> for **48 kHz** `DFN3` benchmarks! https://getexo.app/changelog",
        "Wait ||spoiler text with **bold** inside|| and ~~old build~~ __underlined__ *italic* <t:1795900000:f>",
        "Custom <:exo_gg:111222333444555666> and <a:spin:222333444555666777> [Exo Docs](https://getexo.app/help) @everyone <@&777777777777777777>",
        "Plain conversational message without any markdown formatting at all, just discussing frame times and frametime pacing in competitive shooters.",
    ];
    let t1 = Instant::now();
    for _ in 0..2000 {
        for sample in &rich_samples {
            let p = discord_md::parse_inline_with_channels(
                black_box(sample),
                &mentions,
                &channels,
                false,
            );
            total_plain += p.plain.len();
        }
    }
    let rich_ms = t1.elapsed().as_secs_f64() * 1000.0;

    println!(
        "[BENCH] discord_md: pathological_4kb_x40={patho_ms:.3} ms ({:.1} us/msg), rich_8000_msgs={rich_ms:.3} ms ({:.2} us/msg), checksum={total_plain}",
        patho_ms * 1000.0 / 40.0,
        rich_ms * 1000.0 / 8000.0
    );
}
