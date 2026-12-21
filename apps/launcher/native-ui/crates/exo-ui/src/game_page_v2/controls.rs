use crate::game_actions::{
    PrimaryActionKind, format_size, hosted_buy_url, install_verb, is_queued_game,
    primary_cta_label, resolve_primary_action, transfer_for_game, transfer_percent,
    unavailable_reason,
};
use crate::state::{AppState, ContextMenuTarget};
use exo_kit::{
    Btn, CONTROL_H_HERO, CONTROL_ICON_GAP, CONTROL_PAD_X_HERO, FG, Ground, IconBtn, PRIMARY_FG,
    RADIUS_PILL, SPACE_4, SPACE_8, SPACE_12, fg_secondary, icon_camera, icon_download,
    icon_external, icon_pause, icon_pin, icon_pin_filled, icon_play, icon_stop, scaled,
    type_control_hero, type_detail,
};
use exo_rpc::{Game, InstallProgress, TransferControl};
use rune::{Cursor, El, col, el, row, text};

fn bytes_line(downloaded: u64, total: u64) -> Option<String> {
    if total == 0 {
        return None;
    }
    // Zero downloaded bytes with a known total is a reading, not missing data:
    // it says "0 B of 2.0 GB" rather than a dash.
    let done = if downloaded == 0 {
        "0 B".to_string()
    } else {
        format_size(downloaded)
    };
    let all = format_size(total);
    let split = |value: &str| {
        value
            .rsplit_once(' ')
            .map(|(n, u)| (n.to_string(), u.to_string()))
    };
    match (split(&done), split(&all)) {
        (Some((done_n, done_u)), Some((all_n, all_u))) if done_u == all_u => {
            Some(format!("{done_n} of {all_n} {all_u}"))
        }
        _ => Some(format!("{done} of {all}")),
    }
}

fn detail_phase(progress: &InstallProgress, action: PrimaryActionKind) -> &'static str {
    if crate::game_actions::verifying_files(progress) {
        return "Verifying";
    }
    match progress.phase.to_ascii_lowercase().as_str() {
        "installing" => {
            if action == PrimaryActionKind::Update {
                "Applying update"
            } else {
                "Installing"
            }
        }
        "finalizing" => "Finalizing",
        "preparing" | "allocating" => "Preparing",
        "patching" => "Patching",
        _ => {
            if action == PrimaryActionKind::Update {
                "Downloading update"
            } else {
                "Downloading"
            }
        }
    }
}

/// The one line under the progress control: the phase and, when the host gave
/// sizes, how much of the transfer has landed.
fn transfer_detail(progress: &InstallProgress, action: PrimaryActionKind) -> String {
    let phase = detail_phase(progress, action);
    match bytes_line(progress.bytes_downloaded, progress.bytes_to_download) {
        Some(bytes) => format!("{phase} · {bytes}"),
        None => phase.to_string(),
    }
}

fn transfer_control(
    s: &AppState,
    game: &Game,
    progress: &InstallProgress,
    action: PrimaryActionKind,
) -> El {
    let share = transfer_percent(progress)
        .map(|pct| (pct / 100.0).clamp(0.0, 1.0) as f32)
        .unwrap_or(0.0);
    let percent = transfer_percent(progress).map(|pct| pct.round().clamp(0.0, 100.0) as u32);
    let verb = install_verb(progress, action);
    let label = match percent {
        Some(pct) => format!("{verb} {pct}%"),
        None => format!("{verb}…"),
    };
    // The host names this transfer's route. It knows whether Exo runs the job
    // (Pause works), whether a store's own app does (Steam's downloads page
    // opens), or whether neither can manage it (a Riot install, a local copy):
    // then the pill is a reading with no action and no icon, never a promise
    // to hand the user to an app that cannot help.
    let control = progress.control;
    let verifying = crate::game_actions::verifying_files(progress);
    let aria = match (percent, control) {
        (_, TransferControl::OpenStore) if verifying => {
            format!("{label}. Manage verification in Steam.")
        }
        (Some(pct), TransferControl::Pause) => {
            format!("{verb}, {pct}%. Pause or cancel from the menu.")
        }
        (None, TransferControl::Pause) => format!("{verb}. Pause or cancel from the menu."),
        (Some(pct), TransferControl::OpenStore) => {
            format!("{verb}, {pct}%. Pause or manage this download in Steam.")
        }
        (None, TransferControl::OpenStore) => {
            format!("{verb}. Pause or manage this download in Steam.")
        }
        (Some(pct), TransferControl::None) => format!("{verb}, {pct}%."),
        (None, TransferControl::None) => format!("{verb}."),
    };
    // The action belongs to the transfer's own game, not to whichever card's
    // copy the page happens to show.
    let gid = progress
        .game_id
        .clone()
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| game.id.clone());
    let menu_game = gid.clone();
    let can_cancel = progress.can_cancel;
    let store_url = progress.store_url.clone();
    let menu_store_url = store_url.clone();
    let clickable = control == TransferControl::Pause
        || (control == TransferControl::OpenStore && store_url.is_some());
    let tooltip = match control {
        TransferControl::Pause => Some("Pause from the menu"),
        TransferControl::OpenStore if verifying => Some("Manage verification in Steam"),
        TransferControl::OpenStore => Some("Pause or manage this download in Steam"),
        TransferControl::None => None,
    };
    let mut pill = row()
        .key("gp-transfer")
        .role(if clickable { "button" } else { "status" })
        .label(aria)
        .h(CONTROL_H_HERO)
        .px(CONTROL_PAD_X_HERO)
        .gap(CONTROL_ICON_GAP)
        .center_y()
        .radius(RADIUS_PILL)
        .clip_rounded(RADIUS_PILL)
        .fill(exo_kit::track_fill());
    if clickable {
        let (enter, exit) = exo_kit::hover_mark_anim();
        pill = pill
            .hover(Ground::Void.control_hover())
            .press(Ground::Void.control_pressed())
            .hover_motion(enter, exit)
            .press_motion(enter, exit)
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut AppState| match control {
                TransferControl::Pause => s.pause_install(&gid),
                TransferControl::OpenStore => {
                    if let Some(url) = store_url.as_deref() {
                        s.open_external_url(url);
                    }
                }
                TransferControl::None => {}
            });
    }
    if clickable || can_cancel {
        pill = pill.on_secondary_press(move |s: &mut AppState, _, _| {
            s.open_context_menu_at_element(
                ContextMenuTarget::TransferActions {
                    game_id: menu_game.clone(),
                    can_cancel,
                    control,
                    store_url: menu_store_url.clone(),
                },
                "gp-transfer",
            );
        });
    }
    pill = pill.child(
        el().key("gp-transfer-fill")
            .absolute(0.0, 0.0)
            .w_frac(share)
            .h_full()
            .radius(RADIUS_PILL)
            .fill(FG.alpha(0.24))
            .inert()
            .a11y_hidden(),
    );
    if let Some(tip) = tooltip {
        pill = pill.help(tip);
    }
    if let Some(answer) = s.game_answer(&game.id) {
        use exo_kit::AnswerControl;
        let (glyph, kind, ink) = if matches!(answer, exo_kit::Answer::Done(_)) {
            (
                exo_kit::icon_check(scaled(16.0), exo_kit::good()),
                "check",
                FG,
            )
        } else {
            (
                exo_kit::icon_alert(scaled(16.0), exo_kit::bad()),
                "warning",
                exo_kit::bad(),
            )
        };
        return pill
            .answer_feedback(answer)
            .child(
                glyph
                    .key(format!("gp-transfer-{kind}"))
                    .transition(exo_kit::answer_transition(kind == "check")),
            )
            .child(text(answer.words()).font(type_control_hero()).color(ink));
    }
    let icon = match control {
        TransferControl::Pause => Some(icon_pause(scaled(16.0), FG)),
        TransferControl::OpenStore => Some(icon_external(scaled(16.0), FG)),
        TransferControl::None => None,
    };
    pill.children(
        (percent.is_none()).then(|| exo_kit::spinner("gp-transfer-activity", scaled(16.0), FG)),
    )
    .children(icon)
    .child(text(label).font(type_control_hero()).color(FG))
}

fn primary_control(
    s: &AppState,
    game: &Game,
    progress: Option<&InstallProgress>,
    queued: bool,
    paused: bool,
) -> El {
    let pending = s.pending_primary(game);
    let busy = s.game_page.primary_busy || pending.is_some();
    let removing = s.uninstalling(&game.id);
    let action = pending.unwrap_or_else(|| resolve_primary_action(game));
    if let Some(progress) = progress
        && pending.is_none()
    {
        return transfer_control(s, game, progress, action);
    }
    let pause = crate::game_actions::paused_for_game(s, game);
    if paused && pause.is_some_and(|p| !p.can_resume) {
        return Btn::primary("gp-paused", "Paused")
            .hero()
            .on_press(|st: &mut AppState| st.open_downloads());
    }
    let offline_key = format!("offline:{}", game.store);
    if !busy
        && !game.can_stop
        && !queued
        && !paused
        && let Some((label, _)) = s.launch_problem(&game.id, &game.store)
    {
        let store = game.store.clone();
        let id = game.id.clone();
        let confirm = label == "Play offline" && s.is_confirm_armed("gp-play-offline");
        return Btn::primary(
            "gp-play",
            if confirm {
                "Restart Steam offline?"
            } else {
                label
            },
        )
        .hero()
        .busy(!removing && label == "Installing requirements")
        .disabled(removing)
        .answer(s.game_answer(&id).or_else(|| s.answers.get(&offline_key)))
        .on_press_tx(move |s: &mut AppState, tx| {
            if !s.address_launch_problem(&id, &store, tx) {
                s.launch_game(&id)
            }
        });
    }
    let buy_url = hosted_buy_url(game);
    let paused = paused && !busy;
    let waiting = queued && !busy;
    let dequeue_armed = waiting && s.is_confirm_armed("gp-dequeue-transfer");
    let glyph = scaled(exo_kit::BtnSize::Hero.icon_size()).clamp(18.0, 28.0);
    let (key, label, icon, disabled) = if paused {
        (
            "gp-resume",
            "Resume download".to_string(),
            Some(icon_play(glyph, PRIMARY_FG)),
            busy,
        )
    } else if waiting {
        (
            "gp-queued",
            if dequeue_armed {
                "Remove from queue?".to_string()
            } else {
                "Queued".to_string()
            },
            None,
            false,
        )
    } else if game.can_stop && pending.is_none() {
        (
            "gp-stop",
            if busy { "Closing…" } else { "Close game" }.to_string(),
            Some(icon_stop(glyph, PRIMARY_FG)),
            busy,
        )
    } else if action == PrimaryActionKind::None && buy_url.is_some() {
        (
            "gp-buy",
            primary_cta_label(game, action, buy_url),
            Some(icon_external(glyph, PRIMARY_FG)),
            busy,
        )
    } else {
        let cta = if busy {
            match action {
                PrimaryActionKind::Play => "Starting game…",
                PrimaryActionKind::Install => "Starting install…",
                PrimaryActionKind::Update => "Starting update…",
                PrimaryActionKind::None => "Unavailable",
            }
            .to_string()
        } else {
            primary_cta_label(game, action, buy_url)
        };
        let ic = match action {
            PrimaryActionKind::Install | PrimaryActionKind::Update => {
                Some(icon_download(glyph, PRIMARY_FG))
            }
            PrimaryActionKind::Play => Some(icon_play(glyph, PRIMARY_FG)),
            PrimaryActionKind::None => None,
        };
        let key = match action {
            PrimaryActionKind::Update => "gp-update",
            PrimaryActionKind::Install => "gp-install",
            PrimaryActionKind::Play => "gp-play",
            PrimaryActionKind::None => "gp-unavailable",
        };
        (key, cta, ic, busy || action == PrimaryActionKind::None)
    };
    let gid = pause.map_or_else(|| game.id.clone(), |p| p.game_id.clone());
    let buy_target = buy_url.map(str::to_string);
    let can_stop = game.can_stop;
    let starting = busy && !paused && !waiting;
    let mut button = Btn::primary(key, label).hero();
    if dequeue_armed {
        button = button.aria_label("Remove this game from the download queue?");
    }
    if !busy
        && let Some(answer) = s
            .game_answer(&game.id)
            .or_else(|| s.answers.get(&offline_key))
            .or_else(|| s.answers.get(key))
    {
        button = button.answer(Some(answer));
    }
    button
        .icon_opt(icon)
        .busy(starting && action != PrimaryActionKind::None)
        .disabled(disabled || removing)
        .on_press_tx(move |st: &mut AppState, tx| {
            if paused {
                st.resume_download_game(&gid);
                return;
            }
            if waiting {
                if st.arm_game_confirm("gp-dequeue-transfer", tx) {
                    st.dequeue_game(&gid);
                }
                return;
            }
            if can_stop {
                st.stop_game_page(&gid);
                return;
            }
            if action == PrimaryActionKind::None
                && let Some(ref url) = buy_target
            {
                st.open_external_url(url);
                return;
            }
            match action {
                PrimaryActionKind::Update => st.update_game(&gid),
                PrimaryActionKind::Install => st.install_game(&gid),
                PrimaryActionKind::Play => st.launch_game(&gid),
                PrimaryActionKind::None => {}
            }
        })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn action_row(
    s: &AppState,
    game: &Game,
    base_game: &Game,
    progress: Option<&InstallProgress>,
    queued: bool,
    paused: bool,
    detail: Option<&str>,
    width: f32,
) -> El {
    let action_block_h = CONTROL_H_HERO
        + detail
            .map(|_| scaled(SPACE_8) + type_detail().line_px())
            .unwrap_or(0.0);
    // The Pinned group holds library cards, so Pin saves and reads the
    // base card's id even while an alternate store copy is the shown one. The
    // store-specific actions keep using the selected copy.
    let gid_pin = base_game.id.clone();
    let pinned = s.is_pinned_game(&base_game.id);
    let capture_title = game.title.clone();
    let icons = row()
        .key("gp2-action-icons")
        .h(CONTROL_H_HERO)
        .px(scaled(SPACE_8))
        .radius(RADIUS_PILL)
        .gap(scaled(SPACE_4))
        .center_y()
        .child(
            IconBtn::plain(
                "gp2-pin-button",
                if pinned { "Unpin" } else { "Pin" },
                if pinned {
                    icon_pin_filled(scaled(18.0), FG)
                } else {
                    icon_pin(scaled(18.0), FG)
                },
            )
            .checked(pinned)
            .on_press(move |st: &mut AppState| st.toggle_pin_game(&gid_pin))
            .press_on_return(),
        )
        .child(
            IconBtn::plain(
                "gp2-captures-button",
                "Screenshots and clips",
                icon_camera(scaled(18.0), FG),
            )
            .on_press(move |st: &mut AppState| {
                st.open_captures_for_game(&capture_title);
            })
            .press_on_return(),
        );
    // The three tools float over the hero on one pane of glass where the window draws it.
    let icons = if exo_kit::glass::liquid() && !crate::shell::modal_scrim_active(s) {
        exo_kit::glass::surface(icons, false)
    } else if exo_kit::glass::solid_fallback() {
        icons.fill(exo_kit::bar_still())
    } else {
        icons.fill(exo_kit::hover_fill())
    };
    el().key("gp2-action-row")
        .absolute(0.0, 0.0)
        .w(width)
        .h(action_block_h)
        .child(
            col()
                .w_full()
                .items_start()
                .child(
                    // The row hugs its buttons so the tour card can sit beside
                    // them instead of being pushed off the page by an invisible
                    // full-width box.
                    row()
                        .key("gp-actions")
                        .h(CONTROL_H_HERO)
                        .gap(scaled(SPACE_12))
                        .center_y()
                        .child(primary_control(s, game, progress, queued, paused))
                        .child(icons),
                )
                .children(detail.map(|detail| {
                    text(detail.to_string())
                        .key("gp2-transfer-detail")
                        .role("status")
                        .font(type_detail())
                        .color(fg_secondary())
                        .w_full()
                        .h(type_detail().line_px())
                        .mt(scaled(SPACE_8))
                        .truncate()
                })),
        )
}

pub(crate) fn featured_control(s: &AppState, game: &Game) -> (El, Option<String>) {
    let (progress, queued, paused, detail) = control_state(s, game);
    let control = primary_control(s, game, progress, queued, paused);
    (control, detail)
}

pub(super) fn control_state<'a>(
    s: &'a AppState,
    game: &Game,
) -> (Option<&'a InstallProgress>, bool, bool, Option<String>) {
    let progress = transfer_for_game(s.install_progress.as_ref(), game);
    let queued = is_queued_game(s, game);
    let paused_item = crate::game_actions::paused_for_game(s, game);
    let paused = progress.is_none() && paused_item.is_some();
    let queued = queued && !paused;
    let action = resolve_primary_action(game);
    let blocked = if progress.is_none()
        && !queued
        && !paused
        && !s.game_page.primary_busy
        && s.pending_primary(game).is_none()
    {
        unavailable_reason(game, action, hosted_buy_url(game))
    } else {
        None
    };
    let detail = progress
        .map(|progress| transfer_detail(progress, action))
        .or_else(|| {
            paused_item.map(|p| {
                let reason = p.reason.trim();
                if !p.can_resume || reason.starts_with("Paused") {
                    reason.to_owned()
                } else {
                    format!("Paused · {reason}")
                }
            })
        })
        .or_else(|| {
            s.game_answer(&game.id)
                .and_then(exo_kit::Answer::reason)
                .map(str::to_owned)
        })
        .or_else(|| {
            queued
                .then(|| s.install_queue.as_ref()?.held.clone())
                .flatten()
        })
        .or_else(|| {
            s.launch_problem(&game.id, &game.store)
                .map(|p| p.1.to_owned())
        })
        .or_else(|| blocked.map(str::to_string));
    (progress, queued, paused, detail)
}
