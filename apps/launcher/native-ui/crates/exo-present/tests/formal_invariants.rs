use exo_present::state_machine::{
    DXGI_PRESENT_START, PresentEventKind, PresentStateMachine, RawPresentEvent,
};
use exo_present::{HudLine, estimate_pill_width_pt, oled_shift_for_tick};

/// Proof verification P-14: HUD pill width is always finite and >= 84 pt;
/// OLED shift offset is strictly bounded in [-2, 2] x [0, 2] and periodic with period 8.
#[test]
fn p14_hud_pill_width_and_oled_shift_bounds() {
    for fps in [0u32, 1, 60, 144, 9999, u32::MAX] {
        for extra in [
            None,
            Some(String::new()),
            Some(" · 120 LOW · 6.9 MS".into()),
        ] {
            let line = HudLine {
                fps,
                items_text: extra,
                stutter_alert: false,
            };
            let w = estimate_pill_width_pt(&line);
            assert!(w.is_finite() && w >= 84.0, "pill width {w} violated >= 84");
        }
    }

    for step in 0u64..128 {
        let (dx, dy) = oled_shift_for_tick(step);
        assert!((-2.0..=2.0).contains(&dx));
        assert!((0.0..=2.0).contains(&dy));
        assert_eq!(oled_shift_for_tick(step), oled_shift_for_tick(step + 8));
    }
}

/// Fixed CX-18c: PresentStateMachine::ingest uses saturating_sub on QPC tick deltas, so
/// timestamps spanning sign extremes never panic with signed integer overflow.
#[test]
fn fixed_cx18c_present_state_machine_saturates_extreme_qpc_deltas() {
    let mut sm = PresentStateMachine::new(10_000_000);
    sm.watch(&[42]);
    let first = sm.ingest(RawPresentEvent {
        pid: 42,
        tid: 1,
        qpc_ticks: -10,
        kind: PresentEventKind::DxgiStart,
        event_id: DXGI_PRESENT_START,
        present_flags: 0,
        swapchain_ptr: 1,
    });
    assert!(first.is_none());
    let second = sm.ingest(RawPresentEvent {
        pid: 42,
        tid: 1,
        qpc_ticks: i64::MAX,
        kind: PresentEventKind::DxgiStart,
        event_id: DXGI_PRESENT_START,
        present_flags: 0,
        swapchain_ptr: 1,
    });
    assert!(second.is_none());
    assert!(sm.api_seen_recently(i64::MAX));
    let _ = sm.api_seen_recently(i64::MIN);
}
