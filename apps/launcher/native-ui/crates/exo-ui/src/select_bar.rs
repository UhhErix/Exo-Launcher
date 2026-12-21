use crate::game_actions::format_size;
use crate::library_state::Removal;
use crate::state::AppState;
use exo_kit::{
    Btn, CONTROL_GAP, FG, Ground, INLINE_GAP, MOTION_STANDARD, PENDING_BAR_H, RADIUS_PILL, SPACE_4,
    SPACE_8, SPACE_16, SPACE_24, bad, icon_eye, icon_eye_off, icon_trash, popover_transition_for,
    type_control,
};
use rune::{Align, Cursor, El, Side, el, row, text};

/// The total is shown only when every picked copy has a size; a partial
/// measurement makes it a floor.
pub(crate) fn removal_question(removals: &[Removal<'_>], count: usize, all_local: bool) -> String {
    let games = if count == 1 { "game" } else { "games" };
    if all_local {
        return format!("Remove {count} {games} from Library? Files stay on this PC.");
    }
    let freed = removals
        .iter()
        .map(|t| if t.local { Some(0) } else { t.bytes })
        .try_fold(0_u64, |total, bytes| total.checked_add(bytes?))
        .unwrap_or(0);
    if freed == 0 {
        return format!("Uninstall {count} {games}?");
    }
    let floor = if removals.iter().any(|t| t.approximate) {
        "at least "
    } else {
        ""
    };
    format!(
        "Uninstall {count} {games} and free {floor}{}?",
        format_size(freed)
    )
}

pub fn select_bar_overlay(s: &AppState) -> Vec<El> {
    if !s.lib.selecting || !s.library_all_games {
        return Vec::new();
    }
    let (picked_games, total) = s.picked_visible_games();
    let count = picked_games.len();
    let answer = s.removal_answer(&picked_games);
    let hidden_view = s.library_show_hidden;
    let removals = picked_games
        .iter()
        .map(|g| s.removal_target(g))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default();
    let all_local = !removals.is_empty() && removals.iter().all(|target| target.local);
    let action_label = if all_local {
        "Remove games"
    } else {
        "Uninstall games"
    };
    let question = removal_question(&removals, count, all_local);

    let count_label = if count > 0 {
        format!("{count} selected")
    } else {
        "Select games".to_string()
    };

    let hide_icon = if hidden_view {
        icon_eye(16.0, FG)
    } else {
        icon_eye_off(16.0, FG)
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

    let mut bar = exo_kit::glass::page_toolbar(
        row()
            .key("library-select-bar")
            .role("toolbar")
            .label("Selected games")
            .hit()
            .on_press(|_: &mut AppState| {})
            .cursor(Cursor::Default)
            .h(PENDING_BAR_H)
            .pl(SPACE_16)
            .pr(SPACE_8)
            .gap(CONTROL_GAP)
            .center_y()
            .motion(MOTION_STANDARD)
            .transition(popover_transition_for(Side::Top, Align::Center))
            .child(
                row()
                    .min_w(96.0)
                    .mr(SPACE_16)
                    .gap(INLINE_GAP)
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
        crate::shell::top_bar_backdrop(s),
    );

    if !removals.is_empty() {
        let armed = s.removal_armed(&removals);
        let btn_label = if armed {
            question
        } else {
            action_label.to_string()
        };
        let btn = Btn::destructive("select-bar-uninstall", btn_label)
            .answer(if armed { None } else { answer })
            .icon(icon_trash(16.0, bad()))
            .ground(Ground::Glass)
            .disabled(removals.iter().any(|t| t.busy))
            .on_press_tx(|s: &mut AppState, tx| s.bulk_uninstall_picked(tx));
        bar = bar.child(btn);
    } else if let Some(answer) = answer {
        let mut status = text(answer.words()).role("status").font(type_control());
        if let Some(reason) = answer.reason() {
            status = status.color(bad()).help(reason);
        } else {
            status = status.color(FG);
        }
        bar = bar.child(status);
    }

    let all_or_clear = if count < total {
        Btn::quiet("select-bar-all", "Select all games")
            .ground(Ground::Glass)
            .on_press(|s: &mut AppState| s.pick_all_visible())
    } else {
        Btn::quiet("select-bar-clear", "Clear selection")
            .ground(Ground::Glass)
            .on_press(|s: &mut AppState| s.clear_picked())
    };
    let done_btn = Btn::primary("select-bar-done", "Done selecting")
        .on_press(|s: &mut AppState| s.exit_select_mode());

    bar = bar
        .child(el().w(SPACE_4))
        .child(all_or_clear)
        .child(done_btn);

    vec![
        row()
            .key("library-select-bar-wrap")
            .pin(Some(0.0), None, Some(0.0), Some(SPACE_24))
            .justify_center()
            .child(bar),
    ]
}
