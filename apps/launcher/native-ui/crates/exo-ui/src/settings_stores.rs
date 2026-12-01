use crate::pc_state::SettingsSection;
use crate::settings_shell::{
    Group, SetRow, controls, divider, group, row_note, rows_of, text_field,
};
use crate::settings_state::{
    RIOT_PRIVACY_URL, SteamSignInMode, StoreActionKind, account_name, available_store_rows,
    baseline_summary_parts, can_connect_store, can_open_store_client, is_valid_riot_id,
    parse_hours_input, settings_store_rows, signs_in_in_own_app, store_client_download_url,
    store_layout_note, store_state,
};
use crate::state::{AppState, InputMode};
use exo_kit::{
    Btn, CONTROL_GAP, ContextMenuSpec, FG, Ground, IconBtn, MenuAnchor, MenuEntry, MenuItem,
    QR_TILE, RADIUS_FIELD, RADIUS_SMALL, SETTINGS_FIELD_COMPACT_W, SETTINGS_FIELD_W,
    SETTINGS_HOURS_FIELD_W, Switch, bad, context_menu_layers_live, fg_secondary, good,
    icon_chevron_down, icon_download, icon_external, icon_refresh, icon_trash, icon_user,
    icon_user_plus, scaled, store_logo_or_fallback, type_body, type_detail, type_row_title,
};
use exo_rpc::{
    METHOD_ACCOUNTS_ADD, METHOD_ACCOUNTS_EPIC_ADD, METHOD_ACCOUNTS_EPIC_IMPORT,
    METHOD_ACCOUNTS_EPIC_NEW_LAUNCHER, METHOD_ACCOUNTS_REMOVE, METHOD_ACCOUNTS_SIGN_OUT,
    METHOD_ACCOUNTS_SWITCH, StoreAccounts, StoreStatus,
};
use rune::{
    Align, El, OtpInput, PasswordInput, QrCode, QrView, Side, TextEdit, TextStyle, col,
    edit_access, el, row, text, text_input,
};
use serde_json::{Value, json};
use std::rc::Rc;

const QR_TILE_RADIUS: f32 = RADIUS_FIELD;

struct AccountMenuEntry {
    id: String,
    label: String,
    checked: bool,
    danger: bool,
    confirm: Option<String>,
    action: AccountMenuAction,
}

enum AccountMenuAction {
    None,
    Rpc {
        store: String,
        method: &'static str,
        params: Value,
        line: Option<String>,
    },
    SteamLibraryBegin,
    SteamLibrarySignOut,
    GiftsSteamToggle(bool),
}

fn build_account_menu_items(
    s: &AppState,
    store: &str,
    accounts: &StoreAccounts,
) -> Vec<AccountMenuEntry> {
    let mut items = Vec::new();
    match store {
        "steam" => {
            if let Some(ref st) = accounts.steam {
                for acc in &st.accounts {
                    let action = if acc.current {
                        AccountMenuAction::None
                    } else {
                        AccountMenuAction::Rpc {
                            store: "steam".into(),
                            method: METHOD_ACCOUNTS_SWITCH,
                            params: json!({ "store": "steam", "key": acc.key }),
                            line: Some(format!("Steam restarts to sign in as {}…", acc.name)),
                        }
                    };
                    items.push(AccountMenuEntry {
                        id: format!("switch:{}", acc.key),
                        label: acc.name.clone(),
                        checked: acc.current,
                        danger: false,
                        confirm: None,
                        action,
                    });
                }
            }
            items.push(AccountMenuEntry {
                id: "add".into(),
                label: "Add account".into(),
                checked: false,
                danger: false,
                confirm: None,
                action: AccountMenuAction::Rpc {
                    store: "steam".into(),
                    method: METHOD_ACCOUNTS_ADD,
                    params: json!({ "store": "steam" }),
                    line: Some("Steam closes and opens its sign-in".into()),
                },
            });
            if let Some(ref lib) = s.wp4.steam_account {
                if lib.signed_in {
                    items.push(AccountMenuEntry {
                        id: "library-out".into(),
                        label: "Sign out of Steam library".into(),
                        checked: false,
                        danger: true,
                        confirm: Some("Sign out of the Steam library?".into()),
                        action: AccountMenuAction::SteamLibrarySignOut,
                    });
                } else {
                    items.push(AccountMenuEntry {
                        id: "library-in".into(),
                        label: "Sign in to Steam…".into(),
                        checked: false,
                        danger: false,
                        confirm: None,
                        action: AccountMenuAction::SteamLibraryBegin,
                    });
                }
            }
            if let Some(web_in) = s.wp4.gifts_steam_signed_in {
                items.push(AccountMenuEntry {
                    id: "steam-web".into(),
                    label: if web_in {
                        "Sign out of Steam's website".into()
                    } else {
                        "Sign in to Steam's website".into()
                    },
                    checked: false,
                    danger: false,
                    confirm: None,
                    action: AccountMenuAction::GiftsSteamToggle(!web_in),
                });
            }
            if let Some(ref st) = accounts.steam {
                for acc in st.accounts.iter().filter(|a| !a.current) {
                    items.push(AccountMenuEntry {
                        id: format!("forget:{}", acc.key),
                        label: format!("Remove {}", acc.name),
                        checked: false,
                        danger: true,
                        confirm: Some(format!("Remove {}?", acc.name)),
                        action: AccountMenuAction::Rpc {
                            store: "steam".into(),
                            method: METHOD_ACCOUNTS_REMOVE,
                            params: json!({ "store": "steam", "key": acc.key }),
                            line: Some(format!("Removing {}", acc.name)),
                        },
                    });
                }
            }
        }
        "riot" => {
            if let Some(ref rt) = accounts.riot {
                for acc in &rt.accounts {
                    let action = if acc.current {
                        AccountMenuAction::None
                    } else {
                        AccountMenuAction::Rpc {
                            store: "riot".into(),
                            method: METHOD_ACCOUNTS_SWITCH,
                            params: json!({ "store": "riot", "key": acc.key }),
                            line: Some(format!("Riot Client restarts to sign in as {}…", acc.name)),
                        }
                    };
                    items.push(AccountMenuEntry {
                        id: format!("switch:{}", acc.key),
                        label: acc.name.clone(),
                        checked: acc.current,
                        danger: false,
                        confirm: None,
                        action,
                    });
                }
            }
            items.push(AccountMenuEntry {
                id: "add".into(),
                label: "Add account".into(),
                checked: false,
                danger: false,
                confirm: None,
                action: AccountMenuAction::Rpc {
                    store: "riot".into(),
                    method: METHOD_ACCOUNTS_ADD,
                    params: json!({ "store": "riot" }),
                    line: Some("Riot Client closes and opens its sign-in".into()),
                },
            });
            if let Some(ref rt) = accounts.riot {
                for acc in rt.accounts.iter().filter(|a| !a.current && a.saved) {
                    items.push(AccountMenuEntry {
                        id: format!("forget:{}", acc.key),
                        label: format!("Remove {}", acc.name),
                        checked: false,
                        danger: true,
                        confirm: Some(format!("Remove {}?", acc.name)),
                        action: AccountMenuAction::Rpc {
                            store: "riot".into(),
                            method: METHOD_ACCOUNTS_REMOVE,
                            params: json!({ "store": "riot", "key": acc.key }),
                            line: Some(format!("Removing {}", acc.name)),
                        },
                    });
                }
            }
        }
        "epic" | "gog" | "amazon" => {
            let name = match store {
                "epic" => "Epic",
                "gog" => "GOG",
                _ => "Amazon",
            };
            items.push(AccountMenuEntry {
                id: "switch".into(),
                label: "Switch account".into(),
                checked: false,
                danger: false,
                confirm: Some(format!("Sign out of {name}?")),
                action: AccountMenuAction::Rpc {
                    store: store.into(),
                    method: METHOD_ACCOUNTS_SWITCH,
                    params: json!({ "store": store }),
                    line: Some(format!("Exo signs out of {name}, then opens its sign-in")),
                },
            });
            if store == "epic" && accounts.epic.can_import {
                items.push(AccountMenuEntry {
                    id: "import".into(),
                    label: "Use the Epic Games Launcher’s account".into(),
                    checked: false,
                    danger: false,
                    confirm: Some("Sign out of the Epic Games Launcher?".into()),
                    action: AccountMenuAction::Rpc {
                        store: "epic".into(),
                        method: METHOD_ACCOUNTS_EPIC_IMPORT,
                        params: json!({}),
                        line: Some(
                            "The Epic Games Launcher signs out and Exo uses its account".into(),
                        ),
                    },
                });
            }
            if store == "epic" {
                items.push(AccountMenuEntry {
                    id: "epic-add".into(),
                    label: "Add another account".into(),
                    checked: false,
                    danger: false,
                    confirm: None,
                    action: AccountMenuAction::Rpc {
                        store: "epic".into(),
                        method: METHOD_ACCOUNTS_EPIC_ADD,
                        params: json!({}),
                        line: None,
                    },
                });
            }
            if store == "epic" && accounts.epic.can_switch_launcher {
                items.push(AccountMenuEntry {
                    id: "newlauncher".into(),
                    label: "Switch to Epic's new launcher".into(),
                    checked: false,
                    danger: false,
                    confirm: Some("Download it and switch?".into()),
                    action: AccountMenuAction::Rpc {
                        store: "epic".into(),
                        method: METHOD_ACCOUNTS_EPIC_NEW_LAUNCHER,
                        params: json!({}),
                        line: Some("Downloading Epic's new launcher".into()),
                    },
                });
            }
            let can_sign_out = match store {
                "epic" => accounts.epic.signed_in,
                "gog" => accounts.gog.can_sign_out,
                _ => accounts.amazon.signed_in,
            };
            if can_sign_out {
                items.push(AccountMenuEntry {
                    id: "signout".into(),
                    label: "Sign out".into(),
                    checked: false,
                    danger: true,
                    confirm: Some(format!("Sign out of {name}?")),
                    action: AccountMenuAction::Rpc {
                        store: store.into(),
                        method: METHOD_ACCOUNTS_SIGN_OUT,
                        params: json!({ "store": store }),
                        line: Some(format!("Exo signs out of {name}")),
                    },
                });
            }
        }
        _ => {}
    }
    items
}

fn account_menu_icon(id: &str, danger: bool) -> El {
    let ink = if danger { bad() } else { fg_secondary() };
    if id.starts_with("forget:") {
        icon_trash(16.0, ink)
    } else if id == "add" || id == "epic-add" {
        icon_user_plus(16.0, ink)
    } else if id == "import" || id == "newlauncher" {
        icon_download(16.0, ink)
    } else if id == "signout" || id == "library-out" || id == "library-in" || id == "steam-web" {
        icon_external(16.0, ink)
    } else {
        icon_user(16.0, ink)
    }
}

pub fn account_menu_layers(s: &AppState) -> Vec<El> {
    if !s.settings_open
        || s.pc.settings_section.tab() != SettingsSection::Library
        || !s.pc.settings_query.text.trim().is_empty()
    {
        return Vec::new();
    }
    let Some(store) = s.wp4.account_menu_store.as_deref() else {
        return Vec::new();
    };
    let Some(accounts) = s.wp4.store_accounts.as_ref() else {
        return Vec::new();
    };
    let entries = build_account_menu_items(s, store, accounts);
    if entries.is_empty() {
        return Vec::new();
    }
    let mut menu_entries = Vec::with_capacity(entries.len() + 3);
    menu_entries.push(MenuEntry::Section(format!(
        "{} account",
        crate::downloads::store_display_name(store)
    )));
    let mut danger_sep_added = false;
    for entry in entries {
        if entry.danger && !danger_sep_added && menu_entries.len() > 1 {
            menu_entries.push(MenuEntry::Separator);
            danger_sep_added = true;
        }
        let is_confirming = s.wp4.account_menu_confirm_id.as_deref() == Some(entry.id.as_str());
        if is_confirming && let Some(ref q) = entry.confirm {
            let action = entry.action;
            let go_key = format!("acct-go-{store}-{}", entry.id);
            let mut go_item = MenuItem::new(go_key, q.clone())
                .on_select(move |s: &mut AppState, _| run_account_menu_action(s, &action));
            if entry.danger {
                go_item = go_item.danger();
            }
            let st_cancel = store.to_string();
            let back_key = format!("acct-item-{store}-{}", entry.id);
            let cancel_item = MenuItem::new(format!("acct-cancel-{store}-{}", entry.id), "Cancel")
                .on_select(move |s: &mut AppState, tx| {
                    s.wp4.account_menu_store = Some(st_cancel.clone());
                    s.wp4.account_menu_confirm_id = None;
                    tx.focus(back_key.clone(), true);
                });
            menu_entries.push(MenuEntry::item(go_item));
            menu_entries.push(MenuEntry::item(cancel_item));
            continue;
        }
        let icon = account_menu_icon(&entry.id, entry.danger);
        let action = entry.action;
        let has_confirm = entry.confirm.is_some();
        let confirm_id = entry.id.clone();
        let confirm_focus = format!("acct-go-{store}-{}", entry.id);
        let st_reopen = store.to_string();
        let mut item =
            MenuItem::new(format!("acct-item-{store}-{}", entry.id), entry.label).icon(icon);
        if entry.checked {
            item = item.checked(true);
        }
        if entry.danger {
            item = item.danger();
        }
        item = item.on_select(move |s: &mut AppState, tx| {
            if has_confirm {
                s.wp4.account_menu_store = Some(st_reopen.clone());
                s.wp4.account_menu_confirm_id = Some(confirm_id.clone());
                tx.focus(confirm_focus.clone(), true);
            } else {
                run_account_menu_action(s, &action);
            }
        });
        menu_entries.push(MenuEntry::item(item));
    }
    let trigger_key = format!("set-store-acct-{store}");
    context_menu_layers_live(
        ContextMenuSpec {
            id: format!("acct-menu-panel-{store}"),
            anchor: MenuAnchor::Element {
                key: trigger_key.clone(),
                side: Side::Bottom,
                align: Align::End,
                gap: 6.0,
            },
            width: 240.0,
            open_submenu: None,
            return_focus: Some(trigger_key.clone()),
            gamepad_focus: s.input_mode == InputMode::Gamepad,
            entries: menu_entries,
            on_dismiss: Rc::new(|s: &mut AppState, _| {
                s.wp4.account_menu_store = None;
                s.wp4.account_menu_confirm_id = None;
            }),
            on_submenu: Rc::new(|_, _, _| {}),
        },
        &["top-bar", &trigger_key],
    )
}

fn run_account_menu_action(s: &mut AppState, action: &AccountMenuAction) {
    match action {
        AccountMenuAction::None => {
            s.wp4.account_menu_store = None;
            s.wp4.account_menu_confirm_id = None;
        }
        AccountMenuAction::Rpc {
            store,
            method,
            params,
            line,
        } => {
            s.wp4_run_store_account_action(store.clone(), method, params.clone(), line.clone());
        }
        AccountMenuAction::SteamLibraryBegin => s.wp4_steam_begin_sign_in(),
        AccountMenuAction::SteamLibrarySignOut => s.wp4_steam_sign_out(),
        AccountMenuAction::GiftsSteamToggle(sign_in) => s.wp4_gifts_steam_toggle(*sign_in),
    }
}

fn qr_tile(child: El) -> El {
    el().size(QR_TILE, QR_TILE)
        .radius(QR_TILE_RADIUS)
        .fill(Ground::current().control_fill())
        .center()
        .child(child)
}

fn quiet_words(words: &str) -> El {
    text(words.to_string())
        .font(type_detail())
        .color(fg_secondary())
        .wrap()
}

fn steam_field(label: &str, input: El) -> El {
    SetRow::new(label)
        .control(el().w(scaled(SETTINGS_FIELD_W)).child(text_field(input)))
        .build()
}

fn steam_library_panel(s: &AppState) -> El {
    let mode = s.wp4.steam_mode;
    let step = s.wp4.steam_step.as_ref();
    let busy = s.wp4.steam_busy;
    let ended = step.is_some_and(|st| st.state == "expired" || st.state == "failed");
    let mut primary = None;

    let body = match mode {
        SteamSignInMode::Qr => {
            let qr_slot = if let Some(url) = step
                .filter(|st| st.state == "waiting")
                .and_then(|st| st.challenge_url.as_deref())
            {
                match QrCode::encode(url) {
                    Ok(code) => QrView::new(&code)
                        .size(QR_TILE)
                        .label("Steam sign-in code")
                        .build()
                        .radius(QR_TILE_RADIUS),
                    Err(_) => qr_tile(quiet_words("Invalid QR")),
                }
            } else if ended {
                qr_tile(
                    Btn::primary("steam-qr-new", "Get a new code")
                        .disabled(busy)
                        .on_press(|s: &mut AppState| s.wp4_steam_start_qr()),
                )
            } else {
                qr_tile(quiet_words("Getting code…"))
            };

            let mut steps = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .child(
                    text("Scan with the Steam app")
                        .font(type_row_title())
                        .color(FG)
                        .wrap(),
                )
                .child(quiet_words("1. Open the Steam app on your phone."))
                .child(quiet_words("2. Tap the scan button in the app."))
                .child(quiet_words(
                    "3. Point it at this code and approve the sign-in.",
                ));
            if ended {
                let err = step
                    .and_then(|st| st.message.clone())
                    .unwrap_or_else(|| "Couldn’t start sign-in. Try again.".into());
                steps = steps.child(text(err).font(type_detail()).color(bad()).wrap());
            }

            row()
                .w_full()
                .py(14.0)
                .gap(20.0)
                .items_start()
                .child(qr_slot)
                .child(steps)
        }
        SteamSignInMode::Password => {
            if step.is_some_and(|st| st.state == "guard") {
                let can = !s.wp4.steam_guard.is_empty() && !busy;
                primary = Some(
                    Btn::primary("steam-guard-submit", "Continue")
                        .disabled(!can)
                        .on_press(|s: &mut AppState| s.wp4_steam_submit_guard()),
                );
                col().w_full().child(
                    SetRow::new("Steam Guard code")
                        .detail(Some("Enter the code from the Steam app or your email"))
                        .control(
                            OtpInput::new(&s.wp4.steam_guard)
                                .key("steam-guard-input")
                                .label("Steam Guard code")
                                .box_size(40.0, 44.0)
                                .gap(8.0)
                                .radius(RADIUS_SMALL)
                                .fill(Ground::current().control_fill())
                                .border(exo_kit::TRANSPARENT, FG)
                                .color(FG)
                                .text_style(TextStyle::new(scaled(16.0), 600.0))
                                .disabled(busy)
                                .on_state(|s: &mut AppState| &mut s.wp4.steam_guard)
                                .on_complete(|s: &mut AppState, _, _| s.wp4_steam_submit_guard())
                                .build(),
                        )
                        .build(),
                )
            } else if step.is_some_and(|st| st.state == "approve") {
                row_note("Approve the sign-in in the Steam app on your phone.", FG)
            } else if step.is_none() || ended {
                let can = !s.wp4.steam_user.text.trim().is_empty()
                    && !s.wp4.steam_pass.text.is_empty()
                    && !busy;
                primary = Some(
                    Btn::primary("steam-pass-submit", "Sign in")
                        .disabled(!can)
                        .on_press(|s: &mut AppState| s.wp4_steam_submit_password()),
                );
                let mut form = col()
                    .w_full()
                    .child(steam_field(
                        "Username",
                        text_input(&s.wp4.steam_user, type_body())
                            .key("steam-user-input")
                            .label("Username")
                            .w_full()
                            .single_line()
                            .color(FG)
                            .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.steam_user)),
                    ))
                    .child(steam_field(
                        "Password",
                        PasswordInput::new(&s.wp4.steam_pass, type_body())
                            .key("steam-pass-input")
                            .label("Password")
                            .color(FG)
                            .disabled(busy)
                            .on_edit(|s: &mut AppState| &mut s.wp4.steam_pass)
                            .on_submit(|s: &mut AppState, _| s.wp4_steam_submit_password())
                            .build()
                            .w_full(),
                    ));
                if ended {
                    let err = step
                        .and_then(|st| st.message.clone())
                        .unwrap_or_else(|| "Couldn’t start sign-in. Try again.".into());
                    form = form.child(row_note(err, bad()));
                } else if !can {
                    form = form.child(row_note(
                        if busy {
                            "Signing in to Steam…"
                        } else {
                            "Enter your Steam username and password"
                        },
                        fg_secondary(),
                    ));
                }
                form
            } else {
                row_note("Signing in to Steam…", fg_secondary())
            }
        }
    };

    let mode_switch = if mode == SteamSignInMode::Qr {
        Btn::quiet("steam-use-pass", "Use a password instead")
            .on_press(|s: &mut AppState| s.wp4_steam_switch_mode(SteamSignInMode::Password))
    } else {
        Btn::quiet("steam-use-qr", "Scan a code instead")
            .on_press(|s: &mut AppState| s.wp4_steam_switch_mode(SteamSignInMode::Qr))
    };

    col()
        .key("steam-library-panel")
        .w_full()
        .child(body)
        .child(
            row()
                .w_full()
                .py(12.0)
                .gap(CONTROL_GAP)
                .justify_end()
                .center_y()
                .child(mode_switch)
                .child(
                    Btn::quiet("steam-panel-cancel", "Cancel")
                        .on_press(|s: &mut AppState| s.wp4_steam_close_panel()),
                )
                .children(primary),
        )
        .child(divider())
}

fn compact_field(width: f32, input: El) -> El {
    el().w(scaled(width)).child(text_field(input))
}

fn riot_id_row(s: &AppState, hi: bool) -> El {
    let saved_id = s
        .settings
        .riot_id
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let editing = s.wp4.riot_editing || saved_id.is_empty();
    let draft = s.wp4.riot_draft.text.trim().to_string();
    let ready = !draft.is_empty() && draft != saved_id && is_valid_riot_id(&draft);
    let busy = s.wp4.riot_busy;
    let note = s
        .wp4
        .riot_note
        .as_ref()
        .filter(|n| !n.error)
        .map(|n| n.text.clone());
    let error = s
        .wp4
        .riot_note
        .as_ref()
        .filter(|n| n.error)
        .map(|n| n.text.clone());
    let detail = note.or_else(|| {
        Some(if busy {
            "Saving…".to_string()
        } else if !editing {
            saved_id.clone()
        } else if ready {
            "Ready to save".to_string()
        } else {
            "Type it as Name#TAG to save it".to_string()
        })
    });

    let control = if editing {
        let next_save = draft.clone();
        let saved_cancel = saved_id.clone();
        let save_btn = Btn::quiet("set-riot-save", "Save")
            .aria_label("Save Riot ID")
            .disabled(!ready || busy)
            .on_press(move |s: &mut AppState| {
                s.wp4_save_riot_id(next_save.clone());
            });
        let mut items = vec![
            compact_field(
                SETTINGS_FIELD_COMPACT_W,
                text_input(&s.wp4.riot_draft, type_body())
                    .key("set-riot-id-input")
                    .label("Riot ID")
                    .w_full()
                    .single_line()
                    .color(FG)
                    .placeholder("Name#TAG", fg_secondary())
                    .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.riot_draft)),
            ),
            save_btn,
        ];
        if !saved_id.is_empty() {
            items.push(Btn::quiet("set-riot-cancel", "Cancel").on_press(
                move |s: &mut AppState| {
                    s.wp4.riot_draft = TextEdit::new(&saved_cancel);
                    s.wp4.riot_editing = false;
                },
            ));
        }
        controls(items)
    } else {
        controls(vec![
            Btn::quiet("set-riot-replace", "Replace")
                .aria_label("Replace Riot ID")
                .disabled(busy)
                .on_press(move |s: &mut AppState| {
                    s.wp4.riot_draft = TextEdit::new(&saved_id);
                    s.wp4.riot_editing = true;
                }),
            Btn::destructive("set-riot-remove", "Remove")
                .aria_label("Remove Riot ID")
                .disabled(busy)
                .on_press(|s: &mut AppState| s.wp4_save_riot_id(String::new())),
        ])
    };

    SetRow::new("Riot ID")
        .key("library-riot-id")
        .detail(detail)
        .error(error)
        .highlight(hi)
        .control(control)
        .build()
}

fn riot_baseline_row(s: &AppState, hi: bool) -> El {
    let summary = baseline_summary_parts(s.settings.riot_baseline.as_ref());
    let editing = s.wp4.riot_hours_editing;
    let busy = s.wp4.riot_hours_busy;
    let note = s.wp4.riot_hours_note.as_ref();
    let typed = [
        ("VALORANT", &s.wp4.riot_val_input.text),
        ("League of Legends", &s.wp4.riot_lol_input.text),
        ("Teamfight Tactics", &s.wp4.riot_tft_input.text),
    ];
    let wrong = typed.iter().find_map(|(game, raw)| {
        parse_hours_input(raw).is_err().then(|| {
            let raw = raw.trim();
            if raw.parse::<f64>().is_ok_and(|hours| hours <= 0.0) {
                format!("{game}: hours must be more than 0")
            } else {
                format!("{game}: “{raw}” isn’t a number of hours. Use digits, like 120 or 120.5")
            }
        })
    });
    let ready = wrong.is_none() && typed.iter().any(|(_, raw)| !raw.trim().is_empty());
    let detail = if let Some(n) = note.filter(|n| !n.error) {
        Some(n.text.clone())
    } else if busy {
        Some("Reading your hours…".into())
    } else if editing {
        Some(if ready {
            "Ready to save".into()
        } else {
            "Enter hours for at least one game. For your full history, request a Riot data export at privacy.riotgames.com".into()
        })
    } else if !summary.is_empty() {
        Some(summary.join(" · "))
    } else {
        Some("Hours played before Exo started counting".into())
    };
    let error = wrong
        .filter(|_| editing)
        .or_else(|| note.filter(|n| n.error).map(|n| n.text.clone()));

    let row_head = SetRow::new("Riot hours")
        .key("library-riot-hours")
        .detail(detail)
        .error(error)
        .highlight(hi);

    if !editing {
        return row_head
            .control(controls(vec![
                Btn::quiet("set-riot-sync-hours", "Sync hours")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4_sync_riot_hours()),
                Btn::quiet("set-riot-import-export", "Import export")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4_import_riot_export()),
                Btn::quiet("set-riot-edit-hours", "Edit")
                    .aria_label("Edit Riot hours")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4_begin_riot_hours_edit()),
            ]))
            .build();
    }

    let fields = row()
        .w_full()
        .gap(CONTROL_GAP)
        .flex_wrap()
        .child(compact_field(
            SETTINGS_HOURS_FIELD_W,
            text_input(&s.wp4.riot_val_input, type_body())
                .key("set-riot-val")
                .label("VALORANT starting hours")
                .w_full()
                .single_line()
                .color(FG)
                .placeholder("VALORANT (h)", fg_secondary())
                .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.riot_val_input)),
        ))
        .child(compact_field(
            SETTINGS_HOURS_FIELD_W,
            text_input(&s.wp4.riot_lol_input, type_body())
                .key("set-riot-lol")
                .label("League of Legends starting hours")
                .w_full()
                .single_line()
                .color(FG)
                .placeholder("League (h)", fg_secondary())
                .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.riot_lol_input)),
        ))
        .child(compact_field(
            SETTINGS_HOURS_FIELD_W,
            text_input(&s.wp4.riot_tft_input, type_body())
                .key("set-riot-tft")
                .label("Teamfight Tactics starting hours")
                .w_full()
                .single_line()
                .color(FG)
                .placeholder("TFT (h)", fg_secondary())
                .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.riot_tft_input)),
        ));
    let actions = row()
        .w_full()
        .gap(CONTROL_GAP)
        .justify_end()
        .flex_wrap()
        .child(
            Btn::quiet("set-riot-base-privacy", "Request export")
                .on_press(|s: &mut AppState| s.wp4_open_url(RIOT_PRIVACY_URL)),
        )
        .child(
            Btn::quiet("set-riot-base-cancel", "Cancel")
                .on_press(|s: &mut AppState| s.wp4.riot_hours_editing = false),
        )
        .child(
            Btn::quiet("set-riot-base-save", "Save starting hours")
                .disabled(!ready || busy)
                .on_press(|s: &mut AppState| s.wp4_save_riot_baseline()),
        );
    row_head.build_stacked(col().w_full().gap(10.0).child(fields).child(actions))
}

fn riot_rows(s: &AppState, rows: &mut Vec<El>, hi_id: bool, hi_hours: bool) {
    rows.push(riot_id_row(s, hi_id));
    if riot_id_saved(s) {
        rows.push(riot_baseline_row(s, hi_hours));
    }
}

pub(crate) fn riot_id_saved(s: &AppState) -> bool {
    s.settings
        .riot_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
}

pub(crate) fn riot_rows_shown(s: &AppState) -> bool {
    riot_id_saved(s)
        || settings_store_rows(&s.wp4.stores)
            .iter()
            .any(|store| store.store == "riot")
}

fn steam_offline_info(accounts: Option<&StoreAccounts>) -> Option<&exo_rpc::SteamAccountsInfo> {
    accounts
        .and_then(|a| a.steam.as_ref())
        .filter(|steam| steam.can_offline || steam.offline)
}

pub(crate) fn offline_row_shown(s: &AppState) -> bool {
    steam_offline_info(s.wp4.store_accounts.as_ref()).is_some()
        && settings_store_rows(&s.wp4.stores)
            .iter()
            .any(|store| store.store == "steam")
}

pub(crate) fn stores_to_get(s: &AppState) -> Vec<(StoreStatus, &'static str)> {
    available_store_rows(&s.wp4.stores)
        .into_iter()
        .filter_map(|store| {
            let url = store_client_download_url(&store.store)?;
            Some((store, url))
        })
        .collect()
}

pub fn stores_section(s: &AppState) -> Group {
    let hi = |id: &str| s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id);
    let installed = settings_store_rows(&s.wp4.stores);
    let missing = stores_to_get(s);
    let accounts = s.wp4.store_accounts.as_ref();
    let check_busy = s.wp4.store_check_busy;

    let check_btn = IconBtn::quiet(
        "set-stores-check",
        if check_busy {
            "Checking…"
        } else {
            "Check again"
        },
        icon_refresh(16.0, FG),
    )
    .busy(check_busy)
    .on_press(|s: &mut AppState| s.wp4_check_stores());

    let mut rows = Vec::new();

    if installed.is_empty() {
        rows.push(
            SetRow::new(if check_busy {
                "Looking for stores…"
            } else {
                "No supported stores found on this PC"
            })
            .key("library-stores")
            .detail(Some("Install a store below, then choose Check again"))
            .error(s.wp4.store_check_copy.clone())
            .highlight(hi("library-stores"))
            .build(),
        );
    } else {
        for store in &installed {
            render_installed_store(s, &mut rows, store, accounts, hi("library-stores"));
            if store.store == "riot" {
                riot_rows(
                    s,
                    &mut rows,
                    hi("library-riot-id"),
                    hi("library-riot-hours"),
                );
            }
        }
    }

    if !installed.is_empty()
        && let Some(ref copy) = s.wp4.store_check_copy
    {
        rows.push(row_note(copy.clone(), bad()));
    }

    let has_accounts = installed
        .iter()
        .any(|st| st.store == "steam" || st.store == "epic");

    if has_accounts && let Some(accts) = accounts {
        for added in &accts.epic.added {
            let key = added.key.clone();
            let removing = s.wp4.epic_removing_key.as_deref() == Some(added.key.as_str());
            let err = s
                .wp4
                .epic_remove_error
                .as_ref()
                .filter(|(k, _)| k == &added.key)
                .map(|(_, m)| m.clone());
            rows.push(
                SetRow::new(added.name.clone())
                    .key(format!("epic-added-{}", added.key))
                    .icon(store_logo_or_fallback("epic", 20.0))
                    .detail(Some(if removing {
                        "Removing…"
                    } else {
                        "Another Epic account on this PC"
                    }))
                    .error(err)
                    .control(
                        Btn::destructive(format!("epic-rem-{key}"), "Remove account…")
                            .aria_label(format!("Remove account, {}", added.name))
                            .disabled(removing)
                            .on_press(move |s: &mut AppState| {
                                s.wp4.epic_confirm_remove = Some(key.clone())
                            }),
                    )
                    .build(),
            );
        }
    }

    let riot_listed = installed.iter().any(|st| st.store == "riot");
    if !riot_listed && riot_id_saved(s) {
        riot_rows(
            s,
            &mut rows,
            hi("library-riot-id"),
            hi("library-riot-hours"),
        );
    }

    if !missing.is_empty() {
        let mut buttons = row().w_full().gap(CONTROL_GAP).flex_wrap();
        for (store, url) in missing {
            buttons = buttons.child(
                Btn::quiet(
                    format!("set-get-store-{}", store.store),
                    &store.display_name,
                )
                .icon(store_logo_or_fallback(&store.store, 16.0))
                .on_press(move |s: &mut AppState| s.wp4_open_url(url)),
            );
        }
        rows.push(
            SetRow::new("Get another store")
                .key("library-get-store")
                .detail(Some("Opens the store’s own download page"))
                .error(s.wp4.store_get_error.clone())
                .highlight(hi("library-get-store"))
                .build_stacked(buttons),
        );
    }

    if let Some(ref providers) = s.wp4.native_auth_providers {
        for provider in visible_native_auth_providers(providers) {
            rows.push(
                SetRow::new(provider.display_name.clone())
                    .key(format!("native-auth-{}", provider.provider))
                    .detail(Some(provider.note.clone()))
                    .control(text("Ready").font(type_detail()).color(good()))
                    .build(),
            );
        }
    }

    Group::card("Game stores", Some(check_btn), rows_of(rows))
}

fn render_installed_store(
    s: &AppState,
    rows: &mut Vec<El>,
    store: &StoreStatus,
    accounts: Option<&StoreAccounts>,
    hi: bool,
) {
    let id = &store.store;
    let (state_label, _) = store_state(store);
    let who = account_name(id, accounts);
    let connect = can_connect_store(store) && who.is_none();
    let handoff = signs_in_in_own_app(store);
    let open = !handoff && can_open_store_client(store);
    let show_account = accounts.is_some()
        && matches!(id.as_str(), "steam" | "riot" | "epic" | "gog" | "amazon")
        && (who.is_some() || id == "steam" || id == "riot");

    let busy = s.wp4.store_busy.get(id).copied();
    let acct_busy = s.wp4.account_busy_store.as_deref() == Some(id.as_str());
    let note = s.wp4.store_notes.get(id);
    let lib_line = if id == "steam" {
        s.wp4
            .steam_account
            .as_ref()
            .filter(|a| a.signed_in)
            .map(|a| {
                format!(
                    "Library: {}. Signed in.",
                    a.account_name.as_deref().unwrap_or("Steam account")
                )
            })
    } else {
        None
    };
    let status = match who.as_deref() {
        Some(name) if !name.is_empty() && !name.eq_ignore_ascii_case("signed in") => {
            format!("Signed in as {name}")
        }
        Some(name) if !name.is_empty() => name.to_string(),
        _ => state_label.to_string(),
    };
    let aside = s
        .wp4
        .account_line
        .get(id)
        .cloned()
        .or_else(|| note.filter(|n| !n.error).map(|n| n.text.clone()))
        .or(lib_line)
        .or_else(|| store_layout_note(store).map(str::to_string));
    let detail = match aside {
        Some(aside) => format!("{status} · {aside}"),
        None => status,
    };
    let error = s
        .wp4
        .account_error
        .get(id)
        .cloned()
        .or_else(|| note.filter(|n| n.error).map(|n| n.text.clone()));

    let mut items = Vec::new();

    if connect {
        let st_id = id.clone();
        let dn = store.display_name.clone();
        let signing = busy == Some(StoreActionKind::Connect);
        items.push(
            Btn::quiet(
                format!("set-store-connect-{id}"),
                if signing { "Signing in…" } else { "Sign in" },
            )
            .aria_label(format!(
                "{} to {}",
                if signing { "Signing in…" } else { "Sign in" },
                store.display_name
            ))
            .disabled(busy.is_some())
            .on_press(move |s: &mut AppState| s.wp4_connect_store(st_id.clone(), dn.clone())),
        );
    }
    if handoff {
        let st_id = id.clone();
        let dn = store.display_name.clone();
        items.push(
            Btn::quiet(
                format!("set-store-handoff-{id}"),
                format!("Open {}", store.display_name),
            )
            .disabled(busy.is_some())
            .on_press(move |s: &mut AppState| s.wp4_connect_store(st_id.clone(), dn.clone())),
        );
    }
    if open {
        let st_id = id.clone();
        let dn = store.display_name.clone();
        let opening = busy == Some(StoreActionKind::Open);
        items.push(
            Btn::quiet(
                format!("set-store-open-{id}"),
                if opening { "Opening…" } else { "Open" },
            )
            .aria_label(format!(
                "{} {}",
                if opening { "Opening…" } else { "Open" },
                store.display_name
            ))
            .disabled(busy.is_some())
            .on_press(move |s: &mut AppState| s.wp4_open_store(st_id.clone(), dn.clone())),
        );
    }
    if show_account {
        let st_id = id.clone();
        let menu_open = s.wp4.account_menu_store.as_deref() == Some(id.as_str());
        let first_key = accounts.and_then(|accts| {
            build_account_menu_items(s, id, accts)
                .first()
                .map(|entry| format!("acct-item-{id}-{}", entry.id))
        });
        let label = if acct_busy { "Switching…" } else { "Account" };
        items.push(
            Btn::quiet(format!("set-store-acct-{id}"), label)
                .aria_label(format!("{label}, {}", store.display_name))
                .trailing(icon_chevron_down(16.0, fg_secondary()))
                .expanded(menu_open)
                .disabled(busy.is_some() || acct_busy)
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.wp4.account_menu_confirm_id = None;
                    if menu_open {
                        s.wp4.account_menu_store = None;
                    } else {
                        s.wp4.account_menu_store = Some(st_id.clone());
                        if let Some(ref fk) = first_key {
                            tx.focus(fk.clone(), true);
                        }
                    }
                }),
        );
    }

    rows.push(
        SetRow::new(store.display_name.clone())
            .key(format!("set-store-row-{id}"))
            .icon(store_logo_or_fallback(id, 20.0))
            .detail(Some(detail))
            .error(error)
            .highlight(hi && id == "steam")
            .control(controls(items))
            .build(),
    );

    if id == "steam" && s.wp4.steam_panel_open {
        rows.push(steam_library_panel(s));
    }

    if id == "steam"
        && let Some(steam_info) = steam_offline_info(accounts)
    {
        let pending = s.wp4.steam_offline_pending;
        let checked = pending.unwrap_or(steam_info.offline);
        let offline_hi = s
            .wp4
            .highlight_row
            .is_some_and(|(rid, _)| rid == "library-steam-offline");
        rows.push(
            SetRow::new("Offline mode")
                .key("library-steam-offline")
                .icon(store_logo_or_fallback("steam", 20.0))
                .detail(s.wp4.steam_offline_line.clone().or_else(|| {
                    Some(if pending.is_some() {
                        "Restarting Steam…".to_string()
                    } else {
                        "Restarts Steam to play without a connection".to_string()
                    })
                }))
                .error(s.wp4.steam_offline_error.clone())
                .highlight(offline_hi)
                .control(
                    Switch::new("set-steam-offline", "Offline mode, Steam", checked)
                        .disabled(pending.is_some())
                        .on_press(move |s: &mut AppState| s.wp4_steam_set_offline(!checked)),
                )
                .build(),
        );
    }
}

pub fn shaders_section(s: &AppState) -> Option<Group> {
    if !s.wp4.shaders_present {
        return None;
    }
    let hi = s
        .wp4
        .highlight_row
        .is_some_and(|(rid, _)| rid == "library-shaders");
    let on = s.wp4.shaders_auto;
    let row = SetRow::new("Improve shader pre-compiling")
        .key("library-shaders")
        .detail(Some(
            "Adds a small support file to supported games to reduce shader stutter.",
        ))
        .error(s.wp4.shaders_error.clone())
        .highlight(hi)
        .control(
            Switch::new("set-shaders-auto", "Improve shader pre-compiling", on)
                .on_press(move |s: &mut AppState| s.wp4_set_shaders_auto(!on)),
        )
        .build();
    Some(group("Shaders", vec![row]))
}

fn visible_native_auth_providers(
    providers: &[exo_rpc::NativeAuthProviderStatus],
) -> Vec<&exo_rpc::NativeAuthProviderStatus> {
    providers.iter().filter(|p| p.available).collect()
}

#[cfg(test)]
mod native_auth_fallback_tests {
    use super::visible_native_auth_providers;
    use exo_rpc::NativeAuthProviderStatus;

    #[test]
    fn hides_unconfigured_providers_so_no_dead_native_rows_render() {
        let all_missing = vec![
            NativeAuthProviderStatus {
                provider: "spotify".into(),
                display_name: "Spotify".into(),
                flow: "pkce-system-browser".into(),
                available: false,
                note: "Using classic sign-in for Spotify.".into(),
            },
            NativeAuthProviderStatus {
                provider: "discord".into(),
                display_name: "Discord".into(),
                flow: "pkce-system-browser".into(),
                available: false,
                note: "Using classic sign-in for Discord.".into(),
            },
            NativeAuthProviderStatus {
                provider: "epic".into(),
                display_name: "Epic Games".into(),
                flow: "pkce-system-browser".into(),
                available: false,
                note: "Using classic sign-in for Epic Games.".into(),
            },
        ];
        assert!(visible_native_auth_providers(&all_missing).is_empty());

        let mut mixed = all_missing;
        mixed[0].available = true;
        let visible = visible_native_auth_providers(&mixed);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].provider, "spotify");
    }

    #[test]
    fn store_account_menu_is_kit_context_menu_and_disabled_controls_ignore_clicks() {
        use crate::pc_state::SettingsSection;
        use crate::settings_shell::tests::{app_settings, settled};

        let mut s = app_settings(SettingsSection::Library);
        s.wp4.stores = vec![exo_rpc::StoreStatus {
            store: "steam".into(),
            display_name: "Steam".into(),
            client_present: Some(true),
            signed_in: true,
            ..Default::default()
        }];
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
        let mut rt = settled(s, (1280.0, 800.0));

        let (x, y) = rt.find("set-store-acct-steam").expect("account button");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.1);
        rt.settle_all();
        rt.frame(0.2);

        assert_eq!(rt.state.wp4.account_menu_store.as_deref(), Some("steam"));
        assert!(rt.presented("acct-menu-panel-steam-menu").is_some());
        assert!(rt.presented("acct-item-steam-switch:u1").is_some());
        let focused = rt
            .elements()
            .into_iter()
            .find(|el| el.focused)
            .and_then(|el| el.key);
        assert_eq!(
            focused.as_deref(),
            Some("acct-item-steam-switch:u1"),
            "opening store account menu must focus the first item"
        );
        let has_menu_role = rt
            .elements()
            .into_iter()
            .any(|el| el.key.as_deref() == Some("acct-menu-panel-steam-menu") && el.role == "menu");
        assert!(has_menu_role, "store account menu must expose role menu");
        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("\"o\":\"menuitem\""),
            "store account menu rows must expose role menuitem: {a11y}"
        );
        assert!(
            a11y.contains("acct-item-steam-switch:u1") && a11y.contains("\"c\":\"true\""),
            "active store account row must expose checked state: {a11y}"
        );

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(0.3);
        assert!(
            rt.state.wp4.account_menu_store.is_none(),
            "Escape must close the store account menu"
        );

        rt.update(|s, _| {
            s.wp4.steam_offline_pending = Some(true);
            s.wp4.store_check_busy = true;
        });
        rt.frame(0.4);
        rt.settle_all();
        rt.frame(0.5);
        let (ox, oy) = rt.find("set-steam-offline").expect("offline switch");
        rt.pointer_move(ox, oy);
        rt.pointer_down(ox, oy);
        rt.pointer_up(ox, oy);
        rt.frame(0.6);
        assert_eq!(
            rt.state.wp4.steam_offline_pending,
            Some(true),
            "busy offline switch must ignore clicks"
        );
    }
}
