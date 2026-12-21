use crate::events::EventRegistry;
use crate::state::AppState;
use exo_kit::IdlePlaceholder;
use exo_kit::{
    ACTION_GAP, Btn, FG, INLINE_GAP, KEY_SHEET_W, ListRow, PAGE_X, SHEET_BODY_PAD_Y, SHEET_HEAD_X,
    SHEET_PAD, SPACE_8, SPACE_16, STATUS_DOT, Segmented, Tone, bad, close_group, fg_secondary,
    modal_host, scaled, sheet_header, status_dot, store_logo, text_field_for, type_detail,
    type_mono,
};
use exo_rpc::{ActionResult, KeyPreview, METHOD_KEYS_ACTIVATE, METHOD_KEYS_PREVIEW};
use rune::{El, Key, Tx, col, edit_access, row, text, text_input};
use serde_json::json;

const KEY_STORES: [(&str, &str); 3] = [("steam", "Steam"), ("epic", "Epic"), ("gog", "GOG")];

#[derive(Debug, Clone)]
pub struct KeyModalState {
    pub store: String,
    pub edited: bool,
    pub note: Option<String>,
    pub copied_until: Option<f64>,
}

impl Default for KeyModalState {
    fn default() -> Self {
        Self {
            store: "steam".into(),
            edited: false,
            note: None,
            copied_until: None,
        }
    }
}

pub fn store_label_for_key(store: &str) -> &'static str {
    match store {
        "epic" => "Epic",
        "gog" => "GOG",
        _ => "Steam",
    }
}

pub fn detect_key_shape(raw: &str) -> Option<Option<&'static str>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('-').collect();
    let all_alnum = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric());
    if (parts.len() == 3 || parts.len() == 5) && parts.iter().all(|p| p.len() == 5 && all_alnum(p))
    {
        return Some(Some("steam"));
    }
    if parts.len() == 4 && parts.iter().all(|p| p.len() == 5 && all_alnum(p)) {
        return Some(Some("epic"));
    }
    if parts.len() == 1 && trimmed.len() == 18 && all_alnum(trimmed) {
        return Some(Some("gog"));
    }
    if parts.len() == 4 && parts.iter().all(|p| p.len() == 4 && all_alnum(p)) {
        return Some(None);
    }
    None
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on_raw("keys.found", |state, data| {
        let ok = data.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        let game_id = data
            .get("gameId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let message = data
            .get("message")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        if ok && let Some(gid) = game_id {
            state.close_key_modal();
            state.refresh_library();
            state
                .answers
                .stage(format!("game:{gid}"), exo_kit::Answer::done("Activated"));
            state.select_game_in_library(&gid, None);
        } else {
            state.answers.stage(
                if state.key_modal_open {
                    "key-submit"
                } else {
                    "home-add-btn"
                },
                exo_kit::Answer::failed(
                    "Couldn't activate",
                    message.unwrap_or_else(|| {
                        "No new game was confirmed. Check your Library before trying the key again."
                            .into()
                    }),
                ),
            );
        }
        true
    });
}

impl AppState {
    pub fn reset_key_modal_fields(&mut self) {
        self.key_modal.store = "steam".into();
        self.key_modal.edited = false;
        self.key_modal.note = None;
        self.key_modal.copied_until = None;
    }

    pub fn preview_clipboard_key(&mut self) {
        #[cfg(windows)]
        self.call_host_async(
            METHOD_KEYS_PREVIEW,
            json!({}),
            |s, res: Result<KeyPreview, String>| {
                if !s.key_modal_open || s.key_modal.edited {
                    return;
                }
                if let Ok(preview) = res {
                    if preview.looks_like_key
                        && let Some(ref key) = preview.key
                    {
                        s.key_input.text = key.clone();
                        s.key_input.sync_invariants();
                        if let Some(ref st) = preview.store
                            && matches!(st.as_str(), "steam" | "epic" | "gog")
                        {
                            s.key_modal.store = st.clone();
                        }
                    }
                    s.key_preview = Some(preview);
                }
            },
        );
    }

    pub fn copy_key_to_clipboard(&mut self, tx: &mut Tx) {
        let trimmed = self.key_input.text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        tx.copy(trimmed);
        self.key_modal.note = None;
        let until = tx.clock() + 1.8;
        self.key_modal.copied_until = Some(until);
        tx.wake_at(until);
    }

    pub fn activate_key_with_store(&mut self, tx: &mut Tx) {
        let trimmed = self.key_input.text.trim().to_string();
        if trimmed.is_empty() || self.key_submitting {
            return;
        }
        let store = self.key_modal.store.clone();
        if store == "epic" {
            tx.copy(trimmed.clone());
        }
        self.key_submitting = true;
        self.key_modal.note = None;
        #[cfg(windows)]
        {
            let store_name = store_label_for_key(&store);
            self.call_host_async(
                METHOD_KEYS_ACTIVATE,
                json!({ "key": trimmed, "store": store }),
                move |s, res: Result<ActionResult, String>| {
                    s.key_submitting = false;
                    match res {
                        Ok(reply) if reply.ok => {
                            let msg = reply
                                .message
                                .filter(|m| !m.trim().is_empty())
                                .unwrap_or_else(|| format!("Finish in {store_name}."));
                            s.answers.stage("key-submit", exo_kit::Answer::done(msg));
                        }
                        Ok(reply) => {
                            s.key_modal.note = Some(
                                reply
                                    .message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| {
                                        "Exo couldn’t open the redeem page. Try again.".into()
                                    }),
                            );
                        }
                        Err(_) => {
                            s.key_modal.note =
                                Some("Exo couldn’t open the redeem page. Try again.".into());
                        }
                    }
                    if let Some(reason) = s.key_modal.note.as_deref() {
                        s.answers.stage(
                            "key-submit",
                            exo_kit::Answer::failed("Couldn't activate", reason),
                        );
                    }
                },
            );
        }
        #[cfg(not(windows))]
        {
            self.key_submitting = false;
            self.answers.stage(
                "key-submit",
                exo_kit::Answer::done(format!("Finish in {}", store_label_for_key(&store))),
            );
        }
    }
}

fn key_modal_width(s: &AppState) -> f32 {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * PAGE_X).max(320.0)
    } else {
        f32::MAX
    };
    scaled(KEY_SHEET_W).min(w_room)
}

pub fn layers(s: &AppState) -> Vec<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let trimmed = s.key_input.text.trim();
    let trimmed_nonempty = !trimmed.is_empty();
    let preview_note = if !trimmed_nonempty {
        None
    } else if let Some(ref preview) = s.key_preview
        && preview.looks_like_key
        && preview.key.as_deref().map(str::trim) == Some(trimmed)
    {
        if let Some(ref store) = preview.store
            && matches!(store.as_str(), "steam" | "epic" | "gog")
        {
            Some((
                Some(store.as_str()),
                format!("Detected {} key", store_label_for_key(store)),
            ))
        } else {
            Some((None, "Valid key format detected".into()))
        }
    } else {
        match detect_key_shape(trimmed) {
            Some(Some(store)) => Some((
                Some(store),
                format!("Detected {} key", store_label_for_key(store)),
            )),
            Some(None) => Some((None, "Valid key format detected".into())),
            None => None,
        }
    };

    let input = text_input(&s.key_input, type_mono())
        .key("activate-key-input")
        .label("Product key")
        .autofocus()
        .w_full()
        .single_line()
        .color(FG)
        .placeholder_when_idle(&s.key_input, "XXXXX-XXXXX-XXXXX", fg_secondary())
        .on_edit(edit_access(|s: &mut AppState| &mut s.key_input))
        .on_input_change(|s: &mut AppState, _| {
            s.key_modal.edited = true;
            if let Some(Some(store)) = detect_key_shape(&s.key_input.text) {
                s.key_modal.store = store.to_string();
            }
        })
        .on_input_key(|s: &mut AppState, ev, _| {
            if ev.key == Key::Escape {
                s.close_key_modal();
                return true;
            }
            false
        })
        .on_submit(|s: &mut AppState, tx| s.activate_key_with_store(tx));

    let disabled = s.key_submitting;
    let mut stores = Segmented::new(
        "key-store",
        "Store",
        s.key_modal.store.clone(),
        |s: &mut AppState, id: &str, _: &mut Tx| {
            s.key_modal.edited = true;
            s.key_modal.store = id.to_string();
        },
    )
    .disabled(disabled);
    for (id, label) in KEY_STORES {
        stores = stores.option(id, label);
    }

    let note: El = if let Some((store_id, note)) = preview_note {
        let mut badge = row().key("key-detected-note").gap(INLINE_GAP).center_y();
        if let Some(logo) = store_id.and_then(|id| store_logo(id, 16.0)) {
            badge = badge.child(logo);
        } else {
            badge = badge.child(status_dot(Tone::Good, STATUS_DOT, None));
        }
        badge.child(text(note).font(type_detail()).color(FG))
    } else {
        text(if trimmed_nonempty {
            "Check the key, or pick its store"
        } else {
            "Enter or paste a product key to redeem it."
        })
        .key("key-empty-hint")
        .font(type_detail())
        .color(fg_secondary())
        .w_full()
        .wrap()
    };

    let mut body = vec![
        col()
            .w_full()
            .gap(SPACE_8)
            .child(text_field_for::<AppState>("activate-key-input", input))
            .child(note),
        ListRow::setting("Store")
            .control(stores.build())
            .divider(false)
            .build(),
    ];

    if let Some(ref err_note) = s.key_modal.note {
        body.push(
            text(err_note.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let can_submit = trimmed_nonempty && !s.key_submitting;
    let copied_active = s
        .key_modal
        .copied_until
        .is_some_and(|until| s.clock_secs() < until);
    let copy_btn = Btn::quiet(
        "key-copy",
        if copied_active { "Copied" } else { "Copy key" },
    )
    .disabled(!can_submit)
    .on_press_tx(|s: &mut AppState, tx| s.copy_key_to_clipboard(tx));

    let open_label = if s.key_submitting {
        "Opening redeem page…".to_string()
    } else if !trimmed_nonempty {
        "Activate key".to_string()
    } else {
        format!("Open {}", store_label_for_key(&s.key_modal.store))
    };
    let submit_btn = Btn::primary("key-submit", open_label)
        .answer(s.answers.get("key-submit"))
        .disabled(!trimmed_nonempty)
        .busy(s.key_submitting)
        .on_press_tx(|s: &mut AppState, tx| s.activate_key_with_store(tx));

    let footer = row()
        .w_full()
        .px(SHEET_PAD)
        .pt(SPACE_16)
        .pb(SHEET_PAD)
        .justify_end()
        .center_y()
        .gap(ACTION_GAP)
        .child(copy_btn)
        .child(Btn::quiet("key-cancel", "Cancel").on_press(|s: &mut AppState| s.close_key_modal()))
        .child(submit_btn);

    vec![
        modal_host("activate-key-modal", |s: &mut AppState| s.close_key_modal())
            .label("Activate key")
            .width(key_modal_width(s))
            .header(sheet_header(
                "Activate key",
                None,
                vec![close_group(
                    "key-close",
                    "Close key dialog",
                    |s: &mut AppState| s.close_key_modal(),
                )],
            ))
            .footer(footer)
            .body_padding(SHEET_HEAD_X, SHEET_BODY_PAD_Y)
            .children(body)
            .build(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::HostEvent;

    #[test]
    fn keys_found_event_closes_modal_opens_game_and_notifies() {
        let mut s = AppState::default();
        s.key_modal_open = true;
        let first_id = s.games[0].id.clone();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "keys.found".into(),
            data: json!({
                "ok": true,
                "gameId": first_id,
                "message": "Added to library"
            }),
        }));
        assert!(!s.key_modal_open);
        assert_eq!(s.selected_game_id.as_deref(), Some(first_id.as_str()));
        assert_eq!(s.game_answer(&first_id).unwrap().words(), "Activated");
    }

    #[test]
    fn keys_found_failure_answers_on_add() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "keys.found".into(),
            data: json!({ "ok": false }),
        }));
        let n = s.answers.get("home-add-btn").unwrap();
        assert_eq!(
            n.reason().unwrap(),
            "No new game was confirmed. Check your Library before trying the key again."
        );
    }

    #[test]
    fn empty_key_dialog_shows_neutral_copy_and_disabled_primary_until_typed() {
        let mut s = AppState::default();
        s.key_modal_open = true;
        s.key_preview = Some(KeyPreview {
            ok: true,
            looks_like_key: false,
            store: Some(String::new()),
            key: None,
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

        assert!(rt.presented("key-empty-hint").is_some());
        assert!(rt.presented("key-detected-note").is_none());
        let tree = rt.accessibility_tree();
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| n.label().is_some_and(|l| l.contains("Detected Store key"))),
            "empty key dialog must never claim Detected Store key"
        );
        let submit = tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == rune::rune_a11y::Role::Button && n.label() == Some("Activate key")
            })
            .map(|(_, n)| n)
            .expect("neutral Activate button when empty");
        assert!(submit.is_disabled());

        rt.update(|st, _| {
            st.key_input.text = "AAAAA-BBBBB-CCCCC".into();
            st.key_input.sync_invariants();
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(rt.presented("key-detected-note").is_some());
        let tree2 = rt.accessibility_tree();
        let open_steam = tree2
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Open Steam"))
            .map(|(_, n)| n)
            .expect("Open Steam button after valid Steam key");
        assert!(!open_steam.is_disabled());
    }
}
