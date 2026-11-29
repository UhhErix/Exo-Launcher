#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use exo_apo::dsp::{
    DspConfig, DspEngine, FilterKind, HARD_LIMITER_CEILING_LINEAR, MAX_FREQ_HZ, MAX_GAIN_DB, MAX_Q,
    MIN_FREQ_HZ, MIN_GAIN_DB, MIN_Q, ParametricBand, compute_auto_preamp_db, peak_boost_db,
};
use prop::{PropSpec, for_all, shrink_f64};

#[test]
fn prop_parametric_band_clamping_absorbs_nan_inf_and_out_of_range() {
    const KINDS: [FilterKind; 6] = [
        FilterKind::Off,
        FilterKind::Peak,
        FilterKind::LowShelf,
        FilterKind::HighShelf,
        FilterKind::LowPass,
        FilterKind::HighPass,
    ];
    for_all(
        PropSpec {
            commit: "dc328fb0 (#206/#213)",
            subsystem: "Audio/exo-audio-apo",
            bug_class: "NaN/Inf/above-Nyquist biquad EQ parameters causing filter blowup",
            invariant: "ParametricBand::clamped always returns finite freq in [MIN_FREQ, nyquist_cap], gain in [MIN_GAIN, MAX_GAIN], and Q in [MIN_Q, MAX_Q] for any f64 including NaN/Inf/negative",
        },
        2000,
        0x4150_4F01,
        vec![
            (1usize, f64::NAN, f64::NAN, f64::NAN, 48_000.0),
            (
                2usize,
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                44_100.0,
            ),
            (3usize, -100.0, 999.0, 0.0, 8_000.0),
            (4usize, 50_000.0, -999.0, 100.0, 48_000.0),
        ],
        |rng| {
            (
                rng.next_usize(KINDS.len()),
                rng.edge_f64(-1000.0, 100_000.0),
                rng.edge_f64(-60.0, 60.0),
                rng.edge_f64(-10.0, 50.0),
                *rng.choose(&[8000.0, 16000.0, 44100.0, 48000.0, 96000.0, 192000.0]),
            )
        },
        |&(k, f, g, q, sr)| {
            shrink_f64(f)
                .into_iter()
                .take(2)
                .map(|sf| (k, sf, g, q, sr))
                .collect()
        },
        |&(kind_idx, freq, gain, q, sr)| {
            let b = ParametricBand {
                kind: KINDS[kind_idx],
                freq_hz: freq,
                gain_db: gain,
                q,
            }
            .clamped(sr);
            let nyq = (sr * 0.495).clamp(MIN_FREQ_HZ, MAX_FREQ_HZ);
            if !b.freq_hz.is_finite() || b.freq_hz < MIN_FREQ_HZ || b.freq_hz > nyq {
                return Err(format!("bad clamped freq {} (nyq {nyq})", b.freq_hz));
            }
            if !b.gain_db.is_finite() || b.gain_db < MIN_GAIN_DB || b.gain_db > MAX_GAIN_DB {
                return Err(format!("bad clamped gain {}", b.gain_db));
            }
            if !b.q.is_finite() || b.q < MIN_Q || b.q > MAX_Q {
                return Err(format!("bad clamped Q {}", b.q));
            }
            Ok(())
        },
    );
}

#[test]
fn prop_apo_auto_preamp_prevents_boost_clipping_and_limiter_caps_output() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#206/#213) / f84401d3 (#67)",
            subsystem: "Audio/exo-audio-apo",
            bug_class: "Headphone EQ clipping on boosted bands & loud transient overshoot",
            invariant: "compute_auto_preamp_db <= -peak_boost_db (never positive) so EQ curve never boosts past 0 dB, and DspEngine output stays finite and within hard limiter ceiling on loud stereo audio",
        },
        400,
        0x4150_4F02,
        vec![
            (vec![(100.0, 12.0, 1.0), (1000.0, 12.0, 0.7)], 2.0f32),
            (vec![(500.0, -12.0, 1.0)], 0.5f32),
        ],
        |rng| {
            let n = rng.range_i32(1, 6) as usize;
            let bands = (0..n)
                .map(|_| {
                    (
                        rng.range_f64(30.0, 16_000.0),
                        rng.range_f64(-12.0, 12.0),
                        rng.range_f64(0.3, 4.0),
                    )
                })
                .collect();
            let amp = rng.range_f32(0.0, 4.0);
            (bands, amp)
        },
        |_| Vec::new(),
        |(band_specs, amp)| {
            let bands: Vec<ParametricBand> = band_specs
                .iter()
                .map(|&(f, g, q)| ParametricBand::peak(f, g, q))
                .collect();
            let boost = peak_boost_db(&bands, 48_000.0);
            let preamp = compute_auto_preamp_db(&bands, 48_000.0);
            if !preamp.is_finite() || preamp > 1e-6 {
                return Err(format!("auto preamp must be <= 0 dB, got {preamp}"));
            }
            if boost > 0.0 && preamp > -boost + 1e-3 {
                return Err(format!(
                    "auto preamp {preamp} dB did not offset peak boost {boost} dB"
                ));
            }
            let cfg = DspConfig::from_bands(&bands);
            let mut engine = DspEngine::new(48_000.0, 2);
            engine.apply_config_immediate(&cfg);
            let mut buf: Vec<f32> = (0..256).map(|i| *amp * (i as f32 * 0.13).sin()).collect();
            let _ = engine.process_interleaved_f32(&mut buf);
            let ceiling = HARD_LIMITER_CEILING_LINEAR as f32 + 1e-3;
            for (idx, &s) in buf.iter().enumerate() {
                if !s.is_finite() || s.abs() > ceiling {
                    return Err(format!(
                        "APO output sample {s} at {idx} exceeded limiter ceiling {ceiling}"
                    ));
                }
            }
            Ok(())
        },
    );
}
