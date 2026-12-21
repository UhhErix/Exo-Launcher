//! Discord's own Mute, Deafen and Leave from the bar: the host's word on the link is what the bar
//! shows, presses go to the host and come back as Discord's answer, and a press made before Discord
//! approved Exo asks for that approval once and is carried out after it.

use crate::discord_voice::{DiscordVoice, VoiceAction, VoiceLink, voice_controls};
use crate::host_recorder::RecordingHost;
use crate::shell;
use crate::state::{AppState, Room};
use exo_kit::Ground;
use rune::{Env, Runtime};
use serde_json::{Value, json};

fn word(link: &str, in_call: bool, mute: bool, deaf: bool) -> Value {
    json!({ "link": link, "inCall": in_call, "mute": mute, "deaf": deaf })
}

fn answer(voice: Value) -> Option<Result<Value, String>> {
    Some(Ok(json!({ "ok": true, "voice": voice })))
}

fn screen(host: &RecordingHost, voice: Value) -> Runtime<AppState> {
    let mut state = AppState::default();
    host.attach(&mut state);
    state.apply_discord_voice(&voice);
    Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0))
}

fn voice_calls(host: &RecordingHost) -> Vec<(String, Value)> {
    host.sent()
        .into_iter()
        .filter(|(method, _)| method.starts_with("discord.host.voice."))
        .collect()
}

fn call(method: &str, params: Value) -> (String, Value) {
    (method.to_string(), params)
}

#[test]
fn the_hosts_word_is_what_the_bar_shows() {
    let mut voice = DiscordVoice::default();
    assert_eq!(voice.link, VoiceLink::Off);
    assert!(voice.apply(&word("ready", true, true, false)));
    assert_eq!(
        (voice.link, voice.in_call, voice.mute, voice.deaf),
        (VoiceLink::Ready, true, true, false)
    );
    assert!(
        !voice.apply(&word("ready", true, true, false)),
        "the same word changes nothing"
    );
    assert!(
        !voice.apply(&json!({ "link": "sideways" })),
        "a word Exo doesn't know is ignored"
    );
    assert_eq!(voice.link, VoiceLink::Ready);
    voice.pending = Some(VoiceAction::Mute);
    voice.apply(&word("linking", false, false, false));
    assert_eq!(
        voice.pending,
        Some(VoiceAction::Mute),
        "a press waits while Discord asks"
    );
    voice.apply(&word("unlinked", false, false, false));
    assert_eq!(
        voice.pending, None,
        "a declined or expired approval drops the press"
    );
    voice.pending = Some(VoiceAction::Leave);
    voice.apply(&word("off", false, false, false));
    assert_eq!(
        voice.pending, None,
        "a waiting press goes when Discord does"
    );
}

#[test]
fn the_controls_show_while_discord_answers_and_a_call_is_on() {
    let mut s = AppState::default();
    assert!(
        voice_controls(&s, true, Ground::Glass).is_none(),
        "no Discord, no controls"
    );
    s.apply_discord_voice(&word("unlinked", false, false, false));
    assert!(
        voice_controls(&s, false, Ground::Glass).is_none(),
        "no call, no controls"
    );
    assert!(
        voice_controls(&s, true, Ground::Glass).is_some(),
        "before the link, the hosted call shows them and the first press links"
    );
    s.apply_discord_voice(&word("ready", false, false, false));
    assert!(
        voice_controls(&s, true, Ground::Glass).is_none(),
        "once linked, Discord's own word on the call wins"
    );
    s.apply_discord_voice(&word("ready", true, false, false));
    assert!(voice_controls(&s, false, Ground::Glass).is_some());
}

#[test]
fn a_new_connection_asks_where_the_link_stands() {
    let host = RecordingHost::responding(|method, _| {
        (method == "discord.host.voice.state")
            .then(|| Ok(json!({ "ok": true, "voice": word("ready", true, true, true) })))
    });
    let mut rt = screen(&host, word("off", false, false, false));
    rt.update(|s, _| s.discord_voice_refresh());
    host.receive(&mut rt);
    let voice = &rt.state.discord_voice;
    assert_eq!(
        (voice.link, voice.in_call, voice.mute, voice.deaf),
        (VoiceLink::Ready, true, true, true)
    );
}

#[test]
fn a_press_shows_at_once_and_comes_back_when_discord_refuses() {
    let host = RecordingHost::responding(|method, _| {
        (method == "discord.host.voice.set").then(|| {
            Ok(json!({
                "ok": false,
                "message": "Discord said no",
                "voice": word("ready", true, false, false),
            }))
        })
    });
    let mut rt = screen(&host, word("ready", true, false, false));
    rt.update(|s, tx| s.discord_voice_press(VoiceAction::Mute, tx));
    assert!(rt.state.discord_voice.mute, "the press shows at once");
    assert_eq!(rt.state.discord_voice.sending, Some(VoiceAction::Mute));
    rt.update(|s, tx| s.discord_voice_press(VoiceAction::Deafen, tx));
    assert!(!rt.state.discord_voice.deaf, "one press at a time");
    assert_eq!(
        voice_calls(&host),
        vec![call("discord.host.voice.set", json!({ "mute": true }))]
    );
    host.receive(&mut rt);
    let voice = &rt.state.discord_voice;
    assert!(!voice.mute, "Discord's refusal puts the microphone back");
    assert_eq!(voice.sending, None);
    assert_eq!(
        voice.failed,
        Some((VoiceAction::Mute, "Discord said no".to_string()))
    );
}

#[test]
fn a_lost_host_puts_the_press_back() {
    let host = RecordingHost::responding(|method, _| {
        (method == "discord.host.voice.set").then(|| Err("pipe closed".to_string()))
    });
    let mut rt = screen(&host, word("ready", true, false, true));
    rt.update(|s, tx| s.discord_voice_press(VoiceAction::Deafen, tx));
    assert!(!rt.state.discord_voice.deaf);
    assert_eq!(
        voice_calls(&host),
        vec![call("discord.host.voice.set", json!({ "deaf": false }))]
    );
    host.receive(&mut rt);
    let voice = &rt.state.discord_voice;
    assert!(voice.deaf, "still deafened");
    assert_eq!(
        voice.failed,
        Some((VoiceAction::Deafen, "Couldn't reach Discord".to_string()))
    );
}

#[test]
fn a_press_before_discord_approved_exo_asks_once_and_is_carried_out_after() {
    let host = RecordingHost::responding(|method, params| match method {
        "discord.host.voice.link" => answer(word("linking", false, false, false)),
        "discord.host.voice.set" => answer(word("ready", true, false, params["deaf"] == true)),
        _ => None,
    });
    let mut rt = screen(&host, word("unlinked", false, false, false));
    rt.update(|s, tx| s.discord_voice_press(VoiceAction::Deafen, tx));
    assert_eq!(
        rt.state.room,
        Room::Discord,
        "Discord asks where Discord is shown"
    );
    assert_eq!(rt.state.discord_voice.link, VoiceLink::Linking);
    assert_eq!(rt.state.discord_voice.pending, Some(VoiceAction::Deafen));
    rt.update(|s, tx| s.discord_voice_press(VoiceAction::Deafen, tx));
    assert_eq!(
        voice_calls(&host),
        vec![call("discord.host.voice.link", json!({}))],
        "Discord is asked once"
    );
    host.receive(&mut rt);
    rt.update(|s, _| {
        s.apply_host_event(exo_rpc::HostEvent::Raw {
            event: "discord.host.voice".into(),
            data: word("ready", true, false, false),
        });
    });
    assert_eq!(rt.state.discord_voice.pending, None);
    assert!(
        rt.state.discord_voice.deaf,
        "the waiting press is carried out"
    );
    assert_eq!(
        voice_calls(&host),
        vec![call("discord.host.voice.set", json!({ "deaf": true }))]
    );
    host.receive(&mut rt);
    assert!(rt.state.discord_voice.deaf);
    assert_eq!(rt.state.discord_voice.sending, None);
}

#[test]
fn a_declined_approval_never_acts_later() {
    let host = RecordingHost::responding(|method, _| match method {
        "discord.host.voice.link" => answer(word("linking", false, false, false)),
        _ => None,
    });
    let mut rt = screen(&host, word("unlinked", false, false, false));
    rt.update(|s, tx| s.discord_voice_press(VoiceAction::Leave, tx));
    host.receive(&mut rt);
    for link in ["linking", "unlinked", "ready"] {
        rt.update(|s, _| {
            s.apply_host_event(exo_rpc::HostEvent::Raw {
                event: "discord.host.voice".into(),
                data: word(link, true, false, false),
            });
        });
    }
    assert_eq!(rt.state.discord_voice.link, VoiceLink::Ready);
    assert_eq!(rt.state.discord_voice.pending, None);
    assert!(
        voice_calls(&host)
            .iter()
            .all(|(method, _)| method != "discord.host.voice.leave"),
        "the declined Leave is never sent"
    );
}

#[test]
fn leave_ends_the_call_and_the_controls_go_with_it() {
    let host = RecordingHost::responding(|method, _| {
        (method == "discord.host.voice.leave")
            .then(|| Ok(json!({ "ok": true, "voice": word("ready", false, false, false) })))
    });
    let mut rt = screen(&host, word("ready", true, false, false));
    assert!(voice_controls(&rt.state, true, Ground::Glass).is_some());
    rt.update(|s, tx| s.discord_voice_press(VoiceAction::Leave, tx));
    assert_eq!(
        voice_calls(&host),
        vec![call("discord.host.voice.leave", json!({}))]
    );
    host.receive(&mut rt);
    assert!(!rt.state.discord_voice.in_call);
    assert!(voice_controls(&rt.state, true, Ground::Glass).is_none());
}

#[test]
fn without_discord_a_press_does_nothing() {
    let host = RecordingHost::start();
    let mut rt = screen(&host, word("off", false, false, false));
    let room = rt.state.room;
    rt.update(|s, tx| s.discord_voice_press(VoiceAction::Mute, tx));
    assert_eq!(rt.state.room, room);
    assert!(voice_calls(&host).is_empty());
}
