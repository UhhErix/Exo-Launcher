use crate::settings_state::{
    MAX_REPORT_CONTACT, MAX_REPORT_MESSAGE, ReportPhase, bug_report_url, build_report_payload,
};
use crate::state::AppState;
use exo_kit::IdlePlaceholder;
use exo_kit::{
    ACTION_GAP, Btn, CONTROL_H_COMPACT, DISABLED_ALPHA, ExoScrollBar, FG, HOVER_MARK_W,
    MOTION_FAST, MOTION_STANDARD, PAGE_X, PRIMARY_FG, RADIUS_PILL, SHEET_BODY_PAD_Y, SHEET_HEAD_X,
    SHEET_PAD, SHEET_W, SPACE_4, SPACE_8, SPACE_12, SPACE_16, Switch, TOP_BAR_H, TRANSPARENT, bad,
    close_group, compact_scroll_fade, divider, fg_secondary, fg_tertiary, focus_rings,
    hover_mark_anim, hover_mark_in, icon_check, modal_host, motion_reduced, pressed_ink,
    reduced_fade_transition, scaled, sheet_header, text_field_for, type_body, type_control,
    type_detail, type_mono, type_row_title,
};
use rune::{
    Cursor, El, Key, ScrollSpec, SpringPair, Transition, col, edit_access, row, text, text_input,
};

fn report_modal_bounds(s: &AppState) -> (f32, f32) {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * PAGE_X).max(320.0)
    } else {
        f32::MAX
    };
    let h_room = if s.chrome.window_height > 0.0 {
        (s.chrome.window_height - TOP_BAR_H - 2.0 * PAGE_X).max(260.0)
    } else {
        f32::MAX
    };
    (scaled(SHEET_W).min(w_room), scaled(720.0).min(h_room))
}

pub fn layers(s: &AppState) -> Vec<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let sent = matches!(s.wp4.report_phase, ReportPhase::Sent(_));
    let sending = matches!(s.wp4.report_phase, ReportPhase::Sending);
    let version = s.settings.app_version.as_deref().or_else(|| {
        s.pc.update_check
            .as_ref()
            .and_then(|u| u.current.as_deref())
    });

    let payload_ready = build_report_payload(
        &s.wp4.report_message.text,
        s.wp4.report_attach_logs,
        &s.wp4.report_contact.text,
        s.wp4.report_excerpt.as_deref(),
    )
    .is_some();
    let can_send = payload_ready
        && !sent
        && !sending
        && (!s.wp4.report_attach_logs || s.wp4.report_excerpt.is_some());

    let msg_input = text_input(&s.wp4.report_message, type_body())
        .key("report-message-input")
        .label("What happened?")
        .autofocus()
        .w_full()
        .min_h(scaled(112.0))
        .color(FG)
        .placeholder_when_idle(
            &s.wp4.report_message,
            "What you did, what you expected and what happened instead",
            fg_secondary(),
        )
        .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.report_message))
        .on_input_change(|s: &mut AppState, _| {
            if s.wp4.report_message.text.chars().count() > MAX_REPORT_MESSAGE {
                s.wp4.report_message.text = s
                    .wp4
                    .report_message
                    .text
                    .chars()
                    .take(MAX_REPORT_MESSAGE)
                    .collect();
                s.wp4.report_message.sync_invariants();
            }
        })
        .on_input_key(|s: &mut AppState, ev, _| {
            if ev.key == Key::Escape {
                s.wp4_close_report();
                return true;
            }
            false
        });

    let msg_box = text_field_for::<AppState>("report-message-input", msg_input.py(SPACE_4));

    let attach = s.wp4.report_attach_logs;
    let showing = s.wp4.report_showing_excerpt;
    let toggle_label = if showing {
        "Hide what’s sent"
    } else {
        "Show what’s sent"
    };
    let toggle = {
        let base = row()
            .key("report-toggle-preview")
            .role("button")
            .label(toggle_label)
            .expanded(showing && attach)
            .disabled(!attach)
            .min_h(CONTROL_H_COMPACT)
            .pr(SPACE_8)
            .center_y()
            .radius(RADIUS_PILL)
            .focusable(attach)
            .cursor(if attach {
                Cursor::Pointer
            } else {
                Cursor::NotAllowed
            })
            .opacity(if attach { 1.0 } else { DISABLED_ALPHA })
            .child(
                text(toggle_label)
                    .key("report-toggle-preview-label")
                    .font(type_control())
                    .color(if attach { FG } else { fg_tertiary() }),
            );
        if attach {
            let (enter, exit) = hover_mark_anim();
            focus_rings(
                base.hit()
                    .press_on_down()
                    .hover_group_pointer()
                    .hover(TRANSPARENT)
                    .press(TRANSPARENT)
                    .press_color(pressed_ink())
                    .hover_motion(enter, exit)
                    .press_motion(enter, exit)
                    .motion(MOTION_FAST)
                    .child(hover_mark_in(HOVER_MARK_W, 2.0, FG))
                    .on_press(|s: &mut AppState| {
                        if s.wp4.report_attach_logs {
                            s.wp4.report_showing_excerpt = !s.wp4.report_showing_excerpt;
                        }
                    }),
                RADIUS_PILL,
            )
        } else {
            base
        }
    };
    let attach_row = col()
        .w_full()
        .gap(SPACE_4)
        .child(
            row()
                .key("report-attach-row")
                .w_full()
                .justify_between()
                .center_y()
                .gap(SPACE_12)
                .child(
                    text("Attach logs")
                        .key("report-attach-label")
                        .font(type_row_title())
                        .color(FG),
                )
                .child(
                    Switch::new("report-attach-logs", "Attach logs", attach)
                        .disabled(sent)
                        .on_press(move |s: &mut AppState| {
                            s.wp4.report_attach_logs = !attach;
                            if !s.wp4.report_attach_logs {
                                s.wp4.report_showing_excerpt = false;
                            }
                        }),
                ),
        )
        .child(
            row()
                .key("report-show-logs-row")
                .w_full()
                .items_start()
                .child(toggle),
        );

    let contact_input = text_input(&s.wp4.report_contact, type_body())
        .key("report-contact-input")
        .label("Contact (optional)")
        .w_full()
        .single_line()
        .color(FG)
        .placeholder_when_idle(
            &s.wp4.report_contact,
            "An email or a name, if you’d like a reply",
            fg_secondary(),
        )
        .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.report_contact))
        .on_input_change(|s: &mut AppState, _| {
            if s.wp4.report_contact.text.chars().count() > MAX_REPORT_CONTACT {
                s.wp4.report_contact.text = s
                    .wp4
                    .report_contact
                    .text
                    .chars()
                    .take(MAX_REPORT_CONTACT)
                    .collect();
                s.wp4.report_contact.sync_invariants();
            }
        });

    let mut content = vec![
        col()
            .w_full()
            .gap(SPACE_8)
            .child(text("What happened?").font(type_row_title()).color(FG))
            .child(msg_box),
        attach_row,
    ];

    if showing && attach {
        let preview_text = match s.wp4.report_excerpt.as_deref() {
            None => "Reading the log…",
            Some("") => "Nothing in Exo’s log to attach.",
            Some(ex) => ex,
        };
        let preview_transition = if motion_reduced() {
            reduced_fade_transition()
        } else {
            Transition::asymmetric(
                Transition::offset(0.0, -4.0).combined(Transition::opacity()),
                Transition::opacity(),
            )
            .springs(SpringPair::new(MOTION_STANDARD, MOTION_FAST))
        };
        content.push(
            col()
                .key("report-log-preview")
                .w_full()
                .transition(preview_transition)
                .child(divider())
                .child(
                    col()
                        .key("report-log-scroll")
                        .w_full()
                        .max_h(160.0)
                        .py(SPACE_8)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .scroll_fade(compact_scroll_fade())
                        .child(
                            text(preview_text.to_string())
                                .font(type_mono())
                                .color(fg_secondary())
                                .w_full()
                                .pr(SPACE_16)
                                .wrap_anywhere(),
                        )
                        .exo_scroll_bar(),
                )
                .child(divider()),
        );
    }

    content.push(
        col()
            .w_full()
            .gap(SPACE_8)
            .child(text("Contact (optional)").font(type_row_title()).color(FG))
            .child(text_field_for::<AppState>(
                "report-contact-input",
                contact_input,
            )),
    );
    content.push(
        text("Send goes privately to Exo’s team. Open on GitHub posts in public, without logs.")
            .font(type_detail())
            .color(fg_tertiary())
            .w_full()
            .wrap(),
    );

    if let Some(ref err) = s.wp4.report_error {
        content.push(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let gh_url = bug_report_url(version, &s.wp4.report_message.text);
    let github_btn = Btn::quiet("report-github", "Open on GitHub")
        .on_press(move |s: &mut AppState| s.wp4_open_url(&gh_url));

    let cancel_btn = Btn::quiet(
        "report-cancel",
        if sent { "Close report" } else { "Cancel" },
    )
    .on_press(|s: &mut AppState| s.wp4_close_report());

    let send_btn = match &s.wp4.report_phase {
        ReportPhase::Sent(words) => Btn::primary("report-send", words)
            .icon(icon_check(16.0, PRIMARY_FG))
            .disabled(true)
            .build(),
        ReportPhase::Sending => Btn::primary("report-send", "Sending…").busy(true).build(),
        ReportPhase::Editing => Btn::primary("report-send", "Send report")
            .disabled(!can_send)
            .on_press(|s: &mut AppState| s.wp4_send_report()),
    };

    let footer = row()
        .w_full()
        .px(SHEET_PAD)
        .pt(SPACE_16)
        .pb(SHEET_PAD)
        .justify_between()
        .center_y()
        .gap(ACTION_GAP)
        .child(github_btn)
        .child(
            row()
                .gap(ACTION_GAP)
                .center_y()
                .child(cancel_btn)
                .child(send_btn),
        );

    let (card_w, card_max_h) = report_modal_bounds(s);
    vec![
        modal_host("report-problem-modal", |s: &mut AppState| {
            s.wp4_close_report()
        })
        .label("Report a problem")
        .width(card_w)
        .max_h(card_max_h)
        .header(sheet_header(
            "Report a problem",
            None,
            vec![close_group(
                "report-close",
                "Close dialog",
                |s: &mut AppState| s.wp4_close_report(),
            )],
        ))
        .footer(footer)
        .body_padding(SHEET_HEAD_X, SHEET_BODY_PAD_Y)
        .body_gap(SPACE_16)
        .children(content)
        .build(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_dialog_separates_attach_logs_switch_row_from_show_whats_sent_button() {
        let mut s = AppState::with_demo_games();
        s.wp4_open_report();
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1440.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (attach_rect, _) = rt
            .presented("report-attach-row")
            .expect("report-attach-row");
        let (switch_rect, _) = rt
            .presented("report-attach-logs")
            .expect("report-attach-logs");
        let (show_row_rect, _) = rt
            .presented("report-show-logs-row")
            .expect("report-show-logs-row");
        let (show_btn_rect, _) = rt
            .presented("report-toggle-preview")
            .expect("report-toggle-preview");
        let (attach_label_rect, _) = rt
            .presented("report-attach-label")
            .expect("report-attach-label");
        let (show_label_rect, _) = rt
            .presented("report-toggle-preview-label")
            .expect("report-toggle-preview-label");

        assert!(
            switch_rect[1] >= attach_rect[1] - 1.0
                && switch_rect[1] + switch_rect[3] <= attach_rect[1] + attach_rect[3] + 1.0,
            "Attach logs switch must sit inside the Attach logs row"
        );
        assert!(
            show_row_rect[1] >= attach_rect[1] + attach_rect[3] - 1.0,
            "Show what's sent must sit on its own row below Attach logs: attach={attach_rect:?}, show={show_row_rect:?}"
        );
        assert!(
            show_btn_rect[1] >= attach_rect[1] + attach_rect[3] - 1.0,
            "Show what's sent button must sit below Attach logs: attach={attach_rect:?}, btn={show_btn_rect:?}"
        );
        assert!(
            (show_label_rect[0] - attach_label_rect[0]).abs() < 1.0,
            "Show what's sent text must align left with Attach logs: attach={attach_label_rect:?}, show={show_label_rect:?}"
        );
    }
}
