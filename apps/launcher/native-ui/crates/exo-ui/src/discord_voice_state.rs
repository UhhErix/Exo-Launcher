use crate::state::{AppState, HostStatus, Room};
use crate::video_decoder::{
    VideoPacket, VideoStreamHandle, VideoStreamStats, make_demo_stream_pixels,
};
use exo_rpc::{
    ActionResult, DiscordAudioDevice, DiscordAudioReply, DiscordCallEvent, DiscordCallSong,
    DiscordCallSongsReply, DiscordGoLiveReply, DiscordGoLiveStateEvent, DiscordGoLiveStatsEvent,
    DiscordGuildSoundboard, DiscordMyVoiceReply, DiscordSoundItem, DiscordSoundboardReply,
    DiscordVideoEvent, DiscordVideoFrame, GoLiveSource, METHOD_DISCORD_AUDIO,
    METHOD_DISCORD_CALL_SONGS, METHOD_DISCORD_CAMERA, METHOD_DISCORD_GOLIVE,
    METHOD_DISCORD_MY_VOICE, METHOD_DISCORD_RING, METHOD_DISCORD_SOUNDBOARD, METHOD_DISCORD_STREAM,
    METHOD_DISCORD_VOICE,
};
use rune::{Pixels, TextEdit};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoicePanel {
    None,
    GoLive,
    Soundboard,
    Audio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoLiveTab {
    Applications,
    Screens,
}

#[derive(Debug, Clone)]
pub struct UserAudioMix {
    pub volume: f32,
    pub muted: bool,
    pub stream_muted: bool,
    pub soundboard_muted: bool,
}

impl Default for UserAudioMix {
    fn default() -> Self {
        Self {
            volume: 100.0,
            muted: false,
            stream_muted: false,
            soundboard_muted: false,
        }
    }
}

/// One watched stream on screen: asked for, opening, playing, or why it stopped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum StreamPhase {
    #[default]
    Off,
    Asking,
    Connecting,
    Playing,
    Failed(String),
}

/// What reached the client about the stream on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamChange<'a> {
    Asked,
    Connecting,
    Connected,
    Frame,
    Failed(&'a str),
    Stopped,
}

/// The stream on screen after one change. A watch already stopped ignores what arrives late for it,
/// and a drop between attempts stays connecting rather than blanking the stage.
pub fn stream_phase_after(phase: &StreamPhase, change: StreamChange<'_>) -> StreamPhase {
    if matches!(phase, StreamPhase::Off) && !matches!(change, StreamChange::Asked) {
        return StreamPhase::Off;
    }
    match change {
        StreamChange::Asked => StreamPhase::Asking,
        StreamChange::Connecting => StreamPhase::Connecting,
        StreamChange::Connected | StreamChange::Frame => StreamPhase::Playing,
        StreamChange::Failed(why) => StreamPhase::Failed(why.to_string()),
        StreamChange::Stopped => StreamPhase::Off,
    }
}

pub struct DiscordVoiceUiState {
    pub panel: VoicePanel,
    pub show_voice_chat: bool,
    pub watching_stream: Option<String>,
    pub fullscreen_stream: bool,
    pub stream_phase: StreamPhase,
    pub stream_overlay: bool,
    pub active_video_feeds: HashSet<(String, String)>,
    pub decoders: HashMap<(String, String), VideoStreamHandle>,
    pub demo_stream_pixels: Option<Pixels>,
    pub golive_state: String,
    pub golive_title: Option<String>,
    pub golive_stats: Option<DiscordGoLiveStatsEvent>,
    pub golive_viewers: Vec<String>,
    pub golive_sources: Vec<GoLiveSource>,
    pub golive_selected_source: Option<String>,
    pub golive_step_chosen: Option<GoLiveSource>,
    pub golive_preview_thumb: Option<String>,
    pub golive_preview_shown: bool,
    pub golive_capture_mode: Option<String>,
    pub golive_service_disabled: bool,
    pub golive_error: Option<String>,
    pub golive_tab: GoLiveTab,
    pub golive_height: i32,
    pub golive_fps: i32,
    pub golive_sound: bool,
    pub golive_loading: bool,
    pub camera_on: bool,
    pub soundboard_defaults: Vec<DiscordSoundItem>,
    pub soundboard_guild: Vec<DiscordSoundItem>,
    pub soundboard_guilds: Vec<DiscordGuildSoundboard>,
    pub soundboard_query: TextEdit,
    pub soundboard_error: Option<String>,
    pub soundboard_loading: bool,
    pub call_songs: Vec<DiscordCallSong>,
    pub ringing_channel_id: Option<String>,
    pub audio: Option<DiscordAudioReply>,
    pub my_voice_learned: bool,
    pub user_mix: HashMap<String, UserAudioMix>,
    pub stage_requested: bool,
    pub stage_editing_mode: Option<&'static str>,
    pub stage_topic_input: TextEdit,
    pub stage_end_confirm: bool,
    pub stage_error: Option<String>,
    pub voice_error: Option<String>,
    pub stage_size: (f32, f32),
    pub voice_connected_since: Option<Instant>,
}

impl DiscordVoiceUiState {
    pub fn empty() -> Self {
        Self {
            panel: VoicePanel::None,
            show_voice_chat: false,
            watching_stream: None,
            fullscreen_stream: false,
            stream_phase: StreamPhase::Off,
            stream_overlay: false,
            active_video_feeds: HashSet::new(),
            decoders: HashMap::new(),
            demo_stream_pixels: None,
            golive_state: "off".into(),
            golive_title: None,
            golive_stats: None,
            golive_viewers: Vec::new(),
            golive_sources: Vec::new(),
            golive_selected_source: None,
            golive_step_chosen: None,
            golive_preview_thumb: None,
            golive_preview_shown: true,
            golive_capture_mode: None,
            golive_service_disabled: false,
            golive_error: None,
            golive_tab: GoLiveTab::Applications,
            golive_height: 1080,
            golive_fps: 60,
            golive_sound: true,
            golive_loading: false,
            camera_on: false,
            soundboard_defaults: Vec::new(),
            soundboard_guild: Vec::new(),
            soundboard_guilds: Vec::new(),
            soundboard_query: TextEdit::default(),
            soundboard_error: None,
            soundboard_loading: false,
            call_songs: Vec::new(),
            ringing_channel_id: None,
            audio: None,
            my_voice_learned: false,
            user_mix: HashMap::new(),
            stage_requested: false,
            stage_editing_mode: None,
            stage_topic_input: TextEdit::default(),
            stage_end_confirm: false,
            stage_error: None,
            voice_error: None,
            stage_size: (0.0, 0.0),
            voice_connected_since: None,
        }
    }

    pub fn demo() -> Self {
        let mut s = Self::empty();
        s.watching_stream = Some("200002".into());
        s.stream_phase = StreamPhase::Playing;
        s.demo_stream_pixels = Some(make_demo_stream_pixels(640, 360));
        s.golive_sources = vec![
            GoLiveSource {
                id: "game:cs2".into(),
                kind: "window".into(),
                title: "Counter-Strike 2".into(),
                app: Some("cs2.exe".into()),
                icon: None,
                thumb: None,
                game: Some("Counter-Strike 2".into()),
                width: 2560,
                height: 1440,
                hz: 240,
                primary: true,
            },
            GoLiveSource {
                id: "screen:0".into(),
                kind: "screen".into(),
                title: "Display 1 (Primary)".into(),
                app: None,
                icon: None,
                thumb: None,
                game: None,
                width: 2560,
                height: 1440,
                hz: 240,
                primary: true,
            },
        ];
        s.golive_selected_source = Some("game:cs2".into());
        s.soundboard_defaults = vec![
            DiscordSoundItem {
                sound_id: "1".into(),
                name: "Airhorn".into(),
                volume: 0.8,
                emoji_name: Some("📯".into()),
                ..Default::default()
            },
            DiscordSoundItem {
                sound_id: "2".into(),
                name: "Ba Dum Tss".into(),
                volume: 0.8,
                emoji_name: Some("🥁".into()),
                ..Default::default()
            },
            DiscordSoundItem {
                sound_id: "3".into(),
                name: "Golf Clap".into(),
                volume: 0.8,
                emoji_name: Some("👏".into()),
                ..Default::default()
            },
            DiscordSoundItem {
                sound_id: "4".into(),
                name: "Quack".into(),
                volume: 0.8,
                emoji_name: Some("🦆".into()),
                ..Default::default()
            },
        ];
        s.soundboard_guild = vec![
            DiscordSoundItem {
                sound_id: "101".into(),
                name: "Ace Clutch".into(),
                volume: 0.9,
                emoji_name: Some("🔥".into()),
                guild_id: Some("g-exo".into()),
                ..Default::default()
            },
            DiscordSoundItem {
                sound_id: "102".into(),
                name: "GG EZ".into(),
                volume: 0.9,
                emoji_name: Some("🏆".into()),
                guild_id: Some("g-exo".into()),
                ..Default::default()
            },
        ];
        s.audio = Some(DiscordAudioReply {
            inputs: vec![
                DiscordAudioDevice {
                    id: "mic-1".into(),
                    name: "Shure MV7 USB".into(),
                },
                DiscordAudioDevice {
                    id: "mic-2".into(),
                    name: "Default Microphone".into(),
                },
            ],
            outputs: vec![
                DiscordAudioDevice {
                    id: "out-1".into(),
                    name: "Sennheiser HD 660S2".into(),
                },
                DiscordAudioDevice {
                    id: "out-2".into(),
                    name: "Monitor Audio".into(),
                },
            ],
            input: Some("mic-1".into()),
            output: Some("out-1".into()),
            input_volume: 100.0,
            output_volume: 100.0,
            soundboard_volume: 80.0,
            soundboard_muted: false,
        });
        s.my_voice_learned = true;
        s
    }

    pub fn stream_pixels_for(&self, user_id: &str) -> Option<(Pixels, VideoStreamStats)> {
        let key = ("stream".to_string(), user_id.to_string());
        if let Some(dec) = self.decoders.get(&key) {
            return Some((dec.pixels.clone(), dec.snapshot_stats()));
        }
        if self.watching_stream.as_deref() == Some(user_id)
            && let Some(ref demo) = self.demo_stream_pixels
        {
            return Some((
                demo.clone(),
                VideoStreamStats {
                    codec: "h265".into(),
                    width: 1920,
                    height: 1080,
                    decoded_frames: 3600,
                    dropped_frames: 0,
                    fps: 60.0,
                    hardware: true,
                    error: None,
                },
            ));
        }
        None
    }
}

impl AppState {
    pub fn announce_hardware_video_decode(&mut self) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_STREAM,
            json!({ "action": "decode", "hevc": true }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    /// One press asks the host once. Pressing again while that stream is asked for, opening or playing
    /// changes nothing; only a stream that ended is asked for again.
    pub fn watch_discord_stream(&mut self, user_id: &str) {
        let already = self.discord.voice_ui.watching_stream.as_deref() == Some(user_id)
            && !matches!(self.discord.voice_ui.stream_phase, StreamPhase::Failed(_));
        if already {
            return;
        }
        let uid = user_id.to_string();
        self.discord.voice_ui.watching_stream = Some(uid.clone());
        self.discord.voice_ui.stream_phase =
            stream_phase_after(&self.discord.voice_ui.stream_phase, StreamChange::Asked);
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        {
            self.call_host_async(
                METHOD_DISCORD_STREAM,
                json!({ "action": "frames", "on": true }),
                |_s, _res: Result<ActionResult, String>| {},
            );
            self.call_host_async(
                METHOD_DISCORD_STREAM,
                json!({ "action": "watch", "userId": uid }),
                |s, res: Result<ActionResult, String>| {
                    if let Ok(rep) = res
                        && !rep.ok
                        && let Some(msg) = rep.message
                    {
                        s.discord.voice_ui.stream_phase = StreamPhase::Failed(msg);
                    }
                },
            );
        }
    }

    /// The own stream's tile is on screen: the host sends this client's capture's own frames for it.
    pub fn want_own_stream_frames(&mut self, on: bool) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_GOLIVE,
            json!({ "action": "self", "on": on }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    fn stop_own_stream_frames(&mut self) {
        if let Some(me_id) = self.discord.home.me.as_ref().map(|m| m.id.clone()) {
            let key = ("self".to_string(), me_id);
            self.discord.voice_ui.decoders.remove(&key);
            self.video_router.remove(&key);
        }
        self.want_own_stream_frames(false);
    }

    pub fn stop_watching_discord_stream(&mut self) {
        let prev = self.discord.voice_ui.watching_stream.take();
        self.discord.voice_ui.stream_phase =
            stream_phase_after(&self.discord.voice_ui.stream_phase, StreamChange::Stopped);
        self.discord.voice_ui.stream_overlay = false;
        self.discord.voice_ui.fullscreen_stream = false;
        if let Some(ref uid) = prev {
            let key = ("stream".to_string(), uid.clone());
            self.discord.voice_ui.decoders.remove(&key);
            self.video_router.remove(&key);
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        {
            self.call_host_async(
                METHOD_DISCORD_STREAM,
                json!({ "action": "stop", "userId": prev }),
                |_s, _res: Result<ActionResult, String>| {},
            );
            if self.discord.voice_ui.decoders.is_empty() {
                self.call_host_async(
                    METHOD_DISCORD_STREAM,
                    json!({ "action": "frames", "on": false }),
                    |_s, _res: Result<ActionResult, String>| {},
                );
            }
        }
    }

    pub fn open_voice_panel(&mut self, panel: VoicePanel) {
        if self.discord.voice_ui.panel == panel {
            self.discord.voice_ui.panel = VoicePanel::None;
            return;
        }
        self.discord.voice_ui.panel = panel;
        match panel {
            VoicePanel::GoLive => {
                self.discord.voice_ui.golive_step_chosen = None;
                self.discord.voice_ui.golive_error = None;
                self.load_golive_sources();
            }
            VoicePanel::Soundboard => {
                self.load_discord_soundboard();
                self.load_discord_audio();
            }
            VoicePanel::Audio => self.load_discord_audio(),
            VoicePanel::None => {}
        }
    }

    pub fn load_golive_sources(&mut self) {
        if self.status != HostStatus::Connected {
            return;
        }
        self.discord.voice_ui.golive_loading = true;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_GOLIVE,
            json!({ "action": "sources" }),
            |s, res: Result<DiscordGoLiveReply, String>| {
                s.discord.voice_ui.golive_loading = false;
                if let Ok(rep) = res {
                    if rep.ok {
                        let first = rep
                            .sources
                            .iter()
                            .find(|src| src.game.is_some())
                            .or_else(|| rep.sources.first())
                            .map(|src| src.id.clone());
                        s.discord.voice_ui.golive_capture_mode = rep.capture_mode;
                        s.discord.voice_ui.golive_service_disabled = rep.service_disabled;
                        s.discord.voice_ui.golive_sources = rep.sources;
                        s.discord.voice_ui.golive_error = None;
                        if s.discord.voice_ui.golive_selected_source.is_none() {
                            s.discord.voice_ui.golive_selected_source = first;
                        }
                    } else if let Some(msg) = rep.message {
                        s.discord.voice_ui.golive_error = Some(msg);
                    }
                }
            },
        );
    }

    pub fn start_discord_golive(&mut self) {
        let Some(source_id) = self.discord.voice_ui.golive_selected_source.clone() else {
            self.notice = Some("Pick a screen or window to share".into());
            return;
        };
        let height = self.discord.voice_ui.golive_height;
        let fps = self.discord.voice_ui.golive_fps;
        let sound = self.discord.voice_ui.golive_sound;
        if self.status != HostStatus::Connected {
            let title = self
                .discord
                .voice_ui
                .golive_sources
                .iter()
                .find(|src| src.id == source_id)
                .map(|src| src.title.clone())
                .unwrap_or_else(|| "Screen".into());
            self.discord.voice_ui.golive_state = "live".into();
            self.discord.voice_ui.golive_title = Some(title);
            self.discord.voice_ui.golive_stats = Some(DiscordGoLiveStatsEvent {
                width: if height == 720 { 1280 } else { 1920 },
                height: if height == 0 { 1440 } else { height },
                fps: fps as f64,
                bitrate: 6200.0,
                max: Some(8_000_000.0),
                codec: Some("h265".into()),
                sound: if sound {
                    Some("Game audio".into())
                } else {
                    None
                },
            });
            self.discord.voice_ui.panel = VoicePanel::None;
            return;
        }
        self.discord.voice_ui.golive_state = "connecting".into();
        self.discord.voice_ui.panel = VoicePanel::None;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_GOLIVE,
            json!({
                "action": "start",
                "source": source_id,
                "height": height,
                "fps": fps,
                "sound": sound,
            }),
            |s, res: Result<ActionResult, String>| {
                if let Ok(rep) = res
                    && !rep.ok
                {
                    s.discord.voice_ui.golive_state = "off".into();
                    s.notice = rep
                        .message
                        .or_else(|| Some("Couldn’t start screen sharing. Try again.".into()));
                }
            },
        );
    }

    pub fn stop_discord_golive(&mut self) {
        self.stop_own_stream_frames();
        self.discord.voice_ui.golive_state = "off".into();
        self.discord.voice_ui.golive_title = None;
        self.discord.voice_ui.golive_stats = None;
        self.discord.voice_ui.golive_viewers.clear();
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_GOLIVE,
            json!({ "action": "stop" }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn toggle_discord_camera(&mut self) {
        let next = !self.discord.voice_ui.camera_on;
        self.discord.voice_ui.camera_on = next;
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_CAMERA,
            if next {
                json!({ "action": "start", "width": 1280, "height": 720, "fps": 30 })
            } else {
                json!({ "action": "stop" })
            },
            |s, res: Result<ActionResult, String>| {
                if let Ok(rep) = res
                    && !rep.ok
                {
                    s.discord.voice_ui.camera_on = false;
                    s.notice = rep.message;
                }
            },
        );
    }

    pub fn load_discord_soundboard(&mut self) {
        if self.status != HostStatus::Connected {
            return;
        }
        self.discord.voice_ui.soundboard_loading = true;
        let gid = self
            .discord
            .voice
            .guild_id
            .clone()
            .or_else(|| self.discord.active_guild_id.clone());
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SOUNDBOARD,
            json!({ "action": "list", "guildId": gid }),
            |s, res: Result<DiscordSoundboardReply, String>| {
                s.discord.voice_ui.soundboard_loading = false;
                match res {
                    Ok(rep) if rep.ok => {
                        s.discord.voice_ui.soundboard_defaults = rep.defaults;
                        s.discord.voice_ui.soundboard_guild = rep.guild;
                        s.discord.voice_ui.soundboard_guilds = rep
                            .guilds
                            .into_iter()
                            .filter(|g| !g.items.is_empty())
                            .collect();
                        s.discord.voice_ui.soundboard_error = None;
                    }
                    Ok(rep) => {
                        s.discord.voice_ui.soundboard_error = rep.message.or_else(|| {
                            Some("Couldn’t load sounds. Reopen the soundboard to try again.".into())
                        });
                    }
                    Err(_) => {
                        s.discord.voice_ui.soundboard_error = Some(
                            "Couldn’t load sounds. Reopen the soundboard to try again.".into(),
                        );
                    }
                }
            },
        );
    }

    pub fn play_discord_sound(&mut self, sound: &DiscordSoundItem) {
        let Some(cid) = self.discord.voice.channel_id.clone() else {
            self.notice = Some("Join a voice channel to play soundboard clips".into());
            return;
        };
        if self.status != HostStatus::Connected {
            self.notice = Some(format!("Played sound: {}", sound.name));
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SOUNDBOARD,
            json!({
                "action": "play",
                "channelId": cid,
                "soundId": sound.sound_id,
                "guildId": sound.guild_id,
                "emojiId": sound.emoji_id,
                "emojiName": sound.emoji_name,
                "volume": sound.volume.clamp(0.0, 1.0),
            }),
            |s, res: Result<ActionResult, String>| {
                if let Ok(rep) = res
                    && !rep.ok
                    && let Some(msg) = rep.message
                {
                    s.notice = Some(msg);
                }
            },
        );
    }

    pub fn load_discord_audio(&mut self) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_AUDIO,
            json!({}),
            |s, res: Result<DiscordAudioReply, String>| {
                if let Ok(rep) = res {
                    s.discord.voice_ui.audio = Some(rep);
                }
            },
        );
    }

    pub fn set_discord_audio(&mut self, payload: serde_json::Value) {
        if let Some(ref mut a) = self.discord.voice_ui.audio {
            if let Some(v) = payload.get("input").and_then(|v| v.as_str()) {
                a.input = Some(v.to_string());
            }
            if let Some(v) = payload.get("output").and_then(|v| v.as_str()) {
                a.output = Some(v.to_string());
            }
            if let Some(v) = payload.get("inputVolume").and_then(|v| v.as_f64()) {
                a.input_volume = v;
            }
            if let Some(v) = payload.get("outputVolume").and_then(|v| v.as_f64()) {
                a.output_volume = v;
            }
            if let Some(v) = payload.get("soundboardVolume").and_then(|v| v.as_f64()) {
                a.soundboard_volume = v;
            }
            if let Some(v) = payload.get("soundboardMuted").and_then(|v| v.as_bool()) {
                a.soundboard_muted = v;
            }
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_AUDIO,
            payload,
            |s, res: Result<DiscordAudioReply, String>| {
                if let Ok(rep) = res {
                    s.discord.voice_ui.audio = Some(rep);
                }
            },
        );
    }

    pub fn set_discord_user_mix(
        &mut self,
        user_id: &str,
        volume: Option<f32>,
        muted: Option<bool>,
        stream_muted: Option<bool>,
    ) {
        let mix = self
            .discord
            .voice_ui
            .user_mix
            .entry(user_id.to_string())
            .or_default();
        if let Some(v) = volume {
            mix.volume = v.clamp(0.0, 200.0);
        }
        if let Some(m) = muted {
            mix.muted = m;
        }
        if let Some(sm) = stream_muted {
            mix.stream_muted = sm;
        }
        let cur_vol = mix.volume;
        let cur_muted = mix.muted;
        let is_stream = stream_muted.is_some();
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_VOICE,
            json!({
                "action": "user",
                "userId": user_id,
                "volume": cur_vol,
                "muted": if is_stream { stream_muted.unwrap_or(false) } else { cur_muted },
                "stream": is_stream,
            }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn forget_discord_my_voice(&mut self) {
        self.discord.voice_ui.my_voice_learned = false;
        self.discord.settings_ext.client.my_voice_learned = Some(false);
        self.discord.settings_ext.client.only_my_voice = false;
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_MY_VOICE,
            json!({ "action": "forget" }),
            |s, res: Result<DiscordMyVoiceReply, String>| {
                if let Ok(rep) = res {
                    s.discord.voice_ui.my_voice_learned = rep.learned;
                    s.discord.settings_ext.client.my_voice_learned = Some(rep.learned);
                    if !rep.learned {
                        s.discord.settings_ext.client.only_my_voice = false;
                    }
                }
            },
        );
    }

    pub fn handle_discord_video_event(&mut self, ev: DiscordVideoEvent) {
        let key = (ev.source.clone(), ev.user_id.clone());
        let watched = ev.source == "stream"
            && self.discord.voice_ui.watching_stream.as_deref() == Some(ev.user_id.as_str());
        if ev.active {
            self.discord.voice_ui.active_video_feeds.insert(key);
            if watched {
                let phase = stream_phase_after(
                    &self.discord.voice_ui.stream_phase,
                    StreamChange::Connected,
                );
                self.discord.voice_ui.stream_phase = phase;
            }
            return;
        }
        self.discord.voice_ui.active_video_feeds.remove(&key);
        if !watched {
            self.discord.voice_ui.decoders.remove(&key);
            self.video_router.remove(&key);
            return;
        }
        let change = match ev.message.as_deref() {
            Some(why) => StreamChange::Failed(why),
            None => StreamChange::Connecting,
        };
        let phase = stream_phase_after(&self.discord.voice_ui.stream_phase, change);
        self.discord.voice_ui.stream_phase = phase;
    }

    pub fn handle_discord_video_frame(&mut self, frame: DiscordVideoFrame) {
        let key = (frame.source.clone(), frame.user_id.clone());
        let handle = match self.discord.voice_ui.decoders.get(&key) {
            Some(existing)
                if !frame.codec.is_empty() && existing.snapshot_stats().codec != frame.codec =>
            {
                let next = VideoStreamHandle::spawn(&frame.codec);
                self.discord
                    .voice_ui
                    .decoders
                    .insert(key.clone(), next.clone());
                next
            }
            Some(existing) => existing.clone(),
            None => {
                let next = VideoStreamHandle::spawn(&frame.codec);
                self.discord
                    .voice_ui
                    .decoders
                    .insert(key.clone(), next.clone());
                next
            }
        };
        self.video_router.register(key.clone(), handle.clone());
        if frame.source == "stream"
            && self.discord.voice_ui.watching_stream.as_deref() == Some(frame.user_id.as_str())
        {
            let phase =
                stream_phase_after(&self.discord.voice_ui.stream_phase, StreamChange::Frame);
            self.discord.voice_ui.stream_phase = phase;
        }
        handle.push(VideoPacket {
            data: frame.data,
            timestamp_ms: frame.timestamp,
            keyframe: frame.keyframe,
            flip: frame.flip,
            codec: frame.codec,
        });
    }

    pub fn handle_discord_golive_state(&mut self, ev: DiscordGoLiveStateEvent) {
        self.discord.voice_ui.golive_state = ev.state;
        match self.discord.voice_ui.golive_state.as_str() {
            "live" => self.want_own_stream_frames(self.discord.voice_ui.golive_preview_shown),
            "off" | "disconnected" => self.want_own_stream_frames(false),
            _ => {}
        }
        self.discord.voice_ui.golive_title = ev.title;
        if let Some(msg) = ev.message {
            self.notice = Some(msg);
        }
    }

    pub fn handle_discord_golive_stats(&mut self, ev: DiscordGoLiveStatsEvent) {
        self.discord.voice_ui.golive_stats = Some(ev);
    }

    pub fn handle_discord_golive_viewers(&mut self, ids: Vec<String>) {
        self.discord.voice_ui.golive_viewers = ids;
    }

    pub fn toggle_voice_chat(&mut self) {
        self.discord.voice_ui.show_voice_chat = !self.discord.voice_ui.show_voice_chat;
        if self.discord.voice_ui.show_voice_chat
            && let Some(cid) = self.discord.active_channel_id.clone()
            && !self.discord.chat.messages_by_channel.contains_key(&cid)
        {
            self.load_discord_messages(&cid, None);
        }
    }

    pub fn set_user_soundboard_mute(&mut self, user_id: &str, muted: bool) {
        let entry = self
            .discord
            .voice_ui
            .user_mix
            .entry(user_id.to_string())
            .or_default();
        entry.soundboard_muted = muted;
    }

    pub fn open_active_voice_channel(&mut self) {
        let gid = self.discord.voice.guild_id.clone();
        let cid = self.discord.voice.channel_id.clone();
        self.switch_room(crate::state::Room::Discord);
        if let Some(cid) = cid {
            if let Some(gid) = gid {
                self.open_discord_guild(&gid);
                self.open_discord_channel(&cid);
            } else {
                self.open_discord_dm(&cid);
            }
        }
    }

    pub fn pick_golive_source(&mut self, source: GoLiveSource) {
        self.discord.voice_ui.golive_selected_source = Some(source.id.clone());
        self.discord.voice_ui.golive_preview_thumb = source.thumb.clone();
        let src_id = source.id.clone();
        self.discord.voice_ui.golive_step_chosen = Some(source);
        self.discord.voice_ui.golive_error = None;
        if self.status == HostStatus::Connected {
            #[cfg(windows)]
            self.call_host_async(
                METHOD_DISCORD_GOLIVE,
                json!({ "action": "preview", "source": src_id, "width": 960 }),
                |s, res: Result<DiscordGoLiveReply, String>| {
                    if let Ok(rep) = res
                        && rep.ok
                        && rep.thumb.is_some()
                    {
                        s.discord.voice_ui.golive_preview_thumb = rep.thumb;
                    }
                },
            );
        }
    }

    pub fn load_discord_call_songs(&mut self) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_CALL_SONGS,
            json!({}),
            |s, res: Result<DiscordCallSongsReply, String>| {
                if let Ok(rep) = res {
                    s.discord.voice_ui.call_songs = rep
                        .songs
                        .into_iter()
                        .filter(|song| song.rich.is_some() || song.paused)
                        .collect();
                }
            },
        );
    }

    pub fn handle_discord_call_event(&mut self, ev: DiscordCallEvent) {
        if ev.ringing {
            self.discord.voice_ui.ringing_channel_id = Some(ev.channel_id);
        } else if self.discord.voice_ui.ringing_channel_id.as_deref()
            == Some(ev.channel_id.as_str())
        {
            self.discord.voice_ui.ringing_channel_id = None;
        }
    }

    pub fn handle_discord_call_song(&mut self, song: DiscordCallSong) {
        let keep = song.rich.is_some() || song.paused;
        self.discord
            .voice_ui
            .call_songs
            .retain(|x| x.user_id != song.user_id);
        if keep {
            self.discord.voice_ui.call_songs.push(song);
        }
    }

    pub fn handle_discord_camera_event(&mut self, cam_state: &str) {
        self.discord.voice_ui.camera_on = matches!(cam_state, "live" | "connecting");
        if cam_state == "live" {
            self.play_discord_ui_sound("camera_on", false);
        } else if cam_state == "off" {
            self.play_discord_ui_sound("camera_off", false);
        }
    }

    pub fn decline_discord_call(&mut self, channel_id: &str) {
        if self.discord.voice_ui.ringing_channel_id.as_deref() == Some(channel_id) {
            self.discord.voice_ui.ringing_channel_id = None;
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_RING,
            json!({ "channelId": channel_id, "decline": true }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn set_discord_stage_state(
        &mut self,
        guild_id: &str,
        channel_id: &str,
        user_id: Option<&str>,
        suppress: Option<bool>,
        request_to_speak: Option<bool>,
    ) {
        if let Some(req) = request_to_speak {
            self.discord.voice_ui.stage_requested = req;
        }
        self.discord.voice_ui.stage_error = None;
        if self.status != HostStatus::Connected {
            return;
        }
        let mut body = json!({
            "action": "stage",
            "guildId": guild_id,
            "channelId": channel_id,
        });
        if let Some(uid) = user_id {
            body["userId"] = json!(uid);
        }
        if let Some(sup) = suppress {
            body["suppress"] = json!(sup);
        }
        if let Some(req) = request_to_speak {
            body["requestToSpeak"] = json!(req);
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_VOICE,
            body,
            |s, res: Result<ActionResult, String>| {
                if let Ok(rep) = res
                    && !rep.ok
                {
                    s.discord.voice_ui.stage_error = rep
                        .message
                        .or_else(|| Some("Couldn’t update this stage. Try again.".into()));
                }
            },
        );
    }

    pub fn manage_discord_stage(&mut self, action: &str, channel_id: &str, topic: Option<String>) {
        self.discord.voice_ui.stage_error = None;
        self.discord.voice_ui.stage_end_confirm = false;
        if self.status != HostStatus::Connected {
            self.discord.voice_ui.stage_editing_mode = None;
            return;
        }
        let mut body = json!({ "action": action, "channelId": channel_id });
        if let Some(t) = topic {
            body["topic"] = json!(t);
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_VOICE,
            body,
            |s, res: Result<ActionResult, String>| match res {
                Ok(rep) if rep.ok => {
                    s.discord.voice_ui.stage_editing_mode = None;
                }
                Ok(rep) => {
                    s.discord.voice_ui.stage_error = rep
                        .message
                        .or_else(|| Some("Couldn’t update this stage. Try again.".into()));
                }
                Err(_) => {
                    s.discord.voice_ui.stage_error =
                        Some("Couldn’t update this stage. Try again.".into());
                }
            },
        );
    }

    pub fn voice_duration_label(&self) -> Option<String> {
        let since = self.discord.voice_ui.voice_connected_since?;
        let total = since.elapsed().as_secs();
        let h = total / 3600;
        let m = (total / 60) % 60;
        let s = total % 60;
        if h > 0 {
            Some(format!("{h}:{m:02}:{s:02}"))
        } else {
            Some(format!("{m}:{s:02}"))
        }
    }

    pub fn has_visible_speaking_surface(&self) -> bool {
        let in_call = !self.discord.voice.state.is_empty() && self.discord.voice.state != "off";
        if self.room != Room::Discord {
            return in_call;
        }
        if in_call {
            return true;
        }
        if let Some(ref gid) = self.discord.active_guild_id {
            return self
                .discord
                .channels_by_guild
                .get(gid)
                .is_some_and(|chans| {
                    chans
                        .channels
                        .iter()
                        .any(|ch| ch.members.as_ref().is_some_and(|m| !m.is_empty()))
                });
        }
        self.discord
            .home
            .dms
            .iter()
            .any(|dm| dm.call.as_ref().is_some_and(|c| !c.is_empty()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Room;
    use exo_rpc::{DiscordChannel, DiscordChannels, DiscordVoiceMember};

    #[test]
    fn a_watch_asked_for_shows_one_stage_from_the_press_to_the_first_frame() {
        let asked = stream_phase_after(&StreamPhase::Off, StreamChange::Asked);
        assert_eq!(asked, StreamPhase::Asking);
        let opening = stream_phase_after(&asked, StreamChange::Connecting);
        assert_eq!(opening, StreamPhase::Connecting);
        let connected = stream_phase_after(&opening, StreamChange::Connected);
        assert_eq!(connected, StreamPhase::Playing);
        assert_eq!(
            stream_phase_after(&opening, StreamChange::Frame),
            StreamPhase::Playing
        );
    }

    #[test]
    fn a_drop_between_watch_attempts_keeps_the_stage_connecting() {
        assert_eq!(
            stream_phase_after(&StreamPhase::Playing, StreamChange::Connecting),
            StreamPhase::Connecting
        );
        assert_eq!(
            stream_phase_after(&StreamPhase::Connecting, StreamChange::Connecting),
            StreamPhase::Connecting
        );
    }

    #[test]
    fn a_stream_discord_closed_leaves_its_reason_and_try_again_asks_again() {
        let why = "Discord closed this stream. Try again.";
        let failed = stream_phase_after(&StreamPhase::Playing, StreamChange::Failed(why));
        assert_eq!(failed, StreamPhase::Failed(why.into()));
        assert_eq!(
            stream_phase_after(&failed, StreamChange::Asked),
            StreamPhase::Asking
        );
    }

    #[test]
    fn what_arrives_after_a_stop_changes_nothing() {
        assert_eq!(
            stream_phase_after(&StreamPhase::Off, StreamChange::Frame),
            StreamPhase::Off
        );
        assert_eq!(
            stream_phase_after(&StreamPhase::Off, StreamChange::Connected),
            StreamPhase::Off
        );
        assert_eq!(
            stream_phase_after(&StreamPhase::Playing, StreamChange::Stopped),
            StreamPhase::Off
        );
    }

    #[test]
    fn the_watched_streams_events_walk_one_stage_and_a_stop_clears_it() {
        let mut s = AppState::default();
        s.discord.voice_ui.watching_stream = Some("u1".into());
        s.discord.voice_ui.stream_phase = StreamPhase::Asking;
        let event = |active: bool, message: Option<&str>| DiscordVideoEvent {
            source: "stream".into(),
            user_id: "u1".into(),
            active,
            state: None,
            message: message.map(str::to_string),
        };
        s.handle_discord_video_event(event(true, None));
        assert_eq!(s.discord.voice_ui.stream_phase, StreamPhase::Playing);
        s.handle_discord_video_event(event(false, None));
        assert_eq!(s.discord.voice_ui.stream_phase, StreamPhase::Connecting);
        assert_eq!(s.discord.voice_ui.watching_stream.as_deref(), Some("u1"));
        s.handle_discord_video_event(event(false, Some("Discord closed this stream. Try again.")));
        assert_eq!(
            s.discord.voice_ui.stream_phase,
            StreamPhase::Failed("Discord closed this stream. Try again.".into())
        );
        s.stop_watching_discord_stream();
        assert_eq!(s.discord.voice_ui.stream_phase, StreamPhase::Off);
        assert!(s.discord.voice_ui.watching_stream.is_none());
        s.handle_discord_video_event(event(true, None));
        assert_eq!(s.discord.voice_ui.stream_phase, StreamPhase::Off);
    }

    #[test]
    fn joining_a_voice_channel_opens_the_call_not_its_text_chat() {
        assert!(!DiscordVoiceUiState::empty().show_voice_chat);
    }

    #[test]
    fn has_visible_speaking_surface_gates_off_room_rebuilds() {
        let mut s = AppState::default();
        s.room = Room::Library;
        s.discord.voice.state = "off".into();
        assert!(!s.has_visible_speaking_surface());

        s.discord.voice.state = "connected".into();
        assert!(s.has_visible_speaking_surface());

        s.discord.voice.state = "off".into();
        s.discord.active_guild_id = None;
        s.discord.home.dms.clear();
        s.room = Room::Discord;
        assert!(!s.has_visible_speaking_surface());

        s.discord.active_guild_id = Some("g1".into());
        s.discord.channels_by_guild.insert(
            "g1".into(),
            DiscordChannels {
                channels: vec![DiscordChannel {
                    id: "v1".into(),
                    name: "Lobby".into(),
                    kind: "voice".into(),
                    channel_type: 2,
                    members: Some(vec![DiscordVoiceMember {
                        id: "u1".into(),
                        name: "Nova".into(),
                        ..Default::default()
                    }]),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        assert!(s.has_visible_speaking_surface());
    }
}
