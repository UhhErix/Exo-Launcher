use crate::settings_shell::{Group, SetRow, divider, group, row_note, text_field};
use crate::settings_state::{
    AccountScreen, AccountSecurityForm, AccountSignedOutMode, RECOVERY_CODE_LENGTH,
    account_session_label, backup_day_label, format_unix_timestamp, held_sentences,
    normalize_recovery_code, recovery_code_confirmed, today_utc_ymd,
};
use crate::state::AppState;
use exo_kit::{
    ACCOUNT_SHEET_W, Btn, CONTROL_GAP, FG, Ground, MOTION_IN, MOTION_OUT, Material, RADIUS_SMALL,
    SETTINGS_FIELD_W, SHEET_PAD_X, bad, exo_mark, fg_secondary, fg_tertiary, hover_fill, material,
    modal_card_transition, modal_scrim_transition, pressed_fill, scaled, scrim_fill, type_body,
    type_control, type_detail, type_section, type_title,
};
use rune::{Cursor, El, PasswordInput, TextEdit, Tx, col, edit_access, el, row, text, text_input};

pub(crate) fn passkey_name(item: &exo_rpc::ExoAccountPasskeyRow) -> &str {
    if item.label.is_empty() {
        "Windows passkey"
    } else {
        item.label.as_str()
    }
}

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
                .fill(Ground::current().control_fill())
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

fn field_row(label: &str, field: El) -> El {
    SetRow::new(label)
        .control(el().w(scaled(SETTINGS_FIELD_W)).child(field))
        .build()
}

fn error_line(words: &str) -> El {
    text(words.to_string())
        .font(type_detail())
        .color(bad())
        .w_full()
        .wrap()
}

fn form_actions(note: Option<&str>, items: Vec<El>) -> El {
    row()
        .w_full()
        .py(12.0)
        .gap(CONTROL_GAP)
        .center_y()
        .justify_end()
        .children(note.map(|words| {
            text(words.to_string())
                .font(type_detail())
                .color(fg_tertiary())
                .grow(1.0)
                .min_w(0.0)
                .wrap()
        }))
        .children(items)
}

fn password_field(
    key: &'static str,
    label: &'static str,
    value: &TextEdit,
    placeholder: &'static str,
    disabled: bool,
    access: fn(&mut AppState) -> &mut TextEdit,
    submit: fn(&mut AppState, &mut Tx),
) -> El {
    text_field(
        PasswordInput::new(value, type_body())
            .key(key)
            .label(label)
            .color(FG)
            .placeholder(placeholder, fg_secondary())
            .disabled(disabled)
            .on_edit(access)
            .on_submit(move |s: &mut AppState, tx| submit(s, tx))
            .build()
            .w_full(),
    )
}

fn sync_words(sync: &exo_rpc::ExoAccountSyncState) -> String {
    if sync.signed_out {
        "Your session ended. Sign in again to keep syncing.".into()
    } else if sync.push_stopped {
        "Your sync storage is full. Your data stays on this PC.".into()
    } else if sync.pending > 0 {
        format!(
            "Syncing {} change{}…",
            sync.pending,
            if sync.pending == 1 { "" } else { "s" }
        )
    } else {
        match sync.last_sync_at.as_deref().and_then(sync_day) {
            Some(day) => format!("Last synced {day}"),
            None => "Your library, settings and playtime sync across PCs".into(),
        }
    }
}

fn sync_day(at: &str) -> Option<String> {
    let day = at.get(..10)?;
    Some(backup_day_label(day, &today_utc_ymd()).to_lowercase()).filter(|d| !d.is_empty())
}

pub fn account_section(s: &AppState) -> Vec<Group> {
    if let Some(ref code) = s.wp4.account_recovery_code {
        return vec![group(
            "Account",
            vec![
                col()
                    .w_full()
                    .py(14.0)
                    .child(recovery_code_view(s, code, true)),
            ],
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

    let mut account_rows = vec![set_row(
        "about-account-email",
        email_label,
        Some("Signed in on this PC"),
        None,
        false,
        Btn::quiet("set-acct-signout", "Sign out")
            .on_press(|s: &mut AppState| s.wp4.account_sign_out_confirm = true),
    )];

    account_rows.push(set_row(
        "about-account-sync",
        "Sync",
        Some(&sync_words(&overview.sync)),
        s.wp4.account_sync_error.as_deref(),
        hi("about-account-sync"),
        Btn::quiet("set-acct-sync-now", "Sync now")
            .on_press(|s: &mut AppState| s.wp4_account_sync_now()),
    ));

    if !overview.sync.held.is_empty() {
        let held_detail = held_sentences(&overview.sync.held).join(" ");
        account_rows.push(set_row(
            "about-account-held",
            &format!("Held on this PC · {}", overview.sync.held.len()),
            Some(&held_detail),
            None,
            false,
            el(),
        ));
    }

    let sec_form = s.wp4.account_security_form;
    let password_open = sec_form == AccountSecurityForm::Password;
    let mut security = vec![set_row(
        "about-account-password",
        "Change password",
        None,
        None,
        hi("about-account-password"),
        Btn::quiet(
            "set-acct-pass-toggle",
            if password_open { "Cancel" } else { "Change" },
        )
        .aria_label(if password_open {
            "Cancel password change"
        } else {
            "Change password"
        })
        .expanded(password_open)
        .on_press(move |s: &mut AppState| {
            s.wp4.account_security_error = None;
            s.wp4_clear_typed_passwords();
            s.wp4.account_security_form = if password_open {
                AccountSecurityForm::None
            } else {
                AccountSecurityForm::Password
            };
        }),
    )];

    if password_open {
        let busy = s.wp4.account_security_busy;
        let empty =
            s.wp4.account_current_pass.text.is_empty() || s.wp4.account_new_pass.text.is_empty();
        security.push(field_row(
            "Current password",
            password_field(
                "set-acct-cur-pass",
                "Current password",
                &s.wp4.account_current_pass,
                "",
                busy,
                |s| &mut s.wp4.account_current_pass,
                |s, tx| {
                    if s.wp4.account_current_pass.text.is_empty()
                        || s.wp4.account_new_pass.text.is_empty()
                    {
                        tx.focus("set-acct-new-pass", true);
                    } else {
                        s.wp4_account_change_password();
                    }
                },
            ),
        ));
        security.push(field_row(
            "New password",
            password_field(
                "set-acct-new-pass",
                "New password",
                &s.wp4.account_new_pass,
                "At least 12 characters",
                busy,
                |s| &mut s.wp4.account_new_pass,
                |s, _| s.wp4_account_change_password(),
            ),
        ));
        if let Some(ref err) = s.wp4.account_security_error {
            security.push(error_line(err));
        }
        security.push(form_actions(
            if busy {
                Some("Changing your password…")
            } else {
                empty.then_some("Enter your current and new password")
            },
            vec![
                Btn::primary("set-acct-pass-submit", "Change password")
                    .disabled(empty || busy)
                    .on_press(|s: &mut AppState| s.wp4_account_change_password()),
            ],
        ));
        security.push(divider());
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
        security.push(set_row(
            "about-account-passkeys",
            "Passkeys",
            Some(if s.wp4.account_passkey_busy {
                "Waiting for Windows…"
            } else {
                s.wp4.account_passkey_note.as_deref().unwrap_or(&pk_detail)
            }),
            s.wp4.account_passkey_error.as_deref(),
            hi("about-account-passkeys"),
            add_btn,
        ));
        if s.wp4.account_passkey_reauth_needed {
            security.push(field_row(
                "Confirm account password",
                password_field(
                    "set-acct-passkey-reauth-pw",
                    "Confirm account password",
                    &s.wp4.account_passkey_reauth_pw,
                    "",
                    s.wp4.account_passkey_busy,
                    |s| &mut s.wp4.account_passkey_reauth_pw,
                    |s, _| s.wp4_account_passkey_register(),
                ),
            ));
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
            let name = passkey_name(item);
            security.push(set_row(
                &format!("about-account-passkey-{}", item.id),
                name,
                Some(&used),
                warn,
                false,
                Btn::destructive(format!("set-acct-passkey-remove-{}", item.id), "Remove")
                    .aria_label(format!("Remove passkey {name}"))
                    .disabled(s.wp4.account_passkey_busy)
                    .on_press(move |s: &mut AppState| {
                        s.wp4.passkey_confirm_remove = Some(pid.clone());
                    }),
            ));
        }
    }

    let recovery_open = sec_form == AccountSecurityForm::Recovery;
    security.push(set_row(
        "about-account-recovery",
        "Replace recovery code",
        Some("The only way back in if you forget your password"),
        None,
        hi("about-account-recovery"),
        Btn::quiet(
            "set-acct-rec-toggle",
            if recovery_open { "Cancel" } else { "Replace" },
        )
        .aria_label(if recovery_open {
            "Cancel recovery code replacement"
        } else {
            "Replace recovery code"
        })
        .expanded(recovery_open)
        .on_press(move |s: &mut AppState| {
            s.wp4.account_security_error = None;
            s.wp4_clear_typed_passwords();
            s.wp4.account_security_form = if recovery_open {
                AccountSecurityForm::None
            } else {
                AccountSecurityForm::Recovery
            };
        }),
    ));

    if recovery_open {
        let busy = s.wp4.account_security_busy;
        let empty = s.wp4.account_code_pass.text.is_empty();
        security.push(field_row(
            "Password",
            password_field(
                "set-acct-code-pass",
                "Password",
                &s.wp4.account_code_pass,
                "",
                busy,
                |s| &mut s.wp4.account_code_pass,
                |s, _| s.wp4_account_new_recovery_code(),
            ),
        ));
        if let Some(ref err) = s.wp4.account_security_error {
            security.push(error_line(err));
        }
        security.push(form_actions(
            if busy {
                Some("Making a new code…")
            } else {
                empty.then_some("Enter your password")
            },
            vec![
                Btn::primary("set-acct-rec-submit", "Make a new code")
                    .disabled(empty || busy)
                    .on_press(|s: &mut AppState| s.wp4_account_new_recovery_code()),
            ],
        ));
        security.push(divider());
    }

    if let Some(ref note) = s.wp4.account_security_note {
        security.push(row_note(note.clone(), fg_secondary()));
    }

    let sessions_open = s.wp4.account_sessions_open;
    let mut sessions = vec![set_row(
        "about-account-sessions",
        "Signed-in PCs",
        Some("Every PC signed in to this account"),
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
        .expanded(sessions_open)
        .on_press(|s: &mut AppState| {
            s.wp4.account_sessions_open = !s.wp4.account_sessions_open;
            s.wp4.account_sessions_note = None;
            s.wp4.account_session_confirm_remove = None;
            if s.wp4.account_sessions_open {
                s.wp4_load_account_sessions();
            }
        }),
    )];

    if sessions_open {
        match s.wp4.account_sessions.as_ref() {
            None => sessions.push(row_note("Loading…", fg_secondary())),
            Some(list) if list.is_empty() => {
                sessions.push(row_note("No PCs are signed in.", fg_secondary()))
            }
            Some(list) => {
                for sess in list {
                    let dev = sess.device.clone();
                    let label = account_session_label(sess);
                    let used = format!("Last used {}", format_unix_timestamp(sess.last_used));
                    let control = if sess.this_pc {
                        el()
                    } else {
                        Btn::destructive(format!("set-acct-rev-{dev}"), "Sign out")
                            .aria_label(format!("Sign out {label}"))
                            .on_press(move |s: &mut AppState| {
                                s.wp4.account_session_confirm_remove = Some(dev.clone())
                            })
                    };
                    sessions.push(
                        SetRow::new(label)
                            .key(format!("about-account-session-{}", sess.device))
                            .detail(Some(used))
                            .control(control)
                            .build(),
                    );
                }
            }
        }
    }

    if let Some(ref note) = s.wp4.account_sessions_note {
        sessions.push(row_note(note.clone(), fg_secondary()));
    }

    let del_open = s.wp4.account_delete_open;
    let mut data = vec![
        set_row(
            "about-account-export",
            "Export data",
            Some(
                s.wp4
                    .account_export_note
                    .as_deref()
                    .unwrap_or("A copy of everything synced to your account"),
            ),
            None,
            hi("about-account-export"),
            Btn::quiet("set-acct-export", "Save a copy")
                .on_press(|s: &mut AppState| s.wp4_export_account_data()),
        ),
        set_row(
            "about-account-delete",
            "Delete account",
            Some("Removes the account and everything synced to it. This PC keeps your data."),
            None,
            hi("about-account-delete"),
            if del_open {
                Btn::quiet("set-acct-delete-toggle", "Cancel").aria_label("Cancel account deletion")
            } else {
                Btn::destructive("set-acct-delete-toggle", "Delete account…")
            }
            .expanded(del_open)
            .on_press(|s: &mut AppState| {
                s.wp4_clear_typed_passwords();
                s.wp4.account_delete_open = !s.wp4.account_delete_open;
                s.wp4.account_delete_error = None;
            }),
        ),
    ];

    if del_open {
        let busy = s.wp4.account_delete_busy;
        let empty = s.wp4.account_delete_pass.text.is_empty();
        data.push(field_row(
            "Password",
            password_field(
                "set-acct-del-pass",
                "Password",
                &s.wp4.account_delete_pass,
                "",
                busy,
                |s| &mut s.wp4.account_delete_pass,
                |s, _| s.wp4_delete_account(),
            ),
        ));
        if let Some(ref err) = s.wp4.account_delete_error {
            data.push(error_line(err));
        }
        data.push(form_actions(
            Some(if busy {
                "Deleting your account…"
            } else {
                "This deletes the account and every item synced to it. Your games, playtime and settings stay on this PC."
            }),
            vec![
                Btn::destructive("set-acct-delete-go", "Delete account")
                    .disabled(empty || busy)
                    .on_press(|s: &mut AppState| s.wp4_delete_account()),
            ],
        ));
    }

    vec![
        group("Account", account_rows),
        group("Security", security),
        group("Sessions", sessions),
        group("Account data", data),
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
    let missing = s.wp4.account_email.text.trim().is_empty()
        || s.wp4.account_password.text.is_empty()
        || (mode == AccountSignedOutMode::Reset && s.wp4.account_reset_code.text.trim().is_empty());
    let busy = s.wp4.account_form_busy;
    let can_submit = !missing && !busy;

    let mut rows = vec![
        SetRow::new(heading)
            .key(format!("account-form-{submit_label}"))
            .detail(Some(
                "Exo syncs your library, settings and playtime across PCs",
            ))
            .build(),
        field_row(
            "Email",
            text_field(
                text_input(&s.wp4.account_email, type_body())
                    .key("set-acct-email")
                    .label("Email")
                    .w_full()
                    .single_line()
                    .color(FG)
                    .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.account_email)),
            ),
        ),
    ];

    if mode == AccountSignedOutMode::Reset {
        rows.push(field_row(
            "Recovery code",
            text_field(
                text_input(&s.wp4.account_reset_code, type_body())
                    .key("set-acct-reset-code")
                    .label("Recovery code")
                    .w_full()
                    .single_line()
                    .color(FG)
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.wp4.account_reset_code
                    })),
            ),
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
        .disabled(busy)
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
    rows.push(field_row(
        "Password",
        text_field(pass_input.build().w_full()),
    ));

    if let Some(ref err) = s.wp4.account_form_error {
        rows.push(row_note(err.clone(), bad()));
    }
    if s.wp4.account_form_offline {
        rows.push(row_note(
            "Exo works without an account for now.",
            fg_secondary(),
        ));
    }

    let mut actions = vec![link_btn(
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
    )];

    if mode == AccountSignedOutMode::SignIn {
        actions.push(link_btn(
            "set-acct-forgot",
            "Forgot password?",
            |s: &mut AppState| {
                s.wp4.account_form_error = None;
                s.wp4.account_signed_out_mode = AccountSignedOutMode::Reset;
            },
        ));
        if s.wp4
            .account_passkeys
            .as_ref()
            .is_some_and(|pk| pk.supported)
        {
            actions.push(
                Btn::quiet("set-acct-passkey-signin", "Sign in with passkey")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4_account_passkey_sign_in()),
            );
        }
    }
    actions.push(
        Btn::primary("set-acct-submit", submit_label)
            .disabled(!can_submit)
            .on_press(|s: &mut AppState| s.wp4_account_signed_out_submit()),
    );

    rows.push(form_actions(None, actions));
    let reason = if busy {
        Some("Contacting Exo’s account service…")
    } else if missing {
        Some(match mode {
            AccountSignedOutMode::Reset => "Enter your email, recovery code and new password",
            _ => "Enter your email and password",
        })
    } else {
        None
    };
    if let Some(words) = reason {
        rows.push(
            el().key("set-acct-reason").w_full().justify_end().child(
                row()
                    .w_full()
                    .justify_end()
                    .child(text(words).font(type_detail()).color(fg_tertiary())),
            ),
        );
    }

    group("Account", rows)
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
    let _ground = exo_kit::GroundScope::enter(Ground::Raised);
    let card = material(
        col()
            .key("exo-account-sheet")
            .w(scaled(ACCOUNT_SHEET_W))
            .hit()
            .cursor(Cursor::Default)
            .role("dialog")
            .label("Exo account")
            .padding(SHEET_PAD_X)
            .gap(16.0)
            .motion(MOTION_IN)
            .transition(modal_card_transition())
            .modal_trap()
            .modal_scrim(scrim_fill()),
        Material::Raised,
        Ground::Void,
    )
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
