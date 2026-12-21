use super::*;

#[test]
fn real_page_fits_every_required_case_size_and_scale() {
    for case in Case::ALL {
        for size in [(2576.0, 1456.0), (1920.0, 1080.0), (1280.0, 720.0)] {
            for scale in [1.0, 1.5] {
                assert_page(case, size, scale);
            }
        }
    }
}

#[test]
fn about_wraps_multiple_lines_and_shows_more_for_newline_clamped_descriptions() {
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    let multiline = "Line one.\nLine two.\nLine three.\nLine four.\nLine five.\nLine six.\nLine seven.\nLine eight.\nLine nine.\nLine ten.";
    if let Some(d) = s.game_details.as_mut() {
        d.description = Some(multiline.into());
    }
    if let Some(d) = s.game_page.details_cache.get_mut("steam:730") {
        d.description = Some(multiline.into());
    }
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);
    let desc = rect(&rt, "gp2-about-text");
    assert!(
        desc[3] >= 3.0 * type_body().line_px() - 0.5,
        "multi-line description must wrap rather than single-line truncate: {desc:?}"
    );
    assert!(
        rt.presented("gp2-about-more").is_some(),
        "a newline-separated description past the line clamp must show More even when total chars are short"
    );
}

#[test]
fn the_page_carries_no_text_source_credit() {
    for s in [
        from_freetogame(fixture(Case::Everything, (1920.0, 1080.0))),
        fixture(Case::Everything, (1920.0, 1080.0)),
    ] {
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        settle(&mut rt);
        assert!(rt.presented("gp2-free-source").is_none());
        assert!(
            texts(&rt).iter().all(|t| !t.contains("FreeToGame")),
            "FreeToGame's credit lives in Settings, About, not beside a game's description"
        );
        assert!(rt.presented("gp2-about-more").is_some());
    }
}
