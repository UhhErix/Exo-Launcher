use crate::shell::room_icon;
use crate::state::{AppState, ContextMenuTarget, InputMode, LibrarySort, OpenDropdown, Room};
use exo_kit::{
    ContextMenuSpec, FG, MenuAnchor, MenuEntry, MenuItem, SelectMenuSpec, SelectOption, bad,
    context_menu_layers_live, fg_tertiary, icon_arrow_down, icon_arrow_up, icon_camera,
    icon_download, icon_edit, icon_external, icon_eye, icon_eye_off, icon_folder, icon_folder_plus,
    icon_gamepad, icon_key, icon_pause, icon_pin, icon_pin_filled, icon_play, icon_record_dot,
    icon_refresh, icon_replay, icon_scissors, icon_search, icon_select_many, icon_settings,
    icon_sliders, icon_sparkles, icon_trash, select_menu_layers, store_logo,
};
use rune::{Align, El, Side, Tx};
use std::rc::Rc;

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

#[derive(Clone)]
struct CardSource {
    card: String,
    id: String,
}

impl CardSource {
    fn current<'a>(&self, s: &'a AppState) -> Option<std::borrow::Cow<'a, exo_rpc::Game>> {
        s.active_card(&self.card).filter(|g| g.id == self.id)
    }

    fn activate(&self, s: &mut AppState, installed: bool, update: bool) {
        let Some(game) = self.current(s) else {
            return;
        };
        if game.is_running
            || game.can_stop
            || game.installed != installed
            || (installed && game.update_available != update)
        {
            return;
        }
        if !installed {
            s.install_game(&self.id);
        } else if update {
            s.update_game(&self.id);
        } else {
            s.launch_game(&self.id);
        }
    }
}

pub fn context_menu_overlay(s: &AppState, cx: &rune::Cx<AppState>) -> Vec<El> {
    let Some(ref cm) = s.context_menu else {
        return Vec::new();
    };
    let _ground = exo_kit::GroundScope::enter(crate::shell::top_bar_backdrop(s));
    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let return_focus = match &cm.target {
        ContextMenuTarget::Bar(id) => Some(id.focus().to_string()),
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
        ContextMenuTarget::Clip(id) => Some(format!("cap-tile-{id}")),
        ContextMenuTarget::GameCard(id) if s.lib.grouped && s.library_all_games => {
            Some(format!("tile-{id}"))
        }
        ContextMenuTarget::GameCard(id) if s.library_all_games || s.library_search_open => {
            Some(format!("grid-tile-{id}"))
        }
        ContextMenuTarget::GameCard(id) => Some(format!("typecast-card-{id}")),
        ContextMenuTarget::LibraryFolder(id) => Some(format!("folder-row-{id}")),
        ContextMenuTarget::TransferActions { .. } => Some("gp-transfer".to_string()),
    };

    let (menu_id, anchor, width) = match &cm.target {
        ContextMenuTarget::TransferActions { .. } => (
            "exo-ctx".to_string(),
            MenuAnchor::Element {
                key: "gp-transfer".to_string(),
                side: Side::Bottom,
                align: Align::End,
                gap: 6.0,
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

    let entries = match cm.target.clone() {
        ContextMenuTarget::Bar(id) => [
            ("ctx-bar-left", "Move left", false),
            ("ctx-bar-right", "Move right", true),
        ]
        .into_iter()
        .filter(|(_, _, right)| s.chrome.order.neighbor(id, *right).is_some())
        .map(|(key, name, right)| {
            MenuEntry::item(
                MenuItem::new(key, name).on_select(move |s: &mut AppState, tx| {
                    s.chrome.order.shift(id, right);
                    tx.focus_when_shown(id.focus(), true);
                    tx.animated();
                }),
            )
        })
        .collect(),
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
                    .disabled(s.lib.refresh_all_active)
                    .on_select(|s: &mut AppState, _| s.refresh_library_all()),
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
                        MenuItem::new("ctx-nav-refresh-lib", "Refresh library")
                            .icon(icon_refresh(16.0, FG))
                            .disabled(s.lib.refresh_all_active)
                            .on_select(|s: &mut AppState, _| s.refresh_library_all()),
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
                    .on_select(|s: &mut AppState, _| {
                        s.switch_room(Room::Settings);
                    }),
            ));
            items
        }
        ContextMenuTarget::Clip(id) => {
            let open = id.clone();
            vec![
                MenuEntry::item(
                    MenuItem::new("ctx-clip-open", "Open")
                        .icon(icon_play(16.0, FG))
                        .on_select(move |s: &mut AppState, _| s.capture_open(&open)),
                ),
                MenuEntry::item(
                    MenuItem::new("ctx-clip-shrink", "Shrink")
                        .icon(exo_kit::icon_collapse(16.0, FG))
                        .on_select(move |s: &mut AppState, tx| s.shrink_clip(&id, tx)),
                ),
            ]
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
            .hint(crate::captures::capture_key_hint(s, "record"))
            .on_select(move |s: &mut AppState, _| {
                s.capture_act(if recording { "stopRecording" } else { "record" })
            });
            if recording {
                rec_item = rec_item.danger();
            }
            vec![
                MenuEntry::item(
                    MenuItem::new("ctx-cap-all", "Open captures")
                        .icon(icon_camera(16.0, FG))
                        .on_select(|s: &mut AppState, tx| s.open_captures_tx(Some(tx))),
                ),
                MenuEntry::item(
                    MenuItem::new("ctx-cap-replay", "Save replay")
                        .icon(icon_replay(
                            16.0,
                            if buffering { FG } else { fg_tertiary() },
                        ))
                        .hint(if buffering {
                            crate::captures::capture_key_hint(s, "saveReplay")
                        } else {
                            crate::captures::replay_unavailable_reason(s).to_string()
                        })
                        .disabled(!buffering)
                        .on_select(|s: &mut AppState, _| s.capture_act("saveReplay")),
                ),
                MenuEntry::item(rec_item),
                MenuEntry::item(
                    MenuItem::new("ctx-cap-snip", "Snip screen")
                        .icon(icon_scissors(16.0, FG))
                        .hint(crate::captures::capture_key_hint(s, "snip"))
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
                        .on_select(|s: &mut AppState, _| {
                            s.switch_room(Room::Settings);
                        }),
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
            let active = s.active_card(&game_id);
            let game = active.as_deref();
            let source = CardSource {
                card: game_id.clone(),
                id: game.map(|g| g.id.clone()).unwrap_or_default(),
            };
            let is_running = game.is_some_and(|g| g.is_running);
            let can_stop = game.is_some_and(|g| g.can_stop);
            let is_installed = game.is_some_and(|g| g.installed);
            let is_add_portable = game.is_some_and(|g| g.is_add_portable);
            let is_riot = game.is_some_and(|g| g.store == "riot");
            let is_update =
                game.is_some_and(|g| g.update_available && g.installed && !g.is_running);
            let is_hidden = s.is_hidden_game(&game_id);
            let mut items: Vec<MenuEntry<AppState>> = Vec::new();
            if game.is_some() && !is_running && !can_stop {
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
                let primary = source.clone();
                items.push(MenuEntry::item(
                    MenuItem::new("ctx-game-primary", primary_label)
                        .icon(primary_icon)
                        .on_select(move |s: &mut AppState, _| {
                            primary.activate(s, is_installed, is_update);
                        }),
                ));
            }
            if is_riot && is_installed && !is_running {
                for acct in &s.lib.riot_other_accounts {
                    let riot = source.clone();
                    let akey = acct.key.clone();
                    let aname = acct.name.clone();
                    items.push(MenuEntry::item(
                        MenuItem::new(
                            format!("ctx-game-as-{}", acct.key),
                            format!("Play as {}", acct.name),
                        )
                        .icon(icon_play(16.0, FG))
                        .on_select(move |s: &mut AppState, _| {
                            if riot
                                .current(s)
                                .is_some_and(|g| g.store == "riot" && g.installed && !g.is_running)
                            {
                                s.play_game_as_riot_account(&riot.id, &akey, &aname);
                            }
                        }),
                    ));
                }
            }
            let is_pinned = s.is_pinned_game(&game_id);
            let pins = s.pinned_games();
            let pin_pos = pins.iter().position(|p| p.eq_ignore_ascii_case(&game_id));
            let current_folder = s.folder_for_game(&game_id);
            let folders = s.library_folders();

            items.push(MenuEntry::Separator);
            let gid_pin = game_id.clone();
            items.push(MenuEntry::item(
                MenuItem::new("ctx-game-pin", if is_pinned { "Unpin" } else { "Pin" })
                    .icon(if is_pinned {
                        icon_pin_filled(16.0, FG)
                    } else {
                        icon_pin(16.0, FG)
                    })
                    .on_select(move |s: &mut AppState, _| s.toggle_pin_game(&gid_pin)),
            ));
            if let Some(pos) = pin_pos {
                let gid_up = game_id.clone();
                let gid_down = game_id.clone();
                items.push(MenuEntry::item(
                    MenuItem::new("ctx-game-pin-up", "Move up")
                        .icon(icon_arrow_up(16.0, FG))
                        .disabled(pos == 0)
                        .on_select(move |s: &mut AppState, _| s.move_pinned_game(&gid_up, -1)),
                ));
                items.push(MenuEntry::item(
                    MenuItem::new("ctx-game-pin-down", "Move down")
                        .icon(icon_arrow_down(16.0, FG))
                        .disabled(pos + 1 >= pins.len())
                        .on_select(move |s: &mut AppState, _| s.move_pinned_game(&gid_down, 1)),
                ));
            }
            let mut folder_sub: Vec<MenuEntry<AppState>> = Vec::new();
            for f in &folders {
                let in_this = current_folder
                    .as_deref()
                    .is_some_and(|cid| cid.eq_ignore_ascii_case(&f.id));
                let gid_mv = game_id.clone();
                let fid_mv = f.id.clone();
                folder_sub.push(MenuEntry::item(
                    MenuItem::new(format!("ctx-game-to-folder-{}", f.id), f.name.clone())
                        .icon(icon_folder(16.0, FG))
                        .checked(in_this)
                        .on_select(move |s: &mut AppState, _| {
                            s.move_game_to_folder(&gid_mv, &fid_mv)
                        }),
                ));
            }
            if current_folder.is_some() {
                let gid_rem = game_id.clone();
                folder_sub.push(MenuEntry::item(
                    MenuItem::new("ctx-game-remove-folder", "Remove from folder")
                        .on_select(move |s: &mut AppState, _| s.remove_game_from_folder(&gid_rem)),
                ));
            }
            if !folder_sub.is_empty() {
                folder_sub.push(MenuEntry::Separator);
            }
            let gid_new_folder = game_id.clone();
            folder_sub.push(MenuEntry::item(
                MenuItem::new("ctx-game-new-folder", "New folder")
                    .icon(icon_folder_plus(16.0, FG))
                    .on_select(move |s: &mut AppState, tx| {
                        s.start_new_folder(Some(gid_new_folder.clone()), Some(tx));
                    }),
            ));
            items.push(MenuEntry::item(
                MenuItem::new("ctx-game-move-folder", "Move to folder")
                    .icon(icon_folder(16.0, FG))
                    .submenu(folder_sub),
            ));
            items.push(MenuEntry::Separator);

            if is_installed {
                let folder = source.clone();
                items.push(MenuEntry::item(
                    MenuItem::new("ctx-game-folder", "Show install folder")
                        .icon(icon_folder(16.0, FG))
                        .on_select(move |s: &mut AppState, _| {
                            if folder.current(s).is_some_and(|g| g.installed) {
                                s.open_game_folder(&folder.id);
                            }
                        }),
                ));
                if !is_add_portable {
                    let props = source;
                    items.push(MenuEntry::item(
                        MenuItem::new("ctx-game-props", "Properties")
                            .icon(icon_sliders(16.0, FG))
                            .on_select(move |s: &mut AppState, tx| {
                                if props
                                    .current(s)
                                    .is_some_and(|g| g.installed && !g.is_add_portable)
                                {
                                    s.select_game_in_library(&props.card, Some(tx));
                                    s.props_open = true;
                                }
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
        ContextMenuTarget::LibraryFolder(folder_id) => {
            let folders = s.library_folders();
            let pos = folders
                .iter()
                .position(|f| f.id.eq_ignore_ascii_case(&folder_id));
            let fid_ren = folder_id.clone();
            let fid_up = folder_id.clone();
            let fid_down = folder_id.clone();
            let fid_del = folder_id.clone();
            vec![
                MenuEntry::item(
                    MenuItem::new("ctx-folder-rename", "Rename")
                        .icon(icon_edit(16.0, FG))
                        .on_select(move |s: &mut AppState, tx| {
                            s.start_rename_folder(&fid_ren, Some(tx));
                        }),
                ),
                MenuEntry::item(
                    MenuItem::new("ctx-folder-up", "Move up")
                        .icon(icon_arrow_up(16.0, FG))
                        .disabled(pos.is_none_or(|p| p == 0))
                        .on_select(move |s: &mut AppState, _| s.move_folder(&fid_up, -1)),
                ),
                MenuEntry::item(
                    MenuItem::new("ctx-folder-down", "Move down")
                        .icon(icon_arrow_down(16.0, FG))
                        .disabled(pos.is_none_or(|p| p + 1 >= folders.len()))
                        .on_select(move |s: &mut AppState, _| s.move_folder(&fid_down, 1)),
                ),
                MenuEntry::Separator,
                MenuEntry::item(
                    MenuItem::new("ctx-folder-delete", "Delete folder")
                        .icon(icon_trash(16.0, bad()))
                        .danger()
                        .on_select(move |s: &mut AppState, _| s.delete_folder(&fid_del)),
                ),
            ]
        }
        ContextMenuTarget::TransferActions {
            game_id,
            can_cancel,
            control,
            store_url,
        } => {
            let verifying = s.install_progress.as_ref().is_some_and(|p| {
                p.game_id.as_deref() == Some(game_id.as_str())
                    && crate::game_actions::verifying_files(p)
            });
            let gid_pause = game_id.clone();
            let gid_cancel = game_id.clone();
            let open_url = store_url.clone();
            let armed = s.is_confirm_armed("gp-cancel-transfer");
            let mut items = Vec::new();
            if control == exo_rpc::TransferControl::Pause {
                items.push(MenuEntry::item(
                    MenuItem::new(
                        "ctx-transfer-pause",
                        if verifying {
                            "Pause verification"
                        } else {
                            "Pause download"
                        },
                    )
                    .icon(icon_pause(16.0, FG))
                    .on_select(move |s: &mut AppState, _| s.pause_install(&gid_pause)),
                ));
            }
            if control == exo_rpc::TransferControl::OpenStore {
                items.push(MenuEntry::item(
                    MenuItem::new(
                        "ctx-transfer-manage",
                        if verifying {
                            "Manage verification in Steam"
                        } else {
                            "Pause or manage this download in Steam"
                        },
                    )
                    .icon(icon_external(16.0, FG))
                    .on_select(move |s: &mut AppState, _| {
                        if let Some(url) = open_url.as_deref() {
                            s.open_external_url(url);
                        }
                    }),
                ));
            }
            if can_cancel {
                if !items.is_empty() {
                    items.push(MenuEntry::Separator);
                }
                items.push(MenuEntry::item(
                    MenuItem::new(
                        "ctx-transfer-cancel",
                        if verifying {
                            if armed {
                                "Confirm stop verification"
                            } else {
                                "Stop verification"
                            }
                        } else if armed {
                            "Confirm cancel download"
                        } else {
                            "Cancel download"
                        },
                    )
                    .danger()
                    .on_select(move |s: &mut AppState, tx| {
                        if s.arm_game_confirm("gp-cancel-transfer", tx) {
                            s.cancel_install(&gid_cancel);
                        }
                    }),
                ));
            }
            items
        }
    };

    let is_library_card_menu = matches!(
        cm.target,
        ContextMenuTarget::GameCard(_) | ContextMenuTarget::LibraryFolder(_)
    );
    let mut live_refs: Vec<&str> = vec!["top-bar"];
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
    entries.push(MenuEntry::item(
        MenuItem::new("lib-menu-hidden", "Hidden games")
            .icon(icon_eye_off(16.0, FG))
            .checked(s.library_show_hidden)
            .on_select(|s: &mut AppState, tx| {
                s.show_hidden_library(!s.library_show_hidden, tx);
            }),
    ));

    let (anchor_key, side) = ("home-sort", Side::Bottom);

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
        &["top-bar"],
    )
}

fn library_add_entries() -> Vec<MenuEntry<AppState>> {
    vec![
        MenuEntry::item(
            MenuItem::new("lib-add-folder", "New folder")
                .icon(icon_folder_plus(16.0, FG))
                .on_select(|s: &mut AppState, tx| s.start_new_folder(None, Some(tx))),
        ),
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
    let anchor_key = "home-add-btn";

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
        &["top-bar"],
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
    let _sheet = matches!(which, OpenDropdown::TextSize | OpenDropdown::MusicService)
        .then(|| exo_kit::GroundScope::enter(exo_kit::Ground::Raised));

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
        OpenDropdown::LibraryStore => {
            let mut options = vec![SelectOption::new("all", "All stores")];
            for name in crate::library::library_stores(s) {
                let mut option = SelectOption::new(name, name);
                if let Some(logo) = store_logo(name, 16.0) {
                    option = option.icon(logo);
                }
                options.push(option);
            }
            select_menu_layers(SelectMenuSpec {
                id: "dd-library-store".into(),
                trigger_key: "library-store-filter".into(),
                selected: s.lib.filter.store.as_deref().unwrap_or("all").into(),
                options,
                width: 220.0,
                align: Align::Start,
                gamepad_focus,
                on_select: Rc::new(|s: &mut AppState, name, tx| {
                    let store = (name != "all").then(|| name.to_owned());
                    if s.lib.filter.store != store {
                        s.change_library_store(store, tx);
                    }
                }),
                on_dismiss: dismiss,
            })
        }
        OpenDropdown::LibrarySort => {
            let sort_key = "home-sort";
            let mut entries = vec![MenuEntry::Section("Sort by".into())];
            for sort in LibrarySort::ALL {
                entries.push(MenuEntry::item(
                    MenuItem::new(format!("dd-library-sort-opt-{}", sort.id()), sort.label())
                        .checked(s.sort == sort)
                        .on_select(move |s: &mut AppState, _| s.set_library_sort(sort)),
                ));
            }
            entries.push(MenuEntry::Section("Show".into()));
            let mut shows = vec![
                crate::library_state::LibraryFilter::All,
                crate::library_state::LibraryFilter::Installed,
                crate::library_state::LibraryFilter::Favorites,
            ];
            shows.extend(
                crate::library::library_stores(s)
                    .into_iter()
                    .map(|store| crate::library_state::LibraryFilter::Store(store.to_string())),
            );
            for show in shows {
                let label = if show == crate::library_state::LibraryFilter::All {
                    "All games".to_string()
                } else {
                    show.label().to_string()
                };
                let on = !s.library_show_hidden && s.lib.filter.selected(&show);
                entries.push(MenuEntry::item(
                    MenuItem::new(format!("dd-library-show-{}", show.id()), label)
                        .checked(on)
                        .on_select(move |s: &mut AppState, tx| s.toggle_library_filter(&show, tx)),
                ));
            }
            entries.push(MenuEntry::item(
                MenuItem::new("dd-library-sort-opt-hidden", "Hidden games")
                    .checked(s.library_show_hidden)
                    .on_select(|s: &mut AppState, tx| s.show_hidden_library(true, tx)),
            ));
            entries.push(MenuEntry::Section("Library".into()));
            if !s.lib.selecting {
                entries.push(MenuEntry::item(
                    MenuItem::new("dd-library-select", "Select games")
                        .icon(icon_select_many(16.0, FG))
                        .on_select(|s: &mut AppState, _| s.enter_select_mode()),
                ));
            }
            entries.push(MenuEntry::item(
                MenuItem::new("dd-library-refresh", "Refresh library")
                    .icon(icon_refresh(16.0, FG))
                    .disabled(s.lib.refresh_all_active)
                    .on_select(|s: &mut AppState, _| s.refresh_library_all()),
            ));
            context_menu_layers_live(
                ContextMenuSpec {
                    id: "dd-library-sort".into(),
                    anchor: MenuAnchor::Element {
                        key: sort_key.into(),
                        side: Side::Bottom,
                        align: Align::End,
                        gap: 8.0,
                    },
                    width: 240.0,
                    open_submenu: None,
                    return_focus: Some(sort_key.into()),
                    gamepad_focus,
                    entries,
                    on_dismiss: dismiss,
                    on_submenu: Rc::new(|_: &mut AppState, _: Option<usize>, _: &mut Tx| {}),
                },
                &["top-bar"],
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

    #[test]
    fn stale_menu_actions_cannot_switch_stores_or_change_from_play_to_update() {
        let mut s = AppState::with_demo_games();
        let card = &mut s.games[0];
        card.installed = true;
        card.update_available = false;
        card.can_stop = false;
        card.is_running = false;
        card.variants = vec![exo_rpc::GameVariant {
            id: "gog:alternate".into(),
            installed: true,
            ..Default::default()
        }];
        let source = super::CardSource {
            card: card.id.clone(),
            id: card.id.clone(),
        };
        s.game_page.selected_variant_id = Some("gog:alternate".into());
        source.activate(&mut s, true, false);
        assert!(s.feedback.invoked.is_none());
        s.game_page.selected_variant_id = None;
        s.games[0].update_available = true;
        source.activate(&mut s, true, false);
        assert!(s.feedback.invoked.is_none());
        source.activate(&mut s, true, true);
        assert_eq!(
            s.feedback.invoked,
            Some(format!("game.update:{}", source.id))
        );
    }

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
        out
    }

    #[test]
    fn every_rooms_context_menus_and_submenus_stay_inside_the_room_at_every_edge() {
        let _reset = crate::liquid_glass_proof::Frost;
        let _glass = exo_kit::glass::compositor();
        let top = TOP_BAR_CAPSULE_Y + TOP_BAR_CAPSULE_H;
        let rooms = [Room::Library, Room::Discord, Room::Music];
        let mut checked = 0;
        let mut submenus = 0;
        for (w, h) in [(1280.0, 800.0), (1920.0, 1080.0), (1040.0, 660.0)] {
            for room in rooms {
                let mut s = AppState::with_demo_games();
                s.switch_room(room);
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
                                crate::floating_glass::check_surface(&rt, &key);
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
    use rune::{ElementInfo, Runtime};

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
        // Layout is in view points: the window over the zoom.
        let (win_w, win_h) = rt.viewport();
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
