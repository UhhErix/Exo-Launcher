use crate::pc_state::SettingsSection;
use crate::settings_shell::{Group, SetRow, card_note, controls, divider, settings_card};
use crate::settings_state::{
    RIOT_PRIVACY_URL, SteamSignInMode, StoreActionKind, account_name, available_store_rows,
    baseline_summary_parts, can_connect_store, can_open_store_client, is_valid_riot_id,
    parse_hours_input, settings_store_rows, signs_in_in_own_app, store_client_download_url,
    store_layout_note, store_state,
};
use crate::state::{AppState, InputMode};
use exo_kit::{
    BG, Btn, ContextMenuSpec, FG, MenuAnchor, MenuEntry, MenuItem, RADIUS_PANEL, RADIUS_SMALL,
    SETTINGS_ROW_PAD_X, SETTINGS_ROW_PAD_Y, Switch, bad, context_menu_layers_live, control_border,
    fg_muted, glass_still_control_fill, good, icon_chevron_down, nested_radius, scaled,
    store_logo_or_fallback, type_body, type_section, type_small,
};
use exo_rpc::{
    METHOD_ACCOUNTS_ADD, METHOD_ACCOUNTS_EPIC_ADD, METHOD_ACCOUNTS_EPIC_IMPORT,
    METHOD_ACCOUNTS_EPIC_NEW_LAUNCHER, METHOD_ACCOUNTS_REMOVE, METHOD_ACCOUNTS_SIGN_OUT,
    METHOD_ACCOUNTS_SWITCH, StoreAccounts, StoreStatus,
};
use rune::{
    Align, Cursor, El, OtpInput, PasswordInput, QrCode, QrView, Side, TextEdit, TextStyle, col,
    edit_access, el, row, text, text_input,
};
use serde_json::{Value, json};
use std::rc::Rc;

const QR_TILE_RADIUS: f32 = nested_radius(RADIUS_PANEL, 1.0, SETTINGS_ROW_PAD_X);

fn field_box(input: El, w: Option<f32>) -> El {
    let mut r = row()
        .h(34.0)
        .px(10.0)
        .center_y()
        .cursor(Cursor::Text)
        .radius(RADIUS_SMALL)
        .fill(glass_still_control_fill())
        .border(1.0, control_border())
        .child(input);
    if let Some(width) = w {
        r = r.w(width);
    } else {
        r = r.grow(1.0).min_w(0.0);
    }
    r
}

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

pub fn account_menu_layers(s: &AppState) -> Vec<El> {
    if !s.settings_open || s.pc.settings_section.tab() != SettingsSection::Library {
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
    let mut menu_entries = Vec::with_capacity(entries.len() + 2);
    let mut danger_sep_added = false;
    for entry in entries {
        if entry.danger && !danger_sep_added && !menu_entries.is_empty() {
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
        let action = entry.action;
        let has_confirm = entry.confirm.is_some();
        let confirm_id = entry.id.clone();
        let confirm_focus = format!("acct-go-{store}-{}", entry.id);
        let st_reopen = store.to_string();
        let mut item = MenuItem::new(format!("acct-item-{store}-{}", entry.id), entry.label);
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

fn steam_library_panel(s: &AppState) -> El {
    let mode = s.wp4.steam_mode;
    let step = s.wp4.steam_step.as_ref();
    let busy = s.wp4.steam_busy;
    let ended = step.is_some_and(|st| st.state == "expired" || st.state == "failed");

    let body = match mode {
        SteamSignInMode::Qr => {
            let qr_slot = if let Some(url) = step
                .filter(|st| st.state == "waiting")
                .and_then(|st| st.challenge_url.as_deref())
            {
                match QrCode::encode(url) {
                    Ok(code) => QrView::new(&code)
                        .size(160.0)
                        .label("Steam sign-in code")
                        .build()
                        .radius(QR_TILE_RADIUS),
                    Err(_) => el()
                        .size(160.0, 160.0)
                        .radius(QR_TILE_RADIUS)
                        .fill(BG)
                        .border(1.0, control_border())
                        .center()
                        .child(text("Invalid QR").font(type_small()).color(fg_muted())),
                }
            } else if ended {
                el().size(160.0, 160.0)
                    .radius(QR_TILE_RADIUS)
                    .fill(BG)
                    .border(1.0, control_border())
                    .center()
                    .child(
                        Btn::primary("steam-qr-new", "Get a new code")
                            .disabled(busy)
                            .on_press(|s: &mut AppState| s.wp4_steam_start_qr()),
                    )
            } else {
                el().size(160.0, 160.0)
                    .radius(QR_TILE_RADIUS)
                    .fill(BG)
                    .border(1.0, control_border())
                    .center()
                    .child(text("Getting code…").font(type_small()).color(fg_muted()))
            };

            let mut steps = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .child(
                    text("Scan with the Steam app")
                        .font(type_section())
                        .color(FG)
                        .wrap(),
                )
                .child(
                    text("1. Open the Steam app on your phone.")
                        .font(type_small())
                        .color(fg_muted())
                        .wrap(),
                )
                .child(
                    text("2. Tap the scan button in the app.")
                        .font(type_small())
                        .color(fg_muted())
                        .wrap(),
                )
                .child(
                    text("3. Point it at this code and approve the sign-in.")
                        .font(type_small())
                        .color(fg_muted())
                        .wrap(),
                );
            if ended {
                let err = step
                    .and_then(|st| st.message.clone())
                    .unwrap_or_else(|| "Couldn’t start sign-in. Try again.".into());
                steps = steps.child(text(err).font(type_small()).color(bad()).wrap());
            }

            row()
                .w_full()
                .gap(20.0)
                .items_start()
                .child(qr_slot)
                .child(steps)
        }
        SteamSignInMode::Password => {
            if step.is_some_and(|st| st.state == "guard") {
                let can = !s.wp4.steam_guard.is_empty() && !busy;
                let btn = Btn::primary("steam-guard-submit", "Continue")
                    .disabled(!can)
                    .on_press(|s: &mut AppState| s.wp4_steam_submit_guard());
                col()
                    .w_full()
                    .gap(10.0)
                    .child(text("Steam Guard code").font(type_section()).color(FG))
                    .child(
                        row()
                            .w_full()
                            .gap(12.0)
                            .center_y()
                            .child(
                                OtpInput::new(&s.wp4.steam_guard)
                                    .key("steam-guard-input")
                                    .label("Steam Guard code")
                                    .box_size(40.0, 44.0)
                                    .gap(8.0)
                                    .radius(RADIUS_SMALL)
                                    .fill(glass_still_control_fill())
                                    .border(control_border(), FG)
                                    .color(FG)
                                    .text_style(TextStyle::new(scaled(16.0), 600.0))
                                    .disabled(busy)
                                    .on_state(|s: &mut AppState| &mut s.wp4.steam_guard)
                                    .on_complete(|s: &mut AppState, _, _| {
                                        s.wp4_steam_submit_guard()
                                    })
                                    .build(),
                            )
                            .child(btn),
                    )
            } else if step.is_some_and(|st| st.state == "approve") {
                text("Approve the sign-in in the Steam app on your phone.")
                    .font(type_section())
                    .color(FG)
                    .wrap()
            } else if step.is_none() || ended {
                let can = !s.wp4.steam_user.text.trim().is_empty()
                    && !s.wp4.steam_pass.text.is_empty()
                    && !busy;
                let btn = Btn::primary("steam-pass-submit", "Sign in")
                    .disabled(!can)
                    .on_press(|s: &mut AppState| s.wp4_steam_submit_password());
                let mut form = col().w_full().gap(10.0).child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(4.0)
                                .child(text("Username").font(type_small()).color(fg_muted()))
                                .child(field_box(
                                    text_input(&s.wp4.steam_user, type_body())
                                        .key("steam-user-input")
                                        .label("Username")
                                        .w_full()
                                        .single_line()
                                        .color(FG)
                                        .on_edit(edit_access(|s: &mut AppState| {
                                            &mut s.wp4.steam_user
                                        })),
                                    None,
                                )),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(4.0)
                                .child(text("Password").font(type_small()).color(fg_muted()))
                                .child(field_box(
                                    PasswordInput::new(&s.wp4.steam_pass, type_body())
                                        .key("steam-pass-input")
                                        .label("Password")
                                        .color(FG)
                                        .disabled(busy)
                                        .on_edit(|s: &mut AppState| &mut s.wp4.steam_pass)
                                        .on_submit(|s: &mut AppState, _| {
                                            s.wp4_steam_submit_password()
                                        })
                                        .build()
                                        .w_full(),
                                    None,
                                )),
                        ),
                );
                if ended {
                    let err = step
                        .and_then(|st| st.message.clone())
                        .unwrap_or_else(|| "Couldn’t start sign-in. Try again.".into());
                    form = form.child(text(err).font(type_small()).color(bad()).wrap());
                }
                form.child(row().child(btn))
            } else {
                text("Signing in to Steam…")
                    .font(type_small())
                    .color(fg_muted())
            }
        }
    };

    let mode_switch = if mode == SteamSignInMode::Qr {
        Btn::secondary("steam-use-pass", "Use a password instead")
            .on_press(|s: &mut AppState| s.wp4_steam_switch_mode(SteamSignInMode::Password))
    } else {
        Btn::secondary("steam-use-qr", "Scan a code instead")
            .on_press(|s: &mut AppState| s.wp4_steam_switch_mode(SteamSignInMode::Qr))
    };

    col()
        .key("steam-library-panel")
        .w_full()
        .px(SETTINGS_ROW_PAD_X)
        .py(SETTINGS_ROW_PAD_Y + 4.0)
        .gap(14.0)
        .fill(BG)
        .child(body)
        .child(
            row().gap(8.0).center_y().child(mode_switch).child(
                Btn::secondary("steam-panel-cancel", "Cancel")
                    .on_press(|s: &mut AppState| s.wp4_steam_close_panel()),
            ),
        )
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
    let detail = s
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

    let control = if editing {
        let next_save = draft.clone();
        let saved_cancel = saved_id.clone();
        let save_btn = Btn::secondary("set-riot-save", "Save Riot ID")
            .disabled(!ready || busy)
            .on_press(move |s: &mut AppState| {
                s.wp4_save_riot_id(next_save.clone());
            });
        let mut r = row()
            .gap(8.0)
            .center_y()
            .child(field_box(
                text_input(&s.wp4.riot_draft, type_body())
                    .key("set-riot-id-input")
                    .label("Riot ID")
                    .w_full()
                    .single_line()
                    .color(FG)
                    .placeholder("Name#TAG", fg_muted())
                    .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.riot_draft)),
                Some(180.0),
            ))
            .child(save_btn);
        if !saved_id.is_empty() {
            r = r.child(Btn::secondary("set-riot-cancel", "Cancel").on_press(
                move |s: &mut AppState| {
                    s.wp4.riot_draft = TextEdit::new(&saved_cancel);
                    s.wp4.riot_editing = false;
                },
            ));
        }
        r
    } else {
        row()
            .gap(8.0)
            .center_y()
            .child(text(saved_id.clone()).font(type_small()).color(good()))
            .child(
                Btn::secondary("set-riot-replace", "Replace Riot ID")
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| {
                        s.wp4.riot_draft = TextEdit::new(&saved_id);
                        s.wp4.riot_editing = true;
                    }),
            )
            .child(
                Btn::secondary("set-riot-remove", "Remove Riot ID")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4_save_riot_id(String::new())),
            )
    };

    let row = SetRow::new("Riot ID")
        .key("library-riot-id")
        .detail(detail)
        .error(error)
        .highlight(hi);
    if editing {
        row.build_stacked(control)
    } else {
        row.control(control).build()
    }
}

fn riot_baseline_row(s: &AppState, hi: bool) -> El {
    let summary = baseline_summary_parts(s.settings.riot_baseline.as_ref());
    let editing = s.wp4.riot_hours_editing;
    let busy = s.wp4.riot_hours_busy;
    let note = s.wp4.riot_hours_note.as_ref();
    let detail = if let Some(n) = note.filter(|n| !n.error) {
        Some(n.text.clone())
    } else if editing {
        Some("Need day-one history? Request Riot data export at privacy.riotgames.com".into())
    } else if !summary.is_empty() {
        Some(summary.join(" · "))
    } else {
        None
    };
    let error = note.filter(|n| n.error).map(|n| n.text.clone());

    let control = if editing {
        let v = parse_hours_input(&s.wp4.riot_val_input.text);
        let l = parse_hours_input(&s.wp4.riot_lol_input.text);
        let t = parse_hours_input(&s.wp4.riot_tft_input.text);
        let ready =
            matches!((v, l, t), (Ok(a), Ok(b), Ok(c)) if a.is_some() || b.is_some() || c.is_some());
        let save_btn = Btn::secondary("set-riot-base-save", "Save starting hours")
            .disabled(!ready || busy)
            .on_press(|s: &mut AppState| s.wp4_save_riot_baseline());
        row()
            .gap(6.0)
            .center_y()
            .child(field_box(
                text_input(&s.wp4.riot_val_input, type_small())
                    .key("set-riot-val")
                    .label("VALORANT starting hours")
                    .w_full()
                    .single_line()
                    .color(FG)
                    .placeholder("VALORANT (h)", fg_muted())
                    .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.riot_val_input)),
                Some(96.0),
            ))
            .child(field_box(
                text_input(&s.wp4.riot_lol_input, type_small())
                    .key("set-riot-lol")
                    .label("League of Legends starting hours")
                    .w_full()
                    .single_line()
                    .color(FG)
                    .placeholder("League (h)", fg_muted())
                    .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.riot_lol_input)),
                Some(88.0),
            ))
            .child(field_box(
                text_input(&s.wp4.riot_tft_input, type_small())
                    .key("set-riot-tft")
                    .label("Teamfight Tactics starting hours")
                    .w_full()
                    .single_line()
                    .color(FG)
                    .placeholder("TFT (h)", fg_muted())
                    .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.riot_tft_input)),
                Some(76.0),
            ))
            .child(save_btn)
            .child(
                Btn::secondary("set-riot-base-privacy", "Request export")
                    .on_press(|s: &mut AppState| s.wp4_open_url(RIOT_PRIVACY_URL)),
            )
            .child(
                Btn::secondary("set-riot-base-cancel", "Cancel")
                    .on_press(|s: &mut AppState| s.wp4.riot_hours_editing = false),
            )
    } else {
        row()
            .gap(8.0)
            .center_y()
            .child(
                Btn::secondary("set-riot-sync-hours", "Sync hours")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4_sync_riot_hours()),
            )
            .child(
                Btn::secondary("set-riot-import-export", "Import export")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4_import_riot_export()),
            )
            .child(
                Btn::secondary("set-riot-edit-hours", "Edit")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4_begin_riot_hours_edit()),
            )
    };

    let row = SetRow::new("Riot hours")
        .key("library-riot-hours")
        .detail(detail)
        .error(error)
        .highlight(hi);
    if editing {
        row.build_stacked(control)
    } else {
        row.control(control).build()
    }
}

fn riot_rows(s: &AppState, card: El, hi_id: bool, hi_hours: bool) -> El {
    let mut card = card.child(divider()).child(riot_id_row(s, hi_id));
    if s.settings
        .riot_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
    {
        card = card.child(divider()).child(riot_baseline_row(s, hi_hours));
    }
    card
}

pub fn stores_section(s: &AppState) -> Group {
    let hi = |id: &str| s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id);
    let installed = settings_store_rows(&s.wp4.stores);
    let missing = available_store_rows(&s.wp4.stores);
    let accounts = s.wp4.store_accounts.as_ref();
    let check_busy = s.wp4.store_check_busy;

    let check_btn = Btn::secondary(
        "set-stores-check",
        if check_busy {
            "Checking…"
        } else {
            "Check again"
        },
    )
    .disabled(check_busy)
    .on_press(|s: &mut AppState| s.wp4_check_stores());

    let mut card = settings_card();

    if installed.is_empty() {
        card = card.child(
            SetRow::new(if check_busy {
                "Looking for stores…"
            } else {
                "No supported stores found on this PC"
            })
            .key("library-stores")
            .error(s.wp4.store_check_copy.clone())
            .highlight(hi("library-stores"))
            .build(),
        );
    } else {
        for (idx, store) in installed.iter().enumerate() {
            if idx > 0 {
                card = card.child(divider());
            }
            card = render_installed_store(s, card, store, accounts, hi("library-stores"));
            if store.store == "riot" {
                card = riot_rows(s, card, hi("library-riot-id"), hi("library-riot-hours"));
            }
        }
    }

    if !installed.is_empty()
        && let Some(ref copy) = s.wp4.store_check_copy
    {
        card = card.child(divider()).child(card_note(copy.clone(), bad()));
    }

    let has_accounts = installed
        .iter()
        .any(|st| st.store == "steam" || st.store == "epic");

    if has_accounts && let Some(accts) = accounts {
        for added in &accts.epic.added {
            let key = added.key.clone();
            let confirming = s.wp4.epic_confirm_remove.as_deref() == Some(added.key.as_str());
            let removing = s.wp4.epic_removing_key.as_deref() == Some(added.key.as_str());
            let err = s
                .wp4
                .epic_remove_error
                .as_ref()
                .filter(|(k, _)| k == &added.key)
                .map(|(_, m)| m.clone());
            let ctrl = if confirming {
                controls(vec![
                    Btn::secondary(format!("epic-rem-cancel-{key}"), "Cancel")
                        .on_press(|s: &mut AppState| s.wp4.epic_confirm_remove = None),
                    Btn::danger(format!("epic-rem-go-{key}"), "Remove account?")
                        .armed(true)
                        .disabled(removing)
                        .on_press(move |s: &mut AppState| s.wp4_epic_remove_added(key.clone())),
                ])
            } else {
                Btn::secondary(format!("epic-rem-{key}"), "Remove account")
                    .disabled(removing)
                    .on_press(move |s: &mut AppState| s.wp4.epic_confirm_remove = Some(key.clone()))
            };
            card = card.child(divider()).child(
                SetRow::new(added.name.clone())
                    .key(format!("epic-added-{}", added.key))
                    .icon(store_logo_or_fallback("epic", 20.0))
                    .error(err)
                    .control(ctrl)
                    .build(),
            );
        }
    }

    let riot_listed = installed.iter().any(|st| st.store == "riot");
    let riot_id_set = s
        .settings
        .riot_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty());
    if !riot_listed && riot_id_set {
        card = riot_rows(s, card, hi("library-riot-id"), hi("library-riot-hours"));
    }

    if !missing.is_empty() {
        let mut chips = row().w_full().gap(8.0).flex_wrap();
        for store in missing {
            if let Some(url) = store_client_download_url(&store.store) {
                chips = chips.child(
                    Btn::secondary(
                        format!("set-get-store-{}", store.store),
                        &store.display_name,
                    )
                    .icon(store_logo_or_fallback(&store.store, 14.0))
                    .on_press(move |s: &mut AppState| s.wp4_open_url(url)),
                );
            }
        }
        let get_box = SetRow::new("Get another store")
            .key("library-get-store")
            .error(s.wp4.store_get_error.clone())
            .highlight(hi("library-get-store"))
            .build_stacked(chips);
        card = card.child(divider()).child(get_box);
    }

    if let Some(ref providers) = s.wp4.native_auth_providers {
        for provider in visible_native_auth_providers(providers) {
            card = card.child(divider()).child(
                SetRow::new(provider.display_name.clone())
                    .key(format!("native-auth-{}", provider.provider))
                    .detail(Some(provider.note.clone()))
                    .control(text("Ready").font(type_small()).color(good()))
                    .build(),
            );
        }
    }

    Group::card("Game stores", Some(check_btn), card)
}
fn render_installed_store(
    s: &AppState,
    mut card: El,
    store: &StoreStatus,
    accounts: Option<&StoreAccounts>,
    hi: bool,
) -> El {
    let id = &store.store;
    let (state_label, state_on) = store_state(store);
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
    let detail = s
        .wp4
        .account_line
        .get(id)
        .cloned()
        .or_else(|| note.filter(|n| !n.error).map(|n| n.text.clone()))
        .or(lib_line)
        .or_else(|| store_layout_note(store).map(str::to_string));
    let error = s
        .wp4
        .account_error
        .get(id)
        .cloned()
        .or_else(|| note.filter(|n| n.error).map(|n| n.text.clone()));

    let mut controls = row().gap(8.0).center_y().child(
        text(who.unwrap_or_else(|| state_label.to_string()))
            .font(type_small())
            .color(if state_on { good() } else { fg_muted() }),
    );

    if connect {
        let st_id = id.clone();
        let dn = store.display_name.clone();
        controls = controls.child(
            Btn::secondary(
                format!("set-store-connect-{id}"),
                if busy == Some(StoreActionKind::Connect) {
                    "Signing in…"
                } else {
                    "Sign in"
                },
            )
            .disabled(busy.is_some())
            .on_press(move |s: &mut AppState| s.wp4_connect_store(st_id.clone(), dn.clone())),
        );
    }
    if handoff {
        let st_id = id.clone();
        let dn = store.display_name.clone();
        controls = controls.child(
            Btn::secondary(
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
        controls = controls.child(
            Btn::secondary(
                format!("set-store-open-{id}"),
                if busy == Some(StoreActionKind::Open) {
                    "Opening…"
                } else {
                    "Open"
                },
            )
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
        controls = controls.child(
            Btn::secondary(
                format!("set-store-acct-{id}"),
                if acct_busy { "Switching…" } else { "Account" },
            )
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
            })
            .child(icon_chevron_down(12.0, fg_muted())),
        );
    }

    card = card.child(
        SetRow::new(store.display_name.clone())
            .key(format!("set-store-row-{id}"))
            .icon(store_logo_or_fallback(id, 22.0))
            .detail(detail)
            .error(error)
            .highlight(hi && id == "steam")
            .control(controls)
            .build(),
    );

    if id == "steam" && s.wp4.steam_panel_open {
        card = card.child(divider()).child(steam_library_panel(s));
    }

    if id == "steam"
        && let Some(steam_info) = accounts.and_then(|a| a.steam.as_ref())
        && (steam_info.can_offline || steam_info.offline)
    {
        let pending = s.wp4.steam_offline_pending;
        let checked = pending.unwrap_or(steam_info.offline);
        let offline_hi = s
            .wp4
            .highlight_row
            .is_some_and(|(rid, _)| rid == "library-steam-offline");
        card = card.child(divider()).child(
            SetRow::new("Offline mode")
                .key("library-steam-offline")
                .icon(store_logo_or_fallback("steam", 20.0))
                .detail(s.wp4.steam_offline_line.clone())
                .error(s.wp4.steam_offline_error.clone())
                .highlight(offline_hi)
                .control(
                    Switch::new("set-steam-offline", "Steam offline mode", checked)
                        .disabled(pending.is_some())
                        .on_press(move |s: &mut AppState| s.wp4_steam_set_offline(!checked)),
                )
                .build(),
        );
    }

    card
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
    let card = settings_card().child(
        SetRow::new("Improve shader pre-compiling")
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
            .build(),
    );
    Some(Group::card("Shaders", None, card))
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
