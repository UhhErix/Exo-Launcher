use exo_wire::{
    EVENTS, FrameHeader, FrameKind, MAX_FRAME_BYTES, METHODS, PayloadEncoding, WIRE_VERSION,
    WireError, WireReader, WireWriter, event_id, event_name, method_id, method_name,
};

/// Fixed CX-14: WireWriter::try_put_short_str rejects strings longer than u16::MAX without
/// modifying the buffer, and put_short_str asserts instead of silently truncating modulo 65536.
#[test]
fn fixed_cx14_try_put_short_str_rejects_oversized_without_corrupting_buffer() {
    let payload = "a".repeat(65_536);
    let mut w = WireWriter::with_capacity(64);
    assert_eq!(
        w.try_put_short_str(&payload),
        Err(WireError::FrameTooLarge(65_536))
    );
    assert!(w.as_slice().is_empty());

    let max_ok = "b".repeat(u16::MAX as usize);
    assert_eq!(w.try_put_short_str(&max_ok), Ok(()));
    let mut r = WireReader::new(w.as_slice());
    assert_eq!(r.get_short_str().unwrap(), max_ok);
    assert_eq!(r.finish(), Ok(()));
}

#[test]
#[should_panic]
fn fixed_cx14_put_short_str_panics_instead_of_silently_truncating() {
    let payload = "a".repeat(65_536);
    let mut w = WireWriter::with_capacity(65_540);
    w.put_short_str(&payload);
}

/// Proof verification P-10: FrameHeader::decode exhaustively rejects all invalid versions/kinds
/// and payload_len > MAX_FRAME_BYTES; WireReader anti-amplification rejects OOM bombs.
#[test]
fn p10_frame_header_exhaustive_and_reader_anti_amplification() {
    let base = FrameHeader {
        version: WIRE_VERSION,
        kind: FrameKind::Request,
        method_id: 1,
        req_id: 7,
        payload_len: MAX_FRAME_BYTES as u32,
    };
    assert_eq!(FrameHeader::decode(&base.encode()), Ok(base));

    let mut over = base.encode();
    over[16..20].copy_from_slice(&((MAX_FRAME_BYTES as u32) + 1).to_le_bytes());
    assert_eq!(
        FrameHeader::decode(&over),
        Err(WireError::FrameTooLarge((MAX_FRAME_BYTES as u32) + 1))
    );

    for v in 0u8..=255 {
        let ok = FrameKind::from_u8(v).is_ok();
        assert_eq!(ok, (1..=7).contains(&v));
        let enc_ok = PayloadEncoding::from_u8(v).is_ok();
        assert_eq!(enc_ok, (0..=2).contains(&v));
    }

    let mut bomb = [0u8; 12];
    bomb[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut r = WireReader::new(&bomb);
    assert_eq!(r.get_string_vec(), Err(WireError::UnexpectedEof));
}

#[test]
fn p10_decode_accepts_only_supported_version_kind_and_payload_triples() {
    for version in 0..=u8::MAX {
        for kind in 0..=u8::MAX {
            for len in [
                0,
                MAX_FRAME_BYTES as u32,
                MAX_FRAME_BYTES as u32 + 1,
                u32::MAX,
            ] {
                let mut header = FrameHeader {
                    version,
                    kind: FrameKind::Event,
                    method_id: u16::MAX,
                    req_id: u64::MAX,
                    payload_len: len,
                }
                .encode();
                header[5] = kind;
                let valid = version == WIRE_VERSION
                    && (1..=7).contains(&kind)
                    && len <= MAX_FRAME_BYTES as u32;
                assert_eq!(
                    FrameHeader::decode(&header).is_ok(),
                    valid,
                    "{version}/{kind}/{len}"
                );
            }
        }
    }
}

#[test]
fn p10_impossible_string_counts_fail_before_consuming_the_body() {
    for size in (0..=80).chain([16383, 16384, 16385]) {
        let mut buf = vec![0u8; 4 + size];
        for count in [0, size as u32 / 4, size as u32 / 4 + 1, u32::MAX] {
            buf[..4].copy_from_slice(&count.to_le_bytes());
            let mut reader = WireReader::new(&buf);
            if count as usize > size / 4 {
                assert_eq!(reader.get_string_vec(), Err(WireError::UnexpectedEof));
                assert_eq!(reader.remaining(), size);
            } else {
                let values = reader.get_string_vec().unwrap();
                assert_eq!(values.len(), count as usize);
                assert!(values.iter().all(String::is_empty));
                assert_eq!(reader.remaining(), size - count as usize * 4);
            }
        }
    }
}

#[test]
fn c12_exhaustive_generated_schema_tables_are_sorted_bounded_and_bijective() {
    assert!(METHODS.len() <= u16::MAX as usize - 2);
    assert!(EVENTS.len() < u16::MAX as usize);
    for w in METHODS.windows(2) {
        assert!(
            w[0] < w[1],
            "C-12 METHODS not strictly sorted: {:?} >= {:?}",
            w[0],
            w[1]
        );
    }
    for w in EVENTS.windows(2) {
        assert!(
            w[0] < w[1],
            "C-12 EVENTS not strictly sorted: {:?} >= {:?}",
            w[0],
            w[1]
        );
    }
    for &m in METHODS {
        let id = method_id(m);
        assert_ne!(id, 0);
        assert_eq!(method_name(id), Some(m));
    }
    for &e in EVENTS {
        let id = event_id(e);
        assert_ne!(id, 0);
        assert_eq!(event_name(id), Some(e));
    }
}
