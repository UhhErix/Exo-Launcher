use crate::captures_viewer::{CaptureOverlay, DecodedCapture, Destination, PromptState};
use crate::handover::*;
use crate::handover_window::{
    HandoverWindow, HeldWindowSpec, RecordingHandoverWindow, Unopened, WindowOp,
};
use crate::library_state::{LibraryDragPayload, LibraryFilter};
use crate::media_state::{MusicMenu, MusicNav, MusicPanel, NowPlayingTab, PlaylistSheetState};
use crate::settings_state::SettingsSection;
use crate::state::{
    AppState, ContextMenuState, ContextMenuTarget, HostStatus, InputMode, LibrarySort,
    OpenDropdown, Room,
};
use exo_rpc::{
    ArtBase, CaptureItemDto, Game, LauncherSettings, LibraryPayload, MusicPlaybackReply,
    ShellBootstrap,
};
use rune::{TextEdit, WindowPlacement};
use std::cell::RefCell;
use std::rc::Rc;

fn install_recording(s: &mut AppState, rec: &Rc<RefCell<RecordingHandoverWindow>>) {
    s.handover.window = Box::new(rec.clone());
}

fn held_spec() -> HeldWindowSpec {
    HeldWindowSpec {
        placement: Some(WindowPlacement {
            position: (100, 120),
            content_position: (108, 151),
            content_size: (1600, 900),
            scale: 1.25,
            maximized: false,
            minimized: false,
            full_screen: false,
            restore: Some(((10, 20), (1500, 850))),
            display: Some(((0, 0), (2560, 1440))),
            work_area: Some(((0, 0), (2560, 1400))),
        }),
        window_visible: true,
        hidden_to_tray: false,
        minimized: false,
        maximized: false,
        full_screen: false,
        behind: 0x51A7,
    }
}

fn bootstrap_with(
    games: Vec<Game>,
    sort_mode: Option<&str>,
    recent: Vec<String>,
) -> ShellBootstrap {
    ShellBootstrap {
        ok: true,
        art_base: ArtBase::default(),
        settings: LauncherSettings {
            sort_mode: sort_mode.map(str::to_string),
            onboarding_complete: Some(true),
            reduce_motion: true,
            ..LauncherSettings::default()
        },
        library: LibraryPayload {
            games,
            count: 0,
            recent,
            ..LibraryPayload::default()
        },
        music_playback: MusicPlaybackReply {
            ok: true,
            playback: None,
        },
    }
}

fn large_library_state() -> AppState {
    let mut s = host_data();
    s.library_all_games = true;
    let template = s.games[0].clone();
    for i in 0..80 {
        let mut game = template.clone();
        game.id = format!("demo:extra-{i}");
        game.title = format!("Extra Game {i}");
        s.games.push(game);
    }
    s.library_revision = s.library_revision.wrapping_add(1);
    s
}

fn sent_method(s: &AppState, method: &str) -> Option<serde_json::Value> {
    s.handover
        .sent
        .borrow()
        .iter()
        .rev()
        .find(|(m, _)| m == method)
        .map(|(_, v)| v.clone())
}

fn sent_count(s: &AppState, method: &str) -> usize {
    s.handover
        .sent
        .borrow()
        .iter()
        .filter(|(m, _)| m == method)
        .count()
}

fn clear_sent(s: &AppState) {
    s.handover.sent.borrow_mut().clear();
}

fn host_data() -> AppState {
    let mut s = AppState::with_demo_games();
    s.settings.reduce_motion = true;
    s.settings.ui_prefs.insert(
        "exo.musicWebService".into(),
        s.media.music_service.id().into(),
    );
    s.status = HostStatus::Connected;
    s.boot.bootstrapped_frames = Some(0);
    s.boot.intro = crate::boot::BootIntro::Done;
    s.whats_new.boot_hold_active = false;
    s
}

fn mount(state: AppState, size: (u32, u32)) -> rune::Runtime<AppState> {
    let mut rt = rune::Runtime::new(
        state,
        crate::shell::view,
        (size.0 as f32, size.1 as f32),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(|s, _now, tx| apply_pending_view(s, tx));
    for _ in 0..12 {
        exo_kit::proof::settle(&mut rt);
        confirm_pending_view_for_tests(&rt);
        if rt.state.handover.view_restored.get() {
            break;
        }
    }
    exo_kit::proof::settle(&mut rt);
    rt
}

fn visible_rects(rt: &rune::Runtime<AppState>) -> Vec<(String, [f32; 4])> {
    let mut out: Vec<(String, [f32; 4])> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.visible[2] > 0.0 && e.visible[3] > 0.0)
        .filter_map(|e| e.key.map(|k| (k, e.visible)))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    let mut i = 0;
    let mut unique = Vec::with_capacity(out.len());
    while i < out.len() {
        let mut j = i + 1;
        while j < out.len() && out[j].0 == out[i].0 {
            j += 1;
        }
        if j == i + 1 {
            unique.push(out[i].clone());
        }
        i = j;
    }
    unique
}

fn close(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1.0)
}

fn assert_restored_geometry(
    original: &rune::Runtime<AppState>,
    fresh: &rune::Runtime<AppState>,
    snapshot: &ViewSnapshot,
) {
    let before = visible_rects(original);
    let after = visible_rects(fresh);
    let map: std::collections::HashMap<&str, [f32; 4]> =
        after.iter().map(|(k, r)| (k.as_str(), *r)).collect();
    for (key, rect) in &before {
        if let Some(other) = map.get(key.as_str()) {
            assert!(close(*rect, *other), "{key}: {rect:?} != {other:?}");
        }
    }
    for offset in &snapshot.scrolls {
        let other = fresh.scroll_offset_f64(&offset.key);
        assert!(other.is_some(), "missing scroller {}", offset.key);
        let (x, y) = other.unwrap();
        assert!(
            (x - offset.x).abs() <= 0.01 && (y - offset.y).abs() <= 0.01,
            "{}: {x},{y} != {},{}",
            offset.key,
            offset.x,
            offset.y
        );
    }
    assert_eq!(fresh.presented_focus_key(), snapshot.focused_key.as_deref());
}

fn every_field_state() -> AppState {
    let mut s = host_data();
    s.room = Room::Library;
    s.settings_open = true;
    s.pc.settings_section = SettingsSection::About;
    s.library_all_games = false;
    s.library_search_open = true;
    s.library_search.text = "portal".into();
    s.library_search.sync_invariants();
    s.sort = LibrarySort::Playtime;
    s.lib.filter = LibraryFilter::Store("Steam".into()).into();
    s.selected_game_id = Some(s.games[1].id.clone());
    s.props_open = true;
    s.game_props_tab = 2;
    s.downloads.open = true;
    s.media.captures_ui.open = true;
    s.media.captures_ui.tab = "clips".into();
    s.media.captures_ui.selected_id = Some("cap-7".into());
    s.media.captures_ui.game_filter = Some("Game".into());
    s.media.music_nav = MusicNav::Browse {
        uri: Some("spotify:album:1".into()),
        title: Some("Album".into()),
    };
    s.media.music_immersion = true;
    s.media.music_panel = Some(MusicPanel::Queue);
    s.media.music_now_tab = NowPlayingTab::Related;
    s.chrome.window_focused = true;
    s.handover.window_placement = Some(WindowPlacement {
        position: (100, 120),
        content_position: (108, 151),
        content_size: (1600, 900),
        scale: 1.25,
        maximized: true,
        minimized: false,
        full_screen: false,
        restore: Some(((10, 20), (1500, 850))),
        display: Some(((0, 0), (2560, 1440))),
        work_area: Some(((0, 0), (2560, 1400))),
    });
    s
}

#[test]
fn snapshot_keeps_all_filter_combinations_and_rejects_malformed_kinds() {
    let mut rt = mount(host_data(), (1280, 720));
    for flags in 0..8 {
        let filters = crate::library_state::LibraryFilters {
            installed: flags & 1 != 0,
            pinned: flags & 2 != 0,
            store: (flags & 4 != 0).then(|| "Steam".to_owned()),
        };
        rt.update(|s, _| s.lib.filter = filters.clone());
        let mut snapshot = capture_view(&rt.state, &rt);
        let parsed = ViewSnapshot::parse(&snapshot.to_json()).expect("filter round trip");
        let mut restored = host_data();
        parsed.apply_to_state(&mut restored);
        assert_eq!(restored.lib.filter, filters);
        snapshot.library.filter.kind = "installed+installed".into();
        assert!(ViewSnapshot::parse(&snapshot.to_json()).is_none());
    }
}

#[test]
fn snapshot_round_trip_keeps_every_field_and_geometry_at_four_sizes() {
    for size in [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)] {
        let mut rt = mount(every_field_state(), size);
        rt.update(|_, tx| {
            tx.focus("nav-music", true);
        });
        exo_kit::proof::settle(&mut rt);
        let snapshot = capture_view(&rt.state, &rt);
        assert_eq!(snapshot.version, SNAPSHOT_VERSION);
        assert_eq!(snapshot.room, "library");
        assert!(snapshot.library.search_open);
        assert_eq!(snapshot.library.search, "portal");
        assert_eq!(snapshot.library.sort, "played");
        assert_eq!(snapshot.library.filter.kind, "store");
        assert_eq!(snapshot.library.filter.store.as_deref(), Some("Steam"));
        assert_eq!(
            snapshot.game_page.game_id,
            Some(rt.state.games[1].id.clone())
        );
        assert!(snapshot.game_page.options_open);
        assert_eq!(snapshot.game_page.props_tab, 2);
        assert!(snapshot.settings.open);
        assert_eq!(snapshot.settings.section, "about");
        assert_eq!(snapshot.music.page, "browse");
        assert_eq!(snapshot.music.uri.as_deref(), Some("spotify:album:1"));
        assert!(snapshot.music.immersion);
        assert_eq!(snapshot.music.panel.as_deref(), Some("queue"));
        assert_eq!(snapshot.music.now_tab, "related");
        assert!(snapshot.downloads_open);
        assert!(snapshot.captures.open);
        assert_eq!(snapshot.captures.selected_id.as_deref(), Some("cap-7"));
        assert_eq!(snapshot.input_mode, "keyboard");
        assert!(snapshot.focused_key.is_some());
        let placement = snapshot.placement.as_ref().expect("placement");
        assert_eq!(placement.position, (100, 120));
        assert!(placement.maximized);

        let json = snapshot.to_json();
        let parsed = ViewSnapshot::parse(&json).expect("parses");
        assert_eq!(parsed, snapshot);

        let mut fresh_state = host_data();
        parsed.apply_to_state(&mut fresh_state);
        assert!(fresh_state.handover.snapshot_applied);
        assert_eq!(fresh_state.room, Room::Library);
        assert_eq!(fresh_state.library_search.text, "portal");
        assert_eq!(fresh_state.sort, LibrarySort::Playtime);
        assert_eq!(
            fresh_state.lib.filter,
            LibraryFilter::Store("Steam".into()).into()
        );
        assert_eq!(fresh_state.pc.settings_section, SettingsSection::About);
        assert_eq!(fresh_state.media.music_nav, snapshot_music_nav(&snapshot));
        assert!(fresh_state.props_open);
        assert_eq!(
            fresh_state.handover.window_placement.unwrap().position,
            (100, 120)
        );
        let fresh = mount(fresh_state, size);
        assert_eq!(fresh.presented_focus_key(), snapshot.focused_key.as_deref());
        assert_restored_geometry(&rt, &fresh, &snapshot);
    }
}

fn snapshot_music_nav(snapshot: &ViewSnapshot) -> MusicNav {
    match snapshot.music.page.as_str() {
        "browse" => MusicNav::Browse {
            uri: snapshot.music.uri.clone(),
            title: snapshot.music.title.clone(),
        },
        _ => MusicNav::Home,
    }
}

#[test]
fn snapshot_round_trip_keeps_scroll_offset_of_the_visible_scroller_at_four_sizes() {
    for size in [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)] {
        let mut s = host_data();
        s.library_all_games = true;
        let template = s.games[0].clone();
        for i in 0..80 {
            let mut game = template.clone();
            game.id = format!("demo:extra-{i}");
            game.title = format!("Extra Game {i}");
            s.games.push(game);
        }
        s.library_revision = s.library_revision.wrapping_add(1);
        let mut rt = mount(s, size);
        rt.update(|_, tx| {
            tx.scroll_to_instant("library-all-games-scroll", 0.0, 240.0);
        });
        exo_kit::proof::settle(&mut rt);
        let snapshot = capture_view(&rt.state, &rt);
        let captured = snapshot
            .scrolls
            .iter()
            .find(|o| o.key == "library-all-games-scroll")
            .expect("visible grid scroller captured");
        assert!(captured.y > 0.0, "{size:?}: {}", captured.y);
        let parsed = ViewSnapshot::parse(&snapshot.to_json()).expect("parses");
        let mut fresh_state = host_data();
        fresh_state.library_all_games = true;
        let template = fresh_state.games[0].clone();
        for i in 0..80 {
            let mut game = template.clone();
            game.id = format!("demo:extra-{i}");
            game.title = format!("Extra Game {i}");
            fresh_state.games.push(game);
        }
        fresh_state.library_revision = fresh_state.library_revision.wrapping_add(1);
        parsed.apply_to_state(&mut fresh_state);
        let fresh = mount(fresh_state, size);
        assert_restored_geometry(&rt, &fresh, &snapshot);
    }
}

#[test]
fn unknown_version_and_damaged_snapshot_start_plain() {
    let mut s = host_data();
    s.room = Room::Music;
    let rt = mount(s, (1280, 720));
    let good = capture_view(&rt.state, &rt).to_json();
    assert!(ViewSnapshot::parse(&good).is_some());
    let other_version = good.replace("\"version\":2", "\"version\":99");
    assert_ne!(other_version, good);
    assert!(ViewSnapshot::parse(&other_version).is_none());
    let damaged = good.replacen("\"room\":\"music\"", "\"room\":5", 1);
    assert_ne!(damaged, good);
    assert!(ViewSnapshot::parse(&damaged).is_none());
    assert!(ViewSnapshot::parse("not json").is_none());
    assert!(ViewSnapshot::parse("{}").is_none());
    let plain = host_data();
    assert_eq!(plain.room, Room::Library);
    assert!(plain.handover.pending_view.borrow().scrolls.is_empty());
    assert_eq!(plain.input_mode, InputMode::Pointer);
}

#[test]
fn refusal_unsaved_capture_edits() {
    let mut s = host_data();
    let item = CaptureItemDto {
        id: "shot-1".into(),
        kind: "screenshot".into(),
        name: "Shot".into(),
        ..Default::default()
    };
    let decoded = DecodedCapture {
        path: None,
        pixels: rune::Pixels::from_rgba(2, 2, vec![255; 16]),
        size: [2, 2],
        decode_count: 0,
    };
    s.open_snip_editor(item, None, Some(decoded), None);
    match s.media.captures_ui.overlay {
        Some(CaptureOverlay::Editor(ref mut ed)) => ed.saving = true,
        _ => panic!("editor open"),
    }
    assert_eq!(refusal_reason(&s), Some(RefusalReason::UnsavedCaptureEdits));
    assert!(
        RefusalReason::UnsavedCaptureEdits
            .message()
            .contains("Unsaved capture edits")
    );
}

#[test]
fn refusal_capture_prompt() {
    let mut s = host_data();
    s.media.captures_ui.prompt = Some(PromptState {
        destination: Destination::Close,
        editor: None,
    });
    assert_eq!(refusal_reason(&s), Some(RefusalReason::CapturePrompt));
    assert!(
        RefusalReason::CapturePrompt
            .message()
            .contains("capture prompt")
    );
}

#[test]
fn refusal_text_draft() {
    let mut s = host_data();
    s.props_launch_opts.text = "-windowed".into();
    assert_eq!(
        refusal_reason(&s),
        Some(RefusalReason::TextDraftLaunchOptions)
    );
    assert!(
        RefusalReason::TextDraftLaunchOptions
            .message()
            .contains("text draft")
    );
}

#[test]
fn refusal_drag_in_progress() {
    let mut s = host_data();
    s.lib.drag.payload = Some(LibraryDragPayload::Game {
        id: "demo:cyberpunk".into(),
        from_pinned: false,
        from_folder: None,
    });
    assert_eq!(refusal_reason(&s), Some(RefusalReason::DragInProgress));
    assert!(RefusalReason::DragInProgress.message().contains("drag"));
}

#[test]
fn refusal_confirmation_dialog() {
    let mut s = host_data();
    s.uninstall_confirm = true;
    assert_eq!(refusal_reason(&s), Some(RefusalReason::ConfirmationDialog));
    assert!(
        RefusalReason::ConfirmationDialog
            .message()
            .contains("confirmation")
    );
}

#[test]
fn refusal_tour() {
    let mut s = host_data();
    s.start_tour();
    if s.setup.beat.is_none() {
        s.execute_tour_destination(true, 0, None);
    }
    assert!(s.setup.beat.is_some());
    assert_eq!(refusal_reason(&s), Some(RefusalReason::TourActive));
    assert!(RefusalReason::TourActive.message().contains("tour"));
}

#[test]
fn reload_interface_channel_gate_allows_dev_and_beta_but_not_stable() {
    let mut s = host_data();
    s.settings.app_version = Some("1.2.3".into());
    assert!(reload_interface_available_in(&s, true));
    assert!(!reload_interface_available_in(&s, false));
    s.settings.app_version = Some("0.1.0".into());
    assert!(reload_interface_available_in(&s, false));
    s.settings.app_version = Some("Beta 0.2.0".into());
    assert!(reload_interface_available_in(&s, false));
    s.settings.app_version = Some("0.0.0".into());
    assert!(!reload_interface_available_in(&s, false));
}

#[test]
fn reload_interface_command_refuses_and_stays_in_the_palette_when_a_draft_is_open() {
    let mut s = host_data();
    s.props_launch_opts.text = "-windowed".into();
    let mut rt = mount(s, (1280, 720));
    rt.update(|s, tx| {
        s.open_palette(tx);
        s.palette_query.text = "reload".into();
        s.palette_query.sync_invariants();
    });
    exo_kit::proof::settle(&mut rt);
    assert!(
        rt.state
            .palette_results()
            .iter()
            .any(|item| item.id == "pal-action-reload-interface")
    );
    let (x, y) = rt
        .find("command-palette-pal-action-reload-interface")
        .expect("reload row");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    exo_kit::proof::settle(&mut rt);
    assert!(rt.state.palette_open);
    assert!(!rt.state.handover.reload_requested);
    assert!(rt.state.answers.get("palette-reload-interface").is_none());
}

#[test]
fn reload_interface_command_requests_handover_when_nothing_would_be_lost() {
    let s = host_data();
    let mut rt = mount(s, (1280, 720));
    rt.update(|s, tx| {
        s.open_palette(tx);
        s.palette_query.text = "reload".into();
        s.palette_query.sync_invariants();
    });
    exo_kit::proof::settle(&mut rt);
    let (x, y) = rt
        .find("command-palette-pal-action-reload-interface")
        .expect("reload row");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    exo_kit::proof::settle(&mut rt);
    assert!(!rt.state.palette_open);
    assert!(rt.state.handover.reload_requested);
    assert!(rt.state.answers.get("palette-reload-interface").is_none());
    assert_eq!(rt.state.palette_query.text, "reload");
    assert_eq!(refusal_reason(&rt.state), None);
    rt.update(|s, tx| s.open_palette(tx));
    rt.update(|s, _| s.palette_query.text = "draft".into());
    assert_eq!(
        refusal_reason(&rt.state),
        Some(RefusalReason::TextDraftPaletteQuery)
    );
}

fn apply_random_step(s: &mut AppState, tx: &mut rune::Tx, step: u8, idx: usize) {
    let game_count = s.games.len().max(1);
    match step {
        0 => {
            let room = [Room::Library, Room::Discord, Room::Music][idx % 3];
            s.switch_room(room);
        }
        1 => {
            s.room = Room::Library;
            s.library_all_games = !s.library_all_games;
        }
        2 => {
            s.library_search.text = ["", "portal", "drift", "zelda"][idx % 4].into();
            s.library_search.sync_invariants();
        }
        3 => {
            s.sort = LibrarySort::ALL[idx % LibrarySort::ALL.len()];
        }
        4 => {
            s.lib.filter = match idx % 4 {
                0 => LibraryFilter::All,
                1 => LibraryFilter::Installed,
                2 => LibraryFilter::Favorites,
                _ => LibraryFilter::Store("Steam".into()),
            }
            .into();
        }
        5 => {
            s.selected_game_id = Some(s.games[idx % game_count].id.clone());
            s.props_open = idx.is_multiple_of(2);
            s.game_props_tab = idx % 3;
        }
        6 => {
            if idx.is_multiple_of(2) {
                s.open_settings();
            } else if s.settings_open {
                s.hide_settings();
            }
            s.pc.settings_section = [
                SettingsSection::General,
                SettingsSection::Library,
                SettingsSection::InGame,
                SettingsSection::Capture,
                SettingsSection::About,
            ][idx % 5];
        }
        7 => {
            s.downloads.open = idx.is_multiple_of(2);
            s.media.captures_ui.open = idx.is_multiple_of(3);
            s.media.captures_ui.selected_id =
                (!idx.is_multiple_of(2)).then(|| format!("cap-{idx}"));
        }
        8 => {
            s.media.music_nav = match idx % 4 {
                0 => MusicNav::Home,
                1 => MusicNav::Songs,
                2 => MusicNav::Browse {
                    uri: Some(format!("spotify:album:{idx}")),
                    title: Some("Album".into()),
                },
                _ => MusicNav::Discography {
                    uri: format!("spotify:artist:{idx}"),
                    title: "Artist".into(),
                },
            };
            s.media.music_immersion = idx.is_multiple_of(2);
            s.media.music_panel =
                [None, Some(MusicPanel::Queue), Some(MusicPanel::NowPlaying)][idx % 3];
            s.media.music_now_tab = if idx.is_multiple_of(2) {
                NowPlayingTab::Lyrics
            } else {
                NowPlayingTab::Related
            };
        }
        9 => {
            s.room = Room::Library;
            s.library_all_games = true;
            tx.scroll_to_instant("library-all-games-scroll", 0.0, (idx % 5) as f32 * 40.0);
        }
        _ => {
            s.room = Room::Library;
            tx.focus("nav-library", idx.is_multiple_of(2));
        }
    }
}

#[test]
fn the_active_track_and_search_keep_their_space_after_returning_from_music() {
    let mut rt = mount(host_data(), (1280, 720));
    let active = rt.state.media.playback.as_ref().unwrap().title.clone();
    for room in [Room::Music, Room::Library] {
        rt.update(|s, _| {
            s.switch_room(room);
        });
        exo_kit::proof::settle(&mut rt);
    }
    assert_eq!(rt.state.media.playback.as_ref().unwrap().title, active);
    let snapshot = capture_view(&rt.state, &rt);
    let mut fresh = host_data();
    snapshot.apply_to_state(&mut fresh);
    let restored = mount(fresh, (1280, 720));
    let settings = |rt: &rune::Runtime<AppState>| rt.presented("nav-settings").unwrap().0;
    assert!(close(settings(&rt), settings(&restored)));
}

#[tear_pbt::test(runs = 12)]
fn random_navigation_sequences_survive_snapshot_and_restore() {
    use tear_pbt::prelude::*;
    property(
        r#gen::vec(r#gen::u8_range(0..=10), 1..=10),
        |_cx, steps: Vec<u8>| {
            let mut rt = mount(host_data(), (1280, 720));
            for (i, step) in steps.iter().copied().enumerate() {
                rt.update(|s, tx| apply_random_step(s, tx, step, i));
                exo_kit::proof::settle(&mut rt);
            }
            let snapshot = capture_view(&rt.state, &rt);
            let parsed = ViewSnapshot::parse(&snapshot.to_json()).expect("snapshot parses");
            assert_eq!(parsed, snapshot);
            let mut s = host_data();
            parsed.apply_to_state(&mut s);
            let fresh = mount(s, (1280, 720));
            assert_eq!(fresh.presented_focus_key(), snapshot.focused_key.as_deref());
            for offset in &snapshot.scrolls {
                let (x, y) = fresh.scroll_offset_f64(&offset.key).unwrap_or_else(|| {
                    panic!(
                        "scroller present: key={} all={:?} fresh={:?} room={:?}",
                        offset.key,
                        snapshot.scrolls,
                        capture_view(&fresh.state, &fresh).scrolls,
                        fresh.state.room
                    )
                });
                assert!(
                    (x - offset.x).abs() <= 0.01 && (y - offset.y).abs() <= 0.01,
                    "{}: fresh {x},{y} != snapshot {},{} (all {:?})",
                    offset.key,
                    offset.x,
                    offset.y,
                    snapshot.scrolls
                );
            }
            let before = visible_rects(&rt);
            let after = visible_rects(&fresh);
            let map: std::collections::HashMap<&str, [f32; 4]> =
                after.iter().map(|(k, r)| (k.as_str(), *r)).collect();
            let mut compared = 0usize;
            for (key, rect) in &before {
                if let Some(other) = map.get(key.as_str()) {
                    assert!(close(*rect, *other), "{key}: {rect:?} != {other:?}");
                    compared += 1;
                }
            }
            assert!(compared > 0);
        },
    )
    .check();
}

fn runtime_for(state: AppState, size: (u32, u32)) -> rune::Runtime<AppState> {
    let mut rt = rune::Runtime::new(
        state,
        crate::shell::view,
        (size.0 as f32, size.1 as f32),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(|s, _now, tx| apply_pending_view(s, tx));
    rt
}

#[test]
fn restore_waits_for_bootstrap_rows_and_frame_before_ready() {
    let _rp = crate::render_progress::lock_for_tests();
    let mut source_state = large_library_state();
    source_state.settings.reduce_motion = true;
    let mut source = mount(source_state, (1280, 720));
    source.update(|_, tx| {
        tx.scroll_to_instant("library-all-games-scroll", 0.0, 240.0);
        tx.focus("nav-music", true);
    });
    exo_kit::proof::settle(&mut source);
    let snapshot = capture_view(&source.state, &source);
    assert!(!snapshot.scrolls.is_empty());
    assert_eq!(snapshot.focused_key.as_deref(), Some("nav-music"));
    let parsed = ViewSnapshot::parse(&snapshot.to_json()).expect("snapshot parses");

    let mut fresh = crate::state::AppState::for_host_pipe();
    fresh.settings.reduce_motion = true;
    parsed.apply_to_state(&mut fresh);
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new().drawing()));
    install_recording(&mut fresh, &rec);
    fresh.handover.take_over = true;
    fresh.handover.pipe_name = Some("test-swap-pipe".into());
    fresh.boot.intro = crate::boot::BootIntro::Done;
    fresh.whats_new.boot_hold_active = false;
    fresh.whats_new.answered = true;
    fresh.whats_new.host_state = "idle".into();
    fresh.whats_new.sheet_open = false;
    let mut rt = runtime_for(fresh, (1280, 720));
    exo_kit::proof::settle(&mut rt);
    assert!(!rt.state.handover.view_restored.get());
    assert!(rt.state.games.is_empty());
    assert!(!rt.state.handover.pending_view.borrow().issued);
    assert_eq!(sent_count(&rt.state, "ui.handoverReady"), 0);

    let games = source.state.games.clone();
    let recent = source.state.recent_ids.clone();
    let boot = bootstrap_with(games, Some("name"), recent);
    rt.update(move |s, _| {
        s.status = HostStatus::Connected;
        s.boot.bootstrapped_frames = Some(crate::render_progress::frames());
        s.apply_bootstrap(boot);
    });
    assert!(!rt.state.games.is_empty());
    assert_eq!(rt.state.sort, LibrarySort::LastLaunched);
    assert_eq!(sent_count(&rt.state, "ui.handoverReady"), 0);

    let mut ready_seen = false;
    for i in 0..12 {
        rt.frame(0.1 + f64::from(i) * 0.02);
        crate::count_drawn_frame(&rt);
        if rt.state.handover.ready_sent.get() {
            ready_seen = true;
            assert!(rt.state.handover.view_restored.get());
            let offset = snapshot
                .scrolls
                .iter()
                .find(|o| o.key == "library-all-games-scroll")
                .unwrap();
            let (x, y) = rt
                .scroll_offset_f64("library-all-games-scroll")
                .expect("scroller present after bootstrap");
            assert!((x - offset.x).abs() <= 0.01 && (y - offset.y).abs() <= 0.01);
            assert_eq!(rt.presented_focus_key(), snapshot.focused_key.as_deref());
            break;
        }
        assert_eq!(
            sent_count(&rt.state, "ui.handoverReady"),
            0,
            "ready sent before the frame that restored the view"
        );
    }
    assert!(
        ready_seen,
        "ready was not reported after the restored frame: restored={} issued={} frames={} offset={:?} focus={:?} presenting={} drawing={}",
        rt.state.handover.view_restored.get(),
        rt.state.handover.pending_view.borrow().issued,
        rt.state.handover.pending_view.borrow().frames_since_issue,
        rt.scroll_offset_f64("library-all-games-scroll"),
        rt.presented_focus_key(),
        rt.state.is_presenting_interactive_shell(),
        rt.state.handover.window.is_drawing(),
    );
    let ready = sent_method(&rt.state, "ui.handoverReady").expect("ready payload");
    assert_eq!(ready["pipe"], "test-swap-pipe");
    assert_eq!(ready["wireVersion"], exo_rpc::exo_wire::WIRE_SCHEMA_VERSION);
    let hash = ready["schemaHash"].as_str().expect("schemaHash sent");
    assert!(hash.starts_with("0x") && hash.len() == 18, "{hash}");
}

#[test]
fn crash_restart_restore_waits_for_bootstrap_and_lands_after_a_frame() {
    let source_state = large_library_state();
    let mut source = mount(source_state, (1280, 720));
    source.update(|_, tx| {
        tx.scroll_to_instant("library-all-games-scroll", 0.0, 200.0);
        tx.focus("nav-music", true);
    });
    exo_kit::proof::settle(&mut source);
    let snapshot = capture_view(&source.state, &source);
    assert_eq!(snapshot.focused_key.as_deref(), Some("nav-music"));
    let parsed = ViewSnapshot::parse(&snapshot.to_json()).expect("snapshot parses");

    let mut fresh = crate::state::AppState::for_host_pipe();
    fresh.settings.reduce_motion = true;
    fresh.boot.intro = crate::boot::BootIntro::Done;
    fresh.whats_new.boot_hold_active = false;
    fresh.whats_new.answered = true;
    fresh.whats_new.host_state = "idle".into();
    fresh.whats_new.sheet_open = false;
    parsed.apply_to_state(&mut fresh);
    let mut rt = runtime_for(fresh, (1280, 720));
    exo_kit::proof::settle(&mut rt);
    assert!(!rt.state.handover.view_restored.get());
    let boot = bootstrap_with(
        source.state.games.clone(),
        Some("name"),
        source.state.recent_ids.clone(),
    );
    rt.update(move |s, _| {
        s.status = HostStatus::Connected;
        s.boot.bootstrapped_frames = Some(0);
        s.apply_bootstrap(boot);
        s.whats_new.boot_hold_active = false;
        s.whats_new.answered = true;
        s.whats_new.host_state = "idle".into();
        s.whats_new.sheet_open = false;
    });
    assert!(!rt.state.handover.view_restored.get());
    for i in 0..12 {
        rt.frame(0.1 + f64::from(i) * 0.02);
        confirm_pending_view_for_tests(&rt);
        if rt.state.handover.view_restored.get() {
            break;
        }
    }
    assert!(
        rt.state.handover.view_restored.get(),
        "crash restore not done: issued={} frames={} offset={:?} focus={:?} presenting={} pending={:?} connected={} gate={} intro={:?} boot_frames={:?} hold={}",
        rt.state.handover.pending_view.borrow().issued,
        rt.state.handover.pending_view.borrow().frames_since_issue,
        rt.scroll_offset_f64("library-all-games-scroll"),
        rt.presented_focus_key(),
        rt.state.is_presenting_interactive_shell(),
        rt.state.handover.pending_view.borrow().scrolls,
        matches!(rt.state.status, HostStatus::Connected),
        rt.state.should_show_boot_gate(),
        rt.state.boot.intro,
        rt.state.boot.bootstrapped_frames,
        rt.state.whats_new.holds_boot(),
    );
    let offset = snapshot
        .scrolls
        .iter()
        .find(|o| o.key == "library-all-games-scroll")
        .unwrap();
    let (x, y) = rt
        .scroll_offset_f64("library-all-games-scroll")
        .expect("scroller present");
    assert!((x - offset.x).abs() <= 0.01 && (y - offset.y).abs() <= 0.01);
    assert_eq!(rt.presented_focus_key(), snapshot.focused_key.as_deref());
    assert_eq!(sent_count(&rt.state, "ui.handoverReady"), 0);
}

#[test]
fn snapshot_restores_after_real_bootstrap_without_losing_sort_filter_selection_or_room() {
    let seed = host_data();
    let games = seed.games.clone();
    let recent = seed.recent_ids.clone();
    let boot = bootstrap_with(games, Some("name"), recent);
    let mut source = crate::state::AppState::for_host_pipe();
    source.settings.reduce_motion = true;
    source.boot.intro = crate::boot::BootIntro::Done;
    source.whats_new.boot_hold_active = false;
    source.whats_new.answered = true;
    source.whats_new.host_state = "idle".into();
    source.whats_new.sheet_open = false;
    source.apply_bootstrap(boot.clone());
    source.room = Room::Library;
    source.library_all_games = true;
    source.sort = LibrarySort::Playtime;
    source.lib.filter = LibraryFilter::Store("Steam".into()).into();
    source.selected_game_id = Some(seed.games[1].id.clone());
    source.library_show_hidden = true;
    source.lib.selecting = true;
    source.lib.picked.insert(seed.games[1].id.clone());
    source.media.music_library_filter = "liked".into();
    source.media.music_library_sort = "recent".into();
    source.media.music_history = vec![
        MusicNav::Library,
        MusicNav::Browse {
            uri: Some("spotify:album:1".into()),
            title: Some("Album".into()),
        },
    ];
    source
        .chrome
        .room_history
        .extend([Room::Music, Room::Library]);
    source.chrome.room_history_index = 2;
    source.lib.game_history = vec![seed.games[0].id.clone(), seed.games[1].id.clone()];
    source.lib.game_history_index = 1;
    let original = mount(source, (1280, 720));
    let snapshot = capture_view(&original.state, &original);
    assert_eq!(snapshot.library.sort, "played");
    assert_eq!(snapshot.library.filter.kind, "store");
    assert_eq!(snapshot.library.filter.store.as_deref(), Some("Steam"));
    let parsed = ViewSnapshot::parse(&snapshot.to_json()).expect("snapshot parses");

    let mut fresh = crate::state::AppState::for_host_pipe();
    fresh.settings.reduce_motion = true;
    parsed.apply_to_state(&mut fresh);
    fresh.apply_bootstrap(boot);
    assert_eq!(fresh.sort, LibrarySort::Playtime);
    assert_eq!(
        fresh.lib.filter,
        LibraryFilter::Store("Steam".into()).into()
    );
    assert_eq!(
        fresh.selected_game_id.as_deref(),
        Some(seed.games[1].id.as_str())
    );
    assert_eq!(fresh.room, Room::Library);
    assert!(fresh.library_all_games);
    assert!(fresh.library_show_hidden);
    assert!(fresh.lib.selecting);
    assert!(fresh.lib.picked.contains(&seed.games[1].id));
    assert_eq!(fresh.media.music_library_filter, "liked");
    assert_eq!(fresh.media.music_library_sort, "recent");
    assert_eq!(fresh.media.music_history.len(), 2);
    assert_eq!(
        fresh.chrome.room_history,
        vec![Room::Library, Room::Music, Room::Library]
    );
    assert_eq!(fresh.chrome.room_history_index, 2);
    assert_eq!(fresh.lib.game_history.len(), 2);
    assert_eq!(fresh.lib.game_history_index, 1);

    let fresh = mount(fresh, (1280, 720));
    let before = visible_rects(&original);
    let after = visible_rects(&fresh);
    let before_map: std::collections::HashMap<&str, [f32; 4]> =
        before.iter().map(|(k, r)| (k.as_str(), *r)).collect();
    let after_map: std::collections::HashMap<&str, [f32; 4]> =
        after.iter().map(|(k, r)| (k.as_str(), *r)).collect();
    for (key, rect) in &before_map {
        let other = after_map
            .get(key)
            .unwrap_or_else(|| panic!("missing {key}"));
        assert!(close(*rect, *other), "{key}: {rect:?} != {other:?}");
    }
    for key in after_map.keys() {
        assert!(before_map.contains_key(key), "extra {key}");
    }
}

#[test]
fn snapshot_validation_rejects_hostile_and_unknown_fields_and_caps_size() {
    let mut source = host_data();
    source.library_all_games = true;
    let rt = mount(source, (1280, 720));
    let good = capture_view(&rt.state, &rt).to_json();
    assert!(ViewSnapshot::parse(&good).is_some());
    let value: serde_json::Value = serde_json::from_str(&good).unwrap();

    let mut extra = value.clone();
    extra["unexpected"] = serde_json::json!(true);
    assert!(ViewSnapshot::parse(&extra.to_string()).is_none());

    let mut nested = value.clone();
    nested["library"]["unexpected"] = serde_json::json!(1);
    assert!(ViewSnapshot::parse(&nested.to_string()).is_none());

    let mut props_tab = value.clone();
    props_tab["game_page"]["props_tab"] = serde_json::json!(9);
    assert!(ViewSnapshot::parse(&props_tab.to_string()).is_none());

    let mut captures = value.clone();
    captures["captures"]["tab"] = serde_json::json!("bogus");
    assert!(ViewSnapshot::parse(&captures.to_string()).is_none());

    let mut filter = value.clone();
    filter["library"]["filter"]["kind"] = serde_json::json!("bogus");
    assert!(ViewSnapshot::parse(&filter.to_string()).is_none());

    let mut sort = value.clone();
    sort["library"]["sort"] = serde_json::json!("bogus");
    assert!(ViewSnapshot::parse(&sort.to_string()).is_none());

    let mut input = value.clone();
    input["input_mode"] = serde_json::json!("telepathy");
    assert!(ViewSnapshot::parse(&input.to_string()).is_none());

    let mut history = value.clone();
    history["room_history"] = serde_json::json!(["library"]);
    history["room_history_index"] = serde_json::json!(5);
    assert!(ViewSnapshot::parse(&history.to_string()).is_none());

    let mut scrolls = value.clone();
    let offsets: Vec<serde_json::Value> = (0..(MAX_SCROLLS + 1))
        .map(|i| serde_json::json!({ "key": format!("s{i}"), "x": 0.0, "y": 0.0 }))
        .collect();
    scrolls["scrolls"] = serde_json::Value::Array(offsets);
    assert!(ViewSnapshot::parse(&scrolls.to_string()).is_none());

    let oversized = format!("{}{}", " ".repeat(MAX_SNAPSHOT_BYTES), good);
    assert!(ViewSnapshot::parse(&oversized).is_none());

    let dir =
        std::env::temp_dir().join(format!("exo-handover-snapshot-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("snap.json");
    std::fs::write(&path, &good).unwrap();
    assert!(crate::handover::load_snapshot_file(&path).is_some());
    std::fs::write(&path, " ".repeat(MAX_SNAPSHOT_BYTES + 8)).unwrap();
    assert!(crate::handover::load_snapshot_file(&path).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn periodic_snapshot_costs_nothing_when_unchanged_hidden_or_scrolling() {
    let state = large_library_state();
    let mut rt = mount(state, (1280, 720));
    crate::handover::after_frame_drawn(&rt);
    assert!(rt.state.handover.last_snapshot_json.borrow().is_some());
    rt.state.handover.snapshot_tree_passes.set(0);
    rt.state.handover.snapshot_serializations.set(0);
    clear_sent(&rt.state);

    for _ in 0..600 {
        crate::handover::after_frame_drawn(&rt);
    }
    assert_eq!(rt.state.handover.snapshot_tree_passes.get(), 0);
    assert_eq!(rt.state.handover.snapshot_serializations.get(), 0);
    assert_eq!(sent_count(&rt.state, "ui.snapshot"), 0);

    rt.update(|s, _| {
        s.window_visible = false;
        s.room = Room::Music;
    });
    for _ in 0..20 {
        crate::handover::after_frame_drawn(&rt);
    }
    assert_eq!(rt.state.handover.snapshot_tree_passes.get(), 0);
    assert_eq!(rt.state.handover.snapshot_serializations.get(), 0);
    assert_eq!(sent_count(&rt.state, "ui.snapshot"), 0);

    rt.update(|s, _| {
        s.window_visible = true;
        s.room = Room::Library;
        s.library_all_games = true;
    });
    crate::handover::after_frame_drawn(&rt);
    rt.state.handover.snapshot_tree_passes.set(0);
    rt.state.handover.snapshot_serializations.set(0);
    clear_sent(&rt.state);

    let before = rt.clock();
    rt.update(|_, tx| {
        tx.scroll_to_instant("library-all-games-scroll", 0.0, 240.0);
    });
    rt.frame(before + 1.25);
    crate::handover::after_frame_drawn(&rt);
    crate::handover::after_frame_drawn(&rt);
    crate::handover::after_frame_drawn(&rt);
    crate::handover::after_frame_drawn(&rt);
    assert_eq!(rt.state.handover.snapshot_tree_passes.get(), 1);
    assert_eq!(rt.state.handover.snapshot_serializations.get(), 1);
    assert_eq!(sent_count(&rt.state, "ui.snapshot"), 1);

    crate::handover::after_frame_drawn(&rt);
    crate::handover::after_frame_drawn(&rt);
    assert_eq!(rt.state.handover.snapshot_tree_passes.get(), 1);
    assert_eq!(rt.state.handover.snapshot_serializations.get(), 1);
}

#[test]
fn new_side_reveals_above_the_old_window_then_takes_the_taskbar_entry_and_focus() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(
        RecordingHandoverWindow::new().held(held_spec()),
    ));
    install_recording(&mut s, &rec);
    s.handover.take_over = true;
    s.handover.take_focus_on_activate = true;
    s.handover.pending_window = Some(held_spec());
    assert!(s.handover.tray_events.is_empty());
    s.handover.show_requested.set(true);
    poll_handover(&mut s);
    assert_eq!(rec.borrow().calls, vec!["reveal:false", "finish:true"]);
    assert!(rec.borrow().visible && rec.borrow().listed && rec.borrow().focused);
    assert_eq!(s.handover.tray_events, vec!["install"]);
    assert!(s.handover.activated);
    assert!(s.window_visible);
    let ack = sent_method(&s, "ui.handoverAck").expect("show ack");
    assert_eq!(ack["step"], "show");
    s.handover.show_requested.set(true);
    poll_handover(&mut s);
    assert_eq!(rec.borrow().call_count("reveal:false"), 1);
    assert_eq!(sent_count(&s, "ui.handoverAck"), 1);
}

#[test]
fn a_take_over_with_no_old_window_reveals_in_one_step_and_asks_for_focus_once() {
    let mut spec = held_spec();
    spec.behind = 0;
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(
        RecordingHandoverWindow::new()
            .held(spec.clone())
            .failing("reveal:true", "SetForegroundWindow"),
    ));
    install_recording(&mut s, &rec);
    s.handover.take_over = true;
    s.handover.take_focus_on_activate = true;
    s.handover.pending_window = Some(spec);
    s.handover.show_requested.set(true);
    poll_handover(&mut s);
    assert_eq!(rec.borrow().calls, vec!["reveal:true", "reveal:false"]);
    assert!(rec.borrow().visible && rec.borrow().listed);
    assert!(s.handover.activated);
    assert!(!s.handover.show_failed.get());
    let ack = sent_method(&s, "ui.handoverAck").expect("show ack");
    assert_eq!(ack["step"], "show");
}
#[test]
fn a_refused_focus_still_finishes_the_swap_without_it() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(
        RecordingHandoverWindow::new()
            .held(held_spec())
            .failing("finish:true", "SetForegroundWindow"),
    ));
    install_recording(&mut s, &rec);
    s.handover.take_over = true;
    s.handover.take_focus_on_activate = true;
    s.handover.pending_window = Some(held_spec());
    s.handover.show_requested.set(true);
    poll_handover(&mut s);
    assert_eq!(
        rec.borrow().calls,
        vec!["reveal:false", "finish:true", "finish:false"]
    );
    assert!(rec.borrow().listed && !rec.borrow().focused);
    assert!(s.handover.activated);
    assert!(!s.handover.show_failed.get());
    let ack = sent_method(&s, "ui.handoverAck").expect("show ack");
    assert_eq!(ack["step"], "show");
}

#[test]
fn missing_focus_key_restores_with_what_there_is_after_bounded_frames() {
    let source = mount(large_library_state(), (1280, 720));
    let snapshot = capture_view(&source.state, &source);
    let mut value: serde_json::Value = serde_json::from_str(&snapshot.to_json()).unwrap();
    value["focused_key"] = serde_json::json!("key-that-no-longer-exists");
    value["scrolls"] = serde_json::json!([]);
    let parsed = ViewSnapshot::parse(&value.to_string()).expect("snapshot parses");
    let mut fresh = host_data();
    fresh.boot.intro = crate::boot::BootIntro::Done;
    fresh.whats_new.boot_hold_active = false;
    fresh.whats_new.answered = true;
    fresh.whats_new.host_state = "idle".into();
    fresh.whats_new.sheet_open = false;
    parsed.apply_to_state(&mut fresh);
    assert!(!fresh.handover.view_restored.get());
    let mut rt = runtime_for(fresh, (1280, 720));
    exo_kit::proof::settle(&mut rt);
    for _ in 0..10 {
        rt.frame(0.02);
        confirm_pending_view_for_tests(&rt);
    }
    assert!(
        !rt.state.handover.view_restored.get(),
        "absent key waits its bounded window before accepting"
    );
    for _ in 0..30 {
        rt.frame(0.02);
        confirm_pending_view_for_tests(&rt);
        if rt.state.handover.view_restored.get() {
            break;
        }
    }
    assert!(rt.state.handover.view_restored.get());
}

#[test]
fn damaged_snapshot_take_over_starts_plain_and_reports_ready_honestly() {
    let _rp = crate::render_progress::lock_for_tests();
    let mut fresh = host_data();
    fresh.handover.take_over = true;
    fresh.handover.pipe_name = Some("plain-swap-pipe".into());
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new().drawing()));
    install_recording(&mut fresh, &rec);
    fresh.handover.snapshot_applied = false;
    fresh.boot.intro = crate::boot::BootIntro::Done;
    fresh.whats_new.boot_hold_active = false;
    fresh.whats_new.answered = true;
    fresh.whats_new.host_state = "idle".into();
    fresh.whats_new.sheet_open = false;
    let mut rt = runtime_for(fresh, (1280, 720));
    exo_kit::proof::settle(&mut rt);
    for i in 0..4 {
        rt.frame(0.05 + f64::from(i) * 0.02);
        crate::count_drawn_frame(&rt);
        if rt.state.handover.ready_sent.get() {
            break;
        }
    }
    assert!(rt.state.handover.ready_sent.get());
    let ready = sent_method(&rt.state, "ui.handoverReady").expect("ready sent");
    assert_eq!(ready["pipe"], "plain-swap-pipe");
    assert_eq!(ready["wireVersion"], exo_rpc::exo_wire::WIRE_SCHEMA_VERSION);
}

#[cfg(windows)]
#[test]
fn lost_readiness_is_sent_once_after_the_replacement_bootstrap_draws() {
    use crate::host_recorder::RecordingHost;

    let _rp = crate::render_progress::lock_for_tests();
    let mut s = host_data();
    s.handover.take_over = true;
    s.handover.pipe_name = Some("retry-swap-pipe".into());
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new().drawing()));
    install_recording(&mut s, &rec);
    s.whats_new.answered = true;
    s.whats_new.host_state = "idle".into();
    s.whats_new.sheet_open = false;
    let first = RecordingHost::responding(|method, _| {
        (method == "ui.handoverReady").then(|| Ok(serde_json::json!({"ok": true})))
    });
    first.attach(&mut s);
    s.rpc_generation = 1;
    let mut rt = runtime_for(s, (1280, 720));
    let draw = |rt: &mut rune::Runtime<AppState>| {
        exo_kit::proof::settle(rt);
        for _ in 0..4 {
            rt.frame(rt.clock() + 0.02);
            crate::count_drawn_frame(rt);
        }
    };
    let ready = |host: &RecordingHost| {
        host.sent()
            .iter()
            .filter(|(method, _)| method == "ui.handoverReady")
            .count()
    };
    draw(&mut rt);
    assert_eq!(ready(&first), 1);
    let late = first.take_replies();
    drop(first);
    rt.state.host_disconnected("lost readiness".into());
    draw(&mut rt);
    assert_eq!(sent_count(&rt.state, "ui.handoverReady"), 1);

    let reconnect = |rt: &mut rune::Runtime<AppState>, host: &RecordingHost, generation| {
        let boot = bootstrap_with(rt.state.games.clone(), None, vec![]);
        host.attach(&mut rt.state);
        let client = rt.state.rpc.clone().unwrap();
        rt.update(|s, _| s.adopt_connected_state(client, boot, generation));
        after_frame_drawn(rt);
        assert_eq!(ready(host), 0, "the replacement has not drawn yet");
        draw(rt);
    };
    let second = RecordingHost::responding(|method, _| {
        (method == "ui.handoverReady").then(|| Ok(serde_json::json!({"ok": true})))
    });
    reconnect(&mut rt, &second, 2);
    assert_eq!(ready(&second), 1);
    late(&mut rt.state);
    assert!(!rt.state.handover.ready_accepted);
    second.receive(&mut rt);
    assert!(rt.state.handover.ready_accepted);
    draw(&mut rt);
    assert_eq!(ready(&second), 0);
    drop(second);
    rt.state.host_disconnected("after acceptance".into());
    let third = RecordingHost::start();
    reconnect(&mut rt, &third, 3);
    assert_eq!(
        ready(&third),
        0,
        "accepted readiness belongs to one connection"
    );
}

#[test]
fn reload_failure_text_covers_host_outcomes() {
    assert!(reload_failure_text("refused", None).contains("can't reload"));
    assert!(reload_failure_text("busy", None).contains("already reloading"));
    assert!(reload_failure_text("timeout", None).contains("did not start"));
    assert!(reload_failure_text("show-failed", None).contains("could not show"));
    assert_eq!(
        reload_failure_text("refused", Some("A draft is open.")),
        "A draft is open."
    );
    assert!(reload_failure_text("start-failed", None).contains("did not start"));
    assert!(reload_failure_text("cancelled", None).contains("cancelled"));
}

#[test]
fn take_over_spec_comes_from_the_snapshot_or_falls_back_to_the_saved_placement() {
    let saved = held_spec().placement;
    let plain = take_over_spec(None, saved);
    assert!(plain.reveals_on_screen());
    assert!(!plain.paired());
    assert_eq!(plain.placement, saved);
    assert_eq!(plain.options().behind, None);

    let mut s = host_data();
    s.window_visible = true;
    s.pc.owner_hwnd = 0x51A7;
    s.handover.window_placement = saved;
    let rt = mount(s, (1280, 720));
    let snapshot = capture_view(&rt.state, &rt);
    let spec = take_over_spec(Some(&snapshot), None);
    assert!(spec.paired());
    let options = spec.options();
    assert_eq!(options.behind, Some(0x51A7));
    assert!(options.visible && !options.hidden_to_tray);
    assert_eq!(options.placement.map(|p| p.position), Some((100, 120)));

    let mut tray = spec.clone();
    tray.hidden_to_tray = true;
    assert_eq!(tray.options().behind, None);
    assert!(tray.options().hidden_to_tray);
    let mut minimized = spec;
    minimized.minimized = true;
    assert_eq!(minimized.options().behind, None);
    assert!(minimized.options().placement.is_some_and(|p| p.minimized));
}

#[test]
fn old_side_grants_focus_to_the_new_process_and_stays_on_screen() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new()));
    install_recording(&mut s, &rec);
    s.chrome.window_focused = true;
    s.handover.yield_pid.set(4242);
    s.handover.yield_requested.set(true);
    poll_handover(&mut s);
    assert_eq!(rec.borrow().calls, vec!["allow:4242"]);
    let ack = sent_method(&s, "ui.handoverAck").expect("ack sent");
    assert_eq!(ack["step"], "yield");
    assert!(s.window_visible);
    assert!(!rec.borrow().retired);

    let mut s = host_data();
    let rec = Rc::new(RefCell::new(
        RecordingHandoverWindow::new().failing("allow:4242", "not foreground"),
    ));
    install_recording(&mut s, &rec);
    s.chrome.window_focused = true;
    s.handover.yield_pid.set(4242);
    s.handover.yield_requested.set(true);
    poll_handover(&mut s);
    let ack = sent_method(&s, "ui.handoverAck").expect("ack sent");
    assert_eq!(ack["step"], "yield");
    assert_eq!(s.handover.window_error.as_deref(), Some("not foreground"));

    let mut s = host_data();
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new()));
    install_recording(&mut s, &rec);
    s.chrome.window_focused = false;
    s.handover.yield_pid.set(4242);
    s.handover.yield_requested.set(true);
    s.handover.show_requested.set(true);
    poll_handover(&mut s);
    assert!(rec.borrow().calls.is_empty());
    assert_eq!(sent_count(&s, "ui.handoverAck"), 1);
    assert!(s.window_visible);
}

macro_rules! refusal_case {
    ($name:ident, $reason:expr, |$s:ident| $body:block) => {
        #[test]
        fn $name() {
            let mut $s = host_data();
            $body
            assert_eq!(refusal_reason(&$s), Some($reason));
            assert!(!$reason.message().is_empty());
        }
    };
}

fn clean_editor_state(s: &mut AppState) {
    let item = CaptureItemDto {
        id: "shot-clean".into(),
        kind: "screenshot".into(),
        name: "Shot".into(),
        ..Default::default()
    };
    let decoded = DecodedCapture {
        path: None,
        pixels: rune::Pixels::from_rgba(2, 2, vec![255; 16]),
        size: [2, 2],
        decode_count: 0,
    };
    s.open_snip_editor(item, None, Some(decoded), None);
}

refusal_case!(
    refusal_capture_recording,
    RefusalReason::CaptureRecording,
    |s| {
        s.media.captures_ui.recording_since = Some((std::time::Instant::now(), 0.0));
    }
);

refusal_case!(
    refusal_snip_in_progress,
    RefusalReason::SnipInProgress,
    |s| {
        clean_editor_state(&mut s);
        assert!(!s.snip_editor_dirty_or_saving());
    }
);

refusal_case!(refusal_clip_jobs, RefusalReason::ClipJobsInProgress, |s| {
    s.media.captures_ui.clips.picked = Some(Default::default());
});

refusal_case!(
    refusal_draft_beta_code,
    RefusalReason::TextDraftBetaCode,
    |s| {
        s.game_page.beta_code.text = "BETA".into();
    }
);

refusal_case!(
    refusal_draft_folder_name,
    RefusalReason::TextDraftFolderName,
    |s| {
        s.lib.folder_name_edit.text = "Favorites".into();
    }
);

refusal_case!(
    refusal_draft_starting_hours,
    RefusalReason::TextDraftStartingHours,
    |s| {
        s.game_page.starting_hours.text = "25".into();
    }
);

refusal_case!(refusal_draft_report, RefusalReason::TextDraftReport, |s| {
    s.wp4.report_message.text = "It broke".into();
});

refusal_case!(
    refusal_draft_settings_query,
    RefusalReason::TextDraftSettingsQuery,
    |s| {
        s.pc.settings_query.text = "capture".into();
    }
);

refusal_case!(refusal_draft_steam, RefusalReason::TextDraftSteam, |s| {
    s.wp4.steam_user.text = "player".into();
});

refusal_case!(
    refusal_draft_place_query,
    RefusalReason::TextDraftPlaceQuery,
    |s| {
        s.today.place_query.text = "Paris".into();
    }
);

refusal_case!(
    refusal_draft_music_folder,
    RefusalReason::TextDraftMusicFolderName,
    |s| {
        s.media.music_folder_name_edit.text = "Road trip".into();
    }
);

refusal_case!(
    refusal_draft_music_songs_filter,
    RefusalReason::TextDraftMusicSongsFilter,
    |s| {
        s.media.music_songs_filter.text = "night".into();
    }
);

refusal_case!(
    refusal_draft_music_search,
    RefusalReason::TextDraftMusicSearch,
    |s| {
        s.media.music_search_edit.text = "album".into();
    }
);

refusal_case!(
    refusal_draft_playlist,
    RefusalReason::TextDraftPlaylist,
    |s| {
        s.media.music_playlist_sheet = Some(PlaylistSheetState {
            uri: None,
            orig_title: String::new(),
            orig_desc: String::new(),
            orig_privacy: None,
            name_edit: TextEdit::new("My mix"),
            desc_edit: TextEdit::new(""),
            privacy: None,
            image_url: String::new(),
            cover_data_url: None,
            cover_preview: None,
            track_uri: None,
            folder_uri: None,
            return_focus: None,
            busy: false,
            error: None,
        });
    }
);

refusal_case!(
    refusal_draft_ui_discard,
    RefusalReason::TextDraftUiDiscard,
    |s| {
        s.ui_discard_edit.text = "keep changes".into();
    }
);

refusal_case!(
    refusal_draft_palette_query,
    RefusalReason::TextDraftPaletteQuery,
    |s| {
        s.palette_open = true;
        s.palette_query.text = "reload".into();
    }
);

refusal_case!(refusal_context_menu, RefusalReason::ContextMenuOpen, |s| {
    s.context_menu = Some(ContextMenuState {
        target: ContextMenuTarget::SettingsButton,
        x: 0.0,
        y: 0.0,
        open_submenu: None,
        anchor_key: None,
    });
});

refusal_case!(refusal_dropdown, RefusalReason::DropdownOpen, |s| {
    s.open_dropdown = Some(OpenDropdown::LibrarySort);
});

refusal_case!(refusal_library_menu, RefusalReason::LibraryMenuOpen, |s| {
    s.library_more_open = true;
});

refusal_case!(refusal_music_menu, RefusalReason::MusicMenuOpen, |s| {
    s.media.music_menu = Some(MusicMenu::LibraryShowSort);
});

refusal_case!(refusal_message_card, RefusalReason::MessageCardOpen, |s| {
    s.today.messages_open = true;
});

refusal_case!(refusal_key_modal, RefusalReason::KeyModalOpen, |s| {
    s.key_modal_open = true;
});

refusal_case!(refusal_dialog_open, RefusalReason::DialogOpen, |s| {
    s.wp4.report_open = true;
});

#[test]
fn refusal_every_drag_kind() {
    type RefusalSetup = (&'static str, Box<dyn Fn(&mut AppState)>);
    let cases: Vec<RefusalSetup> = vec![
        (
            "chrome slider",
            Box::new(|s: &mut AppState| s.chrome.slider_drag = Some(("volume".into(), 0.5))),
        ),
        (
            "mini seek",
            Box::new(|s: &mut AppState| s.chrome.mini_dragging_seek = true),
        ),
        (
            "music seek",
            Box::new(|s: &mut AppState| s.media.music_seek_dragging = true),
        ),
        (
            "music volume",
            Box::new(|s: &mut AppState| s.media.music_volume_dragging = true),
        ),
        (
            "achievement slider",
            Box::new(|s: &mut AppState| s.wp4.achievement_slider_dragging = true),
        ),
        (
            "downloads queue",
            Box::new(|s: &mut AppState| s.downloads.queue_reorder.start(0)),
        ),
    ];
    for (name, apply) in cases {
        let mut s = host_data();
        apply(&mut s);
        assert_eq!(
            refusal_reason(&s),
            Some(RefusalReason::DragInProgress),
            "{name}"
        );
    }
}

#[test]
fn reload_refusal_is_the_palette_rows_detail_and_host_failure_is_shown_within_ten_seconds() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new()));
    install_recording(&mut s, &rec);
    let mut rt = mount(s, (1280, 720));
    rt.update(|s, tx| {
        s.open_palette(tx);
        s.palette_query.text = "reload".into();
        s.palette_query.sync_invariants();
    });
    exo_kit::proof::settle(&mut rt);
    rt.update(|s, _| {
        s.props_launch_opts.text = "-windowed".into();
    });
    let (x, y) = rt
        .find("command-palette-pal-action-reload-interface")
        .expect("reload row");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    exo_kit::proof::settle(&mut rt);
    assert!(rt.state.palette_open);
    let detail = rt
        .state
        .palette_results()
        .into_iter()
        .find(|i| i.id == "pal-action-reload-interface")
        .and_then(|i| i.detail)
        .expect("row detail");
    assert!(detail.contains("launch options"), "{detail}");

    rt.update(|s, tx| {
        s.props_launch_opts.text.clear();
        s.close_palette();
        s.tick_ui(5.0, tx);
        crate::handover::record_reload_failure(s, "The new interface could not show its window.");
        s.open_palette(tx);
        s.palette_query.text = "reload".into();
        s.palette_query.sync_invariants();
    });
    exo_kit::proof::settle(&mut rt);
    let detail = rt
        .state
        .palette_results()
        .into_iter()
        .find(|i| i.id == "pal-action-reload-interface")
        .and_then(|i| i.detail)
        .expect("failure detail");
    assert_eq!(detail, "The new interface could not show its window.");

    rt.update(|s, tx| {
        s.close_palette();
        s.tick_ui(16.0, tx);
        s.palette_query.text = "reload".into();
        s.palette_query.sync_invariants();
        s.open_palette(tx);
        s.palette_query.text = "reload".into();
        s.palette_query.sync_invariants();
    });
    exo_kit::proof::settle(&mut rt);
    let detail = rt
        .state
        .palette_results()
        .into_iter()
        .find(|i| i.id == "pal-action-reload-interface")
        .and_then(|i| i.detail)
        .expect("default detail");
    assert_eq!(detail, "Swap in a fresh interface and stay where you are");
}

#[test]
fn old_side_refuses_at_the_last_moment_when_something_changed_during_warmup() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new()));
    install_recording(&mut s, &rec);
    s.handover.yield_requested.set(true);
    s.props_launch_opts.text = "-fullscreen".into();
    poll_handover(&mut s);
    let ack = sent_method(&s, "ui.handoverAck").expect("ack sent");
    assert_eq!(ack["step"], "yield-refused");
    assert!(rec.borrow().calls.is_empty());
    assert!(s.window_visible);
}

#[test]
fn a_window_that_took_over_yields_like_any_other_on_the_next_reload() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(
        RecordingHandoverWindow::new().held(held_spec()),
    ));
    install_recording(&mut s, &rec);
    s.handover.take_over = true;
    s.handover.pending_window = Some(held_spec());
    s.handover.show_requested.set(true);
    poll_handover(&mut s);
    assert!(s.handover.activated);
    s.chrome.window_focused = true;
    s.handover.yield_pid.set(77);
    s.handover.yield_requested.set(true);
    poll_handover(&mut s);
    assert_eq!(rec.borrow().call_count("allow:77"), 1);
    assert_eq!(sent_count(&s, "ui.handoverAck"), 2);
    s.handover.swap_requested.set(true);
    poll_handover(&mut s);
    assert!(rec.borrow().retired);
}
#[test]
fn old_side_stays_until_the_swap_and_then_retires_with_non_quit_cleanup() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new()));
    install_recording(&mut s, &rec);
    s.handover.yield_requested.set(true);
    poll_handover(&mut s);
    let ack = sent_method(&s, "ui.handoverAck").expect("ack sent");
    assert_eq!(ack["step"], "yield");
    assert!(s.window_visible);
    assert!(!rec.borrow().retired);
    s.open_web_surface(crate::web_host::WebSurfaceKind::SpotifyPlayer);
    assert!(s.web_host.is_open());
    s.handover.swap_requested.set(true);
    poll_handover(&mut s);
    assert!(rec.borrow().retired);
    assert_eq!(rec.borrow().call_count("retire"), 1);
    assert!(!s.window_visible);
    assert!(!s.web_host.is_open());
    assert_eq!(s.handover.tray_events, vec!["remove"]);
    assert_eq!(s.handover.cleanup_events, vec!["clip", "web", "tray"]);
}

#[test]
fn a_window_that_is_not_open_fails_every_operation() {
    let mut window = Unopened::default();
    assert!(!window.is_drawing());
    for op in [
        WindowOp::Reveal(false),
        WindowOp::Finish(true),
        WindowOp::Allow(7),
        WindowOp::Retire,
    ] {
        window.start(op);
        let (done, result) = window.take_done().expect("answered");
        assert_eq!(done, op);
        assert!(result.is_err());
    }
    assert!(window.take_done().is_none());
}

#[test]
fn recording_window_answers_every_operation() {
    let spec = held_spec();
    assert!(
        !RecordingHandoverWindow::new()
            .unsupported()
            .holds_supported()
    );
    let mut w = RecordingHandoverWindow::new().held(spec.clone());
    assert!(w.holds_supported());
    assert!(w.is_drawing());
    assert!(!w.visible, "held window is cloaked until reveal");
    w.start(WindowOp::Reveal(false));
    assert_eq!(w.take_done(), Some((WindowOp::Reveal(false), Ok(()))));
    assert!(w.visible && !w.listed && !w.focused);
    w.start(WindowOp::Finish(true));
    assert_eq!(w.take_done(), Some((WindowOp::Finish(true), Ok(()))));
    assert!(w.listed && w.focused);
    w.start(WindowOp::Retire);
    assert_eq!(w.take_done(), Some((WindowOp::Retire, Ok(()))));
    assert!(w.retired && !w.visible && !w.is_drawing());
    assert_eq!(w.calls, vec!["reveal:false", "finish:true", "retire"]);

    let mut w = RecordingHandoverWindow::new()
        .held(spec)
        .failing("reveal:false", "cannot reveal");
    w.start(WindowOp::Reveal(false));
    assert_eq!(
        w.take_done(),
        Some((WindowOp::Reveal(false), Err("cannot reveal".into())))
    );
    assert!(!w.visible);
}

#[test]
fn reveal_failure_tells_host_and_retires_new_window() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(
        RecordingHandoverWindow::new()
            .held(held_spec())
            .failing("reveal:false", "could not show"),
    ));
    install_recording(&mut s, &rec);
    s.handover.take_over = true;
    s.handover.pending_window = Some(held_spec());
    s.handover.show_requested.set(true);
    assert!(poll_handover(&mut s));
    assert!(s.handover.show_failed.get());
    assert!(!s.handover.activated);
    assert_eq!(s.handover.window_error.as_deref(), Some("could not show"));
    assert!(rec.borrow().retired);
    assert_eq!(rec.borrow().calls, vec!["reveal:false", "retire"]);
    let ack = sent_method(&s, "ui.handoverAck").expect("ack sent");
    assert_eq!(ack["step"], "show-failed");
    assert!(s.handover.tray_events.is_empty());
}

#[test]
fn hidden_or_minimized_handover_reveal_shows_nothing_and_needs_no_second_step() {
    for (hidden, minimized) in [(true, false), (false, true)] {
        let mut spec = held_spec();
        spec.hidden_to_tray = hidden;
        spec.minimized = minimized;
        spec.window_visible = true;
        assert!(!spec.paired());
        let mut s = host_data();
        let rec = Rc::new(RefCell::new(
            RecordingHandoverWindow::new().held(spec.clone()),
        ));
        install_recording(&mut s, &rec);
        s.handover.take_over = true;
        s.handover.take_focus_on_activate = true;
        s.handover.pending_window = Some(spec);
        s.handover.show_requested.set(true);
        poll_handover(&mut s);
        assert_eq!(rec.borrow().calls, vec!["reveal:false"]);
        assert!(
            !rec.borrow().visible,
            "hidden={hidden} minimized={minimized}"
        );
        assert!(!rec.borrow().focused);
        assert_eq!(rec.borrow().listed, minimized);
        assert!(s.handover.activated);
        assert!(!s.window_visible);
        assert_eq!(s.window_hidden_to_tray, hidden);
        let ack = sent_method(&s, "ui.handoverAck").expect("show ack");
        assert_eq!(ack["step"], "show");
    }
}

#[test]
fn snapshot_round_trip_keeps_window_state_and_held_window_spec() {
    let mut s = host_data();
    s.window_visible = true;
    s.window_hidden_to_tray = true;
    s.chrome.window_maximized = true;
    s.handover.window_placement = Some(WindowPlacement {
        position: (100, 120),
        content_position: (108, 151),
        content_size: (1600, 900),
        scale: 1.25,
        maximized: false,
        minimized: false,
        full_screen: true,
        restore: None,
        display: None,
        work_area: None,
    });
    let rt = mount(s, (1280, 720));
    let snapshot = capture_view(&rt.state, &rt);
    assert!(snapshot.window_visible);
    assert!(snapshot.hidden_to_tray);
    assert!(snapshot.maximized);
    assert!(snapshot.full_screen);
    assert!(!snapshot.minimized);
    let parsed = ViewSnapshot::parse(&snapshot.to_json()).expect("round trip");
    assert_eq!(parsed, snapshot);
    let mut fresh = host_data();
    parsed.apply_to_state(&mut fresh);
    assert!(fresh.window_visible);
    assert!(fresh.window_hidden_to_tray);
    assert!(fresh.chrome.window_maximized);
    assert!(fresh.media.music_fullscreen);
    let spec = fresh.handover.pending_window.clone().expect("held spec");
    assert!(spec.hidden_to_tray);
    assert!(spec.maximized);
    assert!(spec.full_screen);
    assert!(!spec.reveals_on_screen());
    assert_eq!(spec.placement.map(|p| p.position), Some((100, 120)));

    let mut s = host_data();
    s.window_hidden_to_tray = false;
    s.chrome.window_maximized = true;
    s.media.music_fullscreen = false;
    s.handover.window_placement = Some(WindowPlacement {
        position: (100, 120),
        content_position: (108, 151),
        content_size: (1600, 900),
        scale: 1.25,
        maximized: false,
        minimized: true,
        full_screen: false,
        restore: None,
        display: None,
        work_area: None,
    });
    let rt = mount(s, (1280, 720));
    let snapshot = capture_view(&rt.state, &rt);
    assert!(snapshot.minimized);
    assert!(!snapshot.hidden_to_tray);
    let parsed = ViewSnapshot::parse(&snapshot.to_json()).expect("round trip");
    assert_eq!(parsed, snapshot);
}

#[test]
fn reload_interface_answers_in_place_without_asking_host_when_toolkit_unsupported() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new().unsupported()));
    install_recording(&mut s, &rec);
    let mut rt = mount(s, (1280, 720));
    rt.update(|s, tx| {
        s.open_palette(tx);
        s.palette_query.text = "reload".into();
        s.palette_query.sync_invariants();
    });
    exo_kit::proof::settle(&mut rt);
    let (x, y) = rt
        .find("command-palette-pal-action-reload-interface")
        .expect("reload row");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    exo_kit::proof::settle(&mut rt);
    assert!(rt.state.palette_open, "palette stays on the reload row");
    assert!(!rt.state.handover.reload_requested);
    assert!(rt.state.answers.get("palette-reload-interface").is_none());
    let item = rt
        .state
        .palette_results()
        .into_iter()
        .find(|i| i.id == "pal-action-reload-interface")
        .expect("reload row");
    assert_eq!(
        item.detail.as_deref(),
        Some(RELOAD_NEEDS_NEW_WINDOW_TOOLKIT)
    );
    assert!(rt.state.handover.sent.borrow().is_empty());
}

#[test]
fn reload_interface_asks_host_when_recording_window_supports_held_mode() {
    let mut s = host_data();
    let rec = Rc::new(RefCell::new(RecordingHandoverWindow::new()));
    install_recording(&mut s, &rec);
    let mut rt = mount(s, (1280, 720));
    rt.update(|s, tx| {
        s.open_palette(tx);
        s.palette_query.text = "reload".into();
        s.palette_query.sync_invariants();
    });
    exo_kit::proof::settle(&mut rt);
    let (x, y) = rt
        .find("command-palette-pal-action-reload-interface")
        .expect("reload row");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    exo_kit::proof::settle(&mut rt);
    assert!(!rt.state.palette_open);
    assert!(rt.state.handover.reload_requested);
}
