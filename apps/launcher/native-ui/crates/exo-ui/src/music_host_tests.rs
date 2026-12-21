use crate::media_state::{MusicNav, MusicPanel, MusicRoomState, MusicService, MusicTestUpdates};
use crate::shell;
use crate::state::{AppState, HostStatus, Room};
use exo_rpc::{
    LyricsLine, MusicPlayback, PlayerArtist, PlayerCard, PlayerDevice, PlayerHeader, PlayerSection,
    PlayerTrack, PlayerViewData, RpcClient, SpotifyAudio, WirePreference,
};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

    fn open_player(&mut self) {
        self.press("music-bar-art");
        assert!(
            self.rt.state.media.music_immersion,
            "the art opens the player"
        );
        self.step();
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
                node.role() == rune::rune_a11y::Role::Slider && node.label() == Some(label)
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
    for (key, action) in [("music-toggle", "toggle"), ("music-next", "next")] {
        screen.forget();
        screen.press(key);
        screen.sent("music.control", &[action]);
    }
    for (key, action) in [
        ("music-more-shuffle", "shuffle"),
        ("music-more-repeat", "repeat"),
        ("music-more-like", "like"),
    ] {
        screen.press("music-more");
        assert!(screen.shown(key), "{key}");
        screen.forget();
        screen.press(key);
        screen.sent("spotify.act", &[action]);
    }
    assert!(screen.rt.state.media.music_shuffle);
    assert_eq!(screen.rt.state.media.music_repeat, 1);
    assert!(screen.rt.state.media.music_liked);
    screen.open_player();
    screen.forget();
    screen.press("music-immersion-prev");
    screen.sent("music.control", &["previous"]);
    assert_eq!(screen.a11y("music-immersion-mute")["pr"], "false");
    screen.forget();
    screen.press("music-immersion-mute");
    let muted = screen.sent("music.volume", &["level"]);
    assert_eq!(muted["level"].as_f64(), Some(0.0));
    assert_eq!(screen.a11y("music-immersion-mute")["pr"], "true");
}

#[test]
fn top_bar_and_dock_volume_send_drag_wheel_and_mute_to_the_music_host() {
    for (room, slider, mute, compact) in [
        (
            Room::Library,
            "mini-volume-slider",
            "mini-mute",
            "mini-volume",
        ),
        (
            Room::Music,
            "music-dock-volume-slider",
            "music-dock-mute",
            "music-dock-volume",
        ),
    ] {
        let host = FakeHost::start();
        let mut s = playing(MusicService::Spotify);
        if room == Room::Library {
            let track = s.media.playback.as_mut().unwrap();
            track.title = "Intro".into();
            track.artist = "M83".into();
        }
        s.room = room;
        let mut screen = host.screen(s);
        if room == Room::Library {
            for (w, h) in [
                (1280.0, 720.0),
                (1920.0, 1080.0),
                (2560.0, 1440.0),
                (3440.0, 1440.0),
            ] {
                screen.rt.set_viewport((w, h), 1.0);
                screen.step();
                assert!(screen.shown("mini-volume"), "{w}");
                assert!(!screen.shown("mini-volume-slider"), "{w}");
                let rail = screen.rt.presented("mini-seek/bar").unwrap().0;
                assert!((140.0..=320.0).contains(&rail[2]), "{w}: {rail:?}");
            }
            screen.rt.set_viewport((1920.0, 1080.0), 1.0);
            screen.step();
            assert!(screen.shown("mini-like") && screen.shown("mini-remaining"));
            assert!(!screen.shown("mini-volume-slider"));
            screen.press("mini-volume");
            assert!(screen.shown("music-volume-popover"));
        }
        let rect = screen.rt.presented(slider).expect(slider).0;
        assert!((rect[2] - 96.0).abs() < 1.0);
        screen.forget();
        let y = rect[1] + rect[3] * 0.5;
        screen.rt.pointer_down(rect[0] + rect[2] * 0.6, y);
        screen.rt.pointer_move(rect[0] + rect[2] * 0.25, y);
        screen.rt.pointer_up(rect[0] + rect[2] * 0.25, y);
        screen.step();
        screen.sent("music.volume", &["level"]);
        let (_, set) = screen
            .requests("music.volume")
            .pop()
            .expect("final drag request");
        assert!((set["level"].as_f64().unwrap() - 0.25).abs() < 0.01);
        assert!(screen.slider_value("Music volume").contains("25"));
        for (key, pct) in [(slider, 30), (mute, 35)] {
            screen.forget();
            let (x, y) = screen.rt.find(key).unwrap();
            screen
                .rt
                .wheel_event(rune::WheelEvent::new(0.0, 120.0).at(x, y));
            screen.step();
            let set = screen.sent("music.volume", &["level"]);
            assert_eq!(set["level"].as_f64(), Some(pct as f64 / 100.0));
            assert!(
                screen
                    .slider_value("Music volume")
                    .contains(&pct.to_string())
            );
        }
        screen.forget();
        screen.press(mute);
        assert_eq!(
            screen.sent("music.volume", &["level"])["level"].as_f64(),
            Some(0.0)
        );
        assert_eq!(screen.a11y(mute)["pr"], "true");
        if room == Room::Library {
            screen.rt.key(rune::Key::Escape.into());
            screen.step();
            assert!(!screen.shown("music-volume-popover"));
        }
        screen.rt.set_viewport((1100.0, 720.0), 1.0);
        screen.step();
        assert!(!screen.shown(slider));
        screen.press(compact);
        assert!(screen.shown("music-volume-popover") && screen.shown(slider));
        assert!((screen.rt.presented(slider).unwrap().0[2] - 96.0).abs() < 1.0);
        screen.forget();
        screen.press(mute);
        assert_eq!(
            screen.sent("music.volume", &["level"])["level"].as_f64(),
            Some(0.35)
        );
        screen.rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        });
        screen.step();
        assert!(!screen.shown("music-volume-popover"));
    }
}

#[test]
fn sliders_seek_and_set_volume_and_say_their_value() {
    let host = FakeHost::start();
    let mut screen = host.screen(playing(MusicService::Spotify));
    screen.open_player();
    let time = screen.slider_value("Seek");
    assert!(time.contains("0:4") && time.contains("3:20"), "{time}");
    let volume = screen.slider_value("Music volume");
    assert!(volume.contains("60"), "{volume}");

    screen.forget();
    screen.press_across("music-immersion-seek", 0.75);
    let seek = screen.sent("music.control", &["seek"]);
    let at = seek["positionMs"].as_f64().expect("seek position");
    assert!((130_000.0..=170_000.0).contains(&at), "{at}");

    screen.forget();
    screen.press_across("music-immersion-vol-slider", 0.25);
    let set = screen.sent("music.volume", &["level"]);
    let level = set["level"].as_f64().expect("volume level");
    assert!((0.12..=0.38).contains(&level), "{level}");
}

#[test]
fn bar_panels_and_immersive_open_from_their_buttons() {
    let host = FakeHost::start();
    let mut screen = host.screen(playing(MusicService::Spotify));
    screen.press("music-more");
    screen.press("music-more-panel-Queue");
    assert_eq!(screen.rt.state.media.music_panel, Some(MusicPanel::Queue));
    screen.press("music-more");
    screen.press("music-more-panel-Queue");
    assert_eq!(screen.rt.state.media.music_panel, None, "Queue closes");
    screen.press("music-more");
    screen.press("music-more-panel-NowPlaying");
    assert_eq!(
        screen.rt.state.media.music_panel,
        Some(MusicPanel::NowPlaying),
        "Lyrics open from More"
    );
    screen.press("music-more");
    screen.press("music-more-panel-NowPlaying");
    assert_eq!(screen.rt.state.media.music_panel, None, "Lyrics close");
    screen.press("music-more");
    screen.press("music-more-panel-Devices");
    assert_eq!(
        screen.rt.state.media.music_panel,
        Some(MusicPanel::Devices),
        "Devices opens from More"
    );
    screen.press("music-more");
    screen.press("music-more-panel-Devices");
    assert_eq!(screen.rt.state.media.music_panel, None, "Devices closes");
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
    screen.press_across("music-pick-0", 0.3);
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
        "music-tab",
        "music-tab-home",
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
    assert!(
        !screen.shown("music-panel-devices"),
        "music-panel-devices is not a YouTube Music feature"
    );
    screen.forget();
    screen.press("music-more");
    screen.press("music-more-dislike");
    screen.sent("ytmusic.act", &["dislike"]);
    screen.press("music-tab-playlists");
    assert_eq!(
        screen.element("music-lib-create").label.as_deref(),
        Some("New playlist")
    );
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
    screen.press_across("music-page-track-2", 0.5);
    screen.sent("spotify.act", &["play", "spotify:track:2"]);
    screen.press("music-page-more-btn");
    assert!(screen.rt.state.media.music_menu.is_some());
}

#[test]
fn copying_a_link_answers_on_the_thing_copied_not_in_a_notice() {
    let host = FakeHost::start();
    let mut screen = host.screen(album_page(MusicService::Spotify));
    screen.press("music-page-more-btn");
    assert!(
        screen.shown("music-page-link"),
        "the page menu offers Copy link"
    );
    screen.press("music-page-link");
    assert_eq!(
        screen
            .rt
            .state
            .answers
            .get("music-page-more-btn")
            .map(|a| a.words()),
        Some("Copied"),
        "the page's More button answers in place"
    );
    assert!(
        !screen.shown("music-page-notes"),
        "no Copied line appears under the header"
    );

    let mut state = playing(MusicService::Spotify);
    crate::music_sound::say_on_item(&mut state, "spotify:album:9".into(), "Copied");
    assert_eq!(
        crate::music::said_on_item(&state, "spotify:album:9").as_deref(),
        Some("Copied")
    );
    assert_eq!(crate::music::said_on_item(&state, "spotify:album:8"), None);
    assert_eq!(crate::music::said_on_item(&state, ""), None);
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
    for key in ["music-toggle", "music-next"] {
        assert!(
            screen.element(key).help.is_some_and(|why| !why.is_empty()),
            "{key} needs a reason"
        );
        screen.press(key);
    }
    screen.press("music-more");
    assert!(!screen.shown("music-more-like"));
    for key in ["music-more-shuffle", "music-more-repeat"] {
        assert!(screen.shown(key), "{key} shown disabled in More menu");
        screen.press(key);
    }
    let controls = screen.requests("music.control");
    assert!(controls.is_empty(), "{controls:?}");
    let acts = screen.requests(".act");
    assert!(acts.is_empty(), "{acts:?}");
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
    screen.rt.set_viewport((1280.0, 720.0), 1.0);
    screen.step();
    screen.press("mini-volume");
    screen.press("mini-mute");
    screen.sent("music.volume", &["level"]);
    screen.rt.key(rune::Key::Escape.into());
    screen.step();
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
    screen.press("music-tab-playlists");
    assert_eq!(screen.rt.state.media.music_nav, MusicNav::Library);
    screen.forget();
    screen.press("music-lib-play-0");
    screen.sent("spotify.act", &["play", "spotify:playlist:mine"]);
    screen.press("music-tab-songs");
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
    assert!(screen.shown("music-more"));

    screen.forget();
    screen.rt.update(|s, _| s.open_music_settings());
    screen.step();
    screen.press("set-music-service-select");
    screen.press("dd-music-service-opt-apple");
    screen.rt.update(|s, _| s.close_settings());
    screen.step();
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

    screen.open_player();
    screen.forget();
    screen.press("music-immersion-prev");
    screen.sent("music.control", &["previous"]);
    screen.drain_until(|s| {
        s.media
            .music_bar_failed
            .as_ref()
            .is_some_and(|(m, _)| m.contains("Couldn’t control playback"))
    });
    screen.sent("music.playback", &[]);

    screen.forget();
    screen.press_across("music-immersion-seek", 0.75);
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
    screen.press("music-immersion-mute");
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
fn failed_mini_player_replies_answer_and_revert_state() {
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
    screen.drain_until(|s| s.answers.get("music-toggle").is_some());
    assert!(
        screen
            .rt
            .state
            .answers
            .get("music-toggle")
            .unwrap()
            .reason()
            .unwrap()
            .contains("Couldn’t control playback")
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
    screen.press_across("mini-seek", 0.75);
    screen.sent("music.control", &["seek"]);
    screen.drain_until(|s| s.answers.get("music-seek").is_some());
    assert!(
        screen
            .rt
            .state
            .answers
            .get("music-seek")
            .unwrap()
            .reason()
            .unwrap()
            .contains("position")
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

    screen.forget();
    screen.rt.update(|s, _| s.music_toggle_mute());
    screen.sent("music.volume", &["level"]);
    screen.drain_until(|s| s.answers.get("music-volume").is_some() && !s.media.music_muted);
    assert!(
        screen
            .rt
            .state
            .answers
            .get("music-volume")
            .unwrap()
            .reason()
            .unwrap()
            .contains("music volume")
    );
    assert!((screen.rt.state.media.music_volume - 0.6).abs() < 0.01);
}

#[test]
fn apple_lyrics_are_automatic_unless_blocked_and_ignore_replaced_requests() {
    let host = FakeHost::with_responder(|_, params| {
        let text = if params["query"] == "lrclib" {
            "external"
        } else {
            "first party"
        };
        FakeReply::Result(
            json!({"ok":true, "data":{"synced":true,"lines":[{"text":text,"start":1500}]}}),
        )
    });
    let mut state = playing(MusicService::Apple);
    state.media.music_track_uri = "am:songs:123".into();
    state.media.music_immersion = true;
    state.media.music_immersion_drawer = Some(MusicPanel::Queue);
    assert!(state.apple_lyrics_allowed());
    state.pc.web_preferences = Some(exo_rpc::WebClientOptions {
        apple_lyrics: "block".into(),
        ..Default::default()
    });
    let mut screen = host.screen(state);
    screen.rt.update(|s, _| s.refresh_visible_lyrics());
    assert!(screen.rt.state.media.music_lyrics_uri.is_empty());
    screen.rt.update(|s, _| {
        s.media.music_immersion_drawer = None;
        s.refresh_visible_lyrics();
    });
    let request = screen.sent("applemusic.view", &["lyrics", "am:songs:123"]);
    assert!(request.get("query").is_none());
    screen.rt.update(|s, _| {
        s.pc.web_preferences = Some(exo_rpc::WebClientOptions::default());
        s.invalidate_lyrics();
        s.refresh_visible_lyrics();
    });
    screen.sent("applemusic.view", &["lrclib", "am:songs:123"]);
    screen.drain();
    assert_eq!(screen.rt.state.media.music_lyrics_lines[0].text, "external");
    screen.rt.update(|s, _| {
        s.load_music_lyrics("am:songs:456");
        s.host_disconnected("test reconnect".into());
    });
    screen.drain();
    assert!(!screen.rt.state.media.music_lyrics_loading);
    assert!(screen.rt.state.media.music_lyrics_lines.is_empty());
    assert!(screen.rt.state.media.music_lyrics_uri.is_empty());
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
    screen.press("music-more");
    screen.press("music-more-shuffle");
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
    screen.press("music-tab-playlists");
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
    screen.press("music-tab-songs");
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

#[test]
fn failed_playback_and_player_state_rpcs_clear_inflight_guards() {
    let host = FakeHost::with_responder(|method, _| match method {
        "music.playback" => FakeReply::HostError("transport timeout".into()),
        "spotify.view" => FakeReply::Result(json!({ "ok": false, "error": "bridge offline" })),
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    let mut screen = host.screen(playing(MusicService::Spotify));
    screen.forget();

    screen.rt.update(|s, _| s.load_music_playback());
    screen.sent("music.playback", &[]);
    screen.drain_until(|s| !s.media.music_playback_inflight);
    assert!(!screen.rt.state.media.music_playback_inflight);

    screen.forget();
    screen.rt.update(|s, _| s.load_music_playback());
    screen.sent("music.playback", &[]);
    screen.drain_until(|s| !s.media.music_playback_inflight);

    screen.forget();
    screen.rt.update(|s, _| s.load_music_player_state());
    screen.sent("spotify.view", &["player"]);
    screen.drain_until(|s| !s.media.music_player_inflight);
    assert!(!screen.rt.state.media.music_player_inflight);

    screen.forget();
    screen.rt.update(|s, _| s.load_music_player_state());
    screen.sent("spotify.view", &["player"]);
    screen.drain_until(|s| !s.media.music_player_inflight);
}

#[test]
fn stale_volume_rpc_reply_cannot_overwrite_newer_volume_generation() {
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls_ref = std::sync::Arc::clone(&calls);
    let host = FakeHost::with_responder(move |method, _| match method {
        "music.volume" => {
            let n = calls_ref.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 0 {
                std::thread::sleep(std::time::Duration::from_millis(40));
                FakeReply::Result(json!({ "ok": true, "level": 0.2, "muted": false }))
            } else {
                FakeReply::Result(json!({ "ok": true, "level": 0.9, "muted": false }))
            }
        }
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    let mut screen = host.screen(playing(MusicService::Spotify));
    screen.forget();
    screen.rt.update(|s, _| {
        s.music_set_volume(0.2, None);
        s.music_set_volume(0.9, None);
    });
    std::thread::sleep(std::time::Duration::from_millis(80));
    screen.drain();
    assert!((screen.rt.state.media.music_volume - 0.9).abs() < 1e-6);
}

#[test]
fn failed_music_playback_and_player_replies_do_not_wedge_refresh() {
    let fail_playback = Arc::new(AtomicBool::new(true));
    let player_mode = Arc::new(AtomicUsize::new(0));
    let playback_armed = Arc::clone(&fail_playback);
    let player_armed = Arc::clone(&player_mode);
    let host = FakeHost::with_responder(move |method, params| match method {
        "music.playback" if playback_armed.load(Ordering::Relaxed) => {
            FakeReply::HostError("playback pipe fault".into())
        }
        "music.playback" => FakeReply::Result(json!({
            "ok": true,
            "playback": {
                "provider": "spotify",
                "source": "page",
                "status": "playing",
                "title": "Recovered Path",
                "artist": "Ember Foundry",
                "positionMs": 40000,
                "durationMs": 200000,
                "canSeek": true,
                "canPlay": true,
                "canPause": true,
                "canPrev": true,
                "canNext": true,
            }
        })),
        "spotify.view" if params["view"].as_str() == Some("player") => {
            match player_armed.load(Ordering::Relaxed) {
                1 => FakeReply::HostError("player pipe fault".into()),
                2 => FakeReply::Result(json!({ "ok": false, "message": "player unavailable" })),
                3 => FakeReply::Result(json!({ "ok": true })),
                4 => FakeReply::Result(json!({
                    "ok": true,
                    "data": {
                        "trackUri": "spotify:track:10",
                        "shuffle": false,
                        "repeat": 1,
                        "liked": false,
                        "canShuffle": true,
                        "canRepeat": true,
                    }
                })),
                _ => FakeReply::Result(json!({
                    "ok": true,
                    "data": {
                        "trackUri": "spotify:track:9",
                        "shuffle": true,
                        "repeat": 2,
                        "liked": true,
                        "canShuffle": true,
                        "canRepeat": true,
                    }
                })),
            }
        }
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    let mut screen = host.screen(playing(MusicService::Spotify));
    screen.drain();
    screen.drain_until(|s| !s.media.music_playback_inflight && !s.media.music_player_inflight);

    screen.forget();
    screen.rt.update(|s, _| s.load_music_playback());
    screen.sent("music.playback", &[]);
    screen.drain_until(|s| !s.media.music_playback_inflight);
    assert_eq!(
        screen
            .rt
            .state
            .media
            .playback
            .as_ref()
            .map(|p| p.title.as_str()),
        Some("Silver Path")
    );

    fail_playback.store(false, Ordering::Relaxed);
    screen.forget();
    screen.rt.update(|s, _| s.refresh_music_playback());
    screen.sent("music.playback", &[]);
    screen.drain_until(|s| {
        !s.media.music_playback_inflight
            && s.media
                .playback
                .as_ref()
                .is_some_and(|p| p.title == "Recovered Path")
    });
    screen.drain_until(|s| {
        !s.media.music_player_inflight && s.media.music_track_uri == "spotify:track:9"
    });
    assert!(screen.rt.state.media.music_shuffle);
    assert_eq!(screen.rt.state.media.music_repeat, 2);
    assert!(screen.rt.state.media.music_liked);

    for mode in [1, 2, 3] {
        player_mode.store(mode, Ordering::Relaxed);
        screen.forget();
        screen.rt.update(|s, _| s.load_music_player_state());
        screen.sent("spotify.view", &["player"]);
        screen.drain_until(|s| !s.media.music_player_inflight);
        assert_eq!(
            screen.rt.state.media.music_track_uri, "spotify:track:9",
            "mode {mode}"
        );
        assert!(screen.rt.state.media.music_shuffle, "mode {mode}");
        assert_eq!(screen.rt.state.media.music_repeat, 2, "mode {mode}");
        assert!(screen.rt.state.media.music_liked, "mode {mode}");
    }

    player_mode.store(4, Ordering::Relaxed);
    screen.forget();
    screen.rt.update(|s, _| s.load_music_player_state());
    screen.sent("spotify.view", &["player"]);
    screen.drain_until(|s| {
        !s.media.music_player_inflight && s.media.music_track_uri == "spotify:track:10"
    });
    assert!(!screen.rt.state.media.music_shuffle);
    assert_eq!(screen.rt.state.media.music_repeat, 1);
    assert!(!screen.rt.state.media.music_liked);

    screen.forget();
    screen.rt.update(|s, _| {
        s.media.music_playback_inflight = true;
        s.load_music_room();
    });
    screen.sent("music.volume", &[]);
    screen.sent("spotify.start", &[]);
    assert!(
        screen.requests("music.playback").is_empty(),
        "opening the music room must honour the playback refresh already in flight"
    );
}

#[test]
fn apple_sign_in_shows_window_prompt_and_brings_window_forward() {
    let host = FakeHost::with_responder(|method, _| match method {
        "music.signIn" => FakeReply::Result(json!({
            "ok": true,
            "message": "Finish signing in in the Apple window"
        })),
        "applemusic.start" => FakeReply::Result(json!({
            "ok": true,
            "state": "signedOut"
        })),
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    let mut signed_out = playing(MusicService::Apple);
    signed_out.media.music_room_state = MusicRoomState::SignedOut;
    signed_out.media.playback = None;
    let mut screen = host.screen(signed_out);
    screen.forget();

    screen.press("music-sign-in-btn");
    screen.sent("music.signIn", &["apple"]);
    screen.drain_until(|s| !s.media.music_sign_in_busy);
    screen.step();

    let tree = screen.rt.a11y_json();
    assert!(
        tree.contains("Finish signing in in the Apple window"),
        "expected Apple sign-in window prompt on screen, got: {tree}"
    );
    assert!(
        tree.contains("Bring Apple window forward"),
        "expected bring-forward button on screen, got: {tree}"
    );

    screen.forget();
    screen.press("music-sign-in-btn");
    screen.sent("music.signIn", &["apple"]);

    screen.rt.update(|s, _| {
        use exo_rpc::exo_wire;
        let id = exo_wire::event_id("music.status");
        assert_eq!(exo_wire::event_name(id), Some("music.status"));
        s.apply_host_event(exo_rpc::HostEvent::MusicStatus(exo_rpc::MusicStatusEvent {
            service: "apple".into(),
            state: "running".into(),
            ..Default::default()
        }));
    });
    screen.step();
    assert!(!screen.rt.a11y_json().contains("Bring Apple window forward"));
    assert!(!screen.rt.state.media.music_sign_in_pending);
}

#[test]
fn late_album_success_cannot_clear_the_next_song_failure() {
    let host = FakeHost::with_responder(|_, params| {
        if params["uri"] == "am:songs:222" {
            FakeReply::Result(json!({"ok":false,"message":"Song unavailable"}))
        } else {
            FakeReply::Result(json!({"ok":true}))
        }
    });
    let mut screen = host.screen(playing(MusicService::Apple));
    screen.rt.update(|s, _| {
        s.music_play_context("am:albums:111");
        s.music_play_uri("am:songs:222", None, None);
    });
    screen.sent("applemusic.act", &["play", "am:songs:222"]);
    let deadline = Instant::now() + Duration::from_secs(3);
    while screen.updates.lock().unwrap().len() < 2 {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    screen.updates.lock().unwrap().reverse();
    screen.drain();
    assert_eq!(
        screen.rt.state.media.music_page_failed.as_deref(),
        Some("Song unavailable")
    );
    assert!(screen.rt.state.media.music_bar_failed.is_some());
}

#[test]
fn apple_play_failure_shows_error_with_retry_button_and_retries() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_for_host = Arc::clone(&attempts);
    let host = FakeHost::with_responder(move |method, _| match method {
        "applemusic.act" => {
            let n = attempts_for_host.fetch_add(1, Ordering::Relaxed);
            if n == 0 {
                FakeReply::Result(json!({
                    "ok": false,
                    "message": "Apple Music couldn't load that library song for playback. Try again."
                }))
            } else {
                FakeReply::Result(json!({ "ok": true }))
            }
        }
        _ => FakeReply::Result(json!({ "ok": true })),
    });

    let mut state = playing(MusicService::Apple);
    state.media.music_nav = MusicNav::Songs;
    state.media.music_songs_loaded = true;
    state.media.music_songs_context_uri = "am:library-songs:all".into();
    state.media.music_songs_sort = "title".into();
    state.media.music_songs_total = 1;
    state.media.music_songs_tracks = vec![PlayerTrack {
        uri: "am:library-songs:i.dlvqqEzSzaPdGb0".into(),
        title: "Test Track".into(),
        artists: vec![PlayerArtist {
            uri: String::new(),
            name: "Test Artist".into(),
        }],
        playable: true,
        ..Default::default()
    }];
    let mut screen = host.screen(state);
    screen.forget();

    screen.press("music-songs-play");
    screen.sent("applemusic.act", &["play", "i.dlvqqEzSzaPdGb0"]);
    screen.drain_until(|s| s.media.music_page_failed.is_some());
    screen.step();

    let tree = screen.rt.a11y_json();
    assert!(
        tree.contains("Apple Music couldn't load that library song for playback. Try again."),
        "expected play error on screen, got: {tree}"
    );
    assert!(
        screen.shown("music-play-retry"),
        "expected Retry button on screen after play failure"
    );

    screen.forget();
    screen.press("music-play-retry");
    screen.sent("applemusic.act", &["play", "i.dlvqqEzSzaPdGb0"]);
    screen.drain_until(|s| s.media.music_page_failed.is_none());
    assert_eq!(attempts.load(Ordering::Relaxed), 2);
}

#[test]
fn apple_duplicate_tab_flag_drops_tab_and_returns_home() {
    let host = FakeHost::with_responder(|method, params| match method {
        "applemusic.view" if params["view"] == "radio" => FakeReply::Result(json!({
            "ok": true,
            "data": {
                "sections": [],
                "duplicate": true
            }
        })),
        "applemusic.view" if params["view"] == "home" => FakeReply::Result(json!({
            "ok": true,
            "data": {
                "sections": [{
                    "title": "Made for You",
                    "items": [{
                        "uri": "am:playlists:pl.favs",
                        "kind": "playlist",
                        "title": "Favorites Mix",
                        "subtitle": "Apple Music",
                        "image": ""
                    }]
                }],
                "duplicate": false
            }
        })),
        _ => FakeReply::Result(json!({ "ok": true, "data": {} })),
    });

    let state = playing(MusicService::Apple);
    let mut screen = host.screen(state);
    screen.step();

    let before = screen.rt.a11y_json();
    assert!(
        before.contains(r#""Radio""#),
        "expected Radio tab initially: {before}"
    );
    assert!(
        before.contains(r#""New""#),
        "expected New tab initially: {before}"
    );

    screen.forget();
    screen.rt.update(|s, _| {
        s.music_open_nav(MusicNav::Browse {
            uri: None,
            title: Some("Radio".into()),
        });
    });
    screen.sent("applemusic.view", &["radio"]);
    screen.drain_until(|s| s.media.music_radio_is_duplicate());
    screen.step();
    // The duplicate tab stays while the user is on it (no flicker under the pointer) and goes
    // once they leave.
    screen.rt.update(|s, _| s.music_open_nav(MusicNav::Home));
    screen.step();
    let after = screen.rt.a11y_json();
    assert!(
        !after.contains(r#""Radio""#),
        "expected duplicate Radio tab to be dropped: {after}"
    );
    assert!(
        after.contains(r#""New""#),
        "expected non-duplicate New tab to stay: {after}"
    );
}

#[test]
fn apple_sign_in_signed_out_status_clears_pending_and_shows_cancel_message() {
    let host = FakeHost::with_responder(|method, _| match method {
        "music.signIn" => FakeReply::Result(json!({
            "ok": true,
            "message": "Finish signing in in the Apple window"
        })),
        "applemusic.start" => FakeReply::Result(json!({
            "ok": true,
            "state": "signedOut",
            "message": "Apple Music sign-in was cancelled. Try again."
        })),
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    let mut signed_out = playing(MusicService::Apple);
    signed_out.media.music_room_state = MusicRoomState::SignedOut;
    signed_out.media.playback = None;
    let mut screen = host.screen(signed_out);
    screen.forget();

    screen.press("music-sign-in-btn");
    screen.drain_until(|s| !s.media.music_sign_in_busy);
    screen.step();
    assert!(
        screen.rt.a11y_json().contains("Bring Apple window forward"),
        "expected bring-forward prompt while sign-in is pending"
    );

    // Host publishes signedOut with cancel message when user closes popup.
    screen.rt.update(|s, _| {
        assert!(s.on_music_status(exo_rpc::MusicStatusEvent {
            service: "apple".into(),
            state: "signedOut".into(),
            message: Some("Apple Music sign-in was cancelled. Try again.".into()),
            ..Default::default()
        }));
    });
    screen.step();

    assert!(!screen.rt.state.media.music_sign_in_pending);
    let tree = screen.rt.a11y_json();
    assert!(
        !tree.contains("Bring Apple window forward"),
        "expected bring-forward button to clear after signedOut event, got: {tree}"
    );
    assert!(
        tree.contains("Sign in to Apple Music"),
        "expected Sign in button to return after cancel, got: {tree}"
    );
    assert!(
        tree.contains("Apple Music sign-in was cancelled. Try again."),
        "expected cancel message on screen, got: {tree}"
    );
}

#[test]
fn apple_hidden_new_tab_restores_after_non_duplicate_home_or_sign_in() {
    let host = FakeHost::with_responder(|method, params| match method {
        "applemusic.view" if params["view"] == "browse" => FakeReply::Result(json!({
            "ok": true,
            "data": { "sections": [], "duplicate": true }
        })),
        "applemusic.view" if params["view"] == "home" => FakeReply::Result(json!({
            "ok": true,
            "data": {
                "sections": [{
                    "title": "Made for You",
                    "items": [{
                        "uri": "am:playlists:pl.favs",
                        "kind": "playlist",
                        "title": "Favorites Mix",
                        "subtitle": "Apple Music",
                        "image": ""
                    }]
                }],
                "duplicate": false
            }
        })),
        _ => FakeReply::Result(json!({ "ok": true, "data": {} })),
    });

    let state = playing(MusicService::Apple);
    let mut screen = host.screen(state);
    screen.step();

    // Hide New tab via duplicate response.
    screen.rt.update(|s, _| {
        s.music_open_nav(MusicNav::Browse {
            uri: None,
            title: Some("New".into()),
        });
    });
    screen.drain_until(|s| s.media.music_new_is_duplicate());
    screen.rt.update(|s, _| s.music_open_nav(MusicNav::Home));
    screen.step();
    assert!(
        !screen.rt.a11y_json().contains(r#""New""#),
        "expected duplicate New tab to hide"
    );

    // Non-duplicate Home refresh restores the New tab.
    screen.rt.update(|s, _| s.refresh_music_home());
    screen.drain_until(|s| !s.media.music_new_is_duplicate());
    screen.step();
    assert!(
        screen.rt.a11y_json().contains(r#""New""#),
        "expected New tab to reappear after non-duplicate Home loaded"
    );
}

#[test]
fn apple_web_fallback_engine_is_visibly_shown_and_native_hides_notice() {
    let host = FakeHost::with_responder(|method, _| match method {
        "applemusic.start" => FakeReply::Result(json!({
            "ok": true,
            "state": "running",
            "engine": "web",
            "engineNotice": "Apple Music is running on the web player fallback (hosted token endpoint returned HTTP 404)."
        })),
        "applemusic.view" => FakeReply::Result(json!({
            "ok": true,
            "data": {
                "sections": [{
                    "title": "Top Charts",
                    "items": [{
                        "uri": "am:albums:123",
                        "kind": "album",
                        "title": "Album",
                        "subtitle": "Artist",
                        "image": ""
                    }]
                }],
                "duplicate": false
            }
        })),
        _ => FakeReply::Result(json!({ "ok": true })),
    });

    // Also verifies RpcClient exposes the host named-pipe server PID (no ASFW_ANY).
    assert_eq!(host.client.server_pid(), Some(std::process::id()));

    let mut state = playing(MusicService::Apple);
    state
        .settings
        .ui_prefs
        .insert("exo.musicWebService".into(), json!("apple"));
    state.media.music_room_state = MusicRoomState::Loading;
    let mut screen = host.screen(state);
    screen.rt.update(|s, _| s.load_music_room());
    screen.drain_until(|s| s.media.music_engine_notice.is_some());
    screen.step();

    let web_tree = screen.rt.a11y_json();
    assert!(
        web_tree.contains("web player fallback"),
        "expected web engine fallback notice to be visible in Music room, got: {web_tree}"
    );

    // Switching status to native clears the fallback banner.
    screen.rt.update(|s, _| {
        s.on_music_status(exo_rpc::MusicStatusEvent {
            service: "apple".into(),
            state: "running".into(),
            engine: Some("native".into()),
            ..Default::default()
        });
    });
    screen.step();
    let native_tree = screen.rt.a11y_json();
    assert!(
        !native_tree.contains("web player fallback"),
        "expected native mode to hide web fallback banner, got: {native_tree}"
    );
}

#[test]
fn the_previous_library_filter_cannot_publish_while_its_replacement_is_pending() {
    let host = FakeHost::with_responder(|_, params| {
        let label = params["query"].as_str().unwrap_or("").to_string();
        FakeReply::Result(
            json!({"ok":true,"data":{"items":[{"uri":"am:albums:11","title":label,"kind":"album"}]}}),
        )
    });
    let mut screen = host.screen(playing(MusicService::Apple));
    screen.rt.update(|s, _| {
        s.media.music_library_filter = "albums".into();
        s.load_music_library();
        s.media.music_library_filter = "playlists".into();
        s.load_music_library();
    });
    screen.sent("applemusic.view", &["library", "playlists"]);
    let deadline = Instant::now() + Duration::from_secs(3);
    while screen.updates.lock().unwrap().len() < 2 {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    screen.updates.lock().unwrap().reverse();
    screen.drain();
    assert!(
        screen.rt.state.media.music_library[0]
            .title
            .starts_with("playlists")
    );
    assert!(screen.rt.state.media.music_library_inflight.is_none());
}

fn kept_home(title: &str) -> crate::music_home_cache::Home {
    crate::music_home_cache::Home {
        sections: vec![PlayerSection {
            title: "Made for you".into(),
            items: vec![card("am", "playlists", "kept", title)],
            ..Default::default()
        }],
        recent: vec![card("am", "albums", "kept-recent", "Kept Recent")],
        has_library: None,
    }
}

/// Apple Music opening for the first time this session: nothing on Home yet.
fn opening_apple_music() -> AppState {
    let mut state = AppState::default();
    state.room = Room::Music;
    state
        .settings
        .ui_prefs
        .insert("exo.musicWebService".into(), json!("apple"));
    state.media.music_service = MusicService::Apple;
    state.media.music_room_state = MusicRoomState::Loading;
    state.media.music_nav = MusicNav::Home;
    state.media.music_home_sections.clear();
    state.media.music_recent.clear();
    state.media.music_library.clear();
    state.media.music_library_loaded = false;
    state.media.music_home_frozen = false;
    state.media.playback = None;
    state
}

#[test]
fn kept_home_remembers_whether_to_make_room_for_playlists() {
    for has_playlists in [false, true] {
        let host = FakeHost::with_responder(move |method, params| match method {
            "applemusic.start" => {
                FakeReply::Result(json!({"ok":true, "state":"running", "engine":"native"}))
            }
            "applemusic.view" if params["view"] == "library" => {
                let items = if has_playlists {
                    vec![card("am", "playlists", "one", "My playlist")]
                } else {
                    Vec::new()
                };
                FakeReply::Result(json!({"ok":true, "data":{"items":items}}))
            }
            _ => FakeReply::Result(json!({"ok":true})),
        });
        crate::music_home_cache::keep_for_test(None);
        let mut live = opening_apple_music();
        live.media.music_room_state = MusicRoomState::Running;
        let mut first = host.screen(live);
        first.rt.update(|s, _| {
            let mut sections = kept_home("Kept mix").sections;
            sections.push(PlayerSection {
                title: "New releases".into(),
                items: vec![card("am", "albums", "new", "New album")],
                ..Default::default()
            });
            s.apply_music_home_sections(sections, true);
            s.load_music_library();
        });
        first.drain_until(|s| s.media.music_library_loaded);
        drop(first);

        let mut next = opening_apple_music();
        next.room = Room::Library;
        let mut screen = host.screen(next);
        screen.rt.try_click("nav-music").expect("open kept Home");
        screen.step();
        assert!(screen.rt.state.media.music_home_cached);
        let waiting = "music-home-library-wait-shelf-1";
        assert_eq!(screen.shown(waiting), has_playlists);
        let before = screen.rt.presented("music-card-0-0").unwrap().0;
        screen.drain_until(|s| s.media.music_library_loaded);
        screen.step();
        assert!(!screen.shown(waiting));
        assert!(!screen.shown("music-home-library-empty"));
        assert_eq!(screen.shown("music-home-list-0"), has_playlists);
        assert_eq!(screen.rt.presented("music-card-0-0").unwrap().0, before);
    }
}

#[test]
fn music_opens_on_the_kept_home_and_the_live_home_replaces_it() {
    let up = Arc::new(AtomicBool::new(false));
    let host_up = Arc::clone(&up);
    let host = FakeHost::with_responder(move |method, params| match method {
        "applemusic.start" if host_up.load(Ordering::Relaxed) => {
            FakeReply::Result(json!({ "ok": true, "state": "running", "engine": "native" }))
        }
        "applemusic.start" => FakeReply::Result(json!({ "ok": true, "state": "loading" })),
        "applemusic.view" if params["view"] == "home" => FakeReply::Result(json!({
            "ok": true,
            "data": {
                "sections": [{
                    "title": "Made for you",
                    "items": [{ "uri": "am:playlists:fresh", "kind": "playlist", "title": "Fresh Mix", "image": "" }]
                }],
                "duplicate": false
            }
        })),
        "applemusic.view" if params["view"] == "recent" => FakeReply::Result(json!({
            "ok": true,
            "data": { "items": [{ "uri": "am:albums:fresh", "kind": "album", "title": "Fresh Recent", "image": "" }] }
        })),
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    crate::music_home_cache::keep_for_test(Some(("apple", kept_home("Kept Mix"))));
    let mut screen = host.screen(opening_apple_music());
    screen.rt.update(|s, _| s.load_music_room());
    screen.step();

    assert_eq!(
        screen.rt.state.media.music_room_state,
        MusicRoomState::Loading
    );
    let kept = screen.rt.a11y_json();
    assert!(
        kept.contains("Kept Mix") && kept.contains("Kept Recent"),
        "the Home kept from the last visit shows while the player starts, got: {kept}"
    );

    up.store(true, Ordering::Relaxed);
    screen.drain_until(|s| {
        s.media.music_room_state == MusicRoomState::Running
            && s.media.music_home_sections[0].items[0].title == "Fresh Mix"
            && s.media
                .music_recent
                .first()
                .is_some_and(|c| c.title == "Fresh Recent")
    });
    screen.step();

    let live = screen.rt.a11y_json();
    assert!(
        live.contains("Fresh Mix") && !live.contains("Kept Mix") && !live.contains("Kept Recent"),
        "the live Home replaces the kept one, got: {live}"
    );
    let (service, saved) =
        crate::music_home_cache::kept_for_test().expect("the live Home is kept for next time");
    assert_eq!(service, "apple");
    assert_eq!(saved.sections[0].items[0].title, "Fresh Mix");
    assert_eq!(saved.recent[0].title, "Fresh Recent");
}

#[test]
fn signing_out_of_music_forgets_the_kept_home() {
    let host = FakeHost::with_responder(|method, _| match method {
        "applemusic.start" => FakeReply::Result(json!({ "ok": true, "state": "signedOut" })),
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    crate::music_home_cache::keep_for_test(Some(("apple", kept_home("Kept Mix"))));
    let mut screen = host.screen(opening_apple_music());
    screen.rt.update(|s, _| s.load_music_room());
    assert_eq!(
        screen.rt.state.media.music_home_sections[0].items[0].title,
        "Kept Mix"
    );

    screen.drain_until(|s| s.media.music_room_state == MusicRoomState::SignedOut);
    screen.step();

    assert!(screen.rt.state.media.music_home_sections.is_empty());
    assert!(screen.rt.state.media.music_recent.is_empty());
    assert!(
        crate::music_home_cache::kept_for_test().is_none(),
        "signed out, the kept Home is gone from disk too"
    );
    assert!(!screen.rt.a11y_json().contains("Kept Mix"));
}

#[test]
fn another_services_kept_home_is_not_shown() {
    let host = FakeHost::with_responder(|method, _| match method {
        "applemusic.start" => FakeReply::Result(json!({ "ok": true, "state": "loading" })),
        _ => FakeReply::Result(json!({ "ok": true })),
    });
    crate::music_home_cache::keep_for_test(Some(("youtube", kept_home("Kept Mix"))));
    let mut screen = host.screen(opening_apple_music());
    screen.rt.update(|s, _| s.load_music_room());
    screen.step();

    assert!(screen.rt.state.media.music_home_sections.is_empty());
    assert!(screen.rt.state.media.music_home_loading);
    assert!(!screen.rt.a11y_json().contains("Kept Mix"));
}
