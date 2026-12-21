//! The Today capsule, its panel and the activity banner.
use crate::shell;
use crate::state::{AppState, Room};
use crate::today::{
    BANNER_SECS, Fit, Glyph, Note, NoteKind, TODAY_KEY, WeatherState, condition_words, day_label,
    glyph_for, hour_label,
};
use exo_kit::proof::{Proof, settle};
use rune::Runtime;
use serde_json::json;

fn library() -> AppState {
    let mut s = AppState::with_demo_games();
    s.room = Room::Library;
    s.settings.reduce_motion = true;
    s.library_all_games = true;
    s
}

fn note(id: &str) -> Note {
    Note {
        id: id.into(),
        kind: NoteKind::Discord,
        unread: false,
        title: "Mika".into(),
        body: "lobby's open".into(),
        icon: String::new(),
        channel: String::new(),
        at_ms: crate::state::now_unix_ms(),
    }
}

const BELL: &str = crate::today::BELL_KEY;

fn docked_bell(rt: &Runtime<AppState>) -> bool {
    let (Some((bell, _)), Some((today, _))) = (rt.presented(BELL), rt.presented("titlebar-today"))
    else {
        return false;
    };
    bell[0] >= today[0] && bell[0] + bell[2] <= today[0] + today[2]
}

fn in_call(s: &mut AppState) {
    s.discord_host.apply_status(&json!({
        "enabled": true, "phase": "ready", "appFound": true, "running": true,
        "callRevision": 1, "callStartedMs": crate::state::now_unix_ms() - 65_000
    }));
    s.apply_discord_voice(&json!({"link":"ready", "inCall":true, "mute":false, "deaf":false}));
}

#[test]
fn weather_codes_read_as_words_and_glyphs() {
    assert_eq!(condition_words("MostlyCloudy"), "Mostly cloudy");
    assert_eq!(condition_words("Clear"), "Clear");
    assert_eq!(glyph_for("Clear", true), Glyph::Sun);
    assert_eq!(glyph_for("MostlyClear", false), Glyph::Moon);
    assert_eq!(glyph_for("PartlyCloudy", true), Glyph::CloudSun);
    assert_eq!(glyph_for("PartlyCloudy", false), Glyph::CloudMoon);
    assert_eq!(glyph_for("HeavyRain", true), Glyph::Rain);
    assert_eq!(glyph_for("WintryMix", true), Glyph::Snow);
    assert_eq!(glyph_for("ScatteredThunderstorms", true), Glyph::Storm);
    assert_eq!(glyph_for("Haze", true), Glyph::Fog);
    assert_eq!(glyph_for("Breezy", true), Glyph::Cloud);
    assert_eq!(glyph_for("SomethingNew", true), Glyph::Cloud);
}

#[test]
fn forecast_hours_and_days_follow_the_clock_format() {
    let monday_0941 = 1_797_241_260_000;
    let hour = 3_600_000;
    assert_eq!(hour_label(monday_0941 + hour, true, true), "10 AM");
    assert_eq!(hour_label(monday_0941 + 3 * hour, true, true), "12 PM");
    assert_eq!(hour_label(monday_0941 + 15 * hour, true, true), "12 AM");
    assert_eq!(hour_label(monday_0941 + 4 * hour, false, true), "13");
    assert_eq!(day_label(monday_0941, true, true), "Today");
    assert_eq!(day_label(monday_0941 + 24 * hour, false, true), "Tue");
    assert_eq!(day_label(monday_0941 + 6 * 24 * hour, false, true), "Sun");
}

#[test]
fn notifications_stay_in_the_bar_outside_the_weather_panel() {
    let mut rt = Proof::runtime(library(), shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    assert!(rt.presented("today-banner").is_none());
    rt.update(|s, _| assert!(s.today_post(note("a"))));
    settle(&mut rt);
    assert!(rt.presented("today-banner").is_some());
    assert!(rt.presented("today-banner-title").is_some());
    assert_eq!(rt.state.today.unseen(), 1);
    rt.update(|s, _| assert!(!s.today_post(note("a")), "the same message twice"));
    rt.update(|s, tx| {
        let at = s.clock_secs() + BANNER_SECS + 0.1;
        s.tick_today(at, tx);
    });
    settle(&mut rt);
    assert!(rt.presented("today-banner").is_none());
    assert!(
        docked_bell(&rt),
        "the count waits beside the weather and the time"
    );
    assert!(rt.presented("today-banner-body").is_none());
    assert_eq!(rt.state.today.unseen(), 1);
    rt.try_click(TODAY_KEY).expect("Today capsule");
    settle(&mut rt);
    assert!(rt.presented("today-panel").is_some());
    assert!(rt.presented("today-date").is_some());
    for key in [
        "today-note-a",
        "today-notes-title",
        "today-notes-clear",
        "today-discord-allow",
    ] {
        assert!(rt.presented(key).is_none(), "{key}");
    }
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    rt.try_click(BELL).unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.today.unseen(), 1);
    rt.try_click("message-row-a").expect("the note");
    settle(&mut rt);
    assert_eq!(rt.state.room, Room::Discord);
    assert!(!rt.state.today.open);
}

#[cfg(windows)]
#[tear_pbt::test(runs = 8)]
fn background_notes_are_read_and_cleared_in_the_bar_without_windows_toasts() {
    use exo_rpc::exo_wire;
    use tear_pbt::prelude::*;

    property(r#gen::u8_range(1..=3), |_, count| {
        let host = crate::host_recorder::RecordingHost::start();
        let mut s = library();
        host.attach(&mut s);
        s.set_window_visible(false);
        for i in 0..count {
            assert!(s.today_post(Note {
                kind: NoteKind::Achievement,
                ..note(&i.to_string())
            }));
        }
        s.set_window_visible(true);
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        assert_eq!(rt.state.today.unseen(), usize::from(count));
        rt.try_click(BELL).expect("open notifications");
        settle(&mut rt);
        for i in 0..count {
            assert!(rt.presented(&format!("message-row-{i}")).is_some());
        }
        rt.try_click("today-notes-clear").expect("clear notes");
        settle(&mut rt);
        assert!(rt.presented("message-card").is_none());
        assert!(rt.presented("today-banner").is_none());
        assert!(rt.presented(BELL).is_none());
        assert!(rt.state.today.notes.is_empty());
        let sent = host.sent();
        for name in ["app.notify", "app.notifyClear"] {
            assert!(sent.iter().all(|(method, _)| method != name), "{name}");
            assert_eq!(
                exo_wire::method_id(name),
                exo_wire::METHOD_ID_UNKNOWN,
                "{name}"
            );
            assert_eq!(
                exo_wire::event_id(name),
                exo_wire::EVENT_ID_UNKNOWN,
                "{name}"
            );
        }
    })
    .check();
}

#[test]
fn a_resting_pointer_keeps_the_banner_open() {
    let mut s = library();
    s.today_post(note("b"));
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| s.today_banner_hover(true, tx));
    rt.update(|s, tx| {
        let at = s.clock_secs() + BANNER_SECS * 3.0;
        s.tick_today(at, tx);
    });
    assert!(rt.state.today.banner.is_some());
    rt.update(|s, tx| {
        s.today_post(note("c"));
        assert!(s.today.banner_hover);
        s.set_window_visible(false);
        s.today_post(note("d"));
        s.set_window_visible(true);
        s.tick_today(0.1, tx);
        assert!(s.today.banner.is_none());
        assert!(!s.today.banner_hover);
        assert_eq!(s.today.unseen(), 3);
    });
}

#[test]
fn history_scrolls_within_a_short_window_and_only_retained_notes_count() {
    let mut s = library();
    for i in 0..35 {
        s.today_post(note(&i.to_string()));
    }
    assert_eq!(s.today.unseen(), 30);
    let mut rt = Proof::runtime(s, shell::view, (1280.0, 720.0), 1.0);
    settle(&mut rt);
    rt.try_click("today-banner-open").unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.today.unseen(), 30);
    assert!(rt.scroll_max_f64("message-scroll").unwrap().1 > 0.0);
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    rt.try_click(TODAY_KEY).unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.today.unseen(), 30);
    let (panel, _) = rt.presented("today-panel").unwrap();
    assert!(panel[1] >= 0.0 && panel[1] + panel[3] <= 720.0, "{panel:?}");
    assert!(rt.find("today-note-5").is_none());
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    rt.try_click(BELL).unwrap();
    settle(&mut rt);
    assert!(rt.presented("message-row-5").is_some());
    rt.update(|s, _| {
        s.today_post(note("while-open"));
        assert!(s.today.banner.is_none());
        assert_eq!(s.today.unseen(), 31);
    });
}

#[cfg(windows)]
#[test]
fn clock_uses_the_hour_token_and_now_is_the_weather_right_now() {
    for (pattern, twelve) in [
        ("HH:mm", false),
        ("tt h:mm", true),
        ("'h' H:mm", false),
        ("hh:mm", true),
    ] {
        assert_eq!(
            crate::today::twelve_hour_pattern(&pattern.encode_utf16().collect::<Vec<_>>()),
            twelve
        );
    }
    let mut s = library();
    s.today.weather.as_mut().unwrap().hours.remove(0);
    let mut rt = Proof::runtime(s, shell::view, (1280.0, 720.0), 1.0);
    settle(&mut rt);
    rt.try_click(TODAY_KEY).unwrap();
    settle(&mut rt);
    let words = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
            .unwrap()
    };
    assert_eq!(words("today-hour-label-0"), "Now");
    assert_eq!(
        words("today-hour-temp-0"),
        words("today-now-temp"),
        "Now matches the heading"
    );
    assert_eq!(words("today-hour-label-1"), "10 AM");
    assert_eq!(words("today-hour-label-5"), "2 PM");
    assert!(rt.presented("today-hour-label-6").is_none());
}

#[cfg(windows)]
#[test]
fn allowing_messages_asks_once_and_a_failed_request_does_not_stick() {
    use crate::discord_voice::VoiceLink;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "discord.host.voice.link").then(|| Ok(json!({"ok":false})))
    });
    let mut s = library();
    in_call(&mut s);
    host.attach(&mut s);
    s.open_settings();
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.try_click("set-discord-allow")
        .expect("Discord prompt in General");
    rt.update(|s, tx| s.today_allow_discord(tx));
    assert_eq!(rt.state.discord_voice.link, VoiceLink::Linking);
    host.receive(&mut rt);
    assert_eq!(rt.state.discord_voice.link, VoiceLink::Ready);
    assert_eq!(
        host.sent()
            .iter()
            .filter(|(method, _)| method == "discord.host.voice.link")
            .count(),
        1
    );
}

#[cfg(windows)]
#[test]
fn conversation_clears_transients_and_only_requests_a_channel_in_discord() {
    let host = crate::host_recorder::RecordingHost::start();
    let channel = "1234567890123456789";
    let mut s = library();
    host.attach(&mut s);
    assert!(s.today_discord_note(&json!({
        "id":"m1", "channelId":channel, "title":"Mika", "body":"Hello", "at":5
    })));
    let channels = || {
        host.sent()
            .into_iter()
            .filter(|(method, _)| method == "discord.host.channel")
            .map(|(_, params)| params)
            .collect::<Vec<_>>()
    };
    s.today_finish_conversation("discord-m1", channel.into());
    assert_eq!(s.room, Room::Library);
    assert!(s.today.notes[0].unread && channels().is_empty());

    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| {
        s.open_palette(tx);
        s.open_context_menu(crate::state::ContextMenuTarget::SearchCapsule, 20.0, 20.0);
        assert!(s.today_ready_note("demo", "Example"));
        s.today.banner = Some(("download-demo".into(), s.clock_secs() + BANNER_SECS));
        s.today_banner_hover(true, tx);
        assert!(s.palette_open && s.context_menu.is_some() && s.today.banner_hover);
        s.today_open_note("discord-m1", NoteKind::Discord, tx);
    });
    settle(&mut rt);
    assert_eq!(rt.state.room, Room::Discord);
    assert!(!rt.state.palette_open && rt.state.context_menu.is_none());
    assert!(rt.state.today.banner.is_none() && !rt.state.today.banner_hover);
    assert_eq!(channels(), [json!({"channelId":channel})]);
}

#[cfg(windows)]
#[test]
fn opening_a_discord_message_asks_discord_for_its_conversation() {
    let message = |channel: &str| {
        json!({
            "id": "m1", "title": "Mika", "body": "lobby's open", "icon": "",
            "channelId": channel, "at": 5
        })
    };
    let asked = |host: &crate::host_recorder::RecordingHost| -> Vec<serde_json::Value> {
        host.sent()
            .into_iter()
            .filter(|(method, _)| method == "discord.host.channel")
            .map(|(_, params)| params)
            .collect()
    };

    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "discord.host.channel").then(|| Ok(json!({"ok": true})))
    });
    let mut s = library();
    host.attach(&mut s);
    assert!(s.today_discord_note(&message("1234567890123456789")));
    assert_eq!(s.today.notes[0].channel, "1234567890123456789");
    let mut newer = message("9876543210987654321");
    newer["id"] = json!("m2");
    assert!(s.today_discord_note(&newer));
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.try_click("today-banner-open")
        .expect("the message in the bar");
    settle(&mut rt);
    assert!(asked(&host).is_empty());
    assert!(
        rt.presented("message-row-discord-m2").unwrap().0[1]
            < rt.presented("message-row-discord-m1").unwrap().0[1]
    );
    rt.try_click("message-row-discord-m1").unwrap();
    settle(&mut rt);
    assert!(rt.presented("message-card").is_none());
    host.receive(&mut rt);
    assert_eq!(
        rt.state.room,
        Room::Discord,
        "the click opens the Discord room"
    );
    let calls = asked(&host);
    assert_eq!(
        calls.len(),
        1,
        "one request for the conversation: {calls:?}"
    );
    assert_eq!(calls[0]["channelId"], "1234567890123456789");
    assert!(rt.state.today.banner.is_none());
    assert_eq!(rt.state.today.unseen(), 0);

    rt.update(|s, tx| {
        s.switch_room_guarded(Room::Library, false, Some(tx));
    });
    settle(&mut rt);
    rt.update(|s, _| {
        s.today_post(note("new"));
    });
    settle(&mut rt);
    rt.try_click("today-banner-open")
        .expect("open notifications");
    settle(&mut rt);
    rt.try_click("message-row-discord-m1")
        .expect("the message in the list");
    settle(&mut rt);
    host.receive(&mut rt);
    assert_eq!(rt.state.room, Room::Discord);
    assert_eq!(asked(&host), calls);

    // Anything that is not a Discord id is dropped on arrival and never sent back to Discord.
    for bad in [
        "",
        "c",
        "12345",
        "123456789012345678a",
        "1234567890123456789012",
    ] {
        let host = crate::host_recorder::RecordingHost::start();
        let mut s = library();
        host.attach(&mut s);
        assert!(s.today_discord_note(&message(bad)));
        assert_eq!(s.today.notes[0].channel, "", "{bad:?}");
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        rt.try_click("today-banner-open").expect("the message");
        settle(&mut rt);
        rt.try_click("message-row-discord-m1").unwrap();
        settle(&mut rt);
        assert_eq!(
            rt.state.room,
            Room::Discord,
            "the room still opens for {bad:?}"
        );
        assert!(asked(&host).is_empty(), "{bad:?}");
    }
}

#[test]
fn discord_messages_arrive_from_the_host_with_only_discord_pictures() {
    let mut s = library();
    assert!(s.today_discord_note(&json!({
        "id": "m1", "title": "Mika", "body": "hi", "icon": "https://example.com/a.png",
        "channelId": "c", "at": 5
    })));
    assert!(s.today_discord_note(&json!({
        "id": "m2", "title": "Rowan", "body": "", "icon": "https://cdn.discordapp.com/avatars/1/a.png",
        "channelId": "c", "at": 6
    })));
    assert!(!s.today_discord_note(&json!({"id": "m3", "title": "  "})));
    assert!(!s.today_discord_note(&json!("not an object")));
    let ids: Vec<_> = s.today.notes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["discord-m2", "discord-m1"]);
    assert_eq!(s.today.notes[1].icon, "");
    assert!(
        s.today.notes[0]
            .icon
            .starts_with("https://cdn.discordapp.com/")
    );
}

#[test]
fn a_call_keeps_its_controls_through_preview_and_waiting() {
    let mut s = library();
    in_call(&mut s);
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, _| assert!(s.today_post(note("a"))));
    settle(&mut rt);
    assert!(rt.presented("discord-call").is_some());
    assert!(rt.presented("today-banner").is_none());
    assert_eq!(rt.state.today.unseen(), 1);
    for key in [
        "discord-voice-mute",
        "discord-voice-deafen",
        "discord-voice-leave",
        "discord-call-time",
        "today-banner-title",
        "today-banner-body",
    ] {
        assert!(rt.presented(key).is_some(), "{key}");
    }
    expire(&mut rt);
    assert!(rt.presented("today-banner-body").is_none());
    assert_eq!(words(&rt, "message-count"), "1");
    assert!(rt.presented("message-avatar").is_some());
    rt.try_click("today-banner-open").unwrap();
    settle(&mut rt);
    assert!(rt.presented("message-row-a").is_some());
    assert!(rt.presented("discord-call-time").is_some());
}

#[test]
fn a_hovered_banner_holds_until_released_even_in_a_call() {
    let mut rt = Proof::runtime(library(), shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, _| {
        in_call(s);
        s.today_post(note("a"));
    });
    settle(&mut rt);
    let (x, y) = rt.find("today-banner-open").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    expire(&mut rt);
    assert!(rt.presented("today-banner-body").is_some());
    assert_eq!(rt.state.today.unseen(), 1);
    rt.pointer_move(1.0, 300.0);
    settle(&mut rt);
    expire(&mut rt);
    assert!(rt.state.today.banner.is_none());
    assert!(rt.presented("message-avatar").is_some());
}

#[test]
fn a_finished_install_arrives_live_and_opens_the_game() {
    let mut rt = Proof::runtime(library(), shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    let game = |installed: bool| {
        rt.state
            .games
            .iter()
            .find(|g| g.installed == installed && !g.id.starts_with("local:"))
            .expect("demo game")
            .id
            .clone()
    };
    let (fresh, owned) = (game(false), game(true));
    let progress = |id: &str, phase: &str, active: bool| {
        exo_rpc::HostEvent::InstallProgress(exo_rpc::InstallProgress {
            game_id: Some(id.into()),
            phase: phase.into(),
            is_active: active,
            ..Default::default()
        })
    };
    rt.update(|s, _| {
        s.apply_host_event(progress(&fresh, "downloading", true));
        s.apply_host_event(progress(&owned, "downloading", true));
        s.apply_host_event(progress(&owned, "completed", false));
    });
    assert!(rt.state.today.notes.is_empty(), "an update stays quiet");
    rt.update(|s, _| {
        s.games
            .iter_mut()
            .find(|g| g.id == fresh)
            .unwrap()
            .installed = true;
        s.apply_host_event(progress(&fresh, "completed", false));
        s.apply_host_event(progress(&fresh, "completed", false));
    });
    settle(&mut rt);
    let notes = &rt.state.today.notes;
    assert_eq!(notes.len(), 1, "one note for the install");
    assert_eq!(notes[0].body, "Ready to play");
    assert!(rt.state.today.banner.is_some());
    assert_eq!(rt.state.today.unseen(), 1);
    assert!(rt.presented("today-banner-body").is_some());
    rt.try_click("today-banner-open").unwrap();
    settle(&mut rt);
    rt.try_click(&format!("message-row-download-{fresh}"))
        .unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.room, Room::Library);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some(fresh.as_str()));
}

#[test]
fn only_a_matching_visible_achievement_banner_replaces_the_popup() {
    let unlock = exo_rpc::AchievementUnlockedEvent {
        game: "Hades".into(),
        name: "Escape".into(),
        ..Default::default()
    };
    for (width, fits) in [(720.0, true), (1280.0, true)] {
        let mut rt = Proof::runtime(library(), shell::view, (width, 720.0), 1.0);
        settle(&mut rt);
        rt.update(|s, _| {
            assert!(s.today_achievement_note(&unlock));
            assert_eq!(s.today_shows_unlock(&unlock), fits);
        });
        settle(&mut rt);
        assert_eq!(rt.presented("today-banner").is_some(), fits);
        rt.update(|s, _| {
            assert!(!s.today_shows_unlock(&exo_rpc::AchievementUnlockedEvent {
                name: "Another".into(),
                ..unlock.clone()
            }));
            s.chrome.window_focused = false;
            assert!(!s.today_shows_unlock(&unlock));
            s.chrome.window_focused = true;
            s.set_window_visible(false);
            assert!(!s.today_shows_unlock(&unlock));
            s.set_window_visible(true);
            in_call(s);
            let next = exo_rpc::AchievementUnlockedEvent {
                name: "In call".into(),
                ..unlock.clone()
            };
            assert!(s.today_achievement_note(&next));
            assert!(!s.today_shows_unlock(&next));
        });
    }
}

#[test]
fn the_time_gives_way_to_a_call_before_the_call_does() {
    let shown = |w: f32| {
        let mut s = library();
        s.media.playback = None;
        in_call(&mut s);
        let mut rt = Runtime::new(s, shell::view, (w, 800.0), rune::Env::new(true, 1.0));
        settle(&mut rt);
        assert!(rt.presented("discord-call").is_some(), "call at {w}");
        (
            rt.presented("top-today-weather").is_some(),
            rt.presented("top-today-time").is_some(),
        )
    };
    assert_eq!(shown(3440.0), (true, true));
    let tight = (0..20)
        .map(|i| 1280.0 - i as f32 * 20.0)
        .find(|w| !shown(*w).0)
        .expect("a call takes the weather's room in a narrow window");
    assert_eq!(shown(tight), (false, true), "at {tight}");
    let mut rt = Runtime::new(
        library(),
        shell::view,
        (1280.0, 800.0),
        rune::Env::new(true, 1.0),
    );
    settle(&mut rt);
    assert!(
        rt.presented("top-today-weather").is_some(),
        "no call: room for the weather"
    );
}

#[test]
fn the_fit_steps_down_from_full_to_the_time_to_nothing() {
    let s = library();
    let full = crate::today::capsule_width(&s, Fit::Full);
    let time = crate::today::capsule_width(&s, Fit::TimeOnly);
    assert!(full > time && time > 40.0, "{full} {time}");
    assert_eq!(crate::today::capsule_width(&s, Fit::Hidden), 0.0);
}

#[test]
fn weather_states_follow_the_host() {
    let mut s = library();
    s.apply_weather_reply(Some(exo_rpc::WeatherReply {
        ok: false,
        state: "noLocation".into(),
        mode: "auto".into(),
        ..Default::default()
    }));
    assert_eq!(
        s.today.weather_state,
        WeatherState::NoLocation,
        "the host answers ok: false here"
    );
    assert!(s.today.weather.is_none());
    s.apply_weather_reply(Some(exo_rpc::WeatherReply {
        ok: false,
        state: "unavailable".into(),
        mode: "auto".into(),
        ..Default::default()
    }));
    assert_eq!(s.today.weather_state, WeatherState::Unavailable);
    s.apply_weather_reply(Some(exo_rpc::WeatherReply {
        ok: true,
        state: "ready".into(),
        mode: "place".into(),
        weather: Some(crate::today::demo_weather()),
        ..Default::default()
    }));
    assert_eq!(s.today.weather_state, WeatherState::Ready);
    s.apply_weather_reply(None);
    assert_eq!(
        s.today.weather_state,
        WeatherState::Ready,
        "a failed refresh keeps the forecast"
    );
    s.apply_weather_reply(Some(exo_rpc::WeatherReply {
        ok: false,
        state: "unavailable".into(),
        mode: "place".into(),
        ..Default::default()
    }));
    assert_eq!(s.today.weather_state, WeatherState::Unavailable);
    assert!(s.today.weather.is_none());
    s.apply_weather_reply(Some(exo_rpc::WeatherReply {
        ok: true,
        state: "off".into(),
        mode: "off".into(),
        ..Default::default()
    }));
    assert_eq!(s.today.weather_state, WeatherState::Off);
    assert!(s.today.weather.is_none());
}

#[test]
fn the_panel_offers_a_city_when_windows_keeps_the_location() {
    let mut s = library();
    s.today.weather = None;
    s.today.weather_state = WeatherState::NoLocation;
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    assert!(rt.presented("top-today-weather").is_none());
    rt.try_click(TODAY_KEY).expect("Today capsule");
    settle(&mut rt);
    assert!(rt.presented("today-weather-missing").is_some());
    rt.try_click("today-place-choose").expect("Choose a city");
    settle(&mut rt);
    assert!(rt.state.today.place_search);
    assert!(rt.presented("today-place-search").is_some());
    rt.try_click("today-place-cancel").expect("Done");
    settle(&mut rt);
    assert!(!rt.state.today.place_search);
}

#[cfg(windows)]
#[test]
fn city_edits_clear_and_escape_retire_pending_searches() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == exo_rpc::METHOD_WEATHER_PLACES).then(|| {
            Ok(json!({
                "ok": true, "places": [{"name": "Paris"}]
            }))
        })
    });
    let mut rt = Proof::runtime(library(), shell::view, (1280.0, 720.0), 1.0);
    settle(&mut rt);
    rt.try_click(TODAY_KEY).unwrap();
    settle(&mut rt);
    rt.try_click("today-place-change").unwrap();
    settle(&mut rt);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("today-place-search")),
        "the search field takes focus when opened"
    );
    host.attach(&mut rt.state);
    rt.key(rune::Key::Text("Pa".into()).into());
    settle(&mut rt);
    assert_eq!(rt.state.today.place_query.text.len(), 2);
    assert!(rt.state.today.place_typed_at.is_some());
    assert!(host.sent().is_empty());
    rt.key(rune::Key::Enter.into());
    settle(&mut rt);
    assert!(rt.state.today.place_typed_at.is_none());
    assert_eq!(
        host.sent(),
        [(
            exo_rpc::METHOD_WEATHER_PLACES.into(),
            json!({"query": "Pa"})
        )]
    );
    rt.key(rune::Key::Text("r".into()).into());
    settle(&mut rt);
    host.receive(&mut rt);
    assert!(rt.state.today.place_results.is_empty());
    let due = rt.state.today.place_typed_at.unwrap() + 0.5;
    rt.update(|s, tx| {
        s.tick_today(due, tx);
    });
    host.receive(&mut rt);
    settle(&mut rt);
    assert!(rt.presented("today-place-0").is_some());
    rt.key(rune::Key::Text("i".into()).into());
    settle(&mut rt);
    assert!(
        rt.presented("today-place-0").is_some(),
        "the list stays while the next search is on its way"
    );
    rt.try_click("today-place-search-clear").unwrap();
    settle(&mut rt);
    assert!(rt.state.today.place_results.is_empty());
    rt.try_click("today-place-search").unwrap();
    settle(&mut rt);
    rt.key(rune::Key::Text("Pa".into()).into());
    settle(&mut rt);
    rt.key(rune::Key::Enter.into());
    settle(&mut rt);
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(!rt.state.today.open);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(TODAY_KEY))
    );
    host.receive(&mut rt);
    assert!(rt.state.today.place_results.is_empty());
    assert!(rt.state.today.place_query.text.is_empty());
}

#[cfg(windows)]
#[test]
fn a_saved_city_forces_a_new_forecast_and_cannot_show_the_previous_city() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
        exo_rpc::METHOD_WEATHER_SET_PLACE => Some(Ok(json!({"ok":true}))),
        exo_rpc::METHOD_WEATHER_GET => Some(Ok(
            json!({"ok":false, "mode":"place", "state":"unavailable"}),
        )),
        _ => None,
    });
    let mut rt = Proof::runtime(library(), shell::view, (1280.0, 720.0), 1.0);
    host.attach(&mut rt.state);
    rt.update(|s, _| {
        s.today_set_place(
            "place",
            Some(exo_rpc::WeatherPlace {
                name: "Paris".into(),
                detail: "France".into(),
                lat: 48.85,
                lon: 2.35,
            }),
        );
    });
    host.receive(&mut rt);
    assert!(rt.state.today.weather.is_none());
    assert!(rt.state.today.weather_loading);
    host.receive(&mut rt);
    assert_eq!(rt.state.today.weather_state, WeatherState::Unavailable);
    let calls = host.sent();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, exo_rpc::METHOD_WEATHER_SET_PLACE);
    assert_eq!(calls[1].0, exo_rpc::METHOD_WEATHER_GET);
    assert_eq!(calls[1].1["force"], true);
}

#[cfg(windows)]
#[test]
fn place_writes_retire_old_forecasts_and_respect_rejection_and_disconnect() {
    let host = crate::host_recorder::RecordingHost::responding(|method, params| match method {
        exo_rpc::METHOD_WEATHER_GET => Some(Ok(
            json!({"ok": false, "state":"noLocation", "mode":"auto"}),
        )),
        exo_rpc::METHOD_WEATHER_SET_PLACE => Some(Ok(json!({"ok":params["mode"] == "off"}))),
        _ => None,
    });
    let mut rt = Proof::runtime(library(), shell::view, (1280.0, 720.0), 1.0);
    host.attach(&mut rt.state);
    rt.update(|s, _| s.today_set_place("auto", None));
    host.receive(&mut rt);
    assert_eq!(rt.state.today.weather_state, WeatherState::Ready);
    assert!(rt.state.today.weather.is_some());
    assert_eq!(host.sent().len(), 1);
    rt.update(|s, _| {
        s.today_refresh_weather(false);
        s.today_set_place("off", None);
    });
    host.receive(&mut rt);
    if rt.state.today.weather_state != WeatherState::Off {
        assert_eq!(rt.state.today.weather_state, WeatherState::Ready);
        host.receive(&mut rt);
    }
    assert_eq!(rt.state.today.weather_state, WeatherState::Off);
    assert!(rt.state.today.weather.is_none());
    rt.update(|s, _| {
        s.today_refresh_weather(false);
        s.host_disconnected(String::new());
        assert!(!s.today.weather_loading);
        assert!(s.today.weather_asked.is_none());
    });
}

#[test]
fn a_call_pill_names_the_channel_and_rings_whoever_talks() {
    let mut s = library();
    s.media.playback = None;
    in_call(&mut s);
    s.apply_discord_voice(&json!({
        "link":"ready", "inCall":true, "mute":false, "deaf":false,
        "channel": {"id":"1", "name":"Late night lobby", "guild":"Exo"},
        "people": [
            {"id":"1", "name":"Rowan", "avatar":"https://weatherkit.apple.com/a.jpg", "speaking":false},
            {"id":"2", "name":"Mika", "avatar":"", "speaking":true}
        ]
    }));
    assert!(s.discord_voice.people[0].avatar.is_empty());
    let mut rt = Proof::runtime(s, shell::view, (2560.0, 1440.0), 1.0);
    settle(&mut rt);
    let label = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some("discord-call-label"))
        .and_then(|e| e.text.clone());
    assert_eq!(label.as_deref(), Some("Late night lobby"));
    assert!(rt.presented("discord-call-people").is_some());
    assert!(rt.presented("discord-person-2").is_some());
}

#[test]
fn the_music_pill_offers_saving_the_song_when_it_has_room() {
    for (w, expect) in [(2560.0, true), (1280.0, false), (1100.0, false)] {
        let mut s = library();
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "Silver Path".into(),
            artist: "Ember Foundry".into(),
            status: "playing".into(),
            can_pause: true,
            can_prev: true,
            can_next: true,
            ..Default::default()
        });
        s.media.music_track_uri = "spotify:track:demo".into();
        let mut rt = Runtime::new(s, shell::view, (w, 720.0), rune::Env::new(true, 1.0));
        settle(&mut rt);
        assert!(rt.presented("mini-title").is_some(), "the pill at {w}");
        assert_eq!(rt.presented("mini-like").is_some(), expect, "like at {w}");
        assert!(rt.presented("mini-volume").is_some());
        assert!(rt.presented("mini-volume-slider").is_none());
        if expect {
            rt.try_click("mini-like").expect("like");
            settle(&mut rt);
            assert!(rt.state.media.music_liked);
            let name = crate::music::like_label(&rt.state);
            assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
                node.label() == Some(name.as_str())
                    && node.toggled() == Some(rune::rune_a11y::Toggled::True)
            }));
        }
    }
}

#[test]
fn the_panel_says_when_weather_or_city_search_cannot_answer() {
    let mut s = library();
    s.today.weather = None;
    s.today.weather_state = WeatherState::Unavailable;
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.try_click(TODAY_KEY).expect("Today capsule");
    settle(&mut rt);
    assert!(rt.presented("today-weather-missing").is_some());
    assert!(rt.presented("today-weather-retry").is_some());
    rt.update(|s, _| {
        s.today.place_search = true;
        s.today.place_empty = Some("Atlantis".into());
    });
    settle(&mut rt);
    let words = |rt: &Runtime<AppState>| {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("today-places-empty"))
            .and_then(|e| e.text.clone())
    };
    assert_eq!(
        words(&rt).as_deref(),
        Some("No places match \u{201C}Atlantis\u{201D}.")
    );
    rt.update(|s, _| s.today.place_empty = Some(String::new()));
    settle(&mut rt);
    assert_eq!(
        words(&rt).as_deref(),
        Some("City search isn't available right now.")
    );
    rt.update(|s, _| s.today_place_search(false));
    assert!(rt.state.today.place_empty.is_none());
}

#[cfg(windows)]
#[test]
fn the_date_names_the_weekday_and_the_day_of_the_month() {
    let (clock, _) = crate::today::read_clock().expect("Windows formats the clock");
    assert!(!clock.time.is_empty());
    assert!(
        clock.date.chars().any(|c| c.is_ascii_digit()),
        "the day of the month is missing from {:?}",
        clock.date
    );
}

#[test]
fn an_unlocked_achievement_joins_the_notes_with_only_store_art() {
    let mut s = library();
    let unlock = |name: &str, icon: Option<&str>, held: bool| exo_rpc::AchievementUnlockedEvent {
        game: "Elden Ring".into(),
        name: name.into(),
        description: String::new(),
        icon: icon.map(String::from),
        tier: String::new(),
        percent: None,
        unlocked: 1,
        total: 42,
        held,
    };
    assert!(s.today_achievement_note(&unlock(
        "Elden Lord",
        Some("https://shared.fastly.steamstatic.com/community_assets/images/apps/1245620/a.jpg"),
        false
    )));
    assert!(s.today_achievement_note(&unlock(
        "Lord of Frenzied Flame",
        Some("C:/icons/a.png"),
        false
    )));
    assert!(!s.today_achievement_note(&unlock("Held back", None, true)));
    assert!(!s.today_achievement_note(&unlock("  ", None, false)));
    let notes: Vec<_> = s
        .today
        .notes
        .iter()
        .map(|n| (n.title.as_str(), n.body.as_str(), n.icon.is_empty()))
        .collect();
    assert_eq!(
        notes,
        [
            ("Lord of Frenzied Flame", "Elden Ring", true),
            ("Elden Lord", "Elden Ring", false)
        ]
    );
    assert_eq!(s.today.unseen(), 2);
}

fn words(rt: &Runtime<AppState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|n| !n.exiting && n.key.as_deref() == Some(key))
        .and_then(|n| n.text)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn expire(rt: &mut Runtime<AppState>) {
    rt.update(|s, tx| {
        s.tick_today(s.clock_secs() + BANNER_SECS + 0.1, tx);
    });
    settle(rt);
}

fn no_dot(rt: &Runtime<AppState>) {
    assert!(rt.presented("top-today-dot").is_none());
    assert!(!rt.a11y_json().contains("new notification"));
    assert!(!rt.elements().iter().any(|n| n.path.contains("/top-bar/")
        && n.key.as_ref().is_some_and(|k| k.ends_with("-dot")
            && !matches!(
                k.as_str(),
                "nav-settings-dot" | "top-capture-btn-dot" | "top-downloads-btn-dot"
            ))));
}

#[test]
fn message_preview_waiting_card_and_dismissals() {
    let mut rt = Proof::runtime(library(), shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    let body = "The room is open. ".repeat(90);
    rt.update(|s, _| {
        s.today_post(note("older"));
        s.today_post(Note {
            body: body.clone(),
            ..note("latest")
        });
        s.today_post(Note {
            kind: NoteKind::Achievement,
            ..note("award")
        });
    });
    settle(&mut rt);
    assert_eq!(words(&rt, "today-banner-title"), "Mika");
    assert_eq!(words(&rt, "message-preview-text"), body);
    assert!(
        rt.presented("today-banner-body").is_none(),
        "a message open below the bar is not written a second time in it"
    );
    assert!(rt.presented("today-banner").unwrap().0[2] > 480.0);
    no_dot(&rt);
    rt.update(|s, tx| {
        s.tick_today(s.clock_secs() + 15.1, tx);
    });
    settle(&mut rt);
    assert_eq!(words(&rt, "message-count"), "3");
    assert!(rt.presented("today-banner-body").is_none());
    no_dot(&rt);
    for close in ["escape", "outside", "header", "read"] {
        rt.try_click(BELL).unwrap();
        settle(&mut rt);
        let pill = rt.presented("today-banner").unwrap().0;
        assert!(pill[2] >= 360.0 && pill[2] <= 960.0 && pill[3] <= 323.0);
        assert!(rt.scroll_max_f64("message-scroll").unwrap().1 > 0.0);
        assert_eq!(words(&rt, "message-text-latest"), body);
        assert!(
            rt.presented("message-text-latest").unwrap().0[3]
                > rt.presented("message-scroll").unwrap().0[3]
        );
        assert!(rt.presented("message-row-award").is_some());
        assert!(rt.presented("message-time").is_none());
        for id in ["latest", "older"] {
            assert!(rt.presented(&format!("message-heading-{id}")).is_some());
        }
        no_dot(&rt);
        match close {
            "escape" => {
                rt.key(rune::Key::Escape.into());
            }
            "outside" => {
                rt.pointer_down(20.0, 300.0);
                rt.pointer_up(20.0, 300.0);
            }
            "header" => rt.try_click(BELL).unwrap(),
            _ => rt.try_click("message-read").unwrap(),
        }
        settle(&mut rt);
        assert!(rt.presented("message-card").is_none(), "{close}");
        if close == "escape" {
            assert!(
                rt.elements()
                    .iter()
                    .any(|n| n.key.as_deref() == Some(BELL) && n.focused)
            );
        }
        assert!(docked_bell(&rt), "{close}");
        assert_eq!(
            rt.presented("today-banner").is_some(),
            close == "read",
            "{close}"
        );
        if close == "read" {
            assert_eq!(words(&rt, "today-banner-title"), "Mika");
            assert_eq!(words(&rt, "today-banner-body"), "lobby's open");
        }
        assert_eq!(rt.state.today.unseen(), if close == "read" { 1 } else { 3 });
        no_dot(&rt);
    }
    rt.update(|s, _| {
        s.today_post(note("another"));
    });
    settle(&mut rt);
    rt.try_click("nav-discord").unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.room, Room::Discord);
    assert_eq!(rt.state.today.unseen(), 1);
    assert_eq!(words(&rt, "message-count"), "1");
}

#[test]
fn keyboard_holds_and_opens_the_selected_message() {
    for key in [rune::Key::Enter, rune::Key::Text(" ".into())] {
        let mut s = library();
        s.today_post(note("a"));
        s.today_post(note("b"));
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        rt.update(|_, tx| tx.focus("today-banner-open", true));
        settle(&mut rt);
        expire(&mut rt);
        assert!(rt.presented("today-banner-body").is_some());
        let header = |rt: &Runtime<AppState>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|n| n.key.as_deref() == Some(key))
                .unwrap()
        };
        let button = header(&rt, "today-banner-open");
        assert_eq!(button.role, "button");
        assert_eq!(button.expanded, Some(false));
        let label = button.label.unwrap();
        for part in ["Mika", "lobby's open", "2 unread"] {
            assert!(label.contains(part));
        }
        rt.key(key.into());
        settle(&mut rt);
        assert_eq!(header(&rt, BELL).expanded, Some(true));
        for (key, expected) in [
            (rune::Key::Down, "message-row-a"),
            (rune::Key::Up, "message-row-b"),
        ] {
            rt.key(key.into());
            settle(&mut rt);
            assert!(
                rt.elements()
                    .iter()
                    .any(|n| n.key.as_deref() == Some(expected) && n.focused),
                "{expected}"
            );
        }
        rt.key(rune::Key::Enter.into());
        settle(&mut rt);
        assert_eq!(rt.state.room, Room::Discord);
        assert!(rt.presented("message-card").is_none());
    }
}

#[tear_pbt::test(runs = 8)]
fn arrivals_keep_the_open_message_target_still() {
    use tear_pbt::prelude::*;
    property(r#gen::vec(r#gen::u8_range(0..=2), 1..=6), |_, arrivals| {
        let mut s = library();
        s.today_post(note("initial"));
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        rt.try_click("today-banner-open").unwrap();
        settle(&mut rt);
        let point = rt.find("message-row-initial").unwrap();
        rt.pointer_move(point.0, point.1);
        for (i, action) in arrivals.into_iter().enumerate() {
            rt.update(|s, _| {
                let mut n = note(&i.to_string());
                if action == 1 {
                    n.kind = NoteKind::Achievement;
                }
                if action == 2 {
                    n.body = "X".repeat(600);
                }
                s.today_post(n);
            });
            settle(&mut rt);
            let row = rt.presented("message-row-initial").unwrap().0;
            assert!(
                point.0 >= row[0]
                    && point.0 <= row[0] + row[2]
                    && point.1 >= row[1]
                    && point.1 <= row[1] + row[3],
                "the message under the pointer stays under it: {point:?} in {row:?}"
            );
            assert!(
                rt.presented(&format!("message-row-{i}")).is_some(),
                "all note kinds join"
            );
        }
        rt.pointer_down(point.0, point.1);
        rt.pointer_up(point.0, point.1);
        settle(&mut rt);
        assert_eq!(rt.state.room, Room::Discord);
    })
    .failure_dir("none")
    .check();
}

#[test]
fn controller_follows_the_bar_and_activates_the_focused_message() {
    use crate::gamepad::GamepadAction::*;
    let mut s = library();
    s.library_all_games = false;
    s.media.playback = None;
    s.today_post(note("a"));
    s.today_post(note("b"));
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("search-capsule", true));
    settle(&mut rt);
    for (action, expected) in [
        (Right, "nav-settings"),
        (Right, "nav-library"),
        (Right, "today-banner-open"),
        (Confirm, "message-row-b"),
        (Down, "message-row-a"),
        (Up, "message-row-b"),
        (Back, BELL),
        (Confirm, "message-row-b"),
    ] {
        rt.update(|s, tx| s.apply_gamepad_action(action, tx));
        settle(&mut rt);
        let focused = rt
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key);
        assert_eq!(focused.as_deref(), Some(expected));
    }
    rt.update(|s, tx| s.apply_gamepad_action(Confirm, tx));
    settle(&mut rt);
    assert_eq!(rt.state.room, Room::Discord);
}

#[test]
fn waiting_count_is_compact_for_any_sender() {
    for name in ["Mika".to_owned(), "W".repeat(40)] {
        let mut s = library();
        s.today_post(Note {
            title: name,
            ..note("a")
        });
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        rt.update(|s, tx| {
            s.tick_today(s.clock_secs() + 15.1, tx);
        });
        settle(&mut rt);
        assert_eq!(words(&rt, "message-count"), "1");
        assert!(docked_bell(&rt));
        assert!(rt.presented("today-banner").is_none());
        assert!(rt.presented(BELL).unwrap().0[2] < crate::today::BANNER_MIN_W);
    }
}

#[test]
fn opening_a_single_message_preserves_the_bar_and_shows_one_sender() {
    for size in [(1920.0, 1080.0), (2560.0, 1440.0)] {
        for waiting in [false, true] {
            let mut s = library();
            s.today_post(note("a"));
            let mut rt = Proof::runtime(s, shell::view, size, 1.0);
            settle(&mut rt);
            if waiting {
                expire(&mut rt);
            }
            let neighbors = |rt: &Runtime<AppState>| {
                ["titlebar-today", "titlebar-tools", "nav-capsule"].map(|key| {
                    rt.presented(key)
                        .unwrap_or_else(|| panic!("missing {key} at {size:?}"))
                        .0
                })
            };
            assert!(rt.presented("top-today-weather").is_some());
            let before = neighbors(&rt);
            rt.try_click(if waiting { BELL } else { "today-banner-open" })
                .unwrap();
            settle(&mut rt);
            assert_eq!(neighbors(&rt), before);
            assert!(rt.presented("top-today-weather").is_some());
            assert_eq!(
                rt.elements()
                    .iter()
                    .filter(|e| !e.exiting && e.text.as_deref() == Some("Mika"))
                    .count(),
                1
            );
            assert!(rt.presented("message-avatar").is_some());
            assert_eq!(words(&rt, "today-banner-title"), "Mika");
            assert_eq!(words(&rt, "message-time"), "now");
            assert!(rt.presented("message-heading-a").is_none());
            assert_eq!(words(&rt, "message-text-a"), "lobby's open");
            rt.try_click("message-row-a").unwrap();
            settle(&mut rt);
            assert_eq!(rt.state.room, Room::Discord);
        }
    }
}

#[test]
fn foreground_unlock_waits_in_notifications_while_the_island_is_busy() {
    use crate::achievement_overlay::PRESENT_ATTEMPTS;
    for state in ["preview", "waiting", "card", "call"] {
        let mut s = library();
        if state == "call" {
            in_call(&mut s);
        } else {
            s.today_post(note("a"));
        }
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        if state == "waiting" {
            expire(&mut rt);
        }
        if state == "card" {
            rt.try_click("today-banner-open").unwrap();
            settle(&mut rt);
        }
        let island = match state {
            "call" => "discord-call",
            "card" => "message-card",
            "waiting" => "message-count",
            _ => "today-banner-body",
        };
        assert!(rt.presented(island).is_some());
        let unlock = |name: &str| {
            exo_rpc::HostEvent::AchievementUnlocked(exo_rpc::AchievementUnlockedEvent {
                game: "Hades".into(),
                name: name.into(),
                ..Default::default()
            })
        };
        let before = PRESENT_ATTEMPTS.get();
        rt.update(|s, tx| {
            assert!(s.apply_host_event_with_tx(unlock("Escape"), Some(tx)));
        });
        settle(&mut rt);
        assert_eq!(PRESENT_ATTEMPTS.get(), before, "{state}");
        assert!(rt.presented(island).is_some());
        assert!(
            rt.state
                .today
                .notes
                .iter()
                .any(|n| n.kind == NoteKind::Achievement && n.title == "Escape")
        );
        rt.update(|s, tx| {
            s.chrome.window_focused = false;
            s.apply_host_event_with_tx(unlock("In game"), Some(tx));
        });
        assert_eq!(PRESENT_ATTEMPTS.get(), before + 1, "in-game route: {state}");
    }
}

#[test]
fn island_held_unlock_gets_one_banner_when_the_island_clears() {
    use crate::achievement_overlay::PRESENT_ATTEMPTS;
    let unlock = |name: &str| {
        exo_rpc::HostEvent::AchievementUnlocked(exo_rpc::AchievementUnlockedEvent {
            game: "Hades".into(),
            name: name.into(),
            ..Default::default()
        })
    };
    let end_call = || exo_rpc::HostEvent::Raw {
        event: "discord.host.call".into(),
        data: json!({"callStartedMs":0,"callRevision":2}),
    };
    let titled = |rt: &Runtime<AppState>, title: &str| {
        rt.elements().iter().any(|e| {
            e.key.as_deref() == Some("today-banner-title") && e.text.as_deref() == Some(title)
        })
    };

    let mut s = library();
    in_call(&mut s);
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    let before = PRESENT_ATTEMPTS.get();
    rt.update(|s, tx| assert!(s.apply_host_event_with_tx(unlock("Escape"), Some(tx))));
    settle(&mut rt);
    assert_eq!(PRESENT_ATTEMPTS.get(), before);
    assert!(rt.presented("today-banner").is_none());
    rt.update(|s, tx| assert!(s.apply_host_event_with_tx(end_call(), Some(tx))));
    settle(&mut rt);
    assert_eq!(PRESENT_ATTEMPTS.get(), before);
    assert!(rt.presented("today-banner").is_some());
    assert!(titled(&rt, "Escape"));
    expire(&mut rt);
    assert_eq!(words(&rt, "message-count"), "1");
    expire(&mut rt);
    assert_eq!(words(&rt, "message-count"), "1");

    let mut s = library();
    s.today_post(note("a"));
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.try_click("today-banner-open").unwrap();
    settle(&mut rt);
    assert!(rt.presented("message-card").is_some());
    let before = PRESENT_ATTEMPTS.get();
    rt.update(|s, tx| {
        assert!(s.apply_host_event_with_tx(unlock("Second Wind"), Some(tx)));
    });
    settle(&mut rt);
    assert_eq!(PRESENT_ATTEMPTS.get(), before);
    assert!(!titled(&rt, "Second Wind"));
    assert!(rt.presented("message-card").is_some());
    rt.try_click("message-read").unwrap();
    settle(&mut rt);
    assert_eq!(PRESENT_ATTEMPTS.get(), before);
    assert!(rt.presented("today-banner").is_some());
    assert!(titled(&rt, "Second Wind"));
    expire(&mut rt);
    assert_eq!(words(&rt, "message-count"), "1");

    let mut s = library();
    s.discord_host.apply_status(&json!({
        "enabled": true, "phase": "ready", "appFound": true, "running": false,
        "callRevision": 1, "callStartedMs": crate::state::now_unix_ms() - 65_000
    }));
    assert!(s.discord_host.in_call() && !s.discord_host.can_draw_call());
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    assert!(rt.presented("discord-call").is_none());
    let before = PRESENT_ATTEMPTS.get();
    rt.update(|s, tx| assert!(s.apply_host_event_with_tx(unlock("Stale"), Some(tx))));
    settle(&mut rt);
    assert_eq!(PRESENT_ATTEMPTS.get(), before);
    assert!(rt.presented("today-banner").is_some());
    assert!(titled(&rt, "Stale"));
    expire(&mut rt);
    assert_eq!(words(&rt, "message-count"), "1");

    let mut s = library();
    in_call(&mut s);
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| assert!(s.apply_host_event_with_tx(unlock("Old"), Some(tx))));
    settle(&mut rt);
    rt.update(|s, _| {
        let note = s.today.notes.iter_mut().find(|n| n.title == "Old").unwrap();
        note.at_ms = crate::state::now_unix_ms() - 10 * 60 * 1000 - 1;
    });
    rt.update(|s, tx| assert!(s.apply_host_event_with_tx(end_call(), Some(tx))));
    settle(&mut rt);
    assert_eq!(words(&rt, "message-count"), "1");

    let mut s = library();
    in_call(&mut s);
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| assert!(s.apply_host_event_with_tx(unlock("Read First"), Some(tx))));
    settle(&mut rt);
    rt.try_click(TODAY_KEY).unwrap();
    settle(&mut rt);
    assert!(rt.presented("today-panel").is_some());
    rt.update(|s, tx| assert!(s.apply_host_event_with_tx(end_call(), Some(tx))));
    settle(&mut rt);
    assert!(titled(&rt, "Read First"));
}

fn long_note() -> Note {
    Note {
        body: format!(
            "{}finish",
            "Meet at the bridge. ".repeat(9) + "Take the path "
        ),
        ..note("long")
    }
}

#[test]
fn arriving_messages_leave_all_games_navigation_and_filters_in_place() {
    for (size, text_size, grouped, call) in [
        ((640.0, 480.0), "large", true, true),
        ((900.0, 640.0), "normal", false, false),
        ((1280.0, 720.0), "small", true, false),
        ((1280.0, 720.0), "large", false, true),
        ((1920.0, 1080.0), "normal", false, true),
        ((2560.0, 1440.0), "large", true, true),
        ((3440.0, 1440.0), "normal", false, false),
    ] {
        let mut s = library();
        s.lib.grouped = grouped;
        s.settings.text_size = Some(text_size.into());
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "Silver Path".into(),
            artist: "Mika".into(),
            status: "playing".into(),
            can_pause: true,
            ..Default::default()
        });
        if call {
            in_call(&mut s);
        }
        let mut rt = Proof::runtime(s, shell::view, size, 1.0);
        settle(&mut rt);
        let rect = |rt: &Runtime<AppState>, key: &str| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("{size:?} {key}"))
                .0
        };
        let keys = ["all-games-close", "library-search-input", "library-filters"];
        let before = keys.map(|key| rect(&rt, key));
        rt.update(|s, _| assert!(s.today_post(long_note())));
        settle(&mut rt);
        assert_eq!(keys.map(|key| rect(&rt, key)), before);
        let compact = rect(&rt, "message-preview");
        let capsule = if rt.presented("today-banner").is_some() {
            "today-banner"
        } else {
            "discord-call"
        };
        let bounds = rect(&rt, capsule);
        assert!(
            compact[3] >= exo_kit::type_label().line_px() - 1.0,
            "{size:?} {compact:?}"
        );
        assert!(
            bounds[1] + bounds[3] + exo_kit::SPACE_4 <= before[0][1] + 0.5,
            "{size:?} {bounds:?} over {before:?}"
        );
        if call {
            assert!(rt.presented("discord-voice-leave").is_some());
        }
        assert_eq!(words(&rt, "message-preview-text"), long_note().body);
        let (x, y) = rt.find("today-banner-open").unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        let expanded = rect(&rt, "message-preview");
        assert!(
            expanded[3] > compact[3] + 1.0,
            "{size:?} {expanded:?} {compact:?}"
        );
        assert_eq!(keys.map(|key| rect(&rt, key)), before);
        rt.pointer_move(0.0, size.1 * 0.75);
        rt.frame(0.2);
        settle(&mut rt);
        assert_eq!(rect(&rt, "message-preview"), compact);
        rt.update(|_, tx| tx.focus("today-banner-open", true));
        settle(&mut rt);
        assert_eq!(rect(&rt, "message-preview"), expanded);
        rt.key(rune::Key::Escape.into());
        settle(&mut rt);
        assert!(rt.presented("message-preview").is_none());
        assert_eq!(keys.map(|key| rect(&rt, key)), before);
    }
}

#[test]
fn a_fresh_header_or_preview_hover_survives_the_first_tick_and_releases() {
    for target in ["today-banner-open", "message-preview"] {
        let mut s = library();
        in_call(&mut s);
        s.today_post(long_note());
        let mut rt = Proof::runtime(s, shell::view, (640.0, 480.0), 1.0);
        settle(&mut rt);
        assert!(rt.state.today.drawn_left.get(), "narrow call on the left");
        let (x, y) = rt.find(target).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        let header = target == "today-banner-open";
        assert_eq!(rt.state.today.banner_hover, header);
        rt.poll = Some(|s, now, tx| s.tick_ui(now, tx) | s.tick_today(now, tx));
        rt.frame(16.0);
        assert!(rt.presented("message-preview").is_some(), "{target}");
        rt.pointer_move(1.0, 350.0);
        rt.frame(0.10);
        assert_eq!(rt.state.today.banner_hover, header, "crossing the gap");
        rt.frame(0.021);
        assert!(!rt.state.today.banner_hover);
        assert!(rt.presented("message-preview").is_none(), "{target}");
        if header {
            rt.frame(1.99);
            assert!(
                rt.state.today.banner.is_some(),
                "two seconds after hover release"
            );
            rt.frame(0.02);
        }
        assert!(rt.state.today.banner.is_none(), "{target}");
        assert_eq!(rt.state.today.unseen(), 1);
    }
}

#[test]
fn a_relocated_call_releases_a_pending_header_hover() {
    let mut s = library();
    in_call(&mut s);
    s.today_post(Note {
        body: "The squad is at the bridge. Meet us at the east entrance.".into(),
        ..note("move")
    });
    let mut rt = Proof::runtime(s, shell::view, (640.0, 480.0), 1.0);
    settle(&mut rt);
    assert!(rt.state.today.drawn_left.get());
    let (x, y) = rt.find("today-banner-open").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    rt.poll = Some(|s, now, tx| s.tick_ui(now, tx) | s.tick_today(now, tx));
    rt.frame(16.0);
    assert!(rt.state.today.banner_hover);
    assert!(rt.state.today.banner.is_some());
    rt.pointer_move(1.0, 350.0);
    rt.frame(0.04);
    assert!(rt.state.today.banner_hover);
    rt.set_viewport((3440.0, 1440.0), 1.0);
    rt.frame(0.016);
    assert!(!rt.state.today.drawn_left.get());
    rt.frame(0.016);
    assert!(
        !rt.state.today.banner_hover,
        "release before the delayed exit"
    );
    let deadline = rt.state.today.banner.as_ref().expect("relocation grace").1;
    rt.frame(0.06);
    rt.update(|s, tx| s.today_banner_hover(false, tx));
    assert_eq!(
        rt.state.today.banner.as_ref().unwrap().1,
        deadline,
        "the old header's delayed exit cannot extend the relocated notification"
    );
    rt.frame(1.93);
    assert!(rt.state.today.banner.is_some());
    rt.frame(0.02);
    assert!(rt.state.today.banner.is_none());
    assert!(rt.presented("discord-voice-leave").is_some());
}

fn call_with_a_long_notification() -> Runtime<AppState> {
    let mut s = library();
    in_call(&mut s);
    assert!(s.today_post(Note {
        body: "The squad is at the bridge. Meet us at the east entrance.".into(),
        ..note("move")
    }));
    let mut rt = Proof::runtime(s, shell::view, (640.0, 480.0), 1.0);
    settle(&mut rt);
    assert!(rt.state.today.drawn_left.get());
    rt.poll = Some(|s, now, tx| s.tick_ui(now, tx) | s.tick_today(now, tx));
    rt
}

fn resize_call(rt: &mut Runtime<AppState>, left: bool, focus: Option<&str>) {
    let size = if left {
        (640.0, 480.0)
    } else {
        (3440.0, 1440.0)
    };
    rt.set_viewport(size, 1.0);
    for frame in 1..=2 {
        rt.frame(0.016);
        let ([x, _, w, _], _) = rt.presented("discord-call").unwrap();
        assert_eq!(x + w * 0.5 < size.0 * 0.5, left, "call at {x} width {w}");
        assert_eq!(
            rt.presented("today-banner").is_some(),
            !left && rt.state.today.drawn_left.get(),
            "split message in frame {frame}"
        );
        if let Some(key) = focus {
            assert_eq!(
                rt.presented_focus_key(),
                Some(key),
                "left={left} frame={frame}"
            );
        }
    }
    assert!(rt.presented("discord-voice-leave").is_some());
}

#[test]
fn a_relocated_call_keeps_the_focused_voice_control_in_both_directions() {
    for key in [
        "discord-open",
        "discord-voice-mute",
        "discord-voice-deafen",
        "discord-voice-leave",
    ] {
        let mut rt = call_with_a_long_notification();
        rt.update(|_, tx| tx.focus(key, true));
        settle(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some(key));
        resize_call(&mut rt, false, Some(key));
        resize_call(&mut rt, true, Some(key));
        assert_eq!(rt.state.today.unseen(), 1);
    }
}

#[test]
fn a_relocated_call_keeps_focus_when_its_message_moves_to_a_separate_capsule() {
    for key in [
        "today-banner-open",
        "message-preview-text",
        "discord-voice-mute",
    ] {
        let mut s = library();
        in_call(&mut s);
        let mut note = long_note();
        note.body = note.body.repeat(3);
        assert!(s.today_post(note));
        let mut rt = Proof::runtime(s, shell::view, (640.0, 480.0), 1.0);
        settle(&mut rt);
        assert!(rt.presented("today-banner").is_none());
        rt.update(|_, tx| tx.focus(key, true));
        settle(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some(key));
        resize_call(&mut rt, false, Some(key));
        assert!(rt.state.today.drawn_left.get());
        assert!(rt.presented("today-banner").is_some());
        resize_call(&mut rt, true, Some(key));
        assert!(rt.presented("today-banner").is_none());
    }
}

#[test]
fn a_relocated_call_respects_a_new_focus_request_in_the_resize_frame() {
    let mut rt = call_with_a_long_notification();
    rt.update(|_, tx| tx.focus("message-preview-text", true));
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("message-preview-text"));
    rt.set_viewport((3440.0, 1440.0), 1.0);
    rt.update(|_, tx| tx.focus("discord-voice-mute", true));
    for _ in 0..2 {
        rt.frame(0.016);
        assert_eq!(rt.presented_focus_key(), Some("discord-voice-mute"));
    }
    rt.frame(16.0);
    assert!(rt.state.today.banner.is_none());
    assert_eq!(rt.presented_focus_key(), Some("discord-voice-mute"));
}

#[test]
fn a_relocated_call_cannot_return_focus_to_a_disabled_or_missing_control() {
    use crate::discord_voice::VoiceAction;
    for detached in [false, true] {
        let mut rt = call_with_a_long_notification();
        let mute = "discord-voice-mute";
        rt.update(|_, tx| tx.focus(mute, true));
        settle(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some(mute));
        rt.set_viewport((3440.0, 1440.0), 1.0);
        rt.update(|s, _| {
            if detached {
                assert!(s.apply_discord_voice(&json!({"link":"off", "inCall":false})));
            } else {
                s.discord_voice.sending = Some(VoiceAction::Mute);
            }
        });
        for _ in 0..2 {
            rt.frame(0.016);
            assert_ne!(rt.presented_focus_key(), Some(mute));
            assert_eq!(rt.presented(mute).is_none(), detached);
        }
        let replacement = rt.presented_focus_key().map(str::to_owned);
        rt.update(|s, _| {
            s.discord_voice.sending = None;
            s.apply_discord_voice(
                &json!({"link":"ready", "inCall":true, "mute":false, "deaf":false}),
            );
        });
        settle(&mut rt);
        assert!(rt.presented(mute).is_some());
        assert_eq!(rt.presented_focus_key(), replacement.as_deref());
    }
}

#[test]
fn a_relocated_call_menu_dismisses_to_its_live_trigger() {
    let mut rt = call_with_a_long_notification();
    rt.update(|_, tx| tx.focus("discord-open", true));
    settle(&mut rt);
    rt.key(rune::Key::ContextMenu.into());
    settle(&mut rt);
    assert!(rt.state.context_menu.is_some());
    assert!(rt.presented("ctx-bar-left").is_some());
    resize_call(&mut rt, false, None);
    settle(&mut rt);
    assert!(rt.presented("ctx-bar-right").is_some());
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(rt.state.context_menu.is_none());
    assert_eq!(rt.presented_focus_key(), Some("discord-open"));
    assert_eq!(rt.state.room, Room::Library);
}

#[test]
fn a_relocated_call_grants_grace_to_a_preview_hover_without_a_header_hover() {
    let mut rt = call_with_a_long_notification();
    let (x, y) = rt.find("message-preview").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    rt.frame(16.0);
    assert!(rt.presented("message-preview").is_some());
    assert!(!rt.state.today.banner_hover);
    resize_call(&mut rt, false, None);
    assert!(!rt.state.today.drawn_left.get());
    rt.frame(1.95);
    assert!(rt.state.today.banner.is_some(), "preview relocation grace");
    rt.frame(0.10);
    assert!(rt.state.today.banner.is_none(), "old preview released");
    assert_eq!(rt.state.today.unseen(), 1);
}

#[test]
fn a_relocated_call_keeps_keyboard_focus_independent_of_hover_grace() {
    for key in ["today-banner-open", "message-preview-text"] {
        let mut rt = call_with_a_long_notification();
        rt.update(|_, tx| tx.focus(key, true));
        settle(&mut rt);
        rt.frame(16.0);
        assert_eq!(rt.presented_focus_key(), Some(key));
        assert!(!rt.state.today.banner_hover);
        resize_call(&mut rt, false, Some(key));
        assert!(!rt.state.today.drawn_left.get());
        rt.frame(3.0);
        assert_eq!(rt.presented_focus_key(), Some(key));
        assert!(rt.presented("message-preview").is_some(), "{key}");
        resize_call(&mut rt, true, Some(key));
        assert!(rt.state.today.drawn_left.get());
        rt.update(|_, tx| tx.focus("discord-voice-mute", true));
        rt.frame(0.016);
        rt.frame(0.016);
        assert_eq!(rt.presented_focus_key(), Some("discord-voice-mute"));
        assert!(rt.state.today.banner.is_none(), "{key} released");
        assert_eq!(rt.state.today.unseen(), 1);
    }
}

#[test]
fn only_the_message_expands_inside_a_call_and_scrolled_text_opens_the_conversation() {
    let channel = "1234567890123456789";
    let mut s = library();
    #[cfg(windows)]
    let host = crate::host_recorder::RecordingHost::start();
    #[cfg(windows)]
    host.attach(&mut s);
    in_call(&mut s);
    s.media.playback = Some(exo_rpc::MusicPlayback {
        title: "Silver Path".into(),
        artist: "Mika".into(),
        status: "playing".into(),
        can_pause: true,
        ..Default::default()
    });
    let mut rt = Proof::runtime(s, shell::view, (640.0, 480.0), 1.0);
    settle(&mut rt);
    let body = format!("\n    {}", long_note().body.repeat(9));
    rt.update(|s, _| {
        assert!(s.today_post(Note {
            channel: channel.into(),
            body: body.clone(),
            ..note("scrollable")
        }))
    });
    settle(&mut rt);
    let rect = |rt: &Runtime<AppState>, phase: &str| {
        rt.presented("message-preview")
            .unwrap_or_else(|| {
                panic!(
                    "preview disappeared {phase}: banner={}, hover={}, left={}",
                    rt.state.today.banner.is_some(),
                    rt.state.today.banner_hover,
                    rt.state.today.drawn_left.get()
                )
            })
            .0
    };
    let compact = rect(&rt, "on arrival");
    assert_eq!(words(&rt, "message-preview-text"), body.trim_start());
    let (x, y) = rt.find("discord-voice-mute").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!(rect(&rt, "over voice controls"), compact);
    let (x, y) = rt.find("message-preview").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    let expanded = rect(&rt, "over message body");
    assert!(expanded[3] > compact[3]);
    assert_eq!(words(&rt, "message-preview-text"), body);
    let (x, y) = rt.find("today-banner-open").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert!(
        rt.state.today.banner_hover,
        "entered the notification header"
    );
    rt.update(|s, tx| {
        s.tick_today(s.clock_secs() + 3.1, tx);
        assert!(
            s.today.banner_hover,
            "the first tick must respect a fresh hover on the current side"
        );
    });
    settle(&mut rt);
    assert_eq!(rect(&rt, "when initial peek expires"), expanded);
    let header = rt.presented("today-banner-open").unwrap().0;
    let open = rt.presented("discord-open").unwrap().0;
    let gap = (header[0] + header[2] + open[0]) * 0.5;
    assert!(gap > header[0] + header[2] && gap < open[0]);
    rt.pointer_move(gap, header[1] + header[3] - 1.0);
    rt.frame(0.10);
    assert_eq!(rect(&rt, "crossing the call gap"), expanded);
    let x = expanded[0] + expanded[2] / 2.0;
    let y = expanded[1] + expanded[3] / 2.0;
    rt.pointer_move(x, y);
    rt.frame(0.2);
    settle(&mut rt);
    rt.wheel_xy(x, y, 0.0, -144.0);
    settle(&mut rt);
    assert_eq!(rect(&rt, "after scrolling"), expanded);
    assert!(rt.scroll_offset_f64("message-preview").unwrap().1 > 0.0);
    assert_eq!(rt.state.today.unseen(), 1);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.room, Room::Discord);
    assert!(rt.state.today.banner.is_none());
    assert_eq!(rt.state.today.unseen(), 0);
    #[cfg(windows)]
    assert_eq!(
        host.sent()
            .into_iter()
            .filter_map(|(method, params)| (method == "discord.host.channel").then_some(params))
            .collect::<Vec<_>>(),
        [json!({"channelId":channel})]
    );
}

#[test]
fn back_to_stage_is_clickable_during_an_incoming_call_message() {
    let mut s = library();
    s.media.playback = Some(exo_rpc::MusicPlayback {
        title: "Silver Path".into(),
        artist: "Mika".into(),
        status: "playing".into(),
        can_pause: true,
        ..Default::default()
    });
    in_call(&mut s);
    let mut rt = Proof::runtime(s, shell::view, (1280.0, 720.0), 1.0);
    settle(&mut rt);
    rt.update(|s, _| assert!(s.today_post(long_note())));
    settle(&mut rt);
    assert!(rt.presented("message-preview").is_some());
    rt.try_click("all-games-close").unwrap();
    settle(&mut rt);
    assert!(crate::typecast::active(&rt.state));
    assert!(!rt.state.today.messages_open);
    assert_eq!(rt.state.room, Room::Library);
}

#[test]
fn long_notification_takes_space_wraps_and_releases_it() {
    for size in [(1280.0, 720.0), (1920.0, 1080.0)] {
        let mut s = library();
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "Silver Path".into(),
            artist: "Mika".into(),
            status: "playing".into(),
            can_pause: true,
            ..Default::default()
        });
        let mut rt = Proof::runtime(s, shell::view, size, 1.0);
        settle(&mut rt);
        let at = |rt: &Runtime<AppState>, k: &str| rt.presented(k).unwrap().0;
        let nav = at(&rt, "nav-capsule");
        let music = at(&rt, "music-mini-player");
        assert_eq!(long_note().body.chars().count(), 200);
        rt.update(|s, _| {
            s.today_post(long_note());
        });
        settle(&mut rt);
        assert_eq!(at(&rt, "nav-capsule"), nav);
        if size.0 == 1920.0 {
            assert!(at(&rt, "today-banner")[2] > 480.0);
            assert!(at(&rt, "music-mini-player")[2] < 128.0);
        }
        let full = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("message-preview-text"))
            .unwrap();
        assert!(full.text.unwrap().ends_with("finish") && !full.text_cut);
        assert!(at(&rt, "message-preview-text")[3] > 24.0);
        assert!(rt.presented("message-row-long").is_none());
        rt.update(|s, tx| {
            s.tick_today(s.clock_secs() + 6.1, tx);
        });
        settle(&mut rt);
        assert!(rt.state.today.banner.is_some());
        assert!(rt.presented("message-preview").is_none());
        let (x, y) = rt.find("today-banner-open").unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert!(rt.presented("message-preview").is_some());
        rt.pointer_move(0.0, 400.0);
        settle(&mut rt);
        rt.update(|s, tx| {
            s.tick_today(s.clock_secs() + 15.1, tx);
        });
        settle(&mut rt);
        assert!(rt.state.today.banner.is_none());
        assert_eq!(at(&rt, "music-mini-player"), music);
        assert_eq!(words(&rt, "message-count"), "1");
        rt.try_click(BELL).unwrap();
        settle(&mut rt);
        assert!(rt.presented("message-preview-text").is_none());
        assert_eq!(words(&rt, "message-text-long"), long_note().body);
        rt.key(rune::Key::Escape.into());
        settle(&mut rt);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(BELL))
        );
    }
}

#[test]
fn mark_as_read_hides_the_bell_for_any_kind_and_keeps_the_history() {
    let mut s = library();
    s.today_post(Note {
        kind: NoteKind::Achievement,
        ..note("trophy")
    });
    s.today_post(Note {
        kind: NoteKind::Download,
        ..note("patch")
    });
    s.today.banner = None;
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    assert_eq!(words(&rt, "message-count"), "2");
    rt.try_click(BELL).unwrap();
    settle(&mut rt);
    rt.try_click("message-read")
        .expect("mark as read without a Discord message");
    settle(&mut rt);
    assert!(
        rt.presented("today-banner").is_none() && rt.presented(BELL).is_none(),
        "nothing unseen leaves nothing in the bar"
    );
    assert_eq!(rt.state.today.notes.len(), 2, "the history is kept");
    rt.update(|s, _| {
        s.today_post(note("mika"));
        s.today.banner = None;
    });
    settle(&mut rt);
    assert_eq!(words(&rt, "message-count"), "1");
    rt.try_click(BELL).unwrap();
    settle(&mut rt);
    for id in ["mika", "patch", "trophy"] {
        assert!(rt.presented(&format!("message-row-{id}")).is_some(), "{id}");
    }
}
#[test]
fn moving_today_changes_position_and_keeps_focus() {
    let mut rt = Proof::runtime(library(), shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    for (action, left) in [("ctx-bar-left", true), ("ctx-bar-right", false)] {
        let (x, y) = rt.find(TODAY_KEY).unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt);
        rt.try_click(action).unwrap();
        settle(&mut rt);
        let moved = rt.find(TODAY_KEY).unwrap().0;
        assert_eq!(moved < rt.find("top-capture-btn").unwrap().0, left);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(TODAY_KEY))
        );
    }
}

#[test]
fn settled_modules_do_not_commit_on_idle_wakes() {
    let mut rt = Proof::runtime(library(), shell::view, (1920.0, 1080.0), 1.0);
    for step in 0..5 {
        match step {
            1 => rt.update(|s, _| {
                s.today_post(note("one"));
            }),
            2 => rt.update(|s, _| {
                s.today_post(long_note());
            }),
            3 => rt.update(|s, tx| {
                s.tick_today(s.clock_secs() + 15.1, tx);
            }),
            4 => rt.try_click(BELL).unwrap(),
            _ => {}
        }
        settle(&mut rt);
        rt.frame(0.5);
        let commits = rt.stats.commits;
        for _ in 0..200 {
            rt.frame(0.001);
        }
        assert_eq!(rt.stats.commits, commits, "step {step}");
    }
}

#[test]
#[ignore = "writes native bar module proofs"]
fn render_bar_modules() {
    use rune::render::write_png;
    assert!(crate::liquid_glass_proof::has_covers());
    let dir = exo_kit::proof::out_dir("bar-modules");
    let mut proof = Proof::new();
    for size @ (w, h) in [(1280, 720), (1920, 1080), (2560, 1440)] {
        for scene in [
            "idle",
            "music",
            "short",
            "free",
            "long",
            "expanded",
            "call",
            "count",
            "list",
            "today",
            "reordered",
            "motion",
        ] {
            let mut s = crate::liquid_glass_proof::scene("all-games-scrolled");
            s.settings.reduce_motion = scene != "motion";
            s.media.playback =
                (!matches!(scene, "idle" | "today")).then(|| exo_rpc::MusicPlayback {
                    title: "Silver Path".into(),
                    artist: "Ember Foundry".into(),
                    status: "playing".into(),
                    can_pause: true,
                    can_seek: true,
                    can_prev: true,
                    can_next: true,
                    duration_ms: Some(238000),
                    position_ms: Some(102000),
                    ..Default::default()
                });
            if scene == "call" {
                in_call(&mut s);
            }
            if matches!(scene, "count" | "list" | "today") {
                for i in 0..5 {
                    s.today_post(Note {
                        kind: [NoteKind::Discord, NoteKind::Achievement, NoteKind::Download][i % 3],
                        title: ["Mika", "Night Shift", "Silver Path"][i % 3].into(),
                        body: [
                            "The lobby is open. ",
                            "Achievement unlocked. ",
                            "Ready to play. ",
                        ][i % 3]
                            .repeat(i + 1),
                        ..note(&format!("note-{i}"))
                    });
                }
                s.today.banner = None;
            }
            if scene == "short" {
                s.today_post(note("short"));
            }
            if scene == "free" {
                s.apply_free_games_reply(Some(free_reply(true)));
            }
            if matches!(scene, "long" | "expanded" | "call") {
                s.today_post(long_note());
            }
            let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
            settle(&mut rt);
            let mut save = |rt: &mut Runtime<AppState>, label: &str| {
                let stem = format!("{label}-{w}");
                let pixels = proof.save(rt, size, &dir.join(format!("{stem}.png")));
                let height = if label == "today" { h.min(720) } else { 380 };
                write_png(
                    &dir.join(format!("{stem}-bar.png")),
                    w,
                    height,
                    &pixels[..(w * height * 4) as usize],
                )
                .unwrap();
            };
            match scene {
                "long" => rt.update(|s, tx| {
                    s.tick_today(s.clock_secs() + 3.1, tx);
                }),
                "expanded" => rt.try_click("today-banner-open").unwrap(),
                "list" => rt.try_click(BELL).unwrap(),
                "today" => rt.try_click(TODAY_KEY).unwrap(),
                "reordered" => {
                    rt.update(|s, _| s.chrome.order.shift(crate::bar_modules::Id::Today, false))
                }
                "motion" => {
                    rt.update(|s, tx| {
                        s.today_post(long_note());
                        tx.animated();
                    });
                    for i in 0..6 {
                        if i == 3 {
                            rt.update(|s, tx| {
                                s.tick_today(s.clock_secs() + 15.1, tx);
                                tx.animated();
                            });
                        }
                        rt.frame([0.016, 0.065, 0.42][i % 3]);
                        save(&mut rt, &format!("motion-{i}"));
                    }
                    continue;
                }
                _ => {}
            }
            settle(&mut rt);
            save(&mut rt, scene);
        }
    }
}

#[test]
fn banner_reading_time_is_proportional_and_bounded() {
    let mut rt = Proof::runtime(library(), shell::view, (1280.0, 720.0), 1.0);
    settle(&mut rt);
    let mut last = 0.0;
    for (id, n) in [("short", 2), ("middle", 96), ("long", 500)] {
        rt.update(|s, _| {
            s.today_post(Note {
                body: "w".repeat(n),
                ..note(id)
            });
        });
        settle(&mut rt);
        let duration = BANNER_SECS + rt.state.today.extra.get();
        assert!(duration > last, "{id} {duration} <= {last}");
        last = duration;
    }
    assert_eq!(last, 15.0);
    rt.update(|_, tx| tx.focus("today-banner-open", true));
    settle(&mut rt);
    rt.update(|s, tx| {
        s.tick_today(s.clock_secs() + 18.0, tx);
    });
    settle(&mut rt);
    assert!(rt.presented("message-preview").is_some());
    rt.key(rune::Key::Escape.into());
    settle(&mut rt);
    assert!(rt.presented("message-preview").is_none());
}

#[test]
fn module_widths_at_full_hd() {
    for scene in ["regular", "short", "long", "count", "call", "together"] {
        let mut s = library();
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "Silver Path".into(),
            artist: "Ember Foundry".into(),
            status: "playing".into(),
            can_pause: true,
            ..Default::default()
        });
        if matches!(scene, "call" | "together") {
            in_call(&mut s);
        }
        if matches!(scene, "long" | "together") {
            s.today_post(long_note());
        }
        if matches!(scene, "short" | "count") {
            s.today_post(note("short"));
        }
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        if scene == "count" {
            expire(&mut rt);
        }
        let mut row: Vec<_> = [
            "titlebar-left",
            "music-mini-player",
            "nav-capsule",
            "today-banner",
            "discord-call",
            "titlebar-tools",
            "titlebar-today",
            "titlebar-window",
        ]
        .into_iter()
        .filter_map(|k| rt.presented(k).map(|(r, _)| (k, r[0], r[2])))
        .collect();
        row.sort_by(|a, b| a.1.total_cmp(&b.1));
        eprintln!("bar widths {scene}: {row:?}");
        for pair in row.windows(2) {
            assert!(
                pair[0].1 + pair[0].2 <= pair[1].1 + 0.5,
                "{scene}: {pair:?}"
            );
        }
        if scene == "together" {
            for key in [
                "today-banner",
                "discord-call",
                "music-mini-player",
                "discord-voice-leave",
            ] {
                assert!(rt.presented(key).is_some(), "{key}");
            }
        }
    }
}

const FREE_ID: &str = "641526672f1141f68b0c0d2ae293e523";
const FREE_PAGE: &str = "https://store.epicgames.com/p/sea-dogs--deluxe-edition";

fn free_reply(fresh: bool) -> exo_rpc::FreeGamesReply {
    let now = crate::state::now_unix_ms();
    exo_rpc::FreeGamesReply {
        ok: true,
        state: "ready".into(),
        enabled: true,
        now: vec![exo_rpc::FreeGame {
            id: FREE_ID.into(),
            store: "epic".into(),
            title: "Sea Dogs Deluxe Edition".into(),
            url: FREE_PAGE.into(),
            starts_at: now - 3_600_000,
            ends_at: now + 26 * 3_600_000,
            fresh,
        }],
        next_check_at: now + 6 * 3_600_000,
    }
}

fn free_notes(s: &AppState) -> Vec<&Note> {
    s.today
        .notes
        .iter()
        .filter(|n| n.kind == NoteKind::FreeGame)
        .collect()
}

#[test]
fn a_giveaway_end_reads_as_the_users_clock_writes_it() {
    let monday_0941 = 1_797_241_260_000;
    let hour = 3_600_000;
    let until = |at| crate::today::until_label(at, monday_0941, true, true);
    assert_eq!(until(monday_0941 + hour - 41 * 60_000), "10 AM today");
    assert_eq!(until(monday_0941 + 6 * hour - 11 * 60_000), "3:30 PM today");
    assert_eq!(until(monday_0941 + 3 * 24 * hour - 41 * 60_000), "Thu 9 AM");
    assert_eq!(
        crate::today::until_label(
            monday_0941 + 36 * hour - 41 * 60_000,
            monday_0941,
            false,
            true
        ),
        "Tue 21:00"
    );
}

#[test]
fn a_free_game_is_announced_once_in_the_bar() {
    let mut rt = Proof::runtime(library(), shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, _| s.apply_free_games_reply(Some(free_reply(true))));
    settle(&mut rt);
    {
        let notes = free_notes(&rt.state);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "Sea Dogs Deluxe Edition");
        assert!(
            notes[0].body.starts_with("Free on Epic until "),
            "{}",
            notes[0].body
        );
    }
    assert!(
        rt.presented("today-banner").is_some(),
        "a new giveaway opens in the bar like any notification"
    );

    rt.update(|s, _| {
        s.apply_free_games_reply(Some(free_reply(true)));
        assert_eq!(free_notes(s).len(), 1, "the same answer adds nothing");
        s.today.notes.clear();
        s.apply_free_games_reply(Some(free_reply(true)));
        assert!(free_notes(s).is_empty(), "cleared stays cleared");
    });

    let mut known = library();
    known.apply_free_games_reply(Some(free_reply(false)));
    assert!(
        free_notes(&known).is_empty(),
        "a game the host already announced is not announced again after a restart"
    );
    assert_eq!(known.today.free_games.len(), 1);
}

#[test]
fn free_game_notices_turned_off_or_unreachable_say_nothing() {
    let mut s = library();
    s.apply_free_games_reply(Some(exo_rpc::FreeGamesReply {
        ok: true,
        state: "off".into(),
        enabled: false,
        ..Default::default()
    }));
    assert!(!s.today.free_notices && s.today.free_games.is_empty());
    assert!(free_notes(&s).is_empty());

    let mut s = library();
    s.apply_free_games_reply(Some(free_reply(false)));
    s.apply_free_games_reply(None);
    assert_eq!(
        s.today.free_games.len(),
        1,
        "a lost answer keeps what is known"
    );
    assert!(s.today.free_notices);
}

#[test]
fn opening_a_free_game_note_opens_epics_own_page_and_stays_in_the_room() {
    let mut s = library();
    s.room = Room::Music;
    s.apply_free_games_reply(Some(free_reply(true)));
    let id = free_notes(&s)[0].id.clone();
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| s.today_open_note(&id, NoteKind::FreeGame, tx));
    settle(&mut rt);
    assert_eq!(rt.state.feedback.invoked.as_deref(), Some(FREE_PAGE));
    assert_eq!(rt.state.room, Room::Music);
    assert!(rt.state.today.banner.is_none());

    rt.update(|s, tx| {
        s.today.free_games.clear();
        s.feedback.invoked = None;
        s.today_open_note(&id, NoteKind::FreeGame, tx);
        assert_eq!(
            s.feedback.invoked.as_deref(),
            Some("https://store.epicgames.com/free-games"),
            "a giveaway that has ended opens Epic's free games page"
        );
    });
}

#[cfg(windows)]
#[test]
fn the_host_is_asked_for_free_games_and_told_which_were_announced() {
    let now = crate::state::now_unix_ms();
    let host = crate::host_recorder::RecordingHost::responding(
        move |method, params| match method {
            "freeGames.get" => Some(Ok(json!({
                "ok": true, "state": "ready", "enabled": true, "nextCheckAt": now + 6 * 3_600_000,
                "now": [{
                    "id": FREE_ID, "store": "epic", "title": "Sea Dogs Deluxe Edition", "url": FREE_PAGE,
                    "startsAt": now - 3_600_000, "endsAt": now + 26 * 3_600_000, "fresh": true
                }]
            }))),
            "freeGames.set" => Some(Ok(json!({ "ok": params["enabled"] == json!(false) }))),
            "freeGames.seen" => Some(Ok(json!({ "ok": true }))),
            _ => None,
        },
    );
    let mut s = library();
    host.attach(&mut s);
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, _| s.today_refresh_free_games());
    host.receive(&mut rt);
    assert_eq!(free_notes(&rt.state).len(), 1);
    let sent = host.sent();
    let seen: Vec<_> = sent
        .iter()
        .filter(|(method, _)| method == "freeGames.seen")
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(seen, [json!({ "ids": [FREE_ID] })]);
    assert_eq!(
        sent.iter()
            .filter(|(method, _)| method == "freeGames.get")
            .count(),
        1,
        "one question; the next is due when the host says the list can change"
    );

    rt.update(|s, _| s.today_set_free_notices(false));
    assert!(rt.state.today.free_saving);
    while rt.state.today.free_saving {
        host.receive(&mut rt);
    }
    assert!(!rt.state.today.free_notices);
    assert!(rt.state.today.free_games.is_empty());
}

#[test]
fn settings_has_a_switch_for_free_game_notices() {
    let mut s = library();
    s.open_settings();
    s.pc.settings_section = crate::settings_state::SettingsSection::Library;
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    assert!(rt.presented("library-free-games").is_some());
    assert!(rt.presented("set-free-games").is_some());
    let hits = crate::settings_state::search_settings("free games");
    assert!(hits.iter().any(|entry| entry.id == "library-free-games"));
}
