# Rooms roadmap

These are the Launcher's Rooms: three tabs in the Bar — Library, Discord and Music — plus
Settings, which opens from the gear. The tabs are `Room::NAV_TABS` in
[state.rs](apps/launcher/native-ui/crates/exo-ui/src/state.rs).
Exo Launcher isn't out yet. **Built** means the Room is in this source, not that every feature works
with every store, service or device. See the [support matrix](apps/launcher/docs/SUPPORT_MATRIX.md)
for those limits. Store, PC and Devices are not rooms.

[CODEOWNERS](.github/CODEOWNERS) has one repository-wide rule and no Room-specific
overrides, so every Room has the same code owner.

| Room | Code owner | Status | What's available |
| --- | --- | --- | --- |
| [Library](apps/launcher/docs/HELP.md#library) | @UhhErix | Built | Browse and launch games from one library; install and update where the store supports it. |
| [Discord](apps/launcher/docs/HELP.md#discord) | @UhhErix | Built | Hosts the official Discord desktop app for servers, messages and calls. |
| [Music](apps/launcher/docs/HELP.md#music) | @UhhErix | Built | Play Spotify, Apple Music and YouTube Music through their web players. Each service has its own sign-in and subscription requirements. |

Settings opens from the gear and is not a nav tab. Captures is not a Room either: the Bar's
Capture button opens its Capture menu, and **Open captures** in that menu opens your captures.
