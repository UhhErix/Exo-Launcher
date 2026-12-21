use exo_installer::fetch::parse_and_validate_url;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn prop_c14_parse_and_validate_url_rejects_control_chars_zero_port_and_traversal(
        allow_loopback in any::<bool>(),
        ctrl in prop_oneof![Just('\r'), Just('\n'), Just('\0'), Just('\x1b'), Just('\x7f')],
        prefix in "[a-z0-9/_-]{0,12}",
        suffix in "[a-z0-9/_-]{0,12}",
    ) {
        let crlf_url = format!("https://updates.getexo.app/{prefix}{ctrl}{suffix}");
        prop_assert!(
            parse_and_validate_url(&crlf_url, allow_loopback).is_err(),
            "C-14 accepted control char in URL: {crlf_url:?}"
        );
        let enc_trav = format!("https://updates.getexo.app/{prefix}%2e%2e/{suffix}");
        prop_assert!(
            parse_and_validate_url(&enc_trav, allow_loopback).is_err(),
            "C-14 accepted percent-encoded traversal: {enc_trav}"
        );
        let backslash = format!("https://updates.getexo.app/{prefix}\\{suffix}");
        prop_assert!(
            parse_and_validate_url(&backslash, allow_loopback).is_err(),
            "C-14 accepted backslash in path: {backslash}"
        );
        prop_assert!(
            parse_and_validate_url("http://127.0.0.1:0/update.bin", true).is_err(),
            "C-14 accepted port 0 on loopback"
        );
    }
}
