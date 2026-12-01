use crate::game_actions::{
    PrimaryActionKind, hosted_buy_url, install_verb, is_installing_game, is_noise_status,
    primary_cta_label, resolve_primary_action, transfer_for_game, transfer_meta_line,
    transfer_share, unavailable_reason,
};
use crate::game_perf::performance_rows;
use crate::game_props::properties_panel;
use crate::state::{AppState, ContextMenuTarget, InputMode};
use exo_kit::{
    Ambient, Btn, CONTROL_GAP, CONTROL_H_HERO, DISABLED_ALPHA, FG, Ground, HeroHeight, IconBtn,
    LABEL_VALUE_GAP, MOTION_IN, MOTION_OUT, PAGE_X, PANEL_GAP, PRESS_SCALE, PRIMARY_FG,
    RADIUS_PILL, Reading, SECTION_GAP, TOP_BAR_H, Tone, divider, fg_on_art, fg_secondary,
    hero_shade, icon_chevron_left, icon_download, icon_external, icon_pause, icon_play, icon_stop,
    meta_spans, panel, panel_row_ground, progress_bar, progress_bar_fill, status_line, store_logo,
    store_logo_mono, type_body, type_detail, type_display, type_metric_compact, type_metric_unit,
};
use exo_rpc::{Game, GameVariant, InstallProgress};
use rune::{Align, Cursor, El, SpringPair, SurfaceFit, Transition, col, el, row, text};

fn store_display_name(store: &str) -> String {
    match store.to_ascii_lowercase().as_str() {
        "steam" => "Steam".into(),
        "epic" => "Epic Games".into(),
        "gog" => "GOG".into(),
        "ea" => "EA".into(),
        "riot" => "Riot Games".into(),
        "xbox" => "Xbox".into(),
        "ubisoft" => "Ubisoft Connect".into(),
        "battlenet" => "Battle.net".into(),
        "amazon" => "Amazon Games".into(),
        "itch" => "itch.io".into(),
        "local" => "Added here".into(),
        other => other.to_string(),
    }
}

fn shared_row(game: &Game, ground: Ground) -> Option<El> {
    if !game.family_shared {
        return None;
    }
    let detail = match game.shared_by.as_deref().filter(|s| !s.is_empty()) {
        Some(who) => format!("Shared by {who}"),
        None => "Shared with your Steam Family".into(),
    };
    Some(
        exo_kit::ListRow::new("Steam Family")
            .key("gp-shared-badge")
            .ground(ground)
            .divider(false)
            .detail(Some(detail))
            .build(),
    )
}

fn sources_row(game: &Game, variants: &[GameVariant], locked: bool, ground: Ground) -> Option<El> {
    if variants.len() < 2 {
        return None;
    }
    let pills = variants.iter().map(|v| {
        let is_on = v.id == game.id;
        let vid = v.id.clone();
        let interactive = !locked && !is_on;
        let mut btn = row()
            .key(format!("gp-source-{}", v.id))
            .role("button")
            .label(store_display_name(&v.store))
            .checked(is_on)
            .focus_selected(is_on)
            .h(exo_kit::CONTROL_H_COMPACT - 2.0 * exo_kit::SEGMENT_PAD)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(if is_on { FG } else { exo_kit::TRANSPARENT })
            .hit()
            .disabled(locked)
            .focusable(!locked)
            .cursor(if locked {
                Cursor::NotAllowed
            } else if is_on {
                Cursor::Default
            } else {
                Cursor::Pointer
            })
            .motion(MOTION_OUT);
        if !locked {
            btn = exo_kit::focus_rings(btn, RADIUS_PILL);
        } else {
            btn = btn.opacity(DISABLED_ALPHA);
        }
        if interactive {
            btn = btn
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .hover(Ground::Glass.row_hover())
                .press(Ground::Glass.row_press())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .on_press(move |st: &mut AppState| st.select_game_source(&vid));
        }
        let logo = if is_on {
            store_logo_mono(&v.store, 14.0, PRIMARY_FG)
        } else {
            store_logo(&v.store, 14.0)
        };
        if let Some(logo) = logo {
            btn = btn.child(logo);
        }
        btn = btn.child(
            text(store_display_name(&v.store))
                .font(type_detail())
                .color(if is_on { PRIMARY_FG } else { FG }),
        );
        if v.update_available {
            btn = btn.child(
                el().size(5.0, 5.0)
                    .radius(RADIUS_PILL)
                    .fill(if is_on { PRIMARY_FG } else { FG })
                    .a11y_hidden(),
            );
        }
        btn
    });
    let group = row()
        .key("gp-sources-pill")
        .role("tablist")
        .label("Game sources")
        .focus_group()
        .h(exo_kit::CONTROL_H_COMPACT)
        .px(exo_kit::SEGMENT_PAD)
        .gap(2.0)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(exo_kit::quiet_on_glass())
        .children(pills);
    Some(
        exo_kit::ListRow::new("Source")
            .key("gp-sources-row")
            .ground(ground)
            .divider(false)
            .detail(Some("Which store's copy Play starts"))
            .control(group)
            .build(),
    )
}

fn primary_action_view(
    s: &AppState,
    game: &Game,
    progress: Option<&InstallProgress>,
    queued: bool,
    paused: bool,
    ground: Ground,
) -> (El, Option<El>) {
    let action = resolve_primary_action(game);
    let buy_url = hosted_buy_url(game);
    let busy = s.game_page.primary_busy;
    let waiting = queued && progress.is_none() && !busy;
    let share = progress.and_then(transfer_share);
    let percent = share.map(|v| (v * 100.0).round() as u64);

    let cancel_armed = progress.is_some() && s.is_confirm_armed("gp-cancel-transfer");
    let dequeue_armed = waiting && s.is_confirm_armed("gp-dequeue-transfer");
    let cancel_q = if action == PrimaryActionKind::Update {
        "Cancel update?"
    } else {
        "Cancel download?"
    };

    let (btn_key, label, icon, disabled, danger) = if let Some(prog) = progress {
        let verb = install_verb(prog, action);
        let text_label = if cancel_armed {
            cancel_q.to_string()
        } else if let Some(pct) = percent {
            format!("{verb} · {pct}%")
        } else {
            format!("{verb}…")
        };
        (
            "gp-transfer",
            text_label,
            None,
            !prog.can_cancel,
            cancel_armed,
        )
    } else if paused {
        (
            "gp-resume",
            "Resume download".into(),
            Some(icon_play(16.0, PRIMARY_FG)),
            busy,
            false,
        )
    } else if waiting {
        (
            "gp-queued",
            if dequeue_armed {
                "Remove this game from the download queue?".into()
            } else {
                "Queued".into()
            },
            None,
            false,
            dequeue_armed,
        )
    } else if game.can_stop {
        (
            "gp-stop",
            if busy {
                "Closing…".into()
            } else {
                "Close game".into()
            },
            Some(icon_stop(16.0, PRIMARY_FG)),
            busy,
            false,
        )
    } else if action == PrimaryActionKind::None && buy_url.is_some() {
        (
            "gp-buy",
            primary_cta_label(game, action, buy_url),
            Some(icon_external(16.0, PRIMARY_FG)),
            busy,
            false,
        )
    } else {
        let cta = if busy {
            match action {
                PrimaryActionKind::Play => "Starting game…",
                PrimaryActionKind::Install => "Starting install…",
                PrimaryActionKind::Update => "Starting update…",
                PrimaryActionKind::None => "Unavailable",
            }
            .into()
        } else {
            primary_cta_label(game, action, buy_url)
        };
        let ic = match action {
            PrimaryActionKind::Install | PrimaryActionKind::Update => {
                Some(icon_download(16.0, PRIMARY_FG))
            }
            PrimaryActionKind::Play => Some(icon_play(16.0, PRIMARY_FG)),
            PrimaryActionKind::None => None,
        };
        let dis = busy || action == PrimaryActionKind::None;
        let key = match action {
            PrimaryActionKind::Update => "gp-update",
            PrimaryActionKind::Install => "gp-install",
            PrimaryActionKind::Play => "gp-play",
            PrimaryActionKind::None => "gp-unavailable",
        };
        (key, cta, ic, dis, false)
    };

    let gid = game.id.clone();
    let buy_target = buy_url.map(str::to_string);
    let has_prog = progress.is_some();
    let can_cancel = progress.is_some_and(|p| p.can_cancel);
    let can_stop = game.can_stop;
    let starting = busy && !has_prog && !paused && !waiting;

    let builder = if danger {
        Btn::destructive(btn_key, label).ground(ground)
    } else {
        Btn::primary(btn_key, label)
    };
    let primary = builder
        .hero()
        .icon_opt(icon)
        .busy(starting && action != PrimaryActionKind::None)
        .disabled(disabled)
        .on_press_tx(move |st: &mut AppState, tx| {
            if has_prog {
                if can_cancel && st.arm_game_confirm("gp-cancel-transfer", tx) {
                    st.cancel_install(&gid);
                }
                return;
            }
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
        });

    let note = if let Some(prog) = progress {
        let meta = transfer_meta_line(prog, true);
        Some(
            col()
                .key("gp-transfer-note")
                .gap(LABEL_VALUE_GAP)
                .children(share.map(|sh| progress_bar(TRANSFER_BAR_W, sh as f32)))
                .children((!meta.is_empty()).then(|| {
                    text(meta)
                        .key("gp-transfer-meta")
                        .role("status")
                        .font(type_detail())
                        .color(fg_on_art())
                })),
        )
    } else if !waiting && !paused && !busy {
        unavailable_reason(game, action, buy_url).map(|reason| {
            text(reason)
                .key("gp-action-reason")
                .font(type_detail())
                .color(fg_on_art())
        })
    } else {
        None
    };
    (primary, note)
}

pub(crate) const HERO_MIN_H: f32 = 420.0;
pub(crate) const HERO_MAX_H: f32 = 680.0;
const HERO_ART_FRACTION: f32 = 0.65;
const PANELS_TOP_FRACTION: f32 = 0.665;
const PANEL_INSET_X: f32 = 28.0;
const TRANSFER_BAR_W: f32 = 240.0;
const BACK_TOP: f32 = TOP_BAR_H + 6.0;
const HERO_LOCKUP_MAX_W: f32 = 480.0;
const HERO_LOCKUP_MAX_H: f32 = 160.0;
const HERO_LOCKUP_MIN_W: f32 = 330.0;
const HERO_LOCKUP_MIN_H: f32 = 120.0;
const HERO_STACK_GAP: f32 = 18.0;

pub(crate) fn hero_lockup_slot_size(window_width: f32) -> (f32, f32) {
    let w = if window_width > 0.0 {
        window_width
    } else {
        1920.0
    };
    let t = ((w - 1280.0) / (1920.0 - 1280.0)).clamp(0.0, 1.0);
    let slot_w = (HERO_LOCKUP_MIN_W + (HERO_LOCKUP_MAX_W - HERO_LOCKUP_MIN_W) * t).round();
    let slot_h = (HERO_LOCKUP_MIN_H + (HERO_LOCKUP_MAX_H - HERO_LOCKUP_MIN_H) * t).round();
    (slot_w, slot_h)
}

fn identity(s: &AppState, game: &Game, scale: f32) -> El {
    let (slot_w, slot_h) = hero_lockup_slot_size(s.chrome.top_bar_width);
    let ready_logo = s
        .logo_image(game, scale, s.current_cache_room())
        .filter(|img| {
            img.is_ready()
                && img.error().is_none()
                && img.size().is_some_and(|[pw, ph]| pw > 0 && ph > 0)
        });
    let slot = col()
        .key("gp-hero-lockup")
        .w(slot_w)
        .h(slot_h)
        .justify_end()
        .items_start();
    if let Some(logo) = ready_logo {
        let (lw, lh) = match logo.size() {
            Some([pw, ph]) if pw > 0 && ph > 0 => {
                let aspect = pw as f32 / ph as f32;
                let w = (slot_h * aspect).min(slot_w);
                (w, (w / aspect).min(slot_h))
            }
            _ => (slot_w, slot_h),
        };
        slot.child(
            el().key("gp-hero-logo")
                .role("img")
                .label(game.title.clone())
                .w(lw)
                .h(lh)
                .pixels_fit(logo.pixels(), SurfaceFit::Fit)
                .surface_anchor(Align::Start, Align::End),
        )
    } else {
        slot.child(
            text(game.title.clone())
                .key("gp-hero-title")
                .role("heading")
                .font(type_display())
                .color(FG)
                .w(slot_w.max(HERO_LOCKUP_MAX_W))
                .max_lines(2),
        )
    }
}

fn achievements_panel(s: &AppState, ground: Ground) -> Option<El> {
    let ex = s.game_extras.as_ref()?;
    let total = ex.achievements_total.filter(|&t| t > 0)?;
    let unlocked = ex.achievements_unlocked?;
    let share = (unlocked as f32 / total as f32).clamp(0.0, 1.0);
    let pct = (share * 100.0).round() as u32;
    Some(
        panel("gp-achievements", Some("Achievements"), ground)
            .w(0.0)
            .grow(0.62)
            .min_w(200.0)
            .child(
                row()
                    .key("gp-ach-count")
                    .role("meter")
                    .label(format!("{unlocked} of {total} achievements"))
                    .mt(12.0)
                    .gap(LABEL_VALUE_GAP)
                    .items_end()
                    .child(
                        text(unlocked.to_string())
                            .font(type_metric_compact())
                            .color(FG),
                    )
                    .child(
                        text(format!("of {total}"))
                            .font(type_metric_unit())
                            .color(fg_secondary())
                            .pb(2.0),
                    ),
            )
            .child(
                el().w_full()
                    .mt(14.0)
                    .mb(LABEL_VALUE_GAP)
                    .child(progress_bar_fill(share)),
            )
            .child(
                text(format!("{pct}% unlocked"))
                    .font(type_detail())
                    .color(fg_secondary())
                    .pb(PANEL_GAP),
            ),
    )
}

fn joined(rows: Vec<El>) -> Vec<El> {
    let mut out = Vec::with_capacity(rows.len() * 2);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            out.push(divider());
        }
        out.push(r);
    }
    out
}

pub fn view(s: &AppState, base_game: &Game, scale: f32) -> El {
    let game = s.active_game_view(base_game);
    let vh = if s.chrome.window_height > 0.0 {
        s.chrome.window_height
    } else {
        1080.0
    };

    let portable = game.is_add_portable;
    let store_page = !game.owned && !game.installed && !portable;
    let installed_actions = game.installed && !portable;
    let artwork_enabled = !store_page && !portable && (game.owned || game.installed);

    let active_progress = transfer_for_game(s.install_progress.as_ref(), &game);
    let queued = s.install_queue.as_ref().is_some_and(|q| {
        q.queued_game_ids
            .iter()
            .any(|id| is_installing_game(&game, Some(id.as_str())))
    });
    let paused = active_progress.is_none()
        && s.install_queue.as_ref().is_some_and(|q| {
            q.paused_downloads
                .iter()
                .any(|p| p.can_resume && is_installing_game(&game, Some(p.game_id.as_str())))
        });
    let host_locked = s.game_page.primary_busy || active_progress.is_some();

    let hero_glass = !crate::shell::modal_scrim_active(s);
    let ground = Ground::from_media(hero_glass);
    let row_ground = panel_row_ground(ground);
    let art = s
        .hero_image(&game, scale)
        .filter(|img| img.is_ready() && img.error().is_none());
    let flight = s
        .cover_flight_id
        .clone()
        .unwrap_or_else(|| format!("deck:{}", base_game.id));
    let vw = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width
    } else {
        1920.0
    };
    let panels_top = (vh * PANELS_TOP_FRACTION).round();
    let zone_h = (panels_top - SECTION_GAP - PANEL_GAP).clamp(HERO_MIN_H, HERO_MAX_H);
    let panels_y = zone_h + SECTION_GAP + PANEL_GAP;
    let ambient = Ambient::new(
        format!("game-{}", base_game.id),
        art.as_ref().map(|img| img.pixels()),
    )
    .hero(HeroHeight::Points((vh * HERO_ART_FRACTION).round()))
    .focus(0.5, 0.22)
    .fade_from(0.5)
    .left_shade(0.55)
    .flight(Some(flight))
    .legible(
        vw,
        Reading::panels([0.0, panels_y, vw, (vh - panels_y).max(1.0)]),
    );

    let back_btn = Btn::quiet("gp-back", "Library")
        .aria_label("Back to Library")
        .icon(icon_chevron_left(16.0, FG))
        .ground(ground)
        .on_press_tx(|st: &mut AppState, tx| {
            st.input_mode = InputMode::Pointer;
            st.close_game_page_tx(tx);
        });

    let (primary, note) = primary_action_view(s, &game, active_progress, queued, paused, ground);
    let mut actions = row()
        .key("gp-actions")
        .gap(CONTROL_GAP)
        .center_y()
        .child(primary);
    if let Some(prog) = active_progress
        && prog.can_cancel
    {
        let gid_pause = game.id.clone();
        actions = actions.child(
            IconBtn::quiet(
                "gp-pause-transfer",
                if resolve_primary_action(&game) == PrimaryActionKind::Update {
                    "Pause update"
                } else {
                    "Pause download"
                },
                icon_pause(16.0, FG),
            )
            .size_px(exo_kit::CONTROL_H_HERO)
            .ground(ground)
            .on_press(move |st: &mut AppState| st.pause_install(&gid_pause)),
        );
    }
    if installed_actions {
        let id_folder = game.id.clone();
        actions = actions.child(
            Btn::quiet("gp-folder", "Open folder")
                .hero()
                .ground(ground)
                .on_press(move |st: &mut AppState| st.open_game_folder(&id_folder)),
        );
    }
    let more_open = matches!(
        s.context_menu.as_ref().map(|m| &m.target),
        Some(ContextMenuTarget::GameCard(cid)) if cid == &base_game.id
    );
    let id_more = base_game.id.clone();
    actions = actions.child(
        Btn::quiet("gp-more", "More")
            .aria_label(format!("More for {}", game.title))
            .hero()
            .ground(ground)
            .expanded(more_open)
            .on_press(move |st: &mut AppState| {
                st.input_mode = InputMode::Pointer;
                st.open_context_menu_at_element(
                    ContextMenuTarget::GameCard(id_more.clone()),
                    "gp-more",
                );
            }),
    );

    let transfer_words = active_progress.map(|p| {
        let verb = install_verb(p, resolve_primary_action(&game));
        match transfer_share(p) {
            Some(sh) => format!("{verb} · {}%", (sh * 100.0).round() as u64),
            None => format!("{verb}…"),
        }
    });
    let groups = crate::library::game_meta_groups(&game, transfer_words, true);
    let meta = meta_spans(&groups);

    let status = s
        .game_page
        .status_msg
        .as_ref()
        .filter(|m| !m.trim().is_empty() && !is_noise_status(m))
        .map(|m| {
            status_line(m.clone(), Tone::Neutral)
                .key("gp-live-status")
                .role("status")
                .color(fg_on_art())
                .transition(Transition::opacity().springs(SpringPair::new(MOTION_OUT, MOTION_OUT)))
        });

    let line = rune::text::measure("A", &[], type_body(), None).1;
    let lines_below = f32::from(u8::from(note.is_some()) + u8::from(status.is_some()));
    let below = lines_below * (LABEL_VALUE_GAP + line);
    let actions_top = zone_h - below - CONTROL_H_HERO;
    let meta_top = actions_top - HERO_STACK_GAP - line;
    let mut readings = vec![Reading::text([
        PAGE_X,
        meta_top,
        crate::library::meta_width(&groups),
        line,
    ])];
    if below > 0.0 {
        readings.push(Reading::text([
            PAGE_X,
            actions_top + CONTROL_H_HERO,
            HERO_LOCKUP_MAX_W,
            below,
        ]));
    }
    if s.logo_image(&game, scale, s.current_cache_room())
        .filter(|img| img.is_ready() && img.error().is_none())
        .is_none()
    {
        let widest = hero_lockup_slot_size(vw).0.max(HERO_LOCKUP_MAX_W);
        let (w, h) = rune::text::measure(&game.title, &[], type_display(), Some(widest));
        let h = h.min(type_display().line_px() * 2.0);
        readings.push(Reading::large([
            PAGE_X,
            meta_top - HERO_STACK_GAP - h,
            w,
            h,
        ]));
    }
    let shade = ambient.shade_under(vh, &readings);
    let widest = readings
        .iter()
        .map(|reading| reading.rect[2])
        .fold(0.0, f32::max);
    let ambient = ambient.build(vh);

    let lockup = col()
        .key("gp-lockup")
        .self_start()
        .min_w(PAGE_X - PANEL_INSET_X + widest)
        .pl(PAGE_X - PANEL_INSET_X)
        .child(hero_shade("gp-lockup", shade))
        .child(identity(s, &game, scale))
        .child(el().mt(HERO_STACK_GAP).child(meta))
        .child(actions.mt(HERO_STACK_GAP))
        .children(note.map(|n| n.mt(LABEL_VALUE_GAP)))
        .children(status.map(|n| n.mt(LABEL_VALUE_GAP)));

    let stage = col()
        .key("gp-stage")
        .w_full()
        .h(zone_h)
        .pt(BACK_TOP)
        .px(PANEL_INSET_X)
        .justify_between()
        .child(row().child(back_btn))
        .child(lockup);

    let drive_slowed = s
        .game_extras
        .as_ref()
        .and_then(|e| e.drive_heat.as_ref())
        .is_some_and(|h| h.slowed_seconds > 0.0);

    let mut panels = row()
        .key("gp-panels")
        .w_full()
        .mt(SECTION_GAP + PANEL_GAP)
        .px(PANEL_INSET_X)
        .gap(PANEL_GAP)
        .items_stretch()
        .transition(Transition::opacity().springs(SpringPair::new(MOTION_IN, MOTION_OUT)));

    if installed_actions {
        let mut rows = Vec::new();
        if drive_slowed {
            rows.push(
                exo_kit::ListRow::new("Drive")
                    .key("gp-drive-heat")
                    .ground(row_ground)
                    .error(Some("Your drive ran hot and slowed this game."))
                    .divider(false)
                    .build(),
            );
        }
        rows.extend(performance_rows(s, &game));
        let perf = panel("gp-perf-card", Some("Performance"), ground)
            .w(0.0)
            .grow(1.1)
            .min_w(340.0)
            .children(joined(rows));
        panels = panels.child(perf);
    }

    let mut lead_rows: Vec<El> = Vec::new();
    lead_rows.extend(sources_row(
        &game,
        &base_game.variants,
        host_locked || s.game_page.art_action.is_some(),
        row_ground,
    ));
    lead_rows.extend(shared_row(&game, row_ground));
    if installed_actions {
        panels = panels.child(
            properties_panel(s, &game, ground, lead_rows)
                .w(0.0)
                .grow(1.0)
                .min_w(320.0),
        );
    } else if artwork_enabled || !lead_rows.is_empty() {
        let mut rows = lead_rows;
        if artwork_enabled {
            rows.push(
                exo_kit::ListRow::new("Cover")
                    .key("gp-art-row")
                    .ground(row_ground)
                    .divider(false)
                    .control(crate::game_props::artwork_tools(s, &game, host_locked))
                    .build(),
            );
        }
        panels = panels.child(
            panel("gp-props-card", Some("Properties"), ground)
                .w(0.0)
                .grow(1.0)
                .min_w(320.0)
                .children(joined(rows)),
        );
    }
    panels = panels.children(achievements_panel(s, ground));

    let mut dismiss_slot =
        el().key("gp-dismiss-slot")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    if s.armed_confirm.is_some() || s.game_page.pending_choice.is_some() {
        dismiss_slot = dismiss_slot.child(
            el().key("gp-confirm-dismiss")
                .role("button")
                .label("Cancel confirmation")
                .focusable(true)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .hit()
                .on_press(|st: &mut AppState| {
                    st.disarm_confirm();
                    st.game_page.pending_choice = None;
                }),
        );
    }

    col()
        .key(format!("game-page-{}", base_game.id))
        .w_full()
        .min_h(vh)
        .pb(SECTION_GAP)
        .child(ambient)
        .child(dismiss_slot)
        .child(stage)
        .child(panels)
        .children(crate::game_perf::perf_sheet_overlay(s, &game))
}

#[cfg(test)]
mod tests {
    use crate::game_actions::{
        PrimaryActionKind, ban_question, buy_label, compress_shown, compress_words,
        default_section_id, download_question, format_eta, format_size, format_speed,
        frame_gen_word, hosted_buy_url, install_verb, is_noise_status, optimize_word,
        primary_cta_label, resolve_primary_action, sections_for, shader_word, transfer_meta_line,
        transfer_percent, unavailable_reason, upscaler_line_word, upscaler_view,
    };
    use crate::shell;
    use crate::state::{AppState, HostStatus};
    use exo_rpc::{
        AntiCheatLaunch, CompressProgressEvent, CompressState, DlssStatus, DlssStatusItem,
        FrameGenMod, Game, GameAchievementsEvent, GameContent, GameProperties, GameSettingsState,
        GameVariant, HostEvent, InstallProgress, PropertyChoice, ShaderStatus,
    };
    use rune::motion_gate::Run;
    use rune::render::KIND_BACKDROP_BLUR;
    use rune::{Env, Runtime};

    #[test]
    fn hero_fills_spare_window_height_so_short_pages_leave_no_empty_band() {
        let mut state = AppState::with_demo_games();
        state.open_game_page("demo:cyberpunk");
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1400.0), Env::new(true, 1.0));
        for i in 0..4 {
            rt.frame(i as f64 / 60.0);
            rt.settle_all();
        }
        let (stage, _) = rt.presented("gp-stage").expect("gp-stage");
        assert!(
            stage[3] > super::HERO_MIN_H + 1.0 && stage[3] <= super::HERO_MAX_H + 1.0,
            "hero height {}",
            stage[3]
        );
    }

    #[test]
    fn game_page_equal_cards_stat_baselines_and_blur_cap() {
        let mut state = AppState::with_demo_games();
        state.games[0].last_played_utc = Some("2026-11-22T18:00:00Z".into());
        state.open_game_page("demo:cyberpunk");
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let blurs = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
            .count();
        assert_eq!(blurs, 0);
        let glass_shapes = rt.liquid_glass_frame().shapes.len();
        assert!(
            glass_shapes <= exo_kit::EXO_MAX_BACKDROP_BLURS,
            "Game page exceeded EXO_MAX_BACKDROP_BLURS: {glass_shapes}"
        );
        assert!(
            glass_shapes >= 7,
            "Game page should render real Liquid Glass across top bar and hero controls, got {glass_shapes}"
        );

        let (perf_rect, _) = rt
            .presented("gp-perf-card")
            .expect("gp-perf-card presented");
        let (props_rect, _) = rt
            .presented("gp-props-card")
            .expect("gp-props-card presented");
        assert!(
            (perf_rect[1] - props_rect[1]).abs() <= 1.0,
            "top cards not aligned: perf_y={} props_y={}",
            perf_rect[1],
            props_rect[1]
        );
        assert!(
            rt.presented("gp-graphics-features-card").is_none(),
            "graphics features card should be folded into Optimize"
        );
        assert!(
            rt.presented("gp-fc-row").is_none(),
            "frame cap row should be removed"
        );

        let (ach_rect, _) = rt
            .presented("gp-achievements")
            .expect("achievements panel presented");
        assert!(
            (ach_rect[1] - perf_rect[1]).abs() <= 1.0 && (ach_rect[3] - perf_rect[3]).abs() <= 1.0,
            "panels share one top and height: perf {perf_rect:?} achievements {ach_rect:?}"
        );
        assert!(
            (props_rect[3] - perf_rect[3]).abs() <= 1.0,
            "panels share one height: perf {perf_rect:?} props {props_rect:?}"
        );
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("34 of 57 achievements")),
            "achievements count is named"
        );
        assert!(
            rt.presented("gp-stats-pill").is_none()
                && rt
                    .presented(&format!("gp-poster-{}", rt.state.games[0].id))
                    .is_none(),
            "no small cover or stats pill beside the hero: the art shows once"
        );
    }

    #[test]
    fn game_page_properties_pill_and_confirm_button_motion_gate() {
        for reduce_motion in [false, true] {
            let mut state = AppState::with_demo_games();
            state.settings.reduce_motion = reduce_motion;
            state.open_game_page("demo:cyberpunk");
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            let mut run = Run::new(rt, 120.0);
            run.idle(0.5);
            run.step();

            run.act("switch to Installed files tab", |rt| {
                Run::tap(rt, "gp-prop-tab-1")
            });
            run.play(0.4);
            run.act("arm uninstall confirm button", |rt| {
                Run::tap(rt, "gp-uninstall")
            });
            run.play(0.3);
            run.act("switch to Betas tab", |rt| Run::tap(rt, "gp-prop-tab-2"));
            run.play(0.4);
            run.act("switch back to Installed files tab", |rt| {
                Run::tap(rt, "gp-prop-tab-1")
            });
            run.play(0.4);

            let findings: Vec<_> = run
                .finish()
                .into_iter()
                .filter(|f| {
                    if f.kind == "pop-out" && f.element.contains("gp-props-pill") {
                        return false;
                    }
                    if reduce_motion && matches!(f.kind, "jump" | "text-swap") {
                        return false;
                    }
                    true
                })
                .collect();
            assert!(
                findings.is_empty(),
                "game_page motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
            );
        }
    }

    #[test]
    fn entitlement_and_primary_action_match_react() {
        let mut g = Game {
            id: "steam:10".into(),
            title: "Test".into(),
            store: "steam".into(),
            installed: true,
            owned: true,
            ..Default::default()
        };
        assert_eq!(resolve_primary_action(&g), PrimaryActionKind::Play);
        assert_eq!(primary_cta_label(&g, PrimaryActionKind::Play, None), "Play");

        g.update_available = true;
        assert_eq!(resolve_primary_action(&g), PrimaryActionKind::Update);
        assert_eq!(
            primary_cta_label(&g, PrimaryActionKind::Update, None),
            "Update"
        );

        g.entitlement_state = Some("notOwned".into());
        g.buy_url = Some("https://store.steampowered.com/app/10".into());
        assert_eq!(resolve_primary_action(&g), PrimaryActionKind::None);
        assert_eq!(
            hosted_buy_url(&g),
            Some("https://store.steampowered.com/app/10")
        );
        assert_eq!(
            primary_cta_label(&g, PrimaryActionKind::None, hosted_buy_url(&g)),
            "Buy again"
        );

        g.entitlement_state = Some("unverified".into());
        assert_eq!(hosted_buy_url(&g), None);
        assert_eq!(
            unavailable_reason(&g, PrimaryActionKind::None, None),
            Some("Exo could not confirm you own this game. Open it from its store app.")
        );

        assert_eq!(buy_label("steam"), "Buy on Steam");
        assert_eq!(buy_label("gog"), "Buy on GOG");
        assert_eq!(buy_label("epic"), "Buy in browser");

        let unowned = Game {
            id: "steam:20".into(),
            title: "Store Game".into(),
            store: "steam".into(),
            installed: false,
            owned: false,
            buy_url: Some("https://store.steampowered.com/app/20".into()),
            ..Default::default()
        };
        assert_eq!(
            primary_cta_label(&unowned, PrimaryActionKind::None, hosted_buy_url(&unowned)),
            "Buy on Steam"
        );
    }

    #[test]
    fn transfer_progress_speed_and_eta_format_correctly() {
        let prog = InstallProgress {
            game_id: Some("steam:10".into()),
            phase: "downloading".into(),
            percent: 50.0,
            bytes_downloaded: 1_073_741_824,
            bytes_to_download: 2_147_483_648,
            bytes_per_second: 10_485_760,
            status: None,
            can_cancel: true,
            is_active: true,
        };
        assert_eq!(transfer_percent(&prog), Some(50.0));
        assert_eq!(
            install_verb(&prog, PrimaryActionKind::Install),
            "Downloading"
        );
        assert_eq!(install_verb(&prog, PrimaryActionKind::Update), "Updating");
        assert_eq!(format_size(1_073_741_824), "1.0 GB");
        assert_eq!(format_speed(10_485_760).as_deref(), Some("10.0 MB/s"));
        assert!(format_eta(&prog).is_some());
        let meta = transfer_meta_line(&prog, true);
        assert!(meta.contains("1.0 GB / 2.0 GB"));
        assert!(meta.contains("10.0 MB/s"));
    }

    #[test]
    fn performance_words_match_react_for_all_states() {
        let dlss = DlssStatus {
            ok: Some(true),
            items: vec![DlssStatusItem {
                key: "1".into(),
                file_name: "nvngx_dlss.dll".into(),
                display_name: Some("DLSS".into()),
                current_version: Some("310.1.0".into()),
                latest_version: Some("310.2.1".into()),
                state: Some("outdated".into()),
                can_update: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        };
        let v = upscaler_view(Some(&dlss));
        assert_eq!(upscaler_line_word(&v, None).text, "1 update");

        let ac_dlss = DlssStatus {
            ok: Some(true),
            anti_cheat: Some("Easy Anti-Cheat".into()),
            consent: Some("available".into()),
            items: dlss.items.clone(),
            ..Default::default()
        };
        let ac_view = upscaler_view(Some(&ac_dlss));
        assert_eq!(
            upscaler_line_word(&ac_view, None).text,
            "Uses Easy Anti-Cheat"
        );
        assert_eq!(
            ban_question("Easy Anti-Cheat"),
            "Allow upscaler updates and risk an Easy Anti-Cheat ban?"
        );
        assert_eq!(
            ban_question("BattlEye"),
            "Allow upscaler updates and risk a BattlEye ban?"
        );

        let fg = FrameGenMod {
            ok: true,
            state: "broken".into(),
            reason: Some("replaced".into()),
            mod_name: Some("OptiScaler".into()),
            ..Default::default()
        };
        let w = frame_gen_word(&fg).unwrap();
        assert!(w.bad);
        assert_eq!(
            w.text,
            "OptiScaler replaced Exo’s loader. Open Properties to review the upscaler files."
        );

        let gs = GameSettingsState {
            ok: true,
            supported: Some(true),
            found: Some(true),
            standing: Some("applied".into()),
            ..Default::default()
        };
        assert_eq!(
            optimize_word(&gs, false, false, false, Some("yourChangesKept")).text,
            "Applied with your changes kept"
        );
        assert_eq!(
            optimize_word(&gs, false, false, false, Some("putBackAfterUpdate")).text,
            "Applied again after an update"
        );
        assert_eq!(
            optimize_word(&gs, true, false, false, None).text,
            "Putting back"
        );

        let sh = ShaderStatus {
            ok: true,
            state: "noApp".into(),
            ..Default::default()
        };
        assert_eq!(
            shader_word(&sh).unwrap().text,
            "Exo Shaders is missing from this install. Reinstall Exo to repair it."
        );
    }

    #[test]
    fn compress_and_properties_sections_match_react() {
        let c = CompressState {
            state: "compressed".into(),
            saved: 19_649_475_379,
            ..Default::default()
        };
        assert!(compress_shown(&c));
        assert_eq!(compress_words(&c), "Saved 18 GB");

        let refused = CompressState {
            state: "refused".into(),
            ..Default::default()
        };
        assert!(!compress_shown(&refused));

        let props = GameProperties {
            ok: true,
            anti_cheat_launch: Some(AntiCheatLaunch {
                value: "with".into(),
                detail: "Offline".into(),
            }),
            beta: Some("".into()),
            beta_choices: vec![PropertyChoice {
                value: "".into(),
                label: "None".into(),
                ..Default::default()
            }],
            content_label: "DLC".into(),
            content: Some(vec![GameContent {
                id: "1".into(),
                name: "Pack".into(),
                enabled: false,
                size_bytes: Some(2_147_483_648),
                toggle: true,
                state: None,
            }]),
            ..Default::default()
        };
        let secs = sections_for(&props);
        assert_eq!(secs.len(), 5);
        assert_eq!(
            default_section_id(&secs),
            crate::game_actions::PropsSectionId::General
        );
        assert_eq!(
            download_question("Pack", Some(2_147_483_648)),
            "Download Pack (2.0 GB)?"
        );
        assert!(is_noise_status("Uninstalled."));
        assert!(!is_noise_status("Could not open folder."));
    }

    #[test]
    fn connected_mode_has_no_fake_perf_data_and_handles_events() {
        let mut s = AppState::for_host_pipe();
        s.status = HostStatus::Connected;
        s.games.push(Game {
            id: "steam:1091500".into(),
            title: "Cyberpunk 2077".into(),
            store: "steam".into(),
            installed: true,
            owned: true,
            variants: vec![
                GameVariant {
                    id: "steam:1091500".into(),
                    store: "steam".into(),
                    installed: true,
                    owned: true,
                    ..Default::default()
                },
                GameVariant {
                    id: "gog:1423049311".into(),
                    store: "gog".into(),
                    installed: false,
                    owned: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        s.open_game_page("steam:1091500");
        assert!(s.game_page.settings.is_none());
        assert!(s.game_page.dlss.is_none());
        assert!(s.game_page.frame_gen.is_none());
        assert!(s.game_page.shaders.is_none());
        assert!(s.game_page.hdr_game.is_none());
        assert!(s.game_page.compress.is_none());

        let redrew_ach = s.apply_host_event(HostEvent::GameAchievements(GameAchievementsEvent {
            id: "steam:1091500".into(),
            unlocked: 15,
            total: 50,
        }));
        assert!(redrew_ach);
        assert_eq!(
            s.game_extras.as_ref().and_then(|e| e.achievements_unlocked),
            Some(15)
        );
        assert_eq!(
            s.game_extras.as_ref().and_then(|e| e.achievements_total),
            Some(50)
        );

        let redrew_comp = s.apply_host_event(HostEvent::CompressProgress(CompressProgressEvent {
            id: "steam:1091500".into(),
            compress: CompressState {
                state: "compressing".into(),
                percent: Some(0.55),
                ..Default::default()
            },
        }));
        assert!(redrew_comp);
        assert_eq!(
            s.game_page.compress.as_ref().map(|c| c.state.as_str()),
            Some("compressing")
        );
    }

    #[test]
    fn game_page_interactive_perf_props_and_hero_states() {
        let mut state = AppState::with_demo_games();
        state.games[0].family_shared = true;
        state.games[0].shared_by = Some("Alex".into());
        state.games[0].variants = vec![
            GameVariant {
                id: "demo:cyberpunk".into(),
                store: "steam".into(),
                installed: true,
                owned: true,
                ..Default::default()
            },
            GameVariant {
                id: "gog:cyberpunk".into(),
                store: "gog".into(),
                installed: false,
                owned: true,
                update_available: true,
                ..Default::default()
            },
        ];
        if let Some(ref mut p) = state.game_props {
            p.anti_cheat_launch = Some(AntiCheatLaunch {
                value: "with".into(),
                detail: "Play without EAC (offline only)".into(),
            });
            p.through_steam = Some(false);
            p.shader_cache_bytes = Some(420_000_000);
        }
        if let Some(ref mut gs) = state.game_page.settings {
            gs.smooth_motion = Some(false);
        }
        state.open_game_page("demo:cyberpunk");

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.presented("gp-shared-badge").is_some());
        assert!(rt.presented("gp-sources-pill").is_some());
        assert!(rt.presented("gp-perf-upscalers").is_some());
        assert!(rt.presented("gp-perf-shaders").is_some());
        assert!(rt.presented("gp-hdr-select").is_some());
        assert!(rt.presented("gp-optimize-row").is_some());
        assert!(rt.presented("gp-smooth-motion-switch").is_some());
        assert!(rt.presented("gp-props-cloud-sync").is_some());
        assert!(rt.presented("props-through-steam-switch").is_some());
        assert!(rt.presented("gp-anticheat-select").is_some());

        rt.update(|_, tx| tx.scroll_into_view("gp-smooth-motion-switch"));
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        let (sx, sy) = rt
            .find("gp-smooth-motion-switch")
            .expect("gp-smooth-motion-switch");
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state
                .game_page
                .settings
                .as_ref()
                .and_then(|g| g.smooth_motion),
            Some(true)
        );

        let (ox, oy) = rt.find("gp-optimize-row").expect("gp-optimize-row");
        rt.pointer_down(ox, oy);
        rt.pointer_up(ox, oy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.is_confirm_armed("gp-optimize-putback"));
        rt.pointer_down(ox, oy);
        rt.pointer_up(ox, oy);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state
                .game_page
                .settings
                .as_ref()
                .and_then(|g| g.standing.as_deref()),
            Some("off")
        );

        let (t1x, t1y) = rt.find("gp-prop-tab-1").expect("Installed files tab");
        rt.pointer_down(t1x, t1y);
        rt.pointer_up(t1x, t1y);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("gp-compress-start").is_some());
        assert!(rt.presented("gp-rebuild-shaders").is_some());
        assert!(rt.presented("gp-folder-select").is_some());

        let (t2x, t2y) = rt.find("gp-prop-tab-2").expect("Betas tab");
        rt.pointer_down(t2x, t2y);
        rt.pointer_up(t2x, t2y);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("gp-beta-select").is_some());
        assert!(rt.presented("gp-beta-code-input").is_some());

        let (t3x, t3y) = rt.find("gp-prop-tab-3").expect("DLC tab");
        rt.pointer_down(t3x, t3y);
        rt.pointer_up(t3x, t3y);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("gp-dlc-2138330").is_some());

        let (t4x, t4y) = rt.find("gp-prop-tab-4").expect("Artwork tab");
        rt.pointer_down(t4x, t4y);
        rt.pointer_up(t4x, t4y);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("gp-art-replace").is_some());
        assert!(rt.presented("gp-art-refresh").is_some());
    }

    #[test]
    fn phase_b_game_page_disabled_switches_source_checked_and_dismiss_layer() {
        let mut state = AppState::with_demo_games();
        state.games[0].variants = vec![
            GameVariant {
                id: "demo:cyberpunk".into(),
                store: "steam".into(),
                installed: true,
                owned: true,
                ..Default::default()
            },
            GameVariant {
                id: "gog:cyberpunk".into(),
                store: "gog".into(),
                installed: false,
                owned: true,
                ..Default::default()
            },
        ];
        if let Some(ref mut p) = state.game_props {
            p.through_steam = Some(false);
        }
        if let Some(ref mut gs) = state.game_page.settings {
            gs.smooth_motion = Some(false);
            gs.running = Some(true);
        }
        state.pc.hdr = Some(exo_rpc::HdrState {
            supported: true,
            ..Default::default()
        });
        state.game_page.hdr_game = Some(exo_rpc::HdrGame {
            ok: true,
            cursor_fix: false,
            mode: Some("auto".into()),
            ..Default::default()
        });
        state.game_page.hdr_busy = true;
        state.game_page.props_busy = Some("throughSteam".into());
        state.open_game_page("demo:cyberpunk");

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes.iter().any(|(_, n)| {
                n.label() == Some("Steam") && format!("{:?}", n.toggled()).contains("True")
            }),
            "active game source pill must expose checked state"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Steam Input") && n.is_disabled()),
            "props-through-steam-switch must be disabled while busy"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Smooth Motion") && n.is_disabled()),
            "gp-smooth-motion-switch must be disabled while game is running"
        );

        let (sm_x, sm_y) = rt
            .find("gp-smooth-motion-switch")
            .expect("gp-smooth-motion-switch");
        rt.pointer_down(sm_x, sm_y);
        rt.pointer_up(sm_x, sm_y);
        rt.frame(2.0 / 60.0);
        assert_eq!(
            rt.state
                .game_page
                .settings
                .as_ref()
                .and_then(|g| g.smooth_motion),
            Some(false),
            "disabled smooth motion switch must not toggle"
        );

        rt.update(|s, tx| {
            s.arm_game_confirm("gp-uninstall", tx);
            s.game_page.pending_choice = Some(crate::game_actions::PendingChoice {
                row: "language".into(),
                key: "language".into(),
                value: "fr".into(),
                question: "Download 1.0 GB?".into(),
                danger: false,
            });
        });
        rt.frame(3.0 / 60.0);
        assert!(rt.presented("gp-confirm-dismiss").is_some());
        rt.pointer_down(10.0, 100.0);
        rt.pointer_up(10.0, 100.0);
        rt.frame(4.0 / 60.0);
        assert!(rt.state.armed_confirm.is_none());
        assert!(rt.state.game_page.pending_choice.is_none());
    }

    fn rects_intersect(a: [f32; 4], b: [f32; 4]) -> bool {
        let eps = 0.5;
        a[0] + a[2] > b[0] + eps
            && b[0] + b[2] > a[0] + eps
            && a[1] + a[3] > b[1] + eps
            && b[1] + b[3] > a[1] + eps
    }

    fn rect_within_viewport(r: [f32; 4], w: f32, h: f32) -> bool {
        r[2] > 0.0
            && r[3] > 0.0
            && r[0] >= -0.5
            && r[1] >= -0.5
            && r[0] + r[2] <= w + 0.5
            && r[1] + r[3] <= h + 0.5
    }

    fn make_synthetic_emblem_logo_rgba(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let set_px = |buf: &mut [u8], x: u32, y: u32, c: [u8; 4]| {
            if x < w && y < h {
                let idx = ((y * w + x) * 4) as usize;
                buf[idx] = c[0];
                buf[idx + 1] = c[1];
                buf[idx + 2] = c[2];
                buf[idx + 3] = c[3];
            }
        };
        let fill_rect = |buf: &mut [u8], x0: u32, y0: u32, rw: u32, rh: u32, c: [u8; 4]| {
            for y in y0..(y0 + rh).min(h) {
                for x in x0..(x0 + rw).min(w) {
                    set_px(buf, x, y, c);
                }
            }
        };
        let ink = [rgb[0], rgb[1], rgb[2], 255];
        let cx = w / 2;
        let emb_top = h / 12;
        let emb_h = h * 42 / 100;
        let emb_half = h * 26 / 100;
        for dy in 0..emb_h {
            let t = dy as f32 / emb_h.max(1) as f32;
            let x_left = cx.saturating_sub(((1.0 - t) * emb_half as f32) as u32);
            let x_right = cx + ((1.0 - t) * emb_half as f32) as u32;
            let thick = (h / 18).max(4);
            for dx in 0..thick {
                set_px(&mut rgba, x_left + dx, emb_top + dy, ink);
                set_px(&mut rgba, x_right.saturating_sub(dx), emb_top + dy, ink);
            }
        }
        let bar_y = h * 58 / 100;
        let bar_h = h * 34 / 100;
        let margin = w / 24;
        let usable = w.saturating_sub(margin * 2);
        let glyphs = 7u32;
        let step = usable / glyphs;
        let stroke = (bar_h / 5).max(5);
        for g in 0..glyphs {
            let gx = margin + g * step;
            let gw = (step * 78 / 100).max(stroke * 2);
            fill_rect(&mut rgba, gx, bar_y, stroke, bar_h, ink);
            fill_rect(&mut rgba, gx, bar_y, gw, stroke, ink);
            if g % 2 == 0 {
                fill_rect(&mut rgba, gx + gw - stroke, bar_y, stroke, bar_h, ink);
                fill_rect(
                    &mut rgba,
                    gx,
                    bar_y + bar_h / 2 - stroke / 2,
                    gw,
                    stroke,
                    ink,
                );
            } else {
                fill_rect(&mut rgba, gx, bar_y + bar_h - stroke, gw, stroke, ink);
                fill_rect(
                    &mut rgba,
                    gx + gw - stroke,
                    bar_y + bar_h / 2,
                    stroke,
                    bar_h / 2,
                    ink,
                );
            }
        }
        rgba
    }

    #[test]
    fn hero_glass_pills_stay_above_the_page_at_every_window_size() {
        use rune::render::{KIND_LAYER, KIND_LIQUID_GLASS};
        for (vw, vh) in [(1920.0_f32, 1080.0_f32), (1280.0_f32, 800.0_f32)] {
            let mut state = AppState::with_demo_games();
            state.chrome.top_bar_width = vw;
            state.chrome.window_height = vh;
            state.games[0].id = "steam:1091500".into();
            state.games[0].family_shared = true;
            state.games[0].shared_by = Some("Alex".into());
            state.open_game_page("steam:1091500");
            let mut rt = Runtime::new(state, shell::view, (vw, vh), Env::new(true, 1.0));
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
            for i in 0..90 {
                rt.frame(i as f64 / 60.0);
            }
            let (back, _) = rt.presented("gp-back").expect("back pill");
            let glass: Vec<(usize, [f32; 4])> = rt
                .instances
                .iter()
                .enumerate()
                .filter(|(_, i)| i.params[1] == KIND_LIQUID_GLASS)
                .map(|(idx, i)| (idx, i.rect))
                .collect();
            let covers = |outer: [f32; 4], inner: [f32; 4]| {
                outer[0] <= inner[0]
                    && outer[1] <= inner[1]
                    && outer[0] + outer[2] >= inner[0] + inner[2]
                    && outer[1] + outer[3] >= inner[1] + inner[3]
            };
            let back_glass = glass
                .iter()
                .find(|(_, r)| covers(*r, back))
                .unwrap_or_else(|| panic!("{vw}x{vh}: back pill must be liquid glass"));
            let hero_glass: Vec<_> = glass.iter().filter(|(_, r)| r[1] > 46.0).collect();
            assert!(
                hero_glass.len() >= 4,
                "{vw}x{vh}: hero pills must all be glass: {glass:?}"
            );
            for (gi, gr) in hero_glass
                .iter()
                .copied()
                .chain(std::iter::once(back_glass))
            {
                let buried =
                    rt.instances.iter().enumerate().any(|(li, l)| {
                        li > *gi && l.params[1] == KIND_LAYER && covers(l.rect, *gr)
                    });
                assert!(
                    !buried,
                    "{vw}x{vh}: glass {gr:?} is painted before a page layer that covers it"
                );
            }
        }
    }

    #[test]
    fn top_bar_hero_menu_and_submenu_glass_fit_the_blur_budget() {
        use crate::state::{ContextMenuState, ContextMenuTarget, Room};
        use rune::render::KIND_LIQUID_GLASS;
        let mut state = AppState::with_demo_games();
        state.chrome.top_bar_width = 1280.0;
        state.chrome.window_height = 800.0;
        state.games[0].id = "steam:1091500".into();
        state.games[0].family_shared = true;
        state.games[0].shared_by = Some("Alex".into());
        state.open_game_page("steam:1091500");
        state.context_menu = Some(ContextMenuState {
            target: ContextMenuTarget::NavTab(Room::Library),
            x: 0.0,
            y: 0.0,
            open_submenu: Some(1),
            anchor_key: None,
        });
        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
        for i in 0..90 {
            rt.frame(i as f64 / 60.0);
        }
        let shapes = rt.liquid_glass_frame().shapes.len();
        let glass: Vec<[f32; 4]> = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
            .map(|i| i.rect)
            .collect();
        assert!(
            shapes <= exo_kit::EXO_MAX_BACKDROP_BLURS
                && glass.len() <= exo_kit::EXO_MAX_BACKDROP_BLURS,
            "top bar, hero pills, menu and submenu must fit {} glass passes: {shapes} shapes, {} draws",
            exo_kit::EXO_MAX_BACKDROP_BLURS,
            glass.len()
        );
        for key in ["exo-ctx-menu", "exo-ctx-submenu", "gp-back"] {
            let (r, opacity) = rt
                .presented(key)
                .unwrap_or_else(|| panic!("{key} presented"));
            assert_eq!(opacity, 1.0, "{key} must settle opaque");
            assert!(
                glass.iter().any(|g| g[0] <= r[0]
                    && g[1] <= r[1]
                    && g[0] + g[2] >= r[0] + r[2]
                    && g[1] + g[3] >= r[1] + r[3]),
                "{key} must keep its own liquid glass pass: {r:?} not in {glass:?}"
            );
        }
    }

    #[test]
    fn hero_lockup_logo_replaces_title_without_overlap_or_layout_shift() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::state::light_logo_rgba;
        use exo_rpc::remote_art;
        use rune::ImageCache;

        for (vw, vh) in [(1920.0_f32, 1080.0_f32), (1280.0_f32, 800.0_f32)] {
            let make_state = |mode: u8| {
                let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 64 << 20);
                let mut state = AppState::with_demo_games();
                state.chrome.top_bar_width = vw;
                state.chrome.window_height = vh;
                state.games[0].id = "steam:1091500".into();
                state.games[0].last_played_utc = Some("2026-11-26T18:00:00Z".into());
                let logo_url = state.games[0].steam_logo_url().expect("steam logo url");
                let dim = bucket_dim(640.0);
                let canonical = remote_art::canonical_cache_key(&logo_url);
                let key = format!("rem:{canonical}@{dim:.0}");
                if mode == 1 {
                    let rgba = make_synthetic_emblem_logo_rgba(640, 320, [245, 245, 248]);
                    let img = cache.rgba(640, 320, rgba);
                    let _ = img.wait();
                    state
                        .images
                        .borrow_mut()
                        .insert(key, Some(img), CacheRoom::Library, dim, 1.0);
                } else if mode == 2 {
                    let bad = cache.load_capped(b"not a valid logo".to_vec(), dim, 1.0);
                    let _ = bad.wait();
                    state
                        .images
                        .borrow_mut()
                        .insert(key, Some(bad), CacheRoom::Library, dim, 1.0);
                }
                state.image_cache = Some(cache);
                state.open_game_page("steam:1091500");
                state
            };

            let run_once = |mode: u8| {
                let mut rt =
                    Runtime::new(make_state(mode), shell::view, (vw, vh), Env::new(true, 1.0));
                rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
                rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
                for i in 0..4 {
                    rt.frame(i as f64 / 60.0);
                    rt.settle_all();
                }
                rt
            };

            let rt_no_logo = run_once(0);
            let rt_with_logo = run_once(1);
            let rt_failed_logo = run_once(2);

            assert!(
                rt_no_logo.presented("gp-poster-steam:1091500").is_none(),
                "no cover beside the hero"
            );
            let (lockup_no, _) = rt_no_logo
                .presented("gp-hero-lockup")
                .expect("lockup without logo");
            let (title_no, _) = rt_no_logo
                .presented("gp-hero-title")
                .expect("title presented when no logo");
            assert!(rt_no_logo.presented("gp-hero-logo").is_none());
            let (play_no, _) = rt_no_logo.presented("gp-play").expect("play without logo");
            let (folder_no, _) = rt_no_logo
                .presented("gp-folder")
                .expect("folder without logo");
            let (stats_no, _) = rt_no_logo.presented("gp-more").expect("more without logo");

            let (lockup_logo, _) = rt_with_logo
                .presented("gp-hero-lockup")
                .expect("lockup with logo");
            let (logo_rect, _) = rt_with_logo
                .presented("gp-hero-logo")
                .expect("logo presented when ready");
            assert!(
                rt_with_logo.presented("gp-hero-title").is_none(),
                "text title must not be presented while logo is ready"
            );
            let (play_logo, _) = rt_with_logo.presented("gp-play").expect("play with logo");
            let (folder_logo, _) = rt_with_logo
                .presented("gp-folder")
                .expect("folder with logo");
            let (stats_logo, _) = rt_with_logo.presented("gp-more").expect("more with logo");
            let (max_w, max_h) = super::hero_lockup_slot_size(vw);
            assert!(
                logo_rect[2] <= max_w + 0.5 && logo_rect[3] <= max_h + 0.5,
                "logo {logo_rect:?} exceeded slot {max_w}x{max_h} at {vw}x{vh}"
            );
            assert!(
                (logo_rect[1] + logo_rect[3] - (lockup_logo[1] + lockup_logo[3])).abs() <= 0.5,
                "logo must be bottom-aligned to lockup slot"
            );
            assert!(
                (logo_rect[0] - lockup_logo[0]).abs() <= 0.5,
                "logo must be left-aligned to lockup slot"
            );

            for axis in 0..4 {
                assert!(
                    (play_logo[axis] - play_no[axis]).abs() <= 0.5,
                    "Play rect shifted on axis {axis} at {vw}x{vh}: no_logo={play_no:?} with_logo={play_logo:?}"
                );
                assert!(
                    (folder_logo[axis] - folder_no[axis]).abs() <= 0.5,
                    "Folder rect shifted on axis {axis} at {vw}x{vh}: no_logo={folder_no:?} with_logo={folder_logo:?}"
                );
                assert!(
                    (stats_logo[axis] - stats_no[axis]).abs() <= 0.5,
                    "More rect shifted on axis {axis} at {vw}x{vh}: no_logo={stats_no:?} with_logo={stats_logo:?}"
                );
            }

            let items_logo = [lockup_logo, play_logo, folder_logo, stats_logo];
            for (idx, r) in items_logo.iter().enumerate() {
                assert!(
                    rect_within_viewport(*r, vw, vh),
                    "element {idx} rect {r:?} out of {vw}x{vh}"
                );
            }
            for i in 0..items_logo.len() {
                for j in (i + 1)..items_logo.len() {
                    assert!(
                        !rects_intersect(items_logo[i], items_logo[j]),
                        "elements {i} ({:?}) and {j} ({:?}) overlap at {vw}x{vh}",
                        items_logo[i],
                        items_logo[j]
                    );
                }
            }
            assert!(!rects_intersect(title_no, play_no));
            assert!(!rects_intersect(lockup_no, stats_no));

            let tree = rt_with_logo.accessibility_tree();
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some("Cyberpunk 2077")),
                "logo must preserve game name as accessible label"
            );

            assert!(rt_failed_logo.presented("gp-hero-title").is_some());
            assert!(rt_failed_logo.presented("gp-hero-logo").is_none());
            let (play_failed, _) = rt_failed_logo
                .presented("gp-play")
                .expect("play when logo failed");
            for axis in 0..4 {
                assert!((play_failed[axis] - play_no[axis]).abs() <= 0.5);
            }
        }

        let dark_rgba = make_synthetic_emblem_logo_rgba(320, 160, [14, 14, 18]);
        let mut png_bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_raw(320, 160, dark_rgba)
            .expect("rgba")
            .write_to(&mut png_bytes, image::ImageFormat::Png)
            .expect("png");
        let (lw, lh, light_rgba) =
            light_logo_rgba(&png_bytes.into_inner()).expect("dark logo produces white silhouette");
        let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 64 << 20);
        let mut s = AppState::with_demo_games();
        s.games[0].id = "steam:1091500".into();
        let url = s.games[0].steam_logo_url().expect("url");
        let canonical = remote_art::canonical_cache_key(&url);
        let dim = bucket_dim(640.0);
        let raw_img = cache.rgba(
            320,
            160,
            make_synthetic_emblem_logo_rgba(320, 160, [14, 14, 18]),
        );
        let _ = raw_img.wait();
        let light_img = cache.rgba(lw, lh, light_rgba);
        let _ = light_img.wait();
        let expected_id = light_img.id();
        s.images.borrow_mut().insert(
            format!("rem:{canonical}@{dim:.0}"),
            Some(raw_img),
            CacheRoom::Library,
            dim,
            1.0,
        );
        s.images.borrow_mut().insert(
            format!("logo-light:{canonical}"),
            Some(light_img),
            CacheRoom::Library,
            640.0,
            1.0,
        );
        s.image_cache = Some(cache);
        let resolved = s
            .logo_image(&s.games[0], 1.0, s.current_cache_room())
            .expect("resolved light logo");
        assert_eq!(resolved.id(), expected_id);
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_game_page_lockup_proof() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::state::light_logo_rgba;
        use exo_rpc::{GameVariant, remote_art};
        use rune::ImageCache;
        use rune::render::{Gpu, Offscreen};

        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let make_light_hero = |cache: &ImageCache, w: u32, h: u32| -> rune::Image {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                let ty = y as f32 / (h.max(1) - 1).max(1) as f32;
                for x in 0..w {
                    let tx = x as f32 / (w.max(1) - 1).max(1) as f32;
                    let right_accent = ((tx - 0.55) / 0.45).clamp(0.0, 1.0);
                    let r = 198.0 * (1.0 - ty * 0.25) + right_accent * 48.0;
                    let g = 196.0 * (1.0 - ty * 0.28) - right_accent * 110.0;
                    let b = 192.0 * (1.0 - ty * 0.30) - right_accent * 95.0;
                    let idx = ((y * w + x) * 4) as usize;
                    rgba[idx] = r.clamp(0.0, 255.0) as u8;
                    rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
                    rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
                    rgba[idx + 3] = 255;
                }
            }
            let img = cache.rgba(w, h, rgba);
            let _ = img.wait();
            img
        };

        let make_cover = |cache: &ImageCache, w: u32, h: u32| -> rune::Image {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                let ty = y as f32 / (h.max(1) - 1).max(1) as f32;
                for x in 0..w {
                    let tx = x as f32 / (w.max(1) - 1).max(1) as f32;
                    let r = 218.0 * (1.0 - ty * 0.45) + tx * 28.0;
                    let g = 58.0 + ty * 45.0;
                    let b = 76.0 + (1.0 - tx) * 80.0;
                    let idx = ((y * w + x) * 4) as usize;
                    rgba[idx] = r.clamp(0.0, 255.0) as u8;
                    rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
                    rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
                    rgba[idx + 3] = 255;
                }
            }
            let img = cache.rgba(w, h, rgba);
            let _ = img.wait();
            img
        };

        let make_state = |with_logo: bool| {
            let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 256 << 20);
            let mut s = AppState::with_demo_games();
            s.games[0].id = "steam:1091500".into();
            s.games[0].title = "Cyberpunk 2077".into();
            s.games[0].last_played_utc = Some("2026-11-26T18:00:00Z".into());
            s.games[0].family_shared = true;
            s.games[0].shared_by = Some("Alex".into());
            s.games[0].variants = vec![
                GameVariant {
                    id: "steam:1091500".into(),
                    store: "steam".into(),
                    installed: true,
                    owned: true,
                    ..Default::default()
                },
                GameVariant {
                    id: "gog:1423049311".into(),
                    store: "gog".into(),
                    installed: false,
                    owned: true,
                    ..Default::default()
                },
            ];
            let cover_url =
                "https://shared.fastly.steamstatic.com/proof_gp_lockup_cover.jpg".to_string();
            let hero_url =
                "https://shared.fastly.steamstatic.com/proof_gp_lockup_hero.jpg".to_string();
            s.games[0].cover_url = Some(cover_url.clone());
            s.games[0].hero_url = Some(hero_url.clone());

            let cov = make_cover(&cache, 300, 450);
            let mut cover_urls = vec![cover_url];
            if let Some(u) = s.games[0].steam_portrait_url() {
                cover_urls.push(u);
            }
            for cand in s.games[0].portrait_art_candidates() {
                if cand.url.starts_with("https://") {
                    cover_urls.push(cand.url);
                }
            }
            for cu in cover_urls {
                for req in [256.0_f32, 480.0_f32] {
                    let cdim = bucket_dim(req);
                    let ckey = format!("rem:{}@{cdim:.0}", remote_art::canonical_cache_key(&cu));
                    s.images.borrow_mut().insert(
                        ckey,
                        Some(cov.clone()),
                        CacheRoom::Library,
                        cdim,
                        1.0,
                    );
                }
            }
            let hero = make_light_hero(&cache, 960, 540);
            let hdim = bucket_dim(1920.0);
            let hkey = format!(
                "rem:{}@{hdim:.0}",
                remote_art::canonical_cache_key(&hero_url)
            );
            s.images
                .borrow_mut()
                .insert(hkey, Some(hero), CacheRoom::Library, hdim, 1.0);

            if with_logo {
                let logo_url = s.games[0].steam_logo_url().expect("logo url");
                let canonical = remote_art::canonical_cache_key(&logo_url);
                let ldim = bucket_dim(640.0);
                let dark_rgba = make_synthetic_emblem_logo_rgba(640, 320, [14, 14, 18]);
                let mut png_bytes = std::io::Cursor::new(Vec::new());
                image::RgbaImage::from_raw(640, 320, dark_rgba.clone())
                    .expect("rgba")
                    .write_to(&mut png_bytes, image::ImageFormat::Png)
                    .expect("png");
                let (lw, lh, light_rgba) = light_logo_rgba(&png_bytes.into_inner())
                    .expect("dark logo converts to white silhouette");
                let raw_img = cache.rgba(640, 320, dark_rgba);
                let _ = raw_img.wait();
                let light_img = cache.rgba(lw, lh, light_rgba);
                let _ = light_img.wait();
                s.images.borrow_mut().insert(
                    format!("rem:{canonical}@{ldim:.0}"),
                    Some(raw_img),
                    CacheRoom::Library,
                    ldim,
                    1.0,
                );
                s.images.borrow_mut().insert(
                    format!("logo-light:{canonical}"),
                    Some(light_img),
                    CacheRoom::Library,
                    640.0,
                    1.0,
                );
            }

            s.image_cache = Some(cache);
            s.open_game_page("steam:1091500");
            s
        };

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);
        let mut capture = |name: String, mut state: AppState, (w, h): (u32, u32)| {
            state.chrome.top_bar_width = w as f32;
            state.chrome.window_height = h as f32;
            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = Runtime::with_text(
                state,
                shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
                text_sys,
            );
            exo_kit::proof::as_window(&mut rt);
            for i in 0..90 {
                rt.frame(i as f64 / 60.0);
                rt.settle_all();
            }
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                .expect("save proof png");
        };

        for size in [(1920u32, 1080u32), (1280u32, 800u32)] {
            let tag = format!("{}x{}", size.0, size.1);
            capture(
                format!("proof-gamepage-logo-{tag}.png"),
                make_state(true),
                size,
            );
            capture(
                format!("proof-gamepage-nologo-{tag}.png"),
                make_state(false),
                size,
            );
        }
    }
}
