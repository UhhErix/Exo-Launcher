use super::*;

#[test]
fn blocked_pause_opens_downloads_instead_of_a_queue_prompt() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.update(|s, _| {
        s.install_queue = Some(exo_rpc::events::InstallQueueEvent {
            queued_game_ids: vec!["steam:730".into()],
            paused_downloads: vec![exo_rpc::events::PausedDownloadItem {
                game_id: "steam:730".into(),
                title: "The Last Expedition".into(),
                store: "steam".into(),
                action: "install".into(),
                reason: "Waiting for your Steam account".into(),
                can_resume: false,
            }],
            ..Default::default()
        });
    });
    rt.frame(0.3);
    rt.settle_all();
    show_groups(&mut rt, true);
    assert_eq!(tile_subtitle(&rt, "steam:730").as_deref(), Some("Paused"));
    show_groups(&mut rt, false);
    assert!(rt.presented("gp-resume").is_none());
    assert!(rt.presented("gp-queued").is_none());
    assert!(
        texts(&rt)
            .iter()
            .any(|t| t == "Waiting for your Steam account")
    );
    rt.try_click("gp-paused").expect("inspect paused transfer");
    assert!(rt.state.downloads.open);
    assert!(!rt.state.is_confirm_armed("gp-dequeue-transfer"));
}

#[cfg(windows)]
#[test]
fn install_requirements_and_update_queue_answer_on_the_page() {
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|m, _| {
        Some(Ok(match m {
            "game.install" => {
                json!({"ok":false,"needsDependencies":true,"missingDependencies":[{"id":"dx","name":"DirectX","canOfferInstall":true}]})
            }
            "runtimes.install" => json!({"ok":true}),
            "game.update" => {
                json!({"ok":true,"queued":true,"queuedGameIds":["steam:730"],"pausedDownloads":[{"gameId":"gog:other","canResume":true}]})
            }
            _ => return None,
        }))
    });
    let mut rt = primary_fixture(Case::NotInstalled);
    host.attach(&mut rt.state);
    rt.try_click("gp-install").unwrap();
    host.receive(&mut rt);
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|w| w.contains("DirectX")));
    assert!(texts(&rt).iter().any(|w| w == "Install requirements"));
    rt.try_click("gp-play").unwrap();
    host.receive(&mut rt);
    assert!(host.sent().contains(&(
        "runtimes.install".into(),
        json!({"gameId":"steam:730","ids":["dx"]})
    )));
    let mut rt = primary_fixture(Case::Updating);
    host.attach(&mut rt.state);
    rt.try_click("gp-update").unwrap();
    host.receive(&mut rt);
    settle(&mut rt);
    assert!(rt.presented("gp-queued").is_some());
    assert!(texts(&rt).iter().any(|w| w == "Queued"));
    assert_eq!(
        rt.state.install_queue.as_ref().unwrap().paused_downloads[0].game_id,
        "gog:other"
    );
}

/// One transfer is drawn once per surface: the page's own progress
/// control with its one detail line, no facts row or second bar, a
/// glyph-sized ring in Downloads, and a quiet dot on the rail tile.
#[test]
fn one_transfer_shows_once_on_the_page_and_once_in_the_top_bar() {
    use crate::state::Room;
    // The fixture last played 2026-12-07; this clock makes the rail's
    // ordinary subtitle exactly "Played 4 days ago" whenever the suite runs.
    let _clock = crate::state::ProofClockGuard::fixed(1_796_904_000);

    let size = (1920.0, 1080.0);
    let mut rt = runtime(Case::Updating, size, 1.0);
    let panel = |rt: &Runtime<AppState>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    };

    // The page: one progress control, one detail line, nothing else.
    assert_eq!(
        count_key(&rt, "gp-transfer"),
        1,
        "the page draws exactly one progress control"
    );
    assert_eq!(
        count_key(&rt, "gp2-transfer-detail"),
        1,
        "the page draws exactly one detail line"
    );
    let control = panel(&rt, "gp-transfer");
    assert_eq!(
        control.label.as_deref(),
        Some("Updating, 50%. Pause or manage this download in Steam."),
        "a Steam transfer's control names where its pause lives"
    );
    assert_eq!(
        control.help.as_deref(),
        Some("Pause or manage this download in Steam"),
        "the control's tooltip names the same route"
    );
    assert_eq!(
        panel(&rt, "gp2-transfer-detail").text.as_deref(),
        Some("Downloading update · 1.0 of 2.0 GB"),
        "the detail line carries the phase and the bytes"
    );
    assert!(
        rt.elements().into_iter().any(|e| !e.exiting
            && e.key.as_deref() == Some("gp2-transfer-detail")
            && e.role == "status"),
        "the detail line announces itself as status"
    );
    for key in [
        "gp2-transfer-bar",
        "gp2-transfer-meta",
        "gp2-hero-facts",
        "gp2-hero-stats",
        "gp2-manage-summary",
    ] {
        assert!(
            rt.presented(key).is_none(),
            "a transfer must not add a second progress display ({key})"
        );
    }

    // Keep global progress without duplicating the percentage text.
    assert_eq!(count_key(&rt, "top-downloads-ring"), 1);
    assert!(
        rt.presented("top-downloads-pct").is_none()
            && rt.presented("top-downloads-count").is_none()
    );
    assert_eq!(
        panel(&rt, "top-downloads-btn").label.as_deref(),
        Some("50%, open downloads")
    );

    assert!(rt.presented("library-list").is_none());
    show_groups(&mut rt, true);
    // The selected rail row: a quiet dot at most. It never announces the
    // transfer again in words or with a percentage or ring.
    assert!(
        rt.presented("row-ring-steam:730").is_none(),
        "the rail tile must not carry a progress ring"
    );
    let tile_words = tile_texts(&rt, "steam:730");
    assert!(
        tile_words.iter().all(|t| !t.starts_with("Updating")
            && !t.starts_with("Downloading")
            && !t.starts_with("Installing")
            && !t.starts_with("Finalizing")),
        "the rail row must not repeat the transfer's verb: {tile_words:?}"
    );
    assert!(
        tile_words.iter().all(|t| !t.contains('%')),
        "the rail row must not repeat the transfer's percentage: {tile_words:?}"
    );
    assert_eq!(
        tile_dots(&rt, "steam:730"),
        1,
        "at most one quiet activity dot on the selected tile"
    );
    // Under the transfer the selected row falls through to ordinary
    // metadata: at this width that is its columns, with no subtitle and never
    // an update it is already applying.
    assert_eq!(
        tile_subtitle(&rt, "steam:730"),
        None,
        "the selected tile's metadata sits in its columns: {tile_words:?}"
    );
    assert!(
        tile_words.iter().any(|t| t == "4 days ago"),
        "the selected tile still says when it was last played: {tile_words:?}"
    );
    assert!(
        tile_words.iter().all(|t| t != "Update available"),
        "the tile applying the update must not say one is available: {tile_words:?}"
    );
    show_groups(&mut rt, false);
    let all_text = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect::<Vec<_>>();
    assert!(
        all_text.iter().all(|t| t != "Updating."),
        "the rail must not announce the transfer a second time: {all_text:?}"
    );
    assert_eq!(
        all_text
            .iter()
            .filter(|t| t.starts_with("Updating") && t.contains('%'))
            .count(),
        1,
        "the percent appears once, on the page's own control"
    );

    // Steam's download is not Exo's: the control hands the user to
    // Steam's downloads page instead of a Pause the host would refuse.
    rt.try_click("gp-transfer")
        .expect("the progress control takes a click");
    assert_eq!(
        rt.state.feedback.invoked.as_deref(),
        Some("steam://open/downloads"),
        "clicking a Steam transfer's control opens Steam's downloads"
    );

    // The transfer ends while an update is still pending: now the idle row
    // may say so, and the quiet dot goes with the transfer.
    show_groups(&mut rt, true);
    rt.update(|s, _| s.install_progress = None);
    rt.frame(0.3);
    rt.settle_all();
    assert_eq!(
        tile_subtitle(&rt, "steam:730").as_deref(),
        Some("Update available"),
        "an idle row with a real pending update says so: {:?}",
        tile_texts(&rt, "steam:730")
    );
    assert_eq!(
        tile_dots(&rt, "steam:730"),
        0,
        "the quiet dot belongs to the transfer and goes with it"
    );

    // Any other room: the top bar carries the one global indicator.
    let mut other = runtime(Case::Updating, size, 1.0);
    other.update(|s, _| {
        s.feedback.invoked = None;
        s.room = Room::Music;
    });
    for i in 0..40 {
        other.frame(1.0 + f64::from(i) / 60.0);
    }
    other.settle_all();
    assert_eq!(
        count_key(&other, "top-downloads-ring"),
        1,
        "the top bar shows the transfer once when the page is not showing it"
    );
    assert!(
        count_key(&other, "gp-transfer") == 0 && count_key(&other, "gp2-transfer-detail") == 0,
        "the game page is not on screen in another room"
    );
    assert_eq!(
        panel(&other, "top-downloads-btn").label.as_deref(),
        Some("50%, open downloads"),
        "the global indicator carries the overall percent"
    );
    assert_eq!(
        panel(&other, "top-downloads-pct").text.as_deref(),
        Some("50%"),
        "the percent is drawn once next to the ring"
    );
    assert!(
        other.presented("top-downloads-count").is_none(),
        "one transfer needs no count beside the ring"
    );

    // Two transfers: the indicator still appears once, now naming the count.
    other.update(|s, _| {
        s.install_queue = Some(exo_rpc::events::InstallQueueEvent {
            queued_game_ids: vec!["steam:570".into()],
            ..Default::default()
        })
    });
    for i in 0..10 {
        other.frame(3.0 + f64::from(i) / 60.0);
    }
    other.settle_all();
    assert_eq!(
        count_key(&other, "top-downloads-ring"),
        1,
        "still one indicator with two transfers"
    );
    assert_eq!(
        panel(&other, "top-downloads-btn").label.as_deref(),
        Some("50%, 2 downloads, open downloads"),
        "the indicator counts every transfer"
    );
}

/// A transfer Exo runs itself keeps a real Pause: the control targets the
/// progress event's game id (here an alternate copy of the card on screen)
/// and the paused job comes back as a Resume.
#[test]
fn a_host_managed_transfer_pauses_from_the_page_and_turns_resumable() {
    let size = (1920.0, 1080.0);
    let mut rt = runtime(Case::Everything, size, 1.0);
    rt.update(|s, _| {
        s.games[0].variants = vec![exo_rpc::GameVariant {
            id: "epic:stronghold".into(),
            store: "epic".into(),
            installed: true,
            owned: true,
            ..Default::default()
        }];
        s.install_progress = Some(active_transfer_pausable("epic:stronghold"));
    });
    rt.frame(0.2);
    rt.settle_all();
    let control = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("gp-transfer"))
        .expect("the page shows the transfer");
    assert!(
        control
            .label
            .as_deref()
            .is_some_and(|l| l.ends_with("Pause or cancel from the menu.")),
        "a pausable transfer offers Pause: {:?}",
        control.label
    );

    rt.try_click("gp-transfer")
        .expect("the progress control takes a click");
    assert_eq!(
        rt.state.feedback.invoked,
        Some(format!(
            "{}:epic:stronghold",
            exo_rpc::METHOD_GAME_PAUSE_INSTALL
        )),
        "Pause must target the progress event's game id"
    );

    // The host paused it: the transfer stops and the queue offers Resume.
    rt.update(|s, _| {
        s.install_progress = None;
        s.install_queue = Some(exo_rpc::events::InstallQueueEvent {
            paused_downloads: vec![exo_rpc::events::PausedDownloadItem {
                game_id: "epic:stronghold".into(),
                title: "The Last Expedition".into(),
                store: "epic".into(),
                action: "pause".into(),
                reason: "Paused after restart".into(),
                can_resume: true,
            }],
            ..Default::default()
        });
    });
    rt.frame(0.3);
    rt.settle_all();
    assert!(
        rt.presented("gp-resume").is_some(),
        "a paused download turns its page control into Resume"
    );
    assert!(texts(&rt).iter().any(|t| t == "Paused after restart"));
    assert!(
        texts(&rt).iter().any(|t| t == "Resume download"),
        "the control says what it will do: {:?}",
        texts(&rt)
    );
}

/// The progress pill draws only the route the host named. A Riot install
/// and a local copy have no Pause and no store that could manage them, so
/// their pill is a reading with no action and never opens Steam.
#[test]
fn transfers_no_one_can_manage_offer_no_pause_and_no_store_page() {
    let size = (1920.0, 1080.0);
    let pill = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("gp-transfer"))
            .unwrap_or_else(|| panic!("the page shows the transfer"))
    };

    // A Riot install Exo started, for a Riot copy of the card on screen:
    // active Installing progress, but Riot is not an Exo-run downloader and
    // Steam cannot manage it either.
    let mut riot = runtime(Case::Everything, size, 1.0);
    riot.update(|s, _| {
        s.games[0].variants = vec![exo_rpc::GameVariant {
            id: "riot:valorant".into(),
            store: "riot".into(),
            installed: true,
            owned: true,
            ..Default::default()
        }];
        s.install_progress = Some(InstallProgress {
            // Riot's own adapter reports a cancel while installing.
            can_cancel: true,
            ..active_transfer_unmanageable("riot:valorant")
        });
    });
    riot.frame(0.2);
    riot.settle_all();
    let control = pill(&riot);
    assert_eq!(
        control.role, "status",
        "with no route the pill is a reading, not a button"
    );
    assert_eq!(control.label.as_deref(), Some("Installing, 40%."));
    assert_eq!(
        control.help, None,
        "a transfer nothing can manage has no tooltip promising a store"
    );
    assert!(
        !control
            .label
            .as_deref()
            .unwrap_or_default()
            .contains("Steam"),
        "the pill must not promise Steam for a Riot install: {:?}",
        control.label
    );
    let _ = riot.try_click("gp-transfer");
    assert_eq!(
        riot.state.feedback.invoked, None,
        "a Riot install's pill must never open Steam or send a host call"
    );
    // Its context menu offers the one route that applies: Cancel. It never
    // offers Pause or a Steam page that could not touch the install.
    let (rx, ry) = riot.find("gp-transfer").expect("the pill");
    riot.secondary_down(rx, ry);
    riot.secondary_up(rx, ry);
    riot.frame(0.4);
    riot.settle_all();
    assert!(
        riot.presented("ctx-transfer-cancel").is_some(),
        "a Riot install can be cancelled from its menu"
    );
    assert!(
        riot.presented("ctx-transfer-pause").is_none()
            && riot.presented("ctx-transfer-manage").is_none(),
        "a Riot install must offer neither Pause nor a store page"
    );
    let _ = riot.try_click("ctx-transfer-cancel");
    assert!(
        riot.state.is_confirm_armed("gp-cancel-transfer"),
        "the Riot install's only menu action is Cancel, and it asks first"
    );
    assert_eq!(
        riot.state.feedback.invoked, None,
        "Cancel waits for its confirmation before calling the host"
    );

    // The same answer for a local copy, whose own folder is the only place
    // its install is managed.
    let mut local = runtime(Case::Everything, size, 1.0);
    local.update(|s, _| {
        s.games[0].store = "local".into();
        s.install_progress = Some(active_transfer_unmanageable("steam:730"));
    });
    local.frame(0.2);
    local.settle_all();
    let control = pill(&local);
    assert_eq!(control.role, "status");
    assert_eq!(control.label.as_deref(), Some("Installing, 40%."));
    let _ = local.try_click("gp-transfer");
    assert_eq!(
        local.state.feedback.invoked, None,
        "a local copy's pill must never open Steam or send a host call"
    );

    // Steam's own update: the exact Downloads URI the host sent, through
    // the guarded external-open path. A different URL from the host is what
    // opens, so the page cannot be inventing the store.
    let mut steam = runtime(Case::Updating, size, 1.0);
    steam.update(|s, _| {
        s.install_progress = Some(InstallProgress {
            store_url: Some("steam://open/downloads?from=exo-page".into()),
            ..active_transfer()
        });
    });
    steam.frame(0.2);
    steam.settle_all();
    let control = pill(&steam);
    assert_eq!(control.role, "button");
    assert_eq!(
        control.help.as_deref(),
        Some("Pause or manage this download in Steam")
    );
    steam
        .try_click("gp-transfer")
        .expect("a Steam transfer's pill opens Steam's downloads");
    assert_eq!(
        steam.state.feedback.invoked.as_deref(),
        Some("steam://open/downloads?from=exo-page"),
        "the page opens the URL the host sent, not one of its own"
    );
}

/// Zero downloaded bytes with a known total is a reading, not missing data.
#[test]
fn zero_downloaded_bytes_of_a_known_total_reads_zero() {
    let mut rt = runtime(Case::Updating, (1920.0, 1080.0), 1.0);
    rt.update(|s, _| {
        if let Some(progress) = s.install_progress.as_mut() {
            progress.bytes_downloaded = 0;
        }
    });
    rt.frame(0.2);
    rt.settle_all();
    let detail = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("gp2-transfer-detail"))
        .expect("the page shows its one detail line");
    assert_eq!(
        detail.text.as_deref(),
        Some("Downloading update · 0 B of 2.0 GB"),
        "zero of a known total reads as zero, not a dash"
    );
}
