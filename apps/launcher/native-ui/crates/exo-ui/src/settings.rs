use crate::pc_state::SettingsSection;
use crate::settings_account::account_section;
use crate::settings_privacy::{backup_section, privacy_section};
use crate::settings_shell::{
    Choice, Group, Page, SearchHit, Sheet, chips, choice_row, divider, group, nav_item, nav_list,
    row_extra, search_field, search_hits, sheet, slider_control, stack,
    toggle_row as shell_toggle_row,
};
use crate::settings_state::{
    CHANGELOG_URL, DOWNLOAD_HOURS, OBS_OVERLAY_URL, PRIVACY_URL, SUPPORT_URL, download_hours_label,
    search_settings,
};
use crate::settings_stores::{shaders_section, stores_section};
use crate::state::{AppState, InputMode, OpenDropdown};
use exo_kit::{
    SETTINGS_ROW_PAD_X, SETTINGS_ROW_PAD_Y, SETTINGS_SLIDER_W, SelectTrigger, fg_muted, good,
    hover_fill, icon_info, icon_library, icon_sliders, icon_trophy, icon_user, progress_bar,
    scaled, select_trigger, slider_drag_fraction, slider_range, slider_track, type_body,
    type_small,
};
use rune::{Color, Cursor, El, Phase, col, el, row, text};
use std::rc::Rc;

pub(crate) use crate::settings_shell::{
    set_btn, set_danger_btn, set_primary_btn, set_row, settings_card,
};

const REVEAL_AT: f32 = 16.0;

pub(crate) fn nav_label(sec: SettingsSection) -> &'static str {
    match sec.tab() {
        SettingsSection::Library => "Library and downloads",
        SettingsSection::InGame => "In game and capture",
        SettingsSection::Account => "Account",
        SettingsSection::About => "About and privacy",
        _ => "General",
    }
}

fn nav_icon(sec: SettingsSection) -> fn(f32, Color) -> El {
    match sec.tab() {
        SettingsSection::Library => icon_library,
        SettingsSection::InGame => icon_trophy,
        SettingsSection::Account => icon_user,
        SettingsSection::About => icon_info,
        _ => icon_sliders,
    }
}

fn text_size_label(raw: &str) -> &'static str {
    match raw {
        "small" => "Small",
        "large" => "Large",
        _ => "Normal",
    }
}

fn toggle_row(
    key: &'static str,
    title: &'static str,
    subtitle: Option<&'static str>,
    field: &'static str,
    value: bool,
    highlight: bool,
) -> El {
    shell_toggle_row(
        key,
        title,
        subtitle,
        value,
        highlight,
        move |s: &mut AppState| {
            s.set_bool_setting(field, !value);
        },
    )
}

fn is_highlighted(s: &AppState, id: &str) -> bool {
    s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id)
}

fn general_groups(s: &AppState) -> Vec<Group> {
    let set = &s.settings;
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let exo_rows = vec![
        set_row(
            "Text size",
            None,
            None,
            is_highlighted(s, "general-text-size"),
            select_trigger(
                SelectTrigger::new(
                    "set-text-size-select",
                    "Text size",
                    text_size_label(set.text_size.as_deref().unwrap_or("normal")),
                )
                .flat(true)
                .open(s.open_dropdown == Some(OpenDropdown::TextSize))
                .gamepad_focus(gamepad_focus),
                |s: &mut AppState, _| s.toggle_dropdown(OpenDropdown::TextSize),
            ),
        ),
        toggle_row(
            "set-start-win",
            "Open Exo when Windows starts",
            None,
            "startWithWindows",
            set.start_with_windows,
            is_highlighted(s, "general-startup"),
        ),
    ];
    vec![
        group("Exo", exo_rows),
        group("Music", music_rows(s)),
        backup_section(s),
    ]
}

fn library_groups(s: &AppState) -> Vec<Group> {
    let set = &s.settings;
    let mut groups = vec![
        stores_section(s),
        group(
            "Display",
            vec![toggle_row(
                "set-lib-tools",
                "Show tools and soundtracks",
                None,
                "showLibraryTools",
                set.show_library_tools,
                is_highlighted(s, "library-tools"),
            )],
        ),
    ];
    groups.extend(shaders_section(s));
    groups
}

fn downloads_groups(s: &AppState) -> Vec<Group> {
    let set = &s.settings;
    let root = set
        .default_install_root
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let picking = s.wp4.picking_folder;

    let mut folder_btns = Vec::new();
    if root.is_some() {
        folder_btns.push(
            set_btn("set-install-root-reset", "Reset", None)
                .disabled(picking)
                .on_press(|s: &mut AppState| s.wp4_reset_install_folder()),
        );
    }
    folder_btns.push(
        set_btn(
            "set-install-root-change",
            if picking { "Choosing…" } else { "Change" },
            None,
        )
        .disabled(picking)
        .on_press(|s: &mut AppState| s.wp4_pick_install_folder()),
    );

    let hours_label = download_hours_label(set.download_hours_start, set.download_hours_end);
    let hours_open = s.wp4.download_hours_open;
    let hours_trigger = select_trigger(
        SelectTrigger::new("set-download-hours-select", "Download hours", hours_label)
            .flat(true)
            .open(hours_open),
        |s: &mut AppState, _| s.wp4.download_hours_open = !s.wp4.download_hours_open,
    );

    let mut install_card = settings_card()
        .child(set_row(
            "Install folder",
            Some(root.unwrap_or("Exo's Games folder")),
            s.wp4.folder_error.as_deref(),
            is_highlighted(s, "downloads-folder"),
            crate::settings_shell::controls(folder_btns),
        ))
        .child(divider())
        .child(set_row(
            "Download hours",
            None,
            None,
            is_highlighted(s, "downloads-hours"),
            hours_trigger,
        ));

    if hours_open {
        let presets = DOWNLOAD_HOURS
            .iter()
            .map(|preset| {
                let active = set.download_hours_start == preset.start
                    && set.download_hours_end == preset.end;
                Choice::new(
                    format!("set-dl-hours-{}", preset.value),
                    preset.label,
                    active,
                    move |s: &mut AppState| s.wp4_set_download_hours(preset.start, preset.end),
                )
                .role("button")
            })
            .collect();
        install_card = install_card.child(row_extra(chips(presets)));
    }

    let upscaler_ac = set.upscaler_anti_cheat_everywhere;
    let updates = vec![
        toggle_row(
            "set-auto-upd",
            "Update games automatically",
            None,
            "autoUpdateGames",
            set.auto_update_games,
            is_highlighted(s, "downloads-auto-update"),
        ),
        shell_toggle_row(
            "set-upscalers-anticheat",
            "Update DLSS, FSR and XeSS in anti-cheat games",
            Some("May carry a ban risk. Never touches Riot games or Vanguard."),
            upscaler_ac,
            is_highlighted(s, "downloads-upscalers"),
            move |s: &mut AppState| s.wp4_set_upscaler_anticheat(!upscaler_ac),
        ),
    ];

    vec![
        Group::card("Installs", None, install_card),
        group("Updates", updates),
    ]
}

fn in_game_groups(s: &AppState) -> Vec<Group> {
    let set = &s.settings;
    let volume = set.achievement_volume.unwrap_or(60).clamp(0, 100);
    let vol_label = if volume == 0 {
        "Off".to_string()
    } else {
        format!("{volume}%")
    };
    let frac = volume as f32 / 100.0;
    let slider = slider_track(
        "set-ach-volume-slider",
        "Pop-up sound",
        scaled(SETTINGS_SLIDER_W),
        frac,
        s.wp4.achievement_slider_dragging,
        false,
    )
    .on_drag(move |s: &mut AppState, d, _| {
        let pct = (slider_drag_fraction(d, frac) * 20.0).round() as i32 * 5;
        match d.phase {
            Phase::Down | Phase::Move => {
                s.wp4.achievement_slider_dragging = true;
                s.wp4_set_achievement_volume(pct, false);
            }
            Phase::Up => {
                s.wp4.achievement_slider_dragging = false;
                if !d.cancelled() {
                    s.wp4_set_achievement_volume(pct, true);
                }
            }
        }
    });
    let slider = slider_range(
        slider,
        f64::from(volume),
        0.0,
        100.0,
        5.0,
        true,
        |s: &mut AppState, v| s.wp4_set_achievement_volume(v.round() as i32, true),
    );

    let copied = s
        .wp4
        .obs_copied_until
        .is_some_and(|until| s.wp4_now_secs() < until);

    let fps_on =
        s.pc.fps_counter_state
            .as_ref()
            .map(|f| f.on)
            .unwrap_or(set.fps_counter);
    let fps_signout =
        s.pc.fps_counter_state
            .as_ref()
            .is_some_and(|f| f.state == "signout");

    let ach_rows = vec![
        toggle_row(
            "set-ach-banners",
            "Show achievement pop-ups",
            None,
            "achievementBanners",
            set.achievement_banners,
            is_highlighted(s, "ingame-achievements"),
        ),
        set_row(
            "Pop-up sound",
            None,
            s.wp4.achievement_volume_error.as_deref(),
            is_highlighted(s, "ingame-sound"),
            slider_control(slider, vol_label),
        ),
        set_row(
            "Test pop-up",
            None,
            s.wp4.achievement_preview_error.as_deref(),
            is_highlighted(s, "ingame-test"),
            set_btn("set-ach-preview", "Show", None)
                .on_press(|s: &mut AppState| s.wp4_preview_achievement()),
        ),
        set_row(
            "OBS overlay URL",
            None,
            None,
            is_highlighted(s, "ingame-obs"),
            set_btn("set-obs-copy", if copied { "Copied" } else { "Copy" }, None).on_press_tx(
                |s: &mut AppState, tx| {
                    tx.copy(OBS_OVERLAY_URL);
                    s.wp4.obs_copied_until = Some(s.wp4_now_secs() + 2.0);
                },
            ),
        ),
    ];

    let mut fps_rows = vec![shell_toggle_row(
        "set-fps-counter",
        "Show FPS counter",
        fps_signout.then_some("Sign out to finish"),
        fps_on,
        is_highlighted(s, "ingame-fps"),
        move |s: &mut AppState| s.toggle_fps_counter(!fps_on),
    )];

    if fps_on {
        let cur_pos = set.fps_counter_position.as_deref().unwrap_or("right");
        let pos_label = match cur_pos {
            "left" => "Top left",
            "middle" => "Top middle",
            _ => "Top right",
        };
        let gamepad_focus = s.input_mode == InputMode::Gamepad;
        fps_rows.push(set_row(
            "Position",
            None,
            None,
            false,
            select_trigger(
                SelectTrigger::new("set-fps-position", "Position", pos_label)
                    .flat(true)
                    .open(s.open_dropdown == Some(OpenDropdown::FpsPosition))
                    .gamepad_focus(gamepad_focus),
                |s: &mut AppState, _| s.toggle_dropdown(OpenDropdown::FpsPosition),
            ),
        ));

        const FPS_ITEMS: &[(&str, &str, &str)] = &[
            ("set-fps-low", "low", "1% low"),
            ("set-fps-frametime", "frametime", "Frame time"),
            ("set-fps-gpu", "gpu", "GPU use"),
            ("set-fps-gputemp", "gputemp", "GPU temperature"),
            ("set-fps-cpu", "cpu", "CPU use"),
            ("set-fps-vram", "vram", "VRAM"),
            ("set-fps-ram", "ram", "RAM"),
            ("set-fps-battery", "battery", "Lowest battery"),
            ("set-fps-clock", "clock", "Time of day"),
        ];
        let items = FPS_ITEMS
            .iter()
            .map(|&(key, id, label)| {
                let checked = set.fps_counter_items.iter().any(|x| x == id);
                Choice::new(key, label, checked, move |s: &mut AppState| {
                    s.toggle_fps_counter_item(id)
                })
                .role("button")
                .checked()
            })
            .collect();
        fps_rows.push(choice_row("Also show", None, items));
    }

    vec![
        group("Achievements", ach_rows),
        group("FPS counter", fps_rows),
    ]
}

fn yt_notification_label(raw: &str) -> &'static str {
    match raw {
        "allow" => "Allow",
        "block" => "Block",
        _ => "Ask",
    }
}

fn next_yt_notification(raw: &str) -> &'static str {
    match raw {
        "ask" => "allow",
        "allow" => "block",
        _ => "ask",
    }
}

fn music_rows(s: &AppState) -> Vec<El> {
    let web_prefs = s.wp4.web_prefs.as_ref().or(s.pc.web_preferences.as_ref());
    let pref_svc = web_prefs.and_then(|w| w.music_service.as_deref());
    let current = match pref_svc {
        Some("spotify") => "Spotify",
        Some("apple") => "Apple Music",
        Some("youtube") => "YouTube Music",
        _ => s.media.music_service.label(),
    };
    let is_youtube = pref_svc == Some("youtube")
        || (pref_svc.is_none()
            && s.media.music_service == crate::media_state::MusicService::YouTube);
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let mut rows = vec![set_row(
        "Music service",
        None,
        s.wp4.web_prefs_error.as_deref(),
        is_highlighted(s, "music-service"),
        select_trigger(
            SelectTrigger::new("set-music-service-select", "Music service", current)
                .flat(true)
                .open(s.open_dropdown == Some(OpenDropdown::MusicService))
                .gamepad_focus(gamepad_focus),
            |s: &mut AppState, _| s.toggle_dropdown(OpenDropdown::MusicService),
        ),
    )];
    if is_youtube {
        let notif = web_prefs
            .map(|p| p.notifications.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or("ask");
        let next = next_yt_notification(notif);
        rows.push(set_row(
            "YouTube Music notifications",
            None,
            None,
            false,
            set_btn("set-yt-notifications", yt_notification_label(notif), None)
                .disabled(s.wp4.web_prefs_saving)
                .on_press(move |s: &mut AppState| s.wp4_set_web_notifications(next)),
        ));
    }
    rows
}

fn about_link(
    key: &'static str,
    label: &'static str,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .h(32.0)
        .px(4.0)
        .center_y()
        .radius(6.0)
        .hover(hover_fill())
        .on_press(on_press)
        .child(text(label).font(type_body()).color(fg_muted()))
}

fn about_groups(s: &AppState) -> Vec<Group> {
    let ver = s
        .settings
        .app_version
        .as_deref()
        .or_else(|| {
            s.pc.system_about
                .as_ref()
                .and_then(|a| a.version.as_deref())
        })
        .or_else(|| {
            s.pc.update_check
                .as_ref()
                .and_then(|u| u.current.as_deref())
        });
    let upd_avail =
        s.pc.update_check
            .as_ref()
            .is_some_and(|u| u.update_available);
    let upd_title = match ver {
        Some(v) if !v.is_empty() => {
            format!("Exo Launcher {}", crate::whats_new::version_label(v))
        }
        _ => "Exo Launcher".to_string(),
    };
    let upd_status_note = s
        .wp4
        .update_note
        .as_ref()
        .filter(|n| !n.error)
        .map(|n| n.text.clone());
    let upd_err = s
        .wp4
        .update_note
        .as_ref()
        .filter(|n| n.error)
        .map(|n| n.text.as_str());

    let mut card = settings_card().child(set_row(
        &upd_title,
        upd_status_note.as_deref(),
        upd_err,
        is_highlighted(s, "about-updates"),
        row()
            .gap(10.0)
            .center_y()
            .children((!upd_avail).then(|| {
                set_btn(
                    "set-check-upd",
                    if s.pc.checking_update {
                        "Checking…"
                    } else {
                        "Check for updates"
                    },
                    None,
                )
                .disabled(s.pc.checking_update)
                .on_press(|s: &mut AppState| s.check_app_update())
            }))
            .children(upd_avail.then(|| {
                set_primary_btn("set-install-upd", "Install update", None)
                    .on_press(|s: &mut AppState| s.install_app_update())
            })),
    ));

    if let Some(ref prog) = s.pc.update_progress {
        let pct = (prog.percent.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
        card = card.child(row_extra(
            col()
                .w_full()
                .gap(6.0)
                .child(text(prog.status.clone()).font(type_small()).color(good()))
                .child(progress_bar(320.0, pct)),
        ));
    }

    let caches_busy = s.wp4.caches_busy;
    card = card
        .child(divider())
        .child(set_row(
            "Clear caches",
            s.wp4.caches_done.then_some("Caches cleared."),
            s.wp4.caches_error.as_deref(),
            is_highlighted(s, "about-caches"),
            set_btn(
                "set-clear-caches",
                if caches_busy { "Clearing…" } else { "Clear" },
                None,
            )
            .disabled(caches_busy)
            .on_press(|s: &mut AppState| s.wp4_clear_caches()),
        ))
        .child(divider())
        .child(
            row()
                .w_full()
                .px(SETTINGS_ROW_PAD_X - 4.0)
                .py(SETTINGS_ROW_PAD_Y)
                .gap(20.0)
                .center_y()
                .flex_wrap()
                .child(about_link(
                    "set-about-report",
                    "Report a problem",
                    |s: &mut AppState| s.wp4_open_report(),
                ))
                .child(about_link(
                    "set-about-tour",
                    "Take the tour",
                    |s: &mut AppState| s.start_tour(),
                ))
                .child(about_link(
                    "set-about-changelog",
                    "Changelog",
                    |s: &mut AppState| s.wp4_open_url(CHANGELOG_URL),
                ))
                .child(about_link(
                    "set-about-privacy",
                    "Privacy",
                    |s: &mut AppState| s.wp4_open_url(PRIVACY_URL),
                ))
                .child(about_link(
                    "set-about-support",
                    "Support Exo",
                    |s: &mut AppState| s.wp4_open_url(SUPPORT_URL),
                )),
        );

    vec![Group::card("App", None, card), privacy_section(s)]
}

fn tab_groups(s: &AppState, at: SettingsSection) -> (Vec<Group>, Option<String>) {
    let (mut groups, tail) = match at.tab() {
        SettingsSection::Library => (library_groups(s), downloads_groups(s)),
        SettingsSection::InGame => (in_game_groups(s), crate::captures::settings_body(s)),
        SettingsSection::Account => (account_section(s), Vec::new()),
        SettingsSection::About => (about_groups(s), Vec::new()),
        _ => (general_groups(s), Vec::new()),
    };
    let anchor = (at != at.tab())
        .then(|| tail.first().map(Group::head_key))
        .flatten();
    groups.extend(tail);
    (groups, anchor)
}

fn reveal_marker(target: String) -> El {
    el().key(format!("settings-reveal-{target}"))
        .size(0.0, 0.0)
        .on_layout_tx(move |s: &mut AppState, _, tx| {
            s.wp4.reveal = None;
            s.pc.settings_section = s.pc.settings_section.tab();
            tx.scroll_key_to(target.clone(), REVEAL_AT);
        })
}

pub fn view(s: &AppState) -> El {
    let at = s.pc.settings_section;
    let tab = at.tab();
    let q = s.pc.settings_query.text.trim().to_string();
    let nav = if q.is_empty() {
        nav_list(
            SettingsSection::TABS
                .into_iter()
                .map(|sec| {
                    nav_item(
                        "settings",
                        sec.key(),
                        nav_label(sec),
                        nav_icon(sec),
                        tab == sec,
                        move |s: &mut AppState| {
                            s.pc.settings_section = sec;
                            s.wp4.reveal = None;
                            s.pc.settings_query.text.clear();
                            s.pc.settings_query.sync_invariants();
                        },
                    )
                })
                .collect(),
        )
    } else {
        search_hits(
            "settings",
            search_settings(&q)
                .into_iter()
                .map(|entry| SearchHit {
                    key: format!("set-hit-{}", entry.id),
                    label: entry.label,
                    page_label: entry.page_label,
                    on_press: Rc::new(move |s: &mut AppState| s.wp4_jump_to_setting(entry)),
                })
                .collect(),
        )
    };

    let (groups, anchor) = tab_groups(s, at);
    let body = col()
        .w_full()
        .children(s.wp4.reveal.clone().or(anchor).map(reveal_marker))
        .child(stack(groups));

    sheet(
        s,
        Sheet {
            prefix: "settings",
            key: "settings-modal",
            title: "Settings",
            search: search_field(
                "settings",
                &s.pc.settings_query,
                "Search settings",
                "Clear settings search",
                |s: &mut AppState| &mut s.pc.settings_query,
            ),
            nav,
            page: Page {
                pane: format!("{tab:?}"),
                title: nav_label(tab).to_string(),
                action: None,
                body,
            },
            close_key: "settings-back",
            close_label: "Close settings",
        },
        |s: &mut AppState| s.close_settings(),
    )
}

#[cfg(test)]
mod tests {
    use crate::pc_state::SettingsSection;
    use crate::settings_shell::tests::{app_settings, settled};
    use crate::shell;
    use crate::state::{AppState, Room};
    use rune::motion_gate::Run;
    use rune::render::KIND_LIQUID_GLASS;
    use rune::{Env, Runtime};

    fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
        rt.presented(key).unwrap_or_else(|| panic!("{key}")).0
    }

    fn tap(rt: &mut Runtime<AppState>, key: &str, t: f64) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(t);
        rt.settle_all();
        rt.frame(t + 1.0 / 60.0);
    }

    #[test]
    fn settings_opens_as_a_sheet_over_the_room_behind() {
        let mut s = AppState::default();
        s.switch_room(Room::Store);
        let mut rt = settled(s, (1920.0, 1080.0));

        tap(&mut rt, "nav-settings", 0.1);
        assert!(rt.state.settings_open);
        assert_eq!(rt.state.room, Room::Store);
        assert_eq!(rt.state.pc.settings_section, SettingsSection::General);
        assert!(rt.presented("settings-modal").is_some());
        assert!(rt.presented("room-store").is_some());
        assert!(rt.presented("room-settings").is_none());

        tap(&mut rt, "settings-back", 0.2);
        assert!(!rt.state.settings_open);
        assert!(rt.presented("settings-modal").is_none());

        tap(&mut rt, "nav-settings", 0.3);
        assert!(rt.state.settings_open);
        tap(&mut rt, "nav-settings", 0.4);
        assert!(!rt.state.settings_open, "the gear closes what it opened");

        tap(&mut rt, "nav-settings", 0.5);
        rt.pointer_move(30.0, 1040.0);
        rt.pointer_down(30.0, 1040.0);
        rt.pointer_up(30.0, 1040.0);
        rt.frame(0.6);
        assert!(!rt.state.settings_open, "a press on the scrim closes it");

        tap(&mut rt, "nav-settings", 0.7);
        rt.update(|s, _| assert!(s.dismiss_top_layer()));
        rt.frame(0.8);
        assert!(!rt.state.settings_open);

        rt.update(|s, _| {
            s.toggle_settings();
            s.switch_room(Room::Library);
        });
        rt.frame(0.9);
        assert!(!rt.state.settings_open, "going to a room closes settings");
        assert_eq!(rt.state.room, Room::Library);
    }

    #[test]
    fn settings_is_one_column_in_one_fixed_sheet() {
        let rt = settled(app_settings(SettingsSection::General), (1920.0, 1080.0));
        let sheet = rect(&rt, "settings-modal");
        assert!(
            (sheet[2] - exo_kit::SETTINGS_SHEET_W).abs() <= 0.5
                && (sheet[3] - exo_kit::SETTINGS_SHEET_H).abs() <= 0.5,
            "{sheet:?}"
        );
        assert!(rt.presented("settings-col-left").is_none());
        let a = rect(&rt, "set-label-Text size");
        let b = rect(&rt, "set-label-Last backup");
        let c = rect(&rt, "set-label-Music service");
        assert!(
            (a[0] - b[0]).abs() <= 0.5 && (a[0] - c[0]).abs() <= 0.5,
            "{a:?} {b:?} {c:?}"
        );
        assert!(a[1] < c[1] && c[1] < b[1], "Exo, then Music, then Backups");
        let side = rect(&rt, "settings-sidebar");
        let scroll = rect(&rt, "settings-scroll");
        assert!(
            scroll[0] > side[0] + side[2],
            "column sits right of the sidebar"
        );
        assert!(rt.find("set-discord-layout-exo").is_none());
        assert!(rt.find("set-sub-Discord layout").is_none());

        let glass = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
            .count();
        assert!(glass <= 6, "Settings: {glass} Liquid Glass draws, bound 6");

        let small = settled(app_settings(SettingsSection::General), (1280.0, 720.0));
        let sheet = rect(&small, "settings-modal");
        assert!(
            sheet[1] >= exo_kit::TITLEBAR_HEIGHT && sheet[1] + sheet[3] <= 720.0,
            "{sheet:?}"
        );
        let title = rect(&small, "settings-page-title-text");
        let scroll = rect(&small, "settings-scroll");
        assert!(
            scroll[1] >= title[1] + title[3],
            "title sits above the scroll"
        );
    }

    #[test]
    fn old_sections_land_on_their_tab_and_scroll_to_their_group() {
        for (sec, tab, head) in [
            (
                SettingsSection::Downloads,
                SettingsSection::Library,
                "set-sec-head-Installs",
            ),
            (
                SettingsSection::Capture,
                SettingsSection::InGame,
                "set-sec-head-Recording",
            ),
        ] {
            let rt = settled(app_settings(sec), (1280.0, 560.0));
            assert_eq!(rt.state.pc.settings_section, tab, "{sec:?}");
            let pill = rect(&rt, "settings-nav-pill");
            let item = rect(&rt, tab.key());
            assert!((pill[1] - item[1]).abs() <= 0.5, "{sec:?} nav");
            let scroll = rect(&rt, "settings-scroll");
            let at = rect(&rt, head);
            assert!(
                at[1] >= scroll[1] && at[1] <= scroll[1] + 40.0,
                "{sec:?}: {head} at {at:?}, scroll {scroll:?}"
            );
        }
    }

    #[test]
    fn capture_rows_match_the_other_rows_and_report_a_missing_install() {
        let mut state = app_settings(SettingsSection::InGame);
        state.status = crate::state::HostStatus::Standalone;
        let mut rt = settled(state, (1920.0, 1080.0));
        let ach = rect(&rt, "set-sec-head-Achievements");
        let rec = rect(&rt, "set-sec-head-Recording");
        assert!((ach[0] - rec[0]).abs() <= 0.5, "{ach:?} vs {rec:?}");
        let row = rect(&rt, "set-label-Show achievement pop-ups");

        rt.update(|s, _| {
            s.media.capture_status = Some(exo_rpc::CaptureStatusReply {
                ok: true,
                present: false,
                ..Default::default()
            });
        });
        rt.settle_all();
        rt.frame(1.0);
        let label = rect(&rt, "set-label-Exo Capture");
        assert!((label[0] - row[0]).abs() <= 0.5, "{label:?} vs {row:?}");
        assert!(rt.find("set-sec-head-Exo Capture").is_none());
        assert!(rt.find("cap-set-get").is_none());
        assert!(rt.presented("set-sub-Exo Capture").is_some());
    }

    #[test]
    fn settings_section_switch_motion_gate() {
        for reduce_motion in [false, true] {
            let mut state = AppState::default();
            state.settings.reduce_motion = reduce_motion;
            state.switch_room(Room::Settings);
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            let mut run = Run::new(rt, 120.0);
            run.idle(0.5);
            run.step();
            run.act("switch to Library", |rt| Run::tap(rt, "set-sec-library"));
            run.play(0.5);
            run.act("switch to About", |rt| Run::tap(rt, "set-sec-about"));
            run.play(0.5);
            let findings = run.finish();
            assert!(
                findings.is_empty(),
                "motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
            );
        }
    }

    #[test]
    fn settings_search_jumps_to_target_tab_and_reveals_the_row() {
        let mut rt = settled(app_settings(SettingsSection::General), (1280.0, 720.0));
        rt.update(|s, _| s.pc.settings_query = rune::TextEdit::new("upscalers"));
        rt.frame(1.0);
        let key = "set-hit-downloads-upscalers";
        assert!(rt.presented(key).is_some());
        tap(&mut rt, key, 1.1);
        assert_eq!(rt.state.pc.settings_section, SettingsSection::Library);
        assert!(rt.state.pc.settings_query.text.is_empty());
        assert!(rt.state.wp4.reveal.is_none());
        let scroll = rect(&rt, "settings-scroll");
        let label = rect(
            &rt,
            "set-label-Update DLSS, FSR and XeSS in anti-cheat games",
        );
        assert!(
            label[1] >= scroll[1] && label[1] + label[3] <= scroll[1] + scroll[3],
            "{label:?} inside {scroll:?}"
        );
    }

    #[test]
    fn pop_up_sound_slider_keeps_the_grab_offset() {
        let mut state = app_settings(SettingsSection::InGame);
        state.settings.achievement_volume = Some(60);
        let mut rt = settled(state, (1920.0, 1080.0));
        let track = rect(&rt, "set-ach-volume-slider");
        let x = track[0] + track[2] * 0.6 + 6.0;
        let y = track[1] + track[3] * 0.5;
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(1.0);
        rt.pointer_up(x, y);
        rt.frame(1.1);
        assert_eq!(rt.state.settings.achievement_volume, Some(60));
    }

    #[test]
    fn wp4_overlays_steam_signin_account_sheet_clients_gate_and_events_render_cleanly() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.switch_room(Room::Settings);
            s.pc.settings_section = SettingsSection::About;
            s.wp4_open_report();
        });
        rt.frame(0.0);
        assert!(rt.presented("report-problem-modal").is_some());
        rt.update(|s, _| {
            assert!(s.dismiss_top_layer());
        });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.wp4.report_open);
        assert!(rt.state.settings_open);

        rt.update(|s, _| {
            s.pc.settings_section = SettingsSection::Library;
            s.wp4.stores.push(exo_rpc::StoreStatus {
                store: "steam".into(),
                display_name: "Steam".into(),
                agent_present: true,
                client_present: Some(true),
                signed_in: true,
                ..Default::default()
            });
            s.wp4.steam_panel_open = true;
            s.wp4.steam_step = Some(exo_rpc::SteamSignInStep {
                state: "waiting".into(),
                challenge_url: Some("https://s.team/q/1/1234567890123456".into()),
                interval_seconds: Some(5),
                ..Default::default()
            });
        });
        rt.frame(2.0 / 60.0);
        assert!(rt.presented("steam-library-panel").is_some());
        rt.update(|s, _| {
            s.wp4_steam_switch_mode(crate::settings_state::SteamSignInMode::Password);
        });
        rt.frame(3.0 / 60.0);
        assert!(rt.presented("steam-pass-input").is_some());
        assert!(rt.state.wp4.steam_pass.is_masked());

        rt.update(|s, _| {
            let events = s.events.clone();
            assert!(events.dispatch(
                s,
                exo_rpc::HostEvent::BackupStopped(exo_rpc::BackupStoppedEvent {
                    sentence: "Backups paused because disk is full.".into(),
                    since: "2026-11-23".into(),
                })
            ));
            assert!(events.dispatch(
                s,
                exo_rpc::HostEvent::GiftsChanged(exo_rpc::StoreGiftsReply {
                    ok: true,
                    steam_signed_in: true,
                    ..Default::default()
                })
            ));
            assert!(events.dispatch(
                s,
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "state".into(),
                    data: serde_json::json!({ "recorder": { "auto": true } }),
                })
            ));
        });
        assert_eq!(
            rt.state.wp4.backup_note.as_deref(),
            Some("Backups paused because disk is full.")
        );
        assert_eq!(rt.state.wp4.gifts_steam_signed_in, Some(true));
        assert!(rt.state.wp4.shaders_auto);

        rt.update(|s, _| {
            s.status = crate::state::HostStatus::Connected;
            s.wp4.account_overview = Some(exo_rpc::ExoAccountOverview {
                signed_in: false,
                ..Default::default()
            });
        });
        rt.frame(4.0 / 60.0);
        assert!(rt.presented("exo-account-sheet").is_some());

        rt.update(|s, _| {
            s.wp4_continue_without_account();
            s.settings.onboarding_complete = Some(true);
            s.pc.clients = Some(exo_rpc::ClientsStatus {
                ok: true,
                needs_fix: true,
                problem: None,
                epic: exo_rpc::ClientsEpic {
                    layout: "old".into(),
                    ..Default::default()
                },
                steam: exo_rpc::ClientsSteam {
                    channel: "stable".into(),
                },
            });
        });
        rt.frame(5.0 / 60.0);
        assert!(rt.presented("clients-start-gate").is_some());
    }

    #[test]
    fn setup_pc_defaults_count_is_nonzero_when_tuning_items_exist() {
        let mut s = AppState::default();
        s.setup.picks = None;
        s.pc.tuning = Some(exo_rpc::SystemTuningState {
            items: vec![
                exo_rpc::TuningItem {
                    key: "game_mode".into(),
                    label: "Game Mode".into(),
                    detail: "Windows Game Mode".into(),
                    on: true,
                    ..Default::default()
                },
                exo_rpc::TuningItem {
                    key: "hags".into(),
                    label: "HAGS".into(),
                    detail: "GPU scheduling".into(),
                    on: false,
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        let picks = s.effective_setup_picks();
        assert_eq!(picks, vec!["game_mode".to_string()]);
    }

    #[test]
    fn settings_landing_entry_points_dropdown_cursors_and_slider_pointer() {
        let mut s = AppState::default();
        s.room = Room::Library;
        s.toggle_settings();
        assert!(s.settings_open);
        assert_eq!(s.room, Room::Library);
        assert_eq!(s.pc.settings_section, SettingsSection::Library);

        s.toggle_settings();
        assert!(!s.settings_open);
        s.room = Room::Music;
        s.toggle_settings();
        assert_eq!(s.pc.settings_section, SettingsSection::General);
        s.toggle_settings();

        s.open_capture_settings();
        assert!(s.settings_open);
        assert_eq!(s.pc.settings_section, SettingsSection::Capture);
        s.close_settings();
        assert_eq!(s.pc.settings_section, SettingsSection::InGame);

        s.room = Room::Store;
        s.open_store_settings_from_empty();
        assert!(s.settings_open);
        assert_eq!(s.room, Room::Store);
        assert_eq!(s.pc.settings_section, SettingsSection::Library);
        s.close_settings();

        let mut tx = rune::Tx::default();
        s.execute_palette_target(
            crate::state::PaletteTarget::SettingsSection(SettingsSection::Downloads),
            &mut tx,
        );
        assert!(s.settings_open);
        assert_eq!(s.pc.settings_section, SettingsSection::Downloads);
        assert_eq!(s.room, Room::Store);
        s.close_settings();

        s.setup_finish(Room::Settings);
        assert!(s.settings_open);
        assert_eq!(s.room, Room::Store);

        let mut rt = settled(app_settings(SettingsSection::General), (1920.0, 1080.0));
        let (tx_, ty) = rt
            .find("set-text-size-select")
            .expect("set-text-size-select");
        rt.pointer_move(tx_, ty);
        rt.frame(1.0);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);
        rt.pointer_down(tx_, ty);
        rt.pointer_up(tx_, ty);
        rt.frame(1.1);
        rt.settle_all();
        rt.frame(1.2);
        assert_eq!(
            rt.state.open_dropdown,
            Some(crate::state::OpenDropdown::TextSize)
        );

        let (ox, oy) = rt.find("dd-text-size-opt-normal").expect("dropdown option");
        rt.pointer_move(ox, oy);
        rt.frame(1.3);
        assert_eq!(rt.cursor(), rune::Cursor::Default);

        rt.update(|s, _| {
            s.close_dropdown();
            s.pc.settings_section = SettingsSection::InGame;
            s.settings.fps_counter = true;
        });
        rt.frame(1.4);
        let (sx, sy) = rt
            .find("set-ach-volume-slider")
            .expect("achievement volume slider");
        rt.pointer_move(sx, sy);
        rt.frame(1.5);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);
        assert!(rt.presented("set-fps-position").is_some());

        let (bx, by) = rt.find("nav-library").expect("nav-library");
        rt.pointer_move(bx, by);
        rt.frame(1.6);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);
    }
}
