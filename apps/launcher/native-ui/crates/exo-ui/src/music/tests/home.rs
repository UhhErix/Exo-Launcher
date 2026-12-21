use super::*;

#[test]
fn music_home_matches_the_1080p_design_title_picks_shelves_and_dock() {
    let mut state = stage_proof::base();
    let sample_section = state.media.music_home_sections[0].clone();
    state.media.music_home_sections = vec![
        PlayerSection {
            title: "Best new songs".into(),
            ..sample_section.clone()
        },
        PlayerSection {
            title: "New this week".into(),
            items: sample_section.items.iter().rev().cloned().collect(),
            ..sample_section
        },
    ];
    let rt = settled(state, (1920.0, 1080.0), 1.0);
    let view_w = rt.viewport().0;
    let left = room_gutter(view_w);
    let right = view_w - left;

    assert!(rt.presented("music-sidebar").is_none(), "no sidebar");
    let searches = rt
        .elements()
        .iter()
        .filter(|e| e.key.as_deref() == Some("music-search-input"))
        .count();
    assert_eq!(searches, 1, "the room has one search field");

    let title = rect_of(&rt, "music-page-title");
    assert!(
        rt.presented("music-service").is_none(),
        "Music pages do not show an in-page service switcher"
    );
    assert!(
        (title[0] - left).abs() <= 1.0 && title[1] >= TOP_BAR_ROOM_INSET,
        "the Home title starts on the left gutter: {title:?}"
    );

    let (columns, width) = pick_columns(Frame::of(&rt.state, 1.0, Ground::Void));
    let picks: Vec<[f32; 4]> = (0..columns)
        .map(|i| rect_of(&rt, &format!("music-pick-{i}")))
        .collect();
    assert!(
        rt.presented(&format!("music-pick-{columns}")).is_none(),
        "top picks are one row"
    );
    assert!(
        (picks[0][0] - left).abs() <= 1.0
            && picks[0][1] > title[1] + title[3]
            && (picks[columns - 1][0] + picks[columns - 1][2] - right).abs() <= columns as f32,
        "top picks span the content grid under the title: {picks:?}"
    );
    for (i, pick) in picks.iter().enumerate() {
        let art = rect_of(&rt, &format!("music-pick-art-{i}"));
        let band = rect_of(&rt, &format!("music-pick-band-{i}"));
        let reason = rect_of(&rt, &format!("music-pick-reason-{i}"));
        assert!(
            (pick[2] - width).abs() <= 0.5
                && (art[2] - art[3]).abs() <= 0.5
                && (band[1] - art[1] - art[3]).abs() <= 0.5
                && (band[3] - PICK_BAND_H).abs() <= 0.5
                && reason[1] + reason[3] <= pick[1] + 0.5,
            "pick {i} is a reason label, square art and a caption band: {pick:?} {art:?} {band:?} {reason:?}"
        );
    }

    let tiles: Vec<[f32; 4]> = (0..6)
        .map(|i| rect_of(&rt, &format!("music-recent-{i}")))
        .collect();
    let pitch = tiles[1][0] - tiles[0][0];
    assert!((tiles[0][0] - left).abs() <= 1.0, "{tiles:?}");
    assert!(
        tiles[0][1] >= picks[0][1] + picks[0][3],
        "Recently played sits under the top picks: {tiles:?}"
    );
    for pair in tiles.windows(2) {
        assert!(
            (pair[1][2] - pair[0][2]).abs() <= 0.5
                && (pair[1][1] - pair[0][1]).abs() <= 0.5
                && (pair[1][0] - pair[0][0] - pitch).abs() <= 0.5,
            "recent tiles drifted: {tiles:?}"
        );
    }
    let lists = rect_of(&rt, "music-home-library");
    let c1 = rect_of(&rt, "music-card-1-0");
    assert!(
        lists[1] > tiles[0][1] && c1[1] > lists[1] && (c1[0] - left).abs() <= 1.0,
        "Your playlists follows Recently played, then the service shelves: {lists:?} {c1:?}"
    );

    let dock = rect_of(&rt, "music-transport");
    let (dock_left, dock_w) = dock_span(view_w);
    assert!(
        (dock[0] - dock_left).abs() <= 0.5
            && (dock[2] - dock_w).abs() <= 0.5
            && (dock[3] - DOCK_H).abs() <= 0.5
            && (dock[1] + dock[3] - (rt.viewport().1 - DOCK_BOTTOM)).abs() <= 0.5
            && (dock[0] - left).abs() <= 1.0,
        "the dock spans the content grid cleanly 24 px off the bottom: {dock:?}"
    );
    let tabs = rect_of(&rt, "music-dock-tabs");
    let player = rect_of(&rt, "music-transport-bar");
    let search = rect_of(&rt, "music-search-box");
    assert!(
        (tabs[0] - dock[0]).abs() <= 0.5
            && player[0] >= tabs[0] + tabs[2] + DOCK_GAP - 0.5
            && search[0] >= player[0] + player[2] + DOCK_GAP - 0.5
            && (search[0] + search[2] - dock[0] - dock[2]).abs() <= 1.0,
        "tabs, player and search are three capsules in that order: {tabs:?} {player:?} {search:?}"
    );
    assert!(
        rt.presented("music-tab-radio").is_none(),
        "Spotify has no Radio"
    );
    for key in ["music-bar-art", "music-toggle", "music-next"] {
        let part = rect_of(&rt, key);
        assert!(
            part[0] >= player[0] - 0.5
                && part[0] + part[2] <= player[0] + player[2] + 0.5
                && part[1] >= player[1] - 0.5
                && part[1] + part[3] <= player[1] + player[3] + 0.5,
            "{key} stays inside the player capsule: {part:?} player={player:?}"
        );
    }
}

#[test]
fn dock_words_stay_readable_with_white_art_scrolled_under_the_glass() {
    std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(|| {
                use rune::tooling::HeadlessStepperConfig;
                use rune::{App, AppSpec};
                struct GlassOff;
                impl Drop for GlassOff {
                    fn drop(&mut self) {
                        exo_kit::glass::uninstall();
                    }
                }
                let _glass_off = GlassOff;
                let scene = || {
                    let mut state = stage_proof::base();
                    let url = stage_proof::art_url(90);
                    for card in state.media.music_recent.iter_mut() {
                        card.image = url.clone();
                    }
                    for card in state.media.music_library.iter_mut() {
                        card.image = url.clone();
                    }
                    for section in state.media.music_home_sections.iter_mut() {
                        for card in section.items.iter_mut() {
                            card.image = url.clone();
                        }
                    }
                    state
                };
                for (w, h) in [(1280_u32, 720_u32), (1920, 1080)] {
                    let mut state = scene();
                    state.chrome.top_bar_width = w as f32;
                    state.chrome.window_height = h as f32;
                    let mut spec = AppSpec::new(
                        "Exo Launcher",
                        (w as f32, h as f32),
                        AppState::default,
                        shell::view,
                    );
                    spec.fonts = exo_kit::FONTS;
                    spec.families = exo_kit::FONT_FAMILIES;
                    let app =
                        App::new(spec).effect_compositor(exo_kit::glass::compositor());
                    let mut stepper = app
                        .headless_stepper(HeadlessStepperConfig {
                            size: Some((w as f32, h as f32)),
                            scale: 1.0,
                            gpu_timestamps: false,
                            ..HeadlessStepperConfig::default()
                        })
                        .expect("headless stepper");
                    *stepper.state_mut() = state;
                    for _ in 0..6 {
                        stepper.step_frame().expect("step");
                        let rt = stepper.runtime_mut();
                        rt.state.images.borrow_mut().wait_pending();
                        rt.settle_all();
                        rt.invalidate();
                    }
                    for scroll in [0.0_f32, 150.0, 330.0, 520.0] {
                        stepper
                            .runtime_mut()
                            .update(|_, tx| tx.scroll_to_instant("music-main-scroll", 0.0, scroll));
                        for _ in 0..2 {
                            stepper.runtime_mut().invalidate();
                            stepper.step_frame().expect("step");
                        }
                        let frame = stepper.read_rgba_buffer().expect("read frame");
                        let rt = stepper.runtime();
                        assert!(
                            rt.presented("music-dock-shade").is_none(),
                            "the page scrolls under the dock with no shade over it"
                        );
                        let mut worst = f32::MAX;
                        let scale = rt.env().scale;
                        let look = exo_kit::glass::look();
                        for key in [
                            "music-tab-new",
                            "music-tab-playlists",
                            "music-transport-bar",
                            "music-search-box",
                        ] {
                            let r = rect_of(rt, key);
                            let dev = [r[0] * scale, r[1] * scale, r[2] * scale, r[3] * scale];
                            let (cx, cy) = (dev[0] + dev[2] * 0.5, dev[1] + dev[3] * 0.5);
                            assert!(
                                rt.effect_slots().any(|s| {
                                    let [x, y, w, h] = s.rect;
                                    cx >= x
                                        && cx <= x + w
                                        && cy >= y
                                        && cy <= y + h
                                        && exo_kit::glass::is_glass_surface(s)
                                }),
                                "missing glass surface for {key}"
                            );
                            let x0 = dev[0].ceil().max(0.0) as u32;
                            let y0 = dev[1].ceil().max(0.0) as u32;
                            let x1 = (dev[0] + dev[2]).floor().min(frame.width as f32) as u32;
                            let y1 = (dev[1] + dev[3]).floor().min(frame.height as f32) as u32;
                            let mut mask = Vec::new();
                            for item in rt.instances() {
                                let kind = item.params[1];
                                let [l, t, width, height] = item.rect;
                                let kind_ink = kind == rune::render::KIND_GLYPH
                                    || ((kind == rune::render::KIND_IMAGE
                                        || kind == rune::render::KIND_SEGMENT
                                        || kind == rune::render::KIND_TRIANGLE)
                                        && width.max(height) <= 64.0 * scale)
                                    || ((kind == rune::render::KIND_RECT
                                        || kind == rune::render::KIND_GRADIENT)
                                        && width.max(height) <= 32.0 * scale
                                        && item.fill[3] > 0.0
                                        && item.fill[0].max(item.fill[1]).max(item.fill[2]) > 0.4)
                                    || (kind == rune::render::KIND_RECT
                                        && width.min(height) <= 4.0 * scale
                                        && item.fill[3] > 0.0
                                        && item.fill[0].max(item.fill[1]).max(item.fill[2]) > 0.3);
                                if kind_ink {
                                    mask.push([
                                        l - 2.0 * scale,
                                        t - 2.0 * scale,
                                        width + 4.0 * scale,
                                        height + 4.0 * scale,
                                    ]);
                                }
                            }
                            let mut brightest = 0.0_f32;
                            let mut count = 0usize;
                            let radius = dev[3] * 0.5;
                            let (cx0, cy0) = (dev[0] + dev[2] * 0.5, dev[1] + dev[3] * 0.5);
                            let (hw, hh) = (dev[2] * 0.5, dev[3] * 0.5);
                            for py in y0..y1 {
                                for px in x0..x1 {
                                    let fx = px as f32 + 0.5;
                                    let fy = py as f32 + 0.5;
                                    let qx = ((fx - cx0).abs() - hw + radius).max(0.0);
                                    let qy = ((fy - cy0).abs() - hh + radius).max(0.0);
                                    let inner = (radius - 1.0).max(0.0);
                                    if qx * qx + qy * qy > inner * inner {
                                        continue;
                                    }
                                    if mask.iter().any(|[l, t, w, h]| {
                                        fx >= *l && fx <= l + w && fy >= *t && fy <= t + h
                                    }) {
                                        continue;
                                    }
                                    let p = exo_kit::proof::pixel(
                                        &frame.bytes,
                                        frame.width,
                                        px,
                                        py,
                                    );
                                    brightest = brightest
                                        .max(exo_kit::proof::luminance([p[0], p[1], p[2]]));
                                    count += 1;
                                }
                            }
                            assert!(count > 0, "{key} glass body has no un-masked pixels");
                            let ratio = 1.05 / (brightest + 0.05);
                            worst = worst.min(ratio);
                            assert!(
                                ratio >= 4.5,
                                "{w}x{h} scroll {scroll}: white ink on {key} worst body {brightest:.3} is {ratio:.2}:1 ({look:?})"
                            );
                        }
                        assert!(worst.is_finite());
                    }
                }
            })
            .expect("spawn")
            .join()
            .expect("dock readability");
}

fn home_frame_rects(rt: &Runtime<AppState>) -> (Vec<[f32; 4]>, usize) {
    let mut seen: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    for e in rt.elements() {
        let Some(key) = e.key.as_deref() else {
            continue;
        };
        let Some(rest) = key.strip_prefix("music-pick-") else {
            continue;
        };
        if let Ok(index) = rest.parse::<usize>() {
            seen.insert(index);
        }
    }
    let picks = seen.len();
    let rects = [
        "music-page-title",
        "music-main-scroll",
        "music-tab-home",
        "music-transport",
        "music-search-box",
        "music-transport-bar",
        "music-dock-tabs",
    ]
    .iter()
    .map(|k| rect_of(rt, k))
    .collect();
    (rects, picks)
}

fn assert_home_frame(rt: &Runtime<AppState>) {
    // Layout is in view points: the window over the zoom.
    let (w, h) = rt.viewport();
    let (rects, picks) = home_frame_rects(rt);
    let [title, scroll, home, dock, search, player, tabs] = [
        rects[0], rects[1], rects[2], rects[3], rects[4], rects[5], rects[6],
    ];
    let gutter = room_gutter(w);
    let col_w = (w - gutter * 2.0).max(320.0);
    let left = gutter;
    let right = left + col_w;
    assert!(
        rt.presented("music-service").is_none(),
        "Home hides the in-page service switcher at {w}x{h}"
    );
    assert!(
        (title[0] - left).abs() <= 1.0 && scroll[0].abs() <= 0.5 && scroll[2] <= w + 0.5,
        "the page starts at the centered content column with no sidebar at {w}x{h}: title={title:?} scroll={scroll:?} left={left}"
    );
    assert!(
        home[2] >= 28.0 && home[3] >= 28.0,
        "a tab stays a 28 px target at {w}x{h}: {home:?}"
    );
    let (dock_left, dock_w) = dock_span(w);
    assert!(
        (dock[0] - dock_left).abs() <= 0.5
            && (dock[2] - dock_w).abs() <= 0.5
            && dock[0] >= left - 0.5
            && dock[0] + dock[2] <= right + 0.5
            && dock[1] + dock[3] <= h + 0.5
            && (dock[0] + dock[2] * 0.5 - w * 0.5).abs() <= 1.0,
        "the dock stays on the content grid, centered, at {w}x{h}: {dock:?}"
    );
    assert!(
        tabs[0] >= dock[0] - 0.5
            && tabs[0] + tabs[2] <= player[0] + 0.5
            && player[0] + player[2] <= search[0] + 0.5
            && search[0] + search[2] <= dock[0] + dock[2] + 0.5
            && search[2] >= 90.0
            && player[2] >= DOCK_H,
        "the three capsules sit side by side inside the dock at {w}x{h}: tabs={tabs:?} player={player:?} search={search:?}"
    );
    assert!(picks >= 1, "no top picks at {w}x{h}");
    for i in 0..picks {
        let pick = rect_of(rt, &format!("music-pick-{i}"));
        assert!(
            pick[0] >= left - 1.0 && pick[0] + pick[2] <= right + 1.0,
            "pick {i} leaves the page at {w}x{h}: {pick:?}"
        );
    }
    for key in ["music-toggle", "music-next"] {
        let part = rect_of(rt, key);
        assert!(
            part[0] >= player[0] - 0.5 && part[0] + part[2] <= player[0] + player[2] + 0.5,
            "{key} leaves the player capsule at {w}x{h}: {part:?} player={player:?}"
        );
    }
}

#[test]
fn music_home_fits_every_window_size_without_clipping_or_sideways_scroll() {
    for (w, h) in ANY_RES {
        let rt = settled(stage_proof::base(), (w, h), 1.0);
        assert_home_frame(&rt);
    }
}

#[test]
fn music_home_resizes_continuously_every_eighty_pixels() {
    let mut w = 900.0;
    while w <= 3840.0 {
        let rt = settled(stage_proof::base(), (w, 720.0), 1.0);
        assert_home_frame(&rt);
        w += 80.0;
    }
}

#[test]
fn music_home_survives_display_scale_and_the_largest_text_size() {
    for (w, h, scale) in [(2560.0_f32, 1440.0_f32, 1.25_f32), (2560.0, 1440.0, 1.5)] {
        let logical = (w / scale, h / scale);
        let rt = settled(stage_proof::base(), logical, scale);
        assert_home_frame(&rt);
    }
    let mut state = stage_proof::base();
    state.set_text_size("large");
    let rt = settled(state, (1920.0, 1080.0), 1.0);
    assert_home_frame(&rt);
    exo_kit::set_text_scale(1.0);
}

#[test]
fn music_loading_skeleton_keeps_the_home_layout_and_names_the_wait() {
    let mut state = AppState::default();
    state.room = Room::Music;
    state.media.music_service = MusicService::Apple;
    state.media.music_room_state = MusicRoomState::Loading;
    state.media.music_nav = MusicNav::Home;
    state.media.music_panel = None;
    state.media.music_immersion = false;
    state.media.music_home_sections.clear();
    state.media.music_recent.clear();
    state.media.music_library.clear();
    state.media.playback = None;
    let rt = settled(state, (2560.0, 1440.0), 1.0);
    let main = rect_of(&rt, "music-wait-main");
    let head = rect_of(&rt, "music-wait-head");
    let title = rect_of(&rt, "music-page-title");
    let status = rect_of(&rt, "music-wait-status");
    let picks = rect_of(&rt, "music-wait-picks");
    let col_left = room_gutter(2560.0);
    assert!(
        main[0].abs() <= 0.5 && rt.presented("music-wait-sidebar").is_none(),
        "the loading skeleton has no sidebar column: {main:?}"
    );
    assert!(
        (title[1] - PAGE_TITLE_TOP).abs() <= 0.5
            && (head[0] - col_left).abs() <= 1.0
            && (status[0] - head[0]).abs() <= 1.0
            && (picks[0] - col_left).abs() <= 1.0
            && rt.presented("music-wait-pick-5").is_some()
            && rt.presented("music-wait-recent-shelf-0").is_some(),
        "the skeleton repeats the Home layout on one header row: head={head:?} title={title:?} status={status:?} picks={picks:?}"
    );
    assert!(
        rt.presented("music-service").is_none()
            && rt.presented("music-wait-bar").is_none()
            && rt.presented("music-transport").is_none()
            && rt.presented("music-change-service").is_none(),
        "the loading state hides the dock and shows no in-page service switcher"
    );
    let a11y = rt.a11y_json();
    assert!(
        a11y.contains("Opening Apple Music…"),
        "the waiting skeleton must name what it is opening: {a11y}"
    );
    assert!(rt.presented("music-pick-0").is_none());
}

#[test]
fn music_header_shares_page_edges_and_one_line() {
    for size in [(1280.0, 800.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
        let mut state = AppState::default();
        state.room = Room::Music;
        let rt = settled(state, size, 1.0);
        let title = rect_of(&rt, "music-page-title");
        let mid = |r: [f32; 4]| r[1] + r[3] * 0.5;
        let view_w = rt.viewport().0;
        let gutter = room_gutter(view_w);
        let col_w = (view_w - gutter * 2.0).max(320.0);
        let col_left = gutter;
        let col_right = col_left + col_w;
        assert!(
            rt.presented("music-lib-create").is_none() && rt.presented("music-service").is_none(),
            "Home header omits the Library create button and service switcher at {size:?}"
        );
        assert!(
            (title[0] - col_left).abs() <= 1.0,
            "the title starts at the centered content column at {size:?}: {title:?}"
        );

        let mut lib_state = AppState::default();
        lib_state.room = Room::Music;
        lib_state.media.music_nav = MusicNav::Library;
        let rt_lib = settled(lib_state, size, 1.0);
        let lib_title = rect_of(&rt_lib, "music-page-title");
        let create = rect_of(&rt_lib, "music-lib-create");
        assert!(
            rt_lib.presented("music-service").is_none(),
            "Library header omits the service switcher at {size:?}"
        );
        assert!(
            lib_title[0] + lib_title[2] <= create[0] + 0.5
                && (create[0] + create[2] - col_right).abs() <= 1.0
                && (mid(lib_title) - mid(create)).abs() <= 1.5,
            "Library header places create on the right edge of the single header row at {size:?}: {lib_title:?} {create:?}"
        );
    }
}

#[test]
fn home_scrolled_to_end_clears_dock_at_1080p_and_1440p() {
    for (w, h) in [(1920.0_f32, 1080.0_f32), (2560.0, 1440.0)] {
        for full in [false, true] {
            let mut s = stage_proof::base();
            if !full {
                s.media.music_home_sections.truncate(1);
            }
            let mut rt = settled(s, (w, h), 1.0);
            let dock = rect_of(&rt, "music-transport");
            let main_scroll = rect_of(&rt, "music-main-scroll");
            for _ in 0..60 {
                rt.wheel_xy(
                    main_scroll[0] + main_scroll[2] * 0.5,
                    main_scroll[1] + main_scroll[3] * 0.5,
                    0.0,
                    -450.0,
                );
                rt.frame(1.0 / 60.0);
            }
            rt.settle_all();
            rt.frame(3.0);
            let last_key = if full {
                "music-shelf-1"
            } else {
                "music-home-library"
            };
            let last_shelf = rect_of(&rt, last_key);
            assert!(
                last_shelf[1] + last_shelf[3]
                    <= dock[1] - (DOCK_RESERVE - DOCK_BOTTOM - DOCK_H) + 1.0,
                "{w}x{h} full={full}: last home shelf {last_shelf:?} does not clear dock {dock:?}"
            );
        }
    }
}

#[test]
fn signed_out_music_room_shows_signin_and_change_service() {
    let mut state = AppState::default();
    state.room = Room::Music;
    state.media.music_service = MusicService::Apple;
    state.media.music_room_state = MusicRoomState::SignedOut;

    let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("music-sign-in-btn").is_some());
    assert!(rt.find("music-change-service").is_some());

    let (x, y) = rt.find("music-change-service").expect("change service");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.settings_open);
    assert_eq!(rt.state.room, Room::Music);
    assert_eq!(
        rt.state.pc.settings_section,
        crate::settings_state::SettingsSection::General
    );
    rt.settle_all();
    assert!(
        rt.find("set-music-service-select").is_some(),
        "Change in Settings opens Settings where the Music service picker lives"
    );
}

#[test]
fn v7_music_dock_clears_open_side_panels_and_uses_sentence_case() {
    for (w, h) in [
        (1280.0_f32, 720.0_f32),
        (1280.0, 800.0),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3440.0, 1440.0),
    ] {
        for panel in [MusicPanel::Sound, MusicPanel::Queue] {
            let mut state = stage_proof::base();
            state.media.music_panel = Some(panel);
            state.media.music_sound_spotify = Some(exo_rpc::SpotifyAudio {
                quality: Some(4),
                crossfade: true,
                crossfade_ms: 6000,
                gapless: true,
                auto_mix: false,
                normalize: true,
                smart_shuffle: Some(true),
                mono: false,
                ..Default::default()
            });
            let tracks: Vec<exo_rpc::PlayerTrack> = (0..6)
                .map(|i| exo_rpc::PlayerTrack {
                    uri: format!("spotify:track:{i}"),
                    uid: format!("uid-{i}"),
                    title: format!("Song {i}"),
                    playable: true,
                    ..Default::default()
                })
                .collect();
            state.media.music_queue_data = Some(exo_rpc::PlayerViewData {
                current: Some(tracks[0].clone()),
                queued: tracks[1..3].to_vec(),
                next: tracks[3..5].to_vec(),
                ..Default::default()
            });
            let rt = settled(state, (w, h), 1.0);
            let dock = rect_of(&rt, "music-transport");
            let side = rect_of(&rt, "music-side-panel");
            let main_w = rt.viewport().0 - side[2];
            assert!(
                dock[0] + dock[2] <= side[0] + 0.5,
                "{w}x{h} {panel:?}: dock {dock:?} collides with side panel {side:?}"
            );
            assert!(
                (dock[0] + dock[2] * 0.5 - main_w * 0.5).abs() <= 1.5,
                "{w}x{h} {panel:?}: dock {dock:?} must center in main_w={main_w}"
            );
            let view_h = rt.viewport().1;
            assert!(
                (side[1] + side[3] - view_h).abs() <= 1.0,
                "{w}x{h} {panel:?}: side panel {side:?} should fill to window bottom {view_h}"
            );
            let a11y = rt.a11y_json();
            if panel == MusicPanel::Sound {
                assert!(a11y.contains("Auto mix") && a11y.contains("Smart shuffle"));
                assert!(!a11y.contains("AutoMix") && !a11y.contains("Smart Shuffle"));
            } else {
                let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
                assert!(texts.iter().any(|t| t == "Queued"));
                assert!(texts.iter().any(|t| t == "Playing next"));
                assert!(!texts.iter().any(|t| t == "Next in queue" || t == "Next up"));
            }
        }
    }
}
