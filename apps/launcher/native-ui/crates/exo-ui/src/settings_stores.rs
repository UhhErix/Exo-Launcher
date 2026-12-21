use crate::settings_shell::{Group, SetRow, controls, divider, row_note, rows_of, text_field_for};
use crate::settings_state::SettingsSection;
use crate::settings_state::{
    SteamSignInMode, StoreActionKind, account_name, available_store_rows, can_connect_store,
    can_open_store_client, first_available_store_id, settings_store_rows, signs_in_in_own_app,
    store_client_download_url, store_layout_note, store_state,
};
use crate::state::{AppState, InputMode};
use exo_kit::{
    BG, Btn, CONTROL_GAP, ContextMenuSpec, FG, IconBtn, MenuAnchor, MenuEntry, MenuItem, QR_TILE,
    RADIUS_FIELD, RADIUS_SMALL, SETTINGS_FIELD_W, Switch, bad, context_menu_layers_live,
    fg_secondary, fg_tertiary, good, hairline, hairline_strong, icon_chevron_right, icon_download,
    icon_external, icon_refresh, icon_trash, icon_user, icon_user_plus, scaled, type_body,
    type_detail, type_row_title,
};
use exo_kit::{OtpInput, PasswordInput, QrCode, QrView};
use exo_rpc::{
    METHOD_ACCOUNTS_ADD, METHOD_ACCOUNTS_EPIC_ADD, METHOD_ACCOUNTS_EPIC_IMPORT,
    METHOD_ACCOUNTS_EPIC_NEW_LAUNCHER, METHOD_ACCOUNTS_REMOVE, METHOD_ACCOUNTS_SIGN_OUT,
    METHOD_ACCOUNTS_SWITCH, StoreAccounts, StoreStatus,
};
use rune::{Align, El, Side, TextStyle, col, edit_access, el, row, text, text_input};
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
                        label: "Sign in to Steam".into(),
                        checked: false,
                        danger: false,
                        confirm: None,
                        action: AccountMenuAction::SteamLibraryBegin,
                    });
                }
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
    let _sheet = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(store) = s.wp4.account_menu_store.as_deref() else {
        return Vec::new();
    };
    let Some(accounts) = s.wp4.store_accounts.as_ref() else {
        return Vec::new();
    };
    let busy = s.wp4.account_busy_store.is_some() || s.wp4.store_busy.contains_key(store);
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
                .disabled(busy)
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
                    tx.focus(back_key.clone(), s.arrival_ring(tx));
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
        item = item.disabled(busy).on_select(move |s: &mut AppState, tx| {
            if has_confirm {
                s.wp4.account_menu_store = Some(st_reopen.clone());
                s.wp4.account_menu_confirm_id = Some(confirm_id.clone());
                tx.focus(confirm_focus.clone(), s.arrival_ring(tx));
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
        &["top-bar"],
    )
}

pub fn get_store_menu_layers(s: &AppState) -> Vec<El> {
    if !s.settings_open
        || !s.wp4.get_store_menu_open
        || s.pc.settings_section.tab() != SettingsSection::Library
        || !s.pc.settings_query.text.trim().is_empty()
    {
        return Vec::new();
    }
    let _sheet = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let missing = stores_to_get(s);
    if missing.is_empty() {
        return Vec::new();
    }
    let entries: Vec<MenuEntry<AppState>> = missing
        .into_iter()
        .map(|(store, url)| {
            MenuEntry::item(
                MenuItem::new(
                    format!("set-get-store-{}", store.store),
                    store.display_name.clone(),
                )
                .on_select(move |s: &mut AppState, _| s.wp4_open_url(url)),
            )
        })
        .collect();
    let trigger_key = "set-get-store-trigger";
    context_menu_layers_live(
        ContextMenuSpec {
            id: "set-get-store-menu".into(),
            anchor: MenuAnchor::Element {
                key: trigger_key.into(),
                side: Side::Bottom,
                align: Align::End,
                gap: 6.0,
            },
            width: 240.0,
            open_submenu: None,
            return_focus: Some(trigger_key.into()),
            gamepad_focus: s.input_mode == InputMode::Gamepad,
            entries,
            on_dismiss: Rc::new(|s: &mut AppState, _| {
                s.wp4.get_store_menu_open = false;
            }),
            on_submenu: Rc::new(|_, _, _| {}),
        },
        &["top-bar"],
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
    }
}

fn qr_tile(child: El) -> El {
    el().size(QR_TILE, QR_TILE)
        .radius(QR_TILE_RADIUS)
        .fill(BG)
        .box_shadow(rune::Shadow {
            spread: 1.0,
            color: hairline(),
            inset: true,
            ..rune::Shadow::default()
        })
        .center()
        .child(child)
}

fn quiet_words(words: &str) -> El {
    text(words.to_string())
        .font(type_detail())
        .color(fg_secondary())
        .wrap()
}

fn steam_field(label: &str, key: &str, input: El) -> El {
    SetRow::new(label)
        .control(
            el().w(scaled(SETTINGS_FIELD_W))
                .child(text_field_for::<AppState>(key, input)),
        )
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
                .gap(exo_kit::SPACE_8)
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
                .py(exo_kit::SPACE_12)
                .gap(exo_kit::ACTION_GAP)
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
                                .gap(exo_kit::SPACE_8)
                                .radius(RADIUS_SMALL)
                                .fill(BG)
                                .border(hairline_strong(), FG)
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
                        "steam-user-input",
                        text_input(&s.wp4.steam_user, type_body())
                            .key("steam-user-input")
                            .label("Username")
                            .w_full()
                            .single_line()
                            .color(FG)
                            .placeholder("Steam username", fg_tertiary())
                            .on_edit(edit_access(|s: &mut AppState| &mut s.wp4.steam_user)),
                    ))
                    .child(steam_field(
                        "Password",
                        "steam-pass-input",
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
                .py(exo_kit::SPACE_12)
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
    let first_missing = if installed.is_empty()
        && (s.wp4.store_list_loading || s.wp4.store_list_error.is_some() || s.reconnecting)
    {
        None
    } else {
        first_available_store_id(&s.wp4.stores)
    };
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
    if let Some(problem) = s.feedback.component.as_deref() {
        rows.push(
            SetRow::new("Components")
                .key("settings-components")
                .error(Some(problem))
                .control(
                    exo_kit::Btn::quiet("settings-components-retry", "Try again")
                        .busy(check_busy)
                        .on_press(AppState::wp4_check_stores),
                )
                .build(),
        );
    }
    let mut outages = s.feedback.outages.values().collect::<Vec<_>>();
    outages.sort_by_key(|outage| &outage.store);
    for outage in outages {
        let store = outage.store.clone();
        let action = if store == "steam" && outage.can_play_offline {
            let key = format!("offline:{store}");
            exo_kit::Btn::quiet(
                "settings-steam-offline",
                if s.is_confirm_armed("settings-steam-offline") {
                    "Restart Steam offline?"
                } else {
                    "Play offline"
                },
            )
            .answer(s.answers.get(&key))
            .on_press_tx(move |s: &mut AppState, tx| {
                if s.arm_game_confirm("settings-steam-offline", tx) {
                    s.play_offline(&store)
                }
            })
        } else {
            exo_kit::Btn::quiet(format!("settings-outage-{store}"), "Try again")
                .on_press(AppState::load_store_outages)
        };
        rows.push(
            SetRow::new(outage.title.clone())
                .key(format!("store-problem-{}", outage.store))
                .error(Some(outage.text.clone()))
                .control(action)
                .build(),
        );
    }

    let problem = s
        .wp4
        .store_check_copy
        .as_ref()
        .or(s.wp4.store_list_error.as_ref());
    if installed.is_empty() {
        let (title, detail) = if s.reconnecting {
            ("Reconnecting to Exo…", None)
        } else if check_busy || s.wp4.store_list_loading {
            ("Looking for stores…", None)
        } else if s.wp4.store_list_error.is_some() {
            ("Store list unavailable", None)
        } else {
            (
                "No supported stores found on this PC",
                Some("Install a store below, then choose Check again"),
            )
        };
        rows.push(
            SetRow::new(title)
                .key("library-stores")
                .detail(detail)
                .error(problem.cloned())
                .highlight(hi("library-stores"))
                .build(),
        );
    } else {
        for store in &installed {
            render_installed_store(s, &mut rows, store, accounts, hi("library-stores"));
        }
        if let Some(copy) = problem {
            rows.push(row_note(copy.clone(), bad()));
        }
    }

    if s.wp4.store_accounts_failed
        || (s.wp4.steam_account_failed && installed.iter().any(|row| row.store == "steam"))
    {
        let note = if s.wp4.store_accounts_failed {
            "Couldn’t read store accounts. Choose Check again."
        } else {
            "Couldn’t read the Steam library account. Choose Check again."
        };
        rows.push(row_note(note, bad()));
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
                    .detail(Some(if removing {
                        "Removing…"
                    } else {
                        "Another Epic account on this PC"
                    }))
                    .error(err)
                    .control(
                        Btn::destructive(format!("epic-rem-{key}"), "Remove account…")
                            .aria_label(format!("Remove account, {}", added.name))
                            .disabled(s.wp4.epic_removing_key.is_some())
                            .on_press(move |s: &mut AppState| {
                                if s.wp4.epic_removing_key.is_none() {
                                    s.wp4.epic_confirm_remove = Some(key.clone());
                                }
                            }),
                    )
                    .build(),
            );
        }
    }

    if let Some(first_store_id) = first_missing {
        let open = s.wp4.get_store_menu_open;
        let first_key = Some(format!("set-get-store-{first_store_id}"));
        rows.push(
            SetRow::new("Get another store")
                .key("library-get-store")
                .detail(Some("Opens the store’s own download page"))
                .error(s.wp4.store_get_error.clone())
                .highlight(hi("library-get-store"))
                .control(
                    Btn::quiet("set-get-store-trigger", "Choose a store")
                        .aria_label("Choose a store, get another store")
                        .trailing(icon_chevron_right(16.0, FG))
                        .expanded(open)
                        .on_press_tx(move |s: &mut AppState, tx| {
                            s.wp4.get_store_menu_open = !open;
                            if !open && let Some(ref fk) = first_key {
                                tx.focus(fk.clone(), s.arrival_ring(tx));
                            }
                        }),
                )
                .build(),
        );
    }

    let free_on = s.today.free_notices;
    rows.push(
        SetRow::new("Free game notices")
            .key("library-free-games")
            .detail(Some("Tells you in the top bar when Epic gives a game away"))
            .error(
                s.today
                    .free_save_failed
                    .then(|| "Couldn’t save that. Try again.".to_string()),
            )
            .highlight(hi("library-free-games"))
            .control(
                Switch::new("set-free-games", "Free game notices", free_on)
                    .disabled(s.today.free_saving)
                    .on_press(move |s: &mut AppState| s.today_set_free_notices(!free_on)),
            )
            .build(),
    );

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
                .trailing(icon_chevron_right(16.0, FG))
                .expanded(menu_open)
                .disabled(busy.is_some() || s.wp4.account_busy_store.is_some())
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.wp4.account_menu_confirm_id = None;
                    if menu_open {
                        s.wp4.account_menu_store = None;
                    } else {
                        s.wp4.account_menu_store = Some(st_id.clone());
                        if let Some(ref fk) = first_key {
                            tx.focus(fk.clone(), s.arrival_ring(tx));
                        }
                    }
                }),
        );
    }

    rows.push(
        SetRow::new(store.display_name.clone())
            .key(format!("set-store-row-{id}"))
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
        let _reset = crate::liquid_glass_proof::Frost;
        let _glass = exo_kit::glass::compositor();
        use crate::settings_shell::tests::{app_settings, settled};
        use crate::settings_state::SettingsSection;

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
        crate::floating_glass::check_surface(&rt, "acct-menu-panel-steam-menu");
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

    #[test]
    fn get_another_store_is_one_quiet_row_opening_a_menu_without_clipping_at_1440p() {
        let _reset = crate::liquid_glass_proof::Frost;
        let _glass = exo_kit::glass::compositor();
        use crate::settings_shell::tests::{app_settings, settled};
        use crate::settings_state::SettingsSection;

        let mut s = app_settings(SettingsSection::Library);
        s.wp4.stores = [
            ("steam", "Steam", true),
            ("epic", "Epic Games", true),
            ("riot", "Riot Games", true),
            ("microsoft", "Microsoft Store", true),
            ("gog", "GOG", false),
            ("xbox", "Xbox", false),
            ("ea", "EA", false),
            ("ubisoft", "Ubisoft", false),
            ("battlenet", "Battle.net", false),
            ("amazon", "Amazon Games", false),
            ("rockstar", "Rockstar", false),
            ("itch", "itch.io", false),
            ("paradox", "Paradox", false),
            ("wargaming", "Wargaming", false),
        ]
        .into_iter()
        .map(|(id, name, present)| exo_rpc::StoreStatus {
            store: id.into(),
            display_name: name.into(),
            client_present: Some(present),
            signed_in: present,
            ..Default::default()
        })
        .collect();

        let mut rt = settled(s, (2560.0, 1440.0));
        assert!(
            rt.presented("set-get-store-trigger").is_some(),
            "quiet trigger row must render"
        );
        assert!(
            rt.presented("set-get-store-gog").is_none(),
            "store links must stay inside the menu until opened"
        );

        let (modal, _) = rt.presented("settings-modal").expect("settings-modal");
        assert!(
            modal[3] <= exo_kit::SETTINGS_SHEET_H_MAX + 0.5,
            "Settings sheet height must stay capped at SETTINGS_SHEET_H_MAX: {modal:?}"
        );
        let (scroll, _) = rt.presented("settings-scroll").expect("settings-scroll");
        assert!(
            rt.presented("set-download-hours-select").is_some(),
            "download hours control must render inside the scrollable sheet"
        );
        for key in [
            "set-store-row-steam",
            "library-get-store",
            "set-lib-tools",
            "set-install-root-change",
            "set-download-hours-select",
        ] {
            let (r, _) = rt.presented(key).unwrap_or_else(|| panic!("missing {key}"));
            assert!(
                r[0] >= scroll[0] - 0.5 && r[0] + r[2] <= scroll[0] + scroll[2] + 0.5,
                "{key} clips horizontally: {r:?} in {scroll:?}"
            );
        }

        let (x, y) = rt.find("set-get-store-trigger").expect("trigger");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.1);
        rt.settle_all();
        rt.frame(0.2);

        assert!(rt.state.wp4.get_store_menu_open);
        crate::floating_glass::check_surface(&rt, "set-get-store-menu-menu");
        assert!(rt.presented("set-get-store-gog").is_some());

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(0.3);
        assert!(!rt.state.wp4.get_store_menu_open);
    }
}
