use crate::events::EventRegistry;
use crate::state::{AppState, NoticeTone};
use exo_kit::{
    Btn, Chip, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, GlassBackdrop, IconBtn,
    PAGE_GUTTER, RADIUS_PANEL, RADIUS_PILL, RADIUS_SMALL, SEARCH_FIELD_H, SPRING_BASE,
    TITLEBAR_HEIGHT, apply_glass_over, bad, chip_row, control_border, divider, fg_muted,
    focus_ring_color, glass_still_control_fill, good, icon_close, modal_card_transition, scaled,
    scrim_fill, store_logo, type_mono, type_small, type_title,
};
use exo_rpc::{ActionResult, KeyPreview, METHOD_KEYS_ACTIVATE, METHOD_KEYS_PREVIEW};
use rune::{Cursor, El, Key, Transition, Tx, col, edit_access, el, row, text, text_input};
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
            state.push_notice(
                message.unwrap_or_else(|| "Key activated.".into()),
                NoticeTone::Good,
            );
            state.open_game_page(&gid);
        } else {
            state.push_notice(
                message.unwrap_or_else(|| {
                    "No new game was confirmed. Check your Library before trying the key again."
                        .into()
                }),
                NoticeTone::Bad,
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
                            s.push_notice(msg, NoticeTone::Good);
                            s.close_key_modal();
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
                },
            );
        }
        #[cfg(not(windows))]
        {
            self.key_submitting = false;
            self.push_notice(
                format!("Finish in {}.", store_label_for_key(&store)),
                NoticeTone::Good,
            );
            self.close_key_modal();
        }
    }
}

fn key_modal_width(s: &AppState) -> f32 {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * PAGE_GUTTER).max(320.0)
    } else {
        f32::MAX
    };
    scaled(420.0).min(w_room)
}

pub fn layers(s: &AppState) -> Vec<El> {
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
        .placeholder("XXXXX-XXXXX-XXXXX", fg_muted())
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

    let input_box = row()
        .w_full()
        .h(SEARCH_FIELD_H)
        .px(12.0)
        .center_y()
        .cursor(Cursor::Text)
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .fill(glass_still_control_fill())
        .border(1.0, control_border())
        .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .child(input);

    let disabled = s.key_submitting;
    let chips = chip_row(KEY_STORES.into_iter().map(|(id, label)| {
        let active = s.key_modal.store == id;
        Chip::new(format!("key-store-{id}"), label, active)
            .role("button")
            .disabled(disabled)
            .on_press(move |s: &mut AppState| {
                s.key_modal.edited = true;
                s.key_modal.store = id.to_string();
            })
    }));

    let header = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(12.0)
        .child(text("Activate key").font(type_title()).color(FG))
        .child(
            IconBtn::quiet(
                "key-close",
                "Close key dialog",
                icon_close(15.0, fg_muted()),
            )
            .compact()
            .on_press(|s: &mut AppState| s.close_key_modal()),
        );

    let mut content = col()
        .w_full()
        .padding(20.0)
        .gap(14.0)
        .child(header)
        .child(divider())
        .child(input_box)
        .child(chips);

    if let Some((store_id, note)) = preview_note {
        let mut badge = row().key("key-detected-note").gap(8.0).center_y();
        if let Some(logo) = store_id.and_then(|id| store_logo(id, 16.0)) {
            badge = badge.child(logo);
        } else {
            badge = badge.child(el().size(7.0, 7.0).radius(RADIUS_PILL).fill(good()));
        }
        content = content.child(badge.child(text(note).font(type_small()).color(FG)));
    } else if !trimmed_nonempty {
        content = content.child(
            text("Enter or paste a product key to redeem it.")
                .key("key-empty-hint")
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .wrap(),
        );
    }

    if let Some(ref err_note) = s.key_modal.note {
        content = content.child(
            text(err_note.clone())
                .font(type_small())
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
    let copy_btn = Btn::secondary(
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
        .disabled(!trimmed_nonempty)
        .busy(s.key_submitting)
        .on_press_tx(|s: &mut AppState, tx| s.activate_key_with_store(tx));

    let footer = row()
        .w_full()
        .justify_end()
        .gap(8.0)
        .child(copy_btn)
        .child(
            Btn::secondary("key-cancel", "Cancel").on_press(|s: &mut AppState| s.close_key_modal()),
        )
        .child(submit_btn);

    content = content.child(footer);

    let card = apply_glass_over(
        col()
            .key("activate-key-modal")
            .w(key_modal_width(s))
            .role("dialog")
            .label("Activate key")
            .radius(RADIUS_PANEL)
            .continuous_corners()
            .clip_rounded(RADIUS_PANEL)
            .hit()
            .cursor(Cursor::Default),
        ExoGlass::Panel,
        GlassBackdrop::Black,
    )
    .motion(SPRING_BASE)
    .transition(modal_card_transition())
    .modal(true, |s: &mut AppState| s.close_key_modal())
    .modal_live(["top-bar"])
    .modal_scrim(scrim_fill())
    .child(content);

    let host = col()
        .key("key-modal-host")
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
        assert_eq!(s.open_game_id.as_deref(), Some(first_id.as_str()));
        assert!(s.notices.is_empty());
        assert_eq!(s.notice.as_deref(), Some("Added to library"));
    }

    #[test]
    fn keys_found_failure_pushes_bad_notice() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "keys.found".into(),
            data: json!({ "ok": false }),
        }));
        let n = s.notices.back().expect("failure notice");
        assert_eq!(n.tone, NoticeTone::Bad);
        assert_eq!(
            n.text,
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
                n.role() == rune::accesskit::Role::Button && n.label() == Some("Activate key")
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
