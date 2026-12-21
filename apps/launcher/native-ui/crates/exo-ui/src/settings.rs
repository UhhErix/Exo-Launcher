use crate::settings_privacy::{backup_section, privacy_section};
use crate::settings_shell::{
    Group, Page, SetRow, Sheet, group, sheet_with_escape, slider_control,
    toggle_row as shell_toggle_row, untitled,
};
use crate::settings_state::SettingsSection;
use crate::settings_state::{
    BackupOp, DOWNLOAD_HOURS, SUPPORT_URL, SettingsIndexEntry, download_hours_label,
    search_settings,
};
use crate::settings_stores::stores_section;
use crate::state::{AppState, InputMode, OpenDropdown};
use exo_kit::{
    Btn, ConfirmDialog, FG, Ground, SETTINGS_SEARCH_H, SETTINGS_SLIDER_W, STATUS_DOT,
    STATUS_DOT_GAP, SelectMenuSpec, SelectOption, SelectTrigger, Tone, fg_secondary, fg_tertiary,
    icon_chevron_right, progress_bar_fill, scaled, select_menu_layers, select_trigger,
    slider_drag_fraction, slider_range, slider_track, type_detail,
};
use rune::{Align, El, Key, KeyEvent, Phase, Tx, col, el, row, text};
use std::rc::Rc;

pub(crate) use crate::settings_shell::{set_btn, set_row};

const REVEAL_AT: f32 = 16.0;
const LICENCES_URL: &str = "https://getexo.app/source";

pub(crate) fn nav_label(sec: SettingsSection) -> &'static str {
    match sec.tab() {
        SettingsSection::Library => "Library and downloads",
        SettingsSection::InGame => "In game and capture",
        SettingsSection::About => "About and privacy",
        _ => "General",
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
    s: &AppState,
    key: &'static str,
    title: &'static str,
    subtitle: Option<&'static str>,
    field: &'static str,
    value: bool,
    highlight: bool,
) -> El {
    if let Some(answer) = s.answers.get(field) {
        return set_row(
            title,
            subtitle,
            None,
            highlight,
            Btn::plain(key, title)
                .answer(Some(answer))
                .on_press(move |s: &mut AppState| s.set_bool_setting(field, !value)),
        );
    }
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

fn exo_rows(s: &AppState) -> Vec<El> {
    let set = &s.settings;
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let size_label = text_size_label(set.text_size.as_deref().unwrap_or("normal"));
    let mut rows = vec![
        set_row(
            "Text size",
            None,
            None,
            is_highlighted(s, "general-text-size"),
            if let Some(answer) = s.answers.get("set-text-size-select") {
                Btn::plain("set-text-size-select", size_label)
                    .answer(Some(answer))
                    .on_press(|s: &mut AppState| s.toggle_dropdown(OpenDropdown::TextSize))
            } else {
                select_trigger(
                    SelectTrigger::new(
                        "set-text-size-select",
                        format!("{size_label}, text size"),
                        size_label,
                    )
                    .open(s.open_dropdown == Some(OpenDropdown::TextSize))
                    .gamepad_focus(gamepad_focus),
                    |s: &mut AppState, _| s.toggle_dropdown(OpenDropdown::TextSize),
                )
            },
        ),
        toggle_row(
            s,
            "set-start-win",
            "Open Exo when Windows starts",
            Some("Starts in the tray"),
            "startWithWindows",
            set.start_with_windows,
            is_highlighted(s, "general-startup"),
        ),
        toggle_row(
            s,
            "set-close-tray",
            "Keep Exo in the tray",
            Some("When you close its window"),
            "closeToTray",
            set.close_to_tray != Some(false),
            is_highlighted(s, "general-close-tray"),
        ),
    ];
    if s.reconnecting {
        rows.push(set_row(
            "Exo host",
            Some("Reconnecting…"),
            None,
            false,
            exo_kit::spinner("host-reconnecting", 16.0, FG),
        ));
    }
    rows.extend(music_rows(s));
    rows
}

fn general_groups(s: &AppState) -> Vec<Group> {
    let mut rows = exo_rows(s);
    if crate::today::can_allow_discord(s) {
        rows.push(
            SetRow::new("Discord notifications")
                .detail(Some("Show Discord messages in Exo’s top bar"))
                .control(
                    Btn::quiet("set-discord-allow", "Allow in Discord")
                        .on_press_tx(AppState::today_allow_discord),
                )
                .build(),
        );
    }
    vec![untitled(rows), backup_section(s)]
}

fn library_groups(s: &AppState) -> Vec<Group> {
    let set = &s.settings;
    let groups = vec![
        stores_section(s),
        crate::settings_layouts::section(s),
        group(
            "Library",
            vec![toggle_row(
                s,
                "set-lib-tools",
                "Show tools and soundtracks",
                Some("Lists SDKs, servers and soundtracks beside your games"),
                "showLibraryTools",
                set.show_library_tools,
                is_highlighted(s, "library-tools"),
            )],
        ),
    ];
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
            Btn::quiet("set-install-root-reset", "Reset")
                .answer(s.answers.get("set-install-root-reset"))
                .aria_label("Reset install folder")
                .disabled(picking)
                .on_press(|s: &mut AppState| s.wp4_reset_install_folder()),
        );
    }
    folder_btns.push(
        Btn::quiet(
            "set-install-root-change",
            if picking { "Choosing…" } else { "Change" },
        )
        .answer(s.answers.get("set-install-root-change"))
        .aria_label(if picking {
            "Choosing install folder"
        } else {
            "Change install folder"
        })
        .disabled(picking)
        .on_press(|s: &mut AppState| s.wp4_pick_install_folder()),
    );

    let hours_label = download_hours_label(set.download_hours_start, set.download_hours_end);
    let hours_trigger = select_trigger(
        SelectTrigger::new(
            "set-download-hours-select",
            format!("{hours_label}, download hours"),
            hours_label,
        )
        .open(s.wp4.download_hours_open)
        .gamepad_focus(s.input_mode == InputMode::Gamepad),
        |s: &mut AppState, _| s.wp4.download_hours_open = !s.wp4.download_hours_open,
    );
    let hours_trigger = if let Some(answer) = s.answers.get("set-download-hours-select") {
        Btn::plain("set-download-hours-select", hours_label)
            .answer(Some(answer))
            .on_press(|s: &mut AppState| s.wp4.download_hours_open = true)
    } else {
        hours_trigger
    };

    let installs = vec![
        set_row(
            "Install folder",
            Some(root.unwrap_or("Exo’s Games folder")),
            s.wp4.folder_error.as_deref(),
            is_highlighted(s, "downloads-folder"),
            crate::settings_shell::controls(folder_btns),
        ),
        set_row(
            "Download hours",
            Some("Downloads run inside these hours"),
            None,
            is_highlighted(s, "downloads-hours"),
            hours_trigger,
        ),
        toggle_row(
            s,
            "set-dl-pause-playing",
            "Pause downloads while playing",
            None,
            "pauseDownloadsWhilePlaying",
            set.pause_downloads_while_playing,
            is_highlighted(s, "downloads-pause-playing"),
        ),
        toggle_row(
            s,
            "set-dl-keep-awake",
            "Keep this PC awake while downloading",
            None,
            "keepAwakeDownloads",
            set.keep_awake_downloads,
            is_highlighted(s, "downloads-keep-awake"),
        ),
    ];

    let updates = vec![toggle_row(
        s,
        "set-auto-upd",
        "Update games automatically",
        None,
        "autoUpdateGames",
        set.auto_update_games,
        is_highlighted(s, "downloads-auto-update"),
    )];

    vec![group("Installs", installs), group("Updates", updates)]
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
                if d.cancelled() {
                    s.cancel_achievement_volume_drag();
                } else {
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

    let ach_rows = vec![
        toggle_row(
            s,
            "set-ach-banners",
            "Show achievement pop-ups",
            Some(
                "Shown over your game. A game in exclusive full screen hides them, so they wait in Exo until you leave it.",
            ),
            "achievementBanners",
            set.achievement_banners,
            is_highlighted(s, "ingame-achievements"),
        ),
        toggle_row(
            s,
            "set-ach-clips",
            "Show pop-ups in my clips",
            Some(
                "Off keeps pop-ups and the overlay monitor out of recordings, streams and screenshots.",
            ),
            "achievementInClips",
            set.achievement_in_clips,
            is_highlighted(s, "ingame-clips"),
        ),
        set_row(
            "Pop-up sound",
            None,
            s.wp4.achievement_volume_error.as_deref(),
            is_highlighted(s, "ingame-sound"),
            if let Some(answer) = s.answers.get("set-ach-volume-slider") {
                use exo_kit::AnswerControl;
                slider_control(slider, answer.words().to_string()).answer_feedback(answer)
            } else {
                slider_control(slider, vol_label)
            },
        ),
        set_row(
            "Test pop-up",
            None,
            s.wp4.achievement_preview_error.as_deref(),
            is_highlighted(s, "ingame-test"),
            Btn::quiet("set-ach-preview", "Show")
                .aria_label("Show test pop-up")
                .on_press(|s: &mut AppState| s.wp4_preview_achievement()),
        ),
    ];

    vec![
        group("Achievements", ach_rows),
        crate::settings_monitor::settings(s),
    ]
}

fn selected_service(s: &AppState) -> &str {
    s.wp4
        .web_prefs
        .as_ref()
        .or(s.pc.web_preferences.as_ref())
        .and_then(|p| p.music_service.as_deref())
        .unwrap_or_else(|| s.media.music_service.id())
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
    let service = selected_service(s);
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let mut rows = vec![set_row(
        "Music service",
        None,
        s.wp4.web_prefs_error.as_deref(),
        is_highlighted(s, "music-service"),
        if let Some(a) = s.answers.get("set-music-service-select") {
            Btn::plain("set-music-service-select", current)
                .answer(Some(a))
                .on_press(|s: &mut AppState| s.toggle_dropdown(OpenDropdown::MusicService))
        } else {
            select_trigger(
                SelectTrigger::new(
                    "set-music-service-select",
                    format!("{current}, music service"),
                    current,
                )
                .open(s.open_dropdown == Some(OpenDropdown::MusicService))
                .disabled(s.wp4.web_prefs_saving)
                .gamepad_focus(gamepad_focus),
                |s: &mut AppState, _| s.toggle_dropdown(OpenDropdown::MusicService),
            )
        },
    )];
    if service == "apple" {
        let allowed = web_prefs.is_none_or(|p| p.apple_lyrics != "block");
        rows.push(
            SetRow::new("Use LRCLIB")
                .detail(Some(
                    "Share title, artist, album and length for missing lyrics.",
                ))
                .highlight(is_highlighted(s, "music-apple-lyrics"))
                .control(if let Some(a) = s.answers.get("set-apple-lyrics") {
                    Btn::plain("set-apple-lyrics", "Use LRCLIB")
                        .answer(Some(a))
                        .on_press(move |s: &mut AppState| s.set_apple_lyrics(!allowed))
                } else {
                    exo_kit::Switch::new("set-apple-lyrics", "Use LRCLIB", allowed)
                        .disabled(s.wp4.web_prefs_saving)
                        .on_press(move |s: &mut AppState| s.set_apple_lyrics(!allowed))
                })
                .build(),
        );
    }
    if service == "youtube" {
        let allowed = web_prefs.is_some_and(|p| p.notifications == "allow");
        let saving = s.wp4.web_prefs_saving;
        let next = if allowed { "block" } else { "allow" };
        rows.push(
            SetRow::new("YouTube Music notifications")
                .detail(Some(if saving {
                    "Saving…"
                } else if allowed {
                    "Allowed"
                } else {
                    "Blocked"
                }))
                .highlight(is_highlighted(s, "music-yt-notifications"))
                .control(if let Some(a) = s.answers.get("set-yt-notifications") {
                    Btn::plain("set-yt-notifications", "Notifications")
                        .answer(Some(a))
                        .on_press(move |s: &mut AppState| s.wp4_set_web_notifications(next))
                } else {
                    exo_kit::Switch::new(
                        "set-yt-notifications",
                        "YouTube Music notifications",
                        allowed,
                    )
                    .disabled(saving)
                    .on_press(move |s: &mut AppState| s.wp4_set_web_notifications(next))
                })
                .build(),
        );
    }
    rows
}

pub(crate) fn about_details_text(s: &AppState) -> String {
    let raw_ver = app_version(s);
    let mut lines = Vec::new();
    match raw_ver {
        Some(v) => lines.push(format!(
            "Exo Launcher {}",
            crate::whats_new::version_label(v)
        )),
        None => lines.push("Exo Launcher".to_string()),
    }
    lines.join("\n")
}

fn app_version(s: &AppState) -> Option<&str> {
    s.settings
        .app_version
        .as_deref()
        .or_else(|| {
            s.pc.update_check
                .as_ref()
                .and_then(|u| u.current.as_deref())
        })
        .filter(|v| !v.is_empty())
}

fn update_status(s: &AppState) -> Option<&'static str> {
    if s.pc.checking_update {
        return Some("Checking for updates");
    }
    match s.whats_new.phase() {
        crate::whats_new::UpdatePhase::Waiting => return Some("Ready to restart"),
        crate::whats_new::UpdatePhase::Available => return Some("Update available"),
        crate::whats_new::UpdatePhase::Failed => return Some("Update failed"),
        _ => {}
    }
    let check = s.pc.update_check.as_ref()?;
    if check.update_available {
        Some("Update available")
    } else if check.already_latest {
        Some("Up to date")
    } else {
        None
    }
}

fn version_footer(s: &AppState) -> Option<El> {
    let version = app_version(s)?;
    let label = format!("Exo Launcher {}", crate::whats_new::version_label(version));
    let available = s.update_offered();
    let status = update_status(s);
    let dot = if s.pc.checking_update {
        Some(exo_kit::status_dot_color(fg_tertiary(), STATUS_DOT, None))
    } else if available {
        Some(exo_kit::status_dot(Tone::Warn, STATUS_DOT, None))
    } else if status.is_some() {
        Some(exo_kit::status_dot(Tone::Good, STATUS_DOT, None))
    } else {
        None
    };
    let mut foot = col()
        .key("settings-version")
        .w_full()
        .px(scaled(exo_kit::SPACE_12))
        .py(exo_kit::SPACE_8)
        .gap(exo_kit::SPACE_4)
        .child(
            row()
                .w_full()
                .gap(STATUS_DOT_GAP)
                .center_y()
                .children(dot)
                .child(
                    text(label.clone())
                        .font(type_detail())
                        .color(fg_secondary())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    if let Some(status) = status {
        foot = foot.child(
            text(status)
                .font(type_detail())
                .color(if available { FG } else { fg_tertiary() })
                .w_full()
                .truncate(),
        );
    }
    if available {
        foot = foot.child(
            row().w_full().pt(exo_kit::SPACE_8).child(
                Btn::quiet("settings-version-update", s.update_action())
                    .aria_label(format!("{} {label} update", s.update_action()))
                    .busy(s.pc.installing_update)
                    .compact()
                    .on_press(|s: &mut AppState| s.install_app_update()),
            ),
        );
    }
    Some(
        foot.role("status")
            .label(format!("{label}, {}", status.unwrap_or("version"))),
    )
}

fn about_row(s: &AppState, id: &str, label: &str, detail: Option<&str>, control: El) -> El {
    SetRow::new(label)
        .detail(detail)
        .highlight(is_highlighted(s, id))
        .control(control)
        .build()
}

fn about_groups(s: &AppState) -> Vec<Group> {
    let upd_avail = s.update_offered();
    let upd_title = match app_version(s) {
        Some(v) => format!("Exo Launcher {}", crate::whats_new::version_label(v)),
        None => "Exo Launcher".to_string(),
    };
    let upd_note = s
        .wp4
        .update_note
        .as_ref()
        .filter(|n| !n.error)
        .map(|n| n.text.clone())
        .or_else(|| s.whats_new.waiting_text())
        .or_else(|| update_status(s).map(str::to_string));
    let problem = s
        .whats_new
        .error_text()
        .or_else(|| s.whats_new.problem.clone());
    let upd_err = s
        .wp4
        .update_note
        .as_ref()
        .filter(|n| n.error)
        .map(|n| n.text.as_str());

    let mut rows = vec![
        SetRow::new(&upd_title)
            .key("about-updates")
            .detail(upd_note.as_deref())
            .error(upd_err.or(problem.as_deref()))
            .highlight(is_highlighted(s, "about-updates"))
            .below(s.pc.update_progress.as_ref().map(|prog| {
                let pct = (prog.percent.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
                col()
                    .key("about-update-progress")
                    .w_full()
                    .pt(exo_kit::SPACE_8)
                    .gap(exo_kit::SPACE_8)
                    .child(
                        text(prog.status.clone())
                            .font(type_detail())
                            .color(fg_secondary()),
                    )
                    .child(progress_bar_fill(pct))
            }))
            .control(if upd_avail {
                Btn::primary("set-install-upd", s.update_action())
                    .busy(s.pc.installing_update || s.whats_new.busy())
                    .on_press(|s: &mut AppState| s.install_app_update())
            } else {
                Btn::quiet(
                    "set-check-upd",
                    if s.pc.checking_update {
                        "Checking…"
                    } else {
                        "Check for updates"
                    },
                )
                .answer(s.answers.get("set-check-upd"))
                .busy(s.pc.checking_update)
                .on_press(|s: &mut AppState| s.check_app_update())
            })
            .build(),
    ];

    rows.push(about_row(
        s,
        "about-tour",
        "Guided tour",
        Some("A short tour of shortcuts, captures, and controls"),
        Btn::quiet("set-about-tour", "Take the tour").on_press(|s: &mut AppState| s.start_tour()),
    ));
    rows.push(about_row(
        s,
        "about-report",
        "Report a problem",
        Some("Send a bug report or feedback to the Exo team"),
        Btn::quiet("set-about-report", "Report")
            .aria_label("Report a problem")
            .on_press(|s: &mut AppState| s.wp4_open_report()),
    ));

    let details_copied = s
        .wp4
        .about_details_copied_until
        .is_some_and(|until| s.wp4_now_secs() < until);
    let details_payload = about_details_text(s);
    rows.push(about_row(
        s,
        "about-details",
        "Version details",
        Some("Exo, Windows and graphics versions for a report"),
        Btn::quiet(
            "set-about-copy-details",
            if details_copied {
                "Copied details"
            } else {
                "Copy details"
            },
        )
        .on_press_tx(move |s: &mut AppState, tx| {
            tx.copy(details_payload.clone());
            s.wp4.about_details_copied_until = Some(s.wp4_now_secs() + 2.0);
        }),
    ));

    let caches_busy = s.wp4.caches_busy;
    rows.push(
        SetRow::new("Clear caches")
            .detail(s.wp4.caches_done.then_some("Caches cleared."))
            .error(s.wp4.caches_error.clone())
            .highlight(is_highlighted(s, "about-caches"))
            .control(
                Btn::quiet(
                    "set-clear-caches",
                    if caches_busy { "Clearing…" } else { "Clear" },
                )
                .aria_label(if caches_busy {
                    "Clearing caches"
                } else {
                    "Clear caches"
                })
                .disabled(caches_busy)
                .on_press(|s: &mut AppState| s.wp4_clear_caches()),
            )
            .build(),
    );

    rows.push(about_row(
        s,
        "about-licences",
        "Licenses and source",
        Some("The open-source parts Exo ships and where their code is"),
        Btn::quiet("set-about-licences", "View")
            .aria_label("View licenses and source")
            .on_press(|s: &mut AppState| s.wp4_open_url(LICENCES_URL)),
    ));
    rows.push(about_row(
        s,
        "about-freetogame",
        "Game descriptions",
        Some("Text for some free-to-play games comes from FreeToGame.com"),
        Btn::quiet("set-about-freetogame", "Open")
            .aria_label("Open FreeToGame.com")
            .on_press(|s: &mut AppState| s.wp4_open_url("https://www.freetogame.com/")),
    ));
    rows.push(about_row(
        s,
        "about-support",
        "Support Exo",
        None,
        Btn::quiet("set-about-support", "Open")
            .aria_label("Open Support Exo")
            .on_press(|s: &mut AppState| s.wp4_open_url(SUPPORT_URL)),
    ));

    vec![untitled(rows), privacy_section(s)]
}

fn tab_groups(s: &AppState, at: SettingsSection) -> (Vec<Group>, Option<String>) {
    let (mut groups, tail) = match at.tab() {
        SettingsSection::Library => (library_groups(s), downloads_groups(s)),
        SettingsSection::InGame => (in_game_groups(s), crate::captures::settings_body(s)),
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
            if let Some(control) = s.wp4.reveal_focus.take().and_then(|id| row_control(s, id)) {
                tx.focus_when_shown(control, tx.by_keys() || tx.focus_visible());
            }
        })
}

pub(crate) fn row_shown(s: &AppState, id: &str) -> bool {
    match id {
        "library-steam-offline" => crate::settings_stores::offline_row_shown(s),
        "library-get-store" => !crate::settings_stores::stores_to_get(s).is_empty(),
        "about-privacy-logs" => s.settings.send_crash_reports,

        "music-apple-lyrics" => selected_service(s) == "apple",
        "music-yt-notifications" => selected_service(s) == "youtube",
        "capture-missing" => !crate::captures::capture_present(s),
        "capture-replay-length" => {
            crate::captures::capture_present(s) && crate::captures::replay_length_shown(s)
        }
        _ if id.starts_with("capture-") => crate::captures::capture_present(s),
        _ => true,
    }
}

fn row_control(s: &AppState, id: &str) -> Option<String> {
    let key = match id {
        "general-text-size" => "set-text-size-select",
        "general-startup" => "set-start-win",
        "general-close-tray" => "set-close-tray",
        "general-last-backup" => "set-backup-now",
        "general-backup-file" => "set-backup-export",
        "library-stores" => "set-stores-check",
        "library-steam-offline" => "set-steam-offline",
        "library-get-store" => "set-get-store-trigger",
        "library-free-games" => "set-free-games",
        "library-tools" => "set-lib-tools",
        "downloads-folder" => "set-install-root-change",
        "downloads-hours" => "set-download-hours-select",
        "downloads-pause-playing" => "set-dl-pause-playing",
        "downloads-keep-awake" => "set-dl-keep-awake",
        "downloads-auto-update" => "set-auto-upd",
        "ingame-monitor" => "set-fps",
        "ingame-achievements" => "set-ach-banners",
        "ingame-sound" => "set-ach-volume-slider",
        "ingame-test" => "set-ach-preview",
        "capture-replay-mode" => {
            let mode = s
                .media
                .capture_status
                .as_ref()
                .and_then(|st| st.settings.as_ref())
                .map_or("games", |c| c.replay_mode.as_str());
            return Some(format!("cap-set-opt-mode-{mode}"));
        }
        "capture-replay-length" => "cap-set-ch-length",
        "capture-voice-chat" => "cap-set-call",
        "capture-microphone" => "cap-set-ch-microphone",
        "capture-hk-save-replay" => "cap-hk-saveReplayKeys",
        "capture-hk-record" => "cap-hk-recordKeys",
        "capture-hk-snip" => "cap-hk-snipKeys",
        "capture-print-screen" => "cap-set-prtsc",
        "capture-folder" => "cap-set-folder-change",
        "capture-max-storage" => "cap-set-ch-gb",
        "capture-auto-delete" => "cap-set-ch-days",
        "music-service" => "set-music-service-select",
        "music-apple-lyrics" => "set-apple-lyrics",
        "music-yt-notifications" => "set-yt-notifications",
        "about-updates" => {
            if s.pc
                .update_check
                .as_ref()
                .is_some_and(|u| u.update_available)
            {
                "set-install-upd"
            } else {
                "set-check-upd"
            }
        }
        "about-tour" => "set-about-tour",
        "about-details" => "set-about-copy-details",
        "about-support" => "set-about-support",
        "about-privacy-policy" => "set-about-privacy",
        "about-licences" => "set-about-licences",
        "about-freetogame" => "set-about-freetogame",
        "about-caches" => "set-clear-caches",
        "about-report" => "set-about-report",
        "about-privacy-usage" => "set-privacy-usage",
        "about-privacy-crash" => "set-privacy-crash",
        "about-privacy-logs" => "set-privacy-logs",
        "about-privacy-sent" => "set-privacy-view",
        "about-privacy-delete" => "set-privacy-delete",
        _ => return None,
    };

    Some(key.to_string())
}

fn shown_hits(s: &AppState, query: &str) -> Vec<&'static SettingsIndexEntry> {
    search_settings(query)
        .into_iter()
        .filter(|entry| row_shown(s, entry.id))
        .collect()
}

fn hit_key(entry: &SettingsIndexEntry) -> String {
    format!("set-hit-{}", entry.id)
}

fn settings_search_field(s: &AppState) -> El {
    col().w_full().child(
        exo_kit::search_field("settings-search", &s.pc.settings_query, "Search settings")
            .ground(exo_kit::Ground::Glass)
            .clear_key("settings-search-clear")
            .clear_label("Clear settings search")
            .height(SETTINGS_SEARCH_H)
            .hint_while_focused()
            .on_edit_with_key(
                |s: &mut AppState| &mut s.pc.settings_query,
                |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                    if ev.key != Key::Down {
                        return false;
                    }
                    let first = shown_hits(s, s.pc.settings_query.text.trim());
                    let Some(first) = first.first() else {
                        return false;
                    };
                    tx.focus(format!("{}-surface", hit_key(first)), true);
                    true
                },
            ),
    )
}

fn result_row(
    key: String,
    label: &'static str,
    place: String,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    SetRow::new(label)
        .key(key)
        .option(format!("{label}, {place}"))
        .detail(Some(place))
        .control(
            row()
                .size(16.0, 16.0)
                .center()
                .child(icon_chevron_right(16.0, fg_secondary())),
        )
        .on_press(on_press)
}

fn search_results(s: &AppState, query: &str) -> El {
    let hits = shown_hits(s, query);
    if hits.is_empty() {
        return col()
            .key("settings-search-empty")
            .w_full()
            .py(exo_kit::SPACE_16)
            .gap(exo_kit::SPACE_4)
            .child(
                text(format!("No settings match “{query}”"))
                    .font(exo_kit::type_row_title())
                    .color(exo_kit::FG)
                    .w_full()
                    .wrap(),
            )
            .child(
                text("Try another word or choose a section.")
                    .font(type_detail())
                    .color(fg_tertiary())
                    .w_full()
                    .wrap(),
            );
    }
    let count = hits.len();
    let rows: Vec<_> = hits
        .into_iter()
        .map(|entry| {
            result_row(
                format!("set-hit-{}", entry.id),
                entry.label,
                entry.page_label.to_string(),
                move |s: &mut AppState| s.wp4_jump_to_setting(entry),
            )
        })
        .collect();
    let title = if count == 1 {
        "1 result".to_string()
    } else {
        format!("{count} results")
    };
    col()
        .key("settings-search-hits")
        .role("listbox")
        .label("Search results")
        .focus_group()
        .w_full()
        .child(group(&title, rows).into_el())
}

fn nav_icon(section: SettingsSection) -> exo_kit::SettingsIcon {
    use exo_kit::SettingsIcon;
    match section.tab() {
        SettingsSection::Library => SettingsIcon::Library,
        SettingsSection::InGame => SettingsIcon::Gamepad,
        SettingsSection::About => SettingsIcon::About,
        _ => SettingsIcon::General,
    }
}

pub fn view(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(Ground::Raised);
    let _rows = exo_kit::TallRowScope::enter();
    let at = s.pc.settings_section;
    let tab = at.tab();
    let q = s.pc.settings_query.text.trim().to_string();
    let width = crate::settings_shell::sheet_size(s).0;
    let compact = exo_kit::settings_sheet_is_compact(width);
    let bar = exo_kit::SettingsNav::new("settings", width);
    let nav = rune::memo(
        "settings-navigation",
        (
            tab.key(),
            q.is_empty(),
            compact,
            exo_kit::text_scale().to_bits(),
            exo_kit::motion_reduced(),
        ),
        || {
            bar.list(SettingsSection::TABS.into_iter().map(|sec| {
                let active = tab == sec && q.is_empty();
                let item = bar.item(
                    sec.key(),
                    nav_label(sec),
                    nav_icon(sec),
                    active,
                    move |s: &mut AppState| {
                        s.pc.settings_section = sec;
                        s.wp4.reveal = None;
                        s.pc.settings_query.text.clear();
                        s.pc.settings_query.sync_invariants();
                    },
                );
                if active && !compact {
                    item.autofocus()
                } else {
                    item
                }
            }))
        },
    );
    let foot = exo_kit::settings_footer(version_footer(s));
    let (pane, title, body) = if q.is_empty() {
        let (groups, anchor) = tab_groups(s, at);
        let body = col()
            .w_full()
            .children(s.wp4.reveal.clone().or(anchor).map(reveal_marker))
            .child(crate::settings_shell::stack(groups));
        (format!("{tab:?}"), nav_label(tab).to_string(), body)
    } else {
        (
            "Search".to_string(),
            "Search".to_string(),
            search_results(s, &q),
        )
    };

    sheet_with_escape(
        s,
        Sheet {
            prefix: "settings",
            key: "settings-modal",
            title: "Settings",
            search: settings_search_field(s),
            nav,
            foot,
            page: Page {
                pane,
                title,
                action: None,
                body,
            },
            close_key: "settings-back",
            close_label: "Close settings",
        },
        |s: &mut AppState| s.close_settings(),
        |s: &mut AppState| s.dismiss_settings_escape(),
    )
}

fn confirm(
    key: &str,
    title: impl Into<String>,
    action: &str,
    body: &str,
    destructive: bool,
    on_cancel: impl Fn(&mut AppState) + 'static,
    on_confirm: impl Fn(&mut AppState) + 'static,
) -> ConfirmDialog<AppState> {
    ConfirmDialog::new(
        key,
        title,
        action,
        move |s: &mut AppState, _: &mut Tx| on_cancel(s),
        move |s: &mut AppState, _: &mut Tx| on_confirm(s),
    )
    .body(body)
    .destructive(destructive)
}

fn confirm_dialog(s: &AppState) -> Option<El> {
    match s.pc.settings_section.tab() {
        SettingsSection::General if s.wp4.backup_confirm_import => Some(
            confirm(
                "set-import",
                "Replace data and restart?",
                "Replace and restart",
                "Exo replaces its settings, folders, covers and playtime with the backup you choose, then restarts.",
                true,
                |s| s.wp4.backup_confirm_import = false,
                |s| s.wp4_run_backup(BackupOp::Import),
            )
            .build(),
        ),
        SettingsSection::About if s.wp4.privacy_confirming => Some(
            confirm(
                "set-privacy",
                "Delete my data?",
                "Delete my data",
                "Exo asks its server to delete the anonymous app data sent from this PC.",
                true,
                |s| s.wp4.privacy_confirming = false,
                |s| s.wp4_delete_telemetry_data(),
            )
            .build(),
        ),
        SettingsSection::Library => {
            if s.wp4.epic_removing_key.is_some() {
                return None;
            }
            let key = s.wp4.epic_confirm_remove.clone()?;
            let name = s
                .wp4
                .store_accounts
                .as_ref()?
                .epic
                .added
                .iter()
                .find(|a| a.key == key)
                .map(|a| a.name.clone())?;
            Some(
                confirm(
                    "epic-rem",
                    format!("Remove {name}?"),
                    "Remove account",
                    "Exo signs this Epic account out and forgets it on this PC.",
                    true,
                    |s| s.wp4.epic_confirm_remove = None,
                    move |s| s.wp4_epic_remove_added(key.clone()),
                )
                .build(),
            )
        }
        _ => None,
    }
}

fn download_hours_menu(s: &AppState) -> Vec<El> {
    if !s.wp4.download_hours_open || s.pc.settings_section.tab() != SettingsSection::Library {
        return Vec::new();
    }
    let set = &s.settings;
    let selected = DOWNLOAD_HOURS
        .iter()
        .find(|p| p.start == set.download_hours_start && p.end == set.download_hours_end)
        .map_or("", |p| p.value);
    select_menu_layers(SelectMenuSpec {
        id: "set-dl-hours".into(),
        trigger_key: "set-download-hours-select".into(),
        selected: selected.into(),
        options: DOWNLOAD_HOURS
            .iter()
            .map(|p| SelectOption::new(p.value, p.label))
            .collect(),
        width: 220.0,
        align: Align::End,
        gamepad_focus: s.input_mode == InputMode::Gamepad,
        on_select: Rc::new(|s: &mut AppState, value: &str, _: &mut Tx| {
            if let Some(preset) = DOWNLOAD_HOURS.iter().find(|p| p.value == value) {
                s.wp4_set_download_hours(preset.start, preset.end);
            }
        }),
        on_dismiss: Rc::new(|s: &mut AppState, _: &mut Tx| s.wp4.download_hours_open = false),
    })
}

impl AppState {
    pub fn dismiss_settings_dialog(&mut self) -> bool {
        let wp4 = &mut self.wp4;
        let asking = [
            std::mem::take(&mut wp4.backup_confirm_import),
            std::mem::take(&mut wp4.privacy_confirming),
            wp4.epic_confirm_remove.take().is_some(),
        ];
        asking.contains(&true)
    }
}

pub fn layers(s: &AppState) -> Vec<El> {
    if !s.settings_open {
        return Vec::new();
    }
    let _ground = exo_kit::GroundScope::enter(Ground::Raised);
    let mut out = Vec::new();
    if s.pc.settings_query.text.trim().is_empty() {
        out.extend(download_hours_menu(s));
        out.extend(crate::settings_monitor::position_menu(s));
        out.extend(crate::settings_monitor::size_menu(s));
        out.extend(crate::captures::settings_menu_layers(s));
        out.extend(confirm_dialog(s));
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::settings_shell::tests::{app_settings, settled};
    use crate::settings_state::SettingsSection;
    use crate::shell;
    use crate::state::{AppState, Room};
    use rune::motion_gate::Run;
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
        s.switch_room(Room::Music);
        let mut rt = settled(s, (1920.0, 1080.0));

        tap(&mut rt, "nav-settings", 0.1);
        assert!(rt.state.settings_open);
        assert_eq!(rt.state.room, Room::Music);
        assert_eq!(rt.state.pc.settings_section, SettingsSection::General);
        assert!(rt.presented("settings-modal").is_some());
        assert!(rt.presented("room-music").is_some());
        assert!(rt.presented("room-settings").is_none());

        tap(&mut rt, "settings-back", 0.2);
        assert!(!rt.state.settings_open);
        assert!(rt.presented("settings-modal").is_none());

        tap(&mut rt, "nav-settings", 0.3);
        assert!(rt.state.settings_open);
        tap(&mut rt, "nav-settings", 0.4);
        assert!(!rt.state.settings_open, "the gear closes what it opened");

        tap(&mut rt, "nav-settings", 0.5);
        let scrim_y = rt.viewport().1 - 40.0;
        rt.pointer_move(30.0, scrim_y);
        rt.pointer_down(30.0, scrim_y);
        rt.pointer_up(30.0, scrim_y);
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
        let (view_w, view_h) = rt.viewport();
        let want = exo_kit::settings_sheet_size(view_w, view_h);
        assert!(
            (sheet[2] - want.0).abs() <= 0.5 && (sheet[3] - want.1).abs() <= 0.5,
            "{sheet:?} wants {want:?}"
        );
        assert!(
            sheet[2] >= exo_kit::SETTINGS_SHEET_W - 0.5,
            "a wide window never gets a narrower sheet than 1280: {sheet:?}"
        );
        assert!(rt.presented("settings-col-left").is_none());
        let a = rect(&rt, "set-label-Text size");
        let b = rect(&rt, "general-last-backup-label");
        let c = rect(&rt, "set-label-Music service");
        assert!(
            (a[0] - b[0]).abs() <= 0.5 && (a[0] - c[0]).abs() <= 0.5,
            "{a:?} {b:?} {c:?}"
        );
        assert!(a[1] < c[1] && c[1] < b[1], "Exo, then Music, then Backups");
        let side = rect(&rt, "settings-sidebar");
        let scroll = rect(&rt, "settings-scroll");
        assert!(
            scroll[0] >= side[0] + side[2] - 0.5,
            "column sits right of the sidebar"
        );
        assert!(rt.find("set-discord-layout-exo").is_none());
        assert!(rt.find("set-sub-Discord layout").is_none());

        let mut sheet_only = Runtime::new(
            app_settings(SettingsSection::General),
            |s: &AppState, _: &mut rune::Cx<AppState>| super::view(s),
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        sheet_only.frame(0.0);
        let sheet_glass = sheet_only
            .instances
            .iter()
            .filter(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR)
            .count();
        assert_eq!(
            sheet_glass, 0,
            "Settings sheet over black must emit 0 backdrop blur draws, got {sheet_glass}"
        );

        let small = settled(app_settings(SettingsSection::General), (1280.0, 720.0));
        let sheet = rect(&small, "settings-modal");
        assert!(
            sheet[1] >= exo_kit::TOP_BAR_H && sheet[1] + sheet[3] <= 720.0,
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
            let rt = settled(app_settings(sec), (1280.0, 460.0));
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
        rt.update(|s, _| s.pc.settings_query = rune::TextEdit::new("automatic updates"));
        rt.frame(1.0);
        let key = "set-hit-downloads-auto-update";
        assert!(rt.presented(key).is_some());
        tap(&mut rt, key, 1.1);
        assert_eq!(rt.state.pc.settings_section, SettingsSection::Library);
        assert!(rt.state.pc.settings_query.text.is_empty());
        assert!(rt.state.wp4.reveal.is_none());
        let scroll = rect(&rt, "settings-scroll");
        let label = rect(&rt, "set-label-Update games automatically");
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
        });
        assert_eq!(
            rt.state.wp4.backup_note.as_deref(),
            Some("Backups paused because disk is full.")
        );

        rt.update(|s, _| {
            s.status = crate::state::HostStatus::Connected;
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

        let mut tx = rune::Tx::default();
        s.execute_palette_target(
            crate::state::PaletteTarget::SettingsSection(SettingsSection::Downloads),
            &mut tx,
        );
        assert!(s.settings_open);
        assert_eq!(s.pc.settings_section, SettingsSection::Downloads);
        s.close_settings();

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
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);

        rt.update(|s, _| {
            s.close_dropdown();
            s.pc.settings_section = SettingsSection::InGame;
        });
        rt.frame(1.4);
        let (sx, sy) = rt
            .find("set-ach-volume-slider")
            .expect("achievement volume slider");
        rt.pointer_move(sx, sy);
        rt.frame(1.5);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);
        assert!(rt.presented("set-ach-banners").is_some());

        let (bx, by) = rt.find("nav-library").expect("nav-library");
        rt.pointer_move(bx, by);
        rt.frame(1.6);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);
    }

    #[test]
    fn every_settings_row_on_every_tab_is_indexed_and_searchable() {
        let make_state = |tab: SettingsSection| {
            let mut s = app_settings(tab);
            s.media.music_service = crate::media_state::MusicService::YouTube;
            s.wp4.stores = vec![
                exo_rpc::StoreStatus {
                    store: "steam".into(),
                    display_name: "Steam".into(),
                    client_present: Some(true),
                    ..Default::default()
                },
                exo_rpc::StoreStatus {
                    store: "epic".into(),
                    display_name: "Epic Games".into(),
                    client_present: Some(false),
                    ..Default::default()
                },
            ];
            s.wp4.store_accounts = Some(exo_rpc::StoreAccounts {
                steam: Some(exo_rpc::SteamAccountsInfo {
                    can_offline: true,
                    offline: false,
                    ..Default::default()
                }),
                ..Default::default()
            });
            s.media.capture_status = Some(exo_rpc::CaptureStatusReply {
                present: true,
                settings: Some(exo_rpc::CaptureSettingsDto {
                    replay_mode: "games".into(),
                    replay_seconds: 60,
                    ..Default::default()
                }),
                ..Default::default()
            });
            s
        };

        let expected_by_tab: &[(SettingsSection, &[&str])] = &[
            (
                SettingsSection::General,
                &[
                    "Text size",
                    "Open Exo when Windows starts",
                    "Music service",
                    "YouTube Music notifications",
                    "Last backup",
                    "Backup file",
                ],
            ),
            (
                SettingsSection::Library,
                &[
                    "Offline mode",
                    "Get another store",
                    "Show tools and soundtracks",
                    "Install folder",
                    "Download hours",
                    "Pause downloads while playing",
                    "Keep this PC awake while downloading",
                    "Update games automatically",
                ],
            ),
            (
                SettingsSection::InGame,
                &[
                    "Show achievement pop-ups",
                    "Pop-up sound",
                    "Test pop-up",
                    "Instant replay",
                    "Replay length",
                    "Microphone",
                    "Record voice chat",
                    "Save replay",
                    "Record",
                    "Screenshot",
                    "Print Screen snips",
                    "Save to",
                    "Max storage",
                    "Auto-delete after",
                ],
            ),
            (
                SettingsSection::About,
                &[
                    "Exo",
                    "Guided tour",
                    "Report a problem",
                    "Version details",
                    "Clear caches",
                    "Licenses and source",
                    "Game descriptions",
                    "Support Exo",
                    "What's sent",
                    "Delete my data",
                    "Privacy policy",
                ],
            ),
        ];

        for (tab, labels) in expected_by_tab {
            let rt = settled(make_state(*tab), (1920.0, 2000.0));
            for label in *labels {
                let hits = crate::settings_state::search_settings(label);
                let hit = hits
                    .iter()
                    .find(|e| e.label == *label && e.section.tab() == *tab)
                    .unwrap_or_else(|| {
                        panic!("row {label:?} on tab {tab:?} missing from search_settings")
                    });
                let reveal = hit.reveal_key();
                assert!(
                    rt.presented(&reveal).is_some(),
                    "scroll target {reveal:?} for {label:?} on tab {tab:?} is not rendered"
                );
            }
        }

        let replay_hits: Vec<&str> = crate::settings_state::search_settings("replay")
            .into_iter()
            .map(|e| e.label)
            .collect();
        assert!(replay_hits.contains(&"Instant replay"), "{replay_hits:?}");
        assert!(replay_hits.contains(&"Replay length"), "{replay_hits:?}");
        assert!(replay_hits.contains(&"Save replay"), "{replay_hits:?}");
    }

    #[test]
    fn settings_opens_with_focus_on_active_nav_item_not_close() {
        let mut rt = settled(app_settings(SettingsSection::General), (1920.0, 1080.0));
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        });
        rt.frame(0.2);
        assert!(rt.state.settings_open);
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(" ".into()),
            mods: rune::Mods::default(),
        });
        rt.frame(0.3);
        assert!(rt.state.settings_open);
    }

    #[test]
    fn closing_settings_clears_search_and_disabled_buttons_ignore_clicks() {
        let mut s = app_settings(SettingsSection::About);
        s.settings.app_version = Some("v0.1.0+16da8f0b".into());
        s.wp4.caches_busy = true;
        s.wp4.privacy_viewing = true;
        s.wp4.privacy_payloads = Some(vec![
            "{\"event\":\"session_summary\",\"token\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"}".into(),
        ]);
        let mut rt = settled(s, (1280.0, 800.0));

        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("Exo Launcher Beta 0.1.0"),
            "About should display the Beta 0.1.0 version label"
        );
        assert!(
            !a11y.contains("16da8f0b"),
            "Build metadata must not appear visibly on About"
        );
        let details = super::about_details_text(&rt.state);
        assert_eq!(details.lines().next(), Some("Exo Launcher Beta 0.1.0"));

        let scroll = rect(&rt, "settings-scroll");
        let payload = rect(&rt, "privacy-payload-0");
        assert!(
            payload[0] + payload[2] <= scroll[0] + scroll[2] + 1.0,
            "What's sent payload overflowed settings scroll: payload={payload:?} scroll={scroll:?}"
        );

        rt.update(|_, tx| tx.scroll_key_to("set-clear-caches", 120.0));
        rt.frame(0.1);
        rt.settle_all();
        rt.frame(0.15);
        tap(&mut rt, "set-clear-caches", 0.2);
        assert!(
            !rt.state.wp4.caches_done,
            "busy Clear caches button must not fire"
        );

        rt.update(|s, _| s.pc.settings_query = rune::TextEdit::new("cache"));
        rt.update(|s, _| s.close_settings());
        assert!(
            rt.state.pc.settings_query.text.is_empty(),
            "closing settings must clear the search query"
        );
    }

    #[test]
    fn music_service_updates_settings_immediately_and_yt_notifications_toggles_allow_block() {
        let mut s = AppState::with_demo_games();
        s.wp4.web_prefs = Some(exo_rpc::WebClientOptions {
            music_service: Some("spotify".into()),
            notifications: "ask".into(),
            ..Default::default()
        });
        s.switch_room(Room::Settings);
        s.pc.settings_section = SettingsSection::General;

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("set-yt-notifications").is_none());

        rt.update(|st, _| st.set_music_service("youtube"));
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert_eq!(
            rt.state
                .wp4
                .web_prefs
                .as_ref()
                .and_then(|w| w.music_service.as_deref()),
            Some("youtube")
        );
        let (nx, ny) = rt
            .find("set-yt-notifications")
            .expect("YouTube Music notifications button must appear immediately");
        rt.pointer_down(nx, ny);
        rt.pointer_up(nx, ny);
        rt.frame(4.0 / 60.0);
        assert_eq!(
            rt.state
                .wp4
                .web_prefs
                .as_ref()
                .map(|w| w.notifications.as_str()),
            Some("allow")
        );
        rt.pointer_down(nx, ny);
        rt.pointer_up(nx, ny);
        rt.frame(5.0 / 60.0);
        assert_eq!(
            rt.state
                .wp4
                .web_prefs
                .as_ref()
                .map(|w| w.notifications.as_str()),
            Some("block")
        );

        rt.update(|st, _| {
            st.wp4.web_prefs = None;
            st.pc.web_preferences = None;
            st.wp4_set_web_notifications("allow");
        });
        assert_eq!(
            rt.state
                .wp4
                .web_prefs
                .as_ref()
                .map(|w| w.notifications.as_str()),
            Some("allow")
        );
        assert_eq!(
            rt.state
                .pc
                .web_preferences
                .as_ref()
                .map(|w| w.notifications.as_str()),
            Some("allow")
        );
    }

    #[test]
    fn escape_on_inline_choosers_collapses_chooser_before_closing_sheet() {
        let mut s = app_settings(SettingsSection::InGame);
        s.media.captures_ui.settings_open_choice = Some("mode".into());
        let mut rt = settled(s, (1280.0, 800.0));

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(0.1);
        assert!(rt.state.media.captures_ui.settings_open_choice.is_none());
        assert!(rt.state.settings_open);

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(0.2);
        assert!(!rt.state.settings_open);

        let mut s2 = app_settings(SettingsSection::Library);
        s2.wp4.download_hours_open = true;
        let mut rt2 = settled(s2, (1280.0, 800.0));
        rt2.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt2.frame(0.1);
        assert!(!rt2.state.wp4.download_hours_open);
        assert!(rt2.state.settings_open);
    }

    #[test]
    fn settings_exposes_all_nav_tabs_in_a11y_tree() {
        let rt = settled(app_settings(SettingsSection::General), (1280.0, 800.0));
        let tree = rt.accessibility_tree();
        for sec in SettingsSection::TABS {
            let want = super::nav_label(sec);
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, n)| n.role() == rune::rune_a11y::Role::Tab && n.label() == Some(want)),
                "Settings tab {want} missing from a11y tree"
            );
            assert!(
                rt.presented(sec.key()).is_some(),
                "Settings tab key {} missing",
                sec.key()
            );
        }
    }

    #[test]
    fn settings_about_report_problem_opens_dialog_and_scrim_is_a11y_hidden() {
        let hits = crate::settings_state::search_settings("report a problem");
        assert!(
            hits.iter().any(|h| h.id == "about-report"),
            "Settings search must index Report a problem directly"
        );

        let s = app_settings(SettingsSection::About);
        let mut rt = settled(s, (1440.0, 900.0));
        let tree = rt.accessibility_tree();
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| n.role() == rune::rune_a11y::Role::Button
                    && n.label().unwrap_or("").is_empty()),
            "Settings scrim must not expose an unnamed Button in UIA"
        );
        assert!(
            rt.presented("set-about-report").is_some(),
            "Settings > About and privacy must present the Report a problem button"
        );
        tap(&mut rt, "set-about-report", 0.2);
        assert!(
            rt.state.wp4.report_open,
            "Pressing Report a problem must open the report dialog"
        );
    }

    #[test]
    fn v6_settings_rows_align_left_and_right_edges_and_baseline() {
        for size in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let mut s = app_settings(SettingsSection::Library);
            s.wp4.stores = [
                ("steam", "Steam", true),
                ("epic", "Epic Games", true),
                ("microsoft", "Microsoft Store", true),
                ("gog", "GOG", false),
            ]
            .into_iter()
            .map(|(id, name, present)| exo_rpc::StoreStatus {
                store: id.into(),
                display_name: name.into(),
                client_present: Some(present),
                signed_in: present,
                ..Default::default()
            })
            .collect();
            s.wp4.store_accounts = Some(exo_rpc::StoreAccounts {
                ok: true,
                steam: Some(exo_rpc::SteamAccountsInfo {
                    current: Some("Erix".into()),
                    can_offline: true,
                    offline: false,
                    accounts: vec![exo_rpc::SteamAccountEntry {
                        key: "u1".into(),
                        name: "Erix".into(),
                        current: true,
                        remembered: true,
                    }],
                }),
                ..Default::default()
            });
            let rt = settled(s, size);
            let head_x = rect(&rt, "set-sec-head-Game stores")[0];
            for key in [
                "set-sec-head-Library",
                "set-sec-head-Installs",
                "set-store-row-steam-label",
                "library-steam-offline-label",
                "set-store-row-epic-label",
                "set-store-row-microsoft-label",
                "library-get-store-label",
                "set-label-Show tools and soundtracks",
                "set-label-Install folder",
                "set-label-Download hours",
                "set-label-Pause downloads while playing",
            ] {
                let r = rect(&rt, key);
                assert!(
                    (r[0] - head_x).abs() <= 0.5,
                    "{size:?} {key} left {} != section_head left {head_x}",
                    r[0]
                );
            }
            let sw_right = {
                let r = rect(&rt, "set-steam-offline");
                r[0] + r[2]
            };
            for key in [
                "set-store-acct-steam",
                "set-store-open-microsoft",
                "set-get-store-trigger",
                "set-lib-tools",
                "set-install-root-change",
                "set-download-hours-select",
                "set-dl-pause-playing",
            ] {
                let r = rect(&rt, key);
                let right = r[0] + r[2];
                assert!(
                    (right - sw_right).abs() <= 0.5,
                    "{size:?} {key} right {right} != switch right {sw_right}"
                );
            }
        }
    }
}
