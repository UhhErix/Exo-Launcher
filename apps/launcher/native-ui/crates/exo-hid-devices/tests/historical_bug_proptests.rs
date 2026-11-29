#[path = "../../../tests_common/proptest_harness.rs"]
mod prop;

use exo_hid_devices::drivers::ClickMode;
use exo_hid_devices::drivers::finalmouse::{
    CMD_BOOTLOADER_DFU, CMD_FACTORY_RESET, MAGIC_DEVICE, PACKET_LEN, checksum,
    decode_click_mode_byte, encode_click_mode_payload, encode_packet, parse_hex_rgb, verify_reply,
};
use exo_hid_devices::drivers::razer::{
    CLASS_DEVICE, CMD_BOOTLOADER as RAZER_BOOTLOADER, REPORT_LEN as RAZER_REPORT_LEN, STATUS_OK,
    crc_xor as razer_crc, decode_polling_8k, encode_polling_8k, encode_report as razer_encode,
    verify_reply as razer_verify_reply,
};
use exo_hid_devices::drivers::wooting::capabilities_for_pid;
use prop::{PropSpec, for_all, shrink_bytes, shrink_string};

#[test]
fn prop_finalmouse_packet_checksum_bootloader_block_and_click_mode() {
    for_all(
        PropSpec {
            commit: "26a46538 (#157) / 745b5f7e (#149)",
            subsystem: "Mouse/HID/exo-hid-devices",
            bug_class: "Finalmouse HID packet framing, DFU safety block, checksum tamper, and TMR-DS click mode encoding",
            invariant: "DFU/factory-reset opcodes are always blocked; valid encoded packets have exact 64-byte length and XOR checksum; single-bit corruption in any reply byte is rejected; Ultraclick/IntentTrigger/Standard bitfields round-trip",
        },
        2000,
        0x4849_4401,
        vec![
            (CMD_BOOTLOADER_DFU, vec![], 0usize, 1u8),
            (CMD_FACTORY_RESET, vec![0x01], 0usize, 1u8),
            (0x01, vec![], 0usize, 1u8),
            (0x1F, vec![0; 60], 63usize, 0x80u8),
            (0x1F, vec![0; 61], 0usize, 1u8),
        ],
        |rng| {
            let cmd = match rng.next_usize(10) {
                0 => CMD_BOOTLOADER_DFU,
                1 => CMD_FACTORY_RESET,
                _ => rng.next_u8(),
            };
            let len = if rng.next_usize(8) == 0 {
                rng.range_i32(61, 80) as usize
            } else {
                rng.next_usize(PACKET_LEN - 3)
            };
            let payload: Vec<u8> = (0..len).map(|_| rng.next_u8()).collect();
            let flip_idx = rng.next_usize(PACKET_LEN);
            let flip_bit = 1u8 << rng.next_usize(8);
            (cmd, payload, flip_idx, flip_bit)
        },
        |(cmd, payload, fi, fb)| {
            shrink_bytes(payload)
                .into_iter()
                .take(4)
                .map(|p| (*cmd, p, *fi, *fb))
                .collect()
        },
        |(cmd, payload, flip_idx, flip_bit)| {
            let res = encode_packet(*cmd, payload);
            if *cmd == CMD_BOOTLOADER_DFU || *cmd == CMD_FACTORY_RESET {
                if res.is_ok() {
                    return Err(format!(
                        "dangerous Finalmouse opcode 0x{cmd:02X} was allowed"
                    ));
                }
                return Ok(());
            }
            if payload.len() > PACKET_LEN - 4 {
                if res.is_ok() {
                    return Err(format!("overflow payload len {} accepted", payload.len()));
                }
                return Ok(());
            }
            let pkt = res.map_err(|e| format!("valid packet failed: {e:?}"))?;
            if pkt.len() != PACKET_LEN {
                return Err(format!("bad packet len {}", pkt.len()));
            }
            let mut reply = pkt.clone();
            reply[0] = MAGIC_DEVICE;
            reply[PACKET_LEN - 1] = checksum(&reply[..PACKET_LEN - 1]);
            let decoded = verify_reply(&reply, *cmd).map_err(|e| format!("{e:?}"))?;
            if decoded != payload.as_slice() {
                return Err("verified Finalmouse reply payload mismatch".into());
            }
            let mut corrupted = reply;
            corrupted[*flip_idx % PACKET_LEN] ^= *flip_bit;
            if verify_reply(&corrupted, *cmd).is_ok() {
                return Err(format!(
                    "bit-flipped Finalmouse reply at byte {flip_idx} passed verification"
                ));
            }
            Ok(())
        },
    );

    // TMR-DS click mode round-trip for every (right, left, debounce) combination
    const MODES: [ClickMode; 3] = [
        ClickMode::Standard,
        ClickMode::IntentTrigger,
        ClickMode::UltraClick,
    ];
    for r in MODES {
        for l in MODES {
            for db in [0u8, 1, 4, 16, 255] {
                let payload = encode_click_mode_payload(r, l, db);
                assert_eq!(decode_click_mode_byte(payload[0]), r);
                assert_eq!(decode_click_mode_byte(payload[1]), l);
                assert_eq!(payload[2], db);
                assert_eq!(payload[3], db);
            }
        }
    }
}

#[test]
fn prop_razer_report_crc_bootloader_block_and_polling_roundtrip() {
    for_all(
        PropSpec {
            commit: "451e1f91 (#44) / dc328fb0 (#201)",
            subsystem: "Mouse/HID/exo-hid-devices",
            bug_class: "Razer HID CRC verification, bootloader block, and 8K polling codec",
            invariant: "Razer bootloader command (0x00/0x02) is always blocked; args > 80 bytes rejected; valid replies verify and any single-bit flip in CRC-covered bytes [2..89] is rejected; valid polling rates round-trip",
        },
        1500,
        0x4849_4402,
        vec![
            (CLASS_DEVICE, RAZER_BOOTLOADER, vec![], 2usize, 1u8),
            (0x0B, 0x14, vec![0x01, 0x01, 0xFE], 88usize, 0x01u8),
            (0x04, 0x05, vec![0; 81], 10usize, 1u8),
        ],
        |rng| {
            let cls = if rng.next_usize(10) == 0 {
                CLASS_DEVICE
            } else {
                rng.next_u8()
            };
            let cmd = if cls == CLASS_DEVICE && rng.next_usize(3) == 0 {
                RAZER_BOOTLOADER
            } else {
                rng.next_u8()
            };
            let len = if rng.next_usize(8) == 0 {
                rng.range_i32(81, 100) as usize
            } else {
                rng.next_usize(81)
            };
            let args: Vec<u8> = (0..len).map(|_| rng.next_u8()).collect();
            let flip_idx = rng.range_i32(2, 88) as usize;
            let flip_bit = 1u8 << rng.next_usize(8);
            (cls, cmd, args, flip_idx, flip_bit)
        },
        |(cls, cmd, args, fi, fb)| {
            shrink_bytes(args)
                .into_iter()
                .take(4)
                .map(|a| (*cls, *cmd, a, *fi, *fb))
                .collect()
        },
        |(cls, cmd, args, flip_idx, flip_bit)| {
            let res = razer_encode(0x1F, *cls, *cmd, args);
            if *cls == CLASS_DEVICE && *cmd == RAZER_BOOTLOADER {
                if res.is_ok() {
                    return Err("Razer bootloader command was allowed".into());
                }
                return Ok(());
            }
            if args.len() > 80 {
                if res.is_ok() {
                    return Err("Razer args > 80 bytes accepted".into());
                }
                return Ok(());
            }
            let mut report = res.map_err(|e| format!("{e:?}"))?;
            if report.len() != RAZER_REPORT_LEN {
                return Err(format!("bad Razer report len {}", report.len()));
            }
            report[0] = STATUS_OK;
            report[88] = razer_crc(&report);
            let verified = razer_verify_reply(&report, *cls, *cmd).map_err(|e| format!("{e:?}"))?;
            if verified != args.as_slice() {
                return Err("Razer reply args mismatch".into());
            }
            let mut bad = report;
            bad[*flip_idx] ^= *flip_bit;
            if razer_verify_reply(&bad, *cls, *cmd).is_ok() {
                return Err(format!("corrupted Razer byte {flip_idx} passed CRC check"));
            }
            Ok(())
        },
    );

    for hz in [125u16, 250, 500, 1000, 2000, 4000, 8000] {
        assert_eq!(decode_polling_8k(encode_polling_8k(hz)), hz);
    }
}

#[test]
fn prop_hid_parsers_and_wooting_capabilities_safe_over_all_inputs() {
    for_all(
        PropSpec {
            commit: "1759d4d9 (#131) / 26a46538 (#157)",
            subsystem: "Mouse/Keyboard/exo-hid-devices",
            bug_class: "Wooting PID bounds & Finalmouse hex RGB parsing",
            invariant: "Every recognized Wooting VID/PID has valid actuation bounds (0 < min < max <= 4.0) and positive report len; parse_hex_rgb never panics on arbitrary Unicode/malformed strings",
        },
        1500,
        0x4849_4403,
        vec![
            (0x31E3u16, 0x1310u16, String::new()),
            (0x03EBu16, 0xFF01u16, "#éééééé".into()),
            (0x31E3u16, 0x1400u16, "🎮🎮".into()),
        ],
        |rng| {
            let rand_vid = rng.next_u32() as u16;
            let vid = *rng.choose(&[0x31E3u16, 0x03EB, 0x1532, 0x046D, rand_vid]);
            let pid = (rng.next_u32() & 0xFFFF) as u16;
            (vid, pid, rng.adversarial_string(16))
        },
        |(v, p, s)| {
            shrink_string(s)
                .into_iter()
                .take(4)
                .map(|ss| (*v, *p, ss))
                .collect()
        },
        |(vid, pid, hex_s)| {
            if let Some(cap) = capabilities_for_pid(*vid, *pid)
                && (cap.output_report_len == 0
                    || !(0.0 < cap.min_actuation_mm && cap.min_actuation_mm < cap.max_actuation_mm)
                    || cap.max_actuation_mm > 4.0)
            {
                return Err(format!("invalid Wooting capability bounds: {cap:?}"));
            }
            let _ = parse_hex_rgb(hex_s);
            Ok(())
        },
    );
}
