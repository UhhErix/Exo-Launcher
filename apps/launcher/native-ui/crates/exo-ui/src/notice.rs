use crate::events::{EventRegistry, HostEventKind};
use crate::state::{AppState, MAX_NOTICES, NoticeItem, NoticeTone, Room};
use exo_kit::{
    Btn, CONTROL_GAP, FG, Ground, IconBtn, MOTION_IN, MOTION_OUT, NOTICE_AVATAR, NOTICE_W,
    RADIUS_MENU_ROW, RADIUS_PILL, ROW_PRESS_SCALE, Toast, activity_bar, bad, fg_secondary,
    fg_tertiary, focus_rings, good, hover_fill, icon_alert, icon_bell, icon_check, icon_close,
    icon_download, pressed_fill, scaled, selected_fill, toast_action, type_section,
};
use exo_rpc::HostEvent;
use rune::{Cursor, El, Phase, Spring, SpringPair, SurfaceFit, Transition, col, el, text};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};

pub const SWIPE_DISMISS_DX: f32 = 106.0;
pub const SWIPE_DISMISS_VX: f32 = 420.0;
const SWIPE_MIN_DX: f32 = -24.0;
pub const QUEUE_MAX: usize = 8;
pub const NOTICE_REPEAT_SECS: f64 = 45.0;

pub fn notice_tone_for_reason(reason: Option<&str>, tone: NoticeTone) -> NoticeTone {
    if reason == Some(exo_rpc::ACTION_REASON_TEST_INSTANCE) {
        NoticeTone::Neutral
    } else {
        tone
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeActionKind {
    RepairAntiCheat {
        notice_key: String,
        title: String,
        dependency_id: String,
    },
    PlayStoreOffline {
        notice_key: String,
        title: String,
        store: String,
    },
    InstallAppUpdate,
    OpenSteamDownloads,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeActionSpec {
    pub label: String,
    pub danger: bool,
    pub busy: bool,
    pub confirm: Option<String>,
    pub kind: NoticeActionKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeOpenKind {
    OpenDiscord {
        guild_id: Option<String>,
        channel_id: String,
    },
}

#[derive(Debug, Clone, Default)]
pub struct RichNoticeSpec {
    pub key_id: Option<String>,
    pub title: Option<String>,
    pub where_label: Option<String>,
    pub text: String,
    pub tone: NoticeTone,
    pub sticky: Option<bool>,
    pub lasting: bool,
    pub count: u32,
    pub progress: Option<Option<f32>>,
    pub action: Option<NoticeActionSpec>,
    pub on_open: Option<NoticeOpenKind>,
    pub avatar_url: Option<String>,
    pub avatar_initial: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct NoticeRuntimeState {
    pub queue: VecDeque<NoticeItem>,
    pub recent: HashMap<String, f64>,
    pub said_outages: HashSet<String>,
    pub shown_discord_notices: HashMap<String, String>,
}

#[derive(Debug, Clone, Default)]
pub struct StoreOutageWire {
    pub id: String,
    pub store: String,
    pub state: String,
    pub title: String,
    pub text: String,
    pub can_play_offline: bool,
}

impl StoreOutageWire {
    pub fn from_json(v: &Value) -> Self {
        Self {
            id: v
                .get("id")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            store: v
                .get("store")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            state: v
                .get("state")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            title: v
                .get("title")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            text: v
                .get("text")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            can_play_offline: v
                .get("canPlayOffline")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
        }
    }
}

pub fn stay_for_secs(
    title: Option<&str>,
    where_label: Option<&str>,
    body: &str,
    has_action: bool,
) -> f64 {
    let chars = title.map_or(0, |s| s.chars().count())
        + where_label.map_or(0, |s| s.chars().count())
        + body.chars().count();
    let min_ms = if has_action { 7000.0 } else { 4000.0 };
    let ms = (2000.0 + chars as f64 * 50.0).clamp(min_ms, 10_000.0);
    ms / 1000.0
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on_raw("anticheat.missing", |state, data| {
        let game_id = data.get("gameId").and_then(|v| v.as_str()).unwrap_or("");
        let title = data.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let name = data.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let removed = data.get("removed").and_then(|v| v.as_str()).unwrap_or("");
        let dep_id = data
            .get("dependencyId")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if game_id.is_empty() || name.is_empty() || dep_id.is_empty() {
            return false;
        }
        let id = format!("anticheat:{game_id}");
        state.push_rich_notice(RichNoticeSpec {
            key_id: Some(id.clone()),
            title: Some(format!("{name} went with {removed}")),
            text: format!("{title} needs it to start."),
            sticky: Some(true),
            action: Some(NoticeActionSpec {
                label: "Repair anti-cheat".into(),
                danger: false,
                busy: false,
                confirm: None,
                kind: NoticeActionKind::RepairAntiCheat {
                    notice_key: id,
                    title: name.to_string(),
                    dependency_id: dep_id.to_string(),
                },
            }),
            ..RichNoticeSpec::default()
        }) != 0
    });

    reg.on_raw("stores.outage", |state, data| {
        let outage = StoreOutageWire::from_json(data);
        state.apply_store_outage(outage)
    });

    reg.on_raw("discord.notify", |state, data| {
        let channel_id = data.get("channelId").and_then(|v| v.as_str()).unwrap_or("");
        let author = data.get("author").and_then(|v| v.as_str()).unwrap_or("");
        let body = data.get("body").and_then(|v| v.as_str()).unwrap_or("");
        if channel_id.is_empty() || author.is_empty() {
            return false;
        }
        let message_id = data
            .get("messageId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let guild_id = data
            .get("guildId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let place = data
            .get("place")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty());
        let server = data
            .get("server")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty());
        let where_label = match (place, server) {
            (Some(p), Some(s)) => Some(format!("{p} · {s}")),
            (Some(p), None) => Some(p.to_string()),
            (None, Some(s)) => Some(s.to_string()),
            (None, None) => None,
        };
        let avatar_url = data
            .get("avatar")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let initial = author
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".into());

        let notice_key = format!("dc:{channel_id}");
        let prev_count = state
            .notices
            .iter()
            .find(|n| n.key_id.as_deref() == Some(notice_key.as_str()))
            .map(|n| n.count)
            .unwrap_or(0);
        state
            .notice_runtime
            .shown_discord_notices
            .insert(channel_id.to_string(), message_id);

        state.push_rich_notice(RichNoticeSpec {
            key_id: Some(notice_key),
            title: Some(author.to_string()),
            where_label,
            text: body.to_string(),
            tone: NoticeTone::Neutral,
            sticky: Some(false),
            count: prev_count.saturating_add(1),
            on_open: Some(NoticeOpenKind::OpenDiscord {
                guild_id,
                channel_id: channel_id.to_string(),
            }),
            avatar_url,
            avatar_initial: Some(initial),
            ..RichNoticeSpec::default()
        }) != 0
    });

    reg.on_raw("discord.notifyClear", |state, data| {
        let channel_id = data.get("channelId").and_then(|v| v.as_str()).unwrap_or("");
        if channel_id.is_empty() {
            return false;
        }
        let message_id = data.get("messageId").and_then(|v| v.as_str());
        if let Some(mid) = message_id
            && state
                .notice_runtime
                .shown_discord_notices
                .get(channel_id)
                .is_some_and(|cur| cur != mid)
        {
            return false;
        }
        state
            .notice_runtime
            .shown_discord_notices
            .remove(channel_id);
        state.dismiss_notice_by_key(&format!("dc:{channel_id}"))
    });

    reg.on_raw("discord.dmLine", |state, data| {
        let channel_id = data.get("channelId").and_then(|v| v.as_str()).unwrap_or("");
        if channel_id.is_empty() {
            return false;
        }
        let line = data
            .get("line")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let at = data.get("at").and_then(|v| v.as_i64());
        if let Some(dm) = state
            .discord
            .home
            .dms
            .iter_mut()
            .find(|d| d.id == channel_id)
        {
            dm.line = line;
            if let Some(ts) = at {
                dm.last_at = Some(ts);
            }
            return state.room == Room::Discord;
        }
        false
    });

    reg.on(HostEventKind::ComponentsFailed, |state, ev| {
        let HostEvent::ComponentsFailed(c) = ev else {
            return false;
        };
        let feature = c.feature.trim();
        if feature.is_empty() {
            return false;
        }
        state.push_notice(
            format!("{feature} couldn’t be set up. Try again, or restart Exo."),
            NoticeTone::Bad,
        ) != 0
    });

    reg.on(HostEventKind::BackupStopped, |state, ev| {
        let HostEvent::BackupStopped(b) = ev else {
            return false;
        };
        let sentence = b.sentence.trim();
        let since = b.since.trim();
        if sentence.is_empty() || since.is_empty() {
            return false;
        }
        state.push_rich_notice(RichNoticeSpec {
            key_id: Some(format!("backup-stopped-{since}")),
            title: Some("Backup stopped".into()),
            text: sentence.to_string(),
            tone: NoticeTone::Bad,
            lasting: true,
            ..RichNoticeSpec::default()
        }) != 0
    });

    reg.on_raw("components.failed", |state, data| {
        let feature = data
            .get("feature")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if feature.is_empty() {
            return false;
        }
        state.push_notice(
            format!("{feature} couldn’t be set up. Try again, or restart Exo."),
            NoticeTone::Bad,
        ) != 0
    });

    reg.on_raw("backup.stopped", |state, data| {
        let sentence = data
            .get("sentence")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let since = data
            .get("since")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if sentence.is_empty() || since.is_empty() {
            return false;
        }
        state.push_rich_notice(RichNoticeSpec {
            key_id: Some(format!("backup-stopped-{since}")),
            title: Some("Backup stopped".into()),
            text: sentence.to_string(),
            tone: NoticeTone::Bad,
            lasting: true,
            ..RichNoticeSpec::default()
        }) != 0
    });

    reg.on_raw("app.notify", |state, data| {
        let title = data
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let body = data
            .get("body")
            .or_else(|| data.get("text"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if body.is_empty() && title.is_none() {
            return false;
        }
        let tone = match data.get("tone").and_then(|v| v.as_str()) {
            Some("good") => NoticeTone::Good,
            Some("bad") => NoticeTone::Bad,
            _ => NoticeTone::Neutral,
        };
        let key_id = data
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        state.push_rich_notice(RichNoticeSpec {
            key_id,
            title,
            text: body.to_string(),
            tone,
            sticky: data.get("sticky").and_then(|v| v.as_bool()),
            ..RichNoticeSpec::default()
        }) != 0
    });

    reg.on_raw("app.notifyClear", |state, data| {
        let Some(id) = data.get("id").and_then(|v| v.as_str()) else {
            return false;
        };
        state.dismiss_notice_by_key(id)
    });
}

impl AppState {
    pub fn load_store_outages(&mut self) {
        #[cfg(windows)]
        self.call_host_async(
            "stores.outages",
            json!({}),
            |s, res: Result<Value, String>| {
                if let Ok(val) = res
                    && let Some(arr) = val.get("outages").and_then(|v| v.as_array())
                {
                    for item in arr {
                        s.apply_store_outage(StoreOutageWire::from_json(item));
                    }
                }
            },
        );
    }

    pub fn apply_store_outage(&mut self, outage: StoreOutageWire) -> bool {
        if outage.store.is_empty() {
            return false;
        }
        let opposite = if outage.state == "back" {
            format!("{}:down", outage.id)
        } else {
            format!("{}:back", outage.id)
        };
        self.notice_runtime.said_outages.remove(&opposite);
        let dedup_key = format!("{}:{}", outage.id, outage.state);
        if !self.notice_runtime.said_outages.insert(dedup_key) {
            return false;
        }
        let id = format!("outage:{}", outage.store);
        if outage.state == "down" && outage.can_play_offline && outage.store == "steam" {
            self.push_rich_notice(RichNoticeSpec {
                key_id: Some(id.clone()),
                title: Some(outage.title.clone()),
                text: outage.text,
                sticky: Some(true),
                action: Some(NoticeActionSpec {
                    label: "Play offline".into(),
                    danger: false,
                    busy: false,
                    confirm: Some("Restart Steam offline?".into()),
                    kind: NoticeActionKind::PlayStoreOffline {
                        notice_key: id,
                        title: outage.title,
                        store: outage.store,
                    },
                }),
                ..RichNoticeSpec::default()
            });
            return true;
        }
        self.push_rich_notice(RichNoticeSpec {
            key_id: Some(id),
            title: Some(outage.title),
            text: outage.text,
            tone: if outage.state == "back" {
                NoticeTone::Good
            } else {
                NoticeTone::Neutral
            },
            sticky: Some(outage.state == "down"),
            ..RichNoticeSpec::default()
        });
        true
    }

    pub fn notice_is_repeat(&mut self, fingerprint: String) -> bool {
        let now = self.clock_secs();
        self.notice_runtime
            .recent
            .retain(|_, at| now - *at < NOTICE_REPEAT_SECS);
        if self.notice_runtime.recent.contains_key(&fingerprint) {
            return true;
        }
        self.notice_runtime.recent.insert(fingerprint, now);
        false
    }

    pub fn push_rich_notice(&mut self, spec: RichNoticeSpec) -> u64 {
        let sticky = spec.sticky.unwrap_or_else(|| {
            spec.tone == NoticeTone::Bad || spec.action.is_some() || spec.progress.is_some()
        });
        let updates_existing = spec.key_id.as_ref().is_some_and(|k| {
            self.notices
                .iter()
                .any(|n| n.key_id.as_deref() == Some(k.as_str()))
                || self
                    .notice_runtime
                    .queue
                    .iter()
                    .any(|n| n.key_id.as_deref() == Some(k.as_str()))
        });
        if !updates_existing
            && spec.progress.is_none()
            && self.notice_is_repeat(format!(
                "{}|{}",
                spec.title.as_deref().unwrap_or(""),
                spec.text
            ))
        {
            return 0;
        }
        let remaining = stay_for_secs(
            spec.title.as_deref(),
            spec.where_label.as_deref(),
            &spec.text,
            spec.action.is_some(),
        );

        if let Some(ref key_id) = spec.key_id {
            if let Some(existing) = self
                .notices
                .iter_mut()
                .find(|n| n.key_id.as_deref() == Some(key_id.as_str()))
            {
                existing.title = spec.title;
                existing.where_label = spec.where_label;
                existing.text = spec.text;
                existing.tone = spec.tone;
                existing.sticky = sticky;
                existing.lasting = spec.lasting;
                existing.count = spec.count;
                existing.progress = spec.progress;
                existing.action = spec.action;
                existing.on_open = spec.on_open;
                existing.avatar_url = spec.avatar_url;
                existing.avatar_initial = spec.avatar_initial;
                existing.remaining_secs = remaining;
                existing.last_tick = None;
                return existing.id;
            }
            if let Some(waiting) = self
                .notice_runtime
                .queue
                .iter_mut()
                .find(|n| n.key_id.as_deref() == Some(key_id.as_str()))
            {
                waiting.title = spec.title;
                waiting.where_label = spec.where_label;
                waiting.text = spec.text;
                waiting.tone = spec.tone;
                waiting.sticky = sticky;
                waiting.lasting = spec.lasting;
                waiting.count = spec.count;
                waiting.progress = spec.progress;
                waiting.action = spec.action;
                waiting.on_open = spec.on_open;
                waiting.avatar_url = spec.avatar_url;
                waiting.avatar_initial = spec.avatar_initial;
                waiting.remaining_secs = remaining;
                return waiting.id;
            }
        }

        let id = self.alloc_notice_id();
        let item = NoticeItem {
            id,
            key_id: spec.key_id,
            title: spec.title,
            where_label: spec.where_label,
            text: spec.text.clone(),
            tone: spec.tone,
            sticky,
            lasting: spec.lasting,
            count: spec.count,
            progress: spec.progress,
            action: spec.action,
            on_open: spec.on_open,
            avatar_url: spec.avatar_url,
            avatar_initial: spec.avatar_initial,
            remaining_secs: remaining,
            last_tick: None,
            hovered: false,
            dragging: false,
            drag_x: 0.0,
            drag_prev_x: 0.0,
            drag_prev_t: self.clock_secs(),
            drag_vx: 0.0,
        };

        if self.notices.len() >= MAX_NOTICES
            && let Some(pos) = self
                .notices
                .iter()
                .position(|n| !n.sticky && n.action.is_none())
        {
            self.notices.remove(pos);
        }
        if self.notices.len() >= MAX_NOTICES {
            self.notice_runtime.queue.push_back(item);
            if self.notice_runtime.queue.len() > QUEUE_MAX {
                if let Some(pos) = self.notice_runtime.queue.iter().position(|n| !n.sticky) {
                    self.notice_runtime.queue.remove(pos);
                } else {
                    self.notice_runtime.queue.pop_front();
                }
            }
        } else {
            self.notices.push_back(item);
        }
        id
    }

    pub fn promote_waiting_notices(&mut self) {
        while self.notices.len() < MAX_NOTICES {
            let Some(next) = self.notice_runtime.queue.pop_front() else {
                break;
            };
            self.notices.push_back(next);
        }
    }

    pub fn dismiss_notice_by_key(&mut self, key_id: &str) -> bool {
        let mut removed = false;
        let before_q = self.notice_runtime.queue.len();
        self.notice_runtime
            .queue
            .retain(|n| n.key_id.as_deref() != Some(key_id));
        if self.notice_runtime.queue.len() != before_q {
            removed = true;
        }
        if let Some(pos) = self
            .notices
            .iter()
            .position(|n| n.key_id.as_deref() == Some(key_id))
        {
            self.notices.remove(pos);
            self.promote_waiting_notices();
            removed = true;
        }
        removed
    }

    pub fn execute_notice_open(&mut self, id: u64, kind: NoticeOpenKind) {
        self.dismiss_notice(id);
        match kind {
            NoticeOpenKind::OpenDiscord {
                guild_id,
                channel_id,
            } => {
                self.switch_room(Room::Discord);
                if let Some(gid) = guild_id {
                    self.open_discord_guild(&gid);
                    self.open_discord_channel(&channel_id);
                } else {
                    self.open_discord_dm(&channel_id);
                }
            }
        }
    }

    pub fn execute_notice_action(&mut self, kind: NoticeActionKind) {
        match kind {
            NoticeActionKind::RepairAntiCheat {
                notice_key,
                title,
                dependency_id,
            } => {
                self.push_rich_notice(RichNoticeSpec {
                    key_id: Some(notice_key.clone()),
                    title: Some(title.clone()),
                    text: "Installing…".into(),
                    progress: Some(None),
                    sticky: Some(true),
                    lasting: true,
                    ..RichNoticeSpec::default()
                });
                #[cfg(windows)]
                self.call_host_async(
                    "runtimes.install",
                    json!({ "mode": "missing", "ids": [dependency_id] }),
                    move |s, res: Result<Value, String>| {
                        let ok = res
                            .as_ref()
                            .ok()
                            .and_then(|v| v.get("ok").and_then(|b| b.as_bool()))
                            .unwrap_or(false);
                        if ok {
                            s.push_rich_notice(RichNoticeSpec {
                                key_id: Some(notice_key),
                                title: Some(title),
                                text: "Installed".into(),
                                tone: NoticeTone::Good,
                                sticky: Some(false),
                                ..RichNoticeSpec::default()
                            });
                        } else {
                            let failed_msg = res
                                .ok()
                                .and_then(|v| {
                                    v.get("results")
                                        .and_then(|r| r.as_array())
                                        .and_then(|arr| {
                                            arr.iter().find_map(|item| {
                                                (item.get("outcome").and_then(|o| o.as_str())
                                                    == Some("failed"))
                                                .then(|| {
                                                    item.get("message")
                                                        .and_then(|m| m.as_str())
                                                        .map(|s| s.to_string())
                                                })
                                                .flatten()
                                            })
                                        })
                                        .or_else(|| {
                                            v.get("message")
                                                .and_then(|m| m.as_str())
                                                .map(|s| s.to_string())
                                        })
                                })
                                .unwrap_or_else(|| "It couldn’t be installed. Try again.".into());
                            s.push_rich_notice(RichNoticeSpec {
                                key_id: Some(notice_key),
                                title: Some(title),
                                text: failed_msg,
                                tone: NoticeTone::Bad,
                                sticky: Some(true),
                                ..RichNoticeSpec::default()
                            });
                        }
                    },
                );
                #[cfg(not(windows))]
                let _ = dependency_id;
            }
            NoticeActionKind::PlayStoreOffline {
                notice_key,
                title,
                store,
            } => {
                self.push_rich_notice(RichNoticeSpec {
                    key_id: Some(notice_key.clone()),
                    title: Some(title.clone()),
                    text: "Restarting in offline mode…".into(),
                    progress: Some(None),
                    sticky: Some(true),
                    lasting: true,
                    ..RichNoticeSpec::default()
                });
                #[cfg(windows)]
                self.call_host_async(
                    "stores.playOffline",
                    json!({ "store": store }),
                    move |s, res: Result<Value, String>| {
                        let ok = res
                            .as_ref()
                            .ok()
                            .and_then(|v| v.get("ok").and_then(|b| b.as_bool()))
                            .unwrap_or(false);
                        if ok {
                            s.push_rich_notice(RichNoticeSpec {
                                key_id: Some(notice_key),
                                title: Some(title),
                                text: "Offline mode is on".into(),
                                tone: NoticeTone::Good,
                                sticky: Some(false),
                                ..RichNoticeSpec::default()
                            });
                        } else {
                            let msg = res
                                .ok()
                                .and_then(|v| {
                                    v.get("message")
                                        .and_then(|m| m.as_str())
                                        .map(|s| s.to_string())
                                })
                                .unwrap_or_else(|| {
                                    "Couldn’t switch to offline mode. Try again.".into()
                                });
                            s.push_rich_notice(RichNoticeSpec {
                                key_id: Some(notice_key),
                                title: Some(title),
                                text: msg,
                                tone: NoticeTone::Bad,
                                sticky: Some(true),
                                ..RichNoticeSpec::default()
                            });
                        }
                    },
                );
                #[cfg(not(windows))]
                let _ = store;
            }
            NoticeActionKind::InstallAppUpdate => {
                self.start_app_update_install();
            }
            NoticeActionKind::OpenSteamDownloads => {
                #[cfg(windows)]
                self.call_host_async(
                    "steam.downloads",
                    json!({}),
                    |s, res: Result<Value, String>| {
                        let failed = match res {
                            Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => None,
                            Ok(v) => Some(
                                v.get("message")
                                    .and_then(Value::as_str)
                                    .filter(|m| !m.is_empty())
                                    .unwrap_or("Couldn’t open Steam downloads. Make sure Steam is running, then try again.")
                                    .to_string(),
                            ),
                            Err(_) => Some(
                                "Couldn’t open Steam downloads. Make sure Steam is running, then try again."
                                    .into(),
                            ),
                        };
                        if let Some(msg) = failed {
                            s.push_notice(msg, NoticeTone::Bad);
                        }
                    },
                );
            }
        }
    }
}

fn toast_transition() -> Transition {
    let enter = Transition::offset(0.0, 8.0);
    let exit = Transition::offset(0.0, 4.0);
    Transition::asymmetric(enter, exit).springs(SpringPair::new(MOTION_IN, MOTION_IN))
}

fn toast_leading(s: &AppState, item: &NoticeItem, scale: f32) -> El {
    if item.avatar_url.is_some() || item.avatar_initial.is_some() {
        if let Some(ref url) = item.avatar_url
            && let Some(img) = s.discord_remote_image_sized(url, NOTICE_AVATAR, scale)
        {
            return el()
                .size(NOTICE_AVATAR, NOTICE_AVATAR)
                .radius(RADIUS_PILL)
                .clip_rounded(RADIUS_PILL)
                .pixels_fit(img.pixels(), SurfaceFit::Fill);
        }
        let init = item.avatar_initial.clone().unwrap_or_else(|| "?".into());
        return el()
            .size(NOTICE_AVATAR, NOTICE_AVATAR)
            .radius(RADIUS_PILL)
            .fill(selected_fill())
            .center()
            .child(text(init).font(type_section()).color(FG));
    }
    let icon = match item.tone {
        NoticeTone::Good => icon_check(16.0, good()),
        NoticeTone::Bad => icon_alert(16.0, bad()),
        NoticeTone::Neutral if item.progress.is_some() => icon_download(16.0, fg_tertiary()),
        NoticeTone::Neutral => icon_bell(16.0, fg_tertiary()),
    };
    el().size(16.0, 16.0).center().child(icon)
}

fn toast_card(s: &AppState, item: &NoticeItem, scale: f32) -> El {
    let id = item.id;
    let drag_x = item.drag_x;
    let drag_opacity = (1.0 - drag_x.max(0.0) / 220.0).clamp(0.15, 1.0);

    let mut toast = Toast::new(
        format!("notice-{id}"),
        item.title.clone().unwrap_or_else(|| item.text.clone()),
    )
    .wrapping()
    .icon(toast_leading(s, item, scale));
    if item.title.is_some() {
        toast = toast.body(item.text.clone());
        let mut note = Vec::new();
        if item.count > 1 {
            note.push(format!("{} new", item.count));
        }
        note.extend(item.where_label.clone());
        toast = toast.note(note.join(" · "));
    }

    if let Some(ref open_kind) = item.on_open {
        let okind = open_kind.clone();
        let label = item.title.clone().unwrap_or_else(|| item.text.clone());
        toast = toast.main(move |main| {
            focus_rings(
                main.key(format!("notice-open-{id}"))
                    .role("button")
                    .label(label)
                    .focusable(true)
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .press_scale(ROW_PRESS_SCALE)
                    .radius(RADIUS_MENU_ROW)
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT)
                    .on_press(move |s: &mut AppState| s.execute_notice_open(id, okind.clone())),
                RADIUS_MENU_ROW,
            )
        });
    }

    if let Some(ref action) = item.action {
        let confirm_key = format!("notice-act-{id}");
        let armed = action.confirm.is_some() && s.is_confirm_armed(&confirm_key);
        let label = if armed {
            action.confirm.as_deref().unwrap_or(action.label.as_str())
        } else {
            action.label.as_str()
        };
        let act_kind = action.kind.clone();
        let has_confirm = action.confirm.is_some();
        let button = if armed && !action.danger {
            Btn::primary(confirm_key.clone(), label).compact()
        } else {
            toast_action(confirm_key.clone(), label, action.danger)
        }
        .busy(action.busy)
        .on_press_tx(move |s: &mut AppState, tx| {
            if has_confirm && !s.is_confirm_armed(&confirm_key) {
                let deadline = tx.clock() + 3.0;
                s.armed_confirm = Some((confirm_key.clone(), deadline));
                tx.wake_at(deadline);
            } else {
                s.disarm_confirm();
                s.execute_notice_action(act_kind.clone());
            }
        });
        toast = toast.action(button);
    }

    if !item.lasting {
        toast = toast.trailing(
            IconBtn::plain(
                format!("notice-close-{id}"),
                "Dismiss notice",
                icon_close(16.0, fg_secondary()),
            )
            .ground(Ground::Glass)
            .compact()
            .on_press_tx(move |s: &mut AppState, tx| {
                tx.animated();
                s.dismiss_notice(id);
            }),
        );
    }

    if let Some(prog) = item.progress {
        toast = toast.below(
            el().key(format!("notice-progress-{id}"))
                .w_full()
                .child(activity_bar(prog)),
        );
    }

    let mut card = toast
        .build()
        .w(scaled(NOTICE_W))
        .max_h(scaled(220.0))
        .continuous_corners()
        .hit()
        .role(if item.tone == NoticeTone::Bad {
            "alert"
        } else {
            "status"
        })
        .label(item.text.clone())
        .cursor(if item.dragging {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        })
        .offset(drag_x, 0.0)
        .offset_motion(if item.dragging {
            Spring::NONE
        } else {
            MOTION_IN
        })
        .opacity(drag_opacity)
        .opacity_motion(if item.dragging {
            Spring::NONE
        } else {
            MOTION_IN
        })
        .transition(toast_transition())
        .on_hover_change(move |s: &mut AppState, hovering, tx| {
            s.set_notice_hovered(id, hovering, tx);
        });

    if !item.lasting {
        card = card
            .drag_threshold(6.0)
            .on_drag(move |s: &mut AppState, d, tx| match d.phase {
                Phase::Down => {
                    s.begin_notice_drag(id, tx.clock());
                }
                Phase::Move => {
                    let x = rubber_band_swipe_x(d.dx);
                    s.update_notice_drag(id, x, tx.clock());
                }
                Phase::Up => {
                    let cancelled = d.cancelled();
                    tx.animated();
                    s.end_notice_drag(id, cancelled, tx);
                }
            });
    }
    card
}

fn rubber_band_swipe_x(dx: f32) -> f32 {
    if dx >= 0.0 {
        dx
    } else {
        SWIPE_MIN_DX * (1.0 - (-dx.abs() / 48.0).exp())
    }
}

pub fn view(s: &AppState, scale: f32) -> El {
    let gutter = if s.chrome.top_bar_width > 0.0 {
        exo_kit::page_x(s.chrome.top_bar_width)
    } else {
        20.0
    };
    let bottom_inset = if s.room == Room::Music {
        scaled(112.0)
    } else {
        gutter
    };
    col()
        .key("notice-stack")
        .pin(None, None, Some(gutter), Some(bottom_inset))
        .w(scaled(NOTICE_W))
        .gap(CONTROL_GAP)
        .motion(MOTION_IN)
        .children(s.notices.iter().map(|item| toast_card(s, item, scale)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::HostEvent;

    #[test]
    fn notice_stack_keeps_all_three_inside_the_window_at_every_size() {
        for (w, h) in [
            (640.0, 400.0),
            (900.0, 1400.0),
            (2560.0, 1440.0),
            (3840.0, 2160.0),
        ] {
            let mut s = AppState::with_demo_games();
            s.chrome.top_bar_width = w;
            s.chrome.window_height = h;
            s.settings.reduce_motion = true;
            s.apply_host_event(HostEvent::Raw {
                event: "anticheat.missing".into(),
                data: json!({
                    "gameId": "steam:730",
                    "title": "Rust",
                    "name": "Easy Anti-Cheat",
                    "removed": "Apex Legends",
                    "dependencyId": "eac-eos"
                }),
            });
            s.apply_host_event(HostEvent::Raw {
                event: "stores.outage".into(),
                data: json!({
                    "id": "out-1",
                    "store": "steam",
                    "state": "down",
                    "title": "Steam is down",
                    "text": "Steam servers are unreachable.",
                    "canPlayOffline": true
                }),
            });
            s.apply_host_event(HostEvent::Raw {
                event: "discord.notify".into(),
                data: json!({
                    "channelId": "c1",
                    "channelName": "general",
                    "server": "Squad",
                    "author": "Alex",
                    "body": "Queue is up, jump in when you can.",
                    "messageId": "m1"
                }),
            });
            let mut rt =
                rune::Runtime::new(s, crate::shell::view, (w, h), rune::Env::new(true, 1.0));
            for step in 0..6 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            let rect = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key}")).0;
            let stack = rect("notice-stack");
            let inset = exo_kit::page_x(w);
            assert!(
                stack[1] >= 0.0 && stack[1] + stack[3] <= h - inset + 0.5,
                "at {w}x{h}: stack {stack:?} leaves the window (inset {inset})"
            );
            let mut seen = 0;
            for item in &rt.state.notices {
                let key = format!("notice-{}", item.id);
                let card = rect(&key);
                assert!(
                    card[1] + card[3] <= h + 0.5 && card[0] + card[2] <= w + 0.5,
                    "at {w}x{h}: {key} {card:?} leaves the window"
                );
                seen += 1;
            }
            assert_eq!(seen, 3, "at {w}x{h}");
        }
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_notice_stack_proof() {
        use exo_kit::proof::{Proof, out_dir, settle};
        let dir = out_dir("exo-notice-proof");
        let mut proof = Proof::new();
        for size in [
            (640.0, 400.0),
            (900.0, 1400.0),
            (1280.0, 800.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
            (3840.0, 2160.0),
        ] {
            let mut s = AppState::with_demo_games();
            s.chrome.top_bar_width = size.0;
            s.chrome.window_height = size.1;
            s.settings.reduce_motion = true;
            assert!(s.apply_host_event(HostEvent::Raw {
                event: "anticheat.missing".into(),
                data: json!({
                    "gameId": "steam:730",
                    "title": "Rust",
                    "name": "Easy Anti-Cheat",
                    "removed": "Apex Legends",
                    "dependencyId": "eac-eos"
                }),
            }));
            assert!(s.apply_host_event(HostEvent::Raw {
                event: "stores.outage".into(),
                data: json!({
                    "id": "out-1",
                    "store": "steam",
                    "state": "down",
                    "title": "Steam is down",
                    "text": "Steam servers are unreachable.",
                    "canPlayOffline": true
                }),
            }));
            assert!(s.apply_host_event(HostEvent::Raw {
                event: "discord.notify".into(),
                data: json!({
                    "channelId": "c1",
                    "channelName": "general",
                    "server": "Squad",
                    "author": "Alex",
                    "body": "Queue is up, jump in when you can.",
                    "messageId": "m1"
                }),
            }));
            let mut rt = Proof::runtime(s, crate::shell::view, size, 1.0);
            settle(&mut rt);
            for step in 0..6 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            let path = dir.join(format!("notices-{}x{}.png", size.0 as u32, size.1 as u32));
            proof.save(&mut rt, (size.0 as u32, size.1 as u32), &path);
        }
    }

    #[test]
    fn anticheat_missing_event_creates_repair_notice() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "anticheat.missing".into(),
            data: json!({
                "gameId": "steam:730",
                "title": "Rust",
                "name": "Easy Anti-Cheat",
                "removed": "Apex Legends",
                "dependencyId": "eac-eos"
            }),
        }));
        let n = s.notices.back().expect("anticheat notice");
        assert_eq!(
            n.title.as_deref(),
            Some("Easy Anti-Cheat went with Apex Legends")
        );
        assert_eq!(n.text, "Rust needs it to start.");
        assert!(n.sticky);
        assert_eq!(
            n.action.as_ref().map(|a| a.label.as_str()),
            Some("Repair anti-cheat")
        );
    }

    #[test]
    fn store_outage_deduplicates_and_offers_steam_offline_mode() {
        let mut s = AppState::default();
        let down = HostEvent::Raw {
            event: "stores.outage".into(),
            data: json!({
                "id": "out-1",
                "store": "steam",
                "state": "down",
                "title": "Steam is down",
                "text": "Steam servers are unreachable.",
                "canPlayOffline": true
            }),
        };
        assert!(s.apply_host_event(down.clone()));
        assert!(!s.apply_host_event(down.clone()));
        let n = s.notices.back().expect("outage notice");
        let act = n.action.as_ref().expect("offline action");
        assert_eq!(act.label, "Play offline");
        assert_eq!(act.confirm.as_deref(), Some("Restart Steam offline?"));

        let back = HostEvent::Raw {
            event: "stores.outage".into(),
            data: json!({
                "id": "out-1",
                "store": "steam",
                "state": "back",
                "title": "Steam is back",
                "text": "Steam servers are reachable again.",
                "canPlayOffline": false
            }),
        };
        assert!(s.apply_host_event(back));
        assert!(
            s.apply_host_event(down),
            "outage notice must show again after recovery"
        );
    }

    #[test]
    fn stay_for_secs_counts_characters_not_bytes() {
        let ascii = "a".repeat(50);
        let multibyte = "…".repeat(50);
        assert_eq!(
            stay_for_secs(None, None, &ascii, false),
            stay_for_secs(None, None, &multibyte, false),
        );
    }

    #[test]
    fn discord_notify_stacks_per_channel_and_clears_matching_message() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "discord.notify".into(),
            data: json!({
                "channelId": "c1",
                "guildId": "g1",
                "messageId": "m1",
                "author": "Alex",
                "place": "#general",
                "server": "Squad",
                "body": "Ready?"
            }),
        }));
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "discord.notify".into(),
            data: json!({
                "channelId": "c1",
                "guildId": "g1",
                "messageId": "m2",
                "author": "Alex",
                "place": "#general",
                "server": "Squad",
                "body": "Hop on"
            }),
        }));
        assert_eq!(s.notices.len(), 1);
        assert_eq!(s.notices[0].count, 2);
        assert_eq!(
            s.notices[0].where_label.as_deref(),
            Some("#general · Squad")
        );

        assert!(!s.apply_host_event(HostEvent::Raw {
            event: "discord.notifyClear".into(),
            data: json!({ "channelId": "c1", "messageId": "m1" }),
        }));
        assert_eq!(s.notices.len(), 1);

        assert!(s.apply_host_event(HostEvent::Raw {
            event: "discord.notifyClear".into(),
            data: json!({ "channelId": "c1", "messageId": "m2" }),
        }));
        assert!(s.notices.is_empty());
    }

    #[test]
    fn components_failed_and_backup_stopped_push_notices() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "components.failed".into(),
            data: json!({ "feature": "Game Capture" }),
        }));
        assert_eq!(s.notices.len(), 1);
        assert_eq!(
            s.notices[0].text,
            "Game Capture couldn’t be set up. Try again, or restart Exo."
        );
        assert_eq!(s.notices[0].tone, NoticeTone::Bad);

        assert!(s.apply_host_event(HostEvent::Raw {
            event: "backup.stopped".into(),
            data: json!({ "sentence": "Backup paused: drive full.", "since": "2026-11-23" }),
        }));
        assert_eq!(s.notices.len(), 2);
        assert_eq!(s.notices[1].title.as_deref(), Some("Backup stopped"));
        assert!(s.notices[1].lasting);
    }

    #[test]
    fn left_toast_drag_applies_smooth_rubber_band_resistance() {
        assert_eq!(rubber_band_swipe_x(30.0), 30.0);
        assert_eq!(rubber_band_swipe_x(0.0), 0.0);
        let small = rubber_band_swipe_x(-12.0);
        let medium = rubber_band_swipe_x(-48.0);
        let large = rubber_band_swipe_x(-240.0);
        assert!(small < 0.0 && small > medium);
        assert!(medium > large && large > SWIPE_MIN_DX);
    }

    #[test]
    fn notice_tone_comes_from_the_host_reason_not_the_message() {
        use exo_rpc::ACTION_REASON_TEST_INSTANCE;
        assert_eq!(
            super::notice_tone_for_reason(Some(ACTION_REASON_TEST_INSTANCE), NoticeTone::Bad),
            NoticeTone::Neutral
        );
        assert_eq!(
            super::notice_tone_for_reason(None, NoticeTone::Bad),
            NoticeTone::Bad
        );
        assert_eq!(
            super::notice_tone_for_reason(Some("other"), NoticeTone::Bad),
            NoticeTone::Bad
        );
    }
}
