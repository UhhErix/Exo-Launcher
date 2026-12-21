pub const HOST_CONTRACT_VERSION: u32 = 1;
pub const SCHEMA_HASH: u64 = 0x3eec180c92b0e2e4;
pub const WIRE_SCHEMA_VERSION: u32 = 21;
pub const METHOD_ID_UNKNOWN: u16 = 0;
pub const EVENT_ID_UNKNOWN: u16 = 0;

pub const METHOD_ID_LIBRARY_GET: u16 = 92;
pub const METHOD_ID_LIBRARY_REFRESH: u16 = 93;
pub const METHOD_ID_GAME_GET: u16 = 74;
pub const METHOD_ID_GAME_EXTRAS: u16 = 73;
pub const METHOD_ID_SHELL_BOOTSTRAP: u16 = 106;
pub const METHOD_ID_RPC_CANCEL: u16 = 65535;

pub const EVENT_ID_INSTALL_PROGRESS: u16 = 22;
pub const EVENT_ID_LIBRARY_UPDATED: u16 = 26;

pub const METHODS: &[&str] = &[
    "accounts.add",
    "accounts.epicAdd",
    "accounts.epicImport",
    "accounts.epicNewLauncher",
    "accounts.epicRemove",
    "accounts.list",
    "accounts.remove",
    "accounts.signOut",
    "accounts.switch",
    "achievements.preview",
    "app.checkUpdate",
    "app.installUpdate",
    "app.log",
    "app.logsFor",
    "app.openLogs",
    "app.pendingOpen",
    "app.repairCache",
    "app.updateControlsProbe",
    "applemusic.act",
    "applemusic.start",
    "applemusic.view",
    "art.base",
    "art.refetch",
    "art.replace",
    "art.reset",
    "auth.nativeProviders",
    "backup.decline",
    "backup.export",
    "backup.import",
    "backup.now",
    "backup.restore",
    "backup.status",
    "capture.act",
    "capture.cancelClip",
    "capture.delete",
    "capture.list",
    "capture.reel",
    "capture.reelInfo",
    "capture.replaceShrink",
    "capture.reveal",
    "capture.saveEdit",
    "capture.settings",
    "capture.shrink",
    "capture.status",
    "capture.trim",
    "capture.trimInfo",
    "capture.unseenCount",
    "clients.fix",
    "clients.status",
    "discord.host.bounds",
    "discord.host.channel",
    "discord.host.configure",
    "discord.host.hide",
    "discord.host.open",
    "discord.host.quitting",
    "discord.host.status",
    "discord.host.voice.leave",
    "discord.host.voice.link",
    "discord.host.voice.set",
    "discord.host.voice.state",
    "downloads.list",
    "downloads.move",
    "downloads.pauseAll",
    "downloads.resumeAll",
    "fps.counter",
    "freeGames.get",
    "freeGames.seen",
    "freeGames.set",
    "game.autoUpdate",
    "game.cancelInstall",
    "game.dequeue",
    "game.details",
    "game.extras",
    "game.get",
    "game.install",
    "game.launch",
    "game.openFolder",
    "game.pauseInstall",
    "game.progress",
    "game.properties",
    "game.properties.set",
    "game.repair",
    "game.resumeDownload",
    "game.stop",
    "game.uninstall",
    "game.update",
    "game.upscalers.restore",
    "game.upscalers.status",
    "game.upscalers.update",
    "keys.activate",
    "keys.preview",
    "library.get",
    "library.refresh",
    "library.refreshAll",
    "music.control",
    "music.playback",
    "music.signIn",
    "music.volume",
    "music.warm",
    "playtime.setSeed",
    "report.preview",
    "report.send",
    "runtimes.install",
    "settings.get",
    "settings.set",
    "shell.bootstrap",
    "shell.heartbeat",
    "shell.openUrl",
    "shell.painted",
    "shell.pickFolder",
    "shell.pickProgram",
    "shell.prepare",
    "shell.ready",
    "shell.setChromeLayout",
    "shell.showStore",
    "shell.startupHealthy",
    "shell.windowFocus",
    "shell.windowState",
    "spotify.act",
    "spotify.link",
    "spotify.start",
    "spotify.view",
    "steam.account",
    "steam.downloads",
    "steam.setOffline",
    "steam.signInCancel",
    "steam.signInGuard",
    "steam.signInPassword",
    "steam.signInPoll",
    "steam.signInQr",
    "steam.signOut",
    "stores.auth",
    "stores.check",
    "stores.matrix",
    "stores.outages",
    "stores.playOffline",
    "telemetry.delete",
    "telemetry.sent",
    "telemetry.track",
    "ui.handOver",
    "ui.handoverAck",
    "ui.handoverReady",
    "ui.handoverVerdict",
    "ui.snapshot",
    "weather.get",
    "weather.places",
    "weather.setPlace",
    "web.preferences.get",
    "web.preferences.set",
    "ytmusic.act",
    "ytmusic.start",
    "ytmusic.view",
];

pub const EVENTS: &[&str] = &[
    "accounts.progress",
    "achievement.unlocked",
    "anticheat.missing",
    "app.open",
    "app.updateProgress",
    "app.updateState",
    "backup.stopped",
    "capture.clipProgress",
    "capture.failed",
    "capture.libraryChanged",
    "capture.saved",
    "capture.state",
    "components.failed",
    "discord.host.call",
    "discord.host.notification",
    "discord.host.voice",
    "fps.reading",
    "fps.state",
    "game.achievements",
    "game.detailsUpdated",
    "game.runState",
    "install.progress",
    "install.queue",
    "keys.found",
    "launch.status",
    "library.updated",
    "music.playback",
    "music.status",
    "music.volume",
    "shell.window",
    "steam.settingsApplied",
    "stores.outage",
    "ui.handoverAsk",
    "ui.handoverShow",
    "ui.handoverSwap",
    "ui.handoverYield",
];

#[rustfmt::skip]
pub const LIBRARY_SORT_IDS: &[&str] = &[
    "name",
    "installed",
    "recent",
    "played",
    "size",
    "store",
];

pub fn method_id(name: &str) -> u16 {
    if name == "rpc.cancel" {
        return METHOD_ID_RPC_CANCEL;
    }
    match METHODS.binary_search(&name) {
        Ok(idx) => (idx + 1) as u16,
        Err(_) => METHOD_ID_UNKNOWN,
    }
}

pub fn method_name(id: u16) -> Option<&'static str> {
    if id == 0 {
        return None;
    }
    if id == METHOD_ID_RPC_CANCEL {
        return Some("rpc.cancel");
    }
    METHODS.get((id - 1) as usize).copied()
}

pub fn event_id(name: &str) -> u16 {
    match EVENTS.binary_search(&name) {
        Ok(idx) => (idx + 1) as u16,
        Err(_) => EVENT_ID_UNKNOWN,
    }
}

pub fn event_name(id: u16) -> Option<&'static str> {
    if id == 0 {
        return None;
    }
    EVENTS.get((id - 1) as usize).copied()
}
