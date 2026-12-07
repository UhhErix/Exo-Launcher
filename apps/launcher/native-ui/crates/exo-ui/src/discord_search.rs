use crate::discord::DcFocus;
use crate::discord::avatar_box;
use crate::discord_chat_state::{
    ChatDrawer, InboxTab, SearchChip, SearchFilterKey, SearchSort, discord_deeplink_target,
};
use crate::discord_md;
use crate::discord_threads::{dc_drawer_transition, dc_scroll_fade, dc_window_bounds};
use crate::state::AppState;
use exo_kit::{
    BG, Btn, Chip, FG, Ground, IconBtn, MOTION_IN, MOTION_OUT, Material, PRESS_SCALE, RADIUS_COVER,
    RADIUS_PILL, RADIUS_RAISED, RADIUS_SMALL, ROW_PRESS_SCALE, bad, chip_row, fg_secondary, good,
    hover_fill, icon_bookmark, icon_check, icon_close, icon_filter, icon_hash, icon_pin,
    icon_search, material, placeholder_fill, pressed_fill, type_detail, type_label, type_section,
};
use exo_rpc::{DiscordMessage, DiscordPlaceRef};
use rune::{Cursor, El, Key, ScrollSpec, col, el, row, text};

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

const DRAWER_MIN_W: f32 = 260.0;
const DRAWER_MAX_W: f32 = 340.0;
const DRAWER_CHAT_SHARE: f32 = 0.4;
const DRAWER_EDGE: f32 = 12.0;
const DRAWER_PAD: f32 = 12.0;

fn drawer_width(s: &AppState, scale: f32) -> f32 {
    let win_w = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let chat_w =
        (win_w - crate::discord::RAIL_W - crate::discord::LIST_W - crate::discord::MEMBERS_W)
            .max(1.0);
    (chat_w * DRAWER_CHAT_SHARE * scale).clamp(DRAWER_MIN_W, DRAWER_MAX_W)
}

fn drawer_card(key: &'static str, label: &'static str, width: f32) -> El {
    material(
        col()
            .key(key)
            .role("region")
            .label(label)
            .w(width)
            .grow(1.0)
            .min_h(0.0)
            .gap(10.0)
            .padding(DRAWER_PAD),
        Material::Smoke,
        Ground::Void,
    )
}

fn drawer_edge(card: El, width: f32) -> El {
    col()
        .w(width + 2.0 * DRAWER_EDGE)
        .h_full()
        .pt(DRAWER_EDGE)
        .pl(DRAWER_EDGE)
        .pr(DRAWER_EDGE)
        .pb(DRAWER_EDGE)
        .child(card)
}

fn search_chip_words(chip: &SearchChip) -> String {
    let words = match chip.key {
        SearchFilterKey::Pinned if chip.value != "true" => "Unpinned".to_string(),
        SearchFilterKey::Pinned => "Pinned".to_string(),
        SearchFilterKey::Before => format!("Before {}", chip.label),
        SearchFilterKey::During if chip.label == "today" => "Today".to_string(),
        SearchFilterKey::During => format!("On {}", chip.label),
        SearchFilterKey::After => format!("After {}", chip.label),
        SearchFilterKey::From => format!("From {}", chip.label),
        SearchFilterKey::In => format!("In {}", chip.label),
        SearchFilterKey::Mentions => format!("Mentions {}", chip.label),
        SearchFilterKey::Has | SearchFilterKey::AuthorType => chip.label.clone(),
    };
    if chip.negated {
        format!("Not {words}")
    } else {
        words
    }
}

fn add_plain_chip(s: &mut AppState, chip: SearchChip) {
    s.add_search_chip(chip);
    s.discord.chat.search.show_filters = true;
}

fn today_chip(s: &mut AppState, key: SearchFilterKey) {
    let now = crate::state::now_unix_ms();
    let Some(range) = crate::discord_chat_state::parse_date_range_ms("today", now) else {
        return;
    };
    add_plain_chip(
        s,
        SearchChip {
            key,
            label: "today".into(),
            value: "today".into(),
            negated: false,
            range_ms: Some(range),
        },
    );
}

fn drawer_list(list: El) -> El {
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
                icon_close(12.0, bad()),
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

    let drawer_w = drawer_width(s, scale);

    let card = drawer_card("dc-pins-drawer", "Pinned messages", drawer_w)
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
                    row().gap(6.0).center_y().child(icon_pin(16.0, FG)).child(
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
                        icon_close(16.0, fg_secondary()),
                    )
                    .on_press(|s: &mut AppState| s.discord.chat.drawer = ChatDrawer::None),
                ),
        )
        .child(drawer_list(list));
    drawer_edge(card, drawer_w)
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
                    .child(icon_search(16.0, FG))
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
                            icon_close(16.0, fg_secondary()),
                        )
                        .on_press(|s: &mut AppState| s.discord.chat.drawer = ChatDrawer::None),
                    ),
            ),
    );

    header_bar = header_bar.child(
        exo_kit::search_field(
            "dc-chat-search-input",
            &s.discord.chat.search_input,
            "Search messages",
        )
        .placeholder("Search messages")
        .on_edit_with_key(
            |s: &mut AppState| &mut s.discord.chat.search_input,
            |s: &mut AppState, ev, _| match ev.key {
                Key::Escape => s.dismiss_discord_search_escape(),
                Key::Enter => {
                    s.discord.chat.search.offset = 0;
                    s.run_discord_search();
                    true
                }
                _ => false,
            },
        ),
    );

    if !s.discord.chat.search.chips.is_empty() {
        let mut active_chips = row().w_full().gap(4.0).flex_wrap();
        for (idx, chip) in s.discord.chat.search.chips.iter().enumerate() {
            active_chips = active_chips.child(
                row()
                    .key(format!("dc-schip-{}-{idx}", chip.key.as_str()))
                    .h(28.0)
                    .pl(8.0)
                    .pr(2.0)
                    .gap(4.0)
                    .center_y()
                    .radius(RADIUS_PILL)
                    .fill(placeholder_fill())
                    .child(text(search_chip_words(chip)).font(type_label()).color(FG))
                    .child(
                        el().key(format!("dc-schip-rm-{}-{idx}", chip.key.as_str()))
                            .role("button")
                            .label_static("Remove filter")
                            .focusable(true)
                            .dc_focus(RADIUS_PILL)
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
                            .child(icon_close(12.0, fg_secondary())),
                    ),
            );
        }
        header_bar = header_bar.child(active_chips);
    }

    if s.discord.chat.search.show_filters {
        let mut has_chips: Vec<El> = Vec::new();
        for (kind, words) in [
            ("link", "Links"),
            ("image", "Images"),
            ("file", "Files"),
            ("video", "Videos"),
            ("embed", "Embeds"),
            ("poll", "Polls"),
            ("sticker", "Stickers"),
        ] {
            let value = kind.to_string();
            has_chips.push(
                seg_tab(&format!("dc-sf-has-{kind}"), words, false)
                    .role("button")
                    .on_press(move |s: &mut AppState| {
                        add_plain_chip(
                            s,
                            SearchChip {
                                key: SearchFilterKey::Has,
                                label: words.into(),
                                value: value.clone(),
                                negated: false,
                                range_ms: None,
                            },
                        );
                    }),
            );
        }
        header_bar = header_bar.child(chip_row(has_chips)).child(chip_row([
            seg_tab("dc-sf-pinned", "Pinned", false)
                .role("button")
                .on_press(|s: &mut AppState| {
                    add_plain_chip(
                        s,
                        SearchChip {
                            key: SearchFilterKey::Pinned,
                            label: "Pinned".into(),
                            value: "true".into(),
                            negated: false,
                            range_ms: None,
                        },
                    );
                }),
            seg_tab("dc-sf-bot", "From bots", false)
                .role("button")
                .on_press(|s: &mut AppState| {
                    add_plain_chip(
                        s,
                        SearchChip {
                            key: SearchFilterKey::AuthorType,
                            label: "From bots".into(),
                            value: "bot".into(),
                            negated: false,
                            range_ms: None,
                        },
                    );
                }),
            seg_tab("dc-sf-before", "Before today", false)
                .role("button")
                .on_press(|s: &mut AppState| {
                    today_chip(s, SearchFilterKey::Before);
                }),
            seg_tab("dc-sf-during", "Today", false)
                .role("button")
                .on_press(|s: &mut AppState| {
                    today_chip(s, SearchFilterKey::During);
                }),
        ]));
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
        let idle = s.discord.chat.search_input.text.trim().is_empty()
            && s.discord.chat.search.chips.is_empty();
        if !idle {
            list = list.child(
                text("No matching messages found.")
                    .font(type_detail())
                    .color(fg_secondary())
                    .w_full()
                    .wrap(),
            );
        }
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
                    IconBtn::quiet(
                        "dc-search-prev",
                        "Previous page",
                        exo_kit::icon_chevron_left(16.0, FG),
                    )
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
                    IconBtn::quiet(
                        "dc-search-next",
                        "Next page",
                        exo_kit::icon_chevron_right(16.0, FG),
                    )
                    .disabled(s.discord.chat.search_loading)
                    .on_press(move |s: &mut AppState| s.set_search_offset(next)),
                );
            } else {
                pager = pager.child(el());
            }
            list = list.child(pager);
        }
    }

    let drawer_w = drawer_width(s, scale);

    let card = drawer_card("dc-search-drawer", "Search messages", drawer_w)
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
        );
    drawer_edge(card, drawer_w)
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
        .modal_live(["top-bar", "dc-hdr-inbox"])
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
                        icon_close(16.0, fg_secondary()),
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
                    .dc_focus(RADIUS_COVER)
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
                            icon_check(16.0, fg_secondary()),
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
                                    .dc_focus(RADIUS_SMALL)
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
                                    .child(icon_hash(16.0, fg_secondary()))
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
                                .dc_focus(RADIUS_SMALL)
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
                        .child(icon_bookmark(12.0, FG))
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

    fn room_scene(drawer: ChatDrawer, w: f32, h: f32) -> AppState {
        let mut s = AppState::with_demo_games();
        s.discord = crate::discord_state::DiscordState::demo();
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        s.discord.chat.drawer = drawer;
        s.discord.chat.search.show_filters = true;
        s.settings.reduce_motion = true;
        s.chrome.top_bar_width = w;
        s.chrome.window_height = h;
        s
    }

    fn text_of(rt: &rune::Runtime<AppState>) -> String {
        rt.elements()
            .iter()
            .flat_map(|e| e.text.clone().into_iter().chain(e.label.clone()))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    #[ignore = "writes GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_discord_drawers_proof() {
        std::thread::Builder::new()
            .name("discord-drawers-proof".into())
            .stack_size(256 * 1024 * 1024)
            .spawn(render_discord_drawers_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_discord_drawers_proof_inner() {
        use rune::render::{Gpu, Offscreen};
        use rune::{Env, Runtime};

        let Ok(out_dir) = std::env::var("EXO_PROOF_DIR") else {
            return;
        };
        let out_dir = std::path::PathBuf::from(out_dir);
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        for (w, h, tag) in [
            (1280u32, 800u32, "1280x800"),
            (1920u32, 1080u32, "1920x1080"),
            (2560u32, 1440u32, "2560x1440"),
        ] {
            for (drawer, name) in [(ChatDrawer::Pins, "pins"), (ChatDrawer::Search, "search")] {
                let mut rt = Runtime::new(
                    room_scene(drawer, w as f32, h as f32),
                    crate::shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                );
                rt.set_system_reduced_motion(true);
                exo_kit::proof::as_window(&mut rt);
                for step in 0..4 {
                    rt.frame(step as f64 / 60.0);
                    rt.settle_all();
                }
                renderer.set_srgb_blend(rt.srgb_blend());
                renderer.set_fade_stops(rt.fade_stops());
                renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
                renderer.set_liquid_glass(rt.liquid_glass_frame());
                renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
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
                image::save_buffer(
                    out_dir.join(format!("discord-{name}-drawer-{tag}.png")),
                    &pixels,
                    w,
                    h,
                    image::ColorType::Rgba8,
                )
                .expect("save discord drawer proof png");
            }
        }
    }

    #[test]
    fn the_drawers_float_on_smoke_sized_from_the_chat_column() {
        for drawer in [ChatDrawer::Pins, ChatDrawer::Search] {
            for (w, want) in [(1280.0f32, 260.0f32), (1920.0, 340.0)] {
                let mut rt = rune::Runtime::new(
                    room_scene(drawer, w, 800.0),
                    crate::shell::view,
                    (w, 800.0),
                    rune::Env::new(true, 1.0),
                );
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                rt.frame(2.0 / 60.0);
                let key = match drawer {
                    ChatDrawer::Pins => "dc-pins-drawer",
                    _ => "dc-search-drawer",
                };
                let (rect, _) = rt.presented(key).unwrap_or_else(|| panic!("{key}"));
                assert!(
                    (rect[2] - want).abs() <= 0.5,
                    "{key} at {w} is {} wide, the chat column gives it {want}",
                    rect[2]
                );
                assert!(
                    (rect[0] + rect[2] - (w - DRAWER_EDGE)).abs() <= 0.5,
                    "{key} must float {DRAWER_EDGE} px inside the window edge, right edge {}",
                    rect[0] + rect[2]
                );
                let glass: Vec<[f32; 4]> = rt
                    .instances
                    .iter()
                    .filter(|i| i.params[1] == rune::render::KIND_LIQUID_GLASS)
                    .map(|i| i.rect)
                    .collect();
                let covers = glass.iter().any(|g| {
                    (g[0] - rect[0]).abs() <= 3.0
                        && (g[1] - rect[1]).abs() <= 3.0
                        && (g[2] - rect[2]).abs() <= 4.0
                        && (g[3] - rect[3]).abs() <= 4.0
                });
                assert!(
                    covers,
                    "{key} must be the floating Smoke surface: drawer {rect:?}, glass {glass:?}"
                );
                let (main, _) = rt.presented("dc-main").expect("the chat column");
                assert!(
                    main[2] > 400.0,
                    "{key} leaves the chat column {} wide",
                    main[2]
                );
            }
        }
    }

    #[test]
    fn the_drawer_card_keeps_four_rounded_corners_and_no_side_rule() {
        for (w, h) in [(2560.0f32, 1440.0f32), (1280.0, 800.0)] {
            for drawer in [ChatDrawer::Pins, ChatDrawer::Search] {
                let mut rt = rune::Runtime::new(
                    room_scene(drawer, w, h),
                    crate::shell::view,
                    (w, h),
                    rune::Env::new(true, 1.0),
                );
                rt.set_system_reduced_motion(true);
                exo_kit::proof::as_window(&mut rt);
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                rt.frame(2.0 / 60.0);
                rt.settle_all();
                let key = match drawer {
                    ChatDrawer::Pins => "dc-pins-drawer",
                    _ => "dc-search-drawer",
                };
                let (card, _) = rt.presented(key).unwrap_or_else(|| panic!("{key}"));
                assert!(
                    card[0] >= DRAWER_EDGE - 0.5,
                    "{key} must float {DRAWER_EDGE} px inside the window: {card:?}"
                );
                assert!(
                    card[1] >= DRAWER_EDGE - 0.5,
                    "{key} must float {DRAWER_EDGE} px below the top: {card:?}"
                );
                assert!(
                    (card[1] + card[3] - (h - DRAWER_EDGE)).abs() <= 0.5,
                    "{key} must float {DRAWER_EDGE} px above the bottom: {card:?}"
                );
                let mut proof = exo_kit::proof::Proof::new();
                let size = (w as u32, h as u32);
                let px = proof.render(&mut rt, size);
                let lum = |x: f32, y: f32| {
                    let c = exo_kit::proof::pixel(&px, size.0, x as u32, y as u32);
                    exo_kit::proof::luminance([c[0], c[1], c[2]])
                };
                let fill = lum(card[0] + card[2] * 0.5, card[1] + 4.0);
                for (label, x, y) in [
                    ("top-left", card[0] + 1.0, card[1] + 1.0),
                    ("top-right", card[0] + card[2] - 1.0, card[1] + 1.0),
                ] {
                    assert!(
                        lum(x, y) + 0.002 < fill,
                        "{key} {label} corner must be rounded: corner {} vs fill {fill}",
                        lum(x, y)
                    );
                }
                let gutter_x = card[0] - 2.0;
                for y in [card[1] + 2.0, h * 0.5, h - 4.0] {
                    let c = exo_kit::proof::pixel(&px, size.0, gutter_x as u32, y as u32);
                    assert!(
                        c[0] < 8 && c[1] < 8 && c[2] < 8,
                        "{key}: nothing may paint beside the floating card (rule or content) at {gutter_x}x{y}: {c:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_search_drawer_speaks_plain_words() {
        let mut rt = rune::Runtime::new(
            room_scene(ChatDrawer::Search, 1280.0, 800.0),
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let words = text_of(&rt);
        for jargon in [
            "has:link",
            "has:image",
            "has:file",
            "authorType",
            "before:today",
            "during:today",
            "pinned:true",
            "press Enter",
            "Search or use has:",
            "Quick filters",
        ] {
            assert!(
                !words.contains(jargon),
                "the search drawer must not show {jargon:?}: {words}"
            );
        }
        for plain in [
            "Links",
            "Images",
            "Files",
            "Videos",
            "From bots",
            "Before today",
            "Pinned",
        ] {
            assert!(
                words.contains(plain),
                "the search drawer must offer {plain:?}: {words}"
            );
        }
    }

    #[test]
    fn the_search_chips_keep_the_discord_filters_behind_plain_words() {
        let mut rt = rune::Runtime::new(
            room_scene(ChatDrawer::Search, 1280.0, 800.0),
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (x, y) = rt.find("dc-sf-has-link").expect("the Links chip");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        let chips = rt.state.discord.chat.search.chips.clone();
        let has = chips
            .iter()
            .find(|c| c.key == SearchFilterKey::Has)
            .expect("pressing Links adds the has filter");
        assert_eq!(has.value, "link");
        assert_eq!(
            format!("{}:{}", has.key.as_str(), has.value),
            "has:link",
            "the plain word still sends Discord's own filter"
        );
        assert_eq!(search_chip_words(has), "Links");
        let words = text_of(&rt);
        assert!(words.contains("Links"), "{words}");
        assert!(!words.contains("has:"), "{words}");

        let (x, y) = rt
            .find("dc-sf-during")
            .expect("the filter row stays open while filters are picked");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);

        let today = rt
            .state
            .discord
            .chat
            .search
            .chips
            .iter()
            .find(|c| c.key == SearchFilterKey::During)
            .expect("pressing Today adds the during filter");
        assert!(
            today.range_ms.is_some(),
            "the plain word still carries the day range"
        );
        assert_eq!(search_chip_words(today), "Today");
        assert!(
            rt.state.discord.chat.search_input.text.is_empty(),
            "no filter syntax is typed into the search field: {:?}",
            rt.state.discord.chat.search_input.text
        );
    }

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
