use crate::downloads::DownloadsList;
use crate::settings_host_tests::{
    SIZE, about, general, ingame_ready, library_with_stores, step, sync_error,
};
use crate::settings_shell::tests::settled;
use crate::state::{AppState, Room};
use rune::Runtime;
use serde_json::json;

type Build = fn() -> AppState;
type Open = fn(&mut Runtime<AppState>, &mut f64);

#[derive(Clone, Copy, Debug)]
enum Behind {
    LibraryHome,
    AllGames,
    Devices,
    ExoAi,
}

const BEHIND: [Behind; 4] = [
    Behind::LibraryHome,
    Behind::AllGames,
    Behind::Devices,
    Behind::ExoAi,
];

fn put_behind(s: &mut AppState, behind: Behind) {
    let demo = AppState::with_demo_games();
    s.games = demo.games;
    s.bump_library_revision();
    s.room = match behind {
        Behind::LibraryHome | Behind::AllGames => Room::Library,
        Behind::Devices => Room::Devices,
        Behind::ExoAi => Room::ExoAi,
    };
    s.library_all_games = matches!(behind, Behind::AllGames);
}

fn click(rt: &mut Runtime<AppState>, key: &str, at: &mut f64) {
    rt.update(|_, tx| tx.scroll_key_to(key.to_string(), 80.0));
    step(rt, at);
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} is not on screen"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn change(rt: &mut Runtime<AppState>, f: impl FnOnce(&mut AppState)) {
    rt.update(|s, _| f(s));
}

fn downloading() -> AppState {
    let mut s = AppState::default();
    s.downloads.open = true;
    s.downloads.list = Some(DownloadsList::from_json(&json!({"lines": [
        {"gameId": "demo:hades2", "title": "Hades II", "store": "steam", "state": "running",
         "canPause": true, "autoUpdate": true}
    ]})));
    s
}

fn captures() -> AppState {
    let mut s = AppState::default();
    s.media.captures_open = true;
    s.media.capture_items = vec![exo_rpc::CaptureItem {
        id: "cap-a".into(),
        kind: "image".into(),
        game: "Hades II".into(),
        name: "cap-a.png".into(),
        created: "2026-11-30T10:15:00Z".into(),
        url: "capture://cap-a.png".into(),
        ..Default::default()
    }];
    s
}

fn picking() -> AppState {
    let mut s = captures();
    s.media.captures_ui.selection = Some(["cap-a".to_string()].into_iter().collect());
    s
}

fn viewing() -> AppState {
    let mut s = captures();
    s.media.open_capture_id = Some("cap-a".into());
    s
}

fn overlays() -> Vec<(&'static str, Build, Open, &'static str, &'static str)> {
    const SETTINGS: &str = "settings-modal";
    vec![
        (
            "import",
            general,
            |rt, at| click(rt, "set-backup-import", at),
            SETTINGS,
            "set-import",
        ),
        (
            "delete data",
            about,
            |rt, at| click(rt, "set-privacy-delete", at),
            SETTINGS,
            "set-privacy",
        ),
        (
            "remove Epic account",
            library_with_stores,
            |rt, at| click(rt, "epic-rem-e1", at),
            SETTINGS,
            "epic-rem",
        ),
        (
            "sign out",
            sync_error,
            |rt, at| click(rt, "set-acct-signout", at),
            SETTINGS,
            "set-signout",
        ),
        (
            "sign out a PC",
            sync_error,
            |rt, at| click(rt, "set-acct-rev-d2", at),
            SETTINGS,
            "set-acct-rev",
        ),
        (
            "remove passkey",
            sync_error,
            |rt, at| click(rt, "set-acct-passkey-remove-pk1", at),
            SETTINGS,
            "set-passkey",
        ),
        (
            "report a problem",
            about,
            |rt, at| click(rt, "set-about-report", at),
            SETTINGS,
            "report-problem-modal",
        ),
        (
            "changelog",
            about,
            |rt, at| click(rt, "set-about-changelog", at),
            SETTINGS,
            "whats-new-sheet",
        ),
        (
            "store account menu",
            library_with_stores,
            |rt, at| click(rt, "set-store-acct-steam", at),
            SETTINGS,
            "acct-menu-panel-steam-menu",
        ),
        (
            "download hours",
            library_with_stores,
            |rt, at| click(rt, "set-download-hours-select", at),
            SETTINGS,
            "set-dl-hours-menu",
        ),
        (
            "text size",
            general,
            |rt, at| click(rt, "set-text-size-select", at),
            SETTINGS,
            "dd-text-size-menu",
        ),
        (
            "capture storage days",
            ingame_ready,
            |rt, at| click(rt, "cap-set-ch-days", at),
            SETTINGS,
            "cap-set-opt-days-menu",
        ),
        (
            "search palette",
            general,
            |rt, _| change(rt, |s| s.palette_open = true),
            SETTINGS,
            "command-palette",
        ),
        (
            "key entry",
            general,
            |rt, _| change(rt, |s| s.key_modal_open = true),
            SETTINGS,
            "activate-key-modal",
        ),
        (
            "update",
            general,
            |rt, _| {
                change(rt, |s| {
                    s.whats_new.sheet_open = true;
                    s.whats_new.latest = Some("9.0.0".into());
                    s.whats_new.not_now = true;
                })
            },
            SETTINGS,
            "update-sheet",
        ),
        (
            "cancel download",
            downloading,
            |rt, at| click(rt, "dl-stop-demo:hades2", at),
            "downloads-sheet",
            "dl-cancel",
        ),
        (
            "delete picked captures",
            picking,
            |rt, at| click(rt, "cap-sel-delete", at),
            "captures-sheet",
            "cap-bulk",
        ),
        (
            "send to Discord",
            viewing,
            |rt, _| change(rt, |s| s.capture_open_send_dialog("cap-a")),
            "captures-sheet",
            "cap-send-modal",
        ),
        (
            "more capture options",
            viewing,
            |rt, at| click(rt, "cap-viewer-more", at),
            "captures-sheet",
            "cap-viewer-more-menu",
        ),
    ]
}

fn painted(rt: &Runtime<AppState>, rect: [f32; 4]) -> Vec<usize> {
    rt.instances
        .iter()
        .enumerate()
        .filter(|(_, i)| (0..4).all(|k| (i.rect[k] - rect[k]).abs() <= 1.5))
        .map(|(n, _)| n)
        .collect()
}

#[test]
fn everything_opened_over_a_sheet_paints_above_it_and_takes_the_pointer() {
    let mut wrong = Vec::new();
    for behind in BEHIND {
        for (name, build, open, sheet, overlay) in overlays() {
            let mut s = build();
            put_behind(&mut s, behind);
            let mut rt = settled(s, SIZE);
            let mut at = 1.0;
            step(&mut rt, &mut at);
            let under = rt
                .presented(sheet)
                .unwrap_or_else(|| panic!("{name}: no {sheet}"))
                .0;
            open(&mut rt, &mut at);
            for _ in 0..3 {
                step(&mut rt, &mut at);
            }
            let over = rt
                .presented(overlay)
                .unwrap_or_else(|| panic!("{name} over {behind:?}: no {overlay}"))
                .0;
            let (x, y) = (over[0] + over[2] * 0.5, over[1] + over[3] * 0.5);
            let hit = format!("{:?}", rt.element_at(x, y));
            if !hit.contains(&format!("/{overlay}")) {
                wrong.push(format!("{name} over {behind:?}: the centre hits {hit}"));
            }
            let (below, above) = (painted(&rt, under), painted(&rt, over));
            match (below.last(), above.first()) {
                (Some(&last), Some(&first)) if first > last => {}
                other => wrong.push(format!(
                    "{name} over {behind:?}: {overlay} does not paint after {sheet} {other:?}"
                )),
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
