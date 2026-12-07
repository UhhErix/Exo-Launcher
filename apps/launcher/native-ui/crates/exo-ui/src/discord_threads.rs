use crate::discord::DcFocus;
use crate::discord::avatar_box;
use crate::discord_chat_state::ProfileTab;
use crate::discord_md;
use crate::discord_state::DiscordSettingsPage;
use crate::state::AppState;
use exo_kit::IdlePlaceholder;
use exo_kit::{
    BG, Btn, Chip, DISABLED_ALPHA, FG, INSET_X, INSET_Y, IconBtn, MOTION_IN, MOTION_OUT, Material,
    PAGE_SCROLL_FADE_BOTTOM, PAGE_SCROLL_FADE_TOP, PAGE_X, PRESS_SCALE, RADIUS_PILL, RADIUS_RAISED,
    RADIUS_SMALL, ROW_PRESS_SCALE, TOP_BAR_H, TRANSPARENT, bad, chip_row, divider, fg_secondary,
    good, hex, hover_fill, icon_check, icon_close, icon_external, icon_hash, icon_plus,
    icon_search, icon_trash, icon_user_plus, icon_users, modal_host, on_art_fill, placeholder_fill,
    pressed_fill, scaled, selected_fill, switch_pill, type_body, type_control, type_detail,
    type_label, type_section, type_title,
};
use exo_rpc::{DiscordMessage, DiscordPoll};
use rune::{
    Color, Cursor, El, ScrollFade, SpringPair, SurfaceFit, TextEdit, Transition, col, edit_access,
    el, row, text, text_input,
};
use std::collections::HashMap;

const POLL_DURATIONS: &[(u32, &str)] = &[
    (1, "1 hour"),
    (4, "4 hours"),
    (8, "8 hours"),
    (24, "24 hours"),
    (72, "3 days"),
    (168, "1 week"),
    (336, "2 weeks"),
];

const INVITE_EXPIRES: &[(u32, &str)] = &[
    (1800, "30 minutes"),
    (3600, "1 hour"),
    (21600, "6 hours"),
    (43200, "12 hours"),
    (86400, "1 day"),
    (604_800, "7 days"),
    (0, "Never"),
];

const INVITE_USES: &[(u32, &str)] = &[
    (0, "No limit"),
    (1, "1 use"),
    (5, "5 uses"),
    (10, "10 uses"),
    (25, "25 uses"),
    (50, "50 uses"),
    (100, "100 uses"),
];

const DC_POPOUT_W: f32 = 340.0;
const DC_POPOUT_BANNER_H: f32 = 60.0;
const DC_POPOUT_AVATAR: f32 = 80.0;
const DC_POPOUT_BTN_H: f32 = 32.0;
const DC_ROLE_CHIP_H: f32 = 24.0;
const DC_ROLE_CHIP_RADIUS: f32 = 6.0;

fn dc_role_chip_fill() -> Color {
    hex(0x232326, 1.0)
}

fn dc_popout_btn_radius() -> f32 {
    6.0
}

fn dc_accent_button(
    key: &'static str,
    label: &'static str,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .dc_focus(dc_popout_btn_radius())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .w_full()
        .h(DC_POPOUT_BTN_H)
        .center()
        .radius(dc_popout_btn_radius())
        .fill(FG)
        .hover(exo_kit::primary_hover_fill())
        .press(exo_kit::primary_press_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .on_press(on_press)
        .child(text(label).font(type_control()).color(exo_kit::PRIMARY_FG))
}

const REPORT_REASONS: &[&str] = &[
    "Spam or unwanted content",
    "Harassment or bullying",
    "Hate speech or discrimination",
    "Scam, phishing, or malware",
    "Explicit or unsafe media",
    "Impersonation or other violation",
];

pub(crate) fn dc_window_bounds(s: &AppState) -> (f32, f32) {
    let win_w = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let win_h = if s.chrome.window_height > 0.0 {
        s.chrome.window_height
    } else {
        800.0
    };
    let avail_w = (win_w - 2.0 * PAGE_X).max(320.0);
    let avail_h = (win_h - TOP_BAR_H - 2.0 * PAGE_X).max(280.0);
    (avail_w, avail_h)
}

pub(crate) fn dc_modal_size(s: &AppState, pref_w: f32, pref_h: f32) -> (f32, f32) {
    let (avail_w, avail_h) = dc_window_bounds(s);
    (scaled(pref_w).min(avail_w), scaled(pref_h).min(avail_h))
}

pub(crate) fn dc_scroll_fade() -> ScrollFade {
    ScrollFade::strength(PAGE_SCROLL_FADE_TOP)
        .with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM))
}

pub(crate) fn dc_drawer_transition() -> Transition {
    let enter = Transition::offset(20.0, 0.0).combined(Transition::opacity());
    let exit = Transition::offset(16.0, 0.0).combined(Transition::opacity());
    Transition::asymmetric(enter, exit).springs(SpringPair::new(MOTION_IN, MOTION_OUT))
}

pub(crate) fn dc_modal_header_bar(
    title: impl Into<String>,
    close_key: impl Into<String>,
    on_close: impl Fn(&mut AppState) + 'static,
) -> El {
    col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(INSET_X)
                .py(INSET_Y)
                .gap(12.0)
                .justify_between()
                .center_y()
                .child(
                    text(title.into())
                        .font(type_title())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    IconBtn::plain(close_key, "Close dialog", icon_close(16.0, fg_secondary()))
                        .compact()
                        .on_press(on_close),
                ),
        )
        .child(divider())
}

pub(crate) fn dc_finish_modal(el: El) -> El {
    el
}

pub(crate) fn dc_modal_footer_row(content: El) -> El {
    el().w_full().px(INSET_X).py(12.0).child(content)
}

pub(crate) fn dc_modal_footer(actions: impl IntoIterator<Item = El>) -> El {
    dc_modal_footer_row(
        row()
            .w_full()
            .justify_end()
            .center_y()
            .gap(8.0)
            .children(actions),
    )
}

fn choice_pill(key: String, label: &str, active: bool) -> Chip {
    Chip::new(key, label, active).role("radio")
}

pub fn create_dm_overlay(s: &AppState, scale: f32) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let dlg = s.discord.chat.create_dm.as_ref()?;
    let q = dlg.query.text.trim().to_lowercase();
    let left = 9usize.saturating_sub(dlg.picked.len());
    let friends: Vec<_> = s
        .discord
        .friends
        .iter()
        .filter(|f| f.kind == "friend")
        .filter(|f| {
            q.is_empty()
                || f.name.to_lowercase().contains(&q)
                || f.username
                    .as_deref()
                    .is_some_and(|u| u.to_lowercase().contains(&q))
        })
        .take(40)
        .collect();

    let mut list = col().w_full().gap(4.0);
    if friends.is_empty() {
        list = list.child(
            text("No matching friends.")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else {
        for f in friends {
            let picked = dlg.picked.iter().any(|id| id == &f.id);
            let disabled = !picked && left == 0;
            let fid = f.id.clone();
            let mut frow = row()
                .key(format!("dc-cdm-f-{}", f.id))
                .role("checkbox")
                .label(f.name.clone())
                .checked(picked)
                .disabled(disabled)
                .focusable(!disabled)
                .w_full()
                .min_h(38.0)
                .px(8.0)
                .py(4.0)
                .gap(10.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(if picked { selected_fill() } else { TRANSPARENT })
                .cursor(if disabled {
                    Cursor::NotAllowed
                } else {
                    Cursor::Pointer
                })
                .hit()
                .motion(MOTION_OUT);
            if disabled {
                frow = frow.opacity(DISABLED_ALPHA);
            } else {
                frow = frow
                    .press_on_down()
                    .press_scale(ROW_PRESS_SCALE)
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .dc_focus(RADIUS_SMALL)
                    .on_press(move |s: &mut AppState| s.toggle_create_dm_friend(&fid));
            }
            frow = frow
                .child(avatar_box(
                    s,
                    f.avatar.as_deref(),
                    &f.name,
                    26.0,
                    13.0,
                    Some(f.status.as_str()),
                    false,
                    scale,
                ))
                .child(
                    text(f.name.clone())
                        .font(type_detail())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                );
            if picked {
                frow = frow.child(icon_check(16.0, FG));
            }
            list = list.child(frow);
        }
    }

    let (w, max_h) = dc_modal_size(s, 420.0, 520.0);
    let header = col()
        .w_full()
        .child(
            col()
                .w_full()
                .px(INSET_X)
                .pt(INSET_Y)
                .pb(12.0)
                .gap(10.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .gap(8.0)
                        .child(
                            row()
                                .gap(8.0)
                                .center_y()
                                .grow(1.0)
                                .min_w(0.0)
                                .child(icon_users(16.0, FG))
                                .child(
                                    text("Select friends")
                                        .font(type_title())
                                        .color(FG)
                                        .truncate(),
                                ),
                        )
                        .child(
                            IconBtn::plain(
                                "dc-cdm-close",
                                "Close new conversation",
                                icon_close(16.0, fg_secondary()),
                            )
                            .compact()
                            .on_press(|s: &mut AppState| s.discord.chat.create_dm = None),
                        ),
                )
                .child(
                    text(if left == 0 {
                        "This group has a 10-member limit.".to_string()
                    } else {
                        format!(
                            "You can add {left} more friend{}.",
                            if left == 1 { "" } else { "s" }
                        )
                    })
                    .font(type_detail())
                    .color(fg_secondary()),
                )
                .child(
                    row()
                        .w_full()
                        .h(34.0)
                        .px(10.0)
                        .gap(8.0)
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .fill(on_art_fill())
                        .child(icon_search(16.0, fg_secondary()))
                        .child(
                            text_input(&dlg.query, type_detail())
                                .key("dc-cdm-find")
                                .label("Find a friend")
                                .autofocus()
                                .grow(1.0)
                                .single_line()
                                .color(FG)
                                .placeholder_when_idle(&dlg.query, "Find a friend", fg_secondary())
                                .on_edit(edit_access(|s: &mut AppState| {
                                    match s.discord.chat.create_dm.as_mut() {
                                        Some(dlg) => &mut dlg.query,
                                        None => &mut s.ui_discard_edit,
                                    }
                                })),
                        ),
                ),
        )
        .child(divider());

    if let Some(ref err) = dlg.error {
        list = list.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let btn_label = if dlg.busy {
        "Creating…"
    } else if dlg.picked.len() > 1 {
        "Create group DM"
    } else {
        "Create DM"
    };
    let footer = dc_modal_footer([
        Btn::quiet("dc-cdm-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.chat.create_dm = None),
        Btn::primary("dc-cdm-submit", btn_label)
            .busy(dlg.busy)
            .disabled(dlg.picked.is_empty())
            .on_press(|s: &mut AppState| s.submit_create_dm()),
    ]);

    Some(dc_finish_modal(
        modal_host("dc-create-dm-card", |s: &mut AppState| {
            s.discord.chat.create_dm = None
        })
        .label("Select friends")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(header)
        .body_padding(INSET_X, 12.0)
        .child(list)
        .footer(footer)
        .build(),
    ))
}

pub fn poll_creator_overlay(s: &AppState) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let pc = s.discord.chat.poll_creator.as_ref()?;
    let mut answers_col = col().w_full().gap(6.0);
    for (i, ans) in pc.answers.iter().enumerate() {
        let mut arow = row().w_full().gap(6.0).center_y().child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .h(34.0)
                .px(10.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(on_art_fill())
                .child(
                    text_input(ans, type_detail())
                        .key(format!("dc-poll-ans-{i}"))
                        .label(format!("Answer {}", i + 1))
                        .grow(1.0)
                        .single_line()
                        .color(FG)
                        .placeholder_when_idle(ans, format!("Answer {}", i + 1), fg_secondary())
                        .on_edit(edit_access(move |s: &mut AppState| {
                            match s
                                .discord
                                .chat
                                .poll_creator
                                .as_mut()
                                .and_then(|p| p.answers.get_mut(i))
                            {
                                Some(ans) => ans,
                                None => &mut s.ui_discard_edit,
                            }
                        })),
                ),
        );
        if pc.answers.len() > 2 {
            arow = arow.child(
                IconBtn::destructive(
                    format!("dc-poll-ans-rm-{i}"),
                    format!("Remove answer {}", i + 1),
                    icon_trash(16.0, bad()),
                )
                .compact()
                .on_press(move |s: &mut AppState| {
                    if let Some(ref mut p) = s.discord.chat.poll_creator
                        && p.answers.len() > 2
                        && i < p.answers.len()
                    {
                        p.answers.remove(i);
                    }
                }),
            );
        }
        answers_col = answers_col.child(arow);
    }

    if pc.answers.len() < 10 {
        answers_col = answers_col.child(
            Btn::quiet("dc-poll-add-ans", "Add another answer")
                .compact()
                .icon(icon_plus(12.0, FG))
                .on_press(|s: &mut AppState| {
                    if let Some(ref mut p) = s.discord.chat.poll_creator
                        && p.answers.len() < 10
                    {
                        p.answers.push(TextEdit::default());
                    }
                }),
        );
    }

    let dur_row = row()
        .role("radiogroup")
        .focus_group()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .children(POLL_DURATIONS.iter().map(|&(hrs, lbl)| {
            choice_pill(format!("dc-poll-dur-{hrs}"), lbl, pc.hours == hrs).on_press(
                move |s: &mut AppState| {
                    if let Some(ref mut p) = s.discord.chat.poll_creator {
                        p.hours = hrs;
                    }
                },
            )
        }));

    let (w, max_h) = dc_modal_size(s, 480.0, 620.0);
    let mut body = col()
        .w_full()
        .gap(12.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(text("Question").font(type_detail()).color(fg_secondary()))
                .child(
                    row()
                        .w_full()
                        .h(36.0)
                        .px(10.0)
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .fill(on_art_fill())
                        .child(
                            text_input(&pc.question, type_body())
                                .key("dc-poll-question")
                                .label("Question")
                                .autofocus()
                                .grow(1.0)
                                .single_line()
                                .color(FG)
                                .placeholder_when_idle(
                                    &pc.question,
                                    "Enter a question",
                                    fg_secondary(),
                                )
                                .on_edit(edit_access(|s: &mut AppState| {
                                    match s.discord.chat.poll_creator.as_mut() {
                                        Some(p) => &mut p.question,
                                        None => &mut s.ui_discard_edit,
                                    }
                                })),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(text("Answers").font(type_detail()).color(fg_secondary()))
                .child(answers_col),
        )
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(text("Duration").font(type_detail()).color(fg_secondary()))
                .child(dur_row),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Allow multiple answers").font(type_detail()).color(FG))
                .child(
                    switch_pill(
                        "dc-poll-multi",
                        "Allow multiple answers",
                        pc.allow_multiselect,
                    )
                    .on_press(|s: &mut AppState| {
                        if let Some(ref mut p) = s.discord.chat.poll_creator {
                            p.allow_multiselect = !p.allow_multiselect;
                        }
                    }),
                ),
        );

    if let Some(ref err) = pc.error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let footer = dc_modal_footer([
        Btn::quiet("dc-poll-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.chat.poll_creator = None),
        Btn::primary("dc-poll-post", if pc.busy { "Posting…" } else { "Post" })
            .busy(pc.busy)
            .on_press(|s: &mut AppState| s.submit_poll_creator()),
    ]);

    Some(dc_finish_modal(
        modal_host("dc-poll-creator-card", |s: &mut AppState| {
            s.discord.chat.poll_creator = None
        })
        .label("Create a poll")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar("Create a poll", "dc-poll-close", |s| {
            s.discord.chat.poll_creator = None
        }))
        .child(body)
        .footer(footer)
        .build(),
    ))
}

pub fn poll_card(s: &AppState, msg: &DiscordMessage, poll: &DiscordPoll, scale: f32) -> El {
    let counts: HashMap<i32, (i32, bool)> = poll
        .results
        .as_ref()
        .map(|r| {
            r.answer_counts
                .iter()
                .map(|c| (c.id, (c.count, c.me_voted)))
                .collect()
        })
        .unwrap_or_default();
    let total: i32 = counts.values().map(|(c, _)| *c).sum();
    let voted = counts.values().any(|(_, me)| *me);
    let closed = poll.results.as_ref().is_some_and(|r| r.is_finalized);
    let showing = voted || closed;
    let me_id = s.discord.home.me.as_ref().map(|m| m.id.as_str());
    let is_author = me_id == Some(msg.author.id.as_str());
    let picks = s.discord.chat.poll_picks.get(&msg.id);

    let mut card = col()
        .key(format!("dc-poll-{}", msg.id))
        .w_full()
        .max_w(480.0)
        .padding(14.0)
        .gap(10.0)
        .radius(crate::discord_look::RADIUS)
        .fill(BG)
        .child(
            text(poll.question.text.clone().unwrap_or_else(|| "Poll".into()))
                .font(type_section())
                .color(FG)
                .w_full()
                .wrap(),
        );

    if !showing && poll.allow_multiselect {
        card = card.child(
            text("Multiple answers")
                .font(type_label())
                .color(fg_secondary()),
        );
    }

    let mut answers_col = col().w_full().gap(6.0);
    for ans in &poll.answers {
        let label = ans.poll_media.text.clone().unwrap_or_default();
        let accessible_label = if !label.is_empty() {
            label.clone()
        } else if let Some(raw) = ans
            .poll_media
            .emoji
            .as_ref()
            .and_then(|e| e.name.as_deref())
        {
            crate::discord_pickers::emoji_aria_label(raw)
        } else {
            "Option".to_string()
        };
        if showing {
            let (cnt, mine) = counts.get(&ans.answer_id).copied().unwrap_or((0, false));
            let pct = if total > 0 {
                ((cnt as f32 / total as f32) * 100.0).round() as i32
            } else {
                0
            };
            let fill_col = if mine {
                exo_kit::track_fill()
            } else {
                placeholder_fill()
            };
            let mut r = row()
                .w_full()
                .h(36.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(fill_col);
            if let Some(ref em) = ans.poll_media.emoji {
                r = r.child(crate::discord_pickers::discord_emoji_el(
                    s, em, 16.0, false, scale,
                ));
            }
            if !label.is_empty() {
                r = r.child(
                    text(label.clone())
                        .font(type_detail())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                );
            } else {
                r = r.child(el().grow(1.0));
            }
            if mine {
                r = r.child(icon_check(16.0, FG));
            }
            r = r.child(
                text(format!("{cnt} · {pct}%"))
                    .font(type_label())
                    .color(fg_secondary()),
            );
            answers_col = answers_col.child(r);
        } else {
            let picked = picks.is_some_and(|p| p.contains(&ans.answer_id));
            let mid_c = msg.id.clone();
            let aid = ans.answer_id;
            let multi = poll.allow_multiselect;
            let mut btn = row()
                .key(format!("dc-poll-opt-{}-{}", msg.id, ans.answer_id))
                .role("checkbox")
                .label(accessible_label)
                .checked(picked)
                .focusable(true)
                .dc_focus(RADIUS_SMALL)
                .w_full()
                .h(36.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(if picked {
                    exo_kit::track_fill()
                } else {
                    placeholder_fill()
                })
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .press_scale(ROW_PRESS_SCALE)
                .on_press(move |s: &mut AppState| s.toggle_poll_pick(&mid_c, aid, multi));
            if let Some(ref em) = ans.poll_media.emoji {
                btn = btn.child(crate::discord_pickers::discord_emoji_el(
                    s, em, 16.0, false, scale,
                ));
            }
            if !label.is_empty() {
                btn = btn.child(
                    text(label.clone())
                        .font(type_detail())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                );
            } else {
                btn = btn.child(el().grow(1.0));
            }
            if picked {
                btn = btn.child(icon_check(16.0, FG));
            }
            answers_col = answers_col.child(btn);
        }
    }
    card = card.child(answers_col);

    let mut actions = row().gap(6.0).center_y();
    if !closed && voted {
        let cid = msg.channel_id.clone();
        let mid = msg.id.clone();
        actions = actions.child(
            Btn::quiet(format!("dc-poll-unvote-{}", msg.id), "Remove vote")
                .compact()
                .on_press(move |s: &mut AppState| s.submit_poll_vote(&cid, &mid, Vec::new())),
        );
    }
    if !closed && is_author {
        let cid = msg.channel_id.clone();
        let mid = msg.id.clone();
        actions = actions.child(
            Btn::quiet(format!("dc-poll-end-{}", msg.id), "End poll")
                .compact()
                .on_press(move |s: &mut AppState| s.end_discord_poll(&cid, &mid)),
        );
    }
    if !showing {
        let cid = msg.channel_id.clone();
        let mid = msg.id.clone();
        let chosen: Vec<i32> = picks
            .map(|p| p.iter().copied().collect())
            .unwrap_or_default();
        if !chosen.is_empty() {
            actions = actions.child(
                Btn::primary(format!("dc-poll-vote-{}", msg.id), "Vote")
                    .compact()
                    .on_press(move |s: &mut AppState| {
                        s.submit_poll_vote(&cid, &mid, chosen.clone())
                    }),
            );
        }
    }

    let status = if closed {
        format!(
            "{total} {} · poll closed",
            if total == 1 { "vote" } else { "votes" }
        )
    } else {
        format!("{total} {}", if total == 1 { "vote" } else { "votes" })
    };

    card.child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(text(status).font(type_label()).color(fg_secondary()))
            .child(actions),
    )
}

pub fn invite_dialog_overlay(s: &AppState, scale: f32) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let dlg = s.discord.chat.invite_dialog.as_ref()?;
    if dlg.editing {
        let exp_row = row()
            .role("radiogroup")
            .focus_group()
            .w_full()
            .gap(6.0)
            .flex_wrap()
            .children(INVITE_EXPIRES.iter().map(|&(secs, lbl)| {
                choice_pill(format!("dc-inv-exp-{secs}"), lbl, dlg.max_age == secs).on_press(
                    move |s: &mut AppState| {
                        if let Some(ref mut d) = s.discord.chat.invite_dialog {
                            d.max_age = secs;
                        }
                    },
                )
            }));
        let uses_row = row()
            .role("radiogroup")
            .focus_group()
            .w_full()
            .gap(6.0)
            .flex_wrap()
            .children(INVITE_USES.iter().map(|&(u, lbl)| {
                choice_pill(format!("dc-inv-use-{u}"), lbl, dlg.max_uses == u).on_press(
                    move |s: &mut AppState| {
                        if let Some(ref mut d) = s.discord.chat.invite_dialog {
                            d.max_uses = u;
                        }
                    },
                )
            }));
        let (w, max_h) = dc_modal_size(s, 440.0, 520.0);
        let edit_body = col()
            .w_full()
            .gap(12.0)
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(
                        text("Expire after")
                            .font(type_detail())
                            .color(fg_secondary()),
                    )
                    .child(exp_row),
            )
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(
                        text("Max number of uses")
                            .font(type_detail())
                            .color(fg_secondary()),
                    )
                    .child(uses_row),
            )
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        text("Grant temporary membership")
                            .font(type_detail())
                            .color(FG),
                    )
                    .child(
                        switch_pill("dc-inv-temp", "Grant temporary membership", dlg.temporary)
                            .on_press(|s: &mut AppState| {
                                if let Some(ref mut d) = s.discord.chat.invite_dialog {
                                    d.temporary = !d.temporary;
                                }
                            }),
                    ),
            );
        let edit_footer = dc_modal_footer([
            Btn::quiet("dc-inv-edit-back", "Cancel").on_press(|s: &mut AppState| {
                if let Some(ref mut d) = s.discord.chat.invite_dialog {
                    d.editing = false;
                }
            }),
            Btn::primary("dc-inv-edit-gen", "Generate a new link")
                .busy(dlg.busy)
                .on_press(|s: &mut AppState| s.generate_invite_link()),
        ]);
        return Some(dc_finish_modal(
            modal_host("dc-invite-edit-card", |s: &mut AppState| {
                if let Some(ref mut d) = s.discord.chat.invite_dialog {
                    d.editing = false;
                }
            })
            .label("Server invite link settings")
            .material(Material::Raised)
            .width(w)
            .max_h(max_h)
            .header(dc_modal_header_bar(
                "Server invite link settings",
                "dc-inv-close",
                |s| {
                    if let Some(ref mut d) = s.discord.chat.invite_dialog {
                        d.editing = false;
                    }
                },
            ))
            .child(edit_body)
            .footer(edit_footer)
            .build(),
        ));
    }

    let q = dlg.query.text.trim().to_lowercase();
    let friends: Vec<_> = s
        .discord
        .friends
        .iter()
        .filter(|f| f.kind == "friend")
        .filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q))
        .take(30)
        .collect();

    let mut flist = col().w_full().gap(4.0);
    if friends.is_empty() {
        flist = flist.child(
            text("No friends to invite.")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else {
        for f in friends {
            let sent = dlg.sent_to.contains(&f.id);
            let pending = dlg.url.is_none();
            let fid = f.id.clone();
            flist = flist.child(
                row()
                    .key(format!("dc-inv-f-{}", f.id))
                    .w_full()
                    .h(38.0)
                    .px(6.0)
                    .gap(8.0)
                    .center_y()
                    .radius(RADIUS_SMALL)
                    .child(avatar_box(
                        s,
                        f.avatar.as_deref(),
                        &f.name,
                        26.0,
                        13.0,
                        None,
                        false,
                        scale,
                    ))
                    .child(
                        text(f.name.clone())
                            .font(type_detail())
                            .color(FG)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(
                        Btn::quiet(
                            format!("dc-inv-send-{}", f.id),
                            if sent { "Sent" } else { "Invite" },
                        )
                        .compact()
                        .disabled(sent || pending)
                        .on_press(move |s: &mut AppState| s.send_invite_to_friend(&fid)),
                    ),
            );
        }
    }

    let link_text = dlg
        .url
        .clone()
        .unwrap_or_else(|| "Making a link…".to_string());
    let copy_url = dlg.url.clone();
    let copy_disabled = copy_url.is_none() || dlg.busy;
    let heading = format!("Invite friends to {}", dlg.guild_name);

    let (w, max_h) = dc_modal_size(s, 460.0, 540.0);
    let mut header_inner = col()
        .w_full()
        .px(INSET_X)
        .pt(INSET_Y)
        .pb(12.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(10.0)
                .child(
                    text(heading.clone())
                        .font(type_title())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    IconBtn::plain(
                        "dc-inv-close",
                        "Close invite dialog",
                        icon_close(16.0, fg_secondary()),
                    )
                    .compact()
                    .on_press(|s: &mut AppState| s.discord.chat.invite_dialog = None),
                ),
        );

    if let Some(ref ch) = dlg.channel_name {
        header_inner = header_inner.child(
            text(format!("Recipients will join #{ch}"))
                .font(type_detail())
                .color(fg_secondary()),
        );
    }

    header_inner = header_inner.child(
        row()
            .w_full()
            .h(34.0)
            .px(10.0)
            .gap(8.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .fill(on_art_fill())
            .child(icon_search(16.0, fg_secondary()))
            .child(
                text_input(&dlg.query, type_detail())
                    .key("dc-inv-search")
                    .label("Search for friends")
                    .autofocus()
                    .grow(1.0)
                    .single_line()
                    .color(FG)
                    .placeholder_when_idle(&dlg.query, "Search for friends", fg_secondary())
                    .on_edit(edit_access(|s: &mut AppState| {
                        match s.discord.chat.invite_dialog.as_mut() {
                            Some(dlg) => &mut dlg.query,
                            None => &mut s.ui_discard_edit,
                        }
                    })),
            ),
    );
    let header = col().w_full().child(header_inner).child(divider());

    let mut footer_col = col()
        .w_full()
        .gap(8.0)
        .child(
            text("Or send a server invite link to a friend")
                .font(type_detail())
                .color(fg_secondary()),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(34.0)
                        .px(10.0)
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .fill(placeholder_fill())
                        .child(text(link_text).font(type_detail()).color(FG).truncate()),
                )
                .child(
                    Btn::primary("dc-inv-copy", if dlg.copied { "Copied" } else { "Copy" })
                        .busy(dlg.busy)
                        .disabled(copy_disabled)
                        .on_press_tx(move |s: &mut AppState, tx| {
                            if let Some(ref u) = copy_url {
                                tx.copy(u.clone());
                                if let Some(ref mut d) = s.discord.chat.invite_dialog {
                                    d.copied = true;
                                }
                                s.notice = Some("Copied invite link".into());
                            }
                        }),
                ),
        );

    if let Some(ref err) = dlg.error {
        footer_col = footer_col.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    footer_col = footer_col.child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .gap(8.0)
            .child(
                text(if dlg.max_age == 0 {
                    "This invite link never expires."
                } else {
                    "This invite link expires after its set duration."
                })
                .font(type_detail())
                .color(fg_secondary())
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
            )
            .child(
                Btn::plain("dc-inv-edit-link", "Edit invite link")
                    .compact()
                    .on_press(|s: &mut AppState| {
                        if let Some(ref mut d) = s.discord.chat.invite_dialog {
                            d.editing = true;
                        }
                    }),
            ),
    );

    Some(dc_finish_modal(
        modal_host("dc-invite-card", |s: &mut AppState| {
            s.discord.chat.invite_dialog = None
        })
        .label(heading)
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(header)
        .body_padding(INSET_X, 12.0)
        .child(flist)
        .footer(dc_modal_footer_row(footer_col))
        .build(),
    ))
}

struct ForwardTarget {
    id: String,
    name: String,
    place: Option<String>,
    avatar: Option<String>,
    is_dm: bool,
}

pub fn forward_dialog_overlay(s: &AppState, scale: f32) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let dlg = s.discord.chat.forward_dialog.as_ref()?;
    let q = dlg.query.text.trim().to_lowercase();
    let mut targets: Vec<ForwardTarget> = Vec::new();
    for dm in &s.discord.home.dms {
        targets.push(ForwardTarget {
            id: dm.id.clone(),
            name: dm.name.clone(),
            place: None,
            avatar: dm.avatar.clone(),
            is_dm: true,
        });
    }
    for guild in &s.discord.home.guilds {
        if let Some(chans) = s.discord.channels_by_guild.get(&guild.id) {
            for ch in &chans.channels {
                if ch.kind == "text" && ch.can_send != Some(false) {
                    targets.push(ForwardTarget {
                        id: ch.id.clone(),
                        name: ch.name.clone(),
                        place: Some(guild.name.clone()),
                        avatar: guild.icon.clone(),
                        is_dm: false,
                    });
                }
            }
        }
    }
    let shown: Vec<_> = targets
        .into_iter()
        .filter(|t| {
            q.is_empty()
                || t.name.to_lowercase().contains(&q)
                || t.place
                    .as_deref()
                    .is_some_and(|p| p.to_lowercase().contains(&q))
        })
        .take(50)
        .collect();

    let mut list = col().w_full().gap(4.0);
    for t in shown {
        let on = dlg.picked.iter().any(|x| x == &t.id);
        let id_c = t.id.clone();
        let mut r = row()
            .key(format!("dc-fwd-t-{}", t.id))
            .role("checkbox")
            .label(t.name.clone())
            .checked(on)
            .focusable(true)
            .dc_focus(RADIUS_SMALL)
            .w_full()
            .h(36.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .fill(if on { selected_fill() } else { TRANSPARENT })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .on_press(move |s: &mut AppState| s.toggle_forward_target(&id_c));
        if t.is_dm {
            r = r.child(avatar_box(
                s,
                t.avatar.as_deref(),
                &t.name,
                24.0,
                12.0,
                None,
                false,
                scale,
            ));
        } else {
            r = r.child(icon_hash(16.0, fg_secondary()));
        }
        r = r
            .child(
                text(t.name)
                    .font(type_detail())
                    .color(FG)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                text(t.place.unwrap_or_default())
                    .font(type_detail())
                    .color(fg_secondary()),
            );
        if on {
            r = r.child(icon_check(16.0, FG));
        }
        list = list.child(r);
    }

    let (w, max_h) = dc_modal_size(s, 440.0, 520.0);
    let header = col()
        .w_full()
        .child(
            col()
                .w_full()
                .px(INSET_X)
                .pt(INSET_Y)
                .pb(12.0)
                .gap(10.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .gap(10.0)
                        .child(text("Forward to").font(type_title()).color(FG))
                        .child(
                            IconBtn::plain(
                                "dc-fwd-close",
                                "Close forward dialog",
                                icon_close(16.0, fg_secondary()),
                            )
                            .compact()
                            .on_press(|s: &mut AppState| s.discord.chat.forward_dialog = None),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .h(34.0)
                        .px(10.0)
                        .gap(8.0)
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .fill(on_art_fill())
                        .child(icon_search(16.0, fg_secondary()))
                        .child(
                            text_input(&dlg.query, type_detail())
                                .key("dc-fwd-search")
                                .label("Search conversations")
                                .autofocus()
                                .grow(1.0)
                                .single_line()
                                .color(FG)
                                .placeholder_when_idle(&dlg.query, "Search", fg_secondary())
                                .on_edit(edit_access(|s: &mut AppState| {
                                    match s.discord.chat.forward_dialog.as_mut() {
                                        Some(dlg) => &mut dlg.query,
                                        None => &mut s.ui_discard_edit,
                                    }
                                })),
                        ),
                ),
        )
        .child(divider());

    let send_label: &'static str = if dlg.busy { "Sending…" } else { "Send" };
    let mut footer_col = col().w_full().gap(10.0).child(
        row()
            .w_full()
            .h(34.0)
            .px(10.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .fill(on_art_fill())
            .child(
                text_input(&dlg.note, type_detail())
                    .key("dc-fwd-note")
                    .label("Optional message")
                    .grow(1.0)
                    .single_line()
                    .color(FG)
                    .placeholder_when_idle(&dlg.note, "Add an optional message", fg_secondary())
                    .on_edit(edit_access(|s: &mut AppState| {
                        match s.discord.chat.forward_dialog.as_mut() {
                            Some(dlg) => &mut dlg.note,
                            None => &mut s.ui_discard_edit,
                        }
                    }))
                    .on_submit(|s: &mut AppState, _| s.submit_forward_dialog()),
            ),
    );
    if let Some(ref err) = dlg.error {
        footer_col = footer_col.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }
    footer_col = footer_col.child(
        row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(
                Btn::quiet("dc-fwd-cancel", "Cancel")
                    .on_press(|s: &mut AppState| s.discord.chat.forward_dialog = None),
            )
            .child(
                Btn::primary("dc-fwd-submit", send_label)
                    .busy(dlg.busy)
                    .disabled(dlg.picked.is_empty())
                    .on_press(|s: &mut AppState| s.submit_forward_dialog()),
            ),
    );

    Some(dc_finish_modal(
        modal_host("dc-forward-card", |s: &mut AppState| {
            s.discord.chat.forward_dialog = None
        })
        .label("Forward to")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(header)
        .body_padding(INSET_X, 12.0)
        .child(list)
        .footer(dc_modal_footer_row(footer_col))
        .build(),
    ))
}

pub fn new_thread_dialog_overlay(s: &AppState) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let dlg = s.discord.chat.new_thread_dialog.as_ref()?;
    let (w, max_h) = dc_modal_size(s, 400.0, 320.0);
    let mut body = col().w_full().gap(10.0).child(
        row()
            .w_full()
            .h(36.0)
            .px(10.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .fill(on_art_fill())
            .child(
                text_input(&dlg.name, type_body())
                    .key("dc-new-thread-name")
                    .label("Thread name")
                    .autofocus()
                    .grow(1.0)
                    .single_line()
                    .color(FG)
                    .placeholder_when_idle(&dlg.name, "Thread name", fg_secondary())
                    .on_edit(edit_access(|s: &mut AppState| {
                        match s.discord.chat.new_thread_dialog.as_mut() {
                            Some(dlg) => &mut dlg.name,
                            None => &mut s.ui_discard_edit,
                        }
                    }))
                    .on_submit(|s: &mut AppState, _| s.submit_new_thread_dialog()),
            ),
    );

    if let Some(ref err) = dlg.error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let footer = dc_modal_footer([
        Btn::quiet("dc-nt-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.chat.new_thread_dialog = None),
        Btn::primary(
            "dc-nt-create",
            if dlg.busy { "Creating…" } else { "Create" },
        )
        .busy(dlg.busy)
        .disabled(dlg.name.text.trim().is_empty())
        .on_press(|s: &mut AppState| s.submit_new_thread_dialog()),
    ]);

    Some(dc_finish_modal(
        modal_host("dc-new-thread-card", |s: &mut AppState| {
            s.discord.chat.new_thread_dialog = None
        })
        .label("Create thread")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar("Create thread", "dc-nt-close", |s| {
            s.discord.chat.new_thread_dialog = None
        }))
        .child(body)
        .footer(footer)
        .build(),
    ))
}

pub fn report_dialog_overlay(s: &AppState) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let dlg = s.discord.chat.report_dialog.as_ref()?;
    let (w, max_h) = dc_modal_size(s, 440.0, 560.0);
    let mut body = col().w_full().gap(12.0).child(
        col()
            .w_full()
            .padding(10.0)
            .gap(4.0)
            .radius(RADIUS_SMALL)
            .fill(placeholder_fill())
            .child(text(dlg.author_name.clone()).font(type_detail()).color(FG))
            .child(
                text(dlg.preview.clone())
                    .font(type_detail())
                    .color(fg_secondary())
                    .w_full()
                    .wrap(),
            ),
    );

    let footer = if dlg.done {
        body = body.child(
            text("Report sent to Discord.")
                .font(type_body())
                .color(good()),
        );
        row().w_full().justify_end().child(
            Btn::primary("dc-rep-done", "Done")
                .on_press(|s: &mut AppState| s.discord.chat.report_dialog = None),
        )
    } else {
        let mut reasons = col().role("radiogroup").focus_group().w_full().gap(4.0);
        for &reason in REPORT_REASONS {
            let active = dlg.selected_reason == reason;
            let r_s = reason.to_string();
            reasons = reasons.child(
                row()
                    .key(format!("dc-rep-r-{reason}"))
                    .role("radio")
                    .label(reason.to_string())
                    .checked(active)
                    .focus_selected(active)
                    .focusable(true)
                    .dc_focus(RADIUS_SMALL)
                    .w_full()
                    .min_h(34.0)
                    .px(10.0)
                    .py(4.0)
                    .justify_between()
                    .center_y()
                    .radius(RADIUS_SMALL)
                    .fill(if active { selected_fill() } else { TRANSPARENT })
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT)
                    .cursor(Cursor::Pointer)
                    .hit()
                    .press_on_down()
                    .press_scale(ROW_PRESS_SCALE)
                    .on_press(move |s: &mut AppState| {
                        if let Some(ref mut d) = s.discord.chat.report_dialog {
                            d.selected_reason = r_s.clone();
                        }
                    })
                    .child(text(reason).font(type_detail()).color(FG))
                    .child(if active { icon_check(16.0, FG) } else { el() }),
            );
        }
        body = body.child(reasons);
        if let Some(ref err) = dlg.error {
            body = body.child(
                text(err.clone())
                    .font(type_detail())
                    .color(bad())
                    .w_full()
                    .wrap(),
            );
        }
        row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(
                Btn::quiet("dc-rep-cancel", "Cancel")
                    .on_press(|s: &mut AppState| s.discord.chat.report_dialog = None),
            )
            .child(
                Btn::destructive(
                    "dc-rep-send",
                    if dlg.busy {
                        "Submitting…"
                    } else {
                        "Submit report"
                    },
                )
                .busy(dlg.busy)
                .disabled(dlg.selected_reason.is_empty())
                .on_press(|s: &mut AppState| s.submit_report_message()),
            )
    };

    Some(dc_finish_modal(
        modal_host("dc-report-card", |s: &mut AppState| {
            s.discord.chat.report_dialog = None
        })
        .label("Report message")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar("Report message", "dc-rep-close", |s| {
            s.discord.chat.report_dialog = None
        }))
        .child(body)
        .footer(dc_modal_footer_row(footer))
        .build(),
    ))
}

pub fn modify_attachment_overlay(s: &AppState) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let draft = s.discord.chat.modifying_attachment.as_ref()?;
    let (w, max_h) = dc_modal_size(s, 420.0, 460.0);
    let mut body = col().w_full().gap(12.0).child(
        col()
            .w_full()
            .gap(4.0)
            .child(text("Filename").font(type_detail()).color(fg_secondary()))
            .child(
                row()
                    .w_full()
                    .h(34.0)
                    .px(10.0)
                    .center_y()
                    .radius(RADIUS_SMALL)
                    .fill(on_art_fill())
                    .child(
                        text_input(&draft.name, type_detail())
                            .key("dc-mod-att-name")
                            .label("Filename")
                            .autofocus()
                            .grow(1.0)
                            .single_line()
                            .color(FG)
                            .on_edit(edit_access(|s: &mut AppState| {
                                match s.discord.chat.modifying_attachment.as_mut() {
                                    Some(draft) => &mut draft.name,
                                    None => &mut s.ui_discard_edit,
                                }
                            })),
                    ),
            ),
    );

    if draft.is_media {
        body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text("Description (alt text)")
                        .font(type_detail())
                        .color(fg_secondary()),
                )
                .child(
                    el().w_full()
                        .px(10.0)
                        .py(8.0)
                        .radius(RADIUS_SMALL)
                        .fill(on_art_fill())
                        .child(rune::auto_grow(
                            text_input(&draft.description, type_detail())
                                .key("dc-mod-att-desc")
                                .label("Description")
                                .w_full()
                                .color(FG)
                                .placeholder_when_idle(
                                    &draft.description,
                                    "Add a description",
                                    fg_secondary(),
                                )
                                .on_edit(edit_access(|s: &mut AppState| {
                                    match s.discord.chat.modifying_attachment.as_mut() {
                                        Some(draft) => &mut draft.description,
                                        None => &mut s.ui_discard_edit,
                                    }
                                })),
                            2,
                            4,
                        )),
                ),
        );
    }

    body = body.child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(text("Mark as spoiler").font(type_detail()).color(FG))
            .child(
                switch_pill("dc-mod-att-spoiler", "Mark as spoiler", draft.spoiler).on_press(
                    |s: &mut AppState| {
                        if let Some(ref mut d) = s.discord.chat.modifying_attachment {
                            d.spoiler = !d.spoiler;
                        }
                    },
                ),
            ),
    );

    let footer = dc_modal_footer([
        Btn::quiet("dc-mod-att-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.chat.modifying_attachment = None),
        Btn::primary("dc-mod-att-save", "Save")
            .on_press(|s: &mut AppState| s.save_modify_attachment()),
    ]);

    Some(dc_finish_modal(
        modal_host("dc-mod-att-card", |s: &mut AppState| {
            s.discord.chat.modifying_attachment = None
        })
        .label("Modify attachment")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar(
            "Modify attachment",
            "dc-mod-att-close",
            |s| s.discord.chat.modifying_attachment = None,
        ))
        .child(body)
        .footer(footer)
        .build(),
    ))
}

pub fn profile_dialog_overlay(s: &AppState, scale: f32) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let dlg = s.discord.chat.profile_dialog.as_ref()?;
    let me_id = s.discord.home.me.as_ref().map(|m| m.id.as_str());
    let is_me = me_id == Some(dlg.user_id.as_str());

    let display_name = dlg
        .profile
        .as_ref()
        .and_then(|p| {
            p.guild_member
                .as_ref()
                .and_then(|gm| gm.nick.clone())
                .or_else(|| p.user.global_name.clone())
                .filter(|n| !n.is_empty())
        })
        .unwrap_or_else(|| dlg.fallback_name.clone());
    let username = dlg
        .profile
        .as_ref()
        .map(|p| p.user.username.clone())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| dlg.fallback_username.clone());
    let avatar_url = dlg
        .profile
        .as_ref()
        .and_then(|p| {
            p.user.avatar.as_deref().map(|hash| {
                format!(
                    "https://cdn.discordapp.com/avatars/{}/{hash}.webp?size=160&quality=lossless",
                    p.user.id
                )
            })
        })
        .or_else(|| dlg.fallback_avatar.clone());
    let pronouns = dlg.profile.as_ref().and_then(|p| {
        p.guild_member_profile
            .as_ref()
            .and_then(|g| g.pronouns.clone())
            .or_else(|| p.user_profile.as_ref().and_then(|u| u.pronouns.clone()))
            .filter(|s| !s.is_empty())
    });
    let bio = dlg.profile.as_ref().and_then(|p| {
        p.guild_member_profile
            .as_ref()
            .and_then(|g| g.bio.clone())
            .or_else(|| p.guild_member.as_ref().and_then(|g| g.bio.clone()))
            .or_else(|| p.user_profile.as_ref().and_then(|u| u.bio.clone()))
            .or_else(|| p.user.bio.clone())
            .filter(|s| !s.is_empty())
    });
    let banner_color = dlg
        .profile
        .as_ref()
        .and_then(|p| {
            p.user_profile
                .as_ref()
                .and_then(|u| u.accent_color)
                .or(p.user.accent_color)
        })
        .filter(|&c| c != 0)
        .map(|c| hex(c, 1.0))
        .unwrap_or_else(placeholder_fill);

    let status_dot = dlg
        .extras
        .as_ref()
        .and_then(|e| e.presence.as_ref())
        .map(|p| p.status.as_str());

    let (width, height) = if dlg.full {
        dc_modal_size(s, 560.0, 580.0)
    } else {
        dc_modal_size(s, DC_POPOUT_W, 540.0)
    };
    let banner_h = if dlg.full { 112.0 } else { DC_POPOUT_BANNER_H };
    let av_size = DC_POPOUT_AVATAR;

    let banner_corner = RADIUS_RAISED + 1.0;
    let mut banner = el()
        .key("dc-pf-banner")
        .w_full()
        .h(banner_h)
        .clip_corners([banner_corner, banner_corner, 0.0, 0.0])
        .fill(banner_color);
    if let Some(ref prof) = dlg.profile
        && let Some(ref hash) = prof.user.banner
    {
        let burl = format!(
            "https://cdn.discordapp.com/banners/{}/{hash}.webp?size=600",
            prof.user.id
        );
        if let Some(img) = s.remote_image_sized(&burl, width, scale) {
            banner = banner.pixels_fit(img.pixels(), SurfaceFit::Fill);
        }
    }
    banner = banner.child(
        el().pin(None, Some(10.0), Some(10.0), None).child(
            IconBtn::quiet("dc-pf-close", "Close profile", icon_close(16.0, FG))
                .compact()
                .on_press(|s: &mut AppState| s.discord.chat.profile_dialog = None),
        ),
    );

    let uid_msg = dlg.user_id.clone();
    let uid_add = dlg.user_id.clone();
    let rel = dlg
        .extras
        .as_ref()
        .and_then(|e| e.relationship)
        .unwrap_or(0);
    let mut actions = row()
        .grow(1.0)
        .min_w(0.0)
        .justify_end()
        .gap(6.0)
        .center_y()
        .flex_wrap();
    if !is_me {
        if rel == 0 {
            actions = actions.child(
                Btn::quiet("dc-pf-add-btn", "Add friend")
                    .compact()
                    .icon(icon_user_plus(16.0, FG))
                    .on_press(move |s: &mut AppState| s.accept_discord_friend(&uid_add)),
            );
        } else if rel == 3 {
            actions = actions.child(
                Btn::quiet("dc-pf-acc-btn", "Accept")
                    .compact()
                    .icon(icon_check(16.0, FG))
                    .on_press(move |s: &mut AppState| s.accept_discord_friend(&uid_add)),
            );
        }
    }
    if !dlg.full {
        actions = actions.child(
            Btn::quiet("dc-pf-full-btn", "Full profile")
                .compact()
                .on_press(|s: &mut AppState| {
                    let uid = s
                        .discord
                        .chat
                        .profile_dialog
                        .as_ref()
                        .map(|d| d.user_id.clone());
                    if let Some(ref mut d) = s.discord.chat.profile_dialog {
                        d.full = true;
                    }
                    if let Some(u) = uid {
                        s.fetch_mutual_friends(&u);
                    }
                }),
        );
    }

    let primary = if is_me {
        dc_accent_button("dc-pf-edit-profile", "Edit Profile", |s: &mut AppState| {
            s.discord.chat.profile_dialog = None;
            s.open_discord_settings(DiscordSettingsPage::Profiles);
        })
    } else {
        dc_accent_button("dc-pf-msg-btn", "Message", move |s: &mut AppState| {
            s.discord.chat.profile_dialog = None;
            s.open_dm_with_friend(&uid_msg);
        })
    };

    let mut body = col().w_full().gap(12.0);
    body = body.child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .gap(10.0)
            .child(crate::discord::avatar_box_animated(
                s,
                avatar_url.as_deref(),
                &display_name,
                av_size,
                av_size * 0.5,
                status_dot,
                false,
                false,
                scale,
            ))
            .child(actions),
    );

    let sub_line = match pronouns {
        Some(pr) => format!("{username} · {pr}"),
        None => username,
    };
    body = body.child(
        col()
            .w_full()
            .gap(2.0)
            .child(text(display_name.clone()).font(type_section()).color(FG))
            .child(text(sub_line).font(type_detail()).color(fg_secondary())),
    );

    if let Some(ref prof) = dlg.profile {
        let badges: Vec<_> = prof.badges.iter().chain(prof.guild_badges.iter()).collect();
        if !badges.is_empty() {
            let mut brow = row().w_full().gap(6.0).flex_wrap();
            for b in badges {
                let icon_url = format!("https://cdn.discordapp.com/badge-icons/{}.png", b.icon);
                let mut chip = row()
                    .px(6.0)
                    .h(24.0)
                    .gap(5.0)
                    .center_y()
                    .radius(RADIUS_PILL)
                    .fill(placeholder_fill());
                if let Some(img) = s.remote_image_sized(&icon_url, 16.0, scale) {
                    chip = chip.child(
                        el().size(16.0, 16.0)
                            .pixels_fit(img.pixels(), SurfaceFit::Fit),
                    );
                }
                chip = chip.child(
                    text(b.description.clone())
                        .font(type_detail())
                        .color(fg_secondary()),
                );
                brow = brow.child(chip);
            }
            body = body.child(brow);
        }
    }

    if !is_me && let Some(ref prof) = dlg.profile {
        let mf = prof.mutual_friends_count.unwrap_or(0);
        let ms = prof.mutual_guilds.len();
        if dlg.full {
            body = body.child(chip_row([
                Chip::new("dc-pft-about", "About me", dlg.tab == ProfileTab::About).on_press(
                    |s: &mut AppState| {
                        if let Some(ref mut d) = s.discord.chat.profile_dialog {
                            d.tab = ProfileTab::About;
                        }
                    },
                ),
                Chip::new(
                    "dc-pft-friends",
                    format!(
                        "Mutual {} ({mf})",
                        if mf == 1 { "friend" } else { "friends" }
                    ),
                    dlg.tab == ProfileTab::Friends,
                )
                .on_press(|s: &mut AppState| {
                    let uid = s
                        .discord
                        .chat
                        .profile_dialog
                        .as_ref()
                        .map(|d| d.user_id.clone());
                    if let Some(ref mut d) = s.discord.chat.profile_dialog {
                        d.tab = ProfileTab::Friends;
                    }
                    if let Some(u) = uid {
                        s.fetch_mutual_friends(&u);
                    }
                }),
                Chip::new(
                    "dc-pft-servers",
                    format!(
                        "Mutual {} ({ms})",
                        if ms == 1 { "server" } else { "servers" }
                    ),
                    dlg.tab == ProfileTab::Servers,
                )
                .on_press(|s: &mut AppState| {
                    if let Some(ref mut d) = s.discord.chat.profile_dialog {
                        d.tab = ProfileTab::Servers;
                    }
                }),
            ]));
        } else if mf > 0 || ms > 0 {
            let mutual_label = format!(
                "{mf} mutual friend{} · {ms} mutual server{}",
                if mf == 1 { "" } else { "s" },
                if ms == 1 { "" } else { "s" }
            );
            body = body.child(
                row().gap(8.0).child(
                    Btn::plain("dc-pf-mutual-btn", mutual_label)
                        .aria_label("View mutual friends and servers")
                        .compact()
                        .on_press(|s: &mut AppState| {
                            let uid = s
                                .discord
                                .chat
                                .profile_dialog
                                .as_ref()
                                .map(|d| d.user_id.clone());
                            if let Some(ref mut d) = s.discord.chat.profile_dialog {
                                d.full = true;
                                d.tab = ProfileTab::Friends;
                            }
                            if let Some(u) = uid {
                                s.fetch_mutual_friends(&u);
                            }
                        }),
                ),
            );
        }
    }

    match dlg.tab {
        ProfileTab::About => {
            if let Some(voice) = dlg.extras.as_ref().and_then(|e| e.voice.as_ref()) {
                let gid_v = voice.guild_id.clone();
                let cid_v = voice.channel_id.clone();
                body = body.child(
                    row()
                        .w_full()
                        .padding(10.0)
                        .gap(8.0)
                        .justify_between()
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .fill(placeholder_fill())
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .child(
                                    text(voice.channel.clone())
                                        .font(type_detail())
                                        .color(FG)
                                        .truncate(),
                                )
                                .child(
                                    text(voice.guild.clone())
                                        .font(type_detail())
                                        .color(fg_secondary())
                                        .truncate(),
                                ),
                        )
                        .child(
                            Btn::quiet("dc-pf-join-vc", "Join voice")
                                .compact()
                                .on_press(move |s: &mut AppState| {
                                    s.discord.chat.profile_dialog = None;
                                    s.join_discord_voice(Some(&gid_v), &cid_v);
                                }),
                        ),
                );
            }
            if let Some(bio_s) = bio {
                let no_ch = |_: &str| None;
                let no_role = |_: &str| None;
                let sc_lookup =
                    |name: &str| crate::discord_pickers::lookup_guild_emoji_by_name(s, name);
                let em_res = |eid: &str, animated: bool, px: f32| {
                    crate::discord_pickers::emoji_inline_pixels(s, eid, animated, false, px, scale)
                };
                body = body.child(
                    col()
                        .w_full()
                        .gap(4.0)
                        .child(text("About me").font(type_detail()).color(fg_secondary()))
                        .child(discord_md::render_markdown_full(
                            &bio_s,
                            &[],
                            &no_ch,
                            &no_role,
                            &sc_lookup,
                            &em_res,
                            &dlg.user_id,
                            true,
                        )),
                );
            }
            body = body.child(profile_roles_section(s));
            if let Some(ref prof) = dlg.profile
                && !prof.connected_accounts.is_empty()
            {
                let mut conns = row().w_full().gap(6.0).flex_wrap();
                for acc in &prof.connected_accounts {
                    conns = conns.child(
                        row()
                            .px(8.0)
                            .h(26.0)
                            .gap(6.0)
                            .center_y()
                            .radius(RADIUS_SMALL)
                            .fill(placeholder_fill())
                            .child(text(acc.name.clone()).font(type_detail()).color(FG))
                            .child(if acc.verified {
                                icon_check(12.0, FG)
                            } else {
                                icon_external(12.0, fg_secondary())
                            }),
                    );
                }
                body = body.child(
                    col()
                        .w_full()
                        .gap(4.0)
                        .child(
                            text("Connections")
                                .font(type_detail())
                                .color(fg_secondary()),
                        )
                        .child(conns),
                );
            }
            if !is_me {
                let dirty = dlg.note.text != dlg.saved_note;
                let mut note_sec = col()
                    .w_full()
                    .gap(4.0)
                    .child(text("Note").font(type_detail()).color(fg_secondary()))
                    .child(
                        row()
                            .w_full()
                            .gap(6.0)
                            .center_y()
                            .child(
                                row()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .h(32.0)
                                    .px(10.0)
                                    .center_y()
                                    .radius(RADIUS_SMALL)
                                    .fill(on_art_fill())
                                    .child(
                                        text_input(&dlg.note, type_detail())
                                            .key("dc-pf-note-in")
                                            .label("Note")
                                            .grow(1.0)
                                            .single_line()
                                            .color(FG)
                                            .placeholder_when_idle(
                                                &dlg.note,
                                                "Add a note",
                                                fg_secondary(),
                                            )
                                            .on_edit(edit_access(|s: &mut AppState| {
                                                match s.discord.chat.profile_dialog.as_mut() {
                                                    Some(dlg) => &mut dlg.note,
                                                    None => &mut s.ui_discard_edit,
                                                }
                                            }))
                                            .on_submit(|s: &mut AppState, _| s.save_profile_note()),
                                    ),
                            )
                            .child(if dirty {
                                Btn::primary("dc-pf-note-save", "Save")
                                    .compact()
                                    .on_press(|s: &mut AppState| s.save_profile_note())
                            } else {
                                el()
                            }),
                    );
                if let Some(ref ne) = dlg.note_error {
                    note_sec = note_sec.child(
                        text(ne.clone())
                            .font(type_detail())
                            .color(bad())
                            .w_full()
                            .wrap(),
                    );
                }
                body = body.child(note_sec);
            }
        }
        ProfileTab::Friends => {
            let mut flist = col().w_full().gap(6.0);
            match dlg.mutual_friends.as_ref() {
                None => {
                    flist = flist.child(
                        text("Loading mutual friends…")
                            .font(type_detail())
                            .color(fg_secondary()),
                    );
                }
                Some(list) if list.is_empty() => {
                    flist = flist.child(
                        text("No friends in common.")
                            .font(type_detail())
                            .color(fg_secondary()),
                    );
                }
                Some(list) => {
                    for f in list {
                        let name = f
                            .global_name
                            .clone()
                            .filter(|g| !g.is_empty())
                            .unwrap_or_else(|| f.username.clone());
                        let av = f.avatar_url();
                        let fid = f.id.clone();
                        let fname = name.clone();
                        let funame = f.username.clone();
                        let fav = av.clone();
                        flist = flist.child(
                            row()
                                .key(format!("dc-pf-mf-{}", f.id))
                                .role("button")
                                .label(name.clone())
                                .focusable(true)
                                .dc_focus(RADIUS_SMALL)
                                .w_full()
                                .h(40.0)
                                .px(8.0)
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
                                    s.open_user_profile_dialog(
                                        crate::discord_chat_state::ProfileOpenRequest {
                                            user_id: &fid,
                                            guild_id: None,
                                            fallback_name: &fname,
                                            fallback_username: &funame,
                                            fallback_avatar: fav.as_deref(),
                                            full: true,
                                            tab: ProfileTab::About,
                                        },
                                    );
                                })
                                .child(avatar_box(
                                    s,
                                    av.as_deref(),
                                    &name,
                                    28.0,
                                    14.0,
                                    None,
                                    false,
                                    scale,
                                ))
                                .child(text(name).font(type_detail()).color(FG)),
                        );
                    }
                }
            }
            body = body.child(flist);
        }
        ProfileTab::Servers => {
            let mut slist = col().w_full().gap(6.0);
            let mutuals = dlg
                .profile
                .as_ref()
                .map(|p| p.mutual_guilds.as_slice())
                .unwrap_or(&[]);
            let mut count = 0;
            for mg in mutuals {
                if let Some(g) = s.discord.home.guilds.iter().find(|g| g.id == mg.id) {
                    count += 1;
                    let gid = g.id.clone();
                    slist = slist.child(
                        row()
                            .key(format!("dc-pf-ms-{}", g.id))
                            .role("button")
                            .label(g.name.clone())
                            .focusable(true)
                            .dc_focus(RADIUS_SMALL)
                            .w_full()
                            .h(40.0)
                            .px(8.0)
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
                                s.discord.chat.profile_dialog = None;
                                s.open_discord_guild(&gid);
                            })
                            .child(avatar_box(
                                s,
                                g.icon.as_deref(),
                                &g.name,
                                28.0,
                                RADIUS_SMALL,
                                None,
                                false,
                                scale,
                            ))
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .child(
                                        text(g.name.clone())
                                            .font(type_detail())
                                            .color(FG)
                                            .truncate(),
                                    )
                                    .child(
                                        text(mg.nick.clone().unwrap_or_default())
                                            .font(type_detail())
                                            .color(fg_secondary())
                                            .truncate(),
                                    ),
                            ),
                    );
                }
            }
            if count == 0 {
                slist = slist.child(
                    text("No servers in common.")
                        .font(type_detail())
                        .color(fg_secondary()),
                );
            }
            body = body.child(slist);
        }
    }

    if let Some(ref err) = dlg.error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    } else if dlg.loading && dlg.profile.is_none() {
        body = body.child(
            text("Loading profile…")
                .font(type_detail())
                .color(fg_secondary()),
        );
    }

    body = body.child(primary);

    Some(dc_finish_modal(
        modal_host("dc-profile-card", |s: &mut AppState| {
            if let Some(ref mut d) = s.discord.chat.profile_dialog
                && d.role_picker_open
            {
                d.role_picker_open = false;
                return;
            }
            s.discord.chat.profile_dialog = None;
        })
        .label(format!("Profile: {display_name}"))
        .material(Material::Raised)
        .width(width)
        .max_h(height)
        .header(banner)
        .body_padding(16.0, 14.0)
        .child(body)
        .build(),
    ))
}

fn profile_roles_section(s: &AppState) -> El {
    let Some(dlg) = s.discord.chat.profile_dialog.as_ref() else {
        return el();
    };
    let editable =
        dlg.guild_id.is_some() && dlg.role_person.as_ref().is_some_and(|rp| rp.can.roles);

    let roles: Vec<(String, String, Option<String>, bool)> = if let Some(ref rp) = dlg.role_person {
        rp.choices
            .iter()
            .filter(|c| rp.roles.iter().any(|r| r == &c.id))
            .map(|c| {
                (
                    c.id.clone(),
                    c.name.clone(),
                    c.color.clone(),
                    editable && c.assignable,
                )
            })
            .collect()
    } else {
        dlg.extras
            .as_ref()
            .map(|e| {
                e.roles
                    .iter()
                    .map(|r| (r.id.clone(), r.name.clone(), r.color.clone(), false))
                    .collect()
            })
            .unwrap_or_default()
    };

    if roles.is_empty() && !editable {
        return el();
    }

    let mut chips = row().w_full().gap(4.0).flex_wrap().center_y();
    for (rid, name, color_hex, removable) in roles {
        let ink = color_hex.as_deref().and_then(parse_hex_color).unwrap_or(FG);
        let mut chip = row()
            .key(format!("dc-pf-role-{rid}"))
            .role("listitem")
            .label(name.clone())
            .h(DC_ROLE_CHIP_H)
            .pl(10.0)
            .pr(if removable { 0.0 } else { 10.0 })
            .gap(2.0)
            .center_y()
            .radius(DC_ROLE_CHIP_RADIUS)
            .fill(dc_role_chip_fill())
            .child(text(name.clone()).font(type_detail()).color(ink));
        if removable {
            let rid_rm = rid.clone();
            let role_busy = dlg.role_busy;
            let mut rm = el()
                .key(format!("dc-pf-role-rm-{rid}"))
                .role("button")
                .label(format!("Remove role {name}"))
                .disabled(role_busy)
                .focusable(!role_busy)
                .size(24.0, 24.0)
                .radius(RADIUS_PILL)
                .center()
                .cursor(if role_busy {
                    Cursor::NotAllowed
                } else {
                    Cursor::Pointer
                })
                .hit()
                .motion(MOTION_OUT);
            if !role_busy {
                rm = rm
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .dc_focus(RADIUS_PILL)
                    .on_press(move |s: &mut AppState| s.change_profile_role(&rid_rm, false));
            } else {
                rm = rm.opacity(DISABLED_ALPHA);
            }
            chip = chip.child(rm.child(icon_close(12.0, fg_secondary())));
        }
        chips = chips.child(chip);
    }

    if editable {
        chips = chips.child(
            IconBtn::quiet("dc-pf-role-add", "Add role", icon_plus(12.0, FG))
                .compact()
                .expanded(dlg.role_picker_open)
                .on_press_tx(|s: &mut AppState, tx| {
                    let opened = if let Some(ref mut d) = s.discord.chat.profile_dialog {
                        d.role_picker_open = !d.role_picker_open;
                        d.role_query = TextEdit::default();
                        d.role_picker_open
                    } else {
                        false
                    };
                    if opened {
                        tx.focus("dc-pf-role-q", false);
                    }
                }),
        );
    }

    let mut sec = col()
        .w_full()
        .gap(6.0)
        .child(text("Roles").font(type_detail()).color(fg_secondary()))
        .child(chips);

    if dlg.role_picker_open
        && let Some(ref rp) = dlg.role_person
    {
        let q = dlg.role_query.text.trim().to_lowercase();
        let role_busy = dlg.role_busy;
        let mut opts = col().role("listbox").label("Add role").w_full().gap(2.0);
        for choice in rp
            .choices
            .iter()
            .filter(|c| {
                c.assignable
                    && !rp.roles.iter().any(|r| r == &c.id)
                    && (q.is_empty() || c.name.to_lowercase().contains(&q))
            })
            .take(10)
        {
            let rid = choice.id.clone();
            let dot = choice
                .color
                .as_deref()
                .and_then(parse_hex_color)
                .unwrap_or_else(fg_secondary);
            let mut opt = row()
                .key(format!("dc-pf-ropt-{}", choice.id))
                .role("option")
                .label(choice.name.clone())
                .disabled(role_busy)
                .focusable(!role_busy)
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(6.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .cursor(if role_busy {
                    Cursor::NotAllowed
                } else {
                    Cursor::Pointer
                })
                .hit()
                .motion(MOTION_OUT);
            if !role_busy {
                opt = opt
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .press_on_down()
                    .press_scale(ROW_PRESS_SCALE)
                    .dc_focus(RADIUS_SMALL)
                    .on_press(move |s: &mut AppState| s.change_profile_role(&rid, true));
            } else {
                opt = opt.opacity(DISABLED_ALPHA);
            }
            opts = opts.child(
                opt.child(el().size(8.0, 8.0).radius(4.0).fill(dot))
                    .child(text(choice.name.clone()).font(type_detail()).color(FG)),
            );
        }
        sec = sec.child(
            col()
                .key("dc-pf-role-picker")
                .w_full()
                .padding(8.0)
                .gap(6.0)
                .radius(RADIUS_SMALL)
                .fill(placeholder_fill())
                .child(
                    text_input(&dlg.role_query, type_detail())
                        .key("dc-pf-role-q")
                        .label("Find a role")
                        .autofocus()
                        .w_full()
                        .single_line()
                        .color(FG)
                        .placeholder_when_idle(&dlg.role_query, "Find a role", fg_secondary())
                        .on_edit(edit_access(|s: &mut AppState| {
                            match s.discord.chat.profile_dialog.as_mut() {
                                Some(dlg) => &mut dlg.role_query,
                                None => &mut s.ui_discard_edit,
                            }
                        })),
                )
                .child(opts),
        );
    }

    if let Some(ref err) = dlg.role_error {
        sec = sec.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    sec
}

pub fn parse_hex_color(raw: &str) -> Option<Color> {
    let hex_str = raw.trim().trim_start_matches('#');
    let val = u32::from_str_radix(hex_str, 16).ok()?;
    Some(hex(val, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord_admin::{ChannelSettingsTab, ServerSection};
    use crate::discord_chat_state::{
        ActiveAppModal, ChatDrawer, CreateDmState, ForwardDialogState, InboxTab, InviteDialogState,
        PollCreatorState, ProfileDialogState, ReactorsDialogState,
    };
    use crate::discord_state::{DiscordPlace, DiscordSettingsPage};
    use crate::discord_voice_state::{GoLiveTab, VoicePanel};
    use crate::state::Room;
    use exo_rpc::{
        DiscordAppComponent, DiscordAppModal, DiscordAudioDevice, DiscordAudioReply,
        DiscordChannel, DiscordChannels, DiscordDm, DiscordEvent, DiscordEventEntry, DiscordFriend,
        DiscordGuild, DiscordMe, DiscordMessage, DiscordModeration, DiscordReaction,
        DiscordReactionEmoji, DiscordRoleChoice, DiscordRolePerson, DiscordRolePersonCan,
        DiscordSoundItem, DiscordUser, DiscordVoiceMember, GoLiveSource,
    };

    #[test]
    fn dc_modal_size_clamps_to_1280x800_and_below_titlebar() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        let (w, h) = dc_modal_size(&s, 1500.0, 1100.0);
        assert!(w <= 1280.0 - 2.0 * PAGE_X + 0.5);
        assert!(h <= 800.0 - TOP_BAR_H - 2.0 * PAGE_X + 0.5);
    }

    #[test]
    fn create_dm_friend_rows_toggle_and_busy_submit_drops_handler() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.friends = vec![
            DiscordFriend {
                id: "f1".into(),
                name: "Kira".into(),
                username: Some("kira".into()),
                kind: "friend".into(),
                ..Default::default()
            },
            DiscordFriend {
                id: "f2".into(),
                name: "Soren".into(),
                username: Some("soren".into()),
                kind: "friend".into(),
                ..Default::default()
            },
        ];
        s.discord.chat.create_dm = Some(CreateDmState {
            query: TextEdit::default(),
            picked: vec!["f1".into()],
            busy: true,
            error: None,
        });

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| el().w_full().h_full().children(create_dm_overlay(st, 1.0)),
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (fx, fy) = rt.find("dc-cdm-f-f2").expect("friend row f2");
        rt.pointer_down(fx, fy);
        rt.pointer_up(fx, fy);
        rt.frame(2.0 / 60.0);
        assert_eq!(
            rt.state
                .discord
                .chat
                .create_dm
                .as_ref()
                .expect("dlg")
                .picked,
            vec!["f1".to_string(), "f2".to_string()]
        );

        let (sx, sy) = rt.find("dc-cdm-submit").expect("submit btn");
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(3.0 / 60.0);
        assert!(rt.state.discord.chat.create_dm.as_ref().expect("dlg").busy);
    }

    #[test]
    fn profile_escape_closes_role_picker_before_dialog() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.chat.profile_dialog = Some(ProfileDialogState {
            user_id: "u2".into(),
            guild_id: Some("g1".into()),
            full: true,
            tab: ProfileTab::About,
            fallback_name: "Kira".into(),
            fallback_username: "kira".into(),
            fallback_avatar: None,
            profile: None,
            extras: None,
            note: TextEdit::default(),
            saved_note: String::new(),
            note_error: None,
            mutual_friends: None,
            role_person: Some(DiscordRolePerson {
                ok: true,
                known: true,
                roles: vec!["r1".into()],
                choices: vec![DiscordRoleChoice {
                    id: "r1".into(),
                    name: "Raid Lead".into(),
                    color: Some("#5865F2".into()),
                    assignable: true,
                }],
                can: DiscordRolePersonCan { roles: true },
            }),
            role_picker_open: true,
            role_query: TextEdit::default(),
            role_busy: false,
            role_error: None,
            loading: false,
            error: None,
        });

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                el().w_full()
                    .h_full()
                    .children(profile_dialog_overlay(st, 1.0))
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(2.0 / 60.0);
        let dlg = rt
            .state
            .discord
            .chat
            .profile_dialog
            .as_ref()
            .expect("profile should stay open when role picker closes");
        assert!(!dlg.role_picker_open);

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(3.0 / 60.0);
        assert!(rt.state.discord.chat.profile_dialog.is_none());
    }

    #[test]
    fn the_profile_popout_fits_its_actions_and_never_paints_a_black_banner() {
        let mut s = demo_discord_base();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.chat.profile_dialog = Some(ProfileDialogState {
            user_id: "u-kira".into(),
            guild_id: Some("g-demo".into()),
            full: false,
            tab: ProfileTab::About,
            fallback_name: "Kira".into(),
            fallback_username: "kira".into(),
            fallback_avatar: None,
            profile: Some(exo_rpc::DiscordProfile {
                user: exo_rpc::DiscordProfileUser {
                    id: "u-kira".into(),
                    username: "kira".into(),
                    global_name: Some("Kira".into()),
                    accent_color: Some(0),
                    ..Default::default()
                },
                user_profile: Some(exo_rpc::DiscordProfileBio {
                    accent_color: Some(0),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            extras: None,
            note: TextEdit::default(),
            saved_note: String::new(),
            note_error: None,
            mutual_friends: None,
            role_person: None,
            role_picker_open: false,
            role_query: TextEdit::default(),
            role_busy: false,
            role_error: None,
            loading: false,
            error: None,
        });

        let mut rt = rune::Runtime::new(
            *s,
            |st: &AppState, _cx| {
                el().w_full()
                    .h_full()
                    .children(profile_dialog_overlay(st, 1.0))
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (card, _) = rt.presented("dc-profile-card").expect("profile card");
        assert!(
            card[2] >= DC_POPOUT_W - 0.5,
            "the popout keeps room for its actions: {} wide",
            card[2]
        );
        let right = card[0] + card[2] - 16.0;
        for key in ["dc-pf-add-btn", "dc-pf-full-btn"] {
            let (r, _) = rt.presented(key).unwrap_or_else(|| panic!("{key}"));
            assert!(
                r[0] >= card[0] + 15.5 && r[0] + r[2] <= right + 0.5,
                "{key} runs past the card edge: {r:?} card {card:?}"
            );
        }
        let (banner, _) = rt.presented("dc-pf-banner").expect("banner");
        let fill = rt
            .instances
            .iter()
            .filter(|inst| {
                inst.params[1] == 0.0
                    && (inst.rect[0] - banner[0]).abs() < 1.0
                    && (inst.rect[1] - banner[1]).abs() < 1.0
                    && (inst.rect[2] - banner[2]).abs() < 1.0
                    && (inst.rect[3] - banner[3]).abs() < 1.0
            })
            .map(|inst| inst.fill)
            .next_back()
            .expect("the banner paints");
        assert!(
            fill[0] + fill[1] + fill[2] > 0.02,
            "an accent of 0 must not paint the banner black: {fill:?}"
        );
    }

    fn profile_banner_state(full: bool) -> Box<AppState> {
        let mut s = demo_discord_base();
        fill_banner_profile(&mut s, full);
        s
    }

    fn fill_banner_profile(s: &mut AppState, full: bool) {
        fill_banner_profile_image(s, full, (64, 64), [255, 0, 0]);
    }

    fn fill_banner_profile_image(s: &mut AppState, full: bool, (bw, bh): (u32, u32), rgb: [u8; 3]) {
        s.discord.chat.profile_dialog = Some(ProfileDialogState {
            user_id: "u-kira".into(),
            guild_id: Some("g-demo".into()),
            full,
            tab: ProfileTab::About,
            fallback_name: "Kira".into(),
            fallback_username: "kira".into(),
            fallback_avatar: None,
            profile: Some(exo_rpc::DiscordProfile {
                user: exo_rpc::DiscordProfileUser {
                    id: "u-kira".into(),
                    username: "kira".into(),
                    global_name: Some("Kira".into()),
                    accent_color: Some(0x101010),
                    banner: Some("ban1".into()),
                    ..Default::default()
                },
                ..Default::default()
            }),
            extras: None,
            note: TextEdit::default(),
            saved_note: String::new(),
            note_error: None,
            mutual_friends: None,
            role_person: None,
            role_picker_open: false,
            role_query: TextEdit::default(),
            role_busy: false,
            role_error: None,
            loading: false,
            error: None,
        });
        let url = "https://cdn.discordapp.com/banners/u-kira/ban1.webp?size=600";
        let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 64 << 20);
        let mut art = vec![0u8; (bw * bh * 4) as usize];
        for px in art.as_chunks_mut::<4>().0.iter_mut() {
            px[0] = rgb[0];
            px[1] = rgb[1];
            px[2] = rgb[2];
            px[3] = 255;
        }
        let img = cache.rgba(bw, bh, art);
        let _ = img.wait();
        for dim in [384.0f32, 480.0, 720.0] {
            let key = format!(
                "rem:{}@{dim:.0}",
                exo_rpc::remote_art::canonical_cache_key(url)
            );
            s.images.borrow_mut().insert(
                key,
                Some(img.clone()),
                crate::image_cache::CacheRoom::Discord,
                dim,
                1.0,
            );
        }
        s.image_cache = Some(cache);
    }

    #[test]
    fn the_profile_banner_clips_to_the_card_corners_on_both_sides() {
        for full in [false, true] {
            let mut rt = rune::Runtime::new(
                *profile_banner_state(full),
                |st: &AppState, _cx| {
                    el().w_full()
                        .h_full()
                        .children(profile_dialog_overlay(st, 1.0))
                },
                (2560.0, 1440.0),
                rune::Env::new(true, 1.0),
            );
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            let (card, _) = rt.presented("dc-profile-card").expect("the profile card");
            let (banner, _) = rt.presented("dc-pf-banner").expect("the banner");
            assert!(
                banner[0] >= card[0] - 0.5 && banner[0] + banner[2] <= card[0] + card[2] + 0.5,
                "the banner must span the card, not run past it: banner {banner:?} card {card:?}"
            );
            let mut proof = exo_kit::proof::Proof::new();
            let size = (2560u32, 1440u32);
            let px = proof.render(&mut rt, size);
            let at = |x: f32, y: f32| exo_kit::proof::pixel(&px, size.0, x as u32, y as u32);
            let red = |c: [u8; 4]| c[0] > 100 && c[1] < 80 && c[2] < 80;
            let top = at(card[0] + card[2] * 0.5, card[1] + 4.0);
            assert!(
                red(top),
                "the banner art paints across the card's top edge: {top:?} card {card:?}"
            );
            for (label, x) in [
                ("top-left", card[0] + 1.0),
                ("top-right", card[0] + card[2] - 1.0),
            ] {
                let corner = at(x, card[1] + 1.0);
                assert!(
                    !red(corner),
                    "the banner art must not poke past the card's {label} rounded corner: {corner:?}"
                );
            }
        }
    }

    fn profile_banner_image_state(full: bool, dims: (u32, u32)) -> Box<AppState> {
        let mut s = demo_discord_base();
        fill_banner_profile_image(&mut s, full, dims, [255, 0, 255]);
        s
    }

    #[test]
    fn a_real_banner_image_stays_inside_the_card_and_above_the_body() {
        let mut problems: Vec<String> = Vec::new();
        for full in [false, true] {
            for dims in [(600u32, 200u32), (600, 338), (300, 150)] {
                for size in [(1280u32, 800u32), (1920, 1080), (2560, 1440)] {
                    let mut rt = rune::Runtime::new(
                        *profile_banner_image_state(full, dims),
                        |st: &AppState, _cx| {
                            el().w_full()
                                .h_full()
                                .children(profile_dialog_overlay(st, 1.0))
                        },
                        (size.0 as f32, size.1 as f32),
                        rune::Env::new(true, 1.0),
                    );
                    exo_kit::proof::as_window(&mut rt);
                    rt.frame(0.0);
                    rt.settle_all();
                    rt.frame(1.0 / 60.0);
                    rt.settle_all();
                    rt.frame(2.0 / 60.0);
                    rt.settle_all();
                    let (card, _) = rt.presented("dc-profile-card").expect("the profile card");
                    let (banner, _) = rt.presented("dc-pf-banner").expect("the banner");
                    let mut proof = exo_kit::proof::Proof::new();
                    let px = proof.render(&mut rt, size);
                    let at =
                        |x: f32, y: f32| exo_kit::proof::pixel(&px, size.0, x as u32, y as u32);
                    let magenta = |c: [u8; 4]| c[0] > 180 && c[2] > 180 && c[1] < 80;
                    if (banner[1] - card[1]).abs() > 1.0 {
                        problems.push(format!(
                            "banner not flush with the card top at {size:?} full={full}: banner {banner:?} card {card:?}"
                        ));
                    }
                    let r = RADIUS_RAISED.min(card[2].min(card[3]) * 0.5);
                    let near_edge = |x: f32, y: f32| {
                        let e = 0.0;
                        let (l, t) = (card[0] - e, card[1] - e);
                        let (right, b) = (card[0] + card[2] + e, card[1] + card[3] + e);
                        if x < l || x > right || y < t || y > b {
                            return false;
                        }
                        let cr = (r + e).min((right - l).min(b - t) * 0.5);
                        let qx = x - x.clamp(l + cr, right - cr);
                        let qy = y - y.clamp(t + cr, b - cr);
                        qx * qx + qy * qy <= cr * cr + 0.001
                    };
                    let mut bleed = Vec::new();
                    let mut y = (card[1] - 4.0) as u32;
                    while y <= (card[1] + card[3] + 4.0) as u32 {
                        let mut x = (card[0] - 4.0).max(0.0) as u32;
                        while x <= (card[0] + card[2] + 4.0) as u32 && x < size.0 {
                            if !near_edge(x as f32 + 0.5, y as f32 + 0.5)
                                && magenta(at(x as f32, y as f32))
                            {
                                bleed.push((x, y));
                                if bleed.len() > 8 {
                                    break;
                                }
                            }
                            x += 1;
                        }
                        y += 1;
                    }
                    if !bleed.is_empty() {
                        problems.push(format!(
                            "banner art outside the card at {size:?} {dims:?} full={full}: {bleed:?} card={card:?} banner={banner:?}"
                        ));
                    }
                    let bottom = banner[1] + banner[3];
                    for x in [
                        card[0] + 3.0,
                        card[0] + card[2] * 0.5,
                        card[0] + card[2] - 3.0,
                    ] {
                        if !magenta(at(x, bottom - 3.0)) {
                            problems.push(format!(
                                "banner bottom edge not square at {size:?} {dims:?} full={full}: ({x}, {}) = {:?}",
                                bottom - 3.0,
                                at(x, bottom - 3.0)
                            ));
                        }
                        if magenta(at(x, bottom + 3.0)) {
                            problems.push(format!(
                                "banner art paints over the body at {size:?} {dims:?} full={full}: ({x}, {}) = {:?}",
                                bottom + 3.0,
                                at(x, bottom + 3.0)
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            problems.is_empty(),
            "the banner image must stay inside the card: {problems:#?}"
        );
    }

    fn demo_discord_base() -> Box<AppState> {
        let mut s = Box::new(AppState::with_demo_games());
        s.room = Room::Discord;
        s.discord.status.signed_in = true;
        s.discord.loaded = true;
        s.discord.home.me = Some(DiscordMe {
            id: "me-1".into(),
            name: "Alex".into(),
            status: Some("online".into()),
            ..Default::default()
        });
        s.discord.place = DiscordPlace::Servers;
        s.discord.active_guild_id = Some("g-demo".into());
        s.discord.active_channel_id = Some("ch-general".into());
        s.discord.home.guilds = vec![DiscordGuild {
            id: "g-demo".into(),
            name: "Exo Squad".into(),
            ..Default::default()
        }];
        s.discord.home.dms = vec![DiscordDm {
            id: "dm-1".into(),
            name: "Kira".into(),
            status: Some("online".into()),
            ..Default::default()
        }];
        s.discord.friends = vec![
            DiscordFriend {
                id: "u-kira".into(),
                name: "Kira".into(),
                username: Some("kira".into()),
                kind: "friend".into(),
                status: "online".into(),
                ..Default::default()
            },
            DiscordFriend {
                id: "u-soren".into(),
                name: "Soren".into(),
                username: Some("soren".into()),
                kind: "friend".into(),
                status: "idle".into(),
                ..Default::default()
            },
            DiscordFriend {
                id: "u-nova".into(),
                name: "Nova".into(),
                username: Some("nova".into()),
                kind: "friend".into(),
                status: "dnd".into(),
                ..Default::default()
            },
        ];
        s.discord.channels_by_guild.insert(
            "g-demo".into(),
            DiscordChannels {
                moderation: Some(DiscordModeration {
                    owner: true,
                    manage_guild: true,
                    manage_channels: true,
                    manage_roles: true,
                    ..Default::default()
                }),
                channels: vec![
                    DiscordChannel {
                        id: "ch-general".into(),
                        name: "general".into(),
                        kind: "text".into(),
                        channel_type: 0,
                        topic: Some("Synthetic demo channel for UI layout verification.".into()),
                        ..Default::default()
                    },
                    DiscordChannel {
                        id: "ch-voice".into(),
                        name: "Squad Voice".into(),
                        kind: "voice".into(),
                        channel_type: 2,
                        members: Some(vec![
                            DiscordVoiceMember {
                                id: "me-1".into(),
                                name: "Alex".into(),
                                ..Default::default()
                            },
                            DiscordVoiceMember {
                                id: "u-kira".into(),
                                name: "Kira".into(),
                                ..Default::default()
                            },
                            DiscordVoiceMember {
                                id: "u-soren".into(),
                                name: "Soren".into(),
                                mute: true,
                                ..Default::default()
                            },
                        ]),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        );
        s.discord.chat.messages_by_channel.insert(
            "ch-general".into(),
            vec![DiscordMessage {
                id: "m-1".into(),
                channel_id: "ch-general".into(),
                content: "Ready for tonight's co-op run? Join Squad Voice whenever you're set."
                    .into(),
                timestamp: "2026-11-28T18:10:00Z".into(),
                author: DiscordUser {
                    id: "u-kira".into(),
                    username: "kira".into(),
                    global_name: Some("Kira".into()),
                    ..Default::default()
                },
                reactions: vec![DiscordReaction {
                    emoji: DiscordReactionEmoji {
                        id: None,
                        name: Some("🔥".into()),
                        animated: false,
                    },
                    count: 3,
                    me: true,
                    ..Default::default()
                }],
                ..Default::default()
            }],
        );
        s
    }

    /// The owner's rule: it works at any resolution. The whole Discord window at every shape,
    /// with a watched stream, first without and then with the channel chat open: nothing leaves
    /// the window, no text is cut without its own ellipsis, panes do not sit on each other, and
    /// the picture is most of the stage it is given.
    #[test]
    fn the_discord_window_holds_at_every_resolution() {
        for &(label, w, h, dpi) in crate::discord_voice::STAGE_SHAPES {
            for chat_open in [false, true] {
                let mut state = demo_discord_base();
                state.discord.active_channel_id = Some("ch-voice".into());
                state.discord.voice.state = "connected".into();
                state.discord.voice.guild_id = Some("g-demo".into());
                state.discord.voice.channel_id = Some("ch-voice".into());
                state.discord.voice_ui.show_voice_chat = chat_open;
                state.discord.voice_ui.watching_stream = Some("u-kira".into());
                state.discord.voice_ui.stream_phase =
                    crate::discord_voice_state::StreamPhase::Playing;
                state.chrome.top_bar_width = w;
                state.chrome.window_height = h;
                let mut rt = rune::Runtime::new(
                    *state,
                    crate::shell::view,
                    (w, h),
                    rune::Env::new(true, dpi),
                );
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                rt.frame(2.0 / 60.0);
                rt.settle_all();
                let label = format!("{label} chat={chat_open}");
                let window = [0.0, 0.0, w, h];
                let named = |key: &str| {
                    rt.elements()
                        .into_iter()
                        .find(|e| e.key.as_deref() == Some(key))
                        .map(|e| e.rect)
                };

                for e in rt.elements() {
                    if e.exiting || e.scrolling || e.virtual_extent {
                        continue;
                    }
                    let [x, y, ew, eh] = e.rect;
                    assert!(
                        x >= -0.5
                            && y >= -0.5
                            && x + ew <= window[2] + 0.5
                            && y + eh <= window[3] + 0.5,
                        "{label}: {} '{}' leaves the {window:?} window: {:?}",
                        e.role,
                        e.key.as_deref().unwrap_or(&e.path),
                        e.rect
                    );
                    // An ellipsis is a horizontal cut; a line box may sit a pixel inside a
                    // padded row without a glyph being lost.
                    if e.role == "text"
                        && ((e.visible[0] - e.rect[0]).abs() >= 1.0
                            || (e.visible[2] - e.rect[2]).abs() >= 1.0)
                    {
                        panic!(
                            "{label}: text {:?} is clipped without an ellipsis: visible {:?} of {:?}",
                            e.text.as_deref().unwrap_or(""),
                            e.visible,
                            e.rect
                        );
                    }
                }

                let pane = named("dc-voice-stage").unwrap_or_else(|| panic!("{label}: pane"));
                let theatre =
                    named("dc-stream-theater").unwrap_or_else(|| panic!("{label}: theatre"));
                let picture =
                    named("dc-stream-surface").unwrap_or_else(|| panic!("{label}: picture"));
                let limiting = theatre[3].min(theatre[2] * 9.0 / 16.0);
                let overlay = crate::discord_voice::voice_chat_is_overlay(&rt.state);
                if chat_open {
                    let chat =
                        named("dc-voice-chat-pane").unwrap_or_else(|| panic!("{label}: chat"));
                    if overlay {
                        let sheet = named("dc-voice-chat-sheet")
                            .unwrap_or_else(|| panic!("{label}: sheet"));
                        if sheet[2] >= pane[2] - 1.0 {
                            assert!(
                                sheet[2] >= pane[2] - 1.0 && sheet[3] >= pane[3] - 1.0,
                                "{label}: with no room beside it the chat is the pane: {sheet:?} of {pane:?}"
                            );
                        } else {
                            assert!(
                                sheet[0] >= pane[0] - 0.5
                                    && sheet[0] + sheet[2] <= pane[0] + pane[2] + 0.5,
                                "{label}: the chat lies over the stage, inside the pane: {sheet:?} of {pane:?}"
                            );
                        }
                    } else {
                        assert!(
                            chat[0] >= pane[0] + pane[2] - 0.5,
                            "{label}: the chat sits beside the stage, never on it: {chat:?} of {pane:?}"
                        );
                        assert!(
                            theatre[0] + theatre[2] <= chat[0] + 0.5,
                            "{label}: the picture ends where the chat begins: {theatre:?} {chat:?}"
                        );
                        assert!(
                            picture[3] >= 0.80 * limiting - 1.0,
                            "{label}: the picture is most of the stage the chat leaves: {picture:?} of {theatre:?}"
                        );
                    }
                } else {
                    assert!(
                        picture[3] >= 0.80 * limiting - 1.0,
                        "{label}: the picture is the largest 16:9 rect the stage takes: {picture:?} of {theatre:?}"
                    );
                }
                if picture != [0.0, 0.0, 0.0, 0.0] {
                    assert!(
                        (picture[2] / picture[3] - 16.0 / 9.0).abs() < 0.02,
                        "{label}: the picture keeps the stream's shape: {picture:?}"
                    );
                    assert!(
                        picture[2] <= theatre[2] + 1.0 && picture[3] <= theatre[3] + 1.0,
                        "{label}: the picture stays inside its theatre: {picture:?} of {theatre:?}"
                    );
                }
            }
        }
    }
    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_discord_phase_b_proof() {
        use rune::render::{Gpu, Offscreen};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let dpi = std::cell::Cell::new(1.0_f32);
        let mut capture = |name: String, (w, h): (u32, u32), setup: &dyn Fn(&mut AppState)| {
            let mut state = demo_discord_base();
            setup(&mut state);
            let logical = (w as f32 / dpi.get(), h as f32 / dpi.get());
            state.chrome.top_bar_width = logical.0;
            state.chrome.window_height = logical.1;
            let mut rt = rune::Runtime::with_text(
                *state,
                crate::shell::view,
                logical,
                rune::Env::new(true, dpi.get()),
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES),
            );
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            for i in 3..=4 {
                rt.frame(i as f64 / 60.0);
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
            image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                .expect("save proof png");
        };

        let setup_voice = |s: &mut AppState| {
            s.discord.active_channel_id = Some("ch-voice".into());
            s.discord.voice.state = "connected".into();
            s.discord.voice.guild_id = Some("g-demo".into());
            s.discord.voice.channel_id = Some("ch-voice".into());
            s.discord.speaking.insert("u-kira".into());
            s.discord.voice_ui.show_voice_chat = true;
            s.discord.voice_ui.watching_stream = None;
            s.discord.voice_ui.stream_phase = crate::discord_voice_state::StreamPhase::Off;
        };
        // The watched stream's states, for the stage's own proof shots.
        let watch_stream = |s: &mut AppState, phase: crate::discord_voice_state::StreamPhase| {
            s.discord.active_channel_id = Some("ch-voice".into());
            s.discord.voice.state = "connected".into();
            s.discord.voice.guild_id = Some("g-demo".into());
            s.discord.voice.channel_id = Some("ch-voice".into());
            s.discord.speaking.insert("u-kira".into());
            s.discord.voice_ui.show_voice_chat = false;
            s.discord.voice_ui.watching_stream = Some("u-kira".into());
            s.discord.voice_ui.stream_phase = phase;
            s.discord.voice_ui.fullscreen_stream = false;
            s.discord.voice_ui.stream_overlay = false;
        };

        for size in [(1920u32, 1080u32), (1280u32, 800u32), (2560u32, 1440u32)] {
            capture(
                format!("voice-stage-split-{}x{}.png", size.0, size.1),
                size,
                &setup_voice,
            );
            capture(
                format!("profile-image-popout-{}x{}.png", size.0, size.1),
                size,
                &|prof| fill_banner_profile_image(prof, false, (600, 338), [255, 0, 255]),
            );
            capture(
                format!("profile-image-full-{}x{}.png", size.0, size.1),
                size,
                &|prof| fill_banner_profile_image(prof, true, (600, 338), [255, 0, 255]),
            );
            capture(
                format!("voice-stage-call-{}x{}.png", size.0, size.1),
                size,
                &|call| {
                    setup_voice(call);
                    call.discord.voice_ui.show_voice_chat = false;
                },
            );
            capture(
                format!("voice-stage-connecting-{}x{}.png", size.0, size.1),
                size,
                &|connecting| {
                    watch_stream(
                        connecting,
                        crate::discord_voice_state::StreamPhase::Connecting,
                    )
                },
            );
            capture(
                format!("voice-stage-playing-{}x{}.png", size.0, size.1),
                size,
                &|playing| watch_stream(playing, crate::discord_voice_state::StreamPhase::Playing),
            );
            capture(
                format!("voice-stage-overlay-{}x{}.png", size.0, size.1),
                size,
                &|overlay| {
                    watch_stream(overlay, crate::discord_voice_state::StreamPhase::Playing);
                    overlay.discord.voice_ui.stream_overlay = true;
                },
            );
            capture(
                format!("voice-stage-stopped-{}x{}.png", size.0, size.1),
                size,
                &|stopped| {
                    watch_stream(
                        stopped,
                        crate::discord_voice_state::StreamPhase::Failed(
                            "Discord closed this stream. Try again.".into(),
                        ),
                    )
                },
            );
            capture(
                format!("voice-stage-chat-{}x{}.png", size.0, size.1),
                size,
                &|chat| {
                    watch_stream(chat, crate::discord_voice_state::StreamPhase::Playing);
                    chat.discord.voice_ui.show_voice_chat = true;
                },
            );
            capture(
                format!("voice-stage-fullscreen-{}x{}.png", size.0, size.1),
                size,
                &|full| {
                    watch_stream(full, crate::discord_voice_state::StreamPhase::Playing);
                    full.discord.voice_ui.fullscreen_stream = true;
                    full.discord.voice_ui.stream_overlay = true;
                },
            );
            capture(
                format!("profile-popout-banner-{}x{}.png", size.0, size.1),
                size,
                &|prof| fill_banner_profile(prof, false),
            );
            capture(
                format!("profile-full-banner-{}x{}.png", size.0, size.1),
                size,
                &|prof| fill_banner_profile(prof, true),
            );
            capture(
                format!("golive-sources-{}x{}.png", size.0, size.1),
                size,
                &|gl| {
                    setup_voice(gl);
                    gl.discord.voice_ui.panel = VoicePanel::GoLive;
                    gl.discord.voice_ui.golive_tab = GoLiveTab::Applications;
                    gl.discord.voice_ui.golive_sources = vec![
                        GoLiveSource {
                            id: "win:1".into(),
                            kind: "window".into(),
                            title: "Starfield — Demo Window".into(),
                            app: Some("Starfield".into()),
                            ..Default::default()
                        },
                        GoLiveSource {
                            id: "win:2".into(),
                            kind: "window".into(),
                            title: "Code Editor".into(),
                            app: Some("Editor".into()),
                            ..Default::default()
                        },
                        GoLiveSource {
                            id: "scr:1".into(),
                            kind: "screen".into(),
                            title: "Primary Monitor".into(),
                            width: 2560,
                            height: 1440,
                            hz: 144,
                            primary: true,
                            ..Default::default()
                        },
                    ];
                },
            );
        }

        // "It needs to work at any resolution": the stage at every window the owner named, and
        // at 125% and 150% on a 1920x1080 screen.
        let stage_shapes: &[(&str, u32, u32, f32)] = &[
            ("min-640x400", 640, 400, 1.0),
            ("1280x720", 1280, 720, 1.0),
            ("1366x768", 1366, 768, 1.0),
            ("1600x900", 1600, 900, 1.0),
            ("1920x1080", 1920, 1080, 1.0),
            ("2560x1440", 2560, 1440, 1.0),
            ("3440x1440", 3440, 1440, 1.0),
            ("3840x2160", 3840, 2160, 1.0),
            ("900x1400", 900, 1400, 1.0),
            ("1536x864-at-125", 1536, 864, 1.25),
            ("1280x720-at-150", 1280, 720, 1.5),
        ];
        for &(tag, w, h, sc) in stage_shapes {
            dpi.set(sc);
            capture(
                format!("voice-stage-res-playing-{tag}.png"),
                (w, h),
                &|playing| watch_stream(playing, crate::discord_voice_state::StreamPhase::Playing),
            );
            capture(
                format!("voice-stage-res-connecting-{tag}.png"),
                (w, h),
                &|connecting| {
                    watch_stream(
                        connecting,
                        crate::discord_voice_state::StreamPhase::Connecting,
                    )
                },
            );
            capture(format!("voice-stage-res-chat-{tag}.png"), (w, h), &|chat| {
                watch_stream(chat, crate::discord_voice_state::StreamPhase::Playing);
                chat.discord.voice_ui.show_voice_chat = true;
            });
        }
        dpi.set(1.0);

        let sz = (1280u32, 800u32);

        capture("golive-step2-1280x800.png".into(), sz, &|gl2| {
            setup_voice(gl2);
            gl2.discord.voice_ui.panel = VoicePanel::GoLive;
            gl2.discord.voice_ui.golive_step_chosen = Some(GoLiveSource {
                id: "win:1".into(),
                kind: "window".into(),
                title: "Starfield — Demo Window".into(),
                app: Some("Starfield".into()),
                ..Default::default()
            });
        });

        capture("soundboard-1280x800.png".into(), sz, &|sb| {
            setup_voice(sb);
            sb.discord.voice_ui.panel = VoicePanel::Soundboard;
            sb.discord.voice_ui.soundboard_defaults = vec![
                DiscordSoundItem {
                    sound_id: "s1".into(),
                    name: "Airhorn".into(),
                    emoji_name: Some("📯".into()),
                    available: Some(true),
                    ..Default::default()
                },
                DiscordSoundItem {
                    sound_id: "s2".into(),
                    name: "Golf Clap".into(),
                    emoji_name: Some("👏".into()),
                    available: Some(true),
                    ..Default::default()
                },
                DiscordSoundItem {
                    sound_id: "s3".into(),
                    name: "Locked Sound".into(),
                    emoji_name: Some("🔒".into()),
                    available: Some(false),
                    ..Default::default()
                },
            ];
        });

        capture("audio-popover-1280x800.png".into(), sz, &|aud| {
            setup_voice(aud);
            aud.discord.voice_ui.panel = VoicePanel::Audio;
            aud.discord.voice_ui.audio = Some(DiscordAudioReply {
                inputs: vec![DiscordAudioDevice {
                    id: "mic1".into(),
                    name: "Studio USB Microphone".into(),
                }],
                outputs: vec![DiscordAudioDevice {
                    id: "out1".into(),
                    name: "Headphones (DAC)".into(),
                }],
                input: Some("mic1".into()),
                output: Some("out1".into()),
                input_volume: 100.0,
                output_volume: 100.0,
                soundboard_volume: 75.0,
                ..Default::default()
            });
        });

        capture("incoming-call-1280x800.png".into(), sz, &|ring| {
            ring.discord.voice_ui.ringing_channel_id = Some("dm-1".into());
        });

        capture("create-dm-1280x800.png".into(), sz, &|cdm| {
            cdm.discord.chat.create_dm = Some(CreateDmState {
                query: TextEdit::default(),
                picked: vec!["u-kira".into()],
                busy: false,
                error: None,
            });
        });

        capture("poll-creator-1280x800.png".into(), sz, &|poll| {
            poll.discord.chat.poll_creator = Some(PollCreatorState {
                channel_id: "ch-general".into(),
                question: TextEdit::new("Which map next?"),
                answers: vec![TextEdit::new("Canyon"), TextEdit::new("Outpost")],
                hours: 24,
                allow_multiselect: false,
                busy: false,
                error: None,
            });
        });

        capture("invite-dialog-1280x800.png".into(), sz, &|inv| {
            inv.discord.chat.invite_dialog = Some(InviteDialogState {
                guild_name: "Exo Squad".into(),
                channel_id: "ch-general".into(),
                channel_name: Some("general".into()),
                url: Some("https://discord.gg/demo-invite".into()),
                max_age: 604_800,
                max_uses: 0,
                temporary: false,
                editing: false,
                query: TextEdit::default(),
                sent_to: Default::default(),
                busy: false,
                copied: false,
                error: None,
            });
        });

        capture("forward-dialog-1280x800.png".into(), sz, &|fwd| {
            fwd.discord.chat.forward_dialog = Some(ForwardDialogState {
                source_channel_id: "ch-general".into(),
                source_message_id: "m-1".into(),
                query: TextEdit::default(),
                picked: vec!["dm-1".into()],
                note: TextEdit::new("See you in voice!"),
                busy: false,
                error: None,
            });
        });

        capture("profile-role-picker-1280x800.png".into(), sz, &|prof| {
            prof.discord.chat.profile_dialog = Some(ProfileDialogState {
                user_id: "u-kira".into(),
                guild_id: Some("g-demo".into()),
                full: true,
                tab: ProfileTab::About,
                fallback_name: "Kira".into(),
                fallback_username: "kira".into(),
                fallback_avatar: None,
                profile: None,
                extras: None,
                note: TextEdit::new("Co-op teammate"),
                saved_note: "Co-op teammate".into(),
                note_error: None,
                mutual_friends: None,
                role_person: Some(DiscordRolePerson {
                    ok: true,
                    known: true,
                    roles: vec!["r1".into()],
                    choices: vec![
                        DiscordRoleChoice {
                            id: "r1".into(),
                            name: "Squad Lead".into(),
                            color: Some("#5865F2".into()),
                            assignable: true,
                        },
                        DiscordRoleChoice {
                            id: "r2".into(),
                            name: "Navigator".into(),
                            color: Some("#22C55E".into()),
                            assignable: true,
                        },
                    ],
                    can: DiscordRolePersonCan { roles: true },
                }),
                role_picker_open: true,
                role_query: TextEdit::default(),
                role_busy: false,
                role_error: None,
                loading: false,
                error: None,
            });
        });

        capture("expression-picker-1280x800.png".into(), sz, &|exp| {
            exp.discord.chat.picker.open_for_composer = true;
        });

        capture("reactions-dialog-1280x800.png".into(), sz, &|react| {
            react.discord.chat.reactors_dialog = Some(ReactorsDialogState {
                channel_id: "ch-general".into(),
                message_id: "m-1".into(),
                selected_key: "🔥".into(),
                selected_burst: false,
                users: vec![
                    DiscordUser {
                        id: "u-kira".into(),
                        username: "kira".into(),
                        global_name: Some("Kira".into()),
                        ..Default::default()
                    },
                    DiscordUser {
                        id: "u-soren".into(),
                        username: "soren".into(),
                        global_name: Some("Soren".into()),
                        ..Default::default()
                    },
                ],
                can_remove: true,
                loading: false,
                has_more: false,
                error: None,
            });
        });

        capture("app-modal-1280x800.png".into(), sz, &|appm| {
            let mut text_values = HashMap::new();
            text_values.insert("summary".into(), TextEdit::new("Friday night raid"));
            appm.discord.chat.apps.active_modal = Some(ActiveAppModal {
                modal: DiscordAppModal {
                    id: "m1".into(),
                    channel_id: "ch-general".into(),
                    custom_id: "event-modal".into(),
                    title: "Create match lobby".into(),
                    components: vec![DiscordAppComponent {
                        kind: 1,
                        components: vec![DiscordAppComponent {
                            kind: 4,
                            custom_id: Some("summary".into()),
                            label: Some("Match title".into()),
                            placeholder: Some("Enter title".into()),
                            style: Some(1),
                            required: Some(true),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                text_values,
                choice_values: HashMap::new(),
                bool_values: HashMap::new(),
                busy: false,
                error: None,
            });
        });

        capture("search-drawer-1280x800.png".into(), sz, &|srch| {
            srch.discord.chat.drawer = ChatDrawer::Search;
            srch.discord.chat.search.show_filters = true;
        });

        capture("pins-drawer-1280x800.png".into(), sz, &|pins| {
            pins.discord.chat.drawer = ChatDrawer::Pins;
            pins.discord.chat.pins = pins
                .discord
                .chat
                .messages_by_channel
                .get("ch-general")
                .cloned()
                .unwrap_or_default();
        });

        capture("inbox-panel-1280x800.png".into(), sz, &|inbox| {
            inbox.discord.inbox_open = true;
            inbox.discord.chat.inbox.tab = InboxTab::ForYou;
        });

        capture("admin-channel-settings-1280x800.png".into(), sz, &|chset| {
            chset.discord.admin.channel_settings_id = Some("ch-general".into());
            chset.discord.admin.channel_settings_tab = ChannelSettingsTab::Overview;
            chset.discord.admin.ch_name = TextEdit::new("general");
            chset.discord.admin.ch_topic = TextEdit::new("Daily chat and squad planning.");
            chset.discord.admin.ch_delete_confirm = true;
        });

        capture("admin-server-settings-1280x800.png".into(), sz, &|srvset| {
            srvset.discord.admin.server_settings_guild_id = Some("g-demo".into());
            srvset.discord.admin.server_settings_name = "Exo Squad".into();
            srvset.discord.admin.server_settings_section = ServerSection::Profile;
            srvset.discord.admin.srv_name = TextEdit::new("Exo Squad");
            srvset.discord.admin.srv_desc = TextEdit::new("Co-op community server.");
            srvset.discord.admin.srv_delete_confirm = true;
        });

        capture("admin-server-privacy-1280x800.png".into(), sz, &|privm| {
            privm.discord.admin.server_privacy_guild = Some("g-demo".into());
        });

        capture("admin-events-1280x800.png".into(), sz, &|evs| {
            evs.discord.admin.events_open = true;
            evs.discord.admin.events_guild_id = Some("g-demo".into());
            evs.discord.admin.events_list = vec![DiscordEventEntry {
                event: DiscordEvent {
                    id: "ev-1".into(),
                    name: "Weekend Tournament".into(),
                    description: Some("Friendly 4v4 bracket.".into()),
                    scheduled_start_time: "2026-11-29T20:00:00Z".into(),
                    status: 1,
                    user_count: Some(12),
                    ..Default::default()
                },
                interested: true,
            }];
        });

        capture("admin-forum-new-post-1280x800.png".into(), sz, &|fnew| {
            fnew.discord.admin.forum_new_post_open = true;
            fnew.discord.admin.forum_post_title = TextEdit::new("Patch notes discussion");
            fnew.discord.admin.forum_post_body =
                TextEdit::new("Share your favorite balance changes here.");
        });

        capture("discord-settings-voice-1280x800.png".into(), sz, &|dset| {
            dset.discord.settings_open = true;
            dset.discord.settings_page = DiscordSettingsPage::Voice;
            dset.discord.settings_ext.mic_test_active = true;
            dset.discord.settings_ext.mic_meter_width = 240.0;
            dset.handle_discord_mic_level(exo_rpc::DiscordMicLevel {
                after: -18.0,
                voiced: true,
                ..Default::default()
            });
        });

        capture("custom-status-1280x800.png".into(), sz, &|cstat| {
            cstat.discord.custom_status_open = true;
            cstat.discord.custom_status_input = TextEdit::new("In a co-op lobby");
        });
    }
}
