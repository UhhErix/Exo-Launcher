use crate::media_state::MusicService;
use crate::pc_state::SettingsSection;
use crate::settings_shell::tests::{app_settings, settled};
use crate::settings_state::{AccountSignedOutMode, BackupOp, BackupOutcome, StoreNote};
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

const HOURS: Snap = |s| s.wp4.riot_hours_note.is_some().to_string();

const NOTIFY: Snap = |s| {
    format!(
        "{:?}",
        s.wp4.web_prefs.as_ref().map(|w| w.notifications.clone())
    )
};

pub(crate) fn connected(section: SettingsSection) -> AppState {
    let mut s = app_settings(section);
    s.status = HostStatus::Connected;
    s.settings.app_version = Some("4.2.0".into());
    s.settings.onboarding_complete = Some(true);
    s.wp4.account_later_this_run = true;
    s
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
    s.settings.riot_id = None;
    s.wp4.shaders_present = true;
    s.wp4.store_check_copy = Some("Could not check the stores. Try again.".into());
    s.wp4.folder_error = Some(STALE.into());
    s
}

pub(crate) fn library_with_stores() -> AppState {
    let mut s = connected(SettingsSection::Library);
    s.settings.riot_id = Some("Moonpetal#EUW".into());
    s.wp4.riot_editing = false;
    s.wp4.epic_remove_error = Some(("e1".into(), STALE.into()));
    s.wp4.store_check_copy = Some("Could not check the stores. Try again.".into());
    s.wp4.folder_error = Some(STALE.into());
    s.wp4.stores = host_json!([
        {"store": "steam", "displayName": "Steam", "clientPresent": true, "agentPresent": true, "signedIn": true},
        {"store": "epic", "displayName": "Epic Games", "clientPresent": true, "backendPresent": true, "signedIn": false},
        {"store": "riot", "displayName": "Riot Games", "clientPresent": true, "signedIn": true}
    ]);
    s.wp4.steam_offline_error = Some(STALE.into());
    s.wp4.riot_hours_note = Some(StoreNote {
        text: STALE.into(),
        error: true,
    });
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
    s.settings.fps_counter = true;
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

pub(crate) fn signed_out() -> AppState {
    let mut s = connected(SettingsSection::Account);
    s.wp4.account_overview = Some(host_json!({"signedIn": false, "accountAsked": true}));
    s.wp4.account_passkeys = Some(host_json!({"supported": true, "passkeys": []}));
    s.wp4.account_form_error = Some(STALE.into());
    s
}

fn signed_out_filled() -> AppState {
    let mut s = signed_out();
    s.wp4.account_email = rune::TextEdit::new("juniper@example.com");
    s.wp4.account_password = rune::TextEdit::new("correct horse battery");
    s
}

fn signed_out_busy() -> AppState {
    let mut s = signed_out_filled();
    s.wp4.account_form_busy = true;
    s
}

pub(crate) fn sync_error() -> AppState {
    let mut s = connected(SettingsSection::Account);
    s.wp4.account_overview = Some(host_json!({
        "signedIn": true, "email": "juniper@example.com", "accountAsked": true,
        "sync": {"signedOut": true}
    }));
    s.wp4.account_sync_error = Some("Exo couldn’t sync. Try again.".into());
    s.wp4.account_export_note = Some("The file wasn’t saved. Try again.".into());
    s.wp4.account_passkey_note = Some(STALE.into());
    s.wp4.account_passkeys = Some(host_json!({
        "supported": true,
        "passkeys": [{"id": "pk1", "label": "Windows Hello"}]
    }));
    s.wp4.account_sessions_open = true;
    s.wp4.account_sessions = Some(host_json!([
        {"device": "d1", "name": "Desk PC", "thisPc": true},
        {"device": "d2", "name": "Travel laptop"}
    ]));
    s
}

pub(crate) fn about() -> AppState {
    let mut s = connected(SettingsSection::About);
    s.status = HostStatus::Standalone;
    s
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
            matches!(e.role, "button" | "switch" | "combobox" | "radio")
                && !e.exiting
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
        "{:?} {:?} {} {:?} {} {:?}",
        s.wp4.backup_busy,
        s.open_dropdown,
        s.wp4.backup_confirm_import,
        s.media.captures_ui.settings_open_choice,
        s.wp4.account_form_busy,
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
            ("set-shaders-auto", |s| s.wp4.shaders_auto.to_string()),
            ("set-install-root-reset", |s| {
                format!("{:?}", s.settings.default_install_root)
            }),
            ("set-install-root-change", |s| {
                format!("{:?}", s.wp4.folder_error)
            }),
            ("set-download-hours-select", |s| {
                s.wp4.download_hours_open.to_string()
            }),
            ("set-auto-upd", |s| s.settings.auto_update_games.to_string()),
            ("set-upscalers-anticheat", |s| {
                s.settings.upscaler_anti_cheat_everywhere.to_string()
            }),
        ],
        opens_a_web_page: &["set-get-store-"],
        guarded: &[],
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
            ("set-riot-replace", |s| s.wp4.riot_editing.to_string()),
            ("set-riot-remove", |s| s.wp4.riot_editing.to_string()),
            ("set-riot-sync-hours", HOURS),
            ("set-riot-import-export", HOURS),
            ("set-riot-edit-hours", |s| {
                s.wp4.riot_hours_editing.to_string()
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
            ("set-auto-upd", |s| s.settings.auto_update_games.to_string()),
            ("set-upscalers-anticheat", |s| {
                s.settings.upscaler_anti_cheat_everywhere.to_string()
            }),
        ],
        opens_a_web_page: &["set-get-store-"],
        guarded: &[],
        disabled: &[],
    });
}

#[test]
fn in_game_controls_act_and_capture_says_why_while_it_is_being_read() {
    const OPEN: Snap = |s| format!("{:?}", s.open_dropdown);
    const ITEMS: Snap = |s| format!("{:?}", s.settings.fps_counter_items);
    const COMMON: &[(&str, Snap)] = &[
        ("set-ach-banners", |s| {
            s.settings.achievement_banners.to_string()
        }),
        ("set-ach-preview", |s| {
            s.wp4.achievement_preview_index.to_string()
        }),
        ("set-obs-copy", |s| {
            s.wp4.obs_copied_until.is_some().to_string()
        }),
        ("set-fps-counter", |s| {
            format!(
                "{} {:?}",
                s.settings.fps_counter,
                s.pc.fps_counter_state.is_some()
            )
        }),
        ("set-fps-position", OPEN),
        ("set-fps-low", ITEMS),
        ("set-fps-frametime", ITEMS),
        ("set-fps-gpu", ITEMS),
        ("set-fps-gputemp", ITEMS),
        ("set-fps-cpu", ITEMS),
        ("set-fps-vram", ITEMS),
        ("set-fps-ram", ITEMS),
        ("set-fps-battery", ITEMS),
        ("set-fps-clock", ITEMS),
    ];
    const WAIT: &str = "Reading capture settings…";
    let mut acts: Vec<(&'static str, Snap)> = COMMON.to_vec();
    check(Page {
        name: "In game while capture is read",
        build: ingame_reading,
        acts: Box::leak(acts.clone().into_boxed_slice()),
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[
            ("cap-set-opt-mode-games", WAIT),
            ("cap-set-opt-mode-always", WAIT),
            ("cap-set-opt-mode-off", WAIT),
            ("cap-set-ch-length", WAIT),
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
        build: ingame_ready,
        acts: Box::leak(acts.into_boxed_slice()),
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[],
    });
}

#[test]
fn signed_out_account_acts_and_names_what_is_missing() {
    const MODE: Snap = |s| format!("{:?}", s.wp4.account_signed_out_mode);
    const CLEARED: Snap = |s| format!("{:?}", s.wp4.account_form_error);
    const SHOWN: Snap = |s| s.wp4.account_show_pass.to_string();
    check(Page {
        name: "Account signed out",
        build: signed_out,
        acts: &[
            ("set-acct-toggle-mode", MODE),
            ("set-acct-forgot", MODE),
            ("set-acct-passkey-signin", CLEARED),
            ("set-acct-pass-reveal", SHOWN),
        ],
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[("set-acct-submit", "Enter your email and password")],
    });
    check(Page {
        name: "Account signed out, filled in",
        build: signed_out_filled,
        acts: &[
            ("set-acct-toggle-mode", MODE),
            ("set-acct-forgot", MODE),
            ("set-acct-passkey-signin", CLEARED),
            ("set-acct-submit", CLEARED),
            ("set-acct-pass-reveal", SHOWN),
        ],
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[],
    });
    check(Page {
        name: "Account signing in",
        build: signed_out_busy,
        acts: &[("set-acct-toggle-mode", MODE), ("set-acct-forgot", MODE)],
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[
            ("set-acct-pass-reveal", "Contacting Exo’s account service…"),
            (
                "set-acct-passkey-signin",
                "Contacting Exo’s account service…",
            ),
            ("set-acct-submit", "Contacting Exo’s account service…"),
        ],
    });
    let mut rt = settled(signed_out(), SIZE);
    let mut at = 1.0;
    press(&mut rt, "set-acct-forgot", &mut at);
    assert_eq!(
        rt.state.wp4.account_signed_out_mode,
        AccountSignedOutMode::Reset
    );
    assert!(words(&rt).contains("Enter your email, recovery code and new password"));
}

#[test]
fn account_with_a_sync_error_every_control_acts() {
    check(Page {
        name: "Account sync error",
        build: sync_error,
        acts: &[
            ("set-acct-signout", |s| {
                s.wp4.account_sign_out_confirm.to_string()
            }),
            ("set-acct-sync-now", |s| {
                format!("{:?}", s.wp4.account_sync_error)
            }),
            ("set-acct-pass-toggle", |s| {
                format!("{:?}", s.wp4.account_security_form)
            }),
            ("set-acct-passkey-add", |s| {
                format!("{:?}", s.wp4.account_passkey_note)
            }),
            ("set-acct-passkey-remove-pk1", |s| {
                format!("{:?}", s.wp4.passkey_confirm_remove)
            }),
            ("set-acct-rec-toggle", |s| {
                format!("{:?}", s.wp4.account_security_form)
            }),
            ("set-acct-sessions-toggle", |s| {
                s.wp4.account_sessions_open.to_string()
            }),
            ("set-acct-rev-d2", |s| {
                format!("{:?}", s.wp4.account_session_confirm_remove)
            }),
            ("set-acct-export", |s| {
                format!("{:?}", s.wp4.account_export_note)
            }),
            ("set-acct-delete-toggle", |s| {
                s.wp4.account_delete_open.to_string()
            }),
        ],
        opens_a_web_page: &[],
        guarded: &[],
        disabled: &[],
    });
    let rt = settled(sync_error(), SIZE);
    let said = words(&rt);
    assert!(said.contains("Your session ended. Sign in again to keep syncing."));
    assert!(said.contains("Exo couldn’t sync. Try again."));
}

#[test]
fn about_and_privacy_every_control_acts() {
    check(Page {
        name: "About and privacy",
        build: about,
        acts: &[
            ("set-check-upd", |s| format!("{:?}", s.notice)),
            ("set-about-changelog", |s| format!("{:?}", s.whats_new.mode)),
            ("set-about-tour", |s| s.setup.beat.is_some().to_string()),
            ("set-about-report", |s| s.wp4.report_open.to_string()),
            ("set-about-copy-details", |s| {
                s.wp4.about_details_copied_until.is_some().to_string()
            }),
            ("set-privacy-view", |s| s.wp4.privacy_viewing.to_string()),
            ("set-privacy-delete", |s| {
                s.wp4.privacy_confirming.to_string()
            }),
        ],
        opens_a_web_page: &[
            "set-about-licences",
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
        (
            "sign out",
            sync_error,
            "set-acct-signout",
            "set-signout",
            |s| s.wp4.account_sign_out_confirm.to_string(),
            |s| s.wp4.account_sign_out_confirm.to_string(),
        ),
        (
            "sign out another PC",
            sync_error,
            "set-acct-rev-d2",
            "set-acct-rev",
            |s| s.wp4.account_session_confirm_remove.is_some().to_string(),
            |s| s.wp4.account_session_confirm_remove.is_some().to_string(),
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
        if name != "sign out" && name != "sign out another PC" {
            assert_ne!(before, acted(&rt.state), "{name}: confirming did nothing");
        }
    }
}

#[test]
fn download_hours_and_capture_selects_open_a_menu_and_save_the_pick() {
    let mut rt = settled(library_without_stores(), SIZE);
    let mut at = 1.0;
    press(&mut rt, "set-download-hours-select", &mut at);
    assert!(rt.presented("set-dl-hours-menu").is_some());
    let (x, y) = rt.find("set-dl-hours-opt-1-7").expect("1 to 7 option");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    step(&mut rt, &mut at);
    assert_eq!(rt.state.settings.download_hours_start, Some(1));
    assert!(!rt.state.wp4.download_hours_open);

    let mut rt = settled(ingame_ready(), SIZE);
    press(&mut rt, "cap-set-ch-days", &mut at);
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
fn settings_search_lists_each_result_with_its_page_and_says_when_there_is_none() {
    let mut s = general();
    s.pc.settings_query = rune::TextEdit::new("upscalers");
    let mut rt = settled(s, SIZE);
    let said = words(&rt);
    assert!(said.contains("Update DLSS, FSR and XeSS in anti-cheat games"));
    assert!(said.contains("Library and downloads"));
    assert!(rt.presented("set-sec-head-Exo").is_none());
    let mut at = 1.0;
    press(&mut rt, "set-hit-downloads-upscalers", &mut at);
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
        signed_out,
        sync_error,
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
