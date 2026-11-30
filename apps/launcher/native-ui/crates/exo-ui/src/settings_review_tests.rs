use crate::downloads::DownloadsList;
use crate::pc_state::SettingsSection;
use crate::settings_host_tests::{
    SIZE, about, general, ingame_ready, library_with_stores, library_without_stores, press,
    signed_out, step, sync_error, words,
};
use crate::settings_shell::tests::settled;
use crate::settings_state::{SETTINGS_INDEX, StoreNote};
use crate::state::{AppState, ContextMenuTarget};
use crate::whats_new::WhatsNewMode;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::json;

type Build = fn() -> AppState;

fn opened(s: AppState) -> (Runtime<AppState>, f64) {
    let mut rt = settled(s, SIZE);
    let mut at = 1.0;
    step(&mut rt, &mut at);
    (rt, at)
}

fn key(rt: &mut Runtime<AppState>, key: Key, at: &mut f64) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    step(rt, at);
}

fn focused(rt: &Runtime<AppState>) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.focused)
}

fn named(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key}"))
}

#[test]
fn search_results_are_a_list_arrows_walk_and_enter_lands_on_the_control() {
    let mut s = general();
    s.pc.settings_query = TextEdit::new("update");
    let (mut rt, mut at) = opened(s);
    assert_eq!(named(&rt, "settings-search-hits").role, "listbox");
    let first = named(&rt, "set-hit-downloads-auto-update-surface");
    assert_eq!(first.role, "option");
    assert_eq!(
        first.label.as_deref(),
        Some("Update games automatically, Library and downloads")
    );
    rt.update(|_, tx| tx.focus("settings-search", true));
    step(&mut rt, &mut at);
    key(&mut rt, Key::Down, &mut at);
    assert_eq!(
        focused(&rt).and_then(|e| e.key).as_deref(),
        Some("set-hit-downloads-auto-update-surface")
    );
    key(&mut rt, Key::Down, &mut at);
    assert_eq!(
        focused(&rt).and_then(|e| e.key).as_deref(),
        Some("set-hit-downloads-upscalers-surface")
    );
    key(&mut rt, Key::Enter, &mut at);
    for _ in 0..3 {
        step(&mut rt, &mut at);
    }
    assert_eq!(rt.state.pc.settings_section, SettingsSection::Library);
    assert_eq!(
        focused(&rt).and_then(|e| e.key).as_deref(),
        Some("set-upscalers-anticheat")
    );
}

#[test]
fn the_privacy_policy_result_lights_its_row_and_takes_focus() {
    let mut s = general();
    s.pc.settings_query = TextEdit::new("privacy policy");
    let (mut rt, mut at) = opened(s);
    press(&mut rt, "set-hit-about-privacy-policy", &mut at);
    for _ in 0..3 {
        step(&mut rt, &mut at);
    }
    assert_eq!(
        rt.state.wp4.highlight_row.map(|(id, _)| id),
        Some("about-privacy-policy")
    );
    assert_eq!(
        focused(&rt).and_then(|e| e.key).as_deref(),
        Some("set-about-privacy")
    );
}

#[test]
fn search_lists_exactly_the_rows_its_pages_show() {
    fn no_riot() -> AppState {
        let mut s = library_without_stores();
        s.wp4.shaders_present = false;
        s
    }
    fn quiet_ingame() -> AppState {
        let mut s = ingame_ready();
        s.settings.fps_counter = false;
        if let Some(c) = s
            .media
            .capture_status
            .as_mut()
            .and_then(|c| c.settings.as_mut())
        {
            c.replay_mode = "off".into();
        }
        s
    }
    fn no_capture() -> AppState {
        let mut s = ingame_ready();
        s.media.capture_status =
            Some(serde_json::from_value(json!({"ok": true, "present": false})).expect("status"));
        s
    }
    fn apple_music() -> AppState {
        let mut s = general();
        s.media.music_service = crate::media_state::MusicService::Apple;
        s
    }
    let states: [Build; 10] = [
        general,
        apple_music,
        library_without_stores,
        no_riot,
        library_with_stores,
        ingame_ready,
        quiet_ingame,
        no_capture,
        signed_out,
        sync_error,
    ];
    for (n, build) in states.into_iter().enumerate() {
        let home = build().pc.settings_section.tab();
        for entry in SETTINGS_INDEX.iter().filter(|e| e.section.tab() == home) {
            let mut s = build();
            s.pc.settings_section = entry.section.tab();
            let listed = crate::settings::row_shown(&s, entry.id);
            let rt = settled(s, (1280.0, 3000.0));
            let on_page = rt.presented(&entry.reveal_key()).is_some();
            assert_eq!(
                listed, on_page,
                "state {n}: {} listed={listed} but on its page={on_page}",
                entry.id
            );
        }
    }
    let mut s = signed_out();
    s.pc.settings_query = TextEdit::new("account");
    let (rt, _) = opened(s);
    let said = words(&rt);
    assert!(said.contains("Sign in to Exo"));
    assert!(!said.contains("Delete account"));
}

#[test]
fn typed_passwords_and_open_questions_do_not_survive_cancel_or_close() {
    fn typed() -> TextEdit {
        TextEdit::new("hunter2 hunter2").secure()
    }
    fn empty_and_secure(s: &AppState) {
        for (name, edit) in [
            ("current", &s.wp4.account_current_pass),
            ("new", &s.wp4.account_new_pass),
            ("recovery", &s.wp4.account_code_pass),
            ("delete", &s.wp4.account_delete_pass),
            ("passkey", &s.wp4.account_passkey_reauth_pw),
        ] {
            assert!(edit.text.is_empty(), "{name} kept what was typed");
            assert!(edit.is_secure(), "{name} is shown in the clear");
        }
    }
    fn filled(s: &mut AppState) {
        s.wp4.account_current_pass = typed();
        s.wp4.account_new_pass = typed();
        s.wp4.account_code_pass = typed();
        s.wp4.account_delete_pass = typed();
        s.wp4.account_passkey_reauth_pw = typed();
    }
    for toggle in [
        "set-acct-pass-toggle",
        "set-acct-rec-toggle",
        "set-acct-delete-toggle",
    ] {
        let (mut rt, mut at) = opened(sync_error());
        press(&mut rt, toggle, &mut at);
        rt.update(|s, _| filled(s));
        press(&mut rt, toggle, &mut at);
        empty_and_secure(&rt.state);
    }
    let mut s = sync_error();
    filled(&mut s);
    s.wp4.backup_confirm_import = true;
    s.wp4.privacy_confirming = true;
    s.wp4.account_sign_out_confirm = true;
    s.wp4.epic_confirm_remove = Some("e1".into());
    s.wp4.account_session_confirm_remove = Some("d2".into());
    s.wp4.passkey_confirm_remove = Some("pk1".into());
    s.wp4.download_hours_open = true;
    s.media.captures_ui.settings_open_choice = Some("days".into());
    s.close_settings();
    empty_and_secure(&s);
    assert!(!s.wp4.backup_confirm_import && !s.wp4.privacy_confirming);
    assert!(!s.wp4.account_sign_out_confirm && !s.wp4.download_hours_open);
    assert_eq!(s.wp4.epic_confirm_remove, None);
    assert_eq!(s.wp4.account_session_confirm_remove, None);
    assert_eq!(s.wp4.passkey_confirm_remove, None);
    assert_eq!(s.media.captures_ui.settings_open_choice, None);
}

#[test]
fn a_store_note_joins_the_account_it_is_about() {
    let mut s = library_with_stores();
    s.wp4.store_notes.clear();
    s.wp4
        .account_line
        .insert("riot".into(), "Switching…".into());
    s.wp4.store_notes.insert(
        "steam".into(),
        StoreNote {
            text: "Steam is restarting".into(),
            error: false,
        },
    );
    let (rt, _) = opened(s);
    let said = words(&rt);
    assert!(
        said.contains("Signed in as juniper · Steam is restarting"),
        "{said}"
    );
    assert!(
        said.contains("Signed in as Moonpetal · Switching…"),
        "{said}"
    );
}

#[test]
fn riot_hours_say_what_is_wrong_and_help_until_the_input_is_good() {
    const HELP: &str = "request a Riot data export at privacy.riotgames.com";
    let mut s = library_with_stores();
    s.wp4.riot_hours_note = None;
    s.wp4.riot_hours_editing = true;
    let (mut rt, mut at) = opened(s);
    assert!(words(&rt).contains(HELP));
    for (typed, said) in [
        ("lots", "VALORANT: “lots” isn’t a number of hours"),
        ("-3", "VALORANT: hours must be more than 0"),
    ] {
        rt.update(|s, _| s.wp4.riot_val_input = TextEdit::new(typed));
        step(&mut rt, &mut at);
        let shown = words(&rt);
        assert!(shown.contains(said), "{typed}: {shown}");
        assert!(shown.contains(HELP), "{typed}");
    }
    rt.update(|s, _| s.wp4.riot_val_input = TextEdit::new("120.5"));
    step(&mut rt, &mut at);
    let shown = words(&rt);
    assert!(
        shown.contains("Ready to save") && !shown.contains(HELP),
        "{shown}"
    );
}

#[test]
fn a_capture_setting_that_did_not_save_goes_back_and_says_so() {
    let mut s = ingame_ready();
    s.media.captures_ui.settings_row_error = None;
    for (reply, message) in [
        (None, "Exo couldn’t save that. Try again."),
        (
            Some(json!({"ok": false, "message": "The drive is full."})),
            "The drive is full.",
        ),
    ] {
        let patch = json!({"callVoices": true, "keepDays": 30, "replayMode": "always"});
        let undo = s.apply_capture_patch(&patch);
        let cfg = |s: &AppState| {
            let c = s
                .media
                .capture_status
                .as_ref()
                .and_then(|c| c.settings.clone())
                .expect("capture settings");
            (c.call_voices, c.keep_days, c.replay_mode)
        };
        assert_eq!(cfg(&s), (true, 30, "always".to_string()));
        s.capture_settings_settled(
            "callVoices",
            &undo,
            reply.map(|r| serde_json::from_value(r).expect("reply")),
        );
        assert_eq!(cfg(&s), (false, 0, "games".to_string()));
        assert_eq!(
            s.media.captures_ui.settings_row_error,
            Some(("callVoices".into(), message.into()))
        );
    }
}

#[test]
fn the_right_click_capture_menu_says_why_replay_cannot_be_saved() {
    let mut s = ingame_ready();
    s.close_settings();
    if let Some(c) = s
        .media
        .capture_status
        .as_mut()
        .and_then(|c| c.settings.as_mut())
    {
        c.replay_mode = "off".into();
    }
    s.open_context_menu(ContextMenuTarget::CaptureButton, 1100.0, 30.0);
    let (rt, _) = opened(s);
    assert!(words(&rt).contains("Replay is off"));
    assert!(!words(&rt).contains("Ctrl+Alt+F10"));
}

#[test]
fn the_release_sheet_is_named_for_what_it_holds_and_is_never_blank() {
    let (mut rt, mut at) = opened(about());
    press(&mut rt, "set-about-changelog", &mut at);
    assert_eq!(
        named(&rt, "whats-new-close").label.as_deref(),
        Some("Close changelog")
    );
    assert!(words(&rt).contains("Changelog"));
    rt.update(|s, _| s.whats_new.mode = Some(WhatsNewMode::Missed));
    step(&mut rt, &mut at);
    assert_eq!(
        named(&rt, "whats-new-close").label.as_deref(),
        Some("Close what’s new")
    );
    let mut s = about();
    s.whats_new.current_version = Some("0.0.1".into());
    s.whats_new.mode = Some(WhatsNewMode::Missed);
    s.whats_new.seen_version = Some("0.0.1".into());
    let (rt, _) = opened(s);
    assert!(rt.presented("whats-new-empty").is_some());
}

#[test]
fn the_passkey_password_is_named_like_the_row_that_shows_it() {
    let mut s = sync_error();
    s.wp4.account_passkey_reauth_needed = true;
    let (rt, _) = opened(s);
    assert!(words(&rt).contains("Confirm account password"));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.label.as_deref() == Some("Confirm account password"))
    );
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.label.as_deref() == Some("Account password"))
    );
}

fn downloads() -> AppState {
    let mut s = AppState::with_demo_games();
    s.downloads.open = true;
    s.downloads.list = Some(DownloadsList::from_json(&json!({"lines": [
        {"gameId": "demo:hades2", "title": "Hades II", "store": "steam", "state": "running",
         "canPause": true, "autoUpdate": true},
        {"gameId": "demo:bg3", "title": "Baldur's Gate 3", "store": "steam", "state": "paused",
         "canPause": false, "autoUpdate": false}
    ]})));
    s
}

fn captures() -> AppState {
    let mut s = AppState::with_demo_games();
    s.media.captures_open = true;
    s.media.capture_items = vec![exo_rpc::CaptureItem {
        id: "cap-a".into(),
        kind: "video".into(),
        game: "Hades II".into(),
        name: "cap-a.mp4".into(),
        created: "2026-11-30T10:15:00Z".into(),
        url: "capture://cap-a.mp4".into(),
        favourite: true,
        duration_ms: Some(20_000.0),
        ..Default::default()
    }];
    s
}

#[test]
fn every_icon_only_button_on_a_sheet_or_floating_surface_has_a_name_and_a_tooltip() {
    fn picking() -> AppState {
        let mut s = captures();
        s.media.captures_ui.selection = Some(Default::default());
        s
    }
    fn viewer() -> AppState {
        let mut s = captures();
        s.media.open_capture_id = Some("cap-a".into());
        s
    }
    fn editor() -> AppState {
        let mut s = viewer();
        s.media.clip_editor_open = true;
        s
    }
    fn searching() -> AppState {
        let mut s = general();
        s.pc.settings_query = TextEdit::new("update");
        s
    }
    fn changelog() -> AppState {
        let mut s = about();
        s.whats_new.mode = Some(WhatsNewMode::All);
        s
    }
    fn report() -> AppState {
        let mut s = about();
        s.wp4_open_report();
        s
    }
    fn key_entry() -> AppState {
        let mut s = AppState::with_demo_games();
        s.key_modal_open = true;
        s.key_input = TextEdit::new("ABCDE");
        s
    }
    fn palette() -> AppState {
        let mut s = AppState::with_demo_games();
        s.palette_open = true;
        s.palette_query = TextEdit::new("el");
        s
    }
    fn volume() -> AppState {
        let mut s = AppState::with_demo_games();
        s.chrome.mini_volume_open = true;
        s
    }
    fn notices() -> AppState {
        let mut s = AppState::with_demo_games();
        s.push_rich_notice(crate::notice::RichNoticeSpec {
            key_id: Some("n".into()),
            text: "Control didn’t sync".into(),
            sticky: Some(true),
            ..Default::default()
        });
        s
    }
    let scenes: [(&str, Build); 18] = [
        ("settings general", general),
        ("settings library", library_with_stores),
        ("settings no stores", library_without_stores),
        ("settings capture", ingame_ready),
        ("settings signed out", signed_out),
        ("settings account", sync_error),
        ("settings about", about),
        ("settings search", searching),
        ("downloads", downloads),
        ("captures", captures),
        ("captures selecting", picking),
        ("capture viewer", viewer),
        ("clip editor", editor),
        ("changelog", changelog),
        ("report", report),
        ("key entry", key_entry),
        ("palette", palette),
        ("volume", volume),
    ];
    const SURFACES: [&str; 12] = [
        "settings-modal",
        "downloads-sheet",
        "captures-sheet",
        "cap-ed",
        "whats-new-sheet",
        "report-problem-modal",
        "activate-key-modal",
        "command-palette",
        "mini-volume-popover",
        "notice-stack",
        "update-sheet",
        "exo-account-sheet",
    ];
    let mut seen = std::collections::BTreeSet::new();
    let scenes = scenes.into_iter().chain([("notice", notices as Build)]);
    for (name, build) in scenes {
        let mut rt = settled(build(), (1440.0, 3000.0));
        let mut at = 1.0;
        step(&mut rt, &mut at);
        let elements = rt.elements();
        let ancestors = |mut i: usize| {
            std::iter::once(i)
                .chain(std::iter::from_fn(|| {
                    i = elements[i].parent?;
                    Some(i)
                }))
                .collect::<Vec<_>>()
        };
        let worded: std::collections::HashSet<usize> = (0..elements.len())
            .filter(|&i| elements[i].text.as_deref().is_some_and(|t| !t.is_empty()))
            .flat_map(ancestors)
            .collect();
        for (i, e) in elements.iter().enumerate() {
            let art = e
                .key
                .as_deref()
                .is_some_and(|k| k.starts_with("cap-card-") && !k.starts_with("cap-card-fav-"));
            let on_surface = ancestors(i).into_iter().any(|a| {
                elements[a].key.as_deref().is_some_and(|k| {
                    SURFACES.iter().any(|s| k.starts_with(s))
                        || k.starts_with("clip-")
                        || k.starts_with("cap-viewer")
                        || k.starts_with("notice-")
                })
            });
            let backdrop = e.key.as_deref().is_some_and(|k| k.ends_with("-scrim"));
            if e.role != "button"
                || e.exiting
                || worded.contains(&i)
                || art
                || backdrop
                || !on_surface
            {
                continue;
            }
            let key = e.key.clone().unwrap_or_else(|| e.path.clone());
            assert!(
                e.label.as_deref().is_some_and(|l| !l.is_empty()),
                "{name}: icon button {key} has no name"
            );
            assert!(
                e.help.as_deref().is_some_and(|h| !h.is_empty()),
                "{name}: icon button {key} has no tooltip"
            );
            seen.insert(key);
        }
    }
    for key in [
        "settings-back",
        "settings-search-clear",
        "set-stores-check",
        "dl-close",
        "dl-pause-all",
        "dl-pause-demo:hades2",
        "dl-resume-demo:bg3",
        "cap-close",
        "cap-open-settings",
        "cap-sel-delete",
        "cap-card-fav-cap-a",
        "cap-viewer-back",
        "cap-viewer-fav",
        "cap-viewer-more",
        "clip-ed-play",
        "clip-ed-mute",
        "whats-new-close",
    ] {
        assert!(seen.contains(key), "{key} was not checked: {seen:?}");
    }
}

#[test]
fn closing_settings_returns_focus_to_what_opened_it() {
    fn at_key(rt: &Runtime<AppState>) -> Option<String> {
        focused(rt).and_then(|e| e.key)
    }
    fn room() -> AppState {
        let mut s = general();
        s.close_settings();
        s
    }
    for path in [
        "escape",
        "pointer",
        "room-control",
        "close-button",
        "scrim",
        "toggle",
    ] {
        let (mut rt, mut at) = opened(room());
        let expected = match path {
            "escape" | "close-button" | "scrim" | "toggle" => {
                rt.update(|_, tx| tx.focus("nav-settings", true));
                step(&mut rt, &mut at);
                key(&mut rt, Key::Text(" ".into()), &mut at);
                Some("nav-settings".to_string())
            }
            "pointer" => {
                press(&mut rt, "nav-settings", &mut at);
                Some("nav-settings".to_string())
            }
            "room-control" => {
                rt.update(|_, tx| tx.focus("top-search-btn", true));
                key(&mut rt, Key::Tab, &mut at);
                key(&mut rt, Key::Tab, &mut at);
                key(&mut rt, Key::Tab, &mut at);
                let before = at_key(&rt);
                assert!(before.is_some(), "{path}: expected a focused room control");
                rt.update(|s, _| s.switch_room(crate::state::Room::Settings));
                step(&mut rt, &mut at);
                before
            }
            _ => unreachable!(),
        };
        assert!(rt.state.settings_open, "{path} did not open");
        assert_eq!(at_key(&rt).as_deref(), Some("set-sec-general"), "{path}");
        match path {
            "close-button" => press(&mut rt, "settings-back", &mut at),
            "scrim" => {
                rt.pointer_move(4.0, 400.0);
                rt.pointer_down(4.0, 400.0);
                rt.pointer_up(4.0, 400.0);
                step(&mut rt, &mut at);
            }
            "toggle" => press(&mut rt, "nav-settings", &mut at),
            _ => key(&mut rt, Key::Escape, &mut at),
        }
        for _ in 0..3 {
            step(&mut rt, &mut at);
        }
        assert!(!rt.state.settings_open, "{path} did not close");
        assert_eq!(at_key(&rt), expected, "{path} lost return focus");
    }
}

#[test]
fn searching_settings_hides_page_anchored_menus() {
    let mut s = library_with_stores();
    s.wp4.download_hours_open = true;
    s.wp4.account_menu_store = Some("steam".into());
    s.open_dropdown = Some(crate::state::OpenDropdown::TextSize);
    s.pc.settings_query = TextEdit::new("update");
    let (rt, _) = opened(s);
    for key in [
        "set-dl-hours-menu",
        "acct-menu-panel-steam-menu",
        "dd-text-size-menu",
    ] {
        assert!(
            rt.presented(key).is_none(),
            "{key} stayed open while search hid its trigger"
        );
    }
}
