use super::*;

/// The playtime tile's bars are the record's own weeks: the tallest week
/// fills the band and every other bar is its share of that week.
#[test]
fn playtime_bars_are_the_last_eight_weeks_of_the_record() {
    let rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    let weeks = [30u32, 90, 0, 45, 120, 60, 180, 240];
    let max = weeks.iter().copied().max().unwrap_or(1) as f32;
    let band = scaled(GRAPH_H);
    for (i, minutes) in weeks.iter().enumerate() {
        let bar = rect(&rt, &format!("gp2-playtime-bar-{i}"));
        let want = (band * *minutes as f32 / max).max(if *minutes > 0 { 2.0 } else { 1.0 });
        assert!(
            (bar[3] - want).abs() <= 1.0,
            "bar {i} for {minutes} minutes is {} tall, expected {want}",
            bar[3]
        );
    }
    assert!(
        rt.presented("gp2-playtime-bar-8").is_none(),
        "the graph stops at eight weeks"
    );
    // No history: hours alone, never an invented graph.
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    if let Some(record) = s.game_page.details_cache.get_mut("steam:730") {
        record.playtime_weeks.clear();
    }
    if let Some(record) = s.game_details.as_mut() {
        record.playtime_weeks.clear();
    }
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);
    assert!(rt.presented("gp2-tile-playtime").is_some());
    assert!(
        rt.presented("gp2-playtime-graph").is_none(),
        "a record without weekly history draws no bars"
    );
}

#[test]
fn a_single_active_week_keeps_the_hours_without_a_floating_bar() {
    for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440)] {
        let viewport = (w as f32, h as f32);
        let mut s = fixture(Case::Everything, viewport);
        // The older session outside the eight-week window must not count.
        let weeks = vec![90, 0, 0, 0, 0, 0, 0, 0, 120];
        s.game_page
            .details_cache
            .get_mut("steam:730")
            .unwrap()
            .playtime_weeks
            .clone_from(&weeks);
        s.game_details.as_mut().unwrap().playtime_weeks = weeks;
        let mut rt = Proof::runtime(s, shell::view, viewport, 1.0);
        settle(&mut rt);
        assert!(rt.presented("gp2-tile-playtime").is_some());
        assert!(rt.presented("gp2-playtime-graph").is_none());
        if let Some(root) = std::env::var_os("EXO_GAME_PAGE_V2_PROOF_DIR") {
            let path = std::path::PathBuf::from(root).join(format!("one-week-{w}x{h}.png"));
            Proof::new().save(&mut rt, (w, h), &path);
        }
    }
}

#[test]
fn the_playtime_tile_draws_no_baseline_for_empty_weeks() {
    let size = (1280, 720);
    let viewport = (size.0 as f32, size.1 as f32);
    let make_page = |weeks: Vec<u32>| {
        let mut s = fixture(Case::Everything, viewport);
        s.game_page
            .details_cache
            .get_mut("steam:730")
            .unwrap()
            .playtime_weeks
            .clone_from(&weeks);
        s.game_details.as_mut().unwrap().playtime_weeks = weeks;
        let mut rt = Proof::runtime(s, shell::view, viewport, 1.0);
        settle(&mut rt);
        rt
    };
    let mut mixed = make_page(vec![0, 60, 0, 120]);
    let bar = rect(&mixed, "gp2-playtime-bar-2");
    let x = (bar[0] + bar[2] * 0.5).floor() as u32;
    let y = (bar[1] + bar[3] - 0.5).floor() as u32;
    let mut proof = Proof::new();
    let rgba = proof.render(&mut mixed, size);
    let i = (y * size.0 + x) as usize * 4;
    let above = i - size.0 as usize * 4 * 3;
    assert_eq!(
        &rgba[i..i + 3],
        &rgba[above..above + 3],
        "zero-minute week leaves no dashed baseline"
    );
    let empty = make_page(vec![0; 8]);
    assert!(
        empty.presented("gp2-tile-playtime").is_some(),
        "lifetime playtime remains"
    );
    assert!(
        empty.presented("gp2-playtime-graph").is_none(),
        "no chart block without any dated sessions"
    );
}

/// The weekly graph's data is the host's own game-details response: the
/// eight buckets the C# mapper serializes from dated sessions (see
/// GameDetailsPlaytimeWeeksTests) draw eight bars in the right weeks, and a
/// lifetime-only response draws no graph at all.
#[test]
fn the_hosts_own_weekly_response_draws_eight_bars() {
    // Serialized by WebHostBridge.MapGameDetails after seeding sessions two
    // weeks back (90 min) and Sunday 22:00 into Monday 01:00 (120 + 60).
    const HOST_RESPONSE: &str = r#"{"ok":true,"id":"steam:999999941","pending":false,"stale":false,"message":null,"fetchedAtUtc":null,"newsFetchedAtUtc":null,"firstSeenUtc":null,"description":null,"developer":null,"publisher":null,"releaseDate":null,"storeUrl":null,"genres":[],"tags":[],"modes":[],"metacriticScore":null,"metacriticUrl":null,"steamReviewLabel":null,"steamReviewPositive":null,"steamReviewTotal":null,"ratingSource":null,"ratingSummary":null,"howLongLabel":null,"howLongSource":null,"howLongUrl":null,"screenshots":[],"controllerSupport":null,"cloudSaves":null,"news":[],"achievementsUnlocked":null,"achievementsTotal":null,"recentAchievements":[],"addedToLibraryUtc":null,"firstPlayedUtc":null,"lastPlayedUtc":null,"playtimeLastTwoWeeksMinutes":null,"playtimeWeeks":[0,0,0,0,0,90,120,60],"installFolder":null,"installSizeBytes":null,"installLastUpdatedUtc":null,"buildId":null,"friendsWhoOwn":[],"friendsRecentlyPlayed":[],"source":null}"#;
    // The same mapper for a game with only a lifetime total: no
    // playtimeWeeks property at all.
    const HOST_LIFETIME_RESPONSE: &str = r#"{"ok":true,"id":"steam:999999941","pending":false,"stale":false,"message":null,"fetchedAtUtc":null,"newsFetchedAtUtc":null,"firstSeenUtc":null,"description":null,"developer":null,"publisher":null,"releaseDate":null,"storeUrl":null,"genres":[],"tags":[],"modes":[],"metacriticScore":null,"metacriticUrl":null,"steamReviewLabel":null,"steamReviewPositive":null,"steamReviewTotal":null,"ratingSource":null,"ratingSummary":null,"howLongLabel":null,"howLongSource":null,"howLongUrl":null,"screenshots":[],"controllerSupport":null,"cloudSaves":null,"news":[],"achievementsUnlocked":null,"achievementsTotal":null,"recentAchievements":[],"addedToLibraryUtc":null,"firstPlayedUtc":null,"lastPlayedUtc":null,"playtimeLastTwoWeeksMinutes":null,"installFolder":null,"installSizeBytes":null,"installLastUpdatedUtc":null,"buildId":null,"friendsWhoOwn":[],"friendsRecentlyPlayed":[],"source":null}"#;
    let host: GameDetails =
        serde_json::from_str(HOST_RESPONSE).expect("the host's game-details response parses");
    assert_eq!(host.id, "steam:999999941");
    assert_eq!(host.playtime_weeks, vec![0, 0, 0, 0, 0, 90, 120, 60]);

    let size = (1920.0, 1080.0);
    let mut s = fixture_with_id(Case::Everything, size, &host.id);
    s.game_details = Some(host.clone());
    s.game_page.details_cache.insert(host.id.clone(), host);
    let mut rt = Proof::runtime(s, shell::view, size, 1.0);
    settle(&mut rt);
    settle(&mut rt);
    let weeks = [0u32, 0, 0, 0, 0, 90, 120, 60];
    let max = 120.0;
    let band = scaled(GRAPH_H);
    for (i, minutes) in weeks.iter().enumerate() {
        let bar = rect(&rt, &format!("gp2-playtime-bar-{i}"));
        let want = (band * *minutes as f32 / max).max(if *minutes > 0 { 2.0 } else { 1.0 });
        assert!(
            (bar[3] - want).abs() <= 1.0,
            "week {i} ({minutes} min) is {} tall, expected {want}",
            bar[3]
        );
    }
    assert!(
        rt.presented("gp2-playtime-bar-8").is_none(),
        "the graph stops at eight weeks"
    );

    // A lifetime total with no dated sessions: hours alone, no graph.
    let lifetime: GameDetails =
        serde_json::from_str(HOST_LIFETIME_RESPONSE).expect("the lifetime-only response parses");
    assert!(lifetime.playtime_weeks.is_empty());
    let mut s = fixture_with_id(Case::Everything, size, &lifetime.id);
    s.game_details = Some(lifetime.clone());
    s.game_page
        .details_cache
        .insert(lifetime.id.clone(), lifetime);
    let mut rt = Proof::runtime(s, shell::view, size, 1.0);
    settle(&mut rt);
    settle(&mut rt);
    assert!(
        rt.presented("gp2-tile-playtime").is_some(),
        "the hours still show"
    );
    assert!(
        rt.presented("gp2-playtime-graph").is_none(),
        "a lifetime-only record must not draw an invented graph"
    );
}

#[cfg(windows)]
#[test]
fn achievements_load_then_keep_visible_rows_until_new_ones_arrive() {
    use serde_json::json;
    let mut replies=[achievement_rows(),json!({"ok":true,"achievementsUnlocked":3,"achievementsTotal":36}),json!({"ok":true,"achievementsUnlocked":4,"achievementsTotal":36,"achievements":[{"name":"Fresh award","unlocked":true}]})].into_iter();
    let host = crate::host_recorder::RecordingHost::responding(move |m, _| {
        if m == "game.extras" {
            replies.next().map(Ok)
        } else {
            None
        }
    });
    let mut rt = runtime(Case::Everything, (1600., 900.), 1.);
    host.attach(&mut rt.state);
    rt.update(|s, _| s.game_extras = None);
    let changed = |rt: &mut Runtime<AppState>, unlocked| {
        rt.update(|s, _| {
            s.apply_host_event(exo_rpc::HostEvent::GameAchievements(
                exo_rpc::GameAchievementsEvent {
                    id: "steam:730".into(),
                    unlocked,
                    total: 36,
                    ..Default::default()
                },
            ));
        });
        settle(rt);
    };
    changed(&mut rt, 2);
    assert!(texts(&rt).iter().any(|t| t == "Loading achievements…"));
    host.receive(&mut rt);
    settle(&mut rt);
    let mut at = 1.;
    crate::settings_host_tests::press(&mut rt, "gp2-see-all", &mut at);
    assert!(rt.presented("gp2-achievements-sheet").is_some());
    let all = texts(&rt);
    let pos = |name: &str| {
        all.iter()
            .position(|s| s == name)
            .unwrap_or_else(|| panic!("{name} missing"))
    };
    assert!(pos("New unlock") < pos("Old unlock"));
    assert!(pos("Old unlock") < pos("Rare award"));
    assert!(pos("Rare award") < pos("Common award"));
    assert!(pos("Common award") < pos("Award 35"));
    assert_eq!(
        all.iter()
            .filter(|s| s.as_str() == "Hidden achievement")
            .count(),
        1
    );
    assert!(all.iter().any(|s| s.contains("Dec 9, 2026")));
    assert!(all.iter().any(|s| s.contains("2.4% of players")));
    assert!(all.iter().any(|s| s.contains("8.5% of players")));
    changed(&mut rt, 3);
    assert!(rt.presented("gp2-refresh-awards").is_some());
    assert!(texts(&rt).iter().any(|s| s == "Award 35"));
    host.receive(&mut rt);
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|s| s == "Award 35"));
    assert!(texts(&rt).iter().any(|s| s == "3 of 36 unlocked"));
    changed(&mut rt, 4);
    assert!(texts(&rt).iter().any(|s| s == "Award 35"));
    host.receive(&mut rt);
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|s| s == "Fresh award"));
    assert!(!texts(&rt).iter().any(|s| s == "Award 35"));
}

#[test]
fn achievement_tile_opens_every_row_and_keeps_it_during_refresh() {
    let mut rt = runtime(Case::Everything, (1920., 1080.), 1.0);
    rt.update(|s, _| {
        let entries = &mut s.game_extras.as_mut().unwrap().achievements;
        for n in 6..15 {
            entries.push(GameAchievementRow {
                id: format!("ach-{n}"),
                name: format!("Award {n}"),
                ..Default::default()
            });
        }
    });
    let mut at = 1.0;
    crate::settings_host_tests::press(&mut rt, "gp2-see-all", &mut at);
    let has = |r: &rune::Runtime<AppState>, name: &str| {
        r.elements().iter().any(|e| e.text.as_deref() == Some(name))
    };
    assert!(has(&rt, "Award 14"));
    rt.update(|s, _| {
        let id = s.game_details.as_ref().unwrap().id.clone();
        s.apply_game_details(GameDetails {
            id,
            pending: true,
            ..Default::default()
        });
    });
    crate::settings_host_tests::step(&mut rt, &mut at);
    assert!(has(&rt, "Award 14"));
    assert!(has(&rt, "12 of 42 unlocked"));
    assert!(rt.presented("gp2-recent-unlocks").is_some());
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    crate::settings_host_tests::step(&mut rt, &mut at);
    assert!(!rt.state.game_page.achievements_open);
}
