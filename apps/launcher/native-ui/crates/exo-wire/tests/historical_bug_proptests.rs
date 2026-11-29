#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use exo_wire::{
    FrameHeader, FrameKind, HEADER_LEN, HELLO_PAYLOAD_LEN, HelloAckPayload, HelloPayload,
    MAX_FRAME_BYTES, PayloadEncoding, WIRE_MAGIC_BYTES, WIRE_VERSION, WireReader, WireWriter,
    encode_hello_ack_frame, encode_hello_frame, event_id, event_name, method_id, method_name,
};
use prop::{PropSpec, for_all, shrink_bytes, shrink_string, shrink_u64, shrink_vec};

#[test]
fn prop_frame_header_roundtrip_and_bounds() {
    const KINDS: [FrameKind; 7] = [
        FrameKind::Request,
        FrameKind::ResponseOk,
        FrameKind::ResponseErr,
        FrameKind::Event,
        FrameKind::BinaryMedia,
        FrameKind::Hello,
        FrameKind::HelloAck,
    ];
    for_all(
        PropSpec {
            commit: "dc328fb0 (#184)",
            subsystem: "IPC/exo-wire",
            bug_class: "EXW1 frame header serialization & payload limit",
            invariant: "Every valid FrameHeader round-trips losslessly through 20-byte EXW1 framing, and any payload_len > MAX_FRAME_BYTES is rejected",
        },
        2000,
        0x5749_5245_0001,
        vec![
            (0usize, 0u16, 0u64, 0u32),
            (6usize, u16::MAX, u64::MAX, MAX_FRAME_BYTES as u32),
            (
                1usize,
                42u16,
                1u64,
                (MAX_FRAME_BYTES as u32).saturating_add(1),
            ),
            (2usize, 1u16, 0u64, u32::MAX),
        ],
        |rng| {
            let kind_idx = rng.next_usize(KINDS.len());
            let method = (rng.next_u32() & 0xFFFF) as u16;
            let req = rng.next_u64();
            let payload_len = if rng.next_usize(5) == 0 {
                rng.range_u64(MAX_FRAME_BYTES as u64 + 1, u32::MAX as u64) as u32
            } else {
                rng.range_u64(0, MAX_FRAME_BYTES as u64) as u32
            };
            (kind_idx, method, req, payload_len)
        },
        |&(k, m, r, p)| {
            shrink_u64(p as u64)
                .into_iter()
                .map(|sp| (k, m, r, sp as u32))
                .collect()
        },
        |&(kind_idx, method_id_val, req_id, payload_len)| {
            let hdr = FrameHeader {
                version: WIRE_VERSION,
                kind: KINDS[kind_idx],
                method_id: method_id_val,
                req_id,
                payload_len,
            };
            let raw = hdr.encode();
            if raw[0..4] != WIRE_MAGIC_BYTES {
                return Err("encoded header did not begin with EXW1 magic".into());
            }
            let decoded = FrameHeader::decode(&raw);
            if payload_len as usize > MAX_FRAME_BYTES {
                if decoded.is_ok() {
                    return Err(format!("oversized frame {payload_len} was accepted"));
                }
            } else {
                let got = decoded.map_err(|e| format!("valid header rejected: {e:?}"))?;
                if got != hdr {
                    return Err(format!("header mismatch: expected {hdr:?}, got {got:?}"));
                }
            }
            Ok(())
        },
    );
}

#[test]
fn prop_corrupt_and_truncated_wire_buffers_never_panic() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#184)",
            subsystem: "IPC/exo-wire",
            bug_class: "Malformed or truncated named-pipe IPC frames",
            invariant: "Arbitrary random, truncated, or bit-flipped byte slices never panic in FrameHeader::decode, Hello/HelloAck decode, or WireReader",
        },
        2500,
        0x5749_5245_0002,
        vec![
            vec![],
            vec![0; HEADER_LEN],
            b"EXW1\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\xFF\xFF\xFF\xFF".to_vec(),
            b"EXW1\x99\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec(),
            b"EXW1\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec(),
            b"EXW1\x01\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec(),
            vec![0xFF; 64],
        ],
        |rng| {
            let mut b = rng.bytes(128);
            if b.len() >= 4 && rng.next_bool() {
                b[0..4].copy_from_slice(&WIRE_MAGIC_BYTES);
            }
            b
        },
        |b| shrink_bytes(b),
        |buf| {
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
            let _ = r.get_i64();
            let _ = r.get_f64();
            let _ = r.get_str();
            let _ = r.get_short_str();
            let _ = r.get_opt_str();
            let _ = r.get_string_vec();
            let _ = r.get_bytes();
            let _ = r.finish();
            Ok(())
        },
    );
}

#[test]
fn prop_wire_writer_reader_unicode_and_primitives_roundtrip() {
    #[derive(Clone, Debug)]
    struct Sample {
        b: bool,
        u16_v: u16,
        i32_v: i32,
        u64_v: u64,
        f64_v: f64,
        s: String,
        opt_s: Option<String>,
        vec_s: Vec<String>,
        raw: Vec<u8>,
    }

    for_all(
        PropSpec {
            commit: "dc328fb0 (#184)",
            subsystem: "IPC/exo-wire",
            bug_class: "Binary codec typed primitive & UTF-8 round-trip",
            invariant: "WireWriter -> WireReader is an exact bijection across booleans, ints, edge f64s, adversarial UTF-8 strings, and byte slices with zero trailing bytes",
        },
        1500,
        0x5749_5245_0003,
        vec![Sample {
            b: false,
            u16_v: 0,
            i32_v: i32::MIN,
            u64_v: u64::MAX,
            f64_v: f64::NAN,
            s: String::new(),
            opt_s: None,
            vec_s: vec![],
            raw: vec![],
        }],
        |rng| {
            let n = rng.next_usize(6);
            let vec_s = (0..n).map(|_| rng.adversarial_string(32)).collect();
            Sample {
                b: rng.next_bool(),
                u16_v: (rng.next_u32() & 0xFFFF) as u16,
                i32_v: rng.next_u32() as i32,
                u64_v: rng.next_u64(),
                f64_v: rng.edge_f64(-1e9, 1e9),
                s: rng.adversarial_string(64),
                opt_s: if rng.next_bool() {
                    Some(rng.adversarial_string(48))
                } else {
                    None
                },
                vec_s,
                raw: rng.bytes(48),
            }
        },
        |sample| {
            let mut out = Vec::new();
            for ss in shrink_string(&sample.s).into_iter().take(4) {
                let mut c = sample.clone();
                c.s = ss;
                out.push(c);
            }
            for sv in shrink_vec(&sample.vec_s, |e| shrink_string(e))
                .into_iter()
                .take(4)
            {
                let mut c = sample.clone();
                c.vec_s = sv;
                out.push(c);
            }
            out
        },
        |sample| {
            let mut w = WireWriter::with_capacity(128);
            w.put_bool(sample.b);
            w.put_u16(sample.u16_v);
            w.put_i32(sample.i32_v);
            w.put_u64(sample.u64_v);
            w.put_f64(sample.f64_v);
            w.put_str(&sample.s);
            w.put_opt_str(sample.opt_s.as_deref());
            w.put_u32(sample.vec_s.len() as u32);
            for item in &sample.vec_s {
                w.put_str(item);
            }
            w.put_bytes(&sample.raw);

            let mut r = WireReader::new(w.as_slice());
            if r.get_bool().map_err(|e| format!("{e:?}"))? != sample.b {
                return Err("bool mismatch".into());
            }
            if r.get_u16().map_err(|e| format!("{e:?}"))? != sample.u16_v {
                return Err("u16 mismatch".into());
            }
            if r.get_i32().map_err(|e| format!("{e:?}"))? != sample.i32_v {
                return Err("i32 mismatch".into());
            }
            if r.get_u64().map_err(|e| format!("{e:?}"))? != sample.u64_v {
                return Err("u64 mismatch".into());
            }
            let got_f = r.get_f64().map_err(|e| format!("{e:?}"))?;
            if got_f.to_bits() != sample.f64_v.to_bits() {
                return Err("f64 bits mismatch".into());
            }
            if r.get_str().map_err(|e| format!("{e:?}"))? != sample.s {
                return Err("str mismatch".into());
            }
            if r.get_opt_str().map_err(|e| format!("{e:?}"))? != sample.opt_s.as_deref() {
                return Err("opt_str mismatch".into());
            }
            if r.get_string_vec().map_err(|e| format!("{e:?}"))? != sample.vec_s {
                return Err("string_vec mismatch".into());
            }
            if r.get_bytes().map_err(|e| format!("{e:?}"))? != sample.raw.as_slice() {
                return Err("bytes mismatch".into());
            }
            r.finish().map_err(|e| format!("trailing bytes: {e:?}"))?;
            Ok(())
        },
    );
}

#[test]
fn prop_hello_and_schema_tables_invertible() {
    for_all(
        PropSpec {
            commit: "dc328fb0 (#184)",
            subsystem: "IPC/exo-wire",
            bug_class: "Hello/HelloAck handshake and schema method/event ID lookup",
            invariant: "Hello and HelloAck framed payloads round-trip bit-for-bit, and arbitrary unknown method/event names never resolve to valid non-zero IDs",
        },
        1000,
        0x5749_5245_0004,
        vec![
            (1u8, 1u8, 0u16, 4096u32, 0u64, String::new()),
            (
                1u8,
                255u8,
                u16::MAX,
                MAX_FRAME_BYTES as u32,
                u64::MAX,
                "library.get".into(),
            ),
        ],
        |rng| {
            (
                rng.next_u8(),
                rng.next_u8(),
                (rng.next_u32() & 0xFFFF) as u16,
                rng.next_u32(),
                rng.next_u64(),
                rng.adversarial_string(32),
            )
        },
        |&(a, b, f, m, h, ref s)| {
            shrink_string(s)
                .into_iter()
                .map(|ss| (a, b, f, m, h, ss))
                .collect()
        },
        |&(min_v, max_v, flags, max_frame, hash, ref probe)| {
            let hello = HelloPayload {
                min_version: min_v,
                max_version: max_v,
                flags,
                max_frame_bytes: max_frame,
                schema_hash: hash,
            };
            let frame = encode_hello_frame(hello);
            let hdr = FrameHeader::decode(&frame[..HEADER_LEN].try_into().unwrap())
                .map_err(|e| format!("hello header: {e:?}"))?;
            if hdr.kind != FrameKind::Hello || hdr.payload_len as usize != HELLO_PAYLOAD_LEN {
                return Err("hello frame header invalid".into());
            }
            let got = HelloPayload::decode(&frame[HEADER_LEN..]).map_err(|e| format!("{e:?}"))?;
            if got != hello {
                return Err("hello payload mismatch".into());
            }

            let ack = HelloAckPayload {
                negotiated_version: min_v,
                status: max_v,
                flags,
                max_frame_bytes: max_frame,
                host_schema_hash: hash,
            };
            let ack_frame = encode_hello_ack_frame(ack);
            let got_ack =
                HelloAckPayload::decode(&ack_frame[HEADER_LEN..]).map_err(|e| format!("{e:?}"))?;
            if got_ack != ack {
                return Err("hello ack mismatch".into());
            }

            let mid = method_id(probe);
            if mid != 0 && method_name(mid) != Some(probe.as_str()) {
                return Err(format!("method_id({probe:?})={mid} did not invert"));
            }
            let eid = event_id(probe);
            if eid != 0 && event_name(eid) != Some(probe.as_str()) {
                return Err(format!("event_id({probe:?})={eid} did not invert"));
            }
            Ok(())
        },
    );
}
