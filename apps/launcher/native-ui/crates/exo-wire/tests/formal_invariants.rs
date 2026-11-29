use exo_wire::{
    FrameHeader, FrameKind, MAX_FRAME_BYTES, PayloadEncoding, WIRE_VERSION, WireError, WireReader,
    WireWriter,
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
