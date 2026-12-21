use super::*;
use crate::host_recorder::RecordingHost;
use serde_json::{Value, json};

type Screen = Runtime<AppState>;
const SIZE: (u32, u32) = (1280, 720);

fn page(size: (u32, u32), art: bool) -> Screen {
    let mut state = filled();
    state.status = crate::state::HostStatus::Connected;
    if art {
        with_thumbs(&mut state);
        let picture = state
            .images
            .borrow_mut()
            .get(&format!("cap:{}", item(0).id), state.image_cache.as_ref());
        if let Some(Some(picture)) = picture {
            for id in ["reel", "smaller"] {
                state.images.borrow_mut().insert(
                    format!("cap:{id}"),
                    Some(picture.clone()),
                    CacheRoom::Global,
                    1280.0,
                    1.0,
                );
            }
        }
    }
    runtime(state, size)
}

fn click(rt: &mut Screen, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn tile_key(index: usize) -> String {
    format!("cap-tile-{}", item(index).id)
}

fn shows(rt: &Screen, words: &str) {
    let visible = rendered_words(rt).join(" ");
    assert!(visible.contains(words), "missing {words:?} in {visible:?}");
}

fn answered(rt: &Screen, key: &str, words: &str, reason: Option<&str>) {
    let answer = rt.state.answers.get(key);
    assert_eq!(answer.map(exo_kit::Answer::words), Some(words), "{key}");
    assert_eq!(answer.and_then(exo_kit::Answer::reason), reason, "{key}");
}

fn selection(rt: &mut Screen) {
    click(rt, "cap-select");
    click(rt, &tile_key(1));
    shows(rt, "Select at least 2 clips.");
    click(rt, &tile_key(0));
    shows(rt, "2 selected");
    shows(rt, "Make reel");
}

fn progress(rt: &mut Screen, job: &str, percent: u64) {
    let data = json!({"job": job, "percent": percent});
    rt.update(move |s, _| {
        s.apply_host_event(exo_rpc::HostEvent::Raw {
            event: "capture.clipProgress".into(),
            data,
        });
    });
    settle(rt);
}

fn saved(id: &str) -> Value {
    json!({"ok":true,"token":"checked","beforeBytes":48 << 20,
        "item":{"id":id,"name":"New clip","game":"Rocket League","kind":"clip","thumb":"new.jpg",
            "sizeBytes":21 << 20,"durationMs":60000.0,"savedAt":"2026-12-08T08:00:00Z"}})
}

fn info(convert: bool) -> Value {
    json!({"ok":true,"token":"pair","durationMs":60000,"convert":convert})
}

fn attach(rt: &mut Screen, preview: Value, result: Value) -> RecordingHost {
    let host = RecordingHost::responding(move |method, _| {
        Some(Ok(match method {
            "capture.reelInfo" => preview.clone(),
            "capture.reel" | "capture.shrink" => result.clone(),
            "capture.cancelClip" => json!({"ok":true}),
            "capture.replaceShrink" => saved(&item(0).id),
            _ => return None,
        }))
    });
    host.attach(&mut rt.state);
    host
}

fn receive(rt: &mut Screen, host: &RecordingHost) {
    host.receive(rt);
    settle(rt);
}

fn call(host: &RecordingHost, method: &str) -> Value {
    let calls = host.sent();
    calls
        .iter()
        .find(|(name, _)| name == method)
        .unwrap_or_else(|| panic!("no {method} in {calls:?}"))
        .1
        .clone()
}

fn menu(rt: &mut Screen) {
    let (x, y) = rt.find(&tile_key(0)).unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
    shows(rt, "Shrink");
    click(rt, "ctx-clip-shrink");
}

#[test]
fn reel_confirmation_progress_and_selected_result_use_the_real_routes() {
    for convert in [false, true] {
        let mut rt = page(SIZE, false);
        let host = attach(&mut rt, info(convert), saved("new-reel"));
        selection(&mut rt);
        click(&mut rt, "cap-make-reel");
        shows(&rt, "Checking clips");
        assert_eq!(
            call(&host, "capture.reelInfo")["ids"],
            json!([item(0).id, item(1).id])
        );
        receive(&mut rt, &host);
        shows(&rt, "2 clips · 1:00 · Oldest first");
        shows(
            &rt,
            if convert {
                "Convert to one format"
            } else {
                "Fast join"
            },
        );
        click(&mut rt, "cap-reel-confirm");
        let params = call(&host, "capture.reel");
        assert_eq!(params["token"], "pair");
        let job = params["job"].as_str().unwrap();
        progress(&mut rt, job, 51);
        progress(&mut rt, "old", 96);
        shows(&rt, "Making reel · 51%");
        shows(&rt, "Cancel");
        receive(&mut rt, &host);
        answered(&rt, "top-capture-btn", "Reel saved", None);
        assert_eq!(
            rt.state.media.captures_ui.selected_id.as_deref(),
            Some("new-reel")
        );
        assert!(rt.presented("cap-tile-new-reel").is_some());
        assert!(rt.presented("cap-clip-cancel").is_none());
    }
}

#[test]
fn reel_refuses_hdr_and_the_confirmation_can_be_dismissed_without_joining() {
    for hdr in [true, false] {
        let mut rt = page(SIZE, false);
        let preview = if hdr {
            json!({"ok":false,"message":"HDR clips can't be used in a reel."})
        } else {
            info(false)
        };
        let host = attach(&mut rt, preview, Value::Null);
        selection(&mut rt);
        click(&mut rt, "cap-make-reel");
        receive(&mut rt, &host);
        if hdr {
            answered(
                &rt,
                "cap-make-reel",
                "Couldn't make reel",
                Some("HDR clips can't be used in a reel."),
            );
        } else {
            click(&mut rt, "cap-reel-cancel");
        }
        assert!(rt.presented("cap-reel-confirm").is_none());
        assert!(!host.sent().iter().any(|(m, _)| m == "capture.reel"));
        shows(&rt, "2 selected");
    }
}

#[test]
fn clip_cancel_before_frame_one_and_a_second_request_do_not_lose_the_active_job() {
    for reel in [true, false] {
        let mut rt = page(SIZE, false);
        let message = if reel {
            "Reel cancelled."
        } else {
            "Shrink cancelled."
        };
        let host = attach(&mut rt, info(false), json!({"ok":false,"message":message}));
        if reel {
            selection(&mut rt);
            click(&mut rt, "cap-make-reel");
            receive(&mut rt, &host);
            click(&mut rt, "cap-reel-confirm");
        } else {
            menu(&mut rt);
        }
        let job = call(
            &host,
            if reel {
                "capture.reel"
            } else {
                "capture.shrink"
            },
        )["job"]
            .as_str()
            .unwrap()
            .to_string();
        click(&mut rt, "cap-select");
        answered(
            &rt,
            "cap-select",
            "Clip in progress",
            Some("Another clip is being prepared."),
        );
        click(&mut rt, "cap-clip-cancel");
        shows(&rt, "Cancelling");
        assert!(host.sent().iter().all(|(m, _)| !m.starts_with("capture.")));
        progress(&mut rt, &job, 0);
        assert_eq!(call(&host, "capture.cancelClip")["job"], job);
        receive(&mut rt, &host);
        assert!(
            rt.state.answers.get("top-capture-btn").is_none(),
            "{message} is the player's own cancel, not a failure"
        );
        assert!(rt.presented("cap-clip-cancel").is_none());
    }
}

#[test]
fn an_interrupted_reel_explains_the_stop_and_keeps_both_sources() {
    for reason in [
        "Reel cancelled because a game started.",
        "Reel cancelled because recording started.",
    ] {
        let mut rt = page(SIZE, false);
        let host = attach(&mut rt, info(true), json!({"ok":false,"message":reason}));
        selection(&mut rt);
        click(&mut rt, "cap-make-reel");
        receive(&mut rt, &host);
        click(&mut rt, "cap-reel-confirm");
        let job = call(&host, "capture.reel")["job"]
            .as_str()
            .unwrap()
            .to_owned();
        progress(&mut rt, &job, 24);
        shows(&rt, "Making reel · 24%");
        receive(&mut rt, &host);
        answered(&rt, "top-capture-btn", "Couldn't save clip", Some(reason));
        assert!(rt.presented("cap-clip-bar").is_none());
        assert!(rt.presented(&tile_key(0)).is_some() && rt.presented(&tile_key(1)).is_some());
        assert_eq!(
            rt.state
                .media
                .captures_ui
                .list
                .as_ref()
                .unwrap()
                .items
                .len(),
            12
        );
    }
}

#[test]
fn a_shrink_already_in_progress_blocks_trim_or_a_second_shrink_in_the_viewer() {
    let mut rt = page(SIZE, false);
    let host = attach(&mut rt, Value::Null, saved("smaller"));
    menu(&mut rt);
    let job = call(&host, "capture.shrink")["job"]
        .as_str()
        .unwrap()
        .to_owned();
    progress(&mut rt, &job, 32);
    click(&mut rt, &tile_key(1));
    for key in ["cap-viewer-trim", "cap-viewer-shrink"] {
        click(&mut rt, key);
        answered(
            &rt,
            key,
            "Clip in progress",
            Some("Another clip is being prepared."),
        );
        shows(&rt, "Shrinking clip · 32%");
        assert!(
            !host.sent().iter().any(|(method, _)| matches!(
                method.as_str(),
                "capture.shrink" | "capture.trimInfo"
            ))
        );
    }
    click(&mut rt, "cap-clip-cancel");
    assert_eq!(call(&host, "capture.cancelClip")["job"], job);
}

#[test]
fn quitting_a_reel_explains_the_cancellation_on_the_next_visit() {
    let mut rt = page(SIZE, false);
    let host = attach(&mut rt, info(false), Value::Null);
    selection(&mut rt);
    click(&mut rt, "cap-make-reel");
    receive(&mut rt, &host);
    click(&mut rt, "cap-reel-confirm");
    let job = call(&host, "capture.reel")["job"]
        .as_str()
        .unwrap()
        .to_owned();
    progress(&mut rt, &job, 36);
    rt.update(|s, _| s.note_clip_quit());
    let sent = host.sent();
    assert!(
        sent.iter()
            .any(|(m, p)| m == "capture.cancelClip" && p["job"] == job)
    );
    let prefs = &sent.iter().find(|(m, _)| m == "settings.set").unwrap().1["uiPrefs"];
    let mut reopened = filled();
    reopened.settings.ui_prefs = serde_json::from_value(prefs.clone()).unwrap();
    reopened.open_captures_now(None);
    answered(
        &runtime(reopened, SIZE),
        "top-capture-btn",
        "Couldn't save clip",
        Some("Reel cancelled because Exo closed."),
    );
}

#[test]
fn viewer_and_context_menu_shrink_show_sizes_and_only_replace_on_request() {
    for replace in [false, true] {
        let mut rt = page(SIZE, false);
        let host = attach(&mut rt, Value::Null, saved("smaller"));
        if replace {
            menu(&mut rt);
        } else {
            click(&mut rt, &tile_key(0));
            shows(&rt, "Shrink");
            click(&mut rt, "cap-viewer-shrink");
        }
        let params = call(&host, "capture.shrink");
        assert_eq!(params["id"], item(0).id);
        progress(&mut rt, params["job"].as_str().unwrap(), 90);
        shows(&rt, "Checking quality");
        receive(&mut rt, &host);
        shows(&rt, "48 MB → 21 MB");
        shows(&rt, "Keep both");
        shows(&rt, "Recycle Bin");
        assert!(rt.presented(&tile_key(0)).is_some());
        assert!(rt.presented("cap-tile-smaller").is_some());
        if replace {
            click(&mut rt, "cap-smaller-confirm");
            assert_eq!(call(&host, "capture.replaceShrink")["token"], "checked");
            receive(&mut rt, &host);
            answered(&rt, "top-capture-btn", "Replaced", None);
            assert!(rt.presented("cap-tile-smaller").is_none());
        } else {
            click(&mut rt, "cap-smaller-cancel");
            assert!(
                host.sent()
                    .iter()
                    .all(|(m, _)| m != "capture.replaceShrink" && m != "capture.delete")
            );
            assert!(rt.presented("cap-tile-smaller").is_some());
        }
    }
}

#[test]
fn shrink_refusals_and_interruptions_leave_the_original_in_the_grid() {
    for reason in [
        "The copy failed the quality check. Your original is unchanged.",
        "No space saved. Your original is unchanged.",
        "Shrink cancelled because recording started.",
        "Shrink cancelled because a game started.",
        "Shrink cancelled because Exo is closing.",
        "Another clip is being prepared.",
    ] {
        let mut rt = page(SIZE, false);
        let host = attach(&mut rt, Value::Null, json!({"ok":false,"message":reason}));
        menu(&mut rt);
        receive(&mut rt, &host);
        answered(&rt, "top-capture-btn", "Couldn't save clip", Some(reason));
        assert!(rt.presented(&tile_key(0)).is_some());
        assert!(rt.presented("cap-smaller-confirm").is_none());
    }
}

#[tear_pbt::test(runs = 24)]
fn only_distinct_video_picks_enable_make_reel() {
    use tear_pbt::prelude::*;
    let pick = r#gen::u8_range(0..=2);
    property(
        r#gen::tuple((pick.clone(), pick.clone(), pick.clone(), pick)),
        |_, (a, b, c, d)| {
            let mut rt = page(SIZE, false);
            click(&mut rt, "cap-select");
            for i in [a, b, c, d] {
                click(&mut rt, &tile_key(usize::from(i)));
            }
            let marked = |i| {
                rt.presented(&format!("cap-picked-{}", item(i).id))
                    .is_some()
            };
            let video_pair = marked(0) && marked(1) && !marked(2);
            let mixed = marked(2);
            click(&mut rt, "cap-make-reel");
            let text = rendered_words(&rt).join(" ");
            assert_eq!(
                text.contains("Checking clips"),
                video_pair,
                "only a video pair starts inspection"
            );
            if mixed {
                assert!(
                    text.contains("Select videos only."),
                    "explain mixed selection"
                );
            } else if !video_pair {
                assert!(
                    text.contains("Select at least 2 clips."),
                    "explain short selection"
                );
            }
        },
    )
    .check();
}

#[test]
fn a_page_refresh_does_not_turn_selected_videos_into_non_video_items() {
    let mut rt = page(SIZE, false);
    let host = attach(&mut rt, info(false), Value::Null);
    selection(&mut rt);
    click(&mut rt, &tile_key(2));
    shows(&rt, "Select videos only.");
    click(&mut rt, &tile_key(2));
    rt.update(|s, _| s.captures_loaded("all", Some(filled_list(1))));
    settle(&mut rt);
    shows(&rt, "2 selected");
    click(&mut rt, "cap-make-reel");
    assert_eq!(
        call(&host, "capture.reelInfo")["ids"],
        json!([item(0).id, item(1).id])
    );
}

#[test]
fn the_fifty_first_video_disables_joining_until_deselected() {
    let mut state = filled();
    let list = filled_list(80);
    let mut videos = list.items.iter().filter(|it| it.kind == "clip");
    let last = videos.next().unwrap().id.clone();
    state.media.captures_ui.clips.picked =
        Some(videos.take(50).map(|it| (it.id.clone(), true)).collect());
    state.media.captures_ui.list = Some(list);
    let mut rt = runtime(state, SIZE);
    shows(&rt, "50 selected");
    click(&mut rt, &format!("cap-tile-{last}"));
    shows(&rt, "Select up to 50 clips.");
    click(&mut rt, "cap-make-reel");
    shows(&rt, "Select up to 50 clips.");
    click(&mut rt, &format!("cap-tile-{last}"));
    shows(&rt, "50 selected");
}

#[test]
#[ignore]
fn render_reel_and_shrink() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let dir = out_dir("exo-capture-reel");
    let mut proof = Proof::new();
    for size in [SIZE, (1920, 1080)] {
        let mut save = |rt: &mut Screen, name: &str| {
            rt.pointer_move(1.0, 1.0);
            settle(rt);
            proof.save(
                rt,
                size,
                &dir.join(format!("{name}-{}x{}.png", size.0, size.1)),
            );
        };
        for convert in [false, true] {
            let mut rt = page(size, true);
            let host = attach(&mut rt, info(convert), saved("reel"));
            selection(&mut rt);
            if !convert {
                save(&mut rt, "selection");
            }
            click(&mut rt, "cap-make-reel");
            receive(&mut rt, &host);
            save(
                &mut rt,
                if convert {
                    "confirm-convert"
                } else {
                    "confirm-fast"
                },
            );
            if !convert {
                click(&mut rt, "cap-reel-confirm");
                let params = call(&host, "capture.reel");
                progress(&mut rt, params["job"].as_str().unwrap(), 46);
                save(&mut rt, "progress");
                receive(&mut rt, &host);
                save(&mut rt, "success");
            }
        }
        let mut rt = page(size, true);
        let host = attach(
            &mut rt,
            json!({"ok":false,"message":"HDR clips can't be used in a reel."}),
            Value::Null,
        );
        selection(&mut rt);
        click(&mut rt, "cap-make-reel");
        receive(&mut rt, &host);
        save(&mut rt, "hdr-refusal");
        for success in [true, false] {
            let mut rt = page(size, true);
            let result = if success {
                saved("smaller")
            } else {
                json!({"ok":false,"message":"The copy failed the quality check. Your original is unchanged."})
            };
            let host = attach(&mut rt, Value::Null, result);
            menu(&mut rt);
            receive(&mut rt, &host);
            save(
                &mut rt,
                if success {
                    "shrink-result"
                } else {
                    "shrink-refusal"
                },
            );
        }
    }
}
