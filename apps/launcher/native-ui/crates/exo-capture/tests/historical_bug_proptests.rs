#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use exo_capture::policy::effective_replay_budget_bytes;
use exo_capture::replay_ring::{EncodedPacket, ReplayRingBuffer, TrackKind};
use prop::{PropSpec, for_all, shrink_vec};

#[test]
fn prop_replay_ring_never_exceeds_ram_budget_and_starts_on_video_keyframe() {
    #[derive(Clone, Debug)]
    struct PktSpec {
        track: u8,
        size: usize,
        dt_ms: u32,
        keyframe: bool,
    }

    for_all(
        PropSpec {
            commit: "dc328fb0 (#180/#183) / c605c4ba (#150)",
            subsystem: "Capture/exo-capture",
            bug_class: "Replay ring RAM cap overflow & GOP keyframe alignment",
            invariant: "Across arbitrary Video/Audio packet sequences and budget reconfigurations, ReplayRingBuffer.bytes() <= max_bytes() <= 15% of system RAM, and any non-empty snapshot begins with a Video keyframe",
        },
        400,
        0x4341_5001,
        vec![
            (30u32, 4096u64, 16_384u64, vec![]),
            (
                10u32,
                1024u64,
                8192u64,
                vec![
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
            ),
        ],
        |rng| {
            let seconds = rng.range_i32(1, 700) as u32;
            let sys_ram = rng.range_u64(64 * 1024, 1024 * 1024);
            let req_cap = rng.range_u64(0, sys_ram);
            let count = rng.range_i32(1, 40) as usize;
            let pkts = (0..count)
                .map(|_| PktSpec {
                    track: (rng.next_usize(4)) as u8,
                    size: rng.range_i32(1, 4096) as usize,
                    dt_ms: rng.range_i32(1, 2000) as u32,
                    keyframe: rng.next_usize(4) == 0,
                })
                .collect();
            (seconds, req_cap, sys_ram, pkts)
        },
        |(sec, req, ram, pkts)| {
            shrink_vec(pkts, |_| Vec::new())
                .into_iter()
                .take(4)
                .map(|p| (*sec, *req, *ram, p))
                .collect()
        },
        |(seconds, req_cap, sys_ram, pkts)| {
            let cap = effective_replay_budget_bytes(*req_cap, *sys_ram);
            let fifteen_pct = (*sys_ram).saturating_mul(15) / 100;
            if cap > fifteen_pct && *sys_ram > 0 {
                return Err(format!(
                    "budget {cap} exceeded 15% of system RAM ({fifteen_pct})"
                ));
            }
            let ring = ReplayRingBuffer::new(*seconds, *req_cap, *sys_ram);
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
                if ring.bytes() > ring.max_bytes() {
                    return Err(format!(
                        "ring bytes {} exceeded max_bytes {}",
                        ring.bytes(),
                        ring.max_bytes()
                    ));
                }
            }
            let snap = ring.take_last_seconds(None);
            if let Some(first) = snap.first()
                && !(first.track.is_video() && first.is_keyframe)
            {
                return Err(format!(
                    "non-empty replay snapshot did not start on a video keyframe: {:?}",
                    first.track
                ));
            }
            Ok(())
        },
    );
}
