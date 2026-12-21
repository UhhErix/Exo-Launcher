use super::*;
use exo_kit::image_canvas::CropRect;
use exo_kit::proof::{Proof, settle};
use rune::{Pixels, Runtime};

fn image(w: u32, h: u32, rgba: Vec<u8>) -> DecodedCapture {
    DecodedCapture {
        path: None,
        pixels: Pixels::from_rgba(w, h, rgba),
        size: [w, h],
        decode_count: 1,
    }
}

fn editor(rt: &mut Runtime<AppState>) -> &mut SnipEditorState {
    let Some(CaptureOverlay::Editor(ed)) = &mut rt.state.media.captures_ui.overlay else {
        panic!("expected an open snip")
    };
    ed
}

fn runtime(image: DecodedCapture) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.chrome.window_focused = true;
    state.open_snip_editor(Default::default(), None, Some(image), None);
    Proof::runtime(state, crate::shell::view, (1280.0, 720.0), 1.0)
}

#[tear_pbt::test(runs = 100)]
fn an_unmarked_crop_only_reads_the_selected_pixels() {
    use tear_pbt::prelude::*;
    let offset = r#gen::u8_range(0..=24);
    property(r#gen::tuple((offset.clone(), offset)), |_, (x, y)| {
        let rgba: Vec<_> = (0..32 * 32)
            .flat_map(|i| [i as u8, i as u8, i as u8, 255])
            .collect();
        let source = image(32, 32, rgba);
        let edits = EditorSnapshot {
            annotations: Vec::new(),
            crop: Some(CropRect {
                x: x.into(),
                y: y.into(),
                w: 8.0,
                h: 8.0,
            }),
        };
        let gray = platform::pixels(&source, &edits, 4096).unwrap();
        assert_eq!(gray.dimensions(), (8, 8), "only the selected region");
        for (col, row, pixel) in gray.enumerate_pixels() {
            assert_eq!(
                pixel.0[0],
                ((y as u32 + row) * 32 + x as u32 + col) as u8,
                "no adjacent pixels"
            );
        }
    })
    .check();
}

#[test]
fn marked_pixels_follow_the_crop_and_large_snips_shrink_without_replacing_the_source() {
    let rgba = [255, 255, 255, 0].repeat(128 * 64);
    let source = image(128, 64, rgba.clone());
    let edits = EditorSnapshot {
        annotations: vec![exo_kit::image_canvas::CanvasAnnotation::Stroke {
            points: vec![[32.0, 20.0], [64.0, 20.0]],
            color: exo_kit::FG,
            width: 8.0,
        }],
        crop: Some(CropRect {
            x: 24.0,
            y: 12.0,
            w: 64.0,
            h: 32.0,
        }),
    };
    let gray = platform::pixels(&source, &edits, 4096).unwrap();
    assert_eq!(gray.dimensions(), (64, 32));
    assert!(gray[(18, 8)].0[0] > 200, "visible stroke inside the crop");
    assert_eq!(gray[(18, 25)].0[0], 0, "transparent white is invisible");
    assert_eq!(
        platform::pixels(&source, &edits, 32).unwrap().dimensions(),
        (32, 16)
    );
    assert_eq!(source.pixels.rgba(), rgba);
}

// Hold the real handoff until the editor has moved on, independent of OS OCR timing.
fn hold(rt: &mut Runtime<AppState>) -> mpsc::Sender<Reading> {
    let ed = editor(rt);
    let target = Target {
        editor: ed.exec_id,
        revision: ed.revision,
        clipboard: platform::clipboard_sequence(),
    };
    let (send, result) = mpsc::channel();
    rt.state.media.captures_ui.text_read = Some(TextRead {
        target: Some(target),
        result,
    });
    send
}

fn finish(rt: &mut Runtime<AppState>) {
    rt.update(|s, tx| assert!(s.poll_snip_text(tx)));
    settle(rt);
    assert!(rt.state.media.captures_ui.text_read.is_none());
}

#[test]
fn late_empty_and_failed_reads_cannot_replace_a_newer_copy() {
    let snip = image(64, 64, [45, 75, 135, 255].repeat(64 * 64));
    let mut rt = runtime(snip.clone());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    clipboard.set_text("keep this");
    let original = clipboard.revision();
    for outcome in [Ok("  \n".into()), Err(FAILED)] {
        hold(&mut rt).send(outcome).unwrap();
        finish(&mut rt);
    }
    drop(hold(&mut rt));
    finish(&mut rt);
    let send = hold(&mut rt);
    editor(&mut rt).set_crop_bounded(Some(CropRect {
        x: 2.0,
        y: 2.0,
        w: 32.0,
        h: 24.0,
    }));
    assert!(rt.state.snip_editor_undo());
    send.send(Ok("before editing".into())).unwrap();
    finish(&mut rt);
    let send = hold(&mut rt);
    rt.state.close_capture_overlay(None);
    rt.state
        .open_snip_editor(Default::default(), None, Some(snip), None);
    send.send(Ok("closed editor".into())).unwrap();
    finish(&mut rt);
    let send = hold(&mut rt);
    let pending = rt.state.media.captures_ui.text_read.as_mut().unwrap();
    let stamp = &mut pending.target.as_mut().unwrap().clipboard;
    *stamp = stamp.wrapping_sub(1);
    send.send(Ok("older than the clipboard".into())).unwrap();
    finish(&mut rt);
    let send = hold(&mut rt);
    rt.state.set_window_focused(false);
    send.send(Ok("no longer focused".into())).unwrap();
    finish(&mut rt);
    assert_eq!(clipboard.revision(), original, "no transient writes");
    let send = hold(&mut rt);
    rt.update(|s, tx| assert!(s.snip_editor_copy(tx)));
    settle(&mut rt);
    let image_copy = clipboard.revision();
    assert!(image_copy > original);
    send.send(Ok("before Copy image".into())).unwrap();
    finish(&mut rt);
    assert_eq!(clipboard.revision(), image_copy);
    assert!(clipboard.content().unwrap().image().is_some());
}

fn copy_text_key() -> rune::KeyEvent {
    rune::KeyEvent {
        key: rune::Key::Command('c'),
        mods: rune::Mods {
            ctrl: true,
            shift: true,
            ..Default::default()
        },
    }
}

#[test]
fn a_repeat_or_placeholder_cannot_start_a_read_and_a_blocked_clipboard_reports_failure() {
    let mut snip = image(16, 16, [80, 120, 160, 255].repeat(16 * 16));
    snip.decode_count = 0;
    let mut rt = runtime(snip.clone());
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("earlier copy");
    rt.use_clipboard(&clipboard);
    settle(&mut rt);
    rt.key(copy_text_key());
    settle(&mut rt);
    assert!(rt.state.media.captures_ui.text_read.is_none());

    snip.decode_count = 1;
    rt.update(move |s, _| s.open_snip_editor(Default::default(), None, Some(snip), None));
    settle(&mut rt);
    assert!(editor(&mut rt).can_read_text());
    rt.repeat_key(copy_text_key());
    settle(&mut rt);
    assert!(rt.state.media.captures_ui.text_read.is_none());

    clipboard.fail_writes(Some("busy"));
    let send = hold(&mut rt);
    rt.key(copy_text_key());
    settle(&mut rt);
    send.send(Ok("recognized".into())).unwrap();
    finish(&mut rt);
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some("earlier copy")
    );
    assert!(
        rt.state
            .answers
            .get("cap-editor-copy-text")
            .and_then(exo_kit::Answer::reason)
            .is_some_and(|r| r.contains("clipboard"))
    );
}

#[test]
fn actions_stay_in_order_while_reading_and_confirming_delete() {
    for w in [640, 860, 960, 1024, 1095, 1280] {
        for large in [false, true] {
            let mut rt = runtime(image(16, 16, [80, 120, 160, 255].repeat(16 * 16)));
            rt.state.settings.text_size = large.then(|| "large".into());
            let ed = editor(&mut rt);
            ed.item.id = "sample".into();
            ed.item.name = "A very long title with a timestamp ".repeat(5);
            rt.set_viewport((w as f32, 540.0), 1.0);
            settle(&mut rt);
            let send = hold(&mut rt);
            rt.update(|_, _| {});
            settle(&mut rt);
            for armed in [false, true] {
                if armed {
                    rt.key(rune::Key::Delete.into());
                    settle(&mut rt);
                    assert!(
                        rt.state
                            .is_confirm_armed(&AppState::capture_delete_confirm_key("sample"))
                    );
                }
                let mut last = 0.0;
                for key in [
                    "cap-editor-copy",
                    "cap-editor-copy-text",
                    "cap-editor-save",
                    "cap-editor-delete",
                    "cap-editor-done",
                ] {
                    let ([x, y, width, height], _) = rt.presented(key).expect(key);
                    assert!(
                        x >= last
                            && x + width <= w as f32 + 0.5
                            && width > 0.0
                            && y >= 0.0
                            && height > 0.0
                            && y + height <= 540.0,
                        "{key} at {w} large={large} armed={armed}: x={x}, width={width}, previous end={last}"
                    );
                    last = x + width;
                }
            }
            drop(send);
        }
    }
}

fn sample_lines(proof: &mut Proof) -> DecodedCapture {
    let mut sheet = Proof::runtime(
        (),
        |_, _| {
            let line = |words| {
                rune::el().size(680.0, 96.0).center().child(
                    rune::text(words)
                        .font(exo_kit::type_hero_title())
                        .color(exo_kit::BG),
                )
            };
            rune::col()
                .size(680.0, 288.0)
                .fill(exo_kit::FG)
                .child(line("Outside crop"))
                .child(line("Hello world"))
                .child(line("Second line"))
        },
        (680.0, 288.0),
        1.0,
    );
    settle(&mut sheet);
    image(680, 288, proof.render(&mut sheet, (680, 288)))
}

#[track_caller]
fn finish_read(rt: &mut Runtime<AppState>) {
    settle(rt);
    let read = rt
        .state
        .media
        .captures_ui
        .text_read
        .take()
        .expect("started recognition");
    let result = read
        .result
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("OCR finished");
    let (send, result_rx) = mpsc::channel();
    send.send(result).unwrap();
    rt.state.media.captures_ui.text_read = Some(TextRead {
        target: read.target,
        result: result_rx,
    });
    finish(rt);
}

#[test]
#[ignore = "requires a Windows OCR language and GPU; uses only generated pixels and an in-memory clipboard"]
fn windows_reads_the_selected_lines_through_the_editor() {
    let sample = sample_lines(&mut Proof::new());
    let rgba = sample.pixels.rgba();
    let mut rt = runtime(sample);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    editor(&mut rt).set_crop_bounded(Some(CropRect {
        x: 0.0,
        y: 96.0,
        w: 680.0,
        h: 192.0,
    }));
    settle(&mut rt);
    let (x, y) = rt.find("cap-editor-copy-text").expect("Copy text control");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    finish_read(&mut rt);
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some("Hello world\nSecond line")
    );
    assert!(editor(&mut rt).is_dirty());
    assert_eq!(editor(&mut rt).image.pixels.rgba(), rgba);

    assert!(rt.state.snip_editor_undo());
    settle(&mut rt);
    rt.key(copy_text_key());
    finish_read(&mut rt);
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some("Outside crop\nHello world\nSecond line")
    );
}

#[test]
#[ignore = "writes responsive editor and recognition state PNGs to EXO_PROOF_DIR"]
fn render_copy_text_proofs() {
    use exo_kit::proof::out_dir;
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let dir = out_dir("exo-snip-text");
    let mut proof = Proof::new();
    let source = sample_lines(&mut proof);
    for size in [
        (640, 400),
        (860, 540),
        (1024, 640),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3440, 1440),
    ] {
        let mut state = AppState::default();
        state.chrome.window_focused = true;
        let item = exo_rpc::CaptureItemDto {
            id: "snip".into(),
            name: "Desktop 2026-12-09 12.10.00".into(),
            kind: "screenshot".into(),
            ..Default::default()
        };
        state.open_snip_editor(item, None, Some(source.clone()), None);
        let mut rt = Proof::runtime(
            state,
            crate::shell::view,
            (size.0 as f32, size.1 as f32),
            1.0,
        );
        settle(&mut rt);
        let button = "cap-editor-copy-text";
        let (x, y) = rt.find(button).expect("Copy text control");
        let path = |stage| dir.join(format!("text-{stage}-{}x{}.png", size.0, size.1));
        proof.save(&mut rt, size, &path("ready"));
        if size == (1280, 720) {
            rt.pointer_move(x, y);
            settle(&mut rt);
            proof.save(&mut rt, size, &path("hover"));
            let tx = hold(&mut rt);
            rt.update(|_, _| {});
            settle(&mut rt);
            proof.save(&mut rt, size, &path("reading"));
            tx.send(Ok(String::new())).unwrap();
            finish(&mut rt);
            proof.save(&mut rt, size, &path("empty"));
        }
    }
}
