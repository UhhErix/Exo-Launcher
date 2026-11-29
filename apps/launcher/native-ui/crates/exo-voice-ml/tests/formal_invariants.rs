use exo_voice_ml::dpdfnet::estimate_speech_db;
use exo_voice_ml::fft::{C32, MixedRadixFft};

/// Fixed CX-06: MixedRadixFft::new(n) supports odd n >= 1 without shift overflow
/// and rejects n == 0 with a panic instead of an infinite loop.
#[test]
fn fixed_cx06_mixed_radix_fft_handles_odd_n_and_roundtrips() {
    for n in [1usize, 3, 5, 15] {
        let mut fft = MixedRadixFft::new(n);
        let input: Vec<C32> = (0..n)
            .map(|i| C32::new((i as f32 * 0.3).sin(), (i as f32 * 0.7).cos()))
            .collect();
        let mut freq = vec![C32::default(); n];
        let mut recon = vec![C32::default(); n];
        fft.forward(&input, &mut freq);
        fft.inverse(&freq, &mut recon);
        for (a, b) in input.iter().zip(recon.iter()) {
            assert!((a.re - b.re).abs() < 1e-4 && (a.im - b.im).abs() < 1e-4);
        }
    }
}

#[test]
#[should_panic]
fn fixed_cx06_mixed_radix_fft_rejects_zero_without_hanging() {
    let _ = MixedRadixFft::new(0);
}

/// Fixed CX-07: estimate_speech_db returns finite values in [-15.0, 30.0] for all inputs
/// (including NaN and Inf) and is continuous and monotone non-decreasing across ratio in [0, 2].
#[test]
fn fixed_cx07_estimate_speech_db_finite_continuous_and_monotone() {
    for (a, b) in [
        (f64::NAN, 1.0),
        (1.0, f64::NAN),
        (f64::INFINITY, f64::INFINITY),
        (f64::NEG_INFINITY, 1.0),
        (0.0, 0.0),
    ] {
        let out = estimate_speech_db(a, b);
        assert!(out.is_finite(), "output must be finite for ({a}, {b})");
        assert_eq!(out, -15.0);
    }

    let below = estimate_speech_db(1.0, 0.979999);
    let at = estimate_speech_db(1.0, 0.98);
    assert!(
        (at - below).abs() < 0.05,
        "must be continuous across ratio=0.98 ({below} -> {at})"
    );

    let mut prev = -15.0f32;
    for i in 0..=2000 {
        let r = i as f64 * 0.001;
        let db = estimate_speech_db(1.0, r);
        assert!(db.is_finite() && (-15.0..=30.0).contains(&db));
        assert!(db >= prev - 1e-5, "non-monotone at r={r}: {prev} -> {db}");
        prev = db;
    }
}

/// Proof verification P-04 / FFT Parseval energy conservation & exact roundtrip
/// on all production STFT frame sizes used by DpdfNet and Mel extraction.
#[test]
fn p04_fft_parseval_and_roundtrip_on_production_sizes() {
    for n in [320usize, 512, 960] {
        let mut fft = MixedRadixFft::new(n);
        let input: Vec<f32> = (0..n)
            .map(|i| ((i as f32) * 0.17).sin() - 0.35 * ((i as f32) * 0.61).cos())
            .collect();
        let mut bins = vec![C32::default(); n / 2 + 1];
        let mut recon = vec![0.0f32; n];

        fft.rfft(&input, &mut bins);
        fft.irfft(&bins, &mut recon);

        let max_err = input
            .iter()
            .zip(recon.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_err < 1e-4, "roundtrip error {max_err} for n={n}");

        let time_energy: f64 = input.iter().map(|&x| (x as f64) * (x as f64)).sum();
        let mut freq_energy = 0.0f64;
        for (k, c) in bins.iter().enumerate() {
            let mag2 = (c.re as f64) * (c.re as f64) + (c.im as f64) * (c.im as f64);
            let weight = if k == 0 || k == n / 2 { 1.0 } else { 2.0 };
            freq_energy += weight * mag2;
        }
        freq_energy /= n as f64;
        let rel_err = (time_energy - freq_energy).abs() / time_energy.max(1e-12);
        assert!(
            rel_err < 1e-5,
            "Parseval mismatch for n={n}: time={time_energy} freq={freq_energy}"
        );
    }
}
