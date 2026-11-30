use crate::pc_state::{
    AppsSortBy, AppsSubTab, RemovedAppEntry, format_bytes, is_unused_app, leftover_cleared_line,
    leftover_said, today_epoch_days,
};
use crate::pc_wp9_actions::UndoTarget;
use crate::state::AppState;
use exo_kit::{
    BG, BadgeTone, Btn, Chip, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, ListRow, PAGE_GAP,
    PRESS_SCALE, PRIMARY_FG, RADIUS_PANEL, RADIUS_SMALL, ROW_CONTROL_GAP, ROW_GAP,
    ROW_HIGHLIGHT_INSET, ROW_HIGHLIGHT_RADIUS, ROW_INNER_MIN_H, ROW_MIN_H, ROW_PAD_X, ROW_PAD_Y,
    ROW_PRESS_SCALE, SPRING_BASE, SPRING_MOVE, SPRING_QUICK, SearchField, Switch, amoled_card, bad,
    card_border, chip_row, divider, fg_muted, focus_ring_color, good, hover_fill, icon_check,
    icon_chevron_down, list_card, page_card, page_frame, pressed_fill, scaled, selected_fill,
    status_badge, subtle_fill, type_body, type_control, type_section, type_small, warn,
};
use exo_rpc::{
    AppFind, AppLeftover, InstalledAppItem, LeftoverSummary, StartupItem, StartupRemovedItem,
};
use rune::{Cursor, El, Key, SpringPair, SurfaceFit, Transition, col, edit_access, el, row, text};

const JUNK_WORTH: u64 = 100_000_000;
const CACHE_WORTH: u64 = 50_000_000;

fn checkbox_btn(
    key: String,
    label: String,
    checked: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    el().key(key)
        .role("checkbox")
        .label(label)
        .checked(checked)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(28.0, 28.0)
        .radius(RADIUS_SMALL)
        .center()
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .on_press(on_press)
        .child(
            el().size(18.0, 18.0)
                .radius(4.0)
                .center()
                .fill(if checked { FG } else { BG })
                .border(1.0, if checked { FG } else { card_border() })
                .motion(SPRING_QUICK)
                .children(checked.then(|| icon_check(11.0, PRIMARY_FG))),
        )
}

fn names_summary(list: &[String]) -> String {
    let mut unique: Vec<&str> = Vec::new();
    for item in list {
        if !item.is_empty() && !unique.contains(&item.as_str()) {
            unique.push(item.as_str());
        }
    }
    match unique.len() {
        0 => String::new(),
        1 => unique[0].to_string(),
        2 => format!("{} and {}", unique[0], unique[1]),
        3 => format!("{}, {} and {}", unique[0], unique[1], unique[2]),
        n => format!("{}, {} and {} more", unique[0], unique[1], n - 2),
    }
}

fn is_system_part(app: &InstalledAppItem) -> bool {
    !app.removable || app.care.as_deref() == Some("runtime")
}

fn is_pickable(app: &InstalledAppItem) -> bool {
    app.removable && app.uninstaller && app.replaces.is_none()
}

fn summarize_leftovers(items: &[AppLeftover]) -> LeftoverSummary {
    let mut out = LeftoverSummary::default();
    for item in items {
        match item.kind.as_str() {
            "folder" => out.folders += 1,
            "file" => out.files += 1,
            "shortcut" => out.shortcuts += 1,
            "registry" | "service" | "task" | "driver" => out.registry += 1,
            _ => {}
        }
        out.bytes = out.bytes.saturating_add(item.bytes);
    }
    out
}

fn find_detail(find: &AppFind, show_names: bool, waiting: bool) -> String {
    let whose = if show_names {
        let froms: Vec<String> = find
            .items
            .iter()
            .filter(|i| !i.from.is_empty())
            .map(|i| i.from.clone())
            .collect();
        names_summary(&froms)
    } else {
        String::new()
    };
    let what = leftover_said(&summarize_leftovers(&find.items), true);
    let unsure = find
        .items
        .iter()
        .filter(|i| i.certainty != "certain")
        .count();
    let mut notes: Vec<String> = Vec::new();
    for i in &find.items {
        if let Some(ref n) = i.note
            && !n.is_empty()
            && !notes.contains(n)
        {
            notes.push(n.clone());
        }
    }
    if unsure > 0 {
        notes.push(format!("{unsure} only likely or possible: not picked"));
    }
    let why = notes.join(" · ");
    let when = if waiting && find.items.iter().any(|i| i.selected && i.machine) {
        "Goes with your next uninstall, or now"
    } else {
        ""
    };
    let mut parts = Vec::new();
    if !whose.is_empty() {
        parts.push(format!("{whose}: {what}"));
    } else if !what.is_empty() {
        parts.push(what);
    }
    if !why.is_empty() {
        parts.push(why);
    }
    if !when.is_empty() {
        parts.push(when.into());
    }
    parts.join(" · ")
}

fn ready_row(
    title: String,
    detail: Option<String>,
    done: bool,
    error: Option<String>,
    actions: El,
) -> El {
    if !done {
        return ListRow::new(title)
            .detail(detail)
            .error(error)
            .control(actions)
            .build();
    }
    let left = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(title)
                .font(type_control())
                .color(good())
                .w_full()
                .wrap(),
        )
        .children(
            detail
                .filter(|d| !d.is_empty())
                .map(|d| text(d).font(type_small()).color(fg_muted()).w_full().wrap()),
        )
        .children(
            error
                .filter(|e| !e.is_empty())
                .map(|e| text(e).font(type_small()).color(bad()).w_full().wrap()),
        );
    col().w_full().px(ROW_PAD_X).py(ROW_PAD_Y).child(
        row()
            .w_full()
            .min_h(ROW_INNER_MIN_H)
            .gap(ROW_GAP)
            .justify_between()
            .center_y()
            .child(left)
            .child(row().justify_end().center_y().child(actions)),
    )
}

fn defaults_row(name: &str, types: &[String], key_prefix: &str) -> Option<El> {
    if types.is_empty() {
        return None;
    }
    let title = format!(
        "{} {} with {name}",
        types.len(),
        if types.len() == 1 {
            "file type still opens"
        } else {
            "file types still open"
        }
    );
    let detail = format!(
        "{} · Choose another app for {} in Default apps",
        types.join(", "),
        if types.len() == 1 { "it" } else { "each" }
    );
    Some(ready_row(
        title,
        Some(detail),
        false,
        None,
        Btn::secondary(format!("apps-defaults-{key_prefix}"), "Default apps")
            .aria_label("Open default apps settings")
            .compact()
            .on_press(|s: &mut AppState| s.open_default_apps()),
    ))
}

fn find_entry_rows(entry: &RemovedAppEntry, is_tidy: bool, busy: bool) -> Vec<El> {
    let mut rows: Vec<El> = Vec::new();
    let entry_id_opt = (!is_tidy).then(|| entry.id.clone());
    let key_pfx = if is_tidy {
        "tidy".to_string()
    } else {
        entry.id.clone()
    };

    if entry.undone {
        rows.push(ready_row("Put back".into(), None, true, None, row()));
        return rows;
    }

    if let Some(ref line) = entry.cleared_line {
        let mut acts = row().gap(ROW_CONTROL_GAP).center_y();
        if let Some(ref tok) = entry.undo_token {
            let tok_c = tok.clone();
            let tgt = if is_tidy {
                UndoTarget::Tidy
            } else {
                UndoTarget::Removed(entry.id.clone())
            };
            acts = acts.child(
                Btn::secondary(format!("apps-undo-{key_pfx}"), "Put back")
                    .compact()
                    .on_press(move |s: &mut AppState| {
                        s.undo_app_cleanup(tgt.clone(), tok_c.clone())
                    }),
            );
        }
        rows.push(ready_row(
            line.clone(),
            None,
            true,
            entry.error.clone(),
            acts,
        ));
        if let Some(ref f) = entry.find
            && let Some(def) = defaults_row(
                if is_tidy {
                    "apps that are gone"
                } else {
                    &f.name
                },
                &f.defaults,
                &key_pfx,
            )
        {
            rows.push(def);
        }
        return rows;
    }

    let Some(ref find) = entry.find else {
        let title = entry
            .message
            .clone()
            .unwrap_or_else(|| format!("{} is gone", entry.name));
        rows.push(ready_row(title, None, true, entry.error.clone(), row()));
        return rows;
    };

    if !is_tidy && find.auto {
        let went = find
            .cleared
            .as_ref()
            .filter(|c| c.folders + c.files + c.registry + c.shortcuts > 0);
        let line = if let Some(w) = went {
            format!("{} is gone. {}", entry.name, leftover_cleared_line(w))
        } else if !find.items.is_empty() {
            format!("{} is gone.", entry.name)
        } else {
            format!("{} is gone, and left nothing behind.", entry.name)
        };
        let mut acts = row().gap(ROW_CONTROL_GAP).center_y();
        if let Some(ref tok) = find.undo {
            let tok_c = tok.clone();
            let rid = entry.id.clone();
            acts = acts.child(
                Btn::secondary(format!("apps-undo-{key_pfx}"), "Put back")
                    .compact()
                    .on_press(move |s: &mut AppState| {
                        s.undo_app_cleanup(UndoTarget::Removed(rid.clone()), tok_c.clone())
                    }),
            );
        }
        rows.push(ready_row(line, None, true, entry.error.clone(), acts));
        if find.items.is_empty() {
            if let Some(def) = defaults_row(&entry.name, &find.defaults, &key_pfx) {
                rows.push(def);
            }
            return rows;
        }
    }

    let title = if is_tidy {
        "Left by programs that are gone".into()
    } else if find.auto {
        if find.declined {
            "Windows blocked this cleanup. Approve the prompt and try again.".into()
        } else {
            "Remaining files".into()
        }
    } else {
        format!("What’s left of {}", entry.name)
    };

    if find.items.is_empty() {
        rows.push(ready_row(title, None, true, entry.error.clone(), row()));
        if let Some(def) = defaults_row(&entry.name, &find.defaults, &key_pfx) {
            rows.push(def);
        }
        return rows;
    }

    let chosen_count = find
        .items
        .iter()
        .filter(|i| entry.picks.contains(&i.id))
        .count();
    let mut acts = row().gap(ROW_CONTROL_GAP).center_y();
    if chosen_count > 0 {
        let eid = entry_id_opt.clone();
        acts = acts.child(
            Btn::primary(
                format!("apps-clean-{key_pfx}"),
                format!("Clean up {chosen_count}"),
            )
            .compact()
            .disabled(busy)
            .on_press(move |s: &mut AppState| s.clean_app_leftovers(eid.clone())),
        );
    }
    let eid_rev = entry_id_opt.clone();
    acts = acts.child(
        Btn::secondary(
            format!("apps-review-{key_pfx}"),
            if entry.review_open { "Hide" } else { "Review" },
        )
        .compact()
        .expanded(entry.review_open)
        .on_press(move |s: &mut AppState| {
            let target = match eid_rev.as_deref() {
                None => s.pc.apps_tidy.as_mut(),
                Some(id) => s.pc.apps_removed.iter_mut().find(|r| r.id == id),
            };
            if let Some(e) = target {
                e.review_open = !e.review_open;
            }
        }),
    );
    let eid_lv = entry_id_opt.clone();
    acts = acts.child(
        Btn::secondary(format!("apps-leave-{key_pfx}"), "Skip cleanup")
            .compact()
            .on_press(move |s: &mut AppState| s.leave_app_leftovers(eid_lv.clone())),
    );

    let main_row = ready_row(
        title,
        Some(find_detail(find, is_tidy, is_tidy)),
        false,
        entry.error.clone(),
        acts,
    );

    if entry.review_open {
        let mut items_col = col()
            .key(format!("apps-review-list-{key_pfx}"))
            .w_full()
            .pl(ROW_PAD_X + 12.0)
            .pr(ROW_PAD_X)
            .pb(ROW_PAD_Y)
            .gap(4.0)
            .transition(Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)));
        for item in &find.items {
            let picked = entry.picks.contains(&item.id);
            let item_id = item.id;
            let eid_pick = entry_id_opt.clone();
            let mut note_parts: Vec<&str> = Vec::new();
            if !item.because.is_empty() {
                note_parts.push(&item.because);
            }
            if item.store {
                note_parts.push("Driver backup saved first");
            }
            if let Some(ref n) = item.note
                && !n.is_empty()
            {
                note_parts.push(n);
            }
            items_col = items_col.child(
                row()
                    .w_full()
                    .py(4.0)
                    .gap(10.0)
                    .center_y()
                    .child(checkbox_btn(
                        format!("apps-pick-{key_pfx}-{}", item.id),
                        format!("Clear {}", item.path),
                        picked,
                        move |s: &mut AppState| {
                            let target = match eid_pick.as_deref() {
                                None => s.pc.apps_tidy.as_mut(),
                                Some(id) => s.pc.apps_removed.iter_mut().find(|r| r.id == id),
                            };
                            if let Some(e) = target
                                && !e.picks.remove(&item_id)
                            {
                                e.picks.insert(item_id);
                            }
                        },
                    ))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(
                                text(item.path.clone())
                                    .font(type_small())
                                    .color(FG)
                                    .w_full()
                                    .wrap(),
                            )
                            .children((!note_parts.is_empty()).then(|| {
                                text(note_parts.join(" · "))
                                    .font(type_small())
                                    .color(fg_muted())
                                    .w_full()
                                    .wrap()
                            })),
                    )
                    .children((item.bytes > 0).then(|| {
                        text(format_bytes(item.bytes))
                            .font(type_small())
                            .color(fg_muted())
                    })),
            );
        }
        rows.push(col().w_full().child(main_row).child(items_col));
    } else {
        rows.push(main_row);
    }

    if let Some(def) = defaults_row(
        if is_tidy {
            "apps that are gone"
        } else {
            &find.name
        },
        &find.defaults,
        &key_pfx,
    ) {
        rows.push(def);
    }
    rows
}

fn ready_section(s: &AppState, programs: &[InstalledAppItem]) -> Option<El> {
    let busy = s.pc.apps_busy_id.is_some() || s.pc.apps_run.is_some();
    let armed = s.pc.armed_confirm.as_deref();
    let today = today_epoch_days();

    let mut rows: Vec<El> = Vec::new();

    for entry in &s.pc.apps_removed {
        rows.extend(find_entry_rows(entry, false, busy));
    }

    for ac in &s.pc.apps_auto_cleared {
        let mut acts = row().gap(ROW_CONTROL_GAP).center_y();
        if !ac.undone {
            let id_c = ac.id.clone();
            let id_u = ac.id.clone();
            acts = acts.child(
                Btn::secondary(format!("apps-ac-undo-{}", ac.id), "Put back")
                    .compact()
                    .on_press(move |s: &mut AppState| {
                        s.undo_app_cleanup(UndoTarget::AutoCleared(id_c.clone()), id_u.clone())
                    }),
            );
        }
        rows.push(ready_row(
            if ac.undone {
                "Put back".into()
            } else {
                ac.line.clone()
            },
            None,
            true,
            ac.error.clone(),
            acts,
        ));
    }

    if let Some(ref tidy) = s.pc.apps_tidy {
        rows.extend(find_entry_rows(tidy, true, busy));
    }

    let replaced: Vec<&InstalledAppItem> = programs
        .iter()
        .filter(|a| a.replaces.is_some() && a.removable)
        .collect();
    if !replaced.is_empty() {
        let rep_names: Vec<String> = replaced.iter().map(|a| a.name.clone()).collect();
        let rep_bytes: u64 = replaced.iter().filter_map(|a| a.bytes).sum();
        let rep_ids: Vec<String> = replaced.iter().map(|a| a.id.clone()).collect();
        let is_armed = armed == Some("apps-replaced");
        let btn_lbl = if is_armed {
            format!("Remove {}?", replaced.len())
        } else {
            format!("Remove {}", replaced.len())
        };
        rows.push(ready_row(
            format!("Exo does the job of {}", names_summary(&rep_names)),
            (rep_bytes > 0).then(|| format_bytes(rep_bytes)),
            false,
            None,
            Btn::danger("apps-remove-replaced", btn_lbl)
                .compact()
                .armed(is_armed)
                .disabled(busy)
                .on_press(move |s: &mut AppState| {
                    if s.pc.armed_confirm.as_deref() == Some("apps-replaced") {
                        s.uninstall_many_apps(rep_ids.clone());
                    } else {
                        s.pc.armed_confirm = Some("apps-replaced".into());
                    }
                }),
        ));
    }

    if let Some(ref junk) = s.pc.junk_items {
        let total: u64 = junk.iter().map(|i| i.bytes).sum();
        if let Some((Some(ref done_line), ref err)) = s.pc.junk_cleaned
            && total < JUNK_WORTH
        {
            rows.push(ready_row(done_line.clone(), None, true, err.clone(), row()));
        } else if total >= JUNK_WORTH {
            let j_names: Vec<String> = junk
                .iter()
                .filter(|i| i.bytes > 0)
                .map(|i| i.name.to_lowercase())
                .collect();
            let junk_detail = (!j_names.is_empty()).then(|| {
                let s = names_summary(&j_names);
                let mut chars = s.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => s,
                }
            });
            let is_armed = armed == Some("junk-clean");
            let lbl = if is_armed {
                format!("Delete {}?", format_bytes(total))
            } else {
                "Clean up junk".into()
            };
            let btn = if is_armed {
                Btn::danger("apps-junk-clean", lbl).armed(true)
            } else {
                Btn::secondary("apps-junk-clean", lbl)
            };
            rows.push(ready_row(
                format!("{} of junk", format_bytes(total)),
                junk_detail,
                false,
                s.pc.junk_cleaned.as_ref().and_then(|(_, e)| e.clone()),
                btn.compact().disabled(busy).on_press(|s: &mut AppState| {
                    if s.pc.armed_confirm.as_deref() == Some("junk-clean") {
                        s.clean_apps_junk();
                    } else {
                        s.pc.armed_confirm = Some("junk-clean".into());
                    }
                }),
            ));
        }
    }

    if let Some((ref line, ref undo_tok, undone)) = s.pc.installer_cache_done {
        let mut acts = row().gap(ROW_CONTROL_GAP).center_y();
        if !undone && let Some(tok) = undo_tok {
            let tok_c = tok.clone();
            acts = acts.child(
                Btn::secondary("apps-ic-undo", "Put back")
                    .compact()
                    .on_press(move |s: &mut AppState| {
                        s.undo_app_cleanup(UndoTarget::InstallerCache, tok_c.clone())
                    }),
            );
        }
        rows.push(ready_row(
            if undone {
                "Put back".into()
            } else {
                line.clone()
            },
            None,
            true,
            s.pc.installer_cache_error.clone(),
            acts,
        ));
    } else if let Some(ref cache) = s.pc.installer_cache
        && cache.bytes >= CACHE_WORTH
    {
        let is_armed = armed == Some("inst-cache");
        let lbl = if is_armed {
            format!("Move {}?", format_bytes(cache.bytes))
        } else {
            "Clear".into()
        };
        rows.push(ready_row(
            format!(
                "{} of Windows Installer files no app needs",
                format_bytes(cache.bytes)
            ),
            Some(format!(
                "{} {} of removed installers · To the Recycle Bin",
                cache.files,
                if cache.files == 1 { "copy" } else { "copies" }
            )),
            false,
            s.pc.installer_cache_error.clone(),
            Btn::danger("apps-inst-cache-clean", lbl)
                .compact()
                .armed(is_armed)
                .disabled(busy)
                .on_press(|s: &mut AppState| {
                    if s.pc.armed_confirm.as_deref() == Some("inst-cache") {
                        s.clean_installer_cache();
                    } else {
                        s.pc.armed_confirm = Some("inst-cache".into());
                    }
                }),
        ));
    }

    let idle: Vec<&InstalledAppItem> = programs
        .iter()
        .filter(|a| is_unused_app(a, today))
        .collect();
    if !idle.is_empty() {
        let idle_bytes: u64 = idle.iter().filter_map(|a| a.bytes).sum();
        let idle_names: Vec<String> = idle.iter().map(|a| a.name.clone()).collect();
        rows.push(ready_row(
            format!(
                "{} {} not opened in three months",
                idle.len(),
                if idle.len() == 1 { "app" } else { "apps" }
            ),
            Some(format!(
                "{}: {}",
                format_bytes(idle_bytes),
                names_summary(&idle_names)
            )),
            false,
            None,
            Btn::secondary("apps-show-unused", "Show")
                .aria_label("Show unused apps")
                .compact()
                .on_press(|s: &mut AppState| {
                    s.pc.apps_only_unused = true;
                    s.pc.apps_sort_by = AppsSortBy::Size;
                    s.pc.apps_sort_back = false;
                }),
        ));
    }

    (!rows.is_empty()).then(|| list_card(None, None, rows).key("apps-ready-section"))
}

fn last_used_label(app: &InstalledAppItem) -> Option<String> {
    let filled = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    };
    filled(&app.quiet_since)
        .map(|q| format!("Before {q}"))
        .or_else(|| filled(&app.last_opened))
}

fn app_table_row(app: &InstalledAppItem, s: &AppState, show_last_used: bool) -> El {
    let id = app.id.clone();
    let is_armed =
        s.pc.armed_uninstall
            .as_ref()
            .is_some_and(|(armed_id, _)| armed_id == &app.id);
    let working = s.pc.apps_busy_id.as_deref() == Some(app.id.as_str());
    let disabled = (s.pc.apps_busy_id.is_some() && !working) || s.pc.apps_run.is_some();
    let select_mode = s.pc.apps_select_mode;
    let pickable = is_pickable(app);
    let picked = s.pc.apps_picked.contains(&app.id);
    let row_err = s.pc.apps_errors.get(&app.id);

    let leading = if select_mode && pickable {
        let id_pick = app.id.clone();
        checkbox_btn(
            format!("app-pick-{}", app.id),
            format!("Select {}", app.name),
            picked,
            move |s: &mut AppState| {
                if !s.pc.apps_picked.remove(&id_pick) {
                    s.pc.apps_picked.insert(id_pick.clone());
                }
            },
        )
    } else if let Some(img) = s.app_icon_image(&app.id) {
        el().size(28.0, 28.0)
            .radius(RADIUS_SMALL)
            .center()
            .fill(subtle_fill())
            .child(
                el().size(20.0, 20.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            )
    } else {
        let initial = app
            .name
            .chars()
            .next()
            .map(|c| c.to_string())
            .unwrap_or_default();
        el().size(28.0, 28.0)
            .radius(RADIUS_SMALL)
            .center()
            .fill(subtle_fill())
            .child(text(initial).font(type_section()).color(fg_muted()))
    };

    let sub = app
        .kept
        .as_deref()
        .or(app.caution.as_deref())
        .or(app.publisher.as_deref())
        .unwrap_or("")
        .to_string();
    let size_txt = app.bytes.map(format_bytes).unwrap_or_else(|| "—".into());
    let last_used = last_used_label(app).unwrap_or_default();

    let action_word = if app.replaces.is_some() {
        "Remove"
    } else if app.uninstaller {
        "Uninstall"
    } else {
        "Clean up"
    };

    let action_slot = if !app.removable || select_mode {
        el()
    } else if working {
        row()
            .w_full()
            .h_full()
            .justify_end()
            .center_y()
            .child(text("Removing…").font(type_small()).color(fg_muted()))
    } else if is_armed {
        let confirm_btn = Btn::danger(format!("app-confirm-{}", app.id), "Confirm uninstall")
            .compact()
            .armed(true)
            .aria_label(format!("Confirm uninstall {}", app.name))
            .on_press(move |s: &mut AppState| s.arm_or_confirm_uninstall(&id))
            .on_key(|s: &mut AppState, ev, _| {
                if ev.key == Key::Escape && s.pc.armed_uninstall.is_some() {
                    s.disarm_uninstall();
                    true
                } else {
                    false
                }
            });
        row()
            .key(format!("app-confirm-slot-{}", app.id))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .justify_end()
            .center_y()
            .transition(Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)))
            .child(confirm_btn)
    } else {
        let uninstall_btn = Btn::secondary(format!("app-uninst-{}", app.id), action_word)
            .compact()
            .aria_label(format!("{action_word} {}", app.name))
            .disabled(disabled)
            .on_press(move |s: &mut AppState| s.arm_or_confirm_uninstall(&id));
        row()
            .key(format!("app-uninst-slot-{}", app.id))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .justify_end()
            .center_y()
            .transition(Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)))
            .child(uninstall_btn)
    };

    let mut content_row = row()
        .w_full()
        .min_h(ROW_INNER_MIN_H)
        .gap(ROW_GAP)
        .center_y()
        .child(leading)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(app.name.clone())
                        .font(type_control())
                        .color(FG)
                        .w_full()
                        .wrap(),
                )
                .children((!sub.is_empty()).then(|| {
                    text(sub)
                        .font(type_small())
                        .color(fg_muted())
                        .w_full()
                        .wrap()
                }))
                .children(row_err.map(|e| {
                    text(e.clone())
                        .font(type_small())
                        .color(bad())
                        .w_full()
                        .wrap()
                })),
        );
    if show_last_used {
        content_row = content_row.child(
            el().w(scaled(112.0)).child(
                text(last_used)
                    .key(format!("app-used-{}", app.id))
                    .font(type_small())
                    .color(fg_muted())
                    .truncate(),
            ),
        );
    }
    content_row = content_row
        .child(
            row()
                .w(scaled(72.0))
                .justify_end()
                .child(text(size_txt).font(type_small()).color(fg_muted())),
        )
        .child(el().w(scaled(140.0)).h(28.0).child(action_slot));

    col()
        .key(format!("app-row-{}", app.id))
        .w_full()
        .min_h(ROW_MIN_H)
        .px(ROW_PAD_X)
        .py(ROW_PAD_Y)
        .justify_center()
        .child(content_row)
}

fn sort_head_btn(key: &'static str, label: &'static str, by: AppsSortBy, s: &AppState) -> El {
    let active = s.pc.apps_sort_by == by;
    let mut inner =
        row()
            .gap(4.0)
            .center_y()
            .child(
                text(label)
                    .font(type_control())
                    .color(if active { FG } else { fg_muted() }),
            );
    if active {
        inner = inner.child(
            el().center()
                .rotate(if s.pc.apps_sort_back {
                    std::f32::consts::PI
                } else {
                    0.0
                })
                .motion(SPRING_MOVE)
                .child(icon_chevron_down(12.0, FG)),
        );
    }
    el().key(key)
        .role("button")
        .label(format!("Sort by {label}"))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .min_h(28.0)
        .px(6.0)
        .radius(RADIUS_SMALL)
        .center_y()
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .on_press(move |s: &mut AppState| {
            if s.pc.apps_sort_by == by {
                s.pc.apps_sort_back = !s.pc.apps_sort_back;
            } else {
                s.pc.apps_sort_by = by;
                s.pc.apps_sort_back = false;
            }
        })
        .child(inner)
}

fn startup_off_locked(item: &StartupItem) -> bool {
    item.read_only || (item.locked && item.lock_kind.as_deref() != Some("updater"))
}

fn plain_startup_copy(raw: &str) -> String {
    match raw.trim() {
        "Blocked by policy" => {
            "Windows policy blocks this change. Check Windows Settings or contact your administrator."
                .into()
        }
        "Exo needs this one to keep WebView2 up to date." => {
            "Exo needs this updater to keep its web pages working.".into()
        }
        other => other.to_string(),
    }
}

fn startup_off_detail(item: &StartupItem) -> String {
    if item.read_only && item.status.as_deref().is_none_or(|st| st.trim().is_empty()) {
        return "Exo can’t enable this startup app. Check Windows Settings, then try again.".into();
    }
    if let Some(ref st) = item.status
        && !st.trim().is_empty()
    {
        return plain_startup_copy(st);
    }
    "Turned off".into()
}

fn startup_detail(item: &StartupItem) -> String {
    if let Some(ref st) = item.status
        && !st.is_empty()
    {
        return plain_startup_copy(st);
    }
    if item.missing {
        return "Its program is gone: safe to turn off".into();
    }
    let word = match item.verdict.as_deref() {
        Some("remove") => Some("Safe to turn off"),
        Some("keep") => Some("Worth keeping"),
        _ => None,
    };
    if item.verdict.as_deref() == Some("remove") {
        return word.unwrap_or("").into();
    }
    if let Some(ref without) = item.without
        && !without.is_empty()
    {
        return plain_startup_copy(without);
    }
    if let Some(ref does) = item.does
        && !does.is_empty()
    {
        return plain_startup_copy(does);
    }
    if let Some(w) = word {
        return w.into();
    }
    if let Some(ref pub_name) = item.publisher
        && !pub_name.trim().is_empty()
    {
        return pub_name.trim().to_string();
    }
    match item.source.as_str() {
        "task" => "Scheduled background task".into(),
        "service" => "Windows background service".into(),
        _ => "Starts when you sign in".into(),
    }
}

fn is_windows_startup_id(id: &str) -> bool {
    id.starts_with("run:")
        || id.starts_with("run32:")
        || id.starts_with("runonce:")
        || id.starts_with("runonce32:")
        || id.starts_with("folder:")
        || id.starts_with("package:")
}

fn format_turned_off_day(iso: &str) -> String {
    let date_part = iso.split('T').next().unwrap_or(iso);
    let mut parts = date_part.split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return format!("Turned off {date_part}");
    };
    let month = match m.parse::<u32>().ok() {
        Some(1) => "Jan",
        Some(2) => "Feb",
        Some(3) => "Mar",
        Some(4) => "Apr",
        Some(5) => "May",
        Some(6) => "Jun",
        Some(7) => "Jul",
        Some(8) => "Aug",
        Some(9) => "Sep",
        Some(10) => "Oct",
        Some(11) => "Nov",
        Some(12) => "Dec",
        _ => return format!("Turned off {date_part}"),
    };
    let day = d.parse::<u32>().unwrap_or(1);
    format!("Turned off {month} {day}, {y}")
}

fn startup_icon_box(s: &AppState, name: &str, icon_key: Option<&str>) -> El {
    if let Some(key) = icon_key
        && let Some(img) = s.app_icon_image(key)
    {
        return el()
            .size(28.0, 28.0)
            .radius(RADIUS_SMALL)
            .center()
            .fill(subtle_fill())
            .child(
                el().size(20.0, 20.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
    }
    let initial = name
        .chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_default();
    el().size(28.0, 28.0)
        .radius(RADIUS_SMALL)
        .center()
        .fill(subtle_fill())
        .child(text(initial).font(type_section()).color(fg_muted()))
}

struct GroupedStartupItem<'a> {
    item: &'a StartupItem,
    ids: Vec<String>,
}

struct GroupedStartupRemoved<'a> {
    item: &'a StartupRemovedItem,
    ids: Vec<String>,
}

struct StartupOffRow {
    id: String,
    ids: Vec<String>,
    name: String,
    icon: Option<String>,
    detail: String,
    command: String,
    amount: String,
    locked: bool,
    needed_by_exo: bool,
}

fn group_startup_items<'a>(
    items: impl Iterator<Item = &'a StartupItem>,
) -> Vec<GroupedStartupItem<'a>> {
    let mut out: Vec<GroupedStartupItem<'a>> = Vec::new();
    let mut idx_by_name: std::collections::HashMap<&'a str, usize> =
        std::collections::HashMap::new();
    for item in items {
        if let Some(&idx) = idx_by_name.get(item.name.as_str()) {
            out[idx].ids.push(item.id.clone());
        } else {
            idx_by_name.insert(item.name.as_str(), out.len());
            out.push(GroupedStartupItem {
                item,
                ids: vec![item.id.clone()],
            });
        }
    }
    out
}

fn group_startup_removed<'a>(
    items: impl Iterator<Item = &'a StartupRemovedItem>,
) -> Vec<GroupedStartupRemoved<'a>> {
    let mut out: Vec<GroupedStartupRemoved<'a>> = Vec::new();
    let mut idx_by_name: std::collections::HashMap<&'a str, usize> =
        std::collections::HashMap::new();
    for item in items {
        if let Some(&idx) = idx_by_name.get(item.name.as_str()) {
            out[idx].ids.push(item.id.clone());
        } else {
            idx_by_name.insert(item.name.as_str(), out.len());
            out.push(GroupedStartupRemoved {
                item,
                ids: vec![item.id.clone()],
            });
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn startup_line_row(
    s: &AppState,
    key: String,
    details_id: &str,
    name: &str,
    icon_key: Option<&str>,
    tag_label: &str,
    tag_tone: BadgeTone,
    detail: String,
    command: &str,
    amount: String,
    error: Option<String>,
    control: El,
) -> El {
    let leading = startup_icon_box(s, name, icon_key);
    let has_command = !command.trim().is_empty();
    let details_open = has_command && s.pc.startup_details_open.contains(details_id);
    let title_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(text(name.to_string()).font(type_control()).color(FG))
        .children((!tag_label.is_empty()).then(|| status_badge(tag_label.to_string(), tag_tone)));
    let mut copy = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(title_row)
        .children((!detail.is_empty()).then(|| {
            text(detail)
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .wrap()
        }))
        .children(error.map(|e| text(e).font(type_small()).color(bad()).w_full().wrap()));

    if details_open {
        copy = copy.child(
            col()
                .key(format!("startup-cmd-{details_id}"))
                .w_full()
                .min_w(0.0)
                .mt(4.0)
                .px(8.0)
                .py(6.0)
                .radius(RADIUS_SMALL)
                .fill(subtle_fill())
                .child(
                    text(command.trim().to_string())
                        .font(type_small())
                        .color(fg_muted())
                        .w_full()
                        .wrap(),
                ),
        );
    }

    let details_btn = has_command.then(|| {
        let did = details_id.to_string();
        Btn::quiet(
            format!("startup-details-{details_id}"),
            if details_open {
                "Hide details"
            } else {
                "Details"
            },
        )
        .compact()
        .expanded(details_open)
        .on_press(move |s: &mut AppState| {
            if !s.pc.startup_details_open.remove(&did) {
                s.pc.startup_details_open.insert(did.clone());
            }
        })
    });

    col()
        .key(key)
        .w_full()
        .min_h(ROW_MIN_H)
        .px(ROW_PAD_X)
        .py(ROW_PAD_Y)
        .justify_center()
        .child(
            row()
                .w_full()
                .min_h(ROW_INNER_MIN_H)
                .gap(ROW_GAP)
                .center_y()
                .child(leading)
                .child(copy)
                .children(details_btn)
                .children((!amount.is_empty()).then(|| {
                    row()
                        .w(scaled(72.0))
                        .justify_end()
                        .child(text(amount).font(type_small()).color(fg_muted()))
                }))
                .child(row().justify_end().center_y().child(control)),
        )
}

fn startup_tab_body(s: &AppState, q: &str) -> El {
    let searching = !q.is_empty();
    let items =
        s.pc.startup_list
            .as_ref()
            .map(|l| l.items.as_slice())
            .unwrap_or(&[]);
    let removed_items =
        s.pc.startup_list
            .as_ref()
            .map(|l| l.removed.as_slice())
            .unwrap_or(&[]);

    let grouped_items = group_startup_items(items.iter().filter(|i| {
        if !searching {
            return true;
        }
        let hay = format!(
            "{} {} {}",
            i.name,
            i.publisher.as_deref().unwrap_or(""),
            i.command
        )
        .to_lowercase();
        hay.contains(q)
    }));
    let grouped_removed = group_startup_removed(
        removed_items
            .iter()
            .filter(|r| !searching || r.name.to_lowercase().contains(q)),
    );

    let mut broken: Vec<&GroupedStartupItem> = Vec::new();
    let mut on_items: Vec<&GroupedStartupItem> = Vec::new();
    let mut bg_on_items: Vec<&GroupedStartupItem> = Vec::new();
    let mut off_rows: Vec<StartupOffRow> = Vec::new();
    let mut bg_off_rows: Vec<StartupOffRow> = Vec::new();

    for g in &grouped_items {
        if g.item.missing {
            broken.push(g);
        } else if g.item.source == "task" {
            if g.item.enabled {
                bg_on_items.push(g);
            } else {
                bg_off_rows.push(StartupOffRow {
                    id: g.item.id.clone(),
                    ids: g.ids.clone(),
                    name: g.item.name.clone(),
                    icon: g.item.icon.clone(),
                    detail: startup_off_detail(g.item),
                    command: g.item.command.clone(),
                    amount: if g.item.memory > 0 {
                        format_bytes(g.item.memory)
                    } else {
                        String::new()
                    },
                    locked: startup_off_locked(g.item),
                    needed_by_exo: g.item.locked && g.item.lock_kind.as_deref() == Some("updater"),
                });
            }
        } else if g.item.enabled {
            on_items.push(g);
        } else {
            off_rows.push(StartupOffRow {
                id: g.item.id.clone(),
                ids: g.ids.clone(),
                name: g.item.name.clone(),
                icon: g.item.icon.clone(),
                detail: startup_off_detail(g.item),
                command: g.item.command.clone(),
                amount: if g.item.memory > 0 {
                    format_bytes(g.item.memory)
                } else {
                    String::new()
                },
                locked: startup_off_locked(g.item),
                needed_by_exo: g.item.locked && g.item.lock_kind.as_deref() == Some("updater"),
            });
        }
    }

    for g in &grouped_removed {
        let row = StartupOffRow {
            id: g.item.id.clone(),
            ids: g.ids.clone(),
            name: g.item.name.clone(),
            icon: g.item.icon.clone(),
            detail: format_turned_off_day(&g.item.at),
            command: String::new(),
            amount: String::new(),
            locked: false,
            needed_by_exo: false,
        };
        if is_windows_startup_id(&g.item.id) {
            off_rows.push(row);
        } else {
            bg_off_rows.push(row);
        }
    }

    off_rows.sort_by_key(|a| a.name.to_lowercase());
    bg_off_rows.sort_by_key(|a| a.name.to_lowercase());

    let bg_count = bg_on_items.len() + bg_off_rows.len();

    let mut list_col = col().key("pc-startup-scroll").w_full().gap(PAGE_GAP);

    if broken.is_empty() && on_items.is_empty() && off_rows.is_empty() && bg_count == 0 {
        let empty = if searching {
            "Nothing matches."
        } else {
            "Nothing starts with Windows."
        };
        return list_col
            .child(page_card(None, None).child(text(empty).font(type_body()).color(fg_muted())));
    }

    let render_on_row = |g: &GroupedStartupItem| -> El {
        let required = g.item.locked || g.item.read_only;
        let ids = g.ids.clone();
        let err = g
            .ids
            .iter()
            .find_map(|id| s.pc.startup_errors.get(id).cloned());
        let amount = if g.item.memory > 0 {
            format_bytes(g.item.memory)
        } else {
            String::new()
        };
        let ctrl = if required {
            status_badge("Required".into(), BadgeTone::Neutral)
        } else {
            Switch::new(
                format!("startup-sw-{}", g.item.id),
                format!("Turn off {}", g.item.name),
                true,
            )
            .on_press(move |s: &mut AppState| s.toggle_startup_ids(ids.clone(), false))
        };
        startup_line_row(
            s,
            format!("startup-row-{}", g.item.id),
            &g.item.id,
            &g.item.name,
            g.item.icon.as_deref(),
            "",
            BadgeTone::Neutral,
            startup_detail(g.item),
            &g.item.command,
            amount,
            err,
            ctrl,
        )
    };

    let render_off_row = |r: &StartupOffRow| -> El {
        let ids = r.ids.clone();
        let err = r
            .ids
            .iter()
            .find_map(|id| s.pc.startup_errors.get(id).cloned());
        let (tag_label, tag_tone) = if r.needed_by_exo {
            ("Needed by Exo", BadgeTone::Warn)
        } else {
            ("", BadgeTone::Neutral)
        };
        let ctrl = if r.locked {
            row()
        } else if r.needed_by_exo {
            Btn::primary(format!("startup-sw-{}", r.id), "Turn on")
                .aria_label(format!("Turn on {}", r.name))
                .compact()
                .on_press(move |s: &mut AppState| s.toggle_startup_ids(ids.clone(), true))
        } else {
            Switch::new(
                format!("startup-sw-{}", r.id),
                format!("Turn on {}", r.name),
                false,
            )
            .on_press(move |s: &mut AppState| s.toggle_startup_ids(ids.clone(), true))
        };
        startup_line_row(
            s,
            format!("startup-row-{}", r.id),
            &r.id,
            &r.name,
            r.icon.as_deref(),
            tag_label,
            tag_tone,
            r.detail.clone(),
            &r.command,
            r.amount.clone(),
            err,
            ctrl,
        )
    };

    if !broken.is_empty() {
        let title = format!("Broken ({})", broken.len());
        let action = (broken.len() > 1).then(|| {
            let all_ids: Vec<String> = broken.iter().flat_map(|g| g.ids.clone()).collect();
            Btn::secondary("startup-clean-broken", "Clean up broken apps")
                .compact()
                .on_press(move |s: &mut AppState| s.toggle_startup_ids(all_ids.clone(), false))
        });
        let rows: Vec<El> = broken
            .iter()
            .map(|g| {
                let ids = g.ids.clone();
                let err = g
                    .ids
                    .iter()
                    .find_map(|id| s.pc.startup_errors.get(id).cloned());
                startup_line_row(
                    s,
                    format!("startup-row-{}", g.item.id),
                    &g.item.id,
                    &g.item.name,
                    g.item.icon.as_deref(),
                    "App removed",
                    BadgeTone::Warn,
                    "Its app was uninstalled · safe to remove".into(),
                    &g.item.command,
                    String::new(),
                    err,
                    Btn::secondary(format!("startup-rm-{}", g.item.id), "Remove")
                        .aria_label(format!("Remove {} from startup", g.item.name))
                        .compact()
                        .on_press(move |s: &mut AppState| s.toggle_startup_ids(ids.clone(), false)),
                )
            })
            .collect();
        list_col = list_col.child(list_card(Some(&title), action, rows));
    }

    if !on_items.is_empty() {
        let title = format!("Starts with Windows ({})", on_items.len());
        let rows: Vec<El> = on_items.iter().map(|g| render_on_row(g)).collect();
        list_col = list_col.child(list_card(Some(&title), None, rows));
    }

    if !off_rows.is_empty() {
        let title = format!("Turned off ({})", off_rows.len());
        let rows: Vec<El> = off_rows.iter().map(render_off_row).collect();
        list_col = list_col.child(list_card(Some(&title), None, rows));
    }

    if bg_count > 0 {
        let title = format!("Background tasks & services ({bg_count})");
        if searching {
            let mut rows: Vec<El> = bg_on_items.iter().map(|g| render_on_row(g)).collect();
            rows.extend(bg_off_rows.iter().map(render_off_row));
            list_col = list_col.child(list_card(Some(&title), None, rows));
        } else {
            let open = s.pc.startup_bg_open;
            let mut card = amoled_card(RADIUS_PANEL)
                .w_full()
                .clip_rounded(RADIUS_PANEL)
                .child(
                    el().w_full()
                        .px(ROW_HIGHLIGHT_INSET)
                        .py(ROW_HIGHLIGHT_INSET)
                        .child(
                            row()
                                .key("startup-bg-toggle")
                                .role("button")
                                .label(title.clone())
                                .expanded(open)
                                .cursor(Cursor::Pointer)
                                .focusable(true)
                                .focus_fill(selected_fill())
                                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                                .hit()
                                .press_on_down()
                                .press_scale(ROW_PRESS_SCALE)
                                .w_full()
                                .min_h(ROW_INNER_MIN_H)
                                .px(ROW_PAD_X - ROW_HIGHLIGHT_INSET)
                                .py(ROW_PAD_Y - ROW_HIGHLIGHT_INSET)
                                .radius(ROW_HIGHLIGHT_RADIUS)
                                .continuous_corners()
                                .justify_between()
                                .center_y()
                                .hover(hover_fill())
                                .press(pressed_fill())
                                .hover_motion(SPRING_QUICK, SPRING_BASE)
                                .motion(SPRING_QUICK)
                                .on_press(|s: &mut AppState| {
                                    s.pc.startup_bg_open = !s.pc.startup_bg_open
                                })
                                .child(text(title).font(type_section()).color(fg_muted()))
                                .child(
                                    el().center()
                                        .rotate(if open { std::f32::consts::PI } else { 0.0 })
                                        .motion(SPRING_MOVE)
                                        .child(icon_chevron_down(14.0, fg_muted())),
                                ),
                        ),
                );
            if open {
                let mut rows_wrap = col().key("startup-bg-rows").w_full().transition(
                    Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)),
                );
                for g in &bg_on_items {
                    rows_wrap = rows_wrap.child(divider()).child(render_on_row(g));
                }
                for r in &bg_off_rows {
                    rows_wrap = rows_wrap.child(divider()).child(render_off_row(r));
                }
                card = card.child(rows_wrap);
            }
            list_col = list_col.child(card);
        }
    }

    list_col
}

pub(crate) fn apps_room(s: &AppState) -> El {
    let q = s.pc.apps_query.text.trim().to_lowercase();
    let searching = !q.is_empty();
    let programs =
        s.pc.apps_list
            .as_ref()
            .map(|l| l.programs.as_slice())
            .unwrap_or(&[]);
    let main_count = programs.iter().filter(|p| !is_system_part(p)).count();
    let total_bytes: u64 = programs
        .iter()
        .filter(|p| !is_system_part(p))
        .filter_map(|p| p.bytes)
        .sum();
    let today = today_epoch_days();

    let count_word = if s.pc.apps_sub_tab == AppsSubTab::Startup {
        let items =
            s.pc.startup_list
                .as_ref()
                .map(|l| l.items.as_slice())
                .unwrap_or(&[]);
        let removed =
            s.pc.startup_list
                .as_ref()
                .map(|l| l.removed.as_slice())
                .unwrap_or(&[]);
        let active = group_startup_items(
            items
                .iter()
                .filter(|i| !i.missing && i.source != "task" && i.enabled),
        )
        .len();
        let off = group_startup_items(
            items
                .iter()
                .filter(|i| !i.missing && i.source != "task" && !i.enabled),
        )
        .len()
            + group_startup_removed(removed.iter().filter(|r| is_windows_startup_id(&r.id))).len();
        format!("{active} active · {off} turned off")
    } else {
        format!(
            "{main_count} app{} · {}",
            if main_count == 1 { "" } else { "s" },
            format_bytes(total_bytes)
        )
    };
    let tabs = chip_row([
        Chip::new(
            "apps-sub-installed",
            "Apps",
            s.pc.apps_sub_tab == AppsSubTab::Installed,
        )
        .on_press(|s: &mut AppState| s.pc.apps_sub_tab = AppsSubTab::Installed),
        Chip::new(
            "apps-sub-startup",
            "Startup",
            s.pc.apps_sub_tab == AppsSubTab::Startup,
        )
        .on_press(|s: &mut AppState| s.pc.apps_sub_tab = AppsSubTab::Startup),
    ]);
    let search = SearchField::new("apps-search-input", &s.pc.apps_query, "Search apps")
        .placeholder("Search")
        .width(240.0)
        .on_edit(edit_access(|s: &mut AppState| &mut s.pc.apps_query));

    let body = if s.pc.apps_sub_tab == AppsSubTab::Startup {
        startup_tab_body(s, &q)
    } else {
        let mut filtered: Vec<&InstalledAppItem> = programs
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.name.to_lowercase().contains(&q)
                    || p.publisher
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&q)
            })
            .filter(|p| !s.pc.apps_only_unused || is_unused_app(p, today))
            .collect();

        filtered.sort_by(|a, b| {
            let ord = match s.pc.apps_sort_by {
                AppsSortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                AppsSortBy::Size => b.bytes.unwrap_or(0).cmp(&a.bytes.unwrap_or(0)),
                AppsSortBy::Used => {
                    let la = a
                        .quiet_since
                        .as_deref()
                        .or(a.last_opened.as_deref())
                        .unwrap_or("9999");
                    let lb = b
                        .quiet_since
                        .as_deref()
                        .or(b.last_opened.as_deref())
                        .unwrap_or("9999");
                    la.cmp(lb)
                        .then_with(|| b.bytes.unwrap_or(0).cmp(&a.bytes.unwrap_or(0)))
                }
            };
            if s.pc.apps_sort_back {
                ord.reverse()
            } else {
                ord
            }
        });

        let main_apps: Vec<&InstalledAppItem> = filtered
            .iter()
            .copied()
            .filter(|p| !is_system_part(p))
            .collect();
        let parts: Vec<&InstalledAppItem> = filtered
            .iter()
            .copied()
            .filter(|p| is_system_part(p))
            .collect();

        let visible_main = &main_apps[..main_apps.len().min(120)];
        let visible_parts = &parts[..parts.len().min(60)];
        let show_parts = searching || s.pc.apps_parts_open;
        let shown_parts: &[&InstalledAppItem] = if show_parts { visible_parts } else { &[] };
        let show_last_used = visible_main
            .iter()
            .chain(shown_parts)
            .any(|a| last_used_label(a).is_some());
        let wide_select = s.pc.apps_run.is_some() || !s.pc.apps_picked.is_empty();

        let mut select_controls = row().gap(ROW_CONTROL_GAP).center_y().justify_end();
        if let Some((at, of)) = s.pc.apps_run {
            let status_txt = if at == 0 {
                "Preparing…".to_string()
            } else {
                format!("{at} of {of}")
            };
            select_controls = select_controls.child(
                text(status_txt)
                    .key("apps-run-status")
                    .font(type_small())
                    .color(warn()),
            );
        } else {
            if !s.pc.apps_picked.is_empty() {
                let picked_ids: Vec<String> = s.pc.apps_picked.iter().cloned().collect();
                let count = picked_ids.len();
                let is_armed = s.pc.armed_confirm.as_deref() == Some("apps-many");
                let lbl = if is_armed {
                    format!("Uninstall {count}?")
                } else {
                    format!("Uninstall {count}")
                };
                select_controls = select_controls.child(
                    Btn::danger("apps-uninstall-picked", lbl)
                        .compact()
                        .armed(is_armed)
                        .disabled(s.pc.apps_busy_id.is_some())
                        .on_press(move |s: &mut AppState| {
                            if s.pc.armed_confirm.as_deref() == Some("apps-many") {
                                s.uninstall_many_apps(picked_ids.clone());
                            } else {
                                s.pc.armed_confirm = Some("apps-many".into());
                            }
                        }),
                );
            }
            select_controls = select_controls.child(
                Btn::secondary(
                    "apps-select-toggle",
                    if s.pc.apps_select_mode {
                        "Cancel"
                    } else {
                        "Select"
                    },
                )
                .compact()
                .on_press(|s: &mut AppState| {
                    s.pc.apps_select_mode = !s.pc.apps_select_mode;
                    if !s.pc.apps_select_mode {
                        s.pc.apps_picked.clear();
                        s.pc.armed_confirm = None;
                    }
                }),
            );
        }

        let mut table_head_row = row()
            .key("apps-table-head")
            .w_full()
            .min_h(36.0)
            .px(ROW_PAD_X)
            .py(4.0)
            .gap(ROW_GAP)
            .center_y()
            .child(el().w(28.0))
            .child(el().grow(1.0).min_w(0.0).child(sort_head_btn(
                "apps-head-name",
                "Name",
                AppsSortBy::Name,
                s,
            )));
        if show_last_used && !wide_select {
            table_head_row =
                table_head_row.child(el().key("apps-head-last-used").w(scaled(112.0)).child(
                    sort_head_btn("apps-sort-used", "Last used", AppsSortBy::Used, s),
                ));
        }
        if !wide_select {
            table_head_row =
                table_head_row.child(row().w(scaled(72.0)).justify_end().child(sort_head_btn(
                    "apps-sort-size",
                    "Size",
                    AppsSortBy::Size,
                    s,
                )));
        }
        table_head_row = table_head_row.child(
            row()
                .min_w(scaled(140.0))
                .justify_end()
                .child(select_controls),
        );

        let mut list_col = col().key("pc-apps-scroll").w_full().gap(PAGE_GAP);

        if !searching
            && !s.pc.apps_only_unused
            && let Some(ready) = ready_section(s, programs)
        {
            list_col = list_col.child(ready);
        }

        if let Some(err) = s.pc.apps_errors.get("many") {
            list_col = list_col.child(
                col().w_full().py(6.0).child(
                    text(err.clone())
                        .font(type_small())
                        .color(bad())
                        .w_full()
                        .wrap(),
                ),
            );
        }

        if s.pc.apps_only_unused {
            list_col = list_col.child(
                page_card(None, None).key("apps-unused-banner").child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .gap(ROW_GAP)
                        .child(
                            text("Not opened in three months")
                                .font(type_control())
                                .color(FG),
                        )
                        .child(
                            Btn::secondary("apps-show-all", "Show all")
                                .compact()
                                .on_press(|s: &mut AppState| s.pc.apps_only_unused = false),
                        ),
                ),
            );
        }

        let edge_removed = s.pc.apps_list.as_ref().is_some_and(|l| l.edge_removed);
        let show_edge =
            edge_removed && (!searching || "microsoft edge is blocked from returning".contains(&q));
        let add_back: Vec<_> =
            s.pc.windows_packages
                .iter()
                .filter(|p| {
                    p.add_back
                        && (!searching
                            || format!("{} {}", p.name, p.publisher.as_deref().unwrap_or(""))
                                .to_lowercase()
                                .contains(&q))
                })
                .collect();
        let parts_row_count = visible_parts.len() + usize::from(show_edge) + add_back.len();

        if visible_main.is_empty() && parts_row_count == 0 {
            list_col = list_col.child(
                amoled_card(RADIUS_PANEL)
                    .w_full()
                    .clip_rounded(RADIUS_PANEL)
                    .child(table_head_row)
                    .child(divider())
                    .child(
                        col()
                            .w_full()
                            .px(ROW_PAD_X)
                            .py(16.0)
                            .child(text("No apps match.").font(type_body()).color(fg_muted())),
                    ),
            );
        } else if !visible_main.is_empty() {
            let mut apps_card = amoled_card(RADIUS_PANEL)
                .w_full()
                .clip_rounded(RADIUS_PANEL)
                .child(table_head_row);
            for app in visible_main {
                apps_card = apps_card
                    .child(divider())
                    .child(app_table_row(app, s, show_last_used));
            }
            list_col = list_col.child(apps_card);
        } else {
            list_col = list_col.child(
                amoled_card(RADIUS_PANEL)
                    .w_full()
                    .clip_rounded(RADIUS_PANEL)
                    .child(table_head_row),
            );
        }

        if parts_row_count > 0 {
            let mut parts_card = amoled_card(RADIUS_PANEL)
                .w_full()
                .clip_rounded(RADIUS_PANEL)
                .child(
                    row()
                        .key("apps-parts-toggle")
                        .role("button")
                        .label(format!(
                            "Needed by Windows, games or Exo ({parts_row_count})"
                        ))
                        .expanded(show_parts)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                        .hit()
                        .press_on_down()
                        .press_scale(ROW_PRESS_SCALE)
                        .w_full()
                        .min_h(48.0)
                        .px(ROW_PAD_X)
                        .justify_between()
                        .center_y()
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(SPRING_QUICK, SPRING_BASE)
                        .motion(SPRING_QUICK)
                        .on_press(|s: &mut AppState| s.pc.apps_parts_open = !s.pc.apps_parts_open)
                        .child(
                            text(format!(
                                "Needed by Windows, games or Exo ({parts_row_count})"
                            ))
                            .font(type_section())
                            .color(fg_muted()),
                        )
                        .child(
                            el().center()
                                .rotate(if show_parts {
                                    std::f32::consts::PI
                                } else {
                                    0.0
                                })
                                .motion(SPRING_MOVE)
                                .child(icon_chevron_down(14.0, fg_muted())),
                        ),
                );
            if show_parts {
                let mut parts_rows = col().key("apps-parts-rows").w_full().transition(
                    Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)),
                );
                for app in visible_parts {
                    parts_rows =
                        parts_rows
                            .child(divider())
                            .child(app_table_row(app, s, show_last_used));
                }
                if show_edge {
                    let busy = s.pc.apps_busy_id.is_some();
                    parts_rows = parts_rows.child(divider()).child(ready_row(
                        "Microsoft Edge is blocked from returning".into(),
                        Some("Allow Windows to install Microsoft Edge again.".into()),
                        false,
                        None,
                        Btn::secondary("apps-allow-edge", "Allow Edge")
                            .compact()
                            .disabled(busy)
                            .on_press(|s: &mut AppState| s.allow_edge_browser()),
                    ));
                }
                for pkg in add_back {
                    let pid = pkg.id.clone();
                    let busy = s.pc.apps_busy_id.is_some();
                    parts_rows = parts_rows.child(divider()).child(ready_row(
                        format!("{} (removed)", pkg.name),
                        pkg.publisher.clone(),
                        false,
                        s.pc.apps_packages_error.clone(),
                        Btn::secondary(format!("apps-pkg-addback-{}", pkg.id), "Add back")
                            .compact()
                            .disabled(busy)
                            .on_press(move |s: &mut AppState| s.add_back_windows_package(&pid)),
                    ));
                }
                parts_card = parts_card.child(parts_rows);
            }
            list_col = list_col.child(parts_card);
        }

        list_col
    };

    page_frame("Apps")
        .key("apps-room")
        .status(text(count_word).font(type_body()).color(fg_muted()))
        .action(tabs)
        .action(search)
        .child(body)
        .build()
        .on_key(|s: &mut AppState, ev, _| {
            if ev.key == Key::Escape {
                if s.pc.armed_uninstall.is_some() {
                    s.disarm_uninstall();
                    return true;
                }
                if s.pc.armed_confirm.is_some() {
                    s.pc.armed_confirm = None;
                    return true;
                }
            }
            false
        })
}

#[cfg(test)]
mod tests {
    use crate::shell;
    use crate::state::{AppState, Room};
    use rune::motion_gate::Run;
    use rune::render::KIND_LIQUID_GLASS;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    #[test]
    fn apps_uninstall_hidden_at_rest_reveals_on_hover_and_confirms_in_place() {
        let mut state = AppState::default();
        if let Some(ref mut list) = state.pc.apps_list {
            for p in &mut list.programs {
                p.last_opened = None;
            }
        }
        state.switch_room(Room::Apps);
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.find("apps-head-last-used").is_none(),
            "Last used column should hide when no app has last_opened"
        );
        let glass_draws = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
            .count();
        assert!(
            glass_draws <= 3,
            "Apps: {glass_draws} Liquid Glass draws, bound 3"
        );

        let (_, rest_op) = rt
            .presented("app-uninst-app:obs")
            .expect("app-uninst-app:obs at rest");
        assert!(
            rest_op > 0.95,
            "Uninstall button must be visible at rest (opacity=1), got {rest_op}"
        );

        let (bx, by) = rt
            .find("app-uninst-app:obs")
            .expect("app-uninst-app:obs hit");
        rt.pointer_move(bx, by);
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.state
                .pc
                .armed_uninstall
                .as_ref()
                .is_some_and(|(id, _)| id == "app:obs"),
            "First click must arm in-place confirm without firing uninstall"
        );
        assert!(
            rt.state.notice.is_none(),
            "First click must not fire uninstall notice"
        );
        assert!(
            rt.find("app-confirm-app:obs").is_some(),
            "Confirm uninstall button must appear in place"
        );

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.pc.armed_uninstall.is_none(),
            "Escape must disarm uninstall"
        );

        let (bx2, by2) = rt.find("app-uninst-app:obs").expect("re-arm hit");
        rt.pointer_move(bx2, by2);
        rt.pointer_down(bx2, by2);
        rt.pointer_up(bx2, by2);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (cx, cy) = rt.find("app-confirm-app:obs").expect("confirm hit");
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.state.pc.armed_uninstall.is_none(),
            "Second click must disarm after firing"
        );
        assert_eq!(
            rt.state.notice.as_deref(),
            Some("Starting application uninstaller…")
        );
    }

    #[test]
    fn apps_shows_last_used_column_when_populated() {
        let mut state = AppState::default();
        state.switch_room(Room::Apps);
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.find("apps-head-last-used").is_some(),
            "Last used column should render when at least one app has last_opened"
        );
        let (rect, _) = rt
            .presented("app-used-app:obs")
            .expect("OBS last used cell");
        assert!(rect[2] > 1.0, "Last used value must be drawn, got {rect:?}");
    }

    #[test]
    fn apps_hides_last_used_column_when_no_shown_app_has_a_value() {
        let mut state = AppState::default();
        if let Some(ref mut list) = state.pc.apps_list {
            for p in &mut list.programs {
                p.last_opened = if p.id == "app:vcredist" {
                    Some("2026-11-20".into())
                } else {
                    Some("  ".into())
                };
                p.quiet_since = None;
            }
        }
        state.pc.apps_parts_open = false;
        state.switch_room(Room::Apps);
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("apps-head-last-used").is_none());
        assert!(rt.find("app-used-app:obs").is_none());
    }

    #[test]
    fn apps_hover_and_confirm_motion_gate() {
        for reduce_motion in [false, true] {
            let mut state = AppState::default();
            state.settings.reduce_motion = reduce_motion;
            state.switch_room(Room::Apps);
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            let mut run = Run::new(rt, 120.0);
            run.idle(0.5);
            run.step();
            run.act("hover app row", |rt| {
                if let Some((x, y)) = rt.find("app-row-app:obs") {
                    rt.pointer_move(x, y);
                }
            });
            run.play(0.4);
            run.act("arm uninstall", |rt| Run::tap(rt, "app-uninst-app:obs"));
            run.play(0.4);
            run.act("disarm via escape", |rt| {
                rt.key(KeyEvent {
                    key: Key::Escape,
                    mods: Mods::default(),
                });
            });
            run.play(0.4);
            let findings = run.finish();
            assert!(
                findings.is_empty(),
                "motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
            );
        }
    }

    #[test]
    fn startup_format_turned_off_day_and_detail_precedence() {
        assert_eq!(
            super::format_turned_off_day("2026-11-19T14:22:00Z"),
            "Turned off Nov 19, 2026"
        );
        assert_eq!(
            super::format_turned_off_day("2026-01-05"),
            "Turned off Jan 5, 2026"
        );
        assert!(super::is_windows_startup_id("run:Discord"));
        assert!(super::is_windows_startup_id("folder:Wooting"));
        assert!(!super::is_windows_startup_id("task:EdgeUpdate"));

        let mut item = exo_rpc::StartupItem {
            id: "run:foo".into(),
            name: "Foo".into(),
            command: "C:\\Foo\\foo.exe".into(),
            source: "run".into(),
            enabled: true,
            ..Default::default()
        };
        assert_eq!(super::startup_detail(&item), "Starts when you sign in");
        item.publisher = Some("Foo Corp".into());
        assert_eq!(super::startup_detail(&item), "Foo Corp");
        item.does = Some("Runs in background".into());
        assert_eq!(super::startup_detail(&item), "Runs in background");
        item.without = Some("Exo needs this one to keep WebView2 up to date.".into());
        assert_eq!(
            super::startup_detail(&item),
            "Exo needs this updater to keep its web pages working."
        );
        item.verdict = Some("remove".into());
        assert_eq!(super::startup_detail(&item), "Safe to turn off");
        item.missing = true;
        assert_eq!(
            super::startup_detail(&item),
            "Its program is gone: safe to turn off"
        );
        item.status = Some("Blocked by policy".into());
        assert_eq!(
            super::startup_detail(&item),
            "Windows policy blocks this change. Check Windows Settings or contact your administrator."
        );
    }

    #[test]
    fn startup_off_rows_keep_a_switch_or_say_why_not() {
        let mut state = AppState::default();
        state.switch_room(Room::Apps);
        state.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Startup;
        state.pc.startup_list = Some(exo_rpc::StartupListReply {
            ok: true,
            message: None,
            items: vec![
                exo_rpc::StartupItem {
                    id: "run:edge-update".into(),
                    name: "Microsoft Edge Update".into(),
                    command: "MicrosoftEdgeUpdate.exe /c".into(),
                    source: "run".into(),
                    enabled: false,
                    locked: true,
                    lock_kind: Some("updater".into()),
                    status: Some("Exo needs this updater to keep its web pages working.".into()),
                    ..Default::default()
                },
                exo_rpc::StartupItem {
                    id: "run:security".into(),
                    name: "Windows Security notification icon".into(),
                    command: "SecurityHealthSystray.exe".into(),
                    source: "run".into(),
                    enabled: false,
                    locked: true,
                    lock_kind: Some("security".into()),
                    status: Some("Your security software needs this one.".into()),
                    ..Default::default()
                },
                exo_rpc::StartupItem {
                    id: "run:policy".into(),
                    name: "Policy App".into(),
                    command: "policy.exe".into(),
                    source: "run".into(),
                    enabled: false,
                    read_only: true,
                    ..Default::default()
                },
            ],
            removed: vec![],
            extras: 0,
        });
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.find("startup-row-run:edge-update").is_some());
        assert!(
            rt.find("startup-sw-run:edge-update").is_some(),
            "A locked updater that is off can still be turned back on"
        );
        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("Needed by Exo"),
            "needed updater that is off must carry a warning badge"
        );
        assert!(
            a11y.contains("Turn on"),
            "needed updater that is off must present a clear Turn on action"
        );
        assert!(rt.find("startup-row-run:security").is_some());
        assert!(
            rt.find("startup-sw-run:security").is_none(),
            "Only an updater lock unlocks the switch"
        );
        assert!(rt.find("startup-row-run:policy").is_some());
        assert!(rt.find("startup-sw-run:policy").is_none());
        let policy = exo_rpc::StartupItem {
            read_only: true,
            command: "policy.exe".into(),
            ..Default::default()
        };
        assert_eq!(
            super::startup_off_detail(&policy),
            "Exo can’t enable this startup app. Check Windows Settings, then try again."
        );
    }

    #[test]
    fn startup_tab_groups_and_toggles_background_section() {
        let mut state = AppState::default();
        state.switch_room(Room::Apps);
        state.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Startup;
        state.pc.startup_list = Some(exo_rpc::StartupListReply {
            ok: true,
            message: None,
            items: vec![
                exo_rpc::StartupItem {
                    id: "run:wooting-1".into(),
                    name: "Wooting Background Service".into(),
                    command: "wooting-bg-service.exe".into(),
                    source: "run".into(),
                    enabled: true,
                    memory: 6_291_456,
                    ..Default::default()
                },
                exo_rpc::StartupItem {
                    id: "run:wooting-2".into(),
                    name: "Wooting Background Service".into(),
                    command: "wooting-bg-service.exe".into(),
                    source: "run".into(),
                    enabled: true,
                    ..Default::default()
                },
                exo_rpc::StartupItem {
                    id: "run:broken".into(),
                    name: "GoneApp".into(),
                    source: "run".into(),
                    enabled: true,
                    missing: true,
                    ..Default::default()
                },
                exo_rpc::StartupItem {
                    id: "task:bg-1".into(),
                    name: "Background Sync".into(),
                    source: "task".into(),
                    enabled: true,
                    ..Default::default()
                },
            ],
            removed: vec![exo_rpc::StartupRemovedItem {
                id: "run:claude".into(),
                name: "Claude Remote Control".into(),
                at: "2026-11-19T00:00:00Z".into(),
                icon: None,
                locked: false,
            }],
            extras: 0,
        });
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.find("startup-row-run:wooting-1").is_some());
        assert!(
            rt.find("startup-row-run:wooting-2").is_none(),
            "Duplicate startup names should collapse into a single grouped row"
        );
        assert!(rt.find("startup-row-run:broken").is_some());
        assert!(rt.find("startup-row-run:claude").is_some());
        assert!(rt.find("startup-bg-toggle").is_some());
        assert!(
            rt.find("startup-row-task:bg-1").is_none(),
            "Background tasks should start collapsed"
        );

        let (bx, by) = rt.find("startup-bg-toggle").expect("bg toggle hit");
        rt.pointer_move(bx, by);
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.state.pc.startup_bg_open);
        assert!(rt.find("startup-row-task:bg-1").is_some());
    }

    #[test]
    fn startup_icon_box_resolves_cached_app_icon_entry() {
        let mut state = AppState::default();
        state.install_waker(std::sync::Arc::new(|| {}));
        let tiny_png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+X2dIAAAAASUVORK5CYII=";
        state
            .pc
            .app_icons
            .insert("startup:demo".to_string(), tiny_png.to_string());
        let resolved = state.app_icon_image("startup:demo");
        assert!(
            resolved.is_some(),
            "startup icon key present in pc.app_icons should decode to an Image"
        );
        let _el = super::startup_icon_box(&state, "Demo App", Some("startup:demo"));
    }

    #[test]
    fn apps_scroll_fits_viewport_and_disabled_buttons_ignore_clicks() {
        let mut state = AppState::default();
        state.switch_room(Room::Apps);
        state.pc.apps_busy_id = Some("app:obs".into());
        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (room_rect, _) = rt.presented("apps-room").expect("apps-room rect");
        assert!(
            room_rect[1] + room_rect[3] <= 801.0,
            "apps-room must fit inside 800px viewport: {room_rect:?}"
        );
        let (scroll_rect, _) = rt.presented("pc-apps-scroll").expect("pc-apps-scroll rect");
        assert!(
            scroll_rect[3] > 150.0,
            "pc-apps-scroll must not collapse inside page_frame: {scroll_rect:?}"
        );

        let (rect, _) = rt
            .presented("app-uninst-app:armoury")
            .expect("app-uninst-app:armoury rect");
        let cx = rect[0] + rect[2] * 0.5;
        let cy = rect[1] + rect[3] * 0.5;
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(2.0 / 60.0);
        assert!(
            rt.state.pc.armed_uninstall.is_none(),
            "disabled uninstall button must ignore clicks while another app is busy"
        );

        rt.state.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Startup;
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        rt.frame(4.0 / 60.0);
        let (st_rect, _) = rt
            .presented("pc-startup-scroll")
            .expect("pc-startup-scroll rect");
        assert!(
            st_rect[3] > 100.0,
            "pc-startup-scroll must not collapse inside page_frame: {st_rect:?}"
        );
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_apps_storage_gpu_driver_proof() {
        use crate::gpu_tuning::GpuManualTuningUiState;
        use crate::pc_state::PcPartMenu;
        use exo_rpc::{
            CompressList, CompressListGame, CompressSettings, CompressState, DriveFix, DriveHealth,
            DriveInfo, DriveSpaceBreakdown, DriveTemp, DriveVolume, DriverLatest, DriverState,
            DrivesReply, JunkItem, StartupItem, StartupListReply, StartupRemovedItem,
        };
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};

        let out_dir =
            std::path::PathBuf::from(std::env::var("EXO_PROOF_DIR").unwrap_or_else(|_| {
                r"C:\Users\Erix\AppData\Local\Temp\exo-ui-review\proof-phase-b-apps".into()
            }));
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

        let mut capture =
            |name: String, state: AppState, (w, h): (u32, u32), scroll_part_y: f32| {
                let mut rt = Runtime::new(
                    state,
                    shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                );
                rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
                rt.set_glass_policy(rune::GlassPolicy::Glass);
                rt.frame(0.0);
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                rt.frame(2.0 / 60.0);
                if scroll_part_y > 0.0
                    && let Some((rect, _)) = rt.presented("pc-part-menu-scroll")
                {
                    let cx = rect[0] + rect[2] * 0.5;
                    let cy = rect[1] + rect[3] * 0.5;
                    rt.pointer_move(cx, cy);
                    rt.wheel(cx, cy, -scroll_part_y);
                    rt.pointer_move(0.0, 0.0);
                    rt.frame(2.5 / 60.0);
                }
                rt.settle_all();
                rt.frame(3.0 / 60.0);
                rt.settle_all();
                rt.frame(4.0 / 60.0);
                renderer.set_srgb_blend(rt.srgb_blend());
                renderer.set_fade_stops(rt.fade_stops());
                renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
                renderer.set_liquid_glass(rt.liquid_glass_frame());
                renderer.prepare(
                    &gpu.device,
                    &gpu.queue,
                    &mut rt.text.atlas,
                    &rt.instances,
                    (w, h),
                );
                let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
                let mut enc = gpu.device.create_command_encoder(&Default::default());
                renderer.draw(&mut enc, &target.view, rt.clear_color());
                target.copy(&mut enc);
                gpu.queue.submit([enc.finish()]);
                let pixels = target.read(&gpu.device);
                image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                    .expect("save proof png");
            };

        let make_apps_installed = || {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Apps);
            s.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Installed;
            s.pc.junk_items = Some(vec![
                JunkItem {
                    id: "temp".into(),
                    name: "Temporary files".into(),
                    bytes: 482_000_000,
                    ..Default::default()
                },
                JunkItem {
                    id: "shader".into(),
                    name: "Old browser caches".into(),
                    bytes: 215_000_000,
                    ..Default::default()
                },
            ]);
            s
        };

        let make_apps_startup = || {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Apps);
            s.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Startup;
            s.pc.startup_list = Some(StartupListReply {
                ok: true,
                message: None,
                items: vec![
                    StartupItem {
                        id: "run:gone".into(),
                        name: "Old Updater Helper".into(),
                        command: r"C:\Program Files\OldApp\updater.exe".into(),
                        source: "run".into(),
                        enabled: true,
                        missing: true,
                        ..Default::default()
                    },
                    StartupItem {
                        id: "run:discord".into(),
                        name: "Discord".into(),
                        command: r"C:\Users\Erix\AppData\Local\Discord\Update.exe".into(),
                        source: "run".into(),
                        enabled: true,
                        does: Some("Opens Discord in the background at sign-in".into()),
                        memory: 148_000_000,
                        ..Default::default()
                    },
                    StartupItem {
                        id: "run:wooting".into(),
                        name: "Wooting Background Service".into(),
                        command: "wooting-bg.exe".into(),
                        source: "run".into(),
                        enabled: true,
                        does: Some("Keeps keyboard lighting and profiles ready".into()),
                        memory: 12_000_000,
                        ..Default::default()
                    },
                    StartupItem {
                        id: "run:security".into(),
                        name: "Windows Security notification icon".into(),
                        command: "SecurityHealthSystray.exe".into(),
                        source: "run".into(),
                        enabled: true,
                        locked: true,
                        lock_kind: Some("security".into()),
                        ..Default::default()
                    },
                    StartupItem {
                        id: "task:edge".into(),
                        name: "Microsoft Edge Update".into(),
                        command: "MicrosoftEdgeUpdate.exe".into(),
                        source: "task".into(),
                        enabled: true,
                        ..Default::default()
                    },
                ],
                removed: vec![StartupRemovedItem {
                    id: "run:epic".into(),
                    name: "Epic Games Launcher".into(),
                    at: "2026-11-19T14:22:00Z".into(),
                    icon: None,
                    locked: false,
                }],
                extras: 1,
            });
            s
        };

        let make_storage = || {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::ExoAi);
            s.pc.exo_ai_storage_open = true;
            s.pc.drives = Some(DrivesReply {
                ok: true,
                message: None,
                drives: vec![
                    DriveInfo {
                        id: "disk0".into(),
                        model: "Samsung SSD 990 PRO 2TB".into(),
                        kind: "NVMe SSD".into(),
                        temperature: Some(DriveTemp {
                            now: 42,
                            warn: None,
                        }),
                        health: Some(DriveHealth {
                            life_used: Some(3),
                            ..Default::default()
                        }),
                        volumes: vec![DriveVolume {
                            letter: "C".into(),
                            total_gb: 1863.0,
                            free_gb: 612.0,
                        }],
                        space: Some(DriveSpaceBreakdown {
                            total: 2_000_000_000_000,
                            free: 657_000_000_000,
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    DriveInfo {
                        id: "disk1".into(),
                        model: "WD Black SN850X 4TB".into(),
                        kind: "NVMe SSD".into(),
                        temperature: Some(DriveTemp {
                            now: 38,
                            warn: None,
                        }),
                        health: Some(DriveHealth {
                            life_used: Some(1),
                            ..Default::default()
                        }),
                        volumes: vec![DriveVolume {
                            letter: "D".into(),
                            total_gb: 3726.0,
                            free_gb: 1420.0,
                        }],
                        space: Some(DriveSpaceBreakdown {
                            total: 4_000_000_000_000,
                            free: 1_524_000_000_000,
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                ],
                fixes: vec![
                    DriveFix {
                        key: "trim".into(),
                        label: "Automatic TRIM".into(),
                        detail: "Keeps SSD write speeds steady".into(),
                        applied: true,
                        restart: false,
                    },
                    DriveFix {
                        key: "directstorage".into(),
                        label: "NVMe power-saving delay".into(),
                        detail: "Prevents tiny hitching when loading game worlds".into(),
                        applied: false,
                        restart: false,
                    },
                ],
            });
            s.pc.compress_list = Some(CompressList {
                ok: true,
                saved: 42_800_000_000,
                potential: 31_400_000_000,
                settings: CompressSettings {
                    while_idle: true,
                    after_updates: true,
                },
                games: vec![
                    CompressListGame {
                        id: "demo:elden".into(),
                        title: "Elden Ring".into(),
                        eligible: false,
                        compress: CompressState {
                            state: "done".into(),
                            saved: 18_400_000_000,
                            size: Some(66_000_000_000),
                            ..Default::default()
                        },
                    },
                    CompressListGame {
                        id: "demo:cyber".into(),
                        title: "Cyberpunk 2077".into(),
                        eligible: true,
                        compress: CompressState {
                            state: "ready".into(),
                            size: Some(84_000_000_000),
                            ..Default::default()
                        },
                    },
                    CompressListGame {
                        id: "demo:cs2".into(),
                        title: "Counter-Strike 2".into(),
                        eligible: false,
                        compress: CompressState {
                            state: "needsConsent".into(),
                            anti_cheat: Some("VAC".into()),
                            size: Some(46_000_000_000),
                            ..Default::default()
                        },
                    },
                ],
            });
            s
        };

        let make_gpu_tuning = || {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::ExoAi);
            s.pc.part_menu = Some(PcPartMenu::Graphics);
            s.pc.gpu_tuning_ui = GpuManualTuningUiState::demo();
            s.pc.gpu_driver = Some(DriverState {
                ok: true,
                vendor: Some("nvidia".into()),
                installed: Some("566.14".into()),
                update: true,
                latest: Some(DriverLatest {
                    version: "566.36".into(),
                    released: Some("2026-11-18".into()),
                    size: 742_000_000,
                    kind: "Game Ready".into(),
                    page: None,
                }),
                ..Default::default()
            });
            s
        };

        let make_driver_consent = || {
            let mut s = make_gpu_tuning();
            s.pc.gpu_driver_consent_open = true;
            s
        };

        for size in [(1920u32, 1080u32), (1280u32, 800u32)] {
            capture(
                format!("apps-installed-{}x{}.png", size.0, size.1),
                make_apps_installed(),
                size,
                0.0,
            );
            capture(
                format!("apps-startup-{}x{}.png", size.0, size.1),
                make_apps_startup(),
                size,
                0.0,
            );
            capture(
                format!("storage-{}x{}.png", size.0, size.1),
                make_storage(),
                size,
                0.0,
            );
            capture(
                format!("driver-menu-{}x{}.png", size.0, size.1),
                make_gpu_tuning(),
                size,
                0.0,
            );
            capture(
                format!("gpu-tuning-{}x{}.png", size.0, size.1),
                make_gpu_tuning(),
                size,
                520.0,
            );
            capture(
                format!("driver-consent-{}x{}.png", size.0, size.1),
                make_driver_consent(),
                size,
                0.0,
            );
        }
    }

    #[test]
    fn apps_needed_heading_count_matches_rendered_rows_including_edge_and_search() {
        let mut s = AppState::default();
        s.switch_room(Room::Apps);
        s.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Installed;
        s.pc.windows_packages.clear();
        s.pc.apps_list = Some(exo_rpc::AppsListReply {
            ok: true,
            edge_removed: true,
            programs: vec![exo_rpc::InstalledAppItem {
                id: "app:vlc".into(),
                name: "VLC media player".into(),
                removable: true,
                ..Default::default()
            }],
        });
        s.pc.apps_query.text = "zzzznotfound".into();
        s.pc.apps_query.sync_invariants();

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("apps-parts-toggle").is_none(),
            "unmatched search must not show Needed heading with 0 count"
        );

        rt.update(|st, _| {
            st.pc.apps_query.text.clear();
            st.pc.apps_query.sync_invariants();
            st.pc.apps_parts_open = true;
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(rt.presented("apps-parts-toggle").is_some());
        assert!(rt.presented("apps-allow-edge").is_some());
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes.iter().any(|(_, n)| {
                n.value() == Some("Needed by Windows, games or Exo (1)")
                    || n.label() == Some("Needed by Windows, games or Exo (1)")
            }),
            "heading count must be 1 when 1 Edge row is shown"
        );
    }

    #[test]
    fn startup_row_hides_raw_command_until_details_expanded() {
        let mut s = AppState::default();
        s.switch_room(Room::Apps);
        s.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Startup;
        s.pc.startup_list = Some(exo_rpc::StartupListReply {
            ok: true,
            message: None,
            extras: 0,
            items: vec![exo_rpc::StartupItem {
                id: "run:edge-inst".into(),
                name: "Microsoft Edge Installer".into(),
                publisher: Some("Microsoft Corporation".into()),
                command:
                    "\"C:\\Program Files (x86)\\Microsoft\\EdgeUpdate\\setup.exe\" --msedgewebview"
                        .into(),
                source: "run".into(),
                enabled: true,
                locked: true,
                ..Default::default()
            }],
            removed: Vec::new(),
        });
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("startup-cmd-run:edge-inst").is_none());
        let (dx, dy) = rt
            .find("startup-details-run:edge-inst")
            .expect("Details button");
        rt.pointer_move(dx, dy);
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(rt.presented("startup-cmd-run:edge-inst").is_some());
    }

    #[test]
    fn startup_turned_off_row_without_date_shows_turned_off_instead_of_publisher() {
        let mut s = AppState::default();
        s.switch_room(Room::Apps);
        s.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Startup;
        s.pc.startup_list = Some(exo_rpc::StartupListReply {
            ok: true,
            message: None,
            extras: 0,
            items: vec![exo_rpc::StartupItem {
                id: "package:Microsoft.WindowsTerminal!Start".into(),
                name: "Windows Terminal".into(),
                publisher: Some("Microsoft Corporation".into()),
                command: "wt.exe".into(),
                source: "package".into(),
                enabled: false,
                ..Default::default()
            }],
            removed: vec![exo_rpc::StartupRemovedItem {
                id: "run:cu:Discord".into(),
                name: "Discord".into(),
                at: "2026-11-19T12:00:00Z".into(),
                ..Default::default()
            }],
        });

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("Windows Terminal"),
            "Windows Terminal must appear in Turned off group"
        );
        assert!(
            a11y.contains("\"Turned off\""),
            "Turned-off packaged row without a date must show Turned off subtitle"
        );
        assert!(
            !a11y.contains("Microsoft Corporation"),
            "Turned-off row must not show publisher text where neighbours show Turned off"
        );
    }
}
