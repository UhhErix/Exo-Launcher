use crate::discord_admin::DiscordAdminState;
use crate::discord_chat_state::{ChatDrawer, DiscordChatState};
use crate::discord_settings::DiscordSettingsState;
use crate::discord_voice_state::DiscordVoiceUiState;
use crate::state::{AppState, ContextMenuTarget, HostStatus, Room};
use exo_rpc::discord_types::{
    DISCORD_SNAPSHOT_VERSION, DiscordDiskSnapshot, DiscordGuildRows, DiscordRestricted,
    DiscordRoleBrief, DiscordThreadSummary,
};
use exo_rpc::{
    ActionResult, DiscordAccountItem, DiscordAccountsReply, DiscordChangedEvent, DiscordChannel,
    DiscordChannels, DiscordDm, DiscordDmMember, DiscordFriend, DiscordFriendActionReply,
    DiscordFriendsReply, DiscordGuild, DiscordHome, DiscordMe, DiscordMember, DiscordMemberItem,
    DiscordMemberList, DiscordMessagesReply, DiscordPresenceEvent, DiscordProfileReply,
    DiscordRailItem, DiscordRich, DiscordSignInStep, DiscordStateEvent, DiscordStatus,
    DiscordTtsEvent, DiscordUnreadChannel, DiscordUnreadEvent, DiscordUnreadsReply, DiscordUser,
    DiscordVoice, DiscordVoiceMember, DiscordVoiceReply, FriendsBadgeReply,
    METHOD_DISCORD_ACCOUNTS, METHOD_DISCORD_CHANNEL, METHOD_DISCORD_CHANNELS,
    METHOD_DISCORD_FRIEND, METHOD_DISCORD_FRIENDS, METHOD_DISCORD_HOME, METHOD_DISCORD_MARK_READ,
    METHOD_DISCORD_MEMBERS, METHOD_DISCORD_MESSAGES, METHOD_DISCORD_PROFILE, METHOD_DISCORD_RING,
    METHOD_DISCORD_SERVER, METHOD_DISCORD_SET_STATUS, METHOD_DISCORD_SIGN_IN,
    METHOD_DISCORD_SIGN_OUT, METHOD_DISCORD_STATUS, METHOD_DISCORD_STREAM, METHOD_DISCORD_UNREADS,
    METHOD_DISCORD_VIEW, METHOD_DISCORD_VOICE, METHOD_FRIENDS_BADGE,
};
use rune::{ScrollPos, TextEdit, Tx, WheelEvent};
use serde_json::json;
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const DISCORD_SNAPSHOT_FILENAME: &str = "rune-discord-snapshot.json";
const DISCORD_SNAPSHOT_MIN_INTERVAL: Duration = Duration::from_secs(30);
const DISCORD_READY_BURST_SUPPRESS: Duration = Duration::from_millis(250);
const DISCORD_PREFETCH_WORKERS: usize = 6;
const DISCORD_MEMBERS_PAGE_THROTTLE: Duration = Duration::from_secs(4);

pub(crate) fn members_page_bucket_to_request(
    ml: &DiscordMemberList,
    visible: std::ops::Range<usize>,
) -> Option<usize> {
    let total = ml.rows.unwrap_or(ml.items.len() as i32).max(0) as usize;
    if total <= 100 {
        return None;
    }
    let start = visible.start.min(total.saturating_sub(1));
    let end = visible.end.saturating_add(20).min(total);
    let missing =
        (start..end).find(|&idx| ml.items.get(idx).and_then(|item| item.as_ref()).is_none())?;
    Some((missing / 100) * 100)
}

pub(crate) fn read_discord_snapshot(path: &Path) -> Option<DiscordDiskSnapshot> {
    let bytes = std::fs::read(path).ok()?;
    let snap: DiscordDiskSnapshot = serde_json::from_slice(&bytes).ok()?;
    if snap.version != DISCORD_SNAPSHOT_VERSION || snap.home.me.is_none() {
        return None;
    }
    Some(snap)
}

#[cfg(test)]
pub(crate) fn write_discord_snapshot(
    snap: &DiscordDiskSnapshot,
    path: &Path,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let data = serde_json::to_vec(snap)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &data)?;
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscordPlace {
    Home,
    Messages,
    Servers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscordFriendsTab {
    Online,
    All,
    Pending,
    Blocked,
}

impl DiscordFriendsTab {
    pub const ALL: [Self; 4] = [Self::Online, Self::All, Self::Pending, Self::Blocked];

    pub fn key(self) -> &'static str {
        match self {
            Self::Online => "dc-friends-tab-online",
            Self::All => "dc-friends-tab-all",
            Self::Pending => "dc-friends-tab-pending",
            Self::Blocked => "dc-friends-tab-blocked",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Online => "Online",
            Self::All => "All",
            Self::Pending => "Pending",
            Self::Blocked => "Blocked",
        }
    }

    pub fn section_label(self) -> &'static str {
        match self {
            Self::Online => "Online",
            Self::All => "All friends",
            Self::Pending => "Pending",
            Self::Blocked => "Blocked",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscordSettingsPage {
    Account,
    Profiles,
    Voice,
    Chat,
    Notifications,
    Privacy,
    Keybinds,
    ConnectedApps,
}

impl DiscordSettingsPage {
    pub const ALL: [Self; 8] = [
        Self::Voice,
        Self::Chat,
        Self::Notifications,
        Self::Privacy,
        Self::Account,
        Self::Profiles,
        Self::ConnectedApps,
        Self::Keybinds,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Account => "dc-set-nav-account",
            Self::Profiles => "dc-set-nav-profiles",
            Self::Voice => "dc-set-nav-voice",
            Self::Chat => "dc-set-nav-chat",
            Self::Notifications => "dc-set-nav-notifications",
            Self::Privacy => "dc-set-nav-privacy",
            Self::Keybinds => "dc-set-nav-keybinds",
            Self::ConnectedApps => "dc-set-nav-apps",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Profiles => "Profiles",
            Self::Voice => "Voice and video",
            Self::Chat => "Chat",
            Self::Notifications => "Notifications",
            Self::Privacy => "Privacy",
            Self::Keybinds => "Keybinds",
            Self::ConnectedApps => "Connected apps",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscordServerHoverTarget {
    Guild(String),
    Folder(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordServerHoverCard {
    pub target: DiscordServerHoverTarget,
    pub anchor_key: String,
    pub classic: bool,
}

pub struct DiscordState {
    pub status: DiscordStatus,
    pub signin: Option<DiscordSignInStep>,
    pub accounts: Vec<DiscordAccountItem>,
    pub home: DiscordHome,
    pub friends: Vec<DiscordFriend>,
    pub blocked: Vec<DiscordRestricted>,
    pub unreads: Vec<DiscordUnreadChannel>,
    pub voice: DiscordVoice,
    pub speaking: HashSet<String>,
    pub place: DiscordPlace,
    pub friends_tab: DiscordFriendsTab,
    pub active_dm_id: Option<String>,
    pub active_guild_id: Option<String>,
    pub active_channel_id: Option<String>,
    pub topic_expanded_channel: Option<String>,
    pub channels_by_guild: HashMap<String, DiscordChannels>,
    pub members_by_guild: HashMap<String, DiscordMemberList>,
    pub collapsed_categories: HashSet<String>,
    pub expanded_folders: HashSet<String>,
    pub show_members: bool,
    pub status_menu_open: bool,
    pub accounts_menu_open: bool,
    pub add_friend_open: bool,
    pub dm_search_open: bool,
    pub shop_open: bool,
    pub inbox_open: bool,
    pub settings_open: bool,
    pub settings_page: DiscordSettingsPage,
    pub custom_status: Option<String>,
    pub custom_status_open: bool,
    pub custom_status_input: TextEdit,
    pub pinned_dm_overrides: HashSet<String>,
    pub unpinned_dm_overrides: HashSet<String>,
    pub hide_muted_guilds: HashSet<String>,
    pub ignored_users: HashSet<String>,
    pub chat_compact: bool,
    pub show_embeds: bool,
    pub developer_mode: bool,
    pub search_query: TextEdit,
    pub dm_search_query: TextEdit,
    pub add_friend_input: TextEdit,
    pub revealed_spoilers: HashSet<String>,
    pub link_confirm: Option<String>,
    pub chat: DiscordChatState,
    pub voice_ui: DiscordVoiceUiState,
    pub settings_ext: DiscordSettingsState,
    pub admin: DiscordAdminState,
    pub friends_badge_count: i32,
    pub profiles_by_user: HashMap<String, DiscordProfileReply>,
    pub mutual_friends_by_user: HashMap<String, Vec<DiscordUser>>,
    pub profile_note_user: Option<String>,
    pub profile_note_input: TextEdit,
    pub hydrated_dm_lines: HashSet<String>,
    pub loaded: bool,
    pub warmed: bool,
    pub snapshot_hydrated: bool,
    pub snapshot_epoch: u32,
    pub from_snapshot: bool,
    pub refresh_pending: u8,
    pub refresh_queued: bool,
    pub last_ready_refresh_at: Option<Instant>,
    pub prefetched_urls: HashSet<String>,
    pub prefetching_urls: HashSet<String>,
    pub warmed_image_urls: HashSet<String>,
    pub(crate) channels_rev: u64,
    pub(crate) members_requested_at: HashMap<String, (usize, Instant)>,
    pub(crate) last_snapshot_saved_at: Option<Instant>,
    pub(crate) last_snapshot_hash: Option<u64>,
    pub band_scroll: Rc<Cell<ScrollPos>>,
    pub band_wrap_width: f32,
    pub band_can_left: bool,
    pub band_can_right: bool,
    pub band_scroll_target: Option<f32>,
    pub band_revealed_guild: Option<String>,
    pub band_recheck_reveal: bool,
    pub server_hover_card: Option<DiscordServerHoverCard>,
    pub server_hover_icon_inside: bool,
    pub server_hover_card_inside: bool,
    pub server_hover_from_focus: bool,
}

impl DiscordState {
    pub fn empty() -> Self {
        Self {
            status: DiscordStatus {
                state: "off".into(),
                message: None,
                signed_in: false,
            },
            signin: None,
            accounts: Vec::new(),
            home: DiscordHome::default(),
            friends: Vec::new(),
            blocked: Vec::new(),
            unreads: Vec::new(),
            voice: DiscordVoice {
                state: "off".into(),
                ..Default::default()
            },
            speaking: HashSet::new(),
            place: DiscordPlace::Home,
            friends_tab: DiscordFriendsTab::Online,
            active_dm_id: None,
            active_guild_id: None,
            active_channel_id: None,
            topic_expanded_channel: None,
            channels_by_guild: HashMap::new(),
            members_by_guild: HashMap::new(),
            collapsed_categories: HashSet::new(),
            expanded_folders: HashSet::new(),
            show_members: true,
            status_menu_open: false,
            accounts_menu_open: false,
            add_friend_open: false,
            dm_search_open: false,
            shop_open: false,
            inbox_open: false,
            settings_open: false,
            settings_page: DiscordSettingsPage::Account,
            custom_status: None,
            custom_status_open: false,
            custom_status_input: TextEdit::default(),
            pinned_dm_overrides: HashSet::new(),
            unpinned_dm_overrides: HashSet::new(),
            hide_muted_guilds: HashSet::new(),
            ignored_users: HashSet::new(),
            chat_compact: false,
            show_embeds: true,
            developer_mode: false,
            search_query: TextEdit::default(),
            dm_search_query: TextEdit::default(),
            add_friend_input: TextEdit::default(),
            revealed_spoilers: HashSet::new(),
            link_confirm: None,
            chat: DiscordChatState::empty(),
            voice_ui: DiscordVoiceUiState::empty(),
            settings_ext: DiscordSettingsState::empty(),
            admin: DiscordAdminState::empty(),
            friends_badge_count: 0,
            profiles_by_user: HashMap::new(),
            mutual_friends_by_user: HashMap::new(),
            profile_note_user: None,
            profile_note_input: TextEdit::default(),
            hydrated_dm_lines: HashSet::new(),
            loaded: false,
            warmed: false,
            snapshot_hydrated: false,
            snapshot_epoch: 0,
            from_snapshot: false,
            refresh_pending: 0,
            refresh_queued: false,
            last_ready_refresh_at: None,
            prefetched_urls: HashSet::new(),
            prefetching_urls: HashSet::new(),
            warmed_image_urls: HashSet::new(),
            channels_rev: 0,
            members_requested_at: HashMap::new(),
            last_snapshot_saved_at: None,
            last_snapshot_hash: None,
            band_scroll: Rc::new(Cell::new(ScrollPos::default())),
            band_wrap_width: 0.0,
            band_can_left: false,
            band_can_right: false,
            band_scroll_target: None,
            band_revealed_guild: None,
            band_recheck_reveal: false,
            server_hover_card: None,
            server_hover_icon_inside: false,
            server_hover_card_inside: false,
            server_hover_from_focus: false,
        }
    }

    pub fn demo() -> Self {
        let mut s = Self::empty();
        s.chat = DiscordChatState::demo();
        s.voice_ui = DiscordVoiceUiState::demo();
        s.status = DiscordStatus {
            state: "ready".into(),
            message: None,
            signed_in: true,
        };
        s.loaded = true;
        s.accounts = vec![
            DiscordAccountItem {
                id: "100001".into(),
                name: "Erix".into(),
                avatar: None,
                current: true,
            },
            DiscordAccountItem {
                id: "100002".into(),
                name: "ErixAlt".into(),
                avatar: None,
                current: false,
            },
        ];
        s.home = DiscordHome {
            me: Some(DiscordMe {
                id: "100001".into(),
                name: "Erix".into(),
                avatar: None,
                status: Some("online".into()),
                look: None,
            }),
            dms: vec![
                DiscordDm {
                    id: "dm-ada".into(),
                    name: "Ada".into(),
                    avatar: None,
                    last_at: Some(1_760_000_000_000),
                    line: Some("Queueing Premier in 5?".into()),
                    look: None,
                    group: false,
                    owner_id: None,
                    members: None,
                    unread: true,
                    mentions: 2,
                    muted: false,
                    status: Some("online".into()),
                    user_id: Some("200001".into()),
                    username: Some("ada".into()),
                    subtitle: Some("Playing Counter-Strike 2".into()),
                    call: None,
                    request: false,
                    spam: false,
                },
                DiscordDm {
                    id: "dm-squad".into(),
                    name: "Night Shift Squad".into(),
                    avatar: None,
                    last_at: Some(1_759_999_000_000),
                    line: Some("Kai: dropping hot on Mirage".into()),
                    look: None,
                    group: true,
                    owner_id: Some("100001".into()),
                    members: Some(vec![
                        DiscordDmMember {
                            id: "200001".into(),
                            name: "Ada".into(),
                            username: Some("ada".into()),
                            avatar: None,
                            status: "online".into(),
                        },
                        DiscordDmMember {
                            id: "200002".into(),
                            name: "Kai".into(),
                            username: Some("kai".into()),
                            avatar: None,
                            status: "online".into(),
                        },
                        DiscordDmMember {
                            id: "200003".into(),
                            name: "Mina".into(),
                            username: Some("mina".into()),
                            avatar: None,
                            status: "dnd".into(),
                        },
                    ]),
                    unread: true,
                    mentions: 0,
                    muted: false,
                    status: None,
                    user_id: None,
                    username: None,
                    subtitle: Some("4 members".into()),
                    call: Some(vec![
                        DiscordVoiceMember {
                            id: "200001".into(),
                            name: "Ada".into(),
                            ..Default::default()
                        },
                        DiscordVoiceMember {
                            id: "200002".into(),
                            name: "Kai".into(),
                            ..Default::default()
                        },
                    ]),
                    request: false,
                    spam: false,
                },
                DiscordDm {
                    id: "dm-mina".into(),
                    name: "Mina".into(),
                    avatar: None,
                    last_at: Some(1_759_995_000_000),
                    line: Some("Cyberpunk 2077 path tracing hits 110 FPS".into()),
                    look: None,
                    group: false,
                    owner_id: None,
                    members: None,
                    unread: false,
                    mentions: 0,
                    muted: false,
                    status: Some("dnd".into()),
                    user_id: Some("200003".into()),
                    username: Some("mina".into()),
                    subtitle: Some("Playing Cyberpunk 2077".into()),
                    call: None,
                    request: false,
                    spam: false,
                },
                DiscordDm {
                    id: "dm-sol".into(),
                    name: "Sol".into(),
                    avatar: None,
                    last_at: Some(1_759_980_000_000),
                    line: Some("Sent the Wooting profile".into()),
                    look: None,
                    group: false,
                    owner_id: None,
                    members: None,
                    unread: false,
                    mentions: 0,
                    muted: true,
                    status: Some("idle".into()),
                    user_id: Some("200004".into()),
                    username: Some("sol".into()),
                    subtitle: Some("Listening to Spotify".into()),
                    call: None,
                    request: false,
                    spam: false,
                },
            ],
            guilds: vec![
                DiscordGuild {
                    id: "g-exo".into(),
                    name: "Exo HQ".into(),
                    icon: None,
                    muted: false,
                    unread: true,
                    mentions: 3,
                    banner: None,
                    in_voice: 3,
                    owner: true,
                    ..Default::default()
                },
                DiscordGuild {
                    id: "g-fps".into(),
                    name: "Aim Lab & CS2".into(),
                    icon: None,
                    muted: false,
                    unread: true,
                    mentions: 0,
                    banner: None,
                    in_voice: 2,
                    owner: false,
                    ..Default::default()
                },
                DiscordGuild {
                    id: "g-hw".into(),
                    name: "Hardware & Tuning".into(),
                    icon: None,
                    muted: false,
                    unread: false,
                    mentions: 0,
                    banner: None,
                    in_voice: 0,
                    owner: false,
                    ..Default::default()
                },
                DiscordGuild {
                    id: "g-indie".into(),
                    name: "Co-op Nights".into(),
                    icon: None,
                    muted: true,
                    unread: false,
                    mentions: 0,
                    banner: None,
                    in_voice: 1,
                    owner: false,
                    ..Default::default()
                },
            ],
            rail: vec![
                DiscordRailItem {
                    id: None,
                    name: None,
                    color: None,
                    guild_ids: vec!["g-exo".into()],
                },
                DiscordRailItem {
                    id: Some("f-games".into()),
                    name: Some("Gaming".into()),
                    color: Some(0x30d158),
                    guild_ids: vec!["g-fps".into(), "g-indie".into()],
                },
                DiscordRailItem {
                    id: None,
                    name: None,
                    color: None,
                    guild_ids: vec!["g-hw".into()],
                },
            ],
            blocked: Vec::new(),
            ignored: Vec::new(),
        };
        s.friends = vec![
            DiscordFriend {
                id: "200001".into(),
                name: "Ada".into(),
                username: Some("ada".into()),
                avatar: None,
                look: None,
                kind: "friend".into(),
                status: "online".into(),
                activity: Some("Counter-Strike 2".into()),
                activity_type: Some(0),
                rich: Some(DiscordRich {
                    activity_type: 0,
                    name: "Counter-Strike 2".into(),
                    details: Some("Premier · Mirage (9–6)".into()),
                    state: Some("In a squad (2 of 5)".into()),
                    start: None,
                    end: None,
                    sync_id: None,
                    uri: None,
                    image: None,
                    through_exo: true,
                }),
                prep: None,
                dm_id: Some("dm-ada".into()),
            },
            DiscordFriend {
                id: "200002".into(),
                name: "Kai".into(),
                username: Some("kai".into()),
                avatar: None,
                look: None,
                kind: "friend".into(),
                status: "online".into(),
                activity: Some("Counter-Strike 2".into()),
                activity_type: Some(0),
                rich: Some(DiscordRich {
                    activity_type: 0,
                    name: "Counter-Strike 2".into(),
                    details: Some("Premier · Mirage (9–6)".into()),
                    state: None,
                    start: None,
                    end: None,
                    sync_id: None,
                    uri: None,
                    image: None,
                    through_exo: true,
                }),
                prep: None,
                dm_id: None,
            },
            DiscordFriend {
                id: "200003".into(),
                name: "Mina".into(),
                username: Some("mina".into()),
                avatar: None,
                look: None,
                kind: "friend".into(),
                status: "dnd".into(),
                activity: Some("Cyberpunk 2077".into()),
                activity_type: Some(0),
                rich: Some(DiscordRich {
                    activity_type: 0,
                    name: "Cyberpunk 2077".into(),
                    details: Some("Dogtown · Phantom Liberty".into()),
                    state: None,
                    start: None,
                    end: None,
                    sync_id: None,
                    uri: None,
                    image: None,
                    through_exo: false,
                }),
                prep: None,
                dm_id: Some("dm-mina".into()),
            },
            DiscordFriend {
                id: "200004".into(),
                name: "Sol".into(),
                username: Some("sol".into()),
                avatar: None,
                look: None,
                kind: "friend".into(),
                status: "idle".into(),
                activity: Some("Midnight City — M83".into()),
                activity_type: Some(2),
                rich: None,
                prep: None,
                dm_id: Some("dm-sol".into()),
            },
            DiscordFriend {
                id: "200005".into(),
                name: "Devon".into(),
                username: Some("devon".into()),
                avatar: None,
                look: None,
                kind: "incoming".into(),
                status: "online".into(),
                activity: None,
                activity_type: None,
                rich: None,
                prep: None,
                dm_id: None,
            },
        ];
        let mut demo_roles = HashMap::new();
        demo_roles.insert(
            "900001".into(),
            DiscordRoleBrief {
                name: "Squad".into(),
                color: Some("#3dd68c".into()),
            },
        );
        s.channels_by_guild.insert(
            "g-exo".into(),
            DiscordChannels {
                name: Some("Exo HQ".into()),
                icon: None,
                banner: None,
                hide_muted: false,
                events: 1,
                can_manage: false,
                can_manage_events: false,
                rows: Some(DiscordGuildRows {
                    guide: true,
                    events: true,
                    browse: true,
                    members: true,
                }),
                threads: vec![DiscordThreadSummary {
                    id: "thr-strats".into(),
                    name: "Mirage smoke lineup".into(),
                    parent_id: "ch-general".into(),
                    joined: true,
                    unread: true,
                    ..Default::default()
                }],
                features: Vec::new(),
                opt_in: false,
                moderation: None,
                roles: demo_roles,
                channels: vec![
                    DiscordChannel {
                        id: "cat-core".into(),
                        name: "Core".into(),
                        channel_type: 4,
                        kind: "category".into(),
                        ..Default::default()
                    },
                    DiscordChannel {
                        id: "ch-general".into(),
                        name: "general".into(),
                        channel_type: 0,
                        kind: "text".into(),
                        topic: Some("Squad chat, match plans, and game nights".into()),
                        unread: true,
                        mentions: 2,
                        can_read: Some(true),
                        can_send: Some(true),
                        ..Default::default()
                    },
                    DiscordChannel {
                        id: "ch-builds".into(),
                        name: "updates".into(),
                        channel_type: 0,
                        kind: "text".into(),
                        topic: Some("Patch notes, server news, and schedule updates".into()),
                        unread: true,
                        mentions: 1,
                        can_read: Some(true),
                        can_send: Some(true),
                        ..Default::default()
                    },
                    DiscordChannel {
                        id: "ch-clips".into(),
                        name: "clips".into(),
                        channel_type: 15,
                        kind: "forum".into(),
                        topic: Some("Highlights, funny plays, and clip shares".into()),
                        can_read: Some(true),
                        can_send: Some(true),
                        ..Default::default()
                    },
                    DiscordChannel {
                        id: "cat-voice".into(),
                        name: "Voice Channels".into(),
                        channel_type: 4,
                        kind: "category".into(),
                        ..Default::default()
                    },
                    DiscordChannel {
                        id: "vc-lounge".into(),
                        name: "Main Lounge".into(),
                        channel_type: 2,
                        kind: "voice".into(),
                        status: Some("Premier warmups".into()),
                        user_limit: Some(5),
                        can_connect: Some(true),
                        members: Some(vec![
                            DiscordVoiceMember {
                                id: "200001".into(),
                                name: "Ada".into(),
                                ..Default::default()
                            },
                            DiscordVoiceMember {
                                id: "200002".into(),
                                name: "Kai".into(),
                                stream: true,
                                ..Default::default()
                            },
                            DiscordVoiceMember {
                                id: "200004".into(),
                                name: "Sol".into(),
                                mute: true,
                                ..Default::default()
                            },
                        ]),
                        ..Default::default()
                    },
                    DiscordChannel {
                        id: "vc-duo".into(),
                        name: "Duo Queue".into(),
                        channel_type: 2,
                        kind: "voice".into(),
                        user_limit: Some(2),
                        can_connect: Some(true),
                        members: Some(Vec::new()),
                        ..Default::default()
                    },
                ],
            },
        );
        s.members_by_guild.insert(
            "g-exo".into(),
            DiscordMemberList {
                online: 4,
                total: 7,
                rows: Some(9),
                items: vec![
                    Some(DiscordMemberItem::Group {
                        group: "Founders".into(),
                        count: 2,
                    }),
                    Some(DiscordMemberItem::Member(DiscordMember {
                        id: "100001".into(),
                        name: "Erix".into(),
                        color: Some("#30d158".into()),
                        status: "online".into(),
                        activity: Some("Playing Counter-Strike 2".into()),
                        owner: true,
                        ..Default::default()
                    })),
                    Some(DiscordMemberItem::Member(DiscordMember {
                        id: "200001".into(),
                        name: "Ada".into(),
                        color: Some("#64d2ff".into()),
                        status: "online".into(),
                        activity: Some("Playing Counter-Strike 2".into()),
                        in_voice: Some("vc-lounge".into()),
                        ..Default::default()
                    })),
                    Some(DiscordMemberItem::Group {
                        group: "Online".into(),
                        count: 2,
                    }),
                    Some(DiscordMemberItem::Member(DiscordMember {
                        id: "200002".into(),
                        name: "Kai".into(),
                        color: Some("#ffd60a".into()),
                        status: "online".into(),
                        activity: Some("Playing Counter-Strike 2".into()),
                        in_voice: Some("vc-lounge".into()),
                        ..Default::default()
                    })),
                    Some(DiscordMemberItem::Member(DiscordMember {
                        id: "200003".into(),
                        name: "Mina".into(),
                        color: Some("#ff9f0a".into()),
                        status: "dnd".into(),
                        activity: Some("Playing Cyberpunk 2077".into()),
                        ..Default::default()
                    })),
                    Some(DiscordMemberItem::Group {
                        group: "Offline".into(),
                        count: 2,
                    }),
                    Some(DiscordMemberItem::Member(DiscordMember {
                        id: "200006".into(),
                        name: "Exo Bot".into(),
                        bot: true,
                        status: "offline".into(),
                        ..Default::default()
                    })),
                    Some(DiscordMemberItem::Member(DiscordMember {
                        id: "200007".into(),
                        name: "Kira".into(),
                        status: "offline".into(),
                        ..Default::default()
                    })),
                ],
            },
        );
        s.speaking.insert("200001".into());
        s.active_dm_id = Some("dm-ada".into());
        s
    }

    pub fn unread_dm_count(&self) -> usize {
        self.home
            .dms
            .iter()
            .filter(|d| d.unread && !d.muted)
            .count()
    }

    pub fn total_dm_mentions(&self) -> i32 {
        self.home.dms.iter().map(|d| d.mentions).sum()
    }

    pub fn active_guild(&self) -> Option<&DiscordGuild> {
        let id = self.active_guild_id.as_deref()?;
        self.home.guilds.iter().find(|g| g.id == id)
    }

    pub fn active_dm(&self) -> Option<&DiscordDm> {
        let id = self.active_dm_id.as_deref()?;
        self.home.dms.iter().find(|d| d.id == id)
    }

    pub fn active_channel(&self) -> Option<&DiscordChannel> {
        let gid = self.active_guild_id.as_deref()?;
        let cid = self.active_channel_id.as_deref()?;
        self.channels_by_guild
            .get(gid)?
            .channels
            .iter()
            .find(|c| c.id == cid)
    }

    pub fn voice_channel_label(&self) -> String {
        if let Some(ref cid) = self.voice.channel_id {
            if let Some(ref gid) = self.voice.guild_id {
                if let Some(ch) = self
                    .channels_by_guild
                    .get(gid)
                    .and_then(|c| c.channels.iter().find(|ch| ch.id == *cid))
                {
                    let gname = self
                        .home
                        .guilds
                        .iter()
                        .find(|g| g.id == *gid)
                        .map(|g| g.name.as_str())
                        .unwrap_or("Server");
                    return format!("{} · {}", ch.name, gname);
                }
            } else if let Some(dm) = self.home.dms.iter().find(|d| d.id == *cid) {
                return format!("Call with {}", dm.name);
            }
        }
        "Voice channel".into()
    }
}

impl AppState {
    pub(crate) fn discord_snapshot_path(&self) -> Option<PathBuf> {
        self.remote_cache_dir
            .as_ref()
            .and_then(|d| d.parent())
            .map(|p| p.join(DISCORD_SNAPSHOT_FILENAME))
    }

    pub(crate) fn hydrate_discord_snapshot(&mut self) {
        if self.discord.snapshot_hydrated || self.discord.home.me.is_some() {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.discord.snapshot_hydrated = true;
        let Some(path) = self.discord_snapshot_path() else {
            return;
        };
        let epoch = self.discord.snapshot_epoch;
        std::thread::Builder::new()
            .name("exo-dc-snap-read".into())
            .spawn(move || {
                if let Some(snap) = read_discord_snapshot(&path) {
                    handle.update_if(move |s, _| s.apply_discord_snapshot(snap, epoch));
                }
            })
            .ok();
    }

    pub(crate) fn apply_discord_snapshot(&mut self, snap: DiscordDiskSnapshot, epoch: u32) -> bool {
        if epoch != self.discord.snapshot_epoch || self.discord.home.me.is_some() {
            return false;
        }
        self.discord.home = snap.home;
        self.discord.friends = snap.friends;
        self.discord.blocked = snap.blocked;
        if self.discord.accounts.is_empty() {
            self.discord.accounts = snap.accounts;
        }
        self.discord.unreads = snap.unreads;
        if self.discord.active_dm_id.is_none() {
            self.discord.active_dm_id = self.default_dm_id();
        }
        self.discord.from_snapshot = true;
        self.discord.loaded = true;
        if let Some(u) = self
            .discord
            .home
            .me
            .as_ref()
            .and_then(|m| m.avatar.as_deref())
            .map(str::to_string)
        {
            self.clear_discord_image_failure(&u);
        }
        self.prefetch_discord_images();
        true
    }

    pub(crate) fn save_discord_snapshot(&mut self) {
        if self.discord.home.me.is_none() || self.discord.from_snapshot {
            return;
        }
        if let Some(last) = self.discord.last_snapshot_saved_at
            && last.elapsed() < DISCORD_SNAPSHOT_MIN_INTERVAL
        {
            return;
        }
        let Some(path) = self.discord_snapshot_path() else {
            return;
        };
        let snap = DiscordDiskSnapshot {
            version: DISCORD_SNAPSHOT_VERSION,
            home: self.discord.home.clone(),
            friends: self.discord.friends.clone(),
            blocked: self.discord.blocked.clone(),
            accounts: self.discord.accounts.clone(),
            unreads: self.discord.unreads.clone(),
        };
        let Ok(data) = serde_json::to_vec(&snap) else {
            return;
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&data, &mut hasher);
        let digest = std::hash::Hasher::finish(&hasher);
        if self.discord.last_snapshot_hash == Some(digest) {
            self.discord.last_snapshot_saved_at = Some(Instant::now());
            return;
        }
        self.discord.last_snapshot_hash = Some(digest);
        self.discord.last_snapshot_saved_at = Some(Instant::now());
        std::thread::Builder::new()
            .name("exo-dc-snap".into())
            .spawn(move || {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let tmp = path.with_extension("json.tmp");
                if std::fs::write(&tmp, &data).is_ok() && std::fs::rename(&tmp, &path).is_err() {
                    let _ = std::fs::remove_file(&path);
                    let _ = std::fs::rename(&tmp, &path);
                }
            })
            .ok();
    }

    pub(crate) fn clear_discord_snapshot(&mut self) {
        self.discord.from_snapshot = false;
        self.discord.snapshot_epoch = self.discord.snapshot_epoch.wrapping_add(1);
        self.discord.home = DiscordHome::default();
        self.discord.friends.clear();
        self.discord.blocked.clear();
        self.discord.unreads.clear();
        self.discord.active_dm_id = None;
        self.discord.active_guild_id = None;
        self.discord.active_channel_id = None;
        self.discord.channels_by_guild.clear();
        self.discord.channels_rev = self.discord.channels_rev.wrapping_add(1);
        self.discord.members_by_guild.clear();
        self.discord.members_requested_at.clear();
        self.discord.last_snapshot_saved_at = None;
        self.discord.last_snapshot_hash = None;
        self.close_discord_server_hover();
        if let Some(path) = self.discord_snapshot_path() {
            std::thread::Builder::new()
                .name("exo-dc-snap-clear".into())
                .spawn(move || {
                    let _ = std::fs::remove_file(path);
                })
                .ok();
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn warm_discord(&mut self) {
        self.hydrate_discord_snapshot();
        if self.status != HostStatus::Connected {
            return;
        }
        if self.discord.warmed {
            return;
        }
        self.discord.warmed = true;
        let already_ready = self.discord.status.state == "ready";
        if already_ready {
            self.refresh_discord_home();
            if !self.discord.settings_ext.user_loaded {
                self.load_discord_user_settings();
            }
            if self.discord.shop_open
                && self.discord.settings_ext.account.is_none()
                && !self.discord.settings_ext.account_loading
            {
                self.load_discord_account();
            }
        }
        self.fetch_discord_bootstrap_wave(already_ready);
    }

    pub fn load_discord_room(&mut self) {
        self.hydrate_discord_snapshot();
        self.announce_hardware_video_decode();
        if self.status != HostStatus::Connected {
            return;
        }
        self.discord.warmed = true;
        let already_ready = self.discord.status.state == "ready";
        if already_ready {
            self.refresh_discord_home();
            if !self.discord.settings_ext.user_loaded {
                self.load_discord_user_settings();
            }
            if self.discord.shop_open
                && self.discord.settings_ext.account.is_none()
                && !self.discord.settings_ext.account_loading
            {
                self.load_discord_account();
            }
        }
        self.fetch_discord_bootstrap_wave(already_ready);
    }

    fn fetch_discord_bootstrap_wave(&mut self, already_refreshed: bool) {
        #[cfg(not(windows))]
        let _ = already_refreshed;
        #[cfg(windows)]
        {
            self.call_host_async(
                METHOD_DISCORD_STATUS,
                json!({ "connect": true }),
                move |s, res: Result<DiscordStatus, String>| {
                    if let Ok(st) = res {
                        let ready = st.state == "ready";
                        let signed_out = st.state == "signedOut" && !st.signed_in;
                        s.discord.status = st;
                        s.discord.loaded = true;
                        if signed_out {
                            s.clear_discord_snapshot();
                            if s.room == Room::Discord && s.discord.signin.is_none() {
                                s.start_discord_signin();
                            }
                        } else if ready {
                            if !already_refreshed {
                                s.refresh_discord_home();
                                s.load_discord_call_songs();
                            }
                            if !already_refreshed || !s.discord.settings_ext.user_loaded {
                                s.load_discord_user_settings();
                            }
                            if s.discord.shop_open
                                && s.discord.settings_ext.account.is_none()
                                && !s.discord.settings_ext.account_loading
                            {
                                s.load_discord_account();
                            }
                        }
                    }
                },
            );
            self.fetch_friends_badge();
            self.call_host_async(
                METHOD_DISCORD_ACCOUNTS,
                json!({}),
                |s, res: Result<DiscordAccountsReply, String>| {
                    if let Ok(rep) = res {
                        s.discord.accounts = rep.accounts;
                    }
                },
            );
            self.call_host_async(
                METHOD_DISCORD_VOICE,
                json!({ "action": "state" }),
                |s, res: Result<DiscordVoiceReply, String>| {
                    if let Ok(rep) = res
                        && let Some(v) = rep.voice
                    {
                        s.handle_discord_voice(v);
                    }
                },
            );
            self.call_host_async(
                METHOD_DISCORD_STREAM,
                json!({ "action": "state" }),
                |s, res: Result<serde_json::Value, String>| {
                    if let Ok(v) = res
                        && let Some(st) = v.get("state").and_then(|x| x.as_str())
                    {
                        s.discord.voice_ui.golive_state = st.to_string();
                    }
                },
            );
            self.call_host_async(
                METHOD_FRIENDS_BADGE,
                json!({}),
                |s, res: Result<FriendsBadgeReply, String>| {
                    if let Ok(rep) = res {
                        s.discord.friends_badge_count = rep.count as i32;
                    }
                },
            );
            self.load_discord_client_settings();
        }
    }

    pub fn refresh_discord_home(&mut self) {
        if self.status != HostStatus::Connected {
            return;
        }
        if self.discord.refresh_pending > 0 {
            self.discord.refresh_queued = true;
            return;
        }
        #[cfg(windows)]
        {
            self.discord.refresh_pending = 3;
            self.call_host_async(
                METHOD_DISCORD_HOME,
                json!({}),
                |s, res: Result<DiscordHome, String>| {
                    if let Ok(home) = res {
                        let active_guild = s.discord.active_guild_id.clone();
                        let voice_guild_ids: Vec<String> = home
                            .guilds
                            .iter()
                            .filter(|g| g.in_voice > 0 && !g.muted)
                            .take(4)
                            .map(|g| g.id.clone())
                            .collect();
                        s.discord.home = home;
                        s.discord.from_snapshot = false;
                        s.discord.loaded = true;
                        if let Some(u) = s
                            .discord
                            .home
                            .me
                            .as_ref()
                            .and_then(|m| m.avatar.as_deref())
                            .map(str::to_string)
                        {
                            s.clear_discord_image_failure(&u);
                        }
                        if s.discord.active_dm_id.is_none() {
                            s.discord.active_dm_id = s.default_dm_id();
                        }
                        if s.discord.place == DiscordPlace::Messages
                            && let Some(dm_id) = s.discord.active_dm_id.clone()
                            && let Some(uid) = s
                                .discord
                                .home
                                .dms
                                .iter()
                                .find(|d| d.id == dm_id && !d.group)
                                .and_then(|d| d.user_id.clone())
                        {
                            s.load_discord_profile(&uid, None);
                        }
                        s.hydrate_missing_dm_lines();
                        if let Some(gid) = active_guild {
                            s.load_discord_guild(&gid, false);
                        }
                        for gid in voice_guild_ids {
                            if !s.discord.channels_by_guild.contains_key(&gid) {
                                s.load_discord_guild(&gid, false);
                            }
                        }
                    }
                    s.finish_discord_refresh_call();
                },
            );
            self.call_host_async(
                METHOD_DISCORD_FRIENDS,
                json!({}),
                |s, res: Result<DiscordFriendsReply, String>| {
                    if let Ok(rep) = res {
                        s.discord.friends = rep.friends;
                        s.discord.blocked = rep.restricted.map(|r| r.blocked).unwrap_or_default();
                    }
                    s.finish_discord_refresh_call();
                },
            );
            self.call_host_async(
                METHOD_DISCORD_UNREADS,
                json!({}),
                |s, res: Result<DiscordUnreadsReply, String>| {
                    if let Ok(rep) = res {
                        s.discord.unreads = rep.channels;
                    }
                    s.finish_discord_refresh_call();
                },
            );
        }
    }

    pub(crate) fn finish_discord_refresh_call(&mut self) {
        self.discord.refresh_pending = self.discord.refresh_pending.saturating_sub(1);
        if self.discord.refresh_pending == 0 {
            self.save_discord_snapshot();
            self.prefetch_discord_images();
            if self.discord.refresh_queued {
                self.discord.refresh_queued = false;
                self.refresh_discord_home();
            }
        }
    }

    pub fn start_discord_signin(&mut self) {
        self.discord.signin = Some(DiscordSignInStep {
            state: "waiting".into(),
            url: None,
            user: None,
            message: Some("Contacting Discord…".into()),
        });
        if self.status != HostStatus::Connected {
            self.discord.signin = Some(DiscordSignInStep {
                state: "waiting".into(),
                url: Some("https://discord.com/ra/ExoRuneDemoFingerprint0123456789ABCDEFGH".into()),
                user: None,
                message: None,
            });
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SIGN_IN,
            json!({}),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn cancel_discord_signin(&mut self) {
        self.discord.signin = None;
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SIGN_IN,
            json!({ "cancel": true }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn sign_out_discord(&mut self) {
        self.discord.accounts_menu_open = false;
        self.discord.status_menu_open = false;
        self.clear_discord_snapshot();
        if self.status != HostStatus::Connected {
            self.discord.status.state = "signedOut".into();
            self.discord.status.signed_in = false;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SIGN_OUT,
            json!({}),
            |s, _res: Result<ActionResult, String>| {
                s.discord.status.state = "signedOut".into();
                s.discord.status.signed_in = false;
                s.clear_discord_snapshot();
            },
        );
    }

    pub fn switch_discord_account(&mut self, account_id: &str) {
        self.discord.accounts_menu_open = false;
        let id = account_id.to_string();
        if self.status != HostStatus::Connected {
            for acc in &mut self.discord.accounts {
                acc.current = acc.id == id;
            }
            if let Some(acc) = self.discord.accounts.iter().find(|a| a.id == id)
                && let Some(ref mut me) = self.discord.home.me
            {
                me.id = acc.id.clone();
                me.name = acc.name.clone();
            }
            return;
        }
        self.clear_discord_snapshot();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_ACCOUNTS,
            json!({ "action": "switch", "id": id }),
            |s, res: Result<DiscordAccountsReply, String>| {
                if let Ok(rep) = res {
                    if !rep.ok {
                        s.notice = rep.message;
                    } else {
                        s.load_discord_room();
                    }
                }
            },
        );
    }

    pub fn set_discord_status(&mut self, status: &str) {
        self.set_discord_status_for(status, 0);
    }

    pub fn set_discord_status_for(&mut self, status: &str, minutes: i32) {
        self.close_context_menu();
        if let Some(ref mut me) = self.discord.home.me {
            me.status = Some(status.to_string());
        }
        if self.status != HostStatus::Connected {
            return;
        }
        let body = if minutes > 0 {
            json!({ "status": status, "minutes": minutes })
        } else {
            json!({ "status": status })
        };
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SET_STATUS,
            body,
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

    pub fn open_discord_status_menu(&mut self) {
        if self.discord.status_menu_open
            && matches!(
                self.context_menu.as_ref().map(|c| &c.target),
                Some(ContextMenuTarget::DiscordStatusMenu)
            )
        {
            self.close_context_menu();
        } else {
            self.open_context_menu(ContextMenuTarget::DiscordStatusMenu, 0.0, 0.0);
        }
    }

    pub fn open_discord_settings(&mut self, page: DiscordSettingsPage) {
        self.close_context_menu();
        self.discord.custom_status_open = false;
        self.open_discord_settings_on(page, None);
    }

    pub fn is_dm_pinned(&self, dm_id: &str) -> bool {
        if self.discord.pinned_dm_overrides.contains(dm_id) {
            return true;
        }
        if self.discord.unpinned_dm_overrides.contains(dm_id) {
            return false;
        }
        self.settings
            .ui_prefs
            .get("discordPinnedDms")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(dm_id)))
    }

    pub fn toggle_pin_dm(&mut self, dm_id: &str) {
        if self.is_dm_pinned(dm_id) {
            self.discord.pinned_dm_overrides.remove(dm_id);
            self.discord.unpinned_dm_overrides.insert(dm_id.to_string());
        } else {
            self.discord.unpinned_dm_overrides.remove(dm_id);
            self.discord.pinned_dm_overrides.insert(dm_id.to_string());
        }
    }

    pub fn discord_channel_action(&mut self, channel_id: &str, action: &str) {
        if action == "read" {
            for dm in &mut self.discord.home.dms {
                if dm.id == channel_id {
                    dm.unread = false;
                    dm.mentions = 0;
                }
            }
            for chans in self.discord.channels_by_guild.values_mut() {
                for ch in &mut chans.channels {
                    if ch.id == channel_id {
                        ch.unread = false;
                        ch.mentions = 0;
                    }
                }
            }
        } else if action == "close" {
            self.discord.home.dms.retain(|d| d.id != channel_id);
            if self.discord.active_dm_id.as_deref() == Some(channel_id) {
                self.discord.active_dm_id = self.default_dm_id();
            }
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_CHANNEL,
            json!({ "channelId": channel_id, "action": action }),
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

    pub fn discord_channel_notify(
        &mut self,
        channel_id: &str,
        muted: Option<bool>,
        minutes: Option<i32>,
        level: Option<i32>,
    ) {
        if let Some(m) = muted {
            for dm in &mut self.discord.home.dms {
                if dm.id == channel_id {
                    dm.muted = m;
                }
            }
            for chans in self.discord.channels_by_guild.values_mut() {
                for ch in &mut chans.channels {
                    if ch.id == channel_id {
                        ch.muted = m;
                    }
                }
            }
        }
        if self.status != HostStatus::Connected {
            return;
        }
        let body = if let Some(lvl) = level {
            json!({ "channelId": channel_id, "action": "notify", "level": lvl })
        } else if let Some(mins) = minutes {
            json!({ "channelId": channel_id, "action": "mute", "muted": muted.unwrap_or(true), "minutes": mins })
        } else {
            json!({ "channelId": channel_id, "action": "mute", "muted": muted.unwrap_or(true) })
        };
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_CHANNEL,
            body,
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

    pub fn discord_mark_guild_read(&mut self, guild_id: &str) {
        if let Some(g) = self
            .discord
            .home
            .guilds
            .iter_mut()
            .find(|g| g.id == guild_id)
        {
            g.unread = false;
            g.mentions = 0;
        }
        if let Some(chans) = self.discord.channels_by_guild.get_mut(guild_id) {
            for ch in &mut chans.channels {
                ch.unread = false;
                ch.mentions = 0;
            }
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_MARK_READ,
            json!({ "guildId": guild_id }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn discord_server_action(&mut self, action: &str, mut params: serde_json::Value) {
        if let Some(obj) = params.as_object_mut() {
            obj.insert("action".into(), json!(action));
        }
        if action == "mute"
            && let Some(gid) = params.get("guildId").and_then(|v| v.as_str())
            && let Some(m) = params.get("muted").and_then(|v| v.as_bool())
            && let Some(g) = self.discord.home.guilds.iter_mut().find(|g| g.id == gid)
        {
            g.muted = m;
        }
        if action == "leave"
            && let Some(gid) = params.get("guildId").and_then(|v| v.as_str())
        {
            self.discord.home.guilds.retain(|g| g.id != gid);
            if self.discord.active_guild_id.as_deref() == Some(gid) {
                self.discord.active_guild_id = None;
                self.discord.place = DiscordPlace::Home;
            }
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_SERVER,
            params,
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

    pub fn discord_ring_dm(&mut self, dm_id: &str) {
        self.join_discord_voice(None, dm_id);
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_RING,
            json!({ "channelId": dm_id }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn collapse_all_categories(&mut self, guild_id: &str) {
        if let Some(chans) = self.discord.channels_by_guild.get(guild_id) {
            for ch in &chans.channels {
                if ch.kind == "category" {
                    self.discord.collapsed_categories.insert(ch.id.clone());
                }
            }
        }
    }

    pub fn toggle_hide_muted_guild(&mut self, guild_id: &str) {
        if !self.discord.hide_muted_guilds.remove(guild_id) {
            self.discord.hide_muted_guilds.insert(guild_id.to_string());
        }
    }

    pub fn discord_friend_action(&mut self, action: &str, user_id: &str) {
        if action == "block" {
            self.discord.friends.retain(|f| f.id != user_id);
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_FRIEND,
            json!({ "action": action, "userId": user_id }),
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

    pub fn toggle_ignore_user(&mut self, user_id: &str) {
        let now_ignored = if self.discord.ignored_users.remove(user_id) {
            false
        } else {
            self.discord.ignored_users.insert(user_id.to_string());
            true
        };
        self.discord_friend_action(if now_ignored { "ignore" } else { "unignore" }, user_id);
    }

    pub fn mention_user_in_composer(&mut self, user_id: &str) {
        let mut cur = self.discord.chat.composer.text.clone();
        if !cur.is_empty() && !cur.ends_with(' ') {
            cur.push(' ');
        }
        cur.push_str(&format!("<@{user_id}> "));
        self.discord.chat.composer = TextEdit::new(&cur);
    }

    pub fn sync_collapsed_categories(&mut self, chans: &DiscordChannels) {
        for ch in &chans.channels {
            if ch.kind == "category" {
                if ch.collapsed {
                    self.discord.collapsed_categories.insert(ch.id.clone());
                } else {
                    self.discord.collapsed_categories.remove(&ch.id);
                }
            }
        }
    }

    pub fn hydrate_missing_dm_lines(&mut self) {
        if self.status != HostStatus::Connected {
            return;
        }
        let first_pinned = self.default_dm_id();
        let mut targets: Vec<String> = Vec::new();
        if let Some(pid) = first_pinned
            && !self.discord.hydrated_dm_lines.contains(&pid)
            && self
                .discord
                .home
                .dms
                .iter()
                .any(|d| d.id == pid && d.line.as_deref().is_none_or(str::is_empty))
        {
            targets.push(pid);
        }
        for dm in &self.discord.home.dms {
            if targets.len() >= 8 {
                break;
            }
            if !dm.request
                && !dm.spam
                && dm.line.as_deref().is_none_or(str::is_empty)
                && !self.discord.hydrated_dm_lines.contains(&dm.id)
                && !targets.contains(&dm.id)
            {
                targets.push(dm.id.clone());
            }
        }
        #[cfg(windows)]
        for cid in targets {
            self.discord.hydrated_dm_lines.insert(cid.clone());
            let cid_c = cid.clone();
            self.call_host_async(
                METHOD_DISCORD_MESSAGES,
                json!({ "channelId": cid, "limit": 1 }),
                move |s, res: Result<DiscordMessagesReply, String>| {
                    if let Ok(rep) = res
                        && let Some(msgs) = rep.messages
                        && let Some(last) =
                            msgs.iter().max_by_key(|m| m.id.parse::<u64>().unwrap_or(0))
                    {
                        let preview = if !last.content.trim().is_empty() {
                            Some(last.content.trim().to_string())
                        } else if !last.attachments.is_empty() {
                            Some("Attachment".to_string())
                        } else {
                            None
                        };
                        if let Some(line) = preview
                            && let Some(dm) = s.discord.home.dms.iter_mut().find(|d| d.id == cid_c)
                            && dm.line.as_deref().is_none_or(str::is_empty)
                        {
                            dm.line = Some(line);
                        }
                    }
                },
            );
        }
    }

    pub fn load_discord_profile(&mut self, user_id: &str, guild_id: Option<&str>) {
        if self.discord.profile_note_user.as_deref() != Some(user_id) {
            self.discord.profile_note_user = Some(user_id.to_string());
            let existing = self
                .discord
                .profiles_by_user
                .get(user_id)
                .and_then(|p| p.note.as_deref())
                .unwrap_or("");
            self.discord.profile_note_input = TextEdit::new(existing);
        }
        if self.status != HostStatus::Connected {
            return;
        }
        let uid = user_id.to_string();
        let uid_mf = uid.clone();
        let mut payload = json!({ "userId": uid });
        if let Some(gid) = guild_id {
            payload["guildId"] = json!(gid);
        }
        #[cfg(windows)]
        {
            self.call_host_async(
                METHOD_DISCORD_PROFILE,
                payload,
                move |s, res: Result<DiscordProfileReply, String>| {
                    if let Ok(rep) = res
                        && rep.ok
                    {
                        if s.discord.profile_note_user.as_deref() == Some(uid.as_str())
                            && let Some(ref note) = rep.note
                        {
                            s.discord.profile_note_input = TextEdit::new(note);
                        }
                        s.discord
                            .chat
                            .dm_profile_cache
                            .insert(format!("{uid}:"), rep.clone());
                        s.discord.profiles_by_user.insert(uid, rep);
                    }
                },
            );
            self.call_host_async(
                METHOD_DISCORD_PROFILE,
                json!({ "userId": uid_mf, "mutualFriends": true }),
                move |s, res: Result<DiscordProfileReply, String>| {
                    if let Ok(rep) = res
                        && let Some(friends) = rep.friends
                    {
                        s.discord.mutual_friends_by_user.insert(uid_mf, friends);
                    }
                },
            );
        }
    }

    pub fn save_discord_profile_note(&mut self, user_id: &str) {
        let note = self.discord.profile_note_input.text.to_string();
        if let Some(prof) = self.discord.profiles_by_user.get_mut(user_id) {
            prof.note = Some(note.clone());
        }
        if self.status != HostStatus::Connected {
            return;
        }
        let uid = user_id.to_string();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_PROFILE,
            json!({ "userId": uid, "note": note }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn open_discord_place(&mut self, place: DiscordPlace) {
        self.close_discord_server_hover();
        self.discord.place = place;
        self.discord.status_menu_open = false;
        self.discord.accounts_menu_open = false;
        if self.discord.shop_open {
            self.discord.shop_open = false;
            self.discord.admin.pause_shop_animations();
        }
        self.discord.inbox_open = false;
        self.discord.chat.drawer = ChatDrawer::None;
        if place == DiscordPlace::Home {
            self.discord.active_guild_id = None;
        }
        if place == DiscordPlace::Messages {
            self.discord.active_guild_id = None;
            if self.discord.active_dm_id.is_none() {
                self.discord.active_dm_id = self.default_dm_id();
            }
            if let Some(dm_id) = self.discord.active_dm_id.clone() {
                if !self.discord.chat.messages_by_channel.contains_key(&dm_id) {
                    self.load_discord_messages(&dm_id, None);
                }
                if let Some(uid) = self
                    .discord
                    .home
                    .dms
                    .iter()
                    .find(|d| d.id == dm_id && !d.group)
                    .and_then(|d| d.user_id.clone())
                {
                    self.load_discord_profile(&uid, None);
                }
            }
        }
    }

    pub fn open_discord_dm(&mut self, dm_id: &str) {
        let prev = self.active_chat_channel_id();
        if prev.as_deref() != Some(dm_id) {
            self.clear_discord_gif_players();
            self.discord.topic_expanded_channel = None;
        }
        self.discord.place = DiscordPlace::Messages;
        self.discord.active_guild_id = None;
        self.discord.active_dm_id = Some(dm_id.to_string());
        if self.discord.shop_open {
            self.discord.shop_open = false;
            self.discord.admin.pause_shop_animations();
        }
        self.discord.inbox_open = false;
        self.switch_composer_draft(prev.as_deref(), Some(dm_id));
        self.discord.chat.editing = None;
        self.discord.chat.drawer = ChatDrawer::None;
        self.load_discord_messages(dm_id, None);
        if let Some(uid) = self
            .discord
            .home
            .dms
            .iter()
            .find(|d| d.id == dm_id && !d.group)
            .and_then(|d| d.user_id.clone())
        {
            self.load_discord_profile(&uid, None);
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_VIEW,
            json!({ "channelId": dm_id }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn open_discord_guild(&mut self, guild_id: &str) {
        self.close_discord_server_hover();
        self.discord.place = DiscordPlace::Servers;
        self.discord.active_guild_id = Some(guild_id.to_string());
        self.discord.band_revealed_guild = None;
        self.discord.band_scroll_target = None;
        self.discord.admin.active_server_page = None;
        if self.discord.shop_open {
            self.discord.shop_open = false;
            self.discord.admin.pause_shop_animations();
        }
        self.discord.inbox_open = false;
        self.discord.chat.reply_to = None;
        self.discord.chat.editing = None;
        self.discord.chat.drawer = ChatDrawer::None;
        if let Some(existing) = self.discord.channels_by_guild.get(guild_id) {
            let first = existing
                .channels
                .iter()
                .find(|c| c.kind == "text" && c.can_read != Some(false))
                .or_else(|| existing.channels.iter().find(|c| c.kind != "category"))
                .map(|c| c.id.clone());
            self.discord.active_channel_id = first.clone();
            if let Some(cid) = first
                && !self.discord.chat.messages_by_channel.contains_key(&cid)
            {
                self.load_discord_messages(&cid, None);
            }
        } else {
            self.discord.active_channel_id = None;
        }
        self.load_discord_guild(guild_id, true);
        self.load_discord_guild_colors(guild_id);
    }

    pub fn load_discord_guild(&mut self, guild_id: &str, select_default: bool) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        {
            let gid = guild_id.to_string();
            let gid_m = gid.clone();
            self.call_host_async(
                METHOD_DISCORD_CHANNELS,
                json!({ "guildId": gid }),
                move |s, res: Result<DiscordChannels, String>| {
                    if let Ok(chans) = res {
                        let first = chans
                            .channels
                            .iter()
                            .find(|c| c.kind == "text" && c.can_read != Some(false))
                            .or_else(|| chans.channels.iter().find(|c| c.kind != "category"))
                            .map(|c| c.id.clone());
                        s.sync_collapsed_categories(&chans);
                        s.discord.channels_by_guild.insert(gid.clone(), chans);
                        s.discord.channels_rev = s.discord.channels_rev.wrapping_add(1);
                        if select_default
                            && s.discord.active_guild_id.as_deref() == Some(gid.as_str())
                        {
                            let valid = s.discord.active_channel_id.as_deref().is_some_and(|cid| {
                                s.discord
                                    .channels_by_guild
                                    .get(&gid)
                                    .is_some_and(|c| c.channels.iter().any(|x| x.id == cid))
                            });
                            if !valid {
                                s.discord.active_channel_id = first.clone();
                                if let Some(cid) = first {
                                    s.notify_discord_view(&cid);
                                    s.load_discord_messages(&cid, None);
                                }
                            }
                        }
                    }
                },
            );
            if self.discord.show_members
                && self.discord.place == DiscordPlace::Servers
                && self.discord.active_guild_id.as_deref() == Some(guild_id)
            {
                self.refresh_discord_members(&gid_m);
            }
        }
    }

    pub fn open_discord_channel(&mut self, channel_id: &str) {
        self.discord.admin.active_server_page = None;
        let prev = self.active_chat_channel_id();
        if prev.as_deref() != Some(channel_id) {
            self.clear_discord_gif_players();
            self.discord.topic_expanded_channel = None;
        }
        self.discord.active_channel_id = Some(channel_id.to_string());
        self.switch_composer_draft(prev.as_deref(), Some(channel_id));
        self.discord.chat.editing = None;
        self.discord.chat.drawer = ChatDrawer::None;
        let is_forum = self
            .discord
            .active_channel()
            .is_some_and(|c| c.kind == "forum" || matches!(c.channel_type, 15 | 16));
        if is_forum {
            self.load_discord_forum(channel_id, false);
        } else {
            self.notify_discord_view(channel_id);
            self.load_discord_messages(channel_id, None);
        }
        if self.discord.show_members
            && let Some(gid) = self.discord.active_guild_id.clone()
        {
            self.discord.members_requested_at.remove(&gid);
            self.refresh_discord_members(&gid);
        }
    }

    fn notify_discord_view(&mut self, channel_id: &str) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_VIEW,
            json!({ "channelId": channel_id }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn refresh_discord_members(&mut self, guild_id: &str) {
        if self.status != HostStatus::Connected {
            return;
        }
        let at = self
            .discord
            .members_requested_at
            .get(guild_id)
            .map(|(bucket, _)| *bucket)
            .unwrap_or(0);
        self.fetch_discord_members_at(guild_id, at);
    }

    pub fn request_discord_members_page(
        &mut self,
        guild_id: &str,
        visible: std::ops::Range<usize>,
    ) -> bool {
        let Some(ml) = self.discord.members_by_guild.get(guild_id) else {
            return false;
        };
        let Some(bucket) = members_page_bucket_to_request(ml, visible) else {
            return false;
        };
        if let Some(&(last_bucket, at)) = self.discord.members_requested_at.get(guild_id)
            && last_bucket == bucket
            && at.elapsed() < DISCORD_MEMBERS_PAGE_THROTTLE
        {
            return false;
        }
        self.discord
            .members_requested_at
            .insert(guild_id.to_string(), (bucket, Instant::now()));
        if self.status != HostStatus::Connected {
            return false;
        }
        self.fetch_discord_members_at(guild_id, bucket);
        true
    }

    fn fetch_discord_members_at(&mut self, guild_id: &str, at: usize) {
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        {
            let gid = guild_id.to_string();
            let cid = self.discord.active_channel_id.clone();
            let mut params = json!({ "guildId": gid, "channelId": cid });
            if at > 0 {
                params["at"] = json!(at);
            }
            self.call_host_async(
                METHOD_DISCORD_MEMBERS,
                params,
                move |s, res: Result<DiscordMemberList, String>| {
                    if let Ok(list) = res {
                        let fonts: Vec<&'static str> = list
                            .items
                            .iter()
                            .filter_map(|m| match m {
                                Some(exo_rpc::DiscordMemberItem::Member(member)) => member
                                    .look
                                    .as_ref()
                                    .and_then(|l| l.name_style.as_ref())
                                    .and_then(|ns| {
                                        crate::discord_settings::discord_font_family(ns.font)
                                    }),
                                _ => None,
                            })
                            .collect();
                        for f in fonts {
                            s.load_discord_font(f);
                        }
                        s.discord.members_by_guild.insert(gid, list);
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (guild_id, at);
    }

    pub fn join_discord_voice(&mut self, guild_id: Option<&str>, channel_id: &str) {
        if self.status != HostStatus::Connected {
            self.discord.voice.state = "connected".into();
            self.discord.voice.guild_id = guild_id.map(str::to_string);
            self.discord.voice.channel_id = Some(channel_id.to_string());
            self.discord.voice.e2ee = true;
            self.discord.voice.rtt_ms = Some(19);
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_VOICE,
            json!({ "action": "join", "guildId": guild_id, "channelId": channel_id }),
            |s, res: Result<DiscordVoiceReply, String>| {
                if let Ok(rep) = res {
                    if let Some(v) = rep.voice {
                        s.discord.voice = v;
                    }
                    if !rep.ok
                        && let Some(msg) = rep.message
                    {
                        s.notice = Some(msg);
                    }
                }
            },
        );
    }

    pub fn leave_discord_voice(&mut self) {
        self.discord.voice_ui.watching_stream = None;
        self.discord.voice_ui.fullscreen_stream = false;
        self.discord.voice_ui.decoders.clear();
        self.discord.voice_ui.golive_state = "off".into();
        self.discord.voice_ui.golive_title = None;
        self.discord.voice_ui.golive_stats = None;
        self.discord.voice_ui.camera_on = false;
        if self.status != HostStatus::Connected {
            self.discord.voice.state = "off".into();
            self.discord.voice.guild_id = None;
            self.discord.voice.channel_id = None;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_VOICE,
            json!({ "action": "leave" }),
            |s, res: Result<DiscordVoiceReply, String>| {
                if let Ok(rep) = res
                    && let Some(v) = rep.voice
                {
                    s.discord.voice = v;
                }
            },
        );
    }

    pub fn toggle_discord_mute(&mut self) {
        let next = !self.discord.voice.muted;
        self.discord.voice.muted = next;
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_VOICE,
            json!({ "action": "set", "muted": next }),
            |s, res: Result<DiscordVoiceReply, String>| {
                if let Ok(rep) = res
                    && let Some(v) = rep.voice
                {
                    s.discord.voice = v;
                }
            },
        );
    }

    pub fn toggle_discord_deafen(&mut self) {
        let next = !self.discord.voice.deafened;
        self.discord.voice.deafened = next;
        if next {
            self.discord.voice.muted = true;
        }
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_VOICE,
            json!({ "action": "set", "deafened": next }),
            |s, res: Result<DiscordVoiceReply, String>| {
                if let Ok(rep) = res
                    && let Some(v) = rep.voice
                {
                    s.discord.voice = v;
                }
            },
        );
    }

    pub fn open_dm_with_friend(&mut self, user_id: &str) {
        if let Some(dm) = self
            .discord
            .home
            .dms
            .iter()
            .find(|d| !d.group && d.user_id.as_deref() == Some(user_id))
        {
            let id = dm.id.clone();
            self.open_discord_dm(&id);
            return;
        }
        if self.status != HostStatus::Connected {
            self.discord.place = DiscordPlace::Messages;
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_FRIEND,
            json!({ "action": "dm", "userId": user_id }),
            |s, res: Result<DiscordFriendActionReply, String>| {
                if let Ok(rep) = res {
                    if let Some(cid) = rep.channel_id {
                        s.refresh_discord_home();
                        s.open_discord_dm(&cid);
                    } else if let Some(msg) = rep.message {
                        s.notice = Some(msg);
                    }
                }
            },
        );
    }

    pub fn accept_discord_friend(&mut self, user_id: &str) {
        if self.status != HostStatus::Connected {
            if let Some(f) = self.discord.friends.iter_mut().find(|f| f.id == user_id) {
                f.kind = "friend".into();
            }
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_FRIEND,
            json!({ "action": "accept", "userId": user_id }),
            |s, res: Result<DiscordFriendActionReply, String>| {
                if let Ok(rep) = res {
                    if rep.ok {
                        s.refresh_discord_home();
                    } else if let Some(msg) = rep.message {
                        s.notice = Some(msg);
                    }
                }
            },
        );
    }

    pub fn remove_discord_friend(&mut self, user_id: &str) {
        if self.status != HostStatus::Connected {
            self.discord.friends.retain(|f| f.id != user_id);
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_FRIEND,
            json!({ "action": "remove", "userId": user_id }),
            |s, res: Result<DiscordFriendActionReply, String>| {
                if let Ok(rep) = res {
                    if rep.ok {
                        s.refresh_discord_home();
                    } else if let Some(msg) = rep.message {
                        s.notice = Some(msg);
                    }
                }
            },
        );
    }

    pub fn submit_add_discord_friend(&mut self) {
        let username = self.discord.add_friend_input.text.trim().to_string();
        if username.len() < 2 {
            self.notice = Some("Enter a Discord username".into());
            return;
        }
        self.discord.add_friend_input = TextEdit::default();
        self.discord.add_friend_open = false;
        if self.status != HostStatus::Connected {
            self.notice = Some(format!("Friend request sent to @{username}"));
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_FRIEND,
            json!({ "action": "add", "username": username }),
            |s, res: Result<DiscordFriendActionReply, String>| {
                if let Ok(rep) = res {
                    if rep.ok {
                        s.notice = Some("Friend request sent".into());
                        s.refresh_discord_home();
                    } else {
                        s.notice = rep.message.or_else(|| {
                            Some("Couldn’t send this friend request. Try again.".into())
                        });
                    }
                }
            },
        );
    }

    pub fn toggle_discord_category(&mut self, cat_id: &str) {
        let collapsed = if self.discord.collapsed_categories.remove(cat_id) {
            false
        } else {
            self.discord.collapsed_categories.insert(cat_id.to_string());
            true
        };
        if self.status != HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_DISCORD_CHANNEL,
            json!({ "channelId": cat_id, "action": "collapse", "value": collapsed }),
            |_s, _res: Result<ActionResult, String>| {},
        );
    }

    pub fn toggle_discord_folder(&mut self, folder_id: &str) {
        self.close_discord_server_hover();
        self.discord.band_scroll_target = None;
        if !self.discord.expanded_folders.remove(folder_id) {
            self.discord.expanded_folders.insert(folder_id.to_string());
        }
    }

    pub fn close_discord_server_hover(&mut self) -> bool {
        self.discord.server_hover_icon_inside = false;
        self.discord.server_hover_card_inside = false;
        self.discord.server_hover_from_focus = false;
        self.discord.server_hover_card.take().is_some()
    }

    pub fn hover_discord_server_icon(
        &mut self,
        target: DiscordServerHoverTarget,
        anchor_key: String,
        classic: bool,
        inside: bool,
        tx: &mut Tx,
    ) {
        if inside {
            if self.context_menu.is_some() {
                tx.live_only();
                return;
            }
            self.discord.server_hover_icon_inside = true;
            self.discord.server_hover_from_focus = false;
            let next = DiscordServerHoverCard {
                target,
                anchor_key,
                classic,
            };
            if self.discord.server_hover_card.as_ref() == Some(&next) {
                tx.live_only();
            } else {
                self.discord.server_hover_card_inside = false;
                self.discord.server_hover_card = Some(next);
            }
            return;
        }
        let matches_open = self
            .discord
            .server_hover_card
            .as_ref()
            .is_some_and(|c| c.target == target && c.anchor_key == anchor_key);
        if !matches_open {
            tx.live_only();
            return;
        }
        self.discord.server_hover_icon_inside = false;
        if self.discord.server_hover_card_inside || self.discord.server_hover_from_focus {
            tx.live_only();
        } else {
            self.discord.server_hover_card = None;
        }
    }

    pub fn switch_discord_server_hover_if_open(
        &mut self,
        target: DiscordServerHoverTarget,
        anchor_key: String,
        classic: bool,
    ) {
        if self.context_menu.is_some() || self.discord.server_hover_card.is_none() {
            return;
        }
        let next = DiscordServerHoverCard {
            target,
            anchor_key,
            classic,
        };
        self.discord.server_hover_icon_inside = true;
        self.discord.server_hover_from_focus = false;
        if self.discord.server_hover_card.as_ref() != Some(&next) {
            self.discord.server_hover_card_inside = false;
            self.discord.server_hover_card = Some(next);
        }
    }

    pub fn hover_discord_server_card(&mut self, inside: bool, tx: &mut Tx) {
        if self.discord.server_hover_card.is_none() {
            tx.live_only();
            return;
        }
        self.discord.server_hover_card_inside = inside;
        if inside || self.discord.server_hover_icon_inside || self.discord.server_hover_from_focus {
            tx.live_only();
        } else {
            self.discord.server_hover_card = None;
        }
    }

    pub fn focus_discord_server_hover(
        &mut self,
        target: DiscordServerHoverTarget,
        anchor_key: String,
        classic: bool,
    ) {
        if self.context_menu.is_some() {
            return;
        }
        let next = DiscordServerHoverCard {
            target,
            anchor_key,
            classic,
        };
        self.discord.server_hover_from_focus = true;
        self.discord.server_hover_icon_inside = false;
        self.discord.server_hover_card_inside = false;
        self.discord.server_hover_card = Some(next);
    }

    pub fn open_discord_guild_channel_preview(&mut self, guild_id: &str, channel_id: &str) {
        self.close_discord_server_hover();
        self.discord.place = DiscordPlace::Servers;
        self.discord.active_guild_id = Some(guild_id.to_string());
        self.discord.band_revealed_guild = None;
        self.discord.band_scroll_target = None;
        self.discord.admin.active_server_page = None;
        if self.discord.shop_open {
            self.discord.shop_open = false;
            self.discord.admin.pause_shop_animations();
        }
        self.discord.inbox_open = false;
        self.discord.chat.reply_to = None;
        self.discord.chat.editing = None;
        self.discord.chat.drawer = ChatDrawer::None;
        self.open_discord_channel(channel_id);
        self.load_discord_guild(guild_id, false);
        self.load_discord_guild_colors(guild_id);
    }

    pub(crate) fn sync_discord_band_scroll(&mut self, tx: &mut Tx) {
        let pos = self.discord.band_scroll.get();
        let max_x = pos.max[0].max(0.0);
        let arrow_slot = exo_kit::ICON_BTN_SIZE_COMPACT + 6.0;
        let arrow_reserve = (if self.discord.band_can_left {
            arrow_slot
        } else {
            0.0
        }) + (if self.discord.band_can_right {
            arrow_slot
        } else {
            0.0
        });
        let content_w = pos.viewport[0] + max_x;
        let full_viewport = if self.discord.band_wrap_width > 1.0 {
            self.discord.band_wrap_width
        } else {
            pos.viewport[0] + arrow_reserve
        };
        if let Some(target) = self.discord.band_scroll_target {
            let clamped = target.clamp(0.0, max_x);
            if (pos.offset[0] - clamped).abs() <= 1.5 {
                self.discord.band_scroll_target = None;
            }
        }
        let effective_x = self
            .discord
            .band_scroll_target
            .map_or(pos.offset[0], |t| t.clamp(0.0, max_x));
        let has_overflow = content_w > full_viewport + 1.0 && max_x > 1.0;
        let can_left = has_overflow && effective_x > 1.0;
        let can_right = has_overflow && effective_x + 1.0 < max_x;
        if !has_overflow && self.discord.band_scroll_target.is_none() && pos.offset[0] > 0.5 {
            tx.scroll_to_x("dc-band-strip", 0.0);
        }
        if can_left != self.discord.band_can_left || can_right != self.discord.band_can_right {
            self.discord.band_can_left = can_left;
            self.discord.band_can_right = can_right;
            if self.discord.band_recheck_reveal {
                self.discord.band_recheck_reveal = false;
                if self.discord.place == DiscordPlace::Servers
                    && let Some(gid) = self.discord.active_guild_id.clone()
                {
                    let path = self.band_guild_scroll_path(&gid);
                    tx.scroll_into_view_in("dc-band-strip", path);
                }
            }
        } else {
            self.discord.band_recheck_reveal = false;
            tx.live_only();
        }
    }

    pub(crate) fn page_discord_band(&mut self, dir: f32, tile_stride: f32, tx: &mut Tx) {
        let hover_closed = self.close_discord_server_hover();
        self.discord.band_recheck_reveal = false;
        let pos = self.discord.band_scroll.get();
        let max_x = pos.max[0].max(0.0);
        if max_x <= 1.0 {
            self.discord.band_scroll_target = None;
            self.discord.band_can_left = false;
            self.discord.band_can_right = false;
            return;
        }
        let arrow_slot = exo_kit::ICON_BTN_SIZE_COMPACT + 6.0;
        let arrow_reserve = (if self.discord.band_can_left {
            arrow_slot
        } else {
            0.0
        }) + (if self.discord.band_can_right {
            arrow_slot
        } else {
            0.0
        });
        let full_viewport = if self.discord.band_wrap_width > 1.0 {
            self.discord.band_wrap_width
        } else {
            pos.viewport[0] + arrow_reserve
        };
        let page_viewport = (full_viewport - 2.0 * arrow_slot).max(tile_stride);
        let step = (page_viewport - tile_stride).max(tile_stride);
        let base = self
            .discord
            .band_scroll_target
            .unwrap_or(pos.offset[0])
            .clamp(0.0, max_x);
        let raw_target = (base + dir * step).clamp(0.0, max_x);
        let target = if raw_target <= 1.0 {
            0.0
        } else if max_x - raw_target <= 1.0 {
            max_x
        } else {
            raw_target
        };
        let next_left = target > 1.0;
        let next_right = target + 1.0 < max_x;
        let arrows_changed =
            next_left != self.discord.band_can_left || next_right != self.discord.band_can_right;
        self.discord.band_can_left = next_left;
        self.discord.band_can_right = next_right;
        if self.settings.reduce_motion {
            self.discord.band_scroll_target = None;
            tx.scroll_to_instant("dc-band-strip", target, 0.0);
        } else {
            self.discord.band_scroll_target = Some(target);
            tx.scroll_to_with("dc-band-strip", target, 0.0, exo_kit::SPRING_MOVE);
        }
        if !arrows_changed && !hover_closed {
            tx.live_only();
        }
    }

    pub(crate) fn wheel_discord_band(&mut self, ev: WheelEvent, tx: &mut Tx) -> bool {
        let hover_closed = self.close_discord_server_hover();
        self.discord.band_recheck_reveal = false;
        if ev.mods.ctrl {
            if !hover_closed {
                tx.live_only();
            }
            return false;
        }
        let pos = self.discord.band_scroll.get();
        let max_x = pos.max[0].max(0.0);
        if max_x <= 1.0 {
            if !hover_closed {
                tx.live_only();
            }
            return false;
        }
        if ev.dx.abs() > ev.dy.abs() {
            self.discord.band_scroll_target = None;
            if !hover_closed {
                tx.live_only();
            }
            return false;
        }
        if ev.dy.abs() < 0.001 {
            if !hover_closed {
                tx.live_only();
            }
            return false;
        }
        let base = if ev.precise {
            pos.offset[0]
        } else {
            self.discord.band_scroll_target.unwrap_or(pos.offset[0])
        }
        .clamp(0.0, max_x);
        let raw_target = (base - ev.dy).clamp(0.0, max_x);
        let target = if raw_target <= 1.0 {
            0.0
        } else if max_x - raw_target <= 1.0 {
            max_x
        } else {
            raw_target
        };
        let next_left = target > 1.0;
        let next_right = target + 1.0 < max_x;
        let arrows_changed =
            next_left != self.discord.band_can_left || next_right != self.discord.band_can_right;
        if ev.precise || self.settings.reduce_motion {
            self.discord.band_scroll_target = None;
            tx.scroll_to_x("dc-band-strip", target);
        } else {
            self.discord.band_scroll_target = Some(target);
            tx.scroll_to_with("dc-band-strip", target, 0.0, exo_kit::SPRING_QUICK);
        }
        if arrows_changed {
            self.discord.band_can_left = next_left;
            self.discord.band_can_right = next_right;
        } else if !hover_closed {
            tx.live_only();
        }
        true
    }

    pub(crate) fn band_guild_scroll_path(&self, guild_id: &str) -> String {
        let guild_ids: HashSet<&str> = self
            .discord
            .home
            .guilds
            .iter()
            .map(|g| g.id.as_str())
            .collect();
        for (idx, item) in self.discord.home.rail.iter().enumerate() {
            let member_count = item
                .guild_ids
                .iter()
                .filter(|id| guild_ids.contains(id.as_str()))
                .count();
            if item.id.is_some()
                && member_count > 1
                && item.guild_ids.iter().any(|id| id == guild_id)
            {
                let fk = item.id.clone().unwrap_or_else(|| format!("folder-{idx}"));
                return format!("dc-folder-open-{fk}/dc-guild-tile-{guild_id}");
            }
        }
        format!("dc-guild-tile-{guild_id}")
    }

    pub(crate) fn reveal_discord_band_guild(&mut self, guild_id: &str, tx: &mut Tx) {
        self.discord.band_revealed_guild = Some(guild_id.to_string());
        self.discord.band_recheck_reveal = true;
        self.discord.band_scroll_target = None;
        let path = self.band_guild_scroll_path(guild_id);
        tx.scroll_into_view_in("dc-band-strip", path);
    }

    pub fn handle_discord_state(&mut self, ev: DiscordStateEvent) {
        let became_ready = ev.state == "ready" && self.discord.status.state != "ready";
        self.discord.status.state = ev.state.clone();
        self.discord.status.message = ev.message;
        if ev.state == "ready" {
            self.discord.status.signed_in = true;
            self.discord.signin = None;
        } else if ev.state == "signedOut" {
            self.discord.status.signed_in = false;
            self.clear_discord_snapshot();
            if self.room == Room::Discord && self.discord.signin.is_none() {
                self.start_discord_signin();
            }
        }
        if became_ready {
            self.load_discord_user_settings();
            if self.discord.shop_open
                && self.discord.settings_ext.account.is_none()
                && !self.discord.settings_ext.account_loading
            {
                self.load_discord_account();
            }
            if self.room == Room::Discord {
                self.discord.last_ready_refresh_at = Some(Instant::now());
                self.refresh_discord_home();
            } else {
                self.discord_dirty_while_closed = true;
            }
        }
    }

    pub fn handle_discord_signin(&mut self, step: DiscordSignInStep) {
        if step.state == "done" {
            self.discord.signin = None;
            self.load_discord_room();
        } else {
            self.discord.signin = Some(step);
        }
    }

    pub fn handle_discord_changed(&mut self, ev: DiscordChangedEvent) -> bool {
        if let Some(ref gid) = ev.guild_id
            && let Some(g) = self.discord.home.guilds.iter_mut().find(|g| g.id == *gid)
        {
            if let Some(cnt) = ev.in_voice {
                g.in_voice = cnt;
            }
            if let Some(ref vcs) = ev.voice_channels {
                g.voice_channels = vcs.clone();
            }
        }
        if self.room != Room::Discord {
            self.discord_dirty_while_closed = true;
            return false;
        }
        if let Some(ref gid) = ev.guild_id {
            if self.discord.active_guild_id.as_deref() == Some(gid.as_str())
                || (ev.voice && self.discord.channels_by_guild.contains_key(gid))
            {
                self.load_discord_guild(gid, false);
            }
        } else {
            let recent_ready = self
                .discord
                .last_ready_refresh_at
                .is_some_and(|at| at.elapsed() < DISCORD_READY_BURST_SUPPRESS);
            if !recent_ready {
                self.refresh_discord_home();
            }
        }
        if ev.friends {
            #[cfg(windows)]
            if self.status == HostStatus::Connected {
                self.call_host_async(
                    METHOD_DISCORD_FRIENDS,
                    json!({}),
                    |s, res: Result<DiscordFriendsReply, String>| {
                        if let Ok(rep) = res {
                            s.discord.friends = rep.friends;
                        }
                    },
                );
            }
        }
        true
    }

    pub fn handle_discord_members(&mut self, guild_id: &str) -> bool {
        if self.room != Room::Discord {
            self.discord_dirty_while_closed = true;
            return false;
        }
        if self.discord.show_members
            && self.discord.place == DiscordPlace::Servers
            && self.discord.active_guild_id.as_deref() == Some(guild_id)
        {
            self.refresh_discord_members(guild_id);
            return true;
        }
        false
    }

    pub fn handle_discord_presence(&mut self, ev: DiscordPresenceEvent) -> bool {
        let mut changed = false;
        if let Some(ref mut me) = self.discord.home.me
            && me.id == ev.user_id
            && me.status.as_deref() != Some(ev.status.as_str())
        {
            me.status = Some(ev.status.clone());
            changed = true;
        }
        for dm in &mut self.discord.home.dms {
            if dm.user_id.as_deref() == Some(ev.user_id.as_str()) {
                if dm.status.as_deref() != Some(ev.status.as_str()) {
                    dm.status = Some(ev.status.clone());
                    changed = true;
                }
                if ev.activity.is_some() && dm.subtitle != ev.activity {
                    dm.subtitle = ev.activity.clone();
                    changed = true;
                }
            }
        }
        for f in &mut self.discord.friends {
            if f.id == ev.user_id {
                let diff = f.status != ev.status
                    || f.activity != ev.activity
                    || f.activity_type != ev.activity_type
                    || f.rich != ev.rich
                    || f.prep != ev.prep;
                if diff {
                    f.status = ev.status.clone();
                    f.activity = ev.activity.clone();
                    f.activity_type = ev.activity_type;
                    f.rich = ev.rich.clone();
                    f.prep = ev.prep.clone();
                    changed = true;
                }
            }
        }
        changed && self.room == Room::Discord
    }

    pub fn handle_discord_unread(&mut self, ev: DiscordUnreadEvent) -> bool {
        let mut changed = false;
        if let Some(ref gid) = ev.guild_id {
            if let Some(g) = self.discord.home.guilds.iter_mut().find(|g| g.id == *gid)
                && (g.unread != ev.guild_unread || g.mentions != ev.guild_mentions)
            {
                g.unread = ev.guild_unread;
                g.mentions = ev.guild_mentions;
                changed = true;
            }
            if let Some(chans) = self.discord.channels_by_guild.get_mut(gid)
                && let Some(c) = chans.channels.iter_mut().find(|c| c.id == ev.channel_id)
                && (c.unread != ev.unread || c.mentions != ev.mentions)
            {
                c.unread = ev.unread;
                c.mentions = ev.mentions;
                changed = true;
            }
        } else if let Some(dm) = self
            .discord
            .home
            .dms
            .iter_mut()
            .find(|d| d.id == ev.channel_id)
            && (dm.unread != ev.unread || dm.mentions != ev.mentions)
        {
            dm.unread = ev.unread;
            dm.mentions = ev.mentions;
            changed = true;
        }
        changed && self.room == Room::Discord
    }

    pub fn handle_discord_voice(&mut self, voice: DiscordVoice) {
        let prev_channel = self.discord.voice.channel_id.clone();
        let prev_state = self.discord.voice.state.clone();
        if voice.state == "connected" && self.discord.voice_ui.voice_connected_since.is_none() {
            self.discord.voice_ui.voice_connected_since = Some(Instant::now());
        }
        if voice.state == "off" || voice.channel_id != prev_channel {
            self.discord.speaking.clear();
        }
        if voice.state == "off" {
            self.discord.voice_ui.voice_connected_since = None;
            self.discord.voice_ui.watching_stream = None;
            self.discord.voice_ui.fullscreen_stream = false;
            if prev_state != "off"
                && let Some(ref msg) = voice.message
            {
                self.discord.voice_ui.voice_error = Some(msg.clone());
            }
        }
        if let Some(ref rung) = voice.ringing
            && self.discord.voice_ui.ringing_channel_id.is_none()
        {
            self.discord.voice_ui.ringing_channel_id = Some(rung.clone());
        }
        self.discord.voice = voice;
    }

    pub fn handle_discord_tts(&mut self, ev: DiscordTtsEvent) -> bool {
        if !self.discord.settings_ext.user.enable_tts_command
            || self.discord.settings_ext.streamer_mode
        {
            return false;
        }
        self.notice = Some(format!("{} says: {}", ev.name, ev.text));
        true
    }

    pub fn handle_discord_speaking(&mut self, user_id: &str, speaking: bool) -> bool {
        if speaking {
            self.discord.speaking.insert(user_id.to_string())
        } else {
            self.discord.speaking.remove(user_id)
        }
    }

    pub fn collect_discord_image_urls(&self) -> Vec<String> {
        let mut urls: Vec<String> = Vec::new();
        if let Some(ref me) = self.discord.home.me {
            if let Some(ref u) = me.avatar {
                urls.push(u.clone());
            }
            if let Some(u) = crate::discord::decoration_url(me.look.as_ref()) {
                urls.push(u);
            }
        }
        let mut by_id: HashMap<&str, &DiscordGuild> = HashMap::new();
        for g in &self.discord.home.guilds {
            by_id.insert(g.id.as_str(), g);
        }
        for item in self.discord.home.rail.iter().take(60) {
            for gid in item.guild_ids.iter().take(4) {
                if let Some(g) = by_id.get(gid.as_str())
                    && let Some(ref u) = g.icon
                {
                    urls.push(u.clone());
                }
            }
        }
        for g in self.discord.home.guilds.iter().take(48) {
            if let Some(ref u) = g.icon {
                urls.push(u.clone());
            }
        }
        for dm in self.discord.home.dms.iter().take(32) {
            if let Some(ref u) = dm.avatar {
                urls.push(u.clone());
            }
            if let Some(u) = crate::discord::decoration_url(dm.look.as_ref()) {
                urls.push(u);
            }
        }
        for f in self
            .discord
            .friends
            .iter()
            .filter(|f| f.kind == "friend" && f.status != "offline")
        {
            if let Some(ref u) = f.avatar {
                urls.push(u.clone());
            }
            if let Some(ref look) = f.look {
                if let Some(u) = crate::discord::decoration_url(Some(look)) {
                    urls.push(u);
                }
                if let Some(ref plate) = look.nameplate
                    && let Some(u) = crate::discord::nameplate_static_url(plate)
                {
                    urls.push(u);
                }
                if let Some(ref tag) = look.tag
                    && let Some(u) = crate::discord::clan_badge_url(tag)
                {
                    urls.push(u);
                }
            }
        }
        for msgs in self.discord.chat.messages_by_channel.values() {
            for m in msgs.iter().rev().take(30) {
                if let Some(u) = m.author.avatar_url() {
                    urls.push(u);
                }
            }
        }
        for ml in self.discord.members_by_guild.values() {
            for item in ml.items.iter().flatten().take(30) {
                if let DiscordMemberItem::Member(m) = item {
                    if let Some(ref u) = m.avatar {
                        urls.push(u.clone());
                    }
                    if let Some(u) = crate::discord::decoration_url(m.look.as_deref()) {
                        urls.push(u);
                    }
                }
            }
        }
        let mut seen: HashSet<String> = HashSet::with_capacity(urls.len());
        urls.retain(|u| seen.insert(u.clone()));
        urls
    }

    pub(crate) fn clear_discord_image_failure(&self, url: &str) {
        let canonical = exo_rpc::remote_art::canonical_cache_key(url);
        let url_fail_key = format!("rem-url:{canonical}");
        let mut images = self.images.borrow_mut();
        if images.is_failed(&url_fail_key) {
            images.remove(&url_fail_key);
        }
        for dim in [64.0_f32, 128.0_f32] {
            let key = format!("rem:{canonical}@{dim:.0}");
            if images.is_failed(&key) {
                images.remove(&key);
            }
        }
    }

    pub fn discord_remote_image(&self, url: &str, scale: f32) -> Option<rune::Image> {
        self.discord_remote_image_sized(url, 360.0, scale)
    }

    pub fn discord_remote_image_sized(
        &self,
        url: &str,
        max_dim: f32,
        scale: f32,
    ) -> Option<rune::Image> {
        let dim = crate::image_cache::bucket_dim(max_dim);
        let canonical = exo_rpc::remote_art::canonical_cache_key(url);
        let cache_key = format!("rem:{canonical}@{dim:.0}");
        let is_self_avatar = self
            .discord
            .home
            .me
            .as_ref()
            .and_then(|m| m.avatar.as_deref())
            .is_some_and(|m| m == url || exo_rpc::remote_art::canonical_cache_key(m) == canonical);
        let fallback_smaller = |cache: &rune::ImageCache| -> Option<rune::Image> {
            if dim <= 64.0 {
                return None;
            }
            let small_key = format!("rem:{canonical}@64");
            let small = self.images.borrow_mut().get(&small_key, Some(cache));
            if let Some(Some(img)) = small
                && img.is_ready()
                && img.error().is_none()
            {
                return Some(img);
            }
            None
        };
        if let Some(cache) = self.image_cache.as_ref() {
            let primary = self.images.borrow_mut().get(&cache_key, Some(cache));
            if let Some(Some(img)) = primary
                && img.error().is_none()
            {
                if img.is_ready() {
                    return Some(img);
                }
                if let Some(small) = fallback_smaller(cache) {
                    return Some(small);
                }
                return Some(img);
            }
            for alt_dim in [64.0_f32, 128.0_f32] {
                if (alt_dim - dim).abs() < 0.5 || alt_dim < dim {
                    continue;
                }
                let alt_key = format!("rem:{canonical}@{alt_dim:.0}");
                let alt = self.images.borrow_mut().get(&alt_key, Some(cache));
                if let Some(Some(img)) = alt
                    && img.error().is_none()
                {
                    return Some(img);
                }
            }
            let can_read_disk = self.images.borrow().is_hot_evicted(&cache_key)
                || self.discord.warmed_image_urls.contains(url)
                || self.discord.warmed_image_urls.contains(&canonical)
                || is_self_avatar;
            if can_read_disk && let Some(dir) = self.remote_cache_dir.as_ref() {
                let path = exo_rpc::remote_art::cache_path_for(dir, url);
                if path.is_file() && exo_rpc::remote_art::cached_file_is_valid_image(&path) {
                    self.clear_discord_image_failure(url);
                    let landed = self.land_remote_image(
                        url,
                        dim,
                        scale,
                        crate::image_cache::CacheRoom::Discord,
                        path,
                    );
                    if let Some(ref img) = landed
                        && !img.is_ready()
                        && let Some(small) = fallback_smaller(cache)
                    {
                        return Some(small);
                    }
                    return landed;
                }
            }
        }
        if self.discord.prefetching_urls.contains(url)
            || self.discord.prefetching_urls.contains(&canonical)
        {
            return self.image_cache.as_ref().and_then(fallback_smaller);
        }
        let fetched =
            self.remote_image_in_room(url, max_dim, scale, crate::image_cache::CacheRoom::Discord);
        if fetched.is_some() {
            return fetched;
        }
        self.image_cache.as_ref().and_then(fallback_smaller)
    }

    pub fn prefetch_discord_images(&mut self) {
        let Some(dir) = self.remote_cache_dir.clone() else {
            return;
        };
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let urls = self.collect_discord_image_urls();
        let mut pending: VecDeque<String> = VecDeque::new();
        for url in urls {
            if exo_rpc::remote_art::parse_allowed_https(&url).is_none() {
                continue;
            }
            if self.discord.warmed_image_urls.contains(&url) {
                continue;
            }
            if self.discord.prefetched_urls.insert(url.clone()) {
                pending.push_back(url);
            }
        }
        if pending.is_empty() {
            return;
        }
        for url in &pending {
            self.discord.prefetching_urls.insert(url.clone());
        }
        let workers = DISCORD_PREFETCH_WORKERS.min(pending.len());
        let queue = Arc::new(Mutex::new(pending));
        for i in 0..workers {
            let queue = Arc::clone(&queue);
            let dir = dir.clone();
            let handle = handle.clone();
            std::thread::Builder::new()
                .name(format!("exo-dc-art-{i}"))
                .spawn(move || {
                    let mut done_batch: Vec<(String, Option<PathBuf>)> = Vec::with_capacity(4);
                    loop {
                        let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                        let Some(url) = next else {
                            break;
                        };
                        let path = exo_rpc::remote_art::fetch_cached_image(&url, &dir);
                        done_batch.push((url, path));
                        if done_batch.len() >= 4 {
                            let batch = std::mem::take(&mut done_batch);
                            handle.update_if(move |s, _| s.land_discord_prefetch(batch));
                        }
                    }
                    if !done_batch.is_empty() {
                        handle.update_if(move |s, _| s.land_discord_prefetch(done_batch));
                    }
                })
                .ok();
        }
    }

    fn land_discord_prefetch(&mut self, batch: Vec<(String, Option<PathBuf>)>) -> bool {
        let mut any_changed = false;
        for (u, path) in batch {
            let was_prefetching = self.discord.prefetching_urls.remove(&u);
            let canonical = exo_rpc::remote_art::canonical_cache_key(&u);
            if path.is_some() {
                self.clear_discord_image_failure(&u);
                self.discord.warmed_image_urls.insert(u);
                self.discord.warmed_image_urls.insert(canonical);
                any_changed = true;
            } else {
                self.discord.prefetched_urls.remove(&u);
                if was_prefetching {
                    any_changed = true;
                }
            }
        }
        any_changed && self.room == Room::Discord
    }

    pub fn preload_discord_images_sync(&self, scale: f32) {
        if self.image_cache.is_none() || !self.discord.loaded {
            return;
        }
        self.startup_disk_art.set(true);
        let images: Vec<rune::Image> = self
            .collect_discord_image_urls()
            .into_iter()
            .filter_map(|u| self.remote_image_sized(&u, 64.0, scale))
            .collect();
        self.startup_disk_art.set(false);
        for img in images {
            let _ = img.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::can_show_room;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_cache_dir(label: &str) -> PathBuf {
        let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir()
            .join(format!("exo-dc-test-{}-{label}-{n}", std::process::id()))
            .join("rune-art");
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn realistic_snapshot() -> DiscordDiskSnapshot {
        let dms = (0..50)
            .map(|i| DiscordDm {
                id: format!("dm-{i}"),
                name: format!("Friend {i}"),
                avatar: Some(format!(
                    "https://cdn.discordapp.com/avatars/100{i}/hash{i}.webp?size=64"
                )),
                unread: i < 3,
                mentions: if i == 0 { 1 } else { 0 },
                status: Some(if i < 19 { "online" } else { "offline" }.into()),
                user_id: Some(format!("100{i}")),
                ..Default::default()
            })
            .collect();
        let guilds = (0..27)
            .map(|i| DiscordGuild {
                id: format!("g-{i}"),
                name: format!("Guild {i}"),
                icon: Some(format!(
                    "https://cdn.discordapp.com/icons/200{i}/icon{i}.webp?size=64"
                )),
                in_voice: if i == 0 { 2 } else { 0 },
                ..Default::default()
            })
            .collect();
        let friends = (0..60)
            .map(|i| DiscordFriend {
                id: format!("100{i}"),
                name: format!("Friend {i}"),
                avatar: Some(format!(
                    "https://cdn.discordapp.com/avatars/100{i}/hash{i}.webp?size=64"
                )),
                kind: "friend".into(),
                status: if i < 19 { "online" } else { "offline" }.into(),
                dm_id: Some(format!("dm-{i}")),
                ..Default::default()
            })
            .collect();
        DiscordDiskSnapshot {
            version: DISCORD_SNAPSHOT_VERSION,
            home: DiscordHome {
                me: Some(DiscordMe {
                    id: "900".into(),
                    name: "Erix".into(),
                    avatar: Some("https://cdn.discordapp.com/avatars/900/me.webp?size=64".into()),
                    status: Some("online".into()),
                    ..Default::default()
                }),
                dms,
                guilds,
                ..Default::default()
            },
            friends,
            blocked: Vec::new(),
            accounts: vec![DiscordAccountItem {
                id: "900".into(),
                name: "Erix".into(),
                current: true,
                ..Default::default()
            }],
            unreads: Vec::new(),
        }
    }

    #[test]
    fn snapshot_hydrates_cached_room_before_ready_and_clears_on_sign_out() {
        let dir = temp_cache_dir("hydrate");
        let mut app = AppState::for_host_pipe();
        app.remote_cache_dir = Some(dir.clone());
        let snap_path = app.discord_snapshot_path().expect("snapshot path");
        write_discord_snapshot(&realistic_snapshot(), &snap_path).expect("write snapshot");

        let epoch = app.discord.snapshot_epoch;
        let snap = read_discord_snapshot(&snap_path).expect("read snapshot");
        assert!(app.apply_discord_snapshot(snap, epoch));
        assert!(app.discord.from_snapshot);
        assert!(app.discord.loaded);
        assert_eq!(app.discord.home.dms.len(), 50);
        assert_eq!(app.discord.home.guilds.len(), 27);
        assert_eq!(app.discord.friends.len(), 60);
        assert_eq!(app.discord.active_dm_id.as_deref(), Some("dm-0"));
        assert!(can_show_room(&app));

        app.handle_discord_state(DiscordStateEvent {
            state: "signedOut".into(),
            message: None,
        });
        assert!(!can_show_room(&app));
        assert!(app.discord.home.me.is_none());
        assert!(app.discord.friends.is_empty());
        assert!(eventually_gone(&snap_path));

        let late = realistic_snapshot();
        assert!(!app.apply_discord_snapshot(late, epoch));
        assert!(app.discord.home.me.is_none());

        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    fn eventually_gone(path: &Path) -> bool {
        (0..300).any(|_| {
            if !path.exists() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
            false
        })
    }

    #[test]
    fn snapshot_without_handle_waits_and_late_snapshot_yields_to_live_home() {
        let dir = temp_cache_dir("nohandle");
        let mut app = AppState::for_host_pipe();
        app.remote_cache_dir = Some(dir.clone());
        app.hydrate_discord_snapshot();
        assert!(!app.discord.snapshot_hydrated);
        assert!(app.discord.home.me.is_none());

        app.discord.home.me = Some(DiscordMe {
            id: "live".into(),
            name: "Live".into(),
            ..Default::default()
        });
        let epoch = app.discord.snapshot_epoch;
        assert!(!app.apply_discord_snapshot(realistic_snapshot(), epoch));
        assert_eq!(
            app.discord.home.me.as_ref().map(|m| m.id.as_str()),
            Some("live")
        );
        assert!(!app.discord.from_snapshot);

        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn snapshot_ignores_corrupt_or_wrong_version_files() {
        let dir = temp_cache_dir("corrupt");
        let mut app = AppState::for_host_pipe();
        app.remote_cache_dir = Some(dir.clone());
        let snap_path = app.discord_snapshot_path().expect("snapshot path");
        std::fs::write(&snap_path, b"{not valid json").expect("write corrupt");
        assert!(read_discord_snapshot(&snap_path).is_none());

        let mut wrong = realistic_snapshot();
        wrong.version = DISCORD_SNAPSHOT_VERSION + 99;
        write_discord_snapshot(&wrong, &snap_path).expect("write wrong version");
        assert!(read_discord_snapshot(&snap_path).is_none());

        let mut no_me = realistic_snapshot();
        no_me.home.me = None;
        write_discord_snapshot(&no_me, &snap_path).expect("write empty me");
        assert!(read_discord_snapshot(&snap_path).is_none());

        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn can_show_room_handles_connecting_ready_signed_out_and_error() {
        let mut app = AppState::for_host_pipe();
        assert!(!can_show_room(&app));

        app.discord.home.me = Some(DiscordMe {
            id: "1".into(),
            name: "Erix".into(),
            ..Default::default()
        });
        app.discord.status.state = "connecting".into();
        assert!(can_show_room(&app));

        app.discord.status.state = "ready".into();
        assert!(can_show_room(&app));

        app.discord.status.state = "error".into();
        assert!(!can_show_room(&app));

        app.discord.status.state = "signedOut".into();
        assert!(!can_show_room(&app));
    }

    #[test]
    fn warm_discord_waits_for_handle_and_marks_warmed_once_connected() {
        let dir = temp_cache_dir("warm");
        let mut app = AppState::for_host_pipe();
        app.remote_cache_dir = Some(dir.clone());
        let snap_path = app.discord_snapshot_path().expect("snapshot path");
        write_discord_snapshot(&realistic_snapshot(), &snap_path).expect("write snapshot");

        app.warm_discord();
        assert!(!app.discord.snapshot_hydrated);
        assert!(!app.discord.warmed);
        let snap = read_discord_snapshot(&snap_path).expect("read snapshot");
        assert!(app.apply_discord_snapshot(snap, app.discord.snapshot_epoch));
        assert!(app.discord.home.me.is_some());

        app.status = HostStatus::Connected;
        app.warm_discord();
        assert!(app.discord.warmed);
        app.warm_discord();
        assert!(app.discord.warmed);

        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn refresh_coalesces_waves_and_suppresses_ready_changed_burst() {
        let mut app = AppState::for_host_pipe();
        app.status = HostStatus::Connected;
        app.discord.refresh_pending = 2;

        app.refresh_discord_home();
        assert_eq!(app.discord.refresh_pending, 2);
        assert!(app.discord.refresh_queued);

        app.discord.refresh_queued = false;
        app.discord.refresh_pending = 0;
        app.discord.last_ready_refresh_at = Some(Instant::now());
        app.handle_discord_changed(DiscordChangedEvent {
            guild_id: None,
            friends: false,
            in_voice: None,
            ..Default::default()
        });
        assert_eq!(app.discord.refresh_pending, 0);
    }

    #[test]
    fn collect_discord_image_urls_preserves_priority_order_and_deduplicates() {
        let mut app = AppState::for_host_pipe();
        let snap = realistic_snapshot();
        app.discord.home = snap.home;
        app.discord.friends = snap.friends;
        let urls = app.collect_discord_image_urls();
        assert_eq!(
            urls.first().map(String::as_str),
            Some("https://cdn.discordapp.com/avatars/900/me.webp?size=64")
        );
        let unique: HashSet<&str> = urls.iter().map(String::as_str).collect();
        assert_eq!(unique.len(), urls.len());
    }

    #[test]
    fn bench_snapshot_hydrate_and_discord_view_build() {
        let dir = temp_cache_dir("bench");
        let mut app = AppState::for_host_pipe();
        app.remote_cache_dir = Some(dir.clone());
        let snap_path = app.discord_snapshot_path().expect("snapshot path");
        write_discord_snapshot(&realistic_snapshot(), &snap_path).expect("write snapshot");

        let t0 = Instant::now();
        let snap = read_discord_snapshot(&snap_path).expect("read snapshot");
        assert!(app.apply_discord_snapshot(snap, app.discord.snapshot_epoch));
        let hydrate_us = t0.elapsed().as_micros();

        let t1 = Instant::now();
        let _root = crate::discord::view(&app, 1.0);
        let first_view_us = t1.elapsed().as_micros();

        let mut samples_us = Vec::with_capacity(50);
        for _ in 0..50 {
            let start = Instant::now();
            let _root = crate::discord::view(&app, 1.0);
            samples_us.push(start.elapsed().as_micros());
        }
        samples_us.sort_unstable();
        let p50_us = samples_us[samples_us.len() / 2];
        let p95_us = samples_us[(samples_us.len() * 95) / 100];
        println!(
            "PERF native discord snapshot_hydrate={:.3}ms first_view={:.3}ms warm_view_p50={:.3}ms warm_view_p95={:.3}ms",
            hydrate_us as f64 / 1000.0,
            first_view_us as f64 / 1000.0,
            p50_us as f64 / 1000.0,
            p95_us as f64 / 1000.0,
        );
        assert!(hydrate_us < 100_000);
        assert!(first_view_us < 100_000);

        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn members_page_bucket_requests_missing_slices_and_deduplicates() {
        let mut items: Vec<Option<DiscordMemberItem>> = (0..100)
            .map(|i| {
                Some(DiscordMemberItem::Member(DiscordMember {
                    id: format!("u-{i}"),
                    name: format!("Member {i}"),
                    status: "online".into(),
                    ..Default::default()
                }))
            })
            .collect();
        items.resize(350, None);
        let ml = DiscordMemberList {
            online: 120,
            total: 350,
            rows: Some(350),
            items,
        };
        assert_eq!(members_page_bucket_to_request(&ml, 0..20), None);
        assert_eq!(members_page_bucket_to_request(&ml, 85..105), Some(100));
        assert_eq!(members_page_bucket_to_request(&ml, 210..240), Some(200));

        let mut app = AppState::for_host_pipe();
        app.discord.members_by_guild.insert("g-big".into(), ml);
        assert!(!app.request_discord_members_page("g-big", 210..240));
        assert_eq!(
            app.discord
                .members_requested_at
                .get("g-big")
                .map(|(b, _)| *b),
            Some(200)
        );
    }

    #[test]
    fn land_discord_prefetch_only_rebuilds_in_discord_room_and_skips_wrong_cache_keys() {
        let mut app = AppState::for_host_pipe();
        app.room = Room::Library;
        let url = "https://cdn.discordapp.com/avatars/1/a.webp?size=64".to_string();
        app.discord.prefetching_urls.insert(url.clone());

        let should_rebuild =
            app.land_discord_prefetch(vec![(url.clone(), Some(PathBuf::from("a.webp")))]);
        assert!(!should_rebuild);
        assert!(!app.discord.prefetching_urls.contains(&url));
        assert!(app.discord.warmed_image_urls.contains(&url));

        app.room = Room::Discord;
        let url2 = "https://cdn.discordapp.com/avatars/2/b.webp?size=64".to_string();
        app.discord.prefetching_urls.insert(url2.clone());
        let should_rebuild_dc =
            app.land_discord_prefetch(vec![(url2.clone(), Some(PathBuf::from("b.webp")))]);
        assert!(should_rebuild_dc);
        assert!(app.discord.warmed_image_urls.contains(&url2));
    }

    #[test]
    fn handle_discord_members_respects_show_members_and_place() {
        let mut app = AppState::for_host_pipe();
        app.room = Room::Discord;
        app.discord.place = DiscordPlace::Servers;
        app.discord.active_guild_id = Some("g-exo".into());
        app.discord.show_members = false;
        assert!(!app.handle_discord_members("g-exo"));

        app.discord.show_members = true;
        app.discord.place = DiscordPlace::Messages;
        assert!(!app.handle_discord_members("g-exo"));

        app.discord.place = DiscordPlace::Servers;
        assert!(app.handle_discord_members("g-exo"));
    }

    #[test]
    fn classic_layout_self_avatar_recovers_from_failure_and_prefetch_without_layout_switch() {
        let dir = temp_cache_dir("self-avatar-classic");
        let me_url =
            "https://cdn.discordapp.com/avatars/42/selfhash.webp?size=256&quality=lossless"
                .to_string();
        let disk_path = exo_rpc::remote_art::cache_path_for(&dir, &me_url);
        let mut png_bytes = Vec::new();
        {
            let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([88, 160, 240, 255]));
            let mut cur = std::io::Cursor::new(&mut png_bytes);
            img.write_to(&mut cur, image::ImageFormat::Png)
                .expect("encode avatar png");
        }
        std::fs::write(&disk_path, &png_bytes).expect("write avatar png");

        let mut app = AppState::for_host_pipe();
        app.room = Room::Discord;
        app.settings.discord_layout = Some("classic".into());
        app.discord.shop_open = true;
        app.remote_cache_dir = Some(dir.clone());
        app.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        app.discord.home.me = Some(DiscordMe {
            id: "42".into(),
            name: "Erix".into(),
            avatar: Some(me_url.clone()),
            status: Some("online".into()),
            look: None,
        });

        let canonical = exo_rpc::remote_art::canonical_cache_key(&me_url);
        app.images.borrow_mut().mark_failed(
            format!("rem-url:{canonical}"),
            crate::image_cache::CacheRoom::Discord,
        );
        app.images.borrow_mut().mark_failed(
            format!("rem:{canonical}@128"),
            crate::image_cache::CacheRoom::Discord,
        );
        app.discord.prefetched_urls.insert(me_url.clone());
        app.discord.prefetching_urls.insert(me_url.clone());

        let should_rebuild_on_fail = app.land_discord_prefetch(vec![(me_url.clone(), None)]);
        assert!(should_rebuild_on_fail);
        assert!(!app.discord.prefetching_urls.contains(&me_url));
        assert!(!app.discord.prefetched_urls.contains(&me_url));

        let img_panel = app
            .discord_remote_image_sized(&me_url, 64.0, 1.0)
            .expect("me_panel avatar must recover from disk without layout switch");
        img_panel.wait().expect("decode 64px avatar");
        assert!(img_panel.error().is_none());

        let img_shop = app
            .discord_remote_image_sized(&me_url, 128.0, 1.0)
            .expect("shop preview avatar must recover at 128px without layout switch");
        img_shop.wait().expect("decode 128px avatar");
        assert!(img_shop.error().is_none());
        assert!(
            !app.images
                .borrow()
                .is_failed(&format!("rem-url:{canonical}"))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discord_remote_image_sized_falls_back_to_ready_64_while_128_pending_without_refcell_panic() {
        let url = "https://cdn.discordapp.com/avatars/99/pending128.webp?size=256&quality=lossless";
        let canonical = exo_rpc::remote_art::canonical_cache_key(url);
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let ready64 = cache.rgba(64, 64, vec![200u8; 64 * 64 * 4]);
        ready64.wait().expect("64px avatar ready");
        assert!(ready64.is_ready());

        let mut fillers = Vec::new();
        for i in 0..16u8 {
            let mut b = vec![i; 2048 * 2048 * 4];
            b[0] = i;
            fillers.push(cache.rgba(2048, 2048, b));
        }
        let pending128 = cache.rgba(2048, 2048, vec![99u8; 2048 * 2048 * 4]);

        let mut app = AppState::for_host_pipe();
        app.room = Room::Discord;
        app.image_cache = Some(cache);
        app.images.borrow_mut().insert(
            format!("rem:{canonical}@64"),
            Some(ready64.clone()),
            crate::image_cache::CacheRoom::Discord,
            64.0,
            1.0,
        );
        app.images.borrow_mut().insert(
            format!("rem:{canonical}@128"),
            Some(pending128.clone()),
            crate::image_cache::CacheRoom::Discord,
            128.0,
            1.0,
        );

        assert!(
            !pending128.is_ready(),
            "@128 must still be pending so fallback_smaller executes"
        );
        let resolved = app
            .discord_remote_image_sized(url, 128.0, 1.0)
            .expect("must return ready @64 fallback without RefCell panic");
        assert_eq!(
            resolved.id(),
            ready64.id(),
            "must fall back to ready @64 while @128 is still pending"
        );
        assert!(resolved.is_ready());
        drop(fillers);
    }
}
