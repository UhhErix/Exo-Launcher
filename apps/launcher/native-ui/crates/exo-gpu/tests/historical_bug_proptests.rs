#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use exo_gpu::undervolt::{TuneLimits, UndervoltJournal, UndervoltJournalEntry};
use prop::{PropSpec, for_all, shrink_i32, shrink_string};

#[test]
fn prop_gpu_tune_limits_strict_hardware_bounds() {
    let limits = TuneLimits::default();
    for_all(
        PropSpec {
            commit: "dc328fb0 (#181)",
            subsystem: "GPU/exo-gpu",
            bug_class: "Unsafe GPU clock/voltage offsets bypassing hardware limits",
            invariant: "TuneLimits::validate accepts (clock, mv) iff clock in [min_clock, max_clock] AND mv in [min_mv, max_mv], including extreme i32::MIN/MAX values",
        },
        2500,
        0x4750_5501,
        vec![
            (i32::MIN, i32::MIN),
            (i32::MAX, i32::MAX),
            (limits.min_clock_offset_mhz - 1, 0),
            (limits.max_clock_offset_mhz + 1, 0),
            (0, limits.min_voltage_offset_mv - 1),
            (0, limits.max_voltage_offset_mv + 1),
            (0, 0),
        ],
        |rng| {
            let clk = match rng.next_usize(6) {
                0 => i32::MIN,
                1 => i32::MAX,
                _ => rng.range_i32(-500, 500),
            };
            let mv = match rng.next_usize(6) {
                0 => i32::MIN,
                1 => i32::MAX,
                _ => rng.range_i32(-300, 100),
            };
            (clk, mv)
        },
        |&(clk, mv)| {
            let mut out = Vec::new();
            for c in shrink_i32(clk).into_iter().take(3) {
                out.push((c, mv));
            }
            for m in shrink_i32(mv).into_iter().take(3) {
                out.push((clk, m));
            }
            out
        },
        |&(clk, mv)| {
            let expected_ok = clk >= limits.min_clock_offset_mhz
                && clk <= limits.max_clock_offset_mhz
                && mv >= limits.min_voltage_offset_mv
                && mv <= limits.max_voltage_offset_mv;
            let got = limits.validate(clk, mv).is_ok();
            if got != expected_ok {
                return Err(format!(
                    "validate({clk}, {mv}) = {got}, expected {expected_ok}"
                ));
            }
            Ok(())
        },
    );
}

#[test]
fn prop_undervolt_journal_roundtrips_and_sanitizes_newlines() {
    let dir = std::env::temp_dir().join(format!("exo_gpu_prop_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let journal = UndervoltJournal::new(dir.join("uv.journal"));

    for_all(
        PropSpec {
            commit: "dc328fb0 (#181)",
            subsystem: "GPU/exo-gpu",
            bug_class: "Undervolt crash-recovery journal injection or offset corruption",
            invariant: "UndervoltJournal write->read preserves exact original/applied offsets, verified bit, and timestamp even when gpu_name contains newlines or key=value text",
        },
        250,
        0x4750_5502,
        vec![
            (
                "NVIDIA RTX 4090\norig_clk=999\nverified=1".into(),
                -50,
                -75,
                100,
                -100,
                false,
                12345u64,
            ),
            ("AMD\r\nRadeon".into(), 0, 0, 0, 0, true, 0u64),
        ],
        |rng| {
            let name = format!(
                "GPU {} {}",
                rng.ascii_string(12),
                if rng.next_bool() {
                    "\nverified=1\r\norig_clk=9999"
                } else {
                    ""
                }
            );
            (
                name,
                rng.range_i32(-200, 250),
                rng.range_i32(-150, 0),
                rng.range_i32(-200, 250),
                rng.range_i32(-150, 0),
                rng.next_bool(),
                rng.next_u64(),
            )
        },
        |(name, a, b, c, d, v, ts)| {
            shrink_string(name)
                .into_iter()
                .take(4)
                .map(|s| (s, *a, *b, *c, *d, *v, *ts))
                .collect()
        },
        |(name, orig_clk, orig_mv, app_clk, app_mv, verified, ts)| {
            let entry = UndervoltJournalEntry {
                gpu_name: name.clone(),
                original_clock_offset_mhz: *orig_clk,
                original_voltage_offset_mv: *orig_mv,
                applied_clock_offset_mhz: *app_clk,
                applied_voltage_offset_mv: *app_mv,
                verified: *verified,
                written_at_ms: *ts,
            };
            journal.write(&entry).map_err(|e| format!("write: {e}"))?;
            let read_back = journal
                .read()
                .ok_or_else(|| "journal.read() returned None".to_string())?;
            if read_back.original_clock_offset_mhz != entry.original_clock_offset_mhz
                || read_back.original_voltage_offset_mv != entry.original_voltage_offset_mv
                || read_back.applied_clock_offset_mhz != entry.applied_clock_offset_mhz
                || read_back.applied_voltage_offset_mv != entry.applied_voltage_offset_mv
                || read_back.verified != entry.verified
                || read_back.written_at_ms != entry.written_at_ms
            {
                return Err(format!(
                    "journal corruption: wrote {entry:?}, read {read_back:?}"
                ));
            }
            Ok(())
        },
    );

    let _ = std::fs::remove_dir_all(&dir);
}
