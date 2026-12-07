use crate::discord::DcFocus;
use crate::discord::{avatar_box, avatar_box_decorated, format_snowflake_date};
use crate::discord_chat_state::{ProfileDialogState, ProfileTab};
use crate::discord_state::DiscordSettingsPage;
use crate::state::{AppState, ContextMenuTarget};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    Btn, FG, IconBtn, MOTION_IN, MOTION_OUT, RADIUS_PILL, RADIUS_SMALL, ROW_PRESS_SCALE, TOP_BAR_H,
    bad, fg_secondary, fg_tertiary, hex, hover_fill, icon_check, icon_close, icon_external,
    icon_link, icon_more_horiz, icon_play, icon_user_plus, on_art_fill, placeholder_fill,
    pressed_fill, type_body, type_control, type_detail, type_label, type_row_title, type_title,
};
use exo_rpc::discord_types::DiscordLook;
use exo_rpc::{DiscordConnection, DiscordProfile, DiscordUser};
use rune::{
    Color, Cursor, El, ScrollSpec, SurfaceFit, TextStyle, Tx, col, edit_access, el, row, text,
    text_input,
};

pub(crate) const PF_FULL_W: f32 = 962.0;
const PF_FULL_H: f32 = 800.0;
const PF_FULL_RADIUS: f32 = 16.0;
const PF_LEFT_X: f32 = 65.0;
const PF_TOP: f32 = 48.0;
const PF_LEFT_W: f32 = 368.0;
const PF_LEFT_H: f32 = 704.0;
const PF_BANNER_H: f32 = 140.0;
const PF_AVATAR: f32 = 120.0;
const PF_AVATAR_TOP: f32 = 81.0;
const PF_INSET: f32 = 16.0;
const PF_BODY_TOP: f32 = 221.0;
const PF_RIGHT_X: f32 = 481.0;
const PF_TAB_TOP: f32 = 69.0;
const PF_TAB_H: f32 = 30.0;
const PF_PANE_W: f32 = 448.0;
const PF_PANE_H: f32 = 688.0;
const PF_CTL_H: f32 = 32.0;
const PF_BADGE: f32 = 22.0;
const PF_BADGES_SHOWN: usize = 6;
pub(crate) const PF_SIDE_RADIUS: f32 = 12.0;
const PF_SIDE_W: f32 = 300.0;
const PF_SIDE_PANEL_W: f32 = 320.0;
const PF_SIDE_PANEL_PAD: f32 = 10.0;
pub(crate) const PF_SIDE_BANNER: f32 = 146.0;
const PF_SIDE_AVATAR: f32 = 80.0;
const PF_SIDE_AVATAR_TOP: f32 = 56.0;
const PF_SIDE_BODY_TOP: f32 = 152.0;
const PF_SIDE_INSET: f32 = 16.0;

fn card_fill() -> Color {
    hex(0x0a0a0c, 1.0)
}

fn pane_fill() -> Color {
    hex(0x08080a, 1.0)
}

fn clear() -> Color {
    hex(0x000000, 0.0)
}

fn type_full_name() -> TextStyle {
    TextStyle {
        size: 24.0,
        ..type_title()
    }
}

fn type_side_name() -> TextStyle {
    TextStyle {
        size: 20.0,
        ..type_title()
    }
}

fn neutral_banner_top() -> Color {
    hex(0x0d0d0e, 1.0)
}

fn neutral_banner_bottom() -> Color {
    hex(0x050506, 1.0)
}

pub(crate) fn display_name(dlg: &ProfileDialogState) -> String {
    dlg.profile
        .as_ref()
        .and_then(|p| {
            p.guild_member
                .as_ref()
                .and_then(|gm| gm.nick.clone())
                .or_else(|| p.user.global_name.clone())
                .filter(|n| !n.is_empty())
        })
        .unwrap_or_else(|| dlg.fallback_name.clone())
}

pub(crate) fn username(dlg: &ProfileDialogState) -> String {
    dlg.profile
        .as_ref()
        .map(|p| p.user.username.clone())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| dlg.fallback_username.clone())
}

pub(crate) fn avatar_url(dlg: &ProfileDialogState) -> Option<String> {
    dlg.profile
        .as_ref()
        .and_then(|p| {
            p.user.avatar.as_deref().map(|hash| {
                format!(
                    "https://cdn.discordapp.com/avatars/{}/{hash}.webp?size=240&quality=lossless",
                    p.user.id
                )
            })
        })
        .or_else(|| dlg.fallback_avatar.clone())
}

fn pronouns(dlg: &ProfileDialogState) -> Option<String> {
    dlg.profile.as_ref().and_then(|p| {
        p.guild_member_profile
            .as_ref()
            .and_then(|g| g.pronouns.clone())
            .or_else(|| p.user_profile.as_ref().and_then(|u| u.pronouns.clone()))
            .filter(|s| !s.is_empty())
    })
}

pub(crate) fn bio(dlg: &ProfileDialogState) -> Option<String> {
    dlg.profile.as_ref().and_then(|p| {
        p.guild_member_profile
            .as_ref()
            .and_then(|g| g.bio.clone())
            .or_else(|| p.guild_member.as_ref().and_then(|g| g.bio.clone()))
            .or_else(|| p.user_profile.as_ref().and_then(|u| u.bio.clone()))
            .or_else(|| p.user.bio.clone())
            .filter(|s| !s.is_empty())
    })
}

fn banner_url(dlg: &ProfileDialogState) -> Option<String> {
    let p = dlg.profile.as_ref()?;
    let hash = p
        .user_profile
        .as_ref()
        .and_then(|u| u.banner.as_deref())
        .or(p.user.banner.as_deref())
        .filter(|b| !b.is_empty())?;
    if hash.starts_with("http") {
        return Some(hash.to_string());
    }
    Some(format!(
        "https://cdn.discordapp.com/banners/{}/{hash}.webp?size=600",
        p.user.id
    ))
}

fn theme_colors(dlg: &ProfileDialogState) -> Option<(Color, Color)> {
    let colors = dlg
        .profile
        .as_ref()
        .and_then(|p| p.user_profile.as_ref())
        .and_then(|u| u.theme_colors.as_ref())
        .filter(|c| !c.is_empty())?;
    let primary = *colors.first()?;
    let accent = *colors.get(1).unwrap_or(&primary);
    Some((hex(primary, 1.0), hex(accent, 1.0)))
}

fn tint_color(dlg: &ProfileDialogState) -> Option<Color> {
    let p = dlg.profile.as_ref()?;
    if let Some(rgb) = p
        .user_profile
        .as_ref()
        .and_then(|u| u.accent_color)
        .or(p.user.accent_color)
        .filter(|&c| c != 0)
    {
        return Some(hex(rgb, 1.0));
    }
    p.user
        .banner_color
        .as_deref()
        .and_then(crate::discord_threads::parse_hex_color)
}

pub(crate) fn subject_look(s: &AppState, dlg: &ProfileDialogState) -> Option<DiscordLook> {
    if let Some(look) = dlg.profile.as_ref().and_then(|p| p.user.look()) {
        return Some(look);
    }
    let uid = dlg.user_id.as_str();
    if let Some(member) = dlg
        .guild_id
        .as_deref()
        .and_then(|gid| s.discord.members_by_guild.get(gid))
        .and_then(|list| {
            list.items.iter().find_map(|item| match item {
                Some(exo_rpc::DiscordMemberItem::Member(m)) if m.id == uid => Some(m.clone()),
                _ => None,
            })
        })
    {
        return member.look.map(|b| *b);
    }
    if let Some(dm) = s
        .discord
        .home
        .dms
        .iter()
        .find(|d| d.user_id.as_deref() == Some(uid))
    {
        return dm.look.clone();
    }
    s.discord
        .friends
        .iter()
        .find(|f| f.id == uid)
        .and_then(|f| f.look.clone())
}

fn status_of(dlg: &ProfileDialogState) -> Option<String> {
    dlg.extras
        .as_ref()
        .and_then(|e| e.presence.as_ref())
        .map(|p| p.status.clone())
        .filter(|s| !s.is_empty())
}

fn activity_line(dlg: &ProfileDialogState) -> Option<String> {
    dlg.extras
        .as_ref()
        .and_then(|e| e.presence.as_ref())
        .filter(|p| p.activity_type != Some(4))
        .and_then(|p| p.activity.clone())
        .filter(|t| !t.is_empty())
}

pub(crate) fn relationship(dlg: &ProfileDialogState) -> i32 {
    dlg.extras
        .as_ref()
        .and_then(|e| e.relationship)
        .unwrap_or(0)
}

fn is_self(s: &AppState, user_id: &str) -> bool {
    s.discord.home.me.as_ref().map(|m| m.id.as_str()) == Some(user_id)
}

#[allow(clippy::too_many_arguments)]
fn decorated_avatar(
    s: &AppState,
    url: Option<&str>,
    look: Option<&DiscordLook>,
    name: &str,
    size: f32,
    status: Option<&str>,
    ring: Color,
    scale: f32,
) -> El {
    avatar_box_decorated(s, url, look, name, size, size * 0.5, status, ring, scale)
}

fn banner_pane(
    s: &AppState,
    url: Option<&str>,
    theme: Option<(Color, Color)>,
    tint: Option<Color>,
    w: f32,
    h: f32,
    scale: f32,
) -> El {
    let mut pane = el().w_full().h(h).fill(neutral_banner_top());
    if let Some(img) = url.and_then(|u| s.remote_image_sized(u, w, scale)) {
        pane = pane.pixels_fit(img.pixels(), SurfaceFit::Fill);
    } else if let Some((primary, accent)) = theme {
        pane = pane.linear_gradient(std::f32::consts::PI, [(0.0, primary), (1.0, accent)]);
    } else if let Some(color) = tint {
        pane = pane.linear_gradient(
            std::f32::consts::PI,
            [(0.0, color.mix(Color::WHITE, 0.08)), (1.0, color)],
        );
    } else {
        pane = pane.linear_gradient(
            std::f32::consts::PI,
            [(0.0, neutral_banner_top()), (1.0, neutral_banner_bottom())],
        );
    }
    pane
}

fn badge_pill(s: &AppState, profile: &DiscordProfile, scale: f32) -> Option<El> {
    let badges: Vec<_> = profile
        .badges
        .iter()
        .chain(profile.guild_badges.iter())
        .collect();
    if badges.is_empty() {
        return None;
    }
    let mut pill = row()
        .key("dc-pf-badges")
        .role("list")
        .label("Badges")
        .h(PF_BADGE + 4.0)
        .px(5.0)
        .gap(3.0)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(placeholder_fill());
    let mut shown = 0usize;
    for b in badges.iter().take(PF_BADGES_SHOWN) {
        let url = if b.icon.starts_with("http") {
            b.icon.clone()
        } else {
            format!("https://cdn.discordapp.com/badge-icons/{}.png", b.icon)
        };
        if let Some(img) = s.remote_image_sized(&url, PF_BADGE * 2.0, scale) {
            shown += 1;
            pill = pill.child(
                el().size(PF_BADGE, PF_BADGE)
                    .label(b.description.clone())
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        }
    }
    if shown == 0 {
        return None;
    }
    if badges.len() > PF_BADGES_SHOWN {
        pill = pill.child(
            text(format!("+{}", badges.len() - PF_BADGES_SHOWN))
                .font(type_label())
                .color(fg_secondary()),
        );
    }
    Some(pill)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn iso_date(raw: &str) -> Option<String> {
    let date = raw.split(['T', ' ']).next()?;
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    let name = MONTHS.get(month.checked_sub(1)? as usize)?;
    Some(format!("{name} {day}, {year}"))
}

fn ms_date(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let name = MONTHS
        .get((m as usize).saturating_sub(1).min(11))
        .copied()
        .unwrap_or("Jan");
    format!("{name} {d}, {year}")
}

fn connection_icon(service: &str, size: f32) -> El {
    let glyph = if service.eq_ignore_ascii_case("spotify") {
        icon_play(size * 0.55, FG)
    } else {
        icon_link(size * 0.55, FG)
    };
    el().size(size, size)
        .radius(RADIUS_SMALL)
        .fill(placeholder_fill())
        .center()
        .child(glyph)
}

fn connection_row(acc: &DiscordConnection) -> El {
    let mut detail = col().grow(1.0).min_w(0.0).gap(1.0).child(
        row()
            .gap(4.0)
            .center_y()
            .child(
                text(acc.name.clone())
                    .font(type_detail())
                    .color(FG)
                    .truncate(),
            )
            .child(if acc.verified {
                icon_check(12.0, FG)
            } else {
                icon_external(12.0, fg_secondary())
            }),
    );
    if let Some(date) = acc.created_at.as_deref().and_then(iso_date) {
        detail = detail.child(
            text(format!("Member since {date}"))
                .font(type_label())
                .color(fg_tertiary())
                .truncate(),
        );
    }
    row()
        .key(format!("dc-pf-conn-{}", acc.id))
        .role("group")
        .label(acc.name.clone())
        .w_full()
        .gap(10.0)
        .center_y()
        .py(2.0)
        .child(connection_icon(&acc.kind, 24.0))
        .child(detail)
}

fn connections_section(s: &AppState, profile: &DiscordProfile, scale: f32) -> Option<El> {
    if profile.connected_accounts.is_empty() {
        return None;
    }
    let mut body = col()
        .key("dc-pf-connections")
        .w_full()
        .gap(6.0)
        .child(text("Connections").font(type_label()).color(fg_secondary()));
    for acc in &profile.connected_accounts {
        body = body.child(connection_row(acc));
    }
    let _ = (s, scale);
    Some(body)
}

fn filled_button(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<El>,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let label = label.into();
    let mut node = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .dc_focus(RADIUS_SMALL)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .h(PF_CTL_H)
        .px(14.0)
        .gap(6.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .fill(FG)
        .hover(exo_kit::primary_hover_fill())
        .press(exo_kit::primary_press_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .on_press(on_press);
    if let Some(icon) = icon {
        node = node.child(icon);
    }
    node.child(text(label).font(type_control()).color(exo_kit::PRIMARY_FG))
}

fn square_button(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: El,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .dc_focus(RADIUS_SMALL)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .size(PF_CTL_H, PF_CTL_H)
        .center()
        .radius(RADIUS_SMALL)
        .fill(on_art_fill())
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .on_press(on_press)
        .child(icon)
}

fn friend_button(s: &AppState, dlg: &ProfileDialogState) -> Option<El> {
    if is_self(s, &dlg.user_id) {
        return None;
    }
    let uid = dlg.user_id.clone();
    let rel = relationship(dlg);
    let (label, icon) = match rel {
        0 => ("Add friend", icon_user_plus(16.0, FG)),
        1 => ("Friends", icon_check(16.0, FG)),
        3 => ("Accept", icon_check(16.0, FG)),
        _ => ("Pending", icon_check(16.0, FG)),
    };
    let mut node = square_button("dc-pf-friend", label, icon, move |s: &mut AppState| {
        s.accept_discord_friend(&uid)
    });
    if rel == 1 || rel == 4 {
        node = node.disabled(true);
    }
    Some(node)
}

fn more_button(s: &AppState) -> El {
    let Some(dlg) = s.discord.chat.profile_dialog.as_ref() else {
        return el();
    };
    let uid = dlg.user_id.clone();
    let gid = dlg.guild_id.clone();
    let name = display_name(dlg);
    let handle = username(dlg);
    let at = s.discord.chat.profile_pointer.unwrap_or([0.0, 0.0]);
    square_button(
        "dc-pf-more",
        "More options",
        icon_more_horiz(16.0, FG),
        move |s: &mut AppState| {
            s.open_context_menu(
                ContextMenuTarget::DiscordMember {
                    guild_id: gid.clone(),
                    user_id: uid.clone(),
                    name: name.clone(),
                    username: Some(handle.clone()),
                    in_voice: false,
                },
                at[0],
                at[1],
            );
        },
    )
}

fn context_text(s: &AppState, raw: &str, user_id: &str, scale: f32) -> El {
    let no_ch = |_: &str| None;
    let no_role = |_: &str| None;
    let sc_lookup = |name: &str| crate::discord_pickers::lookup_guild_emoji_by_name(s, name);
    let em_res = |eid: &str, animated: bool, px: f32| {
        crate::discord_pickers::emoji_inline_pixels(s, eid, animated, false, px, scale)
    };
    crate::discord_md::render_markdown_full(
        raw,
        &[],
        &no_ch,
        &no_role,
        &sc_lookup,
        &em_res,
        user_id,
        true,
    )
}

fn note_field(_s: &AppState, dlg: &ProfileDialogState) -> El {
    let dirty = dlg.note.text != dlg.saved_note;
    let mut node = col()
        .key("dc-pf-note")
        .w_full()
        .gap(4.0)
        .child(
            text("Note (only visible to you)")
                .font(type_label())
                .color(fg_secondary()),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(PF_CTL_H - 4.0)
                        .px(10.0)
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .fill(on_art_fill())
                        .child(
                            text_input(&dlg.note, type_detail())
                                .key("dc-pf-note-in")
                                .label("Note")
                                .grow(1.0)
                                .color(FG)
                                .placeholder_when_idle(
                                    &dlg.note,
                                    "Click to add a note",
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
    if let Some(err) = dlg.note_error.as_ref() {
        node = node.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }
    node
}

fn tab_button(
    _dlg: &ProfileDialogState,
    key: &'static str,
    label: String,
    tab: ProfileTab,
    active: bool,
) -> El {
    col()
        .key(key)
        .role("tab")
        .label(label.clone())
        .focusable(true)
        .dc_focus(RADIUS_SMALL)
        .hit()
        .cursor(Cursor::Pointer)
        .h(PF_TAB_H)
        .justify_end()
        .on_press(move |s: &mut AppState| {
            if let Some(ref mut d) = s.discord.chat.profile_dialog {
                d.tab = tab;
            }
            if matches!(tab, ProfileTab::Friends | ProfileTab::Servers) {
                let uid = s
                    .discord
                    .chat
                    .profile_dialog
                    .as_ref()
                    .map(|d| d.user_id.clone());
                if let Some(uid) = uid {
                    s.fetch_mutual_friends(&uid);
                }
            }
        })
        .child(
            text(label)
                .font(type_detail())
                .color(if active { FG } else { fg_secondary() })
                .pb(6.0),
        )
        .child(el().w_full().h(2.0).fill(if active { FG } else { clear() }))
}

fn tabs(dlg: &ProfileDialogState, profile: Option<&DiscordProfile>) -> El {
    let friends = profile.and_then(|p| p.mutual_friends_count).unwrap_or(0);
    let servers = profile.map(|p| p.mutual_guilds.len() as u32).unwrap_or(0);
    row()
        .key("dc-pf-tabs")
        .role("tablist")
        .label("Profile sections")
        .w_full()
        .h(PF_TAB_H)
        .gap(24.0)
        .items_end()
        .child(tab_button(
            dlg,
            "dc-pft-board",
            "Board".to_string(),
            ProfileTab::Board,
            dlg.tab == ProfileTab::Board,
        ))
        .child(tab_button(
            dlg,
            "dc-pft-activity",
            "Activity".to_string(),
            ProfileTab::Activity,
            dlg.tab == ProfileTab::Activity,
        ))
        .child(tab_button(
            dlg,
            "dc-pft-friends",
            format!(
                "{friends} Mutual {}",
                if friends == 1 { "Friend" } else { "Friends" }
            ),
            ProfileTab::Friends,
            dlg.tab == ProfileTab::Friends,
        ))
        .child(tab_button(
            dlg,
            "dc-pft-servers",
            format!(
                "{servers} Mutual {}",
                if servers == 1 { "Server" } else { "Servers" }
            ),
            ProfileTab::Servers,
            dlg.tab == ProfileTab::Servers,
        ))
}

#[allow(clippy::too_many_arguments)]
fn widget_card(
    s: &AppState,
    index: usize,
    title: String,
    cover: Option<String>,
    covers: Vec<String>,
    lines: Vec<String>,
    more: Option<String>,
    scale: f32,
) -> El {
    let head = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(
            text(title.clone())
                .font(type_row_title())
                .color(FG)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            row()
                .key(format!("dc-pf-widget-more-{index}"))
                .role("button")
                .label("More")
                .size(28.0, 28.0)
                .center()
                .radius(RADIUS_SMALL)
                .child(icon_more_horiz(16.0, fg_secondary())),
        );
    let mut media = row().w_full().gap(10.0).center_y();
    if let Some(img) = cover
        .as_deref()
        .and_then(|u| s.remote_image_sized(u, 120.0, scale))
    {
        media = media.child(
            el().w(88.0)
                .h(118.0)
                .radius(8.0)
                .clip_rounded(8.0)
                .pixels_fit(img.pixels(), SurfaceFit::Fill),
        );
    }
    let mut text_col = col().grow(1.0).min_w(0.0).gap(2.0);
    for line in lines.iter().take(3) {
        text_col = text_col.child(
            text(line.clone())
                .font(type_detail())
                .color(fg_secondary())
                .truncate(),
        );
    }
    if let Some(more) = more {
        text_col = text_col.child(
            row()
                .gap(4.0)
                .center_y()
                .child(text(more).font(type_label()).color(fg_secondary()))
                .child(icon_external(12.0, fg_secondary())),
        );
    }
    let mut strip = row().w_full().gap(8.0).center_y();
    for url in covers.iter().take(4) {
        if let Some(img) = s.remote_image_sized(url, 96.0, scale) {
            strip = strip.child(
                el().size(56.0, 75.0)
                    .radius(6.0)
                    .clip_rounded(6.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill),
            );
        }
    }
    col()
        .key(format!("dc-pf-widget-{index}"))
        .role("group")
        .label(title)
        .w_full()
        .padding(12.0)
        .gap(10.0)
        .radius(PF_FULL_RADIUS)
        .fill(pane_fill())
        .child(head)
        .child(media)
        .child(strip)
        .child(text_col)
}

fn empty_note(title: &str, detail: &str) -> El {
    col()
        .w_full()
        .py(40.0)
        .gap(6.0)
        .child(text(title.to_string()).font(type_body()).color(FG))
        .child(
            text(detail.to_string())
                .font(type_detail())
                .color(fg_tertiary())
                .w_full()
                .wrap(),
        )
}

fn board_pane(s: &AppState, profile: &DiscordProfile, scale: f32) -> El {
    let widgets: &[exo_rpc::discord_chat_types::DiscordProfileWidget] = profile
        .user_profile
        .as_ref()
        .map(|p| p.widgets.as_slice())
        .unwrap_or(&[]);
    if widgets.is_empty() {
        return empty_note(
            "Nothing on this board",
            "The widgets someone adds to their profile show up here.",
        );
    }
    col()
        .w_full()
        .gap(12.0)
        .children(widgets.iter().enumerate().map(|(i, w)| {
            widget_card(
                s,
                i,
                w.title.clone(),
                w.cover.clone(),
                w.covers.clone(),
                w.lines.clone(),
                w.more.clone(),
                scale,
            )
        }))
}

fn activity_pane(dlg: &ProfileDialogState) -> El {
    let mut body = col().w_full().gap(10.0);
    if let Some(voice) = dlg.extras.as_ref().and_then(|e| e.voice.as_ref()) {
        body = body.child(
            col()
                .w_full()
                .padding(12.0)
                .gap(3.0)
                .radius(PF_FULL_RADIUS)
                .fill(pane_fill())
                .child(text("In voice").font(type_label()).color(fg_secondary()))
                .child(text(voice.channel.clone()).font(type_body()).color(FG))
                .child(
                    text(format!("in {}", voice.guild))
                        .font(type_detail())
                        .color(fg_secondary()),
                ),
        );
    }
    if let Some(line_text) = activity_line(dlg) {
        body = body.child(
            col()
                .w_full()
                .padding(12.0)
                .gap(3.0)
                .radius(PF_FULL_RADIUS)
                .fill(pane_fill())
                .child(text("Now").font(type_label()).color(fg_secondary()))
                .child(text(line_text).font(type_body()).color(FG)),
        );
    }
    if dlg.extras.as_ref().and_then(|e| e.voice.as_ref()).is_none() && activity_line(dlg).is_none()
    {
        return empty_note(
            "Nothing right now",
            "What someone is playing or listening to shows up here.",
        );
    }
    body
}

fn person_row(
    s: &AppState,
    user: &DiscordUser,
    scale: f32,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let name = user
        .global_name
        .clone()
        .filter(|g| !g.is_empty())
        .unwrap_or_else(|| user.username.clone());
    let avatar = user.avatar_url();
    row()
        .key(format!("dc-pf-person-{}", user.id))
        .role("button")
        .label(name.clone())
        .focusable(true)
        .dc_focus(RADIUS_SMALL)
        .hit()
        .cursor(Cursor::Pointer)
        .w_full()
        .h(48.0)
        .px(8.0)
        .gap(10.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .on_press(on_press)
        .child(avatar_box(
            s,
            avatar.as_deref(),
            &name,
            32.0,
            16.0,
            None,
            false,
            scale,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(name).font(type_control()).color(FG).truncate())
                .child(
                    text(user.username.clone())
                        .font(type_detail())
                        .color(fg_secondary())
                        .truncate(),
                ),
        )
}

fn friends_pane(s: &AppState, dlg: &ProfileDialogState, scale: f32) -> El {
    let mut list = col().w_full().gap(2.0);
    match dlg.mutual_friends.as_deref() {
        None => {
            list = list.child(
                text("Loading mutual friends.")
                    .font(type_detail())
                    .color(fg_secondary()),
            );
        }
        Some(users) => {
            if users.is_empty() {
                list = list.child(empty_note(
                    "No friends in common",
                    "You have no mutual friends with this person.",
                ));
            }
            for user in users {
                let uid = user.id.clone();
                let name = user
                    .global_name
                    .clone()
                    .filter(|g| !g.is_empty())
                    .unwrap_or_else(|| user.username.clone());
                let handle = user.username.clone();
                let avatar = user.avatar_url();
                list = list.child(person_row(s, user, scale, move |s: &mut AppState| {
                    s.open_user_profile_dialog(crate::discord_chat_state::ProfileOpenRequest {
                        user_id: &uid,
                        guild_id: None,
                        fallback_name: &name,
                        fallback_username: &handle,
                        fallback_avatar: avatar.as_deref(),
                        tab: ProfileTab::Board,
                    });
                }));
            }
        }
    }
    list
}

fn servers_pane(s: &AppState, dlg: &ProfileDialogState, scale: f32) -> El {
    let mutuals = dlg
        .profile
        .as_ref()
        .map(|p| p.mutual_guilds.as_slice())
        .unwrap_or(&[]);
    let mut list = col().w_full().gap(2.0);
    let mut shown = 0;
    for mg in mutuals {
        let Some(guild) = s.discord.home.guilds.iter().find(|g| g.id == mg.id) else {
            continue;
        };
        shown += 1;
        let gid = guild.id.clone();
        let name = guild.name.clone();
        let nick = mg.nick.clone().unwrap_or_default();
        list = list.child(
            row()
                .key(format!("dc-pf-ms-{}", guild.id))
                .role("button")
                .label(name.clone())
                .focusable(true)
                .dc_focus(RADIUS_SMALL)
                .hit()
                .cursor(Cursor::Pointer)
                .w_full()
                .h(56.0)
                .px(8.0)
                .gap(10.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .press_on_down()
                .press_scale(ROW_PRESS_SCALE)
                .on_press(move |s: &mut AppState| {
                    s.discord.chat.profile_dialog = None;
                    s.open_discord_guild(&gid);
                })
                .child(avatar_box(
                    s,
                    guild.icon.as_deref(),
                    &name,
                    32.0,
                    10.0,
                    None,
                    false,
                    scale,
                ))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(name).font(type_control()).color(FG).truncate())
                        .children((!nick.is_empty()).then(|| {
                            text(nick)
                                .font(type_detail())
                                .color(fg_secondary())
                                .truncate()
                        })),
                ),
        );
    }
    if shown == 0 {
        list = list.child(empty_note(
            "No servers in common",
            "You don't share a server with this person.",
        ));
    }
    list
}

fn pane_content(s: &AppState, dlg: &ProfileDialogState, scale: f32) -> El {
    let Some(profile) = dlg.profile.as_ref() else {
        return col().w_full().gap(8.0).child(
            text(if dlg.loading {
                "Loading profile."
            } else {
                "This profile didn't load."
            })
            .font(type_detail())
            .color(fg_secondary()),
        );
    };
    match dlg.tab {
        ProfileTab::Board | ProfileTab::About => board_pane(s, profile, scale),
        ProfileTab::Activity => activity_pane(dlg),
        ProfileTab::Friends => friends_pane(s, dlg, scale),
        ProfileTab::Servers => servers_pane(s, dlg, scale),
    }
}

fn since_block(key: &'static str, label: &str, value: String) -> El {
    col()
        .key(key)
        .w_full()
        .h(42.0)
        .gap(8.0)
        .child(
            text(label.to_string())
                .font(type_label())
                .color(fg_secondary())
                .h(16.0),
        )
        .child(text(value).font(type_detail()).color(FG).h(18.0))
}

fn app_commands_section(s: &AppState, app_id: &str) -> Option<El> {
    let mut names: Vec<(String, Option<String>)> = Vec::new();
    for (commands, _) in s.discord.chat.apps.commands_by_channel.values() {
        for command in commands {
            if command.application_id != app_id || command.name.is_empty() {
                continue;
            }
            if names.iter().any(|(name, _)| *name == command.name) {
                continue;
            }
            names.push((command.name.clone(), command.description.clone()));
        }
    }
    if names.is_empty() {
        return None;
    }
    let mut list = col().key("dc-pf-commands").w_full().gap(4.0).child(
        text("Commands")
            .font(type_label())
            .color(fg_secondary())
            .truncate(),
    );
    for (name, description) in names.into_iter().take(6) {
        let mut line = row().w_full().min_w(0.0).gap(8.0).center_y().child(
            text(format!("/{name}"))
                .font(type_detail())
                .color(FG)
                .truncate(),
        );
        if let Some(description) = description.filter(|d| !d.is_empty()) {
            line = line.child(
                text(description)
                    .font(type_detail())
                    .color(fg_secondary())
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );
        }
        list = list.child(line);
    }
    Some(list)
}

fn left_card(s: &AppState, dlg: &ProfileDialogState, scale: f32, width: f32, height: f32) -> El {
    let profile = dlg.profile.as_ref();
    let theme = theme_colors(dlg);
    let look = subject_look(s, dlg);
    let name = display_name(dlg);
    let handle = username(dlg);
    let status = status_of(dlg);
    let avatar = avatar_url(dlg);
    let ink = theme
        .map(|(primary, _)| crate::discord_md::lift_accent_color(primary))
        .unwrap_or(FG);
    let self_view = is_self(s, &dlg.user_id);
    let mut blocks: Vec<(f32, El)> = Vec::new();

    let mut name_row = row()
        .key("dc-pf-name")
        .w_full()
        .h(32.0)
        .gap(8.0)
        .center_y()
        .child(crate::discord_cosmetics::name(
            text(name.clone()).font(type_full_name()),
            look.as_ref(),
            ink,
        ));
    if profile.is_some_and(|p| p.user.bot) {
        name_row = name_row.child(crate::discord_cosmetics::app_tag(false));
    }
    if let Some(pronouns) = pronouns(dlg) {
        name_row = name_row.child(text(pronouns).font(type_detail()).color(fg_secondary()));
    }
    blocks.push((0.0, name_row));

    let mut handle_row = row()
        .key("dc-pf-handle")
        .w_full()
        .h(18.0)
        .gap(6.0)
        .center_y()
        .child(text(handle.clone()).font(type_detail()).color(FG));
    if let Some(profile) = profile
        && let Some(pill) = badge_pill(s, profile, scale)
    {
        handle_row = handle_row.child(pill);
    }
    if let Some(chip) = crate::discord_cosmetics::tag_chip(s, look.as_ref(), scale) {
        handle_row = handle_row.child(chip);
    }
    blocks.push((2.0, handle_row));

    let mut actions = row()
        .key("dc-pf-actions")
        .w_full()
        .h(PF_CTL_H)
        .gap(8.0)
        .center_y();
    if self_view {
        actions = actions.child(filled_button(
            "dc-pf-edit",
            "Edit Profile",
            None,
            |s: &mut AppState| {
                s.discord.chat.profile_dialog = None;
                s.open_discord_settings(DiscordSettingsPage::Profiles);
            },
        ));
    } else {
        let uid = dlg.user_id.clone();
        actions = actions.child(
            filled_button("dc-pf-msg-btn", "Message", None, move |s: &mut AppState| {
                s.discord.chat.profile_dialog = None;
                s.open_dm_with_friend(&uid);
            })
            .w(96.0)
            .px(6.0)
            .justify_center(),
        );
        if let Some(friend) = friend_button(s, dlg) {
            actions = actions.child(friend);
        }
    }
    actions = actions.child(more_button(s));
    blocks.push((26.0, actions));

    if let Some(bio_text) = bio(dlg) {
        blocks.push((
            24.0,
            el().key("dc-pf-bio")
                .w_full()
                .max_h(36.0)
                .child(context_text(s, &bio_text, &dlg.user_id, scale)),
        ));
    }
    if let Some(since) = format_snowflake_date(&dlg.user_id) {
        blocks.push((
            24.0,
            since_block("dc-pf-member-since", "Member Since", since),
        ));
    }
    if let Some(friend_since) = dlg.extras.as_ref().and_then(|e| e.friend_since)
        && !self_view
    {
        blocks.push((
            24.0,
            since_block(
                "dc-pf-friends-since",
                "Friends Since",
                ms_date(friend_since),
            ),
        ));
    }
    if let Some(profile) = profile
        && let Some(connections) = connections_section(s, profile, scale)
    {
        blocks.push((24.0, connections));
    }
    let roles_present =
        dlg.role_person.is_some() || dlg.extras.as_ref().is_some_and(|e| !e.roles.is_empty());
    if roles_present {
        blocks.push((24.0, crate::discord_threads::profile_roles_section(s)));
    }
    if let Some(profile) = profile
        && profile.user.bot
        && let Some(commands) = app_commands_section(s, &profile.user.id)
    {
        blocks.push((24.0, commands));
    }
    if !self_view {
        blocks.push((24.0, note_field(s, dlg)));
    }

    let mut body = col().key("dc-pf-left-body").w_full();
    for (gap, block) in blocks {
        body = body.child(el().h(gap)).child(block);
    }

    col()
        .key("dc-pf-card")
        .role("group")
        .label(format!("Profile card of {name}"))
        .w(width)
        .h(height)
        .clip_rounded(PF_FULL_RADIUS)
        .fill(card_fill())
        .child(
            banner_pane(
                s,
                banner_url(dlg).as_deref(),
                theme,
                tint_color(dlg),
                width,
                PF_BANNER_H,
                scale,
            )
            .key("dc-pf-banner")
            .clip_corners([PF_FULL_RADIUS + 1.0, PF_FULL_RADIUS + 1.0, 0.0, 0.0]),
        )
        .child(
            el().key("dc-pf-avatar")
                .pin(Some(PF_INSET), Some(PF_AVATAR_TOP), None, None)
                .child(decorated_avatar(
                    s,
                    avatar.as_deref(),
                    look.as_ref(),
                    &name,
                    PF_AVATAR,
                    status.as_deref(),
                    card_fill(),
                    scale,
                )),
        )
        .child(
            col()
                .key("dc-pf-left-scroll")
                .pin(Some(PF_INSET), Some(PF_BODY_TOP), None, None)
                .w(width - 2.0 * PF_INSET)
                .max_h(height - PF_BODY_TOP - PF_INSET)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(body),
        )
}

fn host_size(s: &AppState) -> (f32, f32) {
    let w = if s.chrome.top_bar_width > 1.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let h = if s.chrome.window_height > TOP_BAR_H + 240.0 {
        s.chrome.window_height - TOP_BAR_H
    } else {
        800.0 - TOP_BAR_H
    };
    (w.max(320.0), h.max(240.0))
}

struct FullLayout {
    w: f32,
    h: f32,
    stacked: bool,
    left_x: f32,
    left_top: f32,
    left_w: f32,
    left_h: f32,
    right_x: f32,
    right_top: f32,
    right_w: f32,
    right_h: f32,
}

fn full_layout(avail_w: f32, avail_h: f32) -> FullLayout {
    let w = PF_FULL_W.min((avail_w - 32.0).max(320.0));
    let h = PF_FULL_H.min((avail_h - 32.0).max(280.0));
    let two_pane_min = PF_LEFT_X + PF_LEFT_W + PF_PANE_W + PF_INSET;
    if w >= two_pane_min && h >= 560.0 {
        FullLayout {
            w,
            h,
            stacked: false,
            left_x: PF_LEFT_X,
            left_top: PF_TOP,
            left_w: PF_LEFT_W,
            left_h: PF_LEFT_H.min(h - PF_TOP - 8.0),
            right_x: PF_RIGHT_X.min(w - PF_PANE_W - PF_INSET),
            right_top: PF_TAB_TOP,
            right_w: PF_PANE_W,
            right_h: (PF_TAB_H + 12.0 + PF_PANE_H).min(h - PF_TAB_TOP),
        }
    } else {
        FullLayout {
            w,
            h,
            stacked: true,
            left_x: PF_INSET,
            left_top: PF_INSET,
            left_w: w - 2.0 * PF_INSET,
            left_h: (h * 0.58).clamp(220.0, PF_LEFT_H),
            right_x: PF_INSET,
            right_top: 0.0,
            right_w: w - 2.0 * PF_INSET,
            right_h: (h * 0.75).max(320.0),
        }
    }
}

fn right_column(s: &AppState, dlg: &ProfileDialogState, scale: f32, w: f32, h: f32) -> El {
    let profile = dlg.profile.as_ref();
    col()
        .key("dc-pf-right")
        .w(w)
        .h(h)
        .gap(0.0)
        .child(tabs(dlg, profile))
        .child(el().w_full().h(1.0).fill(exo_kit::hairline()))
        .child(el().h(11.0))
        .child(
            col()
                .key("dc-pf-pane")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(pane_content(s, dlg, scale)),
        )
}

pub(crate) fn full_overlay(s: &AppState, dlg: &ProfileDialogState, scale: f32) -> El {
    let name = display_name(dlg);
    let theme = theme_colors(dlg);
    let (avail_w, avail_h) = host_size(s);
    let lay = full_layout(avail_w, avail_h);

    let mut sheet = row()
        .key("dc-pf-sheet")
        .role("dialog")
        .label(format!("Profile: {name}"))
        .w(lay.w)
        .h(lay.h)
        .radius(PF_FULL_RADIUS)
        .clip_rounded(PF_FULL_RADIUS)
        .fill(Color::BLACK);
    if let Some((primary, accent)) = theme {
        let ground = Color::BLACK;
        sheet = sheet.linear_gradient(
            std::f32::consts::PI,
            [
                (0.0, primary.mix(ground, 0.76)),
                (1.0, accent.mix(ground, 0.86)),
            ],
        );
    }
    let sheet = if lay.stacked {
        sheet.child(
            col()
                .key("dc-pf-stack")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .px(PF_INSET)
                .py(PF_INSET)
                .child(left_card(s, dlg, scale, lay.left_w, lay.left_h))
                .child(el().h(12.0))
                .child(right_column(s, dlg, scale, lay.right_w, lay.right_h)),
        )
    } else {
        sheet
            .child(left_card(s, dlg, scale, lay.left_w, lay.left_h).pin(
                Some(lay.left_x),
                Some(lay.left_top),
                None,
                None,
            ))
            .child(right_column(s, dlg, scale, lay.right_w, lay.right_h).pin(
                Some(lay.right_x),
                Some(lay.right_top),
                None,
                None,
            ))
    };

    let sheet = sheet.child(
        el().key("dc-pf-close")
            .pin(None, Some(8.0), Some(8.0), None)
            .size(32.0, 32.0)
            .center()
            .child(
                IconBtn::quiet("dc-pf-close-btn", "Close profile", icon_close(16.0, FG))
                    .compact()
                    .on_press(|s: &mut AppState| s.discord.chat.profile_dialog = None),
            ),
    );

    el().key("dc-pf-host")
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .transition(exo_kit::modal_scrim_transition())
        .modal_tx(true, |s: &mut AppState, _tx: &mut Tx| {
            if let Some(ref mut d) = s.discord.chat.profile_dialog
                && d.role_picker_open
            {
                d.role_picker_open = false;
                return;
            }
            s.discord.chat.profile_dialog = None;
        })
        .modal_scrim(exo_kit::scrim_fill())
        .child(el().w_full().h_full().center().child(sheet))
}

fn mutual_line(
    s: &AppState,
    dlg: &ProfileDialogState,
    profile: &DiscordProfile,
    scale: f32,
) -> Option<El> {
    let friends = profile.mutual_friends_count.unwrap_or(0);
    let servers = profile.mutual_guilds.len() as u32;
    if friends == 0 && servers == 0 {
        return None;
    }
    let mut line = row().w_full().gap(8.0).center_y();
    let faces: Vec<El> = dlg
        .mutual_friends
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter_map(|u| u.avatar_url())
        .take(3)
        .map(|url| avatar_box(s, Some(url.as_str()), "", 16.0, 8.0, None, false, scale))
        .collect();
    if !faces.is_empty() {
        line = line.child(row().gap(2.0).children(faces));
    }
    let mut parts: Vec<String> = Vec::new();
    if friends > 0 {
        parts.push(format!(
            "{friends} Mutual {}",
            if friends == 1 { "Friend" } else { "Friends" }
        ));
    }
    if servers > 0 {
        parts.push(format!(
            "{servers} Mutual {}",
            if servers == 1 { "Server" } else { "Servers" }
        ));
    }
    line = line.child(
        text(parts.join(" \u{2022} "))
            .font(type_detail())
            .color(fg_secondary()),
    );
    Some(line)
}

pub(crate) fn overlay(s: &AppState, scale: f32) -> Option<El> {
    let dlg = s.discord.chat.profile_dialog.as_ref()?;
    Some(full_overlay(s, dlg, scale))
}

pub(crate) fn open_profile(
    s: &mut AppState,
    uid: &str,
    name: &str,
    handle: &str,
    avatar: Option<&str>,
) {
    s.open_user_profile_dialog(crate::discord_chat_state::ProfileOpenRequest {
        user_id: uid,
        guild_id: None,
        fallback_name: name,
        fallback_username: handle,
        fallback_avatar: avatar,
        tab: ProfileTab::Board,
    });
    s.fetch_mutual_friends(uid);
}

fn sidebar_panel(s: &AppState, scale: f32) -> Option<El> {
    let dm = s.discord.active_dm()?;
    if dm.group {
        return None;
    }
    let uid = dm.user_id.clone()?;
    let reply = s.discord.profiles_by_user.get(&uid);
    let profile = reply.and_then(|r| r.profile.as_ref());
    let extras = reply.and_then(|r| r.extras.as_ref());
    let theme = profile
        .and_then(|p| p.user_profile.as_ref())
        .and_then(|u| u.theme_colors.as_ref())
        .filter(|c| !c.is_empty())
        .map(|c| {
            let primary = c[0];
            let accent = *c.get(1).unwrap_or(&primary);
            (hex(primary, 1.0), hex(accent, 1.0))
        });
    let tint = profile
        .and_then(|p| {
            p.user_profile
                .as_ref()
                .and_then(|u| u.accent_color)
                .or(p.user.accent_color)
                .filter(|&c| c != 0)
        })
        .map(|c| hex(c, 1.0))
        .or_else(|| {
            profile
                .and_then(|p| p.user.banner_color.as_deref())
                .and_then(crate::discord_threads::parse_hex_color)
        });
    let name = profile
        .and_then(|p| p.user.global_name.clone().filter(|g| !g.is_empty()))
        .unwrap_or_else(|| dm.name.clone());
    let handle = profile
        .map(|p| p.user.username.clone())
        .filter(|h| !h.is_empty())
        .or_else(|| dm.username.clone())
        .unwrap_or_default();
    let status = dm.status.clone();
    let look = profile
        .and_then(|p| p.user.look())
        .or_else(|| dm.look.clone());
    let ink = theme
        .map(|(primary, _)| crate::discord_md::lift_accent_color(primary))
        .unwrap_or(FG);
    let banner = profile.and_then(|p| {
        let hash = p
            .user_profile
            .as_ref()
            .and_then(|u| u.banner.as_deref())
            .or(p.user.banner.as_deref())
            .filter(|b| !b.is_empty())?;
        if hash.starts_with("http") {
            return Some(hash.to_string());
        }
        Some(format!(
            "https://cdn.discordapp.com/banners/{}/{hash}.webp?size=600",
            p.user.id
        ))
    });
    let soft_theme = theme.map(|(primary, accent)| {
        let ground = card_fill();
        (primary.mix(ground, 0.84), accent.mix(ground, 0.9))
    });
    let avatar = dm.avatar.clone();

    let mut card = col()
        .key("dc-dm-info")
        .role("complementary")
        .label(format!("Profile of {name}"))
        .w(PF_SIDE_W)
        .h_full()
        .radius(PF_SIDE_RADIUS)
        .clip_rounded(PF_SIDE_RADIUS)
        .fill(card_fill());
    if let Some((primary, accent)) = soft_theme {
        card = card.linear_gradient(std::f32::consts::PI, [(0.0, primary), (1.0, accent)]);
    }
    card = card
        .child(
            banner_pane(
                s,
                banner.as_deref(),
                theme,
                tint,
                PF_SIDE_W,
                PF_SIDE_BANNER,
                scale,
            )
            .key("dc-side-banner")
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .clip_corners([PF_SIDE_RADIUS + 1.0, PF_SIDE_RADIUS + 1.0, 0.0, 0.0]),
        )
        .child({
            let open_uid = uid.clone();
            let open_name = name.clone();
            let open_handle = handle.clone();
            let open_avatar = avatar.clone();
            el().key("dc-side-avatar")
                .pin(Some(PF_SIDE_INSET), Some(PF_SIDE_AVATAR_TOP), None, None)
                .hit()
                .cursor(Cursor::Pointer)
                .on_press(move |st: &mut AppState| {
                    open_profile(
                        st,
                        &open_uid,
                        &open_name,
                        &open_handle,
                        open_avatar.as_deref(),
                    );
                })
                .child(decorated_avatar(
                    s,
                    avatar.as_deref(),
                    look.as_ref(),
                    &name,
                    PF_SIDE_AVATAR,
                    status.as_deref(),
                    card_fill(),
                    scale,
                ))
        })
        .child(
            row()
                .key("dc-side-acts")
                .role("group")
                .label("Profile actions")
                .pin(None, Some(8.0), Some(8.0), None)
                .gap(4.0)
                .child({
                    let rel = extras.and_then(|e| e.relationship).unwrap_or(0);
                    let add_uid = uid.clone();
                    round_row_button(
                        "dc-side-friend",
                        if rel == 1 { "Friends" } else { "Add friend" },
                        if rel == 1 {
                            icon_check(16.0, FG)
                        } else {
                            icon_user_plus(16.0, FG)
                        },
                        move |st: &mut AppState| st.accept_discord_friend(&add_uid),
                    )
                })
                .child({
                    let more_uid = uid.clone();
                    let more_name = name.clone();
                    let more_handle = handle.clone();
                    round_row_button(
                        "dc-side-more",
                        "More options",
                        icon_more_horiz(16.0, FG),
                        move |st: &mut AppState| {
                            let at = st.discord.chat.profile_pointer.unwrap_or([0.0, 0.0]);
                            st.open_context_menu(
                                ContextMenuTarget::DiscordMember {
                                    guild_id: None,
                                    user_id: more_uid.clone(),
                                    name: more_name.clone(),
                                    username: Some(more_handle.clone()),
                                    in_voice: false,
                                },
                                at[0],
                                at[1],
                            );
                        },
                    )
                }),
        );

    let mut body = col()
        .key("dc-side-body")
        .pin(
            Some(PF_SIDE_INSET),
            Some(PF_SIDE_BODY_TOP),
            Some(PF_SIDE_INSET),
            None,
        )
        .gap(0.0)
        .child({
            let open_uid = uid.clone();
            let open_name = name.clone();
            let open_handle = handle.clone();
            let open_avatar = avatar.clone();
            row()
                .key("dc-side-name")
                .role("button")
                .label(format!("Open {name}'s full profile"))
                .w_full()
                .h(22.0)
                .hit()
                .cursor(Cursor::Pointer)
                .on_press(move |st: &mut AppState| {
                    open_profile(
                        st,
                        &open_uid,
                        &open_name,
                        &open_handle,
                        open_avatar.as_deref(),
                    );
                })
                .child(crate::discord_cosmetics::name(
                    text(name.clone()).font(type_side_name()),
                    look.as_ref(),
                    ink,
                ))
        })
        .child(
            row()
                .key("dc-side-handle")
                .w_full()
                .h(24.0)
                .gap(6.0)
                .center_y()
                .child(text(handle.clone()).font(type_detail()).color(FG))
                .children(profile.and_then(|p| badge_pill(s, p, scale))),
        );

    if let Some(profile) = profile {
        let dlg = ProfileDialogState {
            user_id: uid.clone(),
            ..Default::default()
        };
        if let Some(mutual) = mutual_line(s, &dlg, profile, scale) {
            body = body.child(el().h(8.0)).child(mutual.h(24.0));
        }
        let bio_text = profile
            .user_profile
            .as_ref()
            .and_then(|u| u.bio.clone())
            .or_else(|| profile.user.bio.clone());
        if let Some(bio_text) = bio_text {
            let view_uid = uid.clone();
            let view_name = name.clone();
            let view_handle = handle.clone();
            let view_avatar = avatar.clone();
            body = body.child(el().h(20.0)).child(
                col()
                    .key("dc-side-bio")
                    .w_full()
                    .gap(17.0)
                    .child(
                        el().max_h(50.0)
                            .child(context_text(s, &bio_text, &uid, scale)),
                    )
                    .child(
                        row()
                            .key("dc-side-view-bio")
                            .role("button")
                            .label("View full bio")
                            .focusable(true)
                            .dc_focus(RADIUS_SMALL)
                            .hit()
                            .cursor(Cursor::Pointer)
                            .h(15.0)
                            .on_press(move |st: &mut AppState| {
                                open_profile(
                                    st,
                                    &view_uid,
                                    &view_name,
                                    &view_handle,
                                    view_avatar.as_deref(),
                                );
                            })
                            .child(
                                text("View Full Bio")
                                    .font(type_label())
                                    .color(fg_secondary()),
                            ),
                    ),
            );
        }
    }

    if let Some(since) = format_snowflake_date(&uid) {
        body = body.child(el().h(20.0)).child(
            col()
                .key("dc-side-member-since")
                .w_full()
                .gap(8.0)
                .child(
                    text("Member Since")
                        .font(type_label())
                        .color(fg_secondary())
                        .h(15.0),
                )
                .child(text(since).font(type_detail()).color(FG).h(17.0)),
        );
    }

    if let Some(profile) = profile {
        let covers: Vec<String> = profile
            .user_profile
            .as_ref()
            .map(|p| {
                p.widgets
                    .iter()
                    .flat_map(|w| w.covers.iter().cloned())
                    .collect()
            })
            .unwrap_or_default();
        let mut strip = row().gap(4.0).center_y();
        let mut shown = 0usize;
        for url in covers.iter().take(4) {
            if let Some(img) = s.remote_image_sized(url, 48.0, scale) {
                shown += 1;
                strip = strip.child(
                    el().size(24.0, 24.0)
                        .radius(4.0)
                        .clip_rounded(4.0)
                        .pixels_fit(img.pixels(), SurfaceFit::Fill),
                );
            }
        }
        if shown > 0 {
            let coll_uid = uid.clone();
            let coll_name = name.clone();
            let coll_handle = handle.clone();
            let coll_avatar = avatar.clone();
            body = body.child(el().h(20.0)).child(
                row()
                    .key("dc-side-collection")
                    .role("button")
                    .label("Game Collection")
                    .focusable(true)
                    .dc_focus(RADIUS_SMALL)
                    .hit()
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .hover(hover_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .on_press(move |st: &mut AppState| {
                        open_profile(
                            st,
                            &coll_uid,
                            &coll_name,
                            &coll_handle,
                            coll_avatar.as_deref(),
                        );
                    })
                    .child(
                        text("Game Collection")
                            .font(type_label())
                            .color(fg_secondary())
                            .grow(1.0),
                    )
                    .child(strip),
            );
        }
    }
    card = card.child(body);

    let full_uid = uid.clone();
    let full_name = name.clone();
    let full_handle = handle.clone();
    let full_avatar = avatar.clone();
    card = card.child(
        el().key("dc-side-full")
            .pin(
                Some(PF_SIDE_INSET),
                None,
                Some(PF_SIDE_INSET),
                Some(PF_SIDE_INSET),
            )
            .child(
                row()
                    .key("dc-side-full-btn")
                    .role("button")
                    .label("View Full Profile")
                    .w_full()
                    .h(40.0)
                    .center()
                    .radius(RADIUS_SMALL)
                    .fill(on_art_fill())
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .cursor(Cursor::Pointer)
                    .on_background_press(move |st: &mut AppState| {
                        open_profile(
                            st,
                            &full_uid,
                            &full_name,
                            &full_handle,
                            full_avatar.as_deref(),
                        );
                    })
                    .child(text("View Full Profile").font(type_control()).color(FG)),
            ),
    );

    Some(
        col()
            .key("dc-dm-profile")
            .w(PF_SIDE_PANEL_W)
            .h_full()
            .padding(PF_SIDE_PANEL_PAD)
            .child(card),
    )
}

fn round_row_button(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: El,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .dc_focus(RADIUS_PILL)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .size(32.0, 32.0)
        .center()
        .radius(RADIUS_PILL)
        .fill(exo_kit::scrim_fill())
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .on_press(on_press)
        .child(icon)
}

pub(crate) fn dm_sidebar(s: &AppState, scale: f32) -> Option<El> {
    sidebar_panel(s, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_profile_geometry_matches_the_measured_client() {
        assert_eq!((PF_FULL_W, PF_FULL_H), (962.0, 800.0));
        assert_eq!(
            (PF_LEFT_X, PF_TOP, PF_LEFT_W, PF_LEFT_H),
            (65.0, 48.0, 368.0, 704.0)
        );
        assert_eq!((PF_INSET, PF_AVATAR_TOP, PF_AVATAR), (16.0, 81.0, 120.0));
        assert_eq!((PF_BANNER_H, PF_BODY_TOP), (140.0, 221.0));
        assert_eq!(
            (PF_RIGHT_X, PF_TAB_TOP, PF_PANE_W, PF_PANE_H),
            (481.0, 69.0, 448.0, 688.0)
        );
    }

    #[test]
    fn sidebar_geometry_matches_the_measured_client() {
        assert_eq!(PF_SIDE_PANEL_W, 320.0);
        assert_eq!(PF_SIDE_W, 300.0);
        assert_eq!(
            (PF_SIDE_BANNER, PF_SIDE_AVATAR_TOP, PF_SIDE_AVATAR),
            (146.0, 56.0, 80.0)
        );
    }

    #[test]
    fn friends_since_is_formatted_from_milliseconds() {
        assert_eq!(ms_date(1_551_675_967_000), "Mar 4, 2019");
        assert_eq!(ms_date(1_700_000_000_000), "Nov 14, 2023");
    }

    #[test]
    fn connection_dates_are_formatted_from_discords_iso_string() {
        assert_eq!(
            iso_date("2019-03-04T05:06:07+00:00").as_deref(),
            Some("Mar 4, 2019")
        );
        assert_eq!(iso_date("not a date"), None);
    }

    fn scene(name: &str) -> AppState {
        let mut s = AppState::default();
        if let Some((_, set)) = crate::PARITY_SCENES.iter().find(|(n, _)| *n == name) {
            set(&mut s);
        }
        crate::setup_state(&mut s, std::sync::Arc::new(|| {}));
        s
    }

    fn proof_dialog(mut state: AppState, w: f32, h: f32) -> rune::Runtime<AppState> {
        state.chrome.top_bar_width = w;
        state.chrome.window_height = h;
        let mut rt = rune::Runtime::new(
            state,
            |st: &AppState, _cx| el().w_full().h_full().children(overlay(st, 1.0)),
            (w, h),
            rune::Env::new(true, 1.0),
        );
        exo_kit::proof::as_window(&mut rt);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt
    }

    fn proof_sidebar(mut state: AppState, w: f32, h: f32) -> rune::Runtime<AppState> {
        state.chrome.top_bar_width = w;
        state.chrome.window_height = h;
        let mut rt = rune::Runtime::new(
            state,
            |st: &AppState, _cx| row().w_full().h_full().children(dm_sidebar(st, 1.0)),
            (w, h),
            rune::Env::new(true, 1.0),
        );
        exo_kit::proof::as_window(&mut rt);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt
    }

    #[test]
    fn full_profile_is_the_measured_two_pane_modal_at_both_sizes() {
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let rt = proof_dialog(scene("discord-profile-full"), w, h);
            let (sheet, _) = rt.presented("dc-pf-sheet").expect("profile sheet");
            assert!(
                (sheet[2] - PF_FULL_W).abs() <= 0.5 && (sheet[3] - PF_FULL_H).abs() <= 0.5,
                "the sheet keeps the client's size: {sheet:?}"
            );
            assert!(
                (sheet[0] + sheet[2] * 0.5 - w * 0.5).abs() <= 1.0,
                "the sheet is centred in the room: {sheet:?} in {w}x{h}"
            );
            let (card, _) = rt.presented("dc-pf-card").expect("left card");
            assert!(
                (card[0] - sheet[0] - PF_LEFT_X).abs() <= 0.5
                    && (card[1] - sheet[1] - PF_TOP).abs() <= 0.5
                    && (card[2] - PF_LEFT_W).abs() <= 0.5
                    && (card[3] - PF_LEFT_H).abs() <= 0.5,
                "the left card sits where the client puts it: {card:?} in {sheet:?}"
            );
            let (avatar, _) = rt.presented("dc-pf-avatar").expect("avatar");
            assert!(
                (avatar[0] - card[0] - PF_INSET).abs() <= 0.5
                    && (avatar[1] - card[1] - PF_AVATAR_TOP).abs() <= 0.5
                    && (avatar[2] - PF_AVATAR).abs() <= 0.5
                    && (avatar[3] - PF_AVATAR).abs() <= 0.5,
                "the avatar is 120 and overlaps the banner: {avatar:?} in {card:?}"
            );
            let (banner, _) = rt.presented("dc-pf-banner").expect("banner");
            assert!(
                (banner[0] - card[0]).abs() <= 0.5
                    && (banner[0] + banner[2] - (card[0] + card[2])).abs() <= 0.5
                    && (banner[1] - card[1]).abs() <= 0.5
                    && (banner[3] - PF_BANNER_H).abs() <= 0.5,
                "the banner spans the card's top: {banner:?} in {card:?}"
            );
            let (pane, _) = rt.presented("dc-pf-right").expect("right pane");
            assert!(
                (pane[0] - sheet[0] - PF_RIGHT_X).abs() <= 0.5
                    && (pane[1] - sheet[1] - PF_TAB_TOP).abs() <= 0.5
                    && (pane[2] - PF_PANE_W).abs() <= 0.5,
                "the right pane is the measured 448 column: {pane:?} in {sheet:?}"
            );
            assert!(rt.presented("dc-pf-tabs").is_some(), "the tab row renders");
            let (close, _) = rt.presented("dc-pf-close").expect("close button");
            assert!(
                (close[0] + close[2] - (sheet[0] + sheet[2] - 8.0)).abs() <= 0.5
                    && (close[1] - sheet[1] - 8.0).abs() <= 0.5
                    && (close[2] - 32.0).abs() <= 0.5,
                "the close button is 32 square at the sheet's top right: {close:?} in {sheet:?}"
            );
        }
    }

    #[test]
    fn dm_sidebar_is_the_inset_card_with_a_full_profile_button() {
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let rt = proof_sidebar(scene("discord-profile-sidebar"), w, h);
            let (panel, _) = rt.presented("dc-dm-profile").expect("sidebar panel");
            assert!(
                (panel[2] - PF_SIDE_PANEL_W).abs() <= 0.5,
                "the panel is the client's 320 wide: {panel:?} in {w}x{h}"
            );
            let (card, _) = rt.presented("dc-dm-info").expect("profile card");
            assert!(
                (card[0] - panel[0] - PF_SIDE_PANEL_PAD).abs() <= 0.5
                    && (card[2] - PF_SIDE_W).abs() <= 0.5,
                "the card is inset inside the panel: {card:?} in {panel:?}"
            );
            let (banner, _) = rt.presented("dc-side-banner").expect("banner");
            assert!(
                (banner[1] - card[1]).abs() <= 0.5 && (banner[3] - PF_SIDE_BANNER).abs() <= 0.5,
                "the banner is 146 tall: {banner:?} in {card:?}"
            );
            let (avatar, _) = rt.presented("dc-side-avatar").expect("avatar");
            assert!(
                (avatar[0] - card[0] - PF_SIDE_INSET).abs() <= 0.5
                    && (avatar[1] - card[1] - PF_SIDE_AVATAR_TOP).abs() <= 0.5
                    && (avatar[2] - PF_SIDE_AVATAR).abs() <= 0.5,
                "the avatar is 80 at 16,56: {avatar:?} in {card:?}"
            );
            let (button, _) = rt.presented("dc-side-full-btn").expect("View Full Profile");
            assert!(
                (button[1] + button[3] - (card[1] + card[3] - PF_SIDE_INSET)).abs() <= 0.5
                    && (button[0] - card[0] - PF_SIDE_INSET).abs() <= 0.5
                    && (button[2] - (PF_SIDE_W - 2.0 * PF_SIDE_INSET)).abs() <= 0.5,
                "the View Full Profile button is pinned to the card's bottom: {button:?} in {card:?}"
            );
        }
    }

    fn bounds_of(
        node: &serde_json::Value,
        inside_scroll: bool,
        out: &mut Vec<([f32; 4], String, bool)>,
    ) {
        let key = node
            .get("key")
            .and_then(|k| k.as_str())
            .unwrap_or_default()
            .to_string();
        let scrolling = inside_scroll
            || matches!(
                key.as_str(),
                "dc-pf-stack" | "dc-pf-pane" | "dc-pf-left-scroll"
            );
        if let Some(b) = node.get("bounds").and_then(|b| b.as_array()) {
            let v: Vec<f32> = b
                .iter()
                .filter_map(|x| x.as_f64())
                .map(|x| x as f32)
                .collect();
            if v.len() == 4 {
                out.push(([v[0], v[1], v[2], v[3]], key, scrolling));
            }
        }
        if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
            for child in children {
                bounds_of(child, scrolling, out);
            }
        }
    }

    fn layout_at(mut state: AppState, w: f32, h: f32, scale: f32) -> rune::Runtime<AppState> {
        state.chrome.top_bar_width = w;
        state.chrome.window_height = h;
        let mut rt = rune::Runtime::new(
            state,
            crate::shell::view,
            (w, h),
            rune::Env::new(true, scale),
        );
        exo_kit::proof::as_window(&mut rt);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt
    }

    #[test]
    fn the_full_profile_fits_any_window() {
        let sizes: &[(f32, f32)] = &[
            (640.0, 400.0),
            (900.0, 700.0),
            (1280.0, 720.0),
            (1366.0, 768.0),
            (1600.0, 900.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
            (3840.0, 2160.0),
            (900.0, 1400.0),
        ];
        let mut problems: Vec<String> = Vec::new();
        for &(w, h) in sizes {
            for scale in [1.0f32, 1.25, 1.5] {
                let rt = layout_at(scene("discord-profile-full"), w, h, scale);
                let tree = rt.accessibility_json();
                let mut nodes = Vec::new();
                bounds_of(&tree, false, &mut nodes);
                for (rect, key, scrolling) in &nodes {
                    let (x, y, rw, rh) = (rect[0], rect[1], rect[2], rect[3]);
                    let horizontal = x < -1.0 || x + rw > w * scale + 1.0;
                    let vertical = !scrolling && (y < -1.0 || y + rh > h * scale + 1.0);
                    if horizontal || vertical {
                        problems.push(format!(
                            "{w}x{h}@{scale}: {:?} {key} overflows the window",
                            rect
                        ));
                    }
                }
                let (sheet, _) = rt.presented("dc-pf-sheet").expect("the profile sheet");
                if sheet[2] > w * scale - 32.0 + 1.0 || sheet[3] > h * scale - 32.0 + 1.0 {
                    problems.push(format!(
                        "{w}x{h}@{scale}: the sheet is larger than the window less 32: {sheet:?}"
                    ));
                }
                for (rect, key, scrolling) in &nodes {
                    let (x, y, rw, rh) = (rect[0], rect[1], rect[2], rect[3]);
                    let smaller = rw <= sheet[2] + 1.0 && rh <= sheet[3] + 1.0;
                    let intersects = x < sheet[0] + sheet[2] - 1.0
                        && x + rw > sheet[0] + 1.0
                        && y < sheet[1] + sheet[3] - 1.0
                        && y + rh > sheet[1] + 1.0;
                    let inside = x >= sheet[0] - 1.0
                        && x + rw <= sheet[0] + sheet[2] + 1.0
                        && y >= sheet[1] - 1.0
                        && (*scrolling || y + rh <= sheet[1] + sheet[3] + 1.0);
                    if smaller && intersects && !inside {
                        problems.push(format!(
                            "{w}x{h}@{scale}: {:?} {key} spills out of the sheet: sheet {sheet:?}",
                            rect
                        ));
                    }
                }
                let (card, _) = rt.presented("dc-pf-card").expect("the left card");
                let (right, _) = rt.presented("dc-pf-right").expect("the tab pane");
                let stacked = right[1] >= card[1] + card[3] - 1.0;
                if stacked {
                    if right[0] < card[0] - 1.0 || right[0] + right[2] > card[0] + card[2] + 1.0 {
                        problems.push(format!(
                            "{w}x{h}@{scale}: stacked panes do not share a column: card {card:?} right {right:?}"
                        ));
                    }
                } else {
                    let overlap_x =
                        card[0] + card[2] > right[0] + 1.0 && right[0] + right[2] > card[0] + 1.0;
                    let overlap_y =
                        card[1] + card[3] > right[1] + 1.0 && right[1] + right[3] > card[1] + 1.0;
                    if overlap_x && overlap_y {
                        problems.push(format!(
                            "{w}x{h}@{scale}: the panes overlap: card {card:?} right {right:?}"
                        ));
                    }
                }
                if let Some((name, _)) = rt.presented("dc-pf-name")
                    && (name[0] < card[0] - 1.0
                        || name[1] < card[1] - 1.0
                        || name[0] + name[2] > card[0] + card[2] + 1.0)
                {
                    problems.push(format!(
                        "{w}x{h}@{scale}: the name is clipped by its card: name {name:?} card {card:?}"
                    ));
                }
            }
        }
        assert!(
            problems.is_empty(),
            "the full profile must fit any window: {problems:#?}"
        );
    }

    #[test]
    fn every_profile_entry_point_opens_the_full_profile_in_one_click() {
        use rune::motion_gate::Run;
        let mut problems: Vec<String> = Vec::new();
        let cases: Vec<(&str, AppState)> = vec![
            ("message author", {
                let mut s = AppState::default();
                s.switch_room(crate::state::Room::Discord);
                s.open_discord_guild("g-exo");
                s.open_discord_channel("ch-general");
                s
            }),
            ("member list row", {
                let mut s = AppState::default();
                s.switch_room(crate::state::Room::Discord);
                s.open_discord_guild("g-exo");
                s.discord.show_members = true;
                s
            }),
            ("friends row", {
                let mut s = AppState::default();
                s.switch_room(crate::state::Room::Discord);
                s.open_discord_place(crate::discord_state::DiscordPlace::Home);
                s
            }),
            ("DM header name", {
                let mut s = AppState::default();
                s.switch_room(crate::state::Room::Discord);
                s.open_discord_dm("dm-ada");
                s
            }),
            ("voice participant", {
                let mut s = AppState::default();
                s.switch_room(crate::state::Room::Discord);
                s.open_discord_guild("g-exo");
                s
            }),
        ];
        for (label, state) in cases {
            let mut rt = layout_at(state, 1920.0, 1080.0, 1.0);
            let keys: Vec<String> = {
                let mut found = Vec::new();
                bounds_of(&rt.accessibility_json(), false, &mut found);
                found.into_iter().map(|(_, k, _)| k).collect()
            };
            let candidate = match label {
                "message author" => keys
                    .iter()
                    .find(|k| k.starts_with("dc-msg-author-"))
                    .cloned(),
                "member list row" => keys
                    .iter()
                    .find(|k| {
                        k.starts_with("dc-mem-")
                            && k.trim_start_matches("dc-mem-")
                                .chars()
                                .all(|c| c.is_ascii_digit())
                    })
                    .cloned(),
                "friends row" => keys
                    .iter()
                    .find(|k| k.starts_with("dc-friend-face-"))
                    .cloned(),
                "DM header name" => Some("dc-dm-title".to_string()),
                _ => keys.iter().find(|k| k.starts_with("dc-vc-mem-")).cloned(),
            };
            let Some(key) = candidate else {
                problems.push(format!("{label}: no entry point node found"));
                continue;
            };
            Run::tap(&mut rt, &key);
            rt.frame(3.0 / 60.0);
            rt.settle_all();
            rt.frame(4.0 / 60.0);
            rt.settle_all();
            if rt.state.discord.chat.profile_dialog.is_none() {
                problems.push(format!("{label}: {key} did not open a profile"));
                continue;
            }
            if rt.presented("dc-pf-sheet").is_none() {
                problems.push(format!("{label}: {key} did not open the full profile"));
            }
            for popout in ["dc-pf-popover", "dc-pf-popover-host", "dc-pf-pop-banner"] {
                if rt.presented(popout).is_some() {
                    problems.push(format!("{label}: built the removed popout node {popout}"));
                }
            }
        }
        assert!(
            problems.is_empty(),
            "every entry point opens the full profile: {problems:#?}"
        );
    }

    #[test]
    fn the_full_profile_opens_at_once_with_what_is_cached() {
        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Discord);
        crate::discord_profile::open_profile(&mut s, "200001", "Ada", "ada", None);
        s.discord
            .chat
            .profile_dialog
            .as_mut()
            .expect("dialog")
            .profile = None;
        let mut rt = layout_at(s, 1920.0, 1080.0, 1.0);
        rt.frame(3.0 / 60.0);
        for key in ["dc-pf-sheet", "dc-pf-card", "dc-pf-avatar", "dc-pf-name"] {
            assert!(
                rt.presented(key).is_some(),
                "the modal draws {key} on the first frame, before the fetch returns"
            );
        }
    }

    fn keys_of(rt: &rune::Runtime<AppState>) -> Vec<String> {
        let mut found = Vec::new();
        bounds_of(&rt.accessibility_json(), false, &mut found);
        found.into_iter().map(|(_, k, _)| k).collect()
    }

    fn assert_opened_full(label: &str, rt: &rune::Runtime<AppState>, problems: &mut Vec<String>) {
        if rt.state.discord.chat.profile_dialog.is_none() {
            problems.push(format!("{label}: it did not open a profile"));
            return;
        }
        if rt.presented("dc-pf-sheet").is_none() {
            problems.push(format!("{label}: it did not open the full profile"));
        }
        for popout in ["dc-pf-popover", "dc-pf-popover-host", "dc-pf-pop-banner"] {
            if rt.presented(popout).is_some() {
                problems.push(format!("{label}: built the removed popout node {popout}"));
            }
        }
    }

    #[test]
    fn search_inbox_and_the_own_menu_open_the_full_profile() {
        use rune::motion_gate::Run;
        let mut problems: Vec<String> = Vec::new();
        let author = exo_rpc::DiscordUser {
            id: "u-kira".into(),
            username: "kira".into(),
            global_name: Some("Kira".into()),
            ..Default::default()
        };
        let message = exo_rpc::DiscordMessage {
            id: "m-search".into(),
            author: author.clone(),
            content: "hello there".into(),
            ..Default::default()
        };

        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Discord);
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.chat.search_input = {
            let mut edit = rune::TextEdit::default();
            edit.insert("hello");
            edit
        };
        s.open_discord_place(crate::discord_state::DiscordPlace::Messages);
        if let Some(dm) = s.discord.home.dms.first().cloned() {
            s.discord.active_dm_id = Some(dm.id.clone());
        }
        s.discord.chat.messages_by_channel.insert(
            s.discord.active_dm_id.clone().unwrap_or_default(),
            vec![message.clone()],
        );
        s.discord.chat.search_results = vec![message.clone()];
        s.discord.chat.drawer = crate::discord_chat_state::ChatDrawer::Search;
        let mut rt = layout_at(s, 1280.0, 800.0, 1.0);
        let key = keys_of(&rt)
            .into_iter()
            .find(|k| k == "dc-res-face-m-search");
        match key {
            Some(key) => {
                let (x, y) = rt.find(&key).expect("the face's rect");
                rt.pointer_move(x, y);
                rt.frame(2.0 / 60.0);
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(3.0 / 60.0);
                rt.settle_all();
                assert_opened_full("a search result author", &rt, &mut problems);
            }
            None => problems.push("a search result author: no face node".into()),
        }

        let mut s = AppState::with_demo_games();
        s.discord = crate::discord_state::DiscordState::demo();
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        s.settings.reduce_motion = true;
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.chat.inbox.tab = crate::discord_chat_state::InboxTab::Mentions;
        s.discord.chat.inbox.mentions = vec![exo_rpc::DiscordMessage {
            id: "m-mention".into(),
            author: author.clone(),
            content: "hey <@u-kira>".into(),
            ..Default::default()
        }];
        s.discord.inbox_open = true;
        let mut rt = layout_at(s, 1280.0, 800.0, 1.0);
        let key = keys_of(&rt)
            .into_iter()
            .find(|k| k == "dc-res-face-m-mention");
        match key {
            Some(key) => {
                Run::tap(&mut rt, &key);
                rt.frame(2.0 / 60.0);
                rt.settle_all();
                assert_opened_full("an inbox author", &rt, &mut problems);
            }
            None => problems.push("an inbox author: no face node".into()),
        }

        let mut rt = layout_at(scene("discord-status-menu"), 1280.0, 800.0, 1.0);
        let key = keys_of(&rt).into_iter().find(|k| k == "dc-view-profile");
        match key {
            Some(key) => {
                Run::tap(&mut rt, &key);
                rt.frame(2.0 / 60.0);
                rt.settle_all();
                assert_opened_full("the own user panel's View profile", &rt, &mut problems);
            }
            None => problems.push("the own user panel: no View profile node".into()),
        }

        let parsed = crate::discord_md::parse_inline("hey <@123456789>", &[], false);
        if !parsed
            .links
            .iter()
            .any(|(.., url)| url == "exo-user:123456789")
        {
            problems.push("a mention: it is not wired to a profile".into());
        }
        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Discord);
        s.discord.loaded = true;
        s.open_message_link("exo-user:123456789");
        if s.discord.chat.profile_dialog.is_none() {
            problems.push("a mention: its link did not open a profile".into());
        }

        assert!(
            problems.is_empty(),
            "every entry point opens the full profile: {problems:#?}"
        );
    }
}
