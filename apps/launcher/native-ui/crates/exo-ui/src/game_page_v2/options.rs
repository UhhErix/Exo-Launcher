use crate::game_props::{Slot, manage_row};
use crate::library_look::store_display_name;
use crate::state::AppState;
use exo_kit::{
    BG, Btn, CONTROL_H, FG, FIELD_PAD_X, IdlePlaceholder, RADIUS_FIELD, SPACE_8, SPACE_12,
    Segmented, Switch, divider, fg_secondary, focus_within_rings, hairline, icon_camera,
    icon_chevron_right, type_body, type_label, type_tabular,
};
use exo_rpc::{Game, GameVariant};
use rune::{Cursor, El, Shadow, Tx, col, edit_access, el, row, text, text_input};

fn shared_row(game: &Game) -> Option<El> {
    if !game.family_shared {
        return None;
    }
    let detail = match game.shared_by.as_deref().filter(|s| !s.is_empty()) {
        Some(who) => format!("Shared by {who}"),
        None => "Shared with your Steam Family".into(),
    };
    Some(manage_row(
        "gp-shared-badge",
        "Steam Family",
        Some(&detail),
        None,
        el(),
    ))
}

fn sources_row(s: &AppState, game: &Game, variants: &[GameVariant], locked: bool) -> Option<El> {
    if variants.len() < 2 {
        return None;
    }
    let mut sources = Segmented::new(
        "gp-sources",
        "Game sources",
        game.id.clone(),
        |s: &mut AppState, id: &str, _: &mut Tx| s.select_game_source(id),
    )
    .disabled(locked);
    for variant in variants {
        let label = store_display_name(&variant.store);
        let name = if variant.update_available {
            format!("{label}, update available")
        } else {
            label.clone()
        };
        sources = sources.option_named(variant.id.clone(), label, name);
    }
    Some(manage_row(
        "gp-sources-row",
        "Game source",
        Some("Choose which copy to use."),
        s.game_page.props_notes.get("source"),
        sources.build(),
    ))
}

fn section(key: &str, label: &str) -> El {
    col()
        .key(key.to_string())
        .role("group")
        .label(label.to_string())
        .w_full()
        .min_w(0.0)
        .child(
            text(label.to_string())
                .role("heading")
                .font(type_label())
                .color(fg_secondary())
                .pb(SPACE_8),
        )
}

pub(super) fn first_option_control(s: &AppState, game: &Game, base_game: &Game) -> Option<String> {
    if let Some(p) = s.game_props.as_ref() {
        if base_game.variants.len() >= 2 {
            return Some(format!("gp-sources-{}", base_game.variants[0].id));
        }
        let steam = game.store.eq_ignore_ascii_case("steam");
        let epic = game.store.eq_ignore_ascii_case("epic");
        let riot = game.store.eq_ignore_ascii_case("riot");
        if p.launch_options.is_some() && !riot {
            return Some("props-launch-trigger".into());
        }
        if steam && p.language.is_some() && p.language_choices.len() > 1 {
            return Some("gp-language-select".into());
        }
        if epic && p.cloud_sync == Some(true) {
            return Some("gp-props-cloud-sync".into());
        }
        if !steam && p.through_steam.is_some() {
            return Some("props-through-steam-switch".into());
        }
        if steam && p.steam_overlay.is_some() {
            return Some("props-steam-overlay-switch".into());
        }
        if steam && p.anti_cheat_launch.is_some() {
            return Some("gp-anticheat-select".into());
        }
        if steam
            && p.store_properties
                .as_deref()
                .is_some_and(|name| !name.is_empty())
        {
            return Some("gp-props-store-ctrl".into());
        }
        if steam && p.beta.is_some() {
            return Some("gp-beta-select".into());
        }
        let installed = game.installed && !game.is_add_portable;
        if installed {
            if !game.is_add_portable && !game.store.eq_ignore_ascii_case("local") {
                let auto = s.game_page.auto_update.or_else(|| {
                    s.downloads
                        .list
                        .as_ref()?
                        .lines
                        .iter()
                        .find(|line| line.game_id.eq_ignore_ascii_case(&game.id))
                        .map(|line| line.auto_update)
                });
                if auto.is_some() {
                    return Some("gp-auto-update".into());
                }
            }
            if p.can_browse {
                return Some("gp-props-browse".into());
            }
            if !riot
                && p.verify_label
                    .as_deref()
                    .is_some_and(|label| !label.is_empty())
            {
                return Some("gp-repair".into());
            }
            if p.shader_cache_bytes.is_some_and(|bytes| bytes > 0) {
                return Some("gp-rebuild-shaders".into());
            }
            if steam && p.folder.is_some() && p.folder_choices.len() > 1 {
                return Some("gp-folder-select".into());
            }
            return Some("gp-uninstall".into());
        }
    }
    if !game.is_add_portable && (game.owned || game.installed) {
        return Some("gp-art-replace".into());
    }
    if !game.is_add_portable
        && !matches!(
            game.store.to_ascii_lowercase().as_str(),
            "steam" | "epic" | "gog"
        )
    {
        return Some("gp-starting-hours-input".into());
    }
    if !game.is_add_portable {
        return Some("gp-captures".into());
    }
    Some("gp-hide".into())
}

fn joined(rows: Vec<El>) -> Vec<El> {
    let mut out = Vec::with_capacity(rows.len() * 2);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            out.push(divider());
        }
        out.push(r);
    }
    out
}

fn auto_update_row(s: &AppState, game: &Game) -> Option<El> {
    if game.is_add_portable || game.store.eq_ignore_ascii_case("local") {
        return None;
    }
    let on = s.game_page.auto_update.or_else(|| {
        s.downloads
            .list
            .as_ref()?
            .lines
            .iter()
            .find(|l| l.game_id.eq_ignore_ascii_case(&game.id))
            .map(|l| l.auto_update)
    })?;
    let gid = game.id.clone();
    Some(manage_row(
        "gp-row-auto-update",
        "Keep it updated",
        None,
        s.game_page.props_notes.get("autoUpdate"),
        Switch::new("gp-auto-update", "Keep it updated", on)
            .disabled(s.game_page.auto_update_busy)
            .on_press(move |st: &mut AppState| st.set_game_auto_update(&gid, !on)),
    ))
}

fn hide_row(s: &AppState, game: &Game) -> El {
    let hidden = s.is_hidden_game(&game.id);
    let gid = game.id.clone();
    manage_row(
        "gp-row-hide",
        if hidden {
            "Hidden from your library"
        } else {
            "Hide from your library"
        },
        Some("Find it again under Hidden games."),
        None,
        Btn::plain("gp-hide", if hidden { "Unhide" } else { "Hide" })
            .pad_x(0.0)
            .trailing(icon_chevron_right(16.0, FG))
            .on_press(move |st: &mut AppState| st.toggle_hide_game(&gid)),
    )
}

fn starting_hours_row(s: &AppState, game: &Game) -> El {
    let saving = s.game_page.saving_property(&game.id, "startingHours");
    let busy = s.game_page.busy_property(&game.id).is_some();
    let gid_submit = game.id.clone();
    let gid_save = game.id.clone();
    let gid_clear = game.id.clone();
    let has_seed = game.playtime_seed_minutes.is_some();
    let riot = game.store.eq_ignore_ascii_case("riot");
    let title = if riot { "Past hours" } else { "Starting hours" };
    let detail = match (riot, s.lib.riot_current_account.as_deref()) {
        (true, Some(account)) => format!("For {account}. Exo adds what it counts from now on."),
        (true, None) => "Exo adds what it counts from now on.".to_string(),
        (false, _) => "Exo counts forward from these hours.".to_string(),
    };
    let bare_number = !s
        .game_page
        .starting_hours
        .text
        .chars()
        .any(char::is_alphabetic);

    let input_box = row()
        .w(120.0)
        .min_w(120.0)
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
            tx.focus("gp-starting-hours-input", false)
        })
        .child(
            text_input(&s.game_page.starting_hours, type_tabular(type_body()))
                .key("gp-starting-hours-input")
                .label(title)
                .w_full()
                .single_line()
                .color(FG)
                .placeholder_when_idle(&s.game_page.starting_hours, "0", fg_secondary())
                .on_edit(edit_access(|st: &mut AppState| {
                    &mut st.game_page.starting_hours
                }))
                .on_input_change(|st: &mut AppState, _| {
                    st.game_page.props_notes.remove("startingHours");
                    st.finish_copy_draft();
                })
                .on_submit(move |st: &mut AppState, _| st.save_starting_hours(&gid_submit)),
        );
    let input = focus_within_rings(row(), input_box, RADIUS_FIELD);

    let mut controls = row().gap(SPACE_12).center_y().child(input);
    if bare_number {
        controls = controls.child(text("hr").font(type_body()).color(fg_secondary()));
    }
    controls = controls.child(
        Btn::plain(
            "gp-starting-hours-save",
            if saving { "Saving…" } else { "Save" },
        )
        .pad_x(0.0)
        .disabled(busy)
        .on_press(move |st: &mut AppState| st.save_starting_hours(&gid_save)),
    );
    if has_seed {
        controls = controls.child(
            Btn::plain("gp-starting-hours-clear", "Clear")
                .pad_x(0.0)
                .disabled(busy)
                .on_press(move |st: &mut AppState| st.clear_starting_hours(&gid_clear)),
        );
    }

    manage_row(
        "gp-row-starting-hours",
        title,
        Some(detail.as_str()),
        s.game_page.props_notes.get("startingHours"),
        controls,
    )
}

pub(super) fn option_columns(
    s: &AppState,
    game: &Game,
    base_game: &Game,
    locked: bool,
) -> Vec<Vec<El>> {
    let portable = game.is_add_portable;
    let installed = game.installed && !portable;
    let mut general = Vec::new();
    let mut files = Vec::new();
    let mut betas = Vec::new();
    let mut content = Vec::new();
    let mut library = Vec::new();
    let mut uninstall = None;

    general.extend(sources_row(
        s,
        game,
        &base_game.variants,
        locked || s.game_page.art_action.is_some(),
    ));
    general.extend(shared_row(game));
    files.extend(auto_update_row(s, game));
    if installed {
        if let Some(rows) = crate::game_props::manage_rows(s, game) {
            for (slot, item) in rows {
                match slot {
                    Slot::General => general.push(item),
                    Slot::Files => files.push(item),
                    Slot::Betas => betas.push(item),
                    Slot::Content => content.push(item),
                    Slot::Uninstall => uninstall = Some(item),
                }
            }
        } else {
            general.push(crate::game_props::loading_row(s));
        }
        files.extend(crate::game_upscalers::upscalers_row(s, game));
        files.extend(uninstall);
    }
    if !portable && (game.owned || game.installed) {
        library.push(manage_row(
            "gp-art-row",
            "Cover art",
            None,
            None,
            crate::game_props::artwork_tools(s, game, locked),
        ));
    }
    if !portable
        && !matches!(
            game.store.to_ascii_lowercase().as_str(),
            "steam" | "epic" | "gog"
        )
    {
        library.push(starting_hours_row(s, game));
    }
    if !portable {
        let title = game.title.clone();
        library.push(manage_row(
            "gp-captures-row",
            "Screenshots and clips",
            None,
            None,
            Btn::plain("gp-captures", "Open")
                .pad_x(0.0)
                .icon(icon_camera(16.0, FG))
                .on_press(move |st: &mut AppState| {
                    st.cancel_manage_sheet();
                    st.open_captures_for_game(&title);
                }),
        ));
    }
    library.push(hide_row(s, base_game));

    let content_label = s
        .game_props
        .as_ref()
        .map(|p| p.content_label.trim())
        .filter(|label| !label.is_empty())
        .unwrap_or("Content");
    let group = |key, label, rows: Vec<El>| {
        (!rows.is_empty()).then(|| section(key, label).children(joined(rows)))
    };
    let mut columns = vec![
        vec![
            group("gp-general", "General", general),
            group("gp-betas", "Betas", betas),
        ],
        vec![group("gp-files", "Files and updates", files)],
        vec![
            group("gp-library", "Library", library),
            group("gp-content", content_label, content),
        ],
    ];
    columns.retain(|column| column.iter().any(Option::is_some));
    columns
        .into_iter()
        .map(|column| column.into_iter().flatten().collect())
        .collect()
}
