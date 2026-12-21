use crate::media_state::MusicService;
use crate::settings_shell::tests::{app_settings, settled};
use crate::settings_state::SettingsSection;
use crate::settings_state::{BackupOp, BackupOutcome, StoreNote};
use crate::state::{AppState, HostStatus};
use rune::{Key, KeyEvent, Mods, Runtime};

macro_rules! host_json {
    ($value:tt) => {
        serde_json::from_value(serde_json::json!($value)).expect("host fixture decodes")
    };
}

pub(crate) const SIZE: (f32, f32) = (1280.0, 800.0);
const STALE: &str = "An earlier problem";

type Snap = fn(&AppState) -> String;
type Build = fn() -> AppState;

const NOTIFY: Snap = |s| {
    format!(
        "{:?}",
        s.wp4.web_prefs.as_ref().map(|w| w.notifications.clone())
    )
};

pub(crate) fn connected(section: SettingsSection) -> AppState {
    let mut s = app_settings(section);
    s.status = HostStatus::Connected;
    s.settings.app_version = Some("0.1.0".into());
    s.settings.onboarding_complete = Some(true);
    s
}

#[cfg(windows)]
#[test]
fn retiring_the_store_connection_drops_account_details_and_pending_secrets() {
    let mut s = library_with_stores();
    s.wp4.store_check_busy = true;
    s.wp4.account_busy_store = Some("steam".into());
    s.wp4.account_menu_store = Some("steam".into());
    s.wp4.account_menu_confirm_id = Some("u1".into());
    s.wp4.steam_panel_open = true;
    s.wp4.steam_pass.text = "fixture password".into();
    s.wp4.steam_guard.set_value("AB123");
    s.wp4.steam_busy = true;
    s.wp4.steam_poll_at = Some(1.0);
    s.wp4.steam_step = Some(host_json!({"state":"waiting", "challengeUrl":"fixture"}));
    s.wp4.steam_account = Some(host_json!({"signedIn":true,"accountName":"juniper"}));
    s.wp4.steam_offline_pending = Some(true);
    s.wp4.epic_confirm_remove = Some("e1".into());
    s.host_disconnected("pipe closed".into());
    assert!(s.wp4.store_accounts.is_none() && s.wp4.steam_account.is_none());
    assert!(!s.wp4.steam_busy && !s.wp4.steam_panel_open && !s.wp4.store_check_busy);
    assert!(s.wp4.steam_pass.text.is_empty() && s.wp4.steam_guard.is_empty());
    assert!(s.wp4.steam_poll_at.is_none() && s.wp4.steam_step.is_none());
    assert!(s.wp4.steam_offline_pending.is_none() && s.wp4.account_busy_store.is_none());
    assert!(s.wp4.account_menu_store.is_none() && s.wp4.account_menu_confirm_id.is_none());
    assert!(s.wp4.epic_confirm_remove.is_none());
}

#[cfg(windows)]
#[test]
fn changing_steam_sign_in_mode_retires_the_old_challenge_and_clears_typed_secrets() {
    use crate::settings_state::SteamSignInMode;
    let mut s = library_with_stores();
    s.wp4.steam_panel_open = true;
    s.wp4.steam_busy = true;
    s.wp4.steam_step = Some(host_json!({"state":"waiting","challengeUrl":"old"}));
    s.wp4_steam_switch_mode(SteamSignInMode::Password);
    assert!(!s.wp4.steam_busy && s.wp4.steam_step.is_none());
    s.wp4.steam_pass.text = "fixture password".into();
    s.wp4.steam_guard.set_value("AB123");
    s.wp4_steam_switch_mode(SteamSignInMode::Qr);
    assert!(s.wp4.steam_pass.text.is_empty() && s.wp4.steam_guard.is_empty());
}

#[cfg(windows)]
#[test]
fn settings_store_reads_keep_the_newest_accounts_and_report_a_failed_reload() {
    use serde_json::json;
    let mut checks = 0;
    let mut accounts = 0;
    let host = crate::host_recorder::RecordingHost::responding(move |method, _| match method {
        "stores.matrix" => {
            checks += 1;
            match checks {
                1 => Some(Ok(json!([{"store":"epic","checkSequence":3}]))),
                2 | 5 => Some(Ok(json!([{"store":"steam","checkSequence":4}]))),
                3 => Some(Ok(json!([{"store":"epic","checkSequence":2}]))),
                _ => Some(Err("slow store".into())),
            }
        }
        "accounts.list" => {
            accounts += 1;
            let name = if accounts == 1 { "Earlier" } else { "Current" };
            Some(Ok(json!({"ok":true,"steam":{"current":name}})))
        }
        _ => None,
    });
    let mut s = library_with_stores();
    host.attach(&mut s);
    s.wp4_load_stores_matrix();
    let old = host.take_replies();
    s.wp4_load_stores_matrix();
    host.take_replies()(&mut s);
    old(&mut s);
    assert_eq!(s.wp4.stores[0].store, "steam");
    s.wp4_load_stores_matrix();
    host.take_replies()(&mut s);
    assert_eq!(s.wp4.stores[0].store, "steam");
    s.wp4_load_stores_matrix();
    host.take_replies()(&mut s);
    assert!(s.wp4.store_list_error.is_some());
    assert_eq!(s.wp4.stores[0].store, "steam");
    s.wp4_load_stores_matrix();
    host.take_replies()(&mut s);
    assert!(s.wp4.store_list_error.is_none() && !s.wp4.store_list_loading);
    s.wp4_load_store_accounts();
    let prior = host.take_replies();
    s.wp4_load_store_accounts();
    host.take_replies()(&mut s);
    prior(&mut s);
    let steam = s
        .wp4
        .store_accounts
        .as_ref()
        .unwrap()
        .steam
        .as_ref()
        .unwrap();
    assert_eq!(steam.current.as_deref(), Some("Current"));
}

#[cfg(windows)]
#[test]
fn retired_store_actions_cannot_finish_new_requests_or_restore_an_old_challenge() {
    use crate::settings_state::SteamSignInMode;
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
        "steam.signInQr" => Some(Ok(json!({"state":"waiting","challengeUrl":"old"}))),
        "steam.account" => Some(Ok(json!({"signedIn":true,"accountName":"old"}))),
        "stores.check" => Some(Ok(json!({"state":"complete"}))),
        "accounts.switch" => Some(Ok(json!({"ok":true,"message":"old"}))),
        _ => None,
    });
    let mut s = library_with_stores();
    host.attach(&mut s);
    s.wp4_steam_begin_sign_in();
    let qr = host.take_replies();
    s.wp4_steam_switch_mode(SteamSignInMode::Password);
    qr(&mut s);
    assert!(s.wp4.steam_step.is_none() && !s.wp4.steam_busy);
    s.wp4_load_steam_account();
    let account = host.take_replies();
    s.wp4_run_store_account_action("steam".into(), "accounts.switch", json!({}), None);
    let switch = host.take_replies();
    s.wp4_check_stores();
    let check = host.take_replies();
    s.host_disconnected("test".into());
    s.rpc_generation += 1;
    host.attach(&mut s);
    s.wp4.account_busy_store = Some("epic".into());
    s.wp4.store_check_busy = true;
    account(&mut s);
    switch(&mut s);
    check(&mut s);
    assert!(s.wp4.steam_account.is_none());
    assert!(s.wp4.account_line.is_empty());
    assert_eq!(s.wp4.account_busy_store.as_deref(), Some("epic"));
    assert!(s.wp4.store_check_busy);
}

#[cfg(windows)]
#[test]
fn check_again_recovers_store_and_steam_accounts_after_failed_lookups() {
    use serde_json::json;
    let mut ready = false;
    let host = crate::host_recorder::RecordingHost::responding(move |method, _| {
        Some(match method {
            "stores.check" => {
                ready = true;
                Ok(json!({"state":"complete"}))
            }
            "accounts.list" if !ready => Ok(json!({"ok":false})),
            "steam.account" if !ready => Err("account unavailable".into()),
            "accounts.list" => Ok(json!({"ok":true, "steam":{"current":"Maple"}})),
            "steam.account" => Ok(json!({"signedIn":true, "accountName":"Maple"})),
            "stores.matrix" => Ok(
                json!([{"store":"steam","displayName":"Steam","clientPresent":true,"checkSequence":19}]),
            ),
            _ => return None,
        })
    });
    let mut rt = settled(library_with_stores(), SIZE);
    host.attach(&mut rt.state);
    rt.state.wp4.store_check_copy = None;
    rt.state.wp4_load_store_accounts();
    host.receive(&mut rt);
    rt.state.wp4_load_steam_account();
    host.receive(&mut rt);
    let mut at = 1.0;
    step(&mut rt, &mut at);
    assert!(words(&rt).contains("Couldn’t read store accounts"));
    assert!(rt.state.wp4.store_accounts.is_none() && rt.state.wp4.steam_account.is_none());
    host.sent();
    press(&mut rt, "set-stores-check", &mut at);
    host.receive(&mut rt);
    let calls = host.sent();
    for method in [
        "stores.check",
        "stores.matrix",
        "accounts.list",
        "steam.account",
    ] {
        assert_eq!(
            calls.iter().filter(|(m, _)| m == method).count(),
            1,
            "{method}"
        );
    }
    for _ in 0..3 {
        host.receive(&mut rt);
        let settings = &rt.state.wp4;
        if settings.steam_account.is_some()
            && settings.store_accounts.is_some()
            && !settings.store_list_loading
        {
            break;
        }
    }
    step(&mut rt, &mut at);
    assert!(!words(&rt).contains("Couldn’t read store accounts"));
    assert_eq!(
        rt.state
            .wp4
            .steam_account
            .as_ref()
            .unwrap()
            .account_name
            .as_deref(),
        Some("Maple")
    );
    assert_eq!(rt.state.wp4.stores[0].check_sequence, 19);
    assert!(
        controls(&rt)
            .iter()
            .any(|c| c.key == "set-store-acct-steam" && c.enabled)
    );
}

#[test]
fn conflicting_account_controls_and_confirmations_are_disabled_together() {
    let mut s = library_with_stores();
    s.wp4.account_busy_store = Some("riot".into());
    s.wp4.epic_removing_key = Some("another".into());
    let rt = settled(s, SIZE);
    for key in ["epic-rem-e1", "set-store-acct-steam", "set-store-acct-riot"] {
        assert!(
            controls(&rt).iter().any(|c| c.key == key && !c.enabled),
            "{key}"
        );
    }
    let mut s = library_with_stores();
    s.wp4.steam_account = Some(host_json!({"signedIn":true, "accountName":"Maple"}));
    s.wp4.account_menu_store = Some("steam".into());
    s.wp4.account_menu_confirm_id = Some("library-out".into());
    s.wp4.account_busy_store = Some("riot".into());
    let rt = settled(s, SIZE);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("acct-go-steam-library-out") && !e.focusable)
    );
}

#[cfg(windows)]
#[test]
fn leaving_settings_cancels_the_active_steam_challenge_and_erases_inputs() {
    let host = crate::host_recorder::RecordingHost::start();
    for departure in ["tab", "search", "close"] {
        let mut s = library_with_stores();
        host.attach(&mut s);
        s.wp4.steam_panel_open = true;
        s.wp4.steam_pass.text = "fixture password".into();
        s.wp4.steam_guard.set_value("AB123");
        s.wp4.steam_poll_at = Some(1.0);
        match departure {
            "tab" => s.pc.settings_section = SettingsSection::General,
            "search" => s.pc.settings_query.text = "clips".into(),
            _ => s.hide_settings(),
        }
        s.wp4_tick_with_tx(5.0, None);
        assert!(!s.wp4.steam_panel_open && s.wp4.steam_poll_at.is_none());
        assert!(s.wp4.steam_pass.text.is_empty() && s.wp4.steam_guard.is_empty());
        let calls = host.sent();
        assert_eq!(
            calls
                .iter()
                .filter(|(m, _)| m == "steam.signInCancel")
                .count(),
            1
        );
        assert!(calls.iter().all(|(m, _)| m != "steam.signInPoll"));
    }
}

#[cfg(windows)]
#[test]
fn slow_manual_checks_recover_settings_in_either_delivery_order() {
    use serde_json::json;
    for early in [false, true] {
        let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
            "stores.check" => Some(Ok(json!({"state":"pending","checkSequence":12}))),
            _ => None,
        });
        let mut s = library_with_stores();
        host.attach(&mut s);
        s.wp4_check_stores();
        let reply = host.take_replies();
        let update = |s: &mut AppState, seq| {
            s.apply_host_event(exo_rpc::HostEvent::LibraryUpdated(host_json!({
                "sequence": seq, "games": [],
                "stores":[{"store":"steam","displayName":"Steam","clientPresent":true,"checkSequence":seq}]
            })));
        };
        update(&mut s, 11);
        if early {
            update(&mut s, 12);
        }
        reply(&mut s);
        assert!(!s.wp4.store_check_busy);
        if !early {
            assert!(s.wp4.store_check_copy.is_some());
            update(&mut s, 12);
        }
        assert!(s.wp4.store_check_copy.is_none());
        assert_eq!(s.wp4.stores[0].check_sequence, 12);
        let calls = host.sent();
        assert!(calls.iter().any(|(m, _)| m == "accounts.list"));
        assert!(calls.iter().any(|(m, _)| m == "steam.account"));
    }
}

#[cfg(windows)]
#[test]
fn store_lookup_failure_still_retries_accounts_and_disappearing_steam_ends_the_challenge() {
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
        "stores.check" => Some(Err("unavailable".into())),
        "stores.matrix" => Some(Ok(json!([{"store":"local","checkSequence":20}]))),
        "accounts.list" => Some(Ok(json!({"ok":true,"steam":{"current":"Maple"}}))),
        "steam.account" => Some(Ok(json!({"signedIn":true, "accountName":"Maple"}))),
        _ => None,
    });
    let mut s = library_with_stores();
    host.attach(&mut s);
    s.wp4.steam_panel_open = true;
    s.wp4.steam_pass.text = "fixture".into();
    s.wp4_load_stores_matrix();
    host.take_replies()(&mut s);
    assert!(!s.wp4.steam_panel_open && s.wp4.steam_pass.text.is_empty());
    assert!(
        host.sent()
            .iter()
            .any(|(method, _)| method == "steam.signInCancel")
    );
    s.wp4.store_accounts = None;
    s.wp4_check_stores();
    host.take_replies()(&mut s);
    for _ in 0..2 {
        host.take_replies()(&mut s);
        if s.wp4.steam_account.is_some() && s.wp4.store_accounts.is_some() {
            break;
        }
    }
    assert!(s.wp4.store_check_copy.is_some() && !s.wp4.store_check_busy);
    assert_eq!(
        s.wp4.steam_account.unwrap().account_name.as_deref(),
        Some("Maple")
    );
    assert_eq!(
        s.wp4
            .store_accounts
            .unwrap()
            .steam
            .unwrap()
            .current
            .as_deref(),
        Some("Maple")
    );
}

#[cfg(windows)]
#[test]
fn a_late_manual_check_keeps_the_more_recent_settings_read() {
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
        "stores.check" => Some(Ok(json!({"state":"pending","checkSequence":8}))),
        "stores.matrix" => Some(Ok(
            json!([{"store":"riot","clientPresent":true,"checkSequence":9}]),
        )),
        _ => None,
    });
    let mut s = library_with_stores();
    host.attach(&mut s);
    s.wp4_check_stores();
    host.take_replies()(&mut s);
    if s.wp4.store_list_loading {
        let _discard = host.take_replies();
    }
    s.wp4_load_stores_matrix();
    let newer = host.take_replies();
    s.apply_host_event(exo_rpc::HostEvent::LibraryUpdated(host_json!({
        "sequence":3,"games":[], "stores":[{"store":"steam","clientPresent":true,"checkSequence":8}]
    })));
    assert!(s.wp4.store_list_loading);
    newer(&mut s);
    assert_eq!(s.wp4.stores[0].store, "riot");
    assert!(s.wp4.store_check_copy.is_none());
    s.wp4_check_stores();
    let retry = host
        .sent()
        .into_iter()
        .rfind(|(m, _)| m == "stores.check")
        .unwrap()
        .1;
    assert_eq!(retry["retrySequence"].as_u64().unwrap_or(0), 0);
}

#[cfg(windows)]
#[test]
fn invalidating_a_slow_check_leads_to_a_bounded_read_and_an_explicit_retry() {
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
        "stores.check" => Some(Ok(json!({"state":"pending","checkSequence":9}))),
        "stores.matrix" => Some(Err("superseded".into())),
        _ => None,
    });
    let mut s = library_with_stores();
    host.attach(&mut s);
    s.wp4_check_stores();
    host.take_replies()(&mut s);
    s.apply_host_event(exo_rpc::HostEvent::LibraryUpdated(host_json!({
        "sequence":4,"games":[], "stores":[]
    })));
    assert!(s.wp4.store_list_loading);
    host.take_replies()(&mut s);
    assert!(!s.wp4.store_list_loading);
    assert!(
        s.wp4
            .store_check_copy
            .as_deref()
            .is_some_and(|copy| copy.contains("Couldn’t finish"))
    );
    let calls = host.sent();
    assert!(calls.iter().any(|(m, _)| m == "accounts.list"));
    assert!(calls.iter().any(|(m, _)| m == "steam.account"));
    s.wp4_check_stores();
    let sent = host.sent();
    let retry = sent.iter().find(|(m, _)| m == "stores.check").unwrap();
    assert_eq!(retry.1["retrySequence"], 9);
}

#[cfg(windows)]
#[test]
fn preference_writes_recover_from_failure_and_ignore_an_old_connection() {
    let host = crate::host_recorder::RecordingHost::responding(|method, params| match method {
        "web.preferences.get" => Some(Ok(serde_json::json!({
            "musicService": "youtube", "notifications": "block"
        }))),
        "web.preferences.set" if params["notifications"] == "allow" => {
            Some(Err("disk full".into()))
        }
        "web.preferences.set" => Some(Ok(serde_json::json!({
            "musicService": "apple", "notifications": "block"
        }))),
        _ => None,
    });
    let mut rt = settled(general(), SIZE);
    host.attach(&mut rt.state);
    rt.state.wp4_load_web_prefs();
    host.receive(&mut rt);
    rt.state.wp4_set_web_notifications("allow");
    assert_eq!(
        rt.state.wp4.web_prefs.as_ref().unwrap().notifications,
        "allow"
    );
    host.receive(&mut rt);
    assert_eq!(
        rt.state.wp4.web_prefs.as_ref().unwrap().notifications,
        "block"
    );
    assert_eq!(
        rt.state.pc.web_preferences.as_ref().unwrap().notifications,
        "block"
    );
    assert!(!rt.state.wp4.web_prefs_saving);
    assert!(rt.state.wp4.web_prefs_error.is_some());

    rt.state.set_music_service("apple");
    rt.state.rpc_generation += 1;
    host.receive(&mut rt);
    assert_eq!(rt.state.media.music_service, MusicService::YouTube);
    assert_eq!(
        rt.state
            .pc
            .web_preferences
            .as_ref()
            .unwrap()
            .music_service
            .as_deref(),
        Some("youtube")
    );
}

pub(crate) fn general() -> AppState {
    let mut s = connected(SettingsSection::General);
    s.media.music_service = MusicService::YouTube;
    s.pc.backup = Some(host_json!({"ok": true, "last": null}));
    s.wp4.backup_outcome = Some(BackupOutcome {
        kind: BackupOp::Now,
        ok: false,
        text: STALE.into(),
    });
    s
}

fn general_busy() -> AppState {
    let mut s = general();
    s.wp4.backup_busy = Some(BackupOp::Export);
    s
}

pub(crate) fn library_without_stores() -> AppState {
    let mut s = connected(SettingsSection::Library);
    s.settings.default_install_root = Some("D:\\Games".into());
    s.wp4.store_check_copy = Some("Could not check the stores. Try again.".into());
    s.wp4.folder_error = Some(STALE.into());
    s
}

pub(crate) fn library_with_stores() -> AppState {
    let mut s = connected(SettingsSection::Library);
    s.wp4.epic_remove_error = Some(("e1".into(), STALE.into()));
    s.wp4.store_check_copy = Some("Could not check the stores. Try again.".into());
    s.wp4.steam_offline_error = Some(STALE.into());
    s.wp4.folder_error = Some(STALE.into());
    s.wp4.stores = host_json!([
        {"store": "steam", "displayName": "Steam", "clientPresent": true, "agentPresent": true, "signedIn": true},
        {"store": "epic", "displayName": "Epic Games", "clientPresent": true, "backendPresent": true, "signedIn": false},
        {"store": "riot", "displayName": "Riot Games", "clientPresent": true, "signedIn": true}
    ]);
    for store in ["steam", "epic", "riot"] {
        s.wp4.store_notes.insert(
            store.into(),
            StoreNote {
                text: STALE.into(),
                error: true,
            },
        );
    }
    s.wp4.store_accounts = Some(host_json!({
        "ok": true,
        "steam": {"current": "juniper", "canOffline": true, "offline": false, "accounts": [
            {"key": "u1", "name": "juniper", "current": true, "remembered": true}
        ]},
        "riot": {"current": "Moonpetal", "accounts": [{"key": "r1", "name": "Moonpetal", "current": true, "saved": true}]},
        "epic": {"signedIn": false, "added": [{"key": "e1", "name": "second_epic"}]},
        "gog": {"signedIn": false},
        "amazon": {"signedIn": false}
    }));
    s
}

fn ingame_reading() -> AppState {
    let mut s = connected(SettingsSection::InGame);
    s.media.capture_status = Some(host_json!({"ok": true, "present": true}));
    s
}

pub(crate) fn ingame_ready() -> AppState {
    let mut s = ingame_reading();
    s.media.capture_status = Some(host_json!({
        "ok": true, "present": true,
        "settings": {"replaySeconds": 60, "replayMode": "games", "saveReplayKeys": "Ctrl+Alt+F10",
                     "recordKeys": "Ctrl+Alt+F9", "snipKeys": "Ctrl+Alt+F8", "printScreen": false,
                     "folder": "D:\\Captures", "keepGb": 50, "keepDays": 0}
    }));
    s.media.captures_ui.settings_row_error = Some((
        "folder".into(),
        "That folder didn’t open. Try again.".into(),
    ));
    s
}

/// The overlay monitor on: its position, size, chips and hide switch only show then.
fn monitor_on(mut s: AppState) -> AppState {
    s.wp4.monitor.status.on = true;
    s.wp4.monitor.status.state = "on".into();
    s
}

fn ingame_reading_monitor_on() -> AppState {
    monitor_on(ingame_reading())
}

fn ingame_ready_monitor_on() -> AppState {
    monitor_on(ingame_ready())
}

pub(crate) fn about() -> AppState {
    let mut s = connected(SettingsSection::About);
    s.status = HostStatus::Standalone;
    s
}

fn about_crash_reports_on() -> AppState {
    let mut s = about();
    s.settings.send_crash_reports = true;
    s
}

#[test]
fn diagnostic_logs_show_only_while_crash_reports_can_carry_them() {
    let mut rt = settled(about(), SIZE);
    assert!(!rt.state.settings.send_crash_reports);
    assert!(rt.presented("set-privacy-logs").is_none());
    assert!(!words(&rt).contains("Diagnostic logs"));
    assert!(
        !crate::settings::row_shown(&rt.state, "about-privacy-logs"),
        "search must not offer a row the page hides"
    );
    let mut at = 1.0;
    press(&mut rt, "set-privacy-crash", &mut at);
    assert!(rt.state.settings.send_crash_reports);
    assert!(rt.presented("set-privacy-logs").is_some());
    assert!(crate::settings::row_shown(&rt.state, "about-privacy-logs"));
}

pub(crate) fn step(rt: &mut Runtime<AppState>, at: &mut f64) {
    for _ in 0..2 {
        *at += 1.0 / 60.0;
        rt.frame(*at);
        rt.settle_all();
    }
}

pub(crate) fn press(rt: &mut Runtime<AppState>, key: &str, at: &mut f64) {
    rt.update(|_, tx| tx.scroll_key_to(key.to_string(), 80.0));
    step(rt, at);
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} is not on screen"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    step(rt, at);
}

fn inside(elements: &[rune::ElementInfo], mut index: usize, root: &str) -> bool {
    loop {
        if elements[index].key.as_deref() == Some(root) {
            return true;
        }
        match elements[index].parent {
            Some(parent) => index = parent,
            None => return false,
        }
    }
}

struct Control {
    key: String,
    enabled: bool,
}

fn controls(rt: &Runtime<AppState>) -> Vec<Control> {
    let elements = rt.elements();
    elements
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            matches!(
                e.role,
                "button" | "switch" | "checkbox" | "combobox" | "radio"
            ) && !e.exiting
                && inside(&elements, *i, "settings-column")
        })
        .filter_map(|(_, e)| {
            e.key.clone().map(|key| Control {
                key,
                enabled: e.focusable,
            })
        })
        .collect()
}

pub(crate) fn words(rt: &Runtime<AppState>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n")
}

struct Page {
    name: &'static str,
    build: Build,
    acts: &'static [(&'static str, Snap)],
    opens_a_web_page: &'static [&'static str],
    guarded: &'static [&'static str],
    disabled: &'static [(&'static str, &'static str)],
}

fn check(page: Page) {
    let rt = settled((page.build)(), SIZE);
    let found = controls(&rt);
    assert!(!found.is_empty(), "{}: no controls", page.name);
    for control in &found {
        let key = control.key.as_str();
        let acts = page.acts.iter().any(|(k, _)| *k == key);
        let web = page
            .opens_a_web_page
            .iter()
            .any(|k| key == *k || (k.ends_with('-') && key.starts_with(k)));
        let guarded = page.guarded.contains(&key);
        let disabled = page.disabled.iter().find(|(k, _)| *k == key);
        match disabled {
            Some((_, reason)) => {
                assert!(!control.enabled, "{}: {key} should be disabled", page.name);
                assert!(
                    words(&rt).contains(reason),
                    "{}: {key} is disabled without saying {reason:?}",
                    page.name
                );
            }
            None => {
                assert!(
                    acts || web || guarded,
                    "{}: {key} has no check; press it or give the reason it is disabled",
                    page.name
                );
                assert!(
                    control.enabled,
                    "{}: {key} is unexpectedly disabled",
                    page.name
                );
            }
        }
    }
    for (key, snap) in page.acts {
        assert!(
            found.iter().any(|c| c.key == *key),
            "{}: {key} is missing from the page",
            page.name
        );
        let mut rt = settled((page.build)(), SIZE);
        let mut at = 1.0;
        let before = snap(&rt.state);
        press(&mut rt, key, &mut at);
        assert_ne!(
            before,
            snap(&rt.state),
            "{}: pressing {key} changed nothing",
            page.name
        );
    }
    for (key, _) in page.disabled {
        let mut rt = settled((page.build)(), SIZE);
        assert!(
            found.iter().any(|c| c.key == *key),
            "{}: {key} is missing from the page",
            page.name
        );
        let before = fingerprint(&rt.state);
        let mut at = 1.0;
        press(&mut rt, key, &mut at);
        assert_eq!(
            before,
            fingerprint(&rt.state),
            "{}: the disabled {key} still acted",
            page.name
        );
    }
}

fn fingerprint(s: &AppState) -> String {
    format!(
        "{:?} {:?} {} {:?} {:?}",
        s.wp4.backup_busy,
        s.open_dropdown,
        s.wp4.backup_confirm_import,
        s.media.captures_ui.settings_open_choice,
        s.media.captures_ui.listening_hotkey,
    )
}

#[test]
fn general_every_control_acts_on_host_state_or_says_why_not() {
    check(Page {
        name: "General",
        build: general,
        acts: &[
            ("set-text-size-select", |s| format!("{:?}", s.open_dropdown)),
            ("set-start-win", |s| {
                s.settings.start_with_windows.to_string()
            }),
            ("set-close-tray", |s| {
                format!("{:?}", s.settings.close_to_tray)
            }),
            ("set-music-service-select", |s| {
                format!("{:?}", s.open_dropdown)
            }),
            ("set-yt-notifications", NOTIFY),
            ("set-backup-now", |s| {
                s.wp4.backup_outcome.is_some().to_string()
            }),
            ("set-backup-export", |s| {
                s.wp4.backup_outcome.is_some().to_string()
            }),
            ("set-backup-import", |s| {
                s.wp4.backup_confirm_import.to_string()
            }),
        ],
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[],
    });
    check(Page {
        name: "General while a backup runs",
        build: general_busy,
        acts: &[
            ("set-text-size-select", |s| format!("{:?}", s.open_dropdown)),
            ("set-start-win", |s| {
                s.settings.start_with_windows.to_string()
            }),
            ("set-close-tray", |s| {
                format!("{:?}", s.settings.close_to_tray)
            }),
            ("set-music-service-select", |s| {
                format!("{:?}", s.open_dropdown)
            }),
            ("set-yt-notifications", NOTIFY),
        ],
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[
            ("set-backup-now", "Wait for the current backup to finish"),
            ("set-backup-export", "Wait for the current backup to finish"),
            ("set-backup-import", "Wait for the current backup to finish"),
        ],
    });
}

#[test]
fn library_with_no_stores_every_control_acts_on_host_state() {
    check(Page {
        name: "Library without stores",
        build: library_without_stores,
        acts: &[
            ("set-stores-check", |s| {
                format!("{:?}", s.wp4.store_check_copy)
            }),
            ("set-lib-tools", |s| {
                s.settings.show_library_tools.to_string()
            }),
            ("set-install-root-reset", |s| {
                format!("{:?}", s.settings.default_install_root)
            }),
            ("set-install-root-change", |s| {
                format!("{:?}", s.wp4.folder_error)
            }),
            ("set-download-hours-select", |s| {
                s.wp4.download_hours_open.to_string()
            }),
            ("set-dl-pause-playing", |s| {
                s.settings.pause_downloads_while_playing.to_string()
            }),
            ("set-dl-keep-awake", |s| {
                s.settings.keep_awake_downloads.to_string()
            }),
            ("set-get-store-trigger", |s| {
                s.wp4.get_store_menu_open.to_string()
            }),
            ("set-free-games", |s| {
                format!("{} {}", s.today.free_saving, s.today.free_save_failed)
            }),
            ("set-auto-upd", |s| s.settings.auto_update_games.to_string()),
            ("set-layout-library-album", |s| {
                format!("{:?}", s.library_layout())
            }),
        ],
        opens_a_web_page: &[],
        guarded: &["set-layout-library-stage"],
        disabled: &[],
    });
}

#[test]
fn library_store_rows_act_on_the_connected_accounts() {
    check(Page {
        name: "Library with stores",
        build: library_with_stores,
        acts: &[
            ("set-stores-check", |s| {
                s.wp4.store_check_busy.to_string() + &format!("{:?}", s.wp4.store_check_copy)
            }),
            ("set-store-open-steam", |s| {
                s.wp4.store_notes.len().to_string()
            }),
            ("set-store-acct-steam", |s| {
                format!("{:?}", s.wp4.account_menu_store)
            }),
            ("set-steam-offline", |s| {
                format!("{:?}", s.wp4.steam_offline_error)
            }),
            ("set-store-connect-epic", |s| {
                s.wp4.store_notes.len().to_string()
            }),
            ("set-store-open-epic", |s| {
                s.wp4.store_notes.len().to_string()
            }),
            ("set-store-open-riot", |s| {
                s.wp4.store_notes.len().to_string()
            }),
            ("set-store-acct-riot", |s| {
                format!("{:?}", s.wp4.account_menu_store)
            }),
            ("epic-rem-e1", |s| {
                format!("{:?}", s.wp4.epic_confirm_remove)
            }),
            ("set-lib-tools", |s| {
                s.settings.show_library_tools.to_string()
            }),
            ("set-install-root-change", |s| {
                format!("{:?}", s.wp4.folder_error)
            }),
            ("set-download-hours-select", |s| {
                s.wp4.download_hours_open.to_string()
            }),
            ("set-dl-pause-playing", |s| {
                s.settings.pause_downloads_while_playing.to_string()
            }),
            ("set-dl-keep-awake", |s| {
                s.settings.keep_awake_downloads.to_string()
            }),
            ("set-get-store-trigger", |s| {
                s.wp4.get_store_menu_open.to_string()
            }),
            ("set-free-games", |s| {
                format!("{} {}", s.today.free_saving, s.today.free_save_failed)
            }),
            ("set-auto-upd", |s| s.settings.auto_update_games.to_string()),
            ("set-layout-library-album", |s| {
                format!("{:?}", s.library_layout())
            }),
        ],
        opens_a_web_page: &[],
        guarded: &["set-layout-library-stage"],
        disabled: &[],
    });
}

#[test]
fn in_game_controls_act_and_capture_says_why_while_it_is_being_read() {
    const COMMON: &[(&str, Snap)] = &[
        ("set-fps", |s| s.wp4.monitor.status.on.to_string()),
        ("set-fps-position", |s| s.wp4.monitor.menu.to_string()),
        ("set-fps-size", |s| s.wp4.monitor.size_menu.to_string()),
        ("set-fps-hide", |s| {
            s.wp4.monitor.status.hide_over_built_in.to_string()
        }),
        ("set-fps-low", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "low")
                .to_string()
        }),
        ("set-fps-frametime", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "frametime")
                .to_string()
        }),
        ("set-fps-pace", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "pace")
                .to_string()
        }),
        ("set-fps-upscaler", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "upscaler")
                .to_string()
        }),
        ("set-fps-framegen", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "framegen")
                .to_string()
        }),
        ("set-fps-gpu", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "gpu")
                .to_string()
        }),
        ("set-fps-gputemp", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "gputemp")
                .to_string()
        }),
        ("set-fps-cpu", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "cpu")
                .to_string()
        }),
        ("set-fps-vram", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "vram")
                .to_string()
        }),
        ("set-fps-ram", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "ram")
                .to_string()
        }),
        ("set-fps-battery", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "battery")
                .to_string()
        }),
        ("set-fps-clock", |s| {
            s.wp4
                .monitor
                .status
                .items
                .iter()
                .any(|i| i == "clock")
                .to_string()
        }),
        ("set-ach-banners", |s| {
            s.settings.achievement_banners.to_string()
        }),
        ("set-ach-clips", |s| {
            s.settings.achievement_in_clips.to_string()
        }),
        ("set-ach-preview", |s| {
            s.wp4.achievement_preview_index.to_string()
        }),
    ];
    const WAIT: &str = "Reading capture settings…";
    let mut acts: Vec<(&'static str, Snap)> = COMMON.to_vec();
    check(Page {
        name: "In game while capture is read",
        build: ingame_reading_monitor_on,
        acts: Box::leak(acts.clone().into_boxed_slice()),
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[
            ("cap-set-opt-mode-games", WAIT),
            ("cap-set-opt-mode-always", WAIT),
            ("cap-set-opt-mode-off", WAIT),
            ("cap-set-ch-length", WAIT),
            ("cap-set-ch-microphone", WAIT),
            ("cap-set-call", WAIT),
            ("cap-hk-saveReplayKeys", WAIT),
            ("cap-hk-recordKeys", WAIT),
            ("cap-hk-snipKeys", WAIT),
            ("cap-set-prtsc", WAIT),
            ("cap-set-folder-open", WAIT),
            ("cap-set-folder-change", WAIT),
            ("cap-set-ch-gb", WAIT),
            ("cap-set-ch-days", WAIT),
        ],
    });
    const CFG: Snap = |s| {
        let cfg = s
            .media
            .capture_status
            .as_ref()
            .and_then(|c| c.settings.as_ref());
        format!(
            "{:?} {:?}",
            cfg.map(|c| (c.replay_mode.clone(), c.call_voices, c.print_screen)),
            s.media.captures_ui.settings_row_error
        )
    };
    const CHOICE: Snap = |s| format!("{:?}", s.media.captures_ui.settings_open_choice);
    const KEYS: Snap = |s| format!("{:?}", s.media.captures_ui.listening_hotkey);
    acts.extend_from_slice(&[
        ("cap-set-opt-mode-games", CFG),
        ("cap-set-opt-mode-always", CFG),
        ("cap-set-opt-mode-off", CFG),
        ("cap-set-ch-length", CHOICE),
        ("cap-set-ch-microphone", CHOICE),
        ("cap-set-call", CFG),
        ("cap-hk-saveReplayKeys", KEYS),
        ("cap-hk-recordKeys", KEYS),
        ("cap-hk-snipKeys", KEYS),
        ("cap-set-prtsc", CFG),
        ("cap-set-folder-open", CFG),
        ("cap-set-folder-change", |s| {
            s.media.captures_ui.picking_folder.to_string()
        }),
        ("cap-set-ch-gb", CHOICE),
        ("cap-set-ch-days", CHOICE),
    ]);
    check(Page {
        name: "In game",
        build: ingame_ready_monitor_on,
        acts: Box::leak(acts.into_boxed_slice()),
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[],
    });
}

#[cfg(windows)]
#[test]
fn capture_settings_in_flight_cannot_restore_the_previous_root() {
    let host = crate::host_recorder::RecordingHost::responding(|m, _| {
        (m == "capture.settings").then(|| {
            Ok(serde_json::json!({
                "ok":true,"present":true,"settings":{"printScreen":true,"folder":"D:\\Captures"}
            }))
        })
    });
    let mut rt = settled(ingame_ready(), SIZE);
    host.attach(&mut rt.state);
    let mut at = 1.0;
    press(&mut rt, "cap-set-prtsc", &mut at);
    assert!(
        host.sent()
            .iter()
            .any(|(m, p)| m == "capture.settings" && p["printScreen"] == true)
    );
    rt.update(|s, _| {
        s.capture_settings_settled(
            "folder",
            &serde_json::json!({}),
            Some(host_json!({
                "ok":true,"present":true,"folder":"D:\\New","settings":{"folder":"D:\\New"}
            })),
        )
    });
    host.receive(&mut rt);
    step(&mut rt, &mut at);
    assert!(!rt.state.media.captures_ui.saving_settings());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(r"D:\New"))
    );
    assert_eq!(
        rt.state.media.captures_ui.catalog_folder.as_deref(),
        Some(r"D:\New")
    );
}

#[cfg(windows)]
#[test]
fn pop_up_sound_slider_commits_the_displayed_preview_level_and_off() {
    let host = crate::host_recorder::RecordingHost::responding(|m, p| {
        (m == "settings.set").then(|| Ok(p.clone()))
    });
    let mut rt = settled(ingame_ready(), SIZE);
    host.attach(&mut rt.state);
    let mut at = 1.0;
    let key = "set-ach-volume-slider";
    for (fraction, level, label) in [(0.35, 35, "35%"), (0.01, 0, "Off")] {
        rt.update(|_, tx| tx.scroll_key_to(key.to_string(), 80.0));
        step(&mut rt, &mut at);
        let ([x, y, w, h], _) = rt.presented(key).expect("pop-up sound slider");
        let end = x + w * fraction;
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_move(end, y + h / 2.0);
        rt.pointer_up(end, y + h / 2.0);
        step(&mut rt, &mut at);
        let sent = host.sent();
        assert!(
            sent.iter()
                .any(|(method, p)| method == "settings.set" && p["achievementVolume"] == level),
            "{sent:?}"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(label))
        );
        host.receive(&mut rt);
        assert_eq!(rt.state.settings.achievement_volume, Some(level));
    }
}

#[cfg(windows)]
#[test]
fn capture_hotkey_fields_show_confirmed_shortcuts_and_refuse_conflicts_and_modifiers() {
    let host = crate::host_recorder::RecordingHost::responding(|method, patch| {
        if method != "capture.settings" {
            return None;
        }
        let conflict = patch["snipKeys"] == "Ctrl+Alt+F21";
        Some(Ok(serde_json::json!({
            "ok": !conflict, "present":true,
            "message":conflict.then_some("Already used for Save replay."),
            "settings":{"saveReplayKeys":"Ctrl+Alt+F21", "recordKeys":"Ctrl+Alt+F9",
                "snipKeys":if conflict || patch.get("snipKeys").is_none() {"Ctrl+Alt+F8"} else {"Ctrl+Alt+F22"}}
        })))
    });
    let mut rt = settled(ingame_ready(), SIZE);
    host.attach(&mut rt.state);
    rt.on_key = Some(crate::on_key);
    rt.set_modifier_keys(true);
    let mut at = 1.0;
    let shows = |rt: &Runtime<AppState>, text: &str| {
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(text)),
            "{text}"
        );
    };
    for (field, f, label, accepted) in [
        ("saveReplayKeys", 21, "Ctrl + Alt + F21", true),
        ("snipKeys", 21, "Already used for Save replay.", false),
        ("snipKeys", 22, "Ctrl + Alt + F22", true),
    ] {
        press(&mut rt, &format!("cap-hk-{field}"), &mut at);
        assert_eq!(
            rt.state.media.captures_ui.listening_hotkey.as_deref(),
            Some(field),
            "listening on {field} for F{f}"
        );
        rt.key(KeyEvent {
            key: Key::Function(f),
            mods: Mods {
                ctrl: true,
                alt: true,
                ..Mods::default()
            },
        });
        step(&mut rt, &mut at);
        let sent = host.sent();
        assert!(
            sent.iter()
                .any(|(method, p)| method == "capture.settings"
                    && p[field] == format!("Ctrl+Alt+F{f}")),
            "{field} F{f}: {sent:?}, {:?} {:?} {:?}",
            rt.state.status,
            rt.state.media.captures_ui.listening_hotkey,
            rt.state.media.captures_ui.settings_row_error
        );
        host.receive(&mut rt);
        step(&mut rt, &mut at);
        shows(&rt, label);
        let saved = format!("cap-hk-saved-{field}");
        if accepted {
            assert!(rt.presented(&saved).is_some());
            rt.update(|s, tx| {
                s.wp4_tick_with_tx(s.wp4_now_secs() + 2.0, Some(tx));
            });
            step(&mut rt, &mut at);
            assert!(rt.presented(&saved).is_none());
            shows(&rt, label);
        } else {
            assert!(rt.presented(&saved).is_none());
        }
    }
    press(&mut rt, "cap-hk-snipKeys", &mut at);
    for pressed in [true, false] {
        rt.key(KeyEvent {
            key: Key::Modifier {
                modifier: rune::Modifier::ControlLeft,
                pressed,
            },
            mods: Mods {
                ctrl: pressed,
                ..Mods::default()
            },
        });
        step(&mut rt, &mut at);
    }
    shows(&rt, "That key can’t be a shortcut. Try another one.");
    assert_eq!(
        host.sent()
            .iter()
            .filter(|(m, _)| m == "capture.settings")
            .count(),
        0
    );
}

#[test]
fn capture_hotkey_rows_take_the_next_keys_and_a_plain_message_when_they_cannot() {
    let mut rt = settled(ingame_ready(), SIZE);
    rt.on_key = Some(crate::on_key);
    let mut at = 1.0;
    press(&mut rt, "cap-hk-saveReplayKeys", &mut at);
    assert_eq!(
        rt.state.media.captures_ui.listening_hotkey.as_deref(),
        Some("saveReplayKeys")
    );
    rt.key(KeyEvent {
        key: Key::Function(7),
        mods: Mods {
            ctrl: true,
            alt: true,
            ..Mods::default()
        },
    });
    step(&mut rt, &mut at);
    assert_eq!(rt.state.media.captures_ui.listening_hotkey, None);
    assert_eq!(
        rt.state
            .media
            .capture_status
            .as_ref()
            .and_then(|c| c.settings.as_ref())
            .map(|c| c.save_replay_keys.clone())
            .as_deref(),
        Some("Ctrl+Alt+F7")
    );

    press(&mut rt, "cap-hk-recordKeys", &mut at);
    let held = Mods {
        ctrl: true,
        cmd: true,
        alt: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Modifier {
            modifier: rune::Modifier::ControlLeft,
            pressed: true,
        },
        mods: held,
    });
    step(&mut rt, &mut at);
    assert_eq!(
        rt.state.media.captures_ui.listening_hotkey.as_deref(),
        Some("recordKeys"),
        "holding Ctrl is not the shortcut yet"
    );
    assert_eq!(rt.state.media.captures_ui.settings_row_error, None);
    for key in [Key::Function(30), Key::Enter, Key::Left] {
        rt.state.media.captures_ui.settings_row_error = None;
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        step(&mut rt, &mut at);
        assert_eq!(
            rt.state.media.captures_ui.listening_hotkey.as_deref(),
            Some("recordKeys")
        );
        assert_eq!(
            rt.state.media.captures_ui.settings_row_error,
            Some((
                "recordKeys".into(),
                "That key can’t be a shortcut. Try another one.".into()
            ))
        );
    }
    rt.key(KeyEvent {
        key: Key::Command('r'),
        mods: held,
    });
    step(&mut rt, &mut at);
    assert_eq!(rt.state.media.captures_ui.listening_hotkey, None);
    assert_eq!(rt.state.media.captures_ui.settings_row_error, None);
    assert_eq!(
        rt.state
            .media
            .capture_status
            .as_ref()
            .and_then(|c| c.settings.as_ref())
            .map(|c| c.record_keys.clone())
            .as_deref(),
        Some("Ctrl+Alt+R")
    );
}

#[test]
fn every_key_a_capture_hotkey_row_takes_is_one_exo_capture_reads() {
    let addon = include_str!("../../../../capture/ExoCapture/Ui/Ui.cs").to_ascii_lowercase();
    for key in [
        Key::Text(" ".into()),
        Key::Delete,
        Key::Insert,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
        Key::Pause,
        Key::ScrollLock,
    ] {
        let combo = crate::captures::hotkey_combo(&KeyEvent {
            key,
            mods: Mods::default(),
        })
        .expect("a named key");
        assert!(
            addon.contains(&format!("\"{}\"", combo.to_ascii_lowercase())),
            "Exo Capture's Hotkey.Parse has no {combo}"
        );
    }
    assert_eq!(
        crate::captures::hotkey_combo(&KeyEvent {
            key: Key::Text("q".into()),
            mods: Mods {
                alt: true,
                shift: true,
                ..Mods::default()
            },
        })
        .as_deref(),
        Some("Alt+Shift+Q")
    );
}

#[test]
fn escape_drops_the_capture_hotkey_message_and_a_closed_settings_stops_listening() {
    let mut rt = settled(ingame_ready(), SIZE);
    rt.on_key = Some(crate::on_key);
    let mut at = 1.0;
    press(&mut rt, "cap-hk-snipKeys", &mut at);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    step(&mut rt, &mut at);
    assert!(rt.state.media.captures_ui.settings_row_error.is_some());
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    step(&mut rt, &mut at);
    assert_eq!(rt.state.media.captures_ui.listening_hotkey, None);
    assert_eq!(rt.state.media.captures_ui.settings_row_error, None);
    assert!(rt.state.settings_open);
    rt.key(Key::Escape.into());
    step(&mut rt, &mut at);
    assert!(!rt.state.settings_open);

    rt.state.media.captures_ui.listening_hotkey = Some("snipKeys".into());
    rt.state.settings_open = false;
    assert!(!rt.state.capture_hotkey_key(&KeyEvent {
        key: Key::Function(6),
        mods: Mods::default(),
    }));
    assert_eq!(rt.state.media.captures_ui.listening_hotkey, None);
}

#[test]
fn shortcut_listening_owns_space_and_stops_on_focus_loss_or_closing_settings() {
    let mut rt = settled(ingame_ready(), SIZE);
    rt.on_key = Some(crate::on_key);
    let mut at = 1.0;
    press(&mut rt, "cap-hk-recordKeys", &mut at);
    rt.key(Key::Text(" ".into()).into());
    step(&mut rt, &mut at);
    assert_eq!(
        rt.state
            .media
            .capture_status
            .as_ref()
            .unwrap()
            .settings
            .as_ref()
            .unwrap()
            .record_keys,
        "Space"
    );
    assert!(rt.state.media.captures_ui.listening_hotkey.is_none());
    rt.repeat_key(Key::Text(" ".into()).into());
    step(&mut rt, &mut at);
    assert!(rt.state.media.captures_ui.listening_hotkey.is_none());

    rt.key(Key::Enter.into());
    step(&mut rt, &mut at);
    assert_eq!(
        rt.state.media.captures_ui.listening_hotkey.as_deref(),
        Some("recordKeys")
    );
    rt.repeat_key(Key::Enter.into());
    step(&mut rt, &mut at);
    assert!(rt.state.media.captures_ui.settings_row_error.is_none());
    rt.update(|_, tx| tx.focus("cap-hk-snipKeys", true));
    step(&mut rt, &mut at);
    assert!(rt.state.media.captures_ui.listening_hotkey.is_none());
    rt.key(Key::Enter.into());
    step(&mut rt, &mut at);
    assert_eq!(
        rt.state.media.captures_ui.listening_hotkey.as_deref(),
        Some("snipKeys")
    );
    rt.update(|s, _| s.close_settings());
    assert!(rt.state.media.captures_ui.listening_hotkey.is_none());
}

#[test]
fn tab_and_window_deactivation_retire_capture_shortcut_listening() {
    let mut rt = settled(ingame_ready(), SIZE);
    rt.on_key = Some(crate::on_key);
    let mut at = 1.0;
    for shift in [false, true] {
        press(&mut rt, "cap-hk-recordKeys", &mut at);
        assert_eq!(
            rt.state.media.captures_ui.listening_hotkey.as_deref(),
            Some("recordKeys")
        );
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        });
        step(&mut rt, &mut at);
        assert!(rt.state.media.captures_ui.listening_hotkey.is_none());
    }
    press(&mut rt, "cap-hk-recordKeys", &mut at);
    assert!(rt.state.media.captures_ui.listening_hotkey.is_some());
    rt.update(|s, _| s.set_window_focused(false));
    assert!(rt.state.media.captures_ui.listening_hotkey.is_none());
    assert!(rt.state.settings_open);
}

#[test]
fn a_hidden_shortcut_cannot_capture_text_for_another_settings_page() {
    let mut s = ingame_ready();
    let typed = KeyEvent {
        key: Key::Text("s".into()),
        mods: Mods::default(),
    };
    for search in [true, false] {
        s.media.captures_ui.listening_hotkey = Some("recordKeys".into());
        if search {
            s.pc.settings_query.text = "steam".into();
        } else {
            s.pc.settings_query.text.clear();
            s.pc.settings_section = SettingsSection::Library;
        }
        assert!(!s.capture_hotkey_key(&typed));
        assert!(s.media.captures_ui.listening_hotkey.is_none());
        assert_eq!(
            s.media
                .capture_status
                .as_ref()
                .unwrap()
                .settings
                .as_ref()
                .unwrap()
                .record_keys,
            "Ctrl+Alt+F9"
        );
    }
}

#[test]
fn escape_keeps_the_keys_a_capture_hotkey_row_already_had() {
    let mut rt = settled(ingame_ready(), SIZE);
    rt.on_key = Some(crate::on_key);
    let mut at = 1.0;
    press(&mut rt, "cap-hk-snipKeys", &mut at);
    assert_eq!(
        rt.state.media.captures_ui.listening_hotkey.as_deref(),
        Some("snipKeys")
    );
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    step(&mut rt, &mut at);
    assert_eq!(rt.state.media.captures_ui.listening_hotkey, None);
    assert!(rt.state.settings_open, "Escape must not close Settings");
    assert_eq!(
        rt.state
            .media
            .capture_status
            .as_ref()
            .and_then(|c| c.settings.as_ref())
            .map(|c| c.snip_keys.clone())
            .as_deref(),
        Some("Ctrl+Alt+F8")
    );
}

#[test]
fn about_and_privacy_every_control_acts() {
    check(Page {
        name: "About and privacy",
        build: about_crash_reports_on,
        acts: &[
            ("set-check-upd", |s| {
                format!("{:?}", s.answers.get("set-check-upd"))
            }),
            ("set-about-tour", |s| s.setup.beat.is_some().to_string()),
            ("set-about-report", |s| s.wp4.report_open.to_string()),
            ("set-about-copy-details", |s| {
                s.wp4.about_details_copied_until.is_some().to_string()
            }),
            ("set-privacy-usage", |s| {
                s.settings.send_usage_data.to_string()
            }),
            ("set-privacy-crash", |s| {
                s.settings.send_crash_reports.to_string()
            }),
            ("set-privacy-logs", |s| {
                s.settings.send_diagnostic_logs.to_string()
            }),
            ("set-privacy-view", |s| s.wp4.privacy_viewing.to_string()),
            ("set-privacy-delete", |s| {
                s.wp4.privacy_confirming.to_string()
            }),
        ],
        opens_a_web_page: &[
            "set-about-licences",
            "set-about-freetogame",
            "set-about-support",
            "set-about-privacy",
        ],
        guarded: &["set-clear-caches"],
        disabled: &[],
    });
}

fn confirms() -> Vec<(&'static str, Build, &'static str, &'static str, Snap, Snap)> {
    vec![
        (
            "import",
            general,
            "set-backup-import",
            "set-import",
            |s| s.wp4.backup_confirm_import.to_string(),
            |s| s.wp4.backup_outcome.is_some().to_string(),
        ),
        (
            "delete my data",
            about,
            "set-privacy-delete",
            "set-privacy",
            |s| s.wp4.privacy_confirming.to_string(),
            |s| format!("{:?}", s.wp4.privacy_message),
        ),
        (
            "remove an Epic account",
            library_with_stores,
            "epic-rem-e1",
            "epic-rem",
            |s| s.wp4.epic_confirm_remove.is_some().to_string(),
            |s| format!("{:?}", s.wp4.epic_remove_error),
        ),
    ]
}

#[test]
fn destructive_settings_ask_first_and_escape_keeps_settings_open() {
    for (name, build, trigger, dialog, asking, acted) in confirms() {
        let mut rt = settled(build(), SIZE);
        let mut at = 1.0;
        press(&mut rt, trigger, &mut at);
        assert_eq!(asking(&rt.state), "true", "{name}: no question");
        let card = rt
            .presented(dialog)
            .unwrap_or_else(|| panic!("{name}: no dialog"))
            .0;
        assert!(
            card[1] >= exo_kit::TOP_BAR_H,
            "{name}: {card:?} covers the bar"
        );

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        step(&mut rt, &mut at);
        assert_eq!(asking(&rt.state), "false", "{name}: Escape must cancel");
        assert!(rt.state.settings_open, "{name}: Escape closed Settings");

        press(&mut rt, trigger, &mut at);
        let (x, y) = rt
            .find(&format!("{dialog}-cancel"))
            .unwrap_or_else(|| panic!("{name}: no cancel"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        step(&mut rt, &mut at);
        assert_eq!(asking(&rt.state), "false", "{name}: Cancel");

        press(&mut rt, trigger, &mut at);
        let before = acted(&rt.state);
        let (x, y) = rt
            .find(&format!("{dialog}-confirm"))
            .unwrap_or_else(|| panic!("{name}: no confirm"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        step(&mut rt, &mut at);
        assert_eq!(asking(&rt.state), "false", "{name}: still asking");
        assert_ne!(before, acted(&rt.state), "{name}: confirming did nothing");
    }
}

#[test]
fn download_hours_and_capture_selects_open_a_menu_and_save_the_pick() {
    let _reset = crate::liquid_glass_proof::Frost;
    let _glass = exo_kit::glass::compositor();
    let mut rt = settled(library_without_stores(), SIZE);
    let mut at = 1.0;
    press(&mut rt, "set-download-hours-select", &mut at);
    crate::floating_glass::check_surface(&rt, "set-dl-hours-menu");
    let (x, y) = rt.find("set-dl-hours-opt-1-7").expect("1 to 7 option");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    step(&mut rt, &mut at);
    assert_eq!(rt.state.settings.download_hours_start, Some(1));
    assert!(!rt.state.wp4.download_hours_open);

    let mut rt = settled(ingame_ready(), SIZE);
    press(&mut rt, "cap-set-ch-days", &mut at);
    crate::floating_glass::check_surface(&rt, "cap-set-opt-days-menu");
    let (x, y) = rt.find("cap-set-opt-days-opt-30").expect("30 days");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    step(&mut rt, &mut at);
    let cfg = rt
        .state
        .media
        .capture_status
        .as_ref()
        .and_then(|c| c.settings.as_ref())
        .expect("capture settings");
    assert_eq!(cfg.keep_days, 30);
}

#[test]
#[cfg(windows)]
fn capture_microphone_picker_refreshes_hot_plug_and_saves_the_endpoint_or_windows_default() {
    let devices = serde_json::json!([
        { "id": "mic-a", "name": "Built-in microphone" },
        { "id": "mic-b", "name": "USB headset" }
    ]);
    let reply = |mic: &str, devices: &serde_json::Value| {
        serde_json::json!({
            "ok": true, "present": true,
            "settings": { "replayMode": "games", "microphone": mic, "microphones": devices }
        })
    };
    let mut state = ingame_ready();
    state.media.capture_status =
        Some(serde_json::from_value(reply("mic-a", &serde_json::json!([devices[0]]))).unwrap());
    let host =
        crate::host_recorder::RecordingHost::responding(move |method, params| match method {
            "capture.status" => Some(Ok(reply("", &devices))),
            "capture.settings" => Some(Ok(reply(params["microphone"].as_str().unwrap(), &devices))),
            _ => None,
        });
    host.attach(&mut state);
    let mut rt = settled(state, SIZE);
    let shown = words(&rt);
    assert!(shown.contains("Built-in microphone"));
    assert!(!shown.contains("USB headset"));
    assert_eq!(shown.matches("Microphone").count(), 1);
    let shows_selection = |rt: &Runtime<AppState>, label: &str| {
        let name = format!("{label}, Microphone");
        rt.elements().iter().any(|e| {
            e.key.as_deref() == Some("cap-set-ch-microphone") && e.label.as_deref() == Some(&name)
        })
    };
    let mut at = 1.0;
    let mut current = "Built-in microphone";
    for (id, label) in [
        ("mic-b", "USB headset"),
        ("mic-a", "Built-in microphone"),
        ("", "Windows default"),
        ("off", "Off"),
    ] {
        press(&mut rt, "cap-set-ch-microphone", &mut at);
        assert!(
            host.sent()
                .iter()
                .any(|(method, _)| method == "capture.status"),
            "opening the picker must refresh the active endpoints"
        );
        host.receive(&mut rt);
        step(&mut rt, &mut at);
        assert!(words(&rt).contains("Windows default"));
        assert!(words(&rt).contains("USB headset"));
        assert!(
            shows_selection(&rt, current),
            "refresh must preserve the selection"
        );
        let (x, y) = rt
            .find(&format!("cap-set-opt-microphone-opt-{id}"))
            .expect(label);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        step(&mut rt, &mut at);
        assert!(host.sent().iter().any(|(method, p)| {
            method == "capture.settings" && p["microphone"].as_str() == Some(id)
        }));
        host.receive(&mut rt);
        step(&mut rt, &mut at);
        assert!(shows_selection(&rt, label));
        current = label;
    }
}

#[test]
fn settings_search_lists_each_result_with_its_page_and_says_when_there_is_none() {
    let mut s = general();
    s.pc.settings_query = rune::TextEdit::new("automatic updates");
    let mut rt = settled(s, SIZE);
    let said = words(&rt);
    assert!(said.contains("Update games automatically"));
    assert!(said.contains("Library and downloads"));
    assert!(rt.presented("set-sec-head-Exo").is_none());
    let mut at = 1.0;
    press(&mut rt, "set-hit-downloads-auto-update", &mut at);
    assert_eq!(rt.state.pc.settings_section, SettingsSection::Library);

    let mut s = general();
    s.pc.settings_query = rune::TextEdit::new("zzzz");
    let rt = settled(s, SIZE);
    assert!(rt.presented("settings-search-empty").is_some());
    assert!(words(&rt).contains("No settings match “zzzz”"));
}

#[test]
fn settings_names_start_with_the_visible_label() {
    for build in [
        general as Build,
        library_with_stores,
        library_without_stores,
        ingame_ready,
        about,
    ] {
        let rt = settled(build(), (1280.0, 3000.0));
        let elements = rt.elements();
        for (i, e) in elements.iter().enumerate() {
            if !matches!(e.role, "button" | "combobox" | "radio" | "tab")
                || e.exiting
                || !inside(&elements, i, "settings-modal")
            {
                continue;
            }
            let Some(label) = e.label.as_deref() else {
                panic!("{:?} has no name", e.key);
            };
            let shown = elements
                .iter()
                .enumerate()
                .filter(|(j, t)| {
                    t.text.as_deref().is_some_and(|t| !t.is_empty()) && {
                        let mut at = *j;
                        loop {
                            if at == i {
                                break true;
                            }
                            match elements[at].parent {
                                Some(parent) => at = parent,
                                None => break false,
                            }
                        }
                    }
                })
                .find_map(|(_, t)| t.text.clone());
            if let Some(shown) = shown {
                let shown = shown.trim_end_matches('…').to_lowercase();
                assert!(
                    label.to_lowercase().starts_with(&shown),
                    "{:?}: name {label:?} does not start with the visible {shown:?}",
                    e.key
                );
            }
        }
    }
}

proptest::proptest! {
    #[test]
    fn prop_shell10_hotkey_combo_rejects_bare_modifiers_and_emits_canonical_ascii_commit_9da0a252(
        kind in 0u8..7u8,
        val in 0u8..40u8,
        ctrl in proptest::bool::ANY,
        alt in proptest::bool::ANY,
        shift in proptest::bool::ANY,
        cmd in proptest::bool::ANY,
    ) {
        let mods = Mods {
            ctrl,
            alt,
            shift,
            cmd,
            ..Mods::default()
        };
        let key = match kind {
            0 => Key::Modifier {
                modifier: match val % 4 {
                    0 => rune::Modifier::ControlLeft,
                    1 => rune::Modifier::ShiftLeft,
                    2 => rune::Modifier::AltLeft,
                    _ => rune::Modifier::SuperLeft,
                },
                pressed: true,
            },
            1 => Key::Escape,
            2 => Key::Function(val),
            3 => Key::Text(((b'a' + (val % 26)) as char).to_string()),
            4 => Key::Command((b'a' + (val % 26)) as char),
            5 => Key::Text(((b'0' + (val % 10)) as char).to_string()),
            _ => match val % 9 {
                0 => Key::Delete,
                1 => Key::Insert,
                2 => Key::Home,
                3 => Key::End,
                4 => Key::PageUp,
                5 => Key::PageDown,
                6 => Key::Pause,
                7 => Key::ScrollLock,
                _ => Key::Enter,
            },
        };
        let combo = crate::captures::hotkey_combo(&KeyEvent { key: key.clone(), mods });
        match key {
            Key::Modifier { .. } | Key::Escape | Key::Enter => {
                proptest::prop_assert!(combo.is_none(), "SHELL-10 invalid key {key:?} emitted {combo:?}");
            }
            Key::Function(n) if !(1..=24).contains(&n) => {
                proptest::prop_assert!(combo.is_none(), "SHELL-10 out-of-range F{n} emitted {combo:?}");
            }
            _ => {
                let s = combo.expect("SHELL-10 valid capture key must emit canonical combo");
                proptest::prop_assert!(!s.is_empty() && s.is_ascii(), "SHELL-10 non-ASCII combo {s:?}");
                let parts: Vec<&str> = s.split('+').collect();
                let mut prev_rank = 0u8;
                for &part in &parts[..parts.len().saturating_sub(1)] {
                    let rank = match part {
                        "Ctrl" => 1,
                        "Alt" => 2,
                        "Shift" => 3,
                        _ => 99,
                    };
                    proptest::prop_assert!(
                        rank > prev_rank && rank <= 3,
                        "SHELL-10 bad modifier ordering in {s:?}"
                    );
                    prev_rank = rank;
                }
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn capture_edits_survive_in_flight_snapshots_and_roll_back_to_the_last_confirmed_value() {
    let host = crate::host_recorder::RecordingHost::responding(|method, params| {
        if method != "capture.settings" {
            return None;
        }
        if params["keepDays"] == 7 {
            Some(Ok(
                serde_json::json!({"ok":true,"settings":{"keepDays":7,"keepGb":50}}),
            ))
        } else {
            Some(Err("disk full".into()))
        }
    });
    let mut rt = settled(ingame_ready(), SIZE);
    host.attach(&mut rt.state);
    let days = |s: &AppState| {
        s.media
            .capture_status
            .as_ref()
            .unwrap()
            .settings
            .as_ref()
            .unwrap()
            .keep_days
    };
    rt.state
        .capture_save_settings_patch("days", serde_json::json!({"keepDays":7}));
    rt.state
        .capture_save_settings_patch("days", serde_json::json!({"keepDays":14}));
    assert_eq!(days(&rt.state), 14);
    assert_eq!(host.sent().len(), 1);
    host.receive(&mut rt);
    assert_eq!(days(&rt.state), 14);
    host.receive(&mut rt);
    assert_eq!(days(&rt.state), 7);
    assert!(rt.state.media.captures_ui.settings_row_error.is_some());

    rt.state
        .capture_save_settings_patch("days", serde_json::json!({"keepDays":30}));
    rt.state.host_disconnected("offline".into());
    rt.state.capture_pick_folder();
    rt.state
        .capture_save_settings_patch("days", serde_json::json!({"keepDays":90}));
    assert_eq!(days(&rt.state), 7);
    assert!(!rt.state.media.captures_ui.picking_folder);
    assert!(!rt.state.media.captures_ui.saving_settings());
}

#[cfg(windows)]
#[test]
fn independent_setting_replies_never_revert_a_pending_or_confirmed_field() {
    for reversed in [false, true] {
        let mut s = AppState::default();
        s.settings.keep_awake_downloads = false;
        let host = crate::host_recorder::RecordingHost::responding(|method, patch| match method {
            "settings.set" => Some(Ok(patch.clone())),
            "settings.get" => Some(Ok(serde_json::json!({"hiddenGames":["other"]}))),
            _ => None,
        });
        host.attach(&mut s);
        s.set_bool_setting("keepAwakeDownloads", true);
        let first = host.take_replies();
        s.set_text_size("large");
        let second = host.take_replies();
        s.wp4_reload_settings();
        host.take_replies()(&mut s);
        assert!(s.settings.keep_awake_downloads);
        assert_eq!(s.settings.text_size.as_deref(), Some("large"));
        if reversed {
            second(&mut s);
            first(&mut s);
        } else {
            first(&mut s);
            second(&mut s);
        }
        assert!(s.settings.keep_awake_downloads);
        assert_eq!(s.settings.text_size.as_deref(), Some("large"));
        assert_eq!(s.settings.hidden_games, ["other"]);
    }
}

#[cfg(windows)]
#[test]
fn repeated_edits_of_one_setting_keep_the_last_confirmed_value_after_failures() {
    let mut s = AppState::default();
    s.settings.keep_awake_downloads = false;
    s.settings.text_size = Some("normal".into());
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "settings.set").then(|| Err("disk full".into()))
    });
    host.attach(&mut s);
    s.set_text_size("large");
    let first = host.take_replies();
    s.set_text_size("small");
    assert_eq!(host.sent().len(), 1);
    first(&mut s);
    assert_eq!(s.settings.text_size.as_deref(), Some("small"));
    host.take_replies()(&mut s);
    assert_eq!(s.settings.text_size.as_deref(), Some("normal"));
    s.set_bool_setting("keepAwakeDownloads", true);
    let retired = host.take_replies();
    s.host_disconnected("disconnect".into());
    assert!(!s.settings.keep_awake_downloads);
    s.rpc_generation += 1;
    host.attach(&mut s);
    retired(&mut s);
    assert!(!s.settings.keep_awake_downloads);
}

#[cfg(windows)]
#[test]
fn cancelled_or_rejected_volume_changes_restore_the_previous_setting() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "settings.set").then(|| Err("disk full".into()))
    });
    let mut rt = settled(ingame_ready(), SIZE);
    host.attach(&mut rt.state);
    rt.state.settings.achievement_volume = Some(55);
    rt.state.wp4_set_achievement_volume(80, false);
    rt.state.cancel_achievement_volume_drag();
    assert_eq!(rt.state.settings.achievement_volume, Some(55));
    assert!(host.sent().is_empty());
    rt.state.wp4_set_achievement_volume(30, false);
    rt.state.wp4_set_achievement_volume(25, true);
    assert_eq!(host.sent()[0].1["achievementVolume"], 25);
    host.receive(&mut rt);
    assert_eq!(rt.state.settings.achievement_volume, Some(55));
    assert!(rt.state.wp4.achievement_volume_error.is_some());
    rt.state.wp4_set_achievement_volume(40, true);
    rt.state.rpc_generation += 1;
    rt.state.settings.achievement_volume = Some(65);
    host.receive(&mut rt);
    assert_eq!(rt.state.settings.achievement_volume, Some(65));
}

#[cfg(windows)]
#[test]
fn rapid_library_sort_changes_keep_only_the_latest_choice_and_recover_on_failure() {
    use crate::state::LibrarySort;
    let host = crate::host_recorder::RecordingHost::responding(|method, p| {
        if method != "settings.set" {
            return None;
        }
        if p["sortMode"] == "size" {
            return Some(Err("disk full".into()));
        }
        Some(Ok(
            serde_json::json!({"sortMode":p["sortMode"], "achievementVolume": 40}),
        ))
    });
    let mut rt = settled(library_without_stores(), SIZE);
    host.attach(&mut rt.state);
    rt.state.set_library_sort(LibrarySort::Playtime);
    rt.state.set_library_sort(LibrarySort::Store);
    rt.state.set_library_sort(LibrarySort::Size);
    rt.state.settings.achievement_volume = Some(75);
    let first = host.sent();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].1["sortMode"], "played");
    host.receive(&mut rt);
    assert_eq!(rt.state.sort, LibrarySort::Size);
    assert_eq!(rt.state.settings.achievement_volume, Some(75));
    assert_eq!(host.sent()[0].1["sortMode"], "size");
    host.receive(&mut rt);
    assert_eq!(rt.state.sort, LibrarySort::Playtime);
    assert_eq!(rt.state.settings.sort_mode.as_deref(), Some("played"));
    assert!(!rt.state.lib.saving_sort);
}

#[cfg(windows)]
#[test]
fn overlay_monitor_switches_report_windows_consent_retry_and_confirmed_values_in_place() {
    let _reset = crate::liquid_glass_proof::Frost;
    let _glass = exo_kit::glass::compositor();
    use serde_json::json;
    let mut attempts = 0;
    let mut reply =
        json!({"on":false,"state":"off","position":"right","items":[],"hideOverBuiltIn":false});
    let host = crate::host_recorder::RecordingHost::responding(move |method, patch| {
        if method != "fps.counter" {
            return None;
        }
        for (key, value) in patch.as_object().unwrap() {
            reply
                .as_object_mut()
                .unwrap()
                .insert(key.clone(), value.clone());
        }
        if patch["on"] == true {
            attempts += 1;
            if attempts == 1 {
                reply["state"] = json!("refused");
                reply["on"] = json!(true);
                reply["message"] = json!("Windows refused permission to count frames.");
            } else {
                reply["state"] = json!("on");
                reply["message"] = json!(null);
            }
        } else if patch["on"] == false {
            reply["state"] = json!("off");
            reply["on"] = json!(false);
        }
        Some(Ok(reply.clone()))
    });
    let mut rt = settled(ingame_ready(), SIZE);
    host.attach(&mut rt.state);
    let mut at = 1.0;
    rt.update(|s, _| s.load_monitor());
    host.receive(&mut rt);
    step(&mut rt, &mut at);
    assert!(
        host.sent()
            .iter()
            .any(|(m, p)| m == "fps.counter" && *p == json!({}))
    );
    assert!(words(&rt).contains("Overlay monitor"));
    assert!(
        !words(&rt).contains("Top right") && rt.presented("set-fps-low").is_none(),
        "where and what the monitor shows wait until it is on"
    );
    assert_eq!(rt.state.wp4.monitor.status.state, "off");
    press(&mut rt, "set-fps", &mut at);
    assert!(words(&rt).contains("Waiting for Windows"));
    assert!(
        host.sent()
            .iter()
            .any(|(m, p)| m == "fps.counter" && p["on"] == true)
    );
    host.receive(&mut rt);
    step(&mut rt, &mut at);
    assert!(words(&rt).contains("Windows refused permission to count frames."));
    assert!(words(&rt).contains("Try again"));
    assert!(rt.presented("set-fps").is_some());
    assert!(rt.presented("set-fps-retry").is_some());
    press(&mut rt, "set-fps-retry", &mut at);
    host.receive(&mut rt);
    step(&mut rt, &mut at);
    assert!(rt.state.wp4.monitor.status.on);
    assert!(!words(&rt).contains("Windows refused"));
    assert!(words(&rt).contains("exclusive full screen"));
    assert!(words(&rt).contains("Top right") && words(&rt).contains("Also show"));
    press(&mut rt, "set-fps-position", &mut at);
    crate::floating_glass::check_surface(&rt, "fps-position-menu");
    let (x, y) = rt.find("fps-position-opt-middle").expect("Top middle");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    step(&mut rt, &mut at);
    assert_eq!(rt.state.wp4.monitor.status.position, "middle");
    host.receive(&mut rt);
    step(&mut rt, &mut at);
    assert!(
        host.sent()
            .iter()
            .any(|(m, p)| m == "fps.counter" && p["position"] == "middle")
    );
    assert!(words(&rt).contains("Top middle"));
    for item in [
        "low",
        "frametime",
        "pace",
        "upscaler",
        "framegen",
        "gpu",
        "gputemp",
        "cpu",
        "vram",
        "ram",
        "battery",
        "clock",
    ] {
        press(&mut rt, &format!("set-fps-{item}"), &mut at);
        host.receive(&mut rt);
        step(&mut rt, &mut at);
        assert!(host.sent().iter().any(|(m, p)| {
            m == "fps.counter"
                && p["items"]
                    .as_array()
                    .is_some_and(|a| a.last() == Some(&json!(item)))
        }));
    }
    press(&mut rt, "set-fps-hide", &mut at);
    host.receive(&mut rt);
    assert!(
        host.sent()
            .iter()
            .any(|(m, p)| m == "fps.counter" && p["hideOverBuiltIn"] == true)
    );
    press(&mut rt, "set-fps", &mut at);
    host.receive(&mut rt);
    step(&mut rt, &mut at);
    assert_eq!(rt.state.wp4.monitor.status.state, "off");
    assert!(
        host.sent()
            .iter()
            .any(|(m, p)| m == "fps.counter" && p["on"] == false)
    );
}

#[test]
fn overlay_monitor_palette_opens_its_switch_and_reports_late_trace_denial() {
    let mut rt = settled(ingame_ready(), SIZE);
    rt.update(|s, tx| {
        s.hide_settings();
        s.pc.settings_section = SettingsSection::General;
        s.palette_query.text = "overlay monitor".into();
        let item = s
            .palette_results()
            .into_iter()
            .find(|i| i.title == "Overlay monitor")
            .unwrap();
        s.execute_palette_target(item.target, tx);
    });
    let mut at = 1.0;
    step(&mut rt, &mut at);
    assert!(rt.presented("set-fps").is_some());
    assert!(words(&rt).contains("Show FPS"));
    rt.update(|s, _| {
        assert!(s.apply_host_event(exo_rpc::HostEvent::Raw {
            event: "fps.state".into(),
            data: serde_json::json!({"on":false,"state":"refused","message":"Windows refused permission to count frames.","position":"left","items":["low"],"hideOverBuiltIn":false}),
        }));
    });
    step(&mut rt, &mut at);
    assert!(words(&rt).contains("Windows refused permission to count frames."));
    assert_eq!(rt.state.wp4.monitor.status.position, "left");
    assert_eq!(rt.state.wp4.monitor.status.items, vec!["low".to_string()]);
    assert!(!rt.state.wp4.monitor.status.hide_over_built_in);
}

#[cfg(windows)]
#[test]
fn overlay_monitor_permission_sentence_only_when_the_prompt_is_needed() {
    use serde_json::json;
    const SENTENCE: &str = "Windows may ask you to approve this. This account then keeps permission to count frames on this PC. Nothing is recorded.";
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "fps.counter").then(|| {
            Ok(json!({
                "on": false, "state": "off", "position": "right", "items": [], "hideOverBuiltIn": false, "needsPermission": true
            }))
        })
    });
    let mut rt = settled(ingame_ready(), SIZE);
    host.attach(&mut rt.state);
    let mut at = 1.0;
    rt.update(|s, _| s.load_monitor());
    host.receive(&mut rt);
    step(&mut rt, &mut at);
    assert!(words(&rt).contains(SENTENCE));
    press(&mut rt, "set-fps", &mut at);
    assert!(words(&rt).contains("Waiting for Windows"));
    assert!(words(&rt).contains(SENTENCE));
    let host2 = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "fps.counter").then(|| {
            Ok(json!({
                "on": false, "state": "off", "position": "right", "items": [], "hideOverBuiltIn": false, "needsPermission": false
            }))
        })
    });
    let mut rt2 = settled(ingame_ready(), SIZE);
    host2.attach(&mut rt2.state);
    rt2.update(|s, _| s.load_monitor());
    host2.receive(&mut rt2);
    step(&mut rt2, &mut at);
    assert!(
        words(&rt2).contains("exclusive full screen hides it; it comes back when you leave it.")
    );
    assert!(!words(&rt2).contains(SENTENCE));
}

#[cfg(windows)]
#[test]
fn overlay_monitor_defaults_hide_switch_off_and_sends_its_change() {
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|method, patch| {
        (method == "fps.counter").then(|| {
            Ok(json!({
                "on": true,
                "state": "on",
                "position": "right",
                "items": [],
                "hideOverBuiltIn": patch["hideOverBuiltIn"].as_bool().unwrap_or(false),
                "needsPermission": false
            }))
        })
    });
    let mut rt = settled(ingame_ready_monitor_on(), SIZE);
    assert!(!rt.state.wp4.monitor.status.hide_over_built_in);
    host.attach(&mut rt.state);
    let mut at = 1.0;
    rt.update(|s, _| s.load_monitor());
    host.receive(&mut rt);
    step(&mut rt, &mut at);
    assert!(!rt.state.wp4.monitor.status.hide_over_built_in);
    press(&mut rt, "set-fps-hide", &mut at);
    host.receive(&mut rt);
    step(&mut rt, &mut at);
    assert!(
        host.sent()
            .iter()
            .any(|(method, p)| { method == "fps.counter" && p["hideOverBuiltIn"] == true })
    );
    assert!(rt.state.wp4.monitor.status.hide_over_built_in);
}

#[cfg(windows)]
#[test]
fn overlay_monitor_refused_switch_turns_it_off_and_sign_out_has_no_retry() {
    use serde_json::json;
    for sign_out in [false, true] {
        let mut on = false;
        let host = crate::host_recorder::RecordingHost::responding(move |method, patch| {
            if method != "fps.counter" {
                return None;
            }
            if patch["on"] == true {
                on = true;
            } else if patch["on"] == false {
                on = false;
            }
            let mut reply = json!({
                "on": on,
                "state": if on { "on" } else { "off" },
                "position": "right",
                "items": [],
                "hideOverBuiltIn": false,
                "needsPermission": true
            });
            if patch["on"] == true {
                reply["state"] = json!("refused");
                reply["message"] = json!(if sign_out {
                    "Sign out of Windows and back in to turn this on."
                } else {
                    "Windows refused permission to count frames."
                });
            }
            Some(Ok(reply))
        });
        let mut rt = settled(ingame_ready(), SIZE);
        host.attach(&mut rt.state);
        let mut at = 1.0;
        rt.update(|s, _| s.load_monitor());
        host.receive(&mut rt);
        step(&mut rt, &mut at);
        press(&mut rt, "set-fps", &mut at);
        host.receive(&mut rt);
        step(&mut rt, &mut at);
        assert!(rt.presented("set-fps").is_some());
        assert!(words(&rt).contains(if sign_out {
            "Sign out of Windows and back in to turn this on."
        } else {
            "Windows refused permission to count frames."
        }));
        assert_eq!(rt.presented("set-fps-retry").is_some(), !sign_out);
        press(&mut rt, "set-fps", &mut at);
        host.receive(&mut rt);
        step(&mut rt, &mut at);
        assert_eq!(rt.state.wp4.monitor.status.state, "off");
        assert!(
            host.sent()
                .iter()
                .any(|(m, p)| m == "fps.counter" && p["on"] == false)
        );
    }
}
