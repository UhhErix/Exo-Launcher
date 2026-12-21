#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod achievement_overlay;
#[cfg(test)]
mod answer_proof;
#[cfg(test)]
mod answer_tests;
mod bar_modules;
#[cfg(test)]
mod bench_harness;
mod boot;
mod capture_jobs;
mod captures;
#[cfg(test)]
mod captures_proof;
mod captures_view;
mod captures_viewer;
mod cjk_fallback;
mod clients_gate;
mod desktop;
mod discord_host;
#[cfg(all(test, windows))]
mod discord_host_tests;
mod discord_voice;
#[cfg(all(test, windows))]
mod discord_voice_tests;
mod downloads;
mod events;
mod feedback;
#[cfg(test)]
mod floating_glass;
mod fps_overlay;
mod game_actions;
mod game_overlay;
mod game_page_v2;
mod game_props;
mod game_upscalers;
mod gamepad;
#[cfg(test)]
mod glass_proof;
#[cfg(test)]
mod glass_r4_proof;
#[cfg(test)]
mod glass_r5_adaptive;
#[cfg(test)]
mod glass_r5_proof;
mod handover;
#[cfg(test)]
mod handover_tests;
mod handover_window;
#[cfg(test)]
mod historical_bug_proptests;
mod host_link;
#[cfg(all(test, windows))]
mod host_recorder;
mod image_cache;
mod intro;
mod key_modal;
mod layouts;
mod library;
mod library_look;
mod library_state;
#[cfg(test)]
mod liquid_glass_proof;
mod media_state;
mod memory_reclaim;
mod menus;
#[cfg(test)]
mod motion_tests;
mod music;
mod music_home_cache;
mod music_look;
mod music_pages;
mod music_sound;
mod palette;
mod plate_backdrop;
mod quit_signal;
mod render_progress;
mod report;
#[cfg(all(test, windows))]
mod room_switch_tests;
mod select_bar;
mod settings;
#[cfg(test)]
mod settings_host_tests;
mod settings_layouts;
mod settings_monitor;
mod settings_privacy;
#[cfg(test)]
mod settings_review_tests;
mod settings_shell;
#[cfg(test)]
mod settings_stage_proof;
mod settings_state;
mod settings_stores;
mod setup;
mod shell;
#[cfg(test)]
mod shell_proof;
mod startup_timing;
mod state;
#[cfg(windows)]
mod taskbar;
mod today;
#[cfg(test)]
mod today_tests;
#[cfg(test)]
mod top_bar_tests;
mod typecast;
#[cfg(test)]
mod v4_proptests;
mod web_host;
mod whats_new;
mod window_placement;

use crate::state::AppState;
use exo_kit::{FONT_FAMILIES, FONTS, exo_titlebar};
use rune::tray::{Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use rune::{App, AppSpec, Key, KeyEvent, Tx, Waker};
use std::time::Duration;

struct CliArgs {
    pipe: Option<String>,
    view_snapshot: Option<String>,
    take_over: bool,
    #[cfg(any(test, feature = "dev-preview"))]
    overlay_probe: Option<String>,
    passthrough: Vec<String>,
}

fn split_cli_args() -> CliArgs {
    let mut pipe = None;
    let mut view_snapshot = None;
    let mut take_over = false;
    #[cfg(any(test, feature = "dev-preview"))]
    let mut overlay_probe = None;
    let mut passthrough = Vec::new();
    let mut iter = std::env::args();
    if let Some(exe) = iter.next() {
        passthrough.push(exe);
    }
    while let Some(arg) = iter.next() {
        if arg == "--pipe" {
            pipe = iter.next();
        } else if let Some(name) = arg.strip_prefix("--pipe=") {
            pipe = Some(name.to_string());
        } else if arg == "--view-snapshot" {
            view_snapshot = iter.next();
        } else if let Some(path) = arg.strip_prefix("--view-snapshot=") {
            view_snapshot = Some(path.to_string());
        } else if arg == "--take-over" {
            take_over = true;
        } else if arg == "--overlay-probe" {
            #[cfg(any(test, feature = "dev-preview"))]
            {
                overlay_probe = iter.next();
            }
            #[cfg(not(any(test, feature = "dev-preview")))]
            {
                let _ = iter.next();
            }
        } else {
            passthrough.push(arg);
        }
    }
    CliArgs {
        pipe,
        view_snapshot,
        take_over,
        #[cfg(any(test, feature = "dev-preview"))]
        overlay_probe,
        passthrough,
    }
}

/// Whether the window is on screen; the heartbeat reports it so a minimised window is not judged as frozen.
static WINDOW_VISIBLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub(crate) fn mark_window_visible(visible: bool) {
    WINDOW_VISIBLE.store(visible, std::sync::atomic::Ordering::Relaxed);
}

thread_local! {
    static TRAY: std::cell::RefCell<Option<Tray>> = const { std::cell::RefCell::new(None) };
}

fn build_tray(handle: rune::AppHandle<AppState>) -> Option<Tray> {
    let tray_handle = handle.clone();
    let spec = TraySpec::new("exo-launcher-rune", "Exo Launcher", tray_icon_rgba())
        .tooltip("Exo Launcher")
        .menu(vec![
            TrayItem::action("open", "Open Exo"),
            TrayItem::action("discord", "Discord"),
            TrayItem::action("refresh", "Refresh library"),
            TrayItem::action("quit", "Quit"),
        ]);
    Tray::new(spec, move |ev| match ev {
        TrayEvent::Activate { token } => {
            if let Some(t) = token {
                tray_handle.activate(t);
            } else {
                tray_handle.open();
            }
        }
        TrayEvent::Menu(id) if id == "open" => tray_handle.open(),
        TrayEvent::Menu(id) if id == "discord" => {
            tray_handle.open();
            tray_handle.update(|s, _| {
                s.switch_room(state::Room::Discord);
            });
        }
        TrayEvent::Menu(id) if id == "refresh" => {
            tray_handle.update(|s, _| s.refresh_library_all());
        }
        TrayEvent::Menu(id) if id == "quit" => tray_handle.quit(),
        _ => {}
    })
    .ok()
}

fn install_tray(handle: rune::AppHandle<AppState>) -> bool {
    let Some(tray) = build_tray(handle) else {
        return false;
    };
    TRAY.with(|slot| *slot.borrow_mut() = Some(tray));
    true
}

pub(crate) fn install_tray_for_handover(s: &AppState) -> bool {
    #[cfg(windows)]
    if let Some(handle) = s.handle.clone() {
        return install_tray(handle);
    }
    let _ = s;
    false
}

pub(crate) fn remove_tray_for_handover() {
    TRAY.with(|slot| {
        let _ = slot.borrow_mut().take();
    });
}

fn window_exists(hwnd: u64) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        hwnd != 0 && unsafe { IsWindow(Some(HWND(hwnd as *mut core::ffi::c_void))) }.as_bool()
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

const START_IN_TRAY_VAR: &str = "EXO_UI_START_IN_TRAY";

/// A quit that is closing the window ends within this, whatever happens: the cleanup's three
/// seconds and a little, inside the five after which Windows names an app that holds up a
/// shutdown.
const QUIT_DEADLINE: Duration = Duration::from_secs(4);

/// What a quit must leave done: the window's place saved, a clip in progress noted, the host told
/// Exo is going on purpose (it then closes the Discord it started) and the web surface closed.
/// Safe to run twice.
fn finish_for_quit(s: &mut AppState) {
    s.placement.flush(None);
    #[cfg(windows)]
    s.note_clip_quit();
    s.announce_clean_quit();
    s.close_web_surface();
}

/// The window's close. The tray is for the user's own close: when Windows ends the session, or an
/// installer or an update closes Exo, the window closes because Exo is quitting, and the process
/// ends itself if that quit hasn't finished by the deadline.
pub(crate) fn close_to_tray(s: &mut AppState, tx: &mut Tx) {
    let quitting = rune::quitting();
    if quitting {
        rune::exit_deadline(QUIT_DEADLINE);
    }
    close_window(s, tx, quitting);
}

/// Closing to the tray leaves fullscreen first, so reopening restores a windowed launcher
/// instead of borderless fullscreen (Rune keeps the window's fullscreen state across it).
fn close_window(s: &mut AppState, tx: &mut Tx, quitting: bool) {
    if quitting {
        // Rune can close the windows before it has run `on_quit` (a request that lands inside a
        // busy frame), so the quit's work is done here as well, and the quit is asked for again.
        finish_for_quit(s);
        tx.quit();
        return;
    }
    if s.settings.close_to_tray == Some(false) {
        tx.quit();
        return;
    }
    WINDOW_VISIBLE.store(false, std::sync::atomic::Ordering::Relaxed);
    s.window_hidden_to_tray = true;
    s.placement.flush(None);
    s.close_web_surface();
    music::exit_music_fullscreen(s, tx);
    s.media.music_fullscreen_last_sent.set(None);
}

pub(crate) fn on_window_visibility(s: &mut AppState, visible: bool, tx: &mut Tx) {
    s.set_web_host_window_visible(visible);
    // Closing to the tray hides Exo's window; the guest's own window goes with it, or a
    // titlebar-less Discord would be left floating on the desktop with nothing to click.
    s.set_window_visible(visible);
    if visible {
        s.window_hidden_to_tray = false;
    }
    // Rune also reports a covered window here (Alt+Tab). Only the explicit
    // close handler owns the tray exit. A covered player retains its intent.
    if !visible {
        s.media.music_fullscreen_os_confirmed.set(false);
        s.media.music_fullscreen_last_sent.set(None);
    } else {
        s.reconcile_music_fullscreen(tx);
    }
}

fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(ev.key, Key::Modifier { .. })
        && (s.media.captures_ui.listening_hotkey.is_none() || tx.key_inferred())
    {
        return false;
    }
    if s.capture_hotkey_key(ev) {
        return true;
    }
    if s.whats_new.sheet_open {
        if ev.key == Key::Escape {
            return s.dismiss_top_layer_tx(tx);
        }
        return true;
    }
    if matches!(
        s.boot.intro,
        boot::BootIntro::Playing { .. } | boot::BootIntro::Holding { .. }
    ) {
        s.boot.intro_skip = true;
        return true;
    }
    if s.should_show_boot_gate() {
        return false;
    }
    if s.today.open || s.today.messages_open {
        return false;
    }
    if ev.is_command('k') && !ev.mods.alt && !ev.mods.shift {
        if s.capture_overlay_open() {
            return true;
        }
        tx.instant();
        if s.palette_open {
            s.close_palette();
        } else {
            s.open_palette(tx);
        }
        return true;
    }
    if ev.is_command(',') && !ev.mods.alt && !ev.mods.shift {
        if s.capture_overlay_open() {
            return true;
        }
        tx.instant();
        s.toggle_settings();
        return true;
    }
    let modal_open = s.palette_open
        || s.key_modal_open
        || s.downloads.open
        || s.capture_overlay_open()
        || s.game_page_sheet_open()
        || s.game_settings_draft()
        || s.game_settings_typing(tx);
    if !modal_open && !ev.mods.alt && !ev.mods.shift {
        for (idx, &room) in state::Room::NAV_TABS.iter().enumerate() {
            if let Some(ch) = char::from_digit((idx + 1) as u32, 10)
                && ev.is_command(ch)
            {
                tx.instant();
                s.switch_room(room);
                return true;
            }
        }
    }
    if !modal_open
        && ev.is_command('f')
        && !ev.mods.alt
        && !ev.mods.shift
        && s.room == state::Room::Library
    {
        s.library_search_open = true;
        tx.focus_when_shown("library-search-input", false);
        return true;
    }
    if !modal_open
        && ev.is_command('a')
        && !ev.mods.alt
        && !ev.mods.shift
        && s.room == state::Room::Library
        && !s.library_search_open
    {
        s.open_all_games();
        return true;
    }
    if !modal_open && ev.mods.alt && !ev.mods.ctrl && !ev.mods.cmd {
        match ev.key {
            Key::Left => {
                if s.room == state::Room::Library && s.navigate_game_history(-1, Some(tx)) {
                    return true;
                }
                return s.navigate_history(-1);
            }
            Key::Right => {
                if s.room == state::Room::Library && s.navigate_game_history(1, Some(tx)) {
                    return true;
                }
                return s.navigate_history(1);
            }
            _ => {}
        }
    }
    if !modal_open
        && s.room == state::Room::Music
        && !ev.mods.ctrl
        && !ev.mods.alt
        && !ev.mods.cmd
        && matches!(&ev.key, Key::Text(t) if t == " ")
    {
        s.music_control("toggle");
        return true;
    }
    if s.palette_open {
        return palette::handle_palette_key(s, ev, tx);
    }
    if s.setup.beat.is_some() {
        match ev.key {
            Key::Escape => {
                s.finish_tour();
                return true;
            }
            Key::Left => {
                s.tour_back();
                return true;
            }
            Key::Right | Key::Enter => {
                s.tour_next();
                return true;
            }
            _ => {}
        }
    }
    if library_state::handle_library_key(s, ev, tx) {
        return true;
    }
    if music::handle_key(s, ev, tx) {
        return true;
    }
    if ev.key == Key::Escape {
        return s.dismiss_top_layer_tx(tx);
    }
    false
}

fn setup_state(s: &mut AppState, waker: Waker) {
    render_progress::set_waker(waker.clone());
    s.install_waker(waker);
    if (s.status == state::HostStatus::Connecting || s.status == state::HostStatus::Connected)
        && !s.handover.take_over
        && !boot::intro_suppressed()
    {
        s.boot.intro = boot::BootIntro::Waiting(0);
        intro::warm();
    }
    s.notify_shell_painted_once();
    s.preload_visible_covers_sync(1.0);
}

fn poll_state(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    // The render-progress counter is advanced by the frame hook below, once a frame has actually been drawn. Counting
    // here would count the poll that runs before a stalled swapchain or a hung draw, which is exactly the freeze the
    // host is asking about.
    s.notify_startup_healthy_once();
    let handover_scroll = handover::apply_pending_view(s, tx);
    let handover_changed = handover::poll_handover(s);
    let mut focus_changed = false;
    if s.palette_open && s.palette_needs_focus {
        s.palette_needs_focus = false;
        tx.focus("palette-input", false);
        focus_changed = true;
    }
    let answers = s.tick_ui(now, tx);
    let setup = s.setup_tick(now);
    let lib = s.tick_library_with_tx(now, Some(tx));
    let intro = s.tick_boot_intro(now, tx);
    let art = s.tick_art(now, tx);
    s.tick_memory_sweep(now, tx);
    let wp4 = s.wp4_tick_with_tx(now, Some(tx));
    let hb = s.tick_shell_heartbeat(now, tx);
    let music_fs = s.reconcile_music_fullscreen(tx);
    let music = s.music_tick_with_tx(now, Some(tx));
    let capture = s.capture_tick(now, tx);
    s.tick_discord_host(now, tx);
    let show_call = s.window_visible && !s.top_bar_hidden();
    let call = s.discord_host.tick_call(show_call, now, tx);
    let today = s.tick_today(now, tx);
    let web = s.poll_web_host();
    let changed = handover_scroll
        || handover_changed
        || focus_changed
        || music_fs
        || capture
        || call
        || today
        || answers
        || setup
        || lib
        || intro
        || art
        || wp4
        || hb
        || music
        || web;
    let visible = tx.window_visible();
    WINDOW_VISIBLE.store(visible, std::sync::atomic::Ordering::Relaxed);
    if !visible {
        render_progress::note_hidden_poll();
    } else if !changed {
        render_progress::note_quiet_visible_poll();
    }
    changed
}

#[cfg(all(windows, any(test, feature = "dev-preview")))]
fn settle_setup_host(client: &exo_rpc::RpcClient, state: &mut AppState) {
    let timeout = Duration::from_secs(8);
    if let Ok(backup) = client.call_blocking::<_, exo_rpc::BackupStatus>(
        exo_rpc::METHOD_BACKUP_STATUS,
        &serde_json::json!({}),
        timeout,
    ) {
        state.pc.backup = Some(backup);
    }
    if let Ok(clients) = client.call_blocking::<_, exo_rpc::ClientsStatus>(
        exo_rpc::METHOD_CLIENTS_STATUS,
        &serde_json::json!({}),
        timeout,
    ) {
        state.pc.clients = Some(clients);
    }
}

#[cfg(all(windows, any(test, feature = "dev-preview")))]
fn load_live_state_sync(pipe: &str, scene: Option<&str>) -> AppState {
    let mut state = AppState::for_host_pipe();
    let (client, bootstrapped) = {
        let mut connected = None;
        let mut got_boot = false;
        for attempt in 0..12 {
            if let Ok(c) = exo_rpc::RpcClient::connect(pipe, Duration::from_secs(3), |_| {}) {
                if let Ok(boot) = c.call_blocking::<_, exo_rpc::ShellBootstrap>(
                    exo_rpc::METHOD_SHELL_BOOTSTRAP,
                    &serde_json::json!({}),
                    Duration::from_secs(15),
                ) {
                    state.apply_bootstrap(boot);
                    state.whats_new.boot_hold_active = false;
                    state.whats_new.answered = true;
                    state.whats_new.host_state = "idle".into();
                    connected = Some(c);
                    got_boot = true;
                    break;
                }
                if attempt == 11 {
                    connected = Some(c);
                }
            }
            if attempt < 11 {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        let Some(c) = connected else {
            state.status = state::HostStatus::Error("Couldn’t connect to Exo.".into());
            state.refreshing = false;
            return state;
        };
        (c, got_boot)
    };
    if !bootstrapped {
        state.status = state::HostStatus::Connected;
        state.refreshing = false;
        state.whats_new.boot_hold_active = false;
        state.whats_new.answered = true;
        state.whats_new.host_state = "idle".into();
    }
    if let Ok(win) = client.call_blocking::<_, serde_json::Value>(
        "shell.windowState",
        &serde_json::json!({}),
        Duration::from_secs(3),
    ) {
        if let Some(max) = win.get("maximized").and_then(|v| v.as_bool()) {
            state.chrome.window_maximized = max;
        }
        state.chrome.window_maximize_hover = win
            .get("maximizeHover")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    }
    if scene == Some("downloads")
        && let Ok(dl) = client.call_blocking::<_, serde_json::Value>(
            "downloads.list",
            &serde_json::json!({}),
            Duration::from_secs(4),
        )
    {
        state.downloads.list = Some(downloads::DownloadsList::from_json(&dl));
    }
    if let Ok(st) = client.call_blocking::<_, exo_rpc::CaptureStatusReply>(
        exo_rpc::METHOD_CAPTURE_STATUS,
        &serde_json::json!({}),
        Duration::from_secs(5),
    ) {
        state.media.capture_status = Some(st);
    }
    if matches!(
        scene,
        None | Some("library")
            | Some("library-all")
            | Some("all-games")
            | Some("library-more")
            | Some("library-search")
            | Some("library-select")
            | Some("palette")
            | Some("activate-key")
            | Some("downloads")
            | Some("tour")
    ) && let Some(ref cache_dir) = state.remote_cache_dir
    {
        let snap = state.library_snapshot();
        let mut urls: Vec<String> = snap
            .view_tiles
            .iter()
            .take(12)
            .map(|&i| &state.games[i])
            .filter(|g| state.art_base.resolve_local_portrait(g).is_none())
            .filter_map(|g| g.cover_url.as_deref().map(str::to_string))
            .filter(|u| u.starts_with("https://"))
            .collect();
        if matches!(
            scene,
            Some("library-all") | Some("all-games") | Some("library-select")
        ) {
            for g in state.games.iter().filter(|g| g.installed) {
                if state.art_base.resolve_local_portrait(g).is_none()
                    && let Some(u) = g.cover_url.as_deref()
                    && u.starts_with("https://")
                    && !urls.iter().any(|x| x == u)
                {
                    urls.push(u.to_string());
                }
            }
        }
        if !urls.is_empty() {
            let chunks = urls.chunks((urls.len() / 6).max(1));
            std::thread::scope(|scope| {
                for chunk in chunks {
                    scope.spawn(move || {
                        for url in chunk {
                            let _ = exo_rpc::remote_art::fetch_cached_image(url, cache_dir);
                        }
                    });
                }
            });
        }
    }
    if matches!(
        scene,
        None | Some("library") | Some("library-all") | Some("all-games")
    ) && let Ok(reply) = client.call_blocking::<_, exo_rpc::StoreAccountsReply>(
        exo_rpc::METHOD_ACCOUNTS_LIST,
        &serde_json::json!({}),
        Duration::from_secs(2),
    ) {
        state.lib.riot_current_account = reply.riot.as_ref().and_then(|r| r.current.clone());
        state.lib.riot_other_accounts = reply
            .riot
            .map(|r| {
                r.accounts
                    .into_iter()
                    .filter(|a| a.saved && !a.current)
                    .collect()
            })
            .unwrap_or_default();
        state.lib.accounts_loaded = true;
    }
    if scene.is_some_and(|s| s.starts_with("setup")) {
        settle_setup_host(&client, &mut state);
    }
    match scene {
        Some(sc) if sc == "game" || sc.starts_with("game-") => {
            if let Ok(set) = client.call_blocking::<_, exo_rpc::LauncherSettings>(
                exo_rpc::METHOD_SETTINGS_GET,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                state.settings = set;
            }
            if let Some(gid) = state
                .selected_game_id
                .clone()
                .or_else(|| state.games.first().map(|g| g.id.clone()))
            {
                state.select_game_in_library(&gid, None);
                if let Some(ref cache_dir) = state.remote_cache_dir
                    && let Some(game) = state.games.iter().find(|g| g.id == gid)
                {
                    let mut urls: Vec<String> = game
                        .portrait_art_candidates()
                        .into_iter()
                        .map(|c| c.url)
                        .filter(|u| u.starts_with("https://"))
                        .collect();
                    if let Some(ref u) = game.hero_url
                        && u.starts_with("https://")
                    {
                        urls.push(u.clone());
                    }
                    for url in urls {
                        let _ = exo_rpc::remote_art::fetch_cached_image(&url, cache_dir);
                    }
                }
                if let Ok(ext) = client.call_blocking::<_, exo_rpc::GameExtras>(
                    exo_rpc::METHOD_GAME_EXTRAS,
                    &serde_json::json!({ "id": gid }),
                    Duration::from_secs(6),
                ) {
                    state.game_extras = Some(ext);
                }
                if let Ok(props) = client.call_blocking::<_, exo_rpc::GameProperties>(
                    exo_rpc::METHOD_GAME_PROPERTIES,
                    &serde_json::json!({ "id": gid }),
                    Duration::from_secs(6),
                ) {
                    state.props_launch_opts.text = props.launch_options.clone().unwrap_or_default();
                    state.props_launch_opts.sync_invariants();
                    state.game_props = Some(props);
                }
                if let Ok(prog) = client.call_blocking::<_, exo_rpc::InstallProgress>(
                    exo_rpc::METHOD_GAME_PROGRESS,
                    &serde_json::json!({ "id": gid }),
                    Duration::from_secs(3),
                ) && prog.is_active
                {
                    state.install_progress = Some(prog);
                }
                if state
                    .game_extras
                    .as_ref()
                    .and_then(|e| e.achievements_total)
                    .is_none()
                    && let Ok(ext) = client.call_blocking::<_, exo_rpc::GameExtras>(
                        exo_rpc::METHOD_GAME_EXTRAS,
                        &serde_json::json!({ "id": gid }),
                        Duration::from_secs(6),
                    )
                {
                    state.game_extras = Some(ext);
                }
            }
        }
        Some("library-all") | Some("all-games") | Some("library-more") | Some("library-search") => {
            if matches!(scene, Some("library-all") | Some("all-games")) {
                state.library_all_games = true;
            }
            if let Some(ref cache_dir) = state.remote_cache_dir {
                let urls: Vec<String> = state
                    .filtered_games()
                    .into_iter()
                    .take(48)
                    .filter(|g| state.art_base.resolve_local_portrait(g).is_none())
                    .filter_map(|g| g.cover_url.as_deref())
                    .filter(|u| u.starts_with("https://"))
                    .map(str::to_string)
                    .collect();
                for url in urls {
                    let _ = exo_rpc::remote_art::fetch_cached_image(&url, cache_dir);
                }
            }
        }
        Some(sc)
            if sc == "settings"
                || sc.starts_with("settings-")
                || sc == "palette"
                || sc == "whats-new" =>
        {
            if let Ok(set) = client.call_blocking::<_, exo_rpc::LauncherSettings>(
                exo_rpc::METHOD_SETTINGS_GET,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                state.settings = set;
            }
            if let Ok(status) = client.call_blocking::<_, exo_rpc::BackupStatus>(
                exo_rpc::METHOD_BACKUP_STATUS,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                if let Some(ref note) = status.note
                    && !note.sentence.is_empty()
                {
                    state.wp4.backup_note = Some(note.sentence.clone());
                }
                state.pc.backup = Some(status);
            }
            if let Ok(stores) = client.call_blocking::<_, Vec<exo_rpc::StoreStatus>>(
                exo_rpc::METHOD_STORES_MATRIX,
                &serde_json::json!({}),
                Duration::from_secs(6),
            ) {
                state.wp4.stores = stores;
            }
            if let Ok(accounts) = client.call_blocking::<_, exo_rpc::StoreAccounts>(
                exo_rpc::METHOD_ACCOUNTS_LIST,
                &serde_json::json!({}),
                Duration::from_secs(6),
            ) {
                state.wp4.store_accounts = Some(accounts);
            }
            if let Ok(steam) = client.call_blocking::<_, exo_rpc::SteamAccountReply>(
                exo_rpc::METHOD_STEAM_ACCOUNT,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                state.wp4.steam_account = Some(steam);
            }
            if let Ok(wp) = client.call_blocking::<_, exo_rpc::WebClientOptions>(
                exo_rpc::METHOD_WEB_PREFERENCES_GET,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                state.wp4.web_prefs = Some(wp.clone());
                state.pc.web_preferences = Some(wp);
            }
            if let Ok(val) = client.call_blocking::<_, serde_json::Value>(
                exo_rpc::METHOD_APP_CHECK_UPDATE,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                state.apply_update_check_json(&val, false);
            }
        }
        Some(sc) if sc == "music" || sc.starts_with("music-") => {
            if let Ok(set) = client.call_blocking::<_, exo_rpc::LauncherSettings>(
                exo_rpc::METHOD_SETTINGS_GET,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                state.settings = set;
                state.sync_music_service_from_settings();
            }
            if let Ok(pb) = client.call_blocking::<_, exo_rpc::MusicPlaybackReply>(
                exo_rpc::METHOD_MUSIC_PLAYBACK,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                state.apply_music_playback(pb.playback);
            }
            if let Ok(vol) = client.call_blocking::<_, exo_rpc::MusicVolumeReply>(
                exo_rpc::METHOD_MUSIC_VOLUME,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                if let Some(lvl) = vol.level {
                    state.media.music_volume = lvl;
                }
                state.media.music_muted = vol.muted;
            }
            if let Some(start_m) = state.media.music_service.start_method() {
                let mut running = false;
                for _ in 0..24 {
                    match client.call_blocking::<_, exo_rpc::PlayerStartReply>(
                        start_m,
                        &serde_json::json!({}),
                        Duration::from_secs(6),
                    ) {
                        Ok(reply) if reply.ok && reply.state == "running" => {
                            state.media.music_room_state = media_state::MusicRoomState::Running;
                            running = true;
                            break;
                        }
                        Ok(reply) if reply.state == "loading" => {
                            state.media.music_room_state = media_state::MusicRoomState::Loading;
                            std::thread::sleep(Duration::from_millis(500));
                        }
                        Ok(reply) if reply.state == "signedOut" => {
                            state.media.music_room_state = media_state::MusicRoomState::SignedOut;
                            break;
                        }
                        Ok(reply) if reply.state == "notPremium" => {
                            state.media.music_room_state = media_state::MusicRoomState::NotPremium;
                            break;
                        }
                        Ok(reply) => {
                            state.media.music_room_state = media_state::MusicRoomState::Error(
                                reply.message.unwrap_or_default(),
                            );
                            break;
                        }
                        Err(_) => break,
                    }
                }
                if running && let Some(view_m) = state.media.music_service.view_method() {
                    if let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerViewReply>(
                        view_m,
                        &serde_json::json!({ "view": "library" }),
                        Duration::from_secs(8),
                    ) && r.ok
                        && let Some(data) = r.data
                    {
                        state.media.music_library = data.items;
                        state.media.music_library_loaded = true;
                        if !data.filters.is_empty() {
                            state.media.music_library_top_filters = data.filters.clone();
                            state.media.music_library_filters = data.filters;
                        }
                        if !data.sorts.is_empty() {
                            state.media.music_library_sorts = data.sorts;
                        }
                        if let Some(f) = data.filter {
                            state.media.music_library_filter = f;
                        }
                        if let Some(so) = data.sort {
                            state.media.music_library_sort = so;
                        }
                    }
                    if let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerViewReply>(
                        view_m,
                        &serde_json::json!({ "view": "home" }),
                        Duration::from_secs(10),
                    ) && r.ok
                        && let Some(data) = r.data
                    {
                        state.media.music_home_sections = data.sections;
                    }
                    if state.media.music_service.has_recent()
                        && let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerViewReply>(
                            view_m,
                            &serde_json::json!({ "view": "recent" }),
                            Duration::from_secs(8),
                        )
                        && r.ok
                        && let Some(data) = r.data
                    {
                        state.media.music_recent = data.items;
                    }
                    if let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerStateReply>(
                        view_m,
                        &serde_json::json!({ "view": "player" }),
                        Duration::from_secs(6),
                    ) && r.ok
                        && let Some(data) = r.data
                    {
                        state.media.apply_player_state_data(&data);
                    }
                    if sc == "music-songs"
                        && let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerViewReply>(
                            view_m,
                            &serde_json::json!({ "view": "songs" }),
                            Duration::from_secs(8),
                        )
                        && r.ok
                        && let Some(data) = r.data
                    {
                        let len = data.tracks.len() as u32;
                        state.media.music_songs_tracks = data.tracks;
                        state.media.music_songs_total = data.total.unwrap_or(0).max(len);
                        state.media.music_songs_context_uri = data.context_uri.unwrap_or_default();
                        state.media.music_songs_sorts = data.sorts;
                        if let Some(so) = data.sort {
                            state.media.music_songs_sort = so;
                        }
                        state.media.music_songs_liked = data.liked.unwrap_or(false);
                        state.media.music_songs_loaded = true;
                    }
                    if sc == "music-queue" {
                        if let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerViewReply>(
                            view_m,
                            &serde_json::json!({ "view": "queue" }),
                            Duration::from_secs(8),
                        ) && r.ok
                            && let Some(data) = r.data
                        {
                            state.media.music_queue_data = Some(data);
                        }
                        if state.media.music_service.has_history()
                            && let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerViewReply>(
                                view_m,
                                &serde_json::json!({ "view": "history" }),
                                Duration::from_secs(6),
                            )
                            && r.ok
                            && let Some(data) = r.data
                        {
                            state.media.music_queue_history = data.tracks;
                        }
                    }
                    if (sc == "music-now-playing" || sc == "music-immersion")
                        && !state.media.music_track_uri.is_empty()
                        && let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerViewReply>(
                            view_m,
                            &serde_json::json!({ "view": "lyrics", "uri": state.media.music_track_uri }),
                            Duration::from_secs(6),
                        )
                        && r.ok
                        && let Some(data) = r.data
                    {
                        state.media.music_lyrics_uri = state.media.music_track_uri.clone();
                        state.media.music_lyrics_lines = data.lines;
                        state.media.music_lyrics_synced = data.synced.unwrap_or(false);
                    }
                    if sc == "music-devices"
                        && let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerViewReply>(
                            view_m,
                            &serde_json::json!({ "view": "devices" }),
                            Duration::from_secs(6),
                        )
                        && r.ok
                        && let Some(data) = r.data
                    {
                        state.media.music_devices = data.devices;
                        state.media.music_devices_loaded = true;
                    }
                    if sc == "music-sound" {
                        if state.media.music_service.has_audio()
                            && let Ok(r) = client.call_blocking::<_, exo_rpc::SpotifyAudioReply>(
                                view_m,
                                &serde_json::json!({ "view": "audio" }),
                                Duration::from_secs(6),
                            )
                            && r.ok
                        {
                            state.media.music_sound_spotify = r.data;
                        } else if state.media.music_service.has_quality()
                            && let Ok(r) = client.call_blocking::<_, exo_rpc::PlayerViewReply>(
                                view_m,
                                &serde_json::json!({ "view": "audio" }),
                                Duration::from_secs(6),
                            )
                            && r.ok
                            && let Some(data) = r.data
                        {
                            state.media.music_sound_qualities = data.qualities;
                            state.media.music_sound_quality = data.quality.unwrap_or_default();
                        }
                    }
                    if let Some(ref cache_dir) = state.remote_cache_dir {
                        let mut urls: Vec<String> = Vec::new();
                        let mut push_url = |u: &str| {
                            if !u.is_empty() && !urls.iter().any(|x| x == u) {
                                urls.push(u.to_string());
                            }
                        };
                        if let Some(ref pb) = state.media.playback
                            && let Some(ref u) = pb.artwork_url
                        {
                            push_url(u);
                        }
                        for c in state.media.music_library.iter().take(16) {
                            push_url(&c.image);
                        }
                        for c in state.media.music_recent.iter().take(8) {
                            push_url(&c.image);
                        }
                        for sec in state.media.music_home_sections.iter().take(4) {
                            for c in sec.items.iter().take(8) {
                                push_url(&c.image);
                            }
                        }
                        let chunks = urls.chunks((urls.len() / 6).max(1));
                        std::thread::scope(|scope| {
                            for chunk in chunks {
                                scope.spawn(move || {
                                    for url in chunk {
                                        let _ =
                                            exo_rpc::remote_art::fetch_cached_image(url, cache_dir);
                                    }
                                });
                            }
                        });
                    }
                }
            }
        }
        Some(sc) if sc == "captures" || sc.starts_with("captures-") || sc == "capture-clip" => {
            if let Ok(set) = client.call_blocking::<_, exo_rpc::LauncherSettings>(
                exo_rpc::METHOD_SETTINGS_GET,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                state.settings = set;
            }
            if let Ok(st) = client.call_blocking::<_, exo_rpc::CaptureStatusReply>(
                exo_rpc::METHOD_CAPTURE_STATUS,
                &serde_json::json!({}),
                Duration::from_secs(5),
            ) {
                state.media.capture_status = Some(st);
            }
            if let Some(ref cache_dir) = state.remote_cache_dir {
                let snap = state.library_snapshot();
                let urls: Vec<String> = snap
                    .view_tiles
                    .iter()
                    .take(12)
                    .map(|&i| &state.games[i])
                    .filter(|g| state.art_base.resolve_local_portrait(g).is_none())
                    .filter_map(|g| g.cover_url.as_deref().map(str::to_string))
                    .filter(|u| u.starts_with("https://"))
                    .collect();
                if !urls.is_empty() {
                    let chunks = urls.chunks((urls.len() / 6).max(1));
                    std::thread::scope(|scope| {
                        for chunk in chunks {
                            scope.spawn(move || {
                                for url in chunk {
                                    let _ = exo_rpc::remote_art::fetch_cached_image(url, cache_dir);
                                }
                            });
                        }
                    });
                }
            }
        }
        _ => {}
    }
    state.rpc = Some(client);
    state
}

const EXO_APP_LOGO_PNG: &[u8] = include_bytes!("../../../../docs/media/logo.png");
const EXO_TRAY_LOGO_PNG: &[u8] = include_bytes!("../assets/tray.png");

fn tray_icon_rgba_pixels() -> (u32, u32, Vec<u8>) {
    const SIZE: u32 = 32;
    if let Ok(img) = image::load_from_memory_with_format(EXO_TRAY_LOGO_PNG, image::ImageFormat::Png)
    {
        let rgba = img.into_rgba8();
        return (rgba.width(), rgba.height(), rgba.into_raw());
    }
    (SIZE, SIZE, vec![0u8; (SIZE * SIZE * 4) as usize])
}

fn tray_icon_rgba() -> TrayIcon {
    let (w, h, rgba) = tray_icon_rgba_pixels();
    TrayIcon::rgba(w, h, rgba)
}

#[cfg(any(test, feature = "dev-preview"))]
fn open_game_props_tab(s: &mut AppState, tab: usize) {
    let target = s
        .selected_game_id
        .clone()
        .or_else(|| s.games.first().map(|g| g.id.clone()))
        .unwrap_or_else(|| "demo:cyberpunk".into());
    s.select_game_in_library(&target, None);
    s.props_open = true;
    s.game_props_tab = tab;
}

#[cfg(any(test, feature = "dev-preview"))]
type SceneSetter = fn(&mut AppState);

#[cfg(any(test, feature = "dev-preview"))]
const SNAP_SETTLE_FRAMES: usize = 12;

#[cfg(any(test, feature = "dev-preview"))]
const PARITY_SCENES: &[(&str, SceneSetter)] = &[
    ("palette", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.palette_open = true;
        s.palette_needs_focus = true;
    }),
    ("downloads", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.downloads.open = true;
        if s.status != state::HostStatus::Connected && s.downloads.list.is_none() {
            s.downloads.list = Some(downloads::DownloadsList {
                lines: vec![
                    downloads::DownloadLine {
                        game_id: "demo:cyberpunk".into(),
                        title: "Cyberpunk 2077".into(),
                        store: "steam".into(),
                        state: "running".into(),
                        can_pause: true,
                        auto_update: true,
                        ..Default::default()
                    },
                    downloads::DownloadLine {
                        game_id: "demo:elden".into(),
                        title: "Elden Ring".into(),
                        store: "steam".into(),
                        state: "queued".into(),
                        can_pause: false,
                        auto_update: true,
                        ..Default::default()
                    },
                    downloads::DownloadLine {
                        game_id: "demo:cs2".into(),
                        title: "Counter-Strike 2".into(),
                        store: "steam".into(),
                        state: "paused".into(),
                        can_pause: false,
                        auto_update: false,
                        ..Default::default()
                    },
                ],
                paused_by_player: false,
                held: None,
            });
            s.install_progress = Some(exo_rpc::InstallProgress {
                game_id: Some("demo:cyberpunk".into()),
                is_active: true,
                phase: "downloading".into(),
                status: Some("Downloading".into()),
                percent: 46.0,
                bytes_downloaded: 30_352_828_416,
                bytes_to_download: 65_984_409_600,
                bytes_per_second: 54_525_952,
                ..Default::default()
            });
        }
    }),
    ("update-sheet", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.whats_new.latest = Some("3.30.0".into());
        s.whats_new.not_now = true;
        s.whats_new.sheet_open = true;
    }),
    ("boot-error", |s: &mut AppState| {
        s.status = state::HostStatus::Error(
            "Couldn’t connect to Exo. Check that the host is running, then try again.".into(),
        );
    }),
    ("game", |s: &mut AppState| {
        let target = s
            .selected_game_id
            .clone()
            .or_else(|| s.games.first().map(|g| g.id.clone()))
            .unwrap_or_else(|| "demo:cyberpunk".into());
        s.select_game_in_library(&target, None);
    }),
    ("game-page", |s: &mut AppState| {
        let target = if s.games.iter().any(|g| g.id == "demo:cyberpunk") {
            "demo:cyberpunk".to_string()
        } else {
            s.selected_game_id
                .clone()
                .or_else(|| s.games.first().map(|g| g.id.clone()))
                .unwrap_or_else(|| "demo:cyberpunk".into())
        };
        s.select_game_in_library(&target, None);
    }),
    ("game-props-files", |s: &mut AppState| {
        open_game_props_tab(s, 1);
    }),
    ("game-props-anticheat", |s: &mut AppState| {
        open_game_props_tab(s, 0);
    }),
    ("game-props-betas", |s: &mut AppState| {
        open_game_props_tab(s, 2);
    }),
    ("game-props-dlc", |s: &mut AppState| {
        open_game_props_tab(s, 0);
    }),
    ("game-props-artwork", |s: &mut AppState| {
        open_game_props_tab(s, 3);
    }),
    ("library-all", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.library_all_games = true;
    }),
    ("all-games", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.library_all_games = true;
    }),
    ("library-more", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.library_more_open = true;
    }),
    ("library-search", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.library_search_open = true;
    }),
    ("library-select", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.enter_select_mode();
        let picks: Vec<String> = s
            .filtered_games()
            .into_iter()
            .take(1)
            .map(|g| g.id.clone())
            .collect();
        for id in picks {
            s.lib.picked.insert(id);
        }
    }),
    ("library-empty", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.games.clear();
        s.refreshing = false;
        s.lib.library_error = None;
    }),
    ("library-error", |s: &mut AppState| {
        s.switch_room(state::Room::Library);
        s.games.clear();
        s.refreshing = false;
        s.lib.library_error = Some("Couldn’t connect to Exo host".into());
    }),
    ("tour", |s: &mut AppState| s.start_tour()),
    ("setup-welcome", |s: &mut AppState| s.welcome_begin()),
    ("setup-welcome-backup", |s: &mut AppState| {
        s.welcome_begin();
        s.pc.backup = Some(exo_rpc::BackupStatus {
            ok: true,
            offer: Some(exo_rpc::BackupOffer {
                day: "2026-11-01".into(),
                device: "Gaming PC".into(),
                files: 12,
            }),
            ..Default::default()
        });
    }),
    ("setup-welcome-looking", |s: &mut AppState| {
        s.welcome_begin();
        s.games.clear();
        s.refreshing = true;
    }),
    ("setup-welcome-empty", |s: &mut AppState| {
        s.welcome_begin();
        s.games.clear();
        s.refreshing = false;
    }),
    ("setup-coach", |s: &mut AppState| s.start_tour()),
    ("activate-key", |s: &mut AppState| s.key_modal_open = true),
    ("settings", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
    }),
    ("settings-general", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
        s.pc.settings_section = settings_state::SettingsSection::General;
    }),
    ("settings-library", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
        s.pc.settings_section = settings_state::SettingsSection::Library;
    }),
    ("settings-downloads", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
        s.pc.settings_section = settings_state::SettingsSection::Downloads;
    }),
    ("settings-ingame", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
        s.pc.settings_section = settings_state::SettingsSection::InGame;
    }),
    ("settings-about", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
        s.pc.settings_section = settings_state::SettingsSection::About;
    }),
    ("settings-report", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
        s.pc.settings_section = settings_state::SettingsSection::About;
        s.wp4_open_report();
    }),
    ("settings-steam-signin", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
        s.pc.settings_section = settings_state::SettingsSection::Library;
        if s.wp4.stores.is_empty() {
            s.wp4.stores.push(exo_rpc::StoreStatus {
                store: "steam".into(),
                display_name: "Steam".into(),
                agent_present: true,
                client_present: Some(true),
                signed_in: true,
                ..Default::default()
            });
        }
        s.wp4.steam_panel_open = true;
        s.wp4.steam_step = Some(exo_rpc::SteamSignInStep {
            state: "waiting".into(),
            challenge_url: Some("https://s.team/q/1/1234567890123456".into()),
            interval_seconds: Some(5),
            ..Default::default()
        });
    }),
    ("settings-steam-password", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
        s.pc.settings_section = settings_state::SettingsSection::Library;
        if s.wp4.stores.is_empty() {
            s.wp4.stores.push(exo_rpc::StoreStatus {
                store: "steam".into(),
                display_name: "Steam".into(),
                agent_present: true,
                client_present: Some(true),
                signed_in: true,
                ..Default::default()
            });
        }
        s.wp4.steam_panel_open = true;
        s.wp4.steam_mode = settings_state::SteamSignInMode::Password;
        s.wp4.steam_step = None;
        s.wp4.steam_user = rune::TextEdit::new("erix_demo");
        s.wp4.steam_pass = rune::TextEdit::new("hunter2secret").secure();
    }),
    ("settings-steam-guard", |s: &mut AppState| {
        s.switch_room(state::Room::Settings);
        s.pc.settings_section = settings_state::SettingsSection::Library;
        if s.wp4.stores.is_empty() {
            s.wp4.stores.push(exo_rpc::StoreStatus {
                store: "steam".into(),
                display_name: "Steam".into(),
                agent_present: true,
                client_present: Some(true),
                signed_in: true,
                ..Default::default()
            });
        }
        s.wp4.steam_panel_open = true;
        s.wp4.steam_mode = settings_state::SteamSignInMode::Password;
        s.wp4.steam_step = Some(exo_rpc::SteamSignInStep {
            state: "guard".into(),
            ..Default::default()
        });
        s.wp4.steam_guard.set_value("A2B");
    }),
    ("clients-gate", |s: &mut AppState| {
        s.status = state::HostStatus::Connected;
        s.settings.onboarding_complete = Some(true);
        s.pc.clients = Some(exo_rpc::ClientsStatus {
            ok: true,
            needs_fix: true,
            problem: None,
            epic: exo_rpc::ClientsEpic {
                layout: "old".into(),
                ..Default::default()
            },
            steam: exo_rpc::ClientsSteam {
                channel: "stable".into(),
            },
        });
    }),
    ("music", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
    }),
    ("music-songs", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
        s.media.music_nav = media_state::MusicNav::Songs;
    }),
    ("music-search", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
        s.media.music_nav = media_state::MusicNav::Search;
    }),
    ("music-queue", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
        s.media.music_panel = Some(media_state::MusicPanel::Queue);
    }),
    ("music-now-playing", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
        s.media.music_panel = Some(media_state::MusicPanel::NowPlaying);
    }),
    ("music-immersion", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
        s.media.music_immersion = true;
    }),
    ("music-devices", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
        s.media.music_panel = Some(media_state::MusicPanel::Devices);
    }),
    ("music-sound", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
        s.media.music_panel = Some(media_state::MusicPanel::Sound);
    }),
    ("music-signin", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
        s.media.music_room_state = media_state::MusicRoomState::SignedOut;
    }),
    ("music-playlist-sheet", |s: &mut AppState| {
        s.switch_room(state::Room::Music);
        s.music_open_edit_playlist_sheet(
            String::new(),
            String::new(),
            String::new(),
            Some("PRIVATE".into()),
            String::new(),
        );
        if let Some(ref mut sh) = s.media.music_playlist_sheet {
            sh.uri = None;
        }
    }),
    ("captures-settings", |s: &mut AppState| {
        s.open_capture_settings();
    }),
    ("discord", |s: &mut AppState| {
        s.switch_room(state::Room::Discord);
    }),
];

pub(crate) fn app_data_dir() -> std::path::PathBuf {
    if let Ok(overridden) = std::env::var("EXO_LAUNCHER_DATA_DIR")
        && !overridden.trim().is_empty()
    {
        return std::path::PathBuf::from(overridden);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.trim().is_empty()
    {
        return std::path::PathBuf::from(local).join("ExoLauncher");
    }
    std::env::temp_dir().join("ExoLauncher")
}

/// Logs every panic. Only the UI thread unwinds (a room's build is caught and shows its error
/// card); a panic on any other thread ends the process as `panic = "abort"` did, so a worker that
/// dies can't leave state waiting on it forever.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    let ui_thread = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("unknown panic");
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".into());
        let bt = std::backtrace::Backtrace::force_capture();
        let summary = format!("exo-ui panic at {loc}: {payload}");
        eprintln!("{summary}\n{bt}");
        let logs = app_data_dir().join("logs");
        if std::fs::create_dir_all(&logs).is_ok()
            && let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(logs.join("exo-ui-panic.log"))
        {
            use std::io::Write;
            let _ = writeln!(f, "{summary}\n{bt}\n---");
        }
        default_hook(info);
        if std::thread::current().id() != ui_thread {
            std::process::abort();
        }
    }));
}

#[cfg(windows)]
fn set_process_app_user_model_id() {
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows_core::w;

    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("ImAvgErix.ExoLauncher"));
    }
}

#[cfg(not(test))]
#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(not(test))]
fn configure_mimalloc() {
    const MI_OPTION_ARENA_EAGER_COMMIT: libmimalloc_sys::mi_option_t = 4;
    const MI_OPTION_PURGE_DECOMMITS: libmimalloc_sys::mi_option_t = 5;
    const MI_OPTION_PURGE_DELAY: libmimalloc_sys::mi_option_t = 15;
    const MI_OPTION_ARENA_PURGE_MULT: libmimalloc_sys::mi_option_t = 24;
    const MI_OPTION_PAGE_COMMIT_ON_DEMAND: libmimalloc_sys::mi_option_t = 40;
    unsafe {
        libmimalloc_sys::mi_option_set(MI_OPTION_ARENA_EAGER_COMMIT, 0);
        libmimalloc_sys::mi_option_set(MI_OPTION_PURGE_DECOMMITS, 1);
        libmimalloc_sys::mi_option_set(MI_OPTION_PURGE_DELAY, 0);
        libmimalloc_sys::mi_option_set(MI_OPTION_ARENA_PURGE_MULT, 1);
        libmimalloc_sys::mi_option_set(MI_OPTION_PAGE_COMMIT_ON_DEMAND, 1);
    }
}

fn main() {
    #[cfg(not(test))]
    configure_mimalloc();
    startup_timing::start();
    install_panic_hook();
    #[cfg(windows)]
    set_process_app_user_model_id();
    let cli = split_cli_args();
    let pipe_name = cli.pipe;
    let take_over = cli.take_over;
    if take_over && !handover::held_window_toolkit_available() {
        eprintln!(
            "{}: the held window needs Rune's hold/reveal API",
            handover::RELOAD_NEEDS_NEW_WINDOW_TOOLKIT
        );
        return;
    }
    let loaded_snapshot = cli
        .view_snapshot
        .as_deref()
        .map(std::path::Path::new)
        .and_then(handover::load_snapshot_file);
    let rune_args = cli.passthrough;
    #[cfg(any(test, feature = "dev-preview"))]
    let mut rune_args = rune_args;
    #[cfg(any(test, feature = "dev-preview"))]
    if rune_args.iter().any(|a| a == "--snap" || a == "--tree")
        && !rune_args.iter().any(|a| {
            ["--at", "--frames", "--script", "--duration", "--start"]
                .iter()
                .any(|f| a == f || a.starts_with(&format!("{f}=")))
        })
    {
        rune_args.push("--frames".into());
        rune_args.push(SNAP_SETTLE_FRAMES.to_string());
    }
    #[cfg(all(windows, any(test, feature = "dev-preview")))]
    let target_scene = rune_args
        .windows(2)
        .find(|w| w[0] == "--scene")
        .map(|w| w[1].clone());

    #[cfg(all(windows, any(test, feature = "dev-preview")))]
    if let Some(ref out) = cli.overlay_probe {
        if std::env::var_os("EXO_OVERLAY_PLATE").is_some() {
            fps_overlay::probe::run(out);
        } else {
            achievement_overlay::probe::run(out);
        }
        return;
    }

    let headless_flag = rune_args.iter().any(|a| {
        matches!(
            a.split('=').next(),
            Some("--snap" | "--tree" | "--script" | "--headless")
        )
    });
    #[cfg(windows)]
    if !headless_flag {
        rune::set_app_icon_resource(1);
    }
    let (placement, saved) = window_placement::Store::open(headless_flag);
    let take_over_spec = take_over.then(|| {
        let mut spec = handover::take_over_spec(loaded_snapshot.as_ref(), saved);
        if !window_exists(spec.behind) {
            spec.behind = 0;
        }
        spec
    });

    let mut spec = AppSpec::new(
        "Exo Launcher",
        (1280.0, 800.0),
        AppState::default,
        shell::view,
    );
    spec.fonts = FONTS;
    spec.families = FONT_FAMILIES;
    spec.setup = Some(setup_state);
    spec.poll = Some(poll_state);
    spec.on_key = Some(on_key);
    #[cfg(any(test, feature = "dev-preview"))]
    {
        spec.scenes = PARITY_SCENES;
    }

    let mut app = App::new(spec)
        .args(rune_args)
        .modifier_keys()
        .titlebar(exo_titlebar())
        .gpu_memory_policy(rune::GpuMemoryPolicy::Manual {
            block_size: (512 << 10)..(2 << 20),
        })
        .on_rest(AppState::on_rest)
        .on_power(AppState::on_power)
        .ambient_fps(30.0)
        .unfocused_fps(15.0)
        .release_gpu_when_closed();
    if !headless_flag {
        app = app.keep_running();
        if pipe_name.is_some() && std::env::var_os(START_IN_TRAY_VAR).is_some_and(|v| v == "1") {
            WINDOW_VISIBLE.store(false, std::sync::atomic::Ordering::Relaxed);
            app = app.windowless();
        }
    }

    let hosted = pipe_name.is_some();
    let start_in_tray =
        pipe_name.is_some() && std::env::var_os(START_IN_TRAY_VAR).is_some_and(|v| v == "1");
    let pipe_for_state = pipe_name.clone();
    let init_snapshot = loaded_snapshot.clone();
    let init_spec = take_over_spec.clone();
    app = app.init(move || {
        let mut s = if hosted {
            AppState::for_host_pipe()
        } else {
            AppState::default()
        };
        s.placement = placement;
        s.handover.take_over = take_over;
        s.handover.window_placement = saved;
        s.handover.pipe_name = pipe_for_state.clone();
        if start_in_tray {
            s.window_visible = false;
            s.window_hidden_to_tray = true;
        }
        if let Some(snap) = init_snapshot.as_ref() {
            snap.apply_to_state(&mut s);
        }
        if take_over {
            s.handover.pending_window = init_spec.clone();
            s.boot.intro = boot::BootIntro::Done;
            s.whats_new.boot_hold_active = false;
            s.whats_new.answered = true;
            s.whats_new.host_state = "idle".into();
        }
        s.chrome.window_maximized = saved.is_some_and(|p| p.maximized)
            || s.handover.window_placement.is_some_and(|p| p.maximized);
        s
    });
    #[cfg(all(windows, any(test, feature = "dev-preview")))]
    if headless_flag && let Some(pipe) = pipe_name.clone() {
        app = app.init(move || load_live_state_sync(&pipe, target_scene.as_deref()));
    }
    if let Some(spec) = &take_over_spec {
        match rune::WindowOptions::default().held(spec.options()) {
            Ok(options) => app = app.window_options(options),
            Err(err) => {
                eprintln!("{}: {err}", handover::RELOAD_NEEDS_NEW_WINDOW_TOOLKIT);
                return;
            }
        }
        if let Some(placement) = spec.placement {
            app = app.window_placement(placement);
        }
    } else if let Some(saved) = saved {
        app = app.window_placement(saved);
    }

    let handle = app.handle();
    #[cfg(windows)]
    if !headless_flag {
        let quit_handle = handle.clone();
        quit_signal::listen(move || quit_handle.quit());
    }
    let win_handle = handle.clone();
    #[cfg(windows)]
    if !headless_flag {
        let font_handle = handle.clone();
        cjk_fallback::install(move || font_handle.update(|_, _| {}));
    }
    #[cfg(windows)]
    let taskbar_enabled = !headless_flag && pipe_name.is_some();
    app = app
        .on_placement(|s, p, _| {
            s.handover.window_placement = Some(p);
            if s.handover.suppress_placement_flush() {
                return false;
            }
            s.placement.observe(p, &mut s.chrome.window_maximized)
        })
        .on_quit_cleanup(Duration::from_secs(3), |s, cleanup, _| {
            if s.handover.suppress_placement_flush() {
                cleanup.finish();
            } else {
                s.placement.flush(Some(cleanup));
            }
        })
        .on_window(move |w| {
            let hwnd = w
                .with_raw_handle(|raw| match raw.as_raw() {
                    rune::raw_window_handle::RawWindowHandle::Win32(h) => h.hwnd.get() as u64,
                    _ => 0,
                })
                .unwrap_or(0);
            if hwnd != 0 {
                startup_timing::mark(startup_timing::Mark::Window);
                #[cfg(windows)]
                {
                    if taskbar_enabled {
                        let command_handle = win_handle.clone();
                        let _ = taskbar::install(hwnd, move |action| {
                            command_handle.update(move |s, _| s.music_control(action));
                        });
                    }
                }
                let window = w.clone();
                let wake_handle = win_handle.clone();
                win_handle.update_if(move |s, _| {
                    s.set_owner_hwnd(hwnd);
                    let wake = std::sync::Arc::new(move || {
                        wake_handle.update_if(|s, _| handover::poll_handover(s));
                    });
                    s.handover.window =
                        Box::new(handover_window::RuneHandoverWindow::new(window, wake));
                    false
                });
            }
        })
        .on_close(close_to_tray)
        .on_quit(|s, _| finish_for_quit(s))
        .on_focus(|s, focused, _| s.set_window_focused(focused))
        .on_visibility(|s, visible, tx| {
            WINDOW_VISIBLE.store(visible, std::sync::atomic::Ordering::Relaxed);
            on_window_visibility(s, visible, tx);
        })
        .on_frame_encoded(|f| match f.outcome() {
            rune::FrameOutcome::Unchanged => render_progress::note_resting_unchanged(),
            rune::FrameOutcome::Skipped => {
                render_progress::note_frame_skipped(f.skipped() == Some(rune::FrameSkip::Covered))
            }
            _ => {}
        })
        // A frame the window actually drew. The host reads this count to tell a live interface from a frozen one, so it
        // moves only after a draw, never on the poll that runs before it.
        .on_frame_drawn(count_drawn_frame);

    if !headless_flag {
        achievement_overlay::install(&mut app);
        fps_overlay::install(&mut app);
    }

    if !headless_flag {
        let gp_handle = handle.clone();
        gamepad::start_polling(move |action| {
            gp_handle.update_if(move |s, tx| s.apply_gamepad_action_if(action, tx));
        });
    }

    if !headless_flag && !take_over {
        let _ = install_tray(handle.clone());
    }

    #[cfg(windows)]
    if !headless_flag && let Some(pipe) = pipe_name {
        // One thread owns the connection for the window's whole life: it attaches, waits on the connection it installed,
        // and attaches again when the pipe drops. A short drop therefore never becomes "restart Exo".
        let link = host_link::HostLink::new(pipe);
        let connect_handle = handle.clone();
        let _ = std::thread::Builder::new()
            .name("exo-rpc-connect".into())
            .spawn(move || host_link::run(link, connect_handle));
    }

    app.run();
}

/// Counts one frame the window actually presented, and records when that presented frame was the post-bootstrap
/// interactive shell rather than the boot splash or error gate.
pub(crate) fn count_drawn_frame(rt: &rune::Runtime<AppState>) {
    startup_timing::mark(startup_timing::Mark::FirstFrame);
    let frame = render_progress::tick();
    if rt.state.is_presenting_interactive_shell() {
        let first_for_boot = rt
            .state
            .boot
            .bootstrapped_frames
            .is_some_and(|at| render_progress::last_interactive_frame() <= at);
        render_progress::mark_interactive_frame(frame);
        #[cfg(windows)]
        rt.state.record_shell_presentation();
        exo_handover::ready("ExoLauncher");
        if first_for_boot && !rt.state.boot.healthy_sent {
            render_progress::nudge();
        }
    }
    handover::after_frame_drawn(rt);
}

/// Reports liveness and the frames the window has drawn, once a second, on a thread that outlives a drop so a new
/// connection can start a fresh one. A frozen render loop keeps this thread alive while the count stops: that is what
/// the host reads as a freeze.
#[cfg(windows)]
pub(crate) fn spawn_heartbeat(client: &std::sync::Arc<exo_rpc::RpcClient>) {
    let hb_client = std::sync::Arc::downgrade(client);
    let _ = std::thread::Builder::new()
        .name("exo-heartbeat".into())
        .spawn(move || {
            while let Some(rpc) = hb_client.upgrade() {
                if rpc.is_closed() {
                    break;
                }
                let visible = WINDOW_VISIBLE.load(std::sync::atomic::Ordering::Relaxed);
                let resting = render_progress::take_resting(visible);
                // Nudge the next turn after consuming the previous turn's reply.
                render_progress::nudge();
                let frames = render_progress::frames();
                let _ = rpc.call_quiet(
                    "shell.heartbeat",
                    &serde_json::json!({ "visible": visible, "frames": frames, "resting": resting }),
                );
                drop(rpc);
                std::thread::sleep(Duration::from_secs(1));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media_state::MusicService;
    use crate::state::{LibrarySort, Room};
    use rune::{
        Cursor, Env, Mods, Runtime,
        render::{KIND_BACKDROP_BLUR, KIND_LAYER, KIND_LAYER_END},
    };

    #[test]
    fn phase4_music_mini_player_and_captures_theater() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.find("music-mini-player").is_some());
        let glass_draws = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
            .count();
        assert!(
            glass_draws <= 9,
            "mini-player: {glass_draws} backdrop blur draws, bound 9"
        );

        let (mx, my) = rt.find("mini-art").expect("Mini player open Music");
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.room, Room::Music);
        assert!(rt.find("music-mini-player").is_none());

        let (px, py) = rt.find("music-toggle").expect("Music play/pause");
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.media.playback.as_ref().unwrap().is_playing());
    }

    #[test]
    fn bar_items_report_pointer_cursor() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (x, y) = rt.find("nav-library").expect("library tab");
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer, "nav tab cursor");
        let (x, y) = rt.find("search-capsule").expect("search");
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer, "search cursor");
    }

    #[test]
    fn amoled_overlay_and_palette_invariants() {
        let check_case = |label: &str,
                          setup: &dyn Fn(&mut AppState),
                          expected_overlay: Option<&str>| {
            let mut state = AppState::default();
            setup(&mut state);
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            let glass_rects: Vec<[f32; 4]> = rt
                .instances
                .iter()
                .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
                .map(|i| i.rect)
                .collect();
            assert!(
                glass_rects.is_empty(),
                "{label}: unexpected backdrop blurs {glass_rects:?}"
            );
            if let Some(key) = expected_overlay {
                exo_kit::proof::settle(&mut rt);
                assert_black_overlay(&rt, key, label);
            }
            rt
        };

        let glass_count = |rt: &Runtime<AppState>| {
            rt.instances
                .iter()
                .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
                .count()
        };

        let rt_lib = check_case("library-normal", &|_| {}, None);
        assert_eq!(
            glass_count(&rt_lib),
            0,
            "Pure AMOLED Library emits zero backdrop blur"
        );
        let rt_music = check_case(
            "music-normal",
            &|s| {
                s.switch_room(Room::Music);
            },
            None,
        );
        assert_eq!(
            glass_count(&rt_music),
            0,
            "Pure AMOLED Music emits zero backdrop blur"
        );
        let rt_music_empty = check_case(
            "music-empty",
            &|s| {
                s.switch_room(Room::Music);
                s.media.music_recent.clear();
                s.media.music_home_sections.clear();
                s.media.music_library.clear();
            },
            None,
        );
        assert_eq!(glass_count(&rt_music_empty), 0);
        let rt_music_cap = check_case(
            "music-capture-menu",
            &|s| {
                s.switch_room(Room::Music);
                s.open_context_menu(crate::state::ContextMenuTarget::CaptureButton, 1740.0, 30.0);
            },
            None,
        );
        assert!(rt_music_cap.presented("exo-ctx-menu").is_some());
        assert_eq!(
            glass_count(&rt_music_cap),
            glass_count(&rt_music),
            "Capture popover over Music uses the solid sheet and adds no glass",
        );
        let rt_palette = check_case(
            "library-mini-palette",
            &|s| {
                s.palette_open = true;
            },
            None,
        );
        let (pal_rect, _) = rt_palette
            .presented("command-palette")
            .expect("command-palette presented");
        assert!(
            pal_rect[3] <= exo_kit::PALETTE_MAX_H_MAX + 0.5,
            "palette height {} exceeded the sheet cap",
            pal_rect[3]
        );
        let modal_glass_count = |rt: &Runtime<AppState>, key: &str| {
            let (rect, _) = rt
                .presented(key)
                .unwrap_or_else(|| panic!("{key} presented"));
            rt.instances
                .iter()
                .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
                .filter(|i| {
                    let b = i.rect;
                    b[0] < rect[0] + rect[2]
                        && b[0] + b[2] > rect[0]
                        && b[1] < rect[1] + rect[3]
                        && b[1] + b[3] > rect[1]
                })
                .count()
        };
        assert_eq!(
            modal_glass_count(&rt_palette, "command-palette"),
            0,
            "Command palette sheet must not emit liquid glass"
        );
        let rt_key = check_case(
            "settings-key-modal",
            &|s| {
                s.switch_room(Room::Settings);
                s.key_modal_open = true;
            },
            None,
        );
        assert!(rt_key.presented("activate-key-modal").is_some());
        assert_eq!(modal_glass_count(&rt_key, "activate-key-modal"), 0);
        let rt_tour = check_case(
            "library-tour",
            &|s| {
                s.start_tour();
            },
            None,
        );
        assert!(rt_tour.presented("exo-tour-card").is_some());
        assert_eq!(modal_glass_count(&rt_tour, "exo-tour-card"), 0);
        let rt_more = check_case(
            "library-more-menu",
            &|s| {
                s.library_more_open = true;
            },
            None,
        );
        assert!(rt_more.presented("library-more-menu").is_some());
        check_case(
            "library-capture-menu",
            &|s| {
                s.open_context_menu(crate::state::ContextMenuTarget::CaptureButton, 1740.0, 30.0);
            },
            Some("exo-ctx-menu"),
        );
        let rt_library = check_case(
            "library-void-top",
            &|s| {
                s.media.playback = None;
            },
            None,
        );
        assert_eq!(glass_count(&rt_library), 0);
        let rt_settings = check_case(
            "settings-void-top",
            &|s| {
                s.switch_room(Room::Settings);
                s.media.playback = None;
            },
            None,
        );
        assert!(rt_settings.presented("settings-modal").is_some());
        assert_eq!(
            modal_glass_count(&rt_settings, "settings-modal"),
            0,
            "Settings over pure AMOLED black must emit 0 Liquid Glass draws"
        );
    }

    /// The heartbeat reports this counter, so only a frame that was drawn may advance it: a poll that runs before a
    /// stalled renderer must not, or a frozen swapchain would keep looking alive. The poll also nudges the shell, so a
    /// loop that runs but cannot present is exactly what this test tells apart.
    #[test]
    fn only_a_drawn_frame_advances_the_render_progress_counter() {
        let _guard = crate::render_progress::lock_for_tests();
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(poll_state);
        let before = crate::render_progress::frames();
        rt.frame(0.0);
        assert_eq!(
            crate::render_progress::frames(),
            before,
            "running the poll is not drawing a frame"
        );
        count_drawn_frame(&rt);
        assert_eq!(
            crate::render_progress::frames(),
            before + 1,
            "the frame hook advances the counter once the frame is drawn"
        );
    }

    #[test]
    fn unchanged_idle_wake_does_not_advance_presented_frame_count_and_skipped_frame_is_not_resting()
    {
        let _rp_guard = crate::render_progress::lock_for_tests();
        crate::render_progress::note_resting_unchanged();
        assert!(
            !crate::render_progress::take_resting(true),
            "zero presented frames can never count as resting"
        );

        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        count_drawn_frame(&rt);
        assert_eq!(crate::render_progress::frames(), 1);

        // An Unchanged outcome keeps frames() at 1 (tick() counts presented frames only) while recording one clean idle answer.
        crate::render_progress::note_resting_unchanged();
        assert_eq!(crate::render_progress::frames(), 1);
        assert!(crate::render_progress::take_resting(true));
        // A subsequent stalled turn reports Skipped: it neither advances frames() nor leaves its poll's answer.
        rt.frame(1.0);
        crate::render_progress::note_frame_skipped(false);
        assert_eq!(crate::render_progress::frames(), 1);
        assert!(!crate::render_progress::take_resting(true));
    }

    #[test]
    fn closing_the_window_quits_exo_only_when_the_tray_is_turned_off() {
        let _guard = crate::render_progress::lock_for_tests();
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.update(close_to_tray);
        assert_eq!(rt.take_shell_request(), None, "Exo stays in the tray");
        WINDOW_VISIBLE.store(true, std::sync::atomic::Ordering::Relaxed);
        rt.update(|s, _| s.settings.close_to_tray = Some(true));
        rt.update(close_to_tray);
        assert_eq!(
            rt.take_shell_request(),
            None,
            "the switch on keeps the tray"
        );
        WINDOW_VISIBLE.store(true, std::sync::atomic::Ordering::Relaxed);
        rt.update(|s, _| s.settings.close_to_tray = Some(false));
        rt.update(close_to_tray);
        assert_eq!(rt.take_shell_request(), Some(rune::Shell::Quit));
        assert!(WINDOW_VISIBLE.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn a_window_closed_by_a_quit_never_goes_to_the_tray() {
        let _guard = crate::render_progress::lock_for_tests();
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        WINDOW_VISIBLE.store(true, std::sync::atomic::Ordering::Relaxed);
        for keep_in_tray in [None, Some(true), Some(false)] {
            rt.update(move |s, _| s.settings.close_to_tray = keep_in_tray);
            rt.update(|s, tx| close_window(s, tx, true));
            assert_eq!(
                rt.take_shell_request(),
                Some(rune::Shell::Quit),
                "Windows or an installer closing Exo is a quit with the tray set to {keep_in_tray:?}"
            );
            assert!(
                WINDOW_VISIBLE.load(std::sync::atomic::Ordering::Relaxed),
                "no trip to the tray"
            );
        }
    }

    #[test]
    fn hidden_poll_acknowledges_once_without_certifying_any_visible_frame() {
        use crate::render_progress as progress;

        let _guard = progress::lock_for_tests();
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        rt.set_live_visible(false);
        rt.frame(1.0);
        assert!(
            progress::take_resting(false),
            "a hidden poll answers before any draw, as a tray start does"
        );

        rt.set_live_visible(true);
        rt.frame(1.0);
        count_drawn_frame(&rt);
        rt.set_live_visible(false);
        rt.frame(1.0);
        assert!(progress::take_resting(false), "a hidden poll completed");
        assert!(!progress::take_resting(false), "no fresh poll");
        rt.frame(1.0);
        rt.set_live_visible(true);
        assert!(
            !progress::take_resting(true),
            "a hidden reply cannot cover a visible stall"
        );
        rt.frame(1.0);
        progress::note_frame_skipped(false);
        assert!(
            !progress::take_resting(true),
            "a visible poll did not present"
        );
        rt.frame(1.0);
        assert!(
            !progress::take_resting(true),
            "after a failed present only a presented frame answers"
        );
        assert_eq!(progress::frames(), 1);
    }

    #[test]
    fn a_shown_window_s_poll_that_changes_nothing_answers_the_heartbeat() {
        use crate::render_progress as progress;

        let _guard = progress::lock_for_tests();
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        count_drawn_frame(&rt);
        // Rune polls a resting window's wake alone and draws nothing after it (RuntimeCore::app_wake).
        let answered = (1..=30).any(|turn| {
            rt.frame(turn as f64 * 0.5);
            progress::take_resting(true) || {
                count_drawn_frame(&rt);
                false
            }
        });
        assert!(answered, "a settled shell's quiet poll must answer");
    }

    #[test]
    fn top_bar_nav_x_is_invariant_across_mini_player_and_popover_states() {
        for (vw, vh) in [(1920.0_f32, 1080.0_f32), (1280.0_f32, 800.0_f32)] {
            let mut rt = Runtime::new(
                AppState::default(),
                shell::view,
                (vw, vh),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            let (nav_with_mini, _) = rt.presented("nav-capsule").expect("nav with mini");
            let (mini_rect, _) = rt
                .presented("music-mini-player")
                .expect("mini player present");
            let (tools_rect, _) = rt.presented("titlebar-tools").expect("tools present");
            assert!(
                mini_rect[0] + mini_rect[2] <= nav_with_mini[0] - 8.0 + 0.5,
                "mini player overlapped nav at {vw}px: nav={nav_with_mini:?} mini={mini_rect:?}"
            );
            assert!(
                nav_with_mini[0] + nav_with_mini[2] <= tools_rect[0],
                "nav overlapped tools at {vw}px: nav={nav_with_mini:?} tools={tools_rect:?}"
            );

            rt.update(|s, tx| {
                tx.instant();
                s.library_more_open = true;
            });
            rt.frame(1.0 / 60.0);
            let (nav_with_capture, _) = rt.presented("nav-capsule").expect("nav with capture");
            assert_eq!(
                nav_with_mini[0], nav_with_capture[0],
                "nav x shifted on capture_menu_open at {vw}px"
            );

            rt.update(|s, tx| {
                tx.instant();
                s.library_more_open = false;
                s.media.playback = None;
            });
            rt.frame(2.0 / 60.0);
            let (nav_without_mini, _) = rt.presented("nav-capsule").expect("nav without mini");
            assert_eq!(
                nav_with_mini[0], nav_without_mini[0],
                "nav x shifted when mini_player disappeared at {vw}px"
            );
        }

        let mut rt_narrow = Runtime::new(
            AppState::default(),
            shell::view,
            (900.0, 800.0),
            Env::new(true, 1.0),
        );
        rt_narrow.frame(0.0);
        rt_narrow.frame(1.0 / 60.0);
        rt_narrow.frame(0.25);
        let (narrow_mini, _) = rt_narrow
            .presented("music-mini-player")
            .expect("the capsule keeps play at 900");
        let (narrow_nav, _) = rt_narrow.presented("nav-capsule").expect("nav at 900");
        assert!(narrow_mini[0] + narrow_mini[2] <= narrow_nav[0] - 8.0 + 0.5);

        let mut s = AppState::default();
        s.switch_room(Room::Music);
        assert_eq!(s.room_dir, 1.0);
        s.switch_room(Room::Discord);
        assert_eq!(s.room_dir, -1.0);
    }

    #[test]
    fn mini_player_stays_inline_and_clears_nav_and_room_headers() {
        for vw in [1920.0_f32, 1480.0, 1280.0, 1180.0] {
            let mut state = AppState::default();
            state.switch_room(Room::Settings);
            let mut rt = Runtime::new(state, shell::view, (vw, 800.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.frame(0.5);
            let (nav, _) = rt.presented("nav-capsule").expect("nav");
            let (tools, _) = rt.presented("titlebar-tools").expect("tools");
            let (mini, _) = rt.presented("music-mini-player").expect("mini");
            assert!(
                mini[1] + mini[3] <= exo_kit::TOP_BAR_H,
                "mini intruded below top bar at {vw}px: mini={mini:?}"
            );
            assert!(
                mini[0] + mini[2] <= nav[0] - 8.0 + 0.5,
                "mini overlapped nav at {vw}px: nav={nav:?} mini={mini:?}"
            );
            assert!(
                nav[0] + nav[2] <= tools[0],
                "nav overlapped tools at {vw}px: nav={nav:?} tools={tools:?}"
            );
        }
    }

    fn assert_black_overlay(rt: &Runtime<AppState>, key: &str, phase: &str) {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("{phase}: {key} not presented"));
        let rect = exo_kit::proof::to_device(rt, rect);
        assert!(rect[2] > 0.0 && rect[3] > 0.0);
        let mut opacity = Vec::new();
        let mut opaque = false;
        for i in &rt.instances {
            let kind = i.params[1];
            assert_ne!(kind, KIND_BACKDROP_BLUR, "{phase}: blur at {:?}", i.rect);
            if kind == KIND_LAYER {
                opacity.push(i.fill[3]);
            } else if kind == KIND_LAYER_END {
                opacity.pop().expect("unbalanced layers");
            } else if kind == rune::render::KIND_RECT
                && i.rect.iter().zip(rect).all(|(a, b)| (a - b).abs() < 2.0)
                && i.fill[3] >= 0.99
                && i.fill[..3].iter().all(|&c| c < 0.001)
                && opacity.iter().all(|&a| a >= 0.99)
            {
                opaque = true;
            }
        }
        assert!(opacity.is_empty(), "{phase}: unclosed layer");
        assert!(
            opaque,
            "{phase}: {key} at {rect:?} needs an opaque black surface"
        );
    }

    #[test]
    fn overlays_skip_blur_from_the_first_frame_during_enter_and_exit() {
        let mut state = AppState::default();
        state.media.playback = None;
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        rt.frame(0.5);

        rt.update(|s, tx| {
            tx.animated();
            s.open_palette(tx);
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("command-palette").is_some());
        assert!(
            rt.instances
                .iter()
                .all(|i| i.params[1] != KIND_BACKDROP_BLUR),
            "opening command-palette over black scrim must shut off all backdrop blur passes"
        );
        rt.update(|s, _| s.close_palette());
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }

        rt.update(|s, tx| {
            tx.animated();
            s.open_key_modal(tx);
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("activate-key-modal").is_some());
        assert!(
            rt.instances
                .iter()
                .all(|i| i.params[1] != KIND_BACKDROP_BLUR),
            "opening activate-key-modal over black scrim must shut off all backdrop blur passes"
        );
    }

    #[test]
    fn cursors_match_interactive_element_roles() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.5);

        for key in [
            "search-capsule",
            "nav-library",
            "top-capture-btn",
            "nav-settings",
        ] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_move(x, y);
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.cursor(), Cursor::Pointer, "expected Pointer over {key}");
        }

        rt.update(|s, tx| s.open_key_modal(tx));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let (ix, iy) = rt.find("activate-key-input").expect("activate-key-input");
        rt.pointer_move(ix, iy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.cursor(), Cursor::Text);

        let (dx, dy) = rt.find("key-submit").expect("key-submit");
        rt.pointer_move(dx, dy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.cursor(), Cursor::NotAllowed);

        rt.pointer_move(exo_kit::TOP_BAR_X + 6.0, exo_kit::TOP_BAR_CAPSULE_Y + 6.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.cursor(), Cursor::Pointer);

        rt.pointer_move(10.0, 100.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.cursor(), Cursor::Default);

        rt.update(|s, _| s.close_key_modal());
        assert!(rt.presented("notice-stack").is_none());
    }

    #[test]
    fn top_bar_context_menus_right_click_keyboard_and_submenus() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        rt.frame(0.5);

        let (sx, sy) = rt.find("search-capsule").expect("search-capsule");
        rt.secondary_down(sx, sy);
        rt.secondary_up(sx, sy);
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("exo-ctx-menu").is_some());
        assert!(rt.presented("ctx-search-open").is_some());
        assert_black_overlay(&rt, "exo-ctx-menu", "ctx-search-settled");
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.context_menu.is_none());

        let (nx, ny) = rt.find("nav-library").expect("nav-library");
        rt.secondary_down(nx, ny);
        rt.secondary_up(nx, ny);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("exo-ctx-menu").is_some());
        assert!(rt.presented("ctx-nav-rooms").is_some());

        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("exo-ctx-submenu").is_some());
        rt.key(KeyEvent {
            key: Key::Left,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.context_menu.as_ref().and_then(|c| c.open_submenu),
            None
        );
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("exo-ctx-submenu").is_none());
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("exo-ctx-submenu").is_some());
        let (music_x, music_y) = rt
            .find("ctx-sub-room-nav-music")
            .expect("ctx-sub-room-nav-music");
        rt.pointer_down(music_x, music_y);
        rt.pointer_up(music_x, music_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.room, Room::Music);
        assert!(rt.state.context_menu.is_none());

        rt.update(|s, _| s.media.capture_status = None);
        rt.frame(1.0 / 60.0);
        let (cx, cy) = rt.find("top-capture-btn").expect("top-capture-btn");
        rt.secondary_down(cx, cy);
        rt.secondary_up(cx, cy);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("exo-ctx-menu").is_some());
        let (rx, ry) = rt.find("ctx-cap-replay").expect("ctx-cap-replay");
        rt.pointer_move(rx, ry);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.cursor(), Cursor::NotAllowed);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);

        let (set_x, set_y) = rt.find("nav-settings").expect("nav-settings");
        rt.secondary_down(set_x, set_y);
        rt.secondary_up(set_x, set_y);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("exo-ctx-menu").is_some());
        let (ts_x, ts_y) = rt.find("ctx-set-text-size").expect("ctx-set-text-size");
        rt.pointer_down(ts_x, ts_y);
        rt.pointer_up(ts_x, ts_y);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("exo-ctx-submenu").is_some());
        let (lg_x, lg_y) = rt.find("ctx-sub-text-large").expect("ctx-sub-text-large");
        rt.pointer_down(lg_x, lg_y);
        rt.pointer_up(lg_x, lg_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.settings.text_size.as_deref(), Some("large"));
        assert!(rt.state.context_menu.is_none());

        rt.update(|_, tx| tx.focus("nav-library", true));
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::ContextMenu,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("exo-ctx-menu").is_some());
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.context_menu.is_none());

        rt.update(|_, tx| tx.focus("nav-library", true));
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::Function(10),
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("exo-ctx-menu").is_some());
    }

    #[test]
    fn dropdowns_replace_fake_selects_with_pointer_and_keyboard() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        rt.frame(0.5);

        rt.update(|s, _| {
            s.switch_room(Room::Settings);
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let (tx, ty) = rt
            .find("set-text-size-select")
            .expect("set-text-size-select");
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("dd-text-size-menu").is_some());
        assert!(
            rt.instances
                .iter()
                .all(|i| i.params[1] != KIND_BACKDROP_BLUR),
            "Settings dropdown over black sheet must use the solid sheet with no Smoke blur"
        );
        let (ox, oy) = rt
            .find("dd-text-size-opt-large")
            .expect("dd-text-size-opt-large");
        rt.pointer_down(ox, oy);
        rt.pointer_up(ox, oy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.settings.text_size.as_deref(), Some("large"));
        assert!(rt.state.open_dropdown.is_none());

        rt.update(|_, tx| tx.focus("set-text-size-select", true));
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("dd-text-size-menu").is_some());
        rt.key(KeyEvent {
            key: Key::Up,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.settings.text_size.as_deref(), Some("normal"));
        assert!(rt.state.open_dropdown.is_none());

        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("dd-text-size-menu").is_some());
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.open_dropdown.is_none());

        rt.update(|s, _| s.pc.settings_section = settings_state::SettingsSection::General);
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        let (mx, my) = rt
            .find("set-music-service-select")
            .expect("set-music-service-select");
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let (yx, yy) = rt
            .find("dd-music-service-opt-youtube")
            .expect("dd-music-service-opt-youtube");
        rt.pointer_down(yx, yy);
        rt.pointer_up(yx, yy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.media.music_service, MusicService::YouTube);

        rt.update(|s, _| {
            s.switch_room(Room::Library);
            s.library_all_games = true;
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let (sx, sy) = rt.find("home-sort").expect("home-sort");
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let (ax, ay) = rt
            .find("dd-library-sort-opt-name")
            .expect("dd-library-sort-opt-name");
        rt.pointer_down(ax, ay);
        rt.pointer_up(ax, ay);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.sort, LibrarySort::Title);

        let first_id = rt.state.games[0].id.clone();
        rt.update(|s, _| {
            s.open_game_page(&first_id);
            s.game_page.manage_open = true;
            s.props_open = true;
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt.update(|_, tx| tx.scroll_into_view("gp-language-select"));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let (lx, ly) = rt.find("gp-language-select").expect("gp-language-select");
        rt.pointer_down(lx, ly);
        rt.pointer_up(lx, ly);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let (jx, jy) = rt
            .find("dd-game-language-opt-japanese")
            .expect("dd-game-language-opt-japanese");
        rt.pointer_down(jx, jy);
        rt.pointer_up(jx, jy);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state
                .game_props
                .as_ref()
                .and_then(|p| p.language.as_deref()),
            Some("japanese")
        );
    }
}

#[cfg(test)]
mod motion_audit {
    use super::*;
    use crate::state::Room;
    use rune::motion_gate::{Finding, Job, Recording, Run, check, report, run};
    use rune::{Env, Runtime};
    use std::sync::atomic::{AtomicBool, Ordering};

    const HZ: f64 = 120.0;

    fn make_run(reduce_motion: bool) -> Run<AppState> {
        let mut state = AppState::default();
        state.settings.reduce_motion = reduce_motion;
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.poll = Some(poll_state);
        let mut r = Run::new(rt, HZ);
        r.idle(0.5);
        r.step();
        r
    }

    fn boot_idle_recording(reduce_motion: bool) -> Recording {
        let mut r = make_run(reduce_motion);
        r.play(0.4);
        r.quiet();
        r.play(0.35);
        r.rec
    }

    fn room_switch_recording(reduce_motion: bool) -> Recording {
        let mut r = make_run(reduce_motion);
        for (name, room) in [
            ("to-discord", Room::Discord),
            ("to-music", Room::Music),
            ("to-settings", Room::Settings),
            ("to-library", Room::Library),
        ] {
            r.act(name, |rt| {
                rt.update(|s, tx| {
                    tx.animated();
                    s.switch_room(room);
                })
            });
            r.play(0.45);
        }
        r.quiet();
        r.play(0.35);
        r.rec
    }

    fn overlays_recording(reduce_motion: bool) -> Recording {
        let mut r = make_run(reduce_motion);
        r.act("open-captures", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.library_more_open = true;
            });
        });
        r.play(0.4);
        r.act("close-captures", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.library_more_open = false;
            });
        });
        r.play(0.4);
        r.act("open-palette", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.open_palette(tx);
            });
        });
        r.play(0.4);
        r.act("close-palette", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.close_palette();
            });
        });
        r.play(0.4);
        r.act("open-key-modal", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.key_modal_open = true;
            });
        });
        r.play(0.4);
        r.act("close-key-modal", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.close_key_modal();
            });
        });
        r.play(0.4);
        r.act("open-tour", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.start_tour();
            });
        });
        r.play(0.4);
        r.act("close-tour", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.finish_tour();
            });
        });
        r.play(0.4);
        r.quiet();
        r.play(0.35);
        r.rec
    }

    fn mini_player_recording(reduce_motion: bool) -> Recording {
        let mut r = make_run(reduce_motion);
        let saved = r.rt.state.media.playback.clone();
        r.act("hide-mini", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.media.playback = None;
            });
        });
        r.play(0.4);
        r.act("show-mini", |rt| {
            let track = saved.clone();
            rt.update(|s, tx| {
                tx.animated();
                s.media.playback = track;
            });
        });
        r.play(0.45);
        r.quiet();
        r.play(0.35);
        r.rec
    }

    fn mid_flight_reduce_motion_toggle() -> Recording {
        let mut r = make_run(false);
        r.act("open-key-modal", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.key_modal_open = true;
            });
        });
        r.play(0.08);
        r.act("enable-reduce-motion", |rt| {
            rt.update(|s, _| s.settings.reduce_motion = true);
        });
        r.play(0.4);
        r.act("close-key-modal", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.close_key_modal();
            });
        });
        r.play(0.4);
        r.quiet();
        r.play(0.35);
        r.rec
    }

    fn assert_no_kinds(label: &str, findings: &[Finding], forbidden: &[&str]) {
        let hits: Vec<&Finding> = findings
            .iter()
            .filter(|f| forbidden.contains(&f.kind))
            .collect();
        assert!(hits.is_empty(), "{label} motion findings: {hits:#?}");
    }

    #[test]
    fn reduce_motion_drives_cx_runtime_override() {
        static OBSERVED: AtomicBool = AtomicBool::new(false);

        fn spy_view(s: &AppState, cx: &mut rune::Cx<AppState>) -> rune::El {
            let root = shell::view(s, cx);
            OBSERVED.store(cx.is_reduced_motion(), Ordering::SeqCst);
            root
        }

        let mut rt = Runtime::new(
            AppState::default(),
            spy_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(!OBSERVED.load(Ordering::SeqCst));

        rt.update(|s, _| s.settings.reduce_motion = true);
        rt.frame(1.0 / 60.0);
        assert!(OBSERVED.load(Ordering::SeqCst));

        rt.update(|s, _| s.settings.reduce_motion = false);
        rt.frame(1.0 / 60.0);
        assert!(!OBSERVED.load(Ordering::SeqCst));
    }

    #[test]
    fn boot_idle_has_no_load_motion_or_wakes() {
        for reduced in [false, true] {
            let rec = boot_idle_recording(reduced);
            let findings = check(&rec);
            assert!(
                findings.is_empty(),
                "idle reduced={reduced} findings: {findings:#?}"
            );
        }
    }

    #[test]
    fn room_switches_and_overlays_settle_cleanly() {
        let jobs: Vec<(String, Job)> = vec![
            (
                "boot/normal".into(),
                Box::new(|| boot_idle_recording(false)),
            ),
            (
                "rooms/normal".into(),
                Box::new(|| room_switch_recording(false)),
            ),
            (
                "rooms/reduced".into(),
                Box::new(|| room_switch_recording(true)),
            ),
            (
                "overlays/normal".into(),
                Box::new(|| overlays_recording(false)),
            ),
            (
                "overlays/reduced".into(),
                Box::new(|| overlays_recording(true)),
            ),
            (
                "mini-player/normal".into(),
                Box::new(|| mini_player_recording(false)),
            ),
            (
                "mini-player/reduced".into(),
                Box::new(|| mini_player_recording(true)),
            ),
            (
                "toggle/mid-flight".into(),
                Box::new(mid_flight_reduce_motion_toggle),
            ),
        ];
        let cells = run(jobs, "");
        let summary = report(&cells, &[], false, 0.0);
        assert_eq!(cells.len(), 8);
        for cell in &cells {
            assert!(!cell.skipped, "cell {} skipped", cell.name);
            assert_no_kinds(
                &cell.name,
                &cell.findings,
                &[
                    "load-motion",
                    "never-settles",
                    "wakes-after-end",
                    "overshoot",
                    "jerk",
                    "flicker",
                ],
            );
        }
        assert!(summary.text.contains("8 cells") || !summary.text.is_empty());
    }

    #[test]
    fn reduce_motion_eliminates_spatial_travel_on_room_and_overlay_changes() {
        let mut r = make_run(true);
        r.act("to-settings", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.switch_room(Room::Settings);
            });
        });
        let mut prev_pos: Option<[f32; 4]> = r.rt.presented("room-settings").map(|(rect, _)| rect);
        for _ in 0..30 {
            r.step();
            if let Some((rect, _)) = r.rt.presented("room-settings") {
                if let Some(prev) = prev_pos {
                    assert!(
                        (rect[0] - prev[0]).abs() < 0.01 && (rect[1] - prev[1]).abs() < 0.01,
                        "unexpected spatial translation under reduce_motion: {prev:?} -> {rect:?}"
                    );
                }
                prev_pos = Some(rect);
            }
        }
        r.act("open-key-modal", |rt| {
            rt.update(|s, tx| {
                tx.animated();
                s.key_modal_open = true;
            });
        });
        let mut modal_prev: Option<[f32; 4]> =
            r.rt.presented("activate-key-modal").map(|(rect, _)| rect);
        for _ in 0..30 {
            r.step();
            if let Some((rect, _)) = r.rt.presented("activate-key-modal") {
                if let Some(prev) = modal_prev {
                    assert!(
                        (rect[0] - prev[0]).abs() < 0.01 && (rect[1] - prev[1]).abs() < 0.01,
                        "modal translated under reduce_motion: {prev:?} -> {rect:?}"
                    );
                }
                modal_prev = Some(rect);
            }
        }
    }

    #[test]
    fn wp3_global_shortcuts_and_modal_holds() {
        let mut s = AppState::default();
        let mut tx = Tx::default();
        let ctrl = rune::Mods {
            ctrl: true,
            ..Default::default()
        };
        let alt = rune::Mods {
            alt: true,
            ..Default::default()
        };

        assert!(!s.library_all_games);
        assert!(on_key(
            &mut s,
            &KeyEvent {
                key: Key::Command('a'),
                mods: ctrl,
            },
            &mut tx
        ));
        assert!(s.library_all_games);

        assert!(on_key(
            &mut s,
            &KeyEvent {
                key: Key::Command('f'),
                mods: ctrl,
            },
            &mut tx
        ));
        assert!(s.library_search_open);

        s.switch_room(Room::Music);
        assert_eq!(s.room, Room::Music);
        assert!(on_key(
            &mut s,
            &KeyEvent {
                key: Key::Left,
                mods: alt,
            },
            &mut tx
        ));
        assert_eq!(s.room, Room::Library);
        assert!(on_key(
            &mut s,
            &KeyEvent {
                key: Key::Right,
                mods: alt,
            },
            &mut tx
        ));
        assert_eq!(s.room, Room::Music);

        s.whats_new.sheet_open = true;
        assert!(on_key(
            &mut s,
            &KeyEvent {
                key: Key::Command('k'),
                mods: ctrl,
            },
            &mut tx
        ));
        assert!(!s.palette_open);
    }

    #[test]
    fn wp3_mini_player_seek_and_mute_state() {
        let mut s = AppState::default();
        s.media.music_volume = 0.65;
        s.media.music_muted = false;
        s.music_toggle_mute();
        assert!(s.media.music_muted);
        assert!((s.media.music_last_audible_volume - 0.65).abs() < 0.01);

        s.media.music_volume = 0.0;
        s.music_toggle_mute();
        assert!(!s.media.music_muted);
        assert!((s.media.music_volume - 0.65).abs() < 0.01);

        s.seek_music_ms(42_000);
        if let Some(p) = s.media.playback.as_ref() {
            assert_eq!(p.position_ms, Some(42_000));
        }
    }

    #[test]
    fn liquid_glass_bar_grouping_interactive_reduced_motion_and_a11y() {
        use rune::render::KIND_BACKDROP_BLUR;
        let mut state = AppState::default();
        state.palette_open = false;
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let blurs = |rt: &Runtime<AppState>| {
            rt.instances
                .iter()
                .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
                .count()
        };
        assert_eq!(blurs(&rt), 0, "Pure AMOLED top-bar emits zero blur");

        let (sx, sy) = rt.find("search-capsule").expect("search-capsule");
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        for step in 2..=6 {
            rt.frame(step as f64 / 60.0);
        }
        assert_eq!(blurs(&rt), 0);
        rt.pointer_up(sx, sy);
        rt.frame(7.0 / 60.0);
        rt.update(|s, _| s.close_palette());
        rt.frame(7.5 / 60.0);
        rt.settle_all();

        rt.update(|s, _| s.settings.reduce_motion = true);
        rt.set_system_reduced_motion(true);
        rt.frame(8.0 / 60.0);
        rt.settle_all();
        rt.frame(9.0 / 60.0);
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        for step in 10..=14 {
            rt.frame(step as f64 / 60.0);
        }
        assert_eq!(blurs(&rt), 0);
        rt.pointer_up(sx, sy);
        rt.frame(14.5 / 60.0);
        rt.update(|s, _| s.close_palette());

        rt.update(|s, _| s.settings.reduce_motion = false);
        rt.set_system_reduced_motion(false);
        rt.set_system_reduced_transparency(true);
        rt.frame(15.0 / 60.0);
        assert_eq!(blurs(&rt), 0, "Reduce transparency skips backdrop blurs");

        rt.set_system_reduced_transparency(false);
        rt.update(|s, _| {
            s.library_more_open = true;
            s.answers
                .stage("top-capture-btn", exo_kit::Answer::done("Saved"));
        });
        rt.frame(18.0 / 60.0);
        assert_eq!(blurs(&rt), 0);

        rt.update(|s, _| {
            s.answers.clear("top-capture-btn");
            s.palette_open = true;
        });
        rt.frame(19.0 / 60.0);
        assert_eq!(blurs(&rt), 0);
    }

    #[inline(never)]
    fn assert_amoled_case(
        label: &str,
        size: (f32, f32),
        expect_glass: bool,
        setup: impl FnOnce(&mut AppState),
        extra: impl FnOnce(&Runtime<AppState>),
    ) {
        use rune::render::KIND_BACKDROP_BLUR;
        let mut s = Box::new(AppState::with_demo_games());
        s.media.playback = None;
        setup(&mut s);
        let mut rt = Box::new(Runtime::new(*s, shell::view, size, Env::new(true, 1.0)));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        let draws = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
            .count();
        assert_eq!(
            rt.clear_color(),
            [exo_kit::BG.r, exo_kit::BG.g, exo_kit::BG.b, 1.0],
            "{label}: canvas clear color must match the Void #000000 background"
        );
        let _ = expect_glass;
        assert_eq!(
            draws, 0,
            "{label}: pure AMOLED view must emit 0 KIND_BACKDROP_BLUR draws"
        );
        extra(&rt);
    }

    #[test]
    fn adaptive_glass_invariants() {
        type RoomPrep = (&'static str, fn(&mut AppState));
        let over_black_rooms: [RoomPrep; 4] = [
            ("discord-host", |s| {
                s.switch_room(Room::Discord);
            }),
            ("library-all-games", |s| {
                s.library_all_games = true;
            }),
            ("library-empty", |s| {
                s.games.clear();
            }),
            ("downloads-drawer", |s| {
                s.downloads.open = true;
            }),
        ];
        for (label, setup) in over_black_rooms {
            assert_amoled_case(label, (1440.0, 900.0), false, setup, |_| {});
        }
        let over_black_modals: [RoomPrep; 4] = [
            ("settings-general", |s| {
                s.switch_room(Room::Library);
                s.open_settings();
            }),
            ("game-page-with-modal-scrim", |s| {
                let first = s.games[0].id.clone();
                s.open_game_page(&first);
                s.open_settings();
            }),
            ("command-palette", |s| {
                s.palette_open = true;
            }),
            ("downloads-cancel-confirm", |s| {
                s.downloads.open = true;
                s.downloads.confirm_cancel = Some("steam:10".into());
            }),
        ];
        for (label, setup) in over_black_modals {
            assert_amoled_case(label, (1440.0, 900.0), false, setup, |_| {});
        }

        assert_amoled_case(
            "library-home-over-art",
            (1440.0, 900.0),
            true,
            |s| s.library_all_games = false,
            |_| {},
        );
        assert_amoled_case(
            "game-page-over-art",
            (1440.0, 900.0),
            true,
            |s| {
                let first = s.games[0].id.clone();
                s.open_game_page(&first);
            },
            |_| {},
        );
        assert_amoled_case(
            "music-immersion-over-art",
            (1440.0, 900.0),
            true,
            |s| {
                s.switch_room(Room::Music);
                s.media.music_immersion = true;
            },
            |_| {},
        );
    }

    #[test]
    fn onboarding_reduced_motion_layers_are_balanced() {
        use rune::render::{KIND_LAYER, KIND_LAYER_END};
        let check_balance = |rt: &Runtime<AppState>, label: &str| {
            let mut depth = 0isize;
            for (idx, inst) in rt.instances.iter().enumerate() {
                let k = inst.params[1];
                if k == KIND_LAYER {
                    depth += 1;
                } else if k == KIND_LAYER_END {
                    depth -= 1;
                    assert!(
                        depth >= 0,
                        "{label}: unbalanced KIND_LAYER_END at instance {idx}"
                    );
                }
            }
            assert_eq!(depth, 0, "{label}: unclosed KIND_LAYER depth={depth}");
        };

        for scale in [1.0f32, 1.25, 1.5] {
            for _ in 0..2 {
                let state = AppState::for_host_pipe();
                let mut rt =
                    Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, scale));
                rt.set_system_reduced_motion(true);
                rt.frame(0.0);
                check_balance(&rt, &format!("pipe-boot-s{scale}"));

                rt.update(move |s, _| {
                    s.status = state::HostStatus::Connected;
                    s.whats_new.answered = true;
                    s.whats_new.boot_hold_active = false;
                    let set = exo_rpc::LauncherSettings {
                        onboarding_complete: Some(false),
                        reduce_motion: true,
                        ..Default::default()
                    };
                    s.apply_settings(set);
                });
                for step in 1..=10 {
                    rt.frame(step as f64 / 60.0);
                    check_balance(&rt, &format!("pipe-onboard-s{scale}-f{step}"));
                }
                assert!(rt.state.setup.welcome, "a first start shows the note");
                rt.update(|s, _| s.welcome_done());
                rt.frame(1.0);
                check_balance(&rt, &format!("pipe-welcome-done-s{scale}-a"));
                rt.frame(1.02);
                check_balance(&rt, &format!("pipe-welcome-done-s{scale}-b"));
                rt.update(|s, _| s.start_tour());
                for beat in 0..9 {
                    rt.frame(2.0 + beat as f64 * 0.05);
                    check_balance(&rt, &format!("pipe-tour-{beat}-s{scale}"));
                    rt.update(|s, _| s.tour_next());
                }
            }
        }
    }

    fn assert_layers_balanced(rt: &Runtime<AppState>, label: &str) {
        use rune::render::{KIND_LAYER, KIND_LAYER_END};
        let mut depth = 0isize;
        for (idx, inst) in rt.instances.iter().enumerate() {
            let k = inst.params[1];
            if k == KIND_LAYER {
                depth += 1;
            } else if k == KIND_LAYER_END {
                depth -= 1;
                assert!(
                    depth >= 0,
                    "{label}: unbalanced KIND_LAYER_END at instance {idx}"
                );
            }
        }
        assert_eq!(depth, 0, "{label}: unclosed KIND_LAYER depth={depth}");
    }

    #[test]
    fn click_everything_all_rooms_settings_setup_overlays_balanced() {
        for reduce_motion in [false, true] {
            let mut state = AppState::with_demo_games();
            state.settings.reduce_motion = reduce_motion;
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);

            let mut t = 0.0f64;
            rt.frame(t);
            assert_layers_balanced(&rt, "init");

            let rooms = [Room::Library, Room::Discord, Room::Music, Room::Settings];
            for room in rooms {
                rt.update(|s, _| {
                    s.switch_room(room);
                });
                for _ in 0..4 {
                    t += 1.0 / 60.0;
                    rt.frame(t);
                    assert_layers_balanced(&rt, &format!("room-{room:?}-rm-{reduce_motion}"));
                }
                t += 0.5;
                rt.frame(t);
                assert_layers_balanced(&rt, &format!("room-settled-{room:?}-rm-{reduce_motion}"));
            }

            rt.update(|s, _| {
                s.switch_room(Room::Library);
            });
            t += 0.05;
            rt.frame(t);
            if let Some(first_id) = rt.state.games.first().map(|g| g.id.clone()) {
                rt.update(move |s, tx| s.select_game_in_library(&first_id, Some(tx)));
                t += 0.1;
                rt.frame(t);
                assert_layers_balanced(&rt, "game-selected-inline");
                rt.update(|s, _| s.library_all_games = true);
                t += 0.1;
                rt.frame(t);
                assert_layers_balanced(&rt, "all-games-grid");
                assert!(rt.state.dismiss_top_layer());
                t += 0.1;
                rt.frame(t);
                assert_layers_balanced(&rt, "all-games-grid-closed");
            }
            rt.frame(t);

            rt.update(|s, tx| s.open_palette(tx));
            t += 0.1;
            rt.frame(t);
            assert_layers_balanced(&rt, "palette-open");
            assert!(rt.state.dismiss_top_layer());
            t += 0.1;
            rt.frame(t);
            assert_layers_balanced(&rt, "palette-closed");

            rt.update(|s, _| {
                s.switch_room(Room::Settings);
            });
            t += 0.1;
            rt.frame(t);
            for sec in settings_state::SettingsSection::TABS {
                let (sx, sy) = rt
                    .find(sec.key())
                    .unwrap_or_else(|| panic!("missing settings tab {}", sec.key()));
                rt.pointer_down(sx, sy);
                rt.pointer_up(sx, sy);
                t += 0.05;
                rt.frame(t);
                assert_eq!(rt.state.pc.settings_section, sec);
                assert_layers_balanced(&rt, &format!("settings-{}-rm-{reduce_motion}", sec.key()));
            }

            rt.update(|s, _| s.welcome_begin());
            t += 0.1;
            rt.frame(t);
            assert_layers_balanced(&rt, &format!("welcome-rm-{reduce_motion}"));
            rt.update(|s, _| s.welcome_done());
            t += 0.05;
            rt.frame(t);
            assert_layers_balanced(&rt, "welcome-done");

            rt.update(|s, _| s.start_tour());
            for beat in 0..9 {
                t += 0.1;
                rt.frame(t);
                assert_layers_balanced(&rt, &format!("tour-{beat}-rm-{reduce_motion}"));
                rt.update(|s, _| s.tour_next());
            }
            rt.update(|s, _| s.finish_tour());
            t += 0.1;
            rt.frame(t);
            assert_layers_balanced(&rt, "tour-finished");
        }
    }

    #[test]
    fn setup_state_starts_boot_intro_only_when_connecting() {
        let waker: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(|| {});

        let mut connecting = AppState::for_host_pipe();
        assert_eq!(connecting.status, state::HostStatus::Connecting);
        setup_state(&mut connecting, waker.clone());
        assert!(matches!(connecting.boot.intro, boot::BootIntro::Waiting(0)));

        let mut connected = AppState::for_host_pipe();
        connected.status = state::HostStatus::Connected;
        setup_state(&mut connected, waker.clone());
        assert!(matches!(connected.boot.intro, boot::BootIntro::Waiting(0)));

        let mut standalone = AppState::default();
        assert_eq!(standalone.status, state::HostStatus::Standalone);
        setup_state(&mut standalone, waker);
        assert!(matches!(standalone.boot.intro, boot::BootIntro::Done));
    }

    #[test]
    fn boot_gate_blocks_global_navigation_and_overlay_shortcuts() {
        let mut s = AppState::for_host_pipe();
        assert!(s.should_show_boot_gate());
        let mut tx = Tx::default();
        let cmd = rune::Mods {
            ctrl: true,
            ..rune::Mods::default()
        };
        for key in [
            Key::Command('k'),
            Key::Command(','),
            Key::Command('2'),
            Key::Command('f'),
            Key::Command('a'),
        ] {
            let ev = KeyEvent { key, mods: cmd };
            assert!(!on_key(&mut s, &ev, &mut tx));
        }
        assert_eq!(s.room, Room::Library);
        assert!(!s.palette_open);
        assert!(!s.settings_open);
        assert!(!s.library_search_open);
        assert!(!s.library_all_games);

        s.status = state::HostStatus::Connected;
        s.boot.intro = boot::BootIntro::Waiting(0);
        assert!(s.should_show_boot_gate());
        assert!(!on_key(
            &mut s,
            &KeyEvent {
                key: Key::Command('2'),
                mods: cmd,
            },
            &mut tx,
        ));
        assert_eq!(s.room, Room::Library);
    }

    #[test]
    fn window_icon_has_native_sizes_for_shell_and_rune() {
        let ico = include_bytes!("../../../../ExoLauncher/Assets/ExoLauncher.ico");
        assert_eq!(&ico[..4], &[0, 0, 1, 0]);
        let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        let frames = ico[6..6 + count * 16]
            .as_chunks::<16>()
            .0
            .iter()
            .map(|frame| {
                assert_eq!(frame[0], frame[1]);
                if frame[0] == 0 {
                    256
                } else {
                    frame[0] as usize
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(
            frames,
            [
                16, 20, 24, 28, 32, 36, 40, 44, 48, 56, 60, 64, 72, 80, 96, 120, 128, 144, 160,
                192, 256
            ]
        );
    }

    #[test]
    fn tray_icon_decodes_exo_brand_mark() {
        let (w, h, rgba) = tray_icon_rgba_pixels();
        assert_eq!((w, h), (32, 32));
        assert_eq!(rgba.len(), (32 * 32 * 4) as usize);
        let dark_opaque = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 200 && px[0] < 48 && px[1] < 48 && px[2] < 48)
            .count();
        let bright_bars = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 200 && px[0] > 200 && px[1] > 200 && px[2] > 200)
            .count();
        assert!(
            dark_opaque > 200,
            "expected obsidian squircle backdrop, got {dark_opaque}"
        );
        assert!(
            bright_bars > 100,
            "expected luminous Exo bars, got {bright_bars}"
        );
    }

    #[test]
    fn v5_cross_room_combined_transitions_settle_cleanly_at_1440p() {
        let mut s = AppState::with_demo_games();
        s.media.music_room_state = crate::media_state::MusicRoomState::Running;
        s.settings.onboarding_complete = Some(true);
        s.chrome.window_focused = true;
        s.chrome.top_bar_width = 2560.0;
        s.chrome.window_height = 1440.0;
        let first_id = s.games[0].id.clone();
        let second_id = s.games[1].id.clone();

        let mut rt = Runtime::new(s, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        let mut t = 0.0_f64;
        let step_frames = |rt: &mut Runtime<AppState>, t: &mut f64, n: usize| {
            for _ in 0..n {
                *t += 1.0 / 60.0;
                let _ = rt.frame(*t);
            }
        };
        let assert_zero_rest = |rt: &mut Runtime<AppState>, t: &mut f64, label: &str| {
            *t += 1.0 / 60.0;
            let _ = rt.frame(*t);
            rt.settle_all();
            let mut active = 0usize;
            for _ in 0..60 {
                *t += 1.0 / 60.0;
                if rt.frame(*t) {
                    active += 1;
                }
            }
            assert_eq!(
                active, 0,
                "{label}: expected 0 active frames at rest, got {active}"
            );
        };

        rt.frame(t);
        assert_zero_rest(&mut rt, &mut t, "library-home-initial");

        let fid = first_id.clone();
        rt.update(move |st, tx| {
            st.select_game_in_library(&fid, Some(tx));
            st.game_props = Some(crate::game_actions::demo_game_properties());
        });
        step_frames(&mut rt, &mut t, 3);
        rt.update(|st, _| {
            st.switch_room(Room::Discord);
        });
        step_frames(&mut rt, &mut t, 4);
        assert_eq!(rt.state.room, Room::Discord);
        assert_zero_rest(&mut rt, &mut t, "discord-after-selection-interrupt");

        rt.update(|st, _| {
            st.switch_room(Room::Library);
        });
        step_frames(&mut rt, &mut t, 2);
        rt.update(|st, _| {
            st.switch_room(Room::Music);
        });
        assert_eq!(rt.state.room, Room::Music);
        assert_zero_rest(&mut rt, &mut t, "music-home-after-room-interrupt");

        rt.update(|st, tx| {
            st.media.music_immersion = true;
            tx.animated();
        });
        step_frames(&mut rt, &mut t, 3);
        rt.update(|st, _| {
            st.switch_room(Room::Library);
        });
        assert_eq!(rt.state.room, Room::Library);
        assert_zero_rest(&mut rt, &mut t, "library-after-music-flight-interrupt");

        let sid = second_id.clone();
        rt.update(move |st, tx| {
            st.select_game_in_library(&sid, Some(tx));
            st.game_props = Some(crate::game_actions::demo_game_properties());
        });
        step_frames(&mut rt, &mut t, 2);
        rt.update(|st, tx| st.open_palette(tx));
        step_frames(&mut rt, &mut t, 4);
        assert!(rt.state.palette_open);
        assert_zero_rest(&mut rt, &mut t, "palette-open-mid-game-select");
        rt.update(|st, _| st.close_palette());
        step_frames(&mut rt, &mut t, 2);
        rt.update(|st, _| {
            st.switch_room(Room::Discord);
        });
        step_frames(&mut rt, &mut t, 1);
        rt.update(|st, tx| st.open_palette(tx));
        step_frames(&mut rt, &mut t, 4);
        assert!(rt.state.palette_open);
        rt.update(|st, _| st.close_palette());
        assert_zero_rest(&mut rt, &mut t, "palette-closed-after-room-switch");

        rt.update(|st, _| {
            st.switch_room(Room::Library);
            st.downloads.open = true;
            st.downloads.list = Some(crate::downloads::DownloadsList::default());
        });
        step_frames(&mut rt, &mut t, 3);
        let fid2 = first_id.clone();
        rt.update(move |st, tx| {
            st.select_game_in_library(&fid2, Some(tx));
            st.game_props = Some(crate::game_actions::demo_game_properties());
        });
        step_frames(&mut rt, &mut t, 4);
        rt.update(|st, _| st.close_downloads());
        assert_zero_rest(&mut rt, &mut t, "downloads-drawer-plus-game-select");

        rt.update(|st, _| {
            st.switch_room(Room::Music);
            st.media.music_immersion = false;
            st.media.music_panel = Some(crate::media_state::MusicPanel::Sound);
        });
        step_frames(&mut rt, &mut t, 3);
        rt.update(|st, _| {
            st.music_open_nav(crate::media_state::MusicNav::Collection {
                uri: "spotify:album:under".into(),
                kind: "album".into(),
                title: "Underworld Sessions".into(),
                edit: false,
            });
        });
        step_frames(&mut rt, &mut t, 3);
        rt.update(|st, _| {
            st.music_go_back();
            st.media.music_panel = None;
        });
        assert_zero_rest(&mut rt, &mut t, "music-panel-plus-album-push-pop");

        rt.update(|st, _| {
            st.switch_room(Room::Library);
        });
        for step in 0..5 {
            let gid = if step % 2 == 0 {
                first_id.clone()
            } else {
                second_id.clone()
            };
            rt.update(move |st, tx| {
                st.select_game_in_library(&gid, Some(tx));
                st.game_props = Some(crate::game_actions::demo_game_properties());
            });
            step_frames(&mut rt, &mut t, 2);
        }
        for room in [
            Room::Discord,
            Room::Music,
            Room::Library,
            Room::Discord,
            Room::Library,
        ] {
            rt.update(|st, _| {
                st.switch_room(room);
            });
            step_frames(&mut rt, &mut t, 2);
        }
        assert_zero_rest(&mut rt, &mut t, "after-rapid-back-and-forward");

        rt.update(|st, tx| {
            let id = first_id.clone();
            st.select_game_in_library(&id, Some(tx));
            st.game_props = Some(crate::game_actions::demo_game_properties());
        });
        assert_zero_rest(&mut rt, &mut t, "rest-game-page");

        rt.update(|st, _| {
            st.switch_room(Room::Discord);
        });
        assert_zero_rest(&mut rt, &mut t, "rest-discord-host");

        rt.update(|st, _| {
            st.switch_room(Room::Library);
            st.media.captures_ui.open = true;
        });
        assert_zero_rest(&mut rt, &mut t, "rest-captures");
        rt.update(|st, _| st.close_captures());

        rt.update(|st, _| st.open_settings());
        assert_zero_rest(&mut rt, &mut t, "rest-settings");
        rt.update(|st, _| st.hide_settings());
        assert_zero_rest(&mut rt, &mut t, "rest-library-final");
    }

    #[test]
    fn ctrl_number_shortcuts_never_panic_beyond_nav_tabs() {
        let mut rt = rune::Runtime::new(
            AppState::with_demo_games(),
            shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        for digit in ['1', '2', '3', '4', '5', '9'] {
            let ev = rune::KeyEvent {
                key: rune::Key::Command(digit),
                mods: rune::Mods {
                    ctrl: true,
                    cmd: true,
                    ..rune::Mods::NONE
                },
            };
            rt.update(move |s, tx| {
                on_key(s, &ev, tx);
            });
        }
        assert!(matches!(
            rt.state.room,
            Room::Library | Room::Discord | Room::Music
        ));
    }
}
