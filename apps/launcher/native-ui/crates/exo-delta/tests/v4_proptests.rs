use exo_delta::{
    DELTA_MAGIC, DELTA_VERSION, DeltaError, MAX_ENTRY_RAW_BYTES, is_safe_relative_path,
    parse_delta_pack,
};
use proptest::prelude::*;

fn build_synthetic_pack_with_raw_size(raw_size: u64) -> Vec<u8> {
    let mut manifest = Vec::new();
    manifest.extend_from_slice(&1u32.to_le_bytes());
    let path = b"file.bin";
    manifest.extend_from_slice(&(path.len() as u16).to_le_bytes());
    manifest.extend_from_slice(path);
    manifest.push(1u8);
    manifest.extend_from_slice(&raw_size.to_le_bytes());
    manifest.extend_from_slice(&[0u8; 32]);
    manifest.extend_from_slice(&[0u8; 32]);
    manifest.extend_from_slice(&0u64.to_le_bytes());
    manifest.extend_from_slice(&0u64.to_le_bytes());

    let comp = zstd::bulk::compress(&manifest, 1).expect("compress manifest");
    let mut body = Vec::new();
    body.extend_from_slice(&DELTA_MAGIC);
    body.push(DELTA_VERSION);
    body.extend_from_slice(&[0u8; 3]);
    body.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
    body.extend_from_slice(&(comp.len() as u32).to_le_bytes());
    body.extend_from_slice(&comp);
    let hash = blake3::hash(&body);
    body.extend_from_slice(hash.as_bytes());
    body
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn prop_c06_parse_delta_pack_rejects_huge_entry_raw_size(
        raw_size in (MAX_ENTRY_RAW_BYTES + 1)..=u64::MAX
    ) {
        let pack = build_synthetic_pack_with_raw_size(raw_size);
        let res = parse_delta_pack(&pack);
        prop_assert!(
            matches!(res, Err(DeltaError::SizeMismatch(_))),
            "C-06 expected SizeMismatch for raw_size={}, got {:?}",
            raw_size,
            res
        );
    }

    #[test]
    fn prop_core11_b941b4d8_is_safe_relative_path_rejects_windows_hazards(
        dir in "[a-zA-Z0-9_-]{1,8}",
        name in "[a-zA-Z0-9_-]{1,8}",
        ctrl in 0u8..0x20u8,
        wild in prop_oneof![Just('<'), Just('>'), Just('"'), Just('|'), Just('?'), Just('*'), Just(':'), Just('\\')],
        dev in prop_oneof![
            Just("CON"), Just("PRN"), Just("AUX"), Just("NUL"),
            Just("COM1"), Just("COM9"), Just("LPT1"), Just("LPT9"),
            Just("con"), Just("nul"), Just("aux")
        ],
    ) {
        let good = format!("{dir}/{name}.dll");
        prop_assert!(is_safe_relative_path(&good), "rejected safe path {}", good);

        let with_ctrl = format!("{dir}/{name}{}", ctrl as char);
        prop_assert!(!is_safe_relative_path(&with_ctrl));

        let with_wild = format!("{dir}/{name}{wild}x");
        prop_assert!(!is_safe_relative_path(&with_wild));

        let with_dev = format!("{dir}/{dev}.txt");
        prop_assert!(!is_safe_relative_path(&with_dev));

        let with_dev_space = format!("{dir}/{dev} .txt");
        prop_assert!(!is_safe_relative_path(&with_dev_space));

        let with_trav = format!("{dir}/../{name}");
        prop_assert!(!is_safe_relative_path(&with_trav));
    }
}
