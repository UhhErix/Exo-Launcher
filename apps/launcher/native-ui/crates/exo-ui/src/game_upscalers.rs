use crate::game_actions::{GamePageState, RowNote};
use crate::game_props::manage_row;
use crate::state::{AppState, HostStatus};
use exo_kit::{Btn, CONTROL_GAP, FG, icon_chevron_right};
use exo_rpc::{
    AntiCheatClass, Game, GameUpscalerFile, GameUpscalersActionReply, GameUpscalersStatus,
    METHOD_GAME_UPSCALERS_RESTORE, METHOD_GAME_UPSCALERS_STATUS, METHOD_GAME_UPSCALERS_UPDATE,
};
use rune::{El, el, row};
use serde_json::json;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpscalerBusy {
    Update,
    Restore,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpscalerActionRequest {
    Update {
        game_id: String,
        confirm_ban_risk: bool,
    },
    Restore {
        game_id: String,
    },
}

/// Where the check the page is showing stands. The cached result says what the
/// last successful scan found; it never stands in for the answer to the check
/// this visit started. Only `Done` is an answer to the current request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpscalerCheck {
    /// No check has run this visit: any status is the cached one.
    #[default]
    Never,
    /// The host request is in flight.
    Pending,
    /// The host request failed, so the cached result is all there is.
    Failed,
    /// The host answered the current request.
    Done,
}

#[derive(Clone, Debug, Default)]
pub struct GameUpscalersState {
    pub status: Option<GameUpscalersStatus>,
    pub cache: HashMap<String, GameUpscalersStatus>,
    pub loading: bool,
    pub check: UpscalerCheck,
    pub busy: Option<UpscalerBusy>,
    pub confirm_open: bool,
    pub error: Option<String>,
    pub note: Option<String>,
    pub last_request: Option<UpscalerActionRequest>,
}

impl GameUpscalersState {
    pub fn clear_for_game(&mut self, game_id: &str) {
        self.status = self.cache.get(game_id).cloned();
        self.loading = false;
        self.check = UpscalerCheck::Never;
        self.busy = None;
        self.confirm_open = false;
        self.error = None;
        self.note = None;
        self.last_request = None;
    }

    /// The host request this visit started, before any answer arrives.
    pub fn begin_check(&mut self) {
        self.loading = true;
        self.check = UpscalerCheck::Pending;
        self.error = None;
        self.note = None;
    }

    /// The host request ended without an answer (a transport failure or an
    /// `ok: false` reply). The cached result stays, but it is no longer what
    /// this visit checked.
    pub fn fail_check(&mut self, message: impl Into<String>) {
        self.loading = false;
        self.check = UpscalerCheck::Failed;
        self.error = Some(message.into());
        self.note = None;
    }
}

pub fn effective_anti_cheat_class(game: &Game, status: &GameUpscalersStatus) -> AntiCheatClass {
    if status.anti_cheat_class == AntiCheatClass::Unknown {
        return AntiCheatClass::Unknown;
    }
    if game.anti_cheat_class == AntiCheatClass::Unknown {
        status.anti_cheat_class
    } else {
        game.anti_cheat_class.strictest(status.anti_cheat_class)
    }
}

pub fn is_blocked(game: &Game, status: &GameUpscalersStatus) -> bool {
    status.blocked || !effective_anti_cheat_class(game, status).allows_signed_upscaler_swap(true)
}

pub fn requires_confirm(game: &Game, status: &GameUpscalersStatus) -> bool {
    if is_blocked(game, status) {
        return false;
    }
    let ac = effective_anti_cheat_class(game, status);
    status.requires_confirm || !ac.allows_signed_upscaler_swap(false)
}

fn blocked_caption(status: &GameUpscalersStatus) -> String {
    if let Some(reason) = status
        .blocked_reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return reason.to_string();
    }
    if let Some(ac) = status
        .anti_cheat
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("Not available with {ac}.");
    }
    "Not available with this game's anti-cheat".to_string()
}

fn confirm_risk_text(game: &Game, status: &GameUpscalersStatus) -> String {
    if let Some(msg) = status
        .confirm_message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return msg.to_string();
    }
    let title = if game.title.trim().is_empty() {
        "This game"
    } else {
        game.title.trim()
    };
    let ac = status
        .anti_cheat
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if effective_anti_cheat_class(game, status) == AntiCheatClass::Unknown || ac.is_none() {
        return format!(
            "Exo could not determine {title}'s anti-cheat. Some online games check their files and may refuse to start or flag the change. Restore puts the original back."
        );
    }
    let name = ac.unwrap_or("anti-cheat");
    format!(
        "{title} uses {name}. Some online games check their files and may refuse to start or flag the change. Restore puts the original back."
    )
}

fn origin_note(status: &GameUpscalersStatus) -> Option<&'static str> {
    if status
        .files
        .iter()
        .any(|f| f.origin.eq_ignore_ascii_case("reverted"))
    {
        return Some("The game or store put its own file back.");
    }
    if status
        .files
        .iter()
        .any(|f| f.origin.eq_ignore_ascii_case("changed"))
    {
        return Some("The game updated its own file.");
    }
    None
}

fn short_version(ver: &str) -> &str {
    ver.trim().strip_suffix(".0").unwrap_or(ver.trim())
}

fn file_label(file: &GameUpscalerFile) -> String {
    let family = if file.family.trim().is_empty() {
        "Upscaler"
    } else {
        file.family.trim()
    };
    match file
        .current_version
        .as_deref()
        .map(short_version)
        .filter(|s| !s.is_empty())
    {
        Some(version) => format!("{family} {version}"),
        None => family.to_string(),
    }
}

// Nothing to update, and not up to date either: the files can't be changed, and the row says why (a WindowsApps copy,
// a 32-bit file, DLSS 1, or a version that couldn't be read) rather than claiming "Up to date".
fn unavailable_caption(status: &GameUpscalersStatus) -> String {
    let unreadable = |file: &&GameUpscalerFile| file.state.eq_ignore_ascii_case("unknown");
    if let Some(file) = status.files.iter().find(|f| {
        f.skip_reason
            .as_deref()
            .map(str::trim)
            .is_some_and(|reason| !reason.is_empty())
    }) {
        let reason = file
            .skip_reason
            .as_deref()
            .map(str::trim)
            .unwrap_or_default();
        return format!("{} · {reason}", file_label(file));
    }
    if let Some(file) = status.files.iter().find(unreadable) {
        return format!("{} · version could not be read", file_label(file));
    }
    "Not available for this game.".to_string()
}

pub fn upscalers_caption(
    game: &Game,
    status: &GameUpscalersStatus,
    busy: Option<UpscalerBusy>,
) -> String {
    if is_blocked(game, status) {
        return blocked_caption(status);
    }
    if let Some(kind) = busy {
        return match kind {
            UpscalerBusy::Update => "Updating upscalers…".to_string(),
            UpscalerBusy::Restore => "Restoring original files…".to_string(),
        };
    }
    if !status.has_updates {
        return if status.up_to_date {
            "Up to date".to_string()
        } else {
            unavailable_caption(status)
        };
    }

    let mut families: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    for file in status.files.iter().filter(|f| f.can_update) {
        let fam = if file.family.trim().is_empty() {
            "Upscaler".to_string()
        } else {
            file.family.trim().to_string()
        };
        if families
            .iter()
            .any(|(existing, _, _)| existing.eq_ignore_ascii_case(&fam))
        {
            continue;
        }
        let cur = file
            .current_version
            .as_deref()
            .map(short_version)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let latest = file
            .latest_version
            .as_deref()
            .map(short_version)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        families.push((fam, cur, latest));
    }

    match families.as_slice() {
        [(fam, Some(cur), Some(latest))] => {
            format!("{fam} {cur} · update to {latest} available")
        }
        [(fam, None, Some(latest))] => format!("{fam} · update to {latest} available"),
        [(fam, Some(cur), None)] => format!("{fam} {cur} · update available"),
        [(fam, None, None)] => format!("{fam} · update available"),
        many if !many.is_empty() => {
            let names: Vec<&str> = many.iter().map(|(fam, _, _)| fam.as_str()).collect();
            format!("{} · updates available", names.join(", "))
        }
        _ => "Update available".to_string(),
    }
}

pub fn upscalers_row(s: &AppState, game: &Game) -> Option<El> {
    upscalers_row_with(s, game, "")
}

pub const NO_UPSCALER_REPORT: &str = "Not reported by the host";
pub const UPSCALER_CHECK_PENDING: &str = "Checking for upscaler files…";
pub const UPSCALER_CHECK_FAILED: &str = "Couldn't check for upscaler files";
pub const NO_UPSCALER_FILES: &str = "No upscaler files found";
pub const NO_UPSCALER_FILES_LAST: &str = "No upscaler files found last time";

/// The status on screen, whether or not it lists files: a finished scan that
/// found none is still an answer for this game.
fn status_for<'a>(s: &'a AppState, game: &Game) -> Option<&'a GameUpscalersStatus> {
    if !game.installed || game.is_add_portable {
        return None;
    }
    s.game_page
        .upscalers
        .status
        .as_ref()
        .filter(|st| st.game_id.is_empty() || st.game_id.eq_ignore_ascii_case(&game.id))
}

/// What the page says when there is no action row to draw, and what the Manage
/// sheet says when the scan has nothing to act on.
///
/// The cached result is not the current one: while the host answers it is
/// "checking", after a failed request it is "couldn't check", and only the
/// answer to this visit's request may call a scan that found nothing finished.
pub fn upscalers_absent_caption(s: &AppState, game: &Game) -> &'static str {
    if !game.installed || game.is_add_portable {
        return NO_UPSCALER_REPORT;
    }
    let up = &s.game_page.upscalers;
    match up.check {
        UpscalerCheck::Pending => return UPSCALER_CHECK_PENDING,
        UpscalerCheck::Failed => return UPSCALER_CHECK_FAILED,
        UpscalerCheck::Never | UpscalerCheck::Done => {}
    }
    let Some(status) = status_for(s, game) else {
        return NO_UPSCALER_REPORT;
    };
    if !status.ok || status.has_upscalers {
        return NO_UPSCALER_REPORT;
    }
    if up.check == UpscalerCheck::Done {
        NO_UPSCALER_FILES
    } else {
        NO_UPSCALER_FILES_LAST
    }
}

/// The host's latest report for this game when it has files to act on.
fn reported_status<'a>(s: &'a AppState, game: &Game) -> Option<&'a GameUpscalersStatus> {
    status_for(s, game).filter(|st| st.has_upscalers)
}

fn row_note(s: &AppState, game: &Game, status: &GameUpscalersStatus) -> Option<RowNote> {
    let up = &s.game_page.upscalers;
    if let Some(err) = up.error.as_deref().filter(|t| !t.is_empty()) {
        return Some(RowNote {
            text: err.to_string(),
            bad: true,
        });
    }
    let blocked = is_blocked(game, status);
    if !blocked
        && status.has_updates
        && requires_confirm(game, status)
        && up.confirm_open
        && up.busy.is_none()
    {
        return Some(RowNote {
            text: confirm_risk_text(game, status),
            bad: false,
        });
    }
    if let Some(text) = up.note.as_deref().filter(|t| !t.is_empty()) {
        return Some(RowNote {
            text: text.to_string(),
            bad: false,
        });
    }
    if !blocked && up.busy.is_none() {
        return origin_note(status).map(|text| RowNote {
            text: text.to_string(),
            bad: false,
        });
    }
    None
}

/// The same row under its own keys: the game page's summary and its Manage
/// sheet can both be mounted, and two live copies of one key would make the
/// wrong one answer a click.
///
/// The check this visit started is chosen before any file action: while it is
/// pending the row says it is checking, and after it fails the row says so and
/// offers Try again. A cached scan with updates is context, labelled as the
/// last check, and its Update waits until a check answers again.
pub fn upscalers_row_with(s: &AppState, game: &Game, keys: &str) -> Option<El> {
    match s.game_page.upscalers.check {
        UpscalerCheck::Pending | UpscalerCheck::Failed => upscalers_check_row(s, game, keys),
        UpscalerCheck::Never | UpscalerCheck::Done => {
            upscalers_action_row(s, game, keys).or_else(|| upscalers_check_row(s, game, keys))
        }
    }
}

/// The row for a report with files to act on: update and restore controls.
pub fn upscalers_action_row(s: &AppState, game: &Game, keys: &str) -> Option<El> {
    let status = reported_status(s, game)?;
    let up = &s.game_page.upscalers;
    let blocked = is_blocked(game, status);
    let need_confirm = requires_confirm(game, status);
    let busy = up.busy;
    let caption = upscalers_caption(game, status, busy);
    // A scan restored from cache but not yet rechecked this visit is shown for
    // context: say so, so its Update is not read as this visit's answer.
    let caption = if up.check == UpscalerCheck::Never {
        format!("Last check: {caption}")
    } else {
        caption
    };
    let gid = game.id.clone();

    let note = row_note(s, game, status);

    // Restore puts the original back when a pair was interrupted after its
    // first file changed, while the second still waits for an update. The two
    // capabilities are independent, so an interrupted pair offers both; the
    // running-game, busy and anti-cheat guards still come first.
    let restore_btn = |gid: String| {
        Btn::plain(format!("gp-upscalers-restore{keys}"), "Restore")
            .pad_x(0.0)
            .trailing(icon_chevron_right(16.0, FG))
            .on_press(move |st: &mut AppState| st.restore_game_upscalers(&gid))
    };
    let update_btn = |gid: String| {
        if need_confirm && up.confirm_open {
            let gid_confirm = gid.clone();
            row()
                .key(format!("gp-upscalers-confirm-group{keys}"))
                .gap(CONTROL_GAP)
                .center_y()
                .child(
                    Btn::plain(format!("gp-upscalers-cancel{keys}"), "Cancel")
                        .pad_x(0.0)
                        .on_press(|st: &mut AppState| st.cancel_upscalers_confirm()),
                )
                .child(
                    Btn::destructive(format!("gp-upscalers-confirm{keys}"), "Update anyway")
                        .pad_x(0.0)
                        .on_press(move |st: &mut AppState| {
                            st.update_game_upscalers(&gid_confirm, true)
                        }),
                )
        } else if need_confirm {
            Btn::plain(format!("gp-upscalers-update{keys}"), "Update")
                .pad_x(0.0)
                .trailing(icon_chevron_right(16.0, FG))
                .on_press(|st: &mut AppState| st.arm_upscalers_confirm())
        } else {
            Btn::plain(format!("gp-upscalers-update{keys}"), "Update")
                .pad_x(0.0)
                .trailing(icon_chevron_right(16.0, FG))
                .on_press(move |st: &mut AppState| st.update_game_upscalers(&gid, false))
        }
    };

    let control = if blocked {
        el()
    } else if let Some(kind) = busy {
        let (key, label) = match kind {
            UpscalerBusy::Update => (format!("gp-upscalers-update{keys}"), "Updating…"),
            UpscalerBusy::Restore => (format!("gp-upscalers-restore{keys}"), "Restoring…"),
        };
        Btn::plain(&key, label)
            .pad_x(0.0)
            .busy(true)
            .disabled(true)
            .build()
    } else if status.has_updates && status.can_restore {
        row()
            .key(format!("gp-upscalers-actions{keys}"))
            .gap(CONTROL_GAP)
            .center_y()
            .child(restore_btn(gid.clone()))
            .child(update_btn(gid.clone()))
    } else if status.has_updates {
        update_btn(gid.clone())
    } else if status.can_restore {
        restore_btn(gid.clone())
    } else {
        el()
    };

    Some(manage_row(
        &format!("gp-row-upscalers{keys}"),
        "Upscalers",
        Some(&caption),
        note.as_ref(),
        control,
    ))
}

/// The row for a game with nothing to act on: what the check is doing, why it
/// could not run (with a way to run it again), or that the finished scan found
/// no upscaler files. A cached answer is never passed off as this visit's.
fn upscalers_check_row(s: &AppState, game: &Game, keys: &str) -> Option<El> {
    let up = &s.game_page.upscalers;
    let caption = match up.check {
        // The last result, when it has one, is context beside the failed check,
        // never a replacement for it.
        UpscalerCheck::Failed => match status_for(s, game).filter(|st| st.ok) {
            Some(status) => format!(
                "{UPSCALER_CHECK_FAILED} · Last check: {}",
                cached_words(game, status)
            ),
            None => UPSCALER_CHECK_FAILED.to_string(),
        },
        _ => {
            let caption = upscalers_absent_caption(s, game);
            if caption == NO_UPSCALER_REPORT {
                return None;
            }
            caption.to_string()
        }
    };
    let note = if up.check == UpscalerCheck::Failed {
        up.error.as_deref().map(|text| RowNote {
            text: text.to_string(),
            bad: true,
        })
    } else {
        None
    };
    let control = if up.check == UpscalerCheck::Failed {
        let gid = game.id.clone();
        Btn::plain(format!("gp-upscalers-retry{keys}"), "Try again")
            .pad_x(0.0)
            .trailing(icon_chevron_right(16.0, FG))
            .on_press(move |st: &mut AppState| st.retry_game_upscalers(&gid))
    } else {
        el()
    };
    Some(manage_row(
        &format!("gp-row-upscalers{keys}"),
        "Upscalers",
        Some(&caption),
        note.as_ref(),
        control,
    ))
}

/// What the last successful scan found, in one phrase, for the failed check's
/// context line.
fn cached_words(game: &Game, status: &GameUpscalersStatus) -> String {
    if status.has_upscalers {
        upscalers_caption(game, status, None)
    } else {
        "no upscaler files found".to_string()
    }
}

impl AppState {
    /// Run the host check again after it failed. The page and the Manage sheet
    /// both reach it; the current generation keeps a stale reply from landing.
    pub fn retry_game_upscalers(&mut self, game_id: &str) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let epoch = self.game_page.generation;
        // The row says it is checking again as soon as Retry is pressed, even
        // before the request leaves this process.
        self.game_page.upscalers.begin_check();
        #[cfg(windows)]
        self.fetch_game_upscalers_rpc(game_id, epoch);
        #[cfg(not(windows))]
        let _ = (game_id, epoch);
    }

    #[cfg(windows)]
    pub fn fetch_game_upscalers_rpc(&mut self, game_id: &str, epoch: u64) {
        let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) else {
            return;
        };
        self.game_page.upscalers.begin_check();
        let gid = game_id.to_string();
        rpc.call::<_, GameUpscalersStatus>(
            METHOD_GAME_UPSCALERS_STATUS,
            &json!({ "id": gid }),
            move |res| {
                handle.update(move |s, _| {
                    if s.game_page.generation != epoch {
                        return;
                    }
                    match res {
                        Ok(st) if st.ok => s.apply_upscalers_status(&gid, st),
                        Ok(st) => {
                            let msg = st
                                .message
                                .filter(|m| !m.trim().is_empty())
                                .unwrap_or_else(|| UPSCALER_CHECK_FAILED.to_string());
                            s.game_page.upscalers.fail_check(msg);
                        }
                        Err(err) => {
                            s.game_page
                                .upscalers
                                .fail_check(format!("{UPSCALER_CHECK_FAILED}: {err}"));
                        }
                    }
                });
            },
        );
    }

    pub fn apply_upscalers_status(&mut self, game_id: &str, status: GameUpscalersStatus) {
        GamePageState::cache_put(
            &mut self.game_page.upscalers.cache,
            game_id.to_string(),
            status.clone(),
        );
        self.game_page.upscalers.status = Some(status);
        self.game_page.upscalers.loading = false;
        self.game_page.upscalers.check = UpscalerCheck::Done;
        self.game_page.upscalers.error = None;
    }

    pub fn arm_upscalers_confirm(&mut self) {
        self.game_page.upscalers.error = None;
        self.game_page.upscalers.note = None;
        self.game_page.upscalers.confirm_open = true;
    }

    pub fn cancel_upscalers_confirm(&mut self) {
        self.game_page.upscalers.confirm_open = false;
    }

    fn upscalers_game_is_running(&self, game_id: &str) -> bool {
        self.games
            .iter()
            .find(|g| g.id.eq_ignore_ascii_case(game_id))
            .is_some_and(|g| g.is_running || g.can_stop)
    }

    pub fn update_game_upscalers(&mut self, game_id: &str, confirm_ban_risk: bool) {
        if self.game_page.upscalers.busy.is_some() {
            return;
        }
        if self.upscalers_game_is_running(game_id) {
            self.game_page.upscalers.confirm_open = false;
            self.game_page.upscalers.note = None;
            self.game_page.upscalers.error = Some("Close the game first.".to_string());
            return;
        }
        if let Some(status) = self.game_page.upscalers.status.clone() {
            let game_ref = self
                .games
                .iter()
                .find(|g| g.id.eq_ignore_ascii_case(game_id))
                .cloned()
                .unwrap_or_else(|| Game {
                    id: game_id.to_string(),
                    anti_cheat_class: status.anti_cheat_class,
                    ..Game::default()
                });
            if is_blocked(&game_ref, &status) {
                self.game_page.upscalers.confirm_open = false;
                self.game_page.upscalers.error = Some(blocked_caption(&status));
                return;
            }
            if requires_confirm(&game_ref, &status) && !confirm_ban_risk {
                self.arm_upscalers_confirm();
                return;
            }
        }

        self.game_page.upscalers.confirm_open = false;
        self.game_page.upscalers.error = None;
        self.game_page.upscalers.note = None;
        self.game_page.upscalers.busy = Some(UpscalerBusy::Update);
        self.game_page.upscalers.last_request = Some(UpscalerActionRequest::Update {
            game_id: game_id.to_string(),
            confirm_ban_risk,
        });

        if self.status == HostStatus::Standalone {
            return;
        }

        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = game_id.to_string();
            rpc.call::<_, GameUpscalersActionReply>(
                METHOD_GAME_UPSCALERS_UPDATE,
                &json!({ "id": gid, "confirmBanRisk": confirm_ban_risk }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.game_page.generation != epoch {
                            return;
                        }
                        s.apply_upscalers_action_reply(
                            &gid,
                            res.map_err(|err| format!("Could not update upscalers: {err}")),
                        );
                    });
                },
            );
        }
    }

    pub fn restore_game_upscalers(&mut self, game_id: &str) {
        if self.game_page.upscalers.busy.is_some() {
            return;
        }
        if self.upscalers_game_is_running(game_id) {
            self.game_page.upscalers.confirm_open = false;
            self.game_page.upscalers.note = None;
            self.game_page.upscalers.error = Some("Close the game first.".to_string());
            return;
        }
        if let Some(status) = self.game_page.upscalers.status.clone() {
            let game_ref = self
                .games
                .iter()
                .find(|g| g.id.eq_ignore_ascii_case(game_id))
                .cloned()
                .unwrap_or_else(|| Game {
                    id: game_id.to_string(),
                    anti_cheat_class: status.anti_cheat_class,
                    ..Game::default()
                });
            if is_blocked(&game_ref, &status) {
                self.game_page.upscalers.confirm_open = false;
                self.game_page.upscalers.error = Some(blocked_caption(&status));
                return;
            }
        }

        self.game_page.upscalers.confirm_open = false;
        self.game_page.upscalers.error = None;
        self.game_page.upscalers.note = None;
        self.game_page.upscalers.busy = Some(UpscalerBusy::Restore);
        self.game_page.upscalers.last_request = Some(UpscalerActionRequest::Restore {
            game_id: game_id.to_string(),
        });

        if self.status == HostStatus::Standalone {
            return;
        }

        let epoch = self.game_page.generation;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let gid = game_id.to_string();
            rpc.call::<_, GameUpscalersActionReply>(
                METHOD_GAME_UPSCALERS_RESTORE,
                &json!({ "id": gid }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.game_page.generation != epoch {
                            return;
                        }
                        s.apply_upscalers_action_reply(
                            &gid,
                            res.map_err(|err| format!("Could not restore upscalers: {err}")),
                        );
                    });
                },
            );
        }
    }

    pub fn apply_upscalers_action_reply(
        &mut self,
        game_id: &str,
        reply: Result<GameUpscalersActionReply, String>,
    ) {
        self.game_page.upscalers.busy = None;
        self.game_page.upscalers.confirm_open = false;
        match reply {
            Ok(rep) => {
                if let Some(status) = rep.status {
                    self.apply_upscalers_status(game_id, status);
                }
                if rep.ok {
                    self.game_page.upscalers.error = None;
                    let msg = rep.message.trim();
                    self.game_page.upscalers.note = (!msg.is_empty()).then(|| msg.to_string());
                } else {
                    self.game_page.upscalers.note = None;
                    let msg = rep.message.trim();
                    self.game_page.upscalers.error = Some(if msg.is_empty() {
                        "Upscaler update failed.".to_string()
                    } else {
                        msg.to_string()
                    });
                }
            }
            Err(err) => {
                self.game_page.upscalers.note = None;
                self.game_page.upscalers.error = Some(err);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::GameUpscalerFileOutcome;
    use rune::{Env, Runtime, col};

    fn sample_game(id: &str, title: &str, ac: AntiCheatClass) -> Game {
        Game {
            id: id.into(),
            title: title.into(),
            store: "steam".into(),
            installed: true,
            anti_cheat_class: ac,
            ..Game::default()
        }
    }

    fn dlss_file(
        current: &str,
        latest: &str,
        can_update: bool,
        can_restore: bool,
    ) -> GameUpscalerFile {
        GameUpscalerFile {
            file_name: "nvngx_dlss.dll".into(),
            relative_path: "bin/x64/nvngx_dlss.dll".into(),
            display_name: "DLSS Super Resolution".into(),
            family: "DLSS".into(),
            api: None,
            current_version: Some(current.into()),
            latest_version: Some(latest.into()),
            latest_release: Some(format!("dlss-{latest}")),
            signed_by: Some("NVIDIA Corporation".into()),
            vendor_signed: true,
            state: if can_update { "outdated" } else { "current" }.into(),
            origin: if can_restore { "exo" } else { "shipped" }.into(),
            can_update,
            can_restore,
            skip_reason: None,
        }
    }

    fn outdated_status(game_id: &str, ac: AntiCheatClass) -> GameUpscalersStatus {
        GameUpscalersStatus {
            ok: true,
            game_id: game_id.into(),
            has_upscalers: true,
            up_to_date: false,
            has_updates: true,
            can_restore: false,
            running: false,
            anti_cheat: None,
            anti_cheat_class: ac,
            policy: "allowed".into(),
            blocked: false,
            requires_confirm: false,
            blocked_reason: None,
            confirm_message: None,
            message: None,
            files: vec![dlss_file("3.7.0", "4.2.0", true, false)],
        }
    }

    fn harness_view(s: &AppState, _: &mut rune::Cx<AppState>) -> El {
        let game = s.games.first().cloned().unwrap_or_default();
        col()
            .key("upscalers-harness")
            .w_full()
            .px(16.0)
            .py(16.0)
            .children(upscalers_row(s, &game))
    }

    fn mount(s: AppState) -> Runtime<AppState> {
        let mut rt = Runtime::new(s, harness_view, (820.0, 260.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("expected key '{key}' to be presented"));
        let cx = rect[0] + rect[2] * 0.5;
        let cy = rect[1] + rect[3] * 0.5;
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
    }

    fn all_text(rt: &Runtime<AppState>) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text.or(e.label))
            .collect()
    }

    #[test]
    fn a_finished_scan_with_no_files_says_so_without_actions() {
        let game = sample_game("steam:620", "Portal 2", AntiCheatClass::OfflineAntiCheat);
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        s.apply_upscalers_status(
            &game.id,
            GameUpscalersStatus {
                ok: true,
                game_id: game.id.clone(),
                has_upscalers: false,
                anti_cheat_class: AntiCheatClass::OfflineAntiCheat,
                ..GameUpscalersStatus::default()
            },
        );
        let rt = mount(s);
        assert!(rt.presented("gp-row-upscalers").is_some());
        assert!(
            all_text(&rt).iter().any(|t| t == NO_UPSCALER_FILES),
            "the finished scan must say it found no files: {:?}",
            all_text(&rt)
        );
        assert!(rt.presented("gp-upscalers-update").is_none());
        assert!(rt.presented("gp-upscalers-retry").is_none());
    }

    #[test]
    fn a_cached_negative_scan_is_never_the_current_checks_answer() {
        let game = sample_game("steam:620", "Portal 2", AntiCheatClass::OfflineAntiCheat);
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        s.apply_upscalers_status(
            &game.id,
            GameUpscalersStatus {
                ok: true,
                game_id: game.id.clone(),
                has_upscalers: false,
                anti_cheat_class: AntiCheatClass::OfflineAntiCheat,
                ..GameUpscalersStatus::default()
            },
        );
        // Leaving the page and coming back restores the cached scan. The new
        // visit's request is pending: the row must not claim a finished scan.
        s.game_page.upscalers.clear_for_game(&game.id);
        s.game_page.upscalers.begin_check();
        let mut rt = mount(s);
        assert!(rt.presented("gp-row-upscalers").is_some());
        let pending = all_text(&rt);
        assert!(
            pending.iter().any(|t| t == UPSCALER_CHECK_PENDING),
            "{pending:?}"
        );
        assert!(
            !pending.iter().any(|t| t == NO_UPSCALER_FILES),
            "a pending check must not show the cached negative: {pending:?}"
        );

        // The request fails without an answer: the row says so and offers Try
        // again, not the cached negative as this visit's result.
        rt.update(|st, _| {
            st.game_page
                .upscalers
                .fail_check(format!("{UPSCALER_CHECK_FAILED}: timed out"));
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        let failed = all_text(&rt);
        assert!(failed.iter().any(|t| t.contains(UPSCALER_CHECK_FAILED)));
        assert!(!failed.iter().any(|t| t == NO_UPSCALER_FILES));
        assert!(rt.presented("gp-upscalers-retry").is_some());

        // A successful retry answers the current request, so the negative is
        // allowed again.
        rt.update(|st, _| {
            st.apply_upscalers_status(
                &game.id,
                GameUpscalersStatus {
                    ok: true,
                    game_id: game.id.clone(),
                    has_upscalers: false,
                    ..GameUpscalersStatus::default()
                },
            );
        });
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        assert!(
            all_text(&rt).iter().any(|t| t == NO_UPSCALER_FILES),
            "a successful current scan may say no files were found"
        );
        assert!(rt.presented("gp-upscalers-retry").is_none());
    }

    #[test]
    fn a_file_that_cannot_be_changed_says_why_instead_of_up_to_date() {
        let game = sample_game(
            "xbox:Microsoft.StoreGame",
            "Store Game",
            AntiCheatClass::OfflineAntiCheat,
        );
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        let mut file = dlss_file("3.7.0", "4.2.0", false, false);
        file.state = "current".into();
        file.skip_reason = Some("This install is locked by the store.".into());
        s.apply_upscalers_status(
            &game.id,
            GameUpscalersStatus {
                ok: true,
                game_id: game.id.clone(),
                has_upscalers: true,
                up_to_date: false,
                has_updates: false,
                can_restore: false,
                anti_cheat_class: AntiCheatClass::OfflineAntiCheat,
                policy: "allowed".into(),
                files: vec![file],
                ..GameUpscalersStatus::default()
            },
        );

        let rt = mount(s);
        assert!(rt.presented("gp-row-upscalers").is_some());
        let labels = all_text(&rt);
        assert!(
            labels
                .iter()
                .any(|t| t.contains("DLSS 3.7 · This install is locked by the store.")),
            "{labels:?}"
        );
        assert!(
            !labels.iter().any(|t| t.contains("Up to date")),
            "{labels:?}"
        );
        assert!(rt.presented("gp-upscalers-update").is_none());
        assert!(rt.presented("gp-upscalers-restore").is_none());
    }

    #[test]
    fn a_file_whose_version_could_not_be_read_says_so_instead_of_up_to_date() {
        let game = sample_game(
            "steam:999001",
            "Opaque Game",
            AntiCheatClass::OfflineAntiCheat,
        );
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        let mut file = dlss_file("3.7.0", "4.2.0", false, false);
        file.current_version = None;
        file.state = "unknown".into();
        s.apply_upscalers_status(
            &game.id,
            GameUpscalersStatus {
                ok: true,
                game_id: game.id.clone(),
                has_upscalers: true,
                up_to_date: false,
                has_updates: false,
                can_restore: true,
                anti_cheat_class: AntiCheatClass::OfflineAntiCheat,
                policy: "allowed".into(),
                files: vec![file],
                ..GameUpscalersStatus::default()
            },
        );

        let rt = mount(s);
        assert!(rt.presented("gp-row-upscalers").is_some());
        let labels = all_text(&rt);
        assert!(
            labels
                .iter()
                .any(|t| t.contains("DLSS · version could not be read")),
            "{labels:?}"
        );
        assert!(
            !labels.iter().any(|t| t.contains("Up to date")),
            "{labels:?}"
        );
        // Nothing to update, but Restore stays reachable.
        assert!(rt.presented("gp-upscalers-update").is_none());
        assert!(rt.presented("gp-upscalers-restore").is_some());
    }

    #[test]
    fn one_click_update_then_restore_then_update_again_on_newer_release() {
        let game = sample_game(
            "steam:1091500",
            "Cyberpunk 2077",
            AntiCheatClass::OfflineAntiCheat,
        );
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        s.apply_upscalers_status(
            &game.id,
            outdated_status(&game.id, AntiCheatClass::OfflineAntiCheat),
        );

        let mut rt = mount(s);
        assert!(rt.presented("gp-row-upscalers").is_some());
        assert!(rt.presented("gp-upscalers-update").is_some());
        assert!(rt.presented("gp-upscalers-restore").is_none());
        let labels = all_text(&rt);
        assert!(labels.iter().any(|t| t.contains("Upscalers")));
        assert!(
            labels
                .iter()
                .any(|t| t.contains("DLSS 3.7 · update to 4.2 available"))
        );

        click(&mut rt, "gp-upscalers-update");
        assert_eq!(
            rt.state.game_page.upscalers.busy,
            Some(UpscalerBusy::Update)
        );
        assert_eq!(
            rt.state.game_page.upscalers.last_request,
            Some(UpscalerActionRequest::Update {
                game_id: game.id.clone(),
                confirm_ban_risk: false,
            })
        );
        let busy_labels = all_text(&rt);
        assert!(busy_labels.iter().any(|t| t.contains("Updating…")));

        let after_update = GameUpscalersStatus {
            ok: true,
            game_id: game.id.clone(),
            has_upscalers: true,
            up_to_date: true,
            has_updates: false,
            can_restore: true,
            anti_cheat_class: AntiCheatClass::OfflineAntiCheat,
            policy: "allowed".into(),
            files: vec![dlss_file("4.2.0", "4.2.0", false, true)],
            ..GameUpscalersStatus::default()
        };
        rt.update(|st, _| {
            st.apply_upscalers_action_reply(
                &game.id,
                Ok(GameUpscalersActionReply {
                    ok: true,
                    updated: 1,
                    skipped: 0,
                    failed: 0,
                    message: "Updated.".into(),
                    files: vec![GameUpscalerFileOutcome {
                        file_name: "nvngx_dlss.dll".into(),
                        folder: Some("bin/x64".into()),
                        state: "updated".into(),
                        before: Some("3.7".into()),
                        after: Some("4.2".into()),
                        message: "Now DLSS 4.2.".into(),
                    }],
                    status: Some(after_update.clone()),
                }),
            );
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);

        assert!(rt.presented("gp-upscalers-restore").is_some());
        assert!(rt.presented("gp-upscalers-update").is_none());
        let updated_labels = all_text(&rt);
        assert!(updated_labels.iter().any(|t| t.contains("Up to date")));

        click(&mut rt, "gp-upscalers-restore");
        assert_eq!(
            rt.state.game_page.upscalers.busy,
            Some(UpscalerBusy::Restore)
        );
        assert_eq!(
            rt.state.game_page.upscalers.last_request,
            Some(UpscalerActionRequest::Restore {
                game_id: game.id.clone(),
            })
        );

        let after_restore = outdated_status(&game.id, AntiCheatClass::OfflineAntiCheat);
        rt.update(|st, _| {
            st.apply_upscalers_action_reply(
                &game.id,
                Ok(GameUpscalersActionReply {
                    ok: true,
                    updated: 1,
                    skipped: 0,
                    failed: 0,
                    message: "Restored.".into(),
                    files: vec![],
                    status: Some(after_restore.clone()),
                }),
            );
        });
        rt.frame(6.0 / 60.0);
        rt.settle_all();
        rt.frame(7.0 / 60.0);
        assert!(rt.presented("gp-upscalers-update").is_some());
        assert!(rt.presented("gp-upscalers-restore").is_none());

        let newer_available = GameUpscalersStatus {
            ok: true,
            game_id: game.id.clone(),
            has_upscalers: true,
            up_to_date: false,
            has_updates: true,
            can_restore: true,
            anti_cheat_class: AntiCheatClass::OfflineAntiCheat,
            policy: "allowed".into(),
            files: vec![dlss_file("4.2.0", "4.3.0", true, true)],
            ..GameUpscalersStatus::default()
        };
        rt.update(|st, _| st.apply_upscalers_status(&game.id, newer_available.clone()));
        rt.frame(8.0 / 60.0);
        rt.settle_all();
        rt.frame(9.0 / 60.0);
        assert!(rt.presented("gp-upscalers-update").is_some());
        let newer_labels = all_text(&rt);
        assert!(
            newer_labels
                .iter()
                .any(|t| t.contains("DLSS 4.2 · update to 4.3 available"))
        );
    }

    #[test]
    fn competitive_pvp_requires_confirm_with_anti_cheat_name_and_restore_note() {
        let game = sample_game(
            "riot:valorant",
            "VALORANT",
            AntiCheatClass::CompetitivePvpOnline,
        );
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        let mut st = outdated_status(&game.id, AntiCheatClass::CompetitivePvpOnline);
        st.anti_cheat = Some("Riot Vanguard".into());
        st.policy = "confirm".into();
        st.blocked = false;
        st.requires_confirm = true;
        st.confirm_message = None;
        s.apply_upscalers_status(&game.id, st);

        let mut rt = mount(s);
        assert!(rt.presented("gp-row-upscalers").is_some());
        assert!(rt.presented("gp-upscalers-update").is_some());
        assert!(rt.presented("gp-upscalers-confirm").is_none());

        click(&mut rt, "gp-upscalers-update");
        assert!(rt.state.game_page.upscalers.confirm_open);
        assert!(rt.state.game_page.upscalers.last_request.is_none());
        assert!(rt.presented("gp-upscalers-confirm").is_some());
        assert!(rt.presented("gp-upscalers-cancel").is_some());
        let labels = all_text(&rt);
        assert!(labels.iter().any(|t| {
            t.contains("Riot Vanguard")
                && t.contains("may refuse to start or flag")
                && t.contains("Restore puts the original back")
        }));

        click(&mut rt, "gp-upscalers-cancel");
        assert!(!rt.state.game_page.upscalers.confirm_open);
        assert!(rt.state.game_page.upscalers.last_request.is_none());

        click(&mut rt, "gp-upscalers-update");
        click(&mut rt, "gp-upscalers-confirm");
        assert_eq!(
            rt.state.game_page.upscalers.busy,
            Some(UpscalerBusy::Update)
        );
        assert_eq!(
            rt.state.game_page.upscalers.last_request,
            Some(UpscalerActionRequest::Update {
                game_id: game.id.clone(),
                confirm_ban_risk: true,
            })
        );
    }

    #[test]
    fn unknown_anti_cheat_requires_confirm_stating_anti_cheat_could_not_be_determined() {
        let game = sample_game("local:mystery", "Mystery", AntiCheatClass::Unknown);
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        let mut st = outdated_status(&game.id, AntiCheatClass::Unknown);
        st.policy = "confirm".into();
        st.blocked = false;
        st.requires_confirm = true;
        st.confirm_message = None;
        s.apply_upscalers_status(&game.id, st);

        let mut rt = mount(s);
        assert!(rt.presented("gp-row-upscalers").is_some());
        assert!(rt.presented("gp-upscalers-update").is_some());

        click(&mut rt, "gp-upscalers-update");
        assert!(rt.state.game_page.upscalers.confirm_open);
        assert!(rt.state.game_page.upscalers.last_request.is_none());
        let labels = all_text(&rt);
        assert!(labels.iter().any(|t| {
            t.contains("could not determine")
                && t.contains("may refuse to start or flag")
                && t.contains("Restore puts the original back")
        }));

        click(&mut rt, "gp-upscalers-confirm");
        assert_eq!(
            rt.state.game_page.upscalers.last_request,
            Some(UpscalerActionRequest::Update {
                game_id: game.id.clone(),
                confirm_ban_risk: true,
            })
        );
    }

    #[test]
    fn pve_anti_cheat_requires_explicit_ban_risk_confirmation() {
        let game = sample_game(
            "steam:3513350",
            "Wuthering Waves",
            AntiCheatClass::OnlineNonCompetitivePve,
        );
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        let mut st = outdated_status(&game.id, AntiCheatClass::OnlineNonCompetitivePve);
        st.anti_cheat = Some("Anti-Cheat Expert".into());
        st.policy = "confirm".into();
        st.requires_confirm = true;
        st.confirm_message = Some(
            "Wuthering Waves uses Anti-Cheat Expert. Some online games check their files and may refuse to start or flag the change. Restore puts the original back.".into(),
        );
        s.apply_upscalers_status(&game.id, st);

        let mut rt = mount(s);
        click(&mut rt, "gp-upscalers-update");
        assert!(rt.state.game_page.upscalers.confirm_open);
        assert!(rt.state.game_page.upscalers.last_request.is_none());
        assert!(rt.presented("gp-upscalers-confirm").is_some());
        assert!(rt.presented("gp-upscalers-cancel").is_some());
        let confirm_labels = all_text(&rt);
        assert!(confirm_labels.iter().any(|t| {
            t.contains("Anti-Cheat Expert") && t.contains("Restore puts the original back")
        }));

        click(&mut rt, "gp-upscalers-cancel");
        assert!(!rt.state.game_page.upscalers.confirm_open);
        assert!(rt.state.game_page.upscalers.last_request.is_none());

        click(&mut rt, "gp-upscalers-update");
        click(&mut rt, "gp-upscalers-confirm");
        assert_eq!(
            rt.state.game_page.upscalers.busy,
            Some(UpscalerBusy::Update)
        );
        assert_eq!(
            rt.state.game_page.upscalers.last_request,
            Some(UpscalerActionRequest::Update {
                game_id: game.id.clone(),
                confirm_ban_risk: true,
            })
        );
    }

    #[test]
    fn store_repair_reverted_shows_note_offers_update_and_does_not_loop() {
        let game = sample_game(
            "steam:1091500",
            "Cyberpunk 2077",
            AntiCheatClass::OfflineAntiCheat,
        );
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        let mut reverted_file = dlss_file("3.7.0", "310.9.1", true, false);
        reverted_file.origin = "reverted".into();
        let mut st = outdated_status(&game.id, AntiCheatClass::OfflineAntiCheat);
        st.files = vec![reverted_file];
        s.apply_upscalers_status(&game.id, st);

        let mut rt = mount(s);
        assert!(rt.presented("gp-upscalers-update").is_some());
        assert!(rt.presented("gp-upscalers-restore").is_none());
        let before_labels = all_text(&rt);
        assert!(
            before_labels
                .iter()
                .any(|t| t.contains("The game or store put its own file back."))
        );

        click(&mut rt, "gp-upscalers-update");
        assert_eq!(
            rt.state.game_page.upscalers.last_request,
            Some(UpscalerActionRequest::Update {
                game_id: game.id.clone(),
                confirm_ban_risk: false,
            })
        );

        let after_update = GameUpscalersStatus {
            ok: true,
            game_id: game.id.clone(),
            has_upscalers: true,
            up_to_date: true,
            has_updates: false,
            can_restore: true,
            anti_cheat_class: AntiCheatClass::OfflineAntiCheat,
            policy: "allowed".into(),
            files: vec![dlss_file("310.9.1", "310.9.1", false, true)],
            ..GameUpscalersStatus::default()
        };
        rt.update(|st, _| {
            st.apply_upscalers_action_reply(
                &game.id,
                Ok(GameUpscalersActionReply {
                    ok: true,
                    updated: 1,
                    skipped: 0,
                    failed: 0,
                    message: "Updated.".into(),
                    files: vec![],
                    status: Some(after_update.clone()),
                }),
            );
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);

        assert!(rt.presented("gp-upscalers-restore").is_some());
        assert!(rt.presented("gp-upscalers-update").is_none());
        let after_labels = all_text(&rt);
        assert!(
            !after_labels
                .iter()
                .any(|t| t.contains("put its own file back"))
        );
    }

    #[test]
    fn restore_guard_refuses_when_status_is_blocked() {
        let game = sample_game(
            "local:locked",
            "Locked Game",
            AntiCheatClass::OfflineAntiCheat,
        );
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        let mut st = outdated_status(&game.id, AntiCheatClass::OfflineAntiCheat);
        st.blocked = true;
        st.has_updates = false;
        st.can_restore = true;
        st.blocked_reason = Some("Blocked by policy.".into());
        s.apply_upscalers_status(&game.id, st);

        s.restore_game_upscalers(&game.id);
        assert!(s.game_page.upscalers.busy.is_none());
        assert!(s.game_page.upscalers.last_request.is_none());
        assert_eq!(
            s.game_page.upscalers.error.as_deref(),
            Some("Blocked by policy.")
        );
    }

    #[test]
    fn running_game_and_host_error_display_clear_error_state() {
        let mut game = sample_game(
            "steam:1091500",
            "Cyberpunk 2077",
            AntiCheatClass::OfflineAntiCheat,
        );
        game.is_running = true;
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        s.apply_upscalers_status(
            &game.id,
            outdated_status(&game.id, AntiCheatClass::OfflineAntiCheat),
        );

        let mut rt = mount(s);
        click(&mut rt, "gp-upscalers-update");
        assert!(rt.state.game_page.upscalers.busy.is_none());
        assert!(rt.state.game_page.upscalers.last_request.is_none());
        let labels = all_text(&rt);
        assert!(labels.iter().any(|t| t.contains("Close the game first.")));

        rt.update(|st, _| {
            st.games[0].is_running = false;
            st.apply_upscalers_action_reply(
                &game.id,
                Ok(GameUpscalersActionReply {
                    ok: false,
                    updated: 0,
                    skipped: 0,
                    failed: 1,
                    message: "Replacement DLL failed vendor signature or integrity verification."
                        .into(),
                    files: vec![],
                    status: None,
                }),
            );
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        let err_labels = all_text(&rt);
        assert!(
            err_labels
                .iter()
                .any(|t| t.contains("Replacement DLL failed vendor signature"))
        );
        assert!(rt.presented("gp-upscalers-update").is_some());
    }

    #[test]
    fn stale_cached_status_running_does_not_lock_out_update_or_restore_after_game_exits() {
        let mut game = sample_game(
            "steam:1091500",
            "Cyberpunk 2077",
            AntiCheatClass::OfflineAntiCheat,
        );
        game.is_running = true;
        let mut s = AppState::default();
        s.games = vec![game.clone()];
        let mut st = outdated_status(&game.id, AntiCheatClass::OfflineAntiCheat);
        st.running = true;
        s.apply_upscalers_status(&game.id, st);

        let mut rt = mount(s);
        click(&mut rt, "gp-upscalers-update");
        assert!(rt.state.game_page.upscalers.busy.is_none());
        assert!(rt.state.game_page.upscalers.last_request.is_none());
        assert!(
            all_text(&rt)
                .iter()
                .any(|t| t.contains("Close the game first."))
        );

        // Game closes, while cached status.running remains true in both status and cache.
        rt.update(|state, _| {
            state.games[0].is_running = false;
            state.games[0].can_stop = false;
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(
            rt.state
                .game_page
                .upscalers
                .status
                .as_ref()
                .unwrap()
                .running
        );
        assert!(
            rt.state
                .game_page
                .upscalers
                .cache
                .get(&game.id)
                .unwrap()
                .running
        );

        click(&mut rt, "gp-upscalers-update");
        assert_eq!(
            rt.state.game_page.upscalers.busy,
            Some(UpscalerBusy::Update)
        );
        assert_eq!(
            rt.state.game_page.upscalers.last_request,
            Some(UpscalerActionRequest::Update {
                game_id: game.id.clone(),
                confirm_ban_risk: false,
            })
        );
        assert!(all_text(&rt).iter().any(|t| t.contains("Updating…")));

        // Verify Restore is also not locked out by stale status.running after game exits.
        let mut restore_status = GameUpscalersStatus {
            ok: true,
            game_id: game.id.clone(),
            has_upscalers: true,
            up_to_date: true,
            has_updates: false,
            can_restore: true,
            running: true,
            anti_cheat_class: AntiCheatClass::OfflineAntiCheat,
            policy: "allowed".into(),
            files: vec![dlss_file("310.9.1", "310.9.1", false, true)],
            ..GameUpscalersStatus::default()
        };
        restore_status.running = true;
        rt.update(|state, _| {
            state.game_page.upscalers.busy = None;
            state.game_page.upscalers.last_request = None;
            state.apply_upscalers_status(&game.id, restore_status);
        });
        rt.frame(6.0 / 60.0);
        rt.settle_all();
        rt.frame(7.0 / 60.0);
        click(&mut rt, "gp-upscalers-restore");
        assert_eq!(
            rt.state.game_page.upscalers.busy,
            Some(UpscalerBusy::Restore)
        );
        assert_eq!(
            rt.state.game_page.upscalers.last_request,
            Some(UpscalerActionRequest::Restore {
                game_id: game.id.clone(),
            })
        );
        assert!(all_text(&rt).iter().any(|t| t.contains("Restoring…")));
    }
}
