use crate::settings_shell::{Group, SetRow, divider, settings_card, text_field};
use crate::settings_state::{
    AccountScreen, AccountSecurityForm, AccountSignedOutMode, RECOVERY_CODE_LENGTH,
    account_session_label, format_unix_timestamp, held_sentences, normalize_recovery_code,
    recovery_code_confirmed,
};
use crate::state::AppState;
use exo_kit::{
    BG, Btn, FG, MOTION_IN, MOTION_OUT, RADIUS_SMALL, SETTINGS_ROW_PAD_X, SETTINGS_ROW_PAD_Y, bad,
    exo_mark, fg_secondary, floating_panel, hover_fill, modal_card_transition,
    modal_scrim_transition, pressed_fill, scrim_fill, type_body, type_control, type_detail,
    type_section, type_title,
};
use rune::{El, PasswordInput, col, edit_access, el, row, text, text_input};

fn link_btn(
    key: &'static str,
    label: &'static str,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Btn::plain(key, label).compact().on_press(on_press)
}

fn password_reveal_btn(revealed: bool) -> El {
    row()
        .min_h(24.0)
        .px(6.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .child(
            text(if revealed {
                "Hide password"
            } else {
                "Show password"
            })
            .font(type_detail())
            .color(fg_secondary()),
        )
}

fn set_row(
    key: &str,
    title: &str,
    detail: Option<&str>,
    error: Option<&str>,
    highlight: bool,
    control: El,
) -> El {
    SetRow::new(title)
        .key(key)
        .detail(detail)
        .error(error)
        .highlight(highlight)
        .control(control)
        .build()
}
pub fn recovery_code_view(s: &AppState, code: &str, for_settings: bool) -> El {
    let typed = &s.wp4.account_recovery_typed.text;
    let norm_len = normalize_recovery_code(typed).len();
    let confirmed = recovery_code_confirmed(typed, code);
    let finishing = s.wp4.account_recovery_finishing;
    let code_copy = code.to_string();
    let code_save = code.to_string();

    let mut groups = row().w_full().gap(8.0).flex_wrap();
    for (idx, group) in code.split('-').enumerate() {
        groups = groups.child(
            el().key(format!("recovery-grp-{idx}"))
                .px(10.0)
                .py(6.0)
                .radius(RADIUS_SMALL)
                .fill(BG)
                .child(text(group.to_string()).font(type_section()).color(FG)),
        );
    }

    let copy_btn = Btn::quiet("recovery-copy", "Copy").on_press_tx(move |s: &mut AppState, tx| {
        tx.copy(code_copy.clone());
        s.wp4.account_recovery_note = Some("Copied.".into());
    });
    let save_btn = Btn::quiet("recovery-save", "Save as text file")
        .on_press(move |s: &mut AppState| s.wp4_save_recovery_code_file(code_save.clone()));

    let confirm_input = text_field(
        text_input(&s.wp4.account_recovery_typed, type_body())
            .key("recovery-confirm-input")
            .label("Type the code to confirm")
            .w_full()
            .single_line()
            .color(FG)
            .placeholder("Type the recovery code", fg_secondary())
            .on_edit(edit_access(|s: &mut AppState| {
                &mut s.wp4.account_recovery_typed
            }))
            .on_submit(move |s: &mut AppState, _| s.wp4_confirm_recovery_code(for_settings)),
    );

    let can_finish = confirmed && !finishing;
    let finish_btn = Btn::primary(
        "recovery-continue",
        if s.wp4.account_recovery_failed {
            "Try again"
        } else {
            "Continue"
        },
    )
    .disabled(!can_finish)
    .on_press(move |s: &mut AppState| s.wp4_confirm_recovery_code(for_settings));

    let mut out = col()
        .w_full()
        .gap(12.0)
        .child(
            text("Save your recovery code")
                .font(type_section())
                .color(FG),
        )
        .child(
            text("This is the only way back in if you forget your password. Exo doesn’t keep it, and you won’t see it again.")
                .font(type_detail())
                .color(fg_secondary())
                .wrap(),
        )
        .child(groups)
        .child(row().gap(8.0).center_y().child(copy_btn).child(save_btn));

    if let Some(ref note) = s.wp4.account_recovery_note {
        out = out.child(text(note.clone()).font(type_detail()).color(fg_secondary()));
    }

    out = out
        .child(
            text("Type the code to confirm")
                .font(type_control())
                .color(FG),
        )
        .child(confirm_input)
        .child(
            text(format!(
                "{norm_len}/{RECOVERY_CODE_LENGTH} characters. Dashes and spaces don’t matter."
            ))
            .font(type_detail())
            .color(fg_secondary()),
        );

    if s.wp4.account_recovery_failed {
        out = out.child(
            text("That didn’t go through. Try again.")
                .font(type_detail())
                .color(bad()),
        );
    }

    out.child(row().w_full().justify_end().child(finish_btn))
}

pub fn account_section(s: &AppState) -> Vec<Group> {
    if let Some(ref code) = s.wp4.account_recovery_code {
        return vec![Group::card(
            "Account",
            None,
            settings_card()
                .padding(SETTINGS_ROW_PAD_X)
                .child(recovery_code_view(s, code, true)),
        )];
    }

    let Some(ref overview) = s.wp4.account_overview else {
        return vec![signed_out_section(s)];
    };

    if !overview.signed_in {
        return vec![signed_out_section(s)];
    }

    let hi = |id: &str| s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id);
    let email_label = overview.email.as_deref().unwrap_or("Exo account");

    let sign_out_ctrl = if s.wp4.account_sign_out_confirm {
        row()
            .gap(8.0)
            .center_y()
            .child(
                Btn::quiet("set-acct-keep", "Keep this PC signed in")
                    .on_press(|s: &mut AppState| s.wp4.account_sign_out_confirm = false),
            )
            .child(
                Btn::primary("set-acct-signout-go", "Sign out")
                    .on_press(|s: &mut AppState| s.wp4_account_sign_out()),
            )
    } else {
        Btn::quiet("set-acct-signout", "Sign out")
            .on_press(|s: &mut AppState| s.wp4.account_sign_out_confirm = true)
    };

    let mut acct_card = settings_card().child(set_row(
        "about-account-email",
        email_label,
        None,
        None,
        false,
        sign_out_ctrl,
    ));

    let sync_problem = if overview.sync.signed_out {
        Some("Your session ended. Sign in again to keep syncing.")
    } else if overview.sync.push_stopped {
        Some("Your sync storage is full. Your data stays on this PC.")
    } else {
        None
    };

    if let Some(prob) = sync_problem {
        acct_card = acct_card.child(divider()).child(set_row(
            "about-account-sync",
            "Sync",
            Some(prob),
            s.wp4.account_sync_error.as_deref(),
            hi("about-account-sync"),
            Btn::quiet("set-acct-sync-now", "Sync now")
                .on_press(|s: &mut AppState| s.wp4_account_sync_now()),
        ));
    }

    if !overview.sync.held.is_empty() {
        let held_detail = held_sentences(&overview.sync.held).join(" ");
        acct_card = acct_card.child(divider()).child(set_row(
            "about-account-held",
            &format!("Held on this PC · {}", overview.sync.held.len()),
            Some(&held_detail),
            None,
            false,
            el(),
        ));
    }

    let sec_form = s.wp4.account_security_form;
    let mut sec_card = settings_card().child(set_row(
        "about-account-password",
        "Change password",
        None,
        None,
        hi("about-account-password"),
        Btn::quiet(
            "set-acct-pass-toggle",
            if sec_form == AccountSecurityForm::Password {
                "Cancel"
            } else {
                "Change"
            },
        )
        .on_press(move |s: &mut AppState| {
            s.wp4.account_security_error = None;
            s.wp4.account_security_form = if sec_form == AccountSecurityForm::Password {
                AccountSecurityForm::None
            } else {
                AccountSecurityForm::Password
            };
        }),
    ));

    if sec_form == AccountSecurityForm::Password {
        let can_submit = !s.wp4.account_current_pass.text.is_empty()
            && !s.wp4.account_new_pass.text.is_empty()
            && !s.wp4.account_security_busy;
        let submit_btn = Btn::primary("set-acct-pass-submit", "Change password")
            .disabled(!can_submit)
            .on_press(|s: &mut AppState| s.wp4_account_change_password());
        let mut form = col()
            .w_full()
            .px(SETTINGS_ROW_PAD_X)
            .pb(SETTINGS_ROW_PAD_Y + 4.0)
            .gap(10.0)
            .child(
                text("Current password")
                    .font(type_detail())
                    .color(fg_secondary()),
            )
            .child(text_field(
                PasswordInput::new(&s.wp4.account_current_pass, type_body())
                    .key("set-acct-cur-pass")
                    .label("Current password")
                    .color(FG)
                    .disabled(s.wp4.account_security_busy)
                    .on_edit(|s: &mut AppState| &mut s.wp4.account_current_pass)
                    .build()
                    .w_full(),
            ))
            .child(
                text("New password")
                    .font(type_detail())
                    .color(fg_secondary()),
            )
            .child(text_field(
                PasswordInput::new(&s.wp4.account_new_pass, type_body())
                    .key("set-acct-new-pass")
                    .label("New password")
                    .color(FG)
                    .placeholder("At least 12 characters", fg_secondary())
                    .disabled(s.wp4.account_security_busy)
                    .on_edit(|s: &mut AppState| &mut s.wp4.account_new_pass)
                    .on_submit(|s: &mut AppState, _| s.wp4_account_change_password())
                    .build()
                    .w_full(),
            ));
        if let Some(ref err) = s.wp4.account_security_error {
            form = form.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
        }
        sec_card = sec_card.child(form.child(row().justify_end().child(submit_btn)));
    }

    if let Some(ref pk) = s.wp4.account_passkeys
        && pk.supported
    {
        let pk_detail = if pk.passkeys.is_empty() {
            "Optional Windows Hello or security key sign-in. Password and recovery code always stay active.".to_string()
        } else {
            format!(
                "{} passkey{} registered. Password and recovery code always stay active.",
                pk.passkeys.len(),
                if pk.passkeys.len() == 1 { "" } else { "s" }
            )
        };
        let add_btn = Btn::quiet(
            "set-acct-passkey-add",
            if s.wp4.account_passkey_reauth_needed {
                "Confirm and add"
            } else {
                "Add passkey"
            },
        )
        .disabled(s.wp4.account_passkey_busy)
        .on_press(|s: &mut AppState| s.wp4_account_passkey_register());
        sec_card = sec_card.child(divider()).child(set_row(
            "about-account-passkeys",
            "Passkeys",
            Some(s.wp4.account_passkey_note.as_deref().unwrap_or(&pk_detail)),
            s.wp4.account_passkey_error.as_deref(),
            hi("about-account-passkeys"),
            add_btn,
        ));
        if s.wp4.account_passkey_reauth_needed {
            sec_card = sec_card.child(
                col()
                    .w_full()
                    .px(SETTINGS_ROW_PAD_X)
                    .pb(SETTINGS_ROW_PAD_Y + 4.0)
                    .gap(6.0)
                    .child(
                        text("Confirm account password")
                            .font(type_detail())
                            .color(fg_secondary()),
                    )
                    .child(text_field(
                        PasswordInput::new(&s.wp4.account_passkey_reauth_pw, type_body())
                            .key("set-acct-passkey-reauth-pw")
                            .label("Account password")
                            .color(FG)
                            .disabled(s.wp4.account_passkey_busy)
                            .on_edit(|s: &mut AppState| &mut s.wp4.account_passkey_reauth_pw)
                            .on_submit(|s: &mut AppState, _| s.wp4_account_passkey_register())
                            .build()
                            .w_full(),
                    )),
            );
        }
        for item in &pk.passkeys {
            let pid = item.id.clone();
            let used = if item.last_used > 0 {
                format!("Last used {}", format_unix_timestamp(item.last_used))
            } else {
                "Added".to_string()
            };
            let warn = if item.flagged {
                Some(
                    "Unusual sign-in activity detected. Replace this passkey if you don’t recognize it.",
                )
            } else {
                None
            };
            sec_card = sec_card.child(divider()).child(set_row(
                &format!("about-account-passkey-{}", item.id),
                if item.label.is_empty() {
                    "Windows passkey"
                } else {
                    &item.label
                },
                Some(&used),
                warn,
                false,
                Btn::quiet("set-acct-passkey-remove", "Remove passkey")
                    .aria_label(format!(
                        "Remove passkey {}",
                        if item.label.is_empty() {
                            "Windows passkey"
                        } else {
                            item.label.as_str()
                        }
                    ))
                    .disabled(s.wp4.account_passkey_busy)
                    .on_press(move |s: &mut AppState| s.wp4_account_passkey_delete(pid.clone())),
            ));
        }
    }

    sec_card = sec_card.child(divider()).child(set_row(
        "about-account-recovery",
        "Replace recovery code",
        None,
        None,
        hi("about-account-recovery"),
        Btn::quiet(
            "set-acct-rec-toggle",
            if sec_form == AccountSecurityForm::Recovery {
                "Cancel"
            } else {
                "Replace"
            },
        )
        .on_press(move |s: &mut AppState| {
            s.wp4.account_security_error = None;
            s.wp4.account_security_form = if sec_form == AccountSecurityForm::Recovery {
                AccountSecurityForm::None
            } else {
                AccountSecurityForm::Recovery
            };
        }),
    ));

    if sec_form == AccountSecurityForm::Recovery {
        let can_submit = !s.wp4.account_code_pass.text.is_empty() && !s.wp4.account_security_busy;
        let submit_btn = Btn::primary("set-acct-rec-submit", "Make a new code")
            .disabled(!can_submit)
            .on_press(|s: &mut AppState| s.wp4_account_new_recovery_code());
        let mut form = col()
            .w_full()
            .px(SETTINGS_ROW_PAD_X)
            .pb(SETTINGS_ROW_PAD_Y + 4.0)
            .gap(10.0)
            .child(text("Password").font(type_detail()).color(fg_secondary()))
            .child(text_field(
                PasswordInput::new(&s.wp4.account_code_pass, type_body())
                    .key("set-acct-code-pass")
                    .label("Password")
                    .color(FG)
                    .disabled(s.wp4.account_security_busy)
                    .on_edit(|s: &mut AppState| &mut s.wp4.account_code_pass)
                    .on_submit(|s: &mut AppState, _| s.wp4_account_new_recovery_code())
                    .build()
                    .w_full(),
            ));
        if let Some(ref err) = s.wp4.account_security_error {
            form = form.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
        }
        sec_card = sec_card.child(form.child(row().justify_end().child(submit_btn)));
    }

    if let Some(ref note) = s.wp4.account_security_note {
        sec_card = sec_card.child(divider()).child(
            el().w_full()
                .px(SETTINGS_ROW_PAD_X)
                .py(SETTINGS_ROW_PAD_Y)
                .child(
                    text(note.clone())
                        .font(type_detail())
                        .color(fg_secondary())
                        .wrap(),
                ),
        );
    }

    let sessions_open = s.wp4.account_sessions_open;
    let mut sessions_card = settings_card().child(set_row(
        "about-account-sessions",
        "Signed-in PCs",
        None,
        None,
        hi("about-account-sessions"),
        Btn::quiet(
            "set-acct-sessions-toggle",
            if sessions_open {
                "Hide PCs"
            } else {
                "Show PCs"
            },
        )
        .on_press(|s: &mut AppState| {
            s.wp4.account_sessions_open = !s.wp4.account_sessions_open;
            s.wp4.account_sessions_note = None;
            s.wp4.account_session_confirm_remove = None;
            if s.wp4.account_sessions_open {
                s.wp4_load_account_sessions();
            }
        }),
    ));

    if sessions_open {
        let body = match s.wp4.account_sessions.as_ref() {
            None => el()
                .w_full()
                .px(SETTINGS_ROW_PAD_X)
                .pb(SETTINGS_ROW_PAD_Y + 4.0)
                .child(text("Loading…").font(type_detail()).color(fg_secondary())),
            Some(list) if list.is_empty() => el()
                .w_full()
                .px(SETTINGS_ROW_PAD_X)
                .pb(SETTINGS_ROW_PAD_Y + 4.0)
                .child(
                    text("No PCs are signed in.")
                        .font(type_detail())
                        .color(fg_secondary()),
                ),
            Some(list) => {
                let mut rows = col()
                    .w_full()
                    .px(SETTINGS_ROW_PAD_X)
                    .pb(SETTINGS_ROW_PAD_Y + 4.0)
                    .gap(8.0);
                for sess in list {
                    let dev = sess.device.clone();
                    let label = account_session_label(sess);
                    let used = format!("Last used {}", format_unix_timestamp(sess.last_used));
                    let mut r = row().w_full().justify_between().center_y().gap(12.0).child(
                        row()
                            .gap(12.0)
                            .center_y()
                            .child(text(label.clone()).font(type_body()).color(FG))
                            .child(text(used).font(type_detail()).color(fg_secondary())),
                    );
                    if !sess.this_pc {
                        let confirming =
                            s.wp4.account_session_confirm_remove.as_deref() == Some(dev.as_str());
                        let ctrl = if confirming {
                            row()
                                .gap(8.0)
                                .center_y()
                                .child(
                                    Btn::quiet(format!("set-acct-rev-cancel-{dev}"), "Cancel")
                                        .on_press(|s: &mut AppState| {
                                            s.wp4.account_session_confirm_remove = None
                                        }),
                                )
                                .child(
                                    Btn::destructive(
                                        format!("set-acct-rev-go-{dev}"),
                                        "Sign out PC?",
                                    )
                                    .aria_label(format!("Sign out {label}?"))
                                    .on_press(
                                        move |s: &mut AppState| {
                                            s.wp4_revoke_account_session(dev.clone())
                                        },
                                    ),
                                )
                        } else {
                            Btn::quiet(format!("set-acct-rev-{dev}"), "Sign out PC")
                                .aria_label(format!("Sign out {label}"))
                                .on_press(move |s: &mut AppState| {
                                    s.wp4.account_session_confirm_remove = Some(dev.clone())
                                })
                        };
                        r = r.child(ctrl);
                    }
                    rows = rows.child(r);
                }
                rows
            }
        };
        sessions_card = sessions_card.child(body);
    }

    if let Some(ref note) = s.wp4.account_sessions_note {
        sessions_card = sessions_card.child(divider()).child(
            el().w_full()
                .px(SETTINGS_ROW_PAD_X)
                .py(SETTINGS_ROW_PAD_Y)
                .child(
                    text(note.clone())
                        .font(type_detail())
                        .color(fg_secondary())
                        .wrap(),
                ),
        );
    }

    let del_open = s.wp4.account_delete_open;
    let mut data_card = settings_card()
        .child(set_row(
            "about-account-export",
            "Export data",
            s.wp4.account_export_note.as_deref(),
            None,
            hi("about-account-export"),
            Btn::quiet("set-acct-export", "Save a copy")
                .on_press(|s: &mut AppState| s.wp4_export_account_data()),
        ))
        .child(divider())
        .child(set_row(
            "about-account-delete",
            "Delete account",
            None,
            None,
            hi("about-account-delete"),
            Btn::destructive(
                "set-acct-delete-toggle",
                if del_open { "Cancel" } else { "Delete account" },
            )
            .on_press(|s: &mut AppState| {
                s.wp4.account_delete_open = !s.wp4.account_delete_open;
                s.wp4.account_delete_error = None;
            }),
        ));

    if del_open {
        let can_del = !s.wp4.account_delete_pass.text.is_empty() && !s.wp4.account_delete_busy;
        let del_btn = Btn::destructive("set-acct-delete-go", "Delete account")
            .disabled(!can_del)
            .on_press(|s: &mut AppState| s.wp4_delete_account());
        let mut form = col()
            .w_full()
            .px(SETTINGS_ROW_PAD_X)
            .pb(SETTINGS_ROW_PAD_Y + 4.0)
            .gap(10.0)
            .child(text("Password").font(type_detail()).color(fg_secondary()))
            .child(text_field(
                PasswordInput::new(&s.wp4.account_delete_pass, type_body())
                    .key("set-acct-del-pass")
                    .label("Password")
                    .color(FG)
                    .disabled(s.wp4.account_delete_busy)
                    .on_edit(|s: &mut AppState| &mut s.wp4.account_delete_pass)
                    .on_submit(|s: &mut AppState, _| s.wp4_delete_account())
                    .build()
                    .w_full(),
            ))
            .child(
                text("This deletes the account and every item synced to it. Your games, playtime and settings stay on this PC.")
                    .font(type_detail())
                    .color(fg_secondary())
                    .wrap(),
            );
        if let Some(ref err) = s.wp4.account_delete_error {
            form = form.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
        }
        data_card = data_card.child(form.child(row().justify_end().child(del_btn)));
    }

    vec![
        Group::card("Account", None, acct_card),
        Group::card("Security", None, sec_card),
        Group::card("Sessions", None, sessions_card),
        Group::card("Account data", None, data_card),
    ]
}

fn signed_out_section(s: &AppState) -> Group {
    let mode = s.wp4.account_signed_out_mode;
    let heading = match mode {
        AccountSignedOutMode::Create => "Create an Exo account",
        AccountSignedOutMode::Reset => "Reset password",
        AccountSignedOutMode::SignIn => "Sign in to Exo",
    };
    let submit_label = match mode {
        AccountSignedOutMode::Create => "Create account",
        AccountSignedOutMode::Reset => "Reset password",
        AccountSignedOutMode::SignIn => "Sign in",
    };
    let can_submit = !s.wp4.account_email.text.trim().is_empty()
        && !s.wp4.account_password.text.is_empty()
        && (mode != AccountSignedOutMode::Reset
            || !s.wp4.account_reset_code.text.trim().is_empty())
        && !s.wp4.account_form_busy;

    let mut form = col()
        .w_full()
        .padding(SETTINGS_ROW_PAD_X)
        .gap(10.0)
        .child(
            text(heading)
                .key(format!("set-label-{heading}"))
                .font(type_control())
                .color(FG),
        )
        .child(text("Email").font(type_detail()).color(fg_secondary()))
        .child(text_field(
            text_input(&s.wp4.account_email, type_body())
                .key("set-acct-email")
                .label("Email")
                .w_full()
                .single_line()
                .color(FG)
                .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.account_email)),
        ));

    if mode == AccountSignedOutMode::Reset {
        form = form
            .child(
                text("Recovery code")
                    .font(type_detail())
                    .color(fg_secondary()),
            )
            .child(text_field(
                text_input(&s.wp4.account_reset_code, type_body())
                    .key("set-acct-reset-code")
                    .label("Recovery code")
                    .w_full()
                    .single_line()
                    .color(FG)
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.wp4.account_reset_code
                    })),
            ));
    }

    let pass_placeholder = if mode == AccountSignedOutMode::SignIn {
        ""
    } else {
        "At least 12 characters"
    };
    let mut pass_input = PasswordInput::new(&s.wp4.account_password, type_body())
        .key("set-acct-pass")
        .label("Password")
        .color(FG)
        .placeholder(pass_placeholder, fg_secondary())
        .disabled(s.wp4.account_form_busy)
        .on_edit(|s: &mut AppState| &mut s.wp4.account_password)
        .on_submit(|s: &mut AppState, _| s.wp4_account_signed_out_submit());
    if mode == AccountSignedOutMode::SignIn {
        pass_input = pass_input
            .revealed(s.wp4.account_show_pass)
            .on_reveal_toggle(|s: &mut AppState, next, _| {
                s.wp4.account_show_pass = next;
                s.wp4.account_password.set_revealed(next);
            })
            .reveal_button(password_reveal_btn);
    }
    form = form
        .child(text("Password").font(type_detail()).color(fg_secondary()))
        .child(text_field(pass_input.build().w_full()));

    if let Some(ref err) = s.wp4.account_form_error {
        form = form.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
    }
    if s.wp4.account_form_offline {
        form = form.child(
            text("Exo works without an account for now.")
                .font(type_detail())
                .color(fg_secondary()),
        );
    }

    let submit_btn = Btn::primary("set-acct-submit", submit_label)
        .disabled(!can_submit)
        .on_press(|s: &mut AppState| s.wp4_account_signed_out_submit());

    let mut actions = row()
        .w_full()
        .pt(4.0)
        .gap(12.0)
        .center_y()
        .child(submit_btn)
        .child(link_btn(
            "set-acct-toggle-mode",
            if mode == AccountSignedOutMode::Create {
                "Sign in instead"
            } else {
                "Create an account"
            },
            move |s: &mut AppState| {
                s.wp4.account_form_error = None;
                s.wp4.account_signed_out_mode = if mode == AccountSignedOutMode::Create {
                    AccountSignedOutMode::SignIn
                } else {
                    AccountSignedOutMode::Create
                };
            },
        ));

    if mode == AccountSignedOutMode::SignIn {
        if s.wp4
            .account_passkeys
            .as_ref()
            .is_some_and(|pk| pk.supported)
        {
            actions = actions.child(
                Btn::quiet("set-acct-passkey-signin", "Sign in with passkey")
                    .disabled(s.wp4.account_form_busy)
                    .on_press(|s: &mut AppState| s.wp4_account_passkey_sign_in()),
            );
        }
        actions = actions.child(link_btn(
            "set-acct-forgot",
            "Forgot password?",
            |s: &mut AppState| {
                s.wp4.account_form_error = None;
                s.wp4.account_signed_out_mode = AccountSignedOutMode::Reset;
            },
        ));
    }

    Group::card("Account", None, settings_card().child(form.child(actions)))
}

pub fn account_step_view(s: &AppState) -> El {
    let screen = s.wp4.flow.screen;
    let busy = s.wp4.flow.busy;
    let now = s.wp4_now_secs();
    let locked_secs = s
        .wp4
        .flow_locked_until
        .map(|until| (until - now).max(0.0).ceil() as u64)
        .unwrap_or(0);
    let locked = locked_secs > 0;

    if screen == AccountScreen::Code
        && let Some(ref code) = s.wp4.flow_code
    {
        return recovery_code_view(s, code, false);
    }

    match screen {
        AccountScreen::SignedIn => col()
            .w_full()
            .gap(10.0)
            .child(text("Signed in to Exo").font(type_section()).color(FG))
            .child(
                text(
                    s.wp4
                        .account_overview
                        .as_ref()
                        .and_then(|o| o.email.clone())
                        .unwrap_or_else(|| "Your Exo account is active on this PC.".into()),
                )
                .font(type_body())
                .color(fg_secondary()),
            ),
        AccountScreen::Choose => {
            let ended = s
                .wp4
                .account_overview
                .as_ref()
                .is_some_and(|o| o.session_ended);
            col()
                .w_full()
                .gap(16.0)
                .child(
                    text(if ended {
                        "Your session ended on this PC. Sign in again to keep syncing."
                    } else {
                        "Exo syncs your library, settings and playtime across PCs."
                    })
                    .font(type_body())
                    .color(fg_secondary())
                    .wrap(),
                )
                .child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .child(
                            Btn::quiet("flow-choose-create", "Create an account")
                                .on_press(|s: &mut AppState| s.wp4_flow_open(AccountScreen::Create))
                                .grow(1.0)
                                .h(52.0)
                                .justify_center(),
                        )
                        .child(
                            Btn::quiet("flow-choose-signin", "Sign in")
                                .on_press(|s: &mut AppState| s.wp4_flow_open(AccountScreen::SignIn))
                                .grow(1.0)
                                .h(52.0)
                                .justify_center(),
                        ),
                )
        }
        AccountScreen::Offline => {
            let back_to =
                if s.wp4.flow_offline_from == AccountScreen::Create && s.wp4.flow_taken_sign_in {
                    AccountScreen::SignIn
                } else {
                    s.wp4.flow_offline_from
                };
            let mut actions = row().w_full().gap(10.0).justify_end().center_y().child(
                Btn::quiet("flow-offline-later", "Continue without an account")
                    .on_press(|s: &mut AppState| s.wp4_continue_without_account()),
            );
            if s.wp4.flow_offline_from == AccountScreen::NewCode {
                actions = actions.child(
                    Btn::quiet("flow-offline-signout", "Sign out of this PC")
                        .on_press(|s: &mut AppState| s.wp4_flow_sign_out()),
                );
            }
            actions = actions.child(
                Btn::primary("flow-offline-retry", "Try again")
                    .on_press(move |s: &mut AppState| s.wp4_flow_open(back_to)),
            );
            col()
                .w_full()
                .gap(16.0)
                .child(
                    text("Can’t reach Exo’s account service")
                        .font(type_section())
                        .color(FG),
                )
                .child(actions)
        }
        AccountScreen::Create => {
            let show = s.wp4.flow_show_pass;
            let mut out = col()
                .w_full()
                .gap(10.0)
                .child(text("Create account").font(type_section()).color(FG))
                .child(text("Email").font(type_detail()).color(fg_secondary()))
                .child(text_field(
                    text_input(&s.wp4.flow_email, type_body())
                        .key("flow-create-email")
                        .label("Email")
                        .w_full()
                        .single_line()
                        .color(FG)
                        .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.flow_email)),
                ));
            if let Some(ref err) = s.wp4.flow_email_error {
                let mut err_row = row()
                    .gap(8.0)
                    .center_y()
                    .child(text(err.clone()).font(type_detail()).color(bad()).wrap());
                if s.wp4.flow_taken_sign_in {
                    err_row = err_row.child(link_btn(
                        "flow-taken-signin",
                        "Sign in instead",
                        |s: &mut AppState| s.wp4_flow_open(AccountScreen::SignIn),
                    ));
                }
                out = out.child(err_row);
            }
            out = out
                .child(text("Password").font(type_detail()).color(fg_secondary()))
                .child(text_field(
                    PasswordInput::new(&s.wp4.flow_password, type_body())
                        .key("flow-create-pass")
                        .label("Password")
                        .color(FG)
                        .revealed(show)
                        .disabled(busy)
                        .on_edit(|s: &mut AppState| &mut s.wp4.flow_password)
                        .on_submit(|s: &mut AppState, _| s.wp4_flow_submit())
                        .on_reveal_toggle(|s: &mut AppState, next, _| {
                            s.wp4.flow_show_pass = next;
                            s.wp4.flow_password.set_revealed(next);
                        })
                        .reveal_button(password_reveal_btn)
                        .build()
                        .w_full(),
                ));
            if let Some(ref err) = s.wp4.flow_password_error {
                out = out.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
            } else {
                out = out.child(
                    text("At least 12 characters")
                        .font(type_detail())
                        .color(fg_secondary()),
                );
            }
            if let Some(ref err) = s.wp4.flow_form_error {
                out = out.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
            }
            let can = !busy && !locked;
            let submit = Btn::primary(
                "flow-create-submit",
                if busy {
                    "Creating your account"
                } else {
                    "Create account"
                },
            )
            .disabled(!can)
            .on_press(|s: &mut AppState| s.wp4_flow_submit());
            out.child(
                row()
                    .w_full()
                    .pt(6.0)
                    .justify_between()
                    .child(
                        Btn::quiet("flow-create-back", "Back")
                            .on_press(|s: &mut AppState| s.wp4_flow_open(AccountScreen::Choose)),
                    )
                    .child(submit),
            )
        }
        AccountScreen::SignIn => {
            let mut out = col()
                .w_full()
                .gap(10.0)
                .child(text("Sign in to Exo").font(type_section()).color(FG))
                .child(text("Email").font(type_detail()).color(fg_secondary()))
                .child(text_field(
                    text_input(&s.wp4.flow_email, type_body())
                        .key("flow-signin-email")
                        .label("Email")
                        .w_full()
                        .single_line()
                        .color(FG)
                        .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.flow_email)),
                ))
                .child(text("Password").font(type_detail()).color(fg_secondary()))
                .child(text_field(
                    PasswordInput::new(&s.wp4.flow_password, type_body())
                        .key("flow-signin-pass")
                        .label("Password")
                        .color(FG)
                        .disabled(busy)
                        .on_edit(|s: &mut AppState| &mut s.wp4.flow_password)
                        .on_submit(|s: &mut AppState, _| s.wp4_flow_submit())
                        .build()
                        .w_full(),
                ));
            if let Some(ref err) = s.wp4.flow_form_error {
                out = out.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
            }
            if locked {
                out = out.child(
                    text(format!(
                        "Too many tries for this email from this PC. Wait {}:{:02} and try again.",
                        locked_secs / 60,
                        locked_secs % 60
                    ))
                    .font(type_detail())
                    .color(bad())
                    .wrap(),
                );
            }
            let can = !busy && !locked;
            let submit = Btn::primary("flow-signin-submit", "Sign in")
                .disabled(!can)
                .on_press(|s: &mut AppState| s.wp4_flow_submit());
            out.child(link_btn(
                "flow-signin-forgot",
                "Forgot password?",
                |s: &mut AppState| s.wp4_flow_open(AccountScreen::Reset),
            ))
            .child(
                row()
                    .w_full()
                    .pt(6.0)
                    .justify_between()
                    .child(
                        Btn::quiet("flow-signin-back", "Back")
                            .on_press(|s: &mut AppState| s.wp4_flow_open(AccountScreen::Choose)),
                    )
                    .child(submit),
            )
        }
        AccountScreen::Reset => {
            let back_to = s.wp4.flow_reset_from;
            let mut out = col()
                .w_full()
                .gap(10.0)
                .child(text("Reset your password").font(type_section()).color(FG))
                .child(text("Email").font(type_detail()).color(fg_secondary()))
                .child(text_field(
                    text_input(&s.wp4.flow_email, type_body())
                        .key("flow-reset-email")
                        .label("Email")
                        .w_full()
                        .single_line()
                        .color(FG)
                        .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.flow_email)),
                ))
                .child(text("Recovery code").font(type_detail()).color(fg_secondary()))
                .child(text_field(
                    text_input(&s.wp4.flow_reset_code, type_body())
                        .key("flow-reset-code")
                        .label("Recovery code")
                        .w_full()
                        .single_line()
                        .color(FG)
                        .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.flow_reset_code)),
                ))
                .child(text("New password").font(type_detail()).color(fg_secondary()))
                .child(text_field(
                    PasswordInput::new(&s.wp4.flow_password, type_body())
                        .key("flow-reset-pass")
                        .label("New password")
                        .color(FG)
                        .disabled(busy)
                        .on_edit(|s: &mut AppState| &mut s.wp4.flow_password)
                        .on_submit(|s: &mut AppState, _| s.wp4_flow_submit())
                        .build()
                        .w_full(),
                ))
                .child(
                    text("At least 12 characters. Every PC signed in to this account will sign in again.")
                        .font(type_detail())
                        .color(fg_secondary())
                        .wrap(),
                );
            if let Some(err) = s
                .wp4
                .flow_password_error
                .as_ref()
                .or(s.wp4.flow_form_error.as_ref())
            {
                out = out.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
            }
            let can = !busy
                && !s.wp4.flow_reset_code.text.trim().is_empty()
                && !s.wp4.flow_password.text.is_empty();
            let submit = Btn::primary("flow-reset-submit", "Reset password")
                .disabled(!can)
                .on_press(|s: &mut AppState| s.wp4_flow_submit());
            out.child(
                row()
                    .w_full()
                    .pt(6.0)
                    .justify_between()
                    .child(
                        Btn::quiet("flow-reset-back", "Back")
                            .on_press(move |s: &mut AppState| s.wp4_flow_open(back_to)),
                    )
                    .child(submit),
            )
        }
        AccountScreen::NewCode | AccountScreen::Code => {
            let mut out = col()
                .w_full()
                .gap(10.0)
                .child(
                    text("Make a new recovery code")
                        .font(type_section())
                        .color(FG),
                )
                .child(
                    text("Your last recovery code wasn’t confirmed. Enter your password to make a new one.")
                        .font(type_detail())
                        .color(fg_secondary())
                        .wrap(),
                )
                .child(text("Password").font(type_detail()).color(fg_secondary()))
                .child(text_field(
                    PasswordInput::new(&s.wp4.flow_password, type_body())
                        .key("flow-newcode-pass")
                        .label("Password")
                        .color(FG)
                        .disabled(busy)
                        .on_edit(|s: &mut AppState| &mut s.wp4.flow_password)
                        .on_submit(|s: &mut AppState, _| s.wp4_flow_submit())
                        .build()
                        .w_full(),
                ));
            if let Some(ref err) = s.wp4.flow_form_error
                && !locked
            {
                out = out.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
            }
            if locked {
                out = out.child(
                    text(format!(
                        "Too many tries from this PC. Wait {}:{:02} and try again.",
                        locked_secs / 60,
                        locked_secs % 60
                    ))
                    .font(type_detail())
                    .color(bad())
                    .wrap(),
                );
            }
            let can = !busy && !locked && !s.wp4.flow_password.text.is_empty();
            let submit = Btn::primary(
                "flow-newcode-submit",
                if busy {
                    "Making a new code"
                } else {
                    "Make a new code"
                },
            )
            .disabled(!can)
            .on_press(|s: &mut AppState| s.wp4_flow_submit());
            out.child(link_btn(
                "flow-newcode-forgot",
                "Forgot password?",
                |s: &mut AppState| s.wp4_flow_open(AccountScreen::Reset),
            ))
            .child(
                row()
                    .w_full()
                    .pt(6.0)
                    .justify_between()
                    .child(
                        Btn::quiet("flow-newcode-signout", "Sign out of this PC")
                            .disabled(busy)
                            .on_press(|s: &mut AppState| s.wp4_flow_sign_out()),
                    )
                    .child(submit),
            )
        }
    }
}

pub fn account_sheet_layers(s: &AppState) -> Vec<El> {
    let card = floating_panel("exo-account-sheet", 480.0)
        .role("dialog")
        .label("Exo account")
        .padding(28.0)
        .gap(16.0)
        .motion(MOTION_IN)
        .transition(modal_card_transition())
        .modal_trap()
        .modal_scrim(scrim_fill())
        .child(row().w_full().justify_center().child(exo_mark(48.0, FG)))
        .child(
            row()
                .w_full()
                .justify_center()
                .child(text("Exo account").font(type_title()).color(FG)),
        )
        .child(account_step_view(s));

    let host = col()
        .key("account-sheet-host")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .transition(modal_scrim_transition())
        .child(card);

    vec![host]
}
