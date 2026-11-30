use crate::media_state::{MusicNav, MusicPanel, MusicRoomState, MusicService, MusicTestUpdates};
use crate::shell;
use crate::state::{AppState, HostStatus, NoticeTone, Room};
use exo_rpc::{
    LyricsLine, MusicPlayback, PlayerArtist, PlayerCard, PlayerDevice, PlayerHeader, PlayerSection,
    PlayerTrack, PlayerViewData, RpcClient, SpotifyAudio, WirePreference,
};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

enum FakeReply {
    Result(Value),
    HostError(String),
}

struct FakeHost {
    calls: Calls,
    client: Arc<RpcClient>,
    app: App<AppState>,
}

impl FakeHost {
    fn start() -> Self {
        Self::with_responder(|_, _| FakeReply::Result(json!({ "ok": true })))
    }

    fn with_responder<F>(responder: F) -> Self
    where
        F: Fn(&str, &Value) -> FakeReply + Send + 'static,
    {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "exo-music-host-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let wide: Vec<u16> = OsStr::new(&format!(r"\\.\pipe\{name}"))
            .encode_wide()
            .chain(Some(0))
            .collect();
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                64 * 1024,
                64 * 1024,
                0,
                null(),
            )
        };
        assert_ne!(handle, INVALID_HANDLE_VALUE);
        let address = handle as usize;
        let calls: Calls = Calls::default();
        let seen = Arc::clone(&calls);
        std::thread::spawn(move || {
            let pipe = address as HANDLE;
            unsafe {
                ConnectNamedPipe(pipe, null_mut());
            }
            let mut pending = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let mut read = 0u32;
                let ok = unsafe {
                    ReadFile(
                        pipe,
                        chunk.as_mut_ptr(),
                        chunk.len() as u32,
                        &mut read,
                        null_mut(),
                    )
                };
                if ok == 0 || read == 0 {
                    break;
                }
                pending.extend_from_slice(&chunk[..read as usize]);
                while let Some(end) = pending.iter().position(|&b| b == b'\n') {
                    let line: Vec<u8> = pending.drain(..=end).collect();
                    let Ok(request) = serde_json::from_slice::<Value>(&line) else {
                        continue;
                    };
                    let id = request["id"].as_str().unwrap_or("0").to_string();
                    let method = request["method"].as_str().unwrap_or_default().to_string();
                    let params = request["params"].clone();
                    let answer = responder(&method, &params);
                    seen.lock().unwrap().push((method, params));
                    let reply = match answer {
                        FakeReply::Result(result) => format!(
                            "{}\n",
                            json!({
                                "version": 1,
                                "id": id,
                                "ok": true,
                                "result": result,
                            })
                        ),
                        FakeReply::HostError(error) => format!(
                            "{}\n",
                            json!({
                                "version": 1,
                                "id": id,
                                "ok": false,
                                "error": error,
                            })
                        ),
                    };
                    let mut written = 0u32;
                    unsafe {
                        WriteFile(
                            pipe,
                            reply.as_ptr(),
                            reply.len() as u32,
                            &mut written,
                            null_mut(),
                        );
                    }
                }
            }
            unsafe {
                CloseHandle(pipe);
            }
        });
        let client = RpcClient::connect_with_preference(
            &name,
            Duration::from_secs(3),
            WirePreference::Json,
            |_| {},
        )
        .expect("connect to the fake host");
        let app = App::new(AppSpec::new(
            "Exo music host test",
            (1280.0, 800.0),
            AppState::default,
            shell::view,
        ));
        Self { calls, client, app }
    }

    fn screen(&self, mut state: AppState) -> Screen<'_> {
        let updates: MusicTestUpdates = Arc::new(Mutex::new(Vec::new()));
        state.status = HostStatus::Connected;
        state.rpc = Some(Arc::clone(&self.client));
        state.handle = Some(self.app.handle());
        state.media.test_updates = Some(Arc::clone(&updates));
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        Screen {
            host: self,
            rt,
            updates,
            clock: 1.0,
        }
    }
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.client.close();
    }
}

struct Screen<'a> {
    host: &'a FakeHost,
    rt: Runtime<AppState>,
    updates: MusicTestUpdates,
    clock: f64,
}

impl Screen<'_> {
    fn drain(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut quiet = 0u32;
        while Instant::now() < deadline {
            let batch: Vec<_> = {
                let mut guard = self.updates.lock().unwrap();
                std::mem::take(&mut *guard)
            };
            if batch.is_empty() {
                quiet += 1;
                if quiet >= 8 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            } else {
                quiet = 0;
                for update in batch {
                    self.rt.update(|s, tx| {
                        let _ = update(s, tx);
                    });
                }
                self.step();
            }
        }
    }

    fn drain_until(&mut self, check: impl Fn(&AppState) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            let batch: Vec<_> = {
                let mut guard = self.updates.lock().unwrap();
                std::mem::take(&mut *guard)
            };
            if !batch.is_empty() {
                for update in batch {
                    self.rt.update(|s, tx| {
                        let _ = update(s, tx);
                    });
                }
                self.step();
            }
            if check(&self.rt.state) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for host reply update");
    }

    fn step(&mut self) {
        self.clock += 1.0;
        self.rt.frame(self.clock);
        self.rt.settle_all();
        self.clock += 1.0;
        self.rt.frame(self.clock);
    }

    fn shown(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn press_across(&mut self, key: &str, share: f32) {
        let (rect, _) = self
            .rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"));
        let (x, y) = (rect[0] + rect[2] * share, rect[1] + rect[3] * 0.5);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.step();
    }

    fn press(&mut self, key: &str) {
        self.press_across(key, 0.5);
    }

    fn element(&self, key: &str) -> rune::ElementInfo {
        self.rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    }

    fn a11y(&self, key: &str) -> Value {
        let tree: Value = serde_json::from_str(&self.rt.a11y_json()).expect("a11y json");
        let suffix = format!("/{key}");
        tree.as_array()
            .into_iter()
            .flatten()
            .find(|node| node["p"].as_str().is_some_and(|p| p.ends_with(&suffix)))
            .cloned()
            .unwrap_or_else(|| panic!("no accessibility node for {key}"))
    }

    fn a11y_toggle(&self, key: &str) -> Option<bool> {
        let node = self.a11y(key);
        node["pr"]
            .as_str()
            .or_else(|| node["c"].as_str())
            .map(|v| v == "true")
    }

    fn slider_value(&self, label: &str) -> String {
        self.rt
            .accessibility_tree()
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == rune::accesskit::Role::Slider && node.label() == Some(label)
            })
            .and_then(|(_, node)| node.value().map(str::to_string))
            .unwrap_or_else(|| panic!("no value text on the {label} slider"))
    }

    fn forget(&self) {
        std::thread::sleep(Duration::from_millis(120));
        self.host.calls.lock().unwrap().clear();
    }

    fn sent(&self, method: &str, fragments: &[&str]) -> Value {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let calls = self.host.calls.lock().unwrap().clone();
            let hit = calls.iter().find(|(name, params)| {
                let body = params.to_string();
                name == method && fragments.iter().all(|f| body.contains(f))
            });
            if let Some((_, params)) = hit {
                return params.clone();
            }
            assert!(
                Instant::now() < deadline,
                "expected {method} with {fragments:?}, host saw {calls:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn requests(&self, method_suffix: &str) -> Vec<(String, Value)> {
        std::thread::sleep(Duration::from_millis(120));
        self.host
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name.ends_with(method_suffix))
            .cloned()
            .collect()
    }
}

fn card(service: &str, kind: &str, id: &str, title: &str) -> PlayerCard {
    PlayerCard {
        uri: format!("{service}:{kind}:{id}"),
        kind: kind.into(),
        title: title.into(),
        subtitle: "Ember Foundry".into(),
        ..Default::default()
    }
}

fn track(index: usize) -> PlayerTrack {
    PlayerTrack {
        uri: format!("spotify:track:{index}"),
        uid: format!("uid-{index}"),
        title: format!("Silver Path {index}"),
        artists: vec![PlayerArtist {
            uri: "spotify:artist:1".into(),
            name: "Ember Foundry".into(),
        }],
        duration_ms: 200_000.0,
        playable: true,
        ..Default::default()
    }
}

fn playing(service: MusicService) -> AppState {
    let id = service.id();
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_service = service;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_nav = MusicNav::Home;
    s.media.music_recent = vec![card(id, "album", "recent", "Underworld Sessions")];
    s.media.music_home_sections = vec![PlayerSection {
        title: "Made for you".into(),
        items: vec![card(id, "playlist", "mix", "Boss fights")],
        ..Default::default()
    }];
    s.media.music_library_loaded = true;
    s.media.music_library = vec![card(id, "playlist", "mine", "Ranked grind")];
    s.media.music_can_shuffle = true;
    s.media.music_can_repeat = true;
    s.media.music_shuffle = false;
    s.media.music_repeat = 0;
    s.media.music_liked = false;
    s.media.music_muted = false;
    s.media.music_volume = 0.6;
    s.media.music_volume_known = true;
    s.media.music_track_uri = format!("{id}:track:1");
    s.media.playback = Some(MusicPlayback {
        provider: id.into(),
        title: "Silver Path".into(),
        artist: "Ember Foundry".into(),
        status: "playing".into(),
        position_ms: Some(40_000),
        duration_ms: Some(200_000),
        can_seek: true,
        can_play: true,
        can_pause: true,
        can_prev: true,
        can_next: true,
        ..Default::default()
    });
    s
}

fn album_page(service: MusicService) -> AppState {
    let id = service.id();
    let mut s = playing(service);
    let uri = format!("{id}:album:1");
    s.media.music_nav = MusicNav::Collection {
        uri: uri.clone(),
        kind: "album".into(),
        title: "Underworld Sessions".into(),
        edit: false,
    };
    s.media.music_page_data = Some(PlayerViewData {
        header: Some(PlayerHeader {
            uri: uri.clone(),
            title: "Underworld Sessions".into(),
            ..Default::default()
        }),
        context_uri: Some(uri),
        tracks: (0..4).map(track).collect(),
        ..Default::default()
    });
    s
}

#[test]
fn transport_controls_send_what_they_show() {
    let host = FakeHost::start();
    let mut screen = host.screen(playing(MusicService::Spotify));
    for (key, action) in [
        ("music-toggle", "toggle"),
        ("music-prev", "previous"),
        ("music-next", "next"),
    ] {
        screen.forget();
        screen.press(key);
        screen.sent("music.control", &[action]);
    }
    for (key, action) in [
        ("music-shuffle", "shuffle"),
        ("music-repeat", "repeat"),
        ("music-bar-like", "like"),
    ] {
        assert_eq!(screen.a11y(key)["pr"], "false", "{key}");
        screen.forget();
        screen.press(key);
        screen.sent("spotify.act", &[action]);
        assert_eq!(screen.a11y(key)["pr"], "true", "{key}");
    }
    assert_eq!(screen.a11y("music-mute")["pr"], "false");
    screen.forget();
    screen.press("music-mute");
    let muted = screen.sent("music.volume", &["level"]);
    assert_eq!(muted["level"].as_f64(), Some(0.0));
    assert_eq!(screen.a11y("music-mute")["pr"], "true");
}

#[test]
fn sliders_seek_and_set_volume_and_say_their_value() {
    let host = FakeHost::start();
    let mut screen = host.screen(playing(MusicService::Spotify));
    let time = screen.slider_value("Seek");
    assert!(time.contains("0:4") && time.contains("3:20"), "{time}");
    let volume = screen.slider_value("Music volume");
    assert!(volume.contains("60"), "{volume}");

    screen.forget();
    screen.press_across("music-bar-seek", 0.75);
    let seek = screen.sent("music.control", &["seek"]);
    let at = seek["positionMs"].as_f64().expect("seek position");
    assert!((130_000.0..=170_000.0).contains(&at), "{at}");

    screen.forget();
    screen.press_across("music-bar-vol-slider", 0.25);
    let set = screen.sent("music.volume", &["level"]);
    let level = set["level"].as_f64().expect("volume level");
    assert!((0.12..=0.38).contains(&level), "{level}");
}

#[test]
fn bar_panels_and_immersive_open_from_their_buttons() {
    let host = FakeHost::start();
    let mut screen = host.screen(playing(MusicService::Spotify));
    for (key, panel) in [
        ("music-panel-np", MusicPanel::NowPlaying),
        ("music-panel-queue", MusicPanel::Queue),
        ("music-panel-devices", MusicPanel::Devices),
    ] {
        screen.press(key);
        assert_eq!(screen.rt.state.media.music_panel, Some(panel), "{key}");
        screen.press(key);
        assert_eq!(screen.rt.state.media.music_panel, None, "{key} closes");
    }
    screen.sent("spotify.view", &["queue"]);
    screen.sent("spotify.view", &["devices"]);
    assert!(
        screen
            .element("music-bar-art")
            .label
            .is_some_and(|l| l.starts_with("Silver Path"))
    );
    screen.press("music-bar-art");
    assert!(screen.rt.state.media.music_immersion);
}

#[test]
fn home_play_and_open_reach_the_host() {
    let host = FakeHost::start();
    let mut screen = host.screen(playing(MusicService::Spotify));
    screen.forget();
    screen.press("music-recent-play-0");
    screen.sent("spotify.act", &["play", "spotify:album:recent"]);
    screen.forget();
    screen.press_across("music-card-0-0", 0.3);
    assert!(matches!(
        screen.rt.state.media.music_nav,
        MusicNav::Collection { ref uri, .. } if uri == "spotify:playlist:mix"
    ));
    screen.sent("spotify.view", &["spotify:playlist:mix"]);
}

#[test]
fn signed_out_offers_only_sign_in_and_a_service_change() {
    let host = FakeHost::start();
    let mut state = playing(MusicService::Spotify);
    state.media.music_room_state = MusicRoomState::SignedOut;
    state.media.playback = None;
    let mut screen = host.screen(state);
    for key in [
        "music-transport",
        "music-nav",
        "music-search-input",
        "music-recent-0",
    ] {
        assert!(!screen.shown(key), "{key} must be hidden while signed out");
    }
    screen.forget();
    screen.press("music-sign-in-btn");
    screen.sent("music.signIn", &["spotify"]);

    let host = FakeHost::start();
    let mut state = playing(MusicService::Apple);
    state.media.music_room_state = MusicRoomState::SignedOut;
    state.media.playback = None;
    let mut screen = host.screen(state);
    assert!(!screen.rt.state.settings_open);
    screen.press("music-change-service");
    assert!(screen.rt.state.settings_open);
}

#[test]
fn youtube_with_an_empty_library_hides_what_it_cannot_do() {
    let host = FakeHost::start();
    let mut state = playing(MusicService::YouTube);
    state.media.music_library = Vec::new();
    let mut screen = host.screen(state);
    for key in ["music-panel-devices", "music-nav-radio"] {
        assert!(!screen.shown(key), "{key} is not a YouTube Music feature");
    }
    assert_eq!(
        screen.element("music-lib-create").label.as_deref(),
        Some("New playlist")
    );
    screen.forget();
    screen.press("music-bar-dislike");
    screen.sent("ytmusic.act", &["dislike"]);
    screen.forget();
    screen.press("music-lib-create");
    assert!(screen.rt.state.media.music_menu.is_none());
    let acts = screen.requests(".act");
    assert!(
        acts.is_empty(),
        "naming a playlist waits for the name: {acts:?}"
    );
    assert!(screen.rt.state.media.music_playlist_sheet.is_some());

    let host = FakeHost::start();
    let mut screen = host.screen(album_page(MusicService::YouTube));
    assert!(!screen.shown("music-page-station"));
    screen.forget();
    screen.press("music-page-play");
    screen.sent("ytmusic.act", &["play", "youtube:album:1"]);
}

#[test]
fn a_track_without_art_still_plays_shuffles_and_saves() {
    let host = FakeHost::start();
    let mut screen = host.screen(album_page(MusicService::Spotify));
    assert!(!crate::music::over_art(&screen.rt.state));
    screen.forget();
    screen.press("music-page-play");
    screen.sent("spotify.act", &["play", "spotify:album:1"]);
    screen.forget();
    screen.press("music-page-shuffle-btn");
    screen.sent("spotify.act", &["shuffle"]);
    screen.sent("spotify.act", &["play", "spotify:album:1"]);
    assert_eq!(screen.a11y("music-page-save")["pr"], "false");
    screen.forget();
    screen.press("music-page-save");
    screen.sent("spotify.act", &["spotify:album:1"]);
    assert_eq!(screen.a11y("music-page-save")["pr"], "true");
    screen.forget();
    screen.press_across("music-page-track-2", 0.25);
    screen.sent("spotify.act", &["play", "spotify:track:2"]);
    screen.press("music-page-more-btn");
    assert!(screen.rt.state.media.music_menu.is_some());
}

#[test]
fn nothing_playing_disables_the_transport_with_a_reason() {
    let host = FakeHost::start();
    let mut state = playing(MusicService::Spotify);
    state.media.playback = None;
    state.media.music_track_uri = String::new();
    state.media.music_can_shuffle = false;
    state.media.music_can_repeat = false;
    state.media.music_recent = Vec::new();
    state.media.music_home_sections = Vec::new();
    state.media.music_queue_history = Vec::new();
    state.media.music_last_play_request = None;
    state.media.music_library = Vec::new();
    let mut screen = host.screen(state);
    assert!(
        screen.rt.state.music_fallback_play_target().is_none(),
        "the case under test has nothing to fall back to"
    );
    assert!(!screen.shown("music-bar-like"));
    screen.forget();
    for key in [
        "music-shuffle",
        "music-prev",
        "music-toggle",
        "music-next",
        "music-repeat",
    ] {
        assert!(
            screen.element(key).help.is_some_and(|why| !why.is_empty()),
            "{key} needs a reason"
        );
        screen.press(key);
    }
    screen.press_across("music-bar-seek", 0.5);
    let controls = screen.requests("music.control");
    assert!(controls.is_empty(), "{controls:?}");
    let acts = screen.requests(".act");
    assert!(acts.is_empty(), "{acts:?}");
    screen.press("music-mute");
    screen.sent("music.volume", &["level"]);
}

#[test]
fn playback_on_another_device_can_be_brought_here() {
    let host = FakeHost::start();
    let mut state = playing(MusicService::Spotify);
    state.media.music_elsewhere_device_id = Some("kitchen-speaker".into());
    let mut screen = host.screen(state);
    screen.forget();
    screen.press("music-play-here");
    screen.sent("spotify.act", &["transfer", "kitchen-speaker"]);
}

#[test]
fn mini_player_controls_reach_the_host_and_name_the_song_first() {
    let host = FakeHost::start();
    let mut state = playing(MusicService::Spotify);
    state.room = Room::Library;
    let mut screen = host.screen(state);
    assert!(
        screen
            .element("mini-open-music")
            .label
            .is_some_and(|l| l.starts_with("Silver Path"))
    );
    screen.forget();
    screen.press("mini-toggle");
    screen.sent("music.control", &["toggle"]);
    screen.forget();
    screen.press("mini-mute");
    screen.sent("music.volume", &["level"]);
    screen.press_across("mini-open-music", 0.2);
    assert_eq!(screen.rt.state.room, Room::Music);
}

#[test]
fn queue_rows_move_remove_and_clear_what_they_name() {
    let host = FakeHost::start();
    let mut state = playing(MusicService::Spotify);
    state.media.music_panel = Some(MusicPanel::Queue);
    state.media.music_queue_data = Some(PlayerViewData {
        current: Some(track(0)),
        queued: (1..4).map(track).collect(),
        ..Default::default()
    });
    let mut screen = host.screen(state);
    assert!(
        screen
            .element("music-q-up-0")
            .help
            .is_some_and(|why| why.ends_with("Already first"))
    );
    screen.forget();
    screen.press("music-q-up-0");
    let moved = screen.requests(".act");
    assert!(moved.is_empty(), "{moved:?}");
    screen.press("music-q-dn-0");
    screen.sent("spotify.act", &["queueMove", "spotify:track:1"]);
    screen.forget();
    screen.press("music-q-rm-1");
    screen.sent("spotify.act", &["dequeue", "spotify:track:2"]);
    screen.forget();
    screen.press_across("music-q-item-2", 0.2);
    screen.sent("spotify.act", &["spotify:track:3"]);
}

#[test]
fn device_rows_move_playback_and_show_which_one_plays() {
    let host = FakeHost::start();
    let mut state = playing(MusicService::Spotify);
    state.media.music_panel = Some(MusicPanel::Devices);
    state.media.music_devices_loaded = true;
    state.media.music_devices = vec![
        PlayerDevice {
            id: "this-pc".into(),
            name: "Desk".into(),
            local: true,
            active: true,
            ..Default::default()
        },
        PlayerDevice {
            id: "kitchen".into(),
            name: "Kitchen speaker".into(),
            ..Default::default()
        },
    ];
    let mut screen = host.screen(state);
    assert_eq!(screen.a11y_toggle("music-device-0"), Some(true));
    assert_eq!(screen.a11y_toggle("music-device-1"), Some(false));
    screen.forget();
    screen.press("music-device-1");
    screen.sent("spotify.act", &["transfer", "kitchen"]);
}

#[test]
fn lyric_lines_seek_and_sound_switches_save() {
    let host = FakeHost::start();
    let mut state = playing(MusicService::Spotify);
    state.media.music_panel = Some(MusicPanel::NowPlaying);
    state.media.music_lyrics_synced = true;
    state.media.music_lyrics_lines = vec![
        LyricsLine {
            start: 1_000.0,
            text: "Walk the silver path".into(),
            words: Vec::new(),
            agent: None,
        },
        LyricsLine {
            start: 90_000.0,
            text: "Home past the ridge".into(),
            words: Vec::new(),
            agent: None,
        },
    ];
    let mut screen = host.screen(state);
    screen.forget();
    screen.press("music-lyric-1");
    let seek = screen.sent("music.control", &["seek"]);
    assert_eq!(seek["positionMs"].as_f64(), Some(90_000.0));

    let host = FakeHost::start();
    let mut state = playing(MusicService::Spotify);
    state.media.music_panel = Some(MusicPanel::Sound);
    state.media.music_sound_spotify = Some(SpotifyAudio {
        quality: Some(4),
        ..Default::default()
    });
    let mut screen = host.screen(state);
    screen.forget();
    assert_eq!(screen.a11y_toggle("music-sound-gapless"), Some(false));
    screen.press("music-sound-gapless");
    screen.sent("spotify.act", &["audio", "gapless"]);
    assert_eq!(screen.a11y_toggle("music-sound-gapless"), Some(true));
}

#[test]
fn tabs_search_and_the_service_menu_load_from_the_host() {
    let host = FakeHost::start();
    let mut screen = host.screen(playing(MusicService::Spotify));
    screen.press("music-nav-library");
    assert_eq!(screen.rt.state.media.music_nav, MusicNav::Library);
    screen.forget();
    screen.press("music-lib-play-0");
    screen.sent("spotify.act", &["play", "spotify:playlist:mine"]);
    screen.press("music-nav-songs");
    assert_eq!(screen.rt.state.media.music_nav, MusicNav::Songs);
    screen.sent("spotify.view", &[]);

    screen.forget();
    screen.rt.update(|s, tx| {
        s.media.music_search_edit = TextEdit::new("silver");
        tx.focus("music-search-input", true);
    });
    screen.step();
    screen.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    screen.step();
    assert_eq!(screen.rt.state.media.music_nav, MusicNav::Search);
    screen.sent("spotify.view", &["silver"]);

    assert_eq!(
        screen.rt.state.media.music_last_play_request.as_deref(),
        Some("spotify:playlist:mine")
    );
    screen.rt.update(|s, _| {
        s.media.music_track_uri = "spotify:track:1".into();
        s.media.music_player_title = Some("Silver Path".into());
        s.media.music_player_image = Some("https://i.scdn.co/image/silver".into());
        s.media.music_player_artists = track(1).artists;
        s.media.music_liked = true;
        s.media.music_shuffle = true;
        s.media.music_repeat = 2;
        s.media.music_elsewhere_device_id = Some("kitchen".into());
        s.media.music_home_pending = Some(vec![PlayerSection {
            title: "Made for you".into(),
            items: vec![card("spotify", "playlist", "later", "Late mix")],
            ..Default::default()
        }]);
        s.media.music_recent_pending = Some(vec![card("spotify", "album", "later", "Late album")]);
    });
    screen.step();
    assert!(screen.shown("music-bar-like"));

    screen.forget();
    screen.press("music-service");
    screen.press("music-service-apple");
    assert_eq!(screen.rt.state.media.music_service, MusicService::Apple);
    assert!(screen.rt.state.media.music_page_data.is_none());
    screen.sent("applemusic.start", &[]);
    screen.requests("applemusic.start");
    screen.step();
    let fallback = screen.rt.state.music_fallback_play_target();
    assert!(fallback.is_none(), "{fallback:?}");
    let media = &screen.rt.state.media;
    assert_eq!(media.music_last_play_request, None);
    assert_eq!(media.music_track_uri, "");
    assert_eq!(media.music_player_title, None);
    assert_eq!(media.music_player_image, None);
    assert!(media.music_player_artists.is_empty());
    assert!(!media.music_liked && !media.music_shuffle);
    assert_eq!(media.music_repeat, 0);
    assert_eq!(media.music_elsewhere_device_id, None);

    screen.rt.update(|s, _| {
        s.media.music_room_state = MusicRoomState::Running;
        s.apply_music_home_sections(
            vec![PlayerSection {
                title: "Made for you".into(),
                items: vec![card("apple", "playlist", "mix", "Boss fights")],
                ..Default::default()
            }],
            true,
        );
    });
    screen.step();
    assert!(!screen.shown("music-bar-like"));
    screen.forget();
    screen.press("music-toggle");
    screen.sent("applemusic.act", &["play", "apple:playlist:mix"]);
    let acts = screen.requests("applemusic.act");
    assert!(
        acts.iter()
            .all(|(_, params)| !params.to_string().contains("spotify:")),
        "{acts:?}"
    );
}

#[test]
fn the_error_screen_retries_the_service() {
    let host = FakeHost::start();
    let mut state = playing(MusicService::Apple);
    state.media.music_room_state = MusicRoomState::Error("Apple Music stopped.".into());
    state.media.playback = None;
    state
        .settings
        .ui_prefs
        .insert("exo.musicWebService".into(), "apple".into());
    let mut screen = host.screen(state);
    assert!(!screen.shown("music-transport"));
    screen.forget();
    screen.press("music-retry-btn");
    screen.sent("applemusic.start", &[]);
}

#[test]
fn failed_transport_seek_and_volume_replies_surface_errors_and_refresh_playback() {
    let playback_truth = json!({
        "ok": true,
        "playback": {
            "provider": "spotify",
            "source": "page",
            "status": "playing",
            "title": "Silver Path",
            "artist": "Ember Foundry",
            "positionMs": 40000,
            "durationMs": 200000,
            "canSeek": true,
            "canPlay": true,
            "canPause": true,
            "canPrev": true,
            "canNext": true,
        }
    });
    let host = FakeHost::with_responder(move |method, params| match method {
        "music.control" => match params["action"].as_str() {
            Some("toggle") => FakeReply::Result(json!({
                "ok": false,
                "cause": "another-device",
                "deviceId": "kitchen",
                "message": "Spotify is playing on Kitchen speaker.",
            })),
            Some("next") => FakeReply::Result(json!({ "ok": false })),
            Some("previous") => FakeReply::HostError("pipe fault".into()),
            Some("seek") => FakeReply::HostError("seek rejected".into()),
            _ => FakeReply::Result(json!({ "ok": false })),
        },
        "music.volume" => FakeReply::Result(json!({
            "ok": false,
            "message": "Volume control unavailable.",
        })),
        "music.playback" => FakeReply::Result(playback_truth.clone()),
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    let mut screen = host.screen(playing(MusicService::Spotify));

    screen.forget();
    screen.press("music-toggle");
    screen.sent("music.control", &["toggle"]);
    screen.drain_until(|s| s.media.music_elsewhere_device_id.as_deref() == Some("kitchen"));
    assert!(screen.shown("music-play-here"));
    assert_eq!(
        screen
            .rt
            .state
            .media
            .music_bar_failed
            .as_ref()
            .map(|(m, _)| m.as_str()),
        Some("Spotify is playing on Kitchen speaker.")
    );
    screen.sent("music.playback", &[]);
    screen.drain();
    assert_eq!(
        screen
            .rt
            .state
            .media
            .playback
            .as_ref()
            .map(|p| p.status.as_str()),
        Some("playing")
    );

    screen.forget();
    screen.press("music-next");
    screen.sent("music.control", &["next"]);
    screen.drain_until(|s| {
        s.media
            .music_bar_failed
            .as_ref()
            .is_some_and(|(m, _)| m.contains("Couldn’t control playback"))
    });
    assert!(screen.shown("music-bar-detail"));

    screen.forget();
    screen.press("music-prev");
    screen.sent("music.control", &["previous"]);
    screen.drain_until(|s| {
        s.media
            .music_bar_failed
            .as_ref()
            .is_some_and(|(m, _)| m.contains("Couldn’t control playback"))
    });
    screen.sent("music.playback", &[]);

    screen.forget();
    screen.press_across("music-bar-seek", 0.75);
    screen.sent("music.control", &["seek"]);
    screen.drain_until(|s| {
        s.media
            .music_bar_failed
            .as_ref()
            .is_some_and(|(m, _)| m.contains("position"))
    });
    screen.sent("music.playback", &[]);
    screen.drain();
    assert_eq!(
        screen
            .rt
            .state
            .media
            .playback
            .as_ref()
            .and_then(|p| p.position_ms),
        Some(40_000)
    );

    screen.forget();
    screen.press("music-mute");
    screen.sent("music.volume", &["level"]);
    screen.drain_until(|s| {
        !s.media.music_muted
            && s.media
                .music_bar_failed
                .as_ref()
                .is_some_and(|(m, _)| m == "Volume control unavailable.")
    });
    assert!((screen.rt.state.media.music_volume - 0.6).abs() < 0.01);
}

#[test]
fn failed_mini_player_replies_push_notices_and_revert_state() {
    let playback_truth = json!({
        "ok": true,
        "playback": {
            "provider": "spotify",
            "source": "page",
            "status": "playing",
            "title": "Silver Path",
            "artist": "Ember Foundry",
            "positionMs": 40000,
            "durationMs": 200000,
            "canSeek": true,
            "canPlay": true,
            "canPause": true,
            "canPrev": true,
            "canNext": true,
        }
    });
    let host = FakeHost::with_responder(move |method, params| match method {
        "music.control" => match params["action"].as_str() {
            Some("toggle") => FakeReply::Result(json!({ "ok": false })),
            Some("seek") => FakeReply::HostError("seek transport failed".into()),
            _ => FakeReply::Result(json!({ "ok": false })),
        },
        "music.volume" => FakeReply::HostError("volume transport failed".into()),
        "music.playback" => FakeReply::Result(playback_truth.clone()),
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    let mut state = playing(MusicService::Spotify);
    state.room = Room::Library;
    let mut screen = host.screen(state);

    screen.forget();
    screen.press("mini-toggle");
    screen.sent("music.control", &["toggle"]);
    screen.drain_until(|s| !s.notices.is_empty());
    assert!(
        screen
            .rt
            .state
            .notices
            .iter()
            .any(|n| n.tone == NoticeTone::Bad && n.text.contains("Couldn’t control playback"))
    );
    screen.sent("music.playback", &[]);
    screen.drain();
    assert_eq!(
        screen
            .rt
            .state
            .media
            .playback
            .as_ref()
            .map(|p| p.status.as_str()),
        Some("playing")
    );

    screen.rt.update(|s, _| s.notices.clear());
    screen.forget();
    screen.press_across("mini-seek", 0.75);
    screen.sent("music.control", &["seek"]);
    screen.drain_until(|s| !s.notices.is_empty());
    assert!(
        screen
            .rt
            .state
            .notices
            .iter()
            .any(|n| n.tone == NoticeTone::Bad && n.text.contains("position"))
    );
    screen.sent("music.playback", &[]);
    screen.drain();
    assert_eq!(
        screen
            .rt
            .state
            .media
            .playback
            .as_ref()
            .and_then(|p| p.position_ms),
        Some(40_000)
    );

    screen.rt.update(|s, _| s.notices.clear());
    screen.forget();
    screen.press("mini-mute");
    screen.sent("music.volume", &["level"]);
    screen.drain_until(|s| !s.notices.is_empty() && !s.media.music_muted);
    assert!(
        screen
            .rt
            .state
            .notices
            .iter()
            .any(|n| n.tone == NoticeTone::Bad && n.text.contains("music volume"))
    );
    assert!((screen.rt.state.media.music_volume - 0.6).abs() < 0.01);
}

#[test]
fn failed_act_and_view_replies_keep_errors_visible_and_allow_retry() {
    let host = FakeHost::with_responder(|method, params| match method {
        "spotify.act" => match params["action"].as_str() {
            Some("play") => FakeReply::Result(json!({
                "ok": false,
                "message": "Track unavailable right now.",
            })),
            Some("transfer") => FakeReply::Result(json!({
                "ok": false,
                "message": "Kitchen speaker did not respond.",
            })),
            Some("jamStart") => FakeReply::Result(json!({
                "ok": false,
                "message": "Jam could not start.",
            })),
            _ => FakeReply::HostError("act failed".into()),
        },
        "spotify.view" => match params["view"].as_str() {
            Some("lyrics") => FakeReply::Result(json!({ "ok": false, "message": "" })),
            Some("library") => FakeReply::Result(json!({ "ok": false, "message": "   " })),
            Some("songs") => FakeReply::HostError("songs offline".into()),
            Some("playlist") => FakeReply::Result(json!({ "ok": false })),
            Some("player") => FakeReply::Result(json!({
                "ok": true,
                "data": { "shuffle": false, "repeat": 0 },
            })),
            _ => FakeReply::Result(json!({ "ok": false })),
        },
        "music.signIn" => FakeReply::HostError("browser failed".into()),
        _ => FakeReply::Result(json!({ "ok": true })),
    });

    let mut state = playing(MusicService::Spotify);
    state.media.music_elsewhere_device_id = Some("kitchen".into());
    let mut screen = host.screen(state);

    screen.forget();
    screen.press("music-recent-play-0");
    screen.sent("spotify.act", &["play", "spotify:album:recent"]);
    screen.drain_until(|s| {
        s.media
            .music_bar_failed
            .as_ref()
            .is_some_and(|(m, _)| m == "Track unavailable right now.")
    });

    screen.forget();
    screen.press("music-shuffle");
    screen.sent("spotify.act", &["shuffle"]);
    screen.drain_until(|s| {
        !s.media.music_shuffle
            && s.media
                .music_bar_failed
                .as_ref()
                .is_some_and(|(m, _)| m.contains("couldn’t complete"))
    });
    screen.sent("spotify.view", &["player"]);

    screen.forget();
    screen.press("music-play-here");
    screen.sent("spotify.act", &["transfer", "kitchen"]);
    screen.drain_until(|s| {
        s.media.music_devices_error.as_deref() == Some("Kitchen speaker did not respond.")
    });
    assert_eq!(
        screen.rt.state.media.music_elsewhere_device_id.as_deref(),
        Some("kitchen")
    );
    assert_eq!(
        screen
            .rt
            .state
            .media
            .music_bar_failed
            .as_ref()
            .map(|(m, _)| m.as_str()),
        Some("Kitchen speaker did not respond.")
    );

    screen.forget();
    screen
        .rt
        .update(|s, _| s.music_jam_action("jamStart", json!({})));
    screen.sent("spotify.act", &["jamStart"]);
    screen.drain_until(|s| !s.media.music_jam_busy);
    assert_eq!(
        screen.rt.state.media.music_jam_error.as_deref(),
        Some("Jam could not start.")
    );

    screen.forget();
    screen
        .rt
        .update(|s, _| s.load_music_lyrics("spotify:track:1"));
    screen.sent("spotify.view", &["lyrics", "spotify:track:1"]);
    screen.drain_until(|s| !s.media.music_lyrics_loading);
    assert_eq!(
        screen.rt.state.media.music_lyrics_error.as_deref(),
        Some("Couldn’t load lyrics. Try again.")
    );
    screen.forget();
    screen
        .rt
        .update(|s, _| s.load_music_lyrics("spotify:track:1"));
    screen.sent("spotify.view", &["lyrics", "spotify:track:1"]);
    screen.drain();

    screen.forget();
    screen.press("music-nav-library");
    screen.sent("spotify.view", &["library"]);
    screen.drain_until(|s| s.media.music_library_error.is_some());
    assert!(
        screen
            .rt
            .state
            .media
            .music_library_error
            .as_deref()
            .is_some_and(|m| !m.trim().is_empty())
    );

    screen.forget();
    screen.press("music-nav-songs");
    screen.sent("spotify.view", &["songs"]);
    screen.drain_until(|s| s.media.music_songs_error.is_some());
    assert!(
        screen
            .rt
            .state
            .media
            .music_songs_error
            .as_deref()
            .is_some_and(|m| m.contains("couldn’t load your songs"))
    );
    screen.forget();
    screen.press("music-songs-retry");
    screen.sent("spotify.view", &["songs"]);
    screen.drain();

    screen.forget();
    screen.rt.update(|s, _| {
        s.music_open_nav(MusicNav::Collection {
            uri: "spotify:playlist:mix".into(),
            kind: "playlist".into(),
            title: "Boss fights".into(),
            edit: false,
        });
    });
    screen.sent("spotify.view", &["spotify:playlist:mix"]);
    screen.drain_until(|s| s.media.music_page_error.is_some());
    assert!(
        screen
            .rt
            .state
            .media
            .music_page_error
            .as_deref()
            .is_some_and(|m| m.contains("couldn’t load this page"))
    );

    let mut signed_out = playing(MusicService::Spotify);
    signed_out.media.music_room_state = MusicRoomState::SignedOut;
    signed_out.media.playback = None;
    let mut sign_screen = host.screen(signed_out);
    sign_screen.forget();
    sign_screen.press("music-sign-in-btn");
    sign_screen.sent("music.signIn", &["spotify"]);
    sign_screen.drain_until(|s| !s.media.music_sign_in_busy);
    assert!(!sign_screen.rt.state.media.music_sign_in_pending);
    assert!(
        sign_screen
            .rt
            .state
            .media
            .music_sign_in_message
            .as_deref()
            .is_some_and(|m| m.contains("could not start sign-in"))
    );
}
