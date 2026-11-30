use crate::pc_state::SettingsSection;
use crate::settings_account::account_section;
use crate::settings_privacy::{backup_section, privacy_section};
use crate::settings_shell::{
    Choice, Group, Page, SetRow, Sheet, chips, group, nav_item, nav_list, sheet_with_escape,
    slider_control, stack, toggle_row as shell_toggle_row,
};
use crate::settings_state::{
    BackupOp, DOWNLOAD_HOURS, OBS_OVERLAY_URL, SUPPORT_URL, SettingsSearchHit,
    account_session_label, download_hours_label, search_all_settings,
};
use crate::settings_stores::{shaders_section, stores_section};
use crate::state::{AppState, InputMode, OpenDropdown};
use exo_kit::{
    Btn, ConfirmDialog, Ground, SETTINGS_SEARCH_H, SETTINGS_SLIDER_W, SelectMenuSpec, SelectOption,
    SelectTrigger, fg_secondary, fg_tertiary, icon_camera, icon_camera_filled, icon_chevron_right,
    icon_download, icon_download_filled, icon_info, icon_info_filled, icon_sliders,
    icon_sliders_filled, icon_user, icon_user_filled, progress_bar_fill, scaled,
    select_menu_layers, select_trigger, slider_drag_fraction, slider_range, slider_track,
    type_detail,
};
use rune::{Align, Color, El, Key, KeyEvent, Phase, Tx, col, el, row, text};
use std::rc::Rc;

pub(crate) use crate::settings_shell::{set_btn, set_row};

const REVEAL_AT: f32 = 16.0;
const LICENCES_URL: &str = "https://getexo.app/source";

pub(crate) fn nav_label(sec: SettingsSection) -> &'static str {
    match sec.tab() {
        SettingsSection::Library => "Library and downloads",
        SettingsSection::InGame => "In game and capture",
        SettingsSection::Account => "Account",
        SettingsSection::About => "About and privacy",
        _ => "General",
    }
}

fn nav_icon(sec: SettingsSection, active: bool) -> fn(f32, Color) -> El {
    match (sec.tab(), active) {
        (SettingsSection::Library, false) => icon_download,
        (SettingsSection::Library, true) => icon_download_filled,
        (SettingsSection::InGame, false) => icon_camera,
        (SettingsSection::InGame, true) => icon_camera_filled,
        (SettingsSection::Account, false) => icon_user,
        (SettingsSection::Account, true) => icon_user_filled,
        (SettingsSection::About, false) => icon_info,
        (SettingsSection::About, true) => icon_info_filled,
        (_, false) => icon_sliders,
        (_, true) => icon_sliders_filled,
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
            select_trigger(
                SelectTrigger::new(
                    "set-text-size-select",
                    format!("{size_label}, text size"),
                    size_label,
                )
                .open(s.open_dropdown == Some(OpenDropdown::TextSize))
                .gamepad_focus(gamepad_focus),
                |s: &mut AppState, _| s.toggle_dropdown(OpenDropdown::TextSize),
            ),
        ),
        toggle_row(
            "set-start-win",
            "Open Exo when Windows starts",
            Some("Starts quietly when you sign in to Windows"),
            "startWithWindows",
            set.start_with_windows,
            is_highlighted(s, "general-startup"),
        ),
    ];
    rows.extend(music_rows(s));
    rows
}

fn general_groups(s: &AppState) -> Vec<Group> {
    vec![group("Exo", exo_rows(s)), backup_section(s)]
}

fn library_groups(s: &AppState) -> Vec<Group> {
    let set = &s.settings;
    let mut groups = vec![
        stores_section(s),
        group(
            "Library",
            vec![toggle_row(
                "set-lib-tools",
                "Show tools and soundtracks",
                Some("Lists SDKs, servers and soundtracks beside your games"),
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
            Btn::quiet("set-install-root-reset", "Reset")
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
    ];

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

    let fps_on = fps_on(s);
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
            Btn::quiet("set-ach-preview", "Show")
                .aria_label("Show test pop-up")
                .on_press(|s: &mut AppState| s.wp4_preview_achievement()),
        ),
        set_row(
            "OBS overlay URL",
            Some(OBS_OVERLAY_URL),
            None,
            is_highlighted(s, "ingame-obs"),
            Btn::quiet("set-obs-copy", if copied { "Copied" } else { "Copy" })
                .aria_label(if copied {
                    "Copied OBS overlay URL"
                } else {
                    "Copy OBS overlay URL"
                })
                .on_press_tx(|s: &mut AppState, tx| {
                    tx.copy(OBS_OVERLAY_URL);
                    s.wp4.obs_copied_until = Some(s.wp4_now_secs() + 2.0);
                }),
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
            is_highlighted(s, "ingame-fps-position"),
            select_trigger(
                SelectTrigger::new(
                    "set-fps-position",
                    format!("{pos_label}, position"),
                    pos_label,
                )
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
        fps_rows.push(
            SetRow::new("Also show")
                .detail(Some("Shown beside frames per second"))
                .highlight(is_highlighted(s, "ingame-fps-items"))
                .build_stacked(chips(items)),
        );
    }

    vec![
        group("Achievements", ach_rows),
        group("FPS counter", fps_rows),
    ]
}

fn fps_on(s: &AppState) -> bool {
    s.pc.fps_counter_state
        .as_ref()
        .map_or(s.settings.fps_counter, |f| f.on)
}

fn youtube_selected(s: &AppState) -> bool {
    let web_prefs = s.wp4.web_prefs.as_ref().or(s.pc.web_preferences.as_ref());
    match web_prefs.and_then(|w| w.music_service.as_deref()) {
        Some(service) => service == "youtube",
        None => s.media.music_service == crate::media_state::MusicService::YouTube,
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
    let is_youtube = youtube_selected(s);
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let mut rows = vec![set_row(
        "Music service",
        Some("The Music room plays through it"),
        s.wp4.web_prefs_error.as_deref(),
        is_highlighted(s, "music-service"),
        select_trigger(
            SelectTrigger::new(
                "set-music-service-select",
                format!("{current}, music service"),
                current,
            )
            .open(s.open_dropdown == Some(OpenDropdown::MusicService))
            .gamepad_focus(gamepad_focus),
            |s: &mut AppState, _| s.toggle_dropdown(OpenDropdown::MusicService),
        ),
    )];
    if is_youtube {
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
                .control(
                    exo_kit::Switch::new(
                        "set-yt-notifications",
                        "YouTube Music notifications",
                        allowed,
                    )
                    .disabled(saving)
                    .on_press(move |s: &mut AppState| s.wp4_set_web_notifications(next)),
                )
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
    if let Some(about) = s.pc.system_about.as_ref() {
        if let Some(win) = about
            .windows
            .as_deref()
            .or(about.os.as_deref())
            .filter(|w| !w.is_empty())
        {
            if let Some(build) = about.build.as_deref().filter(|b| !b.is_empty()) {
                lines.push(format!("Windows: {win} ({build})"));
            } else {
                lines.push(format!("Windows: {win}"));
            }
        }
        if let Some(gpu) = about.gpu.as_deref().filter(|g| !g.is_empty()) {
            lines.push(format!("Graphics: {gpu}"));
        }
    }
    lines.join("\n")
}

fn app_version(s: &AppState) -> Option<&str> {
    s.settings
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
        })
        .filter(|v| !v.is_empty())
}

fn update_status(s: &AppState) -> Option<&'static str> {
    if s.pc.checking_update {
        return Some("Checking for updates");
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
    let mut words = format!("Exo {}", crate::whats_new::version_label(version));
    if let Some(status) = update_status(s) {
        words = format!("{words} · {status}");
    }
    Some(
        el().key("settings-version").w_full().px(12.0).child(
            text(words)
                .font(type_detail())
                .color(fg_tertiary())
                .w_full()
                .wrap(),
        ),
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
    let upd_avail =
        s.pc.update_check
            .as_ref()
            .is_some_and(|u| u.update_available);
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
        .or_else(|| update_status(s).map(str::to_string));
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
            .error(upd_err)
            .highlight(is_highlighted(s, "about-updates"))
            .below(s.pc.update_progress.as_ref().map(|prog| {
                let pct = (prog.percent.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
                col()
                    .key("about-update-progress")
                    .w_full()
                    .pt(10.0)
                    .gap(6.0)
                    .child(
                        text(prog.status.clone())
                            .font(type_detail())
                            .color(fg_secondary()),
                    )
                    .child(progress_bar_fill(pct))
            }))
            .control(if upd_avail {
                Btn::primary("set-install-upd", "Install update")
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
                .disabled(s.pc.checking_update)
                .on_press(|s: &mut AppState| s.check_app_update())
            })
            .build(),
    ];

    rows.push(about_row(
        s,
        "about-changelog",
        "Changelog",
        Some("What changed in each version"),
        Btn::quiet("set-about-changelog", "Open")
            .aria_label("Open changelog")
            .on_press(|s: &mut AppState| s.open_whats_new_all()),
    ));
    rows.push(about_row(
        s,
        "about-tour",
        "Guided tour",
        Some("A short walk through every room"),
        Btn::quiet("set-about-tour", "Take the tour").on_press(|s: &mut AppState| s.start_tour()),
    ));
    rows.push(about_row(
        s,
        "about-report",
        "Report a problem",
        Some("Send a bug report or feedback to the Exo team"),
        Btn::quiet("set-about-report", "Report a problem")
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
        "about-support",
        "Support Exo",
        None,
        Btn::quiet("set-about-support", "Open")
            .aria_label("Open Support Exo")
            .on_press(|s: &mut AppState| s.wp4_open_url(SUPPORT_URL)),
    ));

    vec![group("Exo", rows), privacy_section(s)]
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
            if let Some(control) = s.wp4.reveal_focus.take().and_then(|id| row_control(s, id)) {
                tx.focus_when_shown(control, true);
            }
        })
}

fn account_signed_in(s: &AppState) -> bool {
    s.wp4.account_recovery_code.is_none()
        && s.wp4
            .account_overview
            .as_ref()
            .is_some_and(|overview| overview.signed_in)
}

pub(crate) fn row_shown(s: &AppState, id: &str) -> bool {
    match id {
        "library-steam-offline" => crate::settings_stores::offline_row_shown(s),
        "library-riot-id" => crate::settings_stores::riot_rows_shown(s),
        "library-riot-hours" => {
            crate::settings_stores::riot_rows_shown(s) && crate::settings_stores::riot_id_saved(s)
        }
        "library-get-store" => !crate::settings_stores::stores_to_get(s).is_empty(),
        "library-shaders" => s.wp4.shaders_present,
        "music-yt-notifications" => youtube_selected(s),
        "capture-missing" => !crate::captures::capture_present(s),
        "capture-replay-length" => {
            crate::captures::capture_present(s) && crate::captures::replay_length_shown(s)
        }
        "about-account-signin" => s.wp4.account_recovery_code.is_none() && !account_signed_in(s),
        "about-account-passkeys" => {
            account_signed_in(s)
                && s.wp4
                    .account_passkeys
                    .as_ref()
                    .is_some_and(|keys| keys.supported)
        }
        _ if id.starts_with("capture-") => crate::captures::capture_present(s),
        _ if id.starts_with("ingame-fps-") => fps_on(s),
        _ if id.starts_with("about-account-") => account_signed_in(s),
        _ => true,
    }
}

fn row_control(s: &AppState, id: &str) -> Option<String> {
    if let Some(item) = id.strip_prefix("ingame-fps-") {
        return Some(match item {
            "position" => "set-fps-position".to_string(),
            "items" => "set-fps-low".to_string(),
            other => format!("set-fps-{other}"),
        });
    }
    let key = match id {
        "general-text-size" => "set-text-size-select",
        "general-startup" => "set-start-win",
        "general-last-backup" => "set-backup-now",
        "general-backup-file" => "set-backup-export",
        "library-stores" => "set-stores-check",
        "library-steam-offline" => "set-steam-offline",
        "library-riot-id" => {
            if s.wp4.riot_editing || !crate::settings_stores::riot_id_saved(s) {
                "set-riot-id-input"
            } else {
                "set-riot-replace"
            }
        }
        "library-riot-hours" => {
            if s.wp4.riot_hours_editing {
                "set-riot-val"
            } else {
                "set-riot-sync-hours"
            }
        }
        "library-get-store" => {
            return crate::settings_stores::stores_to_get(s)
                .first()
                .map(|(store, _)| format!("set-get-store-{}", store.store));
        }
        "library-tools" => "set-lib-tools",
        "library-shaders" => "set-shaders-auto",
        "downloads-folder" => "set-install-root-change",
        "downloads-hours" => "set-download-hours-select",
        "downloads-auto-update" => "set-auto-upd",
        "downloads-upscalers" => "set-upscalers-anticheat",
        "ingame-achievements" => "set-ach-banners",
        "ingame-sound" => "set-ach-volume-slider",
        "ingame-test" => "set-ach-preview",
        "ingame-obs" => "set-obs-copy",
        "ingame-fps" => "set-fps-counter",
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
        "capture-hk-save-replay" => "cap-hk-saveReplayKeys",
        "capture-hk-record" => "cap-hk-recordKeys",
        "capture-hk-snip" => "cap-hk-snipKeys",
        "capture-print-screen" => "cap-set-prtsc",
        "capture-folder" => "cap-set-folder-change",
        "capture-max-storage" => "cap-set-ch-gb",
        "capture-auto-delete" => "cap-set-ch-days",
        "music-service" => "set-music-service-select",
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
        "about-changelog" => "set-about-changelog",
        "about-tour" => "set-about-tour",
        "about-details" => "set-about-copy-details",
        "about-support" => "set-about-support",
        "about-privacy-policy" => "set-about-privacy",
        "about-licences" => "set-about-licences",
        "about-caches" => "set-clear-caches",
        "about-report" => "set-about-report",
        "about-account-signin" => "set-acct-email",
        "about-account-sync" => "set-acct-sync-now",
        "about-account-password" => "set-acct-pass-toggle",
        "about-account-passkeys" => "set-acct-passkey-add",
        "about-account-recovery" => "set-acct-rec-toggle",
        "about-account-sessions" => "set-acct-sessions-toggle",
        "about-account-export" => "set-acct-export",
        "about-account-delete" => "set-acct-delete-toggle",
        "about-privacy-sent" => "set-privacy-view",
        "about-privacy-delete" => "set-privacy-delete",
        _ => return None,
    };
    Some(key.to_string())
}

fn shown_hits(s: &AppState, query: &str) -> Vec<SettingsSearchHit> {
    search_all_settings(query)
        .into_iter()
        .filter(|hit| match hit {
            SettingsSearchHit::Exo(entry) => row_shown(s, entry.id),
            SettingsSearchHit::Discord { .. } => true,
        })
        .collect()
}

fn hit_key(hit: &SettingsSearchHit) -> String {
    match hit {
        SettingsSearchHit::Exo(entry) => format!("set-hit-{}", entry.id),
        SettingsSearchHit::Discord { idx, .. } => format!("set-hit-discord-{idx}"),
    }
}

fn settings_search_field(s: &AppState) -> El {
    exo_kit::search_field("settings-search", &s.pc.settings_query, "Search settings")
        .clear_key("settings-search-clear")
        .clear_label("Clear settings search")
        .height(SETTINGS_SEARCH_H)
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
            .py(18.0)
            .gap(4.0)
            .child(
                text(format!("No settings match “{query}”"))
                    .font(exo_kit::type_row_title())
                    .color(exo_kit::FG)
                    .w_full()
                    .wrap(),
            )
            .child(
                text("Try another word, or pick a section on the left.")
                    .font(type_detail())
                    .color(fg_tertiary())
                    .w_full()
                    .wrap(),
            );
    }
    let count = hits.len();
    let rows: Vec<El> = hits
        .into_iter()
        .map(|hit| {
            let key = hit_key(&hit);
            match hit {
                SettingsSearchHit::Exo(entry) => result_row(
                    key,
                    entry.label,
                    entry.page_label.to_string(),
                    move |s: &mut AppState| s.wp4_jump_to_setting(entry),
                ),
                SettingsSearchHit::Discord {
                    label,
                    page,
                    page_label,
                    ..
                } => result_row(
                    key,
                    label,
                    page_label.to_string(),
                    move |s: &mut AppState| s.open_discord_settings_at(page, Some(label)),
                ),
            }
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

pub fn view(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(Ground::Raised);
    let at = s.pc.settings_section;
    let tab = at.tab();
    let q = s.pc.settings_query.text.trim().to_string();
    let tabs = nav_list(
        SettingsSection::TABS
            .into_iter()
            .map(|sec| {
                let active = tab == sec && q.is_empty();
                let item = nav_item(
                    "settings",
                    sec.key(),
                    nav_label(sec),
                    nav_icon(sec, active),
                    active,
                    move |s: &mut AppState| {
                        s.pc.settings_section = sec;
                        s.wp4.reveal = None;
                        s.pc.settings_query.text.clear();
                        s.pc.settings_query.sync_invariants();
                    },
                );
                if active { item.autofocus() } else { item }
            })
            .collect(),
    );
    let nav = col()
        .w_full()
        .h_full()
        .justify_between()
        .child(tabs)
        .children(version_footer(s));

    let (pane, title, body) = if q.is_empty() {
        let (groups, anchor) = tab_groups(s, at);
        let body = col()
            .w_full()
            .children(s.wp4.reveal.clone().or(anchor).map(reveal_marker))
            .child(stack(groups));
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
                "Delete your app data?",
                "Delete data",
                "Exo asks its server to delete the anonymous app data sent from this PC.",
                true,
                |s| s.wp4.privacy_confirming = false,
                |s| s.wp4_delete_telemetry_data(),
            )
            .build(),
        ),
        SettingsSection::Library => {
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
        SettingsSection::Account if s.wp4.account_sign_out_confirm => Some(
            confirm(
                "set-signout",
                "Sign out of this PC?",
                "Sign out",
                "Your games and settings stay on this PC. Syncing stops until you sign in again.",
                false,
                |s| s.wp4.account_sign_out_confirm = false,
                |s| s.wp4_account_sign_out(),
            )
            .cancel_label("Keep this PC signed in")
            .build(),
        ),
        SettingsSection::Account if s.wp4.passkey_confirm_remove.is_some() => {
            let id = s.wp4.passkey_confirm_remove.clone()?;
            let name = s
                .wp4
                .account_passkeys
                .as_ref()?
                .passkeys
                .iter()
                .find(|p| p.id == id)
                .map(crate::settings_account::passkey_name)?
                .to_string();
            Some(
                confirm(
                    "set-passkey",
                    format!("Remove {name}?"),
                    "Remove passkey",
                    "You can no longer sign in with this passkey. Your password and recovery code still work.",
                    true,
                    |s| s.wp4.passkey_confirm_remove = None,
                    move |s| {
                        s.wp4.passkey_confirm_remove = None;
                        s.wp4_account_passkey_delete(id.clone());
                    },
                )
                .build(),
            )
        }
        SettingsSection::Account => {
            let device = s.wp4.account_session_confirm_remove.clone()?;
            let label = s
                .wp4
                .account_sessions
                .as_ref()?
                .iter()
                .find(|p| p.device == device)
                .map(account_session_label)?;
            Some(
                confirm(
                    "set-acct-rev",
                    format!("Sign out {label}?"),
                    "Sign out PC",
                    "That PC stops syncing until you sign in on it again.",
                    true,
                    |s| s.wp4.account_session_confirm_remove = None,
                    move |s| s.wp4_revoke_account_session(device.clone()),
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
            std::mem::take(&mut wp4.account_sign_out_confirm),
            wp4.epic_confirm_remove.take().is_some(),
            wp4.account_session_confirm_remove.take().is_some(),
            wp4.passkey_confirm_remove.take().is_some(),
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
        out.extend(crate::captures::settings_menu_layers(s));
        out.extend(confirm_dialog(s));
    }
    out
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

        let glass = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
            .count();
        assert_eq!(
            glass, 0,
            "Settings over black must emit 0 Liquid Glass draws, got {glass}"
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
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);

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

    #[test]
    fn every_settings_row_on_every_tab_is_indexed_and_searchable() {
        let make_state = |tab: SettingsSection| {
            let mut s = app_settings(tab);
            s.settings.fps_counter = true;
            s.settings.riot_id = Some("Player#NA1".into());
            s.media.music_service = crate::media_state::MusicService::YouTube;
            s.wp4.shaders_present = true;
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
            s.wp4.account_overview = Some(exo_rpc::ExoAccountOverview {
                signed_in: true,
                email: Some("player@example.com".into()),
                sync: exo_rpc::ExoAccountSyncState {
                    signed_out: true,
                    ..Default::default()
                },
                ..Default::default()
            });
            s.wp4.account_passkeys = Some(exo_rpc::ExoAccountPasskeyStatus {
                supported: true,
                passkeys: Vec::new(),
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
                    "Riot ID",
                    "Riot hours",
                    "Get another store",
                    "Show tools and soundtracks",
                    "Improve shader pre-compiling",
                    "Install folder",
                    "Download hours",
                    "Update games automatically",
                    "Update DLSS, FSR and XeSS in anti-cheat games",
                ],
            ),
            (
                SettingsSection::InGame,
                &[
                    "Show achievement pop-ups",
                    "Pop-up sound",
                    "Test pop-up",
                    "OBS overlay URL",
                    "Show FPS counter",
                    "Position",
                    "Also show",
                    "Instant replay",
                    "Replay length",
                    "Record voice chat",
                    "Save replay",
                    "Record",
                    "Snip",
                    "Print Screen snips",
                    "Save to",
                    "Max storage",
                    "Auto-delete after",
                ],
            ),
            (
                SettingsSection::Account,
                &[
                    "Sync",
                    "Change password",
                    "Passkeys",
                    "Replace recovery code",
                    "Signed-in PCs",
                    "Export data",
                    "Delete account",
                ],
            ),
            (
                SettingsSection::About,
                &[
                    "Exo Launcher",
                    "Changelog",
                    "Guided tour",
                    "Report a problem",
                    "Version details",
                    "Clear caches",
                    "Licenses and source",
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
    fn settings_changelog_link_opens_in_app_whats_new() {
        let mut rt = settled(app_settings(SettingsSection::About), (1920.0, 1080.0));
        tap(&mut rt, "set-about-changelog", 0.2);
        assert_eq!(
            rt.state.whats_new.mode,
            Some(crate::whats_new::WhatsNewMode::All)
        );
        assert!(rt.presented("whats-new-sheet").is_some());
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
        s.wp4.caches_busy = true;
        s.pc.system_about = Some(exo_rpc::SystemAbout {
            version: Some("v4.0.0+16da8f0b".into()),
            windows: Some("Windows 11 Pro".into()),
            gpu: Some("NVIDIA GeForce RTX 4080".into()),
            ..Default::default()
        });
        s.wp4.privacy_viewing = true;
        s.wp4.privacy_payloads = Some(vec![
            "{\"event\":\"session_summary\",\"token\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"}".into(),
        ]);
        let mut rt = settled(s, (1280.0, 800.0));

        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("Exo Launcher 4.0.0"),
            "About should display the real version"
        );
        assert!(
            !a11y.contains("16da8f0b"),
            "Build metadata must not appear visibly on About"
        );
        let details = super::about_details_text(&rt.state);
        assert_eq!(details.lines().next(), Some("Exo Launcher 4.0.0"));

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
    fn account_sheet_exposes_dialog_label_and_disabled_passkey_buttons_ignore_clicks() {
        let mut s = AppState::default();
        s.status = crate::state::HostStatus::Connected;
        s.wp4.account_overview = Some(exo_rpc::ExoAccountOverview {
            signed_in: false,
            ..Default::default()
        });
        s.wp4_flow_open(crate::settings_state::AccountScreen::SignIn);
        s.wp4.account_form_busy = true;
        let rt = settled(s, (1280.0, 800.0));

        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("Exo account"),
            "account sheet dialog must expose its label"
        );
        let forgot = rect(&rt, "flow-signin-forgot");
        assert!(
            forgot[3] >= 24.0,
            "account sheet link button must be at least 24 px tall: {forgot:?}"
        );

        let mut s2 = app_settings(SettingsSection::Account);
        s2.wp4.account_overview = Some(exo_rpc::ExoAccountOverview {
            signed_in: true,
            email: Some("player@example.com".into()),
            ..Default::default()
        });
        s2.wp4.account_passkeys = Some(exo_rpc::ExoAccountPasskeyStatus {
            supported: true,
            passkeys: vec![exo_rpc::ExoAccountPasskeyRow {
                id: "pk-1".into(),
                label: "Windows Hello".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        s2.wp4.account_passkey_busy = true;
        let mut rt2 = settled(s2, (1280.0, 800.0));
        tap(&mut rt2, "set-acct-passkey-remove-pk-1", 0.2);
        assert!(
            rt2.state.wp4.account_passkey_error.is_none(),
            "busy passkey remove button must not fire"
        );
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_phase_b_proof() {
        std::thread::Builder::new()
            .name("phase-b-proof".into())
            .stack_size(256 * 1024 * 1024)
            .spawn(render_phase_b_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_phase_b_proof_inner() {
        use rune::render::{Gpu, Offscreen};

        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let mut capture =
            |name: &str, (w, h): (u32, u32), s: AppState, prep: &dyn Fn(&mut Runtime<AppState>)| {
                let mut rt =
                    Runtime::new(s, shell::view, (w as f32, h as f32), Env::new(true, 1.0));
                exo_kit::proof::as_window(&mut rt);
                rt.frame(0.0);
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                prep(&mut rt);
                rt.frame(2.0 / 60.0);
                rt.settle_all();
                rt.frame(3.0 / 60.0);
                rt.settle_all();
                rt.frame(4.0 / 60.0);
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
                    .expect("save phase-b proof png");
            };

        let none = |_: &mut Runtime<AppState>| {};

        let settings_demo = |tab: SettingsSection| {
            let mut s = app_settings(tab);
            s.pc.system_about = Some(exo_rpc::SystemAbout {
                version: Some("4.0.0".into()),
                windows: Some("Windows 11 Pro".into()),
                windows_version: Some("25H2".into()),
                gpu: Some("NVIDIA GeForce RTX 4080".into()),
                cpu: Some("AMD Ryzen 7 7800X3D".into()),
                ..Default::default()
            });
            s.wp4.stores = vec![
                exo_rpc::StoreStatus {
                    store: "steam".into(),
                    display_name: "Steam".into(),
                    client_present: Some(true),
                    signed_in: true,
                    ..Default::default()
                },
                exo_rpc::StoreStatus {
                    store: "epic".into(),
                    display_name: "Epic Games".into(),
                    client_present: Some(true),
                    signed_in: true,
                    ..Default::default()
                },
                exo_rpc::StoreStatus {
                    store: "gog".into(),
                    display_name: "GOG Galaxy".into(),
                    client_present: Some(false),
                    ..Default::default()
                },
            ];
            s.wp4.store_accounts = Some(exo_rpc::StoreAccounts {
                ok: true,
                steam: Some(exo_rpc::SteamAccountsInfo {
                    current: Some("player_one".into()),
                    can_offline: true,
                    offline: false,
                    accounts: vec![
                        exo_rpc::SteamAccountEntry {
                            key: "u1".into(),
                            name: "player_one".into(),
                            current: true,
                            remembered: true,
                        },
                        exo_rpc::SteamAccountEntry {
                            key: "u2".into(),
                            name: "alt_demo".into(),
                            current: false,
                            remembered: true,
                        },
                    ],
                }),
                ..Default::default()
            });
            s.wp4.account_overview = Some(exo_rpc::ExoAccountOverview {
                signed_in: true,
                email: Some("player@example.com".into()),
                ..Default::default()
            });
            s.wp4.account_passkeys = Some(exo_rpc::ExoAccountPasskeyStatus {
                supported: true,
                passkeys: vec![exo_rpc::ExoAccountPasskeyRow {
                    id: "demo-pk".into(),
                    label: "Windows Hello".into(),
                    ..Default::default()
                }],
                ..Default::default()
            });
            s.wp4.shaders_present = true;
            s.wp4.privacy_viewing = tab == SettingsSection::About;
            s.wp4.privacy_payloads = Some(vec![
                "{\"event\":\"launch_summary\",\"exo\":\"4.1.0\",\"store\":\"steam\",\"duration_ms\":420,\"payload\":\"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"}".into(),
            ]);
            s.media.capture_status = Some(exo_rpc::CaptureStatusReply {
                ok: true,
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

        let exo_ai_demo = || {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::ExoAi);
            s.pc.system_about = Some(exo_rpc::SystemAbout {
                cpu: Some("AMD Ryzen 7 7800X3D 8-Core Processor".into()),
                gpu: Some("NVIDIA GeForce RTX 4080".into()),
                ram_gb: Some(32.0),
                windows: Some("Windows 11 Pro".into()),
                windows_version: Some("25H2".into()),
                network: Some("Ethernet".into()),
                network_mbps: Some(2500.0),
                motherboard: Some("ASUS ROG STRIX B650E-F".into()),
                ..Default::default()
            });
            s.pc.display_state = Some(exo_rpc::DisplayState {
                displays: vec![exo_rpc::DisplayScreen {
                    name: "ASUS ROG Swift OLED".into(),
                    refresh: 240,
                    is_best: true,
                    ..Default::default()
                }],
                ..Default::default()
            });
            s.pc.autopilot = Some(exo_rpc::AutopilotState {
                on: true,
                ..Default::default()
            });
            s.pc.auto_tune_stages =
                crate::pc_state::compute_initial_auto_tune_stages(&s.pc, &s.settings);
            s.pc.auto_tune = Some(exo_rpc::AutoTuneState {
                ok: true,
                parts: vec![
                    exo_rpc::TunePart {
                        id: "ryzen".into(),
                        state: "needs-driver".into(),
                        ..Default::default()
                    },
                    exo_rpc::TunePart {
                        id: "gpu".into(),
                        state: "ready".into(),
                        minutes: 15.0,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            });
            s
        };

        let setup_demo = |stage: usize| {
            let mut s = AppState::with_demo_games();
            s.setup.open = true;
            s.setup.stage = stage;
            s.pc.system_about = Some(exo_rpc::SystemAbout {
                cpu: Some("AMD Ryzen 7 7800X3D".into()),
                gpu: Some("NVIDIA GeForce RTX 4080".into()),
                ram_gb: Some(32.0),
                windows: Some("Windows 11 Pro".into()),
                ..Default::default()
            });
            s.pc.devices = Some(exo_rpc::DevicesListReply {
                ok: true,
                devices: vec![
                    exo_rpc::PeripheralCard {
                        id: "d1".into(),
                        name: "Logitech G Pro X Superlight 2".into(),
                        kind: "mouse".into(),
                        connection: Some("Wireless".into()),
                        ..Default::default()
                    },
                    exo_rpc::PeripheralCard {
                        id: "d2".into(),
                        name: "Wooting 60HE+".into(),
                        kind: "keyboard".into(),
                        connection: Some("USB".into()),
                        ..Default::default()
                    },
                ],
            });
            s.pc.tuning = Some(exo_rpc::SystemTuningState {
                items: vec![
                    exo_rpc::TuningItem {
                        key: "game_mode".into(),
                        label: "Game Mode".into(),
                        detail: "Prioritizes games over background updates".into(),
                        on: true,
                        ..Default::default()
                    },
                    exo_rpc::TuningItem {
                        key: "hags".into(),
                        label: "Hardware-accelerated GPU scheduling".into(),
                        detail: "Reduces frame scheduling overhead".into(),
                        on: true,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            });
            s
        };

        for (tag, size) in [("1920x1080", (1920, 1080)), ("1280x800", (1280, 800))] {
            capture(
                &format!("settings-general-{tag}.png"),
                size,
                settings_demo(SettingsSection::General),
                &none,
            );
            let mut lib_menu = settings_demo(SettingsSection::Library);
            lib_menu.wp4.account_menu_store = Some("steam".into());
            capture(
                &format!("settings-library-menu-{tag}.png"),
                size,
                lib_menu,
                &none,
            );
            capture(
                &format!("settings-ingame-{tag}.png"),
                size,
                settings_demo(SettingsSection::InGame),
                &none,
            );
            capture(
                &format!("settings-account-{tag}.png"),
                size,
                settings_demo(SettingsSection::Account),
                &none,
            );
            capture(
                &format!("settings-about-privacy-{tag}.png"),
                size,
                settings_demo(SettingsSection::About),
                &none,
            );

            let mut acct_sheet = AppState::with_demo_games();
            acct_sheet.status = crate::state::HostStatus::Connected;
            acct_sheet.wp4.account_overview = Some(exo_rpc::ExoAccountOverview {
                signed_in: false,
                ..Default::default()
            });
            capture(&format!("account-sheet-{tag}.png"), size, acct_sheet, &none);

            capture(
                &format!("exo-ai-idle-{tag}.png"),
                size,
                exo_ai_demo(),
                &none,
            );
            let mut ai_exp = exo_ai_demo();
            ai_exp.pc.auto_tune_open = Some(crate::pc_state::AutoTuneStageId::System);
            capture(&format!("exo-ai-expanded-{tag}.png"), size, ai_exp, &none);
            let mut ai_pop = exo_ai_demo();
            ai_pop.pc.part_menu = Some(crate::pc_state::PcPartMenu::Graphics);
            capture(&format!("exo-ai-popover-{tag}.png"), size, ai_pop, &none);

            let hover_start = |rt: &mut Runtime<AppState>| {
                if let Some((r, _)) = rt.presented("setup-start") {
                    rt.pointer_move(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
                }
            };
            capture(
                &format!("setup-welcome-hover-{tag}.png"),
                size,
                setup_demo(0),
                &hover_start,
            );
            capture(
                &format!("setup-accounts-{tag}.png"),
                size,
                setup_demo(1),
                &none,
            );
            capture(
                &format!("setup-devices-{tag}.png"),
                size,
                setup_demo(2),
                &none,
            );
            capture(
                &format!("setup-defaults-{tag}.png"),
                size,
                setup_demo(3),
                &none,
            );
            capture(&format!("setup-done-{tag}.png"), size, setup_demo(5), &none);

            let mut boot_s = AppState::with_demo_games();
            boot_s.boot.intro = crate::boot::BootIntro::Playing { until: 10.0 };
            capture(&format!("boot-intro-{tag}.png"), size, boot_s, &none);

            let mut scrolled = AppState::with_demo_games();
            let base = scrolled.games.clone();
            for copy in 1..=4 {
                for g in &base {
                    let mut extra = g.clone();
                    extra.id = format!("{}-{copy}", g.id);
                    extra.title = format!("{} {copy}", g.title);
                    scrolled.games.push(extra);
                }
            }
            scrolled.library_all_games = true;
            let do_scroll = |rt: &mut Runtime<AppState>| {
                rt.wheel_xy(640.0, 480.0, 0.0, -520.0);
                for i in 1..=20 {
                    rt.frame(i as f64 / 60.0);
                }
            };
            capture(
                &format!("topbar-scrolled-{tag}.png"),
                size,
                scrolled,
                &do_scroll,
            );
        }
    }

    #[test]
    fn music_service_updates_settings_immediately_and_yt_notifications_toggles_allow_block() {
        let mut s = AppState::with_demo_games();
        assert_eq!(s.settings.fps_counter_position.as_deref(), Some("right"));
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

        let mut s3 = AppState::default();
        s3.room = Room::Discord;
        s3.discord.status.signed_in = true;
        s3.discord.loaded = true;
        s3.discord.settings_open = true;
        s3.discord.settings_ext.device_menu = Some("input");
        let mut rt3 = settled(s3, (1280.0, 800.0));
        rt3.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt3.frame(0.1);
        assert!(rt3.state.discord.settings_ext.device_menu.is_none());
        assert!(rt3.state.discord.settings_open);
    }

    #[test]
    fn settings_and_discord_settings_expose_all_nav_tabs_in_a11y_tree() {
        let rt = settled(app_settings(SettingsSection::General), (1280.0, 800.0));
        let tree = rt.accessibility_tree();
        for sec in SettingsSection::TABS {
            let want = super::nav_label(sec);
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, n)| n.role() == rune::accesskit::Role::Tab && n.label() == Some(want)),
                "Settings tab {want} missing from a11y tree"
            );
            assert!(
                rt.presented(sec.key()).is_some(),
                "Settings tab key {} missing",
                sec.key()
            );
        }

        let mut ds = AppState::default();
        ds.room = Room::Discord;
        ds.discord.status.signed_in = true;
        ds.discord.loaded = true;
        ds.discord.settings_open = true;
        let rt2 = settled(ds, (1280.0, 800.0));
        let tree2 = rt2.accessibility_tree();
        for page in crate::discord_state::DiscordSettingsPage::ALL {
            let want = page.label();
            assert!(
                tree2
                    .nodes
                    .iter()
                    .any(|(_, n)| n.role() == rune::accesskit::Role::Tab && n.label() == Some(want)),
                "Discord settings tab {want} missing from a11y tree"
            );
            assert!(
                rt2.presented(page.key()).is_some(),
                "Discord settings tab key {} missing",
                page.key()
            );
        }
    }

    #[test]
    fn settings_search_finds_discord_rows_and_opens_discord_settings_at_row() {
        let discord_hits = crate::settings_state::search_all_settings("discord");
        assert!(
            discord_hits.iter().any(|h| matches!(
                h,
                crate::settings_state::SettingsSearchHit::Discord { label, .. }
                    if *label == "Streamer Mode"
            )),
            "searching 'discord' must include Discord settings rows"
        );

        let mut s = app_settings(SettingsSection::General);
        s.pc.settings_query.text = "streamer mode".into();
        s.pc.settings_query.sync_invariants();
        let mut rt = settled(s, (1280.0, 800.0));
        let hit_key = crate::settings_state::search_all_settings("streamer mode")
            .into_iter()
            .find_map(|h| match h {
                crate::settings_state::SettingsSearchHit::Discord { idx, label, .. }
                    if label == "Streamer Mode" =>
                {
                    Some(format!("set-hit-discord-{idx}"))
                }
                _ => None,
            })
            .expect("Streamer Mode Discord hit");
        assert!(rt.presented(&hit_key).is_some());
        tap(&mut rt, &hit_key, 0.2);
        assert!(!rt.state.settings_open);
        assert_eq!(rt.state.room, Room::Discord);
        assert!(rt.state.discord.settings_open);
        assert_eq!(
            rt.state.discord.settings_page,
            crate::discord_state::DiscordSettingsPage::Chat
        );
        assert!(rt.state.discord.settings_ext.reveal.is_none());
        let scroll = rect(&rt, "dc-set-scroll");
        let label = rect(&rt, "set-label-Streamer Mode");
        assert!(
            label[1] >= scroll[1] && label[1] + label[3] <= scroll[1] + scroll[3],
            "{label:?} inside {scroll:?}"
        );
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
                .any(|(_, n)| n.role() == rune::accesskit::Role::Button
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
}
