use super::{AppState, Game, Instant, measure_allocs, measure_thread_allocs};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::hint::black_box;

#[test]
pub(super) fn check_allocations() {
    fn budget<T>(name: &str, max_ops: u64, max_bytes: u64, f: impl FnOnce() -> T) -> T {
        let (value, ops, bytes) = measure_thread_allocs(f);
        eprintln!("[library] {name}: {ops} allocations, {bytes} bytes");
        assert!(
            ops <= max_ops && bytes <= max_bytes,
            "{name}: {ops}/{max_ops} allocations, {bytes}/{max_bytes} bytes"
        );
        value
    }

    let mut s = AppState::for_host_pipe();
    s.games = super::make_library_games(200);
    s.library_all_games = true;
    s.bump_library_revision();
    let first = s.games[0].id.clone();
    s.selected_game_id = Some(first.clone());
    let active = budget("active copy", 0, 0, || s.active_game_view(&s.games[0]));
    assert_eq!(active.id, first);
    assert_eq!(
        budget("open id", 1, 256, || s.current_open_game_id()).as_deref(),
        Some(first.as_str())
    );
    s.library_snapshot();
    s.bump_library_revision();
    assert_eq!(
        budget("refresh", 800, 64 * 1024, || s.library_snapshot())
            .view_tiles
            .len(),
        200
    );
    s.library_search.text = "title 080".into();
    assert_eq!(
        budget("filter", 24, 2048, || s.library_snapshot())
            .view_tiles
            .len(),
        1
    );
    s.library_search.text.clear();
    s.library_snapshot();
    s.lib.selecting = true;
    budget("toggle", 8, 1024, || s.toggle_pick_game(&first, false));
    let (games, count) = budget("selection", 4, 256, || s.picked_visible_games());
    assert_eq!((games.len(), count), (1, 200));
    assert_eq!(games[0].id, first);
    assert!(
        !budget("toolbar", 200, 48 * 1024, || {
            crate::select_bar::select_bar_overlay(&s)
        })
        .is_empty()
    );
    s.exit_select_mode();
    s.palette_open = true;
    s.palette_query.text = "edition".into();
    let mut rt = rune::Runtime::new(
        s,
        crate::shell::view,
        (1920.0, 1080.0),
        rune::Env::new(true, 1.0),
    );
    let results = budget("rank", 500, 64 * 1024, || {
        crate::palette::cached_palette_results(&rt.state)
    });
    assert_eq!(
        results
            .items
            .iter()
            .filter(|r| r.group == "Library")
            .count(),
        50
    );
    let down = rune::KeyEvent {
        key: rune::Key::Down,
        mods: rune::Mods::default(),
    };
    budget("arrow", 24, 12 * 1024, || {
        rt.update(|s, tx| {
            assert!(crate::palette::handle_palette_key(s, &down, tx));
        })
    });
    assert_eq!(rt.state.palette_index, 1);
    rt.state.palette_open = false;
    for (name, grouped, key, step) in [
        ("page", false, rune::Key::PageDown, 8),
        ("row", true, rune::Key::Down, 1),
    ] {
        rt.state.lib.grouped = grouped;
        let order: Vec<_> = if grouped {
            crate::library::list_ids(&rt.state)
        } else {
            rt.state
                .library_snapshot()
                .view_tiles
                .iter()
                .map(|&i| rt.state.games[i].id.clone())
                .collect()
        };
        rt.state.selected_game_id = Some(order[0].clone());
        budget(name, 60, 32 * 1024, || {
            rt.update(|s, tx| {
                assert!(crate::library_state::handle_library_key(s, &key.into(), tx));
            });
        });
        assert_eq!(rt.state.selected_game_id.as_ref(), Some(&order[step]));
    }
    rt.state.lib.grouped = false;
    budget("type-and-clear", 40, 24 * 1024, || {
        rt.update(|s, tx| {
            let letter = rune::Key::Text("7".into()).into();
            assert!(crate::library_state::handle_library_key(s, &letter, tx));
            assert_eq!(s.library_snapshot().view_tiles.len(), 38);
            assert!(crate::library_state::handle_library_key(
                s,
                &rune::Key::Escape.into(),
                tx
            ));
            assert_eq!(s.library_snapshot().view_tiles.len(), 200);
        });
    });
}

fn redraw(mut s: AppState, focus: &str) {
    s.status = super::HostStatus::Connected;
    s.settings.onboarding_complete = Some(true);
    s.chrome.window_focused = true;
    s.remote_cache_dir = None;
    let target = match focus {
        "stage" => {
            crate::typecast::home(&mut s);
            "home-all-games"
        }
        "groups" => {
            s.lib.grouped = true;
            "library-list"
        }
        "detail" => {
            let id = s.games.iter().find(|g| g.installed).unwrap().id.clone();
            s.open_game_page(&id);
            "gp2-back"
        }
        _ => "library-all-games-scroll",
    };
    let mut rt = exo_kit::proof::Proof::runtime(s, crate::shell::view, (2560.0, 1440.0), 1.0);
    rt.poll = Some(crate::poll_state);
    super::settle(&mut rt);
    assert!(
        rt.presented(target).is_some(),
        "{focus}: {target} not mounted"
    );
    run(
        focus,
        |_| {
            let before = rt.stats.commits;
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.stats.commits, before + 1);
            assert!(rt.presented(target).is_some());
            1
        },
        48,
    );
    assert!(rt.presented(target).is_some());
}

fn run(name: &str, mut step: impl FnMut(usize) -> usize, count: usize) {
    let mut work = || (0..count).map(&mut step).fold(0usize, usize::wrapping_add);
    let (expected, allocs, bytes) = measure_allocs(&mut work);
    let passes = std::env::var("EXO_BENCH_PASSES")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(4);
    let start = Instant::now();
    for _ in 0..passes {
        assert_eq!(black_box(work()), expected);
    }
    let ns = start.elapsed().as_nanos() / (count as u128 * passes as u128);
    println!("{name}: n={count}, check={expected}, {allocs} allocations, {bytes} bytes");
    println!("strobe:metric {name}_ns={ns}");
}

#[test]
#[ignore = "local workload: set EXO_BENCH_LIBRARY to a JSON array of games"]
fn library_inputs() {
    let path = std::env::var_os("EXO_BENCH_LIBRARY").unwrap();
    let games: Vec<Game> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut s = AppState::default();
    s.games = games;
    s.library_all_games = true;
    s.bump_library_revision();
    let mut missed = 0;
    for idx in s.library_snapshot().library_indices.iter().copied() {
        s.library_search.text.clone_from(&s.games[idx].title);
        if !s.library_snapshot().view_tiles.contains(&idx) {
            missed += 1;
        }
        s.palette_query.text.clone_from(&s.games[idx].title);
        let items = crate::palette::ranked_palette_results(&s);
        assert!(
            items
                .iter()
                .find(|row| row.group == "Library")
                .is_some_and(|row| row.title.trim().to_lowercase()
                    == s.palette_query.text.trim().to_lowercase()),
            "full title did not rank first in Search at index {idx}"
        );
    }
    assert_eq!(missed, 0, "full visible game titles missing from All games");
    s.library_search.text.clear();
    s.palette_query.text.clear();
    let queries: Vec<String> = s
        .games
        .iter()
        .step_by((s.games.len() / 20).max(1))
        .flat_map(|g| {
            g.title
                .char_indices()
                .skip(1)
                .take(6)
                .map(|(i, _)| g.title[..i].to_owned())
        })
        .chain(
            [
                "settings",
                "fps",
                "clips",
                "> play",
                "gtav",
                "cs2",
                "over 5 hours",
                "big",
                "zzz",
                "",
            ]
            .map(str::to_owned),
        )
        .collect();
    let ids: Vec<_> = s
        .library_snapshot()
        .view_tiles
        .iter()
        .map(|&i| s.games[i].id.clone())
        .collect();
    assert!(ids.len() >= 2);
    s.selected_game_id = Some(ids[0].clone());
    let mut digest = DefaultHasher::new();
    for q in &queries {
        s.library_search.text.clone_from(q);
        let snap = s.library_snapshot();
        snap.view_tiles.hash(&mut digest);
        snap.filtered_indices.hash(&mut digest);
        snap.landing_indices.hash(&mut digest);
        snap.landing_front.hash(&mut digest);
        s.palette_query.text.clone_from(q);
        for row in crate::palette::ranked_palette_results(&s) {
            (&row.id, row.title, row.detail, row.group).hash(&mut digest);
        }
    }
    println!(
        "games={}, visible={}, digest={:016x}",
        s.games.len(),
        ids.len(),
        digest.finish()
    );
    let focus = std::env::var("EXO_BENCH_FOCUS").unwrap_or_default();
    if matches!(focus.as_str(), "stage" | "grid" | "groups" | "detail") {
        redraw(s, &focus);
        return;
    }
    let want = |name: &str| focus.is_empty() || name == focus;
    if want("active") {
        run(
            "active",
            |i| {
                let base = &s.games[i % s.games.len()];
                let active = black_box(s.active_game_view(base));
                assert_eq!(active.id, base.id);
                active.id.len() + active.store.len() + active.variants.len()
            },
            s.games.len(),
        );
    }
    if want("refresh") {
        run(
            "refresh",
            |_| {
                s.bump_library_revision();
                black_box(s.library_snapshot()).view_tiles.len()
            },
            48,
        );
    }
    if want("search") {
        run(
            "search",
            |i| {
                s.library_search.text.clone_from(&queries[i]);
                black_box(s.library_snapshot()).view_tiles.len()
            },
            queries.len(),
        );
    }
    s.library_search.text.clear();
    s.library_snapshot();
    if want("toggle") {
        run(
            "toggle",
            |i| {
                s.toggle_pick_game(&ids[(i / 2) % ids.len()], false);
                black_box(s.lib.picked.len())
            },
            128,
        );
    }
    s.toggle_pick_game(&ids[1], false);
    s.lib.selecting = true;
    if want("selection") {
        run(
            "selection",
            |_| {
                let (games, total) = s.picked_visible_games();
                black_box(games).len() + total
            },
            128,
        );
    }
    if want("toolbar") {
        run(
            "toolbar",
            |_| black_box(crate::select_bar::select_bar_overlay(&s)).len(),
            128,
        );
    }
    s.exit_select_mode();
    s.palette_open = true;
    if want("palette") {
        run(
            "palette",
            |i| {
                s.palette_query.text.clone_from(&queries[i]);
                black_box(crate::palette::ranked_palette_results(&s)).len()
            },
            queries.len(),
        );
    }
    if want("palette_ui") {
        run(
            "palette_ui",
            |i| {
                s.palette_query.text.clone_from(&queries[i]);
                black_box(crate::palette::layers(&s, 1.0)).len()
            },
            queries.len(),
        );
    }
    let mut rt = rune::Runtime::new(
        s,
        crate::shell::view,
        (1920.0, 1080.0),
        rune::Env::new(true, 1.0),
    );
    if want("arrow") {
        rt.state.palette_query.text = "a".into();
        black_box(crate::palette::layers(&rt.state, 1.0));
        run(
            "arrow",
            |i| {
                rt.update(|s, tx| {
                    let key = if i % 2 == 0 {
                        rune::Key::Down
                    } else {
                        rune::Key::Up
                    };
                    let ev = rune::KeyEvent {
                        key,
                        mods: rune::Mods::default(),
                    };
                    assert!(crate::palette::handle_palette_key(s, &ev, tx));
                });
                rt.state.palette_index
            },
            128,
        );
    }
    rt.state.palette_open = false;
    for (name, grouped, next, prev, step) in [
        ("page", false, rune::Key::PageDown, rune::Key::PageUp, 8),
        ("row", true, rune::Key::Down, rune::Key::Up, 1),
    ] {
        if !want(name) {
            continue;
        }
        rt.state.lib.grouped = grouped;
        let order = if grouped {
            crate::library::list_ids(&rt.state)
        } else {
            ids.clone()
        };
        let at = step.min(order.len() - 1);
        rt.state.selected_game_id = Some(order[0].clone());
        run(
            name,
            |i| {
                let (key, pos) = if i % 2 == 0 {
                    (next.clone(), at)
                } else {
                    (prev.clone(), 0)
                };
                rt.update(|s, tx| {
                    assert!(crate::library_state::handle_library_key(s, &key.into(), tx));
                });
                assert_eq!(rt.state.selected_game_id.as_ref(), Some(&order[pos]));
                pos
            },
            128,
        );
    }
    if want("find") {
        rt.state.lib.grouped = false;
        let letter = rune::Key::Text("r".into()).into();
        let expected = rt
            .state
            .library_snapshot()
            .view_tiles
            .iter()
            .filter(|&&i| rt.state.games[i].title.to_lowercase().contains('r'))
            .count();
        let escape = rune::Key::Escape.into();
        run(
            "find",
            |_| {
                rt.update(|s, tx| {
                    assert!(crate::library_state::handle_library_key(s, &letter, tx));
                });
                assert_eq!(rt.state.library_search.text, "r");
                let count = rt.state.library_snapshot().view_tiles.len();
                assert_eq!(count, expected);
                rt.update(|s, tx| {
                    assert!(crate::library_state::handle_library_key(s, &escape, tx));
                });
                assert_eq!(rt.state.library_snapshot().view_tiles.len(), ids.len());
                count
            },
            48,
        );
    }
}

#[test]
#[ignore = "local workload: set EXO_BENCH_LIBRARY and EXO_BENCH_COVERS to a game array and matching cover directory"]
fn artwork_rest() {
    fn draw(rt: &mut rune::Runtime<AppState>, target: &str) -> usize {
        let mut loads = 0;
        for _ in 0..12 {
            let commits = rt.stats.commits;
            rt.invalidate();
            super::settle(rt);
            assert!(rt.stats.commits > commits);
            let pending = rt.state.images.borrow_mut().finish_library_art();
            if pending == 0 {
                assert!(rt.presented(target).is_some(), "{target} not mounted");
                return loads;
            }
            loads += pending;
        }
        panic!("art did not settle for {target}");
    }

    fn record(s: &AppState, label: &str, loads: usize) {
        let lru = s.images.borrow();
        let (_, private) = super::process_memory_mb();
        println!(
            "{label}: watches={loads} entries={} bytes={} history_only={} private_mib={private:.2}",
            lru.len(),
            lru.total_bytes(),
            lru.history_only_bytes()
        );
    }

    let path = std::env::var_os("EXO_BENCH_LIBRARY").unwrap();
    let games: Vec<Game> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut s = AppState::for_host_pipe();
    s.apply_library(exo_rpc::LibraryPayload {
        games,
        ..Default::default()
    });
    s.settings.onboarding_complete = Some(true);
    s.whats_new.boot_hold_active = false;
    s.window_visible = true;
    s.chrome.window_focused = true;
    s.chrome.top_bar_width = 2560.0;
    s.chrome.window_height = 1440.0;
    s.remote_cache_dir = None;
    s.art_base.covers_dir = Some(std::env::var("EXO_BENCH_COVERS").unwrap());
    s.install_waker(std::sync::Arc::new(|| {}));
    crate::typecast::home(&mut s);
    let steps = s.library_snapshot().landing_indices.len();
    assert!(steps > 4);
    let mut rt = exo_kit::proof::Proof::runtime(s, crate::shell::view, (2560.0, 1440.0), 1.0);
    rt.poll = Some(crate::poll_state);
    let mut digest = DefaultHasher::new();
    let mut grid_samples = Vec::new();
    for cycle in 0..2 {
        let mut loads = 0;
        for _ in 0..steps {
            loads += draw(&mut rt, "home-all-games");
            let before = rt.state.selected_game_id.clone();
            before.hash(&mut digest);
            rt.update(|s, tx| {
                crate::typecast::step(s, 1, tx);
                s.settle_pane_art();
            });
            assert_ne!(rt.state.selected_game_id, before);
        }
        loads += draw(&mut rt, "home-all-games");
        assert!(rt.state.images.borrow().total_bytes() > 1 << 20);
        record(&rt.state, "stage", loads);
        rt.rest();
        rt.state.on_rest(&mut rune::Tx::default());
        record(&rt.state, "stage_rest", 0);
        let redraw = draw(&mut rt, "home-all-games");
        record(&rt.state, "stage_redraw", redraw);
        rt.update(|s, _| s.open_all_games());
        let loads = draw(&mut rt, "library-all-games-scroll");
        record(&rt.state, "grid", loads);
        for i in 0..5 {
            rt.rest();
            rt.state.on_rest(&mut rune::Tx::default());
            if i == 0 {
                record(&rt.state, "grid_rest", 0);
            }
            let kept = rt.state.images.borrow().len();
            let before = Instant::now();
            let redraw = draw(&mut rt, "library-all-games-scroll");
            grid_samples.push(before.elapsed().as_nanos());
            if i == 0 {
                println!(
                    "grid_refill={}",
                    rt.state.images.borrow().len().saturating_sub(kept)
                );
                record(&rt.state, "grid_redraw", redraw);
            }
        }
        rt.rest();
        rt.state.on_rest(&mut rune::Tx::default());
        let (_, calls, bytes) = measure_allocs(|| draw(&mut rt, "library-all-games-scroll"));
        println!("grid_wake: allocations={calls} bytes={bytes}");
        let id = rt
            .state
            .games
            .iter()
            .find(|g| g.installed)
            .unwrap()
            .id
            .clone();
        rt.update(|s, _| s.open_game_page(&id));
        let loads = draw(&mut rt, "gp2-back");
        record(&rt.state, "page", loads);
        rt.rest();
        rt.state.on_rest(&mut rune::Tx::default());
        record(&rt.state, "page_rest", 0);
        let redraw = draw(&mut rt, "gp2-back");
        record(&rt.state, "page_redraw", redraw);
        rt.update(|s, _| crate::typecast::home(s));
        println!(
            "tour={cycle} games={} steps={steps} digest={:016x}",
            rt.state.games.len(),
            digest.finish()
        );
    }
    grid_samples.sort_unstable();
    println!(
        "strobe:metric grid_wake_ns={}",
        grid_samples[grid_samples.len() / 2]
    );
    rt.state.window_visible = false;
    rt.state.on_rest(&mut rune::Tx::default());
    record(&rt.state, "hidden", 0);
    let cache = rt.state.images.borrow();
    assert_eq!((cache.total_bytes(), cache.history_only_bytes()), (0, 0));
}
