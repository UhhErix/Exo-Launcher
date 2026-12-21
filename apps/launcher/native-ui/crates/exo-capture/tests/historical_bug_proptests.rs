use exo_capture::policy::effective_replay_budget_bytes;
use exo_capture::replay_ring::{EncodedPacket, ReplayRingBuffer, TrackKind};
use proptest::prelude::*;

#[derive(Clone, Debug)]
struct PktSpec {
    track: u8,
    size: usize,
    dt_ms: u32,
    keyframe: bool,
}

fn check_replay_ring(seconds: u32, req_cap: u64, sys_ram: u64, pkts: &[PktSpec]) {
    let cap = effective_replay_budget_bytes(req_cap, sys_ram);
    let fifteen_pct = sys_ram.saturating_mul(15) / 100;
    if sys_ram > 0 {
        assert!(
            cap <= fifteen_pct,
            "budget {cap} exceeded 15% of system RAM ({fifteen_pct})"
        );
    }
    let ring = ReplayRingBuffer::new(seconds, req_cap, sys_ram);
    let mut ts = 0i64;
    for p in pkts {
        ts += (p.dt_ms as i64) * 10_000;
        let track = match p.track {
            0 => TrackKind::Video,
            1 => TrackKind::AudioGame,
            2 => TrackKind::AudioMic,
            _ => TrackKind::AudioVoice,
        };
        ring.push(EncodedPacket {
            track,
            data: vec![0xAB; p.size],
            timestamp_100ns: ts,
            duration_100ns: 166_667,
            is_keyframe: p.keyframe,
        });
        assert!(
            ring.bytes() <= ring.max_bytes(),
            "ring bytes {} exceeded max_bytes {}",
            ring.bytes(),
            ring.max_bytes()
        );
    }
    let snap = ring.take_last_seconds(None);
    if let Some(first) = snap.first() {
        assert!(
            first.track.is_video() && first.is_keyframe,
            "non-empty replay snapshot did not start on a video keyframe: {:?}",
            first.track
        );
    }
}

fn pkt_strategy() -> impl Strategy<Value = PktSpec> {
    (
        0u8..4u8,
        1usize..=4096usize,
        1u32..=2000u32,
        prop::bool::weighted(0.25),
    )
        .prop_map(|(track, size, dt_ms, keyframe)| PktSpec {
            track,
            size,
            dt_ms,
            keyframe,
        })
}

#[test]
fn prop_replay_ring_edge_seeds() {
    check_replay_ring(30, 4096, 16_384, &[]);
    check_replay_ring(
        10,
        1024,
        8192,
        &[
            PktSpec {
                track: 1,
                size: 128,
                dt_ms: 10,
                keyframe: false,
            },
            PktSpec {
                track: 0,
                size: 500,
                dt_ms: 33,
                keyframe: true,
            },
            PktSpec {
                track: 0,
                size: 900,
                dt_ms: 33,
                keyframe: true,
            },
            PktSpec {
                track: 0,
                size: 2048,
                dt_ms: 33,
                keyframe: true,
            },
        ],
    );
}

proptest! {
    #[test]
    fn prop_replay_ring_never_exceeds_ram_budget_and_starts_on_video_keyframe(
        seconds in 1u32..=700u32,
        sys_ram in (64u64 * 1024)..=(1024u64 * 1024),
        req_frac in 0.0f64..=1.0f64,
        pkts in prop::collection::vec(pkt_strategy(), 1..=40),
    ) {
        let req_cap = (sys_ram as f64 * req_frac) as u64;
        check_replay_ring(seconds, req_cap, sys_ram, &pkts);
    }
}
