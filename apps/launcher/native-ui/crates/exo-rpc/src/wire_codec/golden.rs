use super::*;
use crate::anticheat::AntiCheatClass;
use crate::types::PlaytimeKind;
use crate::{
    DispatchQueue, DispatchWork, HostEvent, PendingTable, WirePayload, decode_wire_typed,
    dispatch_wire_frame,
};
use exo_wire::{FrameHeader, FrameKind, HEADER_LEN, PayloadEncoding};
use serde::de::DeserializeOwned;
use std::sync::Mutex;

const ACCOUNT: u64 = 4_294_967_301;
const SEQUENCE: u64 = 8_589_934_599;
const COVERAGE: u64 = 12_884_901_899;

fn frame(key: &str) -> (FrameHeader, Vec<u8>) {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../ExoLauncher.Tests/Golden/wire.layout.json"
    ))
    .unwrap();
    assert_eq!(data["schemaVersion"], exo_wire::WIRE_SCHEMA_VERSION);
    assert_eq!(
        data["schemaHash"],
        format!("0x{:016x}", exo_wire::SCHEMA_HASH)
    );
    let hex = data[key].as_str().unwrap();
    assert_eq!(hex.len() % 2, 0);
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let header = FrameHeader::decode(bytes[..HEADER_LEN].try_into().unwrap()).unwrap();
    let body = bytes[HEADER_LEN..].to_vec();
    assert_eq!(header.payload_len as usize, body.len());
    assert_eq!(body[0], PayloadEncoding::BinaryTyped as u8);
    (header, body)
}

fn reply<T: DeserializeOwned + 'static>(key: &str, method_id: u16) -> T {
    let (header, body) = frame(key);
    assert_eq!(header.kind, FrameKind::ResponseOk);
    assert_eq!(header.method_id, method_id);
    assert_ne!(header.req_id, 0);
    decode_wire_typed(WirePayload::Binary {
        method_id,
        bytes: body[1..].to_vec(),
    })
    .unwrap()
}

fn event(key: &str) -> HostEvent {
    let (header, body) = frame(key);
    assert_eq!(header.kind, FrameKind::Event);
    assert_eq!(header.req_id, 0);
    let queue = DispatchQueue::new(4);
    dispatch_wire_frame(
        header,
        &body,
        &Mutex::new(PendingTable::with_defaults()),
        &queue,
    );
    queue.close();
    let Some(DispatchWork::Event(event)) = queue.pop_blocking() else {
        panic!("the native client dropped the host's {key} event")
    };
    *event
}

fn check_game(game: &Game) {
    assert_eq!(game.id, "steam:620");
    assert_eq!(game.deps, ["Steam client"]);
    assert_eq!(game.playtime_minutes, 245);
    assert_eq!(game.variants.len(), 2);
    let steam = game.for_copy(&game.variants[0]);
    assert!(steam.installed && steam.owned && steam.can_stop && steam.is_running);
    assert!(steam.family_shared && steam.size_approximate);
    assert_eq!(steam.shared_by.as_deref(), Some("Jó"));
    assert_eq!(steam.playtime_minutes, 215);
    assert_eq!(steam.playtime_kind, PlaytimeKind::Estimated);
    assert_eq!(steam.playtime_seed_minutes, Some(60));
    assert_eq!(steam.size_bytes, Some(9_345_678_901));
    assert_eq!(steam.tags, ["Puzzle", "Co-op"]);
    assert_eq!(steam.deps, ["Steam client", "DirectX"]);
    assert_eq!(steam.includes[0].app_id.as_deref(), Some("621"));
    assert_eq!(steam.includes[0].title.as_deref(), Some("Bonus chapter"));
    assert_eq!(steam.launch_note.as_deref(), Some("Shared copy"));
    assert_eq!(steam.anti_cheat_class, AntiCheatClass::OfflineAntiCheat);
    let epic = game.for_copy(&game.variants[1]);
    assert_eq!(epic.id, "epic:other");
    assert!(!epic.installed && !epic.owned && !epic.family_shared && !epic.size_approximate);
    assert_eq!(epic.entitlement_state.as_deref(), Some("notOwned"));
    assert_eq!(epic.playtime_kind, PlaytimeKind::Tracked);
    assert_eq!(epic.playtime_minutes, 30);
    assert_eq!(epic.playtime_seed_minutes, None);
    assert_eq!(epic.size_bytes, None);
    assert!(epic.shared_by.is_none() && epic.tags.is_empty() && epic.deps.is_empty());
    assert!(epic.includes.is_empty() && epic.launch_note.is_none());
    assert_eq!(
        epic.buy_url.as_deref(),
        Some("https://store.epicgames.com/en-US/p/example")
    );
    assert_eq!(epic.anti_cheat_class, AntiCheatClass::CompetitivePvpOnline);
}

#[test]
fn decodes_the_hosts_binary_responses_and_events_without_losing_identity_or_sibling_facts() {
    let first: LibraryPayload = reply("library", exo_wire::METHOD_ID_LIBRARY_GET);
    let boot: ShellBootstrap = reply("bootstrap", exo_wire::METHOD_ID_SHELL_BOOTSTRAP);
    let HostEvent::LibraryUpdated(update) = event("libraryUpdated") else {
        panic!("expected library.updated")
    };
    assert_eq!(first.sequence, SEQUENCE);
    assert_eq!(boot.library.sequence, SEQUENCE);
    assert_eq!(update.sequence, SEQUENCE + 1);
    for library in [&first, &boot.library, &update] {
        assert_eq!(library.account_revision, ACCOUNT);
        assert_eq!(library.stores[0].check_sequence, 4_294_967_319);
        assert_eq!(library.progress.as_ref().unwrap().phase, "idle");
        assert_eq!(library.count, 1);
        check_game(&library.games[0]);
    }
    let get: GameGetReply = reply("gameGet", exo_wire::METHOD_ID_GAME_GET);
    assert_eq!(get.account_revision, ACCOUNT);
    check_game(&get.game.unwrap());
    let extra: GameExtras = reply("gameExtras", exo_wire::METHOD_ID_GAME_EXTRAS);
    assert_eq!(extra.account_revision, ACCOUNT);
    assert_eq!(extra.coverage_revision, COVERAGE);
    assert_eq!(extra.achievements_unlocked, Some(3));
    assert_eq!(extra.achievements_total, Some(9));
    assert_eq!(extra.achievements[0].id, "a3");
    assert_eq!(extra.achievements[0].global_unlock_percent, Some(3.5));
    assert_eq!(extra.download_bytes, Some(12_345_678_901));
    let HostEvent::InstallProgress(progress) = event("progress") else {
        panic!("expected install.progress")
    };
    assert_eq!(progress.game_id.as_deref(), Some("steam:620"));
    assert!(progress.can_pause && progress.can_cancel && progress.is_active);
}

#[test]
fn truncated_or_extended_host_records_are_rejected() {
    fn reject_incomplete<T, E>(key: &str, read: impl Fn(&[u8]) -> Result<T, E>) {
        let (_, mut body) = frame(key);
        for end in 1..body.len() {
            assert!(
                read(&body[1..end]).is_err(),
                "accepted {key} truncated at {end}"
            );
        }
        body.push(0);
        assert!(read(&body[1..]).is_err(), "accepted extra data for {key}");
    }
    reject_incomplete("library", decode_library_payload);
    reject_incomplete("gameGet", decode_game_get_reply);
    reject_incomplete("gameExtras", decode_game_extras);
    reject_incomplete("bootstrap", decode_shell_bootstrap);
    reject_incomplete("progress", decode_install_progress_frame);
}
