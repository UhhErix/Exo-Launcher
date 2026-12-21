# Exo Launcher security model

## Trust boundaries

- The win32 host runs as the signed-in Windows user (`asInvoker`), unpackaged, with no WinUI and no Win2D. Store backends remain vendor processes.
- The shell is native Rust on Rune (`exo-ui.exe`) over named pipes under `contracts/host-v1.json` (`ExoLauncher/Services/NamedPipeHostTransport.cs`). The host owns the secrets, the filesystem paths and the native services, and answers the UI with bounded DTOs; the UI gets no file handle and no token.
- WebView2 is not the app shell. It remains only for the music web players (the named `embedded` profile, Exo Shield and SponsorBlock only) and the store sign-in windows, which make short-lived environments of their own. Those pages get no host objects and no virtual hosts, so a hosted page has no bridge to call.
- Exo has no account and no server of its own. The exo-id account service earlier versions signed in to is not contacted, and its client and source are gone; the only account state Exo kept on the PC (`auth.bin`, `online-cache`) is deleted locally on start by `Services/LegacyProfileDataCleanup`.
- Dependency installs and purchases require user action. Exo does not silently force system changes.
- Turning on the overlay monitor gives this Windows account permission to read frame-timing events (which app presented a frame, and when) for all apps on this PC. It stays until removed.
- Exo's own process never captures the screen (BannedSymbols.txt, BannedNativeImportsTests). Capture lives only in Exo Capture, a separate program Exo starts from `addons\capture`. Exo talks to it only over that process's standard input and output, anonymous pipes the two processes alone hold: no loopback port (the hole Spotify's debugging port had) and no named pipe another program could open. It captures with Windows.Graphics.Capture and process loopback audio. Only when Windows gets no picture from a game (exclusive full screen) does it load OBS Studio's signed game capture hook into that game, through OBS's own anti-cheat compatible injection; never into Riot games, while FACEIT or ESEA runs, or into a Store app. It acts on files (trim, export, thumbnails, copy, image save) only inside the captures folder, and Exo checks every capture id against that folder before passing a path.

## Data handling

- Application logs redact authorization/session material, passwords, email, provider/store tokens, store-native ids, friend-id lists, and account/user ids.
- The Discord session token (`discord-client.bin`), the Steam sign-in (`steam-account.bin`), the learned voiceprint (`voice/my-voice.bin`), the saved Riot sign-in files (`riot-accounts`) and the store secrets are current-user DPAPI blobs (`Services/ExoDpapi`) whose file DACL `Services/SecretFileAcl` best-effort restricts to the current user and SYSTEM. Same-user malware can still read them; DPAPI is not an application sandbox.
- Logs also redact secrets logged with no label: three-part tokens (JWT, Discord) and long mixed-case runs (OAuth access tokens). Single-case hex such as download hashes stays readable.
- Usage data, crash reports and diagnostic logs are off until the player turns them on (`docs/decisions/2026-12-06-local-only-opt-in-data.md`); with a switch off nothing is queued, posted or kept.

## Anti-cheat safe (always)

- No kernel hacks or bypass for Vanguard, EAC, BattlEye, or Steam DRM.
- Cleanup after launch only soft-closes store **UI** processes — never anti-cheat. `Helpers/ProcessTermination.Kill` refuses Vanguard, EAC, BattlEye, FACEIT, PunkBuster, XIGNCODE3, GameGuard, ACE and any game's `_BE`/`_EAC` launcher, at the root and in every process of a tree, and reports a refused close as not ended.

## Red-team attacks

This public snapshot omits the internal security harnesses. The regular Launcher suite retains the regression tests for fixes.

## Reporting

Send security-relevant bugs through [getexo.app/help](https://getexo.app/help). Do not include tokens, account exports, store ids, local paths, or other personal data in a report. Bypass requests will be closed.
