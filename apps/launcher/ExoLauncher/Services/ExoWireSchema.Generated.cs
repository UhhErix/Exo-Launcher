#nullable enable

using System.Collections.Frozen;

namespace ExoLauncher.Services;

internal static class ExoWireSchema
{
    internal const int HostContractVersion = 1;
    internal const int WireSchemaVersion = 21;
    internal const ulong SchemaHash = 0x3eec180c92b0e2e4UL;
    internal const ushort UnknownId = 0;

    internal const ushort MethodLibraryGet = 92;
    internal const ushort MethodLibraryRefresh = 93;
    internal const ushort MethodGameGet = 74;
    internal const ushort MethodGameExtras = 73;
    internal const ushort MethodShellBootstrap = 106;
    internal const ushort MethodRpcCancel = 65535;

    internal const ushort EventInstallProgress = 22;
    internal const ushort EventLibraryUpdated = 26;

    internal static readonly string[] Methods =
    [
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

    internal static readonly string[] Events =
    [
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

    internal static readonly string[] LibrarySortIds =
    [
        "name",
        "installed",
        "recent",
        "played",
        "size",
        "store",
    ];

    private static readonly FrozenDictionary<string, ushort> MethodIds = BuildLookup(Methods);
    private static readonly FrozenDictionary<string, ushort> EventIds = BuildLookup(Events);

    internal static ushort GetMethodId(string name) =>
        name == "rpc.cancel" ? MethodRpcCancel : MethodIds.TryGetValue(name, out var id) ? id : UnknownId;

    internal static string? GetMethodName(ushort id) =>
        id == MethodRpcCancel ? "rpc.cancel" : id > 0 && id <= Methods.Length ? Methods[id - 1] : null;

    internal static ushort GetEventId(string name) =>
        EventIds.TryGetValue(name, out var id) ? id : UnknownId;

    internal static string? GetEventName(ushort id) =>
        id > 0 && id <= Events.Length ? Events[id - 1] : null;

    private static FrozenDictionary<string, ushort> BuildLookup(string[] names)
    {
        var dict = new Dictionary<string, ushort>(names.Length, StringComparer.Ordinal);
        for (var i = 0; i < names.Length; i++)
            dict[names[i]] = (ushort)(i + 1);
        return dict.ToFrozenDictionary(StringComparer.Ordinal);
    }
}
