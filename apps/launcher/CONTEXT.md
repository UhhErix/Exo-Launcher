# Exo Launcher — domain

A Windows 11 desktop app. Steam, Epic, GOG, Riot and the other official clients stay where the vendor installed them; Exo commands them and hides their chrome. It is not a DRM, ownership or anti-cheat bypass.

## Glossary

| Term | Meaning |
| --- | --- |
| **Exo Launcher** | This app: a headless .NET 11 Win32 + WebView2 COM service host that spawns the native Rust/Rune UI (`exo-ui.exe`, `native-ui/`) over named pipes under `contracts/host-v1.json`. Rooms: Library, Discord, Music; Captures for snips and recordings; Settings is the gear. WebView2 remains for browser-hosted pages: the music web players and store sign-in (`ExoLauncher/Services/StoreAuthWindow.cs`). |
| **exo-ui** | The native UI, a Cargo workspace on Exo's Rune fork (`UhhErix/rune`, pinned in `native-ui/Cargo.toml`) built with wgpu DX12. Its crates: `exo-wire`, `exo-rpc`, `exo-kit`, `exo-ui`, `exo-capture`, `exo-voice-ml`, `exo-delta`, `exo-installer`. |
| **Exo Island** | The Bar's live capsule left of the room tabs: a Discord call outside the room. Nothing live, nothing drawn. |
| **Library** | Installed and owned-not-installed titles as covers, with Continue and folders. Details open as a sheet over it. |
| **Store backend** | The official client Exo detects and commands. Its files are never copied into Exo. |
| **Steam IPC** | `ExoLauncher.SteamIpc` via `steamclient64.dll`. Install/update/uninstall proof is ACF `BytesDownloaded`, not Steam chrome. |
| **Legendary** | Epic agent. |
| **gogdl** | GOG agent. |
| **Local debug build** | `Run-ExoLauncher.ps1` → `ExoLauncher\bin\x64\Debug\…\ExoLauncher.exe`; it picks up `native-ui\target\release\exo-ui.exe` when that is built. |
| **Exo Voice** | Exo's own voice cleanup for Discord calls and the microphone (`exo-voice-ml`; Settings › Discord › Voice and video). |
| **Captures** | Exo Capture's sheet: instant replay, recordings and snips, their trim, reels and exports (`capture/`, a separate MIT program). Not a room tab; it opens from the Capture button and Ctrl+K. |
| **Shipped install** | `%LOCALAPPDATA%\ExoLauncher\app\ExoLauncher.exe`. After host or UI changes, publish and swap it in with `tools\swap-dev.ps1` (AGENTS.md › Ship). |
| **Uninstall / Remove** | Uninstall removes a store game through its store; Remove takes a game added from a folder or .exe out of the Library and leaves its files. Two clicks (the button, then Confirm). |
| **Discord** | The room that is Exo's own Discord client (`discord.*`, `Services/DiscordClient`; the room's id is still `friends`, and a saved place's `friends` is the Home place): Discord's servers, DMs, messages and calls drawn by Exo. Inside, one list holds **Now** (the voice rooms friends are in, what they play, what is unread), **Friends**, your conversations and your servers as rows. Discord owns the account and data; Exo has no roster, profile or social service of its own. The Discord desktop app is not hosted. |
| **Music** | Exo's own player over the selected service, which runs hidden as the engine and is driven through its own APIs: Spotify's web player (`spotify.*`), Apple Music's web player (`applemusic.*`), YouTube Music's web player (`ytmusic.*`). Exo never handles audio, tokens or entitlements. The mini player's song comes from the service's page and its volume is the app's own. No native MusicKit or Spotify SDK. |
| **Exo account** | Required for everyone: email and password at `accounts.getexo.app` (`Services/Account`, the live Worker's source in `cloud/account`). Setup asks for it right after Welcome and, while a PC is signed out, Exo opens on the account screen at every start, with no skip; only an unreachable service lets **Continue without an account** through until it answers. It syncs the player's choices and playtime (`PlayerData.cs` says what and how). The service holds a keyed digest of the email, never the address. |
| **Anti-cheat check** | `Services/AntiCheatCheck.cs`: the one answer to "does this game run anti-cheat?", from evidence on disk (store, known game, anti-cheat folders, files and stubs, services, Steam's own word, and the title list, which always counts). Unknown (a folder that cannot be read) counts as yes. Exo never changes Riot's games or Vanguard's driver and service. It may hide and close the Riot Client's windows, ask it to quit, switch its signed-in account, and, if you choose, take Vanguard's tray icon out of start-up. |

Retired and deleted, not to be revived: Exo Mouse and the Devices room (`mouse/`, `@openmouse/protocol`); Exo Shaders and the PC room's shader board (`shaders/`, SCSKiller); the PC room and its tuning (Auto tune, Autopilot, GPU profiles, HDR and Display, drivers, drives, compression, upscalers, frame generation, the FPS counter); the Apps room and its cleaner; the Store room and its wishlist; the WinUI 3 / Win2D host; the classic React UI (`ui/`) and its WebView shell; the older optional account of Exo 3.3 and 3.4; the hosted Discord desktop app; native MusicKit/Spotify SDK players; the hosted Spotify desktop app.

## Avoid

- Treating Exo as a DRM or ownership bypass. Exo sells nothing: a game opens in the vendor's own store.
- "DepotDownloader", nested Steam, OCR/SendInput as the Steam install path.
- Killing `vgk` / `vgc` / Vanguard / EAC / BattlEye.
- Product names other than Exo Launcher (and Exo's own parts: Exo Voice, Exo Capture, Exo Shield).
- Reviving a PC room, a Store room, the Apps cleaner or Exo Mouse.