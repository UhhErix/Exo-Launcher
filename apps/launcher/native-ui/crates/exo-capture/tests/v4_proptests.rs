use exo_capture::mux_mp4::{AudioTrackConfig, VideoCodec, VideoTrackConfig, mux_packets_to_fmp4};
use exo_capture::replay_ring::{EncodedPacket, ReplayRingBuffer, TrackKind};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 512,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn prop_c05_mux_mp4_handles_zero_timescale_and_extreme_durations(
        timescale in prop_oneof![Just(0u32), Just(1u32), Just(90_000u32)],
        sample_rate in prop_oneof![Just(0u32), Just(48_000u32)],
        duration_100ns in prop_oneof![Just(i64::MIN), Just(0i64), Just(166_667i64), Just(i64::MAX)],
        ts_delta in -10_000_000i64..10_000_000i64,
    ) {
        let video = VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 1280,
            height: 720,
            timescale,
            fps: 60,
            hdr10: false,
            codec_config: vec![1, 0x64, 0x00, 0x2a, 0xff, 0xe1, 0, 1, 0x67, 1, 0, 1, 0x68],
        };
        let audio = vec![AudioTrackConfig {
            kind: TrackKind::AudioGame,
            name: "Game".to_string(),
            sample_rate,
            channels: 2,
            audio_specific_config: vec![0x11, 0x90],
        }];
        let packets = vec![
            EncodedPacket {
                track: TrackKind::Video,
                data: vec![0, 0, 0, 1, 0x65, 1, 2, 3],
                timestamp_100ns: 100_000_000,
                duration_100ns,
                is_keyframe: true,
            },
            EncodedPacket {
                track: TrackKind::AudioGame,
                data: vec![0xAA; 16],
                timestamp_100ns: 100_000_000i64.saturating_add(ts_delta),
                duration_100ns,
                is_keyframe: true,
            },
        ];
        let mp4 = mux_packets_to_fmp4(video, audio, &packets);
        prop_assert!(mp4.len() >= 24);
        prop_assert_eq!(&mp4[4..8], b"ftyp");
    }

    #[test]
    fn prop_c11_core17_31fbeb46_replay_ring_preserves_budget_and_gop_alignment(
        ops in proptest::collection::vec((0u8..4, any::<bool>(), 0usize..2048, 0i64..500_000), 1..64),
        take_secs in proptest::option::of(0u32..30),
    ) {
        let ring = ReplayRingBuffer::new(5, 16 * 1024, 256 * 1024 * 1024);
        let cap = ring.max_bytes();
        let mut ts = 0i64;
        for (kind_id, is_key, sz, dt) in ops {
            ts = ts.saturating_add(dt);
            let track = match kind_id {
                0 => TrackKind::Video,
                1 => TrackKind::AudioGame,
                2 => TrackKind::AudioMic,
                _ => TrackKind::AudioVoice,
            };
            ring.push(EncodedPacket {
                track,
                data: vec![0x55; sz],
                timestamp_100ns: ts,
                duration_100ns: 166_667,
                is_keyframe: is_key,
            });
            prop_assert!(ring.bytes() <= cap);
        }
        let taken = ring.take_last_seconds(take_secs);
        if let Some(first) = taken.first() {
            prop_assert!(first.track.is_video() && first.is_keyframe);
        }
        let all = ring.take_last_seconds(None);
        let sum: u64 = all.iter().map(|p| p.data.len() as u64).sum();
        prop_assert_eq!(ring.bytes(), sum);
    }
}
