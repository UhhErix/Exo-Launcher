use exo_delta::{
    decode_hex, encode_hex, is_safe_relative_path, parse_delta_pack, sign_pack,
    verify_pack_signature,
};
use proptest::prelude::*;

const DEVICES: &[&str] = &["CON", "PRN", "AUX", "NUL", "COM1", "COM9", "LPT1", "LPT9"];

fn check_signature_invariants(payload: &[u8], seed: [u8; 32], flip_idx: usize, flip_bit: u8) {
    let mut pack = payload.to_vec();
    let body_hash = blake3::hash(&pack);
    pack.extend_from_slice(body_hash.as_bytes());

    let (sig, pubkey) = sign_pack(&pack, &seed).expect("sign_pack");
    verify_pack_signature(&pack, &sig, &pubkey).expect("valid sig failed");
    assert!(
        verify_pack_signature(&pack, &sig, &[0u8; 32]).is_err(),
        "all-zero pubkey was accepted"
    );

    let mut bad_sig = sig;
    bad_sig[flip_idx % 64] ^= flip_bit;
    assert!(
        verify_pack_signature(&pack, &bad_sig, &pubkey).is_err(),
        "bit-flipped signature was accepted"
    );

    let mut tampered = payload.to_vec();
    let tlen = tampered.len();
    tampered[flip_idx % tlen] ^= flip_bit;
    let th = blake3::hash(&tampered);
    tampered.extend_from_slice(th.as_bytes());
    assert!(
        verify_pack_signature(&tampered, &sig, &pubkey).is_err(),
        "tampered pack was accepted"
    );

    let mut other_seed = seed;
    other_seed[0] ^= 0x01;
    let (_, other_pub) = sign_pack(&pack, &other_seed).expect("other sign_pack");
    if other_pub != pubkey {
        assert!(
            verify_pack_signature(&pack, &sig, &other_pub).is_err(),
            "wrong public key was accepted"
        );
    }
}

#[test]
fn prop_delta_edge_seeds() {
    for pack in [
        vec![],
        b"EXODELTA".to_vec(),
        b"EXOPACK1\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF".to_vec(),
        vec![0xFF; 128],
    ] {
        let _ = parse_delta_pack(&pack);
    }
    check_signature_invariants(&[0u8; 64], [1u8; 32], 0, 1);
    for bad in [
        "",
        ".",
        "..",
        "a/../b",
        "../evil.dll",
        "/etc/passwd",
        "C:/Windows/System32/cmd.exe",
        "sub\\file.dll",
        "dir/CON.txt",
        "dir/NUL",
        "file.dll:stream",
        "bad\0name",
    ] {
        assert!(!is_safe_relative_path(bad), "unsafe path accepted: {bad:?}");
    }
    for arr in [[0u8; 32], [0xFFu8; 32]] {
        assert_eq!(decode_hex::<32>(&encode_hex(&arr)).unwrap(), arr);
    }
}

proptest! {
    #[test]
    fn prop_delta_pack_parser_never_panics_on_corrupt_or_truncated_packs(
        prefix in any::<bool>(),
        mut bytes in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        if prefix && bytes.len() >= 8 {
            bytes[0..8].copy_from_slice(b"EXODELTA");
        }
        let _ = parse_delta_pack(&bytes);
    }

    #[test]
    fn prop_delta_signature_verification_rejects_tamper_wrong_key_and_zero_key(
        payload in prop::collection::vec(any::<u8>(), 48..=256),
        seed in any::<[u8; 32]>(),
        flip_idx in any::<usize>(),
        bit in 0u8..8u8,
    ) {
        check_signature_invariants(&payload, seed, flip_idx, 1u8 << bit);
    }

    #[test]
    fn prop_delta_path_safety_rejects_traversal_drives_backslashes_and_device_names(
        seg_num in 0u32..100u32,
        kind in 0u8..9u8,
        dev_idx in 0usize..8usize,
        arr in any::<[u8; 32]>(),
    ) {
        let seg = format!("dir{seg_num}");
        let bad = match kind {
            0 => format!("{seg}/../escape.exe"),
            1 => format!("/{seg}/file.exe"),
            2 => format!("C:/{seg}/file.exe"),
            3 => format!("{seg}\\file.exe"),
            4 => format!("{seg}/{}.txt", DEVICES[dev_idx % DEVICES.len()]),
            5 => format!("{seg}/file:ads"),
            6 => format!("{seg}/file\0.exe"),
            7 => format!("{seg}/./file.exe"),
            _ => format!("{seg}//file.exe"),
        };
        prop_assert!(!is_safe_relative_path(&bad), "unsafe manifest path accepted: {bad:?}");
        let hex = encode_hex(&arr);
        let back = decode_hex::<32>(&hex).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(back, arr);
    }
}
