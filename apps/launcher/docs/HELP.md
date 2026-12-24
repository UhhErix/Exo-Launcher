# Getting started and help

## Install and update

Exo Launcher isn't out yet. When it is:

1. Download **ExoLauncher-Setup.exe** from [getexo.app/download](https://getexo.app/download).
2. Run it. It installs at once and opens Exo when it's done. The first run checks that Steam and Epic are current and offers a backup it found so you can restore it. Usage data and crash reports stay off unless you turn them on in Settings. The installer fetches what Exo needs beside itself, so everything is ready on first run.
3. Exo finds your games. It checks for a new version each time it starts; when there is one, it asks before you start, with **Install update**, and never while Exo is already open. During a game, **Install update** downloads the update and it goes in after the game, the next time Exo opens. **Settings > About and privacy** shows it too, with **Install update**. Exo checks there is room on the drive before it downloads. Your settings, library and sign-ins stay.

Exo needs **Windows 11 x64** and installs for your Windows user only. The installer isn't code-signed yet, so SmartScreen may warn the first time: choose **More info**, then **Run anyway**. Each release will list the installer's SHA-256.

To uninstall, open **Windows Settings > Apps > Installed apps**, choose **Exo Launcher**, then **Uninstall**. Your games, settings and accounts stay on your PC.

Exo's icon sits in the taskbar's hidden icons while it runs: press it to open Exo, or right-press it for **Open** and **Quit**.

## Find anything

Each room has a short page of its own: [Exo's rooms](rooms/README.md).

Press **Ctrl+K**, or **Search** at the top left, to reach any room, game, action, music control. Ctrl+K brings back your last search, selected, so typing replaces it.

## Look and feel

**Settings > General**:
- **Text size**. Motion follows Windows' own **Animation effects** setting. **Settings > Library and downloads** has **Show tools and soundtracks** (servers, SDKs and soundtracks in the Library).

Every screen gets the same layout: on a 1440p or 4K screen Exo draws the 1080p layout larger, so it looks the same, only sharper.

## Library

- **A game is missing.** Open **Sort and filter > Refresh library** next to the search box. Exo reads every store again. For Epic, GOG or Amazon, sign in under **Settings > Library and downloads**. For a game outside any store, choose **Add a game** and pick its .exe.
- **Play, install and update.** Click a game to open its page, or right-click it for Play or Install and **Show install folder**. Downloads and updates show on the game's card. Downloads can pause while you play and wait for the hours you set in **Settings > Library and downloads**.
- **Hide a game.** Right-click it and choose **Hide game**: it leaves the grid and Continue. The sort menu's **Show > Hidden games** lists the games you hid, each with **Unhide**; Ctrl+K still finds them.
- **Uninstall.** **Uninstall** in a game's **Properties** removes it through its store, after Exo asks you once. When the store asks you to confirm, or only its app can remove the game (Xbox), that window shows. A game you added yourself says **Remove**, and Exo leaves its files where they are.
- **Properties.** Right-click an installed game and choose **Properties** for launch options, language, betas, checking its files, **Rebuild shaders** (Call of Duty: when colors or textures look wrong after a game or driver update, the game builds its shaders again as it next starts), moving it to another drive, its DLC or optional content (for example a high-resolution texture pack) on or off, and **Replace cover** to replace its cover with your own picture. Anything that downloads or deletes shows its size and asks first. Cloud saves, updates, the Steam overlay and Steam Input have no switch: Exo keeps them right for each Steam game (cloud saves on, updates kept, the overlay only for games that sell through Steam, play online with friends or Remote Play Together, or use Steam Input). Where Steam Input maps your controller, **Controller in Steam** opens Steam's own page for its layout.
- **Steam Family.** Games your Steam Family shares show in the Library next to your own and install through Steam. One that plays offline (single-player or on one screen, with no anti-cheat) starts with Steam in its own offline mode, and Steam goes back online once you stop playing; one that plays online, or has an update waiting, starts with Steam online, and Play says why. Offline mode needs Steam to remember your sign-in.
- **Steam offline mode.** **Settings > Library and downloads > Game stores > Offline mode**, under Steam, restarts Steam out of sight in its own offline mode until you turn it off. Steam doesn't switch while a Steam game runs or while it downloads, and says why.
- **A store's servers are down.** When Steam can't reach its servers (or hangs on Loading User Data), Exo says so once. Press **Play offline** there, or Play on a Steam game, and Exo restarts Steam in its own offline mode after asking; it needs Steam to remember your sign-in. Exo switches Steam back online once its servers answer, and says so. GOG games start without GOG Galaxy anyway, and the Epic Games Launcher goes offline by itself. The EA app and Ubisoft Connect have **Go offline** in their own menus; Battle.net plays offline only the few games that support it, and Riot games need Riot's servers.
- **More than one account.** **Settings > Library and downloads** lists the Steam accounts Steam remembers and the Riot accounts Exo saved: **Switch** restarts that store's client as the other account, and **Add account** opens its own sign-in. Epic, GOG and Amazon have their own Account menu.
- **Steam stays current, on its beta.** Steam downloads its own updates while it runs and installs them only as it next starts, which is when "Updating Steam" shows. Exo starts Steam again out of sight once one is waiting, while no game runs and Steam's window is closed, so the update is in before you press Play. Exo also puts Steam on its Beta Update once (Steam's own Client Beta Participation); leave it there and Exo leaves it.
- **Epic's new launcher.** On a PC with the old Epic Games Launcher, **Settings > Library and downloads > Epic > Account > Switch to Epic's new launcher** downloads Epic's installer from Epic and opens it; it moves your games over and takes out the old launcher.
- **Quiet stores.** Steam's and Epic's own pop-ups and sounds stay off for the accounts you sign in to while Exo runs, Steam's controller notes before a game ("Grab a controller and kick back!") included, and the Steam overlay is off for every Steam game that doesn't need it. Uninstalling Exo puts them back as they were, except what you changed yourself since, and, with one Steam account on this PC, takes out the Steam shortcuts Exo added for games sent through Steam Input. Hours add up every Steam and Epic account on this PC.

## Discord

Open the **Discord** tab to use the official Discord desktop app inside Exo. Exo finds the app automatically. If it isn't installed, select **Get Discord**. Use Discord itself for account settings, chat and calls. Click an active call in the top bar to go back to Discord.

## Music

Pick Spotify, Apple Music or YouTube Music in **Settings > General**, then press **Sign in** in the Music room and sign in on the service's own page. Each service needs its paid plan: Spotify Premium, YouTube Music Premium or an Apple Music subscription. If the Spotify app is running when Exo starts Spotify's player, Exo closes it, because a running app keeps the player from loading. **Songs**, under Home, lists every song you saved. The mini player in the top bar controls playback from every room.

If the Music room stays empty or signed out, check that the service works in your browser, then sign in again from the Music room.

## Captures

**Copy text from a snip.** Open the snip editor and choose **Copy text** (**Ctrl+Shift+C**). To copy just part of the text, crop the snip first. Windows reads the edited image on this PC. You can close without saving the crop. **Ctrl+C** copies the image instead.

The Capture button in the top bar opens a menu with **Save replay**, **Start recording** or **Stop recording**, and **Snip screen**, plus **Open captures** and **Capture settings**. While a recording runs, the button shows the time recorded; a saved capture says so with **Show in folder**, and one that fails says why. **All captures** lists your clips and screenshots, newest first, with **Open**, **Show in folder** and **Delete**, which sends the capture to the Recycle Bin. **Capture settings** has three groups. Recording: **Instant replay**, **Replay length** and **Record voice chat**. Hotkeys: the keys for Save replay, Record and Screenshot, and **Print Screen snips**. Storage: **Save to**, **Max storage** and **Auto-delete after**. Instant replay runs only while a game from your Library is open unless **Capture settings** says otherwise. A capture holds the game's sound, and your microphone once you choose one under **Microphone** (it starts **Off**, and Off never opens it), each also on its own track; a Discord call's voices are left out unless you turn on **Record voice chat**.

## Your data

Everything Exo keeps is in `%LocalAppData%\ExoLauncher`, your captures in your Videos folder. Exo has no account of its own, nothing is synced between PCs, and there are no ads and no third-party analytics. Usage data, crash reports and diagnostic logs are off until you turn them on in **Settings > About and privacy**, and nothing is sent before that. Exo backs up everything you chose (settings, covers, games you added, playtime and per-game choices) to `Documents\Exo\Backups\Launcher`: when Exo starts (only if none was written that day), when the last game running closes and when Exo closes, and **Settings > General > Backups** has Back up now, Export and Import. A new PC or a Windows reinstall offers to restore it at setup. No sign-in or token is ever in a backup. The [privacy policy](../PRIVACY.md) lists every network request.

## Crash and error reports

With **Crash reports** on, Exo sends a short report when something breaks (Settings > About and privacy shows each one that was sent): a crash, a freeze (Exo stops answering for more than 5 seconds while it is on screen), a WebView2 browser that exits, Exo Capture exiting with an error, a store launch or install failing, an update failing, an error inside Exo's own pages, or an error log you copy. **Delete my data** there removes what Exo's service holds.

A report holds Exo's version, your Windows build (numbers only), the type of error and a log excerpt of up to 8 KB. If Exo's service is busy or can't be reached, the report is kept on your PC (five at most) and sent at a next start. Before anything leaves your PC, Exo removes paths, web addresses, machine and user names, IP addresses, emails, ids and tokens, Discord ids and names, game titles from your library and account names. No IP address is stored, and no account, Discord, Steam or other id is stored. The service keeps each report for 30 days, then deletes it; it also counts reports by app, version, error type and day for 90 days, with no install ID, emails the team, and posts in a private Discord channel when one is set up, the first, 10th, 100th and 1000th report of an error in a version, with the end of its scrubbed log, and a daily summary. Those emails are not covered by **Delete my data**. A PC sends at most one report of the same error and cause per UTC day, and five reports per UTC day in all.

**Copy logs** still lets you copy an error's log yourself. Copying it also sends one report of that error, as above, when **Crash reports** is on. The full log stays in `%LocalAppData%\ExoLauncher\logs\app.log` (the previous run's log is kept as `app.log.1`) and is not sent anywhere unless you send it.

With the switches off, Exo sends us no usage data and no crash reports; to stop reports you turned on, turn those switches off in **Settings > About and privacy**.

## Report a problem

Settings > About and privacy > Report a problem opens the [report form](https://getexo.app/help) with your Exo version filled in. If Exo showed an error, click Copy logs beside it and paste the result into the form: it holds the error and the log lines that explain it, with passwords, keys, account ids and your Windows user name taken out. You can also send a report through [getexo.app/help](https://getexo.app/help).
