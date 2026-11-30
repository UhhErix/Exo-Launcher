use crate::discord::avatar_box;
use crate::discord_chat_state::{
    ChatDrawer, InboxTab, SearchChip, SearchFilterKey, SearchSort, discord_deeplink_target,
};
use crate::discord_md;
use crate::discord_threads::{dc_drawer_transition, dc_scroll_fade, dc_window_bounds};
use crate::state::AppState;
use exo_kit::{
    BG, Btn, Chip, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn, MOTION_IN, MOTION_OUT,
    PRESS_SCALE, RADIUS_COVER, RADIUS_PILL, RADIUS_RAISED, RADIUS_SMALL, ROW_PRESS_SCALE, bad,
    chip_row, fg_secondary, focus_ring_color, good, hover_fill, icon_bookmark, icon_check,
    icon_close, icon_filter, icon_hash, icon_pin, icon_search, placeholder_fill, pressed_fill,
    type_detail, type_label, type_section,
};
use exo_rpc::{DiscordMessage, DiscordPlaceRef};
use rune::{Cursor, El, Key, ScrollSpec, col, edit_access, el, row, text, text_input};

fn tiny_btn(key: String, label: &'static str, danger: bool, icon: El) -> IconBtn {
    if danger {
        IconBtn::destructive(key, label, icon).compact()
    } else {
        IconBtn::plain(key, label, icon).compact()
    }
}

fn seg_tab(key: &str, label: &str, active: bool) -> Chip {
    Chip::new(key, label, active)
}

type RemoveAction = (&'static str, Box<dyn Fn(&mut AppState) + 'static>);

fn result_message_card(
    s: &AppState,
    m: &DiscordMessage,
    place: Option<&DiscordPlaceRef>,
    scale: f32,
    on_remove: Option<RemoveAction>,
) -> El {
    let av = m.author.avatar_url();
    let jump_gid = place
        .and_then(|p| p.guild_id.clone())
        .or_else(|| s.discord.active_guild_id.clone());
    let jump_cid = m.channel_id.clone();
    let jump_mid = m.id.clone();

    let mut head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(avatar_box(
            s,
            av.as_deref(),
            m.display_name(),
            22.0,
            11.0,
            None,
            false,
            scale,
        ))
        .child(
            text(m.display_name().to_string())
                .font(type_detail())
                .color(FG)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            text(m.time_short())
                .font(type_label())
                .color(fg_secondary()),
        )
        .child(
            Btn::quiet(format!("dc-res-jump-{}", m.id), "Jump")
                .aria_label("Jump to message")
                .compact()
                .on_press(move |s: &mut AppState| {
                    s.jump_to_discord_message(jump_gid.as_deref(), &jump_cid, &jump_mid);
                }),
        );

    if let Some((rm_label, rm_cb)) = on_remove {
        head = head.child(
            tiny_btn(
                format!("dc-res-rm-{}", m.id),
                rm_label,
                true,
                icon_close(11.0, bad()),
            )
            .on_press(move |s: &mut AppState| rm_cb(s)),
        );
    }

    let mut card = col()
        .key(format!("dc-drawer-msg-{}", m.id))
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(6.0)
        .radius(RADIUS_COVER)
        .fill(BG);

    if let Some(p) = place {
        let place_text = match p.guild.as_deref() {
            Some(g) => format!("{g} · #{}", p.name),
            None => format!("#{}", p.name),
        };
        card = card.child(text(place_text).font(type_label()).color(fg_secondary()));
    }

    let no_ch = |_: &str| None;
    let no_role = |_: &str| None;
    let sc_lookup = |name: &str| crate::discord_pickers::lookup_guild_emoji_by_name(s, name);
    let em_res = |eid: &str, animated: bool, px: f32| {
        crate::discord_pickers::emoji_inline_pixels(s, eid, animated, false, px, scale)
    };
    card = card.child(head).child(discord_md::render_markdown_full(
        &m.content,
        &m.mentions,
        &no_ch,
        &no_role,
        &sc_lookup,
        &em_res,
        &m.id,
        true,
    ));

    if !m.attachments.is_empty() {
        card = card.child(
            text(format!(
                "{} attachment{}",
                m.attachments.len(),
                if m.attachments.len() == 1 { "" } else { "s" }
            ))
            .font(type_label())
            .color(fg_secondary()),
        );
    }

    card
}

pub fn pins_drawer(s: &AppState, scale: f32) -> El {
    let mut list = col().w_full().gap(8.0).pb(76.0);
    if s.discord.chat.pins_loading {
        list = list.child(
            text("Loading pins…")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else if s.discord.chat.pins.is_empty() {
        list = list.child(
            text("No pinned messages in this channel.")
                .font(type_detail())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    } else {
        for m in &s.discord.chat.pins {
            let cid = m.channel_id.clone();
            let mid = m.id.clone();
            list = list.child(result_message_card(
                s,
                m,
                None,
                scale,
                Some((
                    "Unpin",
                    Box::new(move |s: &mut AppState| s.toggle_discord_pin(&cid, &mid, true)),
                )),
            ));
        }
    }

    let (avail_w, _) = dc_window_bounds(s);
    let drawer_w = (320.0 * scale).min(avail_w * 0.45).max(260.0);

    col()
        .key("dc-pins-drawer")
        .role("region")
        .label("Pinned messages")
        .w(drawer_w)
        .h_full()
        .px(10.0)
        .py(10.0)
        .gap(10.0)
        .radius(RADIUS_RAISED)
        .fill(BG)
        .transition(dc_drawer_transition())
        .on_visible(|_: &mut AppState, vis, tx| {
            if vis {
                tx.focus("dc-drawer-close", false);
            }
        })
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    row().gap(6.0).center_y().child(icon_pin(13.0, FG)).child(
                        text(format!("Pinned · {}", s.discord.chat.pins.len()))
                            .font(type_section())
                            .color(FG),
                    ),
                )
                .child(
                    tiny_btn(
                        "dc-drawer-close".into(),
                        "Close drawer",
                        false,
                        icon_close(13.0, fg_secondary()),
                    )
                    .on_press(|s: &mut AppState| s.discord.chat.drawer = ChatDrawer::None),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(list),
        )
}

pub fn search_drawer(s: &AppState, scale: f32) -> El {
    let mut header_bar = col().w_full().gap(8.0);
    header_bar = header_bar.child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(icon_search(13.0, FG))
                    .child(text("Search").font(type_section()).color(FG)),
            )
            .child(
                row()
                    .gap(4.0)
                    .child(
                        tiny_btn(
                            "dc-search-filter-toggle".into(),
                            "Open search filters",
                            false,
                            icon_filter(
                                13.0,
                                if s.discord.chat.search.show_filters {
                                    FG
                                } else {
                                    fg_secondary()
                                },
                            ),
                        )
                        .expanded(s.discord.chat.search.show_filters)
                        .on_press(|s: &mut AppState| {
                            s.discord.chat.search.show_filters = !s.discord.chat.search.show_filters
                        }),
                    )
                    .child(
                        tiny_btn(
                            "dc-drawer-close".into(),
                            "Close drawer",
                            false,
                            icon_close(13.0, fg_secondary()),
                        )
                        .on_press(|s: &mut AppState| s.discord.chat.drawer = ChatDrawer::None),
                    ),
            ),
    );

    header_bar = header_bar.child(
        row()
            .w_full()
            .h(exo_kit::CONTROL_H)
            .px(14.0)
            .gap(9.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(exo_kit::control_fill())
            .child(exo_kit::icon_search(16.0, exo_kit::fg_tertiary()))
            .child(
                text_input(&s.discord.chat.search_input, exo_kit::type_control())
                    .key("dc-chat-search-input")
                    .label("Search messages")
                    .grow(1.0)
                    .single_line()
                    .color(FG)
                    .placeholder(
                        "Search or use has:, pinned:, before:…",
                        exo_kit::fg_tertiary(),
                    )
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.discord.chat.search_input
                    }))
                    .on_input_key(|s: &mut AppState, ev, _| {
                        ev.key == Key::Escape && s.dismiss_discord_search_escape()
                    })
                    .on_submit(|s: &mut AppState, _| {
                        s.discord.chat.search.offset = 0;
                        s.run_discord_search();
                    }),
            ),
    );

    if !s.discord.chat.search.chips.is_empty() {
        let mut active_chips = row().w_full().gap(4.0).flex_wrap();
        for (idx, chip) in s.discord.chat.search.chips.iter().enumerate() {
            let neg = if chip.negated { "-" } else { "" };
            active_chips = active_chips.child(
                row()
                    .key(format!("dc-schip-{idx}"))
                    .h(28.0)
                    .pl(8.0)
                    .pr(2.0)
                    .gap(4.0)
                    .center_y()
                    .radius(RADIUS_PILL)
                    .fill(placeholder_fill())
                    .child(
                        text(format!("{neg}{}: {}", chip.key.as_str(), chip.label))
                            .font(type_label())
                            .color(FG),
                    )
                    .child(
                        el().key(format!("dc-schip-rm-{idx}"))
                            .role("button")
                            .label_static("Remove filter")
                            .focusable(true)
                            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                            .size(24.0, 24.0)
                            .radius(RADIUS_PILL)
                            .hover(hover_fill())
                            .press(pressed_fill())
                            .hover_motion(MOTION_IN, MOTION_OUT)
                            .motion(MOTION_OUT)
                            .center()
                            .cursor(Cursor::Pointer)
                            .hit()
                            .press_on_down()
                            .press_scale(PRESS_SCALE)
                            .on_press(move |s: &mut AppState| s.remove_search_chip(idx))
                            .child(icon_close(10.0, fg_secondary())),
                    ),
            );
        }
        header_bar = header_bar.child(active_chips);
    }

    if s.discord.chat.search.show_filters {
        let mut quick = col()
            .w_full()
            .padding(8.0)
            .gap(6.0)
            .radius(RADIUS_COVER)
            .fill(BG)
            .child(
                text("Quick filters")
                    .font(type_label())
                    .color(fg_secondary()),
            );

        let has_row = row().w_full().gap(4.0).flex_wrap().children(
            ["link", "image", "file", "video", "embed", "poll", "sticker"].map(|kind| {
                let k_s = kind.to_string();
                seg_tab(&format!("dc-sf-has-{kind}"), &format!("has:{kind}"), false)
                    .role("button")
                    .on_press(move |s: &mut AppState| {
                        s.add_search_chip(SearchChip {
                            key: SearchFilterKey::Has,
                            label: k_s.clone(),
                            value: k_s.clone(),
                            negated: false,
                            range_ms: None,
                        });
                    })
            }),
        );
        quick = quick.child(has_row).child(
            row()
                .w_full()
                .gap(4.0)
                .flex_wrap()
                .child(
                    seg_tab("dc-sf-pinned", "pinned:true", false)
                        .role("button")
                        .on_press(|s: &mut AppState| {
                            s.add_search_chip(SearchChip {
                                key: SearchFilterKey::Pinned,
                                label: "true".into(),
                                value: "true".into(),
                                negated: false,
                                range_ms: None,
                            });
                        }),
                )
                .child(
                    seg_tab("dc-sf-bot", "authorType:bot", false)
                        .role("button")
                        .on_press(|s: &mut AppState| {
                            s.add_search_chip(SearchChip {
                                key: SearchFilterKey::AuthorType,
                                label: "bot".into(),
                                value: "bot".into(),
                                negated: false,
                                range_ms: None,
                            });
                        }),
                )
                .child(
                    seg_tab("dc-sf-before", "before:today", false)
                        .role("button")
                        .on_press(|s: &mut AppState| {
                            s.discord.chat.search_input.text.push_str(" before:today");
                            s.run_discord_search();
                        }),
                )
                .child(
                    seg_tab("dc-sf-during", "during:today", false)
                        .role("button")
                        .on_press(|s: &mut AppState| {
                            s.discord.chat.search_input.text.push_str(" during:today");
                            s.run_discord_search();
                        }),
                ),
        );
        header_bar = header_bar.child(quick);
    }

    header_bar = header_bar.child(chip_row([
        seg_tab(
            "dc-ssort-new",
            "Newest",
            s.discord.chat.search.sort == SearchSort::Newest,
        )
        .on_press(|s: &mut AppState| s.set_search_sort(SearchSort::Newest)),
        seg_tab(
            "dc-ssort-old",
            "Oldest",
            s.discord.chat.search.sort == SearchSort::Oldest,
        )
        .on_press(|s: &mut AppState| s.set_search_sort(SearchSort::Oldest)),
        seg_tab(
            "dc-ssort-rel",
            "Relevant",
            s.discord.chat.search.sort == SearchSort::Relevance,
        )
        .on_press(|s: &mut AppState| s.set_search_sort(SearchSort::Relevance)),
    ]));

    let mut list = col().w_full().gap(8.0).pb(76.0);
    if let Some(ref err) = s.discord.chat.search.error {
        list = list.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }
    if s.discord.chat.search_loading {
        list = list.child(text("Searching…").font(type_detail()).color(fg_secondary()));
    } else if s.discord.chat.search_results.is_empty() {
        let msg = if s.discord.chat.search_input.text.trim().is_empty()
            && s.discord.chat.search.chips.is_empty()
        {
            "Type words or filters (has:, pinned:, authorType:, before:, during:, after:) and press Enter."
        } else {
            "No matching messages found."
        };
        list = list.child(
            text(msg)
                .font(type_detail())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    } else {
        let total = s.discord.chat.search_total;
        list = list.child(
            text(format!(
                "{total} {}",
                if total == 1 { "result" } else { "results" }
            ))
            .font(type_label())
            .color(fg_secondary()),
        );
        for m in &s.discord.chat.search_results {
            let place = s
                .discord
                .chat
                .search
                .places
                .get(&m.channel_id)
                .and_then(|o| o.as_ref());
            list = list.child(result_message_card(s, m, place, scale, None));
        }
        let offset = s.discord.chat.search.offset;
        if offset > 0 || offset + 25 < total {
            let mut pager = row().w_full().justify_between().center_y().pt(4.0);
            if offset > 0 {
                let prev = offset.saturating_sub(25);
                pager = pager.child(
                    Btn::quiet("dc-search-prev", "Previous")
                        .compact()
                        .disabled(s.discord.chat.search_loading)
                        .on_press(move |s: &mut AppState| s.set_search_offset(prev)),
                );
            } else {
                pager = pager.child(el());
            }
            pager = pager.child(
                text(format!("Page {}", offset / 25 + 1))
                    .font(type_label())
                    .color(fg_secondary()),
            );
            if offset + 25 < total {
                let next = offset + 25;
                pager = pager.child(
                    Btn::quiet("dc-search-next", "Next")
                        .compact()
                        .disabled(s.discord.chat.search_loading)
                        .on_press(move |s: &mut AppState| s.set_search_offset(next)),
                );
            } else {
                pager = pager.child(el());
            }
            list = list.child(pager);
        }
    }

    let (avail_w, _) = dc_window_bounds(s);
    let drawer_w = (340.0 * scale).min(avail_w * 0.45).max(260.0);

    col()
        .key("dc-search-drawer")
        .role("region")
        .label("Search messages")
        .w(drawer_w)
        .h_full()
        .px(10.0)
        .py(10.0)
        .gap(10.0)
        .radius(RADIUS_RAISED)
        .fill(BG)
        .transition(dc_drawer_transition())
        .on_visible(|_: &mut AppState, vis, tx| {
            if vis {
                tx.focus("dc-chat-search-input", false);
            }
        })
        .child(header_bar)
        .child(
            col()
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(list),
        )
}

pub fn inbox_panel(s: &AppState, sc: f32, scale: f32) -> El {
    let tab = s.discord.chat.inbox.tab;
    let tabs_row = chip_row([
        seg_tab("dc-inb-fy", "For you", tab == InboxTab::ForYou)
            .on_press(|s: &mut AppState| s.select_inbox_tab(InboxTab::ForYou))
            .autofocus(),
        seg_tab("dc-inb-un", "Unreads", tab == InboxTab::Unreads)
            .on_press(|s: &mut AppState| s.select_inbox_tab(InboxTab::Unreads)),
        seg_tab("dc-inb-mn", "Mentions", tab == InboxTab::Mentions)
            .on_press(|s: &mut AppState| s.select_inbox_tab(InboxTab::Mentions)),
        seg_tab("dc-inb-bm", "Bookmarks", tab == InboxTab::Bookmarks)
            .on_press(|s: &mut AppState| s.select_inbox_tab(InboxTab::Bookmarks)),
        seg_tab("dc-inb-rm", "Reminders", tab == InboxTab::Reminders)
            .on_press(|s: &mut AppState| s.select_inbox_tab(InboxTab::Reminders)),
    ]);

    let body = match tab {
        InboxTab::ForYou => inbox_for_you_list(s, scale),
        InboxTab::Unreads => inbox_unreads_list(s, scale),
        InboxTab::Mentions => inbox_mentions_list(s, scale),
        InboxTab::Bookmarks => inbox_saved_list(s, false, scale),
        InboxTab::Reminders => inbox_saved_list(s, true, scale),
    };

    let (avail_w, _) = dc_window_bounds(s);
    let panel_w = (360.0 * sc).min(avail_w * 0.48).max(280.0);

    col()
        .key("dc-inbox-panel")
        .role("dialog")
        .label("Inbox")
        .w(panel_w)
        .h_full()
        .px(12.0)
        .py(12.0)
        .gap(10.0)
        .radius(RADIUS_RAISED)
        .fill(BG)
        .transition(dc_drawer_transition())
        .modal(true, |s: &mut AppState| s.discord.inbox_open = false)
        .modal_live(["top-bar", "dc-band-inbox"])
        .on_visible(|_: &mut AppState, vis, tx| {
            if vis {
                tx.focus("dc-inb-fy", false);
            }
        })
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Inbox").font(type_section()).color(FG))
                .child(
                    tiny_btn(
                        "dc-inbox-close".into(),
                        "Close inbox",
                        false,
                        icon_close(13.0, fg_secondary()),
                    )
                    .on_press(|s: &mut AppState| s.discord.inbox_open = false),
                ),
        )
        .child(tabs_row)
        .child(body)
}

fn inbox_for_you_list(s: &AppState, scale: f32) -> El {
    let mut list = col().w_full().gap(8.0).pb(76.0);
    if let Some(ref err) = s.discord.chat.inbox.for_you_error {
        list = list.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }
    if s.discord.chat.inbox.for_you_loading && s.discord.chat.inbox.for_you.is_empty() {
        list = list.child(
            text("Loading updates…")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else if s.discord.chat.inbox.for_you.is_empty() {
        list = list.child(
            text("No updates here. Check again later.")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else {
        for item in &s.discord.chat.inbox.for_you {
            let pic = item
                .icon_url
                .clone()
                .or_else(|| item.other_user.as_ref().and_then(|u| u.avatar_url()));
            let name = item
                .other_user
                .as_ref()
                .map(|u| u.global_name.as_deref().unwrap_or(&u.username))
                .unwrap_or("Discord");
            let deeplink = item.deeplink.clone();
            let mut card = row()
                .key(format!("dc-fy-{}", item.id))
                .w_full()
                .padding(10.0)
                .gap(10.0)
                .radius(RADIUS_COVER)
                .fill(BG)
                .child(avatar_box(
                    s,
                    pic.as_deref(),
                    name,
                    30.0,
                    15.0,
                    None,
                    false,
                    scale,
                ))
                .child(col().grow(1.0).min_w(0.0).gap(4.0).child({
                    let no_ch = |_: &str| None;
                    let no_role = |_: &str| None;
                    let sc_lookup =
                        |name: &str| crate::discord_pickers::lookup_guild_emoji_by_name(s, name);
                    let em_res = |eid: &str, animated: bool, px: f32| {
                        crate::discord_pickers::emoji_inline_pixels(
                            s, eid, animated, false, px, scale,
                        )
                    };
                    discord_md::render_markdown_full(
                        item.body.as_deref().unwrap_or("Notification"),
                        &[],
                        &no_ch,
                        &no_role,
                        &sc_lookup,
                        &em_res,
                        &item.id,
                        true,
                    )
                }));
            if item.acked == Some(false) {
                card = card.child(el().size(8.0, 8.0).radius(4.0).fill(good()));
            }
            if let Some(link) = deeplink
                && let Some((gid, cid, mid)) = discord_deeplink_target(&link)
            {
                card = card
                    .role("button")
                    .label(item.body.clone().unwrap_or_else(|| "Notification".into()))
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT)
                    .cursor(Cursor::Pointer)
                    .hit()
                    .press_on_down()
                    .press_scale(ROW_PRESS_SCALE)
                    .on_press(move |s: &mut AppState| {
                        s.discord.inbox_open = false;
                        if let Some(ref m) = mid {
                            s.jump_to_discord_message(gid.as_deref(), &cid, m);
                        } else if let Some(ref g) = gid {
                            s.open_discord_guild(g);
                            s.open_discord_channel(&cid);
                        } else {
                            s.open_discord_dm(&cid);
                        }
                    });
            }
            list = list.child(card);
        }
        if s.discord.chat.inbox.for_you_has_more
            && let Some(last_id) = s.discord.chat.inbox.for_you.last().map(|i| i.id.clone())
        {
            list = list.child(
                Btn::quiet("dc-fy-more", "Load more")
                    .compact()
                    .busy(s.discord.chat.inbox.for_you_loading)
                    .on_press(move |s: &mut AppState| s.load_discord_for_you(Some(&last_id))),
            );
        }
    }
    col()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade())
        .child(list)
}

fn inbox_unreads_list(s: &AppState, scale: f32) -> El {
    let mut list = col().w_full().gap(10.0).pb(76.0);
    if s.discord.unreads.is_empty() {
        list = list.child(
            text("All caught up.")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else {
        let mut grouped: Vec<(String, String, Vec<&exo_rpc::DiscordUnreadChannel>)> = Vec::new();
        for ch in &s.discord.unreads {
            if let Some(g) = grouped.iter_mut().find(|(gid, _, _)| gid == &ch.guild_id) {
                g.2.push(ch);
            } else {
                grouped.push((ch.guild_id.clone(), ch.guild.clone(), vec![ch]));
            }
        }
        for (gid, gname, channels) in grouped {
            let gid_read = gid.clone();
            let mut sec = col().w_full().gap(6.0).child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(text(gname).font(type_detail()).color(FG))
                    .child(
                        tiny_btn(
                            format!("dc-un-gread-{gid}"),
                            "Mark server read",
                            false,
                            icon_check(13.0, fg_secondary()),
                        )
                        .on_press(move |s: &mut AppState| s.mark_unread_server_read(&gid_read)),
                    ),
            );
            for ch in channels {
                let cid_open = ch.channel_id.clone();
                let gid_open = ch.guild_id.clone();
                let cid_read = ch.channel_id.clone();
                let mut card = col()
                    .key(format!("dc-un-ch-{}", ch.channel_id))
                    .w_full()
                    .padding(8.0)
                    .gap(6.0)
                    .radius(RADIUS_COVER)
                    .fill(BG)
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .center_y()
                            .child(
                                row()
                                    .key(format!("dc-un-chopen-{}", ch.channel_id))
                                    .role("button")
                                    .label(ch.name.clone())
                                    .focusable(true)
                                    .focus_ring(
                                        FOCUS_RING_WIDTH,
                                        FOCUS_RING_OFFSET,
                                        focus_ring_color(),
                                    )
                                    .min_h(28.0)
                                    .px(6.0)
                                    .gap(5.0)
                                    .center_y()
                                    .radius(RADIUS_SMALL)
                                    .hover(hover_fill())
                                    .press(pressed_fill())
                                    .hover_motion(MOTION_IN, MOTION_OUT)
                                    .motion(MOTION_OUT)
                                    .cursor(Cursor::Pointer)
                                    .hit()
                                    .press_on_down()
                                    .press_scale(ROW_PRESS_SCALE)
                                    .on_press(move |s: &mut AppState| {
                                        s.discord.inbox_open = false;
                                        s.open_discord_guild(&gid_open);
                                        s.open_discord_channel(&cid_open);
                                    })
                                    .child(icon_hash(13.0, fg_secondary()))
                                    .child(text(ch.name.clone()).font(type_detail()).color(FG)),
                            )
                            .child(
                                tiny_btn(
                                    format!("dc-un-cread-{}", ch.channel_id),
                                    "Mark channel read",
                                    false,
                                    icon_check(12.0, fg_secondary()),
                                )
                                .on_press(
                                    move |s: &mut AppState| s.mark_unread_channel_read(&cid_read),
                                ),
                            ),
                    );
                if let Some(msgs) = s.discord.chat.inbox.unread_previews.get(&ch.channel_id) {
                    for m in msgs {
                        let av = m.author.avatar_url();
                        let jg = ch.guild_id.clone();
                        let jc = ch.channel_id.clone();
                        let jm = m.id.clone();
                        card = card.child(
                            row()
                                .key(format!("dc-un-m-{}", m.id))
                                .role("button")
                                .label(m.display_name().to_string())
                                .focusable(true)
                                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                                .w_full()
                                .min_h(28.0)
                                .gap(6.0)
                                .center_y()
                                .px(6.0)
                                .py(4.0)
                                .radius(RADIUS_SMALL)
                                .hover(hover_fill())
                                .press(pressed_fill())
                                .hover_motion(MOTION_IN, MOTION_OUT)
                                .motion(MOTION_OUT)
                                .cursor(Cursor::Pointer)
                                .hit()
                                .press_on_down()
                                .press_scale(ROW_PRESS_SCALE)
                                .on_press(move |s: &mut AppState| {
                                    s.discord.inbox_open = false;
                                    s.jump_to_discord_message(Some(&jg), &jc, &jm);
                                })
                                .child(avatar_box(
                                    s,
                                    av.as_deref(),
                                    m.display_name(),
                                    20.0,
                                    10.0,
                                    None,
                                    false,
                                    scale,
                                ))
                                .child(
                                    text(format!(
                                        "{}: {}",
                                        m.display_name(),
                                        if m.content.is_empty() {
                                            "Attachment"
                                        } else {
                                            m.content.as_str()
                                        }
                                    ))
                                    .font(type_label())
                                    .color(fg_secondary())
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .truncate(),
                                ),
                        );
                    }
                }
                sec = sec.child(card);
            }
            list = list.child(sec);
        }
    }
    col()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade())
        .child(list)
}

fn inbox_mentions_list(s: &AppState, scale: f32) -> El {
    let mut filter_chips = Vec::new();
    if s.discord.active_guild_id.is_some() {
        filter_chips.push(
            seg_tab(
                "dc-mn-server",
                "This server",
                s.discord.chat.inbox.mentions_this_server,
            )
            .role("checkbox")
            .on_press(|s: &mut AppState| {
                s.discord.chat.inbox.mentions_this_server =
                    !s.discord.chat.inbox.mentions_this_server;
                s.load_discord_mentions(None);
            }),
        );
    }
    filter_chips.push(
        seg_tab(
            "dc-mn-ev",
            "@everyone",
            s.discord.chat.inbox.mentions_everyone,
        )
        .role("checkbox")
        .on_press(|s: &mut AppState| {
            s.discord.chat.inbox.mentions_everyone = !s.discord.chat.inbox.mentions_everyone;
            s.load_discord_mentions(None);
        }),
    );
    filter_chips.push(
        seg_tab("dc-mn-roles", "Roles", s.discord.chat.inbox.mentions_roles)
            .role("checkbox")
            .on_press(|s: &mut AppState| {
                s.discord.chat.inbox.mentions_roles = !s.discord.chat.inbox.mentions_roles;
                s.load_discord_mentions(None);
            }),
    );
    let filter_bar = row().w_full().gap(6.0).flex_wrap().children(filter_chips);

    let mut list = col().w_full().gap(8.0).pb(76.0);
    if let Some(ref err) = s.discord.chat.inbox.mentions_error {
        list = list.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }
    if s.discord.chat.inbox.mentions_loading && s.discord.chat.inbox.mentions.is_empty() {
        list = list.child(
            text("Loading mentions…")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else if s.discord.chat.inbox.mentions.is_empty() {
        list = list.child(
            text("All caught up.")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else {
        for m in &s.discord.chat.inbox.mentions {
            let place = s
                .discord
                .chat
                .inbox
                .mentions_places
                .get(&m.channel_id)
                .and_then(|o| o.as_ref());
            let mid = m.id.clone();
            list = list.child(result_message_card(
                s,
                m,
                place,
                scale,
                Some((
                    "Dismiss mention",
                    Box::new(move |s: &mut AppState| s.dismiss_discord_mention(&mid)),
                )),
            ));
        }
    }

    col()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .gap(8.0)
        .child(filter_bar)
        .child(
            col()
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(list),
        )
}

fn inbox_saved_list(s: &AppState, reminders: bool, scale: f32) -> El {
    let items = if reminders {
        &s.discord.chat.inbox.reminders
    } else {
        &s.discord.chat.inbox.bookmarks
    };
    let mut list = col().w_full().gap(8.0).pb(76.0);
    if let Some(ref err) = s.discord.chat.inbox.saved_error {
        list = list.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }
    if s.discord.chat.inbox.saved_loading && items.is_empty() {
        list = list.child(
            text(if reminders {
                "Loading reminders…"
            } else {
                "Loading bookmarks…"
            })
            .font(type_detail())
            .color(fg_secondary()),
        );
    } else if items.is_empty() {
        list = list.child(
            text(if reminders {
                "Set a reminder from a message’s menu, and it shows here."
            } else {
                "Bookmark a message from its menu to find it here."
            })
            .font(type_detail())
            .color(fg_secondary())
            .w_full()
            .wrap(),
        );
    } else {
        for item in items {
            let Some(ref m) = item.message else {
                continue;
            };
            let place = s
                .discord
                .chat
                .inbox
                .saved_places
                .get(&m.channel_id)
                .and_then(|o| o.as_ref());
            let cid = item.save_data.channel_id.clone();
            let mid = item.save_data.message_id.clone();
            let rm_label = if reminders {
                "Mark complete"
            } else {
                "Remove bookmark"
            };
            let mut block = col().w_full().gap(4.0);
            if let Some(ref due) = item.save_data.due_at {
                block = block.child(
                    row()
                        .gap(5.0)
                        .center_y()
                        .child(icon_bookmark(11.0, FG))
                        .child(
                            text(format!("Due {due}"))
                                .font(type_label())
                                .color(fg_secondary()),
                        ),
                );
            }
            block = block.child(result_message_card(
                s,
                m,
                place,
                scale,
                Some((
                    rm_label,
                    Box::new(move |s: &mut AppState| s.unsave_discord_message(&cid, &mid)),
                )),
            ));
            list = list.child(block);
        }
    }
    col()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade())
        .child(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_drawer_and_inbox_panel_mount_cleanly() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.chat.drawer = ChatDrawer::Search;
        s.discord.chat.search.show_filters = true;

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| row().w(1280.0).h(800.0).child(search_drawer(st, 1.0)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dc-search-drawer").is_some());
        assert!(rt.find("dc-chat-search-input").is_some());
        assert!(rt.find("dc-sf-during").is_some());
        assert!(rt.find("dc-sf-from").is_none());

        let mut s2 = AppState::default();
        s2.chrome.top_bar_width = 1280.0;
        s2.chrome.window_height = 800.0;
        s2.discord.inbox_open = true;
        let mut rt2 = rune::Runtime::new(
            s2,
            |st: &AppState, _cx| {
                el().w_full().h_full().child(
                    row()
                        .pin(None, Some(48.0), Some(12.0), Some(12.0))
                        .child(inbox_panel(st, 1.0, 1.0)),
                )
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt2.frame(0.0);
        rt2.settle_all();
        rt2.frame(1.0 / 60.0);
        assert!(rt2.find("dc-inbox-panel").is_some());
        rt2.pointer_down(20.0, 100.0);
        rt2.pointer_up(20.0, 100.0);
        rt2.frame(2.0 / 60.0);
        assert!(!rt2.state.discord.inbox_open);
    }

    #[test]
    fn discord_search_drawer_escape_visibly_dismisses_on_first_press() {
        let mut s = AppState::with_demo_games();
        s.room = crate::state::Room::Discord;
        s.discord.status.signed_in = true;
        s.discord.loaded = true;
        s.discord.chat.drawer = ChatDrawer::Search;
        s.discord.chat.search.show_filters = true;
        s.discord.chat.search_input.text = "hello".into();
        s.discord.chat.search_input.sync_invariants();

        let mut rt = rune::Runtime::new(
            s,
            |st, _| search_drawer(st, 1.0),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (ix, iy) = rt
            .find("dc-chat-search-input")
            .expect("dc-chat-search-input");
        rt.pointer_down(ix, iy);
        rt.pointer_up(ix, iy);
        rt.frame(2.0 / 60.0);

        rt.key(rune::KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(3.0 / 60.0);
        assert!(!rt.state.discord.chat.search.show_filters);
        assert_eq!(rt.state.discord.chat.search_input.text, "hello");
        assert_eq!(rt.state.discord.chat.drawer, ChatDrawer::Search);

        rt.key(rune::KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(4.0 / 60.0);
        assert!(rt.state.discord.chat.search_input.text.is_empty());
        assert_eq!(rt.state.discord.chat.drawer, ChatDrawer::Search);

        rt.key(rune::KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(5.0 / 60.0);
        assert_eq!(rt.state.discord.chat.drawer, ChatDrawer::None);
    }
}
