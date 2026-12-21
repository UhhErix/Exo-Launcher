use crate::game_actions::{
    PrimaryActionKind, buy_label, format_size, hosted_buy_url, install_verb, primary_cta_label,
    resolve_primary_action, transfer_percent, unavailable_reason,
};
use crate::state::{AppState, HostStatus};
use exo_rpc::{Game, GameAchievementsEvent, HostEvent, InstallProgress};

fn grouped_copies() -> AppState {
    let mut s = AppState::default();
    s.status = HostStatus::Standalone;
    s.selected_game_id = Some("steam:400".into());
    s.games = vec![serde_json::from_value(serde_json::json!({
        "id":"steam:400","store":"steam","title":"Adventure","installed":true,"owned":true,
        "canonicalTitleKey":"adventure","selectedVariantId":"steam:400","stores":["steam","local","epic"],
        "coverUrl":"https://art.example/one.jpg","artRevision":5,
        "familyShared":true,"sharedBy":"Jo","launchNote":"Start with Steam.","tags":["action"],
        "includes":[{"appId":"44","title":"Extra"}],"launchTarget":"400","status":"Steam ready",
        "antiCheatClass":"offlineAntiCheat","sizeBytes":900,"playtimeMinutes":99,
        "lastPlayedUtc":"2026-07-04T11:00:00Z",
        "variants":[
            {"id":"steam:400","store":"steam","installed":true,"owned":true,"playtimeMinutes":64,
             "familyShared":true,"sharedBy":"Jo","includes":[{"appId":"44","title":"Extra"}],
             "launchNote":"Start with Steam.","launchTarget":"400","tags":["action"],"status":"Steam ready",
             "antiCheatClass":"offlineAntiCheat","sizeBytes":900},
            {"id":"local:one","store":"local","installed":true,"owned":true,
             "playtimeMinutes":35,"playtimeKind":"estimated","playtimeSeedMinutes":30,
             "sizeBytes":1073741824u64,"sizeApproximate":true,"deps":["DirectX"],
             "lastPlayedUtc":"2026-07-04T11:00:00Z","launchNote":"Start locally."},
            {"id":"epic:two","store":"epic","entitlementState":"notOwned","primaryAction":"none",
             "buyUrl":"https://store.epicgames.com/en-US/p/adventure","antiCheatClass":"competitivePvpOnline"}
        ]
    })).unwrap()];
    s
}

#[tear_pbt::test(runs = 32)]
fn selecting_copies_does_not_carry_over_a_lender_purchase_or_other_store_history() {
    use tear_pbt::prelude::*;
    property(
        r#gen::vec(r#gen::u8_range(0..=2), 1..=8),
        |_, selections| {
            let mut s = grouped_copies();
            for choice in selections {
                let id = ["steam:400", "local:one", "epic:two"][usize::from(choice)];
                s.select_game_source(id);
                let source = s.active_game_view(&s.games[0]);
                assert_eq!(source.id, id);
                assert_eq!(s.current_open_game_id().as_deref(), Some(id));
                assert_eq!(source.cover_url, s.games[0].cover_url);
                assert_eq!(source.art_revision, Some(5));
                assert_eq!(source.family_shared, choice == 0);
                assert_eq!(source.size_approximate, choice == 1);
                assert_eq!(source.deps.len(), usize::from(choice == 1));
                assert_eq!(source.shared_by.as_deref(), (choice == 0).then_some("Jo"));
                assert_eq!(source.includes.len(), usize::from(choice == 0));
                assert_eq!(source.tags.len(), usize::from(choice == 0));
                assert_eq!(
                    source.launch_target.as_deref(),
                    (choice == 0).then_some("400")
                );
                assert_eq!(source.playtime_minutes, [64, 35, 0][usize::from(choice)]);
                assert_eq!(source.playtime_seed_minutes, (choice == 1).then_some(30));
                assert_eq!(source.last_played_utc.is_some(), choice == 1);
                assert_eq!(
                    source.size_bytes,
                    [Some(900), Some(1073741824), None][usize::from(choice)]
                );
                assert_eq!(
                    source.status.as_deref(),
                    (choice == 0).then_some("Steam ready")
                );
                assert_eq!(
                    source.launch_note.as_deref(),
                    [Some("Start with Steam."), Some("Start locally."), None][usize::from(choice)]
                );
                assert_eq!(
                    hosted_buy_url(&source),
                    (choice == 2).then_some("https://store.epicgames.com/en-US/p/adventure")
                );
                assert_eq!(
                    source.anti_cheat_class,
                    [
                        exo_rpc::AntiCheatClass::OfflineAntiCheat,
                        exo_rpc::AntiCheatClass::Unknown,
                        exo_rpc::AntiCheatClass::CompetitivePvpOnline
                    ][usize::from(choice)]
                );
                assert_eq!(s.games[0].playtime_minutes, 99);
                assert_eq!(s.games[0].id, "steam:400");
            }
        },
    )
    .example(vec![1, 2, 0, 1])
    .check();
}

#[test]
fn a_grouped_copy_edits_and_clears_its_own_starting_hours() {
    let mut s = grouped_copies();
    s.select_game_source("local:one");
    assert_eq!(s.game_page.starting_hours.text, "30m");
    s.game_page.starting_hours.text = "2h".into();
    s.save_starting_hours("local:one");
    let view = s.active_game_view(&s.games[0]);
    assert_eq!(view.playtime_minutes, 125);
    assert_eq!(view.playtime_seed_minutes, Some(120));
    assert_eq!(view.playtime_kind, exo_rpc::PlaytimeKind::Estimated);
    assert_eq!(s.games[0].playtime_minutes, 189);
    s.select_game_source("steam:400");
    assert!(s.game_page.starting_hours.text.is_empty());
    assert_eq!(s.active_game_view(&s.games[0]).playtime_minutes, 64);
    s.select_game_source("local:one");
    assert_eq!(s.game_page.starting_hours.text, "2");
    s.clear_starting_hours("local:one");
    assert_eq!(s.active_game_view(&s.games[0]).playtime_minutes, 5);
    assert_eq!(s.games[0].playtime_minutes, 69);
    assert_eq!(s.games[0].playtime_seed_minutes, None);
}

#[test]
fn refreshing_a_grouped_source_updates_only_that_copy_and_its_running_state() {
    let mut s = grouped_copies();
    s.select_game_source("local:one");
    s.apply_game_refresh(Game {
        id: "local:one".into(),
        store: "local".into(),
        installed: true,
        owned: true,
        playtime_minutes: 42,
        is_running: true,
        can_stop: true,
        size_bytes: Some(555),
        ..Default::default()
    });
    let source = s.active_game_view(&s.games[0]);
    assert!(source.is_running && source.can_stop && s.any_game_running);
    assert_eq!(source.size_bytes, Some(555));
    assert_eq!(source.playtime_minutes, 42);
    assert_eq!(s.games[0].playtime_minutes, 106);
    assert_eq!(s.games[0].variants.len(), 3);
    assert!(!s.games[0].is_running);
    assert_eq!(s.games[0].title, "Adventure");
    s.mark_game_stopped("local:one");
    assert!(!s.any_game_running);
}

#[test]
fn a_primary_reply_with_sibling_availability_preserves_group_totals() {
    let mut s = grouped_copies();
    let mut exact = s.games[0].for_copy(&s.games[0].variants[0]);
    exact.variants[1].last_played_utc = Some("2026-05-10T05:30:00Z".into());
    exact.variants[1].playtime_minutes = Some(45);
    assert_eq!(exact.playtime_minutes, 64);
    s.apply_game_refresh(exact);
    let card = &s.games[0];
    assert_eq!(card.playtime_minutes, 109);
    assert_eq!(
        card.last_played_utc.as_deref(),
        Some("2026-05-10T05:30:00Z")
    );
    assert_eq!(s.active_game_view(card).playtime_minutes, 64);
    assert_ne!(
        s.active_game_view(card).last_played_utc,
        card.last_played_utc
    );
}

#[test]
fn an_exact_reply_for_the_visible_group_primary_keeps_the_card_in_sync() {
    let mut s = grouped_copies();
    let old_art = s.games[0].cover_url.clone();
    for running in [true, false] {
        s.apply_game_refresh(Game {
            id: "steam:400".into(),
            store: "steam".into(),
            installed: running,
            owned: true,
            update_available: running,
            playtime_minutes: 70,
            size_bytes: running.then_some(123),
            is_running: running,
            can_stop: running,
            ..Default::default()
        });
        let card = &s.games[0];
        assert_eq!(card.is_running, running);
        assert_eq!(s.any_game_running, running);
        assert_eq!(card.variants[0].is_running, running);
        assert_eq!(card.installed, running);
        assert_eq!(card.update_available, running);
        assert_eq!(card.size_bytes, running.then_some(123));
        assert_eq!(card.title, "Adventure");
        assert_eq!(card.cover_url, old_art);
        assert_eq!(card.canonical_title_key.as_deref(), Some("adventure"));
        assert_eq!(card.variants.len(), 3);
        assert_eq!(card.variants[1].playtime_minutes, Some(35));
        assert_eq!(card.playtime_minutes, 105);
        assert_eq!(s.active_game_view(card).playtime_minutes, 70);
        assert!(card.shared_by.is_none());
    }
}

fn account_library(s: &AppState, revision: u64, sequence: u64) -> exo_rpc::LibraryPayload {
    let mut payload: exo_rpc::LibraryPayload = serde_json::from_value(serde_json::json!({
        "sequence":sequence,"accountRevision":revision
    }))
    .unwrap();
    payload.games = s.games.clone();
    payload
}

fn personal_page(s: &mut AppState, revision: u64) {
    assert!(s.apply_game_details(serde_json::from_value(serde_json::json!({
        "ok":true,"id":"steam:400","accountRevision":revision,
        "installFolder":"private","lastPlayedUtc":"2026-04-03T00:00:00Z",
        "recentAchievements":[{"name":"Private award"}],"achievementsUnlocked":1,"achievementsTotal":9
    })).unwrap()));
    s.apply_game_extras(
        crate::game_actions::selection_key_for("steam:400", "steam"),
        serde_json::from_value(serde_json::json!({
            "ok":true,"accountRevision":revision,"achievementsUnlocked":1,"achievementsTotal":9,
            "achievements":[{"id":"a","name":"Private award","unlocked":true}]
        }))
        .unwrap(),
    );
    s.game_page.achievements_open = true;
    s.game_props = Some(crate::game_actions::demo_game_properties());
    s.game_page
        .props_cache
        .insert("steam:400".into(), s.game_props.clone().unwrap());
    s.props_launch_opts.text = "--private".into();
    s.game_page.beta_code.text = "secret".into();
}

fn assert_page_cleared(s: &AppState) {
    assert!(s.game_page.details_cache.is_empty());
    assert!(s.game_page.achievements_cache.is_empty());
    assert!(s.game_page.props_cache.is_empty());
    assert!(s.game_details.is_none());
    assert!(s.game_extras.is_none());
    assert!(s.game_props.is_none());
    assert!(s.props_launch_opts.text.is_empty());
    assert!(s.game_page.beta_code.text.is_empty());
    assert!(!s.game_page.achievements_open);
}

#[test]
fn identical_titles_survive_a_player_switch_without_the_previous_players_details() {
    let mut s = grouped_copies();
    assert!(s.apply_library(account_library(&s, 7, 1)));
    personal_page(&mut s, 7);
    let epoch = s.game_page.generation;
    assert!(s.apply_library_event(account_library(&s, 7, 2)));
    assert_eq!(epoch, s.game_page.generation);
    assert_eq!(s.props_launch_opts.text, "--private");
    assert!(s.game_page.achievements_open);
    assert!(!s.apply_library_event(account_library(&s, 8, 1)));
    assert!(s.game_details.is_some());
    assert!(s.apply_library_event(account_library(&s, 8, 3)));
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:400"));
    assert!(s.game_page.generation > epoch);
    assert_page_cleared(&s);
    assert!(!s.apply_library_event(account_library(&s, 7, 4)));
    for revision in [0, 7, 9] {
        assert!(!s.handle_game_details_updated(serde_json::from_value(serde_json::json!({
            "id":"steam:400","details":{"accountRevision":revision,"ok":true,"id":"steam:400","installFolder":"private"}
        })).unwrap()));
        assert!(
            !s.handle_game_achievements(
                serde_json::from_value(serde_json::json!({
                    "id":"steam:400","accountRevision":revision,"unlocked":3,"total":12
                }))
                .unwrap()
            )
        );
        assert_page_cleared(&s);
    }
    personal_page(&mut s, 8);
    assert_eq!(s.game_extras.unwrap().achievements.len(), 1);
}

#[cfg(windows)]
#[test]
fn artwork_replies_cannot_overwrite_a_different_player_or_newer_art() {
    use crate::game_actions::ArtAction;
    for change in ["unchanged", "newer", "account", "disconnect"] {
        let mut s = grouped_copies();
        assert!(s.apply_library(account_library(&s, 2, 1)));
        let host = crate::host_recorder::RecordingHost::responding(|method, _| {
            (method == "art.replace").then(|| {
                Ok(serde_json::json!({
                    "ok":true, "game":{"id":"steam:400","store":"steam","title":"Adventure",
                    "coverSource":"custom","coverUrl":"file:///first.png","artRevision":6}
                }))
            })
        });
        host.attach(&mut s);
        s.art_action_game("steam:400", ArtAction::Replace);
        let finish = host.take_replies();
        assert_eq!(s.game_page.art_action, Some(ArtAction::Replace));
        match change {
            "account" => assert!(s.apply_library_event(account_library(&s, 3, 2))),
            "newer" => {
                let mut latest = account_library(&s, 2, 2);
                latest.games[0].art_revision = Some(7);
                latest.games[0].cover_url = Some("file:///second.png".into());
                assert!(s.apply_library_event(latest));
            }
            "disconnect" => s.host_disconnected("closed".into()),
            _ => {}
        }
        let prior = s.games[0].clone();
        finish(&mut s);
        assert!(s.game_page.art_action.is_none(), "{change}");
        if change == "unchanged" {
            assert_eq!(s.games[0].art_revision, Some(6));
            assert_eq!(s.games[0].cover_url.as_deref(), Some("file:///first.png"));
        } else {
            assert_eq!(s.games[0].art_revision, prior.art_revision, "{change}");
            assert_eq!(s.games[0].cover_url, prior.cover_url, "{change}");
        }
    }
}

#[cfg(windows)]
#[test]
fn a_submitted_starting_hours_value_does_not_replace_the_next_draft() {
    let mut s = grouped_copies();
    s.room = crate::state::Room::Library;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "playtime.setSeed").then(|| {
            Ok(serde_json::json!({
                "ok":true, "playtimeMinutes":125, "seedMinutes":120, "playtimeKind":"estimated"
            }))
        })
    });
    host.attach(&mut s);
    s.settings
        .preferred_game_sources
        .insert("adventure".into(), "local:one".into());
    s.select_game_in_library("steam:400", None);
    s.game_page.starting_hours.text = "2".into();
    s.save_starting_hours("local:one");
    let finish = host.take_replies();
    let previous = s.current_open_game_id();
    s.settings.preferred_game_sources.clear();
    s.reload_changed_copy(previous);
    s.game_page.starting_hours.text = "3".into();
    finish(&mut s);
    assert_eq!(s.games[0].variants[1].playtime_seed_minutes, Some(120));
    assert_eq!(s.current_open_game_id().as_deref(), Some("local:one"));
    assert_eq!(s.game_page.starting_hours.text, "3");
    assert_eq!(s.game_page.saved_seed_minutes, Some(120));
    assert!(!s.game_page.props_notes.contains_key("startingHours"));
    s.game_page.starting_hours.text = "2".into();
    s.finish_copy_draft();
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:400"));
}

#[test]
fn intermediate_counts_and_empty_first_reads_keep_matching_upcoming_highlights() {
    for cold in [false, true] {
        let mut s = grouped_copies();
        s.status = HostStatus::Connected;
        s.load_game_page_data("steam:400");
        personal_page(&mut s, 0);
        let mut fresh = s.game_details.clone().unwrap();
        if cold {
            s.apply_game_extras(
                crate::game_actions::selection_key_for("steam:400", "steam"),
                exo_rpc::GameExtras::default(),
            );
        }
        fresh.achievements_unlocked = Some(3);
        fresh.recent_achievements[0].name = "Upcoming".into();
        assert!(s.apply_game_details(fresh));
        for unlocked in [2, 3] {
            assert!(s.handle_game_achievements(GameAchievementsEvent {
                id: "steam:400".into(),
                unlocked,
                total: 9,
                ..Default::default()
            }));
        }
        assert_eq!(
            s.game_details.as_ref().unwrap().recent_achievements[0].name,
            "Upcoming"
        );
        assert_eq!(
            s.game_page.details_cache["steam:400"].recent_achievements[0].name,
            "Upcoming"
        );
    }
}

#[test]
fn late_shared_metadata_finishes_a_page_after_the_award_provider_changed() {
    for event in [false, true] {
        let mut s = grouped_copies();
        s.status = HostStatus::Connected;
        s.load_game_page_data("steam:400");
        personal_page(&mut s, 0);
        let mut shared = s.game_details.clone().unwrap();
        shared.coverage_revision = 1;
        shared.description = Some("Updated description".into());
        s.game_page.details_cache.clear();
        s.game_details = None;
        s.game_page.details_busy = Some("steam:400".into());
        assert!(s.handle_game_achievements(GameAchievementsEvent {
            id: "steam:400".into(),
            coverage_revision: 2,
            unlocked: 2,
            total: 12,
            ..Default::default()
        }));
        if event {
            assert!(s.handle_game_details_updated(exo_rpc::GameDetailsEvent {
                id: shared.id.clone(),
                details: shared
            }));
        } else {
            assert!(s.apply_game_details(shared));
        }
        assert!(s.game_page.details_busy.is_none());
        for details in [
            s.game_details.as_ref().unwrap(),
            &s.game_page.details_cache["steam:400"],
        ] {
            assert_eq!(details.description.as_deref(), Some("Updated description"));
            assert_eq!(details.coverage_revision, 2);
            assert_eq!(details.achievements_unlocked, Some(2));
            assert_eq!(details.achievements_total, Some(12));
            assert!(details.recent_achievements.is_empty());
        }
    }
}

#[test]
fn a_retracted_highlight_cannot_return_when_another_award_restores_the_count() {
    let mut s = grouped_copies();
    s.status = HostStatus::Connected;
    s.load_game_page_data("steam:400");
    let first: exo_rpc::GameDetails = serde_json::from_value(serde_json::json!({
        "ok":true,"id":"steam:400","coverageRevision":7,
        "recentAchievements":[{"name":"Retracted A"}],"achievementsUnlocked":3,"achievementsTotal":9
    }))
    .unwrap();
    assert!(s.apply_game_details(first.clone()));
    for unlocked in [2, 3] {
        assert!(s.handle_game_achievements(GameAchievementsEvent {
            id: "steam:400".into(),
            coverage_revision: 8,
            unlocked,
            total: 9,
            ..Default::default()
        }));
        assert!(!s.apply_game_details(first.clone()));
        for detail in [
            s.game_details.as_ref().unwrap(),
            &s.game_page.details_cache["steam:400"],
        ] {
            assert!(detail.recent_achievements.is_empty());
            assert_eq!(detail.achievements_unlocked, Some(unlocked));
        }
    }
    let mut corrected = first;
    corrected.coverage_revision = 8;
    corrected.recent_achievements[0].name = "New unlock B".into();
    assert!(s.apply_game_details(corrected));
    assert_eq!(
        s.game_details.as_ref().unwrap().recent_achievements[0].name,
        "New unlock B"
    );
}

#[test]
fn a_new_providers_first_highlights_survive_an_earlier_intermediate_count() {
    let mut s = grouped_copies();
    s.status = HostStatus::Connected;
    s.load_game_page_data("steam:400");
    personal_page(&mut s, 0);
    let mut fresh = s.game_details.clone().unwrap();
    fresh.coverage_revision = 7;
    fresh.achievements_unlocked = Some(3);
    fresh.recent_achievements[0].name = "New profile".into();
    assert!(s.apply_game_details(fresh));
    for unlocked in [2, 3] {
        assert!(s.handle_game_achievements(GameAchievementsEvent {
            id: "steam:400".into(),
            coverage_revision: 7,
            unlocked,
            total: 9,
            ..Default::default()
        }));
        assert_eq!(
            s.game_details.as_ref().unwrap().recent_achievements.len(),
            usize::from(unlocked == 3)
        );
    }
    assert_eq!(
        s.game_page.details_cache["steam:400"].recent_achievements[0].name,
        "New profile"
    );
}

#[test]
fn equally_sized_catalogs_cannot_carry_awards_between_players() {
    let key = crate::game_actions::selection_key_for("steam:400", "steam");
    for arrives in ["extras", "details", "event"] {
        let mut s = grouped_copies();
        s.status = HostStatus::Connected;
        s.load_game_page_data("steam:400");
        let details = |coverage: u64| {
            serde_json::from_value::<exo_rpc::GameDetails>(serde_json::json!({
            "ok":true,"id":"steam:400","coverageRevision":coverage,
            "recentAchievements":[{"name":if coverage == 1 { "First player" } else { "Second player" }}],
            "achievementsUnlocked":1,"achievementsTotal":9
        })).unwrap()
        };
        let extras = |coverage: u64| {
            serde_json::from_value::<exo_rpc::GameExtras>(serde_json::json!({
            "ok":true,"coverageRevision":coverage,"achievementsUnlocked":1,"achievementsTotal":9,
            "achievements":if coverage == 1 {serde_json::json!([{"name":"First player","unlocked":true}])} else {serde_json::json!([])}
        })).unwrap()
        };
        let event = |coverage: u64| {
            serde_json::from_value::<GameAchievementsEvent>(serde_json::json!({
                "id":"steam:400","coverageRevision":coverage,"unlocked":1,"total":9
            }))
            .unwrap()
        };
        assert!(s.apply_game_details(details(1)));
        s.apply_game_extras(key.clone(), extras(1));
        assert_eq!(s.game_extras.as_ref().unwrap().achievements.len(), 1);
        match arrives {
            "details" => assert!(s.apply_game_details(details(2))),
            "extras" => s.apply_game_extras(key.clone(), extras(2)),
            _ => assert!(s.handle_game_achievements(event(2))),
        }
        assert!(s.game_extras.as_ref().unwrap().achievements.is_empty());
        assert!(
            s.game_details
                .as_ref()
                .unwrap()
                .recent_achievements
                .iter()
                .all(|row| row.name == "Second player")
        );
        assert!(s.apply_game_details(details(2)));
        s.apply_game_extras(key.clone(), extras(2));
        assert!(!s.apply_game_details(details(1)));
        s.apply_game_extras(key.clone(), extras(1));
        assert!(!s.handle_game_achievements(event(1)));
        assert!(s.game_extras.as_ref().unwrap().achievements.is_empty());
        assert_eq!(
            s.game_details.as_ref().unwrap().recent_achievements[0].name,
            "Second player"
        );
        assert_eq!(
            s.game_page.details_cache["steam:400"].recent_achievements[0].name,
            "Second player"
        );
    }
}

#[test]
fn a_deferred_game_selection_never_borrows_the_previous_award_count() {
    let mut s = grouped_copies();
    s.status = HostStatus::Connected;
    s.room = crate::state::Room::Library;
    s.load_game_page_data("steam:400");
    personal_page(&mut s, 0);
    s.games.push(
        serde_json::from_value(serde_json::json!({
            "id":"steam:620", "store":"steam", "title":"Another game"
        }))
        .unwrap(),
    );
    s.select_game_in_library_deferred("steam:620", None);
    let mut next = s.game_details.clone().unwrap();
    next.id = "steam:620".into();
    next.achievements_total = Some(17);
    next.recent_achievements[0].name = "Another award".into();
    assert!(s.apply_game_details(next));
    let stored = &s.game_page.details_cache["steam:620"];
    assert_eq!(stored.achievements_total, Some(17));
    assert_eq!(stored.recent_achievements[0].name, "Another award");
}

#[test]
fn highlights_that_arrive_ahead_of_a_live_count_update_are_visible_once_confirmed() {
    for total in [9, 12] {
        let mut s = grouped_copies();
        s.status = HostStatus::Connected;
        s.load_game_page_data("steam:400");
        personal_page(&mut s, 0);
        let mut fresh = s.game_details.clone().unwrap();
        fresh.achievements_unlocked = Some(2);
        fresh.achievements_total = Some(total);
        fresh.recent_achievements[0].name = "New award".into();
        assert!(s.apply_game_details(fresh));
        assert!(s.handle_game_achievements(GameAchievementsEvent {
            id: "steam:400".into(),
            unlocked: 2,
            total,
            ..Default::default()
        }));
        for details in [
            s.game_details.as_ref().unwrap(),
            &s.game_page.details_cache["steam:400"],
        ] {
            assert_eq!(details.recent_achievements[0].name, "New award");
            assert_eq!(details.achievements_unlocked, Some(2));
            assert_eq!(details.achievements_total, Some(total));
        }
    }
}

#[test]
fn refreshed_awards_match_the_current_counts_in_either_reply_order() {
    let key = crate::game_actions::selection_key_for("steam:400", "steam");
    for details_first in [true, false] {
        let mut s = grouped_copies();
        s.status = HostStatus::Connected;
        s.load_game_page_data("steam:400");
        personal_page(&mut s, 0);
        s.load_game_page_data("steam:400");
        let mut fresh = s.game_details.clone().unwrap();
        fresh.achievements_unlocked = Some(2);
        fresh.achievements_total = Some(4);
        fresh.recent_achievements[0].name = "Updated highlight".into();
        if details_first {
            assert!(s.apply_game_details(fresh.clone()));
        }
        s.apply_game_extras(
            key.clone(),
            exo_rpc::GameExtras {
                ok: true,
                achievements_unlocked: Some(2),
                achievements_total: Some(4),
                ..Default::default()
            },
        );
        if !details_first {
            let mut stale = fresh.clone();
            stale.achievements_total = Some(9);
            assert!(s.apply_game_details(stale));
            assert!(
                s.game_details
                    .as_ref()
                    .unwrap()
                    .recent_achievements
                    .is_empty()
            );
            assert!(s.apply_game_details(fresh));
        }
        for details in [
            s.game_details.as_ref().unwrap(),
            &s.game_page.details_cache["steam:400"],
        ] {
            assert_eq!(details.recent_achievements[0].name, "Updated highlight");
        }
        assert!(s.game_extras.as_ref().unwrap().achievements.is_empty());
    }
}

#[test]
fn a_lower_unlock_count_drops_contradictory_rows_and_late_highlights() {
    let mut s = grouped_copies();
    s.status = HostStatus::Connected;
    s.load_game_page_data("steam:400");
    personal_page(&mut s, 0);
    let previous = s.game_details.clone().unwrap();
    for total in [9, 0] {
        assert!(s.handle_game_achievements(GameAchievementsEvent {
            id: "steam:400".into(),
            unlocked: 0,
            total,
            ..Default::default()
        }));
        assert!(s.apply_game_details(previous.clone()));
        assert!(s.game_extras.as_ref().unwrap().achievements.is_empty());
        assert!(
            s.game_details
                .as_ref()
                .unwrap()
                .recent_achievements
                .is_empty()
        );
        assert_eq!(
            s.game_details.as_ref().unwrap().achievements_total,
            (total > 0).then_some(total)
        );
    }
}

#[cfg(windows)]
#[test]
fn saving_a_regrouped_draft_sends_the_original_id_then_returns_to_the_preferred_copy() {
    let mut s = grouped_copies();
    s.room = crate::state::Room::Library;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "settings.set").then(|| Err("preference rejected".into()))
    });
    host.attach(&mut s);
    s.select_game_source("local:one");
    let fail = host.take_replies();
    s.open_all_games();
    s.select_game_in_library("steam:400", None);
    s.game_page.launch_opts_editing = true;
    s.props_launch_opts.text = "--local-only".into();
    fail(&mut s);
    assert_eq!(s.current_open_game_id().as_deref(), Some("local:one"));
    s.game_page.launch_opts_editing = false;
    s.set_game_property_ex(
        "local:one",
        "launchOptions",
        "--local-only",
        None,
        "launchOptions",
    );
    let saved: Vec<_> = host
        .sent()
        .into_iter()
        .filter(|(method, _)| method == "game.properties.set")
        .map(|(_, params)| params)
        .collect();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["id"], "local:one");
    assert_eq!(saved[0]["value"], "--local-only");
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:400"));
    assert!(s.props_launch_opts.text.is_empty());
    assert!(s.game_page.selected_variant_id.is_none());
}

#[test]
fn a_removed_drive_releases_the_copy_only_when_the_last_draft_ends() {
    let mut s = grouped_copies();
    s.status = HostStatus::Connected;
    s.room = crate::state::Room::Library;
    s.select_game_in_library("steam:400", None);
    s.game_page.pending_choice = Some(crate::game_actions::PendingChoice {
        row: "folder".into(),
        key: "folder".into(),
        value: "missing".into(),
        question: "Move?".into(),
        danger: false,
    });
    let mut next = s.games[0].for_copy(&s.games[0].variants[1]);
    next.variants.swap(0, 1);
    assert!(s.apply_library_event(exo_rpc::LibraryPayload {
        games: vec![next],
        ..Default::default()
    }));
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:400"));
    s.show_game_properties("steam:400", crate::game_actions::demo_game_properties());
    assert!(s.game_page.pending_choice.is_none());
    assert_eq!(s.current_open_game_id().as_deref(), Some("local:one"));
    assert!(s.game_props.is_none());
    assert_eq!(s.game_page.starting_hours.text, "30m");
}

#[test]
fn a_new_achievement_total_drops_old_rows_before_a_count_only_reply() {
    let mut s = grouped_copies();
    s.status = HostStatus::Connected;
    s.load_game_page_data("steam:400");
    personal_page(&mut s, 0);
    let key = crate::game_actions::selection_key_for("steam:400", "steam");
    assert!(s.handle_game_achievements(GameAchievementsEvent {
        id: "steam:400".into(),
        unlocked: 2,
        total: 4,
        ..Default::default()
    }));
    assert!(s.game_extras.as_ref().unwrap().achievements.is_empty());
    s.apply_game_extras(
        key.clone(),
        exo_rpc::GameExtras {
            ok: true,
            achievements_unlocked: Some(2),
            achievements_total: Some(4),
            ..Default::default()
        },
    );
    assert!(s.game_extras.as_ref().unwrap().achievements.is_empty());
    assert_eq!(s.game_page.achievements_cache[&key], (2, 4));
    assert!(
        s.game_details
            .as_ref()
            .unwrap()
            .recent_achievements
            .is_empty()
    );
    assert!(
        s.game_page.details_cache["steam:400"]
            .recent_achievements
            .is_empty()
    );
}

#[test]
fn regrouping_keeps_a_surviving_options_draft_on_its_original_copy() {
    let mut s = grouped_copies();
    s.status = HostStatus::Connected;
    s.room = crate::state::Room::Library;
    s.select_game_in_library("steam:400", None);
    s.game_page.launch_opts_editing = true;
    s.props_launch_opts.text = "--draft".into();
    let epoch = s.game_page.generation;
    let mut next = s.games[0].for_copy(&s.games[0].variants[1]);
    next.variants.swap(0, 1);
    assert!(s.apply_library_event(exo_rpc::LibraryPayload {
        games: vec![next],
        ..Default::default()
    }));
    assert_eq!(s.selected_game_id.as_deref(), Some("local:one"));
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:400"));
    assert!(s.game_page.selected_variant_id.is_none());
    assert_eq!(s.game_page.generation, epoch);
    assert!(s.game_page.launch_opts_editing);
    assert_eq!(s.props_launch_opts.text, "--draft");
    s.cancel_manage_sheet();
    assert_eq!(s.current_open_game_id().as_deref(), Some("local:one"));
    assert_eq!(s.game_page.starting_hours.text, "30m");
    assert!(s.props_launch_opts.text.is_empty());
}

#[test]
fn an_empty_current_achievement_read_removes_unavailable_awards_and_counts() {
    let mut s = grouped_copies();
    s.status = HostStatus::Connected;
    s.load_game_page_data("steam:400");
    personal_page(&mut s, 0);
    s.apply_game_extras(
        crate::game_actions::selection_key_for("steam:400", "steam"),
        exo_rpc::GameExtras {
            ok: true,
            ..Default::default()
        },
    );
    assert!(s.game_extras.as_ref().unwrap().achievements.is_empty());
    assert!(s.game_page.achievements_cache.is_empty());
    assert!(
        s.game_details
            .as_ref()
            .unwrap()
            .recent_achievements
            .is_empty()
    );
    assert!(
        s.game_page.details_cache["steam:400"]
            .recent_achievements
            .is_empty()
    );
    assert!(super::metadata::achievement_counts(&s, s.game_details.as_ref()).is_none());
    assert!(!s.game_page.achievements_open);
}

#[cfg(windows)]
#[test]
fn disconnect_retires_personal_details_and_a_mismatched_page_reply_cannot_restore_them() {
    let mut s = grouped_copies();
    assert!(s.apply_library(account_library(&s, 2, 1)));
    let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
        "game.details" => Some(Ok(
            serde_json::json!({"ok":true,"accountRevision":1,"id":"steam:400","installFolder":"private"}),
        )),
        "game.extras" => Some(Ok(
            serde_json::json!({"ok":true,"accountRevision":1,"achievementsUnlocked":1,"achievementsTotal":9}),
        )),
        "game.get" => Some(Ok(
            serde_json::json!({"ok":true,"accountRevision":1,"game":{"id":"steam:400","store":"steam","title":"Private"}}),
        )),
        _ => None,
    });
    host.attach(&mut s);
    s.load_game_page_data("steam:400");
    host.take_replies()(&mut s);
    assert_eq!(s.games[0].title, "Adventure");
    assert_eq!(s.games[0].variants[0].playtime_minutes, Some(64));
    assert_page_cleared(&s);
    personal_page(&mut s, 2);
    s.host_disconnected("closed".into());
    assert_page_cleared(&s);
}

#[test]
fn details_and_loading_belong_only_to_the_open_copy() {
    let mut s = grouped_copies();
    s.select_game_source("local:one");
    s.game_details = Some(exo_rpc::GameDetails {
        id: "steam:400".into(),
        ok: true,
        pending: true,
        ..Default::default()
    });
    s.game_page.details_busy = Some("steam:400".into());
    let base = &s.games[0];
    let source = s.active_game_view(base);
    assert!(super::details_for(&s, &source).is_none());
    assert!(!super::details_pending(&s, &source, None));
    assert!(s.apply_game_details(exo_rpc::GameDetails {
        id: "local:one".into(),
        pending: true,
        ..Default::default()
    }));
    assert!(!s.apply_game_details(exo_rpc::GameDetails {
        id: "steam:400".into(),
        pending: true,
        ..Default::default()
    }));
    assert_eq!(s.game_page.details_busy.as_deref(), Some("local:one"));
    assert_eq!(s.selected_game_details().unwrap().id, "local:one");
}

#[test]
fn changing_the_primary_copy_keeps_the_open_title_and_its_place_in_all_games() {
    use crate::state::Room;
    for choice in ["steam:400", "local:one"] {
        let mut s = grouped_copies();
        s.room = Room::Library;
        s.open_all_games();
        s.select_game_in_library("steam:400", None);
        s.select_game_source(choice);
        s.status = HostStatus::Connected;
        s.load_game_page_data("steam:400");
        let mut next = s.games[0].for_copy(&s.games[0].variants[1]);
        next.variants.swap(0, 1);
        s.apply_library(exo_rpc::LibraryPayload {
            games: vec![
                Game {
                    id: "local:another".into(),
                    title: "Another".into(),
                    ..Default::default()
                },
                next,
            ],
            ..Default::default()
        });
        assert_eq!(s.selected_game_id.as_deref(), Some("local:one"));
        assert_eq!(s.current_open_game_id().as_deref(), Some(choice));
        assert!(s.game_overview_visible());
        assert_eq!(s.lib.collection_entry_id.as_deref(), Some("local:one"));
        assert_eq!(
            s.game_page.starting_hours.text,
            if choice == "local:one" { "30m" } else { "" }
        );
    }
}

#[cfg(windows)]
#[test]
fn regrouping_never_turns_a_pending_preference_into_an_explicit_choice() {
    let mut s = grouped_copies();
    s.room = crate::state::Room::Library;
    s.settings
        .preferred_game_sources
        .insert("adventure".into(), "steam:400".into());
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "settings.set").then(|| Err("disk full".into()))
    });
    host.attach(&mut s);
    s.select_game_source("local:one");
    let fail = host.take_replies();
    s.open_all_games();
    s.select_game_in_library("steam:400", None);
    assert!(s.game_page.selected_variant_id.is_none());
    let mut next = s.games[0].for_copy(&s.games[0].variants[1]);
    next.variants.swap(0, 1);
    assert!(s.apply_library_event(exo_rpc::LibraryPayload {
        games: vec![next],
        ..Default::default()
    }));
    assert_eq!(s.current_open_game_id().as_deref(), Some("local:one"));
    assert_eq!(s.game_page.starting_hours.text, "30m");
    fail(&mut s);
    assert_eq!(s.selected_game_id.as_deref(), Some("local:one"));
    assert!(s.game_page.selected_variant_id.is_none());
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:400"));
    assert!(s.game_page.starting_hours.text.is_empty());
}

#[cfg(windows)]
#[test]
fn losing_a_pending_source_save_after_returning_reloads_the_confirmed_copy() {
    let mut s = grouped_copies();
    s.room = crate::state::Room::Library;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "settings.set").then(|| Err("disk full".into()))
    });
    host.attach(&mut s);
    s.select_game_source("local:one");
    let fail = host.take_replies();
    s.open_all_games();
    s.select_game_in_library("steam:400", None);
    assert!(s.game_page.selected_variant_id.is_none());
    assert_eq!(s.current_open_game_id().as_deref(), Some("local:one"));
    assert_eq!(s.game_page.starting_hours.text, "30m");
    let generation = s.game_page.generation;
    fail(&mut s);
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:400"));
    assert!(s.game_page.generation > generation);
    assert!(s.game_page.starting_hours.text.is_empty());
    let mut changed = s.settings.clone();
    changed
        .preferred_game_sources
        .insert("adventure".into(), "local:one".into());
    assert!(s.apply_settings_reply(s.wp4.settings_write_seq, changed));
    assert_eq!(s.current_open_game_id().as_deref(), Some("local:one"));
    assert_eq!(s.game_page.starting_hours.text, "30m");
}

#[test]
fn losing_a_copy_refreshes_the_open_sheet_without_selecting_another_title() {
    let mut s = grouped_copies();
    s.select_game_source("local:one");
    s.status = HostStatus::Connected;
    s.load_game_page_data("steam:400");
    let generation = s.game_page.generation;
    s.game_extras = Some(exo_rpc::GameExtras {
        ok: true,
        achievements_unlocked: Some(1),
        achievements_total: Some(8),
        ..Default::default()
    });
    let mut card = s.games[0].clone();
    card.variants.retain(|v| v.id != "local:one");
    s.apply_library(exo_rpc::LibraryPayload {
        games: vec![card],
        ..Default::default()
    });
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:400"));
    assert!(s.game_page.selected_variant_id.is_none());
    assert!(s.game_page.starting_hours.text.is_empty());
    assert!(s.game_extras.is_none());
    assert!(s.game_page.generation > generation);
}

#[cfg(windows)]
#[test]
fn source_preference_replies_from_a_retired_host_cannot_replace_settings() {
    let mut s = grouped_copies();
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "settings.set").then(|| {
            Ok(serde_json::json!({
                "preferredGameSources":{"adventure":"local:one"},"hiddenGames":["steam:400"]
            }))
        })
    });
    host.attach(&mut s);
    s.select_game_source("local:one");
    let saved = host.take_replies();
    s.rpc_generation += 1;
    s.settings.preferred_game_sources.clear();
    saved(&mut s);
    assert!(s.settings.hidden_games.is_empty());
    assert!(s.settings.preferred_game_sources.is_empty());
}

#[cfg(windows)]
#[test]
fn a_late_hour_reply_updates_the_saved_copy_only_and_keeps_the_new_editor_intact() {
    let mut s = grouped_copies();
    s.select_game_source("local:one");
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "playtime.setSeed").then(|| {
            Ok(serde_json::json!({
                "ok":true,"playtimeMinutes":125,"seedMinutes":120,"playtimeKind":"estimated"
            }))
        })
    });
    host.attach(&mut s);
    s.game_page.starting_hours.text = "2".into();
    s.save_starting_hours("local:one");
    let finish = host.take_replies();
    s.select_game_source("steam:400");
    finish(&mut s);
    assert_eq!(s.games[0].variants[1].playtime_minutes, Some(125));
    assert_eq!(s.games[0].playtime_minutes, 189);
    assert_eq!(s.active_game_view(&s.games[0]).playtime_minutes, 64);
    assert!(s.game_page.starting_hours.text.is_empty());
    assert!(s.game_page.busy_property("local:one").is_none());
    assert!(!s.game_page.props_notes.contains_key("startingHours"));
}

#[cfg(windows)]
#[test]
fn source_preferences_coalesce_and_only_change_their_own_setting() {
    let mut s = grouped_copies();
    let host = crate::host_recorder::RecordingHost::responding(|method, args| {
        (method == "settings.set").then(|| {
            Ok(serde_json::json!({
                "preferredGameSources":args["preferredGameSources"], "hiddenGames":["steam:400"]
            }))
        })
    });
    host.attach(&mut s);
    s.select_game_source("local:one");
    let first = host.take_replies();
    s.select_game_source("epic:two");
    s.select_game_source("steam:400");
    let saved = || {
        host.sent()
            .into_iter()
            .filter(|(m, _)| m == "settings.set")
            .map(|(_, p)| p["preferredGameSources"]["adventure"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(saved(), ["local:one"]);
    first(&mut s);
    let last = host.take_replies();
    assert_eq!(saved(), ["steam:400"]);
    last(&mut s);
    assert_eq!(s.settings.preferred_game_sources["adventure"], "steam:400");
    assert!(s.settings.hidden_games.is_empty());
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:400"));
}

#[cfg(windows)]
#[test]
fn a_failed_preference_keeps_the_current_choice_and_explains_that_it_was_not_saved() {
    let mut s = grouped_copies();
    s.settings
        .preferred_game_sources
        .insert("adventure".into(), "steam:400".into());
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "settings.set").then(|| Err("disk full".into()))
    });
    host.attach(&mut s);
    s.select_game_source("local:one");
    host.take_replies()(&mut s);
    assert_eq!(s.settings.preferred_game_sources["adventure"], "steam:400");
    assert_eq!(s.current_open_game_id().as_deref(), Some("local:one"));
    assert!(s.game_page.props_notes["source"].bad);
}

#[cfg(windows)]
#[test]
fn a_game_read_only_applies_to_its_original_host_page_and_library() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "game.get").then(|| {
            Ok(serde_json::json!({
                "ok":true,"game":{"id":"local:one","title":"Adventure","store":"local",
                "installed":true,"isRunning":true,"canStop":true,"playtimeMinutes":88}
            }))
        })
    });
    for change in 0..=4 {
        let mut s = grouped_copies();
        host.attach(&mut s);
        s.select_game_source("local:one");
        let complete = host.take_replies();
        match change {
            1 => s.rpc_generation += 1,
            2 => s.game_page.generation += 1,
            3 => s.bump_library_revision(),
            4 => s.game_page.selected_variant_id = Some("steam:400".into()),
            _ => {}
        }
        complete(&mut s);
        assert_eq!(s.any_game_running, change == 0);
        assert_eq!(
            s.games[0].variants[1].playtime_minutes,
            Some(if change == 0 { 88 } else { 35 })
        );
    }
}

#[cfg(windows)]
#[test]
fn automatic_updates_ignore_an_earlier_read_and_keep_a_save_busy_across_copy_changes() {
    let mut s = grouped_copies();
    s.game_page
        .auto_update_cache
        .insert("steam:400".into(), true);
    let host = crate::host_recorder::RecordingHost::responding(|method, args| {
        (method == "game.autoUpdate")
            .then(|| Ok(serde_json::json!({"ok":true,"on":args["on"].as_bool().unwrap_or(true)})))
    });
    host.attach(&mut s);
    s.load_game_page_data("steam:400");
    let old = host.take_replies();
    s.set_game_auto_update("steam:400", false);
    let save = host.take_replies();
    old(&mut s);
    assert_eq!(s.game_page.auto_update, Some(false));
    s.select_game_source("local:one");
    assert!(!s.game_page.auto_update_busy);
    s.select_game_source("steam:400");
    assert!(s.game_page.auto_update_busy);
    assert_eq!(s.game_page.auto_update, Some(false));
    s.set_game_auto_update("steam:400", true);
    save(&mut s);
    assert!(!s.game_page.auto_update_busy);
    assert_eq!(s.game_page.auto_update, Some(false));
    assert_eq!(
        host.sent()
            .iter()
            .filter(|(m, _)| m == "game.autoUpdate")
            .count(),
        2
    );
}

#[cfg(windows)]
#[test]
fn a_finished_detail_event_outlives_an_earlier_pending_read() {
    let mut s = grouped_copies();
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "game.details").then(|| Ok(serde_json::json!({"id":"local:one","pending":true})))
    });
    host.attach(&mut s);
    s.select_game_source("local:one");
    let old = host.take_replies();
    let done = exo_rpc::GameDetailsEvent {
        id: "local:one".into(),
        details: exo_rpc::GameDetails {
            ok: true,
            id: "local:one".into(),
            description: Some("Ready".into()),
            ..Default::default()
        },
    };
    assert!(s.handle_game_details_updated(done));
    old(&mut s);
    assert!(s.game_page.details_busy.is_none());
    assert_eq!(
        s.game_details.unwrap().description.as_deref(),
        Some("Ready")
    );
}

#[cfg(windows)]
#[test]
fn a_retired_update_write_restores_the_last_confirmed_choice() {
    let mut s = grouped_copies();
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "game.autoUpdate").then(|| Ok(serde_json::json!({"ok":true,"on":false})))
    });
    host.attach(&mut s);
    s.downloads.list = Some(crate::downloads::DownloadsList {
        lines: vec![crate::downloads::DownloadLine {
            game_id: "steam:400".into(),
            auto_update: true,
            ..Default::default()
        }],
        ..Default::default()
    });
    s.game_page.auto_update = Some(true);
    s.set_game_auto_update("steam:400", false);
    let finish = host.take_replies();
    assert!(!s.downloads.list.as_ref().unwrap().lines[0].auto_update);
    assert_eq!(s.game_page.auto_update, Some(false));
    s.host_disconnected("disconnect".into());
    s.rpc_generation += 1;
    host.attach(&mut s);
    finish(&mut s);
    assert_ne!(s.game_page.auto_update, Some(false));
    assert!(s.downloads.list.as_ref().unwrap().lines[0].auto_update);
    assert!(!s.game_page.auto_update_busy);
    s.load_game_page_data("steam:400");
    host.take_replies()(&mut s);
    assert_eq!(s.game_page.auto_update, Some(false));
    assert!(!s.downloads.list.as_ref().unwrap().lines[0].auto_update);
}

#[test]
fn starting_hours_read_plain_hours_and_tracker_style_durations() {
    use crate::game_actions::parse_starting_hours_minutes as parse;
    for (typed, minutes) in [
        ("", None),
        ("  ", None),
        ("0", None),
        ("120", Some(7_200)),
        ("120.5", Some(7_230)),
        ("240h 15m", Some(14_415)),
        ("240H 15M", Some(14_415)),
        ("240 hours, 15 minutes", Some(14_415)),
        ("4772h", Some(286_320)),
        ("4,772h", Some(286_320)),
        ("4,772", Some(286_320)),
        ("1,234.5 hrs", Some(74_070)),
        ("45m", Some(45)),
        ("90 min", Some(90)),
    ] {
        assert_eq!(parse(typed), Ok(minutes), "{typed:?}");
        let shown = crate::game_actions::format_seed_hours(minutes);
        assert_eq!(parse(&shown), Ok(minutes), "{typed:?} shown as {shown:?}");
    }
    for typed in [
        "abc", "12x", "1,5", "12,34h", "5h 3h", "5m 3m", "h", "-4", "1e3", "200000", "3 days",
        "1.h",
    ] {
        assert!(parse(typed).is_err(), "{typed:?} must be refused");
    }
}
#[test]
fn entitlement_and_primary_action_match_react() {
    let mut g = Game {
        id: "steam:10".into(),
        title: "Test".into(),
        store: "steam".into(),
        installed: true,
        owned: true,
        ..Default::default()
    };
    assert_eq!(resolve_primary_action(&g), PrimaryActionKind::Play);
    assert_eq!(primary_cta_label(&g, PrimaryActionKind::Play, None), "Play");

    g.update_available = true;
    assert_eq!(resolve_primary_action(&g), PrimaryActionKind::Update);
    assert_eq!(
        primary_cta_label(&g, PrimaryActionKind::Update, None),
        "Update"
    );

    g.entitlement_state = Some("notOwned".into());
    g.buy_url = Some("https://store.steampowered.com/app/10".into());
    assert_eq!(resolve_primary_action(&g), PrimaryActionKind::None);
    assert_eq!(
        hosted_buy_url(&g),
        Some("https://store.steampowered.com/app/10")
    );
    assert_eq!(
        primary_cta_label(&g, PrimaryActionKind::None, hosted_buy_url(&g)),
        "Buy again"
    );

    g.entitlement_state = Some("unverified".into());
    assert_eq!(hosted_buy_url(&g), None);
    assert_eq!(
        unavailable_reason(&g, PrimaryActionKind::None, None),
        Some("Exo could not confirm you own this game. Open it from its store app.")
    );

    assert_eq!(buy_label("steam"), "Buy on Steam");
    assert_eq!(buy_label("gog"), "Buy on GOG");
    assert_eq!(buy_label("epic"), "Buy in browser");

    let unowned = Game {
        id: "steam:20".into(),
        title: "Store Game".into(),
        store: "steam".into(),
        installed: false,
        owned: false,
        buy_url: Some("https://store.steampowered.com/app/20".into()),
        ..Default::default()
    };
    assert_eq!(
        primary_cta_label(&unowned, PrimaryActionKind::None, hosted_buy_url(&unowned)),
        "Buy on Steam"
    );
}

#[test]
fn transfer_percent_verbs_and_sizes_stay_honest() {
    let prog = InstallProgress {
        game_id: Some("steam:10".into()),
        phase: "downloading".into(),
        percent: 50.0,
        bytes_downloaded: 1_073_741_824,
        bytes_to_download: 2_147_483_648,
        bytes_per_second: 10_485_760,
        status: None,
        can_cancel: true,
        can_pause: true,
        control: exo_rpc::TransferControl::Pause,
        store_url: None,
        is_active: true,
    };
    assert_eq!(transfer_percent(&prog), Some(50.0));
    assert_eq!(
        install_verb(&prog, PrimaryActionKind::Install),
        "Downloading"
    );
    assert_eq!(install_verb(&prog, PrimaryActionKind::Update), "Updating");
    assert_eq!(format_size(1_073_741_824), "1.0 GB");
}

#[test]
fn a_transfer_without_a_named_phase_still_says_what_it_is_doing() {
    use crate::game_actions::transfer_phase;
    let quiet = |percent: f64, status: Option<&str>| InstallProgress {
        game_id: Some("steam:10".into()),
        percent,
        status: status.map(Into::into),
        is_active: true,
        ..Default::default()
    };
    assert_eq!(transfer_phase(&quiet(42.0, None)), "Downloading");
    assert_eq!(transfer_phase(&quiet(0.0, None)), "Preparing");
    assert_eq!(
        transfer_phase(&quiet(0.0, Some("Installing…"))),
        "Installing"
    );
    assert_eq!(
        transfer_phase(&quiet(10.0, Some("Updating 2 files"))),
        "Updating"
    );
    assert_eq!(
        transfer_phase(&quiet(10.0, Some("Verifying files…"))),
        "Verifying"
    );
    let done = InstallProgress {
        phase: "completed".into(),
        ..quiet(100.0, None)
    };
    assert_eq!(transfer_phase(&done), "Finalizing");
}

#[test]
fn connected_mode_has_no_fake_perf_data_and_handles_events() {
    let mut s = AppState::for_host_pipe();
    s.status = HostStatus::Connected;
    s.games.push(Game {
        id: "steam:1091500".into(),
        title: "Cyberpunk 2077".into(),
        store: "steam".into(),
        installed: true,
        owned: true,
        ..Default::default()
    });
    s.open_game_page("steam:1091500");

    let redrew_ach = s.apply_host_event(HostEvent::GameAchievements(GameAchievementsEvent {
        id: "steam:1091500".into(),
        unlocked: 15,
        total: 50,
        ..Default::default()
    }));
    assert!(redrew_ach);
    assert_eq!(
        s.game_extras.as_ref().and_then(|e| e.achievements_unlocked),
        Some(15)
    );
    assert_eq!(
        s.game_extras.as_ref().and_then(|e| e.achievements_total),
        Some(50)
    );
}

#[test]
fn playtime_headlines_keep_every_kind_honest() {
    use super::metadata::playtime_headline;
    use exo_rpc::PlaytimeKind;
    assert_eq!(
        crate::library::playtime_label(219 * 60, PlaytimeKind::Exact).as_deref(),
        Some("219 hr played")
    );
    assert_eq!(
        crate::library::playtime_label(219 * 60, PlaytimeKind::LowerBound).as_deref(),
        Some("219+ hr played")
    );
    assert_eq!(
        crate::library::playtime_label(219 * 60, PlaytimeKind::Estimated).as_deref(),
        Some("~219 hr played")
    );
    assert_eq!(
        crate::library::playtime_label(7 * 60, PlaytimeKind::Tracked).as_deref(),
        Some("7 hr in Exo")
    );
    assert_eq!(
        playtime_headline(219 * 60, PlaytimeKind::Exact).as_deref(),
        Some("219 hours")
    );
    assert_eq!(
        playtime_headline(219 * 60, PlaytimeKind::LowerBound).as_deref(),
        Some("219+ hours")
    );
    assert_eq!(
        playtime_headline(219 * 60, PlaytimeKind::Estimated).as_deref(),
        Some("~219 hours")
    );
    assert_eq!(
        playtime_headline(7 * 60, PlaytimeKind::Tracked).as_deref(),
        Some("7 hours")
    );
}
#[test]
fn release_year_is_honest() {
    assert_eq!(super::release_year("2022-02-25").as_deref(), Some("2022"));
    assert_eq!(super::release_year("Coming soon"), None);
    assert_eq!(super::release_year("999"), None);
}
