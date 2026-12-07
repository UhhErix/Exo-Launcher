use crate::discord::{avatar_box, status_color, status_label};
use crate::discord_state::DiscordSettingsPage;
use crate::discord_threads::{
    dc_finish_modal, dc_modal_footer, dc_modal_header_bar, dc_modal_size,
};
use crate::settings_shell::{
    Choice, Group, Level, SearchHit, SetRow, chips, choice_row, choice_values, controls, group,
    header_button, level_row, row_block, row_note, rows_of, search_field, search_hits, set_btn,
    set_danger_btn, set_primary_btn, settings_card, stack, step_row, text_field, toggle_row,
    value_row,
};
use crate::state::{AppState, HostStatus, InputMode, Room};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    BG, Btn, Chip, ExoScrollBar, FG, Ground, MOTION_IN, MOTION_OUT, Material, PAGE_X, PRIMARY_FG,
    RADIUS_COVER, RADIUS_PILL, SETTINGS_ROW_PAD_X, SETTINGS_ROW_PAD_Y, SelectMenuSpec,
    SelectOption, SelectTrigger, TOP_BAR_H, TRANSPARENT, bad, close_group, fg_secondary, good,
    hairline, hover_fill, icon_bell, icon_chat, icon_check, icon_close, icon_edit, icon_keyboard,
    icon_link, icon_mic, icon_shield, icon_user, material, modal_card_transition, modal_host,
    pressed_fill, scaled, scrim_fill, select_menu_layers, select_trigger, selected_fill,
    selected_fill_raised, switch_pill_keyed, type_body, type_control, type_detail, type_label,
    type_menu, type_title, warn,
};
use exo_rpc::{
    ActionResult, DiscordAccount, DiscordAccountConnection, DiscordAccountReply,
    DiscordAccountSettings, DiscordAuthorizedApp, DiscordClientSettings, DiscordColorsReply,
    DiscordCustomStatus, DiscordFontReply, DiscordKeybind, DiscordMicLevel, DiscordMicMonitorReply,
    DiscordServerTagOption, DiscordSession, DiscordUserSettingsReply, LauncherSettings,
    METHOD_DISCORD_ACCOUNT, METHOD_DISCORD_CLIENT_SETTINGS, METHOD_DISCORD_COLORS,
    METHOD_DISCORD_FONT, METHOD_DISCORD_MIC_MONITOR, METHOD_DISCORD_MIC_TEST,
    METHOD_DISCORD_SET_STATUS, METHOD_DISCORD_SOUND, METHOD_DISCORD_USER_SETTINGS,
    METHOD_SETTINGS_SET,
};
use rune::{Align, Color, El, Live, TextEdit, Tx, col, edit_access, el, row, text, text_input};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub const KEYBIND_ACTIONS: [(&str, &str); 7] = [
    ("PUSH_TO_TALK", "Push to talk"),
    ("PUSH_TO_MUTE", "Push to mute"),
    ("TOGGLE_MUTE", "Toggle mute"),
    ("TOGGLE_DEAFEN", "Toggle deafen"),
    ("TOGGLE_VOICE_MODE", "Toggle voice activity mode"),
    ("TOGGLE_STREAMER_MODE", "Toggle Streamer Mode"),
    ("DISCONNECT_FROM_VOICE", "Disconnect from voice"),
];

pub const CALL_SOUNDS: [(&str, &str); 13] = [
    ("call_ringing", "Incoming ring"),
    ("call_calling", "Outgoing ring"),
    ("mute", "Mute"),
    ("unmute", "Unmute"),
    ("deafen", "Deafen"),
    ("undeafen", "Undeafen"),
    ("camera_on", "Camera on"),
    ("camera_off", "Camera off"),
    ("ptt_start", "Push to talk on"),
    ("ptt_stop", "Push to talk off"),
    ("user_join", "Someone joins"),
    ("user_leave", "Someone leaves"),
    ("disconnect", "Disconnected"),
];

pub const CLEAR_AFTER_OPTIONS: [(Option<i64>, &str); 5] = [
    (Some(86_400_000), "24 hours"),
    (Some(14_400_000), "4 hours"),
    (Some(3_600_000), "1 hour"),
    (Some(1_800_000), "30 minutes"),
    (None, "Don’t clear"),
];

pub fn key_name(vk: u32) -> String {
    if (48..=57).contains(&vk) || (65..=90).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    if (96..=105).contains(&vk) {
        return format!("Numpad {}", vk - 96);
    }
    if (112..=135).contains(&vk) {
        return format!("F{}", vk - 111);
    }
    match vk {
        4 => "Mouse 3",
        5 => "Mouse 4",
        6 => "Mouse 5",
        8 => "Backspace",
        9 => "Tab",
        13 => "Enter",
        16 => "Shift",
        17 => "Ctrl",
        18 => "Alt",
        19 => "Pause",
        20 => "Caps lock",
        27 => "Esc",
        32 => "Space",
        33 => "Page up",
        34 => "Page down",
        35 => "End",
        36 => "Home",
        37 => "Left",
        38 => "Up",
        39 => "Right",
        40 => "Down",
        45 => "Insert",
        46 => "Delete",
        91 | 92 => "Win",
        106 => "Numpad *",
        107 => "Numpad +",
        109 => "Numpad -",
        110 => "Numpad .",
        111 => "Numpad /",
        144 => "Num lock",
        145 => "Scroll lock",
        186 => ";",
        187 => "=",
        188 => ",",
        189 => "-",
        190 => ".",
        191 => "/",
        192 => "`",
        219 => "[",
        220 => "\\",
        221 => "]",
        222 => "'",
        _ => return format!("Key {vk}"),
    }
    .to_string()
}

pub fn keybind_label(keys: &[u32]) -> String {
    if keys.is_empty() {
        return "No keys".into();
    }
    let order = |k: u32| match k {
        17 => 0,
        16 => 1,
        18 => 2,
        91 | 92 => 3,
        _ => 4,
    };
    let mut sorted = keys.to_vec();
    sorted.sort_by_key(|&k| order(k));
    sorted
        .into_iter()
        .map(key_name)
        .collect::<Vec<_>>()
        .join(" + ")
}

pub fn discord_font_family(id: i32) -> Option<&'static str> {
    match id {
        3 => Some("sakura"),
        4 => Some("jellybean"),
        6 => Some("modern"),
        7 => Some("medieval"),
        8 => Some("bit"),
        10 => Some("vampyre"),
        12 => Some("tempo"),
        13 => Some("monkey"),
        14 => Some("mainframe"),
        15 => Some("headbang"),
        16 => Some("journal"),
        _ => None,
    }
}

pub fn mic_advice(level: &DiscordMicLevel) -> Option<&'static str> {
    let heard = level.heard.as_ref()?;
    heard.speech_db?;
    if heard.clipping {
        Some("Clipping: turn its gain down")
    } else if heard.gated {
        Some("Gated before Exo: turn that gate off")
    } else if heard.quiet {
        Some("Quiet: turn its gain up")
    } else {
        None
    }
}

pub fn suppression_detail(stage: &str) -> Option<&'static str> {
    match stage {
        "mic" => Some("Microphone noise cleanup is already on"),
        "windows" => Some("Windows is cleaning your microphone"),
        "missing" => Some("Repair the install to restore voice cleanup"),
        "bypass" => Some("Switched to clean pass-through for this microphone"),
        _ => None,
    }
}

pub fn db_fill_ratio(db: f64) -> f32 {
    ((db + 100.0).clamp(0.0, 100.0) / 100.0) as f32
}

pub fn to_discord_volume_slider(volume: f64) -> f64 {
    if volume <= 0.0 {
        0.0
    } else if volume < 100.0 {
        (volume / 100.0).powf(1.0 / 2.8) * 100.0
    } else {
        (20.0 * (volume / 100.0).log10() / 6.0 + 1.0) * 100.0
    }
}

pub fn from_discord_volume_slider(at: f64) -> f64 {
    if at <= 0.0 {
        0.0
    } else if (at - 100.0).abs() < 1.0 {
        100.0
    } else if at < 100.0 {
        (at / 100.0).powf(2.8) * 100.0
    } else {
        10.0_f64.powf((at / 100.0 - 1.0) * 6.0 / 20.0) * 100.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeybindRecordTarget {
    PushToTalk,
    Existing(usize),
    New,
}

pub struct DiscordSettingsState {
    pub account: Option<DiscordAccount>,
    pub account_loading: bool,
    pub account_error: Option<String>,
    pub client: DiscordClientSettings,
    pub client_loaded: bool,
    pub client_error: Option<String>,
    pub user: DiscordAccountSettings,
    pub user_loaded: bool,
    pub sessions: Vec<DiscordSession>,
    pub sessions_loading: bool,
    pub devices_view: bool,
    pub apps: Vec<DiscordAuthorizedApp>,
    pub connections: Vec<DiscordAccountConnection>,
    pub apps_loaded: bool,
    pub server_tags: Vec<DiscordServerTagOption>,
    pub active_tag_guild: Option<String>,
    pub profile_name_input: TextEdit,
    pub profile_pronouns_input: TextEdit,
    pub profile_bio_input: TextEdit,
    pub profile_dirty: bool,
    pub custom_status_clear_ms: Option<i64>,
    pub mic_level: Option<DiscordMicLevel>,
    pub mic_test_active: bool,
    pub mic_test_renewed_at: Option<Instant>,
    pub mic_meter_width: f32,
    pub mic_meter_rect: Live<[f32; 4]>,
    pub mic_meter_fill: Live<Color>,
    pub mic_monitor_on: bool,
    pub mic_monitor_speakers_warn: bool,
    pub recording_keybind: Option<KeybindRecordTarget>,
    pub new_keybind_action: Option<String>,
    pub role_style: String,
    pub streamer_mode: bool,
    pub reduce_motion: bool,
    pub loaded_fonts: HashSet<String>,
    pub guild_colors: HashMap<String, DiscordColorsReply>,
    pub logout_confirm: bool,
    pub error_note: Option<String>,
    pub search: TextEdit,
    pub device_menu: Option<&'static str>,
    pub reveal: Option<String>,
}

impl DiscordSettingsState {
    pub fn empty() -> Self {
        Self {
            account: None,
            account_loading: false,
            account_error: None,
            client: DiscordClientSettings::default(),
            client_loaded: false,
            client_error: None,
            user: DiscordAccountSettings::default(),
            user_loaded: false,
            sessions: Vec::new(),
            sessions_loading: false,
            devices_view: false,
            apps: Vec::new(),
            connections: Vec::new(),
            apps_loaded: false,
            server_tags: Vec::new(),
            active_tag_guild: None,
            profile_name_input: TextEdit::default(),
            profile_pronouns_input: TextEdit::default(),
            profile_bio_input: TextEdit::default(),
            profile_dirty: false,
            custom_status_clear_ms: Some(86_400_000),
            mic_level: None,
            mic_test_active: false,
            mic_test_renewed_at: None,
            mic_meter_width: 0.0,
            mic_meter_rect: Live::new([0.0, 0.0, 0.0, 6.0]),
            mic_meter_fill: Live::new(fg_secondary()),
            mic_monitor_on: false,
            mic_monitor_speakers_warn: false,
            recording_keybind: None,
            new_keybind_action: None,
            role_style: "username".into(),
            streamer_mode: false,
            reduce_motion: false,
            loaded_fonts: HashSet::new(),
            guild_colors: HashMap::new(),
            logout_confirm: false,
            error_note: None,
            search: TextEdit::default(),
            device_menu: None,
            reveal: None,
        }
    }

    pub fn streamer_hides(&self) -> bool {
        self.streamer_mode
    }

    pub fn apply_user_settings_patch(&mut self, patch: &Value) {
        let Ok(mut current) = serde_json::to_value(&self.user) else {
            return;
        };
        if let (Some(dst), Some(src)) = (current.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
            if let Ok(updated) = serde_json::from_value::<DiscordAccountSettings>(current) {
                self.user = updated;
                self.user_loaded = true;
            }
        }
    }

    pub fn guild_member_color(&self, guild_id: &str, user_id: &str) -> Option<&str> {
        self.guild_colors
            .get(guild_id)
            .and_then(|c| c.colors.get(user_id))
            .and_then(|v| v.as_deref())
    }
}

pub(crate) fn discord_user_settings_payload(changes: Value) -> Value {
    json!({ "changes": changes })
}

impl AppState {
    pub fn load_discord_client_settings(&mut self) {
        if self.status != HostStatus::Connected {
            self.discord.settings_ext.client_loaded = true;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_CLIENT_SETTINGS,
            json!({}),
            |s, res: Result<DiscordClientSettings, String>| match res {
                Ok(cfg) => {
                    if let Some(h) = cfg.go_live_height {
                        s.discord.voice_ui.golive_height = h;
                    }
                    if let Some(fps) = cfg.go_live_fps {
                        s.discord.voice_ui.golive_fps = fps;
                    }
                    s.discord.settings_ext.client = cfg;
                    s.discord.settings_ext.client_loaded = true;
                    s.discord.settings_ext.client_error = None;
                    s.discord.voice_ui.my_voice_learned = s
                        .discord
                        .settings_ext
                        .client
                        .my_voice_learned
                        .unwrap_or(false);
                }
                Err(_) => {
                    s.discord.settings_ext.client_error =
                        Some("Couldn’t load settings. Reopen settings to try again.".into());
                }
            },
        );
    }

    pub fn save_discord_client_settings(&mut self, patch: Value) {
        if let Ok(mut cur) = serde_json::to_value(&self.discord.settings_ext.client)
            && let (Some(dst), Some(src)) = (cur.as_object_mut(), patch.as_object())
        {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
            if let Ok(next) = serde_json::from_value::<DiscordClientSettings>(cur) {
                self.discord.settings_ext.client = next;
            }
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_CLIENT_SETTINGS,
            patch,
            |s, res: Result<DiscordClientSettings, String>| match res {
                Ok(cfg) => {
                    if let Some(h) = cfg.go_live_height {
                        s.discord.voice_ui.golive_height = h;
                    }
                    if let Some(fps) = cfg.go_live_fps {
                        s.discord.voice_ui.golive_fps = fps;
                    }
                    s.discord.settings_ext.client = cfg;
                    s.discord.settings_ext.client_loaded = true;
                    s.discord.settings_ext.client_error = None;
                }
                Err(_) => {
                    s.discord.settings_ext.error_note =
                        Some("Couldn’t save that change. Try again.".into());
                }
            },
        );
    }

    pub fn load_discord_user_settings(&mut self) {
        if self.status != HostStatus::Connected {
            self.discord.settings_ext.user_loaded = true;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_USER_SETTINGS,
            json!({}),
            |s, res: Result<DiscordUserSettingsReply, String>| {
                if let Ok(rep) = res
                    && rep.ok
                    && let Some(vals) = rep.values
                {
                    s.discord.chat_compact = vals.message_display_compact;
                    s.discord.show_embeds = vals.render_embeds;
                    s.discord.developer_mode = vals.developer_mode;
                    s.discord.custom_status = vals
                        .custom_status
                        .as_ref()
                        .map(|c| c.text.clone())
                        .filter(|t| !t.is_empty());
                    s.discord.settings_ext.user = vals;
                    s.discord.settings_ext.user_loaded = true;
                }
            },
        );
    }

    pub fn save_discord_user_settings(&mut self, changes: Value) {
        self.discord
            .settings_ext
            .apply_user_settings_patch(&changes);
        self.discord.chat_compact = self.discord.settings_ext.user.message_display_compact;
        self.discord.show_embeds = self.discord.settings_ext.user.render_embeds;
        self.discord.developer_mode = self.discord.settings_ext.user.developer_mode;
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_USER_SETTINGS,
            discord_user_settings_payload(changes),
            |s, res: Result<DiscordUserSettingsReply, String>| {
                if let Ok(rep) = res {
                    if rep.ok {
                        if let Some(vals) = rep.values {
                            s.discord.chat_compact = vals.message_display_compact;
                            s.discord.show_embeds = vals.render_embeds;
                            s.discord.developer_mode = vals.developer_mode;
                            s.discord.settings_ext.user = vals;
                        }
                        s.discord.settings_ext.error_note = None;
                    } else if let Some(msg) = rep.message {
                        s.discord.settings_ext.error_note = Some(msg);
                    }
                }
            },
        );
    }

    pub fn load_discord_account(&mut self) {
        if self.status != HostStatus::Connected {
            return;
        }
        self.discord.settings_ext.account_loading = true;
        #[cfg(windows)]
        {
            self.call_host_async(
                METHOD_DISCORD_ACCOUNT,
                json!({ "action": "me" }),
                |s, res: Result<DiscordAccountReply, String>| {
                    s.discord.settings_ext.account_loading = false;
                    match res {
                        Ok(rep) if rep.ok => {
                            if let Some(me) = rep.me {
                                if !s.discord.settings_ext.profile_dirty {
                                    s.discord.settings_ext.profile_name_input = TextEdit::new(
                                        me.global_name.as_deref().unwrap_or_default(),
                                    );
                                    s.discord.settings_ext.profile_pronouns_input =
                                        TextEdit::new(&me.pronouns);
                                    s.discord.settings_ext.profile_bio_input =
                                        TextEdit::new(&me.bio);
                                }
                                let mut backfilled_avatar: Option<String> = None;
                                if let Some(ref mut home_me) = s.discord.home.me
                                    && home_me
                                        .avatar
                                        .as_deref()
                                        .map(str::trim)
                                        .is_none_or(str::is_empty)
                                    && let Some(av) = me
                                        .avatar
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|u| !u.is_empty())
                                {
                                    let resolved = if av.starts_with("https://") {
                                        Some(av.to_string())
                                    } else if !me.id.is_empty() {
                                        Some(format!(
                                            "https://cdn.discordapp.com/avatars/{}/{av}.webp?size=256&quality=lossless",
                                            me.id
                                        ))
                                    } else {
                                        None
                                    };
                                    if let Some(url) = resolved {
                                        home_me.avatar = Some(url.clone());
                                        backfilled_avatar = Some(url);
                                    }
                                }
                                if let Some(ref url) = backfilled_avatar {
                                    s.clear_discord_image_failure(url);
                                }
                                s.discord.settings_ext.account = Some(me);
                                s.discord.settings_ext.account_error = None;
                            }
                        }
                        Ok(rep) => {
                            s.discord.settings_ext.account_error = rep.message.or_else(|| {
                                Some(
                                    "Couldn’t load your account. Reopen settings to try again."
                                        .into(),
                                )
                            });
                        }
                        Err(_) => {
                            s.discord.settings_ext.account_error = Some(
                                "Couldn’t load your account. Reopen settings to try again.".into(),
                            );
                        }
                    }
                },
            );
            self.call_host_async(
                METHOD_DISCORD_ACCOUNT,
                json!({ "action": "tags" }),
                |s, res: Result<DiscordAccountReply, String>| {
                    if let Ok(rep) = res
                        && rep.ok
                    {
                        s.discord.settings_ext.active_tag_guild = rep.mine;
                        s.discord.settings_ext.server_tags = rep.servers;
                    }
                },
            );
        }
    }

    pub fn load_discord_sessions(&mut self) {
        self.discord.settings_ext.devices_view = true;
        if self.status != HostStatus::Connected {
            return;
        }
        self.discord.settings_ext.sessions_loading = true;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ACCOUNT,
            json!({ "action": "sessions" }),
            |s, res: Result<DiscordAccountReply, String>| {
                s.discord.settings_ext.sessions_loading = false;
                if let Ok(rep) = res
                    && rep.ok
                    && let Some(data) = rep.data
                    && let Ok(list) = serde_json::from_value::<Vec<DiscordSession>>(data)
                {
                    s.discord.settings_ext.sessions = list;
                }
            },
        );
    }

    pub fn logout_discord_sessions(&mut self, hashes: Vec<String>) {
        if hashes.is_empty() {
            return;
        }
        self.discord
            .settings_ext
            .sessions
            .retain(|sess| !sess.id_hash.as_ref().is_some_and(|h| hashes.contains(h)));
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ACCOUNT,
            json!({ "action": "logoutSessions", "idHashes": hashes }),
            |s, res: Result<DiscordAccountReply, String>| {
                if let Ok(rep) = res {
                    if rep.ok {
                        s.load_discord_sessions();
                    } else if let Some(m) = rep.message {
                        s.discord.settings_ext.error_note = Some(m);
                    }
                }
            },
        );
    }

    pub fn load_discord_connected_apps(&mut self) {
        if self.status != HostStatus::Connected {
            self.discord.settings_ext.apps_loaded = true;
            return;
        }
        #[cfg(windows)]
        {
            self.call_host_async(
                METHOD_DISCORD_ACCOUNT,
                json!({ "action": "connections" }),
                |s, res: Result<DiscordAccountReply, String>| {
                    s.discord.settings_ext.apps_loaded = true;
                    if let Ok(rep) = res
                        && rep.ok
                        && let Some(data) = rep.data
                        && let Ok(list) =
                            serde_json::from_value::<Vec<DiscordAccountConnection>>(data)
                    {
                        s.discord.settings_ext.connections = list;
                    }
                },
            );
            self.call_host_async(
                METHOD_DISCORD_ACCOUNT,
                json!({ "action": "apps" }),
                |s, res: Result<DiscordAccountReply, String>| {
                    s.discord.settings_ext.apps_loaded = true;
                    if let Ok(rep) = res
                        && rep.ok
                        && let Some(data) = rep.data
                        && let Ok(list) = serde_json::from_value::<Vec<DiscordAuthorizedApp>>(data)
                    {
                        s.discord.settings_ext.apps = list;
                    }
                },
            );
        }
    }

    pub fn deauthorize_discord_app(&mut self, id: &str) {
        self.discord.settings_ext.apps.retain(|a| a.id != id);
        if self.status != HostStatus::Connected {
            return;
        }
        let id = id.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ACCOUNT,
            json!({ "action": "deauthorize", "id": id }),
            |s, res: Result<DiscordAccountReply, String>| {
                if let Ok(rep) = res
                    && !rep.ok
                {
                    s.discord.settings_ext.error_note = rep.message;
                }
            },
        );
    }

    pub fn save_discord_profile(&mut self) {
        let name = self
            .discord
            .settings_ext
            .profile_name_input
            .text
            .trim()
            .to_string();
        let pronouns = self
            .discord
            .settings_ext
            .profile_pronouns_input
            .text
            .trim()
            .to_string();
        let bio = self
            .discord
            .settings_ext
            .profile_bio_input
            .text
            .trim()
            .to_string();
        self.discord.settings_ext.profile_dirty = false;
        if self.status != HostStatus::Connected {
            self.notice = Some("Profile saved".into());
            return;
        }
        #[cfg(windows)]
        {
            self.call_host_async(
                METHOD_DISCORD_ACCOUNT,
                json!({ "action": "name", "globalName": name }),
                |_s, _res: Result<DiscordAccountReply, String>| {},
            );
            self.call_host_async(
                METHOD_DISCORD_ACCOUNT,
                json!({
                    "action": "profile",
                    "bio": bio,
                    "pronouns": pronouns,
                }),
                |s, res: Result<DiscordAccountReply, String>| {
                    if let Ok(rep) = res {
                        if rep.ok {
                            s.notice = Some("Profile saved".into());
                            s.load_discord_account();
                        } else {
                            s.discord.settings_ext.error_note = rep.message;
                        }
                    }
                },
            );
        }
    }

    pub fn set_discord_server_tag(&mut self, guild_id: Option<String>) {
        self.discord.settings_ext.active_tag_guild = guild_id.clone();
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ACCOUNT,
            json!({ "action": "setTag", "guildId": guild_id }),
            |s, res: Result<DiscordAccountReply, String>| {
                if let Ok(rep) = res
                    && !rep.ok
                {
                    s.discord.settings_ext.error_note = rep.message;
                }
            },
        );
    }

    pub fn set_discord_mic_test(&mut self, on: bool) {
        if self.discord.settings_ext.mic_test_active == on {
            return;
        }
        self.discord.settings_ext.mic_test_active = on;
        self.discord.settings_ext.mic_test_renewed_at = on.then(Instant::now);
        if !on {
            self.discord.settings_ext.mic_level = None;
            self.discord
                .settings_ext
                .mic_meter_rect
                .set([0.0, 0.0, 0.0, 6.0]);
            self.discord.settings_ext.mic_meter_fill.set(fg_secondary());
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_MIC_TEST,
            json!({ "on": on }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn set_discord_mic_monitor(&mut self, on: bool) {
        self.discord.settings_ext.mic_monitor_on = on;
        if !on {
            self.discord.settings_ext.mic_monitor_speakers_warn = false;
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_MIC_MONITOR,
            json!({ "on": on }),
            |s, res: Result<DiscordMicMonitorReply, String>| {
                if let Ok(rep) = res {
                    s.discord.settings_ext.mic_monitor_on = rep.on;
                    s.discord.settings_ext.mic_monitor_speakers_warn = rep.on && !rep.on_head;
                }
            },
        );
    }

    pub fn play_discord_ui_sound(&mut self, name: &str, preview: bool) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SOUND,
            json!({ "name": name, "preview": preview }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn set_discord_streamer_mode(&mut self, on: bool) {
        self.discord.settings_ext.streamer_mode = on;
        self.save_discord_client_settings(json!({
            "streamerQuiet": on,
            "streamerSilent": on,
        }));
    }

    pub fn set_discord_role_style(&mut self, style: &str) {
        let normalized = match style {
            "dot" => "dot",
            "hidden" => "hidden",
            _ => "username",
        };
        self.discord.settings_ext.role_style = normalized.to_string();
        self.settings
            .ui_prefs
            .insert("exo.discordRoleStyle".into(), json!(normalized));
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_SETTINGS_SET,
            json!({ "uiPrefs": { "exo.discordRoleStyle": normalized } }),
            |s, res: Result<LauncherSettings, String>| {
                if let Ok(set) = res {
                    s.apply_settings(set);
                }
            },
        );
    }

    pub fn set_discord_reduce_motion(&mut self, on: bool) {
        self.discord.settings_ext.reduce_motion = on;
        self.settings
            .ui_prefs
            .insert("exo.discordReduceMotion".into(), json!(on));
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_SETTINGS_SET,
            json!({ "uiPrefs": { "exo.discordReduceMotion": on } }),
            |s, res: Result<LauncherSettings, String>| {
                if let Ok(set) = res {
                    s.apply_settings(set);
                }
            },
        );
    }

    pub fn load_discord_guild_colors(&mut self, guild_id: &str) {
        if self.status != HostStatus::Connected {
            return;
        }
        let gid = guild_id.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_COLORS,
            json!({ "guildId": gid }),
            move |s, res: Result<DiscordColorsReply, String>| {
                if let Ok(rep) = res {
                    s.discord.settings_ext.guild_colors.insert(gid, rep);
                }
            },
        );
    }

    pub fn load_discord_font(&mut self, family: &str) {
        if self.discord.settings_ext.loaded_fonts.contains(family) {
            return;
        }
        self.discord
            .settings_ext
            .loaded_fonts
            .insert(family.to_string());
        if self.status != HostStatus::Connected {
            return;
        }
        let fam = family.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_FONT,
            json!({ "family": fam }),
            |_s, _res: Result<DiscordFontReply, String>| {},
        );
    }

    pub fn handle_discord_mic_level(&mut self, level: DiscordMicLevel) -> bool {
        let visible = self.room == Room::Discord
            && self.discord.settings_open
            && self.discord.settings_page == DiscordSettingsPage::Voice;
        if !visible {
            if self.discord.settings_ext.mic_test_active {
                self.set_discord_mic_test(false);
                self.set_discord_mic_monitor(false);
            }
            self.discord.settings_ext.mic_level = Some(level);
            return false;
        }
        if self.status == HostStatus::Connected
            && self.discord.settings_ext.mic_test_active
            && self
                .discord
                .settings_ext
                .mic_test_renewed_at
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.discord.settings_ext.mic_test_renewed_at = Some(Instant::now());
            #[cfg(windows)]
            self.call_host_async(
                METHOD_DISCORD_MIC_TEST,
                json!({ "on": true }),
                |_s, _res: Result<ActionResult, String>| {},
            );
        }
        let fill = db_fill_ratio(level.after).clamp(0.0, 1.0);
        let track_w = self.discord.settings_ext.mic_meter_width;
        if track_w > 0.0 {
            self.discord.settings_ext.mic_meter_rect.set([
                0.0,
                0.0,
                (track_w * fill).clamp(0.0, track_w),
                6.0,
            ]);
        }
        self.discord
            .settings_ext
            .mic_meter_fill
            .set(if level.voiced { good() } else { fg_secondary() });
        let prev_text = self.discord.settings_ext.mic_level.as_ref().map(|p| {
            (
                p.after.clamp(-100.0, 0.0).round() as i32,
                p.voiced,
                mic_advice(p),
                suppression_detail(&p.stages.suppression),
            )
        });
        let next_text = Some((
            level.after.clamp(-100.0, 0.0).round() as i32,
            level.voiced,
            mic_advice(&level),
            suppression_detail(&level.stages.suppression),
        ));
        self.discord.settings_ext.mic_level = Some(level);
        prev_text != next_text
    }

    pub fn handle_discord_keybind(&mut self, action: &str) -> bool {
        if action == "TOGGLE_STREAMER_MODE" {
            let next = !self.discord.settings_ext.streamer_mode;
            self.set_discord_streamer_mode(next);
            return true;
        }
        false
    }

    pub fn handle_discord_user_settings_event(&mut self, patch: &Value) -> bool {
        self.discord.settings_ext.apply_user_settings_patch(patch);
        self.discord.chat_compact = self.discord.settings_ext.user.message_display_compact;
        self.discord.show_embeds = self.discord.settings_ext.user.render_embeds;
        self.discord.developer_mode = self.discord.settings_ext.user.developer_mode;
        true
    }

    pub fn handle_discord_colors_event(&mut self, guild_id: &str) -> bool {
        if self.discord.active_guild_id.as_deref() == Some(guild_id)
            || self.discord.channels_by_guild.contains_key(guild_id)
        {
            self.load_discord_guild_colors(guild_id);
            return true;
        }
        false
    }

    pub fn record_discord_keybind_vk(&mut self, vk: u32) -> bool {
        let Some(target) = self.discord.settings_ext.recording_keybind.take() else {
            return false;
        };
        if vk == 27 {
            return true;
        }
        let keys = vec![vk];
        let mut binds = self.discord.settings_ext.client.keybinds.clone();
        match target {
            KeybindRecordTarget::PushToTalk => {
                binds.retain(|b| b.action != "PUSH_TO_TALK");
                binds.insert(
                    0,
                    DiscordKeybind {
                        action: "PUSH_TO_TALK".into(),
                        keys,
                    },
                );
            }
            KeybindRecordTarget::Existing(idx) => {
                if let Some(b) = binds.get_mut(idx) {
                    b.keys = keys;
                }
            }
            KeybindRecordTarget::New => {
                let action = self
                    .discord
                    .settings_ext
                    .new_keybind_action
                    .take()
                    .unwrap_or_else(|| "PUSH_TO_TALK".into());
                binds.push(DiscordKeybind { action, keys });
            }
        }
        self.save_discord_client_settings(json!({ "keybinds": binds }));
        true
    }

    pub fn open_discord_settings_on(
        &mut self,
        page: DiscordSettingsPage,
        _guild_profile: Option<String>,
    ) {
        self.discord.settings_open = true;
        self.discord.settings_page = page;
        self.discord.settings_ext.devices_view = false;
        self.discord.settings_ext.device_menu = None;
        self.discord.settings_ext.error_note = None;
        self.load_discord_audio();
        self.load_discord_client_settings();
        self.load_discord_user_settings();
        self.load_discord_account();
        if page == DiscordSettingsPage::Voice {
            self.set_discord_mic_test(true);
        } else {
            self.set_discord_mic_test(false);
            self.set_discord_mic_monitor(false);
        }
        if page == DiscordSettingsPage::ConnectedApps {
            self.load_discord_connected_apps();
        }
    }

    pub fn open_discord_settings_at(
        &mut self,
        page: DiscordSettingsPage,
        reveal_label: Option<&str>,
    ) {
        self.pc.settings_query.text.clear();
        self.pc.settings_query.sync_invariants();
        self.close_settings();
        self.switch_room(Room::Discord);
        self.open_discord_settings_on(page, None);
        self.discord.settings_ext.reveal = reveal_label.map(|lbl| format!("set-label-{lbl}"));
    }

    pub fn select_discord_settings_page(&mut self, page: DiscordSettingsPage) {
        self.discord.settings_page = page;
        self.discord.settings_ext.devices_view = false;
        self.discord.settings_ext.device_menu = None;
        self.discord.settings_ext.recording_keybind = None;
        self.discord.settings_ext.logout_confirm = false;
        self.discord.settings_ext.reveal = None;
        if page == DiscordSettingsPage::Voice {
            self.load_discord_audio();
            self.set_discord_mic_test(true);
        } else {
            self.set_discord_mic_test(false);
            self.set_discord_mic_monitor(false);
        }
        if page == DiscordSettingsPage::ConnectedApps {
            self.load_discord_connected_apps();
        }
    }

    pub fn close_discord_settings_clean(&mut self) {
        self.discord.settings_open = false;
        self.discord.settings_ext.recording_keybind = None;
        self.discord.settings_ext.devices_view = false;
        self.discord.settings_ext.device_menu = None;
        self.discord.settings_ext.logout_confirm = false;
        self.discord.settings_ext.reveal = None;
        self.set_discord_mic_test(false);
        self.set_discord_mic_monitor(false);
    }

    pub fn save_discord_custom_status_ext(&mut self, clear: bool) {
        let words = if clear {
            String::new()
        } else {
            self.discord.custom_status_input.text.trim().to_string()
        };
        let next_custom = if words.is_empty() {
            None
        } else {
            let expires_at_ms = self.discord.settings_ext.custom_status_clear_ms.map(|dur| {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                now + dur
            });
            Some(DiscordCustomStatus {
                text: words.clone(),
                emoji_id: None,
                emoji_name: None,
                expires_at_ms,
            })
        };
        self.discord.custom_status = if words.is_empty() { None } else { Some(words) };
        self.discord.custom_status_open = false;
        self.save_discord_user_settings(json!({ "customStatus": next_custom }));
        if self.status == HostStatus::Connected {
            let status = self
                .discord
                .home
                .me
                .as_ref()
                .and_then(|m| m.status.clone())
                .unwrap_or_else(|| "online".into());
            #[cfg(windows)]
            self.call_host_async(
                METHOD_DISCORD_SET_STATUS,
                json!({ "status": status, "customStatus": self.discord.custom_status }),
                |_s, _res: Result<ActionResult, String>| {},
            );
        }
    }
}

fn toggle(
    key: &'static str,
    label: &str,
    detail: Option<&str>,
    on: bool,
    on_toggle: impl Fn(&mut AppState) + 'static,
) -> El {
    toggle_row(key, label, detail, on, false, on_toggle)
}

fn choice<T: Clone + PartialEq + 'static>(
    prefix: &str,
    label: &str,
    detail: Option<&str>,
    value: T,
    choices: Vec<(T, &'static str)>,
    on_change: impl Fn(&mut AppState, T) + Clone + 'static,
) -> El {
    choice_row(
        label,
        detail,
        choice_values(prefix, value, choices, on_change),
    )
}

fn account_page(s: &AppState) -> Vec<Group> {
    let ext = &s.discord.settings_ext;
    let hides = ext.streamer_hides();
    let me_home = s.discord.home.me.as_ref();
    let cur_status = me_home
        .and_then(|m| m.status.as_deref())
        .unwrap_or("online")
        .to_string();
    let display_name = ext
        .account
        .as_ref()
        .and_then(|a| a.global_name.clone())
        .or_else(|| me_home.map(|m| m.name.clone()))
        .unwrap_or_else(|| "None".into());
    let username = ext
        .account
        .as_ref()
        .and_then(|a| a.username.clone())
        .unwrap_or_else(|| "—".into());
    let email = if hides {
        "Hidden".into()
    } else {
        ext.account
            .as_ref()
            .and_then(|a| a.email.clone())
            .unwrap_or_else(|| "None".into())
    };
    let phone = if hides {
        "Hidden".into()
    } else {
        ext.account
            .as_ref()
            .and_then(|a| a.phone.clone())
            .unwrap_or_else(|| "None".into())
    };
    let mfa_on = ext.account.as_ref().is_some_and(|a| a.mfa);

    let mut groups = Vec::new();

    if let Some(me) = me_home {
        let card = settings_card().child(row_block(
            row()
                .w_full()
                .gap(14.0)
                .center_y()
                .child(avatar_box(
                    s,
                    me.avatar.as_deref(),
                    &me.name,
                    56.0,
                    28.0,
                    me.status.as_deref(),
                    false,
                    1.0,
                ))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(display_name.clone())
                                .font(type_control())
                                .color(FG)
                                .truncate(),
                        )
                        .child(
                            text(username.clone())
                                .font(type_detail())
                                .color(fg_secondary()),
                        )
                        .children(crate::discord::format_snowflake_date(&me.id).map(|since| {
                            text(format!("Member since {since}"))
                                .font(type_detail())
                                .color(fg_secondary())
                        })),
                ),
        ));
        groups.push(Group::card("Profile", None, card));
    }

    let next_status = match cur_status.as_str() {
        "online" => "idle",
        "idle" => "dnd",
        "dnd" => "invisible",
        _ => "online",
    };

    let mut account_rows = Vec::new();
    if let Some(ref err) = ext.account_error {
        account_rows.push(row_note(err.clone(), bad()));
    }
    account_rows.extend([
        value_row(
            "Display name",
            display_name,
            Some(
                set_btn("dc-set-edit-dname", "Edit", None)
                    .label("Edit display name")
                    .on_press(|s: &mut AppState| {
                        s.select_discord_settings_page(DiscordSettingsPage::Profiles);
                    }),
            ),
        ),
        value_row("Username", username, None),
        value_row("Email", email.clone(), None),
        value_row("Phone number", phone.clone(), None),
    ]);
    groups.push(group("Account", account_rows));

    let status_dot = el()
        .size(8.0, 8.0)
        .radius(RADIUS_PILL)
        .fill(status_color(&cur_status));
    groups.push(group(
        "Status",
        vec![
            SetRow::new("Status")
                .control(
                    set_btn(
                        "dc-set-status-trigger",
                        status_label(&cur_status),
                        Some(status_dot),
                    )
                    .label("Status")
                    .on_press(move |s: &mut AppState| s.set_discord_status(next_status)),
                )
                .build(),
            value_row(
                "Custom status",
                s.discord
                    .custom_status
                    .clone()
                    .unwrap_or_else(|| "None".into()),
                Some(controls(
                    s.discord
                        .custom_status
                        .is_some()
                        .then(|| {
                            set_btn("dc-set-clear-cstatus", "Clear", None)
                                .on_press(|s: &mut AppState| s.save_discord_custom_status_ext(true))
                        })
                        .into_iter()
                        .chain([set_btn(
                            "dc-set-open-cstatus",
                            if s.discord.custom_status.is_some() {
                                "Edit"
                            } else {
                                "Set"
                            },
                            None,
                        )
                        .on_press(|s: &mut AppState| {
                            s.discord.custom_status_input = TextEdit::new(
                                s.discord.custom_status.as_deref().unwrap_or_default(),
                            );
                            s.discord.custom_status_open = true;
                        })])
                        .collect(),
                )),
            ),
        ],
    ));

    groups.push(group(
        "Password and security",
        vec![
            value_row(
                "Multi-factor authentication",
                if mfa_on { "On" } else { "Off" },
                None,
            ),
            SetRow::new("Logged-in devices")
                .control(
                    set_btn("dc-set-devices", "View", None)
                        .on_press(|s: &mut AppState| s.load_discord_sessions()),
                )
                .build(),
        ],
    ));

    let logout_ctrl = if ext.logout_confirm {
        controls(vec![
            set_btn("dc-set-logout-no", "Cancel", None)
                .on_press(|s: &mut AppState| s.discord.settings_ext.logout_confirm = false),
            set_danger_btn("dc-set-logout-yes", "Log out?", None)
                .label("Confirm log out")
                .on_press(|s: &mut AppState| {
                    s.close_discord_settings_clean();
                    s.sign_out_discord();
                }),
        ])
    } else {
        set_btn("dc-set-logout", "Log out", None)
            .on_press(|s: &mut AppState| s.discord.settings_ext.logout_confirm = true)
    };
    groups.push(group(
        "Session",
        vec![SetRow::new("Log out").control(logout_ctrl).build()],
    ));

    groups
}

fn devices_subpage(s: &AppState) -> Vec<Group> {
    let ext = &s.discord.settings_ext;
    let hides = ext.streamer_hides();

    if ext.sessions_loading && ext.sessions.is_empty() {
        return vec![group(
            "Devices",
            vec![row_note("Loading devices…", fg_secondary())],
        )];
    }

    let others: Vec<String> = ext
        .sessions
        .iter()
        .filter(|x| !x.current)
        .filter_map(|x| x.id_hash.clone())
        .collect();

    let mut rows = Vec::new();
    for (idx, sess) in ext.sessions.iter().enumerate() {
        let title = sess.os.clone().unwrap_or_else(|| "Unknown".into());
        let mut detail_parts = Vec::new();
        if let Some(ref p) = sess.platform {
            detail_parts.push(p.clone());
        }
        if !hides
            && let Some(ref loc) = sess.location
            && !loc.is_empty()
        {
            detail_parts.push(loc.clone());
        }
        if sess.current {
            detail_parts.push("This device".into());
        }
        let hash = sess.id_hash.clone().filter(|_| !sess.current);
        let mut r = SetRow::new(title)
            .key(format!("dc-dev-{idx}"))
            .detail(Some(detail_parts.join(" · ")));
        if let Some(h) = hash {
            r = r.control(
                set_btn(format!("dc-dev-out-{idx}"), "Log out", None)
                    .on_press(move |s: &mut AppState| s.logout_discord_sessions(vec![h.clone()])),
            );
        }
        rows.push(r.build());
    }
    if rows.is_empty() {
        rows.push(row_note("No devices.", fg_secondary()));
    }

    let action = (!others.is_empty()).then(|| {
        set_btn("dc-dev-out-all", "Log out all other devices", None)
            .on_press(move |s: &mut AppState| s.logout_discord_sessions(others.clone()))
    });
    vec![Group::card("Devices", action, rows_of(rows))]
}

fn profile_input(input: El) -> El {
    text_field(input.single_line())
}

fn profiles_page(s: &AppState) -> Vec<Group> {
    let ext = &s.discord.settings_ext;

    let mut rows = vec![
        SetRow::new("Display name").build_stacked(profile_input(
            text_input(&ext.profile_name_input, type_body())
                .key("dc-prof-dname")
                .label("Display name")
                .placeholder_when_idle(&ext.profile_name_input, "Display name", fg_secondary())
                .on_edit(edit_access(|s: &mut AppState| {
                    s.discord.settings_ext.profile_dirty = true;
                    &mut s.discord.settings_ext.profile_name_input
                })),
        )),
        SetRow::new("Pronouns").build_stacked(profile_input(
            text_input(&ext.profile_pronouns_input, type_body())
                .key("dc-prof-pronouns")
                .label("Pronouns")
                .placeholder_when_idle(
                    &ext.profile_pronouns_input,
                    "Add your pronouns",
                    fg_secondary(),
                )
                .on_edit(edit_access(|s: &mut AppState| {
                    s.discord.settings_ext.profile_dirty = true;
                    &mut s.discord.settings_ext.profile_pronouns_input
                })),
        )),
        SetRow::new("About me").build_stacked(
            text_field(
                text_input(&ext.profile_bio_input, type_body())
                    .key("dc-prof-bio")
                    .label("About me")
                    .placeholder_when_idle(
                        &ext.profile_bio_input,
                        "Write a short bio",
                        fg_secondary(),
                    )
                    .min_h(56.0)
                    .on_edit(edit_access(|s: &mut AppState| {
                        s.discord.settings_ext.profile_dirty = true;
                        &mut s.discord.settings_ext.profile_bio_input
                    })),
            )
            .py(8.0)
            .items_start(),
        ),
    ];

    if !ext.server_tags.is_empty() {
        let mut tags = vec![Choice::new(
            "dc-prof-tag-none",
            "None",
            ext.active_tag_guild.is_none(),
            |s: &mut AppState| s.set_discord_server_tag(None),
        )];
        for t in &ext.server_tags {
            let tid = t.id.clone();
            tags.push(Choice::new(
                format!("dc-prof-tag-{}", t.id),
                format!("{} ({})", t.tag, t.name),
                ext.active_tag_guild.as_deref() == Some(t.id.as_str()),
                move |s: &mut AppState| s.set_discord_server_tag(Some(tid.clone())),
            ));
        }
        rows.push(SetRow::new("Server tag").build_stacked(chips(tags)));
    }

    rows.push(row_block(
        row().w_full().justify_end().child(
            set_primary_btn("dc-prof-save", "Save changes", None)
                .on_press(|s: &mut AppState| s.save_discord_profile()),
        ),
    ));

    vec![Group::card("User profile", None, rows_of(rows))]
}

const MISSING_FROM_INSTALL: &str = "Missing from this install. Reinstall Exo to repair it.";

fn missing_detail(ready: Option<bool>) -> Option<&'static str> {
    (ready == Some(false)).then_some(MISSING_FROM_INSTALL)
}

const DEVICE_LABEL_CHARS: usize = 34;
const DEVICE_MENU_W: f32 = 360.0;
const DEVICE_OPTION_CHARS: usize = 40;

fn shown_discord_volume(at: f64) -> String {
    format!("{}%", from_discord_volume_slider(at).round() as i32)
}

fn shown_percent(v: f64) -> String {
    format!("{}%", v.round() as i32)
}

fn shown_percent_or_off(v: f64) -> String {
    if v.round() as i32 == 0 {
        "Off".into()
    } else {
        shown_percent(v)
    }
}

fn clipped(name: &str, max: usize) -> String {
    if name.chars().count() <= max {
        name.to_string()
    } else {
        let mut out: String = name.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn device_select_key(field: &str) -> &'static str {
    if field == "input" {
        "dc-in-select"
    } else {
        "dc-out-select"
    }
}

fn device_row(
    s: &AppState,
    field: &'static str,
    label: &'static str,
    current: Option<&str>,
    devices: &[exo_rpc::DiscordAudioDevice],
) -> El {
    let name = current
        .and_then(|id| devices.iter().find(|d| d.id == id))
        .map_or("Default", |d| d.name.as_str());
    let open = s.discord.settings_ext.device_menu == Some(field);
    SetRow::new(label)
        .control(select_trigger(
            SelectTrigger::new(
                device_select_key(field),
                label,
                clipped(name, DEVICE_LABEL_CHARS),
            )
            .open(open)
            .gamepad_focus(s.input_mode == InputMode::Gamepad),
            move |s: &mut AppState, _| {
                let menu = &mut s.discord.settings_ext.device_menu;
                *menu = if *menu == Some(field) {
                    None
                } else {
                    Some(field)
                };
            },
        ))
        .build()
}

fn device_menu_layers(s: &AppState) -> Vec<El> {
    let Some(field) = s.discord.settings_ext.device_menu else {
        return Vec::new();
    };
    let Some(audio) = s.discord.voice_ui.audio.as_ref() else {
        return Vec::new();
    };
    let (current, devices) = if field == "input" {
        (audio.input.as_deref(), &audio.inputs)
    } else {
        (audio.output.as_deref(), &audio.outputs)
    };
    let mut options = vec![SelectOption::new("", "Default")];
    options.extend(
        devices
            .iter()
            .map(|d| SelectOption::new(d.id.clone(), clipped(&d.name, DEVICE_OPTION_CHARS))),
    );
    select_menu_layers(SelectMenuSpec {
        id: format!("dd-{}", device_select_key(field)),
        trigger_key: device_select_key(field).into(),
        selected: current.unwrap_or_default().to_string(),
        options,
        width: DEVICE_MENU_W,
        align: Align::End,
        gamepad_focus: s.input_mode == InputMode::Gamepad,
        on_select: Rc::new(move |s: &mut AppState, id: &str, _: &mut Tx| {
            s.set_discord_audio(json!({ field: id }));
        }),
        on_dismiss: Rc::new(|s: &mut AppState, _: &mut Tx| {
            s.discord.settings_ext.device_menu = None;
        }),
    })
}

fn voice_page(s: &AppState) -> Vec<Group> {
    let ext = &s.discord.settings_ext;
    let client = &ext.client;
    let audio = s.discord.voice_ui.audio.as_ref();
    let in_vol = audio.map(|a| a.input_volume.round() as i32).unwrap_or(100);
    let out_vol = audio.map(|a| a.output_volume.round() as i32).unwrap_or(100);
    let sb_muted = audio.is_some_and(|a| a.soundboard_muted);
    let sb_vol = if sb_muted {
        0
    } else {
        audio
            .map(|a| a.soundboard_volume.round() as i32)
            .unwrap_or(100)
    };
    let mut groups = Vec::new();

    if let Some(a) = audio {
        groups.push(group(
            "Devices",
            vec![
                device_row(s, "input", "Microphone", a.input.as_deref(), &a.inputs),
                level_row(
                    s,
                    Level {
                        key: "dc-in-vol",
                        label: "Microphone volume",
                        detail: None,
                        at: to_discord_volume_slider(in_vol as f64),
                        min: 0.0,
                        max: 200.0,
                        step: 10.0,
                        shown: shown_discord_volume,
                    },
                    |s, at| {
                        let next = from_discord_volume_slider(at).round() as i32;
                        s.set_discord_audio(json!({ "inputVolume": next }));
                    },
                ),
                device_row(s, "output", "Speaker", a.output.as_deref(), &a.outputs),
                level_row(
                    s,
                    Level {
                        key: "dc-out-vol",
                        label: "Speaker volume",
                        detail: None,
                        at: to_discord_volume_slider(out_vol as f64),
                        min: 0.0,
                        max: 200.0,
                        step: 10.0,
                        shown: shown_discord_volume,
                    },
                    |s, at| {
                        let next = from_discord_volume_slider(at).round() as i32;
                        s.set_discord_audio(json!({ "outputVolume": next }));
                    },
                ),
                level_row(
                    s,
                    Level {
                        key: "dc-sb-vol",
                        label: "Soundboard volume",
                        detail: None,
                        at: f64::from(sb_vol),
                        min: 0.0,
                        max: 100.0,
                        step: 5.0,
                        shown: shown_percent_or_off,
                    },
                    |s, v| {
                        let next = v.round() as i32;
                        if next == 0 {
                            s.set_discord_audio(json!({ "soundboardMuted": true }));
                        } else {
                            s.set_discord_audio(
                                json!({ "soundboardVolume": next, "soundboardMuted": false }),
                            );
                        }
                    },
                ),
            ],
        ));
    }

    let meter_voiced = ext.mic_level.as_ref().is_some_and(|l| l.voiced);
    let meter_db = ext
        .mic_level
        .as_ref()
        .map(|l| format!("{:.0} dBFS", l.after.clamp(-100.0, 0.0)))
        .unwrap_or_else(|| "Idle".into());
    let advice = ext.mic_level.as_ref().and_then(mic_advice);
    let meter_state = text(if let Some(a) = advice {
        a.to_string()
    } else if meter_voiced {
        "Speaking".into()
    } else {
        "Listening".into()
    })
    .font(type_detail())
    .color(if advice.is_some() {
        warn()
    } else if meter_voiced {
        good()
    } else {
        fg_secondary()
    });
    let meter = SetRow::new("Input level")
        .key("dc-mic-meter")
        .control(controls(vec![
            meter_state,
            row()
                .w(scaled(72.0))
                .justify_end()
                .child(text(meter_db).font(type_detail()).color(fg_secondary())),
        ]))
        .build()
        .child(
            el().w_full()
                .h(6.0)
                .mt(4.0)
                .radius(RADIUS_PILL)
                .fill(selected_fill())
                .clip_rounded(3.0)
                .on_layout(|s: &mut AppState, r| {
                    if r[2] > 0.0 && (s.discord.settings_ext.mic_meter_width - r[2]).abs() > 1.0 {
                        s.discord.settings_ext.mic_meter_width = r[2];
                        let fill = s
                            .discord
                            .settings_ext
                            .mic_level
                            .as_ref()
                            .map(|l| db_fill_ratio(l.after).clamp(0.0, 1.0))
                            .unwrap_or(0.0);
                        s.discord.settings_ext.mic_meter_rect.set([
                            0.0,
                            0.0,
                            (r[2] * fill).clamp(0.0, r[2]),
                            6.0,
                        ]);
                    }
                })
                .child(
                    el().w(0.0)
                        .h(6.0)
                        .radius(RADIUS_PILL)
                        .fill(if meter_voiced { good() } else { fg_secondary() })
                        .live_rect(ext.mic_meter_rect.smooth(MOTION_OUT))
                        .live_fill(&ext.mic_meter_fill),
                ),
        );

    let monitor_on = ext.mic_monitor_on;
    groups.push(group(
        "Microphone",
        vec![
            meter,
            toggle(
                "dc-set-mic-monitor",
                "Test microphone",
                ext.mic_monitor_speakers_warn
                    .then_some("Speakers echo into the mic: use headphones"),
                monitor_on,
                move |s: &mut AppState| s.set_discord_mic_monitor(!monitor_on),
            ),
        ],
    ));

    let voice_detail = missing_detail(client.voice_model_ready)
        .or_else(|| {
            ext.mic_level
                .as_ref()
                .and_then(|l| suppression_detail(&l.stages.suppression))
        })
        .unwrap_or(
            "Noise suppression, echo cancellation, voice leveling, and input sensitivity are always on.",
        );
    let mut exo_voice_rows = vec![
        SetRow::new("Exo cleans your microphone automatically.")
            .detail(Some(voice_detail))
            .build(),
    ];
    let only_my_voice = client.only_my_voice;
    let voiceprint_learned =
        s.discord.voice_ui.my_voice_learned || client.my_voice_learned == Some(true);
    if voiceprint_learned {
        exo_voice_rows.push(toggle(
            "dc-set-only-my-voice",
            "Isolate voice",
            Some("Keeps other voices out using your saved voiceprint."),
            only_my_voice,
            move |s: &mut AppState| {
                s.save_discord_client_settings(json!({ "onlyMyVoice": !only_my_voice }));
            },
        ));
        exo_voice_rows.push(
            SetRow::new("Saved voiceprint")
                .detail(Some("Forget it if Exo is holding back your own voice."))
                .control(
                    set_btn("dc-set-forget-voice", "Forget", None)
                        .on_press(|s: &mut AppState| s.forget_discord_my_voice()),
                )
                .build(),
        );
    }
    groups.push(group("Exo Voice", exo_voice_rows));

    let ptt = client.push_to_talk;
    let ptt_delay = client.ptt_delay;
    let ptt_keys = client
        .keybinds
        .iter()
        .find(|k| k.action == "PUSH_TO_TALK")
        .map(|k| k.keys.as_slice())
        .unwrap_or(&[]);
    let recording_ptt = ext.recording_keybind == Some(KeybindRecordTarget::PushToTalk);
    let mut ptt_rows = vec![toggle(
        "dc-set-ptt",
        "Push to talk",
        None,
        ptt,
        move |s: &mut AppState| {
            s.save_discord_client_settings(json!({ "pushToTalk": !ptt }));
        },
    )];
    if ptt {
        ptt_rows.push(value_row(
            "Push to talk keys",
            if recording_ptt {
                "Press a key…".into()
            } else {
                keybind_label(ptt_keys)
            },
            Some(
                set_btn(
                    "dc-set-ptt-rec",
                    if recording_ptt { "Stop" } else { "Record" },
                    None,
                )
                .on_press(move |s: &mut AppState| {
                    s.discord.settings_ext.recording_keybind = if recording_ptt {
                        None
                    } else {
                        Some(KeybindRecordTarget::PushToTalk)
                    };
                }),
            ),
        ));
        ptt_rows.push(step_row(
            "dc-set-ptt-delay",
            "Release delay",
            format!("{ptt_delay} ms"),
            ptt_delay > 0,
            ptt_delay < 2000,
            move |s: &mut AppState| {
                s.save_discord_client_settings(json!({ "pttDelay": (ptt_delay - 50).max(0) }));
            },
            move |s: &mut AppState| {
                s.save_discord_client_settings(json!({ "pttDelay": (ptt_delay + 50).min(2000) }));
            },
        ));
    }
    groups.push(group("Input mode", ptt_rows));

    let atten = client.attenuation;
    let atten_self = client.attenuate_self;
    let atten_others = client.attenuate_others;
    groups.push(group(
        "Attenuation",
        vec![
            level_row(
                s,
                Level {
                    key: "dc-set-atten",
                    label: "Attenuation",
                    detail: None,
                    at: f64::from(atten),
                    min: 0.0,
                    max: 100.0,
                    step: 5.0,
                    shown: shown_percent,
                },
                |s, v| {
                    s.save_discord_client_settings(json!({ "attenuation": v.round() as i32 }));
                },
            ),
            toggle(
                "dc-set-atten-self",
                "When I speak",
                None,
                atten_self,
                move |s: &mut AppState| {
                    s.save_discord_client_settings(json!({ "attenuateSelf": !atten_self }));
                },
            ),
            toggle(
                "dc-set-atten-others",
                "When others speak",
                None,
                atten_others,
                move |s: &mut AppState| {
                    s.save_discord_client_settings(json!({ "attenuateOthers": !atten_others }));
                },
            ),
        ],
    ));

    let hevc = client.go_live_hevc.unwrap_or(true);
    groups.push(group(
        "Screen share",
        vec![
            choice(
                "dc-set-gl-res",
                "Default resolution",
                None,
                client.go_live_height.unwrap_or(1080),
                vec![
                    (720, "720p"),
                    (1080, "1080p"),
                    (1440, "1440p"),
                    (0, "Source"),
                ],
                |s, v| {
                    s.discord.voice_ui.golive_height = v;
                    s.save_discord_client_settings(json!({ "goLiveHeight": v }));
                },
            ),
            choice(
                "dc-set-gl-fps",
                "Default frame rate",
                None,
                client.go_live_fps.unwrap_or(60),
                vec![
                    (15, "15 fps"),
                    (30, "30 fps"),
                    (60, "60 fps"),
                    (120, "120 fps"),
                ],
                |s, v| {
                    s.discord.voice_ui.golive_fps = v;
                    s.save_discord_client_settings(json!({ "goLiveFps": v }));
                },
            ),
            toggle(
                "dc-set-gl-hevc",
                "HEVC encoding",
                client.capture_mode.as_deref().map(|m| {
                    if m == "dxgi" {
                        "Using screen compatibility mode"
                    } else {
                        "Windows Graphics Capture"
                    }
                }),
                hevc,
                move |s: &mut AppState| {
                    s.save_discord_client_settings(json!({ "goLiveHevc": !hevc }));
                },
            ),
        ],
    ));

    groups
}

fn chat_page(s: &AppState) -> Vec<Group> {
    let ext = &s.discord.settings_ext;
    let u = &ext.user;
    let inline_embed = u.inline_embed_media;
    let inline_att = u.inline_attachment_media;
    let render_embeds = u.render_embeds;
    let render_react = u.render_reactions;
    let dev_mode = u.developer_mode;
    let compact = u.message_display_compact;
    let gif_auto = u.gif_auto_play;
    let anim_emoji = u.animate_emoji;
    let tts = u.enable_tts_command;
    let streamer = ext.streamer_mode;
    let reduce_motion = ext.reduce_motion;

    vec![
        group(
            "Messages",
            vec![
                toggle(
                    "dc-set-inline-embed",
                    "Show images from links",
                    None,
                    inline_embed,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(json!({ "inlineEmbedMedia": !inline_embed }));
                    },
                ),
                toggle(
                    "dc-set-inline-att",
                    "Show uploaded images",
                    None,
                    inline_att,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "inlineAttachmentMedia": !inline_att }),
                        );
                    },
                ),
                toggle(
                    "dc-set-embeds",
                    "Show link previews",
                    None,
                    render_embeds,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(json!({ "renderEmbeds": !render_embeds }));
                    },
                ),
                toggle(
                    "dc-set-reactions",
                    "Show reactions",
                    None,
                    render_react,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(json!({ "renderReactions": !render_react }));
                    },
                ),
                choice(
                    "dc-set-spoilers",
                    "Show spoilers",
                    None,
                    u.render_spoilers.clone(),
                    vec![
                        ("ON_CLICK".into(), "On click"),
                        ("ALWAYS".into(), "Always"),
                        ("IF_MODERATOR".into(), "On servers I moderate"),
                    ],
                    |s, v: String| s.save_discord_user_settings(json!({ "renderSpoilers": v })),
                ),
                toggle(
                    "dc-set-devmode",
                    "Developer Mode",
                    None,
                    dev_mode,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(json!({ "developerMode": !dev_mode }));
                    },
                ),
            ],
        ),
        group(
            "Display",
            vec![
                choice(
                    "dc-set-density",
                    "Message display",
                    Some(
                        "Default shows avatars above messages; Compact puts time, name, and text on one line.",
                    ),
                    compact,
                    vec![(false, "Default"), (true, "Compact")],
                    |s, v| s.save_discord_user_settings(json!({ "messageDisplayCompact": v })),
                ),
                choice(
                    "dc-set-role-style",
                    "Role colors",
                    None,
                    ext.role_style.clone(),
                    vec![
                        ("username".into(), "In names"),
                        ("dot".into(), "Next to names"),
                        ("hidden".into(), "Hidden"),
                    ],
                    |s, v: String| s.set_discord_role_style(&v),
                ),
                choice(
                    "dc-set-timefmt",
                    "Time format",
                    None,
                    u.timestamp_hour_cycle,
                    vec![(0, "Auto"), (1, "12-hour"), (2, "24-hour")],
                    |s, v| s.save_discord_user_settings(json!({ "timestampHourCycle": v })),
                ),
            ],
        ),
        group(
            "Motion",
            vec![
                toggle(
                    "dc-set-redmotion",
                    "Reduce motion",
                    None,
                    reduce_motion,
                    move |s: &mut AppState| {
                        s.set_discord_reduce_motion(!reduce_motion);
                    },
                ),
                toggle(
                    "dc-set-gifauto",
                    "Play GIFs",
                    None,
                    gif_auto,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(json!({ "gifAutoPlay": !gif_auto }));
                    },
                ),
                toggle(
                    "dc-set-animemoji",
                    "Play animated emoji",
                    None,
                    anim_emoji,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(json!({ "animateEmoji": !anim_emoji }));
                    },
                ),
                choice(
                    "dc-set-animsticker",
                    "Play stickers",
                    None,
                    u.animate_stickers,
                    vec![(0, "Always"), (1, "On interaction"), (2, "Never")],
                    |s, v| s.save_discord_user_settings(json!({ "animateStickers": v })),
                ),
            ],
        ),
        group(
            "Text-to-speech",
            vec![toggle(
                "dc-set-tts",
                "/tts command",
                None,
                tts,
                move |s: &mut AppState| {
                    s.save_discord_user_settings(json!({ "enableTtsCommand": !tts }));
                },
            )],
        ),
        group(
            "Streaming",
            vec![toggle(
                "dc-set-streamer",
                "Streamer Mode",
                Some(
                    "Hides personal info, invite links, sounds, and notifications while streaming",
                ),
                streamer,
                move |s: &mut AppState| s.set_discord_streamer_mode(!streamer),
            )],
        ),
    ]
}

fn notifications_page(s: &AppState) -> Vec<Group> {
    let ext = &s.discord.settings_ext;
    let c = &ext.client;
    let u = &ext.user;
    let desk = c.desktop_notifications;
    let flash = c.taskbar_flash;
    let badge = c.unread_badge;
    let mute_all = c.disable_all_sounds;
    let sound_vol = c.sound_volume;
    let sel_sound = c.selected_channel_sound;
    let stream_notif = u.stream_notifications_enabled;
    let anniv_notif = u.enable_friend_anniversary_notifications;
    let online_notif = u.enable_friend_online_notifications;
    let prof_notif = u.enable_profile_updates_notifications;

    let mut sound_rows = vec![
        toggle(
            "dc-set-mute-sounds",
            "Mute all sounds",
            None,
            mute_all,
            move |s: &mut AppState| {
                s.save_discord_client_settings(json!({ "disableAllSounds": !mute_all }));
            },
        ),
        level_row(
            s,
            Level {
                key: "dc-set-sound-vol",
                label: "Sound volume",
                detail: None,
                at: f64::from(sound_vol),
                min: 0.0,
                max: 100.0,
                step: 5.0,
                shown: shown_percent,
            },
            |s, v| {
                s.save_discord_client_settings(json!({ "soundVolume": v.round() as i32 }));
            },
        ),
        sound_toggle_row("message1", "New message", c),
    ];
    let sel_on = sel_sound && !mute_all;
    sound_rows.push(
        SetRow::new("New message in the channel I’m reading")
            .control(controls(vec![
                set_btn("dc-snd-prev-message3", "Preview", None)
                    .on_press(|s: &mut AppState| s.play_discord_ui_sound("message3", true)),
                switch_pill_keyed(
                    "dc-snd-sel-ch",
                    "New message in the channel I’m reading",
                    sel_on,
                )
                .on_press(move |s: &mut AppState| {
                    s.save_discord_client_settings(json!({ "selectedChannelSound": !sel_sound }));
                }),
            ]))
            .build(),
    );
    for (snd, label) in CALL_SOUNDS {
        sound_rows.push(sound_toggle_row(snd, label, c));
    }

    vec![
        group(
            "Desktop",
            vec![
                toggle(
                    "dc-set-desknotif",
                    "Desktop notifications",
                    None,
                    desk,
                    move |s: &mut AppState| {
                        s.save_discord_client_settings(json!({ "desktopNotifications": !desk }));
                    },
                ),
                toggle(
                    "dc-set-flash",
                    "Flash the taskbar",
                    None,
                    flash,
                    move |s: &mut AppState| {
                        s.save_discord_client_settings(json!({ "taskbarFlash": !flash }));
                    },
                ),
                toggle(
                    "dc-set-badge",
                    "Unread badge",
                    None,
                    badge,
                    move |s: &mut AppState| {
                        s.save_discord_client_settings(json!({ "unreadBadge": !badge }));
                    },
                ),
            ],
        ),
        group(
            "Notifications",
            vec![
                toggle(
                    "dc-set-n-live",
                    "People I know going live",
                    None,
                    stream_notif,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "streamNotificationsEnabled": !stream_notif }),
                        );
                    },
                ),
                toggle(
                    "dc-set-n-anniv",
                    "Friendship anniversaries",
                    None,
                    anniv_notif,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "enableFriendAnniversaryNotifications": !anniv_notif }),
                        );
                    },
                ),
                toggle(
                    "dc-set-n-online",
                    "Friends coming online",
                    None,
                    online_notif,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "enableFriendOnlineNotifications": !online_notif }),
                        );
                    },
                ),
                toggle(
                    "dc-set-n-prof",
                    "Friends’ profile updates",
                    None,
                    prof_notif,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "enableProfileUpdatesNotifications": !prof_notif }),
                        );
                    },
                ),
                choice(
                    "dc-set-n-react",
                    "Reactions to your messages",
                    None,
                    u.reaction_notifications,
                    vec![
                        (0, "All messages"),
                        (1, "Only direct messages"),
                        (2, "Never"),
                    ],
                    |s, v| s.save_discord_user_settings(json!({ "reactionNotifications": v })),
                ),
            ],
        ),
        group("Sounds", sound_rows),
    ]
}

fn sound_toggle_row(sound: &'static str, label: &'static str, c: &DiscordClientSettings) -> El {
    let off = c.disabled_sounds.iter().any(|x| x == sound);
    let enabled = !off && !c.disable_all_sounds;
    SetRow::new(label)
        .key(format!("dc-snd-row-{sound}"))
        .control(controls(vec![
            set_btn(format!("dc-snd-prev-{sound}"), "Preview", None)
                .on_press(move |s: &mut AppState| s.play_discord_ui_sound(sound, true)),
            switch_pill_keyed(format!("dc-snd-tog-{sound}"), label, enabled).on_press(
                move |s: &mut AppState| {
                    let mut list = s.discord.settings_ext.client.disabled_sounds.clone();
                    if list.iter().any(|x| x == sound) {
                        list.retain(|x| x != sound);
                    } else {
                        list.push(sound.to_string());
                    }
                    s.save_discord_client_settings(json!({ "disabledSounds": list }));
                },
            ),
        ]))
        .build()
}

fn privacy_page(s: &AppState) -> Vec<Group> {
    let u = &s.discord.settings_ext.user;
    let dms_restricted = u
        .default_guilds_restricted_v2
        .unwrap_or(u.default_guilds_restricted);
    let flags = u.friend_source_flags;
    let everyone = (flags & 8) != 0;
    let fof = everyone || (flags & 2) != 0;
    let srv_m = everyone || (flags & 4) != 0;
    let show_notes = !u.hide_friend_request_notes;
    let online_share = u.notify_friends_on_come_online;
    let live_share = u.notify_server_members_on_go_live;
    let join_friends = u.allow_activity_party_privacy_friends;
    let join_vc = u.allow_activity_party_privacy_voice_channel;
    let act_default = if u.default_guilds_activity_restricted_v2 != 0 {
        u.default_guilds_activity_restricted_v2
    } else {
        match u.default_guilds_activity_restricted {
            0 => 1,
            1 => 2,
            _ => 3,
        }
    };
    let spam_val = if u.dm_spam_filter_v2 != 0 {
        u.dm_spam_filter_v2
    } else {
        match u.explicit_content_filter {
            0 => 1,
            1 => 2,
            _ => 3,
        }
    };

    vec![
        group(
            "Activity",
            vec![
                toggle(
                    "dc-priv-online",
                    "Show friends when you come online",
                    None,
                    online_share,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "notifyFriendsOnComeOnline": !online_share }),
                        );
                    },
                ),
                toggle(
                    "dc-priv-live",
                    "Show friends when you start streaming",
                    None,
                    live_share,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "notifyServerMembersOnGoLive": !live_share }),
                        );
                    },
                ),
                choice(
                    "dc-priv-act-def",
                    "Share your activity in new servers",
                    None,
                    act_default,
                    vec![(1, "All servers"), (2, "Up to 200 members"), (3, "None")],
                    |s, v| {
                        s.save_discord_user_settings(
                            json!({ "defaultGuildsActivityRestrictedV2": v }),
                        )
                    },
                ),
                toggle(
                    "dc-priv-join-f",
                    "Allow friends to join your game",
                    None,
                    join_friends,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "allowActivityPartyPrivacyFriends": !join_friends }),
                        );
                    },
                ),
                toggle(
                    "dc-priv-join-vc",
                    "Allow voice members to join your game",
                    None,
                    join_vc,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "allowActivityPartyPrivacyVoiceChannel": !join_vc }),
                        );
                    },
                ),
            ],
        ),
        group(
            "Direct messages",
            vec![
                toggle(
                    "dc-priv-dms",
                    "Allow DMs from server members",
                    None,
                    !dms_restricted,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "defaultGuildsRestrictedV2": !dms_restricted }),
                        );
                    },
                ),
                choice(
                    "dc-priv-spam",
                    "Filter spam",
                    None,
                    spam_val,
                    vec![(3, "All"), (2, "From non-friends"), (1, "Off")],
                    |s, v| s.save_discord_user_settings(json!({ "dmSpamFilterV2": v })),
                ),
            ],
        ),
        group(
            "Friend requests from",
            vec![
                toggle(
                    "dc-priv-fr-all",
                    "Everyone",
                    None,
                    everyone,
                    move |s: &mut AppState| {
                        let next = if everyone { 14 & !8 } else { 14 };
                        s.save_discord_user_settings(json!({ "friendSourceFlags": next }));
                    },
                ),
                toggle(
                    "dc-priv-fr-fof",
                    "Friends of friends",
                    None,
                    fof,
                    move |s: &mut AppState| {
                        let next = if fof { flags & !2 & !8 } else { flags | 2 };
                        s.save_discord_user_settings(json!({ "friendSourceFlags": next }));
                    },
                ),
                toggle(
                    "dc-priv-fr-srv",
                    "Server members",
                    None,
                    srv_m,
                    move |s: &mut AppState| {
                        let next = if srv_m { flags & !4 & !8 } else { flags | 4 };
                        s.save_discord_user_settings(json!({ "friendSourceFlags": next }));
                    },
                ),
                toggle(
                    "dc-priv-fr-notes",
                    "Show notes on friend requests",
                    None,
                    show_notes,
                    move |s: &mut AppState| {
                        s.save_discord_user_settings(
                            json!({ "hideFriendRequestNotes": show_notes }),
                        );
                    },
                ),
            ],
        ),
        group(
            "Data",
            vec![choice(
                "dc-priv-vis",
                "Share your full profile with",
                None,
                if u.profile_visibility == 0 {
                    3
                } else {
                    u.profile_visibility
                },
                vec![
                    (3, "Friends and all servers"),
                    (2, "Friends and small servers"),
                    (1, "Friends only"),
                ],
                |s, v| s.save_discord_user_settings(json!({ "profileVisibility": v })),
            )],
        ),
    ]
}

fn keybinds_page(s: &AppState) -> Vec<Group> {
    let ext = &s.discord.settings_ext;
    let binds = &ext.client.keybinds;
    let mut rows = Vec::new();

    if binds.is_empty() && ext.new_keybind_action.is_none() {
        rows.push(row_note(
            "Set a key to mute, deafen or push to talk from any game.",
            fg_secondary(),
        ));
    }

    for (idx, bind) in binds.iter().enumerate() {
        let recording = ext.recording_keybind == Some(KeybindRecordTarget::Existing(idx));
        let action_label = KEYBIND_ACTIONS
            .iter()
            .find(|(v, _)| *v == bind.action)
            .map(|(_, l)| *l)
            .unwrap_or(bind.action.as_str());
        rows.push(
            SetRow::new(action_label)
                .key(format!("dc-kb-{idx}"))
                .detail(Some(if recording {
                    "Press keys…".into()
                } else {
                    keybind_label(&bind.keys)
                }))
                .control(controls(vec![
                    set_btn(
                        format!("dc-kb-rec-{idx}"),
                        if recording { "Stop" } else { "Edit" },
                        None,
                    )
                    .on_press(move |s: &mut AppState| {
                        s.discord.settings_ext.recording_keybind = if recording {
                            None
                        } else {
                            Some(KeybindRecordTarget::Existing(idx))
                        };
                    }),
                    set_btn(format!("dc-kb-del-{idx}"), "Delete", None).on_press(
                        move |s: &mut AppState| {
                            let mut next = s.discord.settings_ext.client.keybinds.clone();
                            if idx < next.len() {
                                next.remove(idx);
                                s.save_discord_client_settings(json!({ "keybinds": next }));
                            }
                        },
                    ),
                ]))
                .build(),
        );
    }

    let adding = ext.new_keybind_action.is_some();
    let add_btn = (!adding).then(|| {
        set_btn("dc-kb-add", "Add keybind", None).on_press(|s: &mut AppState| {
            s.discord.settings_ext.new_keybind_action = Some("PUSH_TO_TALK".into());
        })
    });
    let n = rows.len();
    let mut groups = Vec::new();
    if n > 0 {
        groups.push(Group::card("Keybinds", add_btn, rows_of(rows)));
    }

    if let Some(ref cur_act) = ext.new_keybind_action {
        let actions = KEYBIND_ACTIONS
            .iter()
            .map(|&(val, lbl)| {
                Choice::new(
                    format!("dc-kb-act-{val}"),
                    lbl,
                    cur_act == val,
                    move |s: &mut AppState| {
                        s.discord.settings_ext.new_keybind_action = Some(val.to_string());
                    },
                )
            })
            .collect();
        let rec_new = ext.recording_keybind == Some(KeybindRecordTarget::New);
        groups.push(group(
            "New keybind",
            vec![
                choice_row("Action", None, actions),
                SetRow::new("Key")
                    .control(controls(vec![
                        set_btn("dc-kb-new-cancel", "Cancel", None).on_press(|s: &mut AppState| {
                            s.discord.settings_ext.new_keybind_action = None;
                            s.discord.settings_ext.recording_keybind = None;
                        }),
                        set_primary_btn(
                            "dc-kb-new-rec",
                            if rec_new {
                                "Press a key…"
                            } else {
                                "Record key"
                            },
                            None,
                        )
                        .on_press(|s: &mut AppState| {
                            s.discord.settings_ext.recording_keybind =
                                Some(KeybindRecordTarget::New);
                        }),
                    ]))
                    .build(),
            ],
        ));
    }
    groups
}

fn connected_apps_page(s: &AppState) -> Vec<Group> {
    let ext = &s.discord.settings_ext;
    let hides = ext.streamer_hides();

    let mut conn_rows = Vec::new();
    if ext.connections.is_empty() {
        conn_rows.push(row_note("No connected accounts.", fg_secondary()));
    } else {
        for (i, c) in ext.connections.iter().enumerate() {
            let kind = c.r#type.clone().unwrap_or_else(|| "Account".into());
            let name = if hides {
                "Hidden".into()
            } else {
                c.name.clone().unwrap_or_default()
            };
            conn_rows.push(value_row(
                &format!("{kind} ({i})"),
                if c.revoked {
                    format!("{name} · Disconnected")
                } else {
                    name
                },
                None,
            ));
        }
    }

    let mut app_rows = Vec::new();
    if ext.apps.is_empty() {
        app_rows.push(row_note("No authorized apps.", fg_secondary()));
    } else {
        for app in &ext.apps {
            let id = app.id.clone();
            app_rows.push(
                SetRow::new(app.name.clone().unwrap_or_else(|| "App".into()))
                    .key(format!("dc-app-{}", app.id))
                    .detail(app.description.clone().filter(|d| !d.is_empty()))
                    .control(
                        set_btn(format!("dc-app-deauth-{}", app.id), "Deauthorize", None)
                            .on_press(move |s: &mut AppState| s.deauthorize_discord_app(&id)),
                    )
                    .build(),
            );
        }
    }

    vec![
        group("Connections", conn_rows),
        group("Authorized apps", app_rows),
    ]
}

pub const DISCORD_SETTINGS_INDEX: &[(&str, DiscordSettingsPage)] = &[
    ("Microphone", DiscordSettingsPage::Voice),
    ("Microphone volume", DiscordSettingsPage::Voice),
    ("Speaker", DiscordSettingsPage::Voice),
    ("Speaker volume", DiscordSettingsPage::Voice),
    ("Soundboard volume", DiscordSettingsPage::Voice),
    ("Input level", DiscordSettingsPage::Voice),
    ("Test microphone", DiscordSettingsPage::Voice),
    ("Exo Voice", DiscordSettingsPage::Voice),
    ("Push to talk", DiscordSettingsPage::Voice),
    ("Release delay", DiscordSettingsPage::Voice),
    ("Attenuation", DiscordSettingsPage::Voice),
    ("Default resolution", DiscordSettingsPage::Voice),
    ("Default frame rate", DiscordSettingsPage::Voice),
    ("HEVC encoding", DiscordSettingsPage::Voice),
    ("Server bar layout", DiscordSettingsPage::Chat),
    ("Show images from links", DiscordSettingsPage::Chat),
    ("Show uploaded images", DiscordSettingsPage::Chat),
    ("Show link previews", DiscordSettingsPage::Chat),
    ("Show reactions", DiscordSettingsPage::Chat),
    ("Show spoilers", DiscordSettingsPage::Chat),
    ("Developer Mode", DiscordSettingsPage::Chat),
    ("Message display", DiscordSettingsPage::Chat),
    ("Role colors", DiscordSettingsPage::Chat),
    ("Time format", DiscordSettingsPage::Chat),
    ("Reduce motion", DiscordSettingsPage::Chat),
    ("Play GIFs", DiscordSettingsPage::Chat),
    ("Play animated emoji", DiscordSettingsPage::Chat),
    ("Play stickers", DiscordSettingsPage::Chat),
    ("/tts command", DiscordSettingsPage::Chat),
    ("Streamer Mode", DiscordSettingsPage::Chat),
    ("Desktop notifications", DiscordSettingsPage::Notifications),
    ("Flash the taskbar", DiscordSettingsPage::Notifications),
    ("Unread badge", DiscordSettingsPage::Notifications),
    (
        "People I know going live",
        DiscordSettingsPage::Notifications,
    ),
    (
        "Friendship anniversaries",
        DiscordSettingsPage::Notifications,
    ),
    ("Friends coming online", DiscordSettingsPage::Notifications),
    (
        "Friends’ profile updates",
        DiscordSettingsPage::Notifications,
    ),
    (
        "Reactions to your messages",
        DiscordSettingsPage::Notifications,
    ),
    ("Mute all sounds", DiscordSettingsPage::Notifications),
    ("Sound volume", DiscordSettingsPage::Notifications),
    ("New message", DiscordSettingsPage::Notifications),
    (
        "Show friends when you come online",
        DiscordSettingsPage::Privacy,
    ),
    (
        "Show friends when you start streaming",
        DiscordSettingsPage::Privacy,
    ),
    (
        "Share your activity in new servers",
        DiscordSettingsPage::Privacy,
    ),
    (
        "Allow friends to join your game",
        DiscordSettingsPage::Privacy,
    ),
    (
        "Allow voice members to join your game",
        DiscordSettingsPage::Privacy,
    ),
    (
        "Allow DMs from server members",
        DiscordSettingsPage::Privacy,
    ),
    ("Filter spam", DiscordSettingsPage::Privacy),
    ("Friend requests", DiscordSettingsPage::Privacy),
    (
        "Show notes on friend requests",
        DiscordSettingsPage::Privacy,
    ),
    ("Share your full profile with", DiscordSettingsPage::Privacy),
    ("Display name", DiscordSettingsPage::Account),
    ("Username", DiscordSettingsPage::Account),
    ("Email", DiscordSettingsPage::Account),
    ("Phone number", DiscordSettingsPage::Account),
    ("Status", DiscordSettingsPage::Account),
    ("Custom status", DiscordSettingsPage::Account),
    ("Password", DiscordSettingsPage::Account),
    ("Multi-factor authentication", DiscordSettingsPage::Account),
    ("Logged-in devices", DiscordSettingsPage::Account),
    ("Log out", DiscordSettingsPage::Account),
    ("Pronouns", DiscordSettingsPage::Profiles),
    ("About me", DiscordSettingsPage::Profiles),
    ("Server tag", DiscordSettingsPage::Profiles),
    ("Server nickname", DiscordSettingsPage::Profiles),
    ("Keybinds", DiscordSettingsPage::Keybinds),
    ("Connected apps", DiscordSettingsPage::ConnectedApps),
];

pub fn discord_settings_page_badge(page: DiscordSettingsPage) -> &'static str {
    match page {
        DiscordSettingsPage::Account => "Discord · Account",
        DiscordSettingsPage::Profiles => "Discord · Profiles",
        DiscordSettingsPage::Voice => "Discord · Voice and video",
        DiscordSettingsPage::Chat => "Discord · Chat",
        DiscordSettingsPage::Notifications => "Discord · Notifications",
        DiscordSettingsPage::Privacy => "Discord · Privacy and safety",
        DiscordSettingsPage::Keybinds => "Discord · Keybinds",
        DiscordSettingsPage::ConnectedApps => "Discord · Connected apps",
    }
}

pub fn search_discord_settings(query: &str) -> Vec<(usize, &'static str, DiscordSettingsPage)> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    DISCORD_SETTINGS_INDEX
        .iter()
        .enumerate()
        .filter(|(_, (label, page))| {
            let hay = format!("{} {}", label, page.label()).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .map(|(idx, &(label, page))| (idx, label, page))
        .collect()
}

fn page_icon(page: DiscordSettingsPage) -> fn(f32, rune::Color) -> El {
    match page {
        DiscordSettingsPage::Voice => icon_mic,
        DiscordSettingsPage::Chat => icon_chat,
        DiscordSettingsPage::Notifications => icon_bell,
        DiscordSettingsPage::Privacy => icon_shield,
        DiscordSettingsPage::Account => icon_user,
        DiscordSettingsPage::Profiles => icon_edit,
        DiscordSettingsPage::Keybinds => icon_keyboard,
        DiscordSettingsPage::ConnectedApps => icon_link,
    }
}

const DC_SHEET_W: f32 = 1400.0;
const DC_SHEET_H: f32 = 1296.0;
const DC_SHEET_MARGIN: f32 = 24.0;
const DC_SHEET_SIDEBAR_W: f32 = 253.0;
const DC_SHEET_PAD: f32 = 16.0;
const DC_SHEET_INSET: f32 = 1.0;
const DC_SHEET_LIFT: f32 = 2.0;
const DC_NAV_ROW_H: f32 = 36.0;
const DC_NAV_GAP: f32 = 4.0;
const DC_NAV_RADIUS: f32 = 6.0;
const DC_NAV_PAD_X: f32 = 10.0;
const DC_LABEL_PAD_X: f32 = 8.0;
const DC_SECTION_LABEL_H: f32 = 18.0;
const DC_GROUP_GAP: f32 = 25.0;
const DC_SECTION_GAP: f32 = 8.0;
const DC_HEAD_H: f32 = 48.0;
const DC_HEAD_PAD_X: f32 = 16.0;
const DC_HEAD_PAD_END: f32 = 8.0;
const DC_TITLE_H: f32 = 20.0;
const DC_CLOSE: f32 = 32.0;
const DC_AVATAR: f32 = 48.0;
const DC_SEARCH_H: f32 = 40.0;
const DC_ME_GAP: f32 = 8.0;
const DC_COLUMN_W: f32 = 696.0;

fn dc_sheet_size(s: &AppState) -> (f32, f32) {
    let room_w = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width - 2.0 * DC_SHEET_MARGIN
    } else {
        f32::MAX
    };
    let room_h = if s.chrome.window_height > 0.0 {
        s.chrome.window_height - TOP_BAR_H - 2.0 * DC_SHEET_MARGIN
    } else {
        f32::MAX
    };
    (
        scaled(DC_SHEET_W).min(room_w),
        scaled(DC_SHEET_H).min(room_h),
    )
}

fn dc_nav_groups() -> [(&'static str, &'static [DiscordSettingsPage]); 4] {
    [
        (
            "General",
            &[DiscordSettingsPage::Account, DiscordSettingsPage::Profiles],
        ),
        (
            "Experience",
            &[
                DiscordSettingsPage::Voice,
                DiscordSettingsPage::Chat,
                DiscordSettingsPage::Notifications,
            ],
        ),
        ("Privacy", &[DiscordSettingsPage::Privacy]),
        (
            "Advanced",
            &[
                DiscordSettingsPage::Keybinds,
                DiscordSettingsPage::ConnectedApps,
            ],
        ),
    ]
}

fn dc_nav_row(page: DiscordSettingsPage, active: bool) -> El {
    let ink = if active { FG } else { fg_secondary() };
    let mut row_el = row()
        .key(page.key())
        .role("tab")
        .label(page.label())
        .checked(active)
        .focus_selected(active)
        .focusable(true)
        .hit()
        .cursor(rune::Cursor::Pointer)
        .press_on_down()
        .press_scale(exo_kit::PRESS_SCALE)
        .w_full()
        .h(DC_NAV_ROW_H)
        .px(DC_NAV_PAD_X)
        .gap(10.0)
        .center_y()
        .radius(DC_NAV_RADIUS)
        .fill(if active {
            selected_fill_raised()
        } else {
            TRANSPARENT
        })
        .hover(if active { TRANSPARENT } else { hover_fill() })
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .on_press(move |s: &mut AppState| s.select_discord_settings_page(page))
        .child(page_icon(page)(
            16.0,
            if active { FG } else { fg_secondary() },
        ))
        .child(
            text(page.label())
                .font(type_menu())
                .color(ink)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    if active {
        row_el = row_el.autofocus();
    }
    row_el
}

fn dc_sidebar_header(s: &AppState) -> El {
    let me_name = s
        .discord
        .home
        .me
        .as_ref()
        .map(|m| m.name.clone())
        .unwrap_or_else(|| "You".into());
    let me_avatar = s.discord.home.me.as_ref().and_then(|m| m.avatar.clone());
    row()
        .key("dc-set-me")
        .role("link")
        .label(format!("Edit profiles for {me_name}"))
        .focusable(true)
        .w_full()
        .h(64.0)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .radius(DC_NAV_RADIUS)
        .hover(hover_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .hit()
        .cursor(rune::Cursor::Pointer)
        .on_press(|s: &mut AppState| s.select_discord_settings_page(DiscordSettingsPage::Profiles))
        .child(avatar_box(
            s,
            me_avatar.as_deref(),
            &me_name,
            DC_AVATAR,
            DC_AVATAR * 0.5,
            None,
            false,
            1.0,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(me_name).font(type_title()).color(FG).truncate())
                .child(
                    text("Edit Profiles")
                        .font(type_detail())
                        .color(fg_secondary())
                        .truncate(),
                ),
        )
}

fn dc_nav(page: DiscordSettingsPage) -> El {
    let mut groups = col().w_full().gap(0.0);
    for (index, (label, pages)) in dc_nav_groups().iter().enumerate() {
        if index > 0 {
            groups = groups.child(el().w_full().h(DC_GROUP_GAP)).child(
                el().w_full()
                    .h(DC_SECTION_LABEL_H)
                    .pl(DC_LABEL_PAD_X)
                    .child(text(*label).font(type_label()).color(fg_secondary())),
            );
        }
        groups = groups.child(
            col()
                .w_full()
                .gap(DC_NAV_GAP)
                .pt(if index == 0 { 0.0 } else { DC_SECTION_GAP })
                .children(pages.iter().map(|p| dc_nav_row(*p, *p == page))),
        );
    }
    let orphans: Vec<DiscordSettingsPage> = DiscordSettingsPage::ALL
        .iter()
        .copied()
        .filter(|p| !dc_nav_groups().iter().any(|(_, pages)| pages.contains(p)))
        .collect();
    if !orphans.is_empty() {
        groups = groups
            .child(el().w_full().h(DC_GROUP_GAP))
            .child(
                el().w_full()
                    .h(DC_SECTION_LABEL_H)
                    .pl(DC_LABEL_PAD_X)
                    .child(text("Other").font(type_label()).color(fg_secondary())),
            )
            .child(
                col()
                    .w_full()
                    .gap(DC_NAV_GAP)
                    .pt(DC_SECTION_GAP)
                    .children(orphans.into_iter().map(|p| dc_nav_row(p, p == page))),
            );
    }

    col()
        .key("dc-set-nav")
        .role("tablist")
        .label("Sections")
        .focus_group()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(0.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(rune::ScrollFade::strength(12.0).with_end(rune::ScrollFade::strength(18.0)))
        .child(col().w_full().pt(12.0).pb(12.0).child(groups))
        .exo_scroll_bar()
}

struct DcSheet {
    search: El,
    nav: El,
    title: String,
    pane: String,
    action: Option<El>,
    body: El,
}

fn dc_sheet(
    s: &AppState,
    spec: DcSheet,
    close: impl Fn(&mut AppState) + Clone + 'static,
    escape: impl Fn(&mut AppState) + 'static,
) -> El {
    let (w, h) = dc_sheet_size(s);
    let close_btn = close_group("dc-set-close", "Close Discord settings", close.clone())
        .size(DC_CLOSE, DC_CLOSE);
    let sidebar = col()
        .key("dc-set-sidebar")
        .w(scaled(DC_SHEET_SIDEBAR_W))
        .h_full()
        .min_h(0.0)
        .pt(DC_SHEET_PAD)
        .pb(DC_SHEET_PAD)
        .pl(DC_SHEET_PAD)
        .pr(DC_SHEET_PAD)
        .gap(0.0)
        .border_sides([0.0, DC_SHEET_INSET, 0.0, 0.0], hairline())
        .child(
            el().w_full()
                .h(DC_AVATAR + 16.0)
                .child(dc_sidebar_header(s)),
        )
        .child(el().w_full().pt(DC_ME_GAP).child(spec.search))
        .child(spec.nav);
    let header = row()
        .w_full()
        .h(DC_HEAD_H)
        .pl(DC_HEAD_PAD_X)
        .pr(DC_HEAD_PAD_END)
        .gap(0.0)
        .center_y()
        .child(
            el().key("dc-set-page-title")
                .grow(1.0)
                .min_w(0.0)
                .h(DC_TITLE_H)
                .center_y()
                .child(
                    text(spec.title)
                        .key(format!("dc-set-page-title-{}", spec.pane))
                        .font(type_title())
                        .color(FG)
                        .truncate(),
                ),
        )
        .children(spec.action)
        .child(close_btn);
    let scroll = col()
        .key("dc-set-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(rune::ScrollFade::strength(16.0).with_end(rune::ScrollFade::strength(28.0)))
        .child(
            row().w_full().justify_center().pt(12.0).pb(30.0).child(
                col()
                    .key("dc-set-column")
                    .w_full()
                    .max_w(scaled(DC_COLUMN_W))
                    .child(spec.body),
            ),
        )
        .exo_scroll_bar();
    let pane = col()
        .key("dc-set-pane")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .key(format!("dc-set-pane-{}", spec.pane))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(scroll),
        );
    let right = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .gap(0.0)
        .child(header)
        .child(el().w_full().h(DC_SHEET_INSET).fill(hairline()))
        .child(pane);
    let sheet = row()
        .key("dc-settings-modal")
        .role("dialog")
        .label("Discord settings")
        .w(w)
        .h(h)
        .items_start()
        .transition(modal_card_transition())
        .hit()
        .on_press(|_: &mut AppState| {})
        .cursor(rune::Cursor::Default)
        .child(sidebar)
        .child(right);
    let catcher = close;
    el().key("dc-set-layer")
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .px(DC_SHEET_MARGIN)
        .pt(DC_SHEET_MARGIN - DC_SHEET_LIFT)
        .pb(DC_SHEET_MARGIN + DC_SHEET_LIFT)
        .center()
        .modal(false, escape)
        .modal_live(["top-bar"])
        .modal_scrim(scrim_fill())
        .child(
            el().key("dc-set-scrim")
                .a11y_hidden()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG.alpha(0.01))
                .hit()
                .on_press(move |s: &mut AppState| catcher(s)),
        )
        .child(material(sheet, Material::Raised, Ground::Void))
}

pub fn settings_layers(s: &AppState) -> Vec<El> {
    let mut out = vec![settings_modal(s)];
    out.extend(device_menu_layers(s));
    out
}

fn settings_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let page = s.discord.settings_page;
    let ext = &s.discord.settings_ext;
    let q = ext.search.text.trim().to_string();

    let nav = if q.is_empty() {
        dc_nav(page)
    } else {
        search_hits(
            "dc-set",
            search_discord_settings(&q)
                .into_iter()
                .map(|(idx, label, target)| SearchHit {
                    key: format!("dc-set-hit-{idx}"),
                    label,
                    page_label: target.label(),
                    on_press: Rc::new(move |s: &mut AppState| {
                        s.discord.settings_ext.search = TextEdit::default();
                        s.select_discord_settings_page(target);
                        s.discord.settings_ext.reveal = Some(format!("set-label-{label}"));
                    }),
                })
                .collect(),
        )
    };

    let devices = page == DiscordSettingsPage::Account && ext.devices_view;
    let groups = match page {
        DiscordSettingsPage::Account if devices => devices_subpage(s),
        DiscordSettingsPage::Account => account_page(s),
        DiscordSettingsPage::Profiles => profiles_page(s),
        DiscordSettingsPage::Voice => voice_page(s),
        DiscordSettingsPage::Chat => chat_page(s),
        DiscordSettingsPage::Notifications => notifications_page(s),
        DiscordSettingsPage::Privacy => privacy_page(s),
        DiscordSettingsPage::Keybinds => keybinds_page(s),
        DiscordSettingsPage::ConnectedApps => connected_apps_page(s),
    };
    let (title, action) = if devices {
        (
            "Logged-in devices".to_string(),
            Some(
                set_btn("dc-dev-back", "Back", None)
                    .on_press(|s: &mut AppState| s.discord.settings_ext.devices_view = false),
            ),
        )
    } else {
        (page.label().to_string(), None)
    };

    let mut body = col()
        .w_full()
        .gap(PAGE_X)
        .children(ext.reveal.clone().map(|target| {
            el().key(format!("dc-set-reveal-{target}"))
                .size(0.0, 0.0)
                .on_layout_tx(move |s: &mut AppState, _, tx| {
                    s.discord.settings_ext.reveal = None;
                    tx.scroll_key_to(target.clone(), 16.0);
                })
        }));
    if let Some(ref err) = ext.error_note {
        body = body.child(
            row()
                .w_full()
                .px(SETTINGS_ROW_PAD_X)
                .py(SETTINGS_ROW_PAD_Y)
                .gap(12.0)
                .radius(RADIUS_COVER)
                .fill(exo_kit::control_fill_raised())
                .justify_between()
                .center_y()
                .child(
                    text(err.clone())
                        .font(type_detail())
                        .color(FG)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(header_button(
                    "dc-set-err-x",
                    "Dismiss error",
                    icon_close(12.0, FG),
                    |s: &mut AppState| s.discord.settings_ext.error_note = None,
                )),
        );
    }
    body = body.child(stack(groups));

    dc_sheet(
        s,
        DcSheet {
            search: search_field(
                "dc-set",
                &ext.search,
                "Search Discord settings",
                "Clear Discord settings search",
                |s: &mut AppState| &mut s.discord.settings_ext.search,
            )
            .h(DC_SEARCH_H),
            nav,
            title,
            pane: if devices {
                "Devices".into()
            } else {
                format!("{page:?}")
            },
            action,
            body,
        },
        |s: &mut AppState| s.close_discord_settings_clean(),
        |s: &mut AppState| s.dismiss_discord_settings_escape(),
    )
}

pub fn custom_status_modal(s: &AppState) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let cur_clear = s.discord.settings_ext.custom_status_clear_ms;
    let clear_pills = row()
        .role("radiogroup")
        .focus_group()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .children(
            CLEAR_AFTER_OPTIONS
                .into_iter()
                .enumerate()
                .map(|(idx, (ms, lbl))| {
                    Chip::new(format!("dc-cstatus-clear-{idx}"), lbl, cur_clear == ms)
                        .role("radio")
                        .on_press(move |s: &mut AppState| {
                            s.discord.settings_ext.custom_status_clear_ms = ms;
                        })
                }),
        );

    let body = col()
        .w_full()
        .gap(14.0)
        .child(text_field(
            text_input(&s.discord.custom_status_input, type_body())
                .key("dc-cstatus-input")
                .label("Custom status")
                .autofocus()
                .placeholder_when_idle(
                    &s.discord.custom_status_input,
                    "What’s going on?",
                    fg_secondary(),
                )
                .grow(1.0)
                .color(FG)
                .single_line()
                .on_edit(edit_access(|s: &mut AppState| {
                    &mut s.discord.custom_status_input
                }))
                .on_submit(|s: &mut AppState, _| s.save_discord_custom_status_ext(false)),
        ))
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(text("Clear after").font(type_label()).color(fg_secondary()))
                .child(clear_pills),
        );

    let mut actions = Vec::new();
    if s.discord.custom_status.is_some() {
        actions.push(
            Btn::quiet("dc-cstatus-clear", "Clear")
                .on_press(|s: &mut AppState| s.save_discord_custom_status_ext(true)),
        );
    }
    actions.push(
        Btn::quiet("dc-cstatus-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.custom_status_open = false),
    );
    actions.push(
        Btn::primary("dc-cstatus-save", "Save")
            .icon(icon_check(16.0, PRIMARY_FG))
            .on_press(|s: &mut AppState| s.save_discord_custom_status_ext(false)),
    );

    let (w, max_h) = dc_modal_size(s, 420.0, 380.0);
    dc_finish_modal(
        modal_host("dc-cstatus-modal", |s: &mut AppState| {
            s.discord.custom_status_open = false;
        })
        .label("Set status")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar("Set status", "dc-cstatus-x", |s| {
            s.discord.custom_status_open = false
        }))
        .child(body)
        .footer(dc_modal_footer(actions))
        .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_voice_model_says_the_install_needs_repair() {
        assert_eq!(missing_detail(Some(false)), Some(MISSING_FROM_INSTALL));
        assert_eq!(missing_detail(Some(true)), None);
        assert_eq!(missing_detail(None), None);
        assert_eq!(
            MISSING_FROM_INSTALL,
            "Missing from this install. Reinstall Exo to repair it."
        );
    }

    #[test]
    fn keybind_label_orders_modifiers_first() {
        assert_eq!(keybind_label(&[]), "No keys");
        assert_eq!(keybind_label(&[77, 17, 16]), "Ctrl + Shift + M");
        assert_eq!(keybind_label(&[112, 18]), "Alt + F1");
        assert_eq!(keybind_label(&[5]), "Mouse 4");
    }

    #[test]
    fn volume_curve_round_trips_unity_and_endpoints() {
        assert_eq!(to_discord_volume_slider(0.0), 0.0);
        assert_eq!(from_discord_volume_slider(0.0), 0.0);
        assert!((to_discord_volume_slider(100.0) - 100.0).abs() < 1e-6);
        assert_eq!(from_discord_volume_slider(100.0), 100.0);
        let mid = to_discord_volume_slider(50.0);
        assert!((from_discord_volume_slider(mid) - 50.0).abs() < 0.01);
        let hi = to_discord_volume_slider(200.0);
        assert!((from_discord_volume_slider(hi) - 200.0).abs() < 0.01);
    }

    #[test]
    fn mic_advice_and_suppression_detail_stay_plain() {
        let lvl = DiscordMicLevel {
            heard: Some(exo_rpc::DiscordMicHeard {
                speech_db: Some(-6.0),
                clipping: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(mic_advice(&lvl), Some("Clipping: turn its gain down"));
        assert_eq!(
            suppression_detail("windows"),
            Some("Windows is cleaning your microphone")
        );
        assert_eq!(
            suppression_detail("bypass"),
            Some("Switched to clean pass-through for this microphone")
        );
        assert_eq!(suppression_detail("exo-hq"), None);
    }

    #[test]
    fn user_settings_patch_merges_partially() {
        let mut st = DiscordSettingsState::empty();
        assert!(!st.user.developer_mode);
        st.apply_user_settings_patch(
            &json!({ "developerMode": true, "messageDisplayCompact": true }),
        );
        assert!(st.user.developer_mode);
        assert!(st.user.message_display_compact);
        assert!(st.user.render_embeds);
    }

    #[test]
    fn keybind_event_toggles_streamer_mode() {
        let mut app = AppState::default();
        assert!(!app.discord.settings_ext.streamer_mode);
        assert!(app.handle_discord_keybind("TOGGLE_STREAMER_MODE"));
        assert!(app.discord.settings_ext.streamer_mode);
        assert!(!app.handle_discord_keybind("UNKNOWN"));
    }

    #[test]
    fn voice_settings_page_removes_automatic_toggles_and_keeps_real_choices() {
        let mut s = AppState::default();
        s.room = Room::Discord;
        s.discord.status.signed_in = true;
        s.discord.loaded = true;
        s.discord.settings_open = true;
        s.discord.settings_page = DiscordSettingsPage::Voice;
        s.discord.voice_ui.audio = Some(exo_rpc::DiscordAudioReply {
            input: Some("mic-1".into()),
            output: Some("spk-1".into()),
            inputs: vec![exo_rpc::DiscordAudioDevice {
                id: "mic-1".into(),
                name: "USB Studio Mic".into(),
            }],
            outputs: vec![exo_rpc::DiscordAudioDevice {
                id: "spk-1".into(),
                name: "Headphones".into(),
            }],
            input_volume: 100.0,
            output_volume: 100.0,
            soundboard_volume: 100.0,
            ..Default::default()
        });
        s.discord.voice_ui.my_voice_learned = false;
        s.discord.settings_ext.client.my_voice_learned = Some(false);
        s.discord.settings_ext.client.noise_suppression = false;
        s.discord.settings_ext.client.auto_sensitivity = false;
        s.discord.settings_ext.client.push_to_talk = true;

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        for removed in [
            "dc-set-ns",
            "dc-set-voice-tier",
            "dc-set-only-my-voice",
            "dc-set-forget-voice",
            "dc-set-myvoice-reset",
            "dc-set-loopback-echo",
            "dc-set-even-voices",
            "dc-set-voice-lufs",
            "dc-set-mic-agc",
            "dc-set-others-ns",
            "dc-set-echo",
            "dc-set-auto-sens",
            "dc-set-sens",
        ] {
            assert!(
                rt.find(removed).is_none(),
                "removed voice control {removed} must not render"
            );
        }

        for kept in [
            "dc-in-select",
            "dc-in-vol",
            "dc-out-select",
            "dc-out-vol",
            "dc-sb-vol",
            "dc-set-mic-monitor",
            "dc-set-ptt",
            "dc-set-ptt-rec",
            "dc-set-ptt-delay-dec",
            "dc-set-ptt-delay-inc",
            "dc-set-atten",
            "dc-set-gl-res-0",
            "dc-set-gl-fps-0",
            "dc-set-gl-hevc",
        ] {
            assert!(
                rt.find(kept).is_some(),
                "kept voice control {kept} must render"
            );
        }

        let a11y = rt.a11y_json();
        assert!(a11y.contains("Exo cleans your microphone automatically."));
        for jargon in ["DeepFilterNet", "TitaNet", "VoxLock", "DPDFNet", "LUFS"] {
            assert!(
                !a11y.contains(jargon),
                "jargon {jargon:?} leaked into Voice settings"
            );
        }
    }

    #[test]
    fn voice_settings_page_shows_only_my_voice_and_forget_when_voiceprint_learned() {
        let mut s = AppState::default();
        s.room = Room::Discord;
        s.discord.status.signed_in = true;
        s.discord.loaded = true;
        s.discord.settings_open = true;
        s.discord.settings_page = DiscordSettingsPage::Voice;
        s.discord.voice_ui.my_voice_learned = true;
        s.discord.settings_ext.client.my_voice_learned = Some(true);
        s.discord.settings_ext.client.only_my_voice = true;

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.find("dc-set-only-my-voice").is_some(),
            "Only my voice toggle must render when a voiceprint is learned"
        );
        assert!(
            rt.find("dc-set-forget-voice").is_some(),
            "Forget button must render when a voiceprint is learned"
        );

        rt.state.forget_discord_my_voice();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.find("dc-set-only-my-voice").is_none(),
            "Only my voice toggle must hide after forgetting the voiceprint"
        );
        assert!(
            rt.find("dc-set-forget-voice").is_none(),
            "Forget button must hide after forgetting the voiceprint"
        );
    }

    #[test]
    fn discord_settings_opens_with_focus_on_active_nav_item_not_close() {
        let mut s = AppState::default();
        s.room = crate::state::Room::Discord;
        s.discord.status.signed_in = true;
        s.discord.loaded = true;
        s.discord.settings_open = true;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        });
        rt.frame(0.2);
        assert!(rt.state.discord.settings_open);
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(" ".into()),
            mods: rune::Mods::default(),
        });
        rt.frame(0.3);
        assert!(rt.state.discord.settings_open);
    }

    #[test]
    fn handle_discord_mic_level_stops_mic_test_when_hidden_and_skips_redundant_rebuilds() {
        let mut s = AppState::default();
        s.room = Room::Library;
        s.discord.settings_ext.mic_test_active = true;
        s.discord.settings_ext.mic_monitor_on = true;
        let sample = DiscordMicLevel {
            after: -24.0,
            voiced: false,
            heard: None,
            ..Default::default()
        };
        assert!(!s.handle_discord_mic_level(sample.clone()));
        assert!(!s.discord.settings_ext.mic_test_active);
        assert!(!s.discord.settings_ext.mic_monitor_on);

        s.room = Room::Discord;
        s.discord.settings_open = true;
        s.discord.settings_page = DiscordSettingsPage::Voice;
        s.discord.settings_ext.mic_test_active = true;
        s.discord.settings_ext.mic_meter_width = 200.0;
        s.discord.settings_ext.mic_level = None;

        assert!(s.handle_discord_mic_level(sample));
        assert!(s.discord.settings_ext.mic_meter_rect.get()[2] > 0.0);

        let same_text = DiscordMicLevel {
            after: -24.2,
            voiced: false,
            heard: None,
            ..Default::default()
        };
        assert!(!s.handle_discord_mic_level(same_text));

        let speaking = DiscordMicLevel {
            after: -18.0,
            voiced: true,
            heard: None,
            ..Default::default()
        };
        assert!(s.handle_discord_mic_level(speaking));
    }

    type StateReader = (&'static str, Box<dyn Fn(&AppState) -> String>);

    fn assert_controls_update_state(
        mut state: AppState,
        viewport: (f32, f32),
        cases: Vec<StateReader>,
    ) -> AppState {
        state.settings.reduce_motion = true;
        let mut rt = rune::Runtime::new(
            state,
            crate::shell::view,
            viewport,
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let mut t = 2.0 / 60.0;
        let scroll_x = viewport.0 * 0.55;
        let scroll_y = viewport.1 * 0.5;
        for (key, reader) in cases {
            let before = reader(&rt.state);
            let mut hit_pt = None;
            for _ in 0..16 {
                if let Some((rect, _)) = rt.presented(key) {
                    let cx = rect[0] + rect[2] * 0.5;
                    let cy = rect[1] + rect[3] * 0.5;
                    if rt.contains(key, cx, cy) {
                        hit_pt = Some((cx, cy));
                        break;
                    }
                    let dy = if cy > scroll_y { -240.0 } else { 240.0 };
                    rt.wheel_xy(scroll_x, scroll_y, 0.0, dy);
                } else {
                    rt.wheel_xy(scroll_x, scroll_y, 0.0, -240.0);
                }
                rt.frame(t);
                t += 1.0 / 60.0;
                rt.settle_all();
            }
            let (cx, cy) = hit_pt
                .or_else(|| rt.find(key))
                .unwrap_or_else(|| panic!("control {key} must be mounted and reachable"));
            rt.pointer_move(cx, cy);
            rt.pointer_down(cx, cy);
            rt.pointer_up(cx, cy);
            rt.frame(t);
            t += 1.0 / 60.0;
            rt.settle_all();
            rt.frame(t);
            t += 1.0 / 60.0;
            let after = reader(&rt.state);
            assert_ne!(
                before, after,
                "pressing control {key} must change observed state (stayed {before:?})"
            );
        }
        rt.state
    }

    #[test]
    fn discord_user_settings_payload_wraps_changes_and_round_trips_compact() {
        let payload = discord_user_settings_payload(json!({ "messageDisplayCompact": true }));
        assert_eq!(
            payload,
            json!({ "changes": { "messageDisplayCompact": true } })
        );

        let mut s = AppState::default();
        assert!(!s.discord.chat_compact);
        assert!(!s.discord.settings_ext.user.message_display_compact);
        s.save_discord_user_settings(json!({ "messageDisplayCompact": true }));
        assert!(s.discord.chat_compact);
        assert!(s.discord.settings_ext.user.message_display_compact);

        let mut reloaded = AppState::default();
        reloaded.handle_discord_user_settings_event(&json!({ "messageDisplayCompact": true }));
        assert!(reloaded.discord.chat_compact);
        assert!(reloaded.discord.settings_ext.user.message_display_compact);

        reloaded.handle_discord_user_settings_event(&json!({ "messageDisplayCompact": false }));
        assert!(!reloaded.discord.chat_compact);
        assert!(!reloaded.discord.settings_ext.user.message_display_compact);
    }

    #[test]
    fn message_display_stays_and_dead_display_controls_are_gone() {
        let mut s = AppState::with_demo_games();
        s.room = Room::Discord;
        s.discord.settings_open = true;
        s.discord.settings_page = DiscordSettingsPage::Chat;

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 2200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        for removed in [
            "dc-set-font",
            "dc-set-zoom",
            "dc-set-layout-0",
            "dc-set-layout-1",
        ] {
            assert!(
                rt.find(removed).is_none(),
                "dead display control {removed} must be removed"
            );
        }
        let a11y = rt.a11y_json();
        assert!(
            !a11y.contains("Server bar layout"),
            "the server bar layout choice is gone: servers always sit in the left rail"
        );
        assert!(a11y.contains("Message display"));
        assert!(rt.find("dc-set-density-1").is_some());
        assert!(!rt.state.discord.chat_compact);

        let (scroll, _) = rt.presented("dc-set-scroll").expect("settings scroll");
        let (sx, sy) = (scroll[0] + scroll[2] * 0.5, scroll[1] + scroll[3] * 0.5);
        let mut density = None;
        for _ in 0..16 {
            let (r, _) = rt
                .presented("dc-set-density-1")
                .expect("compact display chip");
            let (cx, cy) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
            if rt.contains("dc-set-density-1", cx, cy) {
                density = Some((cx, cy));
                break;
            }
            rt.wheel_xy(sx, sy, 0.0, if cy > sy { -240.0 } else { 240.0 });
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
        }
        let (dx, dy) = density.expect("compact display chip scrolls into the sheet");
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(3.0 / 60.0);
        assert!(rt.state.discord.chat_compact);

        rt.update(|st, _| st.discord.settings_page = DiscordSettingsPage::Profiles);
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(rt.find("dc-prof-tab-srv").is_none());
        assert!(rt.find("dc-prof-nick").is_none());
        assert!(rt.find("dc-prof-dname").is_some());
        assert!(
            rt.find("dc-prof-open-discord").is_none(),
            "Exo never links out to Discord"
        );
    }

    #[test]
    fn discord_role_style_and_reduce_motion_persist_through_ui_prefs() {
        let mut s = AppState::default();
        s.set_discord_role_style("dot");
        s.set_discord_reduce_motion(true);
        assert_eq!(s.discord.settings_ext.role_style, "dot");
        assert!(s.discord.settings_ext.reduce_motion);
        assert!(s.discord_reduce_motion());

        let saved_settings = s.settings.clone();
        let mut restored = AppState::default();
        restored.apply_settings(saved_settings);
        assert_eq!(restored.discord.settings_ext.role_style, "dot");
        assert!(restored.discord.settings_ext.reduce_motion);
        assert!(restored.discord_reduce_motion());
    }

    #[test]
    fn generic_control_table_presses_change_reader_values() {
        let mut chat = AppState::with_demo_games();
        chat.room = Room::Discord;
        chat.discord.settings_open = true;
        chat.discord.settings_page = DiscordSettingsPage::Chat;
        assert_controls_update_state(
            chat,
            (1920.0, 2600.0),
            vec![
                (
                    "dc-set-inline-embed",
                    Box::new(|s| s.discord.settings_ext.user.inline_embed_media.to_string()),
                ),
                (
                    "dc-set-inline-att",
                    Box::new(|s| {
                        s.discord
                            .settings_ext
                            .user
                            .inline_attachment_media
                            .to_string()
                    }),
                ),
                (
                    "dc-set-embeds",
                    Box::new(|s| s.discord.settings_ext.user.render_embeds.to_string()),
                ),
                (
                    "dc-set-reactions",
                    Box::new(|s| s.discord.settings_ext.user.render_reactions.to_string()),
                ),
                (
                    "dc-set-spoilers-1",
                    Box::new(|s| s.discord.settings_ext.user.render_spoilers.clone()),
                ),
                (
                    "dc-set-devmode",
                    Box::new(|s| s.discord.developer_mode.to_string()),
                ),
                (
                    "dc-set-density-1",
                    Box::new(|s| s.discord.chat_compact.to_string()),
                ),
                (
                    "dc-set-role-style-1",
                    Box::new(|s| s.discord.settings_ext.role_style.clone()),
                ),
                (
                    "dc-set-timefmt-2",
                    Box::new(|s| s.discord.settings_ext.user.timestamp_hour_cycle.to_string()),
                ),
                (
                    "dc-set-redmotion",
                    Box::new(|s| s.discord.settings_ext.reduce_motion.to_string()),
                ),
                (
                    "dc-set-gifauto",
                    Box::new(|s| s.discord.settings_ext.user.gif_auto_play.to_string()),
                ),
                (
                    "dc-set-animemoji",
                    Box::new(|s| s.discord.settings_ext.user.animate_emoji.to_string()),
                ),
                (
                    "dc-set-animsticker-2",
                    Box::new(|s| s.discord.settings_ext.user.animate_stickers.to_string()),
                ),
                (
                    "dc-set-tts",
                    Box::new(|s| s.discord.settings_ext.user.enable_tts_command.to_string()),
                ),
                (
                    "dc-set-streamer",
                    Box::new(|s| s.discord.settings_ext.streamer_mode.to_string()),
                ),
            ],
        );

        let mut voice = AppState::with_demo_games();
        voice.room = Room::Discord;
        voice.discord.settings_open = true;
        voice.discord.settings_page = DiscordSettingsPage::Voice;
        assert_controls_update_state(
            voice,
            (1920.0, 2200.0),
            vec![
                (
                    "dc-set-ptt",
                    Box::new(|s| s.discord.settings_ext.client.push_to_talk.to_string()),
                ),
                (
                    "dc-set-gl-res-0",
                    Box::new(|s| s.discord.voice_ui.golive_height.to_string()),
                ),
                (
                    "dc-set-gl-fps-0",
                    Box::new(|s| s.discord.voice_ui.golive_fps.to_string()),
                ),
                (
                    "dc-set-gl-hevc",
                    Box::new(|s| format!("{:?}", s.discord.settings_ext.client.go_live_hevc)),
                ),
            ],
        );

        let mut general = AppState::with_demo_games();
        general.switch_room(Room::Settings);
        general.pc.settings_section = crate::settings_state::SettingsSection::General;
        general.set_music_service("youtube");
        assert_controls_update_state(
            general,
            (1920.0, 1800.0),
            vec![
                (
                    "set-start-win",
                    Box::new(|s| s.settings.start_with_windows.to_string()),
                ),
                (
                    "set-yt-notifications",
                    Box::new(|s| {
                        s.wp4
                            .web_prefs
                            .as_ref()
                            .map(|w| w.notifications.clone())
                            .unwrap_or_default()
                    }),
                ),
            ],
        );

        let mut library = AppState::with_demo_games();
        library.switch_room(Room::Settings);
        library.pc.settings_section = crate::settings_state::SettingsSection::Library;
        assert_controls_update_state(
            library,
            (1920.0, 1800.0),
            vec![(
                "set-lib-tools",
                Box::new(|s| s.settings.show_library_tools.to_string()),
            )],
        );

        let mut downloads = AppState::with_demo_games();
        downloads.switch_room(Room::Settings);
        downloads.pc.settings_section = crate::settings_state::SettingsSection::Downloads;
        assert_controls_update_state(
            downloads,
            (1920.0, 1800.0),
            vec![(
                "set-auto-upd",
                Box::new(|s| s.settings.auto_update_games.to_string()),
            )],
        );

        let mut ingame = AppState::with_demo_games();
        ingame.switch_room(Room::Settings);
        ingame.pc.settings_section = crate::settings_state::SettingsSection::InGame;
        assert_controls_update_state(
            ingame,
            (1920.0, 2200.0),
            vec![
                (
                    "set-ach-banners",
                    Box::new(|s| s.settings.achievement_banners.to_string()),
                ),
                (
                    "cap-set-call",
                    Box::new(|s| {
                        s.media
                            .capture_status
                            .as_ref()
                            .and_then(|c| c.settings.as_ref())
                            .map(|c| c.call_voices.to_string())
                            .unwrap_or_default()
                    }),
                ),
                (
                    "cap-set-prtsc",
                    Box::new(|s| {
                        s.media
                            .capture_status
                            .as_ref()
                            .and_then(|c| c.settings.as_ref())
                            .map(|c| c.print_screen.to_string())
                            .unwrap_or_default()
                    }),
                ),
            ],
        );
    }

    fn settings_scene(page: DiscordSettingsPage) -> AppState {
        let mut s = AppState::default();
        s.room = Room::Discord;
        s.discord.status.signed_in = true;
        s.discord.loaded = true;
        s.discord.settings_open = true;
        s.discord.settings_page = page;
        s.settings.reduce_motion = true;
        s
    }

    #[test]
    #[ignore = "writes GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_discord_settings_proof() {
        std::thread::Builder::new()
            .name("discord-settings-proof".into())
            .stack_size(256 * 1024 * 1024)
            .spawn(render_discord_settings_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_discord_settings_proof_inner() {
        use rune::render::{Gpu, Offscreen};
        use rune::{Env, Runtime};

        let Ok(out_dir) = std::env::var("EXO_PROOF_DIR") else {
            return;
        };
        let out_dir = std::path::PathBuf::from(out_dir);
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        for (w, h, tag) in [
            (1280u32, 800u32, "1280x800"),
            (1920u32, 1080u32, "1920x1080"),
            (2560u32, 1440u32, "2560x1440"),
        ] {
            let mut s = settings_scene(DiscordSettingsPage::Voice);
            s.chrome.top_bar_width = w as f32;
            s.chrome.window_height = h as f32;
            let mut rt = Runtime::new(
                s,
                crate::shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            rt.set_system_reduced_motion(true);
            exo_kit::proof::as_window(&mut rt);
            for step in 0..4 {
                rt.frame(step as f64 / 60.0);
                rt.settle_all();
            }
            let (row, _) = rt
                .presented(DiscordSettingsPage::Voice.key())
                .expect("the selected nav row");
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(
                out_dir.join(format!("discord-settings-voice-{tag}.png")),
                &pixels,
                w,
                h,
                image::ColorType::Rgba8,
            )
            .expect("save discord settings proof png");

            let mut ink = 0usize;
            for y in row[1].round() as u32..(row[1] + row[3]).round() as u32 {
                for x in row[0].round() as u32..(row[0] + row[2]).round() as u32 {
                    let at = ((y * w + x) * 4) as usize;
                    if pixels[at] > 150 && pixels[at + 1] > 150 && pixels[at + 2] > 150 {
                        ink += 1;
                    }
                }
            }
            assert!(
                ink > 40,
                "{tag}: the selected nav row is an empty box, its icon and label are painted over ({ink} bright pixels)"
            );
        }

        let mut s = settings_scene(DiscordSettingsPage::Voice);
        s.discord.custom_status_open = true;
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        let mut rt = Runtime::new(s, crate::shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        exo_kit::proof::as_window(&mut rt);
        for step in 0..4 {
            rt.frame(step as f64 / 60.0);
            rt.settle_all();
        }
        renderer.set_srgb_blend(rt.srgb_blend());
        renderer.set_fade_stops(rt.fade_stops());
        renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
        renderer.set_liquid_glass(rt.liquid_glass_frame());
        renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
        renderer.prepare(
            &gpu.device,
            &gpu.queue,
            &mut rt.text.atlas,
            &rt.instances,
            (1280, 800),
        );
        let target = Offscreen::with_format(&gpu.device, 1280, 800, renderer.format());
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        renderer.draw(&mut enc, &target.view, rt.clear_color());
        target.copy(&mut enc);
        gpu.queue.submit([enc.finish()]);
        let pixels = target.read(&gpu.device);
        image::save_buffer(
            out_dir.join("discord-settings-status-1280x800.png"),
            &pixels,
            1280,
            800,
            image::ColorType::Rgba8,
        )
        .expect("save discord status proof png");
    }

    #[test]
    fn the_selected_settings_page_fills_its_own_row_under_the_label() {
        for page in DiscordSettingsPage::ALL {
            let mut rt = rune::Runtime::new(
                settings_scene(page),
                crate::shell::view,
                (1280.0, 800.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            assert!(
                rt.find("dc-set-nav-pill").is_none(),
                "the selected page must be the row's own fill, not an opaque pill drawn over its icon and label"
            );
            let elements = rt.elements();
            let row_index = elements
                .iter()
                .position(|e| e.key.as_deref() == Some(page.key()))
                .unwrap_or_else(|| panic!("{} must render", page.key()));
            let row = &elements[row_index];
            assert_eq!(row.role, "tab");
            assert_eq!(
                row.fill,
                exo_kit::selected_fill_raised(),
                "{} must carry the kit's selected row fill",
                page.key()
            );
            let (_, last_child) = elements
                .iter()
                .enumerate()
                .rfind(|(_, e)| e.parent == Some(row_index))
                .expect("the row has children");
            assert_eq!(
                last_child.text.as_deref(),
                Some(page.label()),
                "{} must paint its label last, over the fill",
                page.key()
            );
        }
    }

    #[test]
    fn the_settings_sheet_is_the_raised_sheet_with_no_line_around_it() {
        let mut rt = rune::Runtime::new(
            settings_scene(DiscordSettingsPage::Voice),
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let elements = rt.elements();
        let modal = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("dc-settings-modal"))
            .expect("the settings sheet");
        assert_eq!(
            modal.fill,
            exo_kit::raised(),
            "the sheet is the raised surface every other sheet is"
        );
        assert!(
            (modal.radius - exo_kit::RADIUS_RAISED).abs() < 1.0,
            "the sheet takes the raised radius, got {}",
            modal.radius
        );
        let sidebar = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("dc-set-sidebar"))
            .expect("the settings sidebar");
        assert_eq!(
            sidebar.fill,
            Color::TRANSPARENT,
            "the sidebar must not paint a colour of its own over the raised sheet"
        );
        let bordered: Vec<[f32; 4]> = rt
            .instances
            .iter()
            .filter(|i| i.border[3] > 0.01)
            .filter(|i| (0..4).all(|k| (i.rect[k] - modal.rect[k]).abs() <= 1.5))
            .map(|i| i.rect)
            .collect();
        assert!(
            bordered.is_empty(),
            "the sheet draws a line around itself: {bordered:?}"
        );
    }

    #[test]
    fn the_status_field_takes_the_ground_fill_not_the_void_one() {
        let mut s = settings_scene(DiscordSettingsPage::Voice);
        s.discord.custom_status_open = true;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let elements = rt.elements();
        let index = elements
            .iter()
            .position(|e| e.key.as_deref() == Some("dc-cstatus-input"))
            .expect("the status field");
        let input = &elements[index];
        assert_ne!(
            input.fill,
            exo_kit::BG,
            "a field inside a raised sheet must not be filled Void"
        );
        let parent = elements[index].parent.expect("the field wraps its input");
        let surface = &elements[parent];
        assert_eq!(
            surface.fill,
            exo_kit::control_fill_raised(),
            "the kit text_field takes the fill of the ground it sits on"
        );
        assert!(
            (surface.radius - exo_kit::RADIUS_FIELD).abs() < 1.0,
            "the kit text_field is the field shape, got {}",
            surface.radius
        );
    }
}
