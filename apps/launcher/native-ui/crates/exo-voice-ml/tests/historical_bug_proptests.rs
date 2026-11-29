#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use exo_voice_ml::fft::{C32, MixedRadixFft};
use exo_voice_ml::mel::{MEL_BINS, extract_nemo_mel_80};
use prop::{PropSpec, for_all, shrink_f32, shrink_vec};

#[test]
fn prop_mixed_radix_fft_roundtrip_and_parseval_across_voice_sizes() {
    const SIZES: [usize; 3] = [320, 512, 960];
    for_all(
        PropSpec {
            commit: "dc328fb0 (#182)",
            subsystem: "Voice/exo-voice-ml",
            bug_class: "Mixed-radix STFT/ISTFT reconstruction & energy drift",
            invariant: "For all voice frame sizes (320, 512, 960) and arbitrary finite amplitudes (quiet -60 dBFS to loud +12 dBFS), forward->inverse FFT reconstructs the signal within 1e-3 relative tolerance and conserves Parseval energy",
        },
        600,
        0x564F_4901,
        vec![
            (0usize, 0.0f32, 0u64),
            (1usize, 1e-4f32, 1u64),
            (2usize, 4.0f32, 2u64),
        ],
        |rng| {
            let size_idx = rng.next_usize(SIZES.len());
            let amp = match rng.next_usize(5) {
                0 => 0.0,
                1 => 1e-4,
                2 => 0.01,
                3 => 1.0,
                _ => rng.range_f32(1e-3, 4.0),
            };
            (size_idx, amp, rng.next_u64())
        },
        |&(sz, amp, seed)| {
            shrink_f32(amp)
                .into_iter()
                .map(|a| (sz, a.abs(), seed))
                .collect()
        },
        |&(size_idx, amp, sig_seed)| {
            let n = SIZES[size_idx];
            let mut sig_rng = prop::PropRng::new(sig_seed);
            let input: Vec<C32> = (0..n)
                .map(|_| C32::new(sig_rng.range_f32(-amp, amp), sig_rng.range_f32(-amp, amp)))
                .collect();
            let mut fft = MixedRadixFft::new(n);
            let mut freq = vec![C32::default(); n];
            let mut back = vec![C32::default(); n];
            fft.forward(&input, &mut freq);
            fft.inverse(&freq, &mut back);

            let mut time_e = 0.0f64;
            let mut freq_e = 0.0f64;
            let mut max_err = 0.0f32;
            for i in 0..n {
                if !freq[i].re.is_finite() || !freq[i].im.is_finite() {
                    return Err(format!("non-finite FFT bin at {i}"));
                }
                if !back[i].re.is_finite() || !back[i].im.is_finite() {
                    return Err(format!("non-finite IFFT sample at {i}"));
                }
                let er = (input[i].re - back[i].re).abs();
                let ei = (input[i].im - back[i].im).abs();
                max_err = max_err.max(er).max(ei);
                time_e += (input[i].re as f64).powi(2) + (input[i].im as f64).powi(2);
                freq_e += (freq[i].re as f64).powi(2) + (freq[i].im as f64).powi(2);
            }
            let tol = 1e-3f32.max(amp * 1e-3);
            if max_err > tol {
                return Err(format!(
                    "round-trip error {max_err} > {tol} for n={n}, amp={amp}"
                ));
            }
            if time_e > 1e-9 {
                let rel = ((freq_e / (n as f64)) - time_e).abs() / time_e;
                if rel > 1e-3 {
                    return Err(format!("Parseval energy drift rel={rel} for n={n}"));
                }
            }
            Ok(())
        },
    );
}

#[test]
fn prop_mel_spectrogram_shape_finite_on_finite_audio() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#182)",
            subsystem: "Voice/exo-voice-ml",
            bug_class: "TitaNet 80-bin Slaney mel feature extraction",
            invariant: "extract_nemo_mel_80 produces exact shape (80 * frames), returns (empty, 0) for <400 samples, and always outputs finite normalized values for any finite audio including silence, whispers (-60 dBFS), and clipped shouts",
        },
        400,
        0x564F_4902,
        vec![
            (0usize, 0.0f32, 0u64),
            (399usize, 0.5f32, 1u64),
            (400usize, 0.0f32, 2u64),
            (400usize, 1e-6f32, 3u64),
            (1600usize, 10.0f32, 4u64),
        ],
        |rng| {
            let len = if rng.next_usize(5) == 0 {
                rng.next_usize(405)
            } else {
                rng.range_i32(400, 4800) as usize
            };
            let amp = match rng.next_usize(4) {
                0 => 0.0,
                1 => 1e-5,
                2 => 0.25,
                _ => rng.range_f32(0.0, 5.0),
            };
            (len, amp, rng.next_u64())
        },
        |&(len, amp, seed)| {
            let mut out = Vec::new();
            if len > 400 {
                out.push((400, amp, seed));
            }
            for a in shrink_f32(amp).into_iter().take(2) {
                out.push((len, a.abs(), seed));
            }
            out
        },
        |&(len, amp, sig_seed)| {
            let mut sig_rng = prop::PropRng::new(sig_seed);
            let audio: Vec<f32> = (0..len).map(|_| sig_rng.range_f32(-amp, amp)).collect();
            let (feats, n_frames) = extract_nemo_mel_80(&audio);
            if len < 400 {
                if n_frames != 0 || !feats.is_empty() {
                    return Err(format!(
                        "expected empty for len={len}, got frames={n_frames}"
                    ));
                }
                return Ok(());
            }
            let expected_frames = 1 + (len - 400) / 160;
            if n_frames != expected_frames || feats.len() != MEL_BINS * expected_frames {
                return Err(format!(
                    "shape mismatch: got ({}, {}), expected ({}, {})",
                    feats.len(),
                    n_frames,
                    MEL_BINS * expected_frames,
                    expected_frames
                ));
            }
            if let Some((idx, &bad)) = feats.iter().enumerate().find(|(_, x)| !x.is_finite()) {
                return Err(format!("non-finite mel output {bad} at idx {idx}"));
            }
            Ok(())
        },
    );
}

#[test]
fn prop_mel_spectrogram_non_finite_input_guard() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#182)",
            subsystem: "Voice/exo-voice-ml",
            bug_class: "NaN/Inf audio sample poisoning mel normalization",
            invariant: "extract_nemo_mel_80 must never emit NaN/Inf features even if a single upstream audio sample is NaN or +/-Infinity",
        },
        100,
        0x564F_4903,
        vec![
            vec![f32::NAN; 400],
            {
                let mut v = vec![0.1f32; 560];
                v[0] = f32::INFINITY;
                v
            },
            {
                let mut v = vec![0.1f32; 560];
                v[10] = f32::NEG_INFINITY;
                v
            },
        ],
        |rng| {
            let mut v = vec![0.05f32; 560];
            let pos = rng.next_usize(v.len());
            v[pos] = *rng.choose(&[f32::NAN, f32::INFINITY, f32::NEG_INFINITY]);
            v
        },
        |v| {
            shrink_vec(v, |_| Vec::new())
                .into_iter()
                .filter(|c| c.len() >= 400)
                .collect()
        },
        |audio| {
            let (feats, _) = extract_nemo_mel_80(audio);
            if let Some((idx, &bad)) = feats.iter().enumerate().find(|(_, x)| !x.is_finite()) {
                return Err(format!(
                    "non-finite mel output {bad} at idx {idx} (input len {}, non-finite count {})",
                    audio.len(),
                    audio.iter().filter(|x| !x.is_finite()).count()
                ));
            }
            Ok(())
        },
    );
}
