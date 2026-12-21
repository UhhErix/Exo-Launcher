use crate::game_actions::{
    ArtAction, PendingChoice, download_question, format_size, game_disk_size, moved_share,
    transfer_for_game,
};
use crate::state::{AppState, HostStatus, InputMode, OpenDropdown};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    BG, Btn, CONTROL_GAP, CONTROL_H, FG, FIELD_PAD_X, LABEL_VALUE_GAP, ListRow, RADIUS_FIELD,
    ROW_H, SPACE_12, SelectDismissCb, SelectMenuSpec, SelectOption, SelectTrigger, Switch, bad,
    fg_secondary, hairline, icon_chevron_right, icon_refresh, icon_rotate_ccw, icon_upload,
    progress_bar, select_menu_layers, select_trigger, spinner, type_body, type_detail,
};
use exo_rpc::{Game, GameProperties};
use rune::{Align, Cursor, El, Key, Shadow, Tx, edit_access, el, row, text, text_input};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    General,
    Files,
    Betas,
    Content,
    Uninstall,
}

pub fn manage_row(
    key: &str,
    title: &str,
    detail: Option<&str>,
    note: Option<&crate::game_actions::RowNote>,
    right: El,
) -> El {
    let mut r = ListRow::setting(title)
        .key(key)
        .compact()
        .detail(detail)
        .control(right);
    if let Some(n) = note
        && !n.text.is_empty()
    {
        if n.bad {
            r = r.error(Some(n.text.as_str()));
        } else {
            r = r.below(Some(
                text(n.text.clone())
                    .font(type_detail())
                    .color(FG)
                    .w_full()
                    .wrap(),
            ));
        }
    }
    r.build()
}

fn slug(title: &str) -> String {
    title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

fn props_row(
    slot: Slot,
    title: &str,
    detail: Option<&str>,
    note: Option<&crate::game_actions::RowNote>,
    right: El,
) -> (Slot, El) {
    (
        slot,
        manage_row(
            &format!("gp-row-{}", slug(title)),
            title,
            detail,
            note,
            right,
        ),
    )
}

fn props_btn(
    key: &str,
    label: &str,
    icon: Option<El>,
    disabled: bool,
    danger_armed: bool,
    _gamepad_focus: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let mut action = if danger_armed {
        Btn::destructive(key, label)
    } else {
        Btn::plain(key, label)
    }
    .pad_x(0.0)
    .disabled(disabled);
    action = match icon {
        Some(icon) => action.icon(icon),
        // A button that cannot be pressed keeps its chevron, dimmed with its label, so what sits
        // beside it does not move when it becomes available.
        None if !danger_armed => action.trailing(icon_chevron_right(16.0, FG)),
        None => action,
    };
    action.on_press_tx(on_press)
}

fn props_danger_btn(
    answer: Option<&exo_kit::Answer>,
    key: &str,
    label: &str,
    disabled: bool,
    danger_armed: bool,
    _gamepad_focus: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    Btn::destructive(key, label)
        .answer(if danger_armed { None } else { answer })
        .pad_x(0.0)
        .disabled(disabled)
        .on_press_tx(on_press)
}

fn pending_confirm_pill(
    pending: &PendingChoice,
    gid: String,
    gamepad_focus: bool,
    disabled: bool,
) -> El {
    let choice = pending.clone();
    let danger = pending.danger;
    props_btn(
        &format!("gp-confirm-{}", pending.row),
        &pending.question,
        None,
        disabled,
        danger,
        gamepad_focus,
        move |st, _| {
            if st.current_open_game_id().as_deref() == Some(&gid)
                && st.game_page.pending_choice.as_ref() == Some(&choice)
                && (choice.key != "folder" || st.can_move_files(&gid))
            {
                st.set_game_property_ex(&gid, &choice.key, &choice.value, None, &choice.row);
            }
        },
    )
}

pub fn artwork_tools(s: &AppState, game: &Game, disabled: bool) -> El {
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let action = s.game_page.art_action;
    let busy = action.is_some();
    let custom = game.cover_source.as_deref() == Some("custom");
    let gid_rep = game.id.clone();
    let gid_sec = game.id.clone();

    let replace_btn = props_btn(
        "gp-art-replace",
        if action == Some(ArtAction::Replace) {
            "Replacing…"
        } else {
            "Replace cover"
        },
        Some(icon_upload(16.0, FG)),
        disabled || busy,
        false,
        gamepad_focus,
        move |st, _| st.art_action_game(&gid_rep, ArtAction::Replace),
    );

    let second_btn = if custom {
        props_btn(
            "gp-art-reset",
            if action == Some(ArtAction::Reset) {
                "Resetting…"
            } else {
                "Reset cover"
            },
            Some(icon_rotate_ccw(16.0, FG)),
            disabled || busy,
            false,
            gamepad_focus,
            move |st, _| st.art_action_game(&gid_sec, ArtAction::Reset),
        )
    } else {
        props_btn(
            "gp-art-refresh",
            if action == Some(ArtAction::Refetch) {
                "Refreshing…"
            } else {
                "Refresh art"
            },
            Some(icon_refresh(16.0, FG)),
            disabled || busy,
            false,
            gamepad_focus,
            move |st, _| st.art_action_game(&gid_sec, ArtAction::Refetch),
        )
    };

    row()
        .gap(CONTROL_GAP)
        .center_y()
        .child(replace_btn)
        .child(second_btn)
}

fn steam_setting(s: &AppState, game: &Game, props: &GameProperties) -> Option<(Slot, El)> {
    let native = game.store.eq_ignore_ascii_case("steam");
    let (key, title, switch, label, value) = if native {
        (
            "steamOverlay",
            "Steam overlay",
            "props-steam-overlay-switch",
            "Steam overlay",
            props.steam_overlay,
        )
    } else {
        (
            "throughSteam",
            "Controller through Steam",
            "props-through-steam-switch",
            "Steam Input",
            props.through_steam,
        )
    };
    let waiting = props
        .steam_pending_note
        .as_deref()
        .filter(|m| !m.trim().is_empty());
    let note = s.game_page.props_notes.get(key);
    if value.is_none() && waiting.is_none() && !note.is_some_and(|n| n.bad) {
        return None;
    }

    let mut setting = ListRow::setting(title)
        .key(format!("gp-row-{}", slug(title)))
        .compact();
    if native {
        setting = setting.detail(props.steam_overlay_note.as_deref());
    }
    if let Some(on) = value {
        let id = game.id.clone();
        let busy = s.game_page.busy_property(&game.id);
        let mut right = row().gap(CONTROL_GAP).center_y();
        if s.game_page.saving_property(&game.id, key) {
            right = right.child(text("Saving…").font(type_detail()).color(FG));
        }
        let toggle = Switch::new(switch, label, on)
            .disabled(busy.is_some())
            .on_press(move |st: &mut AppState| {
                st.set_game_property_ex(&id, key, if on { "off" } else { "on" }, None, key);
            });
        setting = setting.control(right.child(toggle));
    } else if waiting.is_some()
        && let Some(on) = props.steam_pending_value
    {
        setting = setting.value(
            text(if on { "On" } else { "Off" })
                .key(format!("gp-{key}-pending-value"))
                .font(type_detail())
                .color(FG),
        );
    }
    if let Some(error) = note.filter(|n| n.bad) {
        setting = setting.error(Some(error.text.as_str()));
    }
    if let Some(message) = waiting.or_else(|| note.filter(|n| !n.bad).map(|n| n.text.as_str())) {
        setting = setting.below(Some(
            text(message.to_owned())
                .key(format!("gp-{key}-note"))
                .font(type_detail())
                .color(FG)
                .w_full()
                .wrap(),
        ));
    }
    Some((Slot::General, setting.build()))
}

fn general_section(s: &AppState, game: &Game, props: &GameProperties) -> Vec<(Slot, El)> {
    let mut rows = Vec::new();
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let locked = props.running;
    let busy = s.game_page.busy_property(&game.id);

    if props.launch_options.is_some() && !game.store.eq_ignore_ascii_case("riot") {
        let gid_save = game.id.clone();
        let initial = props.launch_options.clone().unwrap_or_default();
        let control = if s.game_page.launch_opts_editing {
            let initial_esc = initial.clone();
            let launch_input = row()
                .w(240.0)
                .min_w(0.0)
                .max_w(280.0)
                .h(CONTROL_H)
                .px(FIELD_PAD_X)
                .center_y()
                .radius(RADIUS_FIELD)
                .fill(BG)
                .box_shadow(Shadow {
                    spread: 1.0,
                    color: hairline(),
                    inset: true,
                    ..Shadow::default()
                })
                .cursor(Cursor::Text)
                .hit()
                .on_background_press(|_: &mut AppState, tx: &mut Tx| {
                    tx.focus("props-launch-input", false)
                })
                .child(
                    text_input(&s.props_launch_opts, type_body())
                        .key("props-launch-input")
                        .label("Start options")
                        .w_full()
                        .single_line()
                        .color(FG)
                        .placeholder_when_idle(
                            &s.props_launch_opts,
                            "No extra arguments",
                            fg_secondary(),
                        )
                        .on_edit(edit_access(|st: &mut AppState| &mut st.props_launch_opts))
                        .on_submit(move |st: &mut AppState, _| {
                            if st.current_open_game_id().as_deref() != Some(&gid_save)
                                || !st.game_page.can_save_property(&gid_save, "launchOptions")
                            {
                                return;
                            }
                            st.game_page.launch_opts_editing = false;
                            let val = st.props_launch_opts.text.clone();
                            if val.trim() != initial.trim() {
                                st.set_game_property_ex(
                                    &gid_save,
                                    "launchOptions",
                                    &val,
                                    None,
                                    "launchOptions",
                                );
                            } else {
                                st.finish_copy_draft();
                            }
                        })
                        .on_key(move |st: &mut AppState, ev, _| {
                            if ev.key == Key::Escape {
                                st.props_launch_opts.text = initial_esc.clone();
                                st.props_launch_opts.sync_invariants();
                                st.game_page.launch_opts_editing = false;
                                st.finish_copy_draft();
                                return true;
                            }
                            false
                        }),
                );
            exo_kit::focus_within_rings(row(), launch_input, RADIUS_FIELD)
        } else {
            let trimmed = s.props_launch_opts.text.trim();
            let display = if trimmed.is_empty() {
                "None set".to_string()
            } else if trimmed.chars().count() > 32 {
                format!("{}…", trimmed.chars().take(31).collect::<String>())
            } else {
                trimmed.to_string()
            };
            Btn::plain("props-launch-trigger", display)
                .aria_label("Start options")
                .pad_x(0.0)
                .trailing(icon_chevron_right(16.0, FG))
                .disabled(!s.game_page.can_save_property(&game.id, "launchOptions"))
                .on_press_tx(|st: &mut AppState, tx| {
                    st.game_page.launch_opts_editing = true;
                    tx.focus("props-launch-input", false);
                })
        };
        let mut right = row().gap(CONTROL_GAP).center_y();
        if s.game_page.saving_property(&game.id, "launchOptions") {
            right = right.child(text("Saving…").font(type_detail()).color(FG));
        }
        right = right.child(control);
        rows.push(props_row(
            Slot::General,
            "Start options",
            None,
            s.game_page.props_notes.get("launchOptions"),
            right,
        ));
    }

    if game.store.eq_ignore_ascii_case("steam")
        && props.language.is_some()
        && props.language_choices.len() > 1
    {
        let cur_val = props.language.as_deref().unwrap_or("");
        let label = props
            .language_choices
            .iter()
            .find(|c| c.value == cur_val)
            .map(|c| c.label.as_str())
            .unwrap_or("Set elsewhere");
        let locked = locked || s.game_page.move_in_progress(&game.id);
        let lang_pill = select_trigger(
            SelectTrigger::new("gp-language-select", "Language", label)
                .open(s.open_dropdown == Some(OpenDropdown::GameLanguage))
                .disabled(locked || busy.is_some())
                .gamepad_focus(gamepad_focus),
            |st: &mut AppState, _| st.toggle_dropdown(OpenDropdown::GameLanguage),
        );
        let mut right = row().gap(CONTROL_GAP).center_y();
        if busy == Some("language") {
            right = right.child(text("Switching…").font(type_detail()).color(FG));
        }
        if let Some(ref p) = s.game_page.pending_choice
            && p.row == "language"
        {
            right = right.child(pending_confirm_pill(
                p,
                game.id.clone(),
                gamepad_focus,
                locked || busy.is_some(),
            ));
        }
        right = right.child(lang_pill);
        rows.push(props_row(
            Slot::General,
            "Language",
            None,
            s.game_page.props_notes.get("language"),
            right,
        ));
    }

    if game.store.eq_ignore_ascii_case("epic") && props.cloud_sync == Some(true) {
        let gid = game.id.clone();
        let btn = props_btn(
            "gp-props-cloud-sync",
            if busy == Some("cloudSync") {
                "Syncing…"
            } else {
                "Sync cloud saves"
            },
            None,
            busy.is_some() || locked,
            false,
            gamepad_focus,
            move |st, _| st.set_game_property_ex(&gid, "cloudSync", "", None, "cloudSync"),
        );
        rows.push(props_row(
            Slot::General,
            "Cloud saves",
            None,
            s.game_page.props_notes.get("cloudSync"),
            btn,
        ));
    }

    rows.extend(steam_setting(s, game, props));

    if game.store.eq_ignore_ascii_case("steam")
        && let Some(ref ac) = props.anti_cheat_launch
    {
        let label = match ac.value.as_str() {
            "without" => "Launch without anti-cheat (offline)",
            "with" => "Launch with anti-cheat",
            _ => "Set elsewhere",
        };
        let trigger = select_trigger(
            SelectTrigger::new("gp-anticheat-select", "Anti-cheat", label)
                .open(s.open_dropdown == Some(OpenDropdown::GameAntiCheat))
                .disabled(locked || busy.is_some())
                .gamepad_focus(gamepad_focus),
            |st: &mut AppState, _| st.toggle_dropdown(OpenDropdown::GameAntiCheat),
        );
        let mut right = row().gap(CONTROL_GAP).center_y();
        if busy == Some("antiCheatLaunch") {
            right = right.child(text("Saving…").font(type_detail()).color(FG));
        }
        if let Some(ref p) = s.game_page.pending_choice
            && p.row == "antiCheatLaunch"
        {
            right = right.child(pending_confirm_pill(
                p,
                game.id.clone(),
                gamepad_focus,
                locked || busy.is_some(),
            ));
        }
        right = right.child(trigger);
        rows.push(props_row(
            Slot::General,
            "Anti-cheat",
            Some(ac.detail.as_str()),
            s.game_page.props_notes.get("antiCheatLaunch"),
            right,
        ));
    }

    if game.store.eq_ignore_ascii_case("steam")
        && let Some(ref store_props) = props.store_properties
        && !store_props.is_empty()
    {
        let gid = game.id.clone();
        let btn = props_btn(
            "gp-props-store-ctrl",
            &format!("Open {store_props}"),
            None,
            busy.is_some(),
            false,
            gamepad_focus,
            move |st, _| {
                st.set_game_property_ex(&gid, "storeProperties", "", None, "storeProperties")
            },
        );
        rows.push(props_row(
            Slot::General,
            "Steam Input",
            Some(&format!(
                "Controller layout and properties in {store_props}."
            )),
            s.game_page.props_notes.get("storeProperties"),
            btn,
        ));
    }

    rows
}

fn files_section(s: &AppState, game: &Game, props: &GameProperties) -> Vec<(Slot, El)> {
    let mut rows = Vec::new();
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let locked = props.running || s.game_page.move_in_progress(&game.id);
    let busy = s.game_page.busy_property(&game.id);
    let disk_size = game_disk_size(game, Some(props));
    let approximate = disk_size.is_some_and(|(_, approximate)| approximate);
    let size_text = disk_size.map(|(bytes, _)| format_size(bytes));
    let floor = if approximate { "at least " } else { "" };

    let active_prog = transfer_for_game(s.install_progress.as_ref(), game);
    let host_locked =
        s.game_page.primary_busy || s.pending_primary(game).is_some() || active_prog.is_some();

    let added_here = game.store == "local";
    let uninst_armed = s.is_confirm_armed("gp-uninstall")
        && s.game_page.uninstall_target.as_deref() == Some(game.id.as_str());
    let uninst_question = if added_here {
        format!("Remove {} from Library? Files stay on this PC.", game.title)
    } else if let Some(ref sz) = size_text {
        format!("Uninstall {} and free {floor}{sz}?", game.title)
    } else {
        format!("Uninstall {}?", game.title)
    };
    let uninst_label = if busy == Some("uninstall") {
        if added_here {
            "Removing…".to_owned()
        } else {
            "Uninstalling…".to_owned()
        }
    } else if uninst_armed {
        uninst_question
    } else if added_here {
        "Remove".to_string()
    } else {
        "Uninstall".to_string()
    };
    let gid_uninst = game.id.clone();
    let uninst_disabled = host_locked
        || locked
        || props.moving.is_some()
        || s.removal_target(game).is_none_or(|t| t.busy);
    let uninstall_btn = props_danger_btn(
        s.answers.get_scoped("uninstall", &game.id),
        "gp-uninstall",
        &uninst_label,
        uninst_disabled,
        uninst_armed,
        gamepad_focus,
        move |st, tx| {
            if tx.key_repeat() || st.current_open_game_id().as_deref() != Some(gid_uninst.as_str())
            {
                return;
            }
            st.input_mode = InputMode::Pointer;
            if st.game_page.uninstall_target.as_deref() != Some(gid_uninst.as_str()) {
                st.disarm_confirm();
            }
            if st.arm_game_confirm("gp-uninstall", tx) {
                st.uninstall_game_page(&gid_uninst);
            } else {
                st.answers.clear(&format!("uninstall:{gid_uninst}"));
                st.game_page.uninstall_target = Some(gid_uninst.clone());
            }
        },
    );

    let remove_detail = if added_here {
        "Takes it out of Library. Its files stay on this PC.".to_string()
    } else if let Some(ref sz) = size_text {
        format!("Frees {floor}{sz}. The game stays in your library.")
    } else {
        "The game stays in your library.".to_string()
    };
    rows.push(props_row(
        Slot::Uninstall,
        "Remove from this PC",
        Some(&remove_detail),
        s.game_page.props_notes.get("uninstall"),
        uninstall_btn,
    ));
    if let Some(size) = size_text.as_deref() {
        rows.push(props_row(
            Slot::Files,
            "Size on disk",
            None,
            None,
            text(if approximate {
                format!("{size}+")
            } else {
                size.to_owned()
            })
            .font(type_body())
            .color(FG),
        ));
    }
    let location = s
        .game_extras
        .as_ref()
        .and_then(|extras| extras.install_location.as_deref())
        .map(str::trim)
        .filter(|path| !path.is_empty());
    if props.can_browse || location.is_some() {
        let gid_folder = game.id.clone();
        let open = if props.can_browse {
            props_btn(
                "gp-props-browse",
                "Open",
                None,
                false,
                false,
                gamepad_focus,
                move |st, _| st.open_game_folder_props(&gid_folder),
            )
        } else {
            el()
        };
        rows.push(props_row(
            Slot::Files,
            "Game folder",
            location,
            s.game_page.props_notes.get("openFolder"),
            open,
        ));
    }

    if !game.store.eq_ignore_ascii_case("riot")
        && let Some(ref verify_label) = props.verify_label
        && !verify_label.is_empty()
    {
        let gid_verify = game.id.clone();
        let armed = s.is_confirm_armed("gp-verify");
        let q = format!("{verify_label} for {}?", game.title);
        let label = if busy == Some("verify") {
            "Checking…".to_string()
        } else if armed {
            q
        } else if verify_label.eq_ignore_ascii_case("repair") {
            "Repair".to_string()
        } else {
            "Verify".to_string()
        };
        rows.push(props_row(
            Slot::Files,
            verify_label,
            None,
            s.game_page.props_notes.get("verify"),
            props_btn(
                "gp-repair",
                &label,
                None,
                locked || busy.is_some(),
                armed,
                gamepad_focus,
                move |st, tx| {
                    if st.arm_game_confirm("gp-verify", tx) {
                        st.repair_game_props(&gid_verify);
                    }
                },
            ),
        ));
    }

    if let Some(shader_bytes) = props.shader_cache_bytes {
        let gid_sh = game.id.clone();
        let armed = s.is_confirm_armed("gp-rebuild-shaders");
        let state_txt = if shader_bytes > 0 {
            format_size(shader_bytes)
        } else {
            "Builds at next start".into()
        };
        let mut right = row()
            .gap(CONTROL_GAP)
            .center_y()
            .child(text(state_txt).font(type_detail()).color(FG));
        if busy == Some("shaders") {
            right = right.child(text("Clearing…").font(type_detail()).color(FG));
        }
        let rebuild_label = if armed {
            format!(
                "Rebuild {} shaders? The next start takes minutes",
                game.title
            )
        } else {
            "Rebuild shaders".to_string()
        };
        right = right.child(props_btn(
            "gp-rebuild-shaders",
            &rebuild_label,
            None,
            locked || busy.is_some() || shader_bytes == 0,
            armed,
            gamepad_focus,
            move |st, tx| {
                if st.arm_game_confirm("gp-rebuild-shaders", tx) {
                    st.set_game_property_ex(&gid_sh, "shaders", "", None, "shaders");
                }
            },
        ));
        rows.push(props_row(
            Slot::Files,
            "Shaders",
            None,
            s.game_page.props_notes.get("shaders"),
            right,
        ));
    }

    if game.store.eq_ignore_ascii_case("steam")
        && let Some(m) = &props.moving
    {
        let share = moved_share(m.done, m.total);
        let label = match share {
            Some(v) => format!("Moving · {}%", (v * 100.0).round() as u64),
            None => "Moving…".into(),
        };
        rows.push(props_row(
            Slot::Files,
            "Game files",
            None,
            s.game_page
                .props_notes
                .get("folder")
                .filter(|note| note.bad),
            row()
                .gap(CONTROL_GAP)
                .center_y()
                .child(text(label).role("status").font(type_detail()).color(FG))
                .child(
                    el().w(84.0)
                        .child(progress_bar(84.0, share.unwrap_or(0.0) as f32)),
                ),
        ));
    } else if game.store.eq_ignore_ascii_case("steam")
        && s.game_page.move_in_progress(&game.id)
        && !s.game_page.saving_property(&game.id, "folder")
    {
        let id = game.id.clone();
        rows.push(props_row(
            Slot::Files,
            "Checking the move",
            Some("Keep Steam open. You can follow the move in Downloads."),
            s.game_page.props_notes.get("folder"),
            Btn::plain("gp-move-retry", "Check again")
                .disabled(busy.is_some())
                .on_press(move |st: &mut AppState| {
                    if st.current_open_game_id().as_deref() == Some(&id) {
                        st.reload_game_properties();
                    }
                }),
        ));
    } else if game.store.eq_ignore_ascii_case("steam") {
        let here = props
            .folder_choices
            .iter()
            .find(|c| Some(&c.value) == props.folder.as_ref());
        let note = s.game_page.props_notes.get("folder");
        if let Some(here) = here
            && props.folder_choices.len() > 1
        {
            let disabled = !s.can_move_files(&game.id);
            let mut detail = None;
            let right = if let Some(pick) = &s.game_page.pending_choice
                && pick.row == "folder"
            {
                let free = props
                    .folder_choices
                    .iter()
                    .find(|c| c.value == pick.value)
                    .and_then(|c| c.detail.as_deref())
                    .filter(|d| !d.is_empty());
                detail = match (size_text.as_deref(), free) {
                    (Some(size), Some(free)) => Some(format!("{size} · {free}")),
                    (size, free) => size.or(free).map(str::to_owned),
                };
                let id = game.id.clone();
                row()
                    .gap(CONTROL_GAP)
                    .center_y()
                    .child(pending_confirm_pill(
                        pick,
                        id.clone(),
                        gamepad_focus,
                        disabled,
                    ))
                    .child(
                        Btn::plain("gp-folder-select", "Cancel")
                            .pad_x(0.0)
                            .on_press_tx(move |st: &mut AppState, tx| {
                                if st.current_open_game_id().as_deref() == Some(&id)
                                    && st
                                        .game_page
                                        .pending_choice
                                        .as_ref()
                                        .is_some_and(|p| p.row == "folder")
                                {
                                    st.game_page.pending_choice = None;
                                    st.finish_copy_draft();
                                    if st.current_open_game_id().as_deref() == Some(&id)
                                        && st.can_move_files(&id)
                                    {
                                        tx.focus_when_shown(
                                            "gp-folder-select",
                                            tx.by_keys() || tx.focus_visible(),
                                        );
                                    }
                                }
                            }),
                    )
            } else {
                let label = if busy == Some("folder") {
                    "Starting…"
                } else {
                    "Move"
                };
                select_trigger(
                    SelectTrigger::new("gp-folder-select", "Move game to another drive", label)
                        .open(s.open_dropdown == Some(OpenDropdown::GameFolder))
                        .disabled(disabled)
                        .gamepad_focus(gamepad_focus),
                    |st: &mut AppState, _| st.toggle_dropdown(OpenDropdown::GameFolder),
                )
            };
            rows.push(props_row(
                Slot::Files,
                &format!("Installed on {}", here.label),
                detail.as_deref(),
                note,
                right,
            ));
        } else if note.is_some_and(|n| n.bad) {
            let id = game.id.clone();
            rows.push(props_row(
                Slot::Files,
                "Move game",
                Some("Keep Steam open to check available drives."),
                note,
                Btn::plain("gp-refresh-folders", "Refresh")
                    .disabled(busy.is_some())
                    .on_press(move |st: &mut AppState| {
                        if st.current_open_game_id().as_deref() == Some(&id) {
                            st.reload_game_properties();
                        }
                    }),
            ));
        } else if let Some(place) = here
            && location.is_none()
        {
            rows.push(props_row(
                Slot::Files,
                "Installed on",
                Some(&place.label),
                None,
                el(),
            ));
        }
    }

    rows
}

fn betas_section(s: &AppState, game: &Game, props: &GameProperties) -> Vec<(Slot, El)> {
    let mut rows = Vec::new();
    let Some(cur_beta) = props.beta.as_deref() else {
        return rows;
    };
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let locked = props.running || s.game_page.move_in_progress(&game.id);
    let busy = s.game_page.busy_property(&game.id);

    let label = props
        .beta_choices
        .iter()
        .find(|c| c.value == cur_beta)
        .map(|c| c.label.as_str())
        .unwrap_or("Set elsewhere");
    let mut beta_right = row().gap(CONTROL_GAP).center_y();
    if busy == Some("beta") {
        beta_right = beta_right.child(text("Switching…").font(type_detail()).color(FG));
    }
    if let Some(ref p) = s.game_page.pending_choice
        && p.row == "beta"
    {
        beta_right = beta_right.child(pending_confirm_pill(
            p,
            game.id.clone(),
            gamepad_focus,
            locked || busy.is_some(),
        ));
    }
    beta_right = beta_right.child(select_trigger(
        SelectTrigger::new("gp-beta-select", "Beta", label)
            .open(s.open_dropdown == Some(OpenDropdown::GameBeta))
            .disabled(locked || busy.is_some())
            .gamepad_focus(gamepad_focus),
        |st: &mut AppState, _| st.toggle_dropdown(OpenDropdown::GameBeta),
    ));
    rows.push(props_row(
        Slot::Betas,
        "Beta",
        None,
        s.game_page.props_notes.get("beta"),
        beta_right,
    ));

    if props.beta_code {
        let gid_submit = game.id.clone();
        let gid_click = game.id.clone();
        let has_code = !s.game_page.beta_code.text.trim().is_empty();
        // A masked field is shaped afresh on every build of the page, so one nobody has touched
        // stays plain: it has nothing to hide. The first touch masks it, before any character.
        let masked = s.game_page.beta_code.is_secure();
        let field_w = 200.0;
        let code_input = row()
            .h(CONTROL_H)
            .px(FIELD_PAD_X)
            .center_y()
            .radius(RADIUS_FIELD)
            .fill(BG)
            .box_shadow(Shadow {
                spread: 1.0,
                color: hairline(),
                inset: true,
                ..Shadow::default()
            })
            .cursor(Cursor::Text)
            .hit()
            .on_background_press(|_: &mut AppState, tx: &mut Tx| {
                tx.focus("gp-beta-code-input", false)
            })
            .child(
                masked_when(
                    text_input(&s.game_page.beta_code, type_body())
                        .key("gp-beta-code-input")
                        .label("Access code")
                        .w_full()
                        .min_w(0.0)
                        .single_line(),
                    masked,
                )
                .color(FG)
                .placeholder_when_idle(&s.game_page.beta_code, "Enter code", fg_secondary())
                .on_edit(edit_access(|st: &mut AppState| {
                    st.game_page.beta_code_changed_since_submit = true;
                    let code = &mut st.game_page.beta_code;
                    if !code.is_secure() {
                        code.set_secure(true);
                    }
                    code
                }))
                .on_input_change(|st: &mut AppState, _| st.finish_copy_draft())
                .on_submit(move |st: &mut AppState, _| {
                    if locked || !st.game_page.can_save_property(&gid_submit, "betaCode") {
                        return;
                    }
                    let code = st.game_page.beta_code.text.trim().to_string();
                    if !code.is_empty() {
                        st.set_game_property_ex(
                            &gid_submit,
                            "betaCode",
                            "",
                            Some(&code),
                            "betaCode",
                        );
                    }
                }),
            );
        let code_input = exo_kit::focus_within_rings(
            row().w(field_w + 2.0 * FIELD_PAD_X),
            code_input,
            RADIUS_FIELD,
        );
        let check_btn = props_btn(
            "gp-beta-code-check",
            if s.game_page.saving_property(&game.id, "betaCode") {
                "Checking…"
            } else {
                "Check"
            },
            None,
            locked || busy.is_some() || !has_code,
            false,
            gamepad_focus,
            move |st, _| {
                let code = st.game_page.beta_code.text.trim().to_string();
                if !code.is_empty() {
                    st.set_game_property_ex(&gid_click, "betaCode", "", Some(&code), "betaCode");
                }
            },
        );
        rows.push(props_row(
            Slot::Betas,
            "Access code",
            None,
            s.game_page.props_notes.get("betaCode"),
            row()
                .gap(CONTROL_GAP)
                .center_y()
                .child(code_input)
                .child(check_btn),
        ));
    }

    rows
}

fn content_section(s: &AppState, game: &Game, props: &GameProperties) -> Vec<(Slot, El)> {
    let mut rows = Vec::new();
    let Some(ref list) = props.content else {
        return rows;
    };
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let locked = props.running || s.game_page.move_in_progress(&game.id);
    let busy = s.game_page.busy_property(&game.id);

    for item in list {
        let row_key = format!("content:{}", item.id);
        let detail = if item.toggle {
            item.size_bytes.filter(|&b| b > 0).map(format_size)
        } else {
            None
        };
        let right = if item.toggle {
            let pending_this = s
                .game_page
                .pending_choice
                .as_ref()
                .filter(|p| p.row == row_key);
            let checked = if pending_this.is_some() {
                !item.enabled
            } else {
                item.enabled
            };
            let mut r = row().gap(CONTROL_GAP).center_y();
            if busy == Some(row_key.as_str()) {
                r = r.child(text("Changing…").font(type_detail()).color(FG));
            }
            if let Some(p) = pending_this {
                r = r.child(pending_confirm_pill(
                    p,
                    game.id.clone(),
                    gamepad_focus,
                    locked || busy.is_some(),
                ));
            }
            let item_id = item.id.clone();
            let item_name = item.name.clone();
            let item_enabled = item.enabled;
            let item_size = item.size_bytes;
            let row_key_cb = row_key.clone();
            let sw = Switch::new(format!("gp-dlc-{}", item.id), item.name.clone(), checked)
                .disabled(locked || busy.is_some())
                .on_press(move |st: &mut AppState| {
                    let already = st
                        .game_page
                        .pending_choice
                        .as_ref()
                        .is_some_and(|p| p.row == row_key_cb);
                    if already {
                        st.game_page.pending_choice = None;
                        st.finish_copy_draft();
                    } else {
                        let next_on = !item_enabled;
                        st.game_page.pending_choice = Some(PendingChoice {
                            row: row_key_cb.clone(),
                            key: "content".into(),
                            value: format!("{item_id}:{}", if next_on { "on" } else { "off" }),
                            question: if item_enabled {
                                format!("Remove {}?", item_name)
                            } else {
                                download_question(&item_name, item_size)
                            },
                            danger: item_enabled,
                        });
                    }
                });
            r.child(sw)
        } else if let Some(ref state_txt) = item.state
            && !state_txt.is_empty()
        {
            text(state_txt.clone())
                .font(type_detail())
                .color(fg_secondary())
        } else {
            el()
        };

        rows.push(props_row(
            Slot::Content,
            &item.name,
            detail.as_deref(),
            s.game_page.props_notes.get(&row_key),
            right,
        ));
    }

    rows
}

pub fn loading_row(s: &AppState) -> El {
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    if let Some(ref err) = s.game_page.props_load_error {
        row()
            .key("gp-props-error")
            .w_full()
            .min_h(ROW_H)
            .gap(SPACE_12)
            .justify_between()
            .center_y()
            .child(
                text(err.clone())
                    .font(type_body())
                    .color(bad())
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            )
            .child(props_btn(
                "gp-props-retry",
                "Try again",
                None,
                false,
                false,
                gamepad_focus,
                |st, _| st.reload_game_properties(),
            ))
    } else {
        row()
            .key("gp-props-loading")
            .role("status")
            .w_full()
            .min_h(ROW_H)
            .gap(LABEL_VALUE_GAP)
            .center_y()
            .child(spinner("gp-props-spinner", 14.0, fg_secondary()))
            .child(
                text("Reading this game's settings…")
                    .font(type_body())
                    .color(FG),
            )
    }
}

pub fn manage_rows(s: &AppState, game: &Game) -> Option<Vec<(Slot, El)>> {
    let props = s.game_props.as_ref()?;
    let mut rows = files_section(s, game, props);
    if s.game_page.props_load_error.is_some() {
        rows.push((Slot::General, loading_row(s)));
    }
    rows.extend(general_section(s, game, props));
    if game.store.eq_ignore_ascii_case("steam") {
        rows.extend(betas_section(s, game, props));
    }
    if game.store.eq_ignore_ascii_case("steam") || game.store.eq_ignore_ascii_case("epic") {
        rows.extend(content_section(s, game, props));
    }
    Some(rows)
}

pub fn dropdown_overlay(s: &AppState, which: OpenDropdown) -> Vec<El> {
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let dismiss: SelectDismissCb<AppState> = Rc::new(|st: &mut AppState, _| {
        st.close_dropdown();
    });
    type DropdownPickFn = Box<dyn Fn(&mut AppState, &str, &str)>;
    let game_id = s.current_open_game_id().unwrap_or_default();
    let menu = |id: &str,
                trigger: &str,
                current: String,
                options: Vec<SelectOption>,
                width: f32,
                on_pick: DropdownPickFn| {
        let cur = current.clone();
        let gid = game_id.clone();
        select_menu_layers(SelectMenuSpec {
            id: id.into(),
            trigger_key: trigger.into(),
            selected: current,
            options,
            width,
            align: Align::End,
            gamepad_focus,
            on_select: Rc::new(move |st: &mut AppState, val: &str, _: &mut Tx| {
                if !gid.is_empty()
                    && val != cur
                    && st.current_open_game_id().as_deref() == Some(&gid)
                {
                    on_pick(st, &gid, val);
                }
            }),
            on_dismiss: dismiss.clone(),
        })
    };

    match which {
        OpenDropdown::GameLanguage => {
            let current = s
                .game_props
                .as_ref()
                .and_then(|p| p.language.clone())
                .unwrap_or_default();
            let choices = s
                .game_props
                .as_ref()
                .map(|p| p.language_choices.clone())
                .unwrap_or_default();
            let options = choices
                .iter()
                .map(|c| SelectOption::new(c.value.clone(), c.label.clone()))
                .collect();
            menu(
                "dd-game-language",
                "gp-language-select",
                current,
                options,
                210.0,
                Box::new(move |st, gid, val| {
                    let size = choices
                        .iter()
                        .find(|c| c.value == val)
                        .and_then(|c| c.size_bytes);
                    if st.status == HostStatus::Standalone && size.is_none() {
                        st.set_game_property_ex(gid, "language", val, None, "language");
                    } else {
                        let label = choices
                            .iter()
                            .find(|c| c.value == val)
                            .map(|c| c.label.as_str())
                            .unwrap_or(val);
                        st.game_page.pending_choice = Some(PendingChoice {
                            row: "language".into(),
                            key: "language".into(),
                            value: val.to_string(),
                            question: download_question(label, size),
                            danger: false,
                        });
                    }
                }),
            )
        }
        OpenDropdown::GameBeta => {
            let current = s
                .game_props
                .as_ref()
                .and_then(|p| p.beta.clone())
                .unwrap_or_default();
            let options = s
                .game_props
                .as_ref()
                .map(|p| {
                    p.beta_choices
                        .iter()
                        .map(|c| SelectOption::new(c.value.clone(), c.label.clone()))
                        .collect()
                })
                .unwrap_or_default();
            menu(
                "dd-game-beta",
                "gp-beta-select",
                current,
                options,
                220.0,
                Box::new(|st, _gid, val| {
                    st.game_page.pending_choice = Some(PendingChoice {
                        row: "beta".into(),
                        key: "beta".into(),
                        value: val.to_string(),
                        question: if val.is_empty() {
                            "Download the current release?".into()
                        } else {
                            "Download the selected beta?".into()
                        },
                        danger: false,
                    });
                }),
            )
        }
        OpenDropdown::GameFolder => {
            let current = s
                .game_props
                .as_ref()
                .and_then(|p| p.folder.clone())
                .unwrap_or_default();
            let options = s
                .game_props
                .as_ref()
                .map(|p| {
                    p.folder_choices
                        .iter()
                        .map(|c| {
                            let label = match c.detail.as_deref() {
                                Some(d) if !d.is_empty() => format!("{} · {d}", c.label),
                                _ => c.label.clone(),
                            };
                            SelectOption::new(c.value.clone(), label)
                        })
                        .collect()
                })
                .unwrap_or_default();
            menu(
                "dd-game-folder",
                "gp-folder-select",
                current,
                options,
                260.0,
                Box::new(|st, gid, val| {
                    if st.can_move_files(gid)
                        && let Some(pick) = st
                            .game_props
                            .as_ref()
                            .and_then(|p| PendingChoice::move_to(p, val))
                    {
                        st.game_page.pending_choice = Some(pick);
                    }
                }),
            )
        }
        OpenDropdown::GameAntiCheat => {
            let current = s
                .game_props
                .as_ref()
                .and_then(|p| p.anti_cheat_launch.as_ref())
                .map(|a| a.value.clone())
                .unwrap_or_else(|| "with".into());
            menu(
                "dd-game-anticheat",
                "gp-anticheat-select",
                current,
                vec![
                    SelectOption::new("with", "Launch with anti-cheat"),
                    SelectOption::new("without", "Launch without anti-cheat (offline)"),
                ],
                260.0,
                Box::new(|st, gid, val| {
                    if val == "without" {
                        st.game_page.pending_choice = Some(PendingChoice {
                            row: "antiCheatLaunch".into(),
                            key: "antiCheatLaunch".into(),
                            value: val.to_string(),
                            question: "Allow this game to launch without anti-cheat?".into(),
                            danger: false,
                        });
                    } else {
                        st.set_game_property_ex(
                            gid,
                            "antiCheatLaunch",
                            val,
                            None,
                            "antiCheatLaunch",
                        );
                    }
                }),
            )
        }
        _ => Vec::new(),
    }
}

fn masked_when(field: El, masked: bool) -> El {
    if masked { field.secure() } else { field }
}
