use super::*;
use exo_kit::proof::{Proof, out_dir, settle};
use rune::Runtime;

fn info() -> CaptureTrimInfoReply {
    CaptureTrimInfoReply {
        ok: true,
        can_export: true,
        source: Some("test:7:3".into()),
        duration_ms: 30_000,
        keyframes_ms: Some((0..30).map(|i| i * 1000).collect()),
        ..Default::default()
    }
}

#[tear_pbt::test(runs = 100)]
fn dragging_either_cut_past_the_other_never_loses_the_keyframe_or_reverses_time() {
    use tear_pbt::prelude::*;
    let at = r#gen::u8_range(0..=255);
    property(
        r#gen::tuple((at.clone(), at.clone(), at)),
        |_, (a, b, c)| {
            let mut cut = Selection::from_info(info()).unwrap();
            for (start, value) in [(true, a), (false, b), (true, c)] {
                cut.set(start, u64::from(value) * 137);
                assert!(cut.keys.contains(&cut.start), "decodable first frame");
                assert!(
                    cut.start < cut.end && cut.end <= cut.duration,
                    "positive contained interval"
                );
            }
        },
    )
    .check();
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn deliver_info(rt: &mut Runtime<AppState>, request: u64) {
    rt.update(move |s, _| s.trim_info_ready(request, Ok(info())));
    settle(rt);
}

fn drag(rt: &mut Runtime<AppState>, key: &str, fraction: f32) {
    let (x, y) = rt.find(key).expect("cut point");
    let width = rt.presented("cap-trim-rail").unwrap().0[2] - GRIP * 2.0;
    let dx = width * fraction;
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(x + dx, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + dx, y);
    settle(rt);
}

fn current(rt: &Runtime<AppState>) -> &CaptureViewerState {
    let Some(CaptureOverlay::Viewer(v)) = rt.state.media.captures_ui.overlay.as_ref() else {
        panic!("clip was closed");
    };
    v
}

fn deliver_copy(rt: &mut Runtime<AppState>, request: u64) {
    rt.update(move |s, _| {
        s.trim_saved(
            request,
            Ok(CaptureSaveEditReply {
                ok: true,
                item: Some(CaptureItemDto {
                    id: "copy".into(),
                    kind: "clip".into(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        )
    });
    settle(rt);
}

#[test]
fn real_grips_keyboard_playback_and_save_follow_the_selected_range() {
    for size in [(640, 400), (1280, 720), (2560, 1440)] {
        let mut rt = crate::captures_proof::video_viewer(size);
        click(&mut rt, "cap-viewer-trim");
        let request = current(&rt).trim.as_ref().unwrap().request;
        assert!(!current(&rt).video_playing);
        deliver_info(&mut rt, request);
        assert_eq!(current(&rt).trim_bounds(), Some((0.0, 30.0)));
        click(&mut rt, "cap-trim-save");
        assert!(
            !current(&rt).trim.as_ref().unwrap().saving,
            "no full-length duplicate"
        );
        drag(&mut rt, "cap-trim-start", 0.21);
        drag(&mut rt, "cap-trim-end", -0.25);
        assert_eq!(current(&rt).trim_bounds(), Some((6.0, 22.5)));
        rt.update(|_, tx| tx.focus("cap-trim-start", true));
        settle(&mut rt);
        rt.key(Key::Right.into());
        settle(&mut rt);
        assert_eq!(current(&rt).trim_bounds(), Some((7.0, 22.5)));
        let (x, y) = rt.find("cap-trim-seek").expect("single timeline");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert!(
            (current(&rt).video_time - 15.0).abs() < 0.1,
            "scrub inside selection"
        );
        rt.update(|s, _| s.capture_viewer_seek(30.0, false));
        settle(&mut rt);
        assert_eq!(
            current(&rt).video_time,
            22.5,
            "scrubbing stops at the out point"
        );
        click(&mut rt, "cap-viewer-play");
        assert!(current(&rt).video_playing);
        assert_eq!(current(&rt).video_time, 7.0);
        click(&mut rt, "cap-trim-save");
        assert!(current(&rt).trim.as_ref().unwrap().saving);
        rt.update(move |s, _| s.trim_saved(request, Err("interrupted".into())));
        settle(&mut rt);
        assert_eq!(
            current(&rt).trim_bounds(),
            Some((7.0, 22.5)),
            "retry keeps both cuts"
        );
        click(&mut rt, "cap-trim-save");
        deliver_copy(&mut rt, request);
        assert!(rt.presented("cap-trim-save-check").is_some());
        assert_ne!(current(&rt).item.id, "copy", "source remains open");
        assert!(rt.presented("notice-stack").is_none());
        assert!(rt.presented("cap-viewer-video-bar").is_some());
    }
}

#[test]
fn preset_menu_escape_keyboard_and_whole_clip_retry_keep_the_viewer() {
    let _reset = crate::liquid_glass_proof::Frost;
    let _glass = exo_kit::glass::compositor();
    for size in [(640, 400), (1280, 720), (2560, 1440)] {
        let mut rt = crate::captures_proof::video_viewer(size);
        click(&mut rt, "cap-viewer-trim");
        let request = current(&rt).trim.as_ref().unwrap().request;
        assert!(rt.presented(PRESET_KEY).is_none());
        deliver_info(&mut rt, request);
        click(&mut rt, PRESET_KEY);
        crate::floating_glass::check_surface(&rt, &format!("{PRESET_KEY}-menu"));
        for preset in PRESETS {
            let key = format!("{PRESET_KEY}-opt-{}", preset.key);
            let ([x, y, w, h], _) = rt.presented(&key).expect(&key);
            assert!(x >= 0.0 && y >= 0.0 && x + w <= size.0 as f32 && y + h <= size.1 as f32);
        }
        rt.key(Key::Escape.into());
        settle(&mut rt);
        let edit = current(&rt).trim.as_ref().expect("only dismiss the menu");
        assert!(!edit.menu_open && !edit.can_save());
        assert_eq!(edit.preset.key, "lossless");
        rt.update(|_, tx| tx.focus(PRESET_KEY, true));
        settle(&mut rt);
        for key in [Key::Enter, Key::Down, Key::Enter] {
            rt.key(key.into());
            settle(&mut rt);
        }
        let edit = current(&rt).trim.as_ref().unwrap();
        assert_eq!(edit.preset.key, "discord");
        assert!(!edit.menu_open && edit.can_save());
        click(&mut rt, "cap-trim-save");
        rt.key(Key::Escape.into());
        settle(&mut rt);
        assert!(current(&rt).trim.as_ref().expect("saving").saving);
        deliver_copy(&mut rt, request.wrapping_sub(1));
        assert!(current(&rt).trim.as_ref().unwrap().saving, "stale save");
        rt.update(move |s, _| {
            s.move_cut(true, 7000, false);
            s.trim_saved(
                request,
                Ok(CaptureSaveEditReply {
                    message: Some("A game started".into()),
                    ..Default::default()
                }),
            );
        });
        settle(&mut rt);
        assert_eq!(current(&rt).trim_bounds(), Some((0.0, 30.0)));
        let edit = current(&rt).trim.as_ref().unwrap();
        assert!(edit.can_save() && !edit.saving);
        assert_eq!(edit.preset.key, "discord");
        click(&mut rt, "cap-trim-save");
        deliver_copy(&mut rt, request);
        assert!(rt.presented("cap-trim-save-check").is_some());
        assert_ne!(current(&rt).item.id, "copy");
    }
}

#[test]
fn changing_presets_preserves_the_selection_and_legacy_hosts_only_offer_lossless() {
    let mut rt = crate::captures_proof::video_viewer((860, 540));
    click(&mut rt, "cap-viewer-trim");
    let request = current(&rt).trim.as_ref().unwrap().request;
    deliver_info(&mut rt, request);
    drag(&mut rt, "cap-trim-start", 0.21);
    drag(&mut rt, "cap-trim-end", -0.25);
    for key in ["vertical", "youtube", "discord", "lossless"] {
        click(&mut rt, PRESET_KEY);
        click(&mut rt, &format!("{PRESET_KEY}-opt-{key}"));
        let edit = current(&rt).trim.as_ref().unwrap();
        assert!(edit.can_save() && !edit.menu_open);
        assert_eq!(edit.preset.key, key);
        assert_eq!(current(&rt).trim_bounds(), Some((6.0, 22.5)));
    }
    click(&mut rt, "cap-trim-cancel");
    click(&mut rt, "cap-viewer-trim");
    let next = current(&rt).trim.as_ref().unwrap().request;
    rt.update(move |s, _| {
        s.trim_info_ready(
            next,
            Ok(CaptureTrimInfoReply {
                can_export: false,
                ..info()
            }),
        );
    });
    settle(&mut rt);
    assert!(rt.presented(PRESET_KEY).is_none());
    assert!(!current(&rt).trim.as_ref().unwrap().can_save());
    drag(&mut rt, "cap-trim-end", -0.25);
    click(&mut rt, "cap-trim-save");
    assert!(current(&rt).trim.as_ref().unwrap().saving);
    deliver_copy(&mut rt, next);
    assert!(rt.presented("cap-trim-save-check").is_some());
}

#[test]
fn finishing_a_five_second_clip_advances_past_the_last_frame_timestamp() {
    let mut rt = crate::captures_proof::video_viewer((1280, 720));
    rt.update(|s, _| {
        let v = s.trim_viewer().unwrap();
        v.video_duration = 5.0;
        v.video_time = 149.0 / 30.0;
        assert!(v.sync_video_clock(v.video_time, PlayerState::Ended));
        assert_eq!(v.video_time, 5.0);
        v.video_time = 149.0 / 30.0;
        assert!(v.sync_video_clock(5.0, PlayerState::Ready));
        assert!(
            !v.sync_video_clock(5.0, PlayerState::Ready),
            "an idle clock must stop redrawing"
        );
    });
    settle(&mut rt);
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some("cap-viewer-time")
                && e.text.as_deref() == Some("0:05 / 0:05"))
    );
}

#[test]
fn the_out_handle_previews_the_last_retained_picture_and_replays_from_the_start() {
    let mut rt = crate::captures_proof::video_viewer((1280, 720));
    click(&mut rt, "cap-viewer-trim");
    let request = current(&rt).trim.as_ref().unwrap().request;
    deliver_info(&mut rt, request);
    rt.update(|s, _| s.move_cut(true, 3000, false));
    for ms in [7999, 8000, 8001, 8123] {
        rt.update(|s, _| s.move_cut(false, ms, false));
        let cut = current(&rt);
        for fps in [24.0, 30.0, 60.0, 120.0, 30000.0 / 1001.0] {
            let t = cut.trim_preview_time(cut.video_time, Some(1.0 / fps));
            let frame = (t * fps).round();
            let bound = ms as f64 / 1000.0;
            assert!(
                frame / fps < bound && (frame + 1.0) / fps >= bound,
                "frame {frame} is not the last picture before {bound}s at {fps} fps"
            );
        }
        rt.update(|s, _| {
            let v = s.trim_viewer().unwrap();
            let end = v.video_time;
            let target = v.trim_preview_time(end, Some(1.0 / 30.0));
            v.sync_video_clock(target, PlayerState::Ready);
            v.sync_video_clock((target * 30.0).round() / 30.0, PlayerState::Ready);
            assert_eq!(
                v.video_time, end,
                "the decoder must not move the out handle's cursor"
            );
        });
        click(&mut rt, "cap-viewer-play");
        assert_eq!(current(&rt).video_time, 3.0);
    }
}

#[test]
fn reopening_trim_ignores_late_cut_points_and_escape_restores_the_viewer() {
    let mut rt = crate::captures_proof::video_viewer((860, 540));
    click(&mut rt, "cap-viewer-trim");
    let first = current(&rt).trim.as_ref().unwrap().request;
    click(&mut rt, "cap-trim-cancel");
    click(&mut rt, "cap-viewer-trim");
    let second = current(&rt).trim.as_ref().unwrap().request;
    deliver_info(&mut rt, first);
    assert!(current(&rt).trim_bounds().is_none());
    deliver_info(&mut rt, second);
    rt.key(Key::Escape.into());
    settle(&mut rt);
    assert!(current(&rt).trim.is_none());
    assert!(rt.presented("cap-viewer-trim").is_some());
}

impl AppState {
    pub(crate) fn preview_trim_selection(&mut self) {
        self.start_trim();
        let request = self.media.captures_ui.next_editor_id;
        self.trim_info_ready(request, Ok(info()));
        self.move_cut(true, 6100, false);
        self.move_cut(false, 22500, false);
        self.capture_viewer_seek(13.0, false);
    }
}

#[test]
fn a_long_clip_at_large_text_keeps_the_controls_in_order() {
    let mut rt = crate::captures_proof::video_viewer((1280, 720));
    rt.update(|s, _| {
        s.settings.text_size = Some("large".into());
        let v = s.trim_viewer().unwrap();
        v.item.name = "Overtime with an exceptionally long title ".repeat(5);
        v.video_duration = 5400.0;
        s.start_trim();
        let request = s.media.captures_ui.next_editor_id;
        let mut data = info();
        data.duration_ms = 5_400_000;
        s.trim_info_ready(request, Ok(data));
    });
    settle(&mut rt);
    for w in [640, 820, 960, 1280, 3440] {
        rt.set_viewport((w as f32, 540.0), 1.0);
        settle(&mut rt);
        for keys in [
            &["cap-trim-cancel", PRESET_KEY, "cap-trim-save"][..],
            &[
                "cap-viewer-play",
                "cap-trim-start",
                "cap-trim-end",
                "cap-viewer-mute",
                "cap-viewer-volume",
                "cap-viewer-fullscreen",
            ][..],
        ] {
            let mut right = 0.0;
            for &key in keys {
                let ([x, y, width, height], _) = rt.presented(key).expect(key);
                assert!(
                    x >= right - 1.0
                        && x + width <= w as f32 + 1.0
                        && y >= 0.0
                        && y + height <= 541.0
                        && width > 0.0
                        && height > 0.0,
                    "{key} is clipped or overlaps at {w}: {x} {y} {width} {height}, previous end {right}"
                );
                right = x + width;
            }
        }
    }
}

#[test]
#[ignore = "writes trim viewer PNGs to EXO_PROOF_DIR"]
fn render_clip_trim() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let dir = out_dir("exo-clip-trim");
    let mut proof = Proof::new();
    for size in [
        (640, 400),
        (860, 540),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3440, 1440),
    ] {
        let mut rt = crate::captures_proof::video_viewer(size);
        let (x, y) = rt.find("cap-viewer-trim").unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        let mut save = |rt: &mut Runtime<AppState>, step: &str| {
            proof.save(
                rt,
                size,
                &dir.join(format!("trim-{step}-{}x{}.png", size.0, size.1)),
            );
        };
        save(&mut rt, "hover");
        click(&mut rt, "cap-viewer-trim");
        save(&mut rt, "loading");
        let request = current(&rt).trim.as_ref().unwrap().request;
        deliver_info(&mut rt, request);
        drag(&mut rt, "cap-trim-start", 0.21);
        drag(&mut rt, "cap-trim-end", -0.25);
        save(&mut rt, "range");
        click(&mut rt, PRESET_KEY);
        save(&mut rt, "menu");
        click(&mut rt, "cap-trim-preset-opt-vertical");
        save(&mut rt, "vertical");
        click(&mut rt, "cap-trim-save");
        save(&mut rt, "exporting");
        deliver_copy(&mut rt, request);
        click(&mut rt, "cap-viewer-trim");
        let request = current(&rt).trim.as_ref().unwrap().request;
        deliver_info(&mut rt, request);
        drag(&mut rt, "cap-trim-start", 0.21);
        drag(&mut rt, "cap-trim-end", -0.25);
        click(&mut rt, "cap-trim-save");
        save(&mut rt, "saving");
        deliver_copy(&mut rt, request);
        save(&mut rt, "saved");
    }
}
