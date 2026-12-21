using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// What Exo keeps for each Steam game, decided per game with no switch in Properties. The Steam overlay is on only
/// where the game needs it (<see cref="SteamOverlayConfig.Needed"/>: Steam purchases, online play with friends, Remote
/// Play Together, Steam Input) and off everywhere else (it costs frames, and Exo has its own overlay); Steam Input
/// follows the game's controller support (<see cref="SteamInputConfig.Desired"/>). Steam keeps both in the account's
/// localconfig.vdf (<see cref="SteamOverlayConfig"/>), which it rewrites as it exits, so Exo writes them only while
/// Steam is not running: a pass that finds Steam running keeps what it wants in the record (its "?") and waits
/// (<see cref="OverlayPass.Decide"/>), and the values go in as Steam next closes or just before Exo itself starts it
/// (<see cref="ApplyPendingSteamSettingsAsync"/>). Exo never closes Steam to write a setting, whoever asks: the restarts
/// it does start are for its client update, an account or Beta switch or offline mode. Steam's notifications and sounds
/// and its controller dialogs before a game, always off (<see cref="StoreQuiet"/>), are written the same way. Cloud
/// saves, automatic updates and downloads while playing are the player's own switches in Steam's Properties: Exo reads
/// them for Properties, and never turns one back on.
/// </summary>
public sealed partial class WebHostBridge
{
    private static string? _lastOverlayWaitLine;

    private readonly SteamWrites _steamWrites = new();

    /// <summary>Serializes both the choice and its write so a previous pass can't put back an older choice.</summary>
    internal sealed class SteamWrites : IDisposable
    {
        private readonly SemaphoreSlim _writer = new(1, 1);
        private readonly Lock _lifetime = new();
        private System.Threading.Timer? _poll;
        private bool _disposed;

        /// <summary>Polls may skip a busy writer; Properties and a Steam start wait for their turn.</summary>
        internal async Task<PropertyChange> RunAsync(CancellationToken ct, Func<CancellationToken, Task<PropertyChange>> pass,
            bool polling = false, Action? start = null)
        {
            if (!await _writer.WaitAsync(polling ? 0 : Timeout.Infinite, ct).ConfigureAwait(false)) return default;
            try
            {
                lock (_lifetime)
                {
                    if (_disposed && !polling) throw new OperationCanceledException(ct);
                    if (polling && _poll is null) return default;
                }
                var result = await pass(ct).ConfigureAwait(false);
                if (start is not null)
                {
                    ct.ThrowIfCancellationRequested();
                    lock (_lifetime)
                    {
                        if (_disposed) throw new OperationCanceledException(ct);
                    }
                    start();
                }
                return result;
            }
            finally { _writer.Release(); }
        }

        internal void SetPending(bool pending, Func<Task> tick)
        {
            lock (_lifetime)
            {
                if (_disposed) return;
                if (pending)
                {
                    _poll ??= new System.Threading.Timer(_ => BackgroundGuard.Detach(tick), null, PendingWriteEvery, PendingWriteEvery);
                    return;
                }
                _poll?.Dispose();
                _poll = null;
            }
        }

        public void Dispose()
        {
            lock (_lifetime)
            {
                _disposed = true;
                _poll?.Dispose();
                _poll = null;
            }
        }
    }

    private static readonly TimeSpan PendingWriteEvery = TimeSpan.FromSeconds(30);

    /// <summary>
    /// After a library read: brings new Steam games to Exo's rules, in the background. Library pushes come in bursts (a
    /// cover warm raises one per batch) and each pass reads localconfig.vdf and appinfo whole, so a burst is one pass,
    /// 5 s after its first push; a push during the pass asks for one more.
    /// </summary>
    private void SteamOverlaySoon()
    {
        if (HostMode.IsDisposable) return;
        if (Interlocked.Exchange(ref _overlaySoonQueued, 1) == 1) return;
        BackgroundGuard.QueueAsync(async () =>
        {
            try
            {
                await Task.Delay(OverlaySoonDelay, _bridgeLifetime.Token).ConfigureAwait(false);
                Volatile.Write(ref _overlaySoonQueued, 0);
                await ApplySteamOverlayAsync(_bridgeLifetime.Token).ConfigureAwait(false);
            }
            catch (OperationCanceledException) { }
            catch (Exception ex) { AppLog.Warn($"Steam overlay: {ex.GetType().Name}: {ex.Message}"); }
        });
    }

    private static readonly TimeSpan OverlaySoonDelay = TimeSpan.FromSeconds(5);
    private int _overlaySoonQueued;

    /// <summary>
    /// Brings Steam's switches to Exo's rules. Reports whether a change is still waiting. Steam is never
    /// closed for it: while Steam runs, what Exo wants waits in the record (<see cref="OverlayPass.Decide"/>) and goes in
    /// as Steam next closes, or just before Exo next starts it.
    /// </summary>
    private async Task<PropertyChange> ApplySteamOverlayAsync(CancellationToken ct, Action<SteamAccountWriter>? saveChoice = null, bool shortcutChange = false)
    {
        if (HostMode.IsDisposable)
        {
            if (saveChoice is not null) throw new UserFacingException(HostMode.Refusal);
            return new(HostMode.Refusal);
        }
        var selected = saveChoice is not null && SteamInstallation.ResolveRoot() is { } root
            ? SteamPlaytime.TryGetLocalConfigPath(root)
            : null;
        return await _steamWrites.RunAsync(ct, async token =>
        {
            if (saveChoice is not null)
            {
                if (selected is null || SteamInstallation.ResolveRoot() is not { } steam ||
                    !selected.Equals(SteamPlaytime.TryGetLocalConfigPath(steam), StringComparison.OrdinalIgnoreCase))
                    throw new UserFacingException("Open Steam and check the signed-in account, then try again.");
                var scope = SteamAccountScope.FromConfig(steam, selected);
                saveChoice(SteamAccountWriter.Open(_services.Settings, scope, _services.Settings.Current));
                SetOverlayPending(true);
                var (waits, message) = OverlayPass.SwitchAnswer(ProcessHelper.IsProcessRunning("steam"));
                if (waits) return new PropertyChange(message, Pending: true) { SteamAccountId = scope.Id };
            }
            var result = await OverlayPassAsync(token, selected, shortcutChange).ConfigureAwait(false);
            return selected is null ? result : result with { SteamAccountId = AccountIdFromConfigPath(selected) };
        }).ConfigureAwait(false);
    }

    /// <summary>
    /// Writes what waited in the record while Steam ran, if Steam is not running now. Nothing at all while Steam runs (it
    /// holds both files in memory), and one caller at a time. Called just before Exo starts Steam
    /// (<see cref="SteamPendingSettings"/>) and by the 30 s check while something waits. A busy writer skips the check,
    /// never the next one. A Steam start waits for any writer already in the files.
    /// </summary>
    internal async Task ApplyPendingSteamSettingsAsync(CancellationToken ct, bool polling = false, Action? start = null)
    {
        if (HostMode.IsDisposable) return;
        await _steamWrites.RunAsync(ct, token => ProcessHelper.IsProcessRunning("steam")
            ? Task.FromResult(default(PropertyChange))
            : OverlayPassAsync(token), polling, start).ConfigureAwait(false);
    }

    /// <summary>Detach is final: even a pass already in flight cannot start another timer.</summary>
    private void StopPendingWriteCheck() => _steamWrites.Dispose();

    private async Task PendingWriteTickAsync()
    {
        // Leave the timer armed until a pass finishes. A failed read, busy writer or relaunch
        // can all interrupt an attempt after the first check for Steam.
        try { await ApplyPendingSteamSettingsAsync(_bridgeLifetime.Token, polling: true).ConfigureAwait(false); }
        catch (OperationCanceledException) { }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidDataException)
        {
            AppLog.Warn($"Steam overlay: what waited could not be written: {ex.Message}");
        }
    }

    /// <summary>Only the writer arms or clears the check, after saving the choice or completing the pass.</summary>
    private void SetOverlayPending(bool pending) => _steamWrites.SetPending(pending, PendingWriteTickAsync);

    internal static bool SteamSettingsReady(
        [System.Diagnostics.CodeAnalysis.NotNullWhen(true)] string? text,
        out PropertyChange delay) => SteamSettingsReady(text, out delay, out _);

    private static bool SteamSettingsReady(
        [System.Diagnostics.CodeAnalysis.NotNullWhen(true)] string? text,
        out PropertyChange delay, out SteamKeyValues apps)
    {
        if (text is not null && SteamOverlayConfig.TryApps(text, out apps))
        {
            delay = default;
            return true;
        }
        apps = SteamKeyValues.Empty;
        delay = new("Exo will retry when it can read Steam’s settings.", Pending: true);
        return false;
    }

    private PropertyChange RetrySteamWrite(string message)
    {
        SetOverlayPending(true);
        return new(message, Pending: true);
    }

    private const string SteamFilesBusy = "Exo will retry when Steam’s settings are available.";
    private const string SteamShortcutsBusy = "Exo will retry when it can read Steam’s shortcuts.";

    /// <summary>One pass, the gate held by its caller already: nothing in it waits on that gate again.</summary>
    private async Task<PropertyChange> OverlayPassAsync(CancellationToken ct, string? selected = null, bool shortcutChange = false)
    {
        if (HostMode.IsDisposable) return new(HostMode.Refusal);
        try { return await Task.Run(() => WriteSteamSettings(ct, selected, shortcutChange), ct).ConfigureAwait(false); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidDataException)
        {
            AppLog.Warn($"Steam: settings will be retried: {ex.Message}");
            return RetrySteamWrite(SteamFilesBusy);
        }
    }

    private PropertyChange WriteSteamSettings(CancellationToken ct, string? selected, bool shortcutChange)
    {
        if (HostMode.IsDisposable) return new(HostMode.Refusal);
        if (SteamInstallation.ResolveRoot() is not { } root || SteamPlaytime.TryGetLocalConfigPath(root) is not { } config)
            return new("Waiting for Steam account settings.", Pending: true);
        if (selected is not null && !config.Equals(selected, StringComparison.OrdinalIgnoreCase))
            return RetrySteamWrite("Exo will retry when the same Steam account is available.");
        var scope = SteamAccountScope.FromConfig(root, config);
        bool IsCurrent()
        {
            ct.ThrowIfCancellationRequested();
            return config.Equals(SteamPlaytime.TryGetLocalConfigPath(root), StringComparison.OrdinalIgnoreCase) &&
                (!scope.OnlyAccount || SteamAccountScope.FromConfig(root, config).OnlyAccount);
        }
        var games = _services.Library.PeekCachedLibrary()
            .Where(game => game.Store == StoreKind.Steam && game.Installed && SteamProtocol.IsValidAppId(game.LaunchTarget))
            .ToList();
        var installed = games.Select(game => game.LaunchTarget!).Distinct(StringComparer.Ordinal).ToList();
        var names = games.GroupBy(game => game.LaunchTarget!, StringComparer.Ordinal).ToDictionary(g => g.Key, g => g.First().Title, StringComparer.Ordinal);
        var settings = _services.Settings.Current;
        var account = SteamAccountWriter.Open(_services.Settings, scope, settings);
        var info = InstalledAppInfo(root, installed);
        var wanted = OverlayWanted(installed, info);
        foreach (var (id, entry) in account.Current.SteamOverlay)
            if (entry is "on=?" or "off=?" && SteamProtocol.IsValidAppId(id)) wanted.TryAdd(id, false);
        var rule = info.ToDictionary(a => a.Key, a => SteamInputConfig.Desired(a.Value), StringComparer.Ordinal);
        var before = account.Current;
        try
        {
            return ReconcileSteamFiles(new SteamFilePass(root, config, account, settings.SteamOverlayPrior, SaveOverlayPrior,
                wanted, rule, ShortcutsWanted, settings.StoreClientsQuiet, IsCurrent, () => ProcessHelper.IsProcessRunning("steam"),
                SetOverlayPending, names), shortcutChange);
        }
        finally
        {
            var ids = SettledSteamProperties(before, account.Current);
            if (ids.Length != 0) PostEvent("steam.settingsApplied", new { ids });
        }
    }

    internal static string[] SettledSteamProperties(SteamAccountSettings before, SteamAccountSettings after)
    {
        if (ReferenceEquals(before, after)) return [];
        var games = new HashSet<string>(before.ThroughSteam, StringComparer.OrdinalIgnoreCase);
        games.UnionWith(before.SteamShortcuts.Keys);
        if (before.PendingShortcuts is { } change)
        {
            games.UnionWith(change.Record.Keys);
            games.UnionWith(change.Dropped);
        }
        games.RemoveWhere(id => !ShortcutPending(before, id) || ShortcutPending(after, id));
        foreach (var (appId, entry) in before.SteamOverlay)
            if (entry is "on=?" or "off=?" && SteamProtocol.IsValidAppId(appId) &&
                after.SteamOverlay.GetValueOrDefault(appId) is "on=" or "off=")
                games.Add("steam:" + appId);
        return [.. games];
    }

    internal sealed record SteamFilePass(
        string Root, string Config, SteamAccountWriter Account, Dictionary<string, string> Prior,
        Action<Dictionary<string, string>> SavePrior, IReadOnlyDictionary<string, bool> Overlay,
        IReadOnlyDictionary<string, string?> Rules, Func<SteamAccountSettings, ShortcutSelection> Wanted,
        bool Quiet, Func<bool> IsCurrent, Func<bool> Running, Action<bool> SetPending, IReadOnlyDictionary<string, string> Names);

    internal static PropertyChange ReconcileSteamFiles(SteamFilePass pass, bool shortcutChange)
    {
        if (HostMode.IsDisposable) return new(HostMode.Refusal);
        var account = pass.Account;
        var config = pass.Config;
        void SetOverlayPending(bool pending) => pass.SetPending(pending);
        bool CanWrite() => pass.IsCurrent() && !pass.Running();
        PropertyChange Wait(string message)
        {
            SetOverlayPending(true);
            return new(message, Pending: true);
        }

        var text = SteamPlaytime.ReadSharedText(config);
        if (!SteamSettingsReady(text, out var delay, out var apps))
        {
            SetOverlayPending(true);
            return delay;
        }
        if (!pass.IsCurrent()) return Wait(SteamFilesBusy);
        bool CanManage(string id) => SteamOverlayConfig.CanManage(apps, id) &&
            SteamInputConfig.ValidRecord(account.Current.SteamInput.GetValueOrDefault(id));
        var unavailable = pass.Overlay.Keys.Concat(pass.Rules.Keys).Concat(account.Current.SteamInput.Keys)
            .Append(SteamInputConfig.DesktopLayout).Distinct(StringComparer.Ordinal)
            .Where(id => !CanManage(id)).ToHashSet(StringComparer.Ordinal);
        var (writes, record) = SteamOverlayConfig.Plan(apps, pass.Overlay, account.Current.SteamOverlay, unavailable);
        var recovered = SteamShortcutJournal.RecoverForPass(account, ShortcutsPath(config), CanWrite);
        var (owned, playersInput) = ShortcutRecord(account.Current);
        var selection = pass.Wanted(account.Current);
        var available = owned.Where(e => !selection.Deferred.Contains(e.Key))
            .ToDictionary(e => e.Key, e => e.Value, StringComparer.OrdinalIgnoreCase);
        ShortcutPlan? shortcuts = null;
        bool AcceptShortcut(string gameId, uint appId)
        {
            if (CanManage(appId.ToString(System.Globalization.CultureInfo.InvariantCulture))) return true;
            selection.Deferred.Add(gameId);
            return false;
        }
        var ready = recovered && TryPlanShortcuts(config, selection.Games, available, out shortcuts, AcceptShortcut);
        var pauseInput = account.Current.SteamInput.Keys
            .Where(id => id != SteamInputConfig.DesktopLayout && !pass.Rules.ContainsKey(id) &&
                uint.TryParse(id, out var appId) && (appId & 0x80000000) == 0)
            .ToHashSet(StringComparer.Ordinal);
        if (pauseInput.Any(id => !pass.Overlay.ContainsKey(id) && account.Current.SteamInput[id] != SteamInputConfig.Players) &&
            SteamTransferScan.InstalledManifestIds(pass.Root) is { } present)
            pauseInput.RemoveWhere(id => !pass.Overlay.ContainsKey(id) && !present.Contains(id));
        var missingInfo = pauseInput.Any(id => account.Current.SteamInput[id] != SteamInputConfig.Players);
        foreach (var id in selection.Deferred)
        {
            if (!owned.TryGetValue(id, out var kept)) continue;
            pauseInput.Add(kept.AppId.ToString(System.Globalization.CultureInfo.InvariantCulture));
            if (shortcuts is not null) shortcuts.Record[id] = kept;
        }
        pauseInput.UnionWith(unavailable);
        var input = PlanSteamInput(apps, pass.Rules, account.Current, shortcuts, playersInput, ready, pauseInput);
        var quiet = StoreQuietPass.Pending(pass.Root, pass.Quiet);
        var anything = !ready || missingInfo || selection.Deferred.Count != 0 || unavailable.Count > 0 || writes.Count > 0 ||
            quiet != 0 || input.Writes.Count > 0 || shortcuts?.File is not null;
        // Steam keeps both files in memory. If it is running, a choice already saved by Properties
        // waits; no observed or proposed ownership is published from its temporary on-disk state.
        switch (OverlayPass.Decide(pass.Running(), anything))
        {
            case OverlayPass.Plan.Nothing:
                if (!CanWrite())
                {
                    if (pass.Quiet || shortcuts is not null || !pass.IsCurrent()) SetOverlayPending(true);
                    return default;
                }
                break;
            case OverlayPass.Plan.Wait:
                // The timer remains armed through busy writers, account changes and failed reads.
                // Steam may rewrite the files when it closes. The next pass plans from those bytes.
                var waitLine = $"Steam overlay: {writes.Count} change(s) and Steam Input: {input.Writes.Count}{(quiet > 0 ? $", and {quiet} file(s) of Steam's notifications and dialogs," : "")} wait. Steam is running; they go in as it next closes.";
                if (!string.Equals(Interlocked.Exchange(ref _lastOverlayWaitLine, waitLine), waitLine, StringComparison.Ordinal))
                    AppLog.Info(waitLine);
                SetOverlayPending(true);
                return new(OverlayPass.WaitsForSteamToClose, Pending: true);
            default:
                break;
        }
        // Recheck both the account and the source before publishing even record-only changes:
        // a shortcut that appeared during planning must not be forgotten as a player deletion.
        if (!CanWrite() || !SteamOverlayConfig.SourceStillMatches(config, text)) return Wait(SteamFilesBusy);
        if (shortcuts is not null)
        {
            var values = ShortcutValues(shortcuts.Record, playersInput, input.Choices);
            foreach (var id in selection.Deferred)
                if (account.Current.SteamShortcuts.TryGetValue(id, out var raw)) values[id] = raw;
            try { ready = SteamShortcutJournal.Apply(account, config, shortcuts, values, CanWrite); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidDataException)
            {
                AppLog.Warn("Steam shortcuts: change deferred: " + ex.Message);
                ready = false;
            }
            if (!ready)
                input = PlanSteamInput(apps, pass.Rules, account.Current, null, playersInput, false, pauseInput);
            else if (shortcuts.File is not null)
                AppLog.Info($"Steam shortcuts: {shortcuts.Record.Count} game(s) through Steam Input.");
        }
        // Preserve unrelated overlay, Steam game and desktop controller updates if shortcuts.vdf
        // is unavailable. Each distinct file still requires a fresh guard before replacement.
        if (!CanWrite() || !SteamOverlayConfig.SourceStillMatches(config, text)) return Wait(SteamFilesBusy);
        var prior = new Dictionary<string, string>(pass.Prior, StringComparer.OrdinalIgnoreCase);
        SteamOverlayConfig.RecordPriors(AccountIdFromConfigPath(config), apps, writes.Keys, prior);
        var (next, landed) = OverlayPass.Written(text, new OverlayPass.Wanted(writes, record, input.Writes));
        if (next != text)
        {
            if (!SteamOverlayConfig.Matches(next, writes, input.Writes)) return Wait(SteamFilesBusy);
            // Journal originals before replacing localconfig, including both possible input states.
            var before = account.Current;
            var journal = SteamInputConfig.Journal(apps, before.SteamInput, input.Record, input.Writes);
            var applied = false;
            try
            {
                if (prior.Count != pass.Prior.Count) pass.SavePrior(prior);
                if (!SameValues(before.SteamInput, journal) || !SameValues(before.SteamOverlay, record))
                    account.Commit(before with { SteamInput = journal, SteamOverlay = record });
                applied = SteamOverlayConfig.TryWriteUnchanged(config, text, next, CanWrite);
            }
            finally
            {
                if (!applied)
                {
                    if (prior.Count != pass.Prior.Count) pass.SavePrior(pass.Prior);
                    if (!ReferenceEquals(before, account.Current)) account.Commit(before);
                }
            }
            if (!applied) return Wait(SteamFilesBusy);
        }
        if (!CanWrite() || !SteamOverlayConfig.SourceStillMatches(config, next)) return Wait(SteamFilesBusy);
        if (!SameValues(account.Current.SteamInput, input.Record) || !SameValues(account.Current.SteamOverlay, landed))
            account.Commit(account.Current with { SteamInput = input.Record, SteamOverlay = landed });
        foreach (var (appId, value) in input.Writes)
            AppLog.Info($"Steam Input: {SteamName(pass.Names, appId)} {value switch { "0" => "off, it reads the controller itself", "2" => "on", _ => "back to Steam's own" }}.");
        foreach (var (appId, on) in writes) AppLog.Info($"Steam overlay: {SteamName(pass.Names, appId)} {(on ? "on" : "off")}.");
        // Quiet settings have their own journal and verification. A pending quiet change stays
        // scheduled independently of an already applied switch in Properties.
        var (quieted, notTaken) = StoreQuietPass.Run(pass.Root, pass.Quiet, CanWrite);
        if (quieted > 0) AppLog.Info($"Steam: notifications, sounds and dialogs before a game {(pass.Quiet ? "off" : "back as they were")} ({quieted} file(s)).");
        if (!ready && shortcutChange) return Wait(SteamShortcutsBusy);
        if (selection.Deferred.Count > 0 && shortcutChange) return Wait("Exo will retry when the game is available.");
        if (unavailable.Count > 0) return Wait(SteamFilesBusy);
        SetOverlayPending(!ready || missingInfo || selection.Deferred.Count > 0 || !CanWrite() || notTaken.Count > 0 || (quiet != 0 && StoreQuietPass.Pending(pass.Root, pass.Quiet) != 0));
        return default;
    }

    private static bool SameValues(IReadOnlyDictionary<string, string> a, IReadOnlyDictionary<string, string> b) =>
        a.Count == b.Count && a.All(entry => b.GetValueOrDefault(entry.Key) == entry.Value);

    private static (Dictionary<string, string> Writes, Dictionary<string, string> Record, Dictionary<string, string> Choices)
        PlanSteamInput(SteamKeyValues apps, IReadOnlyDictionary<string, string?> rules, SteamAccountSettings profile,
            ShortcutPlan? shortcuts, IReadOnlySet<string> playersInput, bool ready, IReadOnlySet<string> paused)
    {
        var choices = shortcuts is null ? new Dictionary<string, string>() : ShortcutInputChoices(shortcuts.Record, playersInput);
        var input = SteamInputConfig.Plan(apps, rules, choices, profile.SteamInput, paused);
        if (ready) return input;
        // Steam assigns the high bit to shortcut ids. Their existing controller settings and
        // ownership are left alone until the shortcut file can be read and its change confirmed.
        foreach (var (id, value) in profile.SteamInput)
        {
            if (!uint.TryParse(id, out var appId) || (appId & 0x80000000) == 0) continue;
            input.Writes.Remove(id);
            input.Record[id] = value;
        }
        return input;
    }

    private static string SteamName(IReadOnlyDictionary<string, string> names, string appId) =>
        names.TryGetValue(appId, out var title) ? $"{title} ({appId})" : appId == SteamInputConfig.DesktopLayout ? "desktop layout" : appId;

    /// <summary>Default overlay off for every installed game (union of installed appIds + appinfo.vdf); explicit opt-ins win in <see cref="SteamOverlayConfig.Plan"/>.</summary>
    internal static Dictionary<string, bool> OverlayWanted(
        IEnumerable<string> installedAppIds,
        IReadOnlyDictionary<string, SteamKeyValues> info)
    {
        var wanted = new Dictionary<string, bool>(StringComparer.Ordinal);
        foreach (var appId in installedAppIds)
            if (SteamProtocol.IsValidAppId(appId)) wanted[appId] = false;
        foreach (var appId in info.Keys)
            if (SteamProtocol.IsValidAppId(appId)) wanted[appId] = false;
        return wanted;
    }

    internal static List<(string AccountId, string Path)> AccountLocalConfigs(string root, string? activeConfig)
    {
        var list = new List<(string AccountId, string Path)>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var accountDir in StoreQuiet.Accounts(root))
        {
            var path = Path.Combine(accountDir, "config", "localconfig.vdf");
            if (File.Exists(path) && seen.Add(path))
                list.Add((Path.GetFileName(accountDir), path));
        }
        if (activeConfig is not null && File.Exists(activeConfig) && seen.Add(activeConfig))
            list.Add((AccountIdFromConfigPath(activeConfig), activeConfig));
        return list;
    }

    private static string AccountIdFromConfigPath(string configPath) =>
        Path.GetFileName(Path.GetDirectoryName(Path.GetDirectoryName(configPath)) ?? "") ?? "active";

    /// <summary>Set once Play has asked for a pass for its controller dialogs this run, so a file Steam won't take is not asked for at every Play.</summary>
    private int _steamDialogsAsked;

    /// <summary>Whether Steam's controller notice settings need a pass (once a run).</summary>
    private bool SteamDialogPending() =>
        SteamInstallation.ResolveRoot() is { } root &&
        _services.Settings.Shared.StoreClientsQuiet && StoreQuiet.LaunchDialogsPending(root) && Interlocked.Exchange(ref _steamDialogsAsked, 1) == 0;

    /// <summary>These games' appinfo (Steam's local copy of each store entry), by app id.</summary>
    private static Dictionary<string, SteamKeyValues> InstalledAppInfo(string root, IReadOnlyCollection<string> installed)
    {
        var ids = installed.Select(id => uint.TryParse(id, out var n) ? n : 0).Where(n => n != 0).ToHashSet();
        return SteamAppInfoNames.ReadApps(root, ids).ToDictionary(a => a.Key.ToString(System.Globalization.CultureInfo.InvariantCulture), a => a.Value, StringComparer.Ordinal);
    }


    /// <summary>
    /// Whether Steam Input maps the controller in this game, as Exo keeps it (or as the player set it in Steam):
    /// Properties then offers Steam's own controller page.
    /// </summary>
    private bool SteamInputInUse(string appId, SteamKeyValues app)
    {
        if (SteamInstallation.ResolveRoot() is not { } root || SteamPlaytime.TryGetLocalConfigPath(root) is not { } config) return false;
        if (ActiveSteamProfile(root, config) is not { } profile) return false;
        var value = profile.SteamInput.GetValueOrDefault(appId) != SteamInputConfig.Players && SteamInputConfig.Desired(app) is { } desired
            ? desired
            : SteamInputConfig.Read(SteamOverlayConfig.Apps(SteamPlaytime.ReadSharedText(config)), appId);
        return SteamInputConfig.InUse(value, app, PlayStationPadKnown);
    }

    private void SaveOverlayPrior(Dictionary<string, string> prior)
    {
        var current = _services.Settings.Shared.SteamOverlayPrior;
        if (current.Count == prior.Count && prior.All(entry => current.GetValueOrDefault(entry.Key) == entry.Value)) return;
        _services.Settings.UpdateSteam(s => s.SteamOverlayPrior = new Dictionary<string, string>(prior, StringComparer.OrdinalIgnoreCase));
    }
}
