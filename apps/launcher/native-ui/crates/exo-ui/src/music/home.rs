use super::cards::{
    CardSource, card_subtitle, cover_play, open_card_ref, responsive_columns, shelf_with_source,
};
use super::*;

pub(crate) fn pick_columns(f: Frame) -> (usize, f32) {
    let featured = (f.content_w / 8.0).clamp(PICK_MIN_W, 320.0);
    responsive_columns(f.content_w, featured, MUSIC_TILE_GAP)
}

struct TopPick<'a> {
    sec: usize,
    item: usize,
    card: &'a PlayerCard,
    reason: Option<&'a str>,
}

fn top_pick_entries(s: &AppState, limit: usize) -> Vec<TopPick<'_>> {
    let sections = &s.media.music_home_sections;
    let labeled = sections.iter().filter(|x| !x.items.is_empty()).count() > 1;
    let deepest = sections.iter().map(|x| x.items.len()).max().unwrap_or(0);
    let mut picks: Vec<TopPick<'_>> = Vec::with_capacity(limit);
    'fill: for depth in 0..deepest {
        for (sec_idx, section) in sections.iter().enumerate() {
            if picks.len() >= limit {
                break 'fill;
            }
            let Some(card) = section.items.get(depth) else {
                continue;
            };
            if card.uri.is_empty()
                || card.kind == "folder"
                || picks.iter().any(|seen| seen.card.uri == card.uri)
            {
                continue;
            }
            let reason = section.title.trim();
            picks.push(TopPick {
                sec: sec_idx,
                item: depth,
                card,
                reason: (labeled && !reason.is_empty()).then_some(reason),
            });
        }
    }
    picks
}

#[cfg(test)]
pub(crate) fn top_picks(s: &AppState, limit: usize) -> Vec<(&PlayerCard, Option<&str>)> {
    top_pick_entries(s, limit)
        .into_iter()
        .map(|p| (p.card, p.reason))
        .collect()
}

fn pick_card(s: &AppState, f: Frame, j: usize, pick: &TopPick<'_>, width: f32, labels: bool) -> El {
    let card = pick.card;
    let card_ref = CardRef::Home(pick.sec, pick.item);
    let img = lookup_art_image(s, &card.image, width, f.scale)
        .filter(|img| img.is_ready() && img.error().is_none());
    let sub = card_subtitle(card);
    let label = if sub.is_empty() {
        card.title.clone()
    } else {
        format!("{}, {sub}", card.title)
    };
    let hover_key = format!("music-pick-{j}");
    let visible_play = s.media.music_hover_card.as_deref() == Some(hover_key.as_str())
        || s.media.music_hover_control.as_deref() == Some(hover_key.as_str());
    let play = cover_play(
        format!("music-pick-play-{j}"),
        &card.title,
        card_ref.clone(),
        hover_key.clone(),
        visible_play,
    );
    let menu_ref = card_ref.clone();
    let bleed_art = img.clone();
    let art_hover_key = hover_key.clone();
    let art = el()
        .key(format!("music-pick-art-{j}"))
        .size(width, width)
        .fill(BG)
        .center()
        .on_hover_change(move |s: &mut AppState, inside, _| {
            if inside {
                s.media.music_hover_card = Some(art_hover_key.clone());
            } else if s.media.music_hover_card.as_deref() == Some(art_hover_key.as_str()) {
                s.media.music_hover_card = None;
            }
        })
        .child(render_art_image(
            img,
            Some(width),
            0.0,
            is_liked_card(s, card),
        ))
        .child(
            el().pin(None, None, Some(12.0), Some(12.0))
                .group_opacity(0.0, 1.0)
                .child(play),
        );
    let caption_text = col()
        .w_full()
        .h_full()
        .px(CARD_PAD)
        .gap(SPACE_2)
        .justify_center()
        .child(
            text(card.title.clone())
                .font(if width >= 280.0 {
                    exo_kit::type_panel_title()
                } else {
                    type_row_title()
                })
                .color(FG)
                .w_full()
                .truncate(),
        )
        .children((!sub.is_empty()).then(|| {
            text(sub)
                .font(if width >= 280.0 {
                    type_body()
                } else {
                    type_detail()
                })
                .color(fg_on_art_body())
                .w_full()
                .truncate()
        }));
    let mut words = el()
        .key(format!("music-pick-band-{j}"))
        .w(width)
        .h(PICK_BAND_H)
        .fill(BG);
    if let Some(loaded) = bleed_art {
        let darken = pick_bleed_darken(loaded.pixels());
        let wash = pick_bleed_wash(loaded.pixels());
        words = words
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(&wash, SurfaceFit::Fill)
                    .inert()
                    .a11y_hidden(),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(BG.alpha(darken))
                    .inert()
                    .a11y_hidden(),
            );
    } else {
        words = words.fill(exo_kit::placeholder_fill());
    }
    let words = words.child(caption_text);
    let tile = focus_rings(
        col()
            .key(format!("music-pick-{j}"))
            .role("button")
            .label(label)
            .w(width)
            .radius(RADIUS_COVER)
            .clip_rounded(RADIUS_COVER)
            .hit()
            .cursor(Cursor::Pointer)
            .focusable(true)
            .hover_group()
            .press_on_down()
            .on_press(open_card_ref(card_ref))
            .on_secondary_press(move |s: &mut AppState, p, _| {
                if let Some(c) = menu_ref.resolve(s).cloned() {
                    s.media.music_menu = Some(MusicMenu::CardMore {
                        card: c,
                        point: (p.x, p.y),
                    });
                }
            })
            .child(art)
            .child(words),
        RADIUS_COVER,
    );
    let mut cell = col().key(format!("music-pick-cell-{j}")).w(width);
    if labels {
        cell = cell.child(
            row().w(width).h(PICK_LABEL_H).child(
                text(pick.reason.unwrap_or_default().to_string())
                    .key(format!("music-pick-reason-{j}"))
                    .font(if width >= 280.0 {
                        type_body()
                    } else {
                        type_detail()
                    })
                    .color(fg_secondary())
                    .w_full()
                    .truncate(),
            ),
        );
    }
    cell.child(tile)
}

fn picks_section(s: &AppState, f: Frame, picks: &[TopPick<'_>], width: f32) -> El {
    let labels = picks.iter().any(|p| p.reason.is_some());
    col()
        .key("music-top-picks")
        .w_full()
        .child(
            kit_shelf_head("Top picks for you", None)
                .key("music-top-picks-head")
                .min_h(CONTROL_H),
        )
        .child(el().h(SHELF_HEAD_TO_CONTENT))
        .child(
            row().w_full().gap(MUSIC_TILE_GAP).items_start().children(
                picks
                    .iter()
                    .enumerate()
                    .map(|(j, pick)| pick_card(s, f, j, pick, width, labels)),
            ),
        )
}

fn recent_section(s: &AppState, f: Frame) -> El {
    shelf_with_source(
        s,
        f,
        Shelf {
            id: "music-recent-shelf".into(),
            key: "music-recent".into(),
            title: "Recently played",
            items: &s.media.music_recent,
            more: None,
            whole: false,
        },
        CardSource::Recent,
    )
}

fn waiting_for_home_library(s: &AppState) -> bool {
    let media = &s.media;
    !media.music_home_sections.is_empty()
        && media.music_library.is_empty()
        && !media.music_library_loaded
        && media.music_home_has_library != Some(false)
        && media.music_library_error.is_none()
        && (media.music_library_inflight.is_some()
            || (media.music_home_cached && media.music_room_state == MusicRoomState::Loading))
}

fn home_library_section(s: &AppState, f: Frame, show_empty: bool) -> Option<El> {
    if s.media.music_library.is_empty() {
        if show_empty {
            return Some(
                el().key("music-home-library-empty")
                    .w_full()
                    .h(shelf_rest_h(f))
                    .center()
                    .child(
                        el().w_full().max_w(READING_MAX_W).child(
                            EmptyState::new(
                                "Nothing in your library yet",
                                "Save music you like to find it here.",
                            )
                            .action(
                                Btn::plain("music-home-find-music", "Search music")
                                    .on_press_tx(focus_search),
                            )
                            .build(),
                        ),
                    ),
            );
        }
        return waiting_for_home_library(s).then(|| {
            crate::music_pages::shelf_skeleton(f, "music-home-library-wait", 1)
                .h(shelf_rest_h(f))
                .on_mount(|s: &mut AppState, tx| {
                    s.media.music_home_library_reserved = true;
                    tx.live_only();
                })
        });
    }
    let (columns, width) = tile_columns(f);
    let is_list = |c: &PlayerCard| {
        matches!(
            c.kind.as_str(),
            "playlist" | "collection" | "folder" | "episodes"
        )
    };
    let has_lists = s.media.music_library.iter().any(is_list);
    let (title, tab) = if has_lists {
        ("Your playlists", core_filter(s, "playlists"))
    } else {
        ("Your library", None)
    };
    let tiles = s
        .media
        .music_library
        .iter()
        .enumerate()
        .filter(|(_, c)| !has_lists || is_list(c))
        .take(columns)
        .map(|(i, card)| {
            card_tile_ref(
                s,
                f,
                (
                    format!("music-home-list-{i}"),
                    format!("music-home-list-play-{i}"),
                    CardRef::Library(i),
                ),
                card,
                width,
                None,
                None,
            )
        });
    let target = tab.unwrap_or_default();
    let head = shelf_head_link(
        "music-home-library-all",
        title,
        move |s: &mut AppState, _| {
            s.music_show_library(Some(target.clone()));
        },
    )
    .key("music-home-library-head")
    .min_h(CONTROL_H);
    Some(
        col()
            .key("music-home-library")
            .w_full()
            .child(head)
            .child(el().h(SHELF_HEAD_TO_CONTENT))
            .child(tile_rows(columns, tiles)),
    )
}

fn library_action_notice(s: &AppState) -> Option<El> {
    if let Some(banner) = play_error_banner(s) {
        return Some(banner);
    }
    s.media
        .music_library_failed
        .as_ref()
        .map(|fail| text(fail.clone()).font(type_detail()).color(bad()).wrap())
}

/// The word an action left on this card or row ("Copied"), shown in its caption for a moment.
pub(crate) fn said_on_item(s: &AppState, uri: &str) -> Option<String> {
    s.media
        .music_track_feedback
        .as_ref()
        .filter(|(on, _, _, _)| !uri.is_empty() && on == uri)
        .map(|(_, word, _, _)| word.clone())
}

pub(crate) fn library_notices(s: &AppState) -> Option<El> {
    if let Some(ref err) = s.media.music_library_error {
        let has_items = !s.media.music_library.is_empty();
        let words = if has_items {
            "Couldn’t refresh your library.".to_string()
        } else {
            err.clone()
        };
        return Some(
            row()
                .key(if has_items {
                    "music-lib-refresh-error"
                } else {
                    "music-lib-error"
                })
                .w_full()
                .gap(SPACE_12)
                .center_y()
                .child(
                    text(words)
                        .font(type_detail())
                        .color(if has_items { fg_secondary() } else { bad() })
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    Btn::plain("music-lib-retry", "Try again")
                        .compact()
                        .on_press(|s: &mut AppState| s.load_music_library()),
                ),
        );
    }
    library_action_notice(s)
}

struct RestFold {
    top: f32,
    vh: f32,
    open: bool,
}

impl RestFold {
    fn place(&mut self, mut body: El, section: El, height: f32) -> El {
        let fold_y = (self.vh - DOCK_RESERVE).max(0.0);
        if self.open
            && (header_under_dock(self.top, CONTROL_H, self.vh)
                || (self.top >= fold_y && self.top < self.vh))
        {
            body = body.child(
                el().key("music-home-fold")
                    .w_full()
                    .h((self.vh - self.top - SECTION_GAP).max(0.0)),
            );
            self.open = false;
        }
        self.top += height + SECTION_GAP;
        self.open &= self.top < self.vh;
        body.child(section)
    }
}

fn shelf_rest_h(f: Frame) -> f32 {
    let (_, width) = tile_columns(f);
    CONTROL_H + SHELF_HEAD_TO_CONTENT + width + exo_kit::media_tile_caption_height()
}

fn home_body_hash(s: &AppState, f: Frame) -> u64 {
    let mut h = DefaultHasher::new();
    hash_frame(&mut h, f);
    s.effective_reduce_motion().hash(&mut h);
    s.image_cache.is_some().hash(&mut h);
    #[cfg(test)]
    s.images.borrow().len().hash(&mut h);
    s.media.music_home_art_gate.token().hash(&mut h);
    std::mem::discriminant(&s.media.music_service).hash(&mut h);
    s.media.music_home_loading.hash(&mut h);
    waiting_for_home_library(s).hash(&mut h);
    s.media.music_home_error.hash(&mut h);
    s.media.music_library_error.hash(&mut h);
    s.media.music_library_failed.hash(&mut h);
    s.media.music_page_failed.hash(&mut h);
    s.media.music_engine_notice.hash(&mut h);
    s.media.music_last_play_retry.is_some().hash(&mut h);
    s.media
        .music_track_feedback
        .as_ref()
        .map(|(on, word, _, _)| (on.as_str(), word.as_str()))
        .hash(&mut h);
    s.media.music_track_uri.hash(&mut h);
    s.media.music_last_play_request.hash(&mut h);
    // A card's glass play button shows on hover (cover_play's `visible`): the body is rebuilt
    // when the hovered card or control changes, not on every pointer move.
    s.media.music_hover_card.hash(&mut h);
    s.media.music_hover_control.hash(&mut h);
    s.media
        .playback
        .as_ref()
        .filter(|p| p.is_playing())
        .map(|p| p.album.as_str())
        .hash(&mut h);
    match &s.media.music_menu {
        Some(MusicMenu::CardMore { card, .. }) => Some(card.uri.as_str()),
        _ => None,
    }
    .hash(&mut h);
    core_filter(s, "playlists").hash(&mut h);
    s.media.music_home_sections.len().hash(&mut h);
    for sec in &s.media.music_home_sections {
        sec.title.hash(&mut h);
        sec.more
            .as_ref()
            .map(|m| (m.uri.as_str(), m.kind.as_str()))
            .hash(&mut h);
        sec.items.len().hash(&mut h);
        for item in &sec.items {
            hash_card(&mut h, item);
        }
    }
    s.media.music_recent.len().hash(&mut h);
    for item in &s.media.music_recent {
        hash_card(&mut h, item);
    }
    s.media.music_library.len().hash(&mut h);
    for item in &s.media.music_library {
        hash_card(&mut h, item);
    }
    h.finish()
}

pub(super) fn home_body(s: &AppState, f: Frame) -> El {
    if s.media.music_home_loading && s.media.music_home_sections.is_empty() {
        return wait_view(s, f);
    }
    // If this visit already painted a shelf, replace it in place. On the next
    // visit the now-known empty library needs no row at all.
    let show_empty = s.media.music_home_library_reserved
        && s.media.music_library.is_empty()
        && s.media.music_library_loaded
        && s.media.music_library_error.is_none();
    let version = home_body_hash(s, f);
    rune::memo("music-home-body", (version, show_empty), || {
        let _scope = GroundScope::enter(f.ground);
        s.media.music_art_pending.set(false);
        let built = home_body_build(s, f, show_empty);
        s.media
            .music_home_art_gate
            .finish(s.media.music_art_pending.get());
        built
    })
}

fn home_body_build(s: &AppState, f: Frame, show_empty: bool) -> El {
    let mut body = col().w_full().gap(SECTION_GAP);
    let notices = library_action_notice(s);
    let has_any_content = !s.media.music_home_sections.is_empty()
        || !s.media.music_recent.is_empty()
        || !s.media.music_library.is_empty();
    let partial_error = if has_any_content
        && s.media.music_home_sections.is_empty()
        && s.media
            .music_home_error
            .as_deref()
            .is_some_and(|m| !m.trim().is_empty())
    {
        Some(
            row()
                .key("music-home-partial-error")
                .w_full()
                .gap(ACTION_GAP)
                .center_y()
                .child(
                    text("Couldn’t load Home recommendations.")
                        .font(type_body())
                        .color(fg_secondary())
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    Btn::plain("music-home-retry", "Retry")
                        .compact()
                        .on_press(|s: &mut AppState| s.refresh_music_home()),
                ),
        )
    } else if has_any_content
        && s.media.music_library.is_empty()
        && s.media
            .music_library_error
            .as_deref()
            .is_some_and(|m| !m.trim().is_empty())
    {
        Some(
            row()
                .key("music-home-library-error")
                .w_full()
                .gap(ACTION_GAP)
                .center_y()
                .child(
                    text("Couldn’t load your library.")
                        .font(type_body())
                        .color(fg_secondary())
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    Btn::plain("music-lib-retry", "Try again")
                        .compact()
                        .on_press(|s: &mut AppState| s.load_music_library()),
                ),
        )
    } else {
        None
    };
    let mut fold = RestFold {
        top: PAGE_TITLE_TOP + TITLE_TO_CONTENT_GAP + PAGE_TITLE_H,
        vh: f.vh,
        open: notices.is_none() && partial_error.is_none(),
    };
    body = body.children(notices).children(partial_error);
    let mut has_content = false;
    let single = s.media.music_home_sections.len() == 1;
    let (pick_cols, pick_w) = pick_columns(f);
    let shelf_h = shelf_rest_h(f);
    let picks = top_pick_entries(s, pick_cols);
    if !picks.is_empty() {
        has_content = true;
        let labels = picks.iter().any(|p| p.reason.is_some());
        let height = CONTROL_H
            + SHELF_HEAD_TO_CONTENT
            + if labels { PICK_LABEL_H } else { 0.0 }
            + pick_w
            + PICK_BAND_H;
        body = fold.place(body, picks_section(s, f, &picks, pick_w), height);
    }
    if !s.media.music_recent.is_empty() {
        has_content = true;
        body = fold.place(body, recent_section(s, f), shelf_h);
    }
    if let Some(section) = home_library_section(s, f, show_empty) {
        body = fold.place(body, section, shelf_h);
    }
    for (idx, section) in s.media.music_home_sections.iter().enumerate() {
        let skip = if single { picks.len() } else { 0 };
        if section.items.len() > skip {
            has_content = true;
            let el_sec = shelf_with_source(
                s,
                f,
                Shelf {
                    id: format!("music-shelf-{idx}"),
                    key: format!("music-card-{idx}"),
                    title: &section.title,
                    items: &section.items[skip..],
                    more: section.more.as_ref(),
                    whole: false,
                },
                CardSource::Home {
                    section: idx,
                    offset: skip,
                },
            );
            body = fold.place(body, el_sec, shelf_h);
        }
    }
    if !has_content {
        let failed = s
            .media
            .music_home_error
            .as_deref()
            .filter(|m| !m.trim().is_empty());
        let heading = if failed.is_some() {
            format!("Couldn’t load {} Home", s.media.music_service.label())
        } else {
            "Nothing on Home yet".to_string()
        };
        let detail = failed
            .map(ToString::to_string)
            .unwrap_or_else(|| "Try refreshing to load recommendations.".to_string());
        let stage_h = (f.vh - PAGE_TITLE_TOP - PAGE_TITLE_H - DOCK_RESERVE - SPACE_96).max(200.0);
        body = body.child(
            col().w_full().min_h(stage_h).center().child(
                el().max_w(READING_MAX_W).child(
                    EmptyState::new(heading, detail)
                        .key("music-home-empty-state")
                        .error(failed.is_some())
                        .action(
                            Btn::primary("music-home-retry", "Try again")
                                .on_press(|s: &mut AppState| s.refresh_music_home()),
                        )
                        .build(),
                ),
            ),
        );
    }
    body
}
