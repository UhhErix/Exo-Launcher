use exo_rpc::base64;
use exo_rpc::local_time::to_utc_date;
use exo_rpc::remote_art::{parse_allowed_https, unique_temp_path};
use proptest::prelude::*;
use std::path::Path;

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 512,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn prop_c15_to_utc_date_safe_across_full_i64_range(
        a in any::<i64>(),
        b in any::<i64>(),
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let d_lo = to_utc_date(lo);
        let d_hi = to_utc_date(hi);
        for d in [d_lo, d_hi] {
            prop_assert!((1..=12).contains(&d.month));
            prop_assert!((1..=31).contains(&d.day));
            prop_assert!(d.hour <= 23);
            prop_assert!(d.min <= 59);
            prop_assert!(d.wday <= 6);
        }
        prop_assert!(
            d_lo.year <= d_hi.year,
            "C-15 year wrap/truncation: lo={} -> {}, hi={} -> {}",
            lo,
            d_lo.year,
            hi,
            d_hi.year
        );
    }

    #[test]
    fn prop_c10_base64_roundtrip_and_rejects_midstream_padding(
        bytes in proptest::collection::vec(any::<u8>(), 0..128),
        suffix in "[A-Za-z0-9+/]{4}",
    ) {
        let enc = base64::encode(&bytes);
        prop_assert_eq!(base64::decode(&enc), Some(bytes));
        let mid_pad = format!("AA=={suffix}");
        prop_assert_eq!(
            base64::decode(&mid_pad),
            None,
            "C-10 mid-stream padding accepted: {}",
            mid_pad
        );
        prop_assert_eq!(
            base64::decode("AA=A"),
            None,
            "C-10 single mid-quantum = accepted"
        );
    }

    #[test]
    fn prop_core03_4843458c_parse_allowed_https_rejects_lookalikes_ports_and_userinfo(
        prefix in "[a-z0-9-]{1,12}",
        port in 1u16..=65535,
        path in "/[a-zA-Z0-9._/-]{0,32}",
    ) {
        let lookalike = format!("https://{prefix}steamstatic.com{path}");
        prop_assert!(
            parse_allowed_https(&lookalike).is_none(),
            "CORE-03/4843458c accepted lookalike host: {lookalike}"
        );
        let with_port = format!("https://cdn.discordapp.com:{port}{path}");
        prop_assert!(
            parse_allowed_https(&with_port).is_none(),
            "CORE-03/4843458c accepted custom port: {with_port}"
        );
        let with_user = format!("https://user@cdn.discordapp.com{path}");
        prop_assert!(
            parse_allowed_https(&with_user).is_none(),
            "CORE-03/4843458c accepted userinfo: {with_user}"
        );
        let http_url = format!("http://cdn.discordapp.com{path}");
        prop_assert!(
            parse_allowed_https(&http_url).is_none(),
            "CORE-03/4843458c accepted http: {http_url}"
        );
    }

    #[test]
    fn prop_core03_unique_temp_path_never_collides_for_concurrent_writers(
        stem in "[a-z0-9]{4,16}",
        ext in prop_oneof![Just("jpg"), Just("png"), Just("webp")],
    ) {
        let target = Path::new("cache").join(format!("{stem}.{ext}"));
        let a = unique_temp_path(&target);
        let b = unique_temp_path(&target);
        prop_assert_ne!(&a, &b);
        prop_assert_ne!(&a, &target);
        prop_assert_ne!(&b, &target);
    }

    #[test]
    fn prop_core06_4619abb2_outbound_frame_size_and_negotiated_cap(
        negotiated in any::<u32>(),
        len in 0usize..(exo_rpc::exo_wire::MAX_FRAME_BYTES + 4096),
    ) {
        let cap = exo_rpc::effective_max_frame_bytes(negotiated);
        prop_assert!((1..=exo_rpc::exo_wire::MAX_FRAME_BYTES).contains(&cap));
        if negotiated > 0 {
            prop_assert!(cap <= negotiated as usize);
        }
        let res = exo_rpc::validate_outbound_payload_len(len, cap);
        if len <= cap {
            prop_assert!(res.is_ok(), "CORE-06 rejected valid len={len} <= cap={cap}");
        } else {
            prop_assert!(
                matches!(res, Err(exo_rpc::RpcError::Wire(exo_rpc::exo_wire::WireError::FrameTooLarge(_)))),
                "CORE-06 failed to reject oversized len={len} > cap={cap}"
            );
        }
    }
}
