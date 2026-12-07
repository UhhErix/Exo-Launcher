use crate::discord_admin::{MemberDialogKind, ReportTarget, ServerSection, TIMEOUT_DURATIONS};
use crate::discord_look;
use crate::discord_pickers::{emoji_cdn_url, unicode_char_by_name};
use crate::discord_state::DiscordSettingsPage;
use crate::discord_voice_state::VoicePanel;
use crate::shell::room_icon;
use crate::state::{AppState, ContextMenuTarget, InputMode, LibrarySort, OpenDropdown, Room};
use exo_kit::{
    ContextMenuSpec, FG, MOTION_IN, MOTION_OUT, MenuAnchor, MenuEntry, MenuItem, SelectMenuSpec,
    SelectOption, bad, context_menu_layers_live, fg_secondary, fg_tertiary, hover_fill, icon_bell,
    icon_bell_off, icon_bookmark, icon_calendar, icon_camera, icon_chat, icon_check, icon_clock,
    icon_close, icon_copy, icon_download, icon_edit, icon_eye, icon_eye_off, icon_flag,
    icon_folder, icon_folder_plus, icon_forward, icon_gamepad, icon_hash, icon_inbox, icon_key,
    icon_link, icon_list, icon_notes, icon_pin, icon_play, icon_record_dot, icon_refresh,
    icon_replay, icon_reply, icon_scissors, icon_search, icon_select_many, icon_settings,
    icon_sliders, icon_smile, icon_sparkles, icon_thread, icon_trash, icon_user, icon_user_plus,
    icon_volume, icon_wrench, placeholder_fill, pressed_fill, select_menu_layers, store_logo,
};
use rune::{Align, Color, Cursor, El, Side, TextEdit, TextStyle, Tx, el, row, text};
use serde_json::json;
use std::rc::Rc;

const DISCORD_SERVER_HEAD: &str = "dc-server-head";
const QUICK_RX_ROW_H: f32 = 52.0;
const QUICK_RX_TILE: f32 = 44.0;
const QUICK_RX_DEFAULTS: [&str; 4] = ["thumbsup", "joy", "heart", "tada"];

fn id_badge(size: f32, color: Color) -> El {
    el().size(size, size)
        .radius(4.0)
        .fill(color)
        .center()
        .child(
            text("ID".to_string())
                .font(TextStyle::new(size * 0.5, 700.0))
                .color(exo_kit::BG),
        )
}

fn notify_level_label(level: i32) -> &'static str {
    match level {
        0 => "All messages",
        1 => "Only @mentions",
        2 => "Nothing",
        _ => "Use category default",
    }
}

fn quick_reaction_key_parts(key: &str) -> (Option<&'static str>, Option<(String, bool)>) {
    if let Some(ch) = unicode_char_by_name(key) {
        return (Some(ch), None);
    }
    if let Some((name, id)) = key.rsplit_once(':')
        && id.chars().all(|c| c.is_ascii_digit())
        && !id.is_empty()
    {
        return (None, Some((id.to_string(), name.starts_with('a'))));
    }
    (None, None)
}

fn quick_reaction_tiles(s: &AppState, channel_id: &str, message_id: &str) -> El {
    let keys: Vec<String> = if s.discord.chat.picker.emoji_reactions.is_empty() {
        QUICK_RX_DEFAULTS.iter().map(|k| k.to_string()).collect()
    } else {
        s.discord
            .chat
            .picker
            .emoji_reactions
            .iter()
            .take(4)
            .cloned()
            .collect()
    };
    let scale = crate::discord::ui_scale(s);
    let mut tiles = row()
        .key("dc-msg-quick-rx")
        .w_full()
        .h(QUICK_RX_ROW_H)
        .gap(4.0)
        .items_center();
    for key in keys {
        let (glyph, custom) = quick_reaction_key_parts(&key);
        let label = match (glyph, &custom) {
            (Some(_), _) => crate::discord_pickers::emoji_aria_label(&key),
            (None, Some((id, _))) => format!("React with :{id}:"),
            (None, None) => format!("React with {key}"),
        };
        let mut tile = el()
            .key(format!("dc-qrx-{key}"))
            .role("button")
            .label(label)
            .size(QUICK_RX_TILE, QUICK_RX_TILE)
            .radius(8.0)
            .fill(placeholder_fill())
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .center()
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down();
        if let Some(ch) = glyph {
            tile = tile.child(
                text(ch.to_string())
                    .font(TextStyle::new(22.0, 400.0))
                    .color(FG),
            );
        } else if let Some((id, animated)) = custom
            && let Some(img) = s
                .remote_image_sized(&emoji_cdn_url(&id, animated, 48), 22.0, scale)
                .or_else(|| s.remote_image_sized(&emoji_cdn_url(&id, false, 48), 22.0, scale))
        {
            tile = tile.child(
                el().size(22.0, 22.0)
                    .pixels_fit(img.pixels(), rune::SurfaceFit::Fit),
            );
        }
        let reaction = key.clone();
        let cid = channel_id.to_string();
        let mid = message_id.to_string();
        tiles = tiles.child(tile.on_press(move |s: &mut AppState| {
            s.toggle_discord_reaction(&cid, &mid, &reaction, false);
        }));
    }
    tiles
}

fn room_submenu(current: Room) -> Vec<MenuEntry<AppState>> {
    Room::NAV_TABS
        .into_iter()
        .enumerate()
        .map(|(idx, r)| {
            MenuEntry::item(
                MenuItem::new(format!("ctx-sub-room-{}", r.key()), r.label())
                    .icon(room_icon(r, false))
                    .hint(format!("Ctrl+{}", idx + 1))
                    .checked(r == current)
                    .on_select(move |s: &mut AppState, _| {
                        s.input_mode = InputMode::Pointer;
                        s.switch_room(r);
                    }),
            )
        })
        .collect()
}

fn music_service_submenu(current_id: &str) -> Vec<MenuEntry<AppState>> {
    [
        ("spotify", "Spotify", "spotify"),
        ("apple", "Apple Music", "apple-music"),
        ("youtube", "YouTube Music", "youtube"),
    ]
    .into_iter()
    .map(|(id, label, logo_id)| {
        let mut item = MenuItem::new(format!("ctx-sub-music-{id}"), label)
            .checked(current_id == id)
            .on_select(move |s: &mut AppState, _| s.set_music_service(id));
        if let Some(logo) = store_logo(logo_id, 16.0) {
            item = item.icon(logo);
        }
        MenuEntry::item(item)
    })
    .collect()
}

fn text_size_submenu(current: &str) -> Vec<MenuEntry<AppState>> {
    [("small", "Small"), ("normal", "Normal"), ("large", "Large")]
        .into_iter()
        .map(|(val, label)| {
            MenuEntry::item(
                MenuItem::new(format!("ctx-sub-text-{val}"), label)
                    .checked(current == val)
                    .on_select(move |s: &mut AppState, _| s.set_text_size(val)),
            )
        })
        .collect()
}

const STATUS_DURATIONS: [(i32, &str); 6] = [
    (15, "For 15 minutes"),
    (60, "For 1 hour"),
    (480, "For 8 hours"),
    (1440, "For 24 hours"),
    (4320, "For 3 days"),
    (0, "Forever"),
];

const MUTE_DURATIONS: [(i32, &str); 6] = [
    (15, "For 15 minutes"),
    (60, "For 1 hour"),
    (180, "For 3 hours"),
    (480, "For 8 hours"),
    (1440, "For 24 hours"),
    (0, "Until you turn it back on"),
];

fn status_duration_submenu(code: &'static str) -> Vec<MenuEntry<AppState>> {
    STATUS_DURATIONS
        .into_iter()
        .map(|(mins, label)| {
            MenuEntry::item(
                MenuItem::new(format!("dc-status-{code}-{mins}"), label)
                    .on_select(move |s: &mut AppState, _| s.set_discord_status_for(code, mins)),
            )
        })
        .collect()
}

fn channel_mute_submenu(channel_id: &str) -> Vec<MenuEntry<AppState>> {
    MUTE_DURATIONS
        .into_iter()
        .map(|(mins, label)| {
            let cid = channel_id.to_string();
            MenuEntry::item(
                MenuItem::new(format!("dc-ch-mute-{cid}-{mins}"), label).on_select(
                    move |s: &mut AppState, _| {
                        s.discord_channel_notify(&cid, Some(true), (mins > 0).then_some(mins), None)
                    },
                ),
            )
        })
        .collect()
}

fn channel_notify_submenu(channel_id: &str, current: Option<i32>) -> Vec<MenuEntry<AppState>> {
    [
        (3, "Use category default"),
        (0, "All messages"),
        (1, "Only @mentions"),
        (2, "Nothing"),
    ]
    .into_iter()
    .map(|(lvl, label)| {
        let cid = channel_id.to_string();
        MenuEntry::item(
            MenuItem::new(format!("dc-ch-notify-{cid}-{lvl}"), label)
                .checked(current == Some(lvl))
                .on_select(move |s: &mut AppState, _| {
                    s.discord_channel_notify(&cid, None, None, Some(lvl))
                }),
        )
    })
    .collect()
}

fn server_mute_submenu(guild_id: &str) -> Vec<MenuEntry<AppState>> {
    MUTE_DURATIONS
        .into_iter()
        .map(|(mins, label)| {
            let gid = guild_id.to_string();
            MenuEntry::item(
                MenuItem::new(format!("dc-srv-mute-{gid}-{mins}"), label).on_select(
                    move |s: &mut AppState, _| {
                        let body = if mins > 0 {
                            json!({ "guildId": gid, "muted": true, "minutes": mins })
                        } else {
                            json!({ "guildId": gid, "muted": true })
                        };
                        s.discord_server_action("mute", body);
                    },
                ),
            )
        })
        .collect()
}

fn server_notify_submenu(guild_id: &str) -> Vec<MenuEntry<AppState>> {
    [(0, "All messages"), (1, "Only @mentions"), (2, "Nothing")]
        .into_iter()
        .map(|(lvl, label)| {
            let gid = guild_id.to_string();
            MenuEntry::item(
                MenuItem::new(format!("dc-srv-notify-{gid}-{lvl}"), label).on_select(
                    move |s: &mut AppState, _| {
                        s.discord_server_action("notify", json!({ "guildId": gid, "level": lvl }));
                    },
                ),
            )
        })
        .collect()
}

fn voice_volume_submenu(user_id: &str, current: f32) -> Vec<MenuEntry<AppState>> {
    [25.0, 50.0, 75.0, 100.0, 150.0, 200.0]
        .into_iter()
        .map(|vol| {
            let uid = user_id.to_string();
            MenuEntry::item(
                MenuItem::new(
                    format!("dc-vol-{uid}-{}", vol as i32),
                    format!("{}%", vol as i32),
                )
                .checked((current - vol).abs() < 1.0)
                .on_select(move |s: &mut AppState, _| {
                    s.set_discord_user_mix(&uid, Some(vol), None, None)
                }),
            )
        })
        .collect()
}

fn discord_status_entries(s: &AppState) -> Vec<MenuEntry<AppState>> {
    let me_id = s
        .discord
        .home
        .me
        .as_ref()
        .map(|m| m.id.clone())
        .unwrap_or_default();
    let has_custom = s
        .discord
        .custom_status
        .as_deref()
        .is_some_and(|t| !t.trim().is_empty());

    let mut acc_entries: Vec<MenuEntry<AppState>> = s
        .discord
        .accounts
        .iter()
        .map(|acc| {
            let aid = acc.id.clone();
            MenuEntry::item(
                MenuItem::new(format!("dc-switch-acc-{}", acc.id), acc.name.clone())
                    .checked(acc.current)
                    .disabled(acc.current)
                    .on_select(move |s: &mut AppState, _| s.switch_discord_account(&aid)),
            )
        })
        .collect();
    if !acc_entries.is_empty() {
        acc_entries.push(MenuEntry::Separator);
    }
    acc_entries.push(MenuEntry::item(
        MenuItem::new("dc-add-account", "Add an account")
            .disabled(s.discord.accounts.len() >= 5)
            .on_select(|s: &mut AppState, _| s.start_discord_signin()),
    ));

    let current = s
        .discord
        .home
        .me
        .as_ref()
        .and_then(|m| m.status.clone())
        .unwrap_or_else(|| "online".into());
    let status_row = |key: &'static str, label: &'static str, code: &'static str| {
        MenuItem::new(key, label)
            .checked(current == code)
            .submenu(status_duration_submenu(code))
    };
    vec![
        MenuEntry::item(status_row("dc-set-status-online", "Online", "online")),
        MenuEntry::item(status_row("dc-set-status-idle", "Idle", "idle")),
        MenuEntry::item(status_row("dc-set-status-dnd", "Do not disturb", "dnd")),
        MenuEntry::item(status_row(
            "dc-set-status-invisible",
            "Invisible",
            "invisible",
        )),
        MenuEntry::Separator,
        MenuEntry::item(
            MenuItem::new(
                "dc-custom-status",
                if has_custom {
                    "Edit custom status"
                } else {
                    "Set a custom status"
                },
            )
            .on_select(|s: &mut AppState, _| {
                let existing = s.discord.custom_status.clone().unwrap_or_default();
                s.discord.custom_status_input = TextEdit::new(&existing);
                s.discord.custom_status_open = true;
            }),
        ),
        MenuEntry::item(MenuItem::new("dc-view-profile", "View profile").on_select(
            move |s: &mut AppState, _| {
                let me = s.discord.home.me.as_ref();
                let uid = me.map(|m| m.id.clone()).unwrap_or_default();
                let name = me.map(|m| m.name.clone()).unwrap_or_default();
                let avatar = me.and_then(|m| m.avatar.clone());
                let handle = name.split(' ').next().unwrap_or_default().to_lowercase();
                crate::discord_profile::open_profile(s, &uid, &name, &handle, avatar.as_deref());
            },
        )),
        MenuEntry::item(MenuItem::new("dc-edit-profile", "Edit profile").on_select(
            |s: &mut AppState, _| {
                s.open_discord_settings(DiscordSettingsPage::Profiles);
            },
        )),
        MenuEntry::item(
            MenuItem::new("dc-switch-accounts", "Switch accounts").submenu(acc_entries),
        ),
        MenuEntry::Separator,
        MenuEntry::item(
            MenuItem::new("dc-voice-settings", "Voice settings").on_select(
                |s: &mut AppState, _| {
                    s.open_discord_settings(DiscordSettingsPage::Voice);
                },
            ),
        ),
        MenuEntry::Separator,
        MenuEntry::item(
            MenuItem::new("dc-copy-my-id", "Copy user ID")
                .trailing_icon(icon_copy(16.0, fg_secondary()))
                .disabled(me_id.is_empty())
                .on_select(move |s: &mut AppState, tx| {
                    tx.copy(me_id.clone());
                    s.notice = Some("Copied user ID".into());
                }),
        ),
    ]
}

fn discord_audio_quick_entries(s: &AppState, input: bool) -> Vec<MenuEntry<AppState>> {
    let mut items = Vec::new();
    items.push(MenuEntry::Section(
        if input {
            "Input device"
        } else {
            "Output device"
        }
        .into(),
    ));
    let (devices, chosen) = if let Some(ref a) = s.discord.voice_ui.audio {
        if input {
            (a.inputs.as_slice(), a.input.as_deref().unwrap_or(""))
        } else {
            (a.outputs.as_slice(), a.output.as_deref().unwrap_or(""))
        }
    } else {
        (&[][..], "")
    };
    items.push(MenuEntry::item(
        MenuItem::new(
            if input {
                "dc-aq-in-default"
            } else {
                "dc-aq-out-default"
            },
            "Default",
        )
        .checked(chosen.is_empty())
        .on_select(move |s: &mut AppState, _| {
            if input {
                s.set_discord_audio(json!({ "input": "" }));
            } else {
                s.set_discord_audio(json!({ "output": "" }));
            }
        }),
    ));
    for d in devices {
        let did = d.id.clone();
        items.push(MenuEntry::item(
            MenuItem::new(
                format!("dc-aq-{}-{}", if input { "in" } else { "out" }, d.id),
                d.name.clone(),
            )
            .checked(chosen == d.id)
            .on_select(move |s: &mut AppState, _| {
                if input {
                    s.set_discord_audio(json!({ "input": did }));
                } else {
                    s.set_discord_audio(json!({ "output": did }));
                }
            }),
        ));
    }
    items.push(MenuEntry::Separator);
    items.push(MenuEntry::item(
        MenuItem::new("dc-aq-voice-settings", "Voice settings")
            .icon(icon_settings(16.0, FG))
            .on_select(|s: &mut AppState, _| s.open_discord_settings(DiscordSettingsPage::Voice)),
    ));
    items
}

pub fn context_menu_overlay(s: &AppState, cx: &rune::Cx<AppState>) -> Vec<El> {
    let Some(ref cm) = s.context_menu else {
        return Vec::new();
    };
    let discord_menu = matches!(
        cm.target,
        ContextMenuTarget::DiscordStatusMenu
            | ContextMenuTarget::DiscordAudioQuick { .. }
            | ContextMenuTarget::DiscordGoLiveMenu
            | ContextMenuTarget::DiscordDm { .. }
            | ContextMenuTarget::DiscordChannel { .. }
            | ContextMenuTarget::DiscordCategory { .. }
            | ContextMenuTarget::DiscordServer { .. }
            | ContextMenuTarget::DiscordMessage { .. }
            | ContextMenuTarget::DiscordMember { .. }
    );
    let _menu_style = discord_menu.then(exo_kit::MenuStyleScope::discord);
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let return_focus = match &cm.target {
        ContextMenuTarget::SearchCapsule => Some("search-capsule".to_string()),
        ContextMenuTarget::NavTab(r) => Some(r.key().to_string()),
        ContextMenuTarget::CaptureButton => Some(
            if s.media
                .capture_status
                .as_ref()
                .and_then(|st| st.state.as_ref())
                .is_some_and(|l| l.recording)
            {
                "top-capture-rec".to_string()
            } else {
                "top-capture-btn".to_string()
            },
        ),
        ContextMenuTarget::SettingsButton => Some("nav-settings".to_string()),
        ContextMenuTarget::GameCard(id) => Some(format!("tile-{id}")),
        ContextMenuTarget::DiscordStatusMenu => Some("dc-me-trigger".to_string()),
        ContextMenuTarget::DiscordAudioQuick { input } => {
            Some(if *input { "dc-me-mute" } else { "dc-me-deafen" }.to_string())
        }
        _ => None,
    };

    let (menu_id, anchor, width) = match &cm.target {
        ContextMenuTarget::DiscordStatusMenu => (
            "dc-status-menu".to_string(),
            MenuAnchor::Element {
                key: "dc-me-trigger".to_string(),
                side: Side::Top,
                align: Align::Start,
                gap: 8.0,
            },
            240.0,
        ),
        ContextMenuTarget::DiscordAudioQuick { input } => (
            "dc-audio-quick-menu".to_string(),
            if cm.x > 0.0 || cm.y > 0.0 {
                MenuAnchor::Point(cm.x, cm.y)
            } else {
                MenuAnchor::Element {
                    key: if *input { "dc-me-mute" } else { "dc-me-deafen" }.to_string(),
                    side: Side::Top,
                    align: Align::Start,
                    gap: 8.0,
                }
            },
            240.0,
        ),
        ContextMenuTarget::DiscordGoLiveMenu => (
            "dc-golive-menu".to_string(),
            MenuAnchor::Element {
                key: "dc-voice-share".to_string(),
                side: Side::Top,
                align: Align::Center,
                gap: 10.0,
            },
            240.0,
        ),
        ContextMenuTarget::NavTab(room) => (
            "exo-ctx".to_string(),
            MenuAnchor::Element {
                key: room.key().to_string(),
                side: Side::Bottom,
                align: Align::Start,
                gap: 12.0,
            },
            240.0,
        ),
        ContextMenuTarget::SearchCapsule
        | ContextMenuTarget::CaptureButton
        | ContextMenuTarget::SettingsButton => (
            "exo-ctx".to_string(),
            MenuAnchor::Element {
                key: return_focus.clone().unwrap_or_default(),
                side: Side::Bottom,
                align: if cm.target == ContextMenuTarget::SearchCapsule {
                    Align::Start
                } else {
                    Align::End
                },
                gap: 12.0,
            },
            240.0,
        ),
        _ => (
            "exo-ctx".to_string(),
            match cm.anchor_key.clone() {
                Some(key) if key == DISCORD_SERVER_HEAD => cx.window_layout(&key).map_or(
                    MenuAnchor::Element {
                        key: key.clone(),
                        side: Side::Bottom,
                        align: Align::Start,
                        gap: discord_look::MENU_HEAD_GAP,
                    },
                    |[x, y, _, h]| {
                        MenuAnchor::Point(
                            x + discord_look::MENU_HEAD_DX,
                            y + h + discord_look::MENU_HEAD_GAP,
                        )
                    },
                ),
                Some(key) => MenuAnchor::Element {
                    key,
                    side: Side::Bottom,
                    align: Align::End,
                    gap: 6.0,
                },
                None => MenuAnchor::Point(cm.x, cm.y),
            },
            240.0,
        ),
    };
    let width = if discord_menu {
        discord_look::MENU_W
    } else {
        width
    };

    let entries = match cm.target.clone() {
        ContextMenuTarget::SearchCapsule => vec![
            MenuEntry::item(
                MenuItem::new("ctx-search-open", "Open search")
                    .icon(icon_search(16.0, FG))
                    .hint("Ctrl+K")
                    .on_select(|s: &mut AppState, tx| s.open_palette(tx)),
            ),
            MenuEntry::item(
                MenuItem::new("ctx-search-key", "Activate a key")
                    .icon(icon_key(16.0, FG))
                    .on_select(|s: &mut AppState, tx| s.open_key_modal(tx)),
            ),
            MenuEntry::Separator,
            MenuEntry::item(
                MenuItem::new("ctx-search-refresh", "Refresh library")
                    .icon(icon_refresh(16.0, FG))
                    .on_select(|s: &mut AppState, _| s.refresh_library()),
            ),
            MenuEntry::item(
                MenuItem::new("ctx-search-tour", "Guided tour")
                    .icon(icon_sparkles(16.0, FG))
                    .on_select(|s: &mut AppState, _| s.start_tour()),
            ),
        ],
        ContextMenuTarget::NavTab(room) => {
            let mut items = vec![
                MenuEntry::item(
                    MenuItem::new(
                        format!("ctx-nav-open-{}", room.key()),
                        format!("Open {}", room.label()),
                    )
                    .icon(room_icon(room, false))
                    .checked(s.room == room)
                    .on_select(move |s: &mut AppState, _| {
                        s.input_mode = InputMode::Pointer;
                        s.switch_room(room);
                    }),
                ),
                MenuEntry::item(
                    MenuItem::new("ctx-nav-rooms", "Go to room")
                        .icon(icon_sliders(16.0, FG))
                        .submenu(room_submenu(s.room)),
                ),
                MenuEntry::Separator,
            ];
            match room {
                Room::Library => {
                    items.push(MenuEntry::item(
                        MenuItem::new(
                            "ctx-nav-all-games",
                            if s.library_all_games {
                                "Back to home deck"
                            } else {
                                "Show all games"
                            },
                        )
                        .icon(room_icon(Room::Library, false))
                        .on_select(|s: &mut AppState, _| {
                            s.switch_room(Room::Library);
                            s.library_all_games = !s.library_all_games;
                        }),
                    ));
                    items.push(MenuEntry::item(
                        MenuItem::new("ctx-nav-refresh-lib", "Refresh library")
                            .icon(icon_refresh(16.0, FG))
                            .on_select(|s: &mut AppState, _| s.refresh_library()),
                    ));
                }
                Room::Music => {
                    let cur_id = s.media.music_service.id();
                    items.push(MenuEntry::item(
                        MenuItem::new("ctx-nav-music-svc", "Music service")
                            .icon(room_icon(Room::Music, false))
                            .submenu(music_service_submenu(cur_id)),
                    ));
                }
                _ => {
                    items.push(MenuEntry::item(
                        MenuItem::new("ctx-nav-search", "Open search")
                            .icon(icon_search(16.0, FG))
                            .hint("Ctrl+K")
                            .on_select(|s: &mut AppState, tx| s.open_palette(tx)),
                    ));
                }
            }
            items.push(MenuEntry::Separator);
            items.push(MenuEntry::item(
                MenuItem::new("ctx-nav-settings", "Open settings")
                    .icon(icon_settings(16.0, FG))
                    .hint("Ctrl+,")
                    .on_select(|s: &mut AppState, _| s.switch_room(Room::Settings)),
            ));
            items
        }
        ContextMenuTarget::CaptureButton => {
            let live = s
                .media
                .capture_status
                .as_ref()
                .and_then(|st| st.state.as_ref());
            let buffering = live.is_some_and(|l| l.buffering || l.replay);
            let recording = live.is_some_and(|l| l.recording);
            let mut rec_item = MenuItem::new(
                "ctx-cap-record",
                if recording {
                    "Stop recording"
                } else {
                    "Start recording"
                },
            )
            .icon(icon_record_dot(16.0, if recording { bad() } else { FG }))
            .hint("Ctrl+Alt+F9")
            .on_select(|s: &mut AppState, _| s.capture_act("record"));
            if recording {
                rec_item = rec_item.danger();
            }
            vec![
                MenuEntry::item(
                    MenuItem::new("ctx-cap-replay", "Save replay")
                        .icon(icon_replay(
                            16.0,
                            if buffering { FG } else { fg_tertiary() },
                        ))
                        .hint(if buffering {
                            "Ctrl+Alt+F10"
                        } else {
                            crate::captures::replay_unavailable_reason(s)
                        })
                        .disabled(!buffering)
                        .on_select(|s: &mut AppState, _| s.capture_act("saveReplay")),
                ),
                MenuEntry::item(rec_item),
                MenuEntry::item(
                    MenuItem::new("ctx-cap-snip", "Snip screen")
                        .icon(icon_scissors(16.0, FG))
                        .hint("Ctrl+Alt+F8")
                        .on_select(|s: &mut AppState, _| s.capture_act("snip")),
                ),
                MenuEntry::Separator,
                MenuEntry::item(
                    MenuItem::new("ctx-cap-settings", "Capture settings")
                        .icon(icon_settings(16.0, FG))
                        .on_select(|s: &mut AppState, _| s.open_capture_settings()),
                ),
            ]
        }
        ContextMenuTarget::SettingsButton => {
            let text_size = s.settings.text_size.as_deref().unwrap_or("normal");
            vec![
                MenuEntry::item(
                    MenuItem::new("ctx-set-open", "Open settings")
                        .icon(icon_settings(16.0, FG))
                        .hint("Ctrl+,")
                        .on_select(|s: &mut AppState, _| s.switch_room(Room::Settings)),
                ),
                MenuEntry::item(
                    MenuItem::new("ctx-set-text-size", "Text size")
                        .icon(icon_sliders(16.0, FG))
                        .submenu(text_size_submenu(text_size)),
                ),
                MenuEntry::Separator,
                MenuEntry::item(
                    MenuItem::new("ctx-set-updates", "Check for updates")
                        .icon(icon_refresh(16.0, FG))
                        .on_select(|s: &mut AppState, _| s.check_app_update()),
                ),
                MenuEntry::item(
                    MenuItem::new("ctx-set-tour", "Guided tour")
                        .icon(icon_sparkles(16.0, FG))
                        .on_select(|s: &mut AppState, _| s.start_tour()),
                ),
            ]
        }
        ContextMenuTarget::GameCard(game_id) => {
            let game = s.games.iter().find(|g| g.id == *game_id);
            let is_running = game.is_some_and(|g| g.is_running);
            let can_stop = game.is_some_and(|g| g.can_stop);
            let is_installed = game.is_some_and(|g| g.installed);
            let is_add_portable = game.is_some_and(|g| g.is_add_portable);
            let is_riot = game.is_some_and(|g| g.store == "riot");
            let is_update =
                game.is_some_and(|g| g.update_available && g.installed && !g.is_running);
            let is_hidden = s
                .settings
                .hidden_games
                .iter()
                .any(|h| h.eq_ignore_ascii_case(&game_id));
            let mut items: Vec<MenuEntry<AppState>> = Vec::new();
            if !is_running && !can_stop {
                let primary_label = if is_update {
                    "Update"
                } else if is_installed {
                    "Play"
                } else {
                    "Install"
                };
                let primary_icon = if is_installed {
                    icon_play(16.0, FG)
                } else {
                    icon_download(16.0, FG)
                };
                let gid_primary = game_id.clone();
                items.push(MenuEntry::item(
                    MenuItem::new("ctx-game-primary", primary_label)
                        .icon(primary_icon)
                        .on_select(move |s: &mut AppState, _| {
                            if !is_installed {
                                s.install_game(&gid_primary);
                            } else if is_update {
                                s.update_game(&gid_primary);
                            } else {
                                s.launch_game_held(&gid_primary);
                            }
                        }),
                ));
            }
            if is_riot && is_installed && !is_running {
                for acct in &s.lib.riot_other_accounts {
                    let gid_as = game_id.clone();
                    let akey = acct.key.clone();
                    let aname = acct.name.clone();
                    items.push(MenuEntry::item(
                        MenuItem::new(
                            format!("ctx-game-as-{}", acct.key),
                            format!("Play as {}", acct.name),
                        )
                        .icon(icon_play(16.0, FG))
                        .on_select(move |s: &mut AppState, _| {
                            s.play_game_as_riot_account(&gid_as, &akey, &aname);
                        }),
                    ));
                }
            }
            if is_installed {
                let gid_folder = game_id.clone();
                items.push(MenuEntry::item(
                    MenuItem::new("ctx-game-folder", "Open folder")
                        .icon(icon_folder(16.0, FG))
                        .on_select(move |s: &mut AppState, _| s.open_game_folder(&gid_folder)),
                ));
                if !is_add_portable {
                    let gid_props = game_id.clone();
                    items.push(MenuEntry::item(
                        MenuItem::new("ctx-game-props", "Properties")
                            .icon(icon_sliders(16.0, FG))
                            .on_select(move |s: &mut AppState, _| {
                                s.open_game_page(&gid_props);
                                s.props_open = true;
                            }),
                    ));
                }
            }
            let gid_hide = game_id.clone();
            items.push(MenuEntry::item(
                MenuItem::new(
                    "ctx-game-hide",
                    if is_hidden {
                        "Unhide game"
                    } else {
                        "Hide game"
                    },
                )
                .icon(if is_hidden {
                    icon_eye(16.0, FG)
                } else {
                    icon_eye_off(16.0, FG)
                })
                .on_select(move |s: &mut AppState, _| s.toggle_hide_game(&gid_hide)),
            ));
            items
        }
        ContextMenuTarget::DiscordStatusMenu => discord_status_entries(s),
        ContextMenuTarget::DiscordAudioQuick { input } => discord_audio_quick_entries(s, input),
        ContextMenuTarget::DiscordDm {
            dm_id,
            user_id,
            name,
            username,
            unread,
            muted,
            group,
        } => {
            let pinned = s.is_dm_pinned(&dm_id);
            let mut items = vec![
                MenuEntry::item(
                    MenuItem::new("dc-dm-read", "Mark as read")
                        .disabled(!unread)
                        .on_select({
                            let cid = dm_id.clone();
                            move |s: &mut AppState, _| s.discord_channel_action(&cid, "markRead")
                        }),
                ),
                MenuEntry::item(
                    MenuItem::new("dc-dm-pin", if pinned { "Unpin DM" } else { "Pin DM" })
                        .trailing_icon(icon_pin(16.0, fg_secondary()))
                        .on_select({
                            let cid = dm_id.clone();
                            move |s: &mut AppState, _| s.toggle_pin_dm(&cid)
                        }),
                ),
                MenuEntry::Separator,
            ];

            if !group {
                if let Some(uid) = user_id {
                    let is_friend = s
                        .discord
                        .friends
                        .iter()
                        .any(|f| f.id == uid && f.kind == "friend");
                    let is_ignored = s.discord.ignored_users.contains(&uid);
                    let handle = username
                        .as_deref()
                        .filter(|u| !u.is_empty())
                        .unwrap_or(&name)
                        .to_string();

                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-profile", "Profile").on_select({
                            let cid = dm_id.clone();
                            move |s: &mut AppState, _| {
                                s.open_discord_dm(&cid);
                                s.discord.show_members = true;
                            }
                        }),
                    ));
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-mention", "Mention").on_select({
                            let cid = dm_id.clone();
                            let u = uid.clone();
                            move |s: &mut AppState, _| {
                                s.open_discord_dm(&cid);
                                s.mention_user_in_composer(&u);
                            }
                        }),
                    ));
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-message", "Message").on_select({
                            let cid = dm_id.clone();
                            move |s: &mut AppState, _| s.open_discord_dm(&cid)
                        }),
                    ));
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-call", "Start a call").on_select({
                            let cid = dm_id.clone();
                            move |s: &mut AppState, _| {
                                s.open_discord_dm(&cid);
                                s.join_discord_voice(None, &cid);
                                s.discord_ring_dm(&cid);
                            }
                        }),
                    ));
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-close", "Close DM").on_select({
                            let cid = dm_id.clone();
                            move |s: &mut AppState, _| s.discord_channel_action(&cid, "closeDm")
                        }),
                    ));
                    items.push(MenuEntry::Separator);
                    items.push(MenuEntry::item(
                        MenuItem::new(
                            "dc-dm-friend",
                            if is_friend {
                                "Remove friend"
                            } else {
                                "Add friend"
                            },
                        )
                        .on_select({
                            let u = uid.clone();
                            move |s: &mut AppState, _| {
                                if is_friend {
                                    s.remove_discord_friend(&u);
                                } else {
                                    s.discord_friend_action("add", &u);
                                }
                            }
                        }),
                    ));
                    items.push(MenuEntry::item(
                        MenuItem::new(
                            "dc-dm-ignore",
                            if is_ignored { "Unignore" } else { "Ignore" },
                        )
                        .on_select({
                            let u = uid.clone();
                            move |s: &mut AppState, _| s.toggle_ignore_user(&u)
                        }),
                    ));
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-block", "Block").danger().on_select({
                            let u = uid.clone();
                            move |s: &mut AppState, _| s.discord_friend_action("block", &u)
                        }),
                    ));
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-report", "Report")
                            .trailing_icon(icon_flag(16.0, bad()))
                            .danger()
                            .on_select({
                                let u = uid.clone();
                                let n = name.clone();
                                move |s: &mut AppState, _| {
                                    s.open_discord_report(crate::discord_admin::ReportTarget {
                                        kind: "user".into(),
                                        ids: std::collections::HashMap::from([(
                                            "userId".into(),
                                            u.clone(),
                                        )]),
                                        preview_name: n.clone(),
                                        preview_text: None,
                                        user_id: Some(u.clone()),
                                        can_delete: false,
                                    });
                                }
                            }),
                    ));
                    items.push(MenuEntry::Separator);
                    if muted {
                        items.push(MenuEntry::item(
                            MenuItem::new("dc-dm-unmute", format!("Unmute @{handle}")).on_select({
                                let cid = dm_id.clone();
                                move |s: &mut AppState, _| {
                                    s.discord_channel_notify(&cid, Some(false), None, None)
                                }
                            }),
                        ));
                    } else {
                        items.push(MenuEntry::item(
                            MenuItem::new("dc-dm-mute", format!("Mute @{handle}"))
                                .submenu(channel_mute_submenu(&dm_id)),
                        ));
                    }
                    items.push(MenuEntry::Separator);
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-copy-user", "Copy username").on_select(
                            move |s: &mut AppState, tx| {
                                tx.copy(handle.clone());
                                s.notice = Some("Copied username".into());
                            },
                        ),
                    ));
                    if s.discord.developer_mode {
                        items.push(MenuEntry::item(
                            MenuItem::new("dc-dm-copy-uid", "Copy user ID")
                                .trailing_icon(icon_copy(16.0, fg_secondary()))
                                .on_select(move |s: &mut AppState, tx| {
                                    tx.copy(uid.clone());
                                    s.notice = Some("Copied user ID".into());
                                }),
                        ));
                    }
                }
            } else {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-dm-group-call", "Start a call").on_select({
                        let cid = dm_id.clone();
                        move |s: &mut AppState, _| {
                            s.open_discord_dm(&cid);
                            s.join_discord_voice(None, &cid);
                            s.discord_ring_dm(&cid);
                        }
                    }),
                ));
                items.push(MenuEntry::item(
                    MenuItem::new("dc-dm-group-leave", "Leave group")
                        .danger()
                        .on_select({
                            let cid = dm_id.clone();
                            move |s: &mut AppState, _| s.discord_channel_action(&cid, "closeDm")
                        }),
                ));
                items.push(MenuEntry::Separator);
                if muted {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-group-unmute", "Unmute group").on_select({
                            let cid = dm_id.clone();
                            move |s: &mut AppState, _| {
                                s.discord_channel_notify(&cid, Some(false), None, None)
                            }
                        }),
                    ));
                } else {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-dm-group-mute", "Mute group")
                            .submenu(channel_mute_submenu(&dm_id)),
                    ));
                }
                items.push(MenuEntry::Separator);
            }

            if s.discord.developer_mode {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-dm-copy-cid", "Copy channel ID")
                        .trailing_icon(icon_copy(16.0, fg_secondary()))
                        .on_select(move |s: &mut AppState, tx| {
                            tx.copy(dm_id.clone());
                            s.notice = Some("Copied channel ID".into());
                        }),
                ));
            }
            items
        }
        ContextMenuTarget::DiscordChannel {
            guild_id,
            channel_id,
            name: _,
            kind,
            unread,
            muted,
            can_edit,
            can_manage,
        } => {
            let link = format!("https://discord.com/channels/{guild_id}/{channel_id}");
            let is_voice = matches!(kind.as_str(), "voice" | "stage");
            let ch_info = s
                .discord
                .channels_by_guild
                .get(&guild_id)
                .and_then(|c| c.channels.iter().find(|x| x.id == channel_id));
            let ch_status = ch_info.and_then(|c| c.status.clone());
            let can_set_status = ch_info.is_some_and(|c| c.can_set_status);
            let notify_level = ch_info.and_then(|c| c.notify);
            let ch_name = ch_info
                .map(|c| c.name.clone())
                .unwrap_or_else(|| "channel".into());
            let guild_name = s
                .discord
                .home
                .guilds
                .iter()
                .find(|g| g.id == guild_id)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "Server".into());
            let mut items = vec![
                MenuEntry::item(
                    MenuItem::new("dc-ch-read", "Mark as read")
                        .icon(icon_check(16.0, FG))
                        .disabled(!unread)
                        .on_select({
                            let cid = channel_id.clone();
                            move |s: &mut AppState, _| s.discord_channel_action(&cid, "read")
                        }),
                ),
                MenuEntry::Separator,
                MenuEntry::item(
                    MenuItem::new("dc-ch-invite", "Invite to channel")
                        .icon(icon_user_plus(16.0, FG))
                        .on_select({
                            let cid = channel_id.clone();
                            let gname = guild_name.clone();
                            let cname = ch_name.clone();
                            move |s: &mut AppState, _| {
                                s.open_invite_dialog(&gname, &cid, Some(&cname))
                            }
                        }),
                ),
                MenuEntry::item(
                    MenuItem::new("dc-ch-link", "Copy link")
                        .icon(icon_link(16.0, FG))
                        .on_select(move |s: &mut AppState, tx| {
                            tx.copy(link.clone());
                            s.notice = Some("Copied channel link".into());
                        }),
                ),
                MenuEntry::Separator,
            ];
            if muted {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-ch-unmute", "Unmute channel")
                        .icon(icon_bell_off(16.0, FG))
                        .on_select({
                            let cid = channel_id.clone();
                            move |s: &mut AppState, _| {
                                s.discord_channel_notify(&cid, Some(false), None, None)
                            }
                        }),
                ));
            } else {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-ch-mute", "Mute channel")
                        .icon(icon_bell_off(16.0, FG))
                        .submenu(channel_mute_submenu(&channel_id)),
                ));
            }
            if !is_voice {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-ch-notify", "Notification settings")
                        .icon(icon_bell(16.0, FG))
                        .subtitle(
                            notify_level
                                .map(notify_level_label)
                                .unwrap_or("Use category default"),
                        )
                        .submenu(channel_notify_submenu(&channel_id, notify_level)),
                ));
            }
            if is_voice && (can_set_status || ch_status.is_some()) {
                items.push(MenuEntry::Separator);
                items.push(MenuEntry::item(
                    MenuItem::new("dc-ch-vstatus", "Set channel status")
                        .icon(icon_notes(16.0, FG))
                        .on_select({
                            let cid = channel_id.clone();
                            let cur = ch_status.clone();
                            move |s: &mut AppState, _| {
                                s.open_voice_status_dialog(&cid, cur.as_deref());
                            }
                        }),
                ));
                if ch_status.is_some() {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-ch-vstatus-clear", "Clear channel status")
                            .icon(icon_close(16.0, FG))
                            .on_select({
                                let cid = channel_id.clone();
                                move |s: &mut AppState, _| s.save_discord_voice_status(&cid, "")
                            }),
                    ));
                }
            }
            if can_edit || can_manage {
                items.push(MenuEntry::Separator);
                if can_edit {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-ch-edit", "Edit channel")
                            .icon(icon_wrench(16.0, FG))
                            .on_select({
                                let cid = channel_id.clone();
                                move |s: &mut AppState, _| s.open_channel_settings(&cid)
                            }),
                    ));
                }
                if can_manage {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-ch-delete", "Delete channel")
                            .icon(icon_trash(16.0, bad()))
                            .danger()
                            .on_select({
                                let cid = channel_id.clone();
                                move |s: &mut AppState, _| s.discord_channel_action(&cid, "delete")
                            }),
                    ));
                }
            }
            items.push(MenuEntry::Separator);
            items.push(MenuEntry::item(
                MenuItem::new("dc-ch-copy-id", "Copy channel ID")
                    .icon(id_badge(16.0, fg_secondary()))
                    .on_select(move |s: &mut AppState, tx| {
                        tx.copy(channel_id.clone());
                        s.notice = Some("Copied channel ID".into());
                    }),
            ));
            items
        }
        ContextMenuTarget::DiscordCategory {
            guild_id,
            category_id,
            name: _,
        } => {
            let collapsed = s.discord.collapsed_categories.contains(&category_id);
            vec![
                MenuEntry::item(MenuItem::new("dc-cat-read", "Mark as read").on_select({
                    let gid = guild_id.clone();
                    move |s: &mut AppState, _| s.discord_mark_guild_read(&gid)
                })),
                MenuEntry::item(
                    MenuItem::new(
                        "dc-cat-toggle",
                        if collapsed {
                            "Expand category"
                        } else {
                            "Collapse category"
                        },
                    )
                    .on_select({
                        let cid = category_id.clone();
                        move |s: &mut AppState, _| s.toggle_discord_category(&cid)
                    }),
                ),
                MenuEntry::item(
                    MenuItem::new("dc-cat-collapse-all", "Collapse all categories").on_select({
                        let gid = guild_id.clone();
                        move |s: &mut AppState, _| s.collapse_all_categories(&gid)
                    }),
                ),
                MenuEntry::Separator,
                MenuEntry::item(
                    MenuItem::new("dc-cat-copy-id", "Copy category ID")
                        .icon(icon_copy(16.0, FG))
                        .on_select(move |s: &mut AppState, tx| {
                            tx.copy(category_id.clone());
                            s.notice = Some("Copied category ID".into());
                        }),
                ),
            ]
        }
        ContextMenuTarget::DiscordServer {
            guild_id,
            name,
            muted,
            owner,
            icon: _,
        } => {
            let from_head = s
                .context_menu
                .as_ref()
                .and_then(|c| c.anchor_key.clone())
                .as_deref()
                == Some(DISCORD_SERVER_HEAD);
            let hide_muted = s.discord.hide_muted_guilds.contains(&guild_id);
            let chans = s.discord.channels_by_guild.get(&guild_id);
            let can_manage = chans.is_some_and(|c| c.can_manage);
            let can_events = chans.is_some_and(|c| c.can_manage_events);
            let show_all = chans.is_some_and(|c| !c.opt_in);
            let has_guide = chans.and_then(|c| c.rows.as_ref()).is_some_and(|r| r.guide);
            let invite_ch = chans.and_then(|c| {
                c.channels
                    .iter()
                    .find(|x| {
                        s.discord.active_channel_id.as_deref() == Some(x.id.as_str())
                            && x.kind != "category"
                    })
                    .or_else(|| c.channels.iter().find(|x| x.kind == "text"))
                    .cloned()
            });
            let invite_item = {
                let gid = guild_id.clone();
                let gname = name.clone();
                let ich = invite_ch.clone();
                MenuEntry::item(
                    MenuItem::new("dc-srv-invite", "Invite to server")
                        .icon(icon_user_plus(16.0, FG))
                        .on_select(move |s: &mut AppState, _| {
                            if let Some(ref c) = ich {
                                s.open_invite_dialog(&gname, &c.id, Some(&c.name));
                            } else {
                                s.discord_server_action("invite", json!({ "guildId": gid }));
                            }
                        }),
                )
            };
            let notify_item = MenuEntry::item(
                MenuItem::new("dc-srv-notify", "Notification settings")
                    .icon(icon_bell(16.0, FG))
                    .submenu(server_notify_submenu(&guild_id)),
            );
            let privacy_item = MenuEntry::item(
                MenuItem::new("dc-srv-privacy", "Privacy settings")
                    .icon(icon_eye(16.0, FG))
                    .on_select({
                        let gid = guild_id.clone();
                        move |s: &mut AppState, _| {
                            s.discord.admin.server_privacy_guild = Some(gid.clone());
                        }
                    }),
            );
            let profile_item = MenuEntry::item(
                MenuItem::new("dc-srv-profile", "Edit per-server profile")
                    .icon(icon_user(16.0, FG))
                    .on_select({
                        let gid = guild_id.clone();
                        move |s: &mut AppState, _| {
                            s.open_discord_settings_on(
                                DiscordSettingsPage::Profiles,
                                Some(gid.clone()),
                            );
                        }
                    }),
            );
            let hide_muted_item = MenuEntry::item(
                MenuItem::new("dc-srv-hide-muted", "Hide muted channels")
                    .icon(icon_eye_off(16.0, FG))
                    .checked(hide_muted)
                    .checkbox()
                    .on_select({
                        let gid = guild_id.clone();
                        move |s: &mut AppState, _| s.toggle_hide_muted_guild(&gid)
                    }),
            );
            let mut items: Vec<MenuEntry<AppState>> = Vec::new();
            if from_head {
                items.push(invite_item);
                let feats = chans.map(|c| c.features.as_slice()).unwrap_or(&[]);
                let sec_entries: Vec<MenuEntry<AppState>> = chans
                    .and_then(|c| c.moderation.as_ref())
                    .map(|mod_flags| {
                        ServerSection::ALL
                            .into_iter()
                            .filter(|sec| sec.shown(mod_flags, feats))
                            .map(|sec| {
                                let gid = guild_id.clone();
                                let gname = name.clone();
                                MenuEntry::item(
                                    MenuItem::new(format!("dc-srv-sec-{}", sec.id()), sec.label())
                                        .on_select(move |s: &mut AppState, _| {
                                            s.open_server_settings(&gid, &gname, sec);
                                        }),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let settings_item = MenuItem::new("dc-srv-settings", "Server settings")
                    .icon(icon_settings(16.0, FG));
                items.push(MenuEntry::item(if sec_entries.is_empty() {
                    settings_item.on_select({
                        let gid = guild_id.clone();
                        let gname = name.clone();
                        move |s: &mut AppState, _| {
                            s.open_server_settings(&gid, &gname, ServerSection::ALL[0])
                        }
                    })
                } else {
                    settings_item.submenu(sec_entries)
                }));
                if can_manage {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-srv-new-ch", "Create channel")
                            .icon(icon_hash(16.0, FG))
                            .on_select({
                                let gid = guild_id.clone();
                                move |s: &mut AppState, _| {
                                    s.open_create_channel_dialog(&gid, None, false);
                                }
                            }),
                    ));
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-srv-new-cat", "Create category")
                            .icon(icon_folder_plus(16.0, FG))
                            .on_select({
                                let gid = guild_id.clone();
                                move |s: &mut AppState, _| {
                                    s.open_create_channel_dialog(&gid, None, true);
                                }
                            }),
                    ));
                }
                if can_events {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-srv-new-ev", "Create event")
                            .icon(icon_calendar(16.0, FG))
                            .on_select({
                                let gid = guild_id.clone();
                                move |s: &mut AppState, _| s.open_discord_events(&gid, true)
                            }),
                    ));
                }
                items.push(MenuEntry::item(
                    MenuItem::new("dc-srv-threads", "Active threads")
                        .icon(icon_thread(16.0, FG))
                        .on_select({
                            let gid = guild_id.clone();
                            move |s: &mut AppState, _| s.toggle_discord_threads(&gid)
                        }),
                ));
                items.push(MenuEntry::Separator);
                if has_guide {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-srv-show-all", "Show all channels")
                            .icon(icon_list(16.0, FG))
                            .checked(show_all)
                            .checkbox()
                            .on_select({
                                let gid = guild_id.clone();
                                move |s: &mut AppState, _| {
                                    s.discord_show_all_channels(&gid, !show_all)
                                }
                            }),
                    ));
                }
                items.push(notify_item);
                items.push(privacy_item);
                items.push(MenuEntry::Separator);
                items.push(profile_item);
                items.push(hide_muted_item);
            } else {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-srv-read", "Mark as read")
                        .icon(icon_check(16.0, FG))
                        .on_select({
                            let gid = guild_id.clone();
                            move |s: &mut AppState, _| s.discord_mark_guild_read(&gid)
                        }),
                ));
                items.push(invite_item);
                items.push(MenuEntry::Separator);
                if muted {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-srv-unmute", "Unmute server")
                            .icon(icon_bell_off(16.0, FG))
                            .on_select({
                                let gid = guild_id.clone();
                                move |s: &mut AppState, _| {
                                    s.discord_server_action(
                                        "mute",
                                        json!({ "guildId": gid, "muted": false }),
                                    );
                                }
                            }),
                    ));
                } else {
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-srv-mute", "Mute server")
                            .icon(icon_bell_off(16.0, FG))
                            .submenu(server_mute_submenu(&guild_id)),
                    ));
                }
                let in_folder = s
                    .discord
                    .home
                    .rail
                    .iter()
                    .any(|r| r.id.is_some() && r.guild_ids.iter().any(|g| g == &guild_id));
                let move_modes: Vec<(&'static str, &'static str)> = if in_folder {
                    vec![
                        ("folderFirst", "First in folder"),
                        ("folderLast", "Last in folder"),
                        ("listFirst", "First in list"),
                        ("listLast", "Last in list"),
                        ("noFolder", "No folder"),
                    ]
                } else {
                    vec![("listFirst", "First in list"), ("listLast", "Last in list")]
                };
                let move_entries =
                    move_modes
                        .into_iter()
                        .map(|(m, lbl)| {
                            let gid = guild_id.clone();
                            MenuEntry::item(MenuItem::new(format!("dc-srv-mv-{m}"), lbl).on_select(
                                move |s: &mut AppState, _| s.discord_move_server(&gid, m),
                            ))
                        })
                        .collect();
                items.push(MenuEntry::item(
                    MenuItem::new("dc-srv-move", "Move to")
                        .icon(icon_folder(16.0, FG))
                        .submenu(move_entries),
                ));
            }
            if !owner {
                items.push(MenuEntry::Separator);
                items.push(MenuEntry::item(
                    MenuItem::new("dc-srv-leave", "Leave server")
                        .icon(icon_close(16.0, bad()))
                        .danger()
                        .on_select({
                            let gid = guild_id.clone();
                            move |s: &mut AppState, _| {
                                s.discord_server_action("leave", json!({ "guildId": gid }));
                            }
                        }),
                ));
                items.push(MenuEntry::item(
                    MenuItem::new("dc-srv-report", "Report server")
                        .icon(icon_flag(16.0, bad()))
                        .danger()
                        .on_select({
                            let gid = guild_id.clone();
                            let gname = name.clone();
                            move |s: &mut AppState, _| {
                                let mut ids = std::collections::HashMap::new();
                                ids.insert("guild_id".into(), gid.clone());
                                s.open_discord_report(ReportTarget {
                                    kind: "guild".into(),
                                    ids,
                                    preview_name: gname.clone(),
                                    preview_text: None,
                                    user_id: None,
                                    can_delete: false,
                                });
                            }
                        }),
                ));
            }
            items.push(MenuEntry::Separator);
            if s.discord.developer_mode {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-srv-copy-id", "Copy server ID")
                        .icon(id_badge(16.0, fg_secondary()))
                        .on_select(move |s: &mut AppState, tx| {
                            tx.copy(guild_id.clone());
                            s.notice = Some("Copied server ID".into());
                        }),
                ));
            } else {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-srv-copy-info", "Copy server info")
                        .icon(icon_copy(16.0, FG))
                        .on_select({
                            let gid = guild_id.clone();
                            let gname = name.clone();
                            move |s: &mut AppState, tx| {
                                tx.copy(format!("{gname} · {gid}"));
                                s.notice = Some("Copied server info".into());
                            }
                        }),
                ));
            }
            items
        }
        ContextMenuTarget::DiscordMessage {
            channel_id,
            guild_id,
            message_id,
            author_id,
            author_name,
            content,
            mine,
            pinned,
        } => {
            let link = match guild_id {
                Some(ref gid) => {
                    format!("https://discord.com/channels/{gid}/{channel_id}/{message_id}")
                }
                None => format!("https://discord.com/channels/@me/{channel_id}/{message_id}"),
            };
            let msg_obj = s
                .discord
                .chat
                .messages_by_channel
                .get(&channel_id)
                .and_then(|list| list.iter().find(|m| m.id == message_id));
            let has_reactions = msg_obj.is_some_and(|m| !m.reactions.is_empty());
            let first_rx_key = msg_obj
                .and_then(|m| m.reactions.first())
                .map(|r| r.emoji.key())
                .unwrap_or_default();
            let has_embeds = msg_obj.is_some_and(|m| !m.embeds.is_empty() && (m.flags & 4) == 0);
            let msg_flags = msg_obj.map(|m| m.flags).unwrap_or(0);
            let has_thread = msg_obj.is_some_and(|m| m.thread.is_some());
            let bookmarked = s.discord.chat.inbox.bookmark_ids.contains(&message_id);
            let mut items = vec![
                MenuEntry::Row(
                    quick_reaction_tiles(s, &channel_id, &message_id),
                    QUICK_RX_ROW_H,
                ),
                MenuEntry::item(
                    MenuItem::new("dc-msg-react", "Add reaction")
                        .icon(icon_smile(16.0, FG))
                        .on_select({
                            let mid = message_id.clone();
                            move |s: &mut AppState, _| {
                                s.open_expression_picker_for_reaction(&mid);
                            }
                        }),
                ),
                MenuEntry::Separator,
            ];
            if mine {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-msg-edit", "Edit message")
                        .icon(icon_edit(16.0, FG))
                        .on_select({
                            let mid = message_id.clone();
                            let body = content.clone();
                            move |s: &mut AppState, _| s.begin_edit_discord_message(&mid, &body)
                        }),
                ));
            }
            items.push(MenuEntry::item(
                MenuItem::new("dc-msg-reply", "Reply")
                    .icon(icon_reply(16.0, FG))
                    .on_select({
                        let mid = message_id.clone();
                        let aname = author_name.clone();
                        move |s: &mut AppState, _| {
                            s.discord.chat.reply_to = Some((mid.clone(), aname.clone()));
                            s.discord.chat.reply_ping = true;
                        }
                    }),
            ));
            items.push(MenuEntry::item(
                MenuItem::new("dc-msg-forward", "Forward")
                    .icon(icon_forward(16.0, FG))
                    .on_select({
                        let cid = channel_id.clone();
                        let mid = message_id.clone();
                        move |s: &mut AppState, _| s.open_forward_dialog(&cid, &mid)
                    }),
            ));
            if guild_id.is_some() && !has_thread {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-msg-thread", "Create thread")
                        .icon(icon_thread(16.0, FG))
                        .on_select({
                            let cid = channel_id.clone();
                            let mid = message_id.clone();
                            let preview = content.clone();
                            move |s: &mut AppState, _| {
                                s.open_new_thread_dialog(&cid, &mid, &preview)
                            }
                        }),
                ));
            }
            if has_reactions {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-msg-view-rx", "View reactions")
                        .icon(icon_smile(16.0, FG))
                        .on_select({
                            let cid = channel_id.clone();
                            let mid = message_id.clone();
                            let rk = first_rx_key.clone();
                            move |s: &mut AppState, _| {
                                s.open_reactors_dialog(&cid, &mid, &rk, false)
                            }
                        }),
                ));
            }
            items.push(MenuEntry::Separator);
            let copy_content = content.clone();
            items.push(MenuEntry::item(
                MenuItem::new("dc-msg-copy-text", "Copy text")
                    .icon(icon_copy(16.0, FG))
                    .disabled(copy_content.trim().is_empty())
                    .on_select(move |s: &mut AppState, tx| {
                        tx.copy(copy_content.clone());
                        s.notice = Some("Copied message text".into());
                    }),
            ));
            items.push(MenuEntry::item(
                MenuItem::new(
                    "dc-msg-pin",
                    if pinned {
                        "Unpin message"
                    } else {
                        "Pin message"
                    },
                )
                .icon(icon_pin(16.0, FG))
                .on_select({
                    let cid = channel_id.clone();
                    let mid = message_id.clone();
                    move |s: &mut AppState, _| s.toggle_discord_pin(&cid, &mid, pinned)
                }),
            ));
            items.push(MenuEntry::item(
                MenuItem::new(
                    "dc-msg-bookmark",
                    if bookmarked {
                        "Remove bookmark"
                    } else {
                        "Bookmark message"
                    },
                )
                .icon(icon_bookmark(16.0, FG))
                .on_select({
                    let cid = channel_id.clone();
                    let mid = message_id.clone();
                    move |s: &mut AppState, _| {
                        if bookmarked {
                            s.unsave_discord_message(&cid, &mid);
                        } else {
                            s.save_discord_message(&cid, &mid, None);
                        }
                    }
                }),
            ));
            items.push(MenuEntry::item(
                MenuItem::new("dc-msg-remind", "Create reminder")
                    .icon(icon_clock(16.0, FG))
                    .submenu(
                        [
                            ("20 minutes", 20 * 60_000i64),
                            ("1 hour", 3_600_000),
                            ("3 hours", 3 * 3_600_000),
                            ("Tomorrow", 24 * 3_600_000),
                        ]
                        .into_iter()
                        .map(|(lbl, delta)| {
                            let cid = channel_id.clone();
                            let mid = message_id.clone();
                            MenuEntry::item(
                                MenuItem::new(format!("dc-msg-rem-{delta}"), lbl).on_select(
                                    move |s: &mut AppState, _| {
                                        let now = std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .map(|d| d.as_millis() as i64)
                                            .unwrap_or(0);
                                        s.save_discord_message(&cid, &mid, Some(now + delta));
                                    },
                                ),
                            )
                        })
                        .collect(),
                    ),
            ));
            items.push(MenuEntry::item(
                MenuItem::new("dc-msg-unread", "Mark unread")
                    .icon(icon_inbox(16.0, FG))
                    .on_select({
                        let cid = channel_id.clone();
                        let mid = message_id.clone();
                        move |s: &mut AppState, _| s.mark_discord_message_unread(&cid, &mid)
                    }),
            ));
            items.push(MenuEntry::item(
                MenuItem::new("dc-msg-copy-link", "Copy message link")
                    .icon(icon_link(16.0, FG))
                    .on_select(move |s: &mut AppState, tx| {
                        tx.copy(link.clone());
                        s.notice = Some("Copied message link".into());
                    }),
            ));
            items.push(MenuEntry::Separator);
            if has_embeds {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-msg-rm-embeds", "Remove embeds")
                        .icon(icon_close(16.0, bad()))
                        .danger()
                        .on_select({
                            let cid = channel_id.clone();
                            let mid = message_id.clone();
                            move |s: &mut AppState, _| {
                                s.discord_message_special_action(
                                    &cid,
                                    &mid,
                                    "removeEmbeds",
                                    mine,
                                    msg_flags,
                                )
                            }
                        }),
                ));
            }
            if has_reactions {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-msg-clear-rx", "Remove all reactions")
                        .icon(icon_close(16.0, bad()))
                        .danger()
                        .on_select({
                            let cid = channel_id.clone();
                            let mid = message_id.clone();
                            move |s: &mut AppState, _| {
                                s.discord_message_special_action(
                                    &cid,
                                    &mid,
                                    "clearReactions",
                                    mine,
                                    msg_flags,
                                )
                            }
                        }),
                ));
            }
            if mine {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-msg-delete", "Delete message")
                        .icon(icon_trash(16.0, bad()))
                        .danger()
                        .on_select({
                            let cid = channel_id.clone();
                            let mid = message_id.clone();
                            move |s: &mut AppState, _| s.delete_discord_message(&cid, &mid)
                        }),
                ));
            } else {
                let quick = MenuItem::new("dc-msg-report-quick", "Quick report").on_select({
                    let cid = channel_id.clone();
                    let mid = message_id.clone();
                    let aname = author_name.clone();
                    let preview = content.clone();
                    move |s: &mut AppState, _| {
                        s.open_report_message_dialog(&cid, &mid, &aname, &preview)
                    }
                });
                let full =
                    MenuItem::new("dc-msg-report-discord", "Report to Discord…").on_select({
                        let cid = channel_id.clone();
                        let mid = message_id.clone();
                        let aid = author_id.clone();
                        let aname = author_name.clone();
                        let body = content.clone();
                        move |s: &mut AppState, _| {
                            let mut ids = std::collections::HashMap::new();
                            ids.insert("channel_id".into(), cid.clone());
                            ids.insert("message_id".into(), mid.clone());
                            s.open_discord_report(ReportTarget {
                                kind: "message".into(),
                                ids,
                                preview_name: aname.clone(),
                                preview_text: Some(body.clone()),
                                user_id: Some(aid.clone()),
                                can_delete: false,
                            });
                        }
                    });
                items.push(MenuEntry::item(
                    MenuItem::new("dc-msg-report", "Report message")
                        .icon(icon_flag(16.0, bad()))
                        .danger()
                        .submenu(vec![MenuEntry::item(full), MenuEntry::item(quick)]),
                ));
            }
            items.push(MenuEntry::Separator);
            items.push(MenuEntry::item(
                MenuItem::new("dc-msg-copy-id", "Copy message ID")
                    .icon(id_badge(16.0, fg_secondary()))
                    .on_select(move |s: &mut AppState, tx| {
                        tx.copy(message_id.clone());
                        s.notice = Some("Copied message ID".into());
                    }),
            ));
            items
        }
        ContextMenuTarget::DiscordMember {
            guild_id,
            user_id,
            name,
            username,
            in_voice,
        } => {
            let is_me = s.discord.home.me.as_ref().is_some_and(|m| m.id == user_id);
            let is_friend = s
                .discord
                .friends
                .iter()
                .any(|f| f.id == user_id && f.kind == "friend");
            let is_ignored = s.discord.ignored_users.contains(&user_id);
            let mix = s
                .discord
                .voice_ui
                .user_mix
                .get(&user_id)
                .cloned()
                .unwrap_or_default();
            let handle = username
                .as_deref()
                .filter(|u| !u.is_empty())
                .unwrap_or(&name)
                .to_string();
            let mod_flags = guild_id
                .as_deref()
                .and_then(|gid| s.discord.channels_by_guild.get(gid))
                .and_then(|c| c.moderation.as_ref());

            let mut items = vec![
                MenuEntry::item(
                    MenuItem::new("dc-mem-profile", "Profile")
                        .icon(icon_user(16.0, FG))
                        .on_select({
                            let u = user_id.clone();
                            let g = guild_id.clone();
                            let nm = name.clone();
                            let un = handle.clone();
                            move |s: &mut AppState, _| {
                                s.open_user_profile_dialog(
                                    crate::discord_chat_state::ProfileOpenRequest {
                                        user_id: &u,
                                        guild_id: g.as_deref(),
                                        fallback_name: &nm,
                                        fallback_username: &un,
                                        fallback_avatar: None,
                                        tab: crate::discord_chat_state::ProfileTab::About,
                                    },
                                );
                            }
                        }),
                ),
                MenuEntry::item(MenuItem::new("dc-mem-mention", "Mention").on_select({
                    let u = user_id.clone();
                    move |s: &mut AppState, _| s.mention_user_in_composer(&u)
                })),
                MenuEntry::item(
                    MenuItem::new("dc-mem-message", "Message")
                        .icon(icon_chat(16.0, FG))
                        .on_select({
                            let u = user_id.clone();
                            move |s: &mut AppState, _| s.open_dm_with_friend(&u)
                        }),
                ),
                MenuEntry::item(
                    MenuItem::new("dc-mem-call", "Start a call")
                        .icon(icon_volume(16.0, FG))
                        .on_select({
                            let u = user_id.clone();
                            move |s: &mut AppState, _| s.open_dm_with_friend(&u)
                        }),
                ),
            ];
            if in_voice {
                items.push(MenuEntry::Separator);
                items.push(MenuEntry::item(
                    MenuItem::new("dc-mem-vol", "User volume")
                        .icon(icon_volume(16.0, FG))
                        .submenu(voice_volume_submenu(&user_id, mix.volume)),
                ));
                items.push(MenuEntry::item(
                    MenuItem::new("dc-mem-mute", "Mute user")
                        .checked(mix.muted)
                        .on_select({
                            let u = user_id.clone();
                            let next = !mix.muted;
                            move |s: &mut AppState, _| {
                                s.set_discord_user_mix(&u, None, Some(next), None)
                            }
                        }),
                ));
                items.push(MenuEntry::item(
                    MenuItem::new("dc-mem-sb-mute", "Mute soundboard")
                        .checked(mix.soundboard_muted)
                        .on_select({
                            let u = user_id.clone();
                            let next = !mix.soundboard_muted;
                            move |s: &mut AppState, _| s.set_user_soundboard_mute(&u, next)
                        }),
                ));
            }
            items.push(MenuEntry::Separator);
            items.push(MenuEntry::item(
                MenuItem::new(
                    "dc-mem-friend",
                    if is_friend {
                        "Remove friend"
                    } else {
                        "Add friend"
                    },
                )
                .icon(icon_user_plus(16.0, FG))
                .on_select({
                    let u = user_id.clone();
                    move |s: &mut AppState, _| {
                        if is_friend {
                            s.remove_discord_friend(&u);
                        } else {
                            s.discord_friend_action("add", &u);
                        }
                    }
                }),
            ));
            items.push(MenuEntry::item(
                MenuItem::new(
                    "dc-mem-ignore",
                    if is_ignored { "Unignore" } else { "Ignore" },
                )
                .on_select({
                    let u = user_id.clone();
                    move |s: &mut AppState, _| s.toggle_ignore_user(&u)
                }),
            ));
            items.push(MenuEntry::item(
                MenuItem::new("dc-mem-block", "Block").danger().on_select({
                    let u = user_id.clone();
                    move |s: &mut AppState, _| s.discord_friend_action("block", &u)
                }),
            ));
            if !is_me {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-mem-report", "Report")
                        .icon(icon_flag(16.0, bad()))
                        .danger()
                        .on_select({
                            let u = user_id.clone();
                            let nm = name.clone();
                            let h = handle.clone();
                            move |s: &mut AppState, _| {
                                let mut ids = std::collections::HashMap::new();
                                ids.insert("reported_user_id".into(), u.clone());
                                s.open_discord_report(ReportTarget {
                                    kind: "user".into(),
                                    ids,
                                    preview_name: nm.clone(),
                                    preview_text: Some(format!("@{h}")),
                                    user_id: Some(u.clone()),
                                    can_delete: false,
                                });
                            }
                        }),
                ));
            }
            if let Some(ref gid) = guild_id
                && let Some(mf) = mod_flags
            {
                let has_mod = mf.manage_nicknames || mf.timeout || mf.kick || mf.ban || mf.owner;
                if has_mod {
                    items.push(MenuEntry::Separator);
                }
                if mf.manage_nicknames || is_me {
                    let g = gid.clone();
                    let u = user_id.clone();
                    let nm = name.clone();
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-mem-nick", "Change nickname").on_select(
                            move |s: &mut AppState, _| {
                                s.open_member_admin_dialog(MemberDialogKind::Nick, &g, &u, &nm);
                            },
                        ),
                    ));
                }
                if !is_me && mf.timeout {
                    let to_entries: Vec<MenuEntry<AppState>> = TIMEOUT_DURATIONS
                        .into_iter()
                        .map(|(secs, lbl)| {
                            let g = gid.clone();
                            let u = user_id.clone();
                            MenuEntry::item(
                                MenuItem::new(format!("dc-mem-to-{secs}"), lbl).on_select(
                                    move |s: &mut AppState, _| {
                                        s.run_discord_member_mod(
                                            "timeout",
                                            &g,
                                            &u,
                                            json!({ "seconds": secs }),
                                        );
                                    },
                                ),
                            )
                        })
                        .chain(std::iter::once(MenuEntry::item(
                            MenuItem::new("dc-mem-to-clear", "Remove timeout").on_select({
                                let g = gid.clone();
                                let u = user_id.clone();
                                move |s: &mut AppState, _| {
                                    s.run_discord_member_mod(
                                        "timeout",
                                        &g,
                                        &u,
                                        json!({ "seconds": 0 }),
                                    );
                                }
                            }),
                        )))
                        .collect();
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-mem-timeout", "Timeout")
                            .danger()
                            .submenu(to_entries),
                    ));
                }
                if !is_me && mf.kick {
                    let g = gid.clone();
                    let u = user_id.clone();
                    let nm = name.clone();
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-mem-kick", "Kick").danger().on_select(
                            move |s: &mut AppState, _| {
                                s.open_member_admin_dialog(MemberDialogKind::Kick, &g, &u, &nm);
                            },
                        ),
                    ));
                }
                if !is_me && mf.ban {
                    let g = gid.clone();
                    let u = user_id.clone();
                    let nm = name.clone();
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-mem-ban", "Ban").danger().on_select(
                            move |s: &mut AppState, _| {
                                s.open_member_admin_dialog(MemberDialogKind::Ban, &g, &u, &nm);
                            },
                        ),
                    ));
                }
                if !is_me && mf.owner {
                    let g = gid.clone();
                    let u = user_id.clone();
                    let nm = name.clone();
                    items.push(MenuEntry::item(
                        MenuItem::new("dc-mem-transfer", "Transfer ownership")
                            .danger()
                            .on_select(move |s: &mut AppState, _| {
                                s.open_member_admin_dialog(MemberDialogKind::Transfer, &g, &u, &nm);
                            }),
                    ));
                }
            }
            items.push(MenuEntry::Separator);
            items.push(MenuEntry::item(
                MenuItem::new("dc-mem-copy-user", "Copy username")
                    .icon(icon_copy(16.0, FG))
                    .on_select(move |s: &mut AppState, tx| {
                        tx.copy(handle.clone());
                        s.notice = Some("Copied username".into());
                    }),
            ));
            if s.discord.developer_mode {
                items.push(MenuEntry::item(
                    MenuItem::new("dc-mem-copy-id", "Copy user ID")
                        .icon(icon_copy(16.0, FG))
                        .on_select(move |s: &mut AppState, tx| {
                            tx.copy(user_id.clone());
                            s.notice = Some("Copied user ID".into());
                        }),
                ));
            }
            items
        }
        ContextMenuTarget::DiscordGoLiveMenu => {
            let active = matches!(
                s.discord.voice_ui.golive_state.as_str(),
                "live" | "connecting" | "starting"
            );
            let shown = s.discord.voice_ui.golive_preview_shown;
            let mut items = Vec::new();
            if active {
                items.push(MenuEntry::item(
                    MenuItem::new(
                        "dc-gl-preview-toggle",
                        if shown {
                            "Hide preview"
                        } else {
                            "Show preview"
                        },
                    )
                    .on_select(move |s: &mut AppState, _| {
                        s.discord.voice_ui.golive_preview_shown = !shown;
                    }),
                ));
            }
            items.push(MenuEntry::item(
                MenuItem::new(
                    "dc-gl-picker",
                    if active {
                        "Change what you share"
                    } else {
                        "Share screen"
                    },
                )
                .icon(icon_camera(16.0, FG))
                .on_select(|s: &mut AppState, _| s.open_voice_panel(VoicePanel::GoLive)),
            ));
            if active {
                items.push(MenuEntry::Separator);
                items.push(MenuEntry::item(
                    MenuItem::new("dc-gl-stop", "Stop streaming")
                        .danger()
                        .on_select(|s: &mut AppState, _| s.stop_discord_golive()),
                ));
            }
            items
        }
    };

    let is_library_card_menu = matches!(cm.target, ContextMenuTarget::GameCard(_));
    let extra_live: Option<String> = match &cm.target {
        ContextMenuTarget::DiscordStatusMenu => Some("dc-me-trigger".into()),
        ContextMenuTarget::DiscordDm { dm_id, .. } => Some(format!("dc-dm-{dm_id}")),
        ContextMenuTarget::DiscordChannel { channel_id, .. } => Some(format!("dc-ch-{channel_id}")),
        _ => None,
    };
    let mut live_refs: Vec<&str> = vec!["top-bar"];
    if let Some(ref key) = extra_live {
        live_refs.push(key.as_str());
    }
    if is_library_card_menu && let Some(ref rf) = return_focus {
        live_refs.push(rf.as_str());
    }
    let anchor = exo_kit::place_in_room(anchor, width, exo_kit::menu_height(&entries), |k| {
        cx.window_layout(k)
    });
    let spec = ContextMenuSpec {
        id: menu_id,
        anchor,
        width,
        open_submenu: cm.open_submenu,
        return_focus: return_focus.clone(),
        gamepad_focus,
        entries,
        on_dismiss: Rc::new(|s: &mut AppState, _: &mut Tx| s.close_context_menu()),
        on_submenu: Rc::new(|s: &mut AppState, idx: Option<usize>, _: &mut Tx| {
            if let Some(ref mut cm) = s.context_menu {
                cm.open_submenu = idx;
            }
        }),
    };
    context_menu_layers_live(spec, &live_refs)
}

pub fn library_more_overlay(s: &AppState) -> Vec<El> {
    if !s.library_more_open {
        return Vec::new();
    }
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let mut entries = Vec::new();
    if !s.lib.selecting {
        entries.push(MenuEntry::item(
            MenuItem::new("lib-menu-select", "Select games")
                .icon(icon_select_many(16.0, FG))
                .on_select(|s: &mut AppState, _| s.enter_select_mode()),
        ));
    }
    entries.push(MenuEntry::item(
        MenuItem::new("lib-menu-downloads", "Downloads")
            .icon(icon_download(16.0, FG))
            .on_select(|s: &mut AppState, _| {
                s.open_downloads();
            }),
    ));
    entries.push(MenuEntry::item(
        MenuItem::new("lib-menu-refresh", "Refresh library")
            .icon(icon_refresh(16.0, FG))
            .disabled(s.lib.refresh_all_active)
            .on_select(|s: &mut AppState, _| s.refresh_library_all()),
    ));
    if !s.library_all_games {
        entries.push(MenuEntry::item(
            MenuItem::new("lib-menu-hidden", "Hidden games")
                .icon(icon_eye_off(16.0, FG))
                .checked(s.library_show_hidden)
                .on_select(|s: &mut AppState, _| {
                    s.library_show_hidden = !s.library_show_hidden;
                    s.library_all_games = true;
                    s.lib.picked.clear();
                }),
        ));
    }

    let (anchor_key, side) = if s.library_all_games || s.library_show_hidden {
        ("all-games-more-btn", Side::Bottom)
    } else {
        ("home-more-btn", Side::Bottom)
    };

    context_menu_layers_live(
        ContextMenuSpec {
            id: "library-more".into(),
            anchor: MenuAnchor::Element {
                key: anchor_key.into(),
                side,
                align: Align::End,
                gap: 8.0,
            },
            width: 240.0,
            open_submenu: None,
            return_focus: Some(anchor_key.into()),
            gamepad_focus,
            entries,
            on_dismiss: Rc::new(|s: &mut AppState, _: &mut Tx| s.library_more_open = false),
            on_submenu: Rc::new(|_: &mut AppState, _: Option<usize>, _: &mut Tx| {}),
        },
        &["top-bar", anchor_key],
    )
}

fn library_add_entries() -> Vec<MenuEntry<AppState>> {
    vec![
        MenuEntry::item(
            MenuItem::new("lib-add-game", "Add a game")
                .icon(icon_gamepad(16.0, FG))
                .on_select(|s: &mut AppState, _| s.add_portable_program()),
        ),
        MenuEntry::item(
            MenuItem::new("lib-add-key", "Activate key")
                .icon(icon_key(16.0, FG))
                .on_select(|s: &mut AppState, tx| s.open_key_modal(tx)),
        ),
    ]
}

pub fn library_add_overlay(s: &AppState) -> Vec<El> {
    if !s.library_add_open {
        return Vec::new();
    }
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let entries = library_add_entries();
    let anchor_key = if s.library_all_games || s.library_show_hidden {
        "all-games-add-btn"
    } else {
        "home-add-btn"
    };

    context_menu_layers_live(
        ContextMenuSpec {
            id: "library-add".into(),
            anchor: MenuAnchor::Element {
                key: anchor_key.into(),
                side: Side::Bottom,
                align: Align::End,
                gap: 8.0,
            },
            width: 240.0,
            open_submenu: None,
            return_focus: Some(anchor_key.into()),
            gamepad_focus,
            entries,
            on_dismiss: Rc::new(|s: &mut AppState, _: &mut Tx| s.library_add_open = false),
            on_submenu: Rc::new(|_: &mut AppState, _: Option<usize>, _: &mut Tx| {}),
        },
        &["top-bar", anchor_key],
    )
}

pub fn dropdown_overlay(s: &AppState) -> Vec<El> {
    let Some(which) = s.open_dropdown else {
        return Vec::new();
    };
    if matches!(which, OpenDropdown::TextSize | OpenDropdown::MusicService)
        && (!s.settings_open || !s.pc.settings_query.text.trim().is_empty())
    {
        return Vec::new();
    }
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let dismiss = Rc::new(|s: &mut AppState, _: &mut Tx| s.close_dropdown());

    match which {
        OpenDropdown::TextSize => {
            let current = s
                .settings
                .text_size
                .as_deref()
                .unwrap_or("normal")
                .to_string();
            select_menu_layers(SelectMenuSpec {
                id: "dd-text-size".into(),
                trigger_key: "set-text-size-select".into(),
                selected: current,
                options: vec![
                    SelectOption::new("small", "Small"),
                    SelectOption::new("normal", "Normal"),
                    SelectOption::new("large", "Large"),
                ],
                width: 240.0,
                align: Align::End,
                gamepad_focus,
                on_select: Rc::new(|s: &mut AppState, val: &str, _: &mut Tx| s.set_text_size(val)),
                on_dismiss: dismiss,
            })
        }
        OpenDropdown::MusicService => {
            let current = s.media.music_service.id().to_string();
            let options = [
                ("spotify", "Spotify", "spotify"),
                ("apple", "Apple Music", "apple-music"),
                ("youtube", "YouTube Music", "youtube"),
            ]
            .into_iter()
            .map(|(val, label, logo)| {
                let mut opt = SelectOption::new(val, label);
                if let Some(ic) = store_logo(logo, 16.0) {
                    opt = opt.icon(ic);
                }
                opt
            })
            .collect();
            select_menu_layers(SelectMenuSpec {
                id: "dd-music-service".into(),
                trigger_key: "set-music-service-select".into(),
                selected: current,
                options,
                width: 240.0,
                align: Align::End,
                gamepad_focus,
                on_select: Rc::new(|s: &mut AppState, val: &str, _: &mut Tx| {
                    s.set_music_service(val);
                }),
                on_dismiss: dismiss,
            })
        }
        OpenDropdown::LibrarySort => {
            let mut entries = vec![MenuEntry::Section("Sort by".into())];
            for sort in LibrarySort::ALL {
                entries.push(MenuEntry::item(
                    MenuItem::new(format!("dd-library-sort-opt-{}", sort.id()), sort.label())
                        .checked(s.sort == sort)
                        .on_select(move |s: &mut AppState, _| s.set_library_sort(sort)),
                ));
            }
            entries.push(MenuEntry::Section("Show".into()));
            entries.push(MenuEntry::item(
                MenuItem::new("dd-library-sort-opt-all", "All games")
                    .checked(!s.library_show_hidden)
                    .on_select(|s: &mut AppState, _| {
                        s.library_show_hidden = false;
                        s.lib.picked.clear();
                    }),
            ));
            entries.push(MenuEntry::item(
                MenuItem::new("dd-library-sort-opt-hidden", "Hidden games")
                    .checked(s.library_show_hidden)
                    .on_select(|s: &mut AppState, _| {
                        s.library_show_hidden = true;
                        s.lib.picked.clear();
                    }),
            ));
            context_menu_layers_live(
                ContextMenuSpec {
                    id: "dd-library-sort".into(),
                    anchor: MenuAnchor::Element {
                        key: "sort-cycle".into(),
                        side: Side::Bottom,
                        align: Align::End,
                        gap: 8.0,
                    },
                    width: 240.0,
                    open_submenu: None,
                    return_focus: Some("sort-cycle".into()),
                    gamepad_focus,
                    entries,
                    on_dismiss: dismiss,
                    on_submenu: Rc::new(|_: &mut AppState, _: Option<usize>, _: &mut Tx| {}),
                },
                &["top-bar", "sort-cycle"],
            )
        }
        OpenDropdown::GameLanguage
        | OpenDropdown::GameBeta
        | OpenDropdown::GameFolder
        | OpenDropdown::GameAntiCheat => crate::game_props::dropdown_overlay(s, which),
    }
}

#[cfg(test)]
mod tests {
    use crate::shell;
    use crate::state::{AppState, ContextMenuTarget, Room};
    use exo_kit::{TOP_BAR_CAPSULE_H, TOP_BAR_CAPSULE_Y};
    use rune::{Env, Runtime};

    fn room_targets(s: &AppState, room: Room) -> Vec<ContextMenuTarget> {
        let mut out = vec![
            ContextMenuTarget::SearchCapsule,
            ContextMenuTarget::SettingsButton,
            ContextMenuTarget::CaptureButton,
            ContextMenuTarget::NavTab(room),
        ];
        if room == Room::Library {
            out.push(ContextMenuTarget::GameCard(s.games[0].id.clone()));
        }
        if room == Room::Discord {
            out.push(ContextMenuTarget::DiscordStatusMenu);
            out.push(ContextMenuTarget::DiscordAudioQuick { input: true });
            if let Some(msg) = s
                .discord
                .chat
                .messages_by_channel
                .get("ch-general")
                .and_then(|l| l.first())
            {
                out.push(ContextMenuTarget::DiscordMessage {
                    channel_id: "ch-general".into(),
                    guild_id: Some("g-exo".into()),
                    message_id: msg.id.clone(),
                    author_id: msg.author.id.clone(),
                    author_name: msg.display_name().to_string(),
                    content: msg.content.clone(),
                    mine: false,
                    pinned: msg.pinned,
                });
            }
        }
        out
    }

    fn message_target(s: &AppState) -> ContextMenuTarget {
        let msg = s
            .discord
            .chat
            .messages_by_channel
            .get("ch-general")
            .and_then(|l| l.first())
            .cloned()
            .expect("a demo message");
        ContextMenuTarget::DiscordMessage {
            channel_id: "ch-general".into(),
            guild_id: Some("g-exo".into()),
            message_id: msg.id.clone(),
            author_id: msg.author.id.clone(),
            author_name: msg.display_name().to_string(),
            content: msg.content.clone(),
            mine: false,
            pinned: msg.pinned,
        }
    }

    fn open_discord(s: &mut AppState) {
        s.switch_room(Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
    }

    #[test]
    fn the_message_menu_opens_on_favourite_reactions_and_leads_every_row_with_an_icon() {
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let mut s = AppState::with_demo_games();
            open_discord(&mut s);
            let target = message_target(&s);
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.update(move |s, _| s.open_context_menu(target, 600.0, 400.0));
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            let tag = format!("{w}x{h}");

            let (quick, _) = rt
                .presented("dc-msg-quick-rx")
                .unwrap_or_else(|| panic!("{tag}: the message menu opens with a reaction row"));
            let mut tiles = 0;
            for key in [
                "dc-qrx-thumbsup",
                "dc-qrx-joy",
                "dc-qrx-heart",
                "dc-qrx-tada",
            ] {
                let (tile, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{tag}: {key} is missing"));
                assert!(
                    (tile[2] - super::QUICK_RX_TILE).abs() <= 0.5
                        && (tile[3] - super::QUICK_RX_TILE).abs() <= 0.5,
                    "{tag}: {key} is {}x{}, not 44x44",
                    tile[2],
                    tile[3]
                );
                assert!(
                    tile[1] >= quick[1] - 0.5 && tile[1] + tile[3] <= quick[1] + quick[3] + 0.5,
                    "{tag}: {key} sits inside the reaction row: {tile:?} row {quick:?}"
                );
                tiles += 1;
            }
            assert_eq!(tiles, 4, "{tag}: four favourite tiles");

            let add = rt.presented("dc-msg-react").expect("add reaction").0;
            assert!(
                add[1] >= quick[1] + quick[3] - 0.5,
                "{tag}: the tiles come before Add reaction: tiles {quick:?} add {add:?}"
            );

            let order = [
                "dc-msg-react",
                "dc-msg-reply",
                "dc-msg-forward",
                "dc-msg-copy-text",
                "dc-msg-pin",
                "dc-msg-bookmark",
                "dc-msg-remind",
                "dc-msg-unread",
                "dc-msg-copy-link",
                "dc-msg-copy-id",
            ];
            let mut previous = -1.0;
            for key in order {
                let (rect, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{tag}: {key} is missing from the message menu"));
                assert!(
                    rect[1] >= previous,
                    "{tag}: {key} is out of Phoenix's order at y={}",
                    rect[1]
                );
                previous = rect[1];
            }

            for key in [
                "dc-msg-bookmark",
                "dc-msg-remind",
                "dc-msg-unread",
                "dc-msg-copy-id",
                "dc-msg-pin",
                "dc-msg-copy-text",
            ] {
                let slot = format!("{key}-icon");
                let (icon, _) = rt.presented(&slot).unwrap_or_else(|| {
                    panic!("{tag}: {slot} is missing: the row leads with no icon")
                });
                assert!(
                    (icon[2] - 16.0).abs() <= 0.5 && (icon[3] - 16.0).abs() <= 0.5,
                    "{tag}: {slot} is {}x{}",
                    icon[2],
                    icon[3]
                );
            }
        }
    }

    fn words_of(rt: &Runtime<AppState>) -> String {
        rt.elements()
            .iter()
            .flat_map(|e| e.text.clone().into_iter().chain(e.label.clone()))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn every_discord_menu_clamps_inside_the_window_at_every_size_and_scale() {
        use super::fit::{CASES, assert_fits, frame};
        let channel = ContextMenuTarget::DiscordChannel {
            guild_id: "g-exo".into(),
            channel_id: "ch-general".into(),
            name: "general".into(),
            kind: "text".into(),
            unread: false,
            muted: false,
            can_edit: true,
            can_manage: true,
        };
        for &(w, h, scale) in CASES {
            let mut s = AppState::with_demo_games();
            open_discord(&mut s);
            let message = message_target(&s);
            let mut rt = frame(s, w, h, scale);
            let mut at = 2.0;

            rt.update(move |s, _| s.open_context_menu(message, 600.0, 200.0));
            rt.frame(at / 60.0);
            rt.settle_all();
            assert_fits(&rt, "exo-ctx-menu", w, h, scale);

            for menu in 0..3 {
                rt.update(|s, _| s.close_context_menu());
                at += 4.0;
                for step in 0..4 {
                    rt.frame(at / 60.0 + f64::from(step) / 60.0);
                    rt.settle_all();
                }
                at += 4.0;
                match menu {
                    0 => {
                        let head = ContextMenuTarget::DiscordServer {
                            guild_id: "g-exo".into(),
                            name: "Exo HQ".into(),
                            muted: false,
                            owner: false,
                            icon: None,
                        };
                        rt.update(move |s, _| {
                            s.open_context_menu_at_element(head, super::DISCORD_SERVER_HEAD)
                        });
                    }
                    1 => {
                        let icon = ContextMenuTarget::DiscordServer {
                            guild_id: "g-exo".into(),
                            name: "Exo HQ".into(),
                            muted: false,
                            owner: false,
                            icon: None,
                        };
                        rt.update(move |s, _| {
                            s.open_context_menu_at_element(icon, "dc-guild-tile-g-exo")
                        });
                    }
                    _ => {
                        let channel = channel.clone();
                        rt.update(move |s, _| s.open_context_menu(channel, 400.0, 200.0));
                    }
                }
                rt.frame(at / 60.0);
                rt.settle_all();
                assert_fits(&rt, "exo-ctx-menu", w, h, scale);
            }
        }
    }

    #[test]
    #[ignore = "writes GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_discord_menus_proof() {
        std::thread::Builder::new()
            .name("discord-menus-proof".into())
            .stack_size(256 * 1024 * 1024)
            .spawn(render_discord_menus_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_discord_menus_proof_inner() {
        let Ok(out_dir) = std::env::var("EXO_PROOF_DIR") else {
            return;
        };
        let out_dir = std::path::PathBuf::from(out_dir);
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let mut proof = exo_kit::proof::Proof::new();
        for (w, h, tag) in [
            (1920u32, 1080u32, "1920x1080"),
            (2560u32, 1440u32, "2560x1440"),
        ] {
            let wf = w as f32;
            let hf = h as f32;

            let mut s = AppState::with_demo_games();
            open_discord(&mut s);
            let target = message_target(&s);
            let mut rt = exo_kit::proof::Proof::runtime(s, shell::view, (wf, hf), 1.0);
            rt.set_system_reduced_motion(true);
            for step in 0..4 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            rt.update(move |s, _| s.open_context_menu(target, wf * 0.36, hf * 0.26));
            for step in 0..4 {
                rt.frame(1.0 + f64::from(step) / 60.0);
                rt.settle_all();
            }
            proof.save(
                &mut rt,
                (w, h),
                &out_dir.join(format!("discord-message-menu-{tag}.png")),
            );

            let mut s = AppState::with_demo_games();
            open_discord(&mut s);
            let head = ContextMenuTarget::DiscordServer {
                guild_id: "g-exo".into(),
                name: "Exo HQ".into(),
                muted: false,
                owner: false,
                icon: None,
            };
            let mut rt = exo_kit::proof::Proof::runtime(s, shell::view, (wf, hf), 1.0);
            rt.set_system_reduced_motion(true);
            for step in 0..4 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            rt.update(move |s, _| s.open_context_menu_at_element(head, super::DISCORD_SERVER_HEAD));
            for step in 0..4 {
                rt.frame(1.0 + f64::from(step) / 60.0);
                rt.settle_all();
            }
            proof.save(
                &mut rt,
                (w, h),
                &out_dir.join(format!("discord-server-menu-{tag}.png")),
            );

            let mut s = AppState::with_demo_games();
            open_discord(&mut s);
            if let Some(guild) = s.discord.channels_by_guild.get_mut("g-exo")
                && let Some(ch) = guild.channels.iter_mut().find(|c| c.id == "ch-general")
            {
                ch.notify = Some(1);
            }
            let target = ContextMenuTarget::DiscordChannel {
                guild_id: "g-exo".into(),
                channel_id: "ch-general".into(),
                name: "general".into(),
                kind: "text".into(),
                unread: false,
                muted: false,
                can_edit: true,
                can_manage: true,
            };
            let mut rt = exo_kit::proof::Proof::runtime(s, shell::view, (wf, hf), 1.0);
            rt.set_system_reduced_motion(true);
            for step in 0..4 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            rt.update(move |s, _| s.open_context_menu(target, wf * 0.36, hf * 0.26));
            for step in 0..4 {
                rt.frame(1.0 + f64::from(step) / 60.0);
                rt.settle_all();
            }
            proof.save(
                &mut rt,
                (w, h),
                &out_dir.join(format!("discord-channel-menu-{tag}.png")),
            );
        }
    }

    #[test]
    fn the_channel_menu_leads_every_row_with_an_icon_and_shows_the_notification_level() {
        for (w, h) in [(1920.0f32, 1080.0f32), (2560.0, 1440.0)] {
            let tag = format!("{w}x{h}");
            let mut s = AppState::with_demo_games();
            open_discord(&mut s);
            if let Some(guild) = s.discord.channels_by_guild.get_mut("g-exo")
                && let Some(ch) = guild.channels.iter_mut().find(|c| c.id == "ch-general")
            {
                ch.notify = Some(1);
            }
            let target = ContextMenuTarget::DiscordChannel {
                guild_id: "g-exo".into(),
                channel_id: "ch-general".into(),
                name: "general".into(),
                kind: "text".into(),
                unread: false,
                muted: false,
                can_edit: true,
                can_manage: true,
            };
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.update(move |s, _| s.open_context_menu(target, 600.0, 300.0));
            rt.frame(2.0 / 60.0);
            rt.settle_all();

            let order = [
                "dc-ch-read",
                "dc-ch-invite",
                "dc-ch-link",
                "dc-ch-mute",
                "dc-ch-notify",
                "dc-ch-edit",
                "dc-ch-delete",
                "dc-ch-copy-id",
            ];
            let mut previous = -1.0;
            for key in order {
                let (rect, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{tag}: {key} is missing from the channel menu"));
                assert!(
                    rect[1] >= previous,
                    "{tag}: {key} is out of Phoenix's order at y={}",
                    rect[1]
                );
                previous = rect[1];
                let slot = format!("{key}-icon");
                let (icon, _) = rt.presented(&slot).unwrap_or_else(|| {
                    panic!("{tag}: {slot} is missing: the row leads with no icon")
                });
                assert!(
                    (icon[2] - 16.0).abs() <= 0.5 && (icon[3] - 16.0).abs() <= 0.5,
                    "{tag}: {slot} is {}x{}",
                    icon[2],
                    icon[3]
                );
            }
            let words = words_of(&rt);
            assert!(
                words.contains("Only @mentions"),
                "{tag}: the notification row must carry Phoenix's second line for the current level: {words}"
            );
        }
    }

    #[test]
    fn the_server_header_menu_keeps_phoenix_rows_and_checks_its_toggles() {
        for (w, h) in [(1920.0f32, 1080.0f32), (2560.0, 1440.0)] {
            let tag = format!("{w}x{h}");
            let mut s = AppState::with_demo_games();
            open_discord(&mut s);
            let target = ContextMenuTarget::DiscordServer {
                guild_id: "g-exo".into(),
                name: "Exo HQ".into(),
                muted: false,
                owner: false,
                icon: None,
            };
            let head = target.clone();
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.update(move |s, _| s.open_context_menu_at_element(head, super::DISCORD_SERVER_HEAD));
            rt.frame(2.0 / 60.0);
            rt.settle_all();

            for key in [
                "dc-srv-invite",
                "dc-srv-settings",
                "dc-srv-threads",
                "dc-srv-show-all",
                "dc-srv-notify",
                "dc-srv-privacy",
                "dc-srv-profile",
                "dc-srv-hide-muted",
            ] {
                assert!(
                    rt.presented(key).is_some(),
                    "{tag}: the server header menu carries {key}"
                );
                let slot = format!("{key}-icon");
                assert!(
                    rt.presented(&slot).is_some(),
                    "the server header menu leads {key} with an icon"
                );
            }
            for key in ["dc-srv-show-all-check", "dc-srv-hide-muted-check"] {
                let (box_rect, _) = rt.presented(key).unwrap_or_else(|| {
                    panic!("{key}: toggles are drawing a check glyph, not a checkbox")
                });
                assert!(
                    (box_rect[2] - 16.0).abs() <= 0.5 && (box_rect[3] - 16.0).abs() <= 0.5,
                    "{key} is {}x{}",
                    box_rect[2],
                    box_rect[3]
                );
            }
            assert!(
                rt.presented("dc-srv-read").is_none(),
                "Mark as read belongs on the server icon's menu, not the header's"
            );

            rt.update(|s, _| s.close_context_menu());
            rt.frame(3.0 / 60.0);
            rt.settle_all();
            let icon_menu = ContextMenuTarget::DiscordServer {
                guild_id: "g-exo".into(),
                name: "Exo HQ".into(),
                muted: false,
                owner: false,
                icon: None,
            };
            rt.update(move |s, _| s.open_context_menu(icon_menu, 40.0, 300.0));
            rt.frame(4.0 / 60.0);
            rt.settle_all();
            for key in ["dc-srv-read", "dc-srv-mute", "dc-srv-move"] {
                assert!(
                    rt.presented(key).is_some(),
                    "the server icon's menu keeps {key}"
                );
            }
            assert!(
                rt.presented("dc-srv-profile").is_none(),
                "{tag}: the per-server profile row stays on the header menu"
            );
        }
    }

    #[test]
    fn menu_labels_share_one_left_edge_with_and_without_icons() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        let msg = s
            .discord
            .chat
            .messages_by_channel
            .get("ch-general")
            .and_then(|l| l.first())
            .cloned()
            .expect("a demo message");
        let target = ContextMenuTarget::DiscordMessage {
            channel_id: "ch-general".into(),
            guild_id: Some("g-exo".into()),
            message_id: msg.id.clone(),
            author_id: msg.author.id.clone(),
            author_name: msg.display_name().to_string(),
            content: msg.content.clone(),
            mine: false,
            pinned: msg.pinned,
        };
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.update(move |s, _| s.open_context_menu(target, 400.0, 300.0));
        rt.frame(2.0 / 60.0);
        rt.settle_all();

        let elements = rt.elements();
        let mut edges: Vec<(f32, String)> = Vec::new();
        for e in elements.iter() {
            if e.exiting || e.text.as_deref().is_none_or(|t| t.trim().is_empty()) {
                continue;
            }
            let mut up = e.parent;
            let mut in_menu = false;
            let mut in_slot = false;
            while let Some(p) = up {
                if elements[p]
                    .key
                    .as_deref()
                    .is_some_and(|k| k.ends_with("-icon") || k.ends_with("-check"))
                {
                    in_slot = true;
                }
                if elements[p].role == "menuitem" {
                    in_menu = true;
                    break;
                }
                up = elements[p].parent;
            }
            if in_menu && !in_slot {
                edges.push((e.rect[0], e.text.clone().unwrap_or_default()));
            }
        }
        assert!(
            edges.len() >= 6,
            "the message menu renders its rows: {edges:?}"
        );
        let first = edges[0].0;
        for (x, words) in &edges {
            assert!(
                (x - first).abs() <= 0.5,
                "menu row {words:?} starts at {x} but the first row starts at {first}"
            );
        }
    }

    #[test]
    fn every_rooms_context_menus_and_submenus_stay_inside_the_room_at_every_edge() {
        let top = TOP_BAR_CAPSULE_Y + TOP_BAR_CAPSULE_H;
        let rooms = [Room::Library, Room::Discord, Room::Music];
        let mut checked = 0;
        let mut submenus = 0;
        for (w, h) in [(1280.0, 800.0), (1920.0, 1080.0), (1040.0, 660.0)] {
            for room in rooms {
                let mut s = AppState::with_demo_games();
                s.switch_room(room);
                if room == Room::Discord {
                    s.open_discord_guild("g-exo");
                    s.open_discord_channel("ch-general");
                }
                let targets = room_targets(&s, room);
                let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(1.0 / 60.0);
                let points = [
                    (4.0, 10.0),
                    (w - 4.0, top + 2.0),
                    (4.0, h - 4.0),
                    (w - 4.0, h - 4.0),
                    (w * 0.5, h * 0.5),
                    (w - 4.0, h * 0.5),
                ];
                for target in &targets {
                    for (i, &(x, y)) in points.iter().enumerate() {
                        let subs: &[Option<usize>] = if i == 0 || i == 3 {
                            &[None, Some(0), Some(1), Some(2), Some(3)]
                        } else {
                            &[None]
                        };
                        for &sub in subs {
                            let target = target.clone();
                            rt.update(move |s, _| {
                                s.close_context_menu();
                                s.open_context_menu(target, x, y);
                                if let Some(cm) = s.context_menu.as_mut() {
                                    cm.open_submenu = sub;
                                }
                            });
                            rt.frame(2.0 / 60.0);
                            for e in rt
                                .elements()
                                .iter()
                                .filter(|e| e.role == "menu" && !e.exiting)
                            {
                                let r = e.rect;
                                assert!(
                                    r[1] >= top - 0.5 && r[1] + r[3] <= h - 8.0 + 0.5,
                                    "{w}x{h} {room:?} first frame of {:?} at ({x}, {y}): {r:?}",
                                    e.key
                                );
                            }
                            rt.settle_all();
                            rt.frame(3.0 / 60.0);
                            for key in rt
                                .elements()
                                .iter()
                                .filter(|e| e.role == "menu" && !e.exiting)
                                .filter_map(|e| e.key.clone())
                                .collect::<Vec<_>>()
                            {
                                let Some((r, _)) = rt.presented(&key) else {
                                    continue;
                                };
                                assert!(
                                    r[1] >= top - 0.5
                                        && r[1] + r[3] <= h - 8.0 + 0.5
                                        && r[0] >= 8.0 - 0.5
                                        && r[0] + r[2] <= w - 8.0 + 0.5,
                                    "{w}x{h} {room:?} {key} opened at ({x}, {y}) submenu {sub:?} sits at {r:?}"
                                );
                                checked += 1;
                                if key.ends_with("-submenu") {
                                    submenus += 1;
                                }
                            }
                        }
                    }
                }
                rt.update(|s, _| s.close_context_menu());
            }
        }
        assert!(checked > 300, "only {checked} menus checked");
        assert!(submenus > 20, "only {submenus} submenus checked");
    }

    #[test]
    fn nav_tab_context_menu_anchors_below_top_bar() {
        let s = AppState::with_demo_games();
        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (tx, ty) = rt.find(Room::Discord.key()).expect("nav-discord tab");
        rt.update(move |st, _| {
            st.open_context_menu_at_element(
                ContextMenuTarget::NavTab(Room::Discord),
                Room::Discord.key(),
            );
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        let (menu_rect, _) = rt.presented("exo-ctx-menu").expect("exo-ctx-menu");
        let bar_bottom = TOP_BAR_CAPSULE_Y + TOP_BAR_CAPSULE_H;
        assert!(
            menu_rect[1] >= bar_bottom + 4.0,
            "NavTab right-click menu must open below the bar capsules (bottom {bar_bottom}), got y={} (tab at {tx},{ty})",
            menu_rect[1]
        );
    }
}

#[cfg(test)]
pub(crate) mod fit {
    use crate::state::AppState;
    use rune::{ElementInfo, Env, Runtime};

    /// The window sizes and scales every Discord menu, picker and popover is held to: the
    /// shell's own minimum (640x400), the desktop sizes, an ultrawide, 4K, a tall narrow window
    /// and 125%/150% scale.
    pub(crate) const CASES: &[(u32, u32, f32)] = &[
        (640, 400, 1.0),
        (1280, 720, 1.0),
        (1366, 768, 1.0),
        (1600, 900, 1.0),
        (1920, 1080, 1.0),
        (2560, 1440, 1.0),
        (3440, 1440, 1.0),
        (3840, 2160, 1.0),
        (900, 1400, 1.0),
        (1920, 1080, 1.25),
        (1920, 1080, 1.5),
    ];

    pub(crate) fn frame(s: AppState, w: u32, h: u32, scale: f32) -> Runtime<AppState> {
        let mut rt = Runtime::new(
            s,
            crate::shell::view,
            (w as f32, h as f32),
            Env::new(true, scale),
        );
        rt.set_system_reduced_motion(true);
        for step in 0..4 {
            rt.frame(f64::from(step) / 60.0);
            rt.settle_all();
        }
        rt
    }

    fn inside(elements: &[ElementInfo], mut i: usize, root: usize) -> bool {
        loop {
            if i == root {
                return true;
            }
            match elements[i].parent {
                Some(p) => i = p,
                None => return false,
            }
        }
    }

    /// The surface keeps every edge inside the window and never crosses the title row, and none
    /// of its text is cut mid-glyph or drawn past the surface: text that does not fit truncates
    /// with an ellipsis and stays in.
    pub(crate) fn assert_fits(rt: &Runtime<AppState>, root_key: &str, w: u32, h: u32, scale: f32) {
        let tag = format!("{root_key} at {w}x{h} @{scale}");
        let win_w = w as f32;
        let win_h = h as f32;
        let _ = scale;
        let elements = rt.elements();
        let root = elements
            .iter()
            .position(|e| e.key.as_deref() == Some(root_key))
            .unwrap_or_else(|| panic!("{tag}: the surface is not drawn"));
        let r = elements[root].rect;
        assert!(
            r[0] >= -1.0 && r[1] >= 1.0 && r[0] + r[2] <= win_w + 1.0 && r[1] + r[3] <= win_h + 1.0,
            "{tag}: {r:?} overflows the {win_w}x{win_h} window"
        );
        for (i, e) in elements.iter().enumerate() {
            if !inside(&elements, i, root) {
                continue;
            }
            let Some(t) = e.text.as_ref() else {
                continue;
            };
            assert!(
                e.visible[2] + 1.0 >= e.rect[2],
                "{tag}: text {t:?} is clipped to {} of {} px without an ellipsis",
                e.visible[2],
                e.rect[2]
            );
            assert!(
                e.rect[0] >= r[0] - 1.0 && e.rect[0] + e.rect[2] <= r[0] + r[2] + 1.0,
                "{tag}: text {t:?} runs outside the surface: {:?} in {r:?}",
                e.rect
            );
        }
    }
}
