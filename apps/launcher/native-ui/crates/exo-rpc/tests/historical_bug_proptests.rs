#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use exo_rpc::local_time::{civil_to_days, iso_to_epoch_secs, to_local_date, to_utc_date};
use exo_rpc::remote_art::{
    is_discord_cdn_or_proxy_url, is_gif_url, is_mp4_url, is_video_url, url_host,
};
use exo_rpc::types::ArtBase;
use prop::{PropSpec, for_all, shrink_i64, shrink_string};
use std::path::PathBuf;

#[test]
fn prop_capture_url_resolution_blocks_traversal_across_adversarial_urls() {
    let dir = std::env::temp_dir().join(format!("exo_rpc_prop_cap_{}", std::process::id()));
    let sub = dir.join("Desktop");
    let _ = std::fs::create_dir_all(&sub);
    let inside = sub.join("shot.png");
    let _ = std::fs::write(&inside, b"png");
    let outside =
        std::env::temp_dir().join(format!("exo_rpc_prop_outside_{}.png", std::process::id()));
    let _ = std::fs::write(&outside, b"secret");
    let outside_name = outside.file_name().unwrap().to_string_lossy().to_string();

    let base = ArtBase {
        captures_dir: Some(dir.to_string_lossy().into_owned()),
        ..Default::default()
    };

    for_all(
        PropSpec {
            commit: "dc328fb0 (#218)",
            subsystem: "IPC/exo-rpc",
            bug_class: "LocalFileHost token stripping & path traversal escape in capture URLs",
            invariant: "ArtBase::resolve_capture_file never panics and never resolves any URL to a path outside captures_dir",
        },
        1500,
        0x5250_4301,
        vec![
            format!("https://captures.exo-launcher.local/tok/../../{outside_name}"),
            format!("https://captures.exo-launcher.local/tok/%2e%2e/%2e%2e/{outside_name}"),
            format!("https://captures.exo-launcher.local/tok/Desktop/..\\..\\{outside_name}"),
            "https://captures.exo-launcher.local/tok/C:/Windows/win.ini".into(),
            "https://captures.exo-launcher.local/tok/Desktop/shot.png?x=1#y".into(),
        ],
        |rng| {
            let s = rng.adversarial_string(48);
            match rng.next_usize(4) {
                0 => format!("https://captures.exo-launcher.local/tok/{s}"),
                1 => format!("https://captures.exo-launcher.local/{s}/{outside_name}"),
                2 => format!("https://captures.exo-launcher.local/tok/Desktop/{s}"),
                _ => s,
            }
        },
        |s| shrink_string(s),
        |url| {
            if let Some(resolved) = base.resolve_capture_file(url) {
                let canon_dir = std::fs::canonicalize(&dir).unwrap_or_else(|_| PathBuf::from(&dir));
                let canon_res = std::fs::canonicalize(&resolved).unwrap_or(resolved.clone());
                if !canon_res.starts_with(&canon_dir) {
                    return Err(format!(
                        "capture URL {url:?} escaped captures_dir to {canon_res:?}"
                    ));
                }
            }
            Ok(())
        },
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&outside);
}

#[test]
fn prop_remote_art_url_host_rejects_userinfo_ports_http_and_bad_schemes() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#165)",
            subsystem: "IPC/exo-rpc",
            bug_class: "Remote art URL parsing SSRF, userinfo, and port smuggling",
            invariant: "url_host accepts only clean https:// hosts with no userinfo (@) and no explicit port (:); media classification helpers never panic on adversarial URLs",
        },
        2000,
        0x5250_4302,
        vec![
            "http://cdn.discordapp.com/a.png".into(),
            "https://cdn.discordapp.com@evil.com/a.png".into(),
            "https://cdn.discordapp.com:8443/a.png".into(),
            "https://".into(),
            "https:///path".into(),
        ],
        |rng| {
            let s = rng.adversarial_string(40);
            match rng.next_usize(5) {
                0 => format!("http://cdn.discordapp.com/{s}"),
                1 => format!("https://cdn.discordapp.com@{s}/x.png"),
                2 => format!("https://cdn.discordapp.com:443/{s}"),
                3 => format!("https://media.discordapp.net/{s}?format=mp4"),
                _ => s,
            }
        },
        |s| shrink_string(s),
        |url| {
            let host = url_host(url);
            let trimmed = url.trim();
            if !trimmed.starts_with("https://") && host.is_some() {
                return Err(format!("non-https URL {url:?} returned host {host:?}"));
            }
            if let Some(ref h) = host
                && (h.is_empty() || h.contains('@') || h.contains(':') || h.contains('/'))
            {
                return Err(format!("unsafe host {h:?} parsed from {url:?}"));
            }
            let _ = is_discord_cdn_or_proxy_url(url);
            let _ = is_video_url(url);
            let _ = is_mp4_url(url);
            let _ = is_gif_url(url);
            Ok(())
        },
    );
}

#[test]
fn prop_local_time_utc_civil_roundtrip_and_calendar_bounds() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#269)",
            subsystem: "NativeUI/exo-rpc-time",
            bug_class: "Discord & capture local-time calendar conversion",
            invariant: "For timestamps in reasonable calendar epochs (-50B..+50B secs), to_utc_date produces valid month/day/hour/min/wday bounds and civil_to_days inverts to_utc_date exactly",
        },
        2000,
        0x5250_4303,
        vec![
            0i64,
            -1,
            1,
            86_400,
            -86_400,
            1_700_000_000,
            2_147_483_647,
            -2_147_483_648,
        ],
        |rng| rng.range_i64(-50_000_000_000, 50_000_000_000),
        |&secs| shrink_i64(secs),
        |&secs| {
            let d = to_utc_date(secs);
            if !(1..=12).contains(&d.month)
                || !(1..=31).contains(&d.day)
                || d.hour > 23
                || d.min > 59
                || d.wday > 6
            {
                return Err(format!("out-of-range calendar fields for {secs}: {d:?}"));
            }
            let days = civil_to_days(d.year, d.month, d.day);
            if days != d.day_index {
                return Err(format!(
                    "civil_to_days({}-{}-{}) = {days} != day_index {}",
                    d.year, d.month, d.day, d.day_index
                ));
            }
            let loc = to_local_date(secs);
            if !(1..=12).contains(&loc.month)
                || !(1..=31).contains(&loc.day)
                || loc.hour > 23
                || loc.min > 59
                || loc.wday > 6
            {
                return Err(format!(
                    "out-of-range local calendar fields for {secs}: {loc:?}"
                ));
            }
            Ok(())
        },
    );
}

#[test]
fn prop_iso_to_epoch_secs_never_panics_on_malformed_stamps() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#269)",
            subsystem: "NativeUI/exo-rpc-time",
            bug_class: "Untrusted ISO-8601 timestamp parsing panics",
            invariant: "iso_to_epoch_secs never panics on arbitrary malformed, zero-month/zero-day, or multi-byte UTF-8 timestamp strings",
        },
        1500,
        0x5250_4304,
        vec![
            String::new(),
            "2026-03-00T00:00:00Z".into(),
            "2026-00-00T00:00:00Z".into(),
            "9999-99-99T99:99:99+99:99".into(),
            "0000-01-01T00:00:00-23:59".into(),
            "🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮".into(),
        ],
        |rng| {
            if rng.next_bool() {
                format!(
                    "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                    rng.range_i32(0, 9999),
                    rng.range_i32(0, 20),
                    rng.range_i32(0, 40),
                    rng.range_i32(0, 30),
                    rng.range_i32(0, 70),
                    rng.range_i32(0, 70),
                )
            } else {
                rng.adversarial_string(32)
            }
        },
        |s| shrink_string(s),
        |stamp| {
            let _ = iso_to_epoch_secs(stamp);
            Ok(())
        },
    );
}
