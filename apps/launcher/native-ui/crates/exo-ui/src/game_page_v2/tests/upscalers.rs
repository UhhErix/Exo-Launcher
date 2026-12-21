use super::*;

#[test]
fn an_interrupted_pair_offers_restore_alongside_update() {
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.apply_upscalers_status(
        "steam:730",
        host_upscaler_status_interrupted_pair("steam:730"),
    );
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);

    open_settings(&mut rt);
    rt.frame(0.3);
    assert!(
        rt.presented("gp2-options").is_some(),
        "the settings must be on the page first"
    );
    let sheet = rect(&rt, "gp2-options");
    let restore = rect(&rt, "gp-upscalers-restore");
    let update = rect(&rt, "gp-upscalers-update");
    for (key, r) in [("restore", restore), ("update", update)] {
        assert!(
            r[1] >= sheet[1] - 0.5 && r[1] + r[3] <= sheet[1] + sheet[3] + 0.5,
            "{key} must be reachable inside the sheet: {r:?} in {sheet:?}"
        );
    }
    assert!(
        restore[0] + restore[2] <= update[0] + 0.5 || update[0] + update[2] <= restore[0] + 0.5,
        "the two recoveries must not cover each other: {restore:?} vs {update:?}"
    );

    rt.click("gp-upscalers-restore");
    assert_eq!(
        rt.state.game_page.upscalers.last_request,
        Some(crate::game_upscalers::UpscalerActionRequest::Restore {
            game_id: "steam:730".into(),
        }),
        "Restore in the settings must reach the host for this game: note={:?} error={:?}",
        rt.state.game_page.upscalers.note,
        rt.state.game_page.upscalers.error
    );

    // Busy and anti-cheat still win over both capabilities.
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.apply_upscalers_status(
        "steam:730",
        host_upscaler_status_interrupted_pair("steam:730"),
    );
    s.game_page.upscalers.busy = Some(crate::game_upscalers::UpscalerBusy::Update);
    let mut busy = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut busy);
    settle(&mut busy);
    open_settings(&mut busy);
    busy.frame(0.3);
    assert!(
        busy.presented("gp-upscalers-restore").is_none(),
        "a busy row must not offer a second action"
    );
    assert!(
        busy.presented("gp-upscalers-update").is_some(),
        "a busy row still shows the action it is busy with"
    );

    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    let mut blocked = host_upscaler_status_interrupted_pair("steam:730");
    blocked.blocked = true;
    blocked.anti_cheat_class = exo_rpc::AntiCheatClass::CompetitivePvpOnline;
    s.apply_upscalers_status("steam:730", blocked);
    let mut blocked = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut blocked);
    settle(&mut blocked);
    open_settings(&mut blocked);
    blocked.frame(0.3);
    assert!(
        blocked.presented("gp-upscalers-restore").is_none()
            && blocked.presented("gp-upscalers-update").is_none(),
        "an anti-cheat-blocked row must offer neither recovery"
    );
}

/// A host that answered "no upscaler files" is not the same as a host that
/// has not answered: the settings say which one it is, and a cached
/// negative is never passed off as the current check's answer.
#[test]
fn a_cached_negative_upscaler_scan_is_not_the_current_answer() {
    use crate::game_upscalers::{
        NO_UPSCALER_FILES, NO_UPSCALER_FILES_LAST, UPSCALER_CHECK_FAILED, UPSCALER_CHECK_PENDING,
    };
    let open_sheet = |s: AppState| {
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        settle(&mut rt);
        open_settings(&mut rt);
        rt.frame(0.3);
        assert!(
            rt.presented("gp2-options").is_some(),
            "the settings must be shown"
        );
        rt
    };
    let texts = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
    };
    let no_files = || exo_rpc::GameUpscalersStatus {
        ok: true,
        game_id: "steam:730".into(),
        has_upscalers: false,
        ..Default::default()
    };

    // A completed current scan that found nothing says that.
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.apply_upscalers_status("steam:730", no_files());
    let rt = open_sheet(s);
    assert!(
        texts(&rt).iter().any(|t| t == NO_UPSCALER_FILES),
        "a finished current scan must say it found no files: {:?}",
        texts(&rt)
    );

    // Leave the page and come back: the cached scan is restored and the
    // new visit's host request is in flight. The cached negative must not
    // be shown as the answer while that request is pending.
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.apply_upscalers_status("steam:730", no_files());
    s.game_page.upscalers.clear_for_game("steam:730");
    s.game_page.upscalers.begin_check();
    let rt = open_sheet(s);
    assert!(
        texts(&rt).iter().any(|t| t == UPSCALER_CHECK_PENDING),
        "a pending recheck must say it is checking: {:?}",
        texts(&rt)
    );
    assert!(
        !texts(&rt).iter().any(|t| t == NO_UPSCALER_FILES),
        "a pending check must not show the cached negative as the answer"
    );

    // The request fails (a transport failure records no status): the sheet
    // says the check could not run and offers Try again, never the bare
    // negative.
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.apply_upscalers_status("steam:730", no_files());
    s.game_page.upscalers.clear_for_game("steam:730");
    s.game_page.upscalers.begin_check();
    s.game_page
        .upscalers
        .fail_check(format!("{UPSCALER_CHECK_FAILED}: timed out"));
    let rt = open_sheet(s);
    let failed = texts(&rt);
    assert!(
        failed.iter().any(|t| t.contains(UPSCALER_CHECK_FAILED)),
        "a failed recheck must say it could not run: {failed:?}"
    );
    assert!(
        rt.presented("gp-upscalers-retry").is_some(),
        "a failed recheck must offer Try again"
    );
    assert!(
        !failed.iter().any(|t| t == NO_UPSCALER_FILES),
        "the failed recheck must never show the cached negative as the answer"
    );

    // The retried request answers successfully: only now may the negative
    // caption return.
    let mut rt = rt;
    rt.update(|s, _| s.apply_upscalers_status("steam:730", no_files()));
    rt.frame(0.2);
    assert!(
        texts(&rt).iter().any(|t| t == NO_UPSCALER_FILES),
        "a successful current scan may say no files were found: {:?}",
        texts(&rt)
    );

    // A restored cache with no check this visit is labelled as the last
    // scan, not as this visit's answer.
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.apply_upscalers_status("steam:730", no_files());
    s.game_page.upscalers.clear_for_game("steam:730");
    let rt = open_sheet(s);
    assert!(
        texts(&rt).iter().any(|t| t == NO_UPSCALER_FILES_LAST),
        "a cached negative must be labelled as the last scan: {:?}",
        texts(&rt)
    );
}

/// A cached positive scan is context, not the answer: showing the settings starts
/// a new check, so while it runs the row says it is checking (no Update),
/// a timeout leaves an actionable Try again, and Update returns only after
/// the retry has actually answered.
#[test]
fn a_cached_positive_upscaler_scan_waits_for_the_current_check() {
    use crate::game_upscalers::{UPSCALER_CHECK_FAILED, UPSCALER_CHECK_PENDING};
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.status = HostStatus::Connected;
    s.apply_upscalers_status("steam:730", host_upscaler_status("steam:730"));
    // Leaving the page and coming back restores the cache; the new visit
    // has its own request in flight.
    s.game_page.upscalers.clear_for_game("steam:730");
    s.game_page.upscalers.begin_check();
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);
    open_settings(&mut rt);
    rt.frame(0.3);
    assert!(
        rt.presented("gp2-options").is_some(),
        "the settings must be shown"
    );

    let checking = texts(&rt);
    assert!(
        checking.iter().any(|t| t == UPSCALER_CHECK_PENDING),
        "a pending recheck must say it is checking: {checking:?}"
    );
    assert!(
        rt.presented("gp-upscalers-update").is_none()
            && rt.presented("gp-upscalers-restore").is_none(),
        "a pending check must not offer the cached scan's actions"
    );
    assert!(
        !checking.iter().any(|t| t.contains("update to")),
        "the cached update must not be presented as current: {checking:?}"
    );

    // The request times out: the row says so, labels the cache as the last
    // check, and offers Try again instead of Update.
    rt.update(|st, _| {
        st.game_page
            .upscalers
            .fail_check(format!("{UPSCALER_CHECK_FAILED}: timed out"))
    });
    rt.frame(0.4);
    rt.settle_all();
    let failed = texts(&rt);
    assert!(
        failed.iter().any(|t| t.contains(UPSCALER_CHECK_FAILED)),
        "a failed recheck must say it could not run: {failed:?}"
    );
    assert!(
        failed.iter().any(|t| t.contains("Last check")),
        "the cached scan is shown as the last check: {failed:?}"
    );
    assert!(
        rt.presented("gp-upscalers-retry").is_some(),
        "a failed recheck must offer Try again"
    );
    assert!(
        rt.presented("gp-upscalers-update").is_none()
            && rt.presented("gp-upscalers-restore").is_none(),
        "the failed check must not offer the stale scan's actions"
    );

    // Try again starts a new check: the row is checking, still with no
    // Update, until the host answers.
    click_key(&mut rt, "gp-upscalers-retry");
    rt.frame(0.5);
    let retrying = texts(&rt);
    assert!(
        retrying.iter().any(|t| t == UPSCALER_CHECK_PENDING),
        "Try again must start the check it names: {retrying:?}"
    );
    assert!(
        rt.presented("gp-upscalers-update").is_none(),
        "no Update while the retried check is pending"
    );

    // The retried check answers with the update still waiting: only now
    // does Update come back.
    rt.update(|st, _| st.apply_upscalers_status("steam:730", host_upscaler_status("steam:730")));
    rt.frame(0.6);
    rt.settle_all();
    assert!(
        rt.presented("gp-upscalers-update").is_some(),
        "a successful check may offer Update again"
    );
    assert!(
        rt.presented("gp-upscalers-retry").is_none(),
        "a successful check needs no Try again"
    );
}

#[test]
fn the_options_page_shows_the_upscalers_row_from_the_host_status() {
    const CAPTION: &str = "DLSS 3.7 · update to 4.2 available";
    let mut rt = page_with_upscalers(true);
    open_settings(&mut rt);
    rt.frame(0.3);
    assert!(
        rt.presented("gp2-options").is_some(),
        "the settings must be on the page first"
    );
    // Nothing has been pressed yet, so the request below can only come
    // from the click this test makes.
    assert_eq!(
        rt.state.game_page.upscalers.last_request, None,
        "opening the sheet must not leave a request behind"
    );
    let sheet = rect(&rt, "gp2-options");
    let row = rect(&rt, "gp-row-upscalers");
    assert!(
        row[1] >= sheet[1] - 0.5 && row[1] + row[3] <= sheet[1] + sheet[3] + 0.5,
        "the sheet must show the upscalers row inside it: {row:?} in {sheet:?}"
    );
    assert!(
        rt.presented("gp-upscalers-update").is_some(),
        "the sheet's row must offer Update"
    );
    let sheet_text = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.rect[1] >= sheet[1] - 0.5)
        .filter_map(|e| e.text)
        .collect::<Vec<_>>();
    assert!(
        sheet_text.iter().any(|t| t == CAPTION),
        "the sheet must show the host's upscaler caption: {sheet_text:?}"
    );
    rt.click("gp-upscalers-update");
    let up = &rt.state.game_page.upscalers;
    assert_eq!(
        up.last_request,
        Some(crate::game_upscalers::UpscalerActionRequest::Update {
            game_id: "steam:730".into(),
            confirm_ban_risk: false,
        }),
        "Update in the settings must reach the host: confirm={} error={:?} note={:?} busy={:?}",
        up.confirm_open,
        up.error,
        up.note,
        up.busy
    );

    // The row is the host's report, not the game properties', so it is there
    // while those are still loading.
    let mut rt = page_with_upscalers(false);
    open_settings(&mut rt);
    rt.frame(0.3);
    assert!(
        rt.presented("gp-props-loading").is_some(),
        "the sheet must be in its loading state for this case"
    );
    let sheet = rect(&rt, "gp2-options");
    let row = rect(&rt, "gp-row-upscalers");
    assert!(
        row[1] >= sheet[1] - 0.5 && row[1] + row[3] <= sheet[1] + sheet[3] + 0.5,
        "the sheet must show the upscalers row while game properties load: {row:?} in {sheet:?}"
    );
    assert!(
        rt.presented("gp-upscalers-update").is_some(),
        "the loading sheet's row must offer Update"
    );
}
