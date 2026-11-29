use crate::settings_state::{
    MAX_REPORT_CONTACT, MAX_REPORT_MESSAGE, ReportPhase, bug_report_url, build_report_payload,
};
use crate::state::AppState;
use exo_kit::{
    BG, Btn, DISABLED_ALPHA, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn, PAGE_GUTTER,
    PRIMARY_FG, RADIUS_SMALL, SPRING_BASE, SPRING_QUICK, TITLEBAR_HEIGHT, bad, fg_muted,
    focus_ring_color, glass_panel, glass_rim_bottom, glass_rim_top, glass_still_control_fill,
    hairline, icon_check, icon_close, modal_card_transition, scaled, scrim_fill, switch_pill,
    type_body, type_control, type_mono, type_small, type_title,
};
use rune::{
    Cursor, El, Key, ScrollFade, ScrollSpec, SpringPair, Transition, col, edit_access, el, row,
    text, text_input,
};

fn report_modal_bounds(s: &AppState) -> (f32, f32) {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * PAGE_GUTTER).max(320.0)
    } else {
        f32::MAX
    };
    let h_room = if s.chrome.window_height > 0.0 {
        (s.chrome.window_height - TITLEBAR_HEIGHT - 2.0 * PAGE_GUTTER).max(260.0)
    } else {
        f32::MAX
    };
    (scaled(560.0).min(w_room), scaled(720.0).min(h_room))
}

pub fn layers(s: &AppState) -> Vec<El> {
    let sent = matches!(s.wp4.report_phase, ReportPhase::Sent(_));
    let sending = matches!(s.wp4.report_phase, ReportPhase::Sending);
    let version = s.settings.app_version.as_deref().or_else(|| {
        s.pc.system_about
            .as_ref()
            .and_then(|a| a.version.as_deref())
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
        .placeholder(
            "What you did, what you expected and what happened instead",
            fg_muted(),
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

    let msg_box = col()
        .w_full()
        .px(12.0)
        .py(10.0)
        .cursor(Cursor::Text)
        .radius(RADIUS_SMALL)
        .fill(glass_still_control_fill())
        .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
        .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .child(msg_input);

    let attach = s.wp4.report_attach_logs;
    let showing = s.wp4.report_showing_excerpt;
    let toggle_label = if showing {
        "Hide what’s sent"
    } else {
        "Show what’s sent"
    };
    let toggle_link = {
        let base = row()
            .key("report-toggle-preview")
            .role("button")
            .label(toggle_label)
            .h(exo_kit::BTN_H_COMPACT)
            .pl(0.0)
            .pr(8.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .focusable(attach)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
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
                    .color(fg_muted()),
            );
        if attach {
            base.hit()
                .press_on_down()
                .press_scale(exo_kit::PRESS_SCALE)
                .hover(exo_kit::hover_fill())
                .press(exo_kit::pressed_fill())
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .motion(SPRING_QUICK)
                .on_press(|s: &mut AppState| {
                    if s.wp4.report_attach_logs {
                        s.wp4.report_showing_excerpt = !s.wp4.report_showing_excerpt;
                    }
                })
        } else {
            base
        }
    };

    let attach_switch = {
        let sw = switch_pill("report-attach-logs", "Attach logs", attach)
            .disabled(sent)
            .focusable(!sent)
            .cursor(if sent {
                Cursor::NotAllowed
            } else {
                Cursor::Pointer
            })
            .opacity(if sent { DISABLED_ALPHA } else { 1.0 });
        if sent {
            sw
        } else {
            sw.on_press(move |s: &mut AppState| {
                s.wp4.report_attach_logs = !attach;
                if !s.wp4.report_attach_logs {
                    s.wp4.report_showing_excerpt = false;
                }
            })
        }
    };

    let attach_row = col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .key("report-attach-row")
                .w_full()
                .justify_between()
                .center_y()
                .gap(12.0)
                .child(
                    text("Attach logs")
                        .key("report-attach-label")
                        .font(type_control())
                        .color(FG),
                )
                .child(attach_switch),
        )
        .child(
            row()
                .key("report-show-logs-row")
                .w_full()
                .items_start()
                .child(toggle_link),
        );

    let contact_input = text_input(&s.wp4.report_contact, type_body())
        .key("report-contact-input")
        .label("Contact (optional)")
        .w_full()
        .single_line()
        .color(FG)
        .placeholder("An email or a name, if you’d like a reply", fg_muted())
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

    let contact_box = row()
        .w_full()
        .h(38.0)
        .px(12.0)
        .center_y()
        .cursor(Cursor::Text)
        .radius(RADIUS_SMALL)
        .fill(glass_still_control_fill())
        .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
        .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .child(contact_input);

    let (card_w, card_max_h) = report_modal_bounds(s);
    let content_max_h = (card_max_h - 68.0).max(160.0);

    let mut content = col()
        .key("report-content-scroll")
        .w_full()
        .min_h(0.0)
        .max_h(content_max_h)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(20.0)))
        .px(22.0)
        .py(20.0)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(12.0)
                .child(text("Report a problem").font(type_title()).color(FG))
                .child(
                    IconBtn::quiet("report-close", "Close", icon_close(15.0, fg_muted()))
                        .compact()
                        .on_press(|s: &mut AppState| s.wp4_close_report()),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(text("What happened?").font(type_control()).color(FG))
                .child(msg_box),
        )
        .child(attach_row);

    if showing && attach {
        let preview_text = match s.wp4.report_excerpt.as_deref() {
            None => "Reading the log…",
            Some("") => "Nothing in Exo’s log to attach.",
            Some(ex) => ex,
        };
        let preview_transition = Transition::asymmetric(
            Transition::offset(0.0, -4.0).combined(Transition::opacity()),
            Transition::opacity(),
        )
        .springs(SpringPair::new(SPRING_BASE, SPRING_QUICK));
        content = content.child(
            col()
                .key("report-log-preview")
                .w_full()
                .max_h(160.0)
                .padding(10.0)
                .radius(RADIUS_SMALL)
                .continuous_corners()
                .fill(BG)
                .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
                .transition(preview_transition)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(ScrollFade::strength(10.0).with_end(ScrollFade::strength(14.0)))
                .child(
                    text(preview_text.to_string())
                        .font(type_mono())
                        .color(fg_muted())
                        .wrap(),
                ),
        );
    }

    content = content
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(text("Contact (optional)").font(type_control()).color(FG))
                .child(contact_box),
        )
        .child(
            text(
                "Send goes privately to Exo’s team. Open on GitHub posts in public, without logs.",
            )
            .font(type_small())
            .color(fg_muted())
            .wrap(),
        );

    if let Some(ref err) = s.wp4.report_error {
        content = content.child(text(err.clone()).font(type_small()).color(bad()).wrap());
    }

    let gh_url = bug_report_url(version, &s.wp4.report_message.text);
    let github_btn = Btn::secondary("report-github", "Open on GitHub")
        .on_press(move |s: &mut AppState| s.wp4_open_url(&gh_url));

    let cancel_btn = Btn::secondary("report-cancel", if sent { "Done" } else { "Cancel" })
        .on_press(|s: &mut AppState| s.wp4_close_report());

    let send_btn = match &s.wp4.report_phase {
        ReportPhase::Sent(words) => Btn::primary("report-send", words)
            .icon(icon_check(14.0, PRIMARY_FG))
            .disabled(true)
            .build(),
        ReportPhase::Sending => Btn::primary("report-send", "Sending…").busy(true).build(),
        ReportPhase::Editing => Btn::primary("report-send", "Send")
            .disabled(!can_send)
            .on_press(|s: &mut AppState| s.wp4_send_report()),
    };

    let footer = row()
        .w_full()
        .px(22.0)
        .py(14.0)
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(github_btn)
        .child(row().gap(8.0).center_y().child(cancel_btn).child(send_btn));

    let card = glass_panel("report-problem-modal", card_w)
        .max_h(card_max_h)
        .role("dialog")
        .label("Report a problem")
        .motion(SPRING_BASE)
        .transition(modal_card_transition())
        .modal(true, |s: &mut AppState| s.wp4_close_report())
        .modal_live(["top-bar"])
        .modal_scrim(scrim_fill())
        .child(content)
        .child(el().w_full().h(1.0).fill(hairline()))
        .child(footer);

    let host = col()
        .key("report-modal-host")
        .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
        .padding(PAGE_GUTTER)
        .center()
        .transition(Transition::none())
        .child(card);

    vec![host]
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
