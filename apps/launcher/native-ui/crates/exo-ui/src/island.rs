use crate::events::{EventRegistry, HostEventKind};
use crate::state::{AppState, Room};
use exo_kit::{
    FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn, MENU_ROW_H, MOTION_IN, MOTION_OUT, Material,
    PRESS_SCALE, PRIMARY_FG, RADIUS_COVER, RADIUS_PILL, RADIUS_SMALL, ROW_PRESS_SCALE, TRANSPARENT,
    bad, fg_secondary, focus_ring_color, good, hairline, hover_fill, icon_headphones,
    icon_headphones_off, icon_mic, icon_mic_off, icon_phone, icon_phone_off, material,
    popover_transition_from, pressed_fill, scale_enter, scaled, selected_fill,
    slider_drag_fraction, slider_range, slider_track, type_body, type_detail, type_label,
    type_section, voice_speaking,
};
use exo_rpc::{DiscordChannels, DiscordHome, DiscordVoiceMember, HostEvent};
use rune::{Cursor, El, Phase, SpringPair, SurfaceFit, Transition, Vec2, col, el, row, text};
use serde_json::json;

const MAX_FACES: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct IslandPersonMenu {
    pub user_id: String,
    pub name: String,
    pub is_me: bool,
    pub x: f32,
    pub y: f32,
    pub anchor_key: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct IslandState {
    pub call_started_at: Option<f64>,
    pub last_shown_sec: Option<u64>,
    pub place_channel: Option<String>,
    pub place_server: Option<String>,
    pub place_icon: Option<String>,
    pub place_members: Vec<DiscordVoiceMember>,
    pub ringing_channel_id: Option<String>,
    pub ringing_caller: Option<String>,
    pub person_menu: Option<IslandPersonMenu>,
    pub dragging_user_volume: bool,
}

pub fn format_call_duration(elapsed_secs: u64) -> String {
    let h = elapsed_secs / 3600;
    let m = (elapsed_secs / 60) % 60;
    let s = elapsed_secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on(HostEventKind::DiscordVoice, |state, ev| {
        let HostEvent::DiscordVoice(v) = ev else {
            return false;
        };
        let connected = v.state == "connected";
        let in_call = v.state != "off";
        if connected {
            if state.island.call_started_at.is_none() {
                state.island.call_started_at = Some(state.clock_secs());
                state.island.last_shown_sec = None;
            }
        } else {
            state.island.call_started_at = None;
            state.island.last_shown_sec = None;
        }
        if in_call {
            state.refresh_island_call_place();
        } else {
            state.island.place_channel = None;
            state.island.place_server = None;
            state.island.place_icon = None;
            state.island.place_members.clear();
            state.island.person_menu = None;
        }
        state.room != Room::Discord
    });

    reg.on(HostEventKind::DiscordChanged, |state, ev| {
        let HostEvent::DiscordChanged(dc) = ev else {
            return false;
        };
        if state.discord.voice.state != "off" && dc.guild_id == state.discord.voice.guild_id {
            state.refresh_island_call_place();
        }
        false
    });

    reg.on_raw("discord.call", |state, data| {
        let channel_id = data
            .get("channelId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let ringing = data
            .get("ringing")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if channel_id.is_empty() {
            return false;
        }
        if ringing {
            let caller = state
                .discord
                .home
                .dms
                .iter()
                .find(|d| d.id == channel_id)
                .map(|d| d.name.clone())
                .or_else(|| {
                    data.get("caller")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_else(|| "Incoming call".into());
            state.island.ringing_channel_id = Some(channel_id);
            state.island.ringing_caller = Some(caller);
            true
        } else if state.island.ringing_channel_id.as_deref() == Some(channel_id.as_str()) {
            state.island.ringing_channel_id = None;
            state.island.ringing_caller = None;
            true
        } else {
            false
        }
    });
}

impl AppState {
    pub fn island_in_call(&self) -> bool {
        let st = self.discord.voice.state.as_str();
        !st.is_empty() && st != "off"
    }

    pub fn island_visible(&self) -> bool {
        (self.island_in_call() && self.room != Room::Discord)
            || self.island.ringing_channel_id.is_some()
    }

    pub fn refresh_island_call_place(&mut self) {
        if !self.island_in_call() {
            return;
        }
        let Some(channel_id) = self.discord.voice.channel_id.clone() else {
            return;
        };
        if let Some(guild_id) = self.discord.voice.guild_id.clone() {
            if let Some(chans) = self.discord.channels_by_guild.get(&guild_id)
                && let Some(ch) = chans.channels.iter().find(|c| c.id == channel_id)
            {
                self.island.place_channel = Some(ch.name.clone());
                self.island.place_server = chans.name.clone();
                self.island.place_icon = chans.icon.clone();
                self.island.place_members = ch.members.clone().unwrap_or_default();
            }
            #[cfg(windows)]
            {
                let cid = channel_id.clone();
                self.call_host_async(
                    "discord.channels",
                    json!({ "guildId": guild_id }),
                    move |s, res: Result<DiscordChannels, String>| {
                        if let Ok(list) = res
                            && s.island_in_call()
                            && s.discord.voice.channel_id.as_deref() == Some(cid.as_str())
                        {
                            let ch = list.channels.iter().find(|c| c.id == cid);
                            s.island.place_channel =
                                Some(ch.map(|c| c.name.clone()).unwrap_or_else(|| "Voice".into()));
                            s.island.place_server = list.name;
                            s.island.place_icon = list.icon;
                            s.island.place_members =
                                ch.and_then(|c| c.members.clone()).unwrap_or_default();
                        }
                    },
                );
            }
        } else {
            if let Some(dm) = self.discord.home.dms.iter().find(|d| d.id == channel_id) {
                self.island.place_channel = Some(dm.name.clone());
                self.island.place_server = None;
                self.island.place_icon = dm.avatar.clone();
                self.island.place_members = dm.call.clone().unwrap_or_default();
            }
            #[cfg(windows)]
            {
                let cid = channel_id.clone();
                self.call_host_async(
                    "discord.home",
                    json!({}),
                    move |s, res: Result<DiscordHome, String>| {
                        if let Ok(home) = res
                            && s.island_in_call()
                            && s.discord.voice.channel_id.as_deref() == Some(cid.as_str())
                        {
                            let dm = home.dms.iter().find(|d| d.id == cid);
                            s.island.place_channel =
                                Some(dm.map(|d| d.name.clone()).unwrap_or_else(|| "Call".into()));
                            s.island.place_server = None;
                            s.island.place_icon = dm.and_then(|d| d.avatar.clone());
                            s.island.place_members =
                                dm.and_then(|d| d.call.clone()).unwrap_or_default();
                        }
                    },
                );
            }
        }
    }

    pub fn island_open_call(&mut self) {
        let guild_id = self.discord.voice.guild_id.clone();
        let channel_id = self.discord.voice.channel_id.clone();
        self.switch_room(Room::Discord);
        if let Some(gid) = guild_id {
            self.open_discord_guild(&gid);
            if let Some(cid) = channel_id {
                self.open_discord_channel(&cid);
            }
        } else if let Some(cid) = channel_id {
            self.open_discord_dm(&cid);
        }
    }

    pub fn island_answer_ring(&mut self) {
        let Some(cid) = self.island.ringing_channel_id.take() else {
            return;
        };
        self.island.ringing_caller = None;
        self.switch_room(Room::Discord);
        self.open_discord_dm(&cid);
        #[cfg(windows)]
        self.call_host_async(
            "discord.voice",
            json!({ "action": "join", "guildId": Value::Null, "channelId": cid, "video": false }),
            |_, _: Result<Value, String>| {},
        );
    }

    pub fn island_decline_ring(&mut self) {
        let Some(cid) = self.island.ringing_channel_id.take() else {
            return;
        };
        self.island.ringing_caller = None;
        #[cfg(windows)]
        self.call_host_async(
            "discord.ring",
            json!({ "channelId": cid, "decline": true }),
            |_, _: Result<Value, String>| {},
        );
    }

    pub fn island_open_person_menu(&mut self, user_id: String, name: String, x: f32, y: f32) {
        self.island_open_person_menu_anchored(user_id, name, x, y, None);
    }

    pub fn island_open_person_menu_anchored(
        &mut self,
        user_id: String,
        name: String,
        x: f32,
        y: f32,
        anchor_key: Option<String>,
    ) {
        let is_me = self
            .discord
            .home
            .me
            .as_ref()
            .is_some_and(|me| me.id == user_id);
        self.island.person_menu = Some(IslandPersonMenu {
            user_id,
            name,
            is_me,
            x,
            y,
            anchor_key,
        });
    }

    pub fn island_close_person_menu(&mut self) {
        self.island.person_menu = None;
        self.island.dragging_user_volume = false;
    }

    pub fn tick_island_timer(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        if self.discord.voice.state == "connected" {
            let started = *self.island.call_started_at.get_or_insert(now);
            if self.room != Room::Discord {
                let elapsed_sec = (now - started).max(0.0).floor() as u64;
                let due = started + (elapsed_sec + 1) as f64;
                tx.wake_at(due.max(now + 0.05));
                let changed = self.island.last_shown_sec != Some(elapsed_sec);
                self.island.last_shown_sec = Some(elapsed_sec);
                return changed;
            }
        } else {
            self.island.last_shown_sec = None;
        }
        false
    }
}

use serde_json::Value;

fn island_transition() -> Transition {
    let enter = Transition::offset(0.0, -8.0).combined(scale_enter(0.96, Vec2::new(0.5, 0.5)));
    let exit = Transition::offset(0.0, -6.0).combined(Transition::scale(0.98));
    Transition::asymmetric(enter, exit).springs(SpringPair::new(MOTION_IN, MOTION_OUT))
}

fn island_btn(
    key: &'static str,
    label: &'static str,
    icon: El,
    is_off: bool,
    is_leave: bool,
    checked: Option<bool>,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let mut btn = if is_leave || is_off {
        IconBtn::destructive(key, label, icon).compact()
    } else {
        IconBtn::plain(key, label, icon).compact()
    };
    if let Some(on) = checked {
        btn = btn.checked(on);
    }
    btn.on_press(on_press)
}

pub fn capsule(s: &AppState, scale: f32, available_w: f32) -> Option<El> {
    if let Some(caller) = s.island.ringing_caller.as_ref() {
        let mut ring = row()
            .key("exo-island-ring")
            .role("group")
            .label("Incoming call")
            .h(36.0)
            .pl(10.0)
            .pr(4.0)
            .gap(6.0)
            .center_y()
            .radius(RADIUS_PILL)
            .transition(island_transition())
            .child(el().size(7.0, 7.0).radius(RADIUS_PILL).fill(good()))
            .child(
                text(caller.clone())
                    .font(type_detail())
                    .color(FG)
                    .max_w(if available_w > 0.0 && available_w < 240.0 {
                        scaled(68.0)
                    } else {
                        scaled(120.0)
                    })
                    .truncate(),
            )
            .child(island_btn(
                "island-ring-answer",
                "Answer call",
                icon_phone(14.0, good()),
                false,
                false,
                None,
                |s| s.island_answer_ring(),
            ))
            .child(island_btn(
                "island-ring-decline",
                "Decline call",
                icon_phone_off(14.0, bad()),
                false,
                true,
                None,
                |s| s.island_decline_ring(),
            ));
        if available_w > 0.0 {
            ring = ring.max_w(available_w).clip_rounded(RADIUS_PILL);
        }
        ring = material(ring, Material::Bar, crate::shell::top_bar_backdrop(s));
        return Some(ring);
    }

    if !s.island_in_call() || s.room == Room::Discord {
        return None;
    }

    let voice = &s.discord.voice;
    let speaking = !s.discord.speaking.is_empty();
    let streaming =
        !s.discord.voice_ui.golive_state.is_empty() && s.discord.voice_ui.golive_state != "off";
    let connecting = voice.state == "connecting";
    let channel_label = if connecting {
        "Connecting".to_string()
    } else {
        s.island
            .place_channel
            .clone()
            .unwrap_or_else(|| "In a call".into())
    };

    let dot = el()
        .size(18.0, 18.0)
        .center()
        .child(
            el().key("island-speaking-halo")
                .pin(Some(2.0), Some(2.0), Some(2.0), Some(2.0))
                .radius(RADIUS_PILL)
                .fill(voice_speaking())
                .opacity(if speaking { 0.32 } else { 0.0 })
                .opacity_motion(MOTION_OUT)
                .inert(),
        )
        .child(el().size(7.0, 7.0).radius(RADIUS_PILL).fill(if speaking {
            voice_speaking()
        } else {
            good()
        }));

    let leading = if let Some(ref icon_url) = s.island.place_icon
        && let Some(img) = s.discord_remote_image_sized(icon_url, 22.0, scale)
    {
        el().size(22.0, 22.0)
            .radius(RADIUS_PILL)
            .clip_rounded(RADIUS_PILL)
            .pixels_fit(img.pixels(), SurfaceFit::Fill)
    } else {
        dot
    };

    let label_max_w = if available_w > 0.0 && available_w < 270.0 {
        scaled(68.0)
    } else if available_w > 0.0 && available_w < 330.0 {
        scaled(88.0)
    } else {
        scaled(116.0)
    };
    let max_faces = if available_w <= 0.0 || available_w >= 360.0 {
        MAX_FACES
    } else if available_w >= 300.0 {
        2
    } else if available_w >= 235.0 {
        1
    } else {
        0
    };
    let show_extra_faces = available_w <= 0.0 || available_w >= 285.0;
    let show_duration = available_w <= 0.0 || available_w >= 310.0;

    let mut label_col = col().gap(0.0).min_w(0.0).child(
        text(channel_label)
            .font(type_detail())
            .color(FG)
            .max_w(label_max_w)
            .truncate(),
    );
    if let Some(ref server) = s.island.place_server {
        label_col = label_col.child(
            text(server.clone())
                .font(type_label())
                .color(fg_secondary())
                .max_w(label_max_w)
                .truncate(),
        );
    }

    let main_btn = row()
        .key("exo-island-open")
        .role("button")
        .label("Open Discord call")
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .h(30.0)
        .pl(4.0)
        .pr(8.0)
        .gap(7.0)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(TRANSPARENT)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .on_press(|s: &mut AppState| s.island_open_call())
        .child(leading)
        .child(label_col);

    let mut cap = row()
        .key("exo-island")
        .role("group")
        .label("Discord call")
        .h(36.0)
        .pl(3.0)
        .pr(3.0)
        .gap(3.0)
        .center_y()
        .radius(RADIUS_PILL)
        .transition(island_transition())
        .child(main_btn);

    if max_faces > 0 && !s.island.place_members.is_empty() {
        let mut faces = row().gap(3.0).center_y().px(2.0);
        for member in s.island.place_members.iter().take(max_faces) {
            let muted_user = s
                .discord
                .voice_ui
                .user_mix
                .get(&member.id)
                .is_some_and(|u| u.muted);
            let is_speaking = s.discord.speaking.contains(&member.id) && !muted_user;
            let initial = member
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "?".into());
            let face_key = format!("island-face-{}", member.id);
            let uid = member.id.clone();
            let uname = member.name.clone();
            let uid_kb = member.id.clone();
            let uname_kb = member.name.clone();
            let anchor_kb = face_key.clone();
            let art = if let Some(ref url) = member.avatar
                && let Some(img) = s.discord_remote_image_sized(url, 22.0, scale)
            {
                el().size(22.0, 22.0)
                    .radius(RADIUS_PILL)
                    .clip_rounded(RADIUS_PILL)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
            } else {
                el().size(22.0, 22.0)
                    .radius(RADIUS_PILL)
                    .fill(selected_fill())
                    .center()
                    .child(text(initial).font(type_label()).color(FG))
            };
            let speaking_ring = el()
                .key(format!("island-face-ring-{}", member.id))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RADIUS_PILL)
                .border(2.0, voice_speaking())
                .opacity(if is_speaking { 1.0 } else { 0.0 })
                .opacity_motion(MOTION_OUT)
                .inert();
            let face = el()
                .key(face_key)
                .role("button")
                .label(format!("Open {} options", member.name))
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .size(26.0, 26.0)
                .radius(RADIUS_PILL)
                .fill(TRANSPARENT)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .center()
                .on_press(move |s: &mut AppState| {
                    s.island_open_person_menu_anchored(
                        uid_kb.clone(),
                        uname_kb.clone(),
                        0.0,
                        0.0,
                        Some(anchor_kb.clone()),
                    );
                })
                .on_secondary_press(move |s: &mut AppState, p, _| {
                    s.island_open_person_menu(uid.clone(), uname.clone(), p.x, p.y);
                })
                .child(art)
                .child(speaking_ring);
            faces = faces.child(face);
        }
        if show_extra_faces && s.island.place_members.len() > max_faces {
            let extra = s.island.place_members.len() - max_faces;
            faces = faces.child(
                el().h(22.0)
                    .px(6.0)
                    .radius(RADIUS_PILL)
                    .fill(selected_fill())
                    .center()
                    .child(
                        text(format!("+{extra}"))
                            .font(type_label())
                            .color(fg_secondary()),
                    ),
            );
        }
        cap = cap.child(faces);
    }

    if streaming {
        cap = cap.child(
            el().px(7.0)
                .py(2.0)
                .radius(RADIUS_PILL)
                .fill(bad())
                .child(text("Live").font(type_detail()).color(PRIMARY_FG)),
        );
    }

    if show_duration && let Some(started) = s.island.call_started_at {
        let elapsed = (s.clock_secs() - started).max(0.0) as u64;
        cap = cap.child(
            el().px(4.0).child(
                text(format_call_duration(elapsed))
                    .font(type_detail().features("'tnum' 1"))
                    .color(fg_secondary()),
            ),
        );
    }

    cap = cap
        .child(island_btn(
            "island-mute",
            if voice.muted {
                "Unmute microphone"
            } else {
                "Mute microphone"
            },
            if voice.muted {
                icon_mic_off(15.0, bad())
            } else {
                icon_mic(15.0, fg_secondary())
            },
            voice.muted,
            false,
            Some(voice.muted),
            |s| s.toggle_discord_mute(),
        ))
        .child(island_btn(
            "island-deafen",
            if voice.deafened { "Undeafen" } else { "Deafen" },
            if voice.deafened {
                icon_headphones_off(15.0, bad())
            } else {
                icon_headphones(15.0, fg_secondary())
            },
            voice.deafened,
            false,
            Some(voice.deafened),
            |s| s.toggle_discord_deafen(),
        ))
        .child(island_btn(
            "island-leave",
            "Leave call",
            icon_phone_off(15.0, bad()),
            false,
            true,
            None,
            |s| s.leave_discord_voice(),
        ));

    if available_w > 0.0 {
        cap = cap.max_w(available_w).clip_rounded(RADIUS_PILL);
    }
    cap = material(cap, Material::Bar, crate::shell::top_bar_backdrop(s));
    Some(cap)
}

pub fn person_menu_layers(s: &AppState) -> Vec<El> {
    let Some(ref menu) = s.island.person_menu else {
        return Vec::new();
    };
    let uid = menu.user_id.clone();
    let user_audio = s
        .discord
        .voice_ui
        .user_mix
        .get(&menu.user_id)
        .cloned()
        .unwrap_or_default();
    let vol_frac = (user_audio.volume / 200.0).clamp(0.0, 1.0);
    let vol_pct = user_audio.volume.round() as i32;

    let mut body = col().w_full().px(10.0).py(10.0).gap(8.0).child(
        text(menu.name.clone())
            .font(type_section())
            .color(FG)
            .w_full()
            .truncate(),
    );

    if !menu.is_me {
        let uid_mute = uid.clone();
        let next_muted = !user_audio.muted;
        let uid_vol = uid.clone();
        let mute_row = row()
            .key("island-person-mute")
            .role("menuitem")
            .label(if user_audio.muted {
                "Unmute user"
            } else {
                "Mute user"
            })
            .autofocus()
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .w_full()
            .min_h(MENU_ROW_H)
            .px(8.0)
            .center_y()
            .justify_between()
            .radius(RADIUS_SMALL)
            .fill(TRANSPARENT)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press(move |s: &mut AppState| {
                s.set_discord_user_mix(&uid_mute, None, Some(next_muted), None);
            })
            .child(
                text(if user_audio.muted {
                    "Unmute user"
                } else {
                    "Mute user"
                })
                .font(type_body())
                .color(if user_audio.muted { bad() } else { FG }),
            );

        let vol_slider = slider_track(
            "island-person-vol",
            "User volume",
            scaled(176.0),
            vol_frac,
            s.island.dragging_user_volume,
            false,
        )
        .on_drag(move |s: &mut AppState, d, _| {
            let vol = slider_drag_fraction(d, vol_frac) * 200.0;
            match d.phase {
                Phase::Down | Phase::Move => {
                    s.island.dragging_user_volume = true;
                    s.set_discord_user_mix(&uid_vol, Some(vol), None, None);
                }
                Phase::Up => {
                    s.island.dragging_user_volume = false;
                    s.set_discord_user_mix(&uid_vol, Some(vol), None, None);
                }
            }
        });
        let uid_keys = uid.clone();
        let vol_slider = slider_range(
            vol_slider,
            f64::from(user_audio.volume.clamp(0.0, 200.0)),
            0.0,
            200.0,
            5.0,
            true,
            move |s: &mut AppState, v| {
                s.set_discord_user_mix(&uid_keys, Some(v as f32), None, None);
            },
        );

        body = body
            .child(el().w_full().h(1.0).fill(hairline()))
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .child(
                                text("User volume")
                                    .font(type_detail())
                                    .color(fg_secondary()),
                            )
                            .child(
                                text(format!("{vol_pct}%"))
                                    .font(type_detail().features("'tnum' 1"))
                                    .color(fg_secondary()),
                            ),
                    )
                    .child(vol_slider),
            )
            .child(mute_row);
    }

    let return_key = format!("island-face-{}", menu.user_id);
    let (anchor_key, point_el) = if let Some(ref k) = menu.anchor_key {
        (k.clone(), None)
    } else {
        let pt_key = format!(
            "island-person-pt-{}-{}",
            menu.x.round() as i32,
            menu.y.round() as i32
        );
        let pt = el()
            .key(pt_key.clone())
            .absolute(menu.x, menu.y)
            .size(0.0, 0.0);
        (pt_key, Some(pt))
    };

    let card = material(
        col()
            .key("island-person-menu")
            .w(scaled(204.0))
            .radius(RADIUS_COVER)
            .continuous_corners()
            .clip_rounded(RADIUS_COVER)
            .hit()
            .cursor(Cursor::Default),
        Material::Smoke,
        crate::shell::top_bar_backdrop(s),
    )
    .raise()
    .role("menu")
    .label(menu.name.clone())
    .focus_group()
    .modal(true, |s: &mut AppState| s.island_close_person_menu())
    .modal_live(["top-bar"])
    .focus_return(return_key)
    .anchored_fit(anchor_key, rune::Side::Bottom, rune::Align::Start, 6.0)
    .transition(popover_transition_from(Vec2::new(0.0, 0.0)))
    .child(body);

    let mut out = Vec::with_capacity(2);
    if let Some(pt) = point_el {
        out.push(pt);
    }
    out.push(card);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::DiscordVoice;

    #[test]
    fn call_duration_formats_like_facetime() {
        assert_eq!(format_call_duration(0), "0:00");
        assert_eq!(format_call_duration(7), "0:07");
        assert_eq!(format_call_duration(247), "4:07");
        assert_eq!(format_call_duration(3753), "1:02:33");
    }

    #[test]
    fn island_shows_outside_discord_during_call_and_hides_in_discord() {
        let mut s = AppState::default();
        s.room = Room::Library;
        assert!(capsule(&s, 1.0, 0.0).is_none());

        s.apply_host_event(HostEvent::DiscordVoice(DiscordVoice {
            state: "connected".into(),
            guild_id: Some("g1".into()),
            channel_id: Some("c1".into()),
            muted: false,
            deafened: false,
            ..Default::default()
        }));
        assert!(s.island_in_call());
        assert!(capsule(&s, 1.0, 0.0).is_some());

        s.room = Room::Discord;
        assert!(capsule(&s, 1.0, 0.0).is_none());
    }

    #[test]
    fn incoming_call_event_shows_ring_and_clears_on_stop() {
        let mut s = AppState::default();
        s.apply_host_event(HostEvent::Raw {
            event: "discord.call".into(),
            data: json!({ "channelId": "dm-42", "ringing": true, "caller": "Sam" }),
        });
        assert_eq!(s.island.ringing_caller.as_deref(), Some("Sam"));
        assert!(capsule(&s, 1.0, 0.0).is_some());

        s.apply_host_event(HostEvent::Raw {
            event: "discord.call".into(),
            data: json!({ "channelId": "dm-42", "ringing": false }),
        });
        assert!(s.island.ringing_channel_id.is_none());
        assert!(capsule(&s, 1.0, 0.0).is_none());
    }

    #[test]
    fn tick_island_timer_only_dirty_when_displayed_second_changes() {
        let mut s = AppState::default();
        s.room = Room::Library;
        s.discord.voice.state = "connected".into();
        s.island.call_started_at = Some(10.0);
        let mut tx = rune::Tx::default();

        assert!(s.tick_island_timer(10.1, &mut tx));
        assert!(!s.tick_island_timer(10.5, &mut tx));
        assert!(!s.tick_island_timer(10.95, &mut tx));
        assert!(s.tick_island_timer(11.0, &mut tx));
        assert!(!s.tick_island_timer(11.4, &mut tx));
    }
}
