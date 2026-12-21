#![cfg(windows)]

use serde_json::Value;
use std::process::Command;

const WS_EX_TOPMOST: u64 = 0x8;
const WS_EX_TRANSPARENT: u64 = 0x20;
const WS_EX_TOOLWINDOW: u64 = 0x80;
const WS_EX_LAYERED: u64 = 0x8_0000;
const WS_EX_NOACTIVATE: u64 = 0x800_0000;
const WDA_EXCLUDEFROMCAPTURE: u64 = 0x11;

fn ints(v: &Value) -> Vec<f64> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

fn assert_placed(row: &Value, points: &Value, margin: f64, what: &str) {
    let scale = row["dpi"].as_f64().expect("dpi") / 96.0;
    let rect = ints(&row["rect"]);
    let work = ints(&row["work"]);
    let want = ints(points);
    let near = |a: f64, b: f64| (a - b).abs() <= 1.5;
    assert!(
        near(rect[2] - rect[0], want[0] * scale) && near(rect[3] - rect[1], want[1] * scale),
        "{what}: the window is the toast stack and nothing more: {rect:?} at {scale}x, want {want:?} points"
    );
    assert!(
        near(work[2] - rect[2], margin * scale) && near(rect[1] - work[1], margin * scale),
        "{what}: top right of the work area with the margin: {rect:?} in {work:?}"
    );
}

#[test]
#[ignore = "opens a real, non-activating window for about ten seconds; run with --ignored"]
fn the_overlay_window_exists_only_while_a_pop_up_shows() {
    let out = std::env::temp_dir().join(format!("exo-overlay-probe-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let status = Command::new(env!("CARGO_BIN_EXE_exo-ui"))
        .arg("--overlay-probe")
        .arg(&out)
        .status()
        .expect("exo-ui starts");
    assert!(status.success(), "probe exit: {status:?}");
    let text = std::fs::read_to_string(&out).expect("the probe wrote its report");
    println!("{text}");
    let report: Value = serde_json::from_str(&text).expect("json");

    assert_eq!(
        report["idleBefore"]["overlayWindows"], 0,
        "idle: no overlay window"
    );
    assert_eq!(report["shown"]["overlayWindows"], 1);
    assert_eq!(
        report["shown"]["overlayWindowsWithTwo"], 1,
        "one window for the whole stack"
    );
    assert_eq!(
        report["idleAfter"]["overlayWindows"], 0,
        "destroyed after the pop-up"
    );
    assert_eq!(
        report["idleAfter"]["ownWindows"], report["idleBefore"]["ownWindows"],
        "the process has no more windows after than before"
    );
    assert_eq!(
        report["shown"]["foregroundUnchanged"], true,
        "never takes focus"
    );
    assert_eq!(report["idleAfter"]["overlayWindowsAfterSecondRun"], 0);
    assert_eq!(
        report["idleAfter"]["ownWindowsAfterSecondRun"], report["idleBefore"]["ownWindows"],
        "a second pop-up leaves nothing behind either"
    );

    let one = &report["shown"]["oneRow"];
    let style = one["exStyle"].as_u64().expect("exStyle");
    for (bit, name) in [
        (WS_EX_TOPMOST, "topmost"),
        (WS_EX_TRANSPARENT, "click-through"),
        (WS_EX_LAYERED, "layered"),
        (WS_EX_TOOLWINDOW, "tool window"),
        (WS_EX_NOACTIVATE, "no activate"),
    ] {
        assert!(style & bit != 0, "{name} is set in {style:#x}");
    }
    assert_eq!(one["visible"], true);
    assert_eq!(
        one["displayAffinity"].as_u64(),
        Some(WDA_EXCLUDEFROMCAPTURE)
    );

    let margin = report["expected"]["marginPoints"].as_f64().expect("margin");
    assert_placed(
        one,
        &report["expected"]["oneRowPoints"],
        margin,
        "one pop-up",
    );
    assert_placed(
        &report["shown"]["twoRows"],
        &report["expected"]["twoRowsPoints"],
        margin,
        "two pop-ups",
    );
    let _ = std::fs::remove_file(&out);
}
