use crate::game_actions::{
    PrimaryActionKind, format_played_opt, format_relative_last_played, format_size, hosted_buy_url,
    install_verb, is_installing_game, is_noise_status, primary_cta_label, resolve_primary_action,
    transfer_for_game, transfer_meta_line, transfer_share, unavailable_reason,
};
use crate::game_perf::performance_card;
use crate::game_props::{artwork_tools, properties_card};
use crate::state::{AppState, InputMode, title_hue};
use exo_kit::{
    BG, Btn, DISABLED_ALPHA, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, GlassBackdrop,
    PAGE_GUTTER, PRESS_SCALE, PRIMARY_FG, RADIUS_CARD, RADIUS_PANEL, RADIUS_PILL, SPRING_BASE,
    SPRING_FLIGHT, SPRING_QUICK, SPRING_SMOOTH, TRANSPARENT, apply_glass_over, bad, control_border,
    danger_armed_hover_fill, danger_armed_press_fill, fg_muted, float_line, focus_ring_color,
    glass_control_fill, glass_icon_circle_opt, hover_fill, icon_chevron_left, icon_download,
    icon_external, icon_folder, icon_pause, icon_play, icon_stop, icon_users, pressed_fill,
    primary_hover_fill, primary_press_fill, progress_bar, store_logo, store_logo_mono,
    store_logo_or_fallback, surface_card, type_control, type_first_run, type_section, type_small,
    type_tabular, type_title, warn, warn_border,
};
use exo_rpc::{Game, GameVariant, InstallProgress};
use rune::{Align, Cursor, El, SpringPair, SurfaceFit, Transition, col, el, oklch, row, text};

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

fn game_shared_badge(game: &Game, backdrop: GlassBackdrop) -> Option<El> {
    if !game.family_shared {
        return None;
    }
    let label = match game.shared_by.as_deref().filter(|s| !s.is_empty()) {
        Some(who) => format!("Shared by {who}"),
        None => "Steam Family".into(),
    };
    Some(apply_glass_over(
        row()
            .key("gp-shared-badge")
            .h(30.0)
            .px(12.0)
            .gap(5.0)
            .center_y()
            .radius(RADIUS_PILL)
            .child(icon_users(12.0, FG))
            .child(text(label).font(type_small()).color(FG)),
        ExoGlass::Control,
        backdrop,
    ))
}

fn game_store_pill(
    game: &Game,
    variants: &[GameVariant],
    locked: bool,
    backdrop: GlassBackdrop,
) -> Option<El> {
    if variants.len() > 1 {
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
                .h(26.0)
                .px(10.0)
                .gap(6.0)
                .center_y()
                .radius(RADIUS_PILL)
                .fill(if is_on { FG } else { TRANSPARENT })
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
                .motion(SPRING_QUICK);
            if !locked {
                btn = btn.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
            } else {
                btn = btn.opacity(DISABLED_ALPHA);
            }
            if interactive {
                btn = btn
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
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
                    .font(type_small())
                    .color(if is_on { PRIMARY_FG } else { FG }),
            );
            if v.update_available {
                btn = btn.child(el().size(5.0, 5.0).radius(RADIUS_PILL).fill(if is_on {
                    PRIMARY_FG
                } else {
                    FG
                }));
            }
            btn
        });
        return Some(apply_glass_over(
            row()
                .key("gp-sources-pill")
                .role("tablist")
                .label("Game sources")
                .focus_group()
                .h(34.0)
                .px(4.0)
                .gap(2.0)
                .center_y()
                .radius(RADIUS_PILL)
                .children(pills),
            ExoGlass::Control,
            backdrop,
        ));
    }

    if game.is_add_portable {
        return None;
    }

    Some(apply_glass_over(
        row()
            .h(34.0)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .radius(RADIUS_PILL)
            .child(store_logo_or_fallback(&game.store, 15.0))
            .child(text(game.store_display()).font(type_control()).color(FG)),
        ExoGlass::Control,
        backdrop,
    ))
}

fn primary_pill(key: &'static str, label: String, icon: Option<El>) -> El {
    let has_icon = icon.is_some();
    let mut btn = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .min_w(196.0)
        .h(44.0)
        .px(exo_kit::pill_pad_x(44.0, 22.0))
        .gap(8.0)
        .justify_center()
        .center_y()
        .radius(RADIUS_PILL)
        .fill(FG)
        .hover(primary_hover_fill())
        .press(primary_press_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK);
    if let Some(ic) = icon {
        btn = btn.child(ic);
    }
    if has_icon {
        btn = btn.pl(exo_kit::pill_icon_pad(44.0, 14.0));
    }
    btn.child(text(label).font(type_section()).color(PRIMARY_FG))
}

fn primary_action_view(
    s: &AppState,
    game: &Game,
    progress: Option<&InstallProgress>,
    queued: bool,
    paused: bool,
    hero_glass: bool,
) -> El {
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

    let (btn_key, label, icon, disabled, danger_fill) = if let Some(prog) = progress {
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
            Some(icon_play(14.0, PRIMARY_FG)),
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
            false,
        )
    } else if game.can_stop {
        (
            "gp-stop",
            if busy {
                "Closing…".into()
            } else {
                "Close game".into()
            },
            Some(icon_stop(14.0, PRIMARY_FG)),
            busy,
            false,
        )
    } else if action == PrimaryActionKind::None && buy_url.is_some() {
        (
            "gp-buy",
            primary_cta_label(game, action, buy_url),
            Some(icon_external(14.0, PRIMARY_FG)),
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
            PrimaryActionKind::Install => Some(icon_download(14.0, PRIMARY_FG)),
            PrimaryActionKind::Play => Some(icon_play(14.0, PRIMARY_FG)),
            PrimaryActionKind::Update | PrimaryActionKind::None => None,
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

    let mut primary_btn = if disabled {
        row()
            .key(btn_key)
            .role("button")
            .label(label.clone())
            .disabled(true)
            .focusable(false)
            .min_w(196.0)
            .h(44.0)
            .px(22.0)
            .gap(8.0)
            .center()
            .radius(RADIUS_PILL)
            .fill(glass_control_fill())
            .border(1.0, control_border())
            .opacity(DISABLED_ALPHA)
            .cursor(Cursor::NotAllowed)
            .child(text(label.clone()).font(type_control()).color(fg_muted()))
    } else {
        let mut btn = primary_pill(btn_key, label.clone(), icon);
        if danger_fill {
            btn = btn
                .fill(bad())
                .hover(danger_armed_hover_fill())
                .press(danger_armed_press_fill());
        }
        btn = btn.on_press_tx(move |st: &mut AppState, tx| {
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
        btn
    };

    if let Some(sh) = share {
        let fill_w = (168.0 * sh as f32).max(if sh > 0.0 { 4.0 } else { 0.0 });
        let edge = el()
            .pin(None, Some(14.0), Some(0.0), Some(14.0))
            .h(3.0)
            .radius(RADIUS_PILL)
            .fill(PRIMARY_FG.alpha(0.22))
            .child(
                el().w(fill_w)
                    .h(3.0)
                    .radius(RADIUS_PILL)
                    .fill(PRIMARY_FG)
                    .motion(SPRING_QUICK),
            );
        primary_btn = el()
            .clip_rounded(RADIUS_PILL)
            .radius(RADIUS_PILL)
            .child(primary_btn)
            .child(edge);
    }

    let mut action_row = row().gap(10.0).center_y().child(primary_btn);

    if let Some(prog) = progress
        && prog.can_cancel
    {
        let gid_pause = game.id.clone();
        let pause_btn = glass_icon_circle_opt(
            "gp-pause-transfer",
            if action == PrimaryActionKind::Update {
                "Pause update"
            } else {
                "Pause download"
            },
            44.0,
            icon_pause(16.0, FG),
            hero_glass,
        )
        .on_press(move |st: &mut AppState| st.pause_install(&gid_pause));
        action_row = action_row.child(pause_btn);
    }

    if game.installed && !game.is_add_portable {
        let id_folder = game.id.clone();
        let folder_btn = glass_icon_circle_opt(
            "gp-folder",
            "Open game folder",
            44.0,
            icon_folder(16.0, FG),
            hero_glass,
        )
        .on_press(move |st: &mut AppState| st.open_game_folder(&id_folder));
        action_row = action_row.child(folder_btn);
    }

    let mut stack = col().gap(8.0).child(action_row);

    if let Some(prog) = progress {
        let meta = transfer_meta_line(prog, true);
        if !meta.is_empty() {
            stack = stack.child(
                text(meta)
                    .key("gp-transfer-meta")
                    .font(type_small())
                    .color(fg_muted()),
            );
        }
    } else if !waiting
        && !paused
        && !busy
        && let Some(reason) = unavailable_reason(game, action, buy_url)
    {
        stack = stack.child(
            text(reason)
                .key("gp-action-reason")
                .font(type_small())
                .color(fg_muted()),
        );
    }

    stack
}

const HERO_MIN_H: f32 = 420.0;
const HERO_MAX_H: f32 = 680.0;
const HERO_LOCKUP_MAX_W: f32 = 420.0;
const HERO_LOCKUP_MAX_H: f32 = 120.0;
const HERO_LOCKUP_MIN_W: f32 = 320.0;
const HERO_LOCKUP_MIN_H: f32 = 92.0;

fn hero_lockup_slot_size(window_width: f32) -> (f32, f32) {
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

pub fn view(s: &AppState, base_game: &Game, scale: f32) -> El {
    let game = s.active_game_view(base_game);
    let hue = title_hue(&game.title);
    let cover = s.cover_image(&game, scale);
    let hero = s.hero_image(&game, scale);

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

    let mut hero_bg = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(BG);
    if let Some(ref img) = hero {
        hero_bg = hero_bg
            .pixels_fit(img.pixels(), SurfaceFit::Fill)
            .surface_anchor_fraction(0.5, 0.22);
    } else {
        hero_bg =
            hero_bg.linear_gradient(0.3, [(0.0, oklch(0.32, 0.14, hue).alpha(0.65)), (1.0, BG)]);
    }

    let hero_fade_v = el()
        .key("gp-hero-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .linear_gradient(
            std::f32::consts::PI,
            [
                (0.0, BG.alpha(0.0)),
                (0.28, BG.alpha(0.06)),
                (0.50, BG.alpha(0.56)),
                (0.72, BG.alpha(0.86)),
                (0.90, BG.alpha(0.95)),
                (1.0, BG),
            ],
        );

    let hero_fade_h = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [
                (0.0, BG.alpha(0.50)),
                (0.38, BG.alpha(0.20)),
                (0.68, BG.alpha(0.0)),
            ],
        );

    let hero_glass = !crate::shell::modal_scrim_active(s);
    let hero_backdrop = GlassBackdrop::from_media(hero_glass);
    let back_btn = Btn::secondary("gp-back", "Back to Library")
        .icon(icon_chevron_left(16.0, FG))
        .glass(hero_glass)
        .on_press_tx(|st: &mut AppState, tx| {
            st.input_mode = InputMode::Pointer;
            st.close_game_page_tx(tx);
        });

    let right_meta = row()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .children(game_shared_badge(&game, hero_backdrop))
        .children(game_store_pill(
            &game,
            &base_game.variants,
            host_locked || s.game_page.art_action.is_some(),
            hero_backdrop,
        ));

    let top_row = row()
        .w_full()
        .justify_between()
        .center_y()
        .flex_wrap()
        .gap(12.0)
        .child(back_btn)
        .child(right_meta);

    let flight_id = s
        .cover_flight_id
        .clone()
        .unwrap_or_else(|| format!("deck:{}", base_game.id));
    let mut poster = el()
        .key(format!("gp-poster-{}", base_game.id))
        .matched(flight_id)
        .motion(SPRING_FLIGHT)
        .w(148.0)
        .h(222.0)
        .radius(RADIUS_CARD)
        .continuous_corners()
        .clip_rounded(RADIUS_CARD);
    if let Some(ref img) = cover {
        if !img.is_ready() {
            poster = poster.fill(surface_card());
        }
        poster = poster.child(crate::library::cover_picture(img.pixels(), 148.0, 222.0));
    } else {
        poster = poster
            .linear_gradient(
                0.35,
                [(0.0, oklch(0.46, 0.16, hue)), (1.0, oklch(0.12, 0.03, hue))],
            )
            .border(1.0, exo_kit::card_border());
    }

    let mut cover_col = col().gap(10.0).child(poster);
    if artwork_enabled && !installed_actions {
        cover_col = cover_col.child(artwork_tools(s, &game, host_locked));
    }

    let (slot_w, slot_h) = hero_lockup_slot_size(s.chrome.top_bar_width);
    let ready_logo = s.logo_image(&game, scale).filter(|img| {
        img.is_ready()
            && img.error().is_none()
            && img.size().is_some_and(|[pw, ph]| pw > 0 && ph > 0)
    });

    let identity = if let Some(logo) = ready_logo {
        let (lw, lh) = match logo.size() {
            Some([pw, ph]) if pw > 0 && ph > 0 => {
                let aspect = pw as f32 / ph as f32;
                let w = (slot_h * aspect).min(slot_w);
                let h = (w / aspect).min(slot_h);
                (w, h)
            }
            _ => (slot_w, slot_h),
        };
        col()
            .key("gp-hero-lockup")
            .w(slot_w)
            .h(slot_h)
            .justify_end()
            .items_start()
            .child(
                el().key("gp-hero-logo")
                    .role("img")
                    .label(game.title.clone())
                    .w(lw)
                    .h(lh)
                    .pixels_fit(logo.pixels(), SurfaceFit::Fit)
                    .surface_anchor(Align::Start, Align::End),
            )
    } else {
        col()
            .key("gp-hero-lockup")
            .w(slot_w)
            .h(slot_h)
            .justify_end()
            .items_start()
            .child(
                text(game.title.clone())
                    .key("gp-hero-title")
                    .role("heading")
                    .font(type_first_run())
                    .color(FG)
                    .w_full()
                    .max_lines(2),
            )
    };

    let left_identity =
        row()
            .gap(24.0)
            .items_end()
            .child(cover_col)
            .child(col().gap(16.0).child(identity).child(primary_action_view(
                s,
                &game,
                active_progress,
                queued,
                paused,
                hero_glass,
            )));

    let played_opt = format_played_opt(game.playtime_minutes);
    let last_opt = format_relative_last_played(game.last_played_utc.as_deref());
    let size_opt = game.size_bytes.filter(|&b| b > 0).map(format_size);
    let ach_opt = s.game_extras.as_ref().and_then(|ex| {
        let total = ex.achievements_total.filter(|&t| t > 0)?;
        let unlocked = ex.achievements_unlocked?;
        Some((
            format!("{unlocked} / {total}"),
            (unlocked as f32 / total as f32).clamp(0.0, 1.0),
        ))
    });
    let drive_slowed = s
        .game_extras
        .as_ref()
        .and_then(|e| e.drive_heat.as_ref())
        .is_some_and(|h| h.slowed_seconds > 0.0);

    let stat_col = |val: String, label: &'static str, bar: Option<f32>, divider: bool| {
        let mut c = col()
            .min_w(0.0)
            .px(23.0)
            .gap(3.0)
            .child(
                row()
                    .key(format!("gp-stat-val-{label}"))
                    .h(25.0)
                    .center_y()
                    .child(
                        text(val)
                            .font(type_tabular(type_title()))
                            .color(FG)
                            .truncate(),
                    ),
            )
            .child(
                row()
                    .h(16.0)
                    .center_y()
                    .child(text(label).font(type_small()).color(FG.alpha(0.84))),
            );
        if let Some(p) = bar {
            c = c.child(el().mt(4.0).child(progress_bar(82.0, p)));
        }
        if divider {
            c = c.border_sides([0.0, 0.0, 0.0, 1.0], float_line());
        }
        c
    };

    let mut stat_items: Vec<El> = Vec::new();
    if let Some(v) = played_opt {
        stat_items.push(stat_col(v, "Played", None, !stat_items.is_empty()));
    }
    if let Some(v) = last_opt {
        stat_items.push(stat_col(v, "Last played", None, !stat_items.is_empty()));
    }
    if let Some(v) = size_opt {
        let lbl = if game.installed { "Storage" } else { "Size" };
        stat_items.push(stat_col(v, lbl, None, !stat_items.is_empty()));
    }
    if let Some((v, pct)) = ach_opt {
        stat_items.push(stat_col(
            v,
            "Achievements",
            Some(pct),
            !stat_items.is_empty(),
        ));
    }

    let stats_area = if !stat_items.is_empty() || drive_slowed {
        let mut c = col().gap(10.0).items_end();
        if !stat_items.is_empty() {
            c = c.child(apply_glass_over(
                row()
                    .key("gp-stats-pill")
                    .pt(13.0)
                    .pb(15.0)
                    .px(4.0)
                    .items_start()
                    .radius(RADIUS_PANEL)
                    .continuous_corners()
                    .clip_rounded(RADIUS_PANEL)
                    .children(stat_items),
                ExoGlass::Control,
                hero_backdrop,
            ));
        }
        if drive_slowed {
            c = c.child(
                row()
                    .key("gp-drive-heat")
                    .transition(
                        Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)),
                    )
                    .py(6.0)
                    .px(12.0)
                    .radius(RADIUS_PILL)
                    .fill(warn().alpha(0.14))
                    .border(1.0, warn_border())
                    .child(
                        text("Your drive ran hot and slowed this game.")
                            .font(type_small())
                            .color(warn()),
                    ),
            );
        }
        Some(c)
    } else {
        None
    };

    let hero_bar = row()
        .w_full()
        .justify_between()
        .items_end()
        .flex_wrap()
        .gap(24.0)
        .child(left_identity)
        .children(stats_area);

    let stage = el()
        .key("gp-stage")
        .w_full()
        .grow(1.0)
        .min_h(HERO_MIN_H)
        .max_h(HERO_MAX_H)
        .clip_rounded(0.0)
        .fill(BG)
        .child(hero_bg)
        .child(hero_fade_v)
        .child(hero_fade_h)
        .child(
            col()
                .w_full()
                .h_full()
                .min_h(HERO_MIN_H)
                .pt(56.0)
                .px(PAGE_GUTTER)
                .pb(20.0)
                .justify_between()
                .gap(16.0)
                .child(top_row)
                .child(hero_bar),
        );

    let mut page = col()
        .key(format!("game-page-{}", base_game.id))
        .w_full()
        .min_h(s.chrome.window_height)
        .gap(12.0)
        .pb(20.0)
        .fill(BG);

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

    page = page.child(dismiss_slot).child(stage);

    if installed_actions {
        let card_enter =
            Transition::opacity().springs(SpringPair::new(SPRING_SMOOTH, SPRING_QUICK));
        let left_col = col()
            .key("gp-lower-left")
            .transition(card_enter)
            .w(0.0)
            .grow(1.15)
            .min_w(340.0)
            .gap(12.0)
            .child(performance_card(s, &game));
        let props_card = properties_card(s, &game).transition(card_enter);
        let lower_cards = row()
            .w_full()
            .px(PAGE_GUTTER)
            .gap(12.0)
            .items_start()
            .flex_wrap()
            .child(left_col)
            .child(props_card);
        page = page.child(lower_cards);
    }

    if let Some(ref msg) = s.game_page.status_msg
        && !msg.trim().is_empty()
        && !is_noise_status(msg)
    {
        page = page.child(
            row().w_full().justify_center().pt(4.0).child(
                row()
                    .key("gp-live-status")
                    .transition(
                        Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)),
                    )
                    .max_w(480.0)
                    .py(8.0)
                    .px(16.0)
                    .radius(RADIUS_PILL)
                    .fill(glass_control_fill())
                    .border(1.0, control_border())
                    .child(text(msg.clone()).font(type_small()).color(FG).truncate()),
            ),
        );
    }

    page.children(crate::game_perf::perf_sheet_overlay(s, &game))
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

        let stat_keys = [
            "gp-stat-val-Played",
            "gp-stat-val-Last played",
            "gp-stat-val-Storage",
            "gp-stat-val-Achievements",
        ];
        let first_y = rt
            .presented(stat_keys[0])
            .expect("Played stat value presented")
            .0[1];
        for key in &stat_keys[1..] {
            let (rect, _) = rt.presented(key).expect(key);
            assert!(
                (rect[1] - first_y).abs() <= 1.0,
                "stat baseline {key} y={} missed Played y={first_y}",
                rect[1]
            );
        }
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

            let (poster_no, _) = rt_no_logo
                .presented("gp-poster-steam:1091500")
                .expect("poster without logo");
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
            let (stats_no, _) = rt_no_logo
                .presented("gp-stats-pill")
                .expect("stats without logo");

            let (poster_logo, _) = rt_with_logo
                .presented("gp-poster-steam:1091500")
                .expect("poster with logo");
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
            let (stats_logo, _) = rt_with_logo
                .presented("gp-stats-pill")
                .expect("stats with logo");

            assert!(
                !rects_intersect(logo_rect, poster_logo),
                "logo {logo_rect:?} intersects cover {poster_logo:?} at {vw}x{vh}"
            );
            assert!(
                logo_rect[0] >= poster_logo[0] + poster_logo[2] - 0.5,
                "logo must sit to the right of cover at {vw}x{vh}"
            );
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
                    "Stats rect shifted on axis {axis} at {vw}x{vh}: no_logo={stats_no:?} with_logo={stats_logo:?}"
                );
            }

            let items_logo = [poster_logo, lockup_logo, play_logo, folder_logo, stats_logo];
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
            assert!(!rects_intersect(title_no, poster_no));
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
        let resolved = s.logo_image(&s.games[0], 1.0).expect("resolved light logo");
        assert_eq!(resolved.id(), expected_id);
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_game_page_lockup_proof() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::state::light_logo_rgba;
        use exo_rpc::{GameVariant, remote_art};
        use rune::ImageCache;
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};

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
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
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
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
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
