use super::*;

pub(crate) fn hash_frame(h: &mut impl Hasher, f: Frame) {
    f.vw.to_bits().hash(h);
    f.vh.to_bits().hash(h);
    f.panel_w.to_bits().hash(h);
    f.content_w.to_bits().hash(h);
    f.scale.to_bits().hash(h);
    std::mem::discriminant(&f.ground).hash(h);
    scaled(1.0).to_bits().hash(h);
}

pub(crate) fn hash_card(h: &mut impl Hasher, c: &PlayerCard) {
    c.uri.hash(h);
    c.kind.hash(h);
    c.title.hash(h);
    c.subtitle.hash(h);
    c.image.hash(h);
}

pub(crate) fn lookup_art_image(
    s: &AppState,
    url: &str,
    dim: f32,
    scale: f32,
) -> Option<rune::Image> {
    if url.is_empty() {
        return None;
    }
    if let Some(image) = s.music_remote_image_sized(url, dim, scale) {
        return s
            .drawable_art(image, Some(&s.media.music_art_pending))
            .map(|a| a.0);
    }
    if s.image_cache.is_some()
        && s.remote_cache_dir.is_some()
        && matches!(
            s.remote_image_status(url, dim, scale),
            crate::state::RemoteImageStatus::Loading
        )
    {
        s.media.music_art_pending.set(true);
    }
    None
}

pub(crate) fn render_art(
    s: &AppState,
    url: &str,
    size: Option<f32>,
    radius: f32,
    is_liked: bool,
    scale: f32,
) -> El {
    let img = lookup_art_image(s, url, size.unwrap_or(360.0), scale);
    render_art_image(img, size, radius, is_liked)
}

pub(crate) fn render_art_image(
    img: Option<rune::Image>,
    size: Option<f32>,
    radius: f32,
    is_liked: bool,
) -> El {
    let mut box_el = el().radius(radius);
    if let Some(px) = size {
        box_el = box_el.size(px, px);
    } else {
        box_el = box_el.w_full().aspect_ratio(1.0);
    }
    let glyph = if size.is_none_or(|v| v >= MEDIA_THUMB_OPEN * 2.0) {
        20.0
    } else {
        16.0
    };
    if let Some(loaded) = img {
        #[cfg(test)]
        let box_el = box_el.mark(crate::state::art_mark(&loaded));
        box_el.pixels_fit(loaded.pixels(), SurfaceFit::Fill)
    } else if is_liked {
        box_el
            .fill(exo_kit::placeholder_fill())
            .center()
            .child(icon_heart(glyph, FG, true))
    } else {
        box_el
            .fill(exo_kit::placeholder_fill())
            .center()
            .child(icon_music(glyph, fg_secondary()))
    }
}

pub(crate) fn is_liked_card(s: &AppState, card: &PlayerCard) -> bool {
    card.kind == "collection" || card.title == s.media.music_service.liked_name()
}

pub(crate) fn card_subtitle(card: &PlayerCard) -> String {
    if !card.subtitle.is_empty() {
        return card.subtitle.clone();
    }
    match card.kind.as_str() {
        "artist" => "Artist".to_string(),
        "playlist" | "collection" => "Playlist".to_string(),
        "station" | "radio" => "Station".to_string(),
        "album" => "Album".to_string(),
        "folder" => "Folder".to_string(),
        _ => String::new(),
    }
}

pub(crate) fn card_art(s: &AppState, card: &PlayerCard, size: f32, radius: f32, scale: f32) -> El {
    if card.kind == "folder" {
        return el()
            .size(size, size)
            .radius(radius)
            .fill(exo_kit::placeholder_fill())
            .center()
            .child(icon_folder(16.0, fg_secondary()));
    }
    render_art(
        s,
        &card.image,
        Some(size),
        radius,
        is_liked_card(s, card),
        scale,
    )
}

pub(crate) fn card_is_playing(s: &AppState, card: &PlayerCard) -> bool {
    let Some(pb) = s.media.playback.as_ref().filter(|p| p.is_playing()) else {
        return false;
    };
    if card.uri.is_empty() {
        return false;
    }
    card.uri == s.media.music_track_uri
        || s.media.music_last_play_request.as_deref() == Some(card.uri.as_str())
        || (card.kind == "album" && !pb.album.is_empty() && card.title == pb.album)
}

#[derive(Clone)]
pub(crate) enum CardRef {
    Recent(usize),
    Library(usize),
    Home(usize, usize),
    PageItem(usize),
    Owned(std::rc::Rc<PlayerCard>),
}

impl CardRef {
    pub(super) fn resolve<'a>(&'a self, s: &'a AppState) -> Option<&'a PlayerCard> {
        match self {
            Self::Recent(i) => s.media.music_recent.get(*i),
            Self::Library(i) => s.media.music_library.get(*i),
            Self::Home(sec, i) => s
                .media
                .music_home_sections
                .get(*sec)
                .and_then(|section| section.items.get(*i)),
            Self::PageItem(i) => s
                .media
                .music_page_data
                .as_ref()
                .and_then(|d| d.items.get(*i)),
            Self::Owned(card) => Some(card),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum CardSource {
    Recent,
    Home { section: usize, offset: usize },
    Owned,
}

impl CardSource {
    fn ref_for(self, j: usize, card: &PlayerCard) -> CardRef {
        match self {
            Self::Recent => CardRef::Recent(j),
            Self::Home { section, offset } => CardRef::Home(section, offset + j),
            Self::Owned => CardRef::Owned(std::rc::Rc::new(card.clone())),
        }
    }
}

pub(super) fn open_card_ref(card_ref: CardRef) -> impl Fn(&mut AppState) + 'static {
    move |s: &mut AppState| {
        if let Some(card) = card_ref.resolve(s) {
            let (uri, kind, title) = (card.uri.clone(), card.kind.clone(), card.title.clone());
            s.music_open_card(uri, kind, title);
        }
    }
}

pub(super) fn cover_play(
    key: String,
    title: &str,
    play: CardRef,
    hover_key: String,
    visible: bool,
) -> El {
    let control_hover = hover_key.clone();
    let button = IconBtn::plain(key.clone(), format!("Play {title}"), icon_play(16.0, FG))
        .on_art(true)
        .icon_size(16.0)
        .size_px(MEDIA_TILE_PLAY)
        .on_press(move |s: &mut AppState| {
            if let Some(card) = play.resolve(s).cloned() {
                s.music_play_card(&card);
            }
        })
        .on_hover_change(move |s: &mut AppState, inside, _| {
            if inside {
                s.media.music_hover_control = Some(control_hover.clone());
            } else if s.media.music_hover_control.as_deref() == Some(control_hover.as_str()) {
                s.media.music_hover_control = None;
            }
        });
    if exo_kit::glass::liquid() {
        exo_kit::glass::portal_above_capture(
            format!("{key}-anchor"),
            MEDIA_TILE_PLAY,
            MEDIA_TILE_PLAY,
            button,
            visible,
        )
    } else {
        art_disc(MEDIA_TILE_PLAY, button)
    }
}

pub(crate) fn card_tile_ref(
    s: &AppState,
    f: Frame,
    (key, play_key, card_ref): (String, String, CardRef),
    card: &PlayerCard,
    width: f32,
    more: Option<El>,
    on_secondary: Option<MusicMenu>,
) -> (El, El) {
    let round = card.kind == "artist";
    let radius = if round { RADIUS_PILL } else { RADIUS_COVER };
    let playing = card_is_playing(s, card);
    let targeted = matches!(
        s.media.music_menu,
        Some(MusicMenu::CardMore { card: ref open, .. }) if open.uri == card.uri
    );
    let sub = card_subtitle(card);
    let said = said_on_item(s, &card.uri);
    let meta = match (said.clone(), playing, sub.is_empty()) {
        (Some(word), _, _) => word,
        (None, true, false) => format!("Playing · {sub}"),
        (None, true, true) => "Playing".to_string(),
        (None, false, _) => sub,
    };
    let art = card_art(s, card, width, radius, f.scale);
    let hover_key = key.clone();
    let visible_play = s.media.music_hover_card.as_deref() == Some(key.as_str())
        || s.media.music_hover_control.as_deref() == Some(key.as_str());
    let mut tile = MediaTile::new(key, card.title.clone(), art, width)
        .round(round)
        .selected(targeted)
        .meta(meta)
        .meta_strong(playing || said.is_some())
        .badge(playing.then(playing_badge))
        .more(more);
    if card.kind != "folder" && !card.uri.is_empty() {
        tile = tile.play(cover_play(
            play_key,
            &card.title,
            card_ref.clone(),
            hover_key.clone(),
            visible_play,
        ));
    }
    let open_art = open_card_ref(card_ref.clone());
    let open_caption = open_card_ref(card_ref.clone());
    let menu_ref_art = card_ref.clone();
    let menu_ref_cap = card_ref;
    let art_menu = on_secondary.clone();
    tile.parts_with(
        move |art| {
            let hover_key = hover_key.clone();
            art.on_hover_change(move |s: &mut AppState, inside, _| {
                if inside {
                    s.media.music_hover_card = Some(hover_key.clone());
                } else if s.media.music_hover_card.as_deref() == Some(hover_key.as_str()) {
                    s.media.music_hover_card = None;
                }
            })
            .press_on_down()
            .on_press(open_art)
            .on_secondary_press(move |s: &mut AppState, p, _| {
                let menu = art_menu.clone().or_else(|| {
                    menu_ref_art
                        .resolve(s)
                        .cloned()
                        .map(|c| MusicMenu::CardMore {
                            card: c,
                            point: (p.x, p.y),
                        })
                });
                if let Some(menu) = menu {
                    s.media.music_menu = Some(menu);
                }
            })
        },
        move |caption| {
            caption
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .on_press(open_caption)
                .on_secondary_press(move |s: &mut AppState, p, _| {
                    let menu = on_secondary.clone().or_else(|| {
                        menu_ref_cap
                            .resolve(s)
                            .cloned()
                            .map(|c| MusicMenu::CardMore {
                                card: c,
                                point: (p.x, p.y),
                            })
                    });
                    if let Some(menu) = menu {
                        s.media.music_menu = Some(menu);
                    }
                })
        },
    )
}

pub(crate) struct Shelf<'a> {
    pub id: String,
    pub key: String,
    pub title: &'a str,
    pub items: &'a [PlayerCard],
    pub more: Option<&'a PlayerLink>,
    pub whole: bool,
}

pub(super) fn responsive_columns(width: f32, min_w: f32, gap: f32) -> (usize, f32) {
    let (count, _) = fill_columns(width, min_w, gap);
    let count = count.max(1);
    let each = ((width - (count - 1) as f32 * gap) / count as f32).max(1.0);
    (count, each.floor())
}

pub(crate) fn tile_columns(f: Frame) -> (usize, f32) {
    responsive_columns(f.content_w, cover_min_w(f.vw), MUSIC_TILE_GAP)
}

pub(crate) fn tile_line() -> El {
    row().w_full().gap(MUSIC_TILE_GAP).items_start()
}

pub(crate) fn tile_rows(columns: usize, tiles: impl IntoIterator<Item = (El, El)>) -> El {
    let mut rows = col().w_full().gap(TILE_ROW_GAP);
    let mut tiles = tiles.into_iter();
    while let Some((cover, caption)) = tiles.next() {
        let mut covers = tile_line().child(cover);
        let mut captions = tile_line().child(caption);
        for (cover, caption) in tiles.by_ref().take(columns.saturating_sub(1)) {
            covers = covers.child(cover);
            captions = captions.child(caption);
        }
        rows = rows.child(col().w_full().child(covers).child(captions));
    }
    rows
}

pub(crate) fn shelf(s: &AppState, f: Frame, spec: Shelf<'_>) -> El {
    shelf_with_source(s, f, spec, CardSource::Owned)
}

pub(super) fn shelf_with_source(s: &AppState, f: Frame, spec: Shelf<'_>, source: CardSource) -> El {
    let (columns, width) = tile_columns(f);
    let head = if !spec.title.is_empty() {
        let head_key = format!("{}-head", spec.id);
        let node = match spec.more {
            Some(more) => {
                let uri = more.uri.clone();
                let kind = more.kind.clone();
                let title = spec.title.to_string();
                shelf_head_link(
                    format!("{}-more", spec.id),
                    spec.title,
                    move |s: &mut AppState, _| {
                        s.music_open_card(uri.clone(), kind.clone(), title.clone());
                    },
                )
                .key(head_key)
                .min_h(CONTROL_H)
            }
            None => kit_shelf_head(spec.title, None)
                .key(head_key)
                .min_h(CONTROL_H),
        };
        Some(node)
    } else {
        None
    };
    let shown = if spec.whole {
        spec.items.len()
    } else {
        spec.items.len().min(columns)
    };
    let tiles = spec.items.iter().take(shown).enumerate().map(|(j, card)| {
        card_tile_ref(
            s,
            f,
            (
                format!("{}-{j}", spec.key),
                format!("{}-play-{j}", spec.key),
                source.ref_for(j, card),
            ),
            card,
            width,
            None,
            None,
        )
    });
    let mut section = col().key(spec.id.clone()).w_full();
    if let Some(head) = head {
        section = section.child(head).child(el().h(SHELF_HEAD_TO_CONTENT));
    }
    section.child(tile_rows(columns, tiles))
}

pub(crate) fn shelf_section(s: &AppState, f: Frame, idx: usize, section: &PlayerSection) -> El {
    shelf(
        s,
        f,
        Shelf {
            id: format!("music-shelf-{idx}"),
            key: format!("music-card-{idx}"),
            title: &section.title,
            items: &section.items,
            more: section.more.as_ref(),
            whole: false,
        },
    )
}

pub(crate) fn list_columns(width: f32) -> usize {
    (((width + COLUMN_GAP) / (MEDIA_COLUMN_MIN_W + COLUMN_GAP)).floor() as usize).max(1)
}

pub(crate) fn list_rows(columns: usize, rows: Vec<El>) -> El {
    let gap = COLUMN_GAP - MEDIA_ROW_PAD_X * 2.0;
    let mut grid = col().mx(-MEDIA_ROW_PAD_X);
    let mut line = Vec::with_capacity(columns);
    let mut line_idx = 0usize;
    let cell = |col_idx: usize, node: El| {
        el().key(format!("music-list-cell-{col_idx}"))
            .grow(1.0)
            .w(0.0)
            .min_w(0.0)
            .child(node)
    };
    for node in rows {
        let col_idx = line.len();
        line.push(cell(col_idx, node));
        if line.len() == columns {
            grid = grid.child(
                row()
                    .key(format!("music-list-row-{line_idx}"))
                    .gap(gap)
                    .children(std::mem::take(&mut line)),
            );
            line_idx += 1;
        }
    }
    if !line.is_empty() {
        while line.len() < columns {
            let col_idx = line.len();
            line.push(cell(col_idx, el()));
        }
        grid = grid.child(
            row()
                .key(format!("music-list-row-{line_idx}"))
                .gap(gap)
                .children(line),
        );
    }
    grid
}

pub(crate) fn row_play_button(key: String, card: &PlayerCard) -> El {
    let play = card.clone();
    IconBtn::plain(key, format!("Play {}", card.title), icon_play(16.0, FG))
        .size_px(TRANSPORT_BTN)
        .on_press(move |s: &mut AppState| s.music_play_card(&play))
}

pub(crate) fn library_row(s: &AppState, i: usize, card: &PlayerCard, home: bool, scale: f32) -> El {
    let prefix = if home { "music-home-lib" } else { "music-lib" };
    if !home && s.media.music_folder_naming.as_deref() == Some(card.uri.as_str()) {
        return folder_name_row(s, &format!("music-folder-rename-{i}"));
    }
    let artist = card.kind == "artist";
    let radius = if artist {
        RADIUS_PILL
    } else {
        RADIUS_SMALL_ART
    };
    let key = format!("{prefix}-{i}");
    let more_key = format!("{prefix}-{i}-more");
    let folders = s.media.music_service.has_folders();
    let in_folder = !s.media.music_folder_stack.is_empty();
    let more_open = matches!(
        s.media.music_menu,
        Some(MusicMenu::LibraryRow { ref anchor_key, .. }) if anchor_key == &more_key
    );
    let playing = card_is_playing(s, card);
    let sub = if let Some(word) = said_on_item(s, &card.uri) {
        word
    } else if card.subtitle.is_empty() && artist {
        "Artist".to_string()
    } else {
        card.subtitle.clone()
    };
    let mut art = el().size(MUSIC_ROW_ART, MUSIC_ROW_ART).child(card_art(
        s,
        card,
        MUSIC_ROW_ART,
        radius,
        scale,
    ));
    if playing {
        art = art.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(radius)
                .fill(scrim_fill())
                .center()
                .role("img")
                .label("Playing")
                .child(playing_bars(FG)),
        );
    }
    let pinned = card.pinned.then(|| {
        el().size(16.0, 16.0)
            .role("img")
            .label("Pinned")
            .center()
            .child(icon_pin(12.0, fg_secondary()))
    });
    let mut line = MediaRow::new(key, card.title.clone())
        .height(ROW_H)
        .tag(pinned)
        .lead(art)
        .sub_text(sub);
    if card.kind != "folder" {
        line = line.trailing(el().group_opacity(0.0, 1.0).child(row_play_button(
            if home {
                format!("music-home-lib-play-{i}")
            } else {
                format!("music-lib-play-{i}")
            },
            card,
        )));
    }
    let card_ref = CardRef::Library(i);
    if folders {
        let anchor_key = more_key.clone();
        let more = IconBtn::plain(
            more_key,
            format!("More for {}", card.title),
            icon_more_horiz(16.0, FG),
        )
        .size_px(TRANSPORT_BTN)
        .expanded(more_open)
        .on_press(move |s: &mut AppState| {
            if matches!(
                s.media.music_menu,
                Some(MusicMenu::LibraryRow { anchor_key: ref k, .. }) if k == &anchor_key
            ) {
                s.media.music_menu = None;
            } else if let Some(c) = s.media.music_library.get(i).cloned() {
                s.media.music_menu = Some(MusicMenu::LibraryRow {
                    card: c,
                    in_folder,
                    anchor_key: anchor_key.clone(),
                });
            }
        });
        line = line.trailing(
            el().group_opacity(if more_open { 1.0 } else { 0.0 }, 1.0)
                .child(more),
        );
    }
    let open = open_card_ref(card_ref);
    let menu_anchor = format!("{prefix}-more");
    line.build_with(move |node| {
        node.on_press(open)
            .on_secondary_press(move |s: &mut AppState, p, _| {
                if let Some(c) = s.media.music_library.get(i).cloned() {
                    s.media.music_menu = Some(if folders {
                        MusicMenu::LibraryRow {
                            card: c,
                            in_folder,
                            anchor_key: menu_anchor.clone(),
                        }
                    } else {
                        MusicMenu::CardMore {
                            card: c,
                            point: (p.x, p.y),
                        }
                    });
                }
            })
    })
}

pub(crate) fn folder_name_row(s: &AppState, key: &str) -> El {
    row()
        .w_full()
        .h(ROW_H)
        .px(MEDIA_ROW_PAD_X)
        .gap(SPACE_16)
        .center_y()
        .child(
            el().size(MUSIC_ROW_ART, MUSIC_ROW_ART)
                .radius(RADIUS_SMALL_ART)
                .fill(BG)
                .box_shadow(rune::Shadow {
                    spread: 1.0,
                    color: hairline_strong(),
                    inset: true,
                    ..rune::Shadow::default()
                })
                .center()
                .child(icon_folder(16.0, fg_secondary())),
        )
        .child(
            el().grow(1.0).min_w(0.0).child(text_field_for::<AppState>(
                key,
                text_input(&s.media.music_folder_name_edit, type_body())
                    .key(key)
                    .label("Folder name")
                    .autofocus()
                    .single_line()
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.media.music_folder_name_edit
                    }))
                    .on_submit(|s: &mut AppState, _| s.music_commit_folder_name()),
            )),
        )
}
