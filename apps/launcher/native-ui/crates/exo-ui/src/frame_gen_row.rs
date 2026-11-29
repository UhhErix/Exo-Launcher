use crate::state::AppState;
use exo_kit::{
    Btn, Chip, FG, RADIUS_CARD, RADIUS_PILL, ROW_GAP, ROW_INNER_MIN_H, ROW_PAD_X, ROW_PAD_Y,
    SPRING_QUICK, bad, card_border, chip_row, fg_muted, glass_still_panel_fill, good, hairline,
    icon_check, subtle_fill, type_control, type_section, type_small, warn,
};
use exo_rpc::{FrameGenRoute, Game, GameFrameGen};
use rune::{El, SpringPair, Transition, col, el, row, text};

fn curly(text: &str) -> String {
    text.replace('\'', "\u{2019}")
}

pub fn route_short_label(route: Option<&FrameGenRoute>) -> String {
    let Some(route) = route else {
        return "Not available".into();
    };
    match route.kind.as_str() {
        "native_dlss" => "Built into the game · DLSS".into(),
        "native_fsr" => "Built into the game · FSR 3".into(),
        "native_xess" => "Built into the game · XeSS".into(),
        "mod_optiscaler" => {
            if route.label.contains("OptiScaler FG") {
                "OptiScaler frame generation".into()
            } else {
                "OptiScaler".into()
            }
        }
        "mod_exo_fg_bridge" => "Exo frame generation".into(),
        "mod_dlssg" => "NVIDIA DLSS frame generation".into(),
        "mod_mfg" => "MFG Unlocker".into(),
        "mod_other" => curly(&route.label),
        "driver_smooth_motion" => {
            if route.active {
                "Smooth Motion".into()
            } else {
                "Smooth Motion · Off".into()
            }
        }
        "driver_afmf" => {
            if route.active {
                "AMD Fluid Motion Frames".into()
            } else {
                "AMD Fluid Motion Frames · off".into()
            }
        }
        "driver_xess_override" => match route.choice_value.as_deref() {
            Some(c) if c != "game" => format!("XeSS {c}"),
            _ => "XeSS override".into(),
        },
        "external_exo_flow" => {
            if route.active {
                "Exo Flow".into()
            } else {
                "Exo Flow · Off".into()
            }
        }
        _ => "Not available".into(),
    }
}

pub fn summary_for(state: Option<&GameFrameGen>) -> (String, rune::Color) {
    let Some(fg) = state else {
        return ("Checking frame generation…".into(), fg_muted());
    };
    if !fg.ok && fg.routes.is_empty() {
        let msg = fg
            .message
            .as_deref()
            .filter(|m| !m.is_empty())
            .unwrap_or("Could not check frame generation. Reopen this game to try again.");
        return (curly(msg), bad());
    }
    let selected = fg
        .routes
        .iter()
        .find(|r| r.id == fg.selected_route_id)
        .or_else(|| fg.routes.first());
    let word = if !fg.word.is_empty() {
        fg.word.as_str()
    } else {
        selected
            .map(|r| r.summary.as_str())
            .unwrap_or("Not available")
    };
    let color = if fg.bad {
        bad()
    } else if fg.good {
        good()
    } else {
        fg_muted()
    };
    (curly(word), color)
}

pub fn auto_route(fg: &GameFrameGen) -> Option<&FrameGenRoute> {
    if fg.best_route_id.is_empty()
        || fg.best_route_id == "unavailable"
        || fg.best_route_id == fg.selected_route_id
    {
        return None;
    }
    fg.routes.iter().find(|r| {
        r.id == fg.best_route_id
            && r.selectable
            && !r.requires_risk_confirm
            && (r.auto_enable || matches!(r.tier.as_str(), "native" | "driver"))
    })
}

fn offline_note_for(fg: Option<&GameFrameGen>) -> Option<String> {
    let fg = fg?;
    let route = fg
        .routes
        .iter()
        .find(|r| r.id == fg.selected_route_id)
        .or_else(|| fg.routes.iter().find(|r| r.anti_cheat_verdict == "offline"))?;
    if route.anti_cheat_verdict != "offline" {
        return None;
    }
    let note = route
        .how_to_enable
        .as_deref()
        .filter(|s| !s.is_empty())
        .or((!route.anti_cheat_note.is_empty()).then_some(route.anti_cheat_note.as_str()))?;
    Some(curly(note))
}

pub fn view(s: &AppState, game: &Game) -> El {
    let fg = s.game_frame_gen.as_ref();
    let (sub_text, sub_color) = summary_for(fg);
    let selected = fg.and_then(|d| {
        if d.state == "off" || d.selected_route_id == "off" {
            None
        } else {
            d.routes
                .iter()
                .find(|r| r.id == d.selected_route_id)
                .or_else(|| d.routes.first())
        }
    });
    let mut selectable_routes: Vec<&FrameGenRoute> = Vec::new();
    if let Some(d) = fg {
        let mut seen_native_kinds: Vec<&str> = Vec::new();
        for r in &d.routes {
            if !r.selectable || r.kind == "unavailable" {
                continue;
            }
            if r.tier == "native" {
                if seen_native_kinds.contains(&r.kind.as_str()) {
                    continue;
                }
                seen_native_kinds.push(r.kind.as_str());
            }
            selectable_routes.push(r);
        }
    }
    let has_toggleable = selectable_routes.iter().any(|r| r.tier != "native");
    let show_options =
        !selectable_routes.is_empty() && (has_toggleable || selectable_routes.len() > 1);
    let selected_label = selected.map(|r| route_short_label(Some(r)));
    let tag = selected
        .filter(|r| r.selectable && r.kind != "unavailable" && (r.active || r.tier == "native"))
        .map(|r| {
            if show_options {
                "Active".to_string()
            } else {
                route_short_label(Some(r))
            }
        });
    let display_sub_text = if show_options && selected_label.as_deref() == Some(sub_text.as_str()) {
        if selected.is_some_and(|r| r.tier == "native") {
            "Using the game’s built-in frame generation".to_string()
        } else {
            "Active".to_string()
        }
    } else {
        sub_text
    };
    let offline_note = offline_note_for(fg);
    let pending_risk = s
        .frame_gen_pending_risk
        .as_ref()
        .filter(|p| p.game_id == game.id);

    let mut left = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            text("Frame generation")
                .font(type_section())
                .color(FG)
                .w_full()
                .wrap(),
        )
        .child(
            text(display_sub_text)
                .key("gp-fg-word")
                .font(type_small())
                .color(sub_color)
                .w_full()
                .wrap()
                .transition(
                    Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)),
                ),
        );
    if let Some(note) = offline_note {
        left = left.child(
            text(note)
                .key("gp-fg-note")
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .wrap(),
        );
    }
    if let Some(err) = s.frame_gen_error.as_deref().filter(|e| !e.is_empty()) {
        left = left.child(
            text(curly(err))
                .key("gp-fg-error")
                .font(type_small())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let right = tag.map(|label| {
        row()
            .key("gp-fg-auto")
            .h(28.0)
            .px(11.0)
            .gap(6.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(glass_still_panel_fill())
            .border(1.0, card_border())
            .transition(Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)))
            .child(icon_check(12.0, good()))
            .child(text(label).font(type_control()).color(FG))
    });

    let options = fg.and_then(|d| {
        if !show_options {
            return None;
        }
        let is_off = d.state == "off" || d.selected_route_id == "off";
        let active_non_native = selectable_routes
            .iter()
            .find(|r| r.tier != "native" && r.active)
            .map(|r| r.id.as_str());
        let mut chips: Vec<El> = Vec::new();
        for rt in &selectable_routes {
            let active = !is_off
                && match active_non_native {
                    Some(active_id) => rt.id == active_id,
                    None => rt.id == d.selected_route_id && (rt.active || rt.tier == "native"),
                };
            let gid = game.id.clone();
            let rid = rt.id.clone();
            chips.push(
                Chip::new(
                    format!("gp-fg-route-{}", rt.id),
                    route_short_label(Some(rt)),
                    active,
                )
                .disabled(s.frame_gen_busy)
                .on_press(move |st: &mut AppState| st.request_game_frame_gen(&gid, &rid)),
            );
        }
        if has_toggleable {
            let gid = game.id.clone();
            chips.push(
                Chip::new("gp-fg-route-off", "Off", is_off)
                    .disabled(s.frame_gen_busy)
                    .on_press(move |st: &mut AppState| st.request_game_frame_gen(&gid, "off")),
            );
        }
        Some(
            el().key("gp-fg-options")
                .w_full()
                .pt(8.0)
                .child(chip_row(chips)),
        )
    });

    let risk_box = pending_risk.map(|pending| {
        col()
            .key("gp-fg-risk-confirm-box")
            .w_full()
            .mt(8.0)
            .px(12.0)
            .py(10.0)
            .gap(10.0)
            .radius(RADIUS_CARD)
            .fill(subtle_fill())
            .border(1.0, card_border())
            .child(
                text(curly(&pending.warning))
                    .key("gp-fg-risk-warning")
                    .font(type_small())
                    .color(warn())
                    .w_full()
                    .wrap(),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .center_y()
                    .child(
                        Btn::secondary("gp-fg-risk-cancel", "Cancel")
                            .compact()
                            .disabled(s.frame_gen_busy)
                            .on_press(|st: &mut AppState| st.cancel_game_frame_gen_risk()),
                    )
                    .child(
                        Btn::danger("gp-fg-risk-confirm", "Turn on anyway")
                            .armed(true)
                            .compact()
                            .disabled(s.frame_gen_busy)
                            .on_press(|st: &mut AppState| st.confirm_game_frame_gen_risk()),
                    ),
            )
    });

    col()
        .key("gp-fg-row")
        .w_full()
        .py(ROW_PAD_Y)
        .px(ROW_PAD_X)
        .border_sides([1.0, 0.0, 0.0, 0.0], hairline())
        .child(
            row()
                .w_full()
                .min_h(ROW_INNER_MIN_H)
                .gap(ROW_GAP)
                .justify_between()
                .center_y()
                .child(left)
                .children(right),
        )
        .children(options)
        .children(risk_box)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_route(id: &str, tier: &str, kind: &str, label: &str, summary: &str) -> FrameGenRoute {
        FrameGenRoute {
            id: id.into(),
            tier: tier.into(),
            kind: kind.into(),
            label: label.into(),
            status: "active".into(),
            summary: summary.into(),
            gpu_supported: true,
            gpu_note: "RTX 4070".into(),
            anti_cheat_verdict: "safe".into(),
            anti_cheat_note: "Safe: built into the game".into(),
            auto_enable: false,
            latency_note: "Lowest latency".into(),
            selectable: tier != "unavailable",
            active: tier != "unavailable",
            reason: None,
            how_to_enable: None,
            choice_value: None,
            choices: Vec::new(),
            requires_risk_confirm: false,
            risk_warning: None,
            anti_cheat: None,
        }
    }

    #[test]
    fn summary_never_hardcodes_built_in_when_loading_or_unavailable() {
        let (loading_text, _) = summary_for(None);
        assert_ne!(loading_text, "Built into the game");
        assert!(loading_text.contains("Checking"));

        let unavail = GameFrameGen {
            ok: true,
            best_route_id: "unavailable".into(),
            selected_route_id: "unavailable".into(),
            state: "unavailable".into(),
            word: "Not available: this game's anti-cheat bans modified files".into(),
            good: false,
            bad: false,
            reason: Some("Not available: this game's anti-cheat bans modified files".into()),
            how_to_enable: Some("Anti-Cheat Expert blocks DLL mods; only built-in or signed driver frame generation can run safely here.".into()),
            routes: vec![sample_route(
                "unavailable",
                "unavailable",
                "unavailable",
                "Not available",
                "Not available: this game's anti-cheat bans modified files",
            )],
            ..Default::default()
        };
        let (text, _) = summary_for(Some(&unavail));
        assert_eq!(
            text,
            "Not available: this game\u{2019}s anti-cheat bans modified files"
        );
    }

    #[test]
    fn view_shows_the_route_exo_picked_without_a_menu() {
        let mut state = AppState::with_demo_games();
        state.game_frame_gen = Some(GameFrameGen {
            ok: true,
            best_route_id: "native_dlss".into(),
            selected_route_id: "native_dlss".into(),
            state: "native".into(),
            word: "Built into the game · DLSS".into(),
            routes: vec![
                sample_route(
                    "native_dlss",
                    "native",
                    "native_dlss",
                    "Built into the game · DLSS",
                    "Built into the game · DLSS",
                ),
                sample_route(
                    "driver_smooth_motion",
                    "driver",
                    "driver_smooth_motion",
                    "NVIDIA Smooth Motion",
                    "NVIDIA Smooth Motion · Off",
                ),
            ],
            ..Default::default()
        });
        let mut rt = rune::Runtime::new(
            state,
            |s, _| view(s, &s.games[0]),
            (600.0, 400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.presented("gp-fg-row").is_some());
        assert!(rt.presented("gp-fg-auto").is_some());
        assert!(rt.presented("gp-fg-menu-btn").is_none());
    }

    #[test]
    fn auto_route_picks_best_only_when_safe() {
        let mut fg = GameFrameGen {
            ok: true,
            best_route_id: "driver_smooth_motion".into(),
            selected_route_id: "off".into(),
            routes: vec![sample_route(
                "driver_smooth_motion",
                "driver",
                "driver_smooth_motion",
                "NVIDIA Smooth Motion",
                "NVIDIA Smooth Motion",
            )],
            ..Default::default()
        };
        assert_eq!(
            auto_route(&fg).map(|r| r.id.as_str()),
            Some("driver_smooth_motion")
        );
        fg.selected_route_id = "driver_smooth_motion".into();
        assert!(auto_route(&fg).is_none());
        fg.selected_route_id = "off".into();
        fg.routes[0].requires_risk_confirm = true;
        assert!(auto_route(&fg).is_none());
        fg.routes[0].requires_risk_confirm = false;
        fg.routes[0].tier = "mod".into();
        assert!(auto_route(&fg).is_none());
        fg.routes[0].auto_enable = true;
        assert!(auto_route(&fg).is_some());
    }

    #[test]
    fn route_short_label_covers_mfg_and_optifg() {
        let mfg = sample_route("mod_mfg", "mod", "mod_mfg", "MFG Unlocker", "MFG Unlocker");
        assert_eq!(route_short_label(Some(&mfg)), "MFG Unlocker");
        let optifg = sample_route(
            "mod_optiscaler",
            "mod",
            "mod_optiscaler",
            "OptiScaler FG",
            "OptiScaler FG",
        );
        assert_eq!(
            route_short_label(Some(&optifg)),
            "OptiScaler frame generation"
        );
    }

    #[test]
    fn view_shows_plain_blocked_wording_without_options_for_online_anti_cheat() {
        let mut state = AppState::with_demo_games();
        let mut blocked_route = sample_route(
            "unavailable",
            "unavailable",
            "unavailable",
            "Not available",
            "Not available: this game's anti-cheat bans modified files",
        );
        blocked_route.anti_cheat_verdict = "blocked".into();
        state.game_frame_gen = Some(GameFrameGen {
            ok: true,
            best_route_id: "unavailable".into(),
            selected_route_id: "unavailable".into(),
            state: "unavailable".into(),
            word: "Not available: this game's anti-cheat bans modified files".into(),
            good: false,
            bad: false,
            reason: Some("Not available: this game's anti-cheat bans modified files".into()),
            how_to_enable: Some("Riot Vanguard blocks DLL mods; only built-in or signed driver frame generation can run safely here.".into()),
            routes: vec![blocked_route],
            ..Default::default()
        });
        let mut rt = rune::Runtime::new(
            state,
            |s, _| view(s, &s.games[0]),
            (600.0, 400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.presented("gp-fg-row").is_some());
        assert!(rt.presented("gp-fg-word").is_some());
        assert!(rt.presented("gp-fg-auto").is_none());
        assert!(rt.presented("gp-fg-options").is_none());
        assert!(rt.presented("gp-fg-risk-confirm-box").is_none());
    }

    fn click_key(rt: &mut rune::Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn allowed_game_shows_both_mod_options_and_switches_without_prompt() {
        let mut state = AppState::with_demo_games();
        let mut dlssg = sample_route(
            "mod_dlssg",
            "mod",
            "mod_dlssg",
            "DLSSG SM86",
            "Off · DLSSG SM86 ready",
        );
        dlssg.status = "off".into();
        dlssg.active = false;
        let mut opti = sample_route(
            "mod_optiscaler",
            "mod",
            "mod_optiscaler",
            "OptiScaler",
            "Off · OptiScaler ready",
        );
        opti.status = "off".into();
        opti.active = false;
        state.game_frame_gen = Some(GameFrameGen {
            ok: true,
            best_route_id: "native_fsr".into(),
            selected_route_id: "native_fsr".into(),
            state: "native".into(),
            word: "Built into the game · FSR 3".into(),
            routes: vec![
                sample_route(
                    "native_fsr",
                    "native",
                    "native_fsr",
                    "Built into the game (FSR 3)",
                    "Built into the game · FSR 3",
                ),
                dlssg,
                opti,
            ],
            ..Default::default()
        });
        let mut rt = rune::Runtime::new(
            state,
            |s, _| view(s, &s.games[0]),
            (640.0, 400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.presented("gp-fg-options").is_some());
        assert!(rt.presented("gp-fg-route-mod_dlssg").is_some());
        assert!(rt.presented("gp-fg-route-mod_optiscaler").is_some());
        assert!(rt.presented("gp-fg-route-off").is_some());
        assert!(rt.presented("gp-fg-risk-confirm-box").is_none());

        click_key(&mut rt, "gp-fg-route-mod_dlssg");
        assert!(rt.state.frame_gen_pending_risk.is_none());
        assert_eq!(
            rt.state.game_frame_gen.as_ref().unwrap().selected_route_id,
            "mod_dlssg"
        );
        assert!(rt.presented("gp-fg-risk-confirm-box").is_none());

        click_key(&mut rt, "gp-fg-route-off");
        assert_eq!(rt.state.game_frame_gen.as_ref().unwrap().state, "off");
        assert!(rt.presented("gp-fg-auto").is_none());
    }

    #[test]
    fn offline_note_policy_displays_note_and_allows_without_ban_prompt() {
        let mut state = AppState::with_demo_games();
        let mut opti = sample_route(
            "mod_optiscaler",
            "mod",
            "mod_optiscaler",
            "OptiScaler FG",
            "Off · OptiScaler FG ready",
        );
        opti.status = "off".into();
        opti.active = false;
        opti.anti_cheat_verdict = "offline".into();
        opti.anti_cheat_note =
            "NBA 2K26 runs in offline mode with anti-cheat. Mods load only in offline play.".into();
        opti.how_to_enable = Some(opti.anti_cheat_note.clone());
        state.game_frame_gen = Some(GameFrameGen {
            ok: true,
            best_route_id: "mod_optiscaler".into(),
            selected_route_id: "mod_optiscaler".into(),
            state: "off".into(),
            word: "Off · OptiScaler FG ready".into(),
            routes: vec![opti],
            ..Default::default()
        });
        let mut rt = rune::Runtime::new(
            state,
            |s, _| view(s, &s.games[0]),
            (640.0, 400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.presented("gp-fg-note").is_some());
        assert!(rt.presented("gp-fg-options").is_some());
        assert!(rt.presented("gp-fg-auto").is_none());
        assert!(rt.presented("gp-fg-risk-confirm-box").is_none());

        click_key(&mut rt, "gp-fg-route-mod_optiscaler");
        assert!(rt.state.frame_gen_pending_risk.is_none());
        assert_eq!(rt.state.game_frame_gen.as_ref().unwrap().state, "on");
        assert!(rt.presented("gp-fg-auto").is_some());
    }

    #[test]
    fn opt_in_pve_prompts_once_for_both_mods_remembers_consent_and_allows_undo() {
        let mut state = AppState::with_demo_games();
        let warning = "Wuthering Waves runs Anti-Cheat Expert. It may object to modified files and your account could be actioned.";
        let mut dlssg = sample_route(
            "mod_dlssg",
            "mod",
            "mod_dlssg",
            "DLSSG SM86",
            "Off · DLSSG SM86 ready",
        );
        dlssg.status = "off".into();
        dlssg.active = false;
        dlssg.anti_cheat_verdict = "confirm".into();
        dlssg.requires_risk_confirm = true;
        dlssg.risk_warning = Some(warning.into());
        dlssg.anti_cheat = Some("Anti-Cheat Expert".into());

        let mut opti = sample_route(
            "mod_optiscaler",
            "mod",
            "mod_optiscaler",
            "OptiScaler",
            "Off · OptiScaler ready",
        );
        opti.status = "off".into();
        opti.active = false;
        opti.anti_cheat_verdict = "confirm".into();
        opti.requires_risk_confirm = true;
        opti.risk_warning = Some(warning.into());
        opti.anti_cheat = Some("Anti-Cheat Expert".into());

        state.game_frame_gen = Some(GameFrameGen {
            ok: true,
            best_route_id: "native_fsr".into(),
            selected_route_id: "native_fsr".into(),
            state: "native".into(),
            word: "Built into the game · FSR 3".into(),
            routes: vec![
                sample_route(
                    "native_fsr",
                    "native",
                    "native_fsr",
                    "Built into the game (FSR 3)",
                    "Built into the game · FSR 3",
                ),
                dlssg,
                opti,
            ],
            ..Default::default()
        });
        let mut rt = rune::Runtime::new(
            state,
            |s, _| view(s, &s.games[0]),
            (640.0, 480.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.presented("gp-fg-options").is_some());
        assert!(rt.presented("gp-fg-route-mod_dlssg").is_some());
        assert!(rt.presented("gp-fg-route-mod_optiscaler").is_some());
        assert!(rt.presented("gp-fg-risk-confirm-box").is_none());

        click_key(&mut rt, "gp-fg-route-mod_optiscaler");
        assert!(rt.presented("gp-fg-risk-confirm-box").is_some());
        assert!(rt.presented("gp-fg-risk-warning").is_some());
        assert!(rt.presented("gp-fg-risk-cancel").is_some());
        assert!(rt.presented("gp-fg-risk-confirm").is_some());
        let shown_warning = rt
            .state
            .frame_gen_pending_risk
            .as_ref()
            .expect("pending risk")
            .warning
            .clone();
        assert!(shown_warning.contains("Wuthering Waves"));
        assert!(shown_warning.contains("Anti-Cheat Expert"));
        assert!(shown_warning.contains("modified files"));
        assert_eq!(
            rt.state.game_frame_gen.as_ref().unwrap().selected_route_id,
            "native_fsr"
        );

        click_key(&mut rt, "gp-fg-risk-cancel");
        assert!(rt.state.frame_gen_pending_risk.is_none());
        assert!(rt.find("gp-fg-risk-confirm-box").is_none());
        assert!(rt.presented("gp-fg-risk-confirm-box").is_none());
        assert_eq!(
            rt.state.game_frame_gen.as_ref().unwrap().selected_route_id,
            "native_fsr"
        );

        click_key(&mut rt, "gp-fg-route-mod_dlssg");
        assert!(rt.presented("gp-fg-risk-confirm-box").is_some());
        click_key(&mut rt, "gp-fg-risk-confirm");
        assert!(rt.find("gp-fg-risk-confirm-box").is_none());
        assert!(rt.presented("gp-fg-risk-confirm-box").is_none());
        assert_eq!(
            rt.state.game_frame_gen.as_ref().unwrap().selected_route_id,
            "mod_dlssg"
        );
        assert_eq!(rt.state.game_frame_gen.as_ref().unwrap().state, "on");

        click_key(&mut rt, "gp-fg-route-mod_optiscaler");
        assert!(rt.state.frame_gen_pending_risk.is_none());
        assert!(rt.presented("gp-fg-risk-confirm-box").is_none());
        assert_eq!(
            rt.state.game_frame_gen.as_ref().unwrap().selected_route_id,
            "mod_optiscaler"
        );

        click_key(&mut rt, "gp-fg-route-off");
        assert_eq!(rt.state.game_frame_gen.as_ref().unwrap().state, "off");
        assert!(rt.presented("gp-fg-auto").is_none());
    }

    #[test]
    fn frame_gen_row_lists_built_in_fsr3_only_once() {
        let mut state = AppState::with_demo_games();
        let mut dlssg = sample_route(
            "mod_dlssg",
            "mod",
            "mod_dlssg",
            "NVIDIA DLSS FG",
            "Off · NVIDIA DLSS FG ready",
        );
        dlssg.status = "off".into();
        dlssg.active = false;
        let mut opti = sample_route(
            "mod_optiscaler",
            "mod",
            "mod_optiscaler",
            "OptiScaler FG",
            "Off · OptiScaler FG ready",
        );
        opti.status = "off".into();
        opti.active = false;
        state.game_frame_gen = Some(GameFrameGen {
            ok: true,
            best_route_id: "native_fsr".into(),
            selected_route_id: "native_fsr".into(),
            state: "native".into(),
            word: "Built into the game · FSR 3".into(),
            routes: vec![
                sample_route(
                    "native_fsr",
                    "native",
                    "native_fsr",
                    "Built into the game · FSR 3",
                    "Built into the game · FSR 3",
                ),
                sample_route(
                    "native_fsr_dup",
                    "native",
                    "native_fsr",
                    "Built into the game · FSR 3",
                    "Built into the game · FSR 3",
                ),
                dlssg,
                opti,
            ],
            ..Default::default()
        });
        let mut rt = rune::Runtime::new(
            state,
            |s, _| view(s, &s.games[0]),
            (640.0, 400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);

        let a11y = rt.a11y_json();
        assert_eq!(
            a11y.matches("Built into the game · FSR 3").count(),
            1,
            "Frame generation row must display Built into the game · FSR 3 only once: {a11y}"
        );
        assert_eq!(
            a11y.matches("FSR 3").count(),
            1,
            "Frame generation row must list FSR 3 only once: {a11y}"
        );
    }
}
