//! Long random sequences of everything that can happen to the Discord tab, with the invariants
//! checked after every step. tear-pbt generates the sequence, shrinks a failure to the shortest
//! one that breaks a rule, and prints a replay token for it.

use exo_discord_host_model::{
    EmbedMode, Event, HIDDEN_GRACE_SECONDS, HostModel, PHOENIX_EX, PHOENIX_STYLE, WS_CAPTION,
    WS_CHILD, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU,
    WS_THICKFRAME, embedded_styles, phoenix_saved,
};
use tear_pbt::r#gen as generators;
use tear_pbt::{PropCx, property};

fn rect(x: i32, y: i32, w: i32, h: i32) -> [i32; 4] {
    [x, y, w.max(1), h.max(1)]
}

/// One event from a tape byte and the tape's own numbers, so the same tape always means the same
/// sequence.
fn event_of(code: u8, tape: &[u8], at: usize) -> Event {
    let byte = |n: usize| tape.get((at + n) % tape.len().max(1)).copied().unwrap_or(0) as i32;
    let area = || {
        rect(
            byte(0) * 10,
            byte(1) * 5,
            320 + byte(2) * 6,
            240 + byte(3) * 4,
        )
    };
    match code % 18 {
        0 | 1 => Event::TabShown { rect: area() },
        2 => Event::TabHidden,
        3 | 4 => Event::Resize { rect: area() },
        5 => Event::Minimize,
        6 => Event::Restore,
        7 => Event::Maximize,
        8 => Event::DpiChanged {
            caption_rows: 24 + byte(1) % 116,
        },
        9 => Event::GuestExit,
        10 => Event::GuestRestart,
        11 => Event::ToggleOff,
        12 => Event::ToggleOn,
        // code % 18 == 13 is always odd, so the low bit would say "not busy" every time: the
        // call and game toggles come from higher bits, which vary with the tape.
        13 => Event::Busy {
            busy: code & 2 == 0,
        },
        14 => Event::Game {
            running: code & 4 == 0,
        },
        15 => Event::UiCrash,
        16 => Event::ExoExit,
        _ => Event::Wait {
            seconds: 20 + byte(2) % 50,
        },
    }
}

/// Every rule the owner asked for, checked against what the model says is on screen now.
fn check(model: &HostModel, step: usize) {
    let snap = model.snapshot();
    let (caption_rows, mode, saved) = model.params();

    if snap.visible {
        assert!(
            snap.shown,
            "step {step}: the guest is visible while the tab is not on screen"
        );
    }

    // Whenever it is shown, its content starts exactly where the tab's content rectangle does
    // and is exactly the tab's size: the caption row is above it, out of what Exo shows.
    if snap.visible {
        let content = model.content_on_screen();
        assert_eq!(
            rect(content[0], content[1], content[2], content[3]),
            model.content(),
            "step {step}: the guest's content is not over the tab"
        );
        assert_eq!(
            snap.rect[1] + caption_rows,
            content[1],
            "step {step}: caption row offset"
        );
    }
    assert!(caption_rows >= 0);

    // Nothing of the guest's own caption row can be inside the tab.
    if snap.hosted {
        assert_eq!(
            snap.style
                & (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX),
            0,
            "step {step}: the hosted guest still has its own frame styles"
        );
        assert_eq!(
            snap.ex_style & WS_EX_APPWINDOW,
            0,
            "step {step}: the guest keeps a taskbar button"
        );
        assert_ne!(
            snap.ex_style & WS_EX_TOOLWINDOW,
            0,
            "step {step}: the guest is not a tool window"
        );
        match mode {
            EmbedMode::Child => assert_eq!(
                snap.style & WS_CHILD,
                WS_CHILD,
                "step {step}: child mode but not a child"
            ),
            EmbedMode::Overlay => assert_eq!(
                snap.style & WS_CHILD,
                0,
                "step {step}: overlay mode but a child"
            ),
        }
    }

    // Given back: a normal top-level window with exactly the styles it had, and nothing left
    // throttled (requirement: every restore clears the power policy).
    if !snap.hosted {
        assert_eq!(
            snap.style, saved.style,
            "step {step}: styles changed while not hosted"
        );
        assert_eq!(
            snap.ex_style, saved.ex_style,
            "step {step}: ex-styles changed while not hosted"
        );
        assert_eq!(
            snap.parent, saved.parent,
            "step {step}: parent changed while not hosted"
        );
        assert_eq!(
            snap.rect, saved.rect,
            "step {step}: placement changed while not hosted"
        );
        assert!(
            !snap.visible || !model.enabled(),
            "step {step}: not hosted but visible"
        );
        assert!(
            !snap.throttled,
            "step {step}: a guest that was given back is still throttled"
        );
    }

    // The throttle policy: never in a call, never on screen without a game, always behind a
    // running game when the guest is not in a call.
    if model.busy() {
        assert!(
            !snap.throttled,
            "step {step}: throttled while in a call (audio child active)"
        );
    }
    if snap.visible && !model.game_running() {
        assert!(
            !snap.throttled,
            "step {step}: throttled while the tab is the visible content"
        );
    }
    if snap.hosted && model.game_running() && !model.busy() {
        assert!(
            snap.throttled,
            "step {step}: a game is running and the call is not, yet the guest is not throttled"
        );
    }
}

#[test]
fn hosting_rules_hold_through_any_sequence() {
    property(
        (
            generators::bool(),
            generators::i32_range(20..=140),
            generators::vec(generators::u8_range(0..=255), 6..=48),
        ),
        |cx: &mut PropCx<'_>, (child, rows, tape): (bool, i32, Vec<u8>)| {
            cx.collect(if child { "child" } else { "overlay" });
            cx.collect(match tape.len() {
                0..=12 => "short",
                13..=28 => "medium",
                _ => "long",
            });
            let mode = if child {
                EmbedMode::Child
            } else {
                EmbedMode::Overlay
            };
            let mut model = HostModel::new(mode, phoenix_saved(), rect(200, 160, 1280, 720), rows);
            model.step(Event::TabShown {
                rect: rect(200, 160, 1280, 720),
            });
            for (step, byte) in tape.iter().enumerate() {
                let event = event_of(*byte, &tape, step * 3);
                model.step(event);
                check(&model, step);
            }
        },
    )
    .seed(0xE703)
    .runs(400)
    .failure_dir("none")
    .check();
}

#[test]
fn the_guest_is_exactly_over_the_tab_and_its_caption_row_is_above_it() {
    let mut model = HostModel::new(
        EmbedMode::Overlay,
        phoenix_saved(),
        rect(400, 300, 1280, 720),
        64,
    );
    model.step(Event::TabShown {
        rect: rect(400, 300, 1280, 720),
    });
    let snap = model.snapshot();
    assert_eq!(snap.rect, [400, 300 - 64, 1280, 720 + 64]);
    assert_eq!(model.content_on_screen(), [400, 300, 1280, 720]);
    assert_eq!(model.content_on_screen()[1] - snap.rect[1], 64);
}

#[test]
fn hiding_the_tab_hides_the_guest_and_coming_back_shows_it_where_it_is_now() {
    let mut model = HostModel::new(
        EmbedMode::Overlay,
        phoenix_saved(),
        rect(0, 0, 800, 600),
        44,
    );
    model.step(Event::TabShown {
        rect: rect(0, 0, 800, 600),
    });
    assert!(model.snapshot().visible);
    model.step(Event::TabHidden);
    assert!(!model.snapshot().visible);
    assert!(model.snapshot().hosted, "still hosted, only hidden");
    model.step(Event::Resize {
        rect: rect(100, 90, 1024, 700),
    });
    assert!(
        !model.snapshot().visible,
        "a resize while hidden must not show it"
    );
    model.step(Event::TabShown {
        rect: rect(100, 90, 1024, 700),
    });
    assert!(model.snapshot().visible);
    assert_eq!(model.content_on_screen(), [100, 90, 1024, 700]);
}

#[test]
fn turning_the_feature_off_gives_the_window_back_as_it_was() {
    for mode in [EmbedMode::Overlay, EmbedMode::Child] {
        let mut model = HostModel::new(mode, phoenix_saved(), rect(10, 20, 800, 600), 44);
        model.step(Event::TabShown {
            rect: rect(10, 20, 800, 600),
        });
        assert!(model.snapshot().hosted);
        model.step(Event::ToggleOff);
        let snap = model.snapshot();
        assert!(!snap.hosted);
        assert!(!snap.throttled);
        assert_eq!(snap.style, PHOENIX_STYLE);
        assert_eq!(snap.ex_style, PHOENIX_EX);
        assert_eq!(snap.rect, phoenix_saved().rect);
    }
}

/// Requirement 5c: a game running throttles the guest even with the tab visible behind it, and a
/// call is never throttled.
#[test]
fn a_game_throttles_behind_the_tab_and_a_call_always_wins() {
    let mut model = HostModel::new(
        EmbedMode::Overlay,
        phoenix_saved(),
        rect(0, 0, 800, 600),
        44,
    );
    model.step(Event::TabShown {
        rect: rect(0, 0, 800, 600),
    });
    assert!(model.snapshot().visible);
    assert!(!model.snapshot().throttled);

    model.step(Event::Game { running: true });
    assert!(model.snapshot().throttled, "a game must throttle the guest");

    model.step(Event::Busy { busy: true });
    assert!(
        !model.snapshot().throttled,
        "a call must lift throttling, game or not"
    );

    model.step(Event::Busy { busy: false });
    assert!(model.snapshot().throttled);

    model.step(Event::Game { running: false });
    assert!(
        !model.snapshot().throttled,
        "the tab is on screen and no game runs"
    );
}

/// A hidden guest is throttled only after the grace period, and coming back shows it unthrottled.
#[test]
fn a_hidden_guest_waits_out_the_grace_period_before_it_is_throttled() {
    let mut model = HostModel::new(
        EmbedMode::Overlay,
        phoenix_saved(),
        rect(0, 0, 800, 600),
        44,
    );
    model.step(Event::TabShown {
        rect: rect(0, 0, 800, 600),
    });
    model.step(Event::TabHidden);
    assert!(!model.snapshot().throttled);
    model.step(Event::Wait {
        seconds: (HIDDEN_GRACE_SECONDS / 2) as i32,
    });
    assert!(!model.snapshot().throttled);
    model.step(Event::Wait {
        seconds: (HIDDEN_GRACE_SECONDS + 1) as i32,
    });
    assert!(model.snapshot().throttled);

    model.step(Event::TabShown {
        rect: rect(0, 0, 800, 600),
    });
    assert!(
        !model.snapshot().throttled,
        "shown again: full speed at once"
    );
}

/// The interface dies or Exo exits: the guest is given back and left unthrottled, and a later
/// tab event must not re-host it.
#[test]
fn a_crash_gives_the_guest_back_and_nothing_hosts_it_again() {
    for mode in [EmbedMode::Overlay, EmbedMode::Child] {
        let mut model = HostModel::new(mode, phoenix_saved(), rect(0, 0, 800, 600), 44);
        model.step(Event::TabShown {
            rect: rect(0, 0, 800, 600),
        });
        model.step(Event::TabHidden);
        model.step(Event::Wait { seconds: 200 });
        assert!(model.snapshot().throttled, "hidden and quiet: throttled");
        model.step(Event::UiCrash);
        let snap = model.snapshot();
        assert!(!snap.hosted);
        assert!(!snap.throttled, "a crash must lift throttling");
        assert_eq!(snap.style, PHOENIX_STYLE);
        assert_eq!(snap.parent, phoenix_saved().parent);
        model.step(Event::TabShown {
            rect: rect(10, 10, 640, 480),
        });
        assert!(
            !model.snapshot().hosted,
            "Exo is gone: nothing may host the guest again"
        );
    }
}

#[test]
fn the_embedded_styles_strip_only_the_guests_own_frame() {
    let (style, ex) = embedded_styles(PHOENIX_STYLE, PHOENIX_EX, EmbedMode::Overlay);
    assert_eq!(style & (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU), 0);
    assert_eq!(style & WS_CHILD, 0);
    assert_ne!(
        style & 0x0400_0000,
        0,
        "WS_CLIPSIBLINGS is the app's own business"
    );
    assert_eq!(ex & WS_EX_APPWINDOW, 0);
    assert_ne!(ex & WS_EX_TOOLWINDOW, 0);

    let (child, _) = embedded_styles(PHOENIX_STYLE, PHOENIX_EX, EmbedMode::Child);
    assert_eq!(child & WS_CHILD, WS_CHILD);
}
