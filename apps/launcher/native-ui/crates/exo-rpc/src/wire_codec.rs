use crate::events::ShellBootstrap;
use crate::media_types::MusicPlaybackReply;
use crate::types::{
    ArtBase, Game, GameExtras, GameGetReply, GameInclude, GameVariant, InstallProgress,
    LauncherSettings, LibraryPayload, TransferControl,
};
use exo_wire::{WireError, WireReader, WireWriter};

pub fn encode_game_id_param(id: &str) -> Vec<u8> {
    let mut w = WireWriter::with_capacity(4 + id.len());
    w.put_str(id);
    w.into_vec()
}

pub fn encode_cancel_param(target_req_id: u64) -> [u8; 8] {
    target_req_id.to_le_bytes()
}

pub fn decode_install_progress(r: &mut WireReader<'_>) -> Result<InstallProgress, WireError> {
    let game_id = r.get_opt_string()?;
    let phase = r.get_string()?;
    let percent = r.get_f64()?;
    let bytes_downloaded = r.get_u64()?;
    let bytes_to_download = r.get_u64()?;
    let bytes_per_second = r.get_u64()?;
    let status = r.get_opt_string()?;
    // The host's route for this transfer comes before the capability flags, so
    // the flags stay the frame's last byte.
    let control = match r.get_string()?.as_str() {
        "pause" => TransferControl::Pause,
        "openStore" => TransferControl::OpenStore,
        _ => TransferControl::None,
    };
    let store_url = r.get_opt_string()?;
    let flags = r.get_u8()?;
    Ok(InstallProgress {
        game_id,
        phase,
        percent,
        bytes_downloaded,
        bytes_to_download,
        bytes_per_second,
        status,
        can_cancel: (flags & (1 << 0)) != 0,
        is_active: (flags & (1 << 1)) != 0,
        can_pause: (flags & (1 << 2)) != 0,
        control,
        store_url,
    })
}

pub fn decode_install_progress_frame(bytes: &[u8]) -> Result<InstallProgress, WireError> {
    let mut r = WireReader::new(bytes);
    let val = decode_install_progress(&mut r)?;
    r.finish()?;
    Ok(val)
}

fn parse_anti_cheat_class(raw: Option<&str>) -> crate::anticheat::AntiCheatClass {
    match raw {
        Some("competitivePvP" | "competitivePvpOnline") => {
            crate::anticheat::AntiCheatClass::CompetitivePvpOnline
        }
        Some("onlinePvE" | "onlineNonCompetitivePve") => {
            crate::anticheat::AntiCheatClass::OnlineNonCompetitivePve
        }
        Some("offline" | "noAntiCheat" | "offlineAntiCheat") => {
            crate::anticheat::AntiCheatClass::OfflineAntiCheat
        }
        _ => crate::anticheat::AntiCheatClass::Unknown,
    }
}

fn decode_includes(r: &mut WireReader<'_>) -> Result<Vec<GameInclude>, WireError> {
    let len = r.get_u32()? as usize;
    if len > r.remaining() / 2 {
        return Err(WireError::UnexpectedEof);
    }
    let mut includes = Vec::with_capacity(len.min(256));
    for _ in 0..len {
        includes.push(GameInclude {
            app_id: r.get_opt_string()?,
            title: r.get_opt_string()?,
        });
    }
    Ok(includes)
}

fn decode_game_variant(r: &mut WireReader<'_>) -> Result<GameVariant, WireError> {
    let id = r.get_string()?;
    let store = r.get_string()?;
    let flags = r.get_u16()?;
    Ok(GameVariant {
        id,
        store,
        installed: flags & (1 << 0) != 0,
        owned: flags & (1 << 1) != 0,
        update_available: flags & (1 << 2) != 0,
        can_install: flags & (1 << 3) != 0,
        is_running: flags & (1 << 4) != 0,
        can_stop: flags & (1 << 5) != 0,
        playtime_kind: crate::types::PlaytimeKind::from_bits(((flags >> 6) & 3) as u8),
        size_approximate: flags & (1 << 8) != 0,
        family_shared: flags & (1 << 9) != 0,
        entitlement_state: r.get_opt_string()?,
        primary_action: r.get_opt_string()?,
        launch_target: r.get_opt_string()?,
        playtime_minutes: Some(r.get_u64()?),
        last_played_utc: r.get_opt_string()?,
        status: r.get_string()?,
        playtime_seed_minutes: r.get_opt_u64()?,
        size_bytes: r.get_opt_u64()?,
        deps: r.get_string_vec()?,
        launch_note: r.get_opt_string()?,
        shared_by: r.get_opt_string()?,
        includes: decode_includes(r)?,
        buy_url: r.get_opt_string()?,
        tags: r.get_string_vec()?,
        anti_cheat_class: parse_anti_cheat_class(r.get_opt_str()?),
    })
}

pub fn decode_game(r: &mut WireReader<'_>) -> Result<Game, WireError> {
    let id = r.get_string()?;
    let title = r.get_string()?;
    let store = r.get_string()?;
    let stores = r.get_string_vec()?;
    let flags = r.get_u16()?;
    let entitlement_state = r.get_opt_string()?;
    let primary_action = r.get_opt_string()?;
    let canonical_title_key = r.get_opt_string()?;
    let selected_variant_id = r.get_opt_string()?;
    let buy_url = r.get_opt_string()?;
    let cover_url = r.get_opt_string()?;
    let cover_source = r.get_opt_string()?;
    let hero_url = r.get_opt_string()?;
    let launch_target = r.get_opt_string()?;
    let art_revision = Some(r.get_u64()?);
    let playtime_minutes = r.get_u64()?;
    let playtime_seed_minutes = r.get_opt_u64()?;
    let size_bytes = r.get_opt_u64()?;
    let deps = r.get_string_vec()?;
    let status = r.get_opt_string()?;
    let launch_note = r.get_opt_string()?;
    let shared_by = r.get_opt_string()?;
    let last_played_utc = r.get_opt_string()?;
    let tags = r.get_string_vec()?;
    let anti_cheat_class = parse_anti_cheat_class(r.get_opt_str()?);
    let includes = decode_includes(r)?;
    let variants_len = r.get_u32()? as usize;
    if variants_len > r.remaining() / 40 {
        return Err(WireError::UnexpectedEof);
    }
    let mut variants = Vec::with_capacity(variants_len.min(64));
    for _ in 0..variants_len {
        variants.push(decode_game_variant(r)?);
    }

    Ok(Game {
        id,
        title,
        store,
        stores,
        installed: (flags & (1 << 0)) != 0,
        owned: (flags & (1 << 1)) != 0,
        entitlement_state,
        update_available: (flags & (1 << 2)) != 0,
        can_install: (flags & (1 << 3)) != 0,
        primary_action,
        canonical_title_key,
        selected_variant_id,
        buy_url,
        cover_url,
        cover_source,
        hero_url,
        launch_target,
        includes,
        anti_cheat_class,
        variants,
        art_revision,
        playtime_minutes,
        playtime_kind: crate::types::PlaytimeKind::from_bits(((flags >> 9) & 0x3) as u8),
        playtime_seed_minutes,
        size_bytes,
        size_approximate: (flags & (1 << 8)) != 0,
        deps,
        status,
        launch_note,
        family_shared: (flags & (1 << 4)) != 0,
        shared_by,
        last_played_utc,
        is_running: (flags & (1 << 5)) != 0,
        can_stop: (flags & (1 << 6)) != 0,
        is_add_portable: (flags & (1 << 7)) != 0,
        tags,
    })
}

pub fn decode_library_payload_from(
    r: &mut WireReader<'_>,
) -> Result<LibraryPayload, crate::RpcError> {
    let account_revision = r.get_u64()?;
    let sequence = r.get_u64()?;
    let count = r.get_u32()? as usize;
    let sort_mode = r.get_opt_string()?;
    let recent = r.get_string_vec()?;
    let progress = if r.get_bool()? {
        Some(decode_install_progress(r)?)
    } else {
        None
    };
    let games_len = r.get_u32()? as usize;
    if games_len > r.remaining() / 32 {
        return Err(WireError::UnexpectedEof.into());
    }
    let mut games = Vec::with_capacity(games_len.min(16384));
    for _ in 0..games_len {
        games.push(decode_game(r)?);
    }
    let stores = serde_json::from_slice(r.get_bytes()?)?;
    Ok(LibraryPayload {
        account_revision,
        sequence,
        queued_game_ids: Some(r.get_string_vec()?),
        paused_downloads: Some(serde_json::from_slice(r.get_bytes()?)?),
        stores,
        games,
        count,
        sort_mode,
        recent,
        progress,
    })
}

pub fn decode_library_payload(bytes: &[u8]) -> Result<LibraryPayload, crate::RpcError> {
    let mut r = WireReader::new(bytes);
    let val = decode_library_payload_from(&mut r)?;
    r.finish()?;
    Ok(val)
}

pub fn decode_game_get_reply(bytes: &[u8]) -> Result<GameGetReply, WireError> {
    let mut r = WireReader::new(bytes);
    let ok = r.get_bool()?;
    let account_revision = r.get_u64()?;
    let game = if r.get_bool()? {
        Some(decode_game(&mut r)?)
    } else {
        None
    };
    let message = r.get_opt_string()?;
    r.finish()?;
    Ok(GameGetReply {
        ok,
        game,
        message,
        account_revision,
    })
}

pub fn decode_game_extras(bytes: &[u8]) -> Result<GameExtras, WireError> {
    let mut r = WireReader::new(bytes);
    let ok = r.get_bool()?;
    let account_revision = r.get_u64()?;
    let coverage_revision = r.get_u64()?;
    let achievements_unlocked = r.get_opt_u32()?;
    let achievements_total = r.get_opt_u32()?;
    let message = r.get_opt_string()?;
    let count = r.get_u32()? as usize;
    if count > r.remaining() / 17 {
        return Err(WireError::UnexpectedEof);
    }
    let mut achievements = Vec::with_capacity(count.min(32));
    for _ in 0..count {
        achievements.push(crate::types::GameAchievementRow {
            id: r.get_string()?,
            name: r.get_string()?,
            description: r.get_string()?,
            icon_url: r.get_opt_string()?,
            unlocked: r.get_bool()?,
            hidden: r.get_bool()?,
            unlocked_at_utc: r.get_opt_string()?,
            global_unlock_percent: r.get_opt_f64()?,
        });
    }
    let download_bytes = r.get_opt_u64()?;
    let install_location = r.get_opt_string()?;
    r.finish()?;
    Ok(GameExtras {
        account_revision,
        coverage_revision,
        ok,
        achievements_unlocked,
        achievements_total,
        message,
        achievements,
        download_bytes,
        install_location,
    })
}

pub fn decode_shell_bootstrap(bytes: &[u8]) -> Result<ShellBootstrap, crate::RpcError> {
    let mut r = WireReader::new(bytes);
    let ok = r.get_bool().map_err(crate::RpcError::Wire)?;
    let library = decode_library_payload_from(&mut r)?;
    let art_base_bytes = r.get_bytes().map_err(crate::RpcError::Wire)?;
    let settings_bytes = r.get_bytes().map_err(crate::RpcError::Wire)?;
    let music_bytes = r.get_bytes().map_err(crate::RpcError::Wire)?;
    r.finish().map_err(crate::RpcError::Wire)?;

    let art_base: ArtBase = serde_json::from_slice(art_base_bytes)?;
    let settings: LauncherSettings = serde_json::from_slice(settings_bytes)?;
    let music_playback: MusicPlaybackReply = serde_json::from_slice(music_bytes)?;

    Ok(ShellBootstrap {
        ok,
        art_base,
        settings,
        library,
        music_playback,
    })
}

#[cfg(test)]
mod golden;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_binary_game_extras_and_install_progress() {
        let mut w = WireWriter::with_capacity(64);
        w.put_bool(true);
        w.put_u64(42);
        w.put_u64(13);
        w.put_opt_u32(Some(14));
        w.put_opt_u32(Some(40));
        w.put_opt_str(None);
        w.put_u32(0);
        w.put_opt_u64(None);
        w.put_opt_str(None);

        let extras = decode_game_extras(w.as_slice()).unwrap();
        assert!(extras.ok);
        assert_eq!(
            (extras.account_revision, extras.coverage_revision),
            (42, 13)
        );
        assert!(extras.achievements.is_empty());
        assert_eq!(extras.download_bytes, None);
        assert_eq!(extras.install_location, None);
        assert_eq!(extras.achievements_unlocked, Some(14));
        assert_eq!(extras.achievements_total, Some(40));

        let mut p = WireWriter::with_capacity(64);
        p.put_opt_str(Some("steam:10"));
        p.put_str("downloading");
        p.put_f64(48.5);
        p.put_u64(500_000);
        p.put_u64(1_000_000);
        p.put_u64(50_000);
        p.put_opt_str(Some("Downloading"));
        // The route comes before the flags: pause, a store page, or nothing.
        p.put_str("openStore");
        p.put_opt_str(Some("steam://open/downloads"));
        // canCancel | isActive | canPause: the host's bit for jobs Exo can pause.
        p.put_u8(0b111);
        let prog = decode_install_progress_frame(p.as_slice()).unwrap();
        assert_eq!(prog.game_id.as_deref(), Some("steam:10"));
        assert_eq!(prog.phase, "downloading");
        assert!(prog.can_cancel);
        assert!(prog.is_active);
        assert!(
            prog.can_pause,
            "the capability bit says Pause can stop this transfer"
        );
        assert_eq!(prog.control, TransferControl::OpenStore);
        assert_eq!(prog.store_url.as_deref(), Some("steam://open/downloads"));

        let mut none = WireWriter::with_capacity(64);
        none.put_opt_str(Some("riot:valorant"));
        none.put_str("installing");
        none.put_f64(20.0);
        none.put_u64(0);
        none.put_u64(0);
        none.put_u64(0);
        none.put_opt_str(None);
        none.put_str("none");
        none.put_opt_str(None);
        none.put_u8(0b011);
        let riot = decode_install_progress_frame(none.as_slice()).unwrap();
        assert_eq!(riot.control, TransferControl::None);
        assert_eq!(riot.store_url, None);
    }

    #[test]
    fn decodes_binary_library_and_game_get_reply() {
        let mut g = WireWriter::with_capacity(256);
        g.put_str("steam:870780");
        g.put_str("Control Resonant");
        g.put_str("steam");
        g.put_u32(1);
        g.put_str("steam");
        g.put_u16((1 << 0) | (1 << 1));
        g.put_opt_str(Some("owned"));
        g.put_opt_str(Some("play"));
        g.put_opt_str(Some("control resonant"));
        g.put_opt_str(Some("steam:870780"));
        g.put_opt_str(None);
        g.put_opt_str(Some("https://covers.exo-launcher.local/steam_870780.jpg"));
        g.put_opt_str(Some("steam"));
        g.put_opt_str(None);
        g.put_opt_str(Some("870780"));
        g.put_u64(3);
        g.put_u64(240);
        g.put_opt_u64(None);
        g.put_opt_u64(Some(42_000_000_000));
        g.put_u32(1);
        g.put_str("Steam");
        g.put_opt_str(Some("Ready"));
        g.put_opt_str(None);
        g.put_opt_str(None);
        g.put_opt_str(Some("2026-11-24T00:00:00Z"));
        g.put_u32(2);
        g.put_str("Action");
        g.put_str("Singleplayer");
        g.put_opt_str(Some("offline"));
        g.put_u32(0);
        g.put_u32(0);

        let mut lib = WireWriter::with_capacity(512);
        lib.put_u64(7);
        lib.put_u64(11);
        lib.put_u32(1);
        lib.put_opt_str(Some("recent"));
        lib.put_u32(1);
        lib.put_str("steam:870780");
        lib.put_bool(false);
        lib.put_u32(1);
        lib.put_raw(g.as_slice());
        lib.put_bytes(br#"[{"store":"epic","checkCode":"scan_failed"}]"#);
        lib.put_u32(1);
        lib.put_str("steam:1");
        lib.put_bytes(br#"[{"gameId":"steam:2","canResume":true}]"#);

        let parsed = decode_library_payload(lib.as_slice()).unwrap();
        assert_eq!(parsed.count, 1);
        assert_eq!((parsed.account_revision, parsed.sequence), (7, 11));
        assert_eq!(parsed.games[0].deps, ["Steam"]);
        assert_eq!(parsed.stores[0].check_code.as_deref(), Some("scan_failed"));
        assert_eq!(parsed.queued_game_ids.unwrap(), ["steam:1"]);
        let paused = parsed.paused_downloads.unwrap();
        assert_eq!(paused[0].game_id, "steam:2");
        assert!(paused[0].can_resume);
        assert_eq!(parsed.games.len(), 1);
        assert_eq!(parsed.games[0].id, "steam:870780");
        assert_eq!(parsed.games[0].title, "Control Resonant");
        assert!(parsed.games[0].installed);
        assert_eq!(parsed.games[0].playtime_minutes, 240);
        assert_eq!(parsed.games[0].tags, vec!["Action", "Singleplayer"]);
        assert_eq!(
            parsed.games[0].anti_cheat_class,
            crate::anticheat::AntiCheatClass::OfflineAntiCheat
        );

        let mut reply_w = WireWriter::with_capacity(512);
        reply_w.put_bool(true);
        reply_w.put_u64(7);
        reply_w.put_bool(true);
        reply_w.put_raw(g.as_slice());
        reply_w.put_opt_str(None);
        let reply = decode_game_get_reply(reply_w.as_slice()).unwrap();
        assert!(reply.ok);
        assert_eq!(reply.account_revision, 7);
        assert_eq!(reply.game.unwrap().title, "Control Resonant");
    }

    #[test]
    fn decodes_binary_playtime_kind_and_seed() {
        let mut g = WireWriter::with_capacity(256);
        g.put_str("riot:valorant");
        g.put_str("VALORANT");
        g.put_str("riot");
        g.put_u32(1);
        g.put_str("riot");
        g.put_u16((1 << 0) | (1 << 1) | (2 << 9));
        g.put_opt_str(Some("owned"));
        g.put_opt_str(Some("play"));
        g.put_opt_str(Some("valorant"));
        g.put_opt_str(Some("riot:valorant"));
        g.put_opt_str(None);
        g.put_opt_str(None);
        g.put_opt_str(None);
        g.put_opt_str(None);
        g.put_opt_str(Some("valorant"));
        g.put_u64(1);
        g.put_u64(13140);
        g.put_opt_u64(Some(12720));
        g.put_opt_u64(None);
        g.put_u32(0);
        g.put_opt_str(Some("Ready"));
        g.put_opt_str(None);
        g.put_opt_str(None);
        g.put_opt_str(None);
        g.put_u32(0);
        g.put_opt_str(None);
        g.put_u32(0);
        g.put_u32(1);
        g.put_str("riot:valorant");
        g.put_str("riot");
        g.put_u16((1 << 0) | (1 << 1) | (3 << 6));
        g.put_opt_str(Some("owned"));
        g.put_opt_str(Some("play"));
        g.put_opt_str(Some("valorant"));
        g.put_u64(420);
        g.put_opt_str(None);
        g.put_str("Ready");
        g.put_opt_u64(None);
        g.put_opt_u64(Some(9_000_000_000));
        g.put_u32(0);
        g.put_opt_str(None);
        g.put_opt_str(None);
        g.put_u32(0);
        g.put_opt_str(None);
        g.put_u32(0);
        g.put_opt_str(None);

        let mut r = WireReader::new(g.as_slice());
        let parsed = decode_game(&mut r).unwrap();
        r.finish().unwrap();
        assert_eq!(parsed.variants[0].size_bytes, Some(9_000_000_000));
        assert_eq!(parsed.playtime_minutes, 13140);
        assert_eq!(parsed.playtime_kind, crate::types::PlaytimeKind::Estimated);
        assert_eq!(parsed.playtime_seed_minutes, Some(12720));
        assert_eq!(
            parsed.variants[0].playtime_kind,
            crate::types::PlaytimeKind::Tracked
        );
    }

    #[test]
    fn binary_game_extras_require_revisions_and_decode_enriched_rows() {
        let mut legacy = WireWriter::with_capacity(64);
        legacy.put_bool(true);
        legacy.put_opt_u32(Some(12));
        legacy.put_opt_u32(Some(40));
        legacy.put_opt_str(None);
        assert!(decode_game_extras(legacy.as_slice()).is_err());

        let mut rich = WireWriter::with_capacity(256);
        rich.put_bool(true);
        rich.put_u64(34);
        rich.put_u64(56);
        rich.put_opt_u32(Some(34));
        rich.put_opt_u32(Some(57));
        rich.put_opt_str(None);
        rich.put_u32(1);
        rich.put_str("ach_elden");
        rich.put_str("Elden Lord");
        rich.put_str("Achieved the ending.");
        rich.put_opt_str(Some("https://example.invalid/icon.png"));
        rich.put_bool(true);
        rich.put_bool(false);
        rich.put_opt_str(Some("2026-12-09T10:00:00Z"));
        rich.put_opt_f64(Some(2.4));
        rich.put_opt_u64(Some(46_400_000_000));
        rich.put_opt_str(Some(r"C:\Games"));
        let p_rich = decode_game_extras(rich.as_slice()).unwrap();
        assert_eq!(p_rich.achievements.len(), 1);
        assert_eq!(p_rich.achievements[0].name, "Elden Lord");
        assert!(p_rich.achievements[0].unlocked);
        assert_eq!(
            p_rich.achievements[0].unlocked_at_utc.as_deref(),
            Some("2026-12-09T10:00:00Z")
        );
        assert_eq!(p_rich.achievements[0].global_unlock_percent, Some(2.4));
        assert_eq!(p_rich.download_bytes, Some(46_400_000_000));
        assert_eq!(p_rich.install_location.as_deref(), Some(r"C:\Games"));
    }

    #[test]
    fn decodes_json_game_details_and_event() {
        let details: crate::GameDetails = serde_json::from_str(r#"{"ok":true,"id":"steam:1","description":"D","genres":["RPG"],"modes":["single-player"],"metacriticScore":96,"screenshots":["https://img.example/a.jpg"],"cloudSaves":true,"news":[{"title":"N","dateUtc":"2026-12-01T00:00:00Z","url":"https://example.invalid/n"}],"recentAchievements":[{"name":"A","globalUnlockPercent":12.5,"unlockedAtUtc":"2026-01-01T00:00:00Z"}],"installSizeBytes":123}"#).unwrap();
        assert_eq!(details.metacritic_score, Some(96));
        assert_eq!(details.news[0].title, "N");
        assert_eq!(
            details.recent_achievements[0].global_unlock_percent,
            Some(12.5)
        );
        assert_eq!(details.install_size_bytes, Some(123));
        let event: crate::GameDetailsEvent =
            serde_json::from_str(r#"{"id":"steam:1","details":{"ok":true,"id":"steam:1"}}"#)
                .unwrap();
        assert_eq!(event.id, "steam:1");
        assert!(event.details.ok);
        let sparse: crate::GameDetails =
            serde_json::from_str(r#"{"ok":true,"id":"local:add"}"#).unwrap();
        assert!(sparse.genres.is_empty() && sparse.news.is_empty() && sparse.description.is_none());
    }
}
