use crate::downloads::DownloadsList;
use crate::host_recorder::RecordingHost;
use crate::settings_host_tests::{
    SIZE, about, general, library_with_stores, library_without_stores, step, sync_error, words,
};
use crate::settings_shell::tests::settled;
use crate::settings_state::{PRIVACY_URL, SUPPORT_URL};
use crate::state::AppState;
use exo_rpc::{
    METHOD_ACCOUNTS_EPIC_REMOVE, METHOD_APP_REPAIR_CACHE, METHOD_BACKUP_EXPORT,
    METHOD_BACKUP_IMPORT, METHOD_BACKUP_NOW, METHOD_CAPTURE_ITEM,
    METHOD_EXO_ACCOUNT_CHANGE_PASSWORD, METHOD_EXO_ACCOUNT_DELETE,
    METHOD_EXO_ACCOUNT_PASSKEY_DELETE, METHOD_EXO_ACCOUNT_REVOKE, METHOD_EXO_ACCOUNT_SIGN_OUT,
    METHOD_SHELL_OPEN_URL, METHOD_TELEMETRY_DELETE,
};
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::{Value, json};

const CANCEL_INSTALL: &str = "game.cancelInstall";
const DESTRUCTIVE: [&str; 9] = [
    METHOD_EXO_ACCOUNT_SIGN_OUT,
    METHOD_EXO_ACCOUNT_REVOKE,
    METHOD_EXO_ACCOUNT_DELETE,
    METHOD_EXO_ACCOUNT_PASSKEY_DELETE,
    METHOD_ACCOUNTS_EPIC_REMOVE,
    METHOD_TELEMETRY_DELETE,
    METHOD_BACKUP_IMPORT,
    CANCEL_INSTALL,
    METHOD_CAPTURE_ITEM,
];

type Build = fn() -> AppState;

struct Rig {
    host: RecordingHost,
    rt: Runtime<AppState>,
    at: f64,
}

impl Rig {
    fn new(mut state: AppState) -> Self {
        let host = RecordingHost::start();
        host.attach(&mut state);
        let mut rig = Self {
            host,
            rt: settled(state, SIZE),
            at: 1.0,
        };
        step(&mut rig.rt, &mut rig.at);
        rig.host.sent();
        rig
    }

    fn click(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.at += 1.0 / 60.0;
        self.rt.frame(self.at);
    }

    fn tap(&mut self, key: &str) {
        self.rt
            .update(|_, tx| tx.scroll_key_to(key.to_string(), 80.0));
        step(&mut self.rt, &mut self.at);
        let (x, y) = self
            .rt
            .find(key)
            .unwrap_or_else(|| panic!("{key} is not on screen"));
        self.click(x, y);
    }

    fn press(&mut self, key: &str) {
        self.tap(key);
        step(&mut self.rt, &mut self.at);
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        step(&mut self.rt, &mut self.at);
    }

    fn enter(&mut self) {
        self.key(Key::Enter);
    }

    fn focused(&self) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    fn destructive(&self) -> Vec<(String, Value)> {
        self.host
            .sent()
            .into_iter()
            .filter(|(method, _)| DESTRUCTIVE.contains(&method.as_str()))
            .collect()
    }
}

fn downloading() -> AppState {
    let mut s = AppState::with_demo_games();
    s.downloads.open = true;
    s.downloads.list = Some(DownloadsList::from_json(&json!({"lines": [
        {"gameId": "demo:hades2", "title": "Hades II", "store": "steam", "state": "running",
         "canPause": true, "autoUpdate": true}
    ]})));
    s
}

fn captures() -> AppState {
    let mut s = AppState::with_demo_games();
    s.media.captures_open = true;
    s.media.capture_items = ["cap-a", "cap-b"]
        .into_iter()
        .map(|id| exo_rpc::CaptureItem {
            id: id.into(),
            kind: "image".into(),
            game: "Hades II".into(),
            name: format!("{id}.png"),
            created: "2026-11-30T10:15:00Z".into(),
            url: format!("capture://{id}.png"),
            ..Default::default()
        })
        .collect();
    s
}

fn two_picked() -> AppState {
    let mut s = captures();
    s.media.captures_ui.selection = Some(
        ["cap-a".to_string(), "cap-b".to_string()]
            .into_iter()
            .collect(),
    );
    s
}

fn viewing() -> AppState {
    let mut s = captures();
    s.media.open_capture_id = Some("cap-a".into());
    s
}

fn deleting_account() -> AppState {
    let mut s = sync_error();
    s.wp4.account_delete_open = true;
    s.wp4.account_delete_pass = TextEdit::new("hunter2 hunter2").secure();
    s
}

#[test]
fn each_confirmed_action_sends_the_call_and_target_it_names() {
    let cases: Vec<(&str, Build, &[&str], Vec<(&str, Value)>)> = vec![
        (
            "sign out",
            sync_error,
            &["set-acct-signout", "set-signout-confirm"],
            vec![(METHOD_EXO_ACCOUNT_SIGN_OUT, json!({}))],
        ),
        (
            "sign out another PC",
            sync_error,
            &["set-acct-rev-d2", "set-acct-rev-confirm"],
            vec![(METHOD_EXO_ACCOUNT_REVOKE, json!({"device": "d2"}))],
        ),
        (
            "remove passkey",
            sync_error,
            &["set-acct-passkey-remove-pk1", "set-passkey-confirm"],
            vec![(METHOD_EXO_ACCOUNT_PASSKEY_DELETE, json!({"id": "pk1"}))],
        ),
        (
            "delete account",
            deleting_account,
            &["set-acct-delete-go"],
            vec![(
                METHOD_EXO_ACCOUNT_DELETE,
                json!({"password": "hunter2 hunter2"}),
            )],
        ),
        (
            "remove Epic account",
            library_with_stores,
            &["epic-rem-e1", "epic-rem-confirm"],
            vec![(METHOD_ACCOUNTS_EPIC_REMOVE, json!({"key": "e1"}))],
        ),
        (
            "delete my data",
            about,
            &["set-privacy-delete", "set-privacy-confirm"],
            vec![(METHOD_TELEMETRY_DELETE, json!({}))],
        ),
        (
            "import a backup",
            general,
            &["set-backup-import", "set-import-confirm"],
            vec![(METHOD_BACKUP_IMPORT, json!({}))],
        ),
        (
            "cancel a download",
            downloading,
            &["dl-stop-demo:hades2", "dl-cancel-confirm"],
            vec![(CANCEL_INSTALL, json!({"id": "demo:hades2"}))],
        ),
        (
            "delete picked captures",
            two_picked,
            &["cap-sel-delete", "cap-bulk-confirm"],
            vec![
                (
                    METHOD_CAPTURE_ITEM,
                    json!({"id": "cap-a", "action": "delete"}),
                ),
                (
                    METHOD_CAPTURE_ITEM,
                    json!({"id": "cap-b", "action": "delete"}),
                ),
            ],
        ),
    ];
    for (name, build, presses, expected) in cases {
        let mut rig = Rig::new(build());
        for key in presses {
            rig.press(key);
        }
        let expected: Vec<(String, Value)> = expected
            .into_iter()
            .map(|(method, params)| (method.to_string(), params))
            .collect();
        assert_eq!(rig.destructive(), expected, "{name}");
    }
}

#[test]
fn export_back_up_now_and_clear_caches_each_send_their_own_call() {
    for (key, method, never) in [
        (
            "set-backup-export",
            METHOD_BACKUP_EXPORT,
            [METHOD_BACKUP_NOW, METHOD_BACKUP_IMPORT],
        ),
        (
            "set-backup-now",
            METHOD_BACKUP_NOW,
            [METHOD_BACKUP_EXPORT, METHOD_BACKUP_IMPORT],
        ),
    ] {
        let mut rig = Rig::new(general());
        rig.press(key);
        let sent = rig.host.sent();
        assert_eq!(
            sent.iter().filter(|(m, _)| m == method).count(),
            1,
            "{key}: {sent:?}"
        );
        assert!(
            sent.iter().all(|(m, _)| !never.contains(&m.as_str())),
            "{key}: {sent:?}"
        );
    }
    let mut rig = Rig::new(about());
    rig.press("set-clear-caches");
    let sent = rig.host.sent();
    assert!(
        sent.contains(&(
            METHOD_APP_REPAIR_CACHE.to_string(),
            json!({"scope": "sizes"})
        )),
        "{sent:?}"
    );
}

#[test]
fn every_link_opens_the_page_it_names() {
    for (build, key, url) in [
        (
            about as Build,
            "set-about-licences",
            "https://getexo.app/source",
        ),
        (about, "set-about-privacy", PRIVACY_URL),
        (about, "set-about-support", SUPPORT_URL),
        (
            library_without_stores,
            "set-get-store-gog",
            "https://www.gog.com/galaxy",
        ),
        (
            library_without_stores,
            "set-get-store-steam",
            "https://store.steampowered.com/about/",
        ),
    ] {
        let mut rig = Rig::new(build());
        rig.press(key);
        let sent = rig.host.sent();
        assert!(
            sent.contains(&(METHOD_SHELL_OPEN_URL.to_string(), json!({"url": url}))),
            "{key}: {sent:?}"
        );
    }
}

#[test]
fn every_confirmation_starts_on_cancel_and_enter_space_or_a_backdrop_press_never_confirm() {
    let confirms: [(Build, &str, &str); 8] = [
        (general, "set-backup-import", "set-import"),
        (about, "set-privacy-delete", "set-privacy"),
        (library_with_stores, "epic-rem-e1", "epic-rem"),
        (sync_error, "set-acct-signout", "set-signout"),
        (sync_error, "set-acct-rev-d2", "set-acct-rev"),
        (sync_error, "set-acct-passkey-remove-pk1", "set-passkey"),
        (downloading, "dl-stop-demo:hades2", "dl-cancel"),
        (two_picked, "cap-sel-delete", "cap-bulk"),
    ];
    for (build, trigger, dialog) in confirms {
        let mut rig = Rig::new(build());
        let sheet = (
            rig.rt.state.settings_open,
            rig.rt.state.downloads.open,
            rig.rt.state.media.captures_open,
        );
        rig.tap(trigger);
        assert_eq!(
            rig.focused().as_deref(),
            Some(format!("{dialog}-cancel").as_str()),
            "{dialog}: Cancel must hold focus as it opens"
        );
        rig.enter();
        assert_eq!(rig.destructive(), vec![], "{dialog}: Enter confirmed");
        assert!(
            rig.rt.find(&format!("{dialog}-confirm")).is_some(),
            "{dialog}: Enter must leave the question standing"
        );
        rig.key(Key::Text(" ".into()));
        assert!(
            rig.rt.find(&format!("{dialog}-confirm")).is_none(),
            "{dialog}: Space on the focused Cancel closes the question"
        );
        assert_eq!(rig.destructive(), vec![], "{dialog}: Space confirmed");

        rig.press(trigger);
        let card = rig
            .rt
            .presented(dialog)
            .unwrap_or_else(|| panic!("{dialog}: did not open again"))
            .0;
        rig.click(card[0] - 24.0, card[1] + 12.0);
        step(&mut rig.rt, &mut rig.at);
        assert!(
            rig.rt.find(&format!("{dialog}-confirm")).is_none(),
            "{dialog}: a press on the backdrop cancels"
        );
        assert_eq!(rig.destructive(), vec![], "{dialog}: backdrop confirmed");
        let still = (
            rig.rt.state.settings_open,
            rig.rt.state.downloads.open,
            rig.rt.state.media.captures_open,
        );
        assert_eq!(sheet, still, "{dialog}: the sheet under it closed");
    }
}

#[test]
fn a_capture_leaves_only_once_the_host_deleted_it_and_a_failure_shows_where_you_look() {
    let reply = |value: Value| -> exo_rpc::CaptureItemReply {
        serde_json::from_value(value).expect("capture reply")
    };
    let mut rig = Rig::new(viewing());
    rig.press("cap-viewer-del");
    assert_eq!(
        rig.destructive(),
        vec![(
            METHOD_CAPTURE_ITEM.to_string(),
            json!({"id": "cap-a", "action": "delete"})
        )]
    );
    assert_eq!(rig.rt.state.media.capture_items.len(), 2);
    assert_eq!(rig.rt.state.media.open_capture_id.as_deref(), Some("cap-a"));

    rig.rt.update(|s, _| {
        s.capture_action_settled(
            "cap-a",
            "delete",
            Some(reply(
                json!({"ok": false, "message": "The file is in use."}),
            )),
        )
    });
    step(&mut rig.rt, &mut rig.at);
    assert_eq!(rig.rt.state.media.capture_items.len(), 2);
    assert_eq!(rig.rt.state.media.open_capture_id.as_deref(), Some("cap-a"));
    assert!(words(&rig.rt).contains("The file is in use."));

    rig.press("cap-viewer-del");
    rig.rt.update(|s, _| {
        s.close_capture_item();
        s.capture_action_settled("cap-a", "delete", None);
    });
    step(&mut rig.rt, &mut rig.at);
    assert_eq!(rig.rt.state.media.capture_items.len(), 2);
    assert!(words(&rig.rt).contains("Exo Capture didn’t answer. Try again."));

    rig.rt.update(|s, _| {
        s.open_capture_item("cap-a");
        s.capture_action_settled("cap-a", "delete", Some(reply(json!({"ok": true}))));
    });
    step(&mut rig.rt, &mut rig.at);
    assert_eq!(rig.rt.state.media.capture_items.len(), 1);
    assert_eq!(rig.rt.state.media.open_capture_id, None);
}

#[test]
fn enter_in_the_current_password_moves_on_until_both_are_filled() {
    let mut s = sync_error();
    s.wp4.account_security_form = crate::settings_state::AccountSecurityForm::Password;
    s.wp4.account_current_pass = TextEdit::new("old password 123").secure();
    let mut rig = Rig::new(s);
    let focus = |rig: &mut Rig| {
        rig.rt.update(|_, tx| {
            tx.scroll_key_to("set-acct-cur-pass", 200.0);
            tx.focus("set-acct-cur-pass", true);
        });
        step(&mut rig.rt, &mut rig.at);
    };
    focus(&mut rig);
    rig.enter();
    assert!(
        rig.focused()
            .is_some_and(|key| key.starts_with("set-acct-new-pass"))
    );
    assert_eq!(rig.rt.state.wp4.account_security_error, None);
    assert!(
        rig.host
            .sent()
            .iter()
            .all(|(m, _)| m != METHOD_EXO_ACCOUNT_CHANGE_PASSWORD)
    );

    rig.rt.update(|s, _| {
        s.wp4.account_new_pass = TextEdit::new("new password 456").secure();
    });
    focus(&mut rig);
    rig.enter();
    assert!(
        rig.host
            .sent()
            .iter()
            .any(|(m, _)| m == METHOD_EXO_ACCOUNT_CHANGE_PASSWORD)
    );
}
