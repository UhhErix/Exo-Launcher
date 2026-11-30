use crate::settings_shell::{
    Group, SetRow, card_block, card_note, controls, divider, settings_card,
};
use crate::settings_state::{BackupOp, backup_day_label, today_utc_ymd};
use crate::state::AppState;
use exo_kit::{
    BG, Btn, ExoScrollBar, FG, PAGE_SCROLL_FADE_BOTTOM, RADIUS_SMALL, card_border, fg_muted,
    type_small,
};
use rune::{ScrollFade, ScrollSpec, col, text};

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
    let now_btn = Btn::secondary(
        "set-backup-now",
        if busy == Some(BackupOp::Now) {
            "Backing up…"
        } else {
            "Back up now"
        },
    )
    .disabled(now_disabled)
    .on_press(|s: &mut AppState| s.wp4_run_backup(BackupOp::Now));

    let export_btn = Btn::secondary(
        "set-backup-export",
        if busy == Some(BackupOp::Export) {
            "Exporting…"
        } else {
            "Export backup"
        },
    )
    .disabled(locked)
    .on_press(|s: &mut AppState| s.wp4_run_backup(BackupOp::Export));

    let import_ctrl = if s.wp4.backup_confirm_import {
        controls(vec![
            Btn::secondary("set-backup-import-cancel", "Cancel")
                .on_press(|s: &mut AppState| s.wp4.backup_confirm_import = false),
            Btn::danger("set-backup-import-confirm", "Replace data and restart?")
                .armed(true)
                .disabled(locked)
                .on_press(|s: &mut AppState| s.wp4_run_backup(BackupOp::Import)),
        ])
    } else {
        Btn::secondary(
            "set-backup-import",
            if busy == Some(BackupOp::Import) {
                "Importing…"
            } else {
                "Import backup"
            },
        )
        .disabled(locked)
        .on_press(|s: &mut AppState| s.wp4.backup_confirm_import = true)
    };

    let mut card = settings_card()
        .child(
            SetRow::new("Last backup")
                .key("general-last-backup")
                .error(failed(BackupOp::Now))
                .highlight(hi("general-last-backup"))
                .control(controls(vec![
                    text(last_label).font(type_small()).color(fg_muted()),
                    now_btn,
                ]))
                .build(),
        )
        .child(divider())
        .child(
            SetRow::new("Backup file")
                .key("general-backup-file")
                .error(failed(BackupOp::Export).or_else(|| failed(BackupOp::Import)))
                .highlight(hi("general-backup-file"))
                .control(controls(vec![export_btn, import_ctrl]))
                .build(),
        );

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
        card = card.child(divider()).child(card_note(line, FG));
    }
    if let Some(line) = held {
        card = card.child(divider()).child(card_note(line, FG));
    } else if let Some(out) = s.wp4.backup_outcome.as_ref().filter(|o| o.ok) {
        card = card
            .child(divider())
            .child(card_note(out.text.clone(), fg_muted()));
    }

    Group::card("Backups", None, card)
}

pub fn privacy_section(s: &AppState) -> Group {
    let hi = |id: &str| s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id);
    let viewing = s.wp4.privacy_viewing;

    let mut card = settings_card().child(
        SetRow::new("What's sent")
            .key("about-privacy-sent")
            .highlight(hi("about-privacy-sent"))
            .control(
                Btn::secondary(
                    "set-privacy-view",
                    if viewing {
                        "Hide what’s sent"
                    } else {
                        "View what’s sent"
                    },
                )
                .on_press(|s: &mut AppState| s.wp4_toggle_privacy_sent()),
            )
            .build(),
    );

    if viewing {
        let body = if s.wp4.privacy_failed {
            text("Exo couldn’t read what was sent. Try again.")
                .font(type_small())
                .color(fg_muted())
                .wrap()
        } else {
            match s.wp4.privacy_payloads.as_ref() {
                None => text("Reading what was sent…")
                    .font(type_small())
                    .color(fg_muted()),
                Some(list) if list.is_empty() => text("Nothing has been sent from this PC.")
                    .font(type_small())
                    .color(fg_muted()),
                Some(list) => {
                    let mut items = col().w_full().min_w(0.0).gap(8.0);
                    for (idx, payload) in list.iter().enumerate() {
                        items = items.child(
                            col()
                                .key(format!("privacy-payload-{idx}"))
                                .w_full()
                                .min_w(0.0)
                                .padding(10.0)
                                .radius(RADIUS_SMALL)
                                .fill(BG)
                                .border(1.0, card_border())
                                .child(
                                    text(payload.clone())
                                        .w_full()
                                        .font(type_small())
                                        .color(fg_muted())
                                        .wrap_anywhere(),
                                ),
                        );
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
                        .amoled_scroll_bar()
                }
            }
        };
        card = card.child(divider()).child(card_block(body));
    }

    let delete_ctrl = if s.wp4.privacy_confirming {
        controls(vec![
            Btn::secondary("set-privacy-cancel", "Cancel")
                .on_press(|s: &mut AppState| s.wp4.privacy_confirming = false),
            Btn::danger("set-privacy-delete-go", "Delete data")
                .armed(true)
                .on_press(|s: &mut AppState| s.wp4_delete_telemetry_data()),
        ])
    } else {
        Btn::secondary("set-privacy-delete", "Delete data")
            .on_press(|s: &mut AppState| s.wp4.privacy_confirming = true)
    };

    card = card.child(divider()).child(
        SetRow::new("Delete data")
            .key("about-privacy-delete")
            .highlight(hi("about-privacy-delete"))
            .control(delete_ctrl)
            .build(),
    );

    if let Some(ref msg) = s.wp4.privacy_message {
        card = card
            .child(divider())
            .child(card_note(msg.clone(), fg_muted()));
    }

    Group::card("Privacy", None, card)
}
