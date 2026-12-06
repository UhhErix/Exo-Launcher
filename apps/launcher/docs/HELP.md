# Getting started and help

## Install and update

1. Download **ExoLauncher-Setup.exe** from the [latest release](https://getexo.app/download/launcher).
2. Run it, choose Install, then Launch Exo. First run asks you to make your Exo account (or sign in to the one you have, and restore your data), then for your game clients and stores, your music service, Discord and your capture keys, and offers to remove the apps Exo replaces. The installer fetches what Exo needs beside itself, so everything is ready on first run.
3. Exo finds your games. It checks for a new version each time it starts; when there is one, it asks before you start, with **Update now**, and never while Exo is already open. During a game, **Update now** downloads the update and it goes in after the game, the next time Exo opens. **Settings > General** shows it too, with **Install update**. Exo checks there is room on the drive before it downloads. Your settings, library and sign-ins stay.

Exo needs **Windows 11 x64** and installs for your Windows user only. The installer isn't code-signed yet, so SmartScreen may warn the first time: choose **More info**, then **Run anyway**. Each release lists the installer's SHA-256.

To uninstall, open **Windows Settings > Apps > Installed apps**, choose **Exo Launcher**, then **Uninstall**. Your games, settings and accounts stay on your PC.

Exo's icon sits in the taskbar's hidden icons while it runs: press it to open Exo, or right-press it for **Open** and **Quit**.

## Find anything

Each room has a short page of its own: [Exo's rooms](rooms/README.md).

Press **Ctrl+K**, or the Exo mark at the top left, to reach any room, game, action, music control, or Discord's DMs and servers. Ctrl+K brings back your last search, selected, so typing replaces it.

## Look and feel

**Settings > General**:
- **Text size**. Motion follows Windows' own **Animation effects** setting. **Settings > Library** has **Show tools and soundtracks** (servers, SDKs and soundtracks in the Library).

Every screen gets the same layout: on a 1440p or 4K screen Exo draws the 1080p layout larger, so it looks the same, only sharper.

## Library

- **A game is missing.** Press **More** on the grid's title line, then **Refresh library**. Exo reads every store again. For Epic, GOG or Amazon, sign in under **Settings > Library**. For a game outside any store, press **More > Add a game** and pick its .exe, or **Find a game in a folder**.
- **Play, install and update.** Click a game to open its page, or right-click it for Play or Install and Open folder. Downloads and updates show on the game's card. Downloads can pause while you play and wait for the hours you set in **Settings > Downloads**.
- **Folders.** **More > New folder**: name it, pick a color and tick its games. A game can be in as many folders as you like: right-click it and tick or untick its folders, or pick **New folder** to start one with it. Right-click a folder to edit or delete it (its games go back to the grid). An open folder's sort menu orders its games by **Folder order** (the order you added them) or as the Library sorts. A folder is also how you keep favorites.
- **A folder's picture.** In **Edit folder**, press **Add picture** (or drop a PNG, JPEG or WebP under 15 MB on the sheet), then drag and zoom it in the cropper and press **Done**. **Remove picture** puts the games' covers back.
- **Hide a game.** Right-click it and choose **Hide**: it leaves the grid and its folders. The sort menu's **Show > Hidden games** lists the games you hid, each with **Unhide**; Ctrl+K still finds them.
- **Uninstall.** **Uninstall** in a game's **Properties** removes it through its store, after Exo asks you once. When the store asks you to confirm, or only its app can remove the game (Xbox), that window shows. A game you added yourself says **Remove**, and Exo leaves its files where they are.
- **Properties.** The sliders button on an installed game's page, or right-click its card: launch options, language, betas, checking its files, **Rebuild shaders** (Call of Duty: when colors or textures look wrong after a game or driver update, the game builds its shaders again as it next starts), moving it to another drive, its DLC or optional content (for example a high-resolution texture pack) on or off, and **Artwork** to replace its cover with your own picture. Anything that downloads or deletes shows its size and asks first. Cloud saves, updates, the Steam overlay and Steam Input have no switch: Exo keeps them right for each Steam game (cloud saves on, updates kept, the overlay only for games that sell through Steam, play online with friends or Remote Play Together, or use Steam Input). Where Steam Input maps your controller, **Controller in Steam** opens Steam's own page for its layout.
- **Steam Family.** Games your Steam Family shares show in the Library next to your own and install through Steam. One that plays offline (single-player or on one screen, with no anti-cheat) starts with Steam in its own offline mode, and Steam goes back online once you stop playing; one that plays online, or has an update waiting, starts with Steam online, and Play says why. Offline mode needs Steam to remember your sign-in.
- **Steam offline mode.** **Settings > Library > Game stores > Offline mode**, under Steam, restarts Steam out of sight in its own offline mode until you turn it off. Steam doesn't switch while a Steam game runs or while it downloads, and says why.
- **A store's servers are down.** When Steam can't reach its servers (or hangs on Loading User Data), Exo says so once. Press **Play offline** there, or Play on a Steam game, and Exo restarts Steam in its own offline mode after asking; it needs Steam to remember your sign-in. Exo switches Steam back online once its servers answer, and says so. GOG games start without GOG Galaxy anyway, and the Epic Games Launcher goes offline by itself. The EA app and Ubisoft Connect have **Go offline** in their own menus; Battle.net plays offline only the few games that support it, and Riot games need Riot's servers.
- **More than one account.** **Settings > Library** lists the Steam accounts Steam remembers and the Riot accounts Exo saved: **Switch** restarts that store's client as the other account, and **Add account** opens its own sign-in. Epic, GOG and Amazon have their own Account menu.
- **Steam stays current, on its beta.** Steam downloads its own updates while it runs and installs them only as it next starts, which is when "Updating Steam" shows. Exo starts Steam again out of sight once one is waiting, while no game runs and Steam's window is closed, so the update is in before you press Play. Exo also puts Steam on its Beta Update once (Steam's own Client Beta Participation); leave it there and Exo leaves it.
- **Epic's new launcher.** On a PC with the old Epic Games Launcher, **Settings > Library > Epic > Account > Switch to Epic's new launcher** downloads Epic's installer from Epic and opens it; it moves your games over and takes out the old launcher.
- **Quiet stores.** Steam's and Epic's own pop-ups and sounds stay off for every account on this PC, Steam's controller notes before a game ("Grab a controller and kick back!") included, and the Steam overlay is off for every Steam game that doesn't need it. Hours add up every Steam and Epic account on this PC.

## Discord

**Discord** is **Exo's own client**; there is no Discord app to install. Open the room, then on your phone open Discord, go to **You > Scan QR code** and scan the code; confirm on the phone. Exo never sees your password.

- **Now.** The room opens on Now: the voice rooms your friends are in, with **Join** on each, the friends playing or listening to something, and what is unread across your conversations and servers, with **Mark all read**. **Friends** is its own place, with how many are online. Friends who use Exo see the game you opened from Exo, and a game you are installing, building shaders for or have ready, under your name; Discord and its apps don't. There is no switch for it; games you hide or add yourself are never named, and nothing is said while you're Invisible. **Shop**, beside Home at the top of the room, opens Discord's Shop in one press.
- **The list.** One list on the left keeps its shape on every page: Now, Friends, your conversations with their last line, then your servers as rows with their picture, name, who is in voice and your mentions. The server you are in opens its channels under its row, so another server is one press away. A conversation opens in one column; its head ends with the people pill, search and a **More** menu for threads, pins and notification settings. Pin and unpin a message from its menu in a DM or group as in a server. A line of each message shows once Exo has seen it this session, and stays hidden while Streamer Mode is on.
- **Calls.** Click a voice channel to join it, or the call button at the top of a DM; a call floats at the foot of the room. Share Your Screen in a call opens Exo's own picker (an app or a screen, with its sound), and Turn On Camera shares your camera.
- **Invites.** A discord.gg or discord.com/invite link joins the server right here.
- **Menus.** Right-click a person for their menu (with Timeout, Kick, Ban and Roles where you have the permission), a message for its menu, or a picture to copy or save it. **Report** on someone else's message, on a person, on a server you don't own or on an event asks Discord's own questions step by step, then offers Block and Ignore. Right-click a server for everything Discord's menu has there (Server settings straight to a page, Create, Move to, Copy server info), and a server folder for its name and color. Right-click a thread or forum post (in the sidebar, the Threads list or a forum) for Mute, Notification settings, Join or Follow, and for its owner or a moderator Edit tags, Pin, Close and Lock; the threads you're in show under their channel. Right-click an emoji in the picker to add it to your favorites.
- **Settings.** Exo's Settings › Discord holds them, on six pages: Voice and video (noise suppression, echo cancellation, Push to Talk, sensitivity, attenuation, camera), Chat (what messages show, text size, motion, Streamer Mode, Developer Mode), Notifications (with every sound), Privacy, Account (your profile, connected apps and **Log out**) and Keybinds. Settings that belong to your Discord account change it everywhere you use Discord. Exo keeps Discord's data and privacy switches off for you (data to improve and personalize Discord, sponsored content, your messages on web pages, profile-update pings, messages from friends in games), and your account's language and time format follow your PC's, so those have no switches.

Notifications follow your Discord notification settings and go away when you read the chat, here or in any Discord app. Discord's terms don't allow other clients, so use it at your own risk.

## Discord accounts

Exo's Discord room is its own client, signed in with your account. It talks to Discord as its own app, not as Discord's official app. Discord's terms don't allow third-party clients, and Discord may lock or disable an account it flags. Exo can't prevent a lock, so using it is your choice.

What Exo does to stay low-risk:

- **Nothing happens on its own.** Exo doesn't join or leave servers, send messages, add or remove friends, open DMs, or edit your profile unless you press something. Member lookups and read receipts follow what you open.
- **Discord's own gateway.** Exo connects to Discord's official gateway (`gateway.discord.gg`) like Discord's app does, and keeps one connection open.
- **Slow retries.** When the connection drops, Exo waits about a second, then doubles the wait up to a minute, with a little random spread. A connection that stays up for a minute starts the wait over. Discord's rate limit waits a full minute.
- **Settings at sign-in.** Each sign-in, Exo checks Discord's privacy switches and turns off the data-use ones that are on. It also sets your account's language and time format to your PC's when they differ. It writes your account only when something differs.

Commonly reported triggers for locks (not an official list):

- Joining or leaving many servers in a short time.
- Reconnecting or signing in again and again.
- Opening many new DMs or group DMs quickly.
- Adding, removing or blocking many friends, or changing your profile quickly.

If your account is locked: reset your password at discord.com first, then appeal through Discord's help center at support.discord.com. Exo's **Log out** (Settings › Discord › Account) signs this PC out of Discord.

## Music

Pick Spotify, Apple Music or YouTube Music in **Settings > General**, then press **Sign in** in the Music room and sign in on the service's own page. Each service needs its paid plan: Spotify Premium, YouTube Music Premium or an Apple Music subscription. If the Spotify app is running when Exo starts Spotify's player, Exo closes it, because a running app keeps the player from loading. **Songs**, under Home, lists every song you saved. A Spotify link someone sends you in Discord opens here, and pasting a Jam link into **Jam** joins it. The mini player in the top bar controls playback from every room.

If the Music room stays empty or signed out, check that the service works in your browser, then sign in again from the Music room.

## Captures

The Capture button in the top bar, or its keys (set in **Capture settings**, in the Capture menu and in **Captures**), saves an instant replay, starts or stops a recording, or takes a snip. **Captures** lists them by game, with trim, favorites, copies sized for Discord or vertical video, **Make reel** (on a game, its latest session's clips, or its starred ones when two or more are starred; or on the clips you pick with **Select**), which joins them in the order they were made into one new clip, and **Send to Discord**, which copies the file and opens the Discord room for you to paste it. While you aren't playing (and a laptop is plugged in), Exo re-saves your recordings at about a third of the size with the audio untouched, one at a time, biggest first, after checking each new file looks the same as the original; the original goes to the Recycle Bin only then. **Capture settings > Make recordings smaller** turns it off, and **Make smaller** on a recording does that one now. A capture holds the game's sound and your microphone, each also on its own track; a Discord call's voices are left out unless you turn on **Capture settings > Record the call's voices**, which also tells everyone in a call in Exo, as Discord's clips do. A red dot beside **Voice connected** means someone else in the call has clips on.

**Notes** in Captures (or **New note** and **Open notes** in the Capture menu, or Ctrl+K) holds your notes: each is a plain text or Markdown file in `Documents\Exo Notes` (your user folder's `Exo Notes` when Documents is kept in OneDrive), saved as you type and named for its first line. The notes you had open come back as tabs. **Open** (Ctrl+O) edits any text file where it is; it is written only when you press **Save** (Ctrl+S), and its edits wait on this PC until then, after a restart too. Ctrl+F finds and Ctrl+H replaces, a right-click on an underlined word gives Windows' spelling suggestions, and **Text** or **Markdown** sets a note's kind; a Markdown note has a formatting bar and **Preview**, where a checklist's boxes tick. To open .txt, .md and .log files with Exo, **More > Open text files with Exo** adds Exo to Windows' Open with and Default apps and opens Default apps, where you pick **Exo Notes**; Exo never changes your defaults itself. **More > Stop opening text files with Exo** takes it back.

## Your Exo account

An Exo account (an email address and a password) is required. While this PC is signed out, Exo opens on its account screen at every start: create an account or sign in. If Exo's account service can't be reached, **Continue without an account** lets that run through, and Exo asks again when the service answers and no game is running. Exo shows a recovery code once; keep it, because it is the only way back in if you forget the password. The account syncs your settings, playtime, Xbox and Riot hours, Riot ID, custom covers and music service between your PCs, sealed on the service. **Settings > Account** shows your email and the PCs signed in, and lets you remove one, change the password, make a new recovery code, export your data, sign out or delete the account (your data stays on this PC).

## Your data

Everything Exo keeps is in `%LocalAppData%\ExoLauncher`, your captures in your Videos folder and your notes in `Documents\Exo Notes`. Exo has no ads and no third-party analytics. It needs an Exo account (below), and every install sends anonymous app data (how long things take and where they fail, tied to a random install ID and never to you) and the crash and error reports described below. Exo backs up everything you chose (settings, folders and their pictures, covers, games you added, playtime, Riot ID and per-game choices) to `Documents\Exo\Backups\Launcher`: when Exo starts (only if none was written that day), when the last game running closes and when Exo closes, and **Settings > General > Backups** has Back up now, Export and Import. A new PC or a Windows reinstall offers to restore it at setup. No sign-in or token is ever in a backup. The [privacy policy](../PRIVACY.md) lists every network request.

## Crash and error reports

Exo sends a short report when something breaks (every install does; Settings › Privacy shows each one that was sent): a crash, a freeze (Exo stops answering for more than 5 seconds while it is on screen), a WebView2 browser that exits, Discord's connection or voice failing five times in a row, Exo Capture exiting with an error, a store launch or install failing, an update failing, an error inside Exo's own pages, or an error log you copy. **Delete my data** there removes what Exo's service holds.

A report holds Exo's version, your Windows build (numbers only), the type of error and a log excerpt of up to 8 KB. If Exo's service is busy or can't be reached, the report is kept on your PC (five at most) and sent at a next start. Before anything leaves your PC, Exo removes paths, web addresses, machine and user names, IP addresses, emails, ids and tokens, Discord ids and names, game titles from your library and account names. No IP address is stored, and no account, Discord, Steam or other id is stored. The service keeps each report for 30 days, then deletes it; it also counts reports by app, version, error type and day for 90 days, with no install ID, emails the team, and posts in a private Discord channel when one is set up, the first, 10th, 100th and 1000th report of an error in a version, with the end of its scrubbed log, and a daily summary. Those emails are not covered by **Delete my data**. A PC sends at most one report of the same error and cause per UTC day, and five reports per UTC day in all.

**Copy logs** still lets you copy an error's log yourself. Copying it also sends one report of that error, as above. The full log stays in `%LocalAppData%\ExoLauncher\logs\app.log` (the previous run's log is kept as `app.log.1`) and is not sent anywhere unless you send it.

To stop these reports, block reports.getexo.app in your firewall.

## Report a problem

Settings > About > Report a problem opens the [report form](https://getexo.app/help) with your Exo version filled in. If Exo showed an error, click Copy logs beside it and paste the result into the form: it holds the error and the log lines that explain it, with passwords, keys, account ids and your Windows user name taken out. You can also send a report through [getexo.app/help](https://getexo.app/help).
