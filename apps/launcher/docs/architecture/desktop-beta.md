# Beta desktop: state, effects and rendering

Decision, 2026-12-11. Build the desktop around **one owner per resource**. A room is a view of that resource. Showing it should not restart the engine, repeat a command, or decide what the user meant to save.

## If we started today

Keep three boundaries. Rune owns focus, navigation, layout, selection and the current interaction. The Windows host owns persistence, OS operations and provider adapters. Processes outside that pair own their lifetimes: the capture add-on, official store clients and the user's Discord. Keep the typed wire between the first two. Moving storage or OS handles into the render loop would increase coupling and put recovery on the input path. Replacing the wire would not fix stale replies.

Within the shell, split state by lifetime rather than by screen. Each resource needs its own snapshot, pending intent and revision. The UI can display an intent before persistence succeeds, but it must retain the last confirmed value. Effects belong at the command boundary. Keep rooms alive across tab changes and dispose them on explicit sign-out, provider change or shutdown. Replace the visible room in one frame; interpolate the selected tab background, not the content of two rooms and a native window.

## Findings and changes

| Failure mode | New behavior and check |
| --- | --- |
| An ordinary Settings visit sent two preference reads and a manual update request. A slow result could overwrite a choice or show an unsolicited offer. | Setup and Settings share the preference path in `settings_state.rs`. Reads check the current host generation and preference revision. A failed write restores the prior choice. The Music room can present a pending switch when the sheet closes; leaving the sheet open does not restart the player before confirmation. `settings_host_tests.rs` and `music_host_tests.rs` cover both paths. |
| UI readiness and Settings latency were reported during state construction. | `main.rs` calls `record_shell_presentation` at the interactive frame boundary. `presentedMs` measures the interval from open to this callback, not physical display scanout. Dismissing before presentation cancels that sample. |
| Every Library snapshot hit traversed all games and hashed each title, identifier, store and several flags. | Use the catalogue revision. Replace batches via `apply_library`; edit an individual game through `games_mut` or bump the revision at the event boundary. Compare the smaller query, hidden and recent inputs by value. Minute changes still expire time-dependent sorting. A cached read no longer walks the catalogue. |
| Music placed an extra status row above placeholder artwork. The whole row jumped when results arrived. | Loading uses the real header slot, spacing and featured-column calculation. Use `music::stage_proof::render_stage_music_proofs` to compare loading to Home. |
| The MusicKit bridge collapsed missing catalog IDs, failed requests and empty lyrics into zero lines. | Resolve a library item's own catalog relationship, including alternate player shapes. Prefer timing and preserve usable plain lines. Log only a bounded result category, HTTP status, count and timing flag for lyrics. A temporary failure can be retried in place. A fixture cannot verify subscriber entitlement. |

## Discord decision

Exo draws the tab, call indicator, startup and recovery controls. Phoenix owns conversations, voice, sharing and account state. A user-started guest must remain open on release. The host owns positioning, visibility and restoration. Render the handoff with `shell_proof::render_desktop_states`, which uses local state and sends no input to Discord.

The [Social SDK overview](https://docs.discord.com/developers/discord-social-sdk/overview) and [communications guide](https://docs.discord.com/developers/discord-social-sdk/core-concepts/communication-features) describe one-to-one messaging, linked server channels, game lobbies and voice. They do not establish access to the full user's inbox, every server and channel, notification semantics, or full desktop sharing controls. The retired client notes in `8d3b1d24e^` (`discord-client.md` and `discord-video.md`) also record gaps in everyday interactions and streaming. A bridge to a subset would leave the user operating two clients.

Revisit native replacement when a supported interface covers those workflows. Require end-to-end checks against the official experience for account recovery, permissions, unread state, reactions and attachments, notifications, device changes, calls, stream quality and source switching, reconnect and crash recovery. A matching still image is insufficient.

## Next constraints

- The general `AppState` still permits direct vector mutation. Make the catalogue private behind a small read-only index and command API when the remaining fixture writers migrate. Any new production edit must invalidate both sorted rows and the grid.
- Convert remaining raw host callbacks by resource, including a disconnect path that ends busy state. A session generation does not order two writes within the same connection.
- Keep local measurement separate from provider latency. Record queue preparation, MusicKit queue construction and playback confirmation independently. Do not infer lyric availability from HTTP 0 or preserve request URLs, user IDs or playback history in diagnostics.
