use crate::game_actions::{
    GamePerfSheet, LineWord, frame_gen_word, optimize_word, shader_word, trim_stop,
    upscaler_line_word, upscaler_view,
};
use crate::state::{AppState, InputMode, OpenDropdown};
use exo_kit::{
    BadgeTone, Btn, DISABLED_ALPHA, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, ListRow,
    RADIUS_PANEL, RADIUS_SMALL, ROW_CONTROL_GAP, ROW_PRESS_SCALE, SPRING_BASE, SPRING_QUICK,
    SelectTrigger, Switch, TRANSPARENT, bad, fg_muted, float_line, focus_ring_color, good,
    hover_fill, icon_chevron_right, list_card, modal_host, pressed_fill, scaled, select_trigger,
    status_badge, type_body, type_section, type_small, type_title,
};
use exo_rpc::Game;
use rune::{Cursor, El, SpringPair, Transition, col, el, row, text};

fn game_glass_card() -> El {
    exo_kit::amoled_card(RADIUS_PANEL)
        .w_full()
        .min_w(0.0)
        .clip_rounded(RADIUS_PANEL)
}

fn word_color(word: &LineWord) -> rune::Color {
    if word.bad {
        bad()
    } else if word.good {
        good()
    } else {
        fg_muted()
    }
}

fn word_text(word: &LineWord) -> String {
    if word.working {
        format!("{}…", word.text)
    } else {
        word.text.clone()
    }
}

fn word_transition() -> Transition {
    Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK))
}

fn perf_reading_row(name: &str, word: Option<LineWord>, right: Option<El>) -> El {
    let mut copy = col().grow(1.0).min_w(0.0).gap(3.0).child(
        text(name.to_string())
            .font(type_section())
            .color(FG)
            .w_full()
            .wrap(),
    );
    if let Some(w) = word {
        let txt = word_text(&w);
        copy = copy.child(
            text(txt.clone())
                .key(format!("{name}-word-{txt}"))
                .font(type_small())
                .color(word_color(&w))
                .w_full()
                .wrap()
                .transition(word_transition()),
        );
    }
    el().w_full()
        .py(6.0)
        .px(20.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], float_line())
        .child(
            row()
                .w_full()
                .min_h(49.0)
                .py(6.0)
                .gap(12.0)
                .justify_between()
                .center_y()
                .child(copy)
                .children(right),
        )
}

struct PerfActionSpec<'a> {
    key: &'a str,
    name: &'a str,
    word: Option<LineWord>,
    disabled: bool,
    armed_question: Option<&'a str>,
    trailing_icon: Option<El>,
    control: Option<El>,
}

fn perf_action_row(
    spec: PerfActionSpec<'_>,
    on_press: impl Fn(&mut AppState, &mut rune::Tx) + 'static,
) -> El {
    let PerfActionSpec {
        key,
        name,
        word,
        disabled,
        armed_question,
        trailing_icon,
        control,
    } = spec;
    let mut copy = col().grow(1.0).min_w(0.0).gap(3.0).child(
        text(name.to_string())
            .font(type_section())
            .color(FG)
            .w_full()
            .wrap(),
    );
    if let Some(q) = armed_question {
        copy = copy.child(
            text(q.to_string())
                .key(format!("{key}-word-armed"))
                .font(type_small())
                .color(FG)
                .w_full()
                .wrap()
                .transition(word_transition()),
        );
    } else if let Some(w) = word {
        let txt = word_text(&w);
        copy = copy.child(
            text(txt.clone())
                .key(format!("{key}-word-{txt}"))
                .font(type_small())
                .color(word_color(&w))
                .w_full()
                .wrap()
                .transition(word_transition()),
        );
    }
    let mut btn = row()
        .key(key.to_string())
        .role("button")
        .label(name.to_string())
        .grow(1.0)
        .min_w(0.0)
        .min_h(49.0)
        .py(6.0)
        .px(if armed_question.is_some() { 10.0 } else { 0.0 })
        .gap(12.0)
        .justify_between()
        .center_y()
        .radius(RADIUS_SMALL)
        .fill(if armed_question.is_some() {
            hover_fill()
        } else {
            TRANSPARENT
        })
        .hit()
        .disabled(disabled)
        .focusable(!disabled)
        .cursor(if disabled {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .motion(SPRING_QUICK);
    if !disabled {
        btn = btn
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .on_press_tx(on_press);
    } else {
        btn = btn.opacity(DISABLED_ALPHA);
    }
    btn = btn.child(copy).children(trailing_icon);
    el().w_full()
        .pt(7.0)
        .pb(5.0)
        .px(20.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], float_line())
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(btn)
                .children(control),
        )
}

pub fn performance_card(s: &AppState, game: &Game) -> El {
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let mut rows: Vec<El> = Vec::new();

    if s.game_page.dlss_loading && s.game_page.dlss.is_none() {
        rows.push(perf_action_row(
            PerfActionSpec {
                key: "gp-perf-upscalers",
                name: "Upscalers",
                word: Some(LineWord::working("Checking")),
                disabled: false,
                armed_question: None,
                trailing_icon: Some(icon_chevron_right(14.0, fg_muted())),
                control: None,
            },
            |st, _| st.open_game_perf_sheet(GamePerfSheet::Upscalers),
        ));
    } else if let Some(ref dlss) = s.game_page.dlss {
        let failed = dlss.ok == Some(false);
        let scan_err = if failed {
            let trimmed = trim_stop(dlss.message.as_deref());
            Some(if trimmed.is_empty() {
                "Could not check the upscaler files. Reopen this game to try again.".to_string()
            } else {
                trimmed
            })
        } else {
            None
        };
        let view = upscaler_view(Some(dlss));
        let word = upscaler_line_word(&view, scan_err.as_deref());
        rows.push(perf_action_row(
            PerfActionSpec {
                key: "gp-perf-upscalers",
                name: "Upscalers",
                word: Some(word),
                disabled: false,
                armed_question: None,
                trailing_icon: Some(icon_chevron_right(14.0, fg_muted())),
                control: None,
            },
            |st, _| st.open_game_perf_sheet(GamePerfSheet::Upscalers),
        ));
    }

    if let Some(ref sh) = s.game_page.shaders
        && sh.state == "noApp"
    {
        rows.push(perf_reading_row("Shaders", shader_word(sh), None));
    } else if let Some(ref sh) = s.game_page.shaders
        && sh.state != "unsupported"
    {
        rows.push(perf_action_row(
            PerfActionSpec {
                key: "gp-perf-shaders",
                name: "Shaders",
                word: shader_word(sh),
                disabled: false,
                armed_question: None,
                trailing_icon: Some(icon_chevron_right(14.0, fg_muted())),
                control: None,
            },
            |st, _| st.open_game_perf_sheet(GamePerfSheet::Shaders),
        ));
    }

    if s.game_frame_gen.is_some() || game.installed {
        rows.push(
            el().w_full()
                .min_h(61.0)
                .child(crate::frame_gen_row::view(s, game)),
        );
    } else if let Some(ref fg) = s.game_page.frame_gen {
        if !fg.ok {
            rows.push(perf_reading_row(
                "Frame generation",
                Some(LineWord::bad(
                    "Could not check frame generation. Reopen this game to try again.",
                )),
                None,
            ));
        } else if fg.state != "hidden" {
            rows.push(perf_reading_row(
                "Frame generation",
                frame_gen_word(fg),
                None,
            ));
        }
    }

    if let Some(ref screen) = s.pc.hdr
        && screen.supported
        && let Some(ref hdr) = s.game_page.hdr_game
    {
        if !hdr.ok {
            rows.push(perf_reading_row(
                "HDR",
                Some(LineWord::bad(
                    "Could not check HDR. Reopen this game to try again.",
                )),
                None,
            ));
        } else {
            let mode = hdr.mode.as_deref().unwrap_or("auto");
            let off = !s.settings.hdr_for_games && mode != "off";
            let word = crate::pc_hdr::build_game_hdr_word(
                hdr,
                s.settings.hdr_for_games,
                s.game_page.hdr_error.as_deref(),
            )
            .map(|(txt, is_bad)| {
                if is_bad {
                    LineWord::bad(txt)
                } else {
                    LineWord::plain(txt)
                }
            });
            let right = if off {
                Btn::secondary("gp-hdr-turn-on", "Turn on")
                    .compact()
                    .disabled(s.game_page.hdr_busy)
                    .on_press(|st: &mut AppState| st.turn_on_hdr_for_games())
            } else {
                let mode_label = match mode {
                    "on" => "Always",
                    "off" => "Never",
                    _ => "Auto",
                };
                select_trigger(
                    SelectTrigger::new("gp-hdr-select", "HDR while playing", mode_label)
                        .open(s.open_dropdown == Some(OpenDropdown::GameHdrMode))
                        .disabled(s.game_page.hdr_busy)
                        .flat(true)
                        .gamepad_focus(gamepad_focus),
                    |st: &mut AppState, _| st.toggle_dropdown(OpenDropdown::GameHdrMode),
                )
            };
            rows.push(perf_reading_row("HDR", word, Some(right)));

            if crate::pc_hdr::show_cursor_fix(screen, hdr) {
                let gid = game.id.clone();
                let next_fix = !hdr.cursor_fix;
                let busy = s.game_page.hdr_busy;
                let toggle = Switch::new(
                    "gp-hdr-cursor-fix",
                    "Match HDR cursor brightness",
                    hdr.cursor_fix,
                )
                .disabled(busy)
                .on_press(move |st: &mut AppState| {
                    st.set_game_hdr_cursor_fix(&gid, next_fix);
                });
                rows.push(perf_reading_row(
                    "Match HDR cursor brightness",
                    Some(LineWord::plain(crate::pc_hdr::cursor_fix_word(hdr))),
                    Some(toggle),
                ));
            }
        }
    }

    if let Some(ref gs) = s.game_page.settings {
        if !gs.ok {
            rows.push(perf_reading_row(
                "Optimize",
                Some(LineWord::bad(
                    "Could not check optimization settings. Reopen this game to try again.",
                )),
                None,
            ));
        } else if gs.supported == Some(true) {
            let applied = matches!(gs.standing.as_deref(), Some("applied" | "partly"));
            let running = gs.running == Some(true);
            let disabled = s.game_page.settings_working
                || running
                || gs.standing.as_deref() == Some("unfound");
            let kept = s
                .game_page
                .keep_status
                .as_ref()
                .and_then(|k| k.games.get(&game.id))
                .map(|v| v.as_str());
            let word = optimize_word(
                gs,
                s.game_page.settings_working,
                s.game_page.settings_work_on,
                s.game_page.settings_work_failed,
                kept,
            );
            let armed = applied && s.is_confirm_armed("gp-optimize-putback");
            let gid_opt = game.id.clone();

            let window_ctrl = gs.window_mode.as_deref().map(|wm| {
                let label = match wm {
                    "fullscreen" => "Fullscreen",
                    "borderless" => "Borderless",
                    _ => "Set elsewhere",
                };
                select_trigger(
                    SelectTrigger::new("gp-display-mode-select", "Window mode", label)
                        .open(s.open_dropdown == Some(OpenDropdown::GameDisplayMode))
                        .disabled(s.game_page.settings_working || running)
                        .gamepad_focus(gamepad_focus),
                    |st: &mut AppState, _| st.toggle_dropdown(OpenDropdown::GameDisplayMode),
                )
            });

            rows.push(perf_action_row(
                PerfActionSpec {
                    key: "gp-optimize-row",
                    name: "Optimize",
                    word: Some(word),
                    disabled,
                    armed_question: armed.then_some("Put back your settings?"),
                    trailing_icon: None,
                    control: window_ctrl,
                },
                move |st, tx| {
                    if applied {
                        if st.arm_game_confirm("gp-optimize-putback", tx) {
                            st.toggle_game_optimize(&gid_opt, false);
                        }
                    } else {
                        st.toggle_game_optimize(&gid_opt, true);
                    }
                },
            ));

            if let Some(sm) = gs.smooth_motion {
                let gid_sm = game.id.clone();
                let sm_word = if sm {
                    LineWord::good("On (without in-game DLSS frame generation)")
                } else {
                    LineWord::plain("Off")
                };
                let sw = Switch::new("gp-smooth-motion-switch", "Smooth Motion", sm)
                    .disabled(s.game_page.settings_working || running)
                    .on_press(move |st: &mut AppState| {
                        st.toggle_game_smooth_motion(&gid_sm, !sm);
                    });
                rows.push(perf_reading_row("Smooth Motion", Some(sm_word), Some(sw)));
            }
        }
    }

    if let Some(ref gg) = s.game_page.gpu_game
        && gg.ok
        && gg.supported == Some(true)
    {
        if gg.vendor.as_deref() != Some("intel") {
            let word = if gg.afmf != Some(true) {
                LineWord::plain("Off")
            } else if gg.amd_software == Some(true) {
                LineWord::plain("On")
            } else {
                LineWord::bad("AMD Software isn’t running. Open AMD Software, then try again.")
            };
            rows.push(perf_reading_row("Fluid Motion Frames", Some(word), None));
        } else {
            let cur = gg.frame_gen.as_deref().unwrap_or("game");
            let label = match cur {
                "2x" => "2x",
                "3x" => "3x",
                "4x" => "4x",
                "game" => "Game’s choice",
                _ => "Set elsewhere",
            };
            let word = s
                .game_page
                .gpu_error
                .as_ref()
                .map(|e| LineWord::bad(e.clone()));
            let trigger = select_trigger(
                SelectTrigger::new("gp-intel-fg-select", "XeSS frame generation", label)
                    .open(s.open_dropdown == Some(OpenDropdown::GameIntelFrameGen))
                    .disabled(s.game_page.gpu_busy)
                    .flat(true)
                    .gamepad_focus(gamepad_focus),
                |st: &mut AppState, _| st.toggle_dropdown(OpenDropdown::GameIntelFrameGen),
            );
            rows.push(perf_reading_row(
                "XeSS frame generation",
                word,
                Some(trigger),
            ));
        }
    }

    if rows.is_empty() {
        let msg = if s.game_page.settings.is_none()
            && s.game_page.dlss.is_none()
            && s.game_page.frame_gen.is_none()
            && s.game_page.shaders.is_none()
        {
            "Checking performance options…"
        } else {
            "No tuning options available for this game."
        };
        rows.push(perf_reading_row(msg, None, None));
    }

    game_glass_card()
        .key("gp-perf-card")
        .child(
            el().w_full()
                .pt(18.0)
                .px(20.0)
                .pb(14.0)
                .child(text("Performance & graphics").font(type_title()).color(FG)),
        )
        .children(rows)
}

pub fn perf_sheet_overlay(s: &AppState, game: &Game) -> Option<El> {
    let sheet = s.game_page.perf_sheet?;
    match sheet {
        GamePerfSheet::Upscalers => Some(upscalers_sheet(s, game)),
        GamePerfSheet::Shaders => Some(shaders_sheet(s, game)),
    }
}

fn upscalers_sheet(s: &AppState, game: &Game) -> El {
    let dlss = s.game_page.dlss.as_ref();
    let view = upscaler_view(dlss);
    let busy = s.game_page.props_busy.as_deref();
    let updating = busy == Some("upscalers");
    let restoring = busy == Some("restore");
    let consenting = busy == Some("consent");
    let gid = game.id.clone();

    let mut body_items: Vec<El> = vec![
        text(game.title.clone())
            .font(type_small())
            .color(fg_muted())
            .w_full()
            .wrap(),
    ];

    if s.game_page.dlss_loading && dlss.is_none() {
        body_items.push(
            text("Checking upscaler files in this game…")
                .font(type_body())
                .color(fg_muted()),
        );
    } else if let Some(d) = dlss {
        if d.ok == Some(false) {
            let msg = trim_stop(d.message.as_deref());
            let err = if msg.is_empty() {
                "Could not check the upscaler files. Reopen this game to try again.".to_string()
            } else {
                msg
            };
            body_items.push(text(err).font(type_small()).color(bad()).w_full().wrap());
        } else if d.items.is_empty() {
            body_items.push(
                text("No upscaler files were found in this game.")
                    .font(type_body())
                    .color(fg_muted())
                    .w_full()
                    .wrap(),
            );
        } else {
            let mut groups: Vec<(String, Vec<&_>)> = Vec::new();
            for item in &d.items {
                let key = item.file_name.to_ascii_lowercase();
                if let Some((_, list)) = groups.iter_mut().find(|(k, _)| *k == key) {
                    list.push(item);
                } else {
                    groups.push((key, vec![item]));
                }
            }
            let rows: Vec<El> = groups
                .into_iter()
                .map(|(_, group)| {
                    let mod_item = group.iter().copied().find(|it| {
                        it.state.as_deref() == Some("mod")
                            && crate::game_actions::upscaler_mod_matches_file(
                                it.mod_name.as_deref(),
                                &it.file_name,
                            )
                    });
                    let game_item = group
                        .iter()
                        .copied()
                        .find(|it| it.state.as_deref() != Some("mod"));
                    let primary = if let Some(m) = mod_item {
                        m
                    } else {
                        group
                            .iter()
                            .copied()
                            .find(|it| it.state.as_deref() == Some("outdated"))
                            .or(game_item)
                            .unwrap_or(group[0])
                    };
                    let name = primary
                        .display_name
                        .as_deref()
                        .filter(|v| !v.trim().is_empty())
                        .or_else(|| {
                            game_item.and_then(|g| {
                                g.display_name.as_deref().filter(|v| !v.trim().is_empty())
                            })
                        })
                        .unwrap_or(&primary.file_name);
                    let cur = primary
                        .current_version
                        .as_deref()
                        .or_else(|| game_item.and_then(|g| g.current_version.as_deref()))
                        .unwrap_or("Unknown");
                    let (detail, badge_text, tone) = match (mod_item, game_item) {
                        (Some(m), Some(_)) => {
                            let mod_name = crate::game_actions::plain_upscaler_mod_name(
                                m.mod_name.as_deref(),
                                &m.file_name,
                            );
                            let explain = match mod_name {
                                Some(mn) => format!(
                                    "{cur} · {} · Game uses {mn} instead of the game’s own file",
                                    m.file_name
                                ),
                                None => format!(
                                    "{cur} · {} · Game uses the mod copy instead of the game’s own file",
                                    m.file_name
                                ),
                            };
                            (explain, "Using mod", BadgeTone::Neutral)
                        }
                        (Some(m), None) => {
                            let mod_name = crate::game_actions::plain_upscaler_mod_name(
                                m.mod_name.as_deref(),
                                &m.file_name,
                            );
                            let explain = match mod_name {
                                Some(mn) => format!("{cur} · {} · Provided by {mn}", m.file_name),
                                None => format!("{cur} · {}", m.file_name),
                            };
                            (explain, "Mod", BadgeTone::Neutral)
                        }
                        _ => {
                            let detail = match (
                                primary.state.as_deref(),
                                primary.latest_version.as_deref(),
                            ) {
                                (Some("outdated"), Some(latest)) if !latest.is_empty() => {
                                    format!("{cur} → {latest} · {}", primary.file_name)
                                }
                                _ => format!("{cur} · {}", primary.file_name),
                            };
                            let (badge_text, tone) = match primary.state.as_deref() {
                                Some("outdated") => ("Update available", BadgeTone::Warn),
                                Some("current" | "newer") => ("Up to date", BadgeTone::Good),
                                _ => ("Found", BadgeTone::Neutral),
                            };
                            (detail, badge_text, tone)
                        }
                    };
                    ListRow::new(name)
                        .detail(Some(&detail))
                        .control(status_badge(badge_text.into(), tone))
                        .build()
                })
                .collect();
            body_items.push(list_card(None, None, rows));
        }

        if view.locked && view.consent.as_deref() != Some("never") {
            let ac = view.anti_cheat_name.as_deref().unwrap_or("anti-cheat");
            let gid_allow = gid.clone();
            body_items.push(list_card(
                None,
                None,
                vec![
                    ListRow::new(format!("Uses {ac}"))
                        .detail(Some(
                            "Exo leaves upscaler files untouched in protected games unless you allow updates.",
                        ))
                        .control(
                            Btn::secondary("gp-upscalers-allow", "Allow updates")
                                .compact()
                                .disabled(game.is_running || busy.is_some())
                                .busy(consenting)
                                .on_press(move |st: &mut AppState| {
                                    st.dlss_consent_game(&gid_allow, true, false);
                                }),
                        )
                        .build(),
                ],
            ));
        }
    }

    for key in ["upscalers", "restore", "consent"] {
        if let Some(note) = s.game_page.props_notes.get(key)
            && !note.text.trim().is_empty()
        {
            body_items.push(
                text(note.text.clone())
                    .font(type_small())
                    .color(if note.bad { bad() } else { good() })
                    .w_full()
                    .wrap(),
            );
        }
    }

    let can_restore = dlss.is_some_and(|d| d.items.iter().any(|it| it.can_restore == Some(true)));
    let can_update = view.updatable > 0 && !view.locked;
    let mut footer = row()
        .w_full()
        .px(20.0)
        .py(14.0)
        .gap(ROW_CONTROL_GAP)
        .justify_end()
        .center_y();
    if can_restore {
        let gid_r = gid.clone();
        footer = footer.child(
            Btn::secondary("gp-upscalers-restore", "Restore original")
                .disabled(game.is_running || busy.is_some())
                .busy(restoring)
                .on_press(move |st: &mut AppState| st.dlss_restore_game(&gid_r)),
        );
    }
    footer = footer.child(
        Btn::secondary("gp-upscalers-done", "Close")
            .on_press(|st: &mut AppState| st.close_game_perf_sheet()),
    );
    if can_update {
        let gid_u = gid.clone();
        footer = footer.child(
            Btn::primary("gp-upscalers-update", "Update all")
                .disabled(game.is_running || busy.is_some())
                .busy(updating)
                .on_press(move |st: &mut AppState| st.dlss_update_all_game(&gid_u)),
        );
    }

    let mut host = modal_host("gp-upscalers-sheet", |st: &mut AppState| {
        st.close_game_perf_sheet();
    })
    .title("Upscalers")
    .return_focus("gp-perf-upscalers")
    .surface(ExoGlass::Sheet)
    .width(scaled(540.0))
    .max_h(scaled(620.0))
    .footer(footer);
    for item in body_items {
        host = host.child(item);
    }
    host.build()
}

fn shaders_sheet(s: &AppState, game: &Game) -> El {
    let sh = s.game_page.shaders.as_ref();
    let busy = s.game_page.props_busy.as_deref() == Some("shaders");
    let gid = game.id.clone();

    let status_word = sh
        .and_then(shader_word)
        .map(|w| w.text)
        .unwrap_or_else(|| "Checking…".into());
    let badge_tone = match sh.map(|x| x.state.as_str()) {
        Some("warmed") => BadgeTone::Good,
        Some("stale") => BadgeTone::Warn,
        Some("error") => BadgeTone::Bad,
        _ => BadgeTone::Neutral,
    };
    let estimate =
        s.pc.shader_games
            .iter()
            .find(|g| g.id == game.id)
            .and_then(|g| g.message.clone());
    let raw_reason = sh
        .and_then(|x| x.reason.as_deref())
        .map(str::trim)
        .filter(|r| !r.is_empty());
    let clean_reason = raw_reason.filter(|r| {
        let lower = r.to_ascii_lowercase();
        !lower.contains("no recording needed")
    });
    let detail = match sh.map(|x| x.state.as_str()) {
        Some("warmed") => "Shaders are compiled and ready for this game.".into(),
        Some("ready") => match estimate {
            Some(ref e) => format!("Ready to compile ahead of time ({e})."),
            None => {
                "Ready to compile ahead of time so the game doesn’t hitch when you play.".into()
            }
        },
        Some("record") => {
            "Play the game once so Exo can capture its shaders, then compile them here.".into()
        }
        Some("stale") => clean_reason.map(str::to_string).unwrap_or_else(|| {
            "Your graphics driver or game changed. Compile again to keep hitching low.".into()
        }),
        _ => clean_reason
            .map(str::to_string)
            .or_else(|| estimate.map(|e| format!("Estimated compile time: {e}")))
            .unwrap_or_else(|| "Shader status for this game.".into()),
    };

    let mut body_items: Vec<El> = vec![
        text(game.title.clone())
            .font(type_small())
            .color(fg_muted())
            .w_full()
            .wrap(),
        list_card(
            None,
            None,
            vec![
                ListRow::new("Shader cache")
                    .detail(Some(&detail))
                    .control(status_badge(status_word, badge_tone))
                    .build(),
            ],
        ),
    ];

    if let Some(note) = s.game_page.props_notes.get("shaders")
        && !note.text.trim().is_empty()
    {
        body_items.push(
            text(note.text.clone())
                .font(type_small())
                .color(if note.bad { bad() } else { good() })
                .w_full()
                .wrap(),
        );
    }

    let can_compile = sh.is_some_and(|x| matches!(x.state.as_str(), "ready" | "record" | "stale"));
    let mut footer = row()
        .w_full()
        .px(20.0)
        .py(14.0)
        .gap(ROW_CONTROL_GAP)
        .justify_end()
        .center_y()
        .child(
            Btn::secondary("gp-shaders-done", "Close")
                .on_press(|st: &mut AppState| st.close_game_perf_sheet()),
        );
    if can_compile {
        footer = footer.child(
            Btn::primary("gp-shaders-compile", "Compile shaders")
                .disabled(game.is_running || busy)
                .busy(busy)
                .on_press(move |st: &mut AppState| st.prepare_game_shaders(&gid)),
        );
    }

    let mut host = modal_host("gp-shaders-sheet", |st: &mut AppState| {
        st.close_game_perf_sheet();
    })
    .title("Shaders")
    .return_focus("gp-perf-shaders")
    .surface(ExoGlass::Sheet)
    .width(scaled(500.0))
    .max_h(scaled(520.0))
    .footer(footer);
    for item in body_items {
        host = host.child(item);
    }
    host.build()
}

#[cfg(test)]
mod tests {
    use crate::game_actions::GamePerfSheet;
    use crate::shell;
    use crate::state::{AppState, Room};
    use exo_rpc::{DlssStatus, DlssStatusItem, ShaderStatus};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    #[test]
    fn upscalers_and_shaders_rows_open_per_game_sheets_over_game_page() {
        let mut s = AppState::with_demo_games();
        s.open_game_page("demo:cyberpunk");
        s.game_page.dlss = Some(DlssStatus {
            ok: Some(true),
            items: vec![DlssStatusItem {
                key: "dlss".into(),
                file_name: "nvngx_dlss.dll".into(),
                display_name: Some("DLSS".into()),
                current_version: Some("310.1.0".into()),
                latest_version: Some("310.2.1".into()),
                state: Some("outdated".into()),
                can_update: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        });
        s.game_page.shaders = Some(ShaderStatus {
            ok: true,
            state: "ready".into(),
            ..Default::default()
        });
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (ux, uy) = rt.find("gp-perf-upscalers").expect("gp-perf-upscalers");
        rt.pointer_move(ux, uy);
        rt.pointer_down(ux, uy);
        rt.pointer_up(ux, uy);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        assert_eq!(rt.state.open_game_id.as_deref(), Some("demo:cyberpunk"));
        assert_eq!(rt.state.room, Room::Library);
        assert_eq!(
            rt.state.game_page.perf_sheet,
            Some(GamePerfSheet::Upscalers)
        );
        assert!(rt.presented("gp-upscalers-sheet").is_some());
        assert!(rt.presented("gp-upscalers-update").is_some());

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(rt.state.game_page.perf_sheet.is_none());
        assert_eq!(rt.state.open_game_id.as_deref(), Some("demo:cyberpunk"));

        let (sx, sy) = rt.find("gp-perf-shaders").expect("gp-perf-shaders");
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(6.0 / 60.0);
        rt.settle_all();
        rt.frame(7.0 / 60.0);

        assert_eq!(rt.state.open_game_id.as_deref(), Some("demo:cyberpunk"));
        assert_eq!(rt.state.room, Room::Library);
        assert_eq!(rt.state.game_page.perf_sheet, Some(GamePerfSheet::Shaders));
        assert!(rt.presented("gp-shaders-sheet").is_some());
        assert!(rt.presented("gp-shaders-compile").is_some());
    }

    #[test]
    #[ignore]
    fn render_qa_d_proofs() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};

        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

        let mut capture = |name: &str, (w, h): (u32, u32), s: AppState| {
            let mut rt = Runtime::new(s, shell::view, (w as f32, h as f32), Env::new(true, 1.0));
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(rune::GlassPolicy::Glass);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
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

        let make_upscalers = || {
            let mut s = AppState::with_demo_games();
            s.open_game_page("demo:cyberpunk");
            s.game_page.dlss = Some(DlssStatus {
                ok: Some(true),
                items: vec![
                    DlssStatusItem {
                        key: "dlss".into(),
                        file_name: "nvngx_dlss.dll".into(),
                        display_name: Some("DLSS".into()),
                        current_version: Some("310.1.0".into()),
                        latest_version: Some("310.2.1".into()),
                        state: Some("outdated".into()),
                        can_update: Some(true),
                        ..Default::default()
                    },
                    DlssStatusItem {
                        key: "xess".into(),
                        file_name: "libxess.dll".into(),
                        display_name: Some("XeSS".into()),
                        current_version: Some("2.0.1.0".into()),
                        latest_version: Some("2.0.1.0".into()),
                        state: Some("current".into()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            });
            s.open_game_perf_sheet(GamePerfSheet::Upscalers);
            s
        };

        let make_shaders = || {
            let mut s = AppState::with_demo_games();
            s.open_game_page("demo:cyberpunk");
            s.game_page.shaders = Some(ShaderStatus {
                ok: true,
                state: "ready".into(),
                ..Default::default()
            });
            s.open_game_perf_sheet(GamePerfSheet::Shaders);
            s
        };

        let make_devices = |with_late: bool| {
            let mut s = AppState::default();
            s.switch_room(Room::Devices);
            if let Some(ref mut list) = s.pc.devices {
                if !with_late {
                    list.devices.retain(|d| d.kind != "controller");
                }
                let devs = list.devices.clone();
                s.pc.record_device_order(&devs);
            }
            s
        };

        let make_captures = || {
            let mut s = AppState::with_demo_games();
            s.media.captures_open = true;
            s
        };

        let make_startup = |expanded: bool| {
            let mut s = AppState::default();
            s.switch_room(Room::Apps);
            s.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Startup;
            s.pc.startup_list = Some(exo_rpc::StartupListReply {
                ok: true,
                message: None,
                extras: 0,
                items: vec![
                    exo_rpc::StartupItem {
                        id: "run:edge-installer".into(),
                        name: "Microsoft Edge Installer".into(),
                        publisher: Some("Microsoft Corporation".into()),
                        command: "\"C:\\Program Files (x86)\\Microsoft\\EdgeUpdate\\setup.exe\" --msedgewebview --silent".into(),
                        source: "run".into(),
                        enabled: true,
                        locked: true,
                        ..Default::default()
                    },
                    exo_rpc::StartupItem {
                        id: "run:synara".into(),
                        name: "SynaraFusionGateway".into(),
                        command: "C:\\Users\\Erix\\AppData\\Roaming\\Synara\\gateway.exe".into(),
                        source: "run".into(),
                        enabled: true,
                        ..Default::default()
                    },
                ],
                removed: Vec::new(),
            });
            if expanded {
                s.pc.startup_details_open
                    .insert("run:edge-installer".into());
            }
            s
        };

        let make_key_empty = || {
            let mut s = AppState::with_demo_games();
            s.key_modal_open = true;
            s.key_preview = Some(exo_rpc::KeyPreview {
                ok: true,
                looks_like_key: false,
                store: Some(String::new()),
                key: None,
            });
            s
        };

        let make_downloads_empty = || {
            let mut s = AppState::with_demo_games();
            s.downloads.open = true;
            s.downloads.loading = false;
            s.downloads.list = Some(crate::downloads::DownloadsList::default());
            s
        };

        for (tag, dims) in [("1280x800", (1280, 800)), ("1920x1080", (1920, 1080))] {
            capture(
                &format!("01-upscalers-sheet-{tag}.png"),
                dims,
                make_upscalers(),
            );
            capture(&format!("02-shaders-sheet-{tag}.png"), dims, make_shaders());
            capture(
                &format!("03-devices-before-{tag}.png"),
                dims,
                make_devices(false),
            );
            capture(
                &format!("04-devices-after-{tag}.png"),
                dims,
                make_devices(true),
            );
            capture(
                &format!("05-captures-first-frame-{tag}.png"),
                dims,
                make_captures(),
            );
            capture(
                &format!("06-startup-collapsed-{tag}.png"),
                dims,
                make_startup(false),
            );
            capture(
                &format!("07-startup-expanded-{tag}.png"),
                dims,
                make_startup(true),
            );
            capture(
                &format!("08-key-dialog-empty-{tag}.png"),
                dims,
                make_key_empty(),
            );
            capture(
                &format!("09-downloads-empty-{tag}.png"),
                dims,
                make_downloads_empty(),
            );
        }
    }

    #[test]
    fn upscalers_sheet_deduplicates_mod_and_game_dll_with_plain_copy_note() {
        let mut s = AppState::with_demo_games();
        s.open_game_page("demo:cyberpunk");
        s.game_page.dlss = Some(exo_rpc::DlssStatus {
            ok: Some(true),
            items: vec![
                exo_rpc::DlssStatusItem {
                    key: "dlss:game".into(),
                    file_name: "nvngx_dlss.dll".into(),
                    display_name: Some("DLSS".into()),
                    current_version: Some("3.7.20".into()),
                    state: Some("current".into()),
                    ..Default::default()
                },
                exo_rpc::DlssStatusItem {
                    key: "dlss:mod".into(),
                    file_name: "nvngx_dlss.dll".into(),
                    display_name: Some("DLSS".into()),
                    current_version: Some("310.2.1".into()),
                    state: Some("mod".into()),
                    mod_name: Some("OptiScaler".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        s.open_game_perf_sheet(GamePerfSheet::Upscalers);
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y = rt.a11y_json();
        assert_eq!(
            a11y.matches("\"DLSS\"").count(),
            1,
            "duplicate DLL entries for the same upscaler must merge into one row"
        );
        assert!(
            a11y.contains("Game uses OptiScaler instead of the game’s own file"),
            "merged mod + game row must explain which copy the game uses"
        );
        assert!(a11y.contains("Using mod"));
    }

    #[test]
    fn shaders_sheet_ready_state_never_shows_no_recording_needed() {
        let mut s = AppState::with_demo_games();
        s.open_game_page("demo:cyberpunk");
        s.game_page.shaders = Some(ShaderStatus {
            ok: true,
            state: "ready".into(),
            reason: Some("No recording needed.".into()),
            ..Default::default()
        });
        s.open_game_perf_sheet(GamePerfSheet::Shaders);
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y = rt.a11y_json();
        assert!(a11y.contains("Not compiled"));
        assert!(a11y.contains("Compile shaders"));
        assert!(
            !a11y.contains("No recording needed"),
            "Shaders sheet must not display contradictory 'No recording needed.' copy"
        );
    }

    #[test]
    fn upscalers_sheet_ignores_fg_only_mod_on_super_resolution_and_summary_matches_mod_count() {
        let mut s = AppState::with_demo_games();
        let gid = s.games[0].id.clone();
        s.open_game_page(&gid);
        s.game_page.dlss = Some(DlssStatus {
            ok: Some(true),
            items: vec![
                DlssStatusItem {
                    key: "bin\\nvngx_dlss.dll".into(),
                    file_name: "nvngx_dlss.dll".into(),
                    display_name: Some("DLSS Super Resolution".into()),
                    current_version: Some("310.5.3".into()),
                    latest_version: Some("310.5.3".into()),
                    state: Some("mod".into()),
                    mod_name: Some("DLSSG SM86".into()),
                    ..Default::default()
                },
                DlssStatusItem {
                    key: "bin\\nvngx_dlssg.dll".into(),
                    file_name: "nvngx_dlssg.dll".into(),
                    display_name: Some("DLSS Frame Generation".into()),
                    current_version: Some("310.5.3".into()),
                    latest_version: Some("310.5.3".into()),
                    state: Some("current".into()),
                    ..Default::default()
                },
                DlssStatusItem {
                    key: "bin\\mod\\nvngx_dlssg.dll".into(),
                    file_name: "nvngx_dlssg.dll".into(),
                    display_name: Some("DLSS Frame Generation".into()),
                    current_version: Some("310.5.3".into()),
                    latest_version: Some("310.5.3".into()),
                    state: Some("mod".into()),
                    mod_name: Some("DLSSG SM86".into()),
                    ..Default::default()
                },
                DlssStatusItem {
                    key: "bin\\amd_fidelityfx_dx12.dll".into(),
                    file_name: "amd_fidelityfx_dx12.dll".into(),
                    display_name: Some("FSR".into()),
                    current_version: Some("3.1.0".into()),
                    latest_version: Some("3.1.0".into()),
                    state: Some("current".into()),
                    ..Default::default()
                },
                DlssStatusItem {
                    key: "bin\\mod\\amd_fidelityfx_dx12.dll".into(),
                    file_name: "amd_fidelityfx_dx12.dll".into(),
                    display_name: Some("FSR".into()),
                    current_version: Some("3.1.0".into()),
                    latest_version: Some("3.1.0".into()),
                    state: Some("mod".into()),
                    mod_name: Some("OptiScaler".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });

        let view = crate::game_actions::upscaler_view(s.game_page.dlss.as_ref());
        assert_eq!(view.mod_files, 2);
        assert_eq!(
            crate::game_actions::upscaler_line_word(&view, None).text,
            "2 files use a mod"
        );

        s.open_game_perf_sheet(GamePerfSheet::Upscalers);
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y = rt.a11y_json();
        assert!(
            !a11y.contains("DLSSG SM86"),
            "Upscalers sheet must translate technical mod jargon into plain language"
        );
        assert!(
            a11y.contains("NVIDIA DLSS frame generation mod"),
            "Frame Generation DLL must describe the DLSSG mod in plain language"
        );
        assert!(a11y.contains("OptiScaler"));
        assert_eq!(
            a11y.matches("Using mod").count(),
            2,
            "Only Frame Generation and OptiScaler files should be tagged Using mod"
        );
    }
}
