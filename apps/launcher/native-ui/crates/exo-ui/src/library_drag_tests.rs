use super::view;
use crate::state::AppState;
use exo_kit::proof::Proof;
use exo_rpc::Game;
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};
use tear_pbt::prelude::*;

const ITEMS: [&str; 3] = ["drag-a", "drag-b", "drag-c"];

#[derive(Clone, Copy, Debug)]
enum Rows {
    Games,
    Folders,
}

impl Rows {
    fn key(self, i: usize) -> String {
        let prefix = match self {
            Self::Games => "tile",
            Self::Folders => "folder-row",
        };
        format!("{prefix}-{}", ITEMS[i])
    }

    fn order(self, s: &AppState) -> Vec<String> {
        match self {
            Self::Games => s.pinned_games(),
            Self::Folders => s.library_folders().into_iter().map(|f| f.id).collect(),
        }
    }
}

fn library(scale: f32) -> Runtime<AppState> {
    library_with_pins(scale, ITEMS.len())
}

fn library_with_pins(scale: f32, pin_count: usize) -> Runtime<AppState> {
    let size = (800.0, 980.0);
    let mut s = AppState::with_demo_games();
    s.chrome.top_bar_width = size.0;
    s.chrome.window_height = size.1;
    let pins: Vec<_> = ITEMS
        .map(str::to_string)
        .into_iter()
        .chain((0..pin_count - ITEMS.len()).map(|i| format!("drag-extra-{i:02}")))
        .collect();
    s.games = pins
        .iter()
        .cloned()
        .chain(["ordinary-game".into(), "ordinary-z".into()])
        .map(|id| Game {
            title: id.clone(),
            id,
            installed: true,
            owned: true,
            ..Game::default()
        })
        .collect();
    s.selected_game_id = Some("ordinary-game".into());
    s.settings.ui_prefs.insert(
        crate::library_state::FAVORITES_PREF.into(),
        serde_json::json!(pins),
    );
    s.settings.ui_prefs.insert(
        crate::library_state::FOLDERS_PREF.into(),
        serde_json::json!(ITEMS.map(|id| serde_json::json!({
            "id": id, "name": id, "collapsed": true, "gameIds": []
        }))),
    );
    s.open_all_games();
    s.lib.grouped = true;
    s.bump_library_revision();
    let mut rt = Proof::runtime(s, |s, cx| view(s, cx.env().scale), size, scale);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt.settle_all();
    rt
}

fn geometry(rt: &Runtime<AppState>, key: &str) -> ([f32; 4], f32) {
    rt.presented(key)
        .unwrap_or_else(|| panic!("{key} is not rendered"))
}

fn center(rt: &Runtime<AppState>, key: &str) -> f32 {
    let ([_, y, _, h], _) = geometry(rt, key);
    y + h * 0.5
}

fn draw(rt: &mut Runtime<AppState>, interval: f64) {
    rt.frame(interval);
    rt.settle_all();
}

fn leave_opened_page(rt: &mut Runtime<AppState>) {
    if rt.presented("gp2-page").is_some() {
        rt.try_click("gp2-back").unwrap();
        draw(rt, 0.5);
    }
}

fn assert_order(rt: &Runtime<AppState>, rows: Rows, order: [usize; 3]) {
    assert_eq!(
        rows.order(&rt.state),
        order.map(|i| ITEMS[i]),
        "{rows:?} saved order"
    );
    assert!(
        order
            .windows(2)
            .all(|pair| { center(rt, &rows.key(pair[0])) < center(rt, &rows.key(pair[1])) }),
        "{rows:?} rendered order: {order:?}"
    );
}

fn assert_activated(rt: &Runtime<AppState>, rows: Rows, i: usize, activated: bool) {
    let key = rows.key(i);
    match rows {
        Rows::Games => {
            assert_eq!(
                rt.state.selected_game_id.as_deref() == Some(ITEMS[i]),
                activated
            );
            let selected = rt.elements().into_iter().any(|e| {
                e.key.as_deref() == Some("play-selected")
                    && e.path.split('/').any(|part| part == key)
                    && e.opacity > 0.99
            });
            assert_eq!(selected, activated, "{key} shows its selected row action");
        }
        Rows::Folders => {
            let row = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(&key))
                .expect("rendered folder");
            let label = row.label.expect("folder accessibility label");
            assert!(
                label.ends_with(if activated {
                    ", expanded"
                } else {
                    ", collapsed"
                }),
                "{label}"
            );
        }
    }
}

fn assert_no_drag(rt: &Runtime<AppState>, key: &str) {
    assert_eq!(
        geometry(rt, key).1,
        1.0,
        "{key} must stay opaque before drag intent"
    );
    assert!(
        rt.state.lib.drag.target.is_none(),
        "{key} must have no pre-intent target"
    );
}

fn jitter_click(rt: &mut Runtime<AppState>, rows: Rows, dy: i32) {
    let key = rows.key(0);
    let ([left, _, _, _], _) = geometry(rt, &key);
    let (x, y) = (left + 60.0, center(rt, &key));
    rt.pointer_down(x, y);
    draw(rt, 0.01);
    assert_no_drag(rt, &key);
    rt.pointer_move(x, y + dy as f32);
    draw(rt, 0.01);
    assert_no_drag(rt, &key);
    rt.pointer_up(x, y + dy as f32);
    draw(rt, 0.50);
    leave_opened_page(rt);
    assert_order(rt, rows, [0, 1, 2]);
}

#[test]
fn clicks_with_zero_to_nine_points_of_jitter_keep_both_rendered_orders() {
    let mut rt = library(1.0);
    for dy in -9..=9 {
        for rows in [Rows::Games, Rows::Folders] {
            jitter_click(&mut rt, rows, dy);
            if dy == -9 {
                assert_activated(&rt, rows, 0, true);
            }
        }
    }
    let (x, y) = rt.find("all-games-groups").expect("All games button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(&mut rt, 0.5);
    let key = "grid-tile-drag-a";
    let (x, y) = rt.find(key).expect("rendered grid tile");
    rt.pointer_down(x, y);
    rt.pointer_move(x, y + 9.0);
    draw(&mut rt, 0.01);
    assert_no_drag(&rt, key);
    rt.pointer_up(x, y + 9.0);
    draw(&mut rt, 0.5);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("drag-a"));
    assert!(rt.presented("gp2-page").is_some());
    assert_eq!(Rows::Games.order(&rt.state), ITEMS);
    rt.try_click("gp2-back").unwrap();
    draw(&mut rt, 0.5);
    rt.try_click("all-games-groups").unwrap();
    draw(&mut rt, 0.5);
    assert_order(&rt, Rows::Games, [0, 1, 2]);
}

#[tear_pbt::test(runs = 24)]
fn library_jitter_sequences_keep_visible_and_saved_order() {
    property(
        r#gen::vec(r#gen::constant_from([0, 1, -3, 5, -6, 8, -9, 9]), 1..=5),
        |_, jitter| {
            let mut rt = library(1.5);
            for dy in jitter {
                jitter_click(&mut rt, Rows::Games, dy);
                jitter_click(&mut rt, Rows::Folders, -dy);
            }
        },
    )
    .check();
}

#[test]
fn a_slow_small_drag_stays_a_click_until_ten_points_even_after_a_hold() {
    let mut rt = library(1.0);
    for rows in [Rows::Games, Rows::Folders] {
        let key = rows.key(0);
        let (x, y) = rt.find(&key).expect("rendered row");
        rt.pointer_down(x, y);
        draw(&mut rt, 0.24);
        assert_no_drag(&rt, &key);
        for dy in [2.0, 5.0, 9.0] {
            rt.pointer_move(x, y + dy);
            draw(&mut rt, 0.25);
            assert_no_drag(&rt, &key);
        }
        rt.pointer_up(x, y + 9.0);
        draw(&mut rt, 0.50);
        leave_opened_page(&mut rt);
        assert_order(&rt, rows, [0, 1, 2]);

        rt.pointer_down(x, y);
        draw(&mut rt, 0.24);
        rt.pointer_move(x, y + 10.0);
        draw(&mut rt, 0.02);
        assert!(
            geometry(&rt, &key).1 < 1.0,
            "{rows:?} should drag at ten logical points"
        );
        assert!(rt.state.lib.drag.target.is_none());
        rt.pointer_up(x, y + 10.0);
        draw(&mut rt, 0.50);
        assert_order(&rt, rows, [0, 1, 2]);
    }
}

#[test]
fn subthreshold_touch_activates_the_original_row_once() {
    for rows in [Rows::Games, Rows::Folders] {
        for (dy, end, activates) in [
            (0.0, TouchPhase::Ended, true),
            (9.0, TouchPhase::Ended, true),
            (10.0, TouchPhase::Ended, false),
            (9.0, TouchPhase::Cancelled, false),
            (10.0, TouchPhase::Cancelled, false),
        ] {
            let mut rt = library(1.0);
            let key = rows.key(0);
            let (x, y) = rt.find(&key).expect("rendered row");
            let revision = rt.state.library_revision;

            rt.touch(1, TouchPhase::Started, x, y, 0.01);
            rt.touch(1, TouchPhase::Moved, x, y + dy, 0.03);
            draw(&mut rt, 0.03);
            if dy == 10.0 {
                assert!(geometry(&rt, &key).1 < 1.0, "{rows:?} starts a drag");
                // Returning inside tap distance cannot turn a real drag back into a tap.
                rt.touch(1, TouchPhase::Moved, x, y + 3.0, 0.04);
            } else {
                assert_no_drag(&rt, &key);
            }
            let release_y = if dy == 10.0 { y + 3.0 } else { y + dy };
            rt.touch(1, end, x, release_y, 0.06);
            draw(&mut rt, 0.5);
            if rt.presented("gp2-page").is_some() {
                assert!(matches!(rows, Rows::Games) && activates);
                leave_opened_page(&mut rt);
            }

            assert_activated(&rt, rows, 0, activates);
            assert_order(&rt, rows, [0, 1, 2]);
            let expected_saves = usize::from(activates && matches!(rows, Rows::Folders));
            assert_eq!(rt.state.library_revision, revision + expected_saves as u64);
            assert!(rt.state.lib.drag.payload.is_none());
        }
    }
}

#[test]
fn alt_arrows_reorder_the_focused_row_after_a_pointer_gesture() {
    for rows in [Rows::Games, Rows::Folders] {
        let mut rt = library(1.0);
        jitter_click(&mut rt, rows, 9);
        let key = rows.key(1);
        let (x, y) = rt.find(&key).expect("rendered row");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        draw(&mut rt, 0.5);
        leave_opened_page(&mut rt);
        assert_activated(&rt, rows, 1, true);

        rt.pointer_down(x, y);
        rt.pointer_move(x, y + 10.0);
        draw(&mut rt, 0.02);
        assert!(geometry(&rt, &key).1 < 1.0, "{rows:?} starts a drag");
        rt.pointer_up(x, y + 10.0);
        draw(&mut rt, 0.5);
        assert_order(&rt, rows, [0, 1, 2]);

        for (key, order) in [(Key::Up, [1, 0, 2]), (Key::Down, [0, 1, 2])] {
            rt.key(KeyEvent {
                key,
                mods: Mods {
                    alt: true,
                    ..Mods::default()
                },
            });
            draw(&mut rt, 0.5);
            assert_order(&rt, rows, order);
            assert_eq!(rt.presented_focus_key(), Some(rows.key(1).as_str()));
        }
    }
}

#[test]
fn alt_arrows_leave_search_in_charge_after_focusing_a_folder_or_pin() {
    for folder in [None, Some(0), Some(1), Some(2)] {
        let mut rt = library(1.0);
        let start = folder.map_or_else(|| Rows::Games.key(1), |i| Rows::Folders.key(i));
        rt.update(|s, tx| {
            s.lib.focused_folder_id = folder.map(|i| ITEMS[i].to_owned());
            s.selected_game_id = Some(ITEMS[1].into());
            tx.focus(start.clone(), true);
        });
        draw(&mut rt, 0.1);
        assert_eq!(rt.presented_focus_key(), Some(start.as_str()));
        rt.key(KeyEvent {
            key: Key::Command('f'),
            mods: Mods {
                ctrl: true,
                cmd: true,
                ..Mods::default()
            },
        });
        draw(&mut rt, 0.1);
        assert_eq!(rt.presented_focus_key(), Some("library-search-input"));
        for key in [Key::Up, Key::Down] {
            rt.key(KeyEvent {
                key,
                mods: Mods {
                    alt: true,
                    ..Mods::default()
                },
            });
            draw(&mut rt, 0.1);
            assert_eq!(rt.presented_focus_key(), Some("library-search-input"));
            for rows in [Rows::Games, Rows::Folders] {
                assert_eq!(rows.order(&rt.state), ITEMS);
            }
        }
    }
}

#[test]
fn drag_reads_cached_geometry_in_linear_work_and_uses_the_scrolled_neighbor() {
    let mut measurements = Vec::new();
    for pin_count in [16, 32, 64] {
        let mut rt = library_with_pins(1.0, pin_count);
        let (x, y) = rt.find("tile-drag-a").expect("first pinned row");
        let drag_y = center(&rt, "tile-drag-b") + 4.0;
        let bindings = rt.state.lib.drag_geometry.borrow().bindings;

        rt.pointer_down(x, y);
        rt.state.lib.drag_geometry.borrow().reads.set(0);
        rt.pointer_move(x, drag_y);
        draw(&mut rt, 0.02);
        assert!(rt.presented("library-drop-after-drag-b").is_some());
        let first_move = rt.state.lib.drag_geometry.borrow().reads.get();
        assert!(first_move > 0 && first_move <= 4 * pin_count + 12);
        measurements.push(first_move);

        rt.update(|_: &mut AppState, tx| {
            tx.scroll_to_instant("library-list", 0.0, 3.0 * exo_kit::ROW_H);
        });
        draw(&mut rt, 0.5);
        let neighbor = "drag-extra-01";
        assert!((center(&rt, &format!("tile-{neighbor}")) + 4.0 - drag_y).abs() < 0.5);
        rt.pointer_move(x, drag_y + 1.0);
        draw(&mut rt, 0.02);
        assert!(
            rt.presented(&format!("library-drop-after-{neighbor}"))
                .is_some()
        );
        assert_eq!(rt.state.lib.drag_geometry.borrow().bindings, bindings);

        rt.pointer_up(x, drag_y + 1.0);
        draw(&mut rt, 0.5);
        let order = rt.state.pinned_games();
        assert_eq!(
            &order[..6],
            &[
                "drag-b",
                "drag-c",
                "drag-extra-00",
                neighbor,
                "drag-a",
                "drag-extra-02"
            ]
        );
    }
    for work in measurements.windows(2) {
        assert!(
            work[1] <= 2 * work[0],
            "geometry reads per drag Move: {measurements:?}"
        );
    }
}
#[test]
fn crossing_one_rendered_midpoint_moves_one_slot_at_each_dpi() {
    for scale in [1.0, 1.5, 2.0] {
        for rows in [Rows::Games, Rows::Folders] {
            for (step, release_side) in [(-1.0_f32, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                let mut rt = library(scale);
                let source = rows.key(1);
                let neighbor = if step > 0.0 { 2 } else { 0 };
                let ([left, _, _, _], _) = geometry(&rt, &source);
                // Grab away from the centre: the target follows the row, not the pointer.
                let (x, y) = (left + 60.0, center(&rt, &source) + 19.0);
                let boundary = center(&rt, &rows.key(neighbor)) + 19.0;
                let edge = if step > 0.0 { "after" } else { "before" };
                let marker = format!("library-drop-{edge}-{}", ITEMS[neighbor]);
                let one_pixel = 1.0 / scale;

                rt.pointer_down(x, y);
                draw(&mut rt, 0.01);
                rt.pointer_move(x, boundary - step * one_pixel);
                draw(&mut rt, 0.02);
                assert!(
                    rt.presented(&marker).is_none(),
                    "{rows:?} {scale}x before midpoint"
                );
                rt.pointer_move(x, boundary);
                draw(&mut rt, 0.02);
                assert!(
                    rt.presented(&marker).is_none(),
                    "{rows:?} {scale}x at midpoint"
                );
                rt.pointer_move(x, boundary + step * one_pixel);
                draw(&mut rt, 0.02);
                assert!(
                    rt.presented(&marker).is_some(),
                    "{rows:?} {scale}x beyond midpoint"
                );
                for jitter in [0.0, -1.0, 1.0, -1.0, 1.0] {
                    rt.pointer_move(x, boundary + step * jitter * one_pixel);
                    draw(&mut rt, 0.02);
                    assert!(
                        rt.presented(&marker).is_some(),
                        "{rows:?} {scale}x reverse travel: {jitter} pixels"
                    );
                }
                assert_order(&rt, rows, [0, 1, 2]);

                rt.pointer_up(x, boundary + step * release_side * one_pixel);
                draw(&mut rt, 0.50);
                let mut swapped = [0, 1, 2];
                swapped.swap(1, neighbor);
                assert_order(&rt, rows, swapped);
                assert!(rt.presented(&marker).is_none());
            }
        }
    }
}

#[tear_pbt::test(runs = 24)]
fn accepted_drop_survives_physical_pixel_jitter_until_deliberate_reversal() {
    property(
        r#gen::vec(r#gen::constant_from([-1.0_f32, 0.0, 1.0]), 1..=6),
        |_, jitter| {
            for rows in [Rows::Games, Rows::Folders] {
                let scale = 1.5;
                let mut rt = library(scale);
                let (x, y) = rt.find(&rows.key(0)).expect("source row");
                let boundary = center(&rt, &rows.key(1));
                let marker = "library-drop-after-drag-b";

                rt.pointer_down(x, y);
                rt.pointer_move(x, boundary + 1.0 / scale);
                draw(&mut rt, 0.02);
                assert!(rt.presented(marker).is_some(), "{rows:?} accepts a slot");
                for offset in &jitter {
                    rt.pointer_move(x, boundary + offset / scale);
                    draw(&mut rt, 0.02);
                    assert!(
                        rt.presented(marker).is_some(),
                        "{rows:?} retains its accepted slot"
                    );
                }
                rt.pointer_move(x, boundary - 4.0);
                draw(&mut rt, 0.02);
                assert!(
                    rt.presented(marker).is_none(),
                    "{rows:?} clears past the band"
                );
                rt.pointer_up(x, boundary - 4.0);
                draw(&mut rt, 0.5);
                assert_order(&rt, rows, [0, 1, 2]);
            }
        },
    )
    .check();
}

#[test]
fn returning_to_the_source_slot_clears_the_target_and_does_not_save() {
    let mut rt = library(1.0);
    for rows in [Rows::Games, Rows::Folders] {
        let key = rows.key(0);
        let (x, y) = rt.find(&key).expect("rendered row");
        let neighbor = center(&rt, &rows.key(1));
        let marker = "library-drop-after-drag-b";
        let revision = rt.state.library_revision;
        let prefs = rt.state.settings.ui_prefs.clone();
        rt.pointer_down(x, y);
        rt.pointer_move(x, neighbor + 5.0);
        draw(&mut rt, 0.02);
        assert!(rt.presented(marker).is_some(), "{rows:?} began a real drag");
        rt.pointer_move(x, neighbor - 4.0);
        draw(&mut rt, 0.02);
        assert!(rt.presented(marker).is_none());
        assert!(rt.state.lib.drag.target.is_none());
        rt.pointer_up(x, neighbor - 4.0);
        draw(&mut rt, 0.50);
        assert_order(&rt, rows, [0, 1, 2]);
        assert_eq!(
            rt.state.library_revision, revision,
            "{rows:?} no reorder save"
        );
        assert_eq!(rt.state.settings.ui_prefs, prefs);
    }
}

#[test]
fn a_game_can_still_be_dragged_into_and_out_of_an_expanded_folder() {
    let mut rt = library(1.5);
    let folder_key = Rows::Folders.key(1);
    let (fx, fy) = rt.find(&folder_key).expect("folder row");
    rt.pointer_down(fx, fy);
    rt.pointer_up(fx, fy);
    draw(&mut rt, 0.50);

    let key = "tile-ordinary-game";
    let (x, y) = rt.find(key).expect("game outside the folder");
    rt.pointer_down(x, y);
    rt.pointer_move(x, fy);
    draw(&mut rt, 0.05);
    rt.pointer_up(x, fy);
    draw(&mut rt, 0.50);
    assert_eq!(
        rt.state.folder_for_game("ordinary-game").as_deref(),
        Some("drag-b")
    );
    let (x, y) = rt.find(key).expect("game visible inside the folder");
    let next_folder = center(&rt, &Rows::Folders.key(2));
    assert!(fy < y && y < next_folder);

    let out_of_folder = center(&rt, "tile-ordinary-z");
    rt.pointer_down(x, y);
    rt.pointer_move(x, out_of_folder);
    draw(&mut rt, 0.05);
    rt.pointer_up(x, out_of_folder);
    draw(&mut rt, 0.50);
    assert!(rt.state.folder_for_game("ordinary-game").is_none());
    assert!(center(&rt, key) > center(&rt, &Rows::Folders.key(2)));
}
