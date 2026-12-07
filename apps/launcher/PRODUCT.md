# Product

<!-- impeccable:product-schema 1 -->

## Platform

Windows 11 desktop

## Users

PC players who already own games across Steam, Epic, GOG, Riot and other stores. They sit at a Windows 11 desktop, often at night, and want one place to install, update and play without opening each store client.

Release positioning: Your games. Your music. Your space.

## Product Purpose

Exo is a Windows 11 desktop app for games, Discord, music and captures. Official store clients stay installed as invisible backends. Success is: signed-out and offline still work; Play / Install / Update is one action; store chrome stays hidden.

## Positioning

One quiet app. Other clients become invisible dependencies, not apps you open. Buy in the vendor's store if you must. Install, update and launch only in Exo.

## Operating Context

Windows 11 x64. Shipped copy at `%LOCALAPPDATA%\ExoLauncher\app\ExoLauncher.exe`. A headless .NET 11 Win32 + WebView2 COM service host backs the native Rust UI (`exo-ui.exe`, Rust on Rune with wgpu DX12) over named pipes. WebView2 remains for browser-hosted pages: the music web players and store sign-in. Rooms: Library, Discord (Exo's own client) and Music, with Captures for snips and recordings. Settings is the gear.

## Capabilities and Constraints

- Steam install/update/uninstall through `ExoLauncher.SteamIpc`. Not OCR, not DepotDownloader.
- Anti-cheat processes are never killed, and Exo changes nothing inside a game with anti-cheat.
- No Exo account. No ads, tray agent or analytics.
- Discord is Exo's own client. Music is Exo's own player over the selected service running hidden. Captures are Exo Capture, a separate MIT program in `capture/`.
- Not a mod manager, a storefront, a PC tuner or a streaming tool.

## Brand Commitments

- Quiet voice. Prefer "not yet" over vaporware.
- No emoji in UI chrome.
- Katagami Sans and Katagami Mono. One primary action per view.
- Neutral monochrome chrome. The page background is Void `#070707`; colour comes from game art.
- Responsive desktop layout with configurable text size.
- Liquid Glass only on floating controls. One Bar of glass capsules with the window controls in its Tools capsule.

## Evidence on Hand

Real library covers and Discord friends on this machine. Do not invent stores, friends or games.

## Product Principles

- Store clients stay invisible.
- Signed-out and offline stay complete.
- One primary verb per game.
- Chrome recedes; the library and rooms do the work.
- Honesty over finish theater.

## Accessibility & Inclusion

Pointer cursor on clickable chrome. Visible keyboard focus and Windows High Contrast support. No gamepad control of the UI.