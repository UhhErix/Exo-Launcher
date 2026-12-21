use super::*;

fn missing_poster(title: &str, width: f32, height: f32, key: String) -> El {
    let inner = (width - 2.0 * SPACE_16).max(1.0);
    let words = display_title(title);
    let words = if words.is_empty() { "Untitled" } else { &words };
    let display = exo_kit::type_display();
    let mut size = (inner * 0.32).min(48.0);
    let longest = words
        .split_whitespace()
        .max_by_key(|word| word.chars().count())
        .unwrap_or_default();
    let advance = rune::text::measure(longest, &[], display, None).0;
    if advance > 0.0 {
        size = size.min((display.size * inner / advance).max(18.0));
    }
    let size = size.min(inner * 0.22 + 8.0).max(14.0);
    let font = rune::TextStyle {
        size,
        line_height: (size * 1.04).ceil(),
        tracking: display.tracking * size / display.size,
        ..display
    };
    let lines = ((height - SPACE_24 * 2.0) / font.line_px())
        .floor()
        .clamp(1.0, 5.0);
    col()
        .key(key)
        .size(width, height)
        .fill(exo_kit::placeholder_fill())
        .px(SPACE_16)
        .justify_center()
        .inert()
        .a11y_hidden()
        .child(
            text(words.to_owned())
                .font(font)
                .color(FG)
                .w_full()
                .wrap_anywhere()
                .max_lines(lines as usize),
        )
}

fn store_mark(game: &Game, card_id: &str) -> El {
    let ink = fg_secondary();
    let store = game.store_display();
    let logo = exo_kit::store_logo_mono(store, 16.0, ink)
        .or_else(|| exo_kit::store_logo_mono(&game.store, 16.0, ink))
        .unwrap_or_else(|| {
            if store == "Local" {
                exo_kit::icon_monitor(16.0, ink)
            } else {
                exo_kit::icon_store(16.0, ink)
            }
        });
    el().key(format!("grid-store-{card_id}"))
        .size(16.0, 16.0)
        .center()
        .a11y_hidden()
        .inert()
        .child(logo)
}

fn play_button(card: &Game, game: &Game) -> El {
    let card_id = card.id.clone();
    let target = game.id.clone();
    let key = format!("grid-play-{card_id}");
    let title = display_title(&game.title);
    let store = store_display_name(&game.store);
    let label = if store.is_empty() {
        format!("Play {title}")
    } else {
        format!("Play {title} · {store}")
    };
    let button = IconBtn::primary(key.clone(), label, icon_play(16.0, PRIMARY_FG))
        .keys("Ctrl+Enter")
        .size_px(exo_kit::MEDIA_TILE_PLAY)
        .on_press_tx(move |_: &mut AppState, tx| {
            let card_id = card_id.clone();
            let target = target.clone();
            tx.read_presented(key.clone(), move |s: &mut AppState, drawn, tx| {
                if let Some((_, opacity)) = drawn {
                    if opacity >= 0.5 {
                        quick_play::play_visible(s, &card_id, Some(&target));
                    } else if quick_play::allowed(s)
                        && quick_play::visible_index(s, &card_id).is_some()
                    {
                        s.select_game_in_library(&card_id, Some(tx));
                    }
                }
            });
        })
        .focusable(false);
    el().pin(None, None, Some(SPACE_12), Some(SPACE_12))
        .group_opacity(0.0, 1.0)
        .child(button)
}

fn cover_card(
    cover: Option<LibraryCover>,
    game: &Game,
    slot: (f32, f32),
    radius: f32,
    key: String,
) -> El {
    match cover {
        Some((img, native)) => {
            let card = el()
                .key(key)
                .size(slot.0, slot.1)
                .radius(radius)
                .continuous_corners()
                .clip_rounded(radius)
                .child(crate::library_look::cover_face(
                    img.pixels(),
                    Some(native),
                    slot,
                ));
            #[cfg(test)]
            return card.mark(crate::state::art_mark(&img));
            #[cfg(not(test))]
            card
        }
        None => missing_poster(&game.title, slot.0, slot.1, key).radius(radius),
    }
}

fn grid_action(s: &AppState, game: &Game) -> El {
    let id = game.id.clone();
    let store = game.store.clone();
    let transfer = active_transfer_for(s, game);
    let paused = paused_for_game(s, game);
    let queued = paused.is_none() && is_queued_game(s, game);
    let resume = paused.filter(|p| p.can_resume).map(|p| p.game_id.clone());
    let open_downloads = queued || paused.is_some();
    let label = if let Some(p) = transfer {
        transfer_label(game, p)
    } else if queued {
        "View queue".to_owned()
    } else if resume.is_some() {
        "Resume download".to_owned()
    } else if paused.is_some() {
        "View downloads".to_owned()
    } else if let Some((action, _)) = s.launch_problem(&id, &store) {
        if action == "Play offline" && s.is_confirm_armed("gp-play-offline") {
            "Restart Steam offline?".to_string()
        } else {
            action.to_string()
        }
    } else {
        primary_verb(game).to_string()
    };
    let busy = label == "Installing requirements";
    // The card's one line is this control now, so what the game needs waits in its tip.
    let mut action = Btn::plain(format!("grid-action-{id}"), label).compact();
    if let Some((_, needs)) = s.launch_problem(&id, &store) {
        action = action.tip(needs);
    }
    action
        .icon_opt(if transfer.is_some() {
            Some(transfer_badge(game))
        } else if !game.installed && !open_downloads {
            Some(icon_download(16.0, fg_secondary()))
        } else {
            None
        })
        .disabled(transfer.is_some())
        .pad_x(0.0)
        .busy(busy)
        .answer(
            s.game_answer(&id)
                .or_else(|| s.answers.get_scoped("offline", &store)),
        )
        .on_press_tx(move |s: &mut AppState, tx| {
            if !queued && let Some(gid) = resume.as_deref() {
                s.resume_download_game(gid);
            } else if open_downloads {
                s.open_downloads();
            } else if !s.address_launch_problem(&id, &store, tx) {
                launch_or_install(s, &id)
            }
        })
}

/// Whether a card has something to say right now: a transfer, a queued or paused download, a fix
/// the game needs, or the answer to something just asked of it.
pub(super) fn grid_news(s: &AppState, game: &Game) -> bool {
    active_transfer_for(s, game).is_some()
        || is_queued_game(s, game)
        || paused_for_game(s, game).is_some()
        || s.game_answer(&game.id).is_some()
        || s.launch_problem(&game.id, &game.store).is_some_and(|p| {
            matches!(
                p.0,
                "Repair" | "Install requirements" | "Installing requirements"
            )
        })
}

pub(super) fn tile(
    s: &AppState,
    card: &Game,
    size: (f32, f32),
    scale: f32,
    caption: rune::TextStyle,
    selected: bool,
) -> El {
    let (card_w, card_h) = size;
    let selecting = s.lib.selecting;
    let source = card_source(s, card);
    let game = source.as_ref();
    let ready = quick_play::ready(s, game);
    let cover = library_cover(s, card, card_w.max(card_h), scale);
    let version = (
        game_visual_hash(
            game,
            active_transfer_for(s, game),
            is_queued_game(s, game),
            paused_for_game(s, game),
        ),
        (selecting, ready),
        s.game_answer(&game.id),
        s.launch_problem(&game.id, &game.store),
        s.is_confirm_armed("gp-play-offline"),
        s.answers.get_scoped("offline", &game.store),
        selected,
        image_visual_sig(cover.as_ref()),
        card_w.to_bits(),
        card_h.to_bits(),
        scale.to_bits(),
        exo_kit::text_scale().to_bits(),
    );
    rune::memo(format!("grid-tile-{}", card.id), version, || {
        let gid_press = card.id.clone();
        let ctx_id = card.id.clone();
        let ctx_key = format!("grid-tile-{}", card.id);
        // One line under the name. A game with something going on (a transfer,
        // a queued or paused download, a fix it needs, an answer) shows it as
        // the control that acts on it; every other card says how it stands.
        let status = if !selecting && grid_news(s, game) {
            grid_action(s, game)
        } else {
            let meta = if let Some(p) = active_transfer_for(s, game) {
                transfer_label(game, p)
            } else if let Some(label) = activity_label(s, game) {
                label.into()
            } else if !game.installed {
                "Not installed".into()
            } else {
                playtime_label(card.playtime_minutes, card.playtime_kind)
                    .unwrap_or_else(|| store_display_name(&game.store))
            };
            text(
                s.launch_problem(&game.id, &game.store)
                    .map_or(meta, |p| p.1.to_owned()),
            )
            .font(type_label())
            .color(fg_secondary())
            .w_full()
            .truncate()
        };
        let art = cover_card(
            cover,
            game,
            (card_w, card_h),
            RADIUS_COVER,
            format!("grid-cover-{}", card.id),
        );
        let installed = game.installed;
        let title = display_title(&game.title).into_owned();
        let card_btn = col()
            .role("button")
            .label({
                let store = store_display_name(&game.store);
                if store.is_empty() {
                    title.clone()
                } else {
                    format!("{title}, {store}")
                }
            })
            .hover_group()
            .focusable(true)
            .cursor(Cursor::Pointer)
            .w(card_w)
            .gap(SPACE_8)
            .items_start()
            .child(art_selection(
                el().size(card_w, card_h)
                    .radius(RADIUS_COVER)
                    .clip_rounded(RADIUS_COVER)
                    .grayscale(if installed { 0.0 } else { 1.0 })
                    .opacity(if installed {
                        1.0
                    } else {
                        UNINSTALLED_ART_OPACITY
                    })
                    .child(art)
                    .children(ready.then(|| play_button(card, game))),
                selected,
            ))
            .child(
                col()
                    .w_full()
                    .gap(SPACE_2)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(SPACE_8)
                            .child(
                                text(title.clone())
                                    .font(caption)
                                    .help_when_truncated(title)
                                    .color(if installed { FG } else { fg_secondary() })
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .truncate(),
                            )
                            .child(store_mark(game, &card.id)),
                    )
                    .child(row().w_full().h(CONTROL_H_COMPACT).center_y().child(status)),
            )
            .on_secondary_press(move |s: &mut AppState, p, _| {
                open_game_menu(s, &ctx_id, &ctx_key, p.x, p.y)
            })
            .on_press(move |st: &mut AppState, tx: &mut Tx| {
                st.input_mode = InputMode::Pointer;
                if st.lib.selecting {
                    st.toggle_pick_game(&gid_press, tx.mods().shift);
                } else {
                    st.select_game_in_library(&gid_press, Some(tx));
                }
            });
        let card_btn = if selecting {
            card_btn.checked(selected)
        } else {
            card_btn
        };
        focus_rings(card_btn, RADIUS_COVER)
    })
}
