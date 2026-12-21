use exo_wire::{
    FrameHeader, FrameKind, HEADER_LEN, HELLO_PAYLOAD_LEN, HelloAckPayload, HelloPayload,
    MAX_FRAME_BYTES, PayloadEncoding, WIRE_MAGIC_BYTES, WIRE_VERSION, WireReader, WireWriter,
    encode_hello_ack_frame, encode_hello_frame, event_id, event_name, method_id, method_name,
};
use proptest::prelude::*;

const KINDS: [FrameKind; 7] = [
    FrameKind::Request,
    FrameKind::ResponseOk,
    FrameKind::ResponseErr,
    FrameKind::Event,
    FrameKind::BinaryMedia,
    FrameKind::Hello,
    FrameKind::HelloAck,
];

fn edge_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
        1 => Just(f64::NEG_INFINITY),
        1 => Just(0.0),
        1 => Just(-0.0),
        5 => -1e9f64..=1e9f64,
    ]
}

fn check_header(kind_idx: usize, method_id_val: u16, req_id: u64, payload_len: u32) {
    let hdr = FrameHeader {
        version: WIRE_VERSION,
        kind: KINDS[kind_idx],
        method_id: method_id_val,
        req_id,
        payload_len,
    };
    let raw = hdr.encode();
    assert_eq!(&raw[0..4], &WIRE_MAGIC_BYTES);
    let decoded = FrameHeader::decode(&raw);
    if payload_len as usize > MAX_FRAME_BYTES {
        assert!(
            decoded.is_err(),
            "oversized frame {payload_len} was accepted"
        );
    } else {
        assert_eq!(decoded.expect("valid header rejected"), hdr);
    }
}

fn check_corrupt(buf: &[u8]) {
    if buf.len() >= HEADER_LEN {
        let arr: [u8; HEADER_LEN] = buf[..HEADER_LEN].try_into().unwrap();
        let _ = FrameHeader::decode(&arr);
    }
    let _ = HelloPayload::decode(buf);
    let _ = HelloAckPayload::decode(buf);
    if let Some(&first) = buf.first() {
        let _ = FrameKind::from_u8(first);
        let _ = PayloadEncoding::from_u8(first);
    }
    let mut r = WireReader::new(buf);
    let _ = r.get_u8();
    let _ = r.get_bool();
    let _ = r.get_u16();
    let _ = r.get_u32();
    let _ = r.get_u64();
    let _ = r.get_f64();
    let _ = r.get_str();
    let _ = r.get_short_str();
    let _ = r.get_opt_str();
    let _ = r.get_string_vec();
    let _ = r.get_bytes();
    let _ = r.finish();
}

#[allow(clippy::too_many_arguments)]
fn check_roundtrip(
    b: bool,
    u16_v: u16,
    u64_v: u64,
    f64_v: f64,
    s: &str,
    opt_s: Option<&str>,
    vec_s: &[String],
    raw: &[u8],
) {
    let mut w = WireWriter::with_capacity(128);
    w.put_bool(b);
    w.put_u16(u16_v);
    w.put_u64(u64_v);
    w.put_f64(f64_v);
    w.put_str(s);
    w.put_opt_str(opt_s);
    w.put_u32(vec_s.len() as u32);
    for item in vec_s {
        w.put_str(item);
    }
    w.put_bytes(raw);

    let mut r = WireReader::new(w.as_slice());
    assert_eq!(r.get_bool().unwrap(), b);
    assert_eq!(r.get_u16().unwrap(), u16_v);
    assert_eq!(r.get_u64().unwrap(), u64_v);
    assert_eq!(r.get_f64().unwrap().to_bits(), f64_v.to_bits());
    assert_eq!(r.get_str().unwrap(), s);
    assert_eq!(r.get_opt_str().unwrap(), opt_s);
    assert_eq!(r.get_string_vec().unwrap(), vec_s);
    assert_eq!(r.get_bytes().unwrap(), raw);
    r.finish().unwrap();
}

fn check_hello(min_v: u8, max_v: u8, flags: u16, max_frame: u32, hash: u64, probe: &str) {
    let hello = HelloPayload {
        min_version: min_v,
        max_version: max_v,
        flags,
        max_frame_bytes: max_frame,
        schema_hash: hash,
    };
    let frame = encode_hello_frame(hello);
    let hdr = FrameHeader::decode(&frame[..HEADER_LEN].try_into().unwrap()).unwrap();
    assert_eq!(hdr.kind, FrameKind::Hello);
    assert_eq!(hdr.payload_len as usize, HELLO_PAYLOAD_LEN);
    assert_eq!(HelloPayload::decode(&frame[HEADER_LEN..]).unwrap(), hello);

    let ack = HelloAckPayload {
        negotiated_version: min_v,
        status: max_v,
        flags,
        max_frame_bytes: max_frame,
        host_schema_hash: hash,
    };
    let ack_frame = encode_hello_ack_frame(ack);
    assert_eq!(
        HelloAckPayload::decode(&ack_frame[HEADER_LEN..]).unwrap(),
        ack
    );

    let mid = method_id(probe);
    if mid != 0 {
        assert_eq!(method_name(mid), Some(probe));
    }
    let eid = event_id(probe);
    if eid != 0 {
        assert_eq!(event_name(eid), Some(probe));
    }
}

#[test]
fn prop_wire_edge_seeds() {
    check_header(0, 0, 0, 0);
    check_header(6, u16::MAX, u64::MAX, MAX_FRAME_BYTES as u32);
    check_header(1, 42, 1, (MAX_FRAME_BYTES as u32).saturating_add(1));
    check_header(2, 1, 0, u32::MAX);
    for buf in [
        vec![],
        vec![0; HEADER_LEN],
        b"EXW1\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\xFF\xFF\xFF\xFF".to_vec(),
        b"EXW1\x99\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec(),
        b"EXW1\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec(),
        b"EXW1\x01\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec(),
        vec![0xFF; 64],
    ] {
        check_corrupt(&buf);
    }
    check_roundtrip(false, 0, u64::MAX, f64::NAN, "", None, &[], &[]);
    check_hello(1, 1, 0, 4096, 0, "");
    check_hello(
        1,
        255,
        u16::MAX,
        MAX_FRAME_BYTES as u32,
        u64::MAX,
        "library.get",
    );
}

proptest! {
    #[test]
    fn prop_frame_header_roundtrip_and_bounds(
        kind_idx in 0usize..7usize,
        method in any::<u16>(),
        req in any::<u64>(),
        payload_len in prop_oneof![
            4 => 0u32..=(MAX_FRAME_BYTES as u32),
            1 => (MAX_FRAME_BYTES as u32 + 1)..=u32::MAX,
        ],
    ) {
        check_header(kind_idx, method, req, payload_len);
    }

    #[test]
    fn prop_corrupt_and_truncated_wire_buffers_never_panic(
        prefix in any::<bool>(),
        mut buf in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        if prefix && buf.len() >= 4 {
            buf[0..4].copy_from_slice(&WIRE_MAGIC_BYTES);
        }
        check_corrupt(&buf);
    }

    #[test]
    fn prop_wire_writer_reader_unicode_and_primitives_roundtrip(
        b in any::<bool>(),
        u16_v in any::<u16>(),
        u64_v in any::<u64>(),
        f64_v in edge_f64(),
        s in ".{0,64}",
        opt_s in proptest::option::of(".{0,48}"),
        vec_s in prop::collection::vec(".{0,32}", 0..=5),
        raw in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        check_roundtrip(b, u16_v, u64_v, f64_v, &s, opt_s.as_deref(), &vec_s, &raw);
    }

    #[test]
    fn prop_hello_and_schema_tables_invertible(
        min_v in any::<u8>(),
        max_v in any::<u8>(),
        flags in any::<u16>(),
        max_frame in any::<u32>(),
        hash in any::<u64>(),
        probe in ".{0,32}",
    ) {
        check_hello(min_v, max_v, flags, max_frame, hash, &probe);
    }
}
