#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use exo_delta::{
    decode_hex, encode_hex, is_safe_relative_path, parse_delta_pack, sign_pack,
    verify_pack_signature,
};
use prop::{PropSpec, for_all, shrink_bytes, shrink_string};

#[test]
fn prop_delta_pack_parser_never_panics_on_corrupt_or_truncated_packs() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#196)",
            subsystem: "Updater/exo-delta",
            bug_class: "Corrupt, truncated, or integer-overflow delta pack headers",
            invariant: "parse_delta_pack never panics on any random, truncated, or magic-prefixed byte slice",
        },
        2000,
        0x4445_4C01,
        vec![
            vec![],
            b"EXODELTA".to_vec(),
            b"EXOPACK1\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF".to_vec(),
            vec![0xFF; 128],
        ],
        |rng| {
            let mut b = rng.bytes(256);
            if b.len() >= 8 && rng.next_bool() {
                b[0..8].copy_from_slice(b"EXODELTA");
            }
            b
        },
        |b| shrink_bytes(b),
        |pack| {
            let _ = parse_delta_pack(pack);
            Ok(())
        },
    );
}

#[test]
fn prop_delta_signature_verification_rejects_tamper_wrong_key_and_zero_key() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#196)",
            subsystem: "Updater/exo-delta",
            bug_class: "Unsigned, wrong-key, zero-key, or tampered delta packs",
            invariant: "Valid Ed25519 signatures verify; flipping any single bit in the pack or signature, using a wrong pubkey, or using an all-zero pubkey is ALWAYS refused",
        },
        400,
        0x4445_4C02,
        vec![(vec![0u8; 64], [1u8; 32], 0usize, 1u8)],
        |rng| {
            let payload_len = rng.range_i32(48, 256) as usize;
            let payload = (0..payload_len).map(|_| rng.next_u8()).collect::<Vec<_>>();
            let mut seed = [0u8; 32];
            for b in &mut seed {
                *b = rng.next_u8();
            }
            let flip_idx = rng.next_usize(payload_len);
            let flip_bit = 1u8 << rng.next_usize(8);
            (payload, seed, flip_idx, flip_bit)
        },
        |_| Vec::new(),
        |(payload, seed, flip_idx, flip_bit)| {
            // Append valid 32-byte BLAKE3 trailer so sign_pack / verify_pack_signature exercise full path
            let mut pack = payload.clone();
            let body_hash = blake3::hash(&pack);
            pack.extend_from_slice(body_hash.as_bytes());

            let (sig, pubkey) = sign_pack(&pack, seed).map_err(|e| format!("sign_pack: {e:?}"))?;
            verify_pack_signature(&pack, &sig, &pubkey)
                .map_err(|e| format!("valid sig failed: {e:?}"))?;

            // All-zero pubkey must always be refused
            if verify_pack_signature(&pack, &sig, &[0u8; 32]).is_ok() {
                return Err("all-zero pubkey was accepted".into());
            }

            // Flipped signature bit must always be refused
            let mut bad_sig = sig;
            bad_sig[flip_idx % 64] ^= *flip_bit;
            if verify_pack_signature(&pack, &bad_sig, &pubkey).is_ok() {
                return Err("bit-flipped signature was accepted".into());
            }

            // Flipped pack byte (even with recomputed trailer) must always be refused
            let mut tampered = payload.clone();
            let tlen = tampered.len();
            tampered[*flip_idx % tlen] ^= *flip_bit;
            let th = blake3::hash(&tampered);
            tampered.extend_from_slice(th.as_bytes());
            if verify_pack_signature(&tampered, &sig, &pubkey).is_ok() {
                return Err("tampered pack was accepted".into());
            }

            // Wrong key must always be refused
            let mut other_seed = *seed;
            other_seed[0] ^= 0x01;
            let (_, other_pub) = sign_pack(&pack, &other_seed).map_err(|e| format!("{e:?}"))?;
            if other_pub != pubkey && verify_pack_signature(&pack, &sig, &other_pub).is_ok() {
                return Err("wrong public key was accepted".into());
            }
            Ok(())
        },
    );
}

#[test]
fn prop_delta_path_safety_rejects_traversal_drives_backslashes_and_device_names() {
    const DEVICES: &[&str] = &["CON", "PRN", "AUX", "NUL", "COM1", "COM9", "LPT1", "LPT9"];
    for_all(
        PropSpec {
            commit: "dc328fb0 (#196)",
            subsystem: "Updater/exo-delta",
            bug_class: "Path traversal, absolute paths, and Windows device names in update manifests",
            invariant: "is_safe_relative_path rejects every path with '..', absolute/UNC prefix, backslash, drive colon, control char, or Windows reserved device name; hex encode/decode round-trips cleanly",
        },
        2000,
        0x4445_4C03,
        vec![
            "".into(),
            ".".into(),
            "..".into(),
            "a/../b".into(),
            "../evil.dll".into(),
            "/etc/passwd".into(),
            "C:/Windows/System32/cmd.exe".into(),
            "sub\\file.dll".into(),
            "dir/CON.txt".into(),
            "dir/NUL".into(),
            "file.dll:stream".into(),
            "bad\0name".into(),
        ],
        |rng| {
            let seg = format!("dir{}", rng.next_usize(100));
            match rng.next_usize(9) {
                0 => format!("{seg}/../escape.exe"),
                1 => format!("/{seg}/file.exe"),
                2 => format!("C:/{seg}/file.exe"),
                3 => format!("{seg}\\file.exe"),
                4 => format!("{seg}/{}.txt", rng.choose(DEVICES)),
                5 => format!("{seg}/file:ads"),
                6 => format!("{seg}/file\0.exe"),
                7 => format!("{seg}/./file.exe"),
                _ => format!("{seg}//file.exe"),
            }
        },
        |s| {
            shrink_string(s)
                .into_iter()
                .filter(|c| {
                    c.is_empty()
                        || c.starts_with('/')
                        || c.ends_with('/')
                        || c.contains('\\')
                        || c.contains('\0')
                        || c.contains(':')
                        || c.split('/').any(|seg| {
                            seg.is_empty()
                                || seg == "."
                                || seg == ".."
                                || DEVICES.iter().any(|d| {
                                    seg.split('.')
                                        .next()
                                        .is_some_and(|st| st.eq_ignore_ascii_case(d))
                                })
                        })
                })
                .collect()
        },
        |bad_path| {
            if is_safe_relative_path(bad_path) {
                return Err(format!("unsafe manifest path accepted: {bad_path:?}"));
            }
            Ok(())
        },
    );

    // Hex codec round-trip property
    for_all(
        PropSpec {
            commit: "dc328fb0 (#196)",
            subsystem: "Updater/exo-delta",
            bug_class: "Hex encoding/decoding of 32-byte keys and hashes",
            invariant: "encode_hex -> decode_hex::<32> is a lossless bijection",
        },
        500,
        0x4445_4C04,
        vec![[0u8; 32], [0xFFu8; 32]],
        |rng| {
            let mut arr = [0u8; 32];
            for b in &mut arr {
                *b = rng.next_u8();
            }
            arr
        },
        |_| Vec::new(),
        |arr| {
            let hex = encode_hex(arr);
            let back = decode_hex::<32>(&hex).map_err(|e| format!("{e:?}"))?;
            if &back != arr {
                return Err("hex roundtrip mismatch".into());
            }
            Ok(())
        },
    );
}
