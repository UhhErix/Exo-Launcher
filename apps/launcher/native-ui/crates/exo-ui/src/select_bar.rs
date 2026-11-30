use crate::library_state::format_bytes_short;
use crate::state::{AppState, InputMode};
use exo_kit::{
    Btn, CONTROL_GAP, FG, Ground, MOTION_IN, Material, MenuAnchor, MenuEntry, MenuItem,
    PENDING_BAR_H, RADIUS_PILL, bad, context_menu_layers, hairline_strong, icon_eye, icon_eye_off,
    icon_folder, icon_folder_plus, icon_trash, material, popover_transition_for, type_control,
};
use rune::{Align, El, Side, Tx, el, row, text};
use std::rc::Rc;

pub fn select_bar_overlay(s: &AppState) -> Vec<El> {
    if !s.lib.selecting || !s.library_all_games || s.open_game_id.is_some() {
        return Vec::new();
    }
    let (picked_games, total) = s.picked_visible_games();
    let count = picked_games.len();
    let hidden_view = s.library_show_hidden;
    let removable = count > 0
        && picked_games
            .iter()
            .all(|g| g.installed && !g.can_stop && !g.is_running);
    let all_local = count > 0 && picked_games.iter().all(|g| g.store == "local");
    let action_label = if all_local {
        "Remove games"
    } else {
        "Uninstall games"
    };
    let freed: u64 = picked_games.iter().filter_map(|g| g.size_bytes).sum();
    let question = if all_local {
        format!(
            "Remove {count} {} from Library? Files stay on this PC.",
            if count == 1 { "game" } else { "games" }
        )
    } else if freed > 0 {
        format!(
            "Uninstall {count} {} and free {}?",
            if count == 1 { "game" } else { "games" },
            format_bytes_short(freed)
        )
    } else {
        format!(
            "Uninstall {count} {}?",
            if count == 1 { "game" } else { "games" }
        )
    };

    let count_label = if count > 0 {
        format!("{count} selected")
    } else {
        "Select games".to_string()
    };

    let hide_icon = if hidden_view {
        icon_eye(15.0, FG)
    } else {
        icon_eye_off(15.0, FG)
    };
    let hide_btn = Btn::quiet(
        "select-bar-hide",
        if hidden_view {
            "Unhide games"
        } else {
            "Hide games"
        },
    )
    .icon(hide_icon)
    .ground(Ground::Glass)
    .disabled(count == 0)
    .on_press(|s: &mut AppState| s.bulk_hide_picked());

    let mut bar = material(
        row()
            .key("library-select-bar")
            .role("toolbar")
            .label("Selected games")
            .h(PENDING_BAR_H)
            .pl(20.0)
            .pr(9.0)
            .gap(CONTROL_GAP)
            .center_y()
            .motion(MOTION_IN)
            .transition(popover_transition_for(Side::Top, Align::Center))
            .child(
                row()
                    .min_w(96.0)
                    .mr(14.0)
                    .gap(8.0)
                    .center_y()
                    .children((count > 0).then(|| {
                        el().size(6.0, 6.0)
                            .radius(RADIUS_PILL)
                            .fill(FG)
                            .a11y_hidden()
                    }))
                    .child(
                        text(count_label)
                            .role("status")
                            .font(type_control())
                            .color(FG),
                    ),
            )
            .child(hide_btn),
        Material::Smoke,
        Ground::Void,
    );

    if !hidden_view {
        let folder_btn = Btn::quiet("select-bar-folder", "Add to folder")
            .icon(icon_folder(15.0, FG))
            .ground(Ground::Glass)
            .disabled(count == 0)
            .expanded(s.lib.select_folder_menu_open)
            .on_press(|s: &mut AppState| {
                s.lib.select_folder_menu_open = !s.lib.select_folder_menu_open;
            });
        bar = bar.child(folder_btn);
    }

    if removable {
        const CONFIRM_KEY: &str = "select-bar-uninstall";
        let armed = s.is_confirm_armed(CONFIRM_KEY);
        let btn_label = if armed {
            question
        } else {
            action_label.to_string()
        };
        let btn = Btn::destructive("select-bar-uninstall", btn_label)
            .icon(icon_trash(15.0, bad()))
            .ground(Ground::Glass)
            .on_press_tx(|s: &mut AppState, tx| {
                if s.is_confirm_armed(CONFIRM_KEY) {
                    s.disarm_confirm();
                    s.bulk_uninstall_picked();
                } else {
                    s.arm_confirm_key(CONFIRM_KEY, tx);
                }
            });
        bar = bar.child(btn);
    }

    let rule = el()
        .w(1.0)
        .h(20.0)
        .mx(4.0)
        .fill(hairline_strong())
        .a11y_hidden();
    let all_or_clear = if count < total {
        Btn::quiet("select-bar-all", "Select all games")
            .ground(Ground::Glass)
            .on_press(|s: &mut AppState| s.pick_all_visible())
    } else {
        Btn::quiet("select-bar-clear", "Clear selection")
            .ground(Ground::Glass)
            .on_press(|s: &mut AppState| {
                s.lib.picked.clear();
                s.lib.pick_anchor = None;
            })
    };
    let done_btn = Btn::primary("select-bar-done", "Done selecting")
        .on_press(|s: &mut AppState| s.exit_select_mode());

    bar = bar.child(rule).child(all_or_clear).child(done_btn);

    let mut layers = vec![
        row()
            .key("library-select-bar-wrap")
            .pin(Some(0.0), None, Some(0.0), Some(24.0))
            .justify_center()
            .child(bar),
    ];

    if s.lib.select_folder_menu_open && !hidden_view && count > 0 {
        let mut entries: Vec<MenuEntry<AppState>> = s
            .settings
            .library_folders
            .iter()
            .map(|folder| {
                let fid = folder.id.clone();
                MenuEntry::item(
                    MenuItem::new(format!("sel-folder-{}", folder.id), folder.name.clone())
                        .icon(icon_folder(15.0, FG))
                        .on_select(move |s: &mut AppState, _| {
                            s.bulk_add_picked_to_folder(Some(&fid));
                        }),
                )
            })
            .collect();
        entries.push(MenuEntry::item(
            MenuItem::new("sel-folder-new", "Create folder")
                .icon(icon_folder_plus(15.0, FG))
                .on_select(|s: &mut AppState, _| {
                    s.bulk_add_picked_to_folder(None);
                }),
        ));

        layers.extend(context_menu_layers(exo_kit::ContextMenuSpec {
            id: "select-bar-folder-menu".into(),
            anchor: MenuAnchor::Element {
                key: "select-bar-folder".into(),
                side: Side::Top,
                align: Align::Start,
                gap: 8.0,
            },
            width: 220.0,
            open_submenu: None,
            return_focus: Some("select-bar-folder".into()),
            gamepad_focus: s.input_mode == InputMode::Gamepad,
            entries,
            on_dismiss: Rc::new(|s: &mut AppState, _: &mut Tx| {
                s.lib.select_folder_menu_open = false;
            }),
            on_submenu: Rc::new(|_: &mut AppState, _: Option<usize>, _: &mut Tx| {}),
        }));
    }

    layers
}
