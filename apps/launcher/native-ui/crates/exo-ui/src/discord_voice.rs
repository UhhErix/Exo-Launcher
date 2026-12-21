//! Discord's own Mute, Deafen and Leave, through the link the host keeps with Discord's local API.
//!
//! The host (ExoLauncher.exe) talks to Discord and says what Discord says; this keeps the last word
//! and sends the presses. Before Discord has approved Exo once, a press asks for that approval in
//! Discord, opens the Discord room where Discord shows it, and is carried out once approved.

use crate::state::{AppState, Room};
use exo_kit::{Ground, IconBtn, bad};
use rune::{El, Tx};
use serde_json::{Value, json};

/// The voice controls' height inside a 32 high bar capsule.
pub const VOICE_BTN: f32 = 24.0;
/// Mute, Deafen and Leave side by side.
pub const VOICE_W: f32 = 3.0 * VOICE_BTN + 2.0 * exo_kit::SPACE_4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VoiceLink {
    /// No Discord answers on its local pipe.
    #[default]
    Off,
    /// Discord runs, and hasn't approved Exo yet.
    Unlinked,
    /// Discord is showing its approval prompt.
    Linking,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceAction {
    Mute,
    Deafen,
    Leave,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscordVoice {
    pub link: VoiceLink,
    pub in_call: bool,
    pub mute: bool,
    pub deaf: bool,
    /// The press made before Discord approved Exo, carried out once it does. It is dropped when the
    /// approval ends any other way, so a declined prompt never acts later.
    pub pending: Option<VoiceAction>,
    /// A press on its way to Discord.
    pub sending: Option<VoiceAction>,
    /// The last press Discord didn't carry out, and what went wrong, until the next word from it.
    pub failed: Option<(VoiceAction, String)>,
    /// The call's channel and the people in it, while in a call.
    pub channel: Option<exo_rpc::DiscordCallChannel>,
    pub people: Vec<exo_rpc::DiscordCallPerson>,
    /// Discord's messages reach Exo (the approval includes them).
    pub notifications: bool,
}

impl DiscordVoice {
    /// The host's word on the link, into what the bar shows. The one place its shape is read.
    pub fn apply(&mut self, value: &Value) -> bool {
        let link = match value["link"].as_str() {
            Some("ready") => VoiceLink::Ready,
            Some("linking") => VoiceLink::Linking,
            Some("unlinked") => VoiceLink::Unlinked,
            Some("off") => VoiceLink::Off,
            _ => return false,
        };
        let mut next = DiscordVoice {
            link,
            in_call: value["inCall"].as_bool().unwrap_or(false),
            mute: value["mute"].as_bool().unwrap_or(false),
            deaf: value["deaf"].as_bool().unwrap_or(false),
            pending: match link {
                VoiceLink::Off => None,
                VoiceLink::Unlinked if self.link == VoiceLink::Linking => None,
                _ => self.pending,
            },
            sending: self.sending,
            failed: None,
            channel: value
                .get("channel")
                .filter(|c| c.is_object())
                .and_then(|c| serde_json::from_value(c.clone()).ok()),
            people: value
                .get("people")
                .and_then(|p| serde_json::from_value(p.clone()).ok())
                .unwrap_or_default(),
            notifications: value["notifications"].as_bool().unwrap_or(false),
        };
        for person in &mut next.people {
            if !exo_rpc::remote_art::is_discord_avatar(&person.avatar) {
                person.avatar.clear();
            }
        }
        let changed = next != *self;
        *self = next;
        changed
    }

    /// Discord answers Exo, so its own controls can be offered.
    pub(crate) fn controls_available(&self, hosted_in_call: bool) -> bool {
        self.reachable()
            && if self.link == VoiceLink::Ready {
                self.in_call
            } else {
                hosted_in_call
            }
    }

    pub fn reachable(&self) -> bool {
        self.link != VoiceLink::Off
    }
}

impl AppState {
    /// Asks the host where the link stands: once per connection, since its changes arrive as events.
    pub fn discord_voice_refresh(&mut self) {
        if self.rpc.is_none() {
            return;
        }
        self.call_host_async::<Value, _>(
            "discord.host.voice.state",
            json!({}),
            |s: &mut AppState, res: Result<Value, String>| {
                if let Ok(value) = res {
                    s.apply_discord_voice(&value["voice"]);
                }
            },
        );
    }

    /// What the host said about the link; a press waiting for approval goes out once it's there.
    pub fn apply_discord_voice(&mut self, value: &Value) -> bool {
        let changed = self.discord_voice.apply(value);
        if self.discord_voice.link == VoiceLink::Ready
            && let Some(action) = self.discord_voice.pending.take()
        {
            self.discord_voice_send(action);
            return true;
        }
        changed
    }

    pub fn discord_voice_press(&mut self, action: VoiceAction, tx: &mut Tx) {
        match self.discord_voice.link {
            VoiceLink::Ready => self.discord_voice_send(action),
            VoiceLink::Unlinked | VoiceLink::Linking => {
                self.discord_voice.pending = Some(action);
                self.discord_voice.failed = None;
                self.close_palette();
                self.close_context_menu();
                self.switch_room_guarded(Room::Discord, false, Some(tx));
                if self.discord_voice.link == VoiceLink::Unlinked && self.rpc.is_some() {
                    self.discord_voice.link = VoiceLink::Linking;
                    self.call_host_async::<Value, _>(
                        "discord.host.voice.link",
                        json!({}),
                        |_: &mut AppState, _: Result<Value, String>| {},
                    );
                }
            }
            VoiceLink::Off => {}
        }
    }

    fn discord_voice_send(&mut self, action: VoiceAction) {
        if self.rpc.is_none() || self.discord_voice.sending.is_some() {
            return;
        }
        let before = (self.discord_voice.mute, self.discord_voice.deaf);
        let (method, params) = match action {
            VoiceAction::Mute => {
                self.discord_voice.mute = !before.0;
                ("discord.host.voice.set", json!({ "mute": !before.0 }))
            }
            VoiceAction::Deafen => {
                self.discord_voice.deaf = !before.1;
                ("discord.host.voice.set", json!({ "deaf": !before.1 }))
            }
            VoiceAction::Leave => ("discord.host.voice.leave", json!({})),
        };
        self.discord_voice.sending = Some(action);
        self.discord_voice.failed = None;
        self.call_host_async::<Value, _>(
            method,
            params,
            move |s: &mut AppState, res: Result<Value, String>| {
                s.discord_voice.sending = None;
                let problem = match res {
                    Ok(value) if value["ok"] != false => {
                        s.discord_voice.apply(&value["voice"]);
                        return;
                    }
                    Ok(value) => {
                        s.discord_voice.apply(&value["voice"]);
                        value["message"]
                            .as_str()
                            .unwrap_or("Couldn't reach Discord")
                            .to_string()
                    }
                    Err(_) => "Couldn't reach Discord".to_string(),
                };
                (s.discord_voice.mute, s.discord_voice.deaf) = before;
                s.discord_voice.failed = Some((action, problem));
            },
        );
    }
}

/// Who's in the call, as small faces; the ones talking wear Discord's speaking ring.
pub fn call_people(s: &AppState, max: usize) -> Option<El> {
    let voice = &s.discord_voice;
    if !voice.in_call || voice.people.len() < 2 {
        return None;
    }
    const FACE: f32 = 20.0;
    let shown = voice.people.iter().take(max);
    let more = voice.people.len().saturating_sub(max);
    let names: Vec<&str> = voice.people.iter().map(|p| p.name.as_str()).collect();
    let talking: Vec<&str> = voice
        .people
        .iter()
        .filter(|p| p.speaking)
        .map(|p| p.name.as_str())
        .collect();
    let label = if talking.is_empty() {
        format!("In the call: {}", names.join(", "))
    } else {
        format!(
            "In the call: {}. Talking: {}",
            names.join(", "),
            talking.join(", ")
        )
    };
    let faces = shown.map(|p| {
        let picture = (!p.avatar.is_empty())
            .then(|| {
                s.remote_image_in_room(&p.avatar, FACE, s.window_scale(), s.current_cache_room())
            })
            .flatten();
        let face = rune::el()
            .key(format!("discord-person-{}", p.id))
            .size(FACE, FACE)
            .radius(FACE * 0.5)
            .clip_rounded(FACE * 0.5)
            .fill(exo_kit::track_fill());
        let face = match picture {
            Some(img) => face.pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
            None => face.center().child(
                rune::text(p.name.chars().next().map(String::from).unwrap_or_default())
                    .font(exo_kit::type_detail())
                    .color(exo_kit::FG),
            ),
        };
        if p.speaking {
            face.border(2.0, exo_kit::voice_speaking())
        } else {
            face
        }
    });
    Some(
        rune::row()
            .key("discord-call-people")
            .role("img")
            .label(label)
            .gap(exo_kit::SPACE_2)
            .center_y()
            .children(faces)
            .children((more > 0).then(|| {
                rune::text(format!("+{more}"))
                    .key("discord-call-more")
                    .font(exo_kit::type_tabular(exo_kit::type_detail()))
                    .color(exo_kit::fg_secondary())
            })),
    )
}

/// Mute, Deafen and Leave for the bar's Discord capsule, while Discord answers and a call is on:
/// Discord's own word on the call once linked, the hosted Discord's before that.
pub fn voice_controls(s: &AppState, hosted_in_call: bool, ground: Ground) -> Option<[El; 3]> {
    const MUTE: &str = "discord-voice-mute";
    const DEAFEN: &str = "discord-voice-deafen";
    const LEAVE: &str = "discord-voice-leave";
    let voice = &s.discord_voice;
    if !voice.controls_available(hosted_in_call) {
        return None;
    }
    let ink = crate::shell::tools_ink(ground);
    let busy = |action: VoiceAction| voice.sending == Some(action);
    let problem = |action: VoiceAction| {
        voice
            .failed
            .as_ref()
            .filter(|(failed, _)| *failed == action)
            .map(|(_, words)| words.clone())
    };
    let mute = IconBtn::plain(MUTE, "Mute microphone", exo_kit::icon_mic(16.0, ink))
        .size_px(VOICE_BTN)
        .ground(ground)
        .checked(voice.mute)
        .checked_icon(exo_kit::icon_mic_off_filled(16.0, bad()))
        .busy(busy(VoiceAction::Mute))
        .tip(
            problem(VoiceAction::Mute)
                .unwrap_or_else(|| if voice.mute { "Unmute" } else { "Mute" }.to_string()),
        )
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| s.discord_voice_press(VoiceAction::Mute, tx))
        .focus_return(MUTE);
    let deafen = IconBtn::plain(DEAFEN, "Deafen", exo_kit::icon_headphones(16.0, ink))
        .size_px(VOICE_BTN)
        .ground(ground)
        .checked(voice.deaf)
        .checked_icon(exo_kit::icon_headphones_off_filled(16.0, bad()))
        .busy(busy(VoiceAction::Deafen))
        .tip(
            problem(VoiceAction::Deafen)
                .unwrap_or_else(|| if voice.deaf { "Undeafen" } else { "Deafen" }.to_string()),
        )
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| s.discord_voice_press(VoiceAction::Deafen, tx))
        .focus_return(DEAFEN);
    let leave = IconBtn::plain(
        LEAVE,
        "Leave call",
        exo_kit::icon_phone_off_filled(16.0, bad()),
    )
    .size_px(VOICE_BTN)
    .ground(ground)
    .busy(busy(VoiceAction::Leave))
    .tip(problem(VoiceAction::Leave).unwrap_or_else(|| "Leave call".to_string()))
    .on_press_tx(|s: &mut AppState, tx: &mut Tx| s.discord_voice_press(VoiceAction::Leave, tx))
    .focus_return(LEAVE);
    Some([mute, deafen, leave])
}
