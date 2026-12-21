# ADR-0014: Achievement pop-ups over the game are Exo's own short-lived window

## Status

Accepted — 2026-12-07.

## Context

The owner wants an achievement pop-up, with its sound, drawn over the game he is playing. It must cost the game nothing while no pop-up shows, must never touch the game's process (anti-cheat games are in the library), and must look like the rest of Exo.

Other launchers draw inside the game by injecting a library that hooks the game's present call. That costs the game on every frame, is what anti-cheat drivers look for, and breaks with each graphics API a game uses.

## Decision

1. **Exo's own window, never the game's.** The pop-up is a separate top-level window of the `exo-ui` process, drawn by Rune (`native-ui/crates/exo-ui/src/achievement_overlay.rs`, Rune's `App::overlay`). Exo does not inject into, hook, or read a game's process or frames. The desktop compositor places the window over the game.
2. **It exists only while a pop-up shows.** The overlay is registered with `release_gpu_when_hidden()` and no prewarm. Idle, there is no window, no swap chain, no timer and no per-frame work: only a handle in memory. When a pop-up is due Rune creates the window and its surface, the stack fades and slides in, holds for `ACHIEVEMENT_HOLD_SECS`, fades out, and Rune destroys the window and surface. The only timers are one `wake_after` per pop-up expiry. `crates/exo-ui/tests/overlay_window.rs` counts the process's windows before, during and after.
3. **Window shape.** Topmost, borderless, never activated (`WS_EX_NOACTIVATE`, shown with `SW_SHOWNOACTIVATE`), click-through (`WS_EX_TRANSPARENT | WS_EX_LAYERED`), off the taskbar and Alt+Tab (`WS_EX_TOOLWINDOW`), per-pixel alpha, sized to the toast stack (one or two toasts), on the monitor of the foreground window, top-right inside the work area with `NOTICE_SCREEN_MARGIN`. It is excluded from capture (`WDA_EXCLUDEFROMCAPTURE`) unless **Show pop-ups in my clips** is on.
4. **The toast is the kit's.** `exo_kit::Toast` with `alone()`: the Smoke fill, radius and highlight, with no backdrop blur and no outer shadow, since both would need the pixels behind the window or room around it. At most two show at once; up to eight more wait; a burst never overlaps.
5. **Exclusive full screen is a stated limit.** No window of another process can draw over a game in true exclusive full screen. The host asks Windows once per unlock (`SHQueryUserNotificationState`, no polling). On `QUNS_RUNNING_D3D_FULL_SCREEN` or `QUNS_PRESENTATION_MODE` the event is sent with `held: true`: no window is made, so nothing flashes or minimizes the game. The UI keeps held pop-ups (up to eight) and shows them as notices in Exo when the last game stops or Exo's window is focused. The sound still plays on exclusive full screen, and is silent in presentation mode. Settings says this in plain words.
6. **Sound goes through Exo's existing player.** `AchievementPopup.PlaySound` plays the shipped `Assets/Overlay/sounds/<tier>.wav` through `Helpers/SoundPlayer` (the `MediaPlayer` path Discord's sounds use) at **Pop-up sound**; 0 is silent.
7. **The host is the one gate.** `AchievementWatch` raises nothing while **Show achievement pop-ups** is off; the test pop-up from Settings always shows.

## Consequences

- A borderless or windowed game, and a full-screen game Windows runs through the compositor, gets the pop-up. Windows may also report `QUNS_RUNNING_D3D_FULL_SCREEN` for some of these; Exo then holds a pop-up it could have shown. That is the safe side: a missed pop-up over a flashed or minimized game.
- While a pop-up shows, Exo's process draws a 380 by 72 point window (152 points tall with two pop-ups) for about five seconds: a few frames while it animates and none while it holds. The compositor blends one small layered window over the game for that time. A game on an independent-flip path may leave it for those seconds; this is Windows' behavior for any topmost window, including its own volume flyout.
- Rune keeps its GPU device for up to five minutes after the window is destroyed when Exo's main window is also closed, then drops it. No frames are drawn in that time.
- Steam unlocks are event-driven (a file watcher on Steam's own stats file). Epic and GOG have no local file, so their existing reads (every 90 and 30 seconds while the game runs, and only while pop-ups are on) stay.
- If the overlay cannot be made (no GPU adapter, or a platform without it), the pop-up falls back to a notice in Exo's window.
