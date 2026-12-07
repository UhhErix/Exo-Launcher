use crate::settings_state::SettingsSection;
use crate::shell::room_icon;
use crate::state::{AppState, PaletteItem, PaletteTarget, Room};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    ExoScrollBar, FG, Ground, IconBtn, MENU_PAD, MENU_ROW_H, MOTION_IN, MOTION_OUT, PALETTE_GROWTH,
    PALETTE_MAX_H_MAX, PALETTE_QUERY_H, PALETTE_TOP_GAP, PALETTE_W, PALETTE_W_MAX, RADIUS_MENU_ROW,
    ROW_PRESS_SCALE, TOP_BAR_H, fg_secondary, fg_tertiary, focus_rings, icon_chat, icon_close,
    icon_download, icon_gamepad, icon_key, icon_minimize, icon_music, icon_pause, icon_play,
    icon_refresh, icon_search, icon_server, icon_settings, icon_skip_back, icon_skip_forward,
    icon_sparkles, menu_hint, menu_section_label, palette_art, palette_row, palette_sheet,
    palette_tile, pressed_fill, scale_enter, scaled, scrim_fill, type_body, type_detail,
};
use exo_rpc::{DiscordChannels, DiscordHome};
use rune::{
    Cursor, El, Key, KeyEvent, ScrollFade, ScrollSpec, SpringPair, Transition, Tx, Vec2, col,
    edit_access, el, row, text, text_input,
};
use serde_json::json;

pub(crate) fn matches_query(query: &str, words: &[&str]) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return true;
    }
    if query.chars().count() < 2 {
        return false;
    }
    query
        .split_whitespace()
        .all(|part| words.iter().any(|word| starts_a_word(word, part)))
}

pub(crate) fn matches_title_and_keywords(query: &str, title: &str, keywords: &[&str]) -> bool {
    let mut words = Vec::with_capacity(keywords.len() + 1);
    words.push(title);
    words.extend_from_slice(keywords);
    matches_query(query, &words)
}

fn starts_a_word(words: &str, part: &str) -> bool {
    words
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.to_lowercase().starts_with(part))
}

fn settings_page_keywords(sec: SettingsSection) -> &'static [&'static str] {
    match sec {
        SettingsSection::General => &[
            "text size",
            "startup",
            "start with windows",
            "window",
            "music service",
            "spotify",
            "apple music",
            "youtube music",
        ],
        SettingsSection::Library => &[
            "game stores",
            "sign in",
            "steam",
            "epic",
            "gog",
            "amazon",
            "riot",
            "ea",
            "ubisoft",
            "battle.net",
            "xbox",
            "offline mode",
            "soundtracks",
        ],
        SettingsSection::Downloads => &[
            "downloads",
            "install folder",
            "download hours",
            "automatic updates",
        ],
        SettingsSection::InGame => &["in game", "achievements", "pop-ups"],
        SettingsSection::Capture => &[
            "capture",
            "exo capture",
            "instant replay",
            "replay",
            "record",
            "recording",
            "clips",
            "snip",
            "screenshot",
            "print screen",
            "hotkeys",
            "voice chat",
        ],

        SettingsSection::About => &[
            "about",
            "version",
            "updates",
            "caches",
            "privacy",
            "app data",
            "telemetry",
            "crash reports",
        ],
    }
}

pub(crate) fn append_settings_pages(query: &str, items: &mut Vec<PaletteItem>) {
    let words_of = |sec: SettingsSection| {
        let mut words = vec![crate::settings::nav_label(sec.tab()), "settings"];
        words.extend_from_slice(settings_page_keywords(sec));
        words
    };
    for tab in SettingsSection::TABS {
        let title = crate::settings::nav_label(tab);
        let anchor = SettingsSection::ALL
            .into_iter()
            .find(|&sec| sec != tab && sec.tab() == tab && matches_query(query, &words_of(sec)));
        let target = if matches_query(query, &words_of(tab)) {
            Some(tab)
        } else {
            anchor
        };
        if let Some(target) = target {
            items.push(PaletteItem {
                id: format!("pal-set-{}", tab.key()),
                group: "Go to",
                title: title.into(),
                detail: Some("Settings".into()),
                target: PaletteTarget::SettingsSection(target),
            });
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PaletteChannelItem {
    pub id: String,
    pub guild_id: String,
    pub name: String,
    pub server: String,
}

#[derive(Debug, Clone, Default)]
pub struct PaletteExtrasState {
    pub dms: Vec<(String, String)>,
    pub servers: Vec<(String, String)>,
    pub channels: Vec<PaletteChannelItem>,
}

impl AppState {
    pub fn load_palette_extras(&mut self) {
        self.sync_palette_discord_from_cache();
        #[cfg(windows)]
        {
            self.call_host_async(
                "discord.home",
                json!({}),
                |s, res: Result<DiscordHome, String>| {
                    if let Ok(home) = res {
                        s.palette_extras.dms = home
                            .dms
                            .iter()
                            .map(|d| (d.id.clone(), d.name.clone()))
                            .collect();
                        s.palette_extras.servers = home
                            .guilds
                            .iter()
                            .map(|g| (g.id.clone(), g.name.clone()))
                            .collect();
                        s.palette_extras.channels.clear();
                        for g in home.guilds {
                            let gid = g.id.clone();
                            let gname = g.name.clone();
                            s.call_host_async(
                                "discord.channels",
                                json!({ "guildId": gid }),
                                move |s2, ch_res: Result<DiscordChannels, String>| {
                                    if let Ok(list) = ch_res {
                                        s2.palette_extras.channels.retain(|c| c.guild_id != gid);
                                        for c in list.channels {
                                            if c.kind == "category" {
                                                continue;
                                            }
                                            s2.palette_extras.channels.push(PaletteChannelItem {
                                                id: c.id,
                                                guild_id: gid.clone(),
                                                name: c.name,
                                                server: gname.clone(),
                                            });
                                        }
                                    }
                                },
                            );
                        }
                    }
                },
            );
        }
    }

    pub fn sync_palette_discord_from_cache(&mut self) {
        if self.palette_extras.dms.is_empty() && !self.discord.home.dms.is_empty() {
            self.palette_extras.dms = self
                .discord
                .home
                .dms
                .iter()
                .map(|d| (d.id.clone(), d.name.clone()))
                .collect();
        }
        if self.palette_extras.servers.is_empty() && !self.discord.home.guilds.is_empty() {
            self.palette_extras.servers = self
                .discord
                .home
                .guilds
                .iter()
                .map(|g| (g.id.clone(), g.name.clone()))
                .collect();
        }
        if self.palette_extras.channels.is_empty() && !self.discord.channels_by_guild.is_empty() {
            for (gid, list) in &self.discord.channels_by_guild {
                for c in &list.channels {
                    if c.kind == "category" {
                        continue;
                    }
                    self.palette_extras.channels.push(PaletteChannelItem {
                        id: c.id.clone(),
                        guild_id: gid.clone(),
                        name: c.name.clone(),
                        server: list.name.clone().unwrap_or_default(),
                    });
                }
            }
        }
    }

    pub fn append_palette_extras(&self, query: &str, items: &mut Vec<PaletteItem>) {
        if let Some(sel) = self.selected_game() {
            let play_title = format!("Play {}", sel.title);
            if matches_query(query, &[play_title.as_str(), "play"]) {
                items.push(PaletteItem {
                    id: "pal-action-play-selected".into(),
                    group: "Actions",
                    title: play_title,
                    detail: None,
                    target: PaletteTarget::PlaySelected(sel.id.clone()),
                });
            }
            let install_title = format!("Install {}", sel.title);
            if !sel.installed && matches_query(query, &[install_title.as_str(), "install"]) {
                items.push(PaletteItem {
                    id: "pal-action-install-selected".into(),
                    group: "Actions",
                    title: install_title,
                    detail: None,
                    target: PaletteTarget::InstallSelected(sel.id.clone()),
                });
            }
        }

        let extra_actions: [(&str, &str, &[&str], PaletteTarget); 1] = [(
            "pal-action-downloads",
            "Downloads",
            &["queue", "install", "updates", "pause"],
            PaletteTarget::OpenDownloads,
        )];
        for (id, title, keywords, target) in extra_actions {
            if matches_title_and_keywords(query, title, keywords) {
                items.push(PaletteItem {
                    id: id.into(),
                    group: "Actions",
                    title: title.into(),
                    detail: None,
                    target,
                });
            }
        }

        for (id, name) in &self.palette_extras.dms {
            if matches_query(query, &[name.as_str(), "dm", "discord"]) {
                items.push(PaletteItem {
                    id: format!("pal-dm-{id}"),
                    group: "Discord",
                    title: name.clone(),
                    detail: None,
                    target: PaletteTarget::DiscordDm(id.clone()),
                });
            }
        }
        for (id, name) in &self.palette_extras.servers {
            if matches_query(query, &[name.as_str(), "server", "discord"]) {
                items.push(PaletteItem {
                    id: format!("pal-server-{id}"),
                    group: "Discord",
                    title: name.clone(),
                    detail: None,
                    target: PaletteTarget::DiscordServer(id.clone()),
                });
            }
        }
        if !query.is_empty() {
            for ch in &self.palette_extras.channels {
                if matches_query(query, &[ch.name.as_str(), ch.server.as_str()]) {
                    items.push(PaletteItem {
                        id: format!("pal-ch-{}-{}", ch.guild_id, ch.id),
                        group: "Discord",
                        title: ch.name.clone(),
                        detail: Some(ch.server.clone()),
                        target: PaletteTarget::DiscordChannel {
                            guild_id: ch.guild_id.clone(),
                            channel_id: ch.id.clone(),
                        },
                    });
                }
            }
        }

        let music_cmds: [(&str, &str, &[&str], PaletteTarget); 4] = [
            (
                "pal-music-toggle",
                "Play or pause",
                &["music", "song", "audio"],
                PaletteTarget::MusicToggle,
            ),
            (
                "pal-music-next",
                "Next song",
                &["music", "skip", "track"],
                PaletteTarget::MusicNext,
            ),
            (
                "pal-music-prev",
                "Previous song",
                &["music", "back", "track"],
                PaletteTarget::MusicPrevious,
            ),
            (
                "pal-music-open",
                "Open Music",
                &["player", "spotify", "songs"],
                PaletteTarget::MusicOpen,
            ),
        ];
        for (id, title, keywords, target) in music_cmds {
            if matches_title_and_keywords(query, title, keywords) {
                items.push(PaletteItem {
                    id: id.into(),
                    group: "Music",
                    title: title.into(),
                    detail: None,
                    target,
                });
            }
        }
    }

    pub fn execute_palette_extra(&mut self, target: PaletteTarget) {
        match target {
            PaletteTarget::PlaySelected(id) => self.launch_game(&id),
            PaletteTarget::InstallSelected(id) => self.install_game(&id),
            PaletteTarget::OpenDownloads => self.open_downloads(),
            PaletteTarget::DiscordDm(dm_id) => {
                self.switch_room(Room::Discord);
                self.open_discord_dm(&dm_id);
            }
            PaletteTarget::DiscordServer(guild_id) => {
                self.switch_room(Room::Discord);
                self.open_discord_guild(&guild_id);
            }
            PaletteTarget::DiscordChannel {
                guild_id,
                channel_id,
            } => {
                self.switch_room(Room::Discord);
                self.open_discord_guild(&guild_id);
                self.open_discord_channel(&channel_id);
            }
            PaletteTarget::MusicToggle => self.music_control("toggle"),
            PaletteTarget::MusicNext => self.music_control("next"),
            PaletteTarget::MusicPrevious => self.music_control("previous"),
            PaletteTarget::MusicOpen => self.switch_room(Room::Music),
            _ => {}
        }
    }
}

fn palette_icon(target: &PaletteTarget) -> El {
    match target {
        PaletteTarget::Room(room) => room_icon(*room, false),
        PaletteTarget::SettingsSection(_) => icon_settings(16.0, fg_secondary()),
        PaletteTarget::OpenGame(_) | PaletteTarget::AddGame => icon_gamepad(16.0, fg_secondary()),
        PaletteTarget::RefreshLibrary | PaletteTarget::CheckUpdates => {
            icon_refresh(16.0, fg_secondary())
        }
        PaletteTarget::ActivateKey => icon_key(16.0, fg_secondary()),
        PaletteTarget::StartTour | PaletteTarget::ResumeSetup => {
            icon_sparkles(16.0, fg_secondary())
        }
        PaletteTarget::MinimizeWindow => icon_minimize(16.0, fg_secondary()),
        PaletteTarget::CloseWindow => icon_close(16.0, fg_secondary()),
        PaletteTarget::ReportProblem => icon_settings(16.0, fg_secondary()),
        PaletteTarget::PlaySelected(_) => icon_play(16.0, fg_secondary()),
        PaletteTarget::InstallSelected(_) | PaletteTarget::OpenDownloads => {
            icon_download(16.0, fg_secondary())
        }
        PaletteTarget::DiscordDm(_) | PaletteTarget::DiscordChannel { .. } => {
            icon_chat(16.0, fg_secondary())
        }
        PaletteTarget::DiscordServer(_) => icon_server(16.0, fg_secondary()),
        PaletteTarget::MusicToggle => icon_pause(16.0, fg_secondary()),
        PaletteTarget::MusicNext => icon_skip_forward(16.0, fg_secondary()),
        PaletteTarget::MusicPrevious => icon_skip_back(16.0, fg_secondary()),
        PaletteTarget::MusicOpen => icon_music(16.0, fg_secondary()),
    }
}

fn game_cover_icon(s: &AppState, target: &PaletteTarget, scale: f32) -> Option<El> {
    let PaletteTarget::OpenGame(id) = target else {
        return None;
    };
    let game = s.games.iter().find(|g| &g.id == id)?;
    let cover = s.cover_image(game, scale)?;
    Some(palette_art(cover.pixels()))
}

fn game_state_words(s: &AppState, target: &PaletteTarget) -> Option<String> {
    let PaletteTarget::OpenGame(id) = target else {
        return None;
    };
    let game = s.games.iter().find(|g| &g.id == id)?;
    Some(
        if game.installed {
            "Installed"
        } else {
            "Not installed"
        }
        .to_string(),
    )
}

fn focused_palette_index(items: &[PaletteItem], focused: Option<&str>) -> Option<usize> {
    let key = focused?;
    let id = key.strip_prefix("command-palette-")?;
    items.iter().position(|item| item.id == id)
}

fn result_row(
    item: PaletteItem,
    index: usize,
    selected: bool,
    cover: Option<El>,
    state: Option<String>,
) -> El {
    let target = item.target.clone();
    let leading = cover.unwrap_or_else(|| palette_tile(palette_icon(&target)));
    let detail = item.detail.clone().or(state);
    let label = match detail {
        Some(ref detail) => format!("{}, {}", item.title, detail),
        None => item.title.clone(),
    };
    let row = palette_row(
        format!("command-palette-{}", item.id),
        leading,
        item.title,
        detail,
        selected,
    )
    .label(label)
    .focus_selected(selected)
    .focusable(true)
    .press_on_down()
    .press_scale(ROW_PRESS_SCALE)
    .press(pressed_fill())
    .motion(MOTION_OUT)
    .on_press_tx(move |s: &mut AppState, tx| {
        s.palette_index = index;
        s.execute_palette_target(target.clone(), tx);
    });
    focus_rings(row, RADIUS_MENU_ROW)
}

pub fn handle_palette_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Escape => {
            tx.instant();
            s.close_palette();
            true
        }
        Key::Down => {
            let items = s.palette_results();
            if !items.is_empty() {
                let row_focused = focused_palette_index(&items, tx.focused());
                let cur = row_focused.unwrap_or(s.palette_index.min(items.len() - 1));
                s.palette_index = (cur + 1) % items.len();
                let key = format!("command-palette-{}", items[s.palette_index].id);
                tx.scroll_into_view(key.clone());
                if row_focused.is_some() {
                    tx.focus(key, true);
                }
            }
            true
        }
        Key::Up => {
            let items = s.palette_results();
            if !items.is_empty() {
                let row_focused = focused_palette_index(&items, tx.focused());
                let cur = row_focused.unwrap_or(s.palette_index.min(items.len() - 1));
                s.palette_index = (cur + items.len() - 1) % items.len();
                let key = format!("command-palette-{}", items[s.palette_index].id);
                tx.scroll_into_view(key.clone());
                if row_focused.is_some() {
                    tx.focus(key, true);
                }
            }
            true
        }
        Key::Enter => {
            tx.instant();
            let items = s.palette_results();
            let idx = focused_palette_index(&items, tx.focused()).unwrap_or(s.palette_index);
            if let Some(item) = items.get(idx) {
                s.palette_index = idx;
                s.execute_palette_target(item.target.clone(), tx);
            } else {
                s.close_palette();
            }
            true
        }
        Key::Text(ref t)
            if t == " "
                && !ev.mods.ctrl
                && !ev.mods.cmd
                && !ev.mods.alt
                && tx.focused() != Some("palette-input") =>
        {
            let items = s.palette_results();
            if let Some(idx) = focused_palette_index(&items, tx.focused()) {
                tx.instant();
                s.palette_index = idx;
                s.execute_palette_target(items[idx].target.clone(), tx);
                return true;
            }
            false
        }
        Key::Text(ref t)
            if !ev.mods.ctrl
                && !ev.mods.cmd
                && !ev.mods.alt
                && tx.focused() != Some("palette-input") =>
        {
            s.palette_query.text.push_str(t);
            let len = s.palette_query.text.len();
            s.palette_query.focus = len;
            s.palette_query.anchor = len;
            s.palette_query.sync_invariants();
            s.palette_index = 0;
            tx.focus("palette-input", false);
            true
        }
        Key::Backspace if tx.focused() != Some("palette-input") => {
            s.palette_query.text.pop();
            let len = s.palette_query.text.len();
            s.palette_query.focus = len;
            s.palette_query.anchor = len;
            s.palette_query.sync_invariants();
            s.palette_index = 0;
            tx.focus("palette-input", false);
            true
        }
        _ => false,
    }
}

pub fn layers(s: &AppState, scale: f32) -> Vec<El> {
    let items = s.palette_results();
    let clamped = if items.is_empty() {
        0
    } else {
        s.palette_index.min(items.len() - 1)
    };

    let input_style = rune::TextStyle {
        weight: 500.0,
        ..type_body()
    };
    let input = text_input(&s.palette_query, input_style)
        .key("palette-input")
        .label("Search")
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .color(FG)
        .placeholder_when_idle(
            &s.palette_query,
            "Search games, rooms, actions",
            fg_tertiary(),
        )
        .on_edit(edit_access(|s: &mut AppState| &mut s.palette_query))
        .on_input_change(|s: &mut AppState, _| s.palette_index = 0)
        .on_input_key(handle_palette_key)
        .on_submit(|s: &mut AppState, tx| {
            tx.instant();
            let list = s.palette_results();
            if let Some(item) = list.get(s.palette_index) {
                s.execute_palette_target(item.target.clone(), tx);
            }
        });

    let clear_btn = (!s.palette_query.text.trim().is_empty()).then(|| {
        IconBtn::plain(
            "palette-input-clear",
            "Clear search",
            icon_close(16.0, fg_secondary()),
        )
        .compact()
        .ground(Ground::Glass)
        .on_press_tx(|s: &mut AppState, tx| {
            s.palette_query.text.clear();
            s.palette_query.sync_invariants();
            s.palette_index = 0;
            tx.focus("palette-input", false);
        })
    });
    let query = row()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(12.0)
        .center_y()
        .cursor(Cursor::Text)
        .child(icon_search(20.0, fg_secondary()))
        .child(input)
        .child(match clear_btn {
            Some(button) => button,
            None => menu_hint("Ctrl K").key("palette-shortcut"),
        });

    let body = if items.is_empty() {
        el().key("command-palette-empty")
            .w_full()
            .h(scaled(72.0))
            .center()
            .child(
                text("No matches. Try another search.")
                    .font(type_detail())
                    .color(fg_secondary()),
            )
    } else {
        let mut rows: Vec<El> = Vec::new();
        let mut last_group: Option<&'static str> = None;
        for (i, item) in items.into_iter().enumerate() {
            if last_group != Some(item.group) {
                rows.push(menu_section_label(item.group).key(format!("pal-grp-{}", item.group)));
                last_group = Some(item.group);
            }
            let cover = game_cover_icon(s, &item.target, scale);
            let state = game_state_words(s, &item.target);
            rows.push(result_row(item, i, i == clamped, cover, state));
        }
        let cap = scaled(PALETTE_MAX_H_MAX);
        let room = if s.chrome.window_height > 0.0 {
            (s.chrome.window_height - TOP_BAR_H - 2.0 * PALETTE_TOP_GAP).max(scaled(160.0))
        } else {
            cap
        };
        col()
            .key("command-palette-list")
            .role("listbox")
            .label("Search results")
            .focus_group()
            .w_full()
            .max_h(room.min(cap) - scaled(PALETTE_QUERY_H) - 1.0 - 2.0 * MENU_PAD)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(28.0)))
            .child(
                col()
                    .key("command-palette-rows")
                    .w_full()
                    .growth(rune::GrowthSpec::default())
                    .virtualize(scaled(MENU_ROW_H))
                    .reveal_selected(true)
                    .children(rows),
            )
            .exo_scroll_bar()
    };

    let pal_transition = Transition::asymmetric(
        scale_enter(0.98, Vec2::new(0.5, 0.5)),
        Transition::scale(0.98),
    )
    .springs(SpringPair::new(MOTION_IN, MOTION_OUT));

    let pal_w = if s.chrome.top_bar_width > 0.0 {
        let w = s.chrome.top_bar_width;
        (w * PALETTE_GROWTH)
            .clamp(scaled(PALETTE_W), scaled(PALETTE_W_MAX))
            .min((w - 2.0 * exo_kit::page_x(w)).max(320.0))
    } else {
        scaled(PALETTE_W_MAX)
    };
    let card = palette_sheet("command-palette", pal_w, query, body)
        .label("Search")
        .continuous_corners()
        .motion(MOTION_IN)
        .transition(pal_transition)
        .focus_return("search-capsule")
        .modal_tx(true, |s: &mut AppState, tx| {
            tx.instant();
            s.close_palette();
        })
        .modal_live(["top-bar"])
        .modal_scrim(scrim_fill());

    let host = col()
        .key("palette-host")
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .pt(PALETTE_TOP_GAP)
        .items_center()
        .transition(Transition::none())
        .child(card);

    vec![host]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_settings_pages_follow_the_settings_nav() {
        let mut s = AppState::default();
        s.palette_query.text = "sett".into();
        s.palette_query.sync_invariants();
        let pages: Vec<String> = s
            .palette_results()
            .into_iter()
            .filter(|i| matches!(i.target, PaletteTarget::SettingsSection(_)))
            .map(|i| i.title)
            .collect();
        let nav: Vec<String> = SettingsSection::TABS
            .into_iter()
            .map(|sec| crate::settings::nav_label(sec).to_string())
            .collect();
        assert_eq!(pages, nav);
        assert!(pages.iter().any(|t| t == "In game and capture"));

        let mut items = Vec::new();
        append_settings_pages("instant replay", &mut items);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "pal-set-set-sec-ingame");
        assert!(matches!(
            items[0].target,
            PaletteTarget::SettingsSection(SettingsSection::Capture)
        ));

        let mut items = Vec::new();
        append_settings_pages("discord layout", &mut items);
        assert!(items.is_empty());
    }

    #[test]
    fn palette_queries_need_two_letters_and_start_a_word() {
        assert!(matches_query("ab", &["About and privacy"]));
        assert!(matches_query("ab pri", &["About and privacy"]));
        assert!(matches_query("", &["About"]));
        assert!(!matches_query("bt", &["About"]));
        assert!(!matches_query("b", &["About"]));
        assert!(!matches_query("bour", &["About"]));
        assert!(!matches_query("ab zzz", &["About and privacy"]));
        assert!(matches_query("cyber", &["Cyberpunk 2077"]));
        assert!(!matches_query("punk", &["Cyberpunk 2077"]));
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_palette_query_proof() {
        use exo_kit::proof::{Proof, out_dir, settle};
        let dir = out_dir("exo-palette-proof");
        let mut proof = Proof::new();
        for (name, query) in [("palette-ab", "ab"), ("palette-bt", "bt")] {
            for size in [
                (640.0f32, 400.0f32),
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
                s.palette_open = true;
                s.palette_index = 0;
                s.palette_query.text = query.into();
                s.palette_query.sync_invariants();
                let mut rt = Proof::runtime(s, crate::shell::view, size, 1.0);
                settle(&mut rt);
                rt.frame(1.0);
                let path = dir.join(format!("{name}-{}x{}.png", size.0 as u32, size.1 as u32));
                proof.save(&mut rt, (size.0 as u32, size.1 as u32), &path);
            }
        }
    }

    #[test]
    fn one_letter_and_mid_word_queries_leave_the_palette_empty() {
        let mut s = AppState::default();
        for query in ["b", "bt", "bour", "ew"] {
            s.palette_query.text = query.into();
            s.palette_query.sync_invariants();
            assert!(
                s.palette_results().is_empty(),
                "{query:?} must find nothing: {:?}",
                s.palette_results()
                    .iter()
                    .map(|i| i.title.as_str())
                    .collect::<Vec<_>>()
            );
        }
        s.palette_query.text = "ab".into();
        s.palette_query.sync_invariants();
        assert!(
            s.palette_results()
                .iter()
                .any(|i| i.title == "About and privacy")
        );
        s.palette_query.text = "ab set".into();
        s.palette_query.sync_invariants();
        assert!(
            s.palette_results()
                .iter()
                .any(|i| i.title == "About and privacy")
        );
    }

    #[test]
    fn palette_includes_selected_game_discord_and_music_extras() {
        let mut s = AppState::default();
        s.palette_extras.dms.push(("dm1".into(), "Alex".into()));
        s.palette_extras.servers.push(("g1".into(), "Squad".into()));
        s.palette_extras.channels.push(PaletteChannelItem {
            id: "c1".into(),
            guild_id: "g1".into(),
            name: "clips".into(),
            server: "Squad".into(),
        });

        let all = s.palette_results();
        assert!(all.iter().any(|i| i.title == "Take the tour"));
        assert!(all.iter().any(|i| i.title == "Minimize window"));
        assert!(all.iter().any(|i| i.title == "Close window"));
        assert!(all.iter().any(|i| i.title.starts_with("Play ")));
        let selected_installed = s.selected_game().is_some_and(|g| g.installed);
        assert_eq!(
            all.iter().any(|i| i.title.starts_with("Install ")),
            !selected_installed
        );
        let selected_id = s.selected_game().map(|g| g.id.clone()).expect("selected");
        if let Some(game) = s.games.iter_mut().find(|g| g.id == selected_id) {
            game.installed = !selected_installed;
        }
        assert_eq!(
            s.palette_results()
                .iter()
                .any(|i| i.title.starts_with("Install ")),
            selected_installed
        );
        assert!(!all.iter().any(|i| i.title == "New note"));
        assert!(
            all.iter()
                .any(|i| i.title == "Alex" && i.group == "Discord")
        );
        assert!(
            all.iter()
                .any(|i| i.title == "Squad" && i.group == "Discord")
        );
        assert!(
            all.iter()
                .any(|i| i.title == "Play or pause" && i.group == "Music")
        );
        assert!(
            all.iter()
                .any(|i| i.title == "Next song" && i.group == "Music")
        );
        assert!(
            all.iter()
                .any(|i| i.title == "Previous song" && i.group == "Music")
        );

        s.palette_query.text = "clips".into();
        let filtered = s.palette_results();
        assert!(
            filtered
                .iter()
                .any(|i| i.title == "clips" && i.detail.as_deref() == Some("Squad"))
        );

        s.palette_query.text = "benchmark".into();
        assert!(!s.palette_results().iter().any(|i| i.title == "Build notes"));
    }

    #[test]
    fn palette_renders_still_sheet_above_void_with_zero_liquid_glass_over_black() {
        let mut s = AppState::with_demo_games();
        s.palette_open = true;
        s.palette_needs_focus = true;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1440.0, 900.0),
            rune::Env::new(true, 2.0),
        );
        rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
        rt.update(|s, tx| {
            s.palette_needs_focus = false;
            tx.focus("palette-input", false);
        });
        rt.frame(0.0);
        let rect = rt
            .presented("command-palette")
            .map(|(r, _)| r)
            .expect("command-palette presented");
        assert!(
            rect[2] > 500.0 && rect[3] > 200.0,
            "command-palette collapsed: {rect:?}"
        );
        let shapes = &rt.liquid_glass_frame().shapes;
        assert!(
            shapes.is_empty(),
            "command-palette over black scrim must shut off liquid glass passes, got {} shapes",
            shapes.len()
        );
        let sheet = exo_kit::smoke_still();
        let sheet_fills: Vec<[f32; 4]> = rt
            .instances
            .iter()
            .filter(|i| {
                (i.rect[0] - rect[0] * 2.0).abs() <= 4.0
                    && (i.rect[1] - rect[1] * 2.0).abs() <= 4.0
                    && (i.rect[2] - rect[2] * 2.0).abs() <= 4.0
                    && (i.rect[3] - rect[3] * 2.0).abs() <= 4.0
            })
            .map(|i| i.fill)
            .collect();
        assert!(
            sheet_fills.iter().any(|f| {
                (f[0] - sheet.r * sheet.a).abs() <= 1e-3
                    && (f[1] - sheet.g * sheet.a).abs() <= 1e-3
                    && (f[2] - sheet.b * sheet.a).abs() <= 1e-3
                    && (f[3] - sheet.a).abs() <= 1e-3
                    && f[3] >= 0.95
                    && f[0] / f[3] > exo_kit::BG.r
            }),
            "command-palette must paint its own quad with the still panel fill above Void: {sheet_fills:?}"
        );
    }

    #[test]
    fn the_highlighted_row_keeps_its_detail_and_a_long_server_never_squeezes_the_title() {
        let long = "The Extremely Long Server Name That Goes On And On For Exactly One Hundred Characters Of Text Okay!!";
        assert_eq!(long.len(), 100);
        let two_generals = || {
            let mut s = AppState::with_demo_games();
            s.palette_extras.channels = [("g1", "c1", "Night Owls"), ("g2", "c2", long)]
                .into_iter()
                .map(|(guild, id, server)| PaletteChannelItem {
                    id: id.into(),
                    guild_id: guild.into(),
                    name: "general".into(),
                    server: server.into(),
                })
                .collect();
            s.palette_open = true;
            s.palette_query.text = "general".into();
            s.palette_query.sync_invariants();
            s
        };
        let items = two_generals().palette_results();
        let at = |server: &str| {
            items
                .iter()
                .position(|i| i.title == "general" && i.detail.as_deref() == Some(server))
                .unwrap_or_else(|| panic!("channel in {server}"))
        };
        let (short_row, long_row) = (at("Night Owls"), at(long));
        for selected in [short_row, long_row] {
            let mut s = two_generals();
            s.palette_index = selected;
            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1440.0, 900.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let elements = rt.elements();
            for (index, server) in [(short_row, "Night Owls"), (long_row, long)] {
                let key = format!("command-palette-{}", items[index].id);
                let root = elements
                    .iter()
                    .position(|e| e.key.as_deref() == Some(key.as_str()))
                    .unwrap_or_else(|| panic!("{key} on screen"));
                let inside = |mut i: usize| loop {
                    match elements[i].parent {
                        Some(p) if p == root => break true,
                        Some(p) => i = p,
                        None => break false,
                    }
                };
                let words: Vec<(String, [f32; 4])> = (0..elements.len())
                    .filter(|&i| inside(i))
                    .filter_map(|i| elements[i].text.clone().map(|t| (t, elements[i].rect)))
                    .collect();
                let find = |word: &str| words.iter().find(|(t, _)| t == word).map(|(_, r)| *r);
                let detail = find(server).unwrap_or_else(|| panic!("{key}: {words:?}"));
                let title = find("general").expect("title");
                let row_w = elements[root].rect[2];
                assert!(
                    detail[2] <= row_w * 0.42,
                    "{key}: detail takes {} of {row_w}",
                    detail[2]
                );
                assert!(
                    title[2] >= 50.0 && title[0] + title[2] <= detail[0] + 0.5,
                    "{key}: title {title:?} squeezed by {detail:?}"
                );
                match find("Enter") {
                    Some(enter) => {
                        assert_eq!(
                            index, selected,
                            "{key}: only the highlighted row says Enter"
                        );
                        assert!(detail[0] + detail[2] <= enter[0] + 0.5);
                        assert!(
                            enter[0] + enter[2] <= elements[root].rect[0] + row_w + 0.5,
                            "{key}: Enter leaves the row"
                        );
                    }
                    None => assert_ne!(index, selected, "{key}: highlighted row lost Enter"),
                }
                assert_eq!(
                    elements[root].label.as_deref(),
                    Some(format!("general, {server}").as_str())
                );
            }
        }
    }

    #[test]
    fn palette_dialog_a11y_and_tab_focus_enter_sync() {
        let mut s = AppState::with_demo_games();
        s.palette_open = true;
        s.palette_index = 0;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| format!("{:?}", n.role()) == "Dialog" && n.label() == Some("Search")),
            "palette must expose dialog role and Search label"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Search results")),
            "palette list must expose Search results label"
        );
        let items = rt.state.palette_results();
        let target_idx = items
            .iter()
            .position(|it| matches!(it.target, PaletteTarget::Room(Room::Discord)))
            .expect("Discord room entry in palette");
        assert_ne!(target_idx, 0);
        let target_key = format!("command-palette-{}", items[target_idx].id);
        rt.update(|_, tx| tx.focus(target_key, true));
        rt.frame(2.0 / 60.0);

        let mut handled = false;
        rt.update(|s, tx| {
            handled = handle_palette_key(
                s,
                &KeyEvent {
                    key: Key::Enter,
                    mods: rune::Mods::default(),
                },
                tx,
            );
        });
        assert!(handled);
        assert_eq!(rt.state.room, Room::Discord);
        assert!(!rt.state.palette_open);

        rt.update(|s, _| {
            s.palette_open = true;
            s.palette_query.text = "settings".into();
        });
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        rt.frame(4.0 / 60.0);
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label().is_some_and(|l| l.contains(", Settings"))),
            "palette rows with details must separate title and detail"
        );
    }
}
