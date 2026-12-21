use crate::{shell, state::AppState};
use exo_kit::{
    Answer, BG, Btn, FG, IconBtn, icon_copy,
    proof::{Proof, out_dir, settle},
};
use rune::{Cx, El, col, row};

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let shell = shell::view(s, cx);
    let mut controls = col().w_full().center().gap(exo_kit::SPACE_24);
    for (name, key) in [("Copy", "done"), ("Save edit", "failed")] {
        let answer = s.answers.get(key);
        controls = controls.child(
            row()
                .center_y()
                .gap(exo_kit::SPACE_24)
                .child(
                    Btn::primary(format!("primary-{key}"), name)
                        .icon(icon_copy(16.0, FG))
                        .answer(answer)
                        .build(),
                )
                .child(
                    Btn::plain(format!("plain-{key}"), name)
                        .icon(icon_copy(16.0, FG))
                        .answer(answer)
                        .build(),
                )
                .child(
                    IconBtn::plain(format!("icon-{key}"), name, icon_copy(16.0, FG))
                        .answer(answer)
                        .build(),
                ),
        );
    }
    let (width, height) = cx.window_size();
    shell.child(
        controls
            .absolute(0.0, height * 0.22)
            .size(width, height * 0.56)
            .fill(BG),
    )
}

#[test]
#[ignore = "writes answers PNGs to EXO_PROOF_DIR"]
fn render_answer_controls() {
    let mut proof = Proof::new();
    let dir = out_dir("answers");
    for (w, h) in [(1280, 720), (2560, 1440)] {
        for scene in ["rest", "mid", "reduced", "health"] {
            let mut state = AppState::with_demo_games();
            state.library_all_games = true;
            state.chrome.window_focused = true;
            state.whats_new.latest = Some("0.2.0".into());
            state.feedback.download_failed = true;
            state.feedback.capture_saving = true;
            if scene == "health" {
                state.feedback.component = Some("Component unavailable".into());
            }
            let mut rt = Proof::runtime(state, view, (w as f32, h as f32), 1.0);
            rt.set_system_reduced_motion(scene == "reduced");
            settle(&mut rt);
            rt.update(|s, tx| {
                s.answers
                    .set("done", Answer::done("Copied"), tx.clock(), tx);
                s.answers.set(
                    "failed",
                    Answer::failed("Couldn't save", "No space left"),
                    tx.clock(),
                    tx,
                );
            });
            rt.frame(0.10);
            if scene != "mid" {
                rt.settle_all();
            }
            rt.frame(if scene == "mid" { 0.135 } else { 0.55 });
            for key in [
                "primary-done-check",
                "plain-failed-warning",
                "icon-done-check",
                "icon-failed-failed",
                "plain-done-check",
                "primary-failed-warning",
                "nav-settings-dot",
                "top-capture-btn-saving",
                "top-downloads-btn-dot",
            ] {
                assert!(rt.presented(key).is_some(), "{key} at {w}");
            }
            let path = dir.join(format!("launcher-answers-{scene}-{w}x{h}.png"));
            proof.save(&mut rt, (w, h), &path);
            println!("{}", path.display());
        }
    }
}
