use crate::settings_shell::{Group, SetRow, controls, group, row_note};
use crate::settings_state::{BackupOp, PRIVACY_URL, backup_day_label, today_utc_ymd};
use crate::state::AppState;
use exo_kit::{
    Btn, ExoScrollBar, FG, PAGE_SCROLL_FADE_BOTTOM, Switch, divider, fg_secondary, type_detail,
    type_mono,
};
use rune::{El, ScrollFade, ScrollSpec, col, text};

pub fn backup_section(s: &AppState) -> Group {
    let today = today_utc_ymd();
    let last_label = match s.pc.backup.as_ref() {
        None => String::new(),
        Some(status) => match status.last.as_ref() {
            None => "None yet".into(),
            Some(day) => backup_day_label(&day.day, &today),
        },
    };
    let busy = s.wp4.backup_busy;
    let held = s.wp4.backup_held.as_deref();
    let locked = busy.is_some() || held.is_some();
    let failed = |kind: BackupOp| -> Option<&str> {
        s.wp4
            .backup_outcome
            .as_ref()
            .filter(|o| o.kind == kind && !o.ok)
            .map(|o| o.text.as_str())
    };
    let hi = |id: &str| s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id);

    let now_disabled = held.is_some() || busy.is_some_and(|b| b != BackupOp::Now);
    let now_btn = Btn::quiet(
        "set-backup-now",
        if busy == Some(BackupOp::Now) {
            "Backing up…"
        } else {
            "Back up now"
        },
    )
    .disabled(now_disabled)
    .on_press(|s: &mut AppState| s.wp4_run_backup(BackupOp::Now));

    let export_btn = Btn::quiet(
        "set-backup-export",
        if busy == Some(BackupOp::Export) {
            "Exporting…"
        } else {
            "Export"
        },
    )
    .aria_label(if busy == Some(BackupOp::Export) {
        "Exporting backup"
    } else {
        "Export backup"
    })
    .disabled(locked)
    .on_press(|s: &mut AppState| s.wp4_run_backup(BackupOp::Export));

    let import_btn = Btn::quiet(
        "set-backup-import",
        if busy == Some(BackupOp::Import) {
            "Importing…"
        } else {
            "Import"
        },
    )
    .aria_label(if busy == Some(BackupOp::Import) {
        "Importing backup"
    } else {
        "Import backup"
    })
    .disabled(locked)
    .on_press(|s: &mut AppState| s.wp4.backup_confirm_import = true);

    let waiting = busy.map(|_| "Wait for the current backup to finish");

    let mut rows = vec![
        SetRow::new("Last backup")
            .key("general-last-backup")
            .detail(Some("Settings, covers, games and playtime"))
            .error(failed(BackupOp::Now))
            .highlight(hi("general-last-backup"))
            .control(controls(vec![
                text(last_label).font(type_detail()).color(fg_secondary()),
                now_btn,
            ]))
            .build(),
        SetRow::new("Backup file")
            .key("general-backup-file")
            .detail(waiting.or(Some("Sign-ins are never saved in a backup")))
            .error(failed(BackupOp::Export).or_else(|| failed(BackupOp::Import)))
            .highlight(hi("general-backup-file"))
            .control(controls(vec![export_btn, import_btn]))
            .build(),
    ];

    let note = s
        .wp4
        .backup_note
        .as_deref()
        .or_else(|| {
            s.pc.backup
                .as_ref()
                .and_then(|b| b.note.as_ref())
                .map(|n| n.sentence.as_str())
        })
        .filter(|n| !n.is_empty());

    if let Some(line) = note {
        rows.push(row_note(line, FG));
    }
    if let Some(line) = held {
        rows.push(row_note(line, FG));
    } else if let Some(out) = s.wp4.backup_outcome.as_ref().filter(|o| o.ok) {
        rows.push(row_note(out.text.clone(), fg_secondary()));
    }

    group("Backups", rows)
}

fn sent_list(s: &AppState) -> El {
    let status = |words: &str| {
        text(words.to_string())
            .font(type_detail())
            .color(fg_secondary())
            .w_full()
            .py(exo_kit::SPACE_12)
            .wrap()
    };
    if s.wp4.privacy_failed {
        return col()
            .w_full()
            .child(status("Exo couldn’t read what was sent. Try again."))
            .child(divider());
    }
    match s.wp4.privacy_payloads.as_ref() {
        None => col()
            .w_full()
            .child(status("Reading what was sent…"))
            .child(divider()),
        Some(list) if list.is_empty() => col()
            .w_full()
            .child(status("Nothing has been sent from this PC."))
            .child(divider()),
        Some(list) => {
            let mut items = col().w_full().min_w(0.0).pr(exo_kit::SPACE_16);
            for (idx, payload) in list.iter().enumerate() {
                items = items
                    .child(
                        col()
                            .key(format!("privacy-payload-{idx}"))
                            .w_full()
                            .min_w(0.0)
                            .py(exo_kit::SPACE_8)
                            .child(
                                text(payload.clone())
                                    .w_full()
                                    .font(type_mono())
                                    .color(fg_secondary())
                                    .wrap_anywhere(),
                            ),
                    )
                    .child(divider());
            }
            col()
                .key("privacy-payloads-scroll")
                .w_full()
                .min_w(0.0)
                .max_h(240.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(
                    ScrollFade::strength(0.0)
                        .with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM)),
                )
                .child(items)
                .exo_scroll_bar()
        }
    }
}

pub fn privacy_section(s: &AppState) -> Group {
    let hi = |id: &str| s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id);
    let viewing = s.wp4.privacy_viewing;

    let mut rows = vec![
        SetRow::new("Usage data")
            .key("about-privacy-usage")
            .detail(Some(
                "Anonymous app events, checked and scrubbed on this PC before they are sent",
            ))
            .highlight(hi("about-privacy-usage"))
            .control(if let Some(answer) = s.answers.get("sendUsageData") {
                Btn::plain("set-privacy-usage", "")
                    .answer(Some(answer))
                    .on_press(|s: &mut AppState| {
                        s.set_bool_setting("sendUsageData", !s.settings.send_usage_data)
                    })
            } else {
                Switch::new(
                    "set-privacy-usage",
                    "Usage data",
                    s.settings.send_usage_data,
                )
                .on_press(|s: &mut AppState| {
                    let next = !s.settings.send_usage_data;
                    s.set_bool_setting("sendUsageData", next);
                })
            })
            .build(),
        SetRow::new("Crash reports")
            .key("about-privacy-crash")
            .detail(Some(
                "The error, the version and the Windows build, when part of Exo fails",
            ))
            .highlight(hi("about-privacy-crash"))
            .control(if let Some(answer) = s.answers.get("sendCrashReports") {
                Btn::plain("set-privacy-crash", "")
                    .answer(Some(answer))
                    .on_press(|s: &mut AppState| {
                        s.set_bool_setting("sendCrashReports", !s.settings.send_crash_reports)
                    })
            } else {
                Switch::new(
                    "set-privacy-crash",
                    "Crash reports",
                    s.settings.send_crash_reports,
                )
                .on_press(|s: &mut AppState| {
                    let next = !s.settings.send_crash_reports;
                    s.set_bool_setting("sendCrashReports", next);
                })
            })
            .build(),
    ];
    // Log lines only ever travel inside a crash report.
    if s.settings.send_crash_reports {
        rows.push(
            SetRow::new("Diagnostic logs")
                .key("about-privacy-logs")
                .detail(Some(
                    "Log lines around an error, sent only inside a crash report",
                ))
                .highlight(hi("about-privacy-logs"))
                .control(if let Some(answer) = s.answers.get("sendDiagnosticLogs") {
                    Btn::plain("set-privacy-logs", "")
                        .answer(Some(answer))
                        .on_press(|s: &mut AppState| {
                            s.set_bool_setting(
                                "sendDiagnosticLogs",
                                !s.settings.send_diagnostic_logs,
                            )
                        })
                } else {
                    Switch::new(
                        "set-privacy-logs",
                        "Diagnostic logs",
                        s.settings.send_diagnostic_logs,
                    )
                    .on_press(|s: &mut AppState| {
                        let next = !s.settings.send_diagnostic_logs;
                        s.set_bool_setting("sendDiagnosticLogs", next);
                    })
                })
                .build(),
        );
    }
    rows.push(
        SetRow::new("What's sent")
            .key("about-privacy-sent")
            .detail(Some("Every report Exo has sent, exactly as it was sent"))
            .highlight(hi("about-privacy-sent"))
            .control(
                Btn::quiet("set-privacy-view", if viewing { "Hide" } else { "View" })
                    .aria_label(if viewing {
                        "Hide what’s sent"
                    } else {
                        "View what’s sent"
                    })
                    .expanded(viewing)
                    .on_press(|s: &mut AppState| s.wp4_toggle_privacy_sent()),
            )
            .build(),
    );

    if viewing {
        rows.push(sent_list(s));
    }

    rows.push(
        SetRow::new("Delete my data")
            .key("about-privacy-delete")
            .detail(
                s.wp4
                    .privacy_message
                    .clone()
                    .or_else(|| Some("Removes the anonymous app data this PC has sent".into())),
            )
            .highlight(hi("about-privacy-delete"))
            .control(
                Btn::destructive("set-privacy-delete", "Delete…")
                    .aria_label("Delete my data")
                    .on_press(|s: &mut AppState| s.wp4.privacy_confirming = true),
            )
            .build(),
    );

    rows.push(
        SetRow::new("Privacy policy")
            .highlight(hi("about-privacy-policy"))
            .control(
                Btn::quiet("set-about-privacy", "Open")
                    .aria_label("Open privacy policy")
                    .on_press(|s: &mut AppState| s.wp4_open_url(PRIVACY_URL)),
            )
            .build(),
    );

    group("Privacy", rows)
}
