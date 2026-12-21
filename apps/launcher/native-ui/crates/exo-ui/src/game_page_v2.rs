//! Game page v2: one page over the game's art. The title and primary action
//! sit on the art; About, details, achievements and every setting scroll
//! over it. About's More opens the reading sheet.
#[path = "big_art.rs"]
pub(crate) mod big_art;
mod controls;
mod facts;
mod metadata;
mod options;

use crate::game_actions::transfer_for_game;
use crate::state::AppState;
pub(crate) use controls::featured_control;
use controls::{action_row, control_state};
use exo_kit::{
    ANIM_FAST, ANIM_REDUCED, ANIM_STANDARD, BG, Btn, CONTROL_H, CONTROL_H_HERO, ExoScrollBar, FG,
    IconBtn, MOTION_FAST, MOTION_STANDARD, ModalHost, SPACE_4, SPACE_8, SPACE_16, SPACE_24,
    SPACE_32, SPACE_48, SPACE_64, Skeleton, TOP_BAR_ROOM_INSET, fg_secondary, motion_reduced,
    reduced_fade_transition, room_gutter, scaled, store_logo_mono, type_body, type_detail,
    type_home_title, type_title,
};
use exo_rpc::{Game, GameDetails};
use facts::{achievements_section, achievements_sheet, detail_tiles, facts_strip, pending_facts};
use metadata::details_pending;
pub(crate) use metadata::{details_for, release_year};
use options::{first_option_control, option_columns};
use rune::{El, SpringPair, Transition, col, el, row, text};

const BODY_SHADE: f32 = 0.90;
/// The page is one column of this width at most, centred in the window. The
/// 1280x720 column is the design; wider windows keep it and grow the type
/// instead of stretching a card into a tall empty box.
const CONTENT_MAX: f32 = 1400.0;
/// The 1280px column is the reference width for the tile type ramp.
const RAMP_REF: f32 = 1920.0;
const RAMP_MAX: f32 = 1.3;
const ABOUT_LINES: usize = 6;
const GRAPH_H: f32 = 24.0;

/// The hero takes 44% of the page at 1080p and less on a short window, so the
/// body still fits at 1280x720.
/// Tile numbers and labels grow with the window, up to a point: the same
/// layout as the 1280 column, not a wider one.
fn content_ramp(vw: f32) -> f32 {
    if !vw.is_finite() || vw <= RAMP_REF {
        return 1.0;
    }
    (vw / RAMP_REF).clamp(1.0, RAMP_MAX)
}

fn page_room(ramp: f32) -> f32 {
    scaled(560.0) + scaled(280.0) * ramp
}

fn about_font(width: f32) -> rune::TextStyle {
    let mut font = type_body();
    let gain = ((width / exo_kit::text_scale() - 880.0) / 520.0).clamp(0.0, 1.0);
    font.size += scaled(SPACE_4) * gain;
    font.line_height += scaled(SPACE_8) * gain;
    font
}

fn description_is_clamped(
    description: &str,
    lines: usize,
    width: f32,
    font: rune::TextStyle,
) -> bool {
    let max_h = lines as f32 * font.line_px();
    let measured_h = rune::text::measure(description, &[], font, Some(width.max(1.0))).1;
    if measured_h > 0.0 {
        return measured_h > max_h + 0.5;
    }
    let chars_per_line = (width / (font.size * 0.58).max(1.0)).max(1.0) as usize;
    let estimated_lines: usize = description
        .split('\n')
        .map(|part| part.chars().count().max(1).div_ceil(chars_per_line))
        .sum();
    estimated_lines > lines
}

fn page_back() -> El {
    IconBtn::plain("gp2-back", "Back", exo_kit::icon_chevron_left(16.0, FG))
        .icon_size(16.0)
        .glass(true)
        .tooltip(false)
        .on_press_tx(|s: &mut AppState, tx| {
            s.back_from_game(tx);
        })
        .press_on_return()
}

fn section_head(key: &'static str, label: &'static str, action: Option<El>) -> El {
    row()
        .w_full()
        .h(scaled(SPACE_32))
        .center_y()
        .gap(scaled(SPACE_16))
        .child(
            text(label)
                .key(key)
                .role("heading")
                .font(type_title())
                .color(FG)
                .grow(1.0)
                .min_w(0.0),
        )
        .children(action)
}

fn about_section(
    details: Option<&GameDetails>,
    pending: bool,
    width: f32,
    font: rune::TextStyle,
) -> El {
    let description = details
        .and_then(|d| d.description.as_deref())
        .map(str::trim)
        .filter(|d| !d.is_empty());
    let text_w = width.min(font.size * 58.0);
    let more = description
        .is_some_and(|d| description_is_clamped(d, ABOUT_LINES, text_w, font))
        .then(|| {
            Btn::plain("gp2-about-more", "More")
                .compact()
                .pad_x(0.0)
                .on_press(|s: &mut AppState| s.game_page.description_open = true)
        });
    let mut block = col()
        .key("gp2-about")
        .role("group")
        .label("About")
        .w(width)
        .child(
            el().w(text_w)
                .child(section_head("gp2-about-heading", "About", more)),
        );
    if let Some(description) = description {
        block = block.child(
            text(description.to_string())
                .key("gp2-about-text")
                .font(font)
                .color(FG.alpha(0.86))
                .w(text_w)
                .mt(scaled(SPACE_8))
                .wrap()
                .max_lines(ABOUT_LINES),
        );
    } else if pending {
        let widths = [0.94, 0.88, 0.92, 0.78];
        block = block.child(
            col()
                .key("gp2-about-skeleton")
                .w(text_w)
                .mt(scaled(SPACE_8))
                .children(widths.iter().map(|share| {
                    el().w_full()
                        .h(font.line_px())
                        .center_y()
                        .child(Skeleton::line(text_w * share))
                })),
        );
    }
    block
}

fn settings_section(s: &AppState, game: &Game, base: &Game, width: f32) -> El {
    let locked = s.game_page.primary_busy
        || s.pending_primary(game).is_some()
        || transfer_for_game(s.install_progress.as_ref(), game).is_some();
    let first_focus = first_option_control(s, game, base);
    let count = if width >= scaled(1540.0) {
        3
    } else if width >= scaled(960.0) {
        2
    } else {
        1
    };
    let mut columns: Vec<Vec<El>> = (0..count).map(|_| Vec::new()).collect();
    for (i, groups) in option_columns(s, game, base, locked)
        .into_iter()
        .enumerate()
    {
        columns[i % count].extend(groups);
    }
    let jump = (s.game_page.manage_open || s.props_open).then(|| {
        el().key("gp2-options-jump").size(0.0, 0.0).on_mount(
            move |s: &mut AppState, tx: &mut rune::Tx| {
                s.game_page.manage_open = false;
                s.props_open = false;
                tx.scroll_key_to("gp2-options-heading", TOP_BAR_ROOM_INSET + scaled(SPACE_24));
                if let Some(key) = first_focus.clone() {
                    let ring = s.arrival_ring(tx);
                    tx.focus_when_shown(key, ring);
                }
            },
        )
    });
    col()
        .key("gp2-options")
        .role("region")
        .label(format!("Settings for {}", game.title))
        .w(width)
        .gap(scaled(SPACE_24))
        .directional_focus()
        .on_key(|s: &mut AppState, ev: &rune::KeyEvent, tx| {
            if ev.key == rune::Key::Escape {
                return s.dismiss_top_layer_tx(tx);
            }
            ev.is_command('a')
                || ev.is_command('f')
                || matches!(&ev.key, rune::Key::Text(t) if t == "/" || t == "?")
        })
        .children(jump)
        .child(
            text("Settings")
                .key("gp2-options-heading")
                .role("heading")
                .font(type_title())
                .color(FG),
        )
        .child(
            row()
                .key("gp2-options-columns")
                .w_full()
                .items_start()
                .gap(scaled(SPACE_32))
                .children(columns.into_iter().enumerate().map(|(i, groups)| {
                    col()
                        .key(format!("gp2-options-column-{i}"))
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .gap(scaled(SPACE_24))
                        .children(groups)
                })),
        )
}
pub(crate) fn walk(down: bool, tx: &mut rune::Tx) -> bool {
    if !tx.focus_within("gp2-page") {
        return false;
    }
    tx.read_elements(move |_: &mut AppState, all, tx| {
        const REGIONS: [&str; 5] = [
            "gp2-back",
            "gp2-hero-lockup",
            "gp2-action-row",
            "gp2-info",
            "gp2-options",
        ];
        const ACTIONS: usize = 2;
        const SETTINGS: usize = 4;
        let region = |e: &rune::ElementInfo| REGIONS.iter().position(|part| e.path.contains(part));
        let stop = |e: &&rune::ElementInfo| {
            e.focusable
                && !e.inert
                && !e.disabled
                && !e.exiting
                && e.key.is_some()
                && e.rect[2] > 0.0
        };
        let Some(from) = all.iter().find(|e| e.focused) else {
            return;
        };
        let Some(here) = region(from) else {
            return;
        };
        let order: Vec<usize> = if down {
            (here + 1..REGIONS.len()).collect()
        } else {
            (0..here).rev().collect()
        };
        let centre = from.rect[0] + from.rect[2] * 0.5;
        let reach = |e: &&rune::ElementInfo| {
            let (a, b) = (from.rect, e.rect);
            let ahead = if down {
                b[1] - (a[1] + a[3])
            } else {
                a[1] - (b[1] + b[3])
            };
            let aside = (b[0] - (a[0] + a[2])).max(a[0] - (b[0] + b[2])).max(0.0);
            (ahead > -0.5).then(|| ahead.hypot(3.0 * aside))
        };
        let beside = all
            .iter()
            .filter(stop)
            .filter(|e| here == SETTINGS && region(e) == Some(SETTINGS) && !e.focused)
            .filter_map(|e| reach(&e).map(|d| (d, e)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(key) = beside.and_then(|(_, e)| e.key.clone()) {
            tx.scroll_into_view(key.clone());
            tx.focus(key, true);
            return;
        }
        for next in order {
            let stops: Vec<&rune::ElementInfo> = all
                .iter()
                .filter(stop)
                .filter(|e| region(e) == Some(next))
                .collect();
            let edge = stops.iter().map(|e| e.rect[1]).fold(
                if down { f32::MAX } else { f32::MIN },
                if down { f32::min } else { f32::max },
            );
            let nearest = stops
                .iter()
                .filter(|e| (e.rect[1] - edge).abs() <= 12.0)
                .min_by(|a, b| {
                    let anchor = if next == SETTINGS { 0.0 } else { centre };
                    let d = |e: &rune::ElementInfo| (e.rect[0] + e.rect[2] * 0.5 - anchor).abs();
                    d(a).total_cmp(&d(b))
                });
            let target = if next == ACTIONS {
                stops.first()
            } else {
                nearest
            };
            if let Some(key) = target.and_then(|e| e.key.clone()) {
                tx.scroll_into_view(key.clone());
                tx.focus(key, true);
                return;
            }
        }
    });
    true
}
pub fn pane_view(s: &AppState, base_game: &Game, pane_w: f32, scale: f32) -> El {
    let game = s.active_game_view(base_game);
    let (vw, vh) = crate::library::viewport(s);
    let gutter = room_gutter(vw).min(48.0);
    let details = details_for(s, &game);
    let pending = details_pending(s, &game, details);

    let (progress, queued, paused, detail) = control_state(s, &game);
    let detail_h = detail
        .as_ref()
        .map(|_| scaled(SPACE_8) + type_detail().line_px())
        .unwrap_or(0.0);
    let action_block_h = CONTROL_H_HERO + detail_h;

    let has_description = details
        .and_then(|d| d.description.as_deref())
        .map(str::trim)
        .is_some_and(|d| !d.is_empty());
    let has_about = has_description || pending;
    let side = (pane_w * 0.05).max(gutter);
    let content_w = (pane_w - 2.0 * side).max(240.0);
    let ramp = content_ramp(vw);
    let tiles = detail_tiles(&game, details, s.game_props.as_ref());
    let about_font = about_font(content_w.min(scaled(CONTENT_MAX)));
    let skeleton = pending && tiles.is_empty();
    let title_font = type_home_title(content_w.min(scaled(CONTENT_MAX)) * ramp);
    let title_h = title_font.line_px();
    let mark_size = scaled(20.0) * ramp;
    let store_mark = store_logo_mono(&game.store, mark_size, fg_secondary()).map(|logo| {
        logo.key("gp2-hero-store")
            .size(mark_size, mark_size)
            .inert()
            .a11y_hidden()
    });
    let reserved = if store_mark.is_some() {
        mark_size + scaled(SPACE_16)
    } else {
        0.0
    };
    let shown = crate::library::display_title(&game.title).into_owned();
    let plan = big_art::plan(s, &game, &base_game.id, pane_w, scale, false);
    let genres = details
        .map(|d| {
            d.genres
                .iter()
                .map(|g| g.trim())
                .filter(|g| !g.is_empty())
                .take(3)
                .map(|g| {
                    let mut letters = g.chars();
                    letters
                        .next()
                        .map(|first| first.to_uppercase().chain(letters).collect::<String>())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .filter(|line| !line.is_empty());
    let meta_font = exo_kit::type_body_on_art();
    let meta_h = genres
        .as_ref()
        .map(|_| meta_font.line_px() + scaled(SPACE_8))
        .unwrap_or(0.0);
    let wide_art = plan.wide();
    let (art, cover) = if wide_art {
        (
            big_art::backdrop(&plan, (pane_w, vh), crate::typecast::art_key(&game)),
            None,
        )
    } else {
        let big_art::Hero { frame, cover } = big_art::view(&plan, (pane_w, vh));
        (frame, cover)
    };
    let art = art.map(|art| {
        art.absolute(0.0, 0.0)
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .linear_gradient(
                        std::f32::consts::FRAC_PI_2,
                        [
                            (0.0, BG.alpha(if wide_art { 0.86 } else { 0.3 })),
                            (0.34, BG.alpha(if wide_art { 0.5 } else { 0.12 })),
                            (0.62, BG.alpha(0.0)),
                        ],
                    ),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .linear_gradient(
                        std::f32::consts::PI,
                        [
                            (0.0, BG.alpha(0.5)),
                            (0.14, BG.alpha(0.0)),
                            (0.5, BG.alpha(0.0)),
                            (1.0, BG.alpha(0.9)),
                        ],
                    ),
            )
    });
    let (cover_w, cover_h) = cover.as_ref().and(plan.cover_size).unwrap_or((0.0, 0.0));
    // The banner is as tall as the window can spare beside a full page (facts, about,
    // achievements and settings), so a large window opens with all of it in view. It never
    // depends on what has loaded: the title must not move when details arrive.
    let peek = scaled(if vh >= 860.0 { 168.0 } else { 120.0 });
    let floor = scaled(300.0) + TOP_BAR_ROOM_INSET;
    let hero_h = if art.is_some() {
        (vh - page_room(ramp)).clamp(floor, (vh - peek).max(floor))
    } else {
        TOP_BAR_ROOM_INSET
            + scaled(CONTROL_H + SPACE_48 + SPACE_16 + SPACE_32)
            + title_h
            + meta_font.line_px()
            + action_block_h
    };
    let lock_bottom = hero_h - scaled(SPACE_32);
    let actions_y = lock_bottom - action_block_h;
    let title_y = (actions_y - scaled(SPACE_16) - title_h)
        .max(TOP_BAR_ROOM_INSET + scaled(CONTROL_H) + meta_h);
    let text_x = side
        + if cover_w > 0.0 {
            cover_w + scaled(SPACE_24)
        } else {
            0.0
        };
    let text_w = (pane_w - side - text_x)
        .min((pane_w * 0.62).max(scaled(760.0)))
        .max(1.0);
    let fade_h = (hero_h * 0.42).min(scaled(360.0));
    let title = text(shown.clone())
        .key("gp2-hero-title")
        .role("heading")
        .label(shown.clone())
        .help_when_truncated(shown)
        .focusable(true)
        .hit()
        .font(title_font)
        .color(FG)
        .max_w((text_w - reserved).max(1.0))
        .min_w(0.0)
        .h(title_h)
        .truncate();
    let mut hero = el().key("gp2-hero").w(pane_w).h(hero_h).child(
        el().absolute(0.0, hero_h - fade_h)
            .size(pane_w, fade_h)
            .linear_gradient(
                std::f32::consts::PI,
                [
                    (0.0, BG.alpha(0.0)),
                    (0.35, BG.alpha(BODY_SHADE * 0.22)),
                    (0.72, BG.alpha(BODY_SHADE * 0.74)),
                    (1.0, BG.alpha(BODY_SHADE)),
                ],
            )
            .inert()
            .a11y_hidden(),
    );
    if let Some(cover) = cover {
        hero = hero.child(cover.absolute(side, lock_bottom - cover_h));
    }
    let hero = hero
        .child(
            row()
                .key("gp2-hero-lockup")
                .absolute(text_x, title_y)
                .w(text_w)
                .h(title_h)
                .gap(scaled(SPACE_16))
                .center_y()
                .child(title)
                .children(store_mark),
        )
        .children(genres.map(|genres| {
            text(genres)
                .key("gp2-hero-meta")
                .absolute(text_x, title_y - meta_h)
                .w(text_w)
                .font(meta_font)
                .color(FG.alpha(0.78))
                .truncate()
        }))
        .child(
            action_row(
                s,
                &game,
                base_game,
                progress,
                queued,
                paused,
                detail.as_deref(),
                text_w,
            )
            .absolute(text_x, actions_y),
        );
    let pulse = s
        .answers
        .get(&format!("achievement:{}", game.title))
        .is_some();
    let facts = if skeleton {
        Some(pending_facts(content_w))
    } else {
        facts_strip(&tiles, details, content_w, ramp)
    };
    let side_w = (content_w * 0.34).clamp(scaled(340.0), scaled(520.0));
    let beside = has_about && content_w >= scaled(960.0);
    let awards_w = if beside {
        side_w
    } else {
        content_w.min(scaled(560.0))
    };
    let awards = achievements_section(s, details, awards_w, ramp, pulse);
    let about_w = if beside && awards.is_some() {
        content_w - side_w - scaled(SPACE_64)
    } else {
        content_w
    };
    let about = has_about.then(|| about_section(details, pending, about_w, about_font));
    let info = (about.is_some() || awards.is_some()).then(|| {
        if beside {
            row()
                .key("gp2-info")
                .w(content_w)
                .items_start()
                .gap(scaled(SPACE_64))
                .children(about)
                .children(awards)
        } else {
            col()
                .key("gp2-info")
                .w(content_w)
                .gap(scaled(SPACE_32))
                .children(about)
                .children(awards)
        }
    });
    let body = col()
        .key("gp2-body")
        .w(pane_w)
        .px(side)
        .pt(scaled(SPACE_32))
        .pb(scaled(SPACE_64))
        .gap(scaled(SPACE_48))
        .min_h((vh - hero_h).max(0.0))
        .fill(BG.alpha(BODY_SHADE))
        .children(facts)
        .children(info)
        .child(settings_section(s, &game, base_game, content_w));
    let scroll = col()
        .key("gp2-scroll")
        .absolute(0.0, 0.0)
        .w(pane_w)
        .h(vh)
        .scroll_margin(TOP_BAR_ROOM_INSET + scaled(SPACE_24))
        .on_scroll_offset({
            let y = s.chrome.game_page_y.clone();
            move |pos| y.set(pos.offset[1])
        })
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(
            rune::ScrollFade::feather(TOP_BAR_ROOM_INSET + scaled(SPACE_32))
                .with_end(rune::ScrollFade::feather(0.0)),
        )
        .child(
            el().key(format!("gp2-top-{}", base_game.id))
                .size(0.0, 0.0)
                .on_mount(|s: &mut AppState, tx: &mut rune::Tx| {
                    let y = s.lib.page_scroll_restore.take().unwrap_or(0.0);
                    tx.scroll_to_instant("gp2-scroll", 0.0, y);
                }),
        )
        .child(hero)
        .child(body)
        .exo_page_scroll_bar();
    let mut page = el().key("gp2-page").w(pane_w).h(vh).fill(BG);
    if let Some(art) = art {
        page = page.child(art);
    }
    let content = page
        .child(exo_kit::glass::frame_capture())
        .child(
            page_back()
                .absolute(crate::library::back_inset(vw), TOP_BAR_ROOM_INSET)
                .paint_order(1),
        )
        .child(scroll);

    let (enter, exit) = if motion_reduced() {
        (ANIM_REDUCED, ANIM_REDUCED)
    } else {
        (ANIM_STANDARD, ANIM_FAST)
    };
    let mut root = col()
        .key("library-detail-pane")
        .role("region")
        .label(game.title.clone())
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .clip_rounded(0.0)
        // While a page control has the keyboard, the page keeps the arrow keys:
        // otherwise Rune's spatial walk drops focus onto a library tile and the
        // next key press moves the selection behind the page.
        .on_key(
            |_s: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| match ev.key {
                rune::Key::Down => walk(true, tx),
                rune::Key::Up => walk(false, tx),
                _ => false,
            },
        )
        .child(content);
    if motion_reduced() {
        root = root.transition(reduced_fade_transition());
    } else {
        root = root
            .transition(
                Transition::opacity().springs(SpringPair::new(MOTION_STANDARD, MOTION_FAST)),
            )
            .transition_motion(enter, exit);
    }
    root
}

fn description_sheet(description: &str) -> El {
    let description = description.to_string();
    ModalHost::new("gp2-description-sheet", |s: &mut AppState| {
        s.game_page.description_open = false;
    })
    .title("About this game")
    .width(scaled(720.0))
    .max_h(scaled(640.0))
    .return_focus("gp2-about-more")
    .child(
        text(description)
            .key("gp2-description-full")
            .font(type_body())
            .color(FG)
            .w_full()
            .wrap(),
    )
    .build()
}

pub(crate) fn overlay_layers(s: &AppState, _scale: f32) -> Vec<El> {
    let mut out = Vec::new();
    if s.game_page_sheet_open()
        && let Some(base_game) = s.selected_game()
    {
        let game = s.active_game_view(base_game);
        let details = details_for(s, &game);
        if s.game_page.description_open
            && let Some(description) = details
                .and_then(|d| d.description.as_deref())
                .map(str::trim)
                .filter(|d| !d.is_empty())
        {
            out.push(description_sheet(description));
        }
        if s.game_page.achievements_open {
            out.push(achievements_sheet(s));
        }
    }
    out
}

#[cfg(test)]
mod action_tests;
#[cfg(test)]
mod tests;
