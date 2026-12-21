use super::cards::grid_news;
use super::*;
use crate::game_actions::{PrimaryActionKind, resolve_primary_action};
use crate::library_state::is_installing_game;
use crate::state::Room;

pub(super) fn ready(s: &AppState, game: &Game) -> bool {
    game.installed
        && !s.lib.selecting
        && !game.is_running
        && !game.can_stop
        && !game.variants.iter().any(|v| v.is_running || v.can_stop)
        && resolve_primary_action(game) == PrimaryActionKind::Play
        && !s.game_page.primary_busy
        && !s.game_page.saving_property(&game.id, "uninstall")
        && s.pending_primary(game).is_none()
        && !is_installing_game(game, s.feedback.installing.as_deref())
        && s.is_game_held(&game.id).is_none()
        && s.launch_problem(&game.id, &game.store).is_none()
        && !grid_news(s, game)
}

pub(crate) fn allowed(s: &AppState) -> bool {
    s.room == Room::Library
        && !s.should_show_boot_gate()
        && !crate::shell::modal_scrim_active(s)
        && !s.media.captures_ui.open
        && !s.today.open
        && !s.today.messages_open
        && !s.downloads.open
        && !s.game_settings_draft()
        && s.context_menu.is_none()
        && s.open_dropdown.is_none()
        && !s.library_add_open
        && !s.library_more_open
        && s.lib.folder_edit.is_none()
        && !s.lib.selecting
}

pub(super) fn visible_index(s: &AppState, id: &str) -> Option<usize> {
    if !s.browsing_games() {
        return None;
    }
    if s.lib.grouped {
        visible_nav_rows(s).into_iter().find_map(|row| match row {
            NavRow::Game(i) if s.games[i].id == id => Some(i),
            _ => None,
        })
    } else {
        s.library_snapshot()
            .visible_tiles()
            .iter()
            .copied()
            .find(|&i| s.games[i].id == id)
    }
}

pub(super) fn play_visible(s: &mut AppState, id: &str, expected: Option<&str>) {
    if allowed(s)
        && let Some(i) = visible_index(s, id)
    {
        let game = s.active_game_view(&s.games[i]);
        if expected.is_none_or(|target| target == game.id) && ready(s, &game) {
            let source = game.id.clone();
            s.launch_game(&source);
        }
    }
}

pub(crate) fn quick_play(s: &mut AppState, tx: &mut Tx) {
    let id = match tx.focused() {
        Some(key) => key
            .strip_prefix("grid-tile-")
            .or_else(|| key.strip_prefix("tile-")),
        None => s.selected_game_id.as_deref(),
    };
    if let Some(id) = id.map(str::to_owned) {
        play_visible(s, &id, None);
    }
}
