use super::*;

#[test]
fn the_list_groups_every_game_once_and_follows_the_show_filter() {
    let mut s = AppState::with_demo_games();
    let all = list_ids(&s);
    let mut unique = all.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), all.len(), "a game is listed once");
    assert_eq!(all.len(), s.library_snapshot().library_indices.len());
    let snap = s.library_snapshot();
    let model = build_list_model(&s, &snap);
    assert!(
        model
            .flat_groups
            .iter()
            .all(|(kind, tiles)| *kind != GroupKind::Continue || tiles.len() <= CONTINUE_SHOWN)
    );

    s.set_library_filter(LibraryFilterForTest::installed());
    let installed = list_ids(&s);
    assert!(!installed.is_empty());
    assert!(
        installed
            .iter()
            .all(|id| s.games.iter().any(|g| &g.id == id && g.installed))
    );

    let pick = s.games[3].id.clone();
    s.toggle_pin_game(&pick);
    assert!(s.is_pinned_game(&pick));
    s.set_library_filter(crate::library_state::LibraryFilter::Favorites);
    assert_eq!(list_ids(&s), vec![pick.clone()]);
    s.toggle_pin_game(&pick);
    assert!(list_ids(&s).is_empty());

    let store = library_stores(&s)[0];
    s.set_library_filter(crate::library_state::LibraryFilter::Store(store.into()));
    assert!(list_ids(&s).iter().all(|id| {
        s.games
            .iter()
            .any(|g| &g.id == id && g.store_display() == store)
    }));
}

#[test]
fn pins_folders_search_all_games_and_history_work_end_to_end() {
    let mut s = art_library(120, (1280, 480));
    let g0 = s.games[0].id.clone();
    let g1 = s.games[1].id.clone();
    let g2 = s.games[2].id.clone();
    let g3 = s.games[3].id.clone();

    s.toggle_pin_game(&g0);
    s.start_new_folder(Some(g1.clone()), None);
    s.lib.folder_name_edit.text = "Action".into();
    s.lib.folder_name_edit.sync_invariants();
    assert!(s.commit_folder_edit());
    let fid = s.library_folders()[0].id.clone();
    s.move_game_to_folder(&g2, &fid);

    let all = list_ids(&s);
    let mut uniq = all.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(
        uniq.len(),
        all.len(),
        "no duplicates across Pinned, Folders and Continue"
    );
    assert_eq!(all.len(), s.library_snapshot().library_indices.len());
    assert_eq!(all[0], g0, "Pinned sits at top");

    s.toggle_pin_game(&g1);
    assert!(s.is_pinned_game(&g1), "Pinned wins over folder");
    assert!(s.folder_for_game(&g1).is_none());

    s.library_search.text = s.games[2].title.chars().take(4).collect();
    s.library_search.sync_invariants();
    s.bump_library_revision();
    let snap = s.library_snapshot();
    let search_model = build_list_model(&s, &snap);
    assert!(search_model.folders.is_empty(), "search flattens folders");
    assert!(search_model.pinned.is_empty(), "search flattens pinned");
    assert_eq!(search_model.flat_groups[0].0, GroupKind::Results);

    s.library_search.text.clear();
    s.library_search.sync_invariants();
    s.bump_library_revision();

    s.select_game_in_library(&g0, None);
    s.select_game_in_library(&g3, None);
    assert_eq!(s.selected_game_id.as_deref(), Some(g3.as_str()));
    assert!(s.navigate_game_history(-1, None));
    assert_eq!(s.selected_game_id.as_deref(), Some(g0.as_str()));
    assert!(s.navigate_game_history(1, None));
    assert_eq!(s.selected_game_id.as_deref(), Some(g3.as_str()));

    crate::typecast::home(&mut s);
    let mut rt = runtime(s, (1920.0, 1080.0));
    let (ax, ay) = rt.find("home-all-games").expect("All games header button");
    rt.pointer_down(ax, ay);
    rt.pointer_up(ax, ay);
    settle(&mut rt);
    assert!(rt.state.library_all_games);
    assert!(rt.presented("library-all-games-grid").is_some());

    let (gx, gy) = rt
        .find(&format!("grid-tile-{g2}"))
        .expect("grid cover tile");
    rt.pointer_down(gx, gy);
    rt.pointer_up(gx, gy);
    settle(&mut rt);
    assert!(!rt.state.library_all_games);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some(g2.as_str()));
}

#[test]
fn continue_orders_played_instants_like_the_stage_across_utc_offsets() {
    let mut s = AppState::default();
    for stamp in [
        "2026-07-03T00:05:00Z",
        "2026-07-02T19:05:00-05:00",
        "2026-07-03T05:35:00.0000000+05:30",
    ] {
        s.games = [
            "2026-07-03T00:04:59.999Z",
            stamp,
            "2026-07-03T00:05:00.001Z",
            "2026-07-03T01:00:00+02:00",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, when)| Game {
            id: format!("steam:{i}"),
            title: format!("Game {i}"),
            store: "steam".into(),
            installed: true,
            owned: true,
            last_played_utc: Some(when.into()),
            ..Default::default()
        })
        .collect();
        s.bump_library_revision();
        for sort in [
            crate::state::LibrarySort::LastLaunched,
            crate::state::LibrarySort::Title,
        ] {
            s.set_library_sort(sort);
            let snap = s.library_snapshot();
            assert_eq!(snap.landing_indices, [2, 1, 0, 3]);
            let groups = build_list_model(&s, &snap);
            assert_eq!(
                groups.flat_groups[0],
                (GroupKind::Continue, vec![2, 1, 0]),
                "{stamp}"
            );
        }
    }
}

#[test]
fn grouped_virtual_list_scrolls_past_200_games_without_overlap() {
    let mut s = AppState::with_demo_games();
    s.games.clear();
    for i in 0..220 {
        let installed = i < 84;
        let last_played_utc = (i < 4).then(|| format!("2026-12-0{}T12:00:00Z", 7 - i));
        s.games.push(Game {
            id: format!("bulk:{i:03}"),
            title: format!("Game {i:03}"),
            store: if i % 2 == 0 { "steam" } else { "epic" }.into(),
            installed,
            owned: true,
            playtime_minutes: if installed { 120 + i as u64 } else { 0 },
            last_played_utc,
            ..Default::default()
        });
    }
    s.recent_ids.clear();
    s.open_all_games();
    s.lib.grouped = true;
    s.selected_game_id = Some("bulk:000".into());
    s.bump_library_revision();

    let mut rt = runtime(s, (1920.0, 1080.0));
    let list_box = rect(&rt, "library-list");
    let head_rect = rect(&rt, "list-head-continue");
    let first_row = rect(&rt, "tile-bulk:000");
    assert!(
        (head_rect[3] - GROUP_HEAD_H).abs() <= 1.0,
        "section head is 40px: {head_rect:?}"
    );
    assert!(
        (first_row[1] - (head_rect[1] + head_rect[3])) <= 8.0,
        "first row sits directly below 40px section head: head={head_rect:?} row={first_row:?}"
    );

    let ids = list_ids(&rt.state);
    assert_eq!(ids.len(), 220);

    let check_no_overlap = |rt: &Runtime<AppState>, ids: &[String]| {
        let mut visible: Vec<(f32, f32, String)> = ids
            .iter()
            .filter_map(|id| {
                let (r, _) = rt.presented(&format!("tile-{id}"))?;
                Some((r[1], r[1] + r[3], id.clone()))
            })
            .collect();
        visible.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(!visible.is_empty(), "visible rows after scroll");
        for pair in visible.windows(2) {
            assert!(
                pair[1].0 >= pair[0].1 - 0.5,
                "overlapping rows {} ({}..{}) and {} ({}..{})",
                pair[0].2,
                pair[0].0,
                pair[0].1,
                pair[1].2,
                pair[1].0,
                pair[1].1
            );
        }
        visible
    };

    check_no_overlap(&rt, &ids);

    let wheel_x = list_box[0] + list_box[2] * 0.5;
    let wheel_y = list_box[1] + list_box[3] * 0.5;
    for _ in 0..25 {
        rt.wheel(wheel_x, wheel_y, -300.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    let mid_visible = check_no_overlap(&rt, &ids);
    assert!(
        rt.presented("tile-bulk:000").is_none(),
        "top row scrolled out after wheeling down"
    );
    assert!(
        mid_visible.iter().any(|(_, _, id)| {
            id.strip_prefix("bulk:")
                .and_then(|n| n.parse::<usize>().ok())
                .is_some_and(|n| n >= 60)
        }),
        "scrolled into middle of 220-game list: {mid_visible:?}"
    );

    for _ in 0..80 {
        rt.wheel(wheel_x, wheel_y, -400.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    let end_visible = check_no_overlap(&rt, &ids);
    let last_id = ids.last().expect("last id");
    assert!(
        end_visible.iter().any(|(_, _, id)| id == last_id),
        "last game {last_id} reachable at bottom of 220-game list: {end_visible:?}"
    );
}

#[test]
fn wide_groups_line_each_game_up_under_the_column_captions() {
    let make = || {
        let mut s = art_library(120, (1280, 480));
        s.open_all_games();
        s.lib.grouped = true;
        let id = home_active_id(&s).expect("selected");
        let at = s.games.iter().position(|g| g.id == id).expect("game");
        s.games[at].playtime_minutes = 600;
        s.games[at].size_bytes = Some(40 << 30);
        (s, id)
    };
    let (s, id) = make();
    let rt = runtime(s, (1600.0, 900.0));
    let kind = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find_map(|k| k.strip_prefix("ledger-Store-head-").map(str::to_owned))
        .expect("a group head carries the captions");
    for (name, _, _) in LEDGER {
        let head = rect(&rt, &format!("ledger-{name}-head-{kind}"));
        let cell = rect(&rt, &format!("ledger-{name}-{id}"));
        assert_eq!(
            (head[0], head[2]),
            (cell[0], cell[2]),
            "{name}: the value sits under its caption"
        );
    }
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        words.iter().any(|w| w == "10 hr"),
        "played hours: {words:?}"
    );
    assert!(words.iter().any(|w| w == "40 GB"), "size: {words:?}");
    assert!(
        rt.presented(&format!("row-status-{id}")).is_none(),
        "the columns replace the one-line status"
    );
    let (s, id) = make();
    let narrow = runtime(s, (880.0, 720.0));
    assert!(narrow.presented(&format!("row-status-{id}")).is_some());
    assert!(narrow.presented(&format!("ledger-Store-{id}")).is_none());
}

#[test]
fn narrow_groups_keep_the_selected_action_and_open_a_full_game() {
    let mut s = art_library(120, (1280, 480));
    s.open_all_games();
    s.lib.grouped = true;
    let mut rt = runtime(s, (880.0, 720.0));
    assert!(rt.presented("library-detail-pane").is_none());
    let id = home_active_id(&rt.state).expect("selected");
    let row = rect(&rt, &format!("tile-{id}"));
    let play = rect(&rt, "play-selected");
    assert!(overlap(row, play), "play {play:?} sits on the row {row:?}");
    assert!(row[2] > 700.0, "the list fills the room {row:?}");
    rt.try_click(&format!("tile-{id}")).unwrap();
    settle(&mut rt);
    assert_eq!(rect(&rt, "library-detail-pane")[2], 880.0);
    assert!(rt.presented("gp2-page").is_some());
    assert!(rt.presented("library-list").is_none());
}

#[test]
fn arrows_walk_the_groups_and_row_opens_without_launching() {
    let mut s = art_library(120, (1280, 480));
    s.open_all_games();
    s.lib.grouped = true;
    let mut rt = runtime(s, (1920.0, 1080.0));
    let ids = list_ids(&rt.state);
    let first = home_active_id(&rt.state).expect("selected");
    assert_eq!(first, ids[0]);
    let down = rune::KeyEvent {
        key: rune::Key::Down,
        mods: rune::Mods::default(),
    };
    rt.update(|s, tx| {
        assert!(crate::library_state::handle_library_key(s, &down, tx));
    });
    settle(&mut rt);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some(ids[1].as_str()));
    let (x, y) = rt.find(&format!("tile-{}", ids[3])).expect("fourth row");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some(ids[3].as_str()));
    assert!(
        rt.state.lib.game_holds.is_empty(),
        "a click must not launch"
    );
    assert!(
        rt.state.feedback.invoked.is_none(),
        "a click must not launch"
    );
    assert!(rt.presented("gp2-page").is_some());
    assert!(rt.presented("library-list").is_none());
    rt.try_click("gp2-back").unwrap();
    settle(&mut rt);
    let key = format!("tile-{}", ids[3]);
    assert_eq!(rt.presented_focus_key(), Some(key.as_str()));
    assert!(rt.presented("play-selected").is_some());
}

#[test]
fn grouped_actions_follow_an_uninstall_reservation_without_a_library_refresh() {
    let mut s = art_library(120, (1280, 480));
    s.open_all_games();
    s.lib.grouped = true;
    let mut rt = runtime(s, (1920.0, 1080.0));
    let card = home_active_id(&rt.state).expect("selected");
    let id = rt.state.active_card(&card).unwrap().id.clone();
    let disabled = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("play-selected"))
            .expect("the active row keeps its action")
            .disabled
    };
    assert!(!disabled(&rt));
    rt.update(|s, _| {
        s.game_page.pending_tasks.insert(id.clone(), "uninstall");
    });
    settle(&mut rt);
    assert!(disabled(&rt));
    rt.update(|s, _| {
        s.game_page.pending_tasks.remove(&id);
    });
    settle(&mut rt);
    assert!(!disabled(&rt));
}
