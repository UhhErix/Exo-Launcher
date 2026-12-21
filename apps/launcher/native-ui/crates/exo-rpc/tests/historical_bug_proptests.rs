use exo_rpc::local_time::{civil_to_days, to_local_date, to_utc_date};
use exo_rpc::remote_art::parse_allowed_https;
use proptest::prelude::*;

fn check_url(url: &str) {
    let host = parse_allowed_https(url).map(|(host, _)| host);
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        assert!(
            host.is_none(),
            "non-https URL {url:?} returned host {host:?}"
        );
    }
    if let Some(ref h) = host {
        assert!(
            !h.is_empty() && !h.contains('@') && !h.contains(':') && !h.contains('/'),
            "unsafe host {h:?} parsed from {url:?}"
        );
    }
}

fn check_time(secs: i64) {
    let d = to_utc_date(secs);
    assert!(
        (1..=12).contains(&d.month)
            && (1..=31).contains(&d.day)
            && d.hour <= 23
            && d.min <= 59
            && d.wday <= 6,
        "out-of-range calendar fields for {secs}: {d:?}"
    );
    let days = civil_to_days(d.year, d.month, d.day);
    assert_eq!(days, d.day_index);
    let loc = to_local_date(secs);
    assert!(
        (1..=12).contains(&loc.month)
            && (1..=31).contains(&loc.day)
            && loc.hour <= 23
            && loc.min <= 59
            && loc.wday <= 6,
        "out-of-range local calendar fields for {secs}: {loc:?}"
    );
}

#[test]
fn prop_rpc_edge_seeds() {
    for url in [
        "http://shared.fastly.steamstatic.com/a.png",
        "https://shared.fastly.steamstatic.com@evil.com/a.png",
        "https://shared.fastly.steamstatic.com:8443/a.png",
        "https://",
        "https:///path",
    ] {
        check_url(url);
    }
    for secs in [
        0i64,
        -1,
        1,
        86_400,
        -86_400,
        1_700_000_000,
        2_147_483_647,
        -2_147_483_648,
    ] {
        check_time(secs);
    }
}

proptest! {
    #[test]
    fn prop_remote_art_parser_rejects_userinfo_ports_http_and_bad_schemes(
        kind in 0u8..5u8,
        s in ".{0,40}",
    ) {
        let url = match kind {
            0 => format!("http://shared.fastly.steamstatic.com/{s}"),
            1 => format!("https://shared.fastly.steamstatic.com@{s}/x.png"),
            2 => format!("https://shared.fastly.steamstatic.com:443/{s}"),
            3 => format!("https://media.steamstatic.com/{s}?format=mp4"),
            _ => s,
        };
        check_url(&url);
    }

    #[test]
    fn prop_local_time_utc_civil_roundtrip_and_calendar_bounds(
        secs in -50_000_000_000i64..=50_000_000_000i64,
    ) {
        check_time(secs);
    }
}
