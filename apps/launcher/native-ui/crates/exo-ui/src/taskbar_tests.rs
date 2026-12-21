use super::*;
use crate::host_recorder::RecordingHost;
use crate::state::{AppState, HostStatus};
use exo_rpc::{HostEvent, MusicPlayback};
use rune::{Env, Runtime};
use serde_json::json;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use tear_pbt::{PropCx, r#gen, property};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
    SW_SHOWNOACTIVATE, SendMessageW, ShowWindow, WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW,
};

struct TestWindow(HWND);

impl TestWindow {
    fn new(on_click: impl Fn(&'static str) + 'static) -> Self {
        let window = Self(
            unsafe {
                CreateWindowExW(
                    WS_EX_APPWINDOW,
                    w!("Static"),
                    w!("Exo thumbnail toolbar fixture"),
                    WS_OVERLAPPEDWINDOW,
                    200,
                    200,
                    400,
                    280,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("create Windows taskbar fixture"),
        );
        install(window.hwnd(), on_click).expect("install production taskbar subclass");
        unsafe {
            let _ = ShowWindow(window.0, SW_SHOWNOACTIVATE);
        }
        window
    }

    fn hwnd(&self) -> u64 {
        self.0.0 as u64
    }

    fn buttons(&self) -> [THUMBBUTTON; 3] {
        let deadline = Instant::now() + Duration::from_secs(3);
        let toolbar = current(self.0).expect("production window subclass");
        loop {
            let mut msg = MSG::default();
            unsafe {
                while PeekMessageW(&mut msg, Some(self.0), 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            if let Some(state) = toolbar.applied.get() {
                return toolbar.buttons(state);
            }
            assert!(
                Instant::now() < deadline,
                "Explorer did not accept thumbnail buttons"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn press(&self, button: THUMBBUTTON) {
        unsafe {
            SendMessageW(
                self.0,
                WM_COMMAND,
                Some(WPARAM(((THBN_CLICKED << 16) | button.iId) as usize)),
                None,
            );
        }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn playback(status: &str) -> Option<MusicPlayback> {
    if status == "none" {
        return None;
    }
    Some(MusicPlayback {
        provider: "spotify".into(),
        source: "engine".into(),
        status: status.into(),
        title: "Fixture track".into(),
        artist: "Fixture artist".into(),
        can_pause: true,
        can_play: true,
        can_prev: true,
        can_next: true,
        ..Default::default()
    })
}

fn tooltip(button: &THUMBBUTTON) -> String {
    String::from_utf16_lossy(&button.szTip[..button.szTip.iter().position(|&x| x == 0).unwrap()])
}

#[test]
fn thumbnail_controls_follow_playback_and_send_native_clicks_to_the_music_host() {
    let actions = Rc::new(RefCell::new(Vec::new()));
    let observed = actions.clone();
    let window = TestWindow::new(move |action| observed.borrow_mut().push(action));
    let host = RecordingHost::start();
    let mut app = AppState::default();
    host.attach(&mut app);
    let mut rt = Runtime::new(
        app,
        crate::shell::view,
        (1280.0, 800.0),
        Env::new(true, 1.0),
    );
    rt.update(|s, _| {
        s.apply_host_event(HostEvent::MusicPlayback(None));
        s.set_owner_hwnd(window.hwnd());
    });
    rt.frame(0.0);

    let stopped = window.buttons();
    assert_eq!(
        stopped.each_ref().map(tooltip),
        ["Previous", "Play", "Next"]
    );
    for button in stopped {
        assert!(button.dwFlags.contains(THBF_DISABLED));
        window.press(button);
    }
    assert!(actions.borrow().is_empty());

    rt.update(|s, _| {
        s.apply_host_event(HostEvent::MusicPlayback(playback("playing")));
    });
    rt.frame(0.3);
    rt.settle_all();
    rt.frame(0.3);
    assert!(
        rt.find("music-mini-player").is_some(),
        "the live music bar rendered"
    );
    let playing = window.buttons();
    assert_eq!(
        playing.each_ref().map(tooltip),
        ["Previous", "Pause", "Next"]
    );
    assert_ne!(
        playing[1].hIcon, stopped[1].hIcon,
        "pause icon must replace play"
    );
    assert!(playing.iter().all(|b| !b.hIcon.is_invalid()));
    assert!(playing.iter().all(|b| b.dwFlags == THBF_ENABLED));

    for button in playing {
        window.press(button);
        rt.update(|s, _| {
            for action in actions.borrow_mut().drain(..) {
                s.music_control(action);
            }
        });
    }
    let sent: Vec<_> = host
        .sent()
        .into_iter()
        .filter(|(method, _)| method == "music.control")
        .map(|(_, params)| params["action"].clone())
        .collect();
    assert_eq!(sent, [json!("previous"), json!("pause"), json!("next")]);
    assert_eq!(
        tooltip(&window.buttons()[1]),
        "Play",
        "pause should update the icon immediately"
    );
    window.press(window.buttons()[1]);
    assert_eq!(actions.borrow().as_slice(), &["play"]);
    rt.update(|s, _| {
        s.apply_host_event(HostEvent::Disconnected("fixture stopped".into()));
    });
    assert!(
        window
            .buttons()
            .iter()
            .all(|b| b.dwFlags.contains(THBF_DISABLED))
    );
}

#[test]
fn taskbar_thumbnail_tracks_playback_sequences() {
    property(
        r#gen::vec(r#gen::u8_range(0..=2), 1..=8),
        |_: &mut PropCx<'_>, sequence: Vec<u8>| {
            let window = TestWindow::new(|_| {});
            let mut rt = Runtime::new(
                AppState::default(),
                crate::shell::view,
                (1280.0, 800.0),
                Env::new(true, 1.0),
            );
            rt.update(|s, _| {
                s.status = HostStatus::Connected;
                s.set_owner_hwnd(window.hwnd());
            });
            for step in sequence {
                let status = ["none", "paused", "playing"][step as usize];
                rt.update(|s, _| {
                    s.apply_host_event(HostEvent::MusicPlayback(playback(status)));
                });
                rt.frame(0.25);
                let buttons = window.buttons();
                assert_eq!(
                    tooltip(&buttons[1]),
                    if step == 2 { "Pause" } else { "Play" },
                    "live-play-pause-tooltip"
                );
                assert!(
                    buttons
                        .iter()
                        .all(|b| b.dwFlags.contains(THBF_DISABLED) == (step == 0)),
                    "no-track-disables-all-buttons"
                );
            }
        },
    )
    .seed(0x7A5C)
    .runs(12)
    .failure_dir("none")
    .check();
}
