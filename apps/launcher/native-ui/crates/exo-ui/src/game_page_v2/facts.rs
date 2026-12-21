use super::metadata::{achievement_counts, playtime_headline, release_year};
use super::{GRAPH_H, section_head};
use crate::game_actions::{format_game_size, format_relative_last_played, game_disk_size};
use crate::state::AppState;
use exo_kit::{
    Btn, FG, ModalHost, RADIUS_PILL, SPACE_4, SPACE_8, SPACE_12, SPACE_16, SPACE_24, SPACE_32,
    SPACE_48, SPACE_96, Skeleton, fg_secondary, scaled, type_body, type_caption, type_detail,
    type_section, type_title,
};
use exo_rpc::{Game, GameDetails, GameProperties};
use rune::{El, col, el, row, text};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tile {
    key: &'static str,
    value: String,
    label: String,
    playtime: bool,
}

/// Show the last eight weeks only when there are two active weeks to compare.
/// A lone full-height bar reads as a stray square beside the playtime.
fn weekly_minutes(details: Option<&GameDetails>) -> Option<&[u32]> {
    let all = &details?.playtime_weeks;
    let weeks = &all[all.len().saturating_sub(8)..];
    (weeks.iter().filter(|&&minutes| minutes > 0).count() >= 2).then_some(weeks)
}

pub(super) fn detail_tiles(
    game: &Game,
    details: Option<&GameDetails>,
    props: Option<&GameProperties>,
) -> Vec<Tile> {
    let mut tiles = Vec::new();
    if let Some(hours) = playtime_headline(game.playtime_minutes, game.playtime_kind) {
        tiles.push(Tile {
            key: "gp2-tile-playtime",
            value: hours,
            label: "Playtime".into(),
            playtime: true,
        });
    }
    if let Some(last) = format_relative_last_played(
        details
            .and_then(|d| d.last_played_utc.as_deref())
            .or(game.last_played_utc.as_deref()),
    ) {
        tiles.push(Tile {
            key: "gp2-tile-last-played",
            value: last,
            label: "Last played".into(),
            playtime: false,
        });
    }
    if game.installed
        && let Some((bytes, approximate)) = game_disk_size(game, props).or_else(|| {
            details
                .and_then(|d| d.install_size_bytes)
                .filter(|&size| size > 0)
                .map(|size| (size, false))
        })
    {
        tiles.push(Tile {
            key: "gp2-tile-size",
            value: format_game_size(bytes, approximate),
            label: "Size on disk".into(),
            playtime: false,
        });
    }
    if let Some(year) = details
        .and_then(|d| d.release_date.as_deref())
        .and_then(release_year)
    {
        tiles.push(Tile {
            key: "gp2-tile-released",
            value: year,
            label: "Released".into(),
            playtime: false,
        });
    }
    let developer = details
        .and_then(|d| d.developer.as_deref())
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let publisher = details
        .and_then(|d| d.publisher.as_deref())
        .map(str::trim)
        .filter(|v| !v.is_empty());
    if let Some(dev) = developer {
        tiles.push(Tile {
            key: "gp2-tile-credit",
            value: dev.to_string(),
            label: "Developer".into(),
            playtime: false,
        });
    }
    if let Some(pubr) = publisher.filter(|p| developer.is_none_or(|d| !d.eq_ignore_ascii_case(p))) {
        tiles.push(Tile {
            key: "gp2-tile-publisher",
            value: pubr.to_string(),
            label: "Publisher".into(),
            playtime: false,
        });
    }
    tiles
}

#[test]
fn disk_size_in_the_summary_tracks_the_active_installation() {
    let mut game = Game {
        installed: true,
        store: "steam".into(),
        size_bytes: Some(63 << 30),
        size_approximate: true,
        ..Default::default()
    };
    let mut props = GameProperties {
        ok: true,
        store: "Steam".into(),
        size_bytes: Some(64 << 30),
        ..Default::default()
    };
    let details = GameDetails {
        install_size_bytes: Some(48 << 30),
        ..Default::default()
    };
    let summary = |game: &Game, props: &GameProperties| {
        detail_tiles(game, Some(&details), Some(props))
            .into_iter()
            .find(|t| t.key == "gp2-tile-size")
            .map(|t| t.value)
    };
    assert_eq!(summary(&game, &props).as_deref(), Some("64 GB"));
    props.store = "epic".into();
    assert_eq!(summary(&game, &props).as_deref(), Some("63 GB+"));
    props.store = "steam".into();
    props.size_bytes = game.size_bytes;
    assert_eq!(summary(&game, &props).as_deref(), Some("63 GB+"));
    props.size_bytes = Some(0);
    assert_eq!(summary(&game, &props).as_deref(), Some("63 GB+"));
    game.size_bytes = None;
    assert_eq!(summary(&game, &props).as_deref(), Some("48 GB"));
    game.installed = false;
    assert_eq!(summary(&game, &props), None);
}

fn achievement_percent(unlocked: u32, total: u32) -> u32 {
    if total == 0 {
        return 0;
    }
    ((f64::from(unlocked) * 100.0 / f64::from(total)).round() as u32).min(100)
}

fn tile_value_style(ramp: f32) -> rune::TextStyle {
    let mut style = type_title();
    style.size *= ramp;
    style.line_height *= ramp;
    style
}

fn tile_label_style(ramp: f32) -> rune::TextStyle {
    let mut style = type_caption();
    style.size *= ramp;
    style.line_height *= ramp;
    style
}

fn week_graph(weeks: &[u32], ramp: f32) -> El {
    let band = scaled(GRAPH_H) * ramp;
    let max = weeks.iter().copied().max().unwrap_or(0).max(1) as f32;
    let mut bars = row()
        .key("gp2-playtime-graph")
        .w_full()
        .h(band)
        .items_end()
        .gap(scaled(SPACE_4));
    for (i, minutes) in weeks.iter().enumerate() {
        let share = (*minutes as f32 / max).clamp(0.0, 1.0);
        let h = (band * share).max(if *minutes > 0 { 2.0 } else { 1.0 });
        bars = bars.child(
            el().key(format!("gp2-playtime-bar-{i}"))
                .grow(1.0)
                .min_w(0.0)
                .h(h)
                .radius(scaled(2.0))
                .fill(if *minutes > 0 {
                    FG.alpha(0.55)
                } else {
                    rune::Color::TRANSPARENT
                })
                .a11y_hidden(),
        );
    }
    bars
}

fn recent_unlocks(details: Option<&GameDetails>, ramp: f32) -> Option<El> {
    let recent = &details?.recent_achievements;
    let mut entries = recent
        .iter()
        .filter(|a| !a.name.trim().is_empty())
        .peekable();
    entries.peek()?;
    let badge = scaled(SPACE_32) * ramp;
    let caption = tile_label_style(ramp);
    let mut list = col()
        .key("gp2-recent-unlocks")
        .role("group")
        .label("Recent unlocks")
        .w_full()
        .gap(scaled(SPACE_12));
    for (i, a) in entries.take(3).enumerate() {
        let rarity = a
            .global_unlock_percent
            .filter(|p| (0.0..=100.0).contains(p))
            .map(|p| format!("{p:.1}% of players"));
        let day = a
            .unlocked_at_utc
            .as_deref()
            .and_then(|iso| iso.get(..10))
            .map(|day| crate::settings_state::backup_day_label(day, ""))
            .filter(|day| !day.is_empty());
        let note = rarity.or(day);
        let mut title = caption;
        title.weight = type_section().weight;
        list =
            list.child(
                row()
                    .key(format!("gp2-unlock-{i}"))
                    .w_full()
                    .center_y()
                    .gap(scaled(SPACE_12))
                    .help(match &note {
                        Some(note) => format!("{} · {note}", a.name),
                        None => a.name.clone(),
                    })
                    .child(
                        el().size(badge, badge)
                            .radius(RADIUS_PILL)
                            .fill(exo_kit::selected_fill())
                            .center()
                            .child(exo_kit::icon_trophy_filled(scaled(SPACE_16) * ramp, FG)),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(text(a.name.clone()).font(title).color(FG).truncate())
                            .children(note.map(|note| {
                                text(note).font(caption).color(fg_secondary()).truncate()
                            })),
                    ),
            );
    }
    Some(list)
}

fn text_width(value: &str, font: rune::TextStyle) -> f32 {
    let measured = rune::text::measure(value, &[], font, None).0;
    if measured > 0.0 {
        measured
    } else {
        value.chars().count() as f32 * font.size * 0.58
    }
}

pub(super) fn facts_strip(
    tiles: &[Tile],
    details: Option<&GameDetails>,
    width: f32,
    ramp: f32,
) -> Option<El> {
    if tiles.is_empty() {
        return None;
    }
    let value_font = tile_value_style(ramp);
    let label_font = type_detail();
    let gap = scaled(SPACE_48);
    let widest = (scaled(360.0) * ramp).min(width);
    let mut lines: Vec<Vec<(f32, &Tile)>> = vec![Vec::new()];
    let mut used = 0.0;
    for tile in tiles {
        let cell = text_width(&tile.value, value_font)
            .max(text_width(&tile.label, label_font))
            .ceil()
            .clamp(scaled(SPACE_96).min(widest), widest);
        if used > 0.0 && used + gap + cell > width {
            lines.push(Vec::new());
            used = 0.0;
        }
        used += cell + if used > 0.0 { gap } else { 0.0 };
        if let Some(line) = lines.last_mut() {
            line.push((cell, tile));
        }
    }
    let cell = |(cell_w, tile): (f32, &Tile)| {
        let mut block = col()
            .key(tile.key)
            .role("group")
            .label(format!("{}: {}", tile.label, tile.value))
            .w(cell_w)
            .child(
                text(tile.label.clone())
                    .key(format!("{}-label", tile.key))
                    .font(label_font)
                    .color(fg_secondary())
                    .w_full()
                    .truncate(),
            )
            .child(
                text(tile.value.clone())
                    .key(format!("{}-value", tile.key))
                    .font(value_font)
                    .color(FG)
                    .w_full()
                    .mt(scaled(SPACE_4))
                    .help_when_truncated(tile.value.clone())
                    .truncate(),
            );
        if tile.playtime
            && let Some(weeks) = weekly_minutes(details)
        {
            block = block.child(
                el().w_full()
                    .mt(scaled(SPACE_8))
                    .child(week_graph(weeks, ramp)),
            );
        }
        block
    };
    Some(
        col()
            .key("gp2-details-card")
            .role("group")
            .label("Details")
            .w(width)
            .gap(scaled(SPACE_24))
            .children(lines.into_iter().map(|line| {
                row()
                    .w_full()
                    .items_start()
                    .gap(gap)
                    .children(line.into_iter().map(cell))
            })),
    )
}

pub(super) fn pending_facts(width: f32) -> El {
    row()
        .key("gp2-details-card")
        .role("group")
        .label("Loading details")
        .w(width)
        .items_start()
        .gap(scaled(SPACE_48))
        .children((0..4).map(|i| {
            col()
                .key(format!("gp2-details-skeleton-{i}"))
                .w(scaled(SPACE_96))
                .gap(scaled(SPACE_8))
                .child(Skeleton::line(scaled(64.0)))
                .child(Skeleton::line(scaled(88.0)))
        }))
}

pub(super) fn achievements_section(
    s: &AppState,
    details: Option<&GameDetails>,
    width: f32,
    ramp: f32,
    pulse: bool,
) -> Option<El> {
    let has_rows = s
        .game_extras
        .as_ref()
        .is_some_and(|ex| !ex.achievements.is_empty());
    let loading = s.game_page.extras_loading;
    let counts = achievement_counts(s, details);
    let block = col()
        .key("gp2-achievements")
        .role("group")
        .label("Achievements")
        .w(width);
    let Some((unlocked, total)) = counts.filter(|_| !loading || has_rows) else {
        if !loading {
            return None;
        }
        return Some(
            block
                .child(section_head(
                    "gp2-achievements-heading",
                    "Achievements",
                    None,
                ))
                .child(
                    row()
                        .key("gp2-achievements-loading")
                        .role("status")
                        .busy(true)
                        .center_y()
                        .gap(SPACE_8)
                        .mt(scaled(SPACE_8))
                        .child(exo_kit::spinner("gp2-loading-awards", 16.0, FG))
                        .child(
                            text("Loading achievements…")
                                .font(type_detail())
                                .color(fg_secondary()),
                        ),
                ),
        );
    };
    let percent = achievement_percent(unlocked, total);
    let see_all = Btn::plain("gp2-see-all", "See all")
        .compact()
        .pad_x(0.0)
        .on_press(move |s: &mut AppState| {
            s.game_page.achievements_open = true;
            if !has_rows {
                s.reload_achievements();
            }
        });
    let mut summary = row()
        .w_full()
        .center_y()
        .gap(scaled(SPACE_12))
        .mt(scaled(SPACE_4))
        .child(
            text(format!("{percent}%"))
                .key("gp2-achievements-percent")
                .font(tile_value_style(ramp))
                .color(FG),
        )
        .child(
            text(format!("{unlocked} of {total} unlocked"))
                .key("gp2-achievements-count")
                .font(type_detail())
                .color(fg_secondary())
                .min_w(0.0)
                .truncate(),
        );
    if loading && !pulse {
        summary = summary
            .child(exo_kit::spinner("gp2-refresh-awards", 16.0, FG).label("Loading achievements…"));
    }
    if pulse {
        summary = summary.child(
            row()
                .key("gp2-achievement-pulse")
                .center_y()
                .child(exo_kit::icon_check(14.0, exo_kit::good()).key("gp2-achievement-check"))
                .child(text("+1").font(type_detail()).color(exo_kit::good()))
                .transition(exo_kit::answer_transition(true)),
        );
    }
    let mut block = block
        .child(section_head(
            "gp2-achievements-heading",
            "Achievements",
            Some(see_all),
        ))
        .child(summary)
        .child(
            el().key("gp2-achievements-bar")
                .mt(scaled(SPACE_12))
                .child(exo_kit::progress_bar(width, percent as f32 / 100.0)),
        );
    if let Some(list) = recent_unlocks(details, ramp) {
        block = block.child(el().mt(scaled(SPACE_24)).w_full().child(list));
    }
    Some(block)
}

pub(super) fn achievements_sheet(s: &AppState) -> El {
    let mut sheet = ModalHost::new("gp2-achievements-sheet", |s: &mut AppState| {
        s.game_page.achievements_open = false;
    })
    .title("Achievements")
    .width(scaled(640.0))
    .max_h(scaled(640.0))
    .return_focus("gp2-see-all");
    let rows = s
        .game_extras
        .as_ref()
        .map(|ex| ex.achievements.as_slice())
        .unwrap_or_default();
    if rows.is_empty() {
        sheet = sheet.child(if s.game_page.extras_loading {
            exo_kit::LoadingState::new("gp2-loading-awards", "Loading achievements…").build()
        } else {
            Btn::plain("gp2-retry-awards", "Retry loading achievements")
                .on_press(AppState::reload_achievements)
        });
    }
    for (i, award) in rows.iter().enumerate() {
        let hidden = award.hidden && !award.unlocked;
        let title = if hidden {
            "Hidden achievement"
        } else {
            award.name.trim()
        };
        let mut copy = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(SPACE_4)
            .child(text(title.to_owned()).font(type_section()).color(FG).wrap());
        if !hidden && !award.description.trim().is_empty() {
            copy = copy.child(
                text(award.description.trim().to_owned())
                    .font(type_body())
                    .color(fg_secondary())
                    .wrap(),
            );
        }
        let date = award
            .unlocked_at_utc
            .as_deref()
            .filter(|_| award.unlocked)
            .and_then(|iso| iso.get(..10))
            .map(|day| crate::settings_state::backup_day_label(day, ""));
        let rarity = award
            .global_unlock_percent
            .filter(|p| (0.0..=100.0).contains(p))
            .map(|p| format!("{p:.1}% of players"));
        let detail = date
            .into_iter()
            .chain(rarity)
            .collect::<Vec<_>>()
            .join(" · ");
        if !detail.is_empty() {
            copy = copy.child(
                text(detail)
                    .font(type_detail())
                    .color(fg_secondary())
                    .wrap(),
            );
        }
        let state = if award.unlocked { "Unlocked" } else { "Locked" };
        sheet = sheet.child(
            row()
                .key(format!("gp2-award-{i}"))
                .w_full()
                .gap(SPACE_16)
                .center_y()
                .child(copy)
                .child(text(state).font(type_detail()).color(if award.unlocked {
                    exo_kit::good()
                } else {
                    fg_secondary()
                })),
        );
    }
    sheet
        .build()
        .on_key(|_: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
            const SCROLL: &str = "gp2-achievements-sheet-scroll";
            match ev.key {
                rune::Key::Up | rune::Key::PageUp => tx.scroll_page(SCROLL, -1),
                rune::Key::Down | rune::Key::PageDown => tx.scroll_page(SCROLL, 1),
                rune::Key::Home => tx.scroll_to_y(SCROLL, 0.0),
                rune::Key::End => tx.scroll_to_bottom(SCROLL),
                _ => return false,
            }
            true
        })
}
