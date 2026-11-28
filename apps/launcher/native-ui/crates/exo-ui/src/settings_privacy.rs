use crate::settings_shell::{
    Group, SetRow, card_block, card_note, controls, divider, set_btn, set_danger_btn, settings_card,
};
use crate::settings_state::{BackupOp, backup_day_label, today_utc_ymd};
use crate::state::AppState;
use exo_kit::{BG, FG, RADIUS_SMALL, fg_muted, glass_rim_bottom, glass_rim_top, type_small};
use rune::{Cursor, ScrollSpec, col, el, text};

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
    let mut now_btn = set_btn(
        "set-backup-now",
        if busy == Some(BackupOp::Now) {
            "Backing up…"
        } else {
            "Back up now"
        },
        None,
    )
    .disabled(now_disabled)
    .opacity(if now_disabled { 0.45 } else { 1.0 });
    if !now_disabled {
        now_btn = now_btn.on_press(|s: &mut AppState| s.wp4_run_backup(BackupOp::Now));
    }

    let mut export_btn = set_btn(
        "set-backup-export",
        if busy == Some(BackupOp::Export) {
            "Exporting…"
        } else {
            "Export"
        },
        None,
    )
    .disabled(locked)
    .opacity(if locked { 0.45 } else { 1.0 });
    if !locked {
        export_btn = export_btn.on_press(|s: &mut AppState| s.wp4_run_backup(BackupOp::Export));
    }

    let import_ctrl = if s.wp4.backup_confirm_import {
        controls(vec![
            set_btn("set-backup-import-cancel", "Cancel", None)
                .on_press(|s: &mut AppState| s.wp4.backup_confirm_import = false),
            set_danger_btn(
                "set-backup-import-confirm",
                "Replace what's here and restart?",
                None,
            )
            .on_press(|s: &mut AppState| s.wp4_run_backup(BackupOp::Import)),
        ])
    } else {
        let mut btn = set_btn(
            "set-backup-import",
            if busy == Some(BackupOp::Import) {
                "Importing…"
            } else {
                "Import"
            },
            None,
        )
        .disabled(locked)
        .opacity(if locked { 0.45 } else { 1.0 });
        if !locked {
            btn = btn.on_press(|s: &mut AppState| s.wp4.backup_confirm_import = true);
        }
        btn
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

    Group::card("Backups", None, card, 2)
}

pub fn privacy_section(s: &AppState) -> Group {
    let hi = |id: &str| s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id);
    let viewing = s.wp4.privacy_viewing;

    let mut card = settings_card().child(
        SetRow::new("What's sent")
            .key("about-privacy-sent")
            .highlight(hi("about-privacy-sent"))
            .control(
                set_btn(
                    "set-privacy-view",
                    if viewing { "Hide" } else { "View" },
                    None,
                )
                .on_press(|s: &mut AppState| s.wp4_toggle_privacy_sent()),
            )
            .build(),
    );

    if viewing {
        let body = if s.wp4.privacy_failed {
            text("What was sent could not be read.")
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
                    let mut items = col().w_full().gap(8.0);
                    for (idx, payload) in list.iter().enumerate() {
                        items = items.child(
                            el().key(format!("privacy-payload-{idx}"))
                                .w_full()
                                .padding(10.0)
                                .radius(RADIUS_SMALL)
                                .fill(BG)
                                .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
                                .child(
                                    text(payload.clone())
                                        .font(type_small())
                                        .color(fg_muted())
                                        .wrap(),
                                ),
                        );
                    }
                    col()
                        .key("privacy-payloads-scroll")
                        .w_full()
                        .max_h(240.0)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(items)
                }
            }
        };
        card = card.child(divider()).child(card_block(body));
    }

    let delete_ctrl = if s.wp4.privacy_confirming {
        controls(vec![
            set_btn("set-privacy-cancel", "Cancel", None)
                .on_press(|s: &mut AppState| s.wp4.privacy_confirming = false),
            set_danger_btn("set-privacy-delete-go", "Delete", None)
                .on_press(|s: &mut AppState| s.wp4_delete_telemetry_data()),
        ])
    } else {
        set_btn("set-privacy-delete", "Delete", None)
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut AppState| s.wp4.privacy_confirming = true)
    };

    card = card.child(divider()).child(
        SetRow::new("Delete my data")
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

    Group::card("Privacy", None, card, 2)
}
