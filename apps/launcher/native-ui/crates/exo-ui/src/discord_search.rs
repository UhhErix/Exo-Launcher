use crate::discord::DcFocus;
use crate::discord::avatar_box;
use crate::discord_chat_state::{ChatDrawer, InboxTab, SearchChip, SearchFilterKey, SearchSort};
use crate::discord_md;
use crate::discord_threads::{dc_drawer_transition, dc_scroll_fade, dc_window_bounds};
use crate::state::AppState;
use exo_kit::{
    BG, Btn, Chip, FG, Ground, IconBtn, MOTION_IN, MOTION_OUT, Material, PRESS_SCALE, RADIUS_COVER,
    RADIUS_PILL, RADIUS_SMALL, ROW_PRESS_SCALE, Tabs, bad, chip_row, fg_secondary, fg_tertiary,
    good, hover_fill, icon_bell, icon_bookmark, icon_check, icon_close, icon_filter, icon_hash,
    icon_inbox, icon_link, icon_notes, icon_pin, icon_search, icon_thread, icon_user, material,
    placeholder_fill, pressed_fill, type_detail, type_label, type_section,
};
use exo_rpc::{DiscordMessage, DiscordPlaceRef};
use rune::{Align, Cursor, El, ScrollSpec, Side, col, el, row, text};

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

    let author_uid = m.author.id.clone();
    let author_name = m.display_name().to_string();
    let author_handle = m.author.username.clone();
    let author_avatar = av.clone();
    let open_author = move |s: &mut AppState| {
        crate::discord_profile::open_profile(
            s,
            &author_uid,
            &author_name,
            &author_handle,
            author_avatar.as_deref(),
        );
    };
    let mut head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            el().key(format!("dc-res-face-{}", m.id))
                .hit()
                .cursor(Cursor::Pointer)
                .on_press(open_author.clone())
                .child(avatar_box(
                    s,
                    av.as_deref(),
                    m.display_name(),
                    22.0,
                    11.0,
                    None,
                    false,
                    scale,
                )),
        )
        .child(
            el().key(format!("dc-res-name-{}", m.id))
                .grow(1.0)
                .min_w(0.0)
                .hit()
                .cursor(Cursor::Pointer)
                .on_press(open_author.clone())
                .child(
                    text(m.display_name().to_string())
                        .font(type_detail())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                ),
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

const FILTER_ROW_H: f32 = 52.0;
const THREADS_W: f32 = 600.0;
const THREADS_H: f32 = 448.0;
const INBOX_W: f32 = 560.0;

fn search_filter_row(key: &str, icon: El, title: &str, detail: &str, prefix: &'static str) -> El {
    let input_prefix = prefix.to_string();
    row()
        .key(key.to_string())
        .role("button")
        .label(format!("{title}: {detail}"))
        .focusable(true)
        .dc_focus(RADIUS_SMALL)
        .w_full()
        .min_h(FILTER_ROW_H)
        .px(10.0)
        .py(6.0)
        .gap(10.0)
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
            let edit = &mut s.discord.chat.search_input;
            if !edit.text.is_empty() && !edit.text.ends_with(' ') {
                edit.text.push(' ');
            }
            edit.text.push_str(&input_prefix);
            edit.sync_invariants();
            s.discord.chat.search.header_filters_open = false;
            s.discord.chat.drawer = ChatDrawer::Search;
        })
        .child(el().size(18.0, 18.0).center().child(icon))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(title.to_string()).font(type_label()).color(FG))
                .child(
                    text(detail.to_string())
                        .font(type_detail())
                        .color(fg_tertiary())
                        .truncate(),
                ),
        )
}

pub fn search_filters_popover(s: &AppState, _scale: f32) -> Option<El> {
    if !s.discord.chat.search.header_filters_open || s.discord.chat.drawer == ChatDrawer::Pins {
        return None;
    }
    let mut list = col().w_full().gap(2.0).child(search_filter_row(
        "dc-sf-pop-from",
        icon_user(18.0, fg_secondary()),
        "From a specific user",
        "from: user",
        "from:",
    ));
    list = list.child(search_filter_row(
        "dc-sf-pop-in",
        icon_hash(18.0, fg_secondary()),
        "Sent in a specific channel",
        "in: channel",
        "in:",
    ));
    list = list.child(search_filter_row(
        "dc-sf-pop-has",
        icon_notes(18.0, fg_secondary()),
        "Includes a specific type of data",
        "has: link, embed or file",
        "has: link",
    ));
    list = list.child(search_filter_row(
        "dc-sf-pop-mentions",
        icon_link(18.0, fg_secondary()),
        "Mentions a specific user",
        "mentions: user",
        "mentions:",
    ));
    let more = row()
        .key("dc-sf-pop-more")
        .role("button")
        .label("More filters: dates, author type, and more")
        .focusable(true)
        .dc_focus(RADIUS_SMALL)
        .w_full()
        .min_h(FILTER_ROW_H)
        .px(10.0)
        .py(6.0)
        .gap(10.0)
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
        .on_press(|s: &mut AppState| {
            s.discord.chat.search.header_filters_open = false;
            s.discord.chat.search.show_filters = true;
            s.discord.chat.drawer = ChatDrawer::Search;
        })
        .child(
            el().size(18.0, 18.0)
                .center()
                .child(icon_filter(18.0, fg_secondary())),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("More filters").font(type_label()).color(FG))
                .child(
                    text("dates, author type, and more")
                        .font(type_detail())
                        .color(fg_tertiary())
                        .truncate(),
                ),
        );
    list = list.child(more);

    Some(
        el().key("dc-search-filters-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .hit()
            .on_press(|s: &mut AppState| {
                s.discord.chat.search.header_filters_open = false;
            })
            .child(
                material(
                    col()
                        .key("dc-search-filters")
                        .role("dialog")
                        .label("Search filters")
                        .w(420.0)
                        .padding(8.0)
                        .gap(2.0)
                        .hit()
                        .cursor(Cursor::Default),
                    Material::Smoke,
                    Ground::Void,
                )
                .anchored_fit("dc-hdr-search", Side::Bottom, Align::End, 6.0)
                .raise()
                .child(list),
            ),
    )
}

impl AppState {
    pub fn open_discord_search_filters(&mut self) {
        self.discord.chat.search.header_filters_open = true;
        self.discord.chat.drawer = ChatDrawer::None;
    }

    pub fn toggle_discord_threads(&mut self, guild_id: &str) {
        if self.discord.threads_open {
            self.discord.threads_open = false;
            return;
        }
        self.discord.threads_open = true;
        if self.discord.active_guild_id.as_deref() != Some(guild_id) {
            self.open_discord_guild(guild_id);
        }
        self.load_discord_threads();
    }

    pub fn load_discord_threads(&mut self) {
        if self.status != crate::state::HostStatus::Connected || self.discord.threads_loading {
            return;
        }
        let Some(cid) = self.active_chat_channel_id() else {
            return;
        };
        self.discord.threads_loading = true;
        #[cfg(windows)]
        self.call_host_async(
            exo_rpc::METHOD_DISCORD_THREADS,
            serde_json::json!({ "channelId": cid }),
            |s, res: Result<exo_rpc::DiscordThreadsReply, String>| {
                s.discord.threads_loading = false;
                if let Ok(rep) = res
                    && rep.ok
                {
                    s.discord.threads = rep.threads;
                }
            },
        );
    }
}

pub fn inbox_panel(s: &AppState, sc: f32, scale: f32) -> El {
    let tab = match s.discord.chat.inbox.tab {
        InboxTab::ForYou => InboxTab::Unreads,
        other => other,
    };
    let tab_label = match tab {
        InboxTab::Unreads => "unreads",
        InboxTab::Mentions => "mentions",
        InboxTab::Bookmarks => "bookmarks",
        InboxTab::Reminders => "reminders",
        InboxTab::ForYou => "unreads",
    };
    let tabs = Tabs::new(
        "dc-inb",
        "Inbox sections",
        tab_label,
        |s: &mut AppState, value: &str, _| {
            s.select_inbox_tab(match value {
                "mentions" => InboxTab::Mentions,
                "bookmarks" => InboxTab::Bookmarks,
                "reminders" => InboxTab::Reminders,
                _ => InboxTab::Unreads,
            })
        },
    )
    .height(34.0)
    .tab("unreads", "Unreads")
    .tab("mentions", "Mentions")
    .tab("bookmarks", "Bookmarks")
    .tab("reminders", "Reminders")
    .build();

    let body = match tab {
        InboxTab::ForYou | InboxTab::Unreads => inbox_unreads_list(s, scale),
        InboxTab::Mentions => inbox_mentions_list(s, scale),
        InboxTab::Bookmarks => inbox_saved_list(s, false, scale),
        InboxTab::Reminders => inbox_saved_list(s, true, scale),
    };

    let (avail_w, avail_h) = dc_window_bounds(s);
    let panel_w = (INBOX_W * sc).min((avail_w - 2.0 * 24.0).max(320.0));
    let panel_h = (avail_h - 2.0 * 24.0).clamp(180.0, 1008.0);

    material(
        col()
            .key("dc-inbox-panel")
            .role("dialog")
            .label("Inbox")
            .w(panel_w)
            .h(panel_h)
            .fill(crate::discord_look::popout())
            .px(14.0)
            .py(12.0)
            .gap(8.0)
            .transition(dc_drawer_transition())
            .modal(true, |s: &mut AppState| s.discord.inbox_open = false)
            .modal_live(["top-bar", "dc-hdr-inbox"])
            .anchored_fit("dc-hdr-inbox", Side::Bottom, Align::End, 6.0)
            .on_visible(|_: &mut AppState, vis, tx| {
                if vis {
                    tx.focus("dc-inb-unreads", false);
                }
            })
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(icon_inbox(18.0, FG))
                            .child(text("Inbox").font(type_section()).color(FG)),
                    )
                    .child(
                        row()
                            .gap(4.0)
                            .child(
                                tiny_btn(
                                    "dc-inb-markall".into(),
                                    "Mark all read",
                                    false,
                                    icon_check(16.0, fg_secondary()),
                                )
                                .on_press(|s: &mut AppState| s.mark_all_discord_unreads_read()),
                            )
                            .child(
                                tiny_btn(
                                    "dc-inb-close".into(),
                                    "Close inbox",
                                    false,
                                    icon_close(16.0, fg_secondary()),
                                )
                                .on_press(|s: &mut AppState| s.discord.inbox_open = false),
                            ),
                    ),
            )
            .child(tabs)
            .child(
                col()
                    .key("dc-inb-body")
                    .grow(1.0)
                    .w_full()
                    .min_h(0.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .scroll_fade(dc_scroll_fade())
                    .child(body),
            ),
        Material::Dialog,
        Ground::Void,
    )
    .raise()
}

fn unread_category_name(s: &AppState, ch: &exo_rpc::DiscordUnreadChannel) -> Option<String> {
    let parent = ch.parent_id.as_deref()?;
    s.discord
        .channels_by_guild
        .get(&ch.guild_id)?
        .channels
        .iter()
        .find(|c| c.id == parent)
        .map(|c| c.name.clone())
}

fn inbox_unreads_list(s: &AppState, scale: f32) -> El {
    let mut list = col().w_full().gap(8.0).pb(24.0);
    if s.discord.unreads.is_empty() {
        list = list.child(
            text("Nothing unread. Channels that have messages you have not read show up here.")
                .font(type_detail())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    } else {
        for ch in &s.discord.unreads {
            let cid_open = ch.channel_id.clone();
            let gid_open = ch.guild_id.clone();
            let cid_read = ch.channel_id.clone();
            let gid_read = ch.guild_id.clone();
            let notify_key = format!("dc-un-notify-{}", ch.channel_id);
            let notify_key_hit = notify_key.clone();
            let notify_cid = ch.channel_id.clone();
            let notify_gid = ch.guild_id.clone();
            let notify_name = ch.name.clone();
            let notify_unread = ch.mentions > 0;
            let category = unread_category_name(s, ch);
            let place_line = match category {
                Some(ref cat) => format!("{} > {}", ch.guild, cat),
                None => ch.guild.clone(),
            };
            let mut head = row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    row()
                        .key(format!("dc-un-chopen-{}", ch.channel_id))
                        .role("button")
                        .label(format!("#{} in {}", ch.name, place_line))
                        .focusable(true)
                        .dc_focus(RADIUS_SMALL)
                        .min_h(34.0)
                        .px(6.0)
                        .gap(8.0)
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
                        .child(avatar_box(
                            s,
                            ch.icon.as_deref(),
                            &ch.guild,
                            22.0,
                            11.0,
                            None,
                            false,
                            scale,
                        ))
                        .child(
                            col()
                                .min_w(0.0)
                                .gap(0.0)
                                .child(
                                    row()
                                        .gap(4.0)
                                        .center_y()
                                        .child(icon_hash(14.0, fg_secondary()))
                                        .child(
                                            text(ch.name.clone())
                                                .font(type_label())
                                                .color(FG)
                                                .truncate(),
                                        )
                                        .child(if ch.mentions > 0 {
                                            text(format!("{} new", ch.mentions))
                                                .font(type_detail())
                                                .color(good())
                                        } else {
                                            text("")
                                        }),
                                )
                                .child(
                                    text(place_line.clone())
                                        .font(type_detail())
                                        .color(fg_tertiary())
                                        .truncate(),
                                ),
                        ),
                )
                .child(
                    row()
                        .gap(2.0)
                        .child(
                            tiny_btn(
                                notify_key,
                                "Notification settings",
                                false,
                                icon_bell(16.0, fg_secondary()),
                            )
                            .on_press(move |s: &mut AppState| {
                                s.open_context_menu_at_element(
                                    crate::state::ContextMenuTarget::DiscordChannel {
                                        guild_id: notify_gid.clone(),
                                        channel_id: notify_cid.clone(),
                                        name: notify_name.clone(),
                                        kind: "text".into(),
                                        unread: notify_unread,
                                        muted: false,
                                        can_edit: false,
                                        can_manage: false,
                                    },
                                    &notify_key_hit,
                                );
                            }),
                        )
                        .child(
                            tiny_btn(
                                format!("dc-un-gread-{gid_read}-{}", ch.channel_id),
                                "Mark server read",
                                false,
                                icon_check(16.0, fg_secondary()),
                            )
                            .on_press(move |s: &mut AppState| s.mark_unread_server_read(&gid_read)),
                        )
                        .child(
                            tiny_btn(
                                format!("dc-un-cread-{}", ch.channel_id),
                                "Mark channel read",
                                false,
                                icon_bookmark(16.0, fg_secondary()),
                            )
                            .on_press(move |s: &mut AppState| {
                                s.mark_unread_channel_read(&cid_read)
                            }),
                        ),
                );
            let _ = &mut head;
            let mut card = col()
                .key(format!("dc-un-ch-{}", ch.channel_id))
                .w_full()
                .padding(8.0)
                .gap(4.0)
                .radius(RADIUS_COVER)
                .fill(BG)
                .child(head);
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
                                        "Attachment".to_string()
                                    } else {
                                        crate::discord_chat::reply_preview_line(&m.content)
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
            list = list.child(card);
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

impl AppState {
    pub fn mark_all_discord_unreads_read(&mut self) {
        let ids: Vec<String> = self
            .discord
            .unreads
            .iter()
            .map(|c| c.channel_id.clone())
            .collect();
        for cid in ids {
            self.mark_unread_channel_read(&cid);
        }
    }

    pub fn start_thread_from_channel(&mut self) {
        let Some(cid) = self.active_chat_channel_id() else {
            return;
        };
        let mid = self
            .discord
            .chat
            .messages_by_channel
            .get(&cid)
            .and_then(|list| list.last())
            .map(|m| m.id.clone())
            .unwrap_or_default();
        self.discord.threads_open = false;
        self.open_new_thread_dialog(&cid, &mid, "");
    }

    pub fn close_discord_threads(&mut self) {
        self.discord.threads_open = false;
        self.discord.threads_query.text.clear();
        self.discord.threads_query.sync_invariants();
    }
}

pub fn threads_popover(s: &AppState, _scale: f32) -> Option<El> {
    if !s.discord.threads_open {
        return None;
    }
    let query = s.discord.threads_query.text.trim().to_lowercase();
    let mut body = col().w_full().gap(2.0);
    let rows: Vec<&exo_rpc::DiscordThread> = s
        .discord
        .threads
        .iter()
        .filter(|t| query.is_empty() || t.name.to_lowercase().contains(&query))
        .collect();
    if s.discord.threads_loading && rows.is_empty() {
        body = body.child(
            text("Loading threads…")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else if rows.is_empty() {
        let searching = !query.is_empty();
        body = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(10.0)
            .items_center()
            .justify_center()
            .child(
                text(if searching {
                    "No thread matches that name."
                } else {
                    "There are no threads."
                })
                .font(type_label())
                .color(FG),
            )
            .child(
                text(if searching {
                    "Try another name, or create a thread from this channel."
                } else {
                    "Threads started from a message in this channel show up here."
                })
                .font(type_detail())
                .color(fg_secondary())
                .max_w(440.0)
                .wrap(),
            )
            .child(
                Btn::primary("dc-thr-empty-create", "Create thread")
                    .on_press(|s: &mut AppState| s.start_thread_from_channel()),
            );
    } else {
        for th in rows {
            let tid = th.id.clone();
            let tname = th.name.clone();
            let count = th.message_count.unwrap_or(0);
            let archived = th.thread_metadata.as_ref().is_some_and(|m| m.archived);
            body = body.child(
                row()
                    .key(format!("dc-thr-{}", th.id))
                    .role("button")
                    .label(format!("Open thread {}", th.name))
                    .focusable(true)
                    .dc_focus(RADIUS_SMALL)
                    .w_full()
                    .min_h(40.0)
                    .px(8.0)
                    .gap(8.0)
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
                        s.discord.threads_open = false;
                        s.open_discord_channel(&tid);
                    })
                    .child(icon_thread(16.0, fg_secondary()))
                    .child(
                        text(tname)
                            .font(type_label())
                            .color(FG)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(if archived {
                        text("Archived".to_string())
                            .font(type_detail())
                            .color(fg_tertiary())
                    } else {
                        text(format!("{count}"))
                            .font(type_detail())
                            .color(fg_tertiary())
                    }),
            );
        }
    }

    let create = |s: &mut AppState| s.start_thread_from_channel();
    let (_, avail_h) = dc_window_bounds(s);
    let threads_h = (avail_h - 60.0).clamp(160.0, THREADS_H);

    Some(
        material(
            col()
                .key("dc-threads-popover")
                .role("dialog")
                .label("Threads")
                .w(THREADS_W)
                .h(threads_h)
                .padding(6.0)
                .gap(10.0)
                .transition(dc_drawer_transition())
                .fill(crate::discord_look::popout())
                .hit()
                .cursor(Cursor::Default)
                .modal(true, |s: &mut AppState| {
                    s.discord.threads_open = false;
                })
                .modal_live(["top-bar", "dc-hdr-threads"])
                .anchored_fit("dc-hdr-threads", Side::Bottom, Align::End, 9.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .gap(8.0)
                        .center_y()
                        .child(
                            row()
                                .gap(8.0)
                                .center_y()
                                .child(icon_thread(16.0, FG))
                                .child(text("Threads").font(type_section()).color(FG)),
                        )
                        .child(
                            row()
                                .gap(8.0)
                                .center_y()
                                .child(
                                    el().key("dc-threads-field").w(254.0).h(30.0).child(
                                        exo_kit::search_field(
                                            "dc-threads-search",
                                            &s.discord.threads_query,
                                            "Search for thread name",
                                        )
                                        .placeholder("Search for thread name")
                                        .width(254.0)
                                        .height(30.0)
                                        .on_edit(|s: &mut AppState| &mut s.discord.threads_query),
                                    ),
                                )
                                .child(
                                    Btn::primary("dc-threads-create", "Create").on_press(create),
                                ),
                        ),
                )
                .child(
                    col()
                        .key("dc-threads-list")
                        .grow(1.0)
                        .w_full()
                        .min_h(0.0)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .scroll_fade(dc_scroll_fade())
                        .child(body),
                ),
            Material::Smoke,
            Ground::Void,
        )
        .raise(),
    )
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
        assert!(
            rt.find("dc-chat-search-input").is_none(),
            "the drawer no longer duplicates the header search field"
        );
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
        rt.on_key = Some(crate::on_key);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        rt.frame(2.0 / 60.0);

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(3.0 / 60.0);
        assert!(!rt.state.discord.chat.search.show_filters);
        assert_eq!(rt.state.discord.chat.search_input.text, "hello");
        assert_eq!(rt.state.discord.chat.drawer, ChatDrawer::Search);

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(4.0 / 60.0);
        assert!(rt.state.discord.chat.search_input.text.is_empty());
        assert_eq!(rt.state.discord.chat.drawer, ChatDrawer::Search);

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(5.0 / 60.0);
        assert_eq!(rt.state.discord.chat.drawer, ChatDrawer::None);
    }

    fn discord_scene(w: f32, h: f32) -> AppState {
        let mut s = AppState::with_demo_games();
        s.discord = crate::discord_state::DiscordState::demo();
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        s.settings.reduce_motion = true;
        s.chrome.top_bar_width = w;
        s.chrome.window_height = h;
        s
    }

    fn scene_rt(s: AppState, w: f32, h: f32) -> rune::Runtime<AppState> {
        let mut rt = rune::Runtime::new(s, crate::shell::view, (w, h), rune::Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        for step in 0..4 {
            rt.frame(f64::from(step) / 60.0);
            rt.settle_all();
        }
        rt
    }

    fn seed_unread(s: &mut AppState) -> String {
        let preview = s
            .discord
            .chat
            .messages_by_channel
            .get("ch-general")
            .and_then(|l| l.first())
            .cloned()
            .expect("a demo message");
        let id = preview.id.clone();
        s.discord.unreads = vec![exo_rpc::DiscordUnreadChannel {
            channel_id: "ch-general".into(),
            name: "general".into(),
            guild_id: "g-exo".into(),
            guild: "Exo HQ".into(),
            mentions: 2,
            ..Default::default()
        }];
        s.discord
            .chat
            .inbox
            .unread_previews
            .insert("ch-general".into(), vec![preview]);
        id
    }

    #[test]
    fn the_inbox_is_phoenix_s_560_panel_with_its_four_tabs_and_channel_cards() {
        for (w, h) in [(1920.0f32, 1080.0f32), (2560.0, 1440.0)] {
            let tag = format!("{w}x{h}");
            let mut s = discord_scene(w, h);
            let msg_id = seed_unread(&mut s);
            s.discord.inbox_open = true;
            let rt = scene_rt(s, w, h);

            let (panel, _) = rt
                .presented("dc-inbox-panel")
                .unwrap_or_else(|| panic!("{tag}: the inbox panel is missing"));
            assert!(
                (panel[2] - 560.0).abs() <= 1.0,
                "{tag}: the inbox is {} wide, not Phoenix's 560 px window",
                panel[2]
            );
            assert!(
                panel[0] + panel[2] <= w + 0.5 && panel[0] > w * 0.5,
                "{tag}: the inbox does not hang off the header's right edge: {panel:?}"
            );

            for key in [
                "dc-inb-unreads",
                "dc-inb-mentions",
                "dc-inb-bookmarks",
                "dc-inb-reminders",
            ] {
                assert!(
                    rt.presented(key).is_some(),
                    "{tag}: the inbox is missing its {key} tab"
                );
            }
            for key in ["dc-inb-scheduled", "dc-inb-for-you"] {
                assert!(
                    rt.presented(key).is_none(),
                    "{tag}: Exo has no scheduled messages, so {key} must not be drawn"
                );
            }

            let (card, _) = rt
                .presented("dc-un-ch-ch-general")
                .unwrap_or_else(|| panic!("{tag}: a channel card is missing"));
            assert!(
                card[2] >= 500.0,
                "{tag}: the channel card is {} wide in a {} panel",
                card[2],
                panel[2]
            );
            assert!(
                rt.presented("dc-un-chopen-ch-general").is_some(),
                "{tag}: the channel title is not pressable"
            );
            let (preview, _) = rt
                .presented(&format!("dc-un-m-{msg_id}"))
                .unwrap_or_else(|| panic!("{tag}: the unread preview row is missing"));
            assert!(
                preview[1] >= card[1] && preview[1] + preview[3] <= card[1] + card[3] + 0.5,
                "{tag}: the preview sits outside its card: {preview:?} card {card:?}"
            );
            assert!(
                rt.presented("dc-inb-markall").is_some(),
                "{tag}: Mark all read is missing"
            );
        }
    }

    #[test]
    fn the_inbox_threads_button_and_its_popover_match_phoenix_s_window() {
        for (w, h) in [(1920.0f32, 1080.0f32), (2560.0, 1440.0)] {
            let tag = format!("{w}x{h}");
            let mut s = discord_scene(w, h);
            s.discord.threads_open = true;
            let rt = scene_rt(s, w, h);

            let (button, _) = rt
                .presented("dc-hdr-threads")
                .unwrap_or_else(|| panic!("{tag}: the header has no Threads button"));
            let (search, _) = rt
                .presented("dc-hdr-search")
                .unwrap_or_else(|| panic!("{tag}: the header has no search field"));
            assert!(
                button[0] < search[0],
                "{tag}: Threads ({}) must sit left of search ({})",
                button[0],
                search[0]
            );

            let (popover, _) = rt
                .presented("dc-threads-popover")
                .unwrap_or_else(|| panic!("{tag}: the threads popover is missing"));
            assert!(
                (popover[2] - 600.0).abs() <= 1.0,
                "{tag}: the threads popover is {} wide, not Phoenix's 600",
                popover[2]
            );
            assert!(
                popover[1] >= button[1] + button[3] - 1.0,
                "{tag}: the popover does not hang under its button: {popover:?} button {button:?}"
            );
            assert!(
                rt.presented("dc-threads-search").is_some(),
                "{tag}: the thread search field is missing"
            );
            assert!(
                rt.presented("dc-threads-create").is_some(),
                "{tag}: the Create button is missing"
            );
            let words = text_of(&rt);
            assert!(
                words.contains("There are no threads."),
                "{tag}: the empty state is missing: {words}"
            );
            assert!(
                rt.presented("dc-thr-empty-create").is_some(),
                "{tag}: the empty state offers no Create thread button"
            );
        }
    }

    #[test]
    fn search_filters_land_in_the_header_field_and_open_the_drawer() {
        let mut s = discord_scene(2560.0, 1440.0);
        s.discord.chat.search.header_filters_open = true;
        s.discord.chat.drawer = ChatDrawer::None;
        let mut rt = scene_rt(s, 2560.0, 1440.0);

        let (popover, _) = rt
            .presented("dc-search-filters")
            .expect("the header search filter menu");
        assert!(
            (popover[2] - 420.0).abs() <= 1.0,
            "the filter menu is {} wide",
            popover[2]
        );
        for key in [
            "dc-sf-pop-from",
            "dc-sf-pop-in",
            "dc-sf-pop-has",
            "dc-sf-pop-mentions",
            "dc-sf-pop-more",
        ] {
            let (row_rect, _) = rt
                .presented(key)
                .unwrap_or_else(|| panic!("{key} is missing"));
            assert!(
                row_rect[2] >= 380.0,
                "{key} is {} wide inside a {} menu",
                row_rect[2],
                popover[2]
            );
        }

        let (from, _) = rt.presented("dc-sf-pop-from").expect("the from row");
        let point = (from[0] + 40.0, from[1] + from[3] * 0.5);
        rt.pointer_move(point.0, point.1);
        rt.pointer_down(point.0, point.1);
        rt.pointer_up(point.0, point.1);
        for step in 0..3 {
            rt.frame(f64::from(step) / 60.0);
            rt.settle_all();
        }
        assert_eq!(
            rt.state.discord.chat.search_input.text, "from:",
            "the from row must type its filter prefix into the header search"
        );
        assert_eq!(rt.state.discord.chat.drawer, ChatDrawer::Search);
        assert!(!rt.state.discord.chat.search.header_filters_open);
    }

    #[test]
    fn the_search_filters_inbox_and_threads_surfaces_clamp_inside_every_window_and_scale() {
        use crate::menus::fit::{CASES, assert_fits, frame};
        for &(w, h, scale) in CASES {
            let mut s = discord_scene(w as f32 / scale, h as f32 / scale);
            s.open_discord_search_filters();
            let rt = frame(s, w, h, scale);
            assert_fits(&rt, "dc-search-filters", w, h, scale);

            let mut s = discord_scene(w as f32 / scale, h as f32 / scale);
            s.open_discord_inbox(crate::discord_chat_state::InboxTab::Unreads);
            let rt = frame(s, w, h, scale);
            assert_fits(&rt, "dc-inbox-panel", w, h, scale);
            assert!(
                rt.presented("dc-inb-body").is_some(),
                "{w}x{h} @{scale}: the inbox scrolls its card list"
            );

            let mut s = discord_scene(w as f32 / scale, h as f32 / scale);
            s.toggle_discord_threads("g-exo");
            let rt = frame(s, w, h, scale);
            assert_fits(&rt, "dc-threads-popover", w, h, scale);
            assert!(
                rt.presented("dc-threads-list").is_some(),
                "{w}x{h} @{scale}: the threads popover scrolls its list"
            );
        }
    }

    #[test]
    #[ignore = "writes GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_discord_surfaces_proof() {
        std::thread::Builder::new()
            .name("discord-surfaces-proof".into())
            .stack_size(256 * 1024 * 1024)
            .spawn(render_discord_surfaces_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_discord_surfaces_proof_inner() {
        let Ok(out_dir) = std::env::var("EXO_PROOF_DIR") else {
            return;
        };
        let out_dir = std::path::PathBuf::from(out_dir);
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let mut proof = exo_kit::proof::Proof::new();
        for (w, h, tag) in [
            (1920u32, 1080u32, "1920x1080"),
            (2560u32, 1440u32, "2560x1440"),
        ] {
            let mut s = discord_scene(w as f32, h as f32);
            seed_unread(&mut s);
            s.discord.inbox_open = true;
            let mut rt =
                exo_kit::proof::Proof::runtime(s, crate::shell::view, (w as f32, h as f32), 1.0);
            rt.set_system_reduced_motion(true);
            for step in 0..4 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            proof.save(
                &mut rt,
                (w, h),
                &out_dir.join(format!("discord-inbox-{tag}.png")),
            );

            let mut s = discord_scene(w as f32, h as f32);
            s.discord.threads_open = true;
            let mut rt =
                exo_kit::proof::Proof::runtime(s, crate::shell::view, (w as f32, h as f32), 1.0);
            rt.set_system_reduced_motion(true);
            for step in 0..4 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            proof.save(
                &mut rt,
                (w, h),
                &out_dir.join(format!("discord-threads-{tag}.png")),
            );

            let mut s = discord_scene(w as f32, h as f32);
            s.discord.chat.search.header_filters_open = true;
            let mut rt =
                exo_kit::proof::Proof::runtime(s, crate::shell::view, (w as f32, h as f32), 1.0);
            rt.set_system_reduced_motion(true);
            for step in 0..4 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            proof.save(
                &mut rt,
                (w, h),
                &out_dir.join(format!("discord-search-filters-{tag}.png")),
            );
        }
    }
}
