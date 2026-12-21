use crate::state::AppState;
use exo_rpc::{Game, GameDetails, PlaytimeKind};

pub(super) fn playtime_headline(minutes: u64, kind: PlaytimeKind) -> Option<String> {
    let played = crate::library::played_words(minutes)?;
    let (value, unit) = match played.split_once(' ') {
        Some((n, "hr")) => (n.to_string(), if n == "1" { "hour" } else { "hours" }),
        Some((n, _)) => (n.to_string(), if n == "1" { "minute" } else { "minutes" }),
        None => (played, ""),
    };
    let formatted_value = match kind {
        PlaytimeKind::Exact | PlaytimeKind::Tracked => value,
        PlaytimeKind::LowerBound => format!("{value}+"),
        PlaytimeKind::Estimated => format!("~{value}"),
    };
    Some(format!("{formatted_value} {unit}").trim().to_string())
}

pub(super) fn achievement_counts(
    s: &AppState,
    details: Option<&GameDetails>,
) -> Option<(u32, u32)> {
    s.game_extras
        .as_ref()
        .and_then(|ex| ex.achievements_unlocked.zip(ex.achievements_total))
        .filter(|(_, t)| *t > 0)
        .or_else(|| {
            details
                .and_then(|d| d.achievements_unlocked.zip(d.achievements_total))
                .filter(|(_, t)| *t > 0)
        })
}

// The details record for the game on screen, when it is this game's
// record. A record for another game (or a demo fixture) never leaks in.
pub(crate) fn details_for<'a>(s: &'a AppState, game: &Game) -> Option<&'a GameDetails> {
    s.selected_game_details().filter(|rec| rec.id == game.id)
}

pub(super) fn details_pending(s: &AppState, game: &Game, rec: Option<&GameDetails>) -> bool {
    rec.is_some_and(|r| r.pending && r.id == game.id)
        || s.game_page.details_busy.as_deref() == Some(game.id.as_str())
}
pub(crate) fn release_year(raw: &str) -> Option<String> {
    let head = raw.get(..4)?;
    let year: i32 = head.parse().ok()?;
    (1900..=2100).contains(&year).then(|| head.to_string())
}
