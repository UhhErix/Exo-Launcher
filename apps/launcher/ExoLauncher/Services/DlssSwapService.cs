using System.Collections.Concurrent;
using System.Diagnostics;
using System.Globalization;
using System.Security.Cryptography.X509Certificates;
using System.Text.Json;
using Microsoft.Win32.SafeHandles;
using ExoLauncher.Adapters;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

public sealed partial class DlssSwapService
{
    internal const string BackupSuffix = ".exo-bak";
    internal const string SwapperBackupSuffix = ".dlsss";
    internal const string SidecarName = ".exo-upscale.json";
    internal const string WrittenSuffix = ".exo-written";
    internal const string StaleSuffix = ".exo-stale";
    internal const string NewSuffix = ".exo-new";
    internal const string StoreLockedMessage = "This install is locked by the store.";
    internal const string GameRunningMessage = "Close the game first.";

    internal sealed class GameRunningException() : IOException(GameRunningMessage);
    internal const string NoBackupMessage = "Exo could not save the original, so it left this file alone.";
    internal const string NoOriginalMessage = "Exo has no copy of the original file.";
    internal const string GameUpdatedMessage = "The game updated this file after Exo changed it, so it is already the game's own file.";
    internal const string OutsideGameMessage = "This file is outside the game's install folder.";
    internal const string UnownedCompanionMessage = "Kept this file because Exo cannot verify that it still owns it.";
    internal const string UntrustedReplacementMessage = "Replacement DLL failed vendor signature or integrity verification.";
    private const string NothingToUpdateMessage = "This game has no upscaler files Exo can update.";
    private const string KeptNewerMessage = "Kept the game's newer file.";
    private const string AlreadyThisMessage = "Already this version.";
    internal const string UnreadableVersionMessage = "Could not read this file's version, so Exo left it alone.";
    private static readonly string[] OriginalBackupSuffixes = [SwapperBackupSuffix, BackupSuffix];
    private const ushort PeMachineAmd64 = 0x8664;
    private const ushort PeMachineI386 = 0x014c;

    private static readonly ConcurrentDictionary<string, MutationGate> MutationGates = new(StringComparer.OrdinalIgnoreCase);
    private static readonly ConcurrentDictionary<string, DetectionStatusCache> DetectionCaches = new(StringComparer.OrdinalIgnoreCase);

    private static readonly string[] SkipScanFolders =
    [
        "_commonredist", "redist", "__installer", "node_modules", ".git",
        "paks", "movies", "videos", "cinematics", "shadercache", "saved",
        "intermediate", "logs", "crashdumps", ".egstore",
    ];

    private static readonly HashSet<string> SkipScanFolderNames = new(SkipScanFolders, StringComparer.OrdinalIgnoreCase);

    private sealed record DestSpec(string FileName, string Kind, string Family);

    private static readonly DestSpec[] DestSpecs =
    [
        new("nvngx_dlss.dll", "DLSS", "DLSS"),
        new("nvngx_dlssg.dll", "Frame Generation", "DLSS"),
        new("nvngx_dlssd.dll", "Ray Reconstruction", "DLSS"),
        new("amd_fidelityfx_dx12.dll", "FSR", "FSR"),
        new("amd_fidelityfx_vk.dll", "FSR", "FSR"),
        new("amd_fidelityfx_loader_dx12.dll", "FSR 4", "FSR"),
        new("amd_fidelityfx_upscaler_dx12.dll", "FSR 4", "FSR"),
        new("amd_fidelityfx_framegeneration_dx12.dll", "FSR FG", "FSR"),
        new("amd_fidelityfx_denoiser_dx12.dll", "FSR RR", "FSR"),
        new("amd_fidelityfx_radiancecache_dx12.dll", "FSR RC", "FSR"),
        new("libxess.dll", "XeSS", "XeSS"),
        new("libxess_dx11.dll", "XeSS", "XeSS"),
        new("libxess_fg.dll", "XeSS FG", "XeSS"),
        new("libxell.dll", "XeLL", "XeSS"),
    ];

    public sealed record DetectedDll(
        string Path,
        string RelativePath,
        string FileName,
        string Kind,
        string? CurrentVersion,
        string? SignedBy,
        bool VendorSigned,
        string? SkipReason,
        string Origin,
        string? OriginalVersion,
        string? OriginalState,
        string? MatchedRelease);

    public sealed record ScanResult(IReadOnlyList<DetectedDll> Files, string? AntiCheat);

    public sealed record StatusRow(
        DetectedDll Dll,
        PinnedFile? Latest,
        string State,
        bool CanUpdate,
        bool CanRestore);

    public sealed record StatusResult(
        bool Ok,
        string? Message,
        AntiCheatDecision AntiCheat,
        bool Running,
        IReadOnlyList<StatusRow> Rows)
    {
        public bool HasUpscalers => Rows.Count > 0;
        public bool HasUpdates => !AntiCheat.Blocked && Rows.Any(row => row.CanUpdate);
        public bool CanRestore => !AntiCheat.Blocked && Rows.Any(row => row.CanRestore);
        public bool UpToDate => HasUpscalers && !AntiCheat.Blocked && !HasUpdates &&
            Rows.Any(row => row.Dll.SkipReason is null && row.State != "unknown");
    }

    public sealed record UpdateResult(
        bool Ok,
        int Updated,
        int Skipped,
        int Failed,
        string Message,
        IReadOnlyList<FileOutcome>? Files = null);

    public sealed record FileOutcome(string FileName, string? Folder, string State, string? Before, string? After, string Message);

    private sealed class UpscaleSidecar
    {
        public int Version { get; set; } = 1;
        public List<string> Injected { get; set; } = [];
    }

    private sealed class MutationGate
    {
        public object Sync { get; } = new();
        public object Lifecycle { get; } = new();
        public int Users { get; set; }
        public bool Retired { get; set; }
    }

    private sealed class MutationLease(string key, MutationGate gate) : IDisposable
    {
        private MutationGate? _gate = gate;
        public object Sync { get; } = gate.Sync;

        public void Dispose()
        {
            var current = Interlocked.Exchange(ref _gate, null);
            if (current is null) return;
            lock (current.Lifecycle)
            {
                current.Users--;
                if (current.Users != 0) return;
                current.Retired = true;
                ((ICollection<KeyValuePair<string, MutationGate>>)MutationGates)
                    .Remove(new KeyValuePair<string, MutationGate>(key, current));
            }
        }
    }

    internal string CacheRootPath { get; init; } = CacheRoot;
    internal Func<string, string?> FileVersion { get; init; } = TryFileVersion;
    internal Func<string, string?> FileSignaturePublisher { get; init; } = AuthenticodeVerifier.Publisher;
    internal Func<string, string, bool, bool>? ReplacementVerifier { get; init; }
    internal Func<GameEntry, string?, bool>? RunningCheck { get; init; }
    internal Func<GameEntry, string?, IReadOnlyList<string>, bool>? RunningWithAntiCheatCheck { get; init; }
    internal Func<bool> IsElevatedCheck { get; init; } = IsProcessElevated;
    internal Func<string, bool> NonAdminWritableCheck { get; init; } = IsDirectoryWritableByNonAdmins;
    internal Func<GameEntry, string?, AntiCheatCheck.Answer> AntiCheatResolver { get; init; } = AntiCheatCheck.FromScan;
    internal Func<GameEntry, LocalGameMetadata?> MetadataReader { get; init; } = AntiCheatClass.ReadLocalMetadata;
    internal IReadOnlyList<PinnedFile>? ReleaseCatalogOverride { get; init; }
    internal Func<IEnumerable<PinnedFile>, CancellationToken, Task<IReadOnlyDictionary<PinnedFile, string>>>? SourceResolver { get; init; }

    private bool IsRunningNow(GameEntry game, string? root, IReadOnlyList<string> antiCheatNames) =>
        RunningWithAntiCheatCheck is not null ? RunningWithAntiCheatCheck(game, root, antiCheatNames)
        : RunningCheck is not null ? RunningCheck(game, root)
        : IsGameRunning(game, root, antiCheatNames);

    public StatusResult GetStatus(GameEntry game, bool refresh, CancellationToken ct)
    {
        var root = ResolveInstallRoot(game.Path);
        var scan = refresh ? ScanAndStore(game, ct) : CachedScan(game, ct);
        var answer = AntiCheatResolver(game, scan.AntiCheat);
        var decision = EvaluateAntiCheat(game, answer, MetadataReader(game), useDefaultMetadata: false);
        var running = root is not null && IsRunningNow(game, root, answer.Names);
        var rows = scan.Files.Select(dll => BuildRow(dll, decision.Blocked)).ToList();
        return new StatusResult(
            true,
            decision.Blocked ? decision.BlockedReason : decision.ConfirmMessage,
            decision,
            running,
            rows);
    }

    internal IReadOnlyList<(string FileName, string? Version)> InstalledUpscalers(GameEntry game, CancellationToken ct = default) =>
        [.. CachedScan(game, ct).Files.Select(dll => (dll.FileName, DisplayVersion(dll)))];

    internal StatusRow BuildRow(DetectedDll dll, bool blocked)
    {
        var latest = EffectiveLatestFor(dll.FileName);
        var state = VersionState(dll, latest, EffectiveReleases);
        var usable = !blocked && dll.SkipReason is null && latest is not null;
        return new StatusRow(
            dll,
            latest,
            state,
            CanUpdate: usable && state == "outdated",
            CanRestore: dll.Origin is "exo" or "other" && dll.OriginalState == "saved" && !IsWindowsAppsPath(dll.Path));
    }

    internal static string VersionState(DetectedDll dll, PinnedFile? latest) =>
        VersionState(dll, latest, AllReleases);

    internal static string VersionState(DetectedDll dll, PinnedFile? latest, IReadOnlyList<PinnedFile> releases)
    {
        if (latest is null) return "unknown";
        if (dll.MatchedRelease is not null)
            return dll.MatchedRelease.Equals(latest.Release, StringComparison.OrdinalIgnoreCase) ? "current" : "outdated";
        if (TryParseVersion(dll.CurrentVersion) is null) return "unknown";
        if (SkipApplyReason(dll.FileName, dll.CurrentVersion, latest.Version, releases) is not null) return "newer";
        return CompareVersions(dll.CurrentVersion, latest.Version) == 0 ? "current" : "outdated";
    }

    private ScanResult CachedScan(GameEntry game, CancellationToken ct)
    {
        var cache = CurrentDetectionCache();
        var cached = cache.TryGet(game, out var stale);
        if (cached is null) return ScanAndStore(game, ct);
        if (stale) RescanBehind(game, cache);
        return cached;
    }

    private ScanResult ScanAndStore(GameEntry game, CancellationToken ct = default)
    {
        var scan = ScanGame(game, ct);
        CurrentDetectionCache().Store(game, scan);
        return scan;
    }

    private static readonly ConcurrentDictionary<string, byte> Rescanning = new(StringComparer.OrdinalIgnoreCase);

    private void RescanBehind(GameEntry game, DetectionStatusCache cache)
    {
        if (!Rescanning.TryAdd(game.Id, 0)) return;
        BackgroundGuard.Queue(() =>
        {
            try { cache.Store(game, ScanGame(game)); }
            catch (Exception ex) { AppLog.Debug("Upscaler rescan failed: " + ex.GetType().Name); }
            finally { Rescanning.TryRemove(game.Id, out _); }
        });
    }

    private DetectionStatusCache CurrentDetectionCache() => DetectionCacheFor(CacheRootPath);

    private static DetectionStatusCache DetectionCacheFor(string cacheRoot)
    {
        var path = Path.GetFullPath(Path.Combine(cacheRoot, "status-v2.json"));
        var appVersion = typeof(DlssSwapService).Assembly.GetName().Version?.ToString() ?? "0.0.0.0";
        return DetectionCaches.GetOrAdd(path, _ => new DetectionStatusCache(path, appVersion));
    }

    internal static void RepairDetectionCache() => DetectionCacheFor(CacheRoot).Clear();

    public async Task<UpdateResult> ApplyAllAsync(GameEntry game, bool confirmBanRisk, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        var root = ResolveInstallRoot(game.Path);
        if (root is null) return Fail("The install folder is unavailable.");
        if (IsWindowsAppsPath(root)) return Fail(StoreLockedMessage);
        if (ElevationRefusalFor(root) is { } elevatedRefusal) return Fail(elevatedRefusal);

        var scan = ScanAndStore(game, ct);
        var answer = AntiCheatResolver(game, scan.AntiCheat);
        if (IsRunningNow(game, root, answer.Names)) return Fail(GameRunningMessage);
        if (AntiCheatRefusal(game, scan, confirmBanRisk, out _) is { } refused) return refused;

        var plan = PlanAll(scan.Files);
        if (plan.Count == 0)
            return scan.Files.Any(dll => dll.SkipReason is null)
                ? new UpdateResult(true, 0, 0, 0, "Already up to date.", [])
                : Fail(NothingToUpdateMessage);

        IReadOnlyDictionary<PinnedFile, string> sources;
        try
        {
            var needed = plan.Where(step =>
                    !step.Pinned.Release.Equals(step.Dll.MatchedRelease, StringComparison.OrdinalIgnoreCase) &&
                    SkipApplyReason(step.Dll.FileName, EffectiveVersionOf(step.Dll), step.Pinned.Version, EffectiveReleases) is null)
                .Select(step => step.Pinned);
            sources = SourceResolver is not null
                ? await SourceResolver(needed, ct).ConfigureAwait(false)
                : await EnsurePinnedAsync(needed, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            AppLog.Warn("Upscaler download failed: " + ex.GetType().Name + ": " + ex.Message);
            return Fail(ex switch
            {
                TimeoutException => "The download timed out. Try again.",
                InvalidDataException => "The downloaded upscaler file failed verification.",
                _ => "Could not download the upscaler files. Try again.",
            });
        }

        using var mutation = AcquireMutationGate(game);
        UpdateResult result;
        lock (mutation.Sync)
            result = ApplyLocked(game, root, plan, sources, confirmBanRisk);
        ScanAndStore(game);
        return result;
    }

    private UpdateResult? AntiCheatRefusal(GameEntry game, ScanResult scan, bool confirmBanRisk, out AntiCheatDecision decision)
    {
        var answer = AntiCheatResolver(game, scan.AntiCheat);
        decision = EvaluateAntiCheat(game, answer, MetadataReader(game), useDefaultMetadata: false);
        if (decision.Blocked)
        {
            AppLog.Info($"Upscaler refused: gameId={game.Id}; antiCheat={decision.AntiCheat ?? "unknown"}; policy=blocked.");
            return Fail(decision.BlockedReason ?? "Not available with this game's anti-cheat.");
        }
        if (decision.RequiresConfirm && !confirmBanRisk)
        {
            AppLog.Info($"Upscaler refused: gameId={game.Id}; antiCheat={decision.AntiCheat ?? "unknown"}; policy=confirm-required.");
            return Fail(decision.ConfirmMessage ?? "Confirmation is required for this game's anti-cheat.");
        }
        return null;
    }

    internal sealed record PlanStep(DetectedDll Dll, PinnedFile Pinned);

    internal List<PlanStep> PlanAll(IReadOnlyList<DetectedDll> files)
    {
        var steps = new List<PlanStep>();
        foreach (var dll in files)
            if (dll.SkipReason is null && EffectiveLatestFor(dll.FileName) is { } latest && VersionState(dll, latest, EffectiveReleases) == "outdated")
                steps.Add(new(dll, latest));
        return steps;
    }

    private string? EffectiveVersionOf(DetectedDll dll) =>
        dll.CurrentVersion ?? (dll.MatchedRelease is not null ? EffectiveFindPinned(dll.FileName, dll.MatchedRelease)?.Version : null);

    private UpdateResult ApplyLocked(
        GameEntry game,
        string root,
        IReadOnlyList<PlanStep> plan,
        IReadOnlyDictionary<PinnedFile, string> sources,
        bool confirmBanRisk)
    {
        if (IsWindowsAppsPath(root)) return Fail(StoreLockedMessage);
        if (ElevationRefusalFor(root) is { } rootElevation) return Fail(rootElevation);

        var fresh = ScanGame(game);
        var answer = AntiCheatResolver(game, fresh.AntiCheat);
        if (IsRunningNow(game, root, answer.Names)) return Fail(GameRunningMessage);
        if (AntiCheatRefusal(game, fresh, confirmBanRisk, out var decision) is { } refused) return refused;
        var risk = decision.AntiCheat is null ? "." : $"; anti-cheat {decision.AntiCheat}; policy={decision.Policy}.";
        var now = fresh.Files.ToDictionary(dll => dll.Path, StringComparer.OrdinalIgnoreCase);

        string? WhySkip(PlanStep step, DetectedDll dll) =>
            dll.SkipReason ??
            (dll.MatchedRelease is not null && dll.MatchedRelease.Equals(step.Pinned.Release, StringComparison.OrdinalIgnoreCase) ? AlreadyThisMessage
            : SkipApplyReason(dll.FileName, EffectiveVersionOf(dll), step.Pinned.Version, EffectiveReleases) is { } keep ? keep
            : !sources.ContainsKey(step.Pinned) ? "Exo has no verified copy of this version."
            : null);

        var toWrite = plan.Where(step => now.TryGetValue(step.Dll.Path, out var dll) && IsSafeGamePath(root, dll.Path) && WhySkip(step, dll) is null).ToList();
        var stopped = toWrite.Where(step => toWrite.Any(other => Linked(step, other)) && !CanWrite(root, step.Dll.Path)).ToList();
        var written = new List<(PlanStep Step, byte[] Bytes, string? Marker, int Outcome)>();

        int updated = 0, skipped = 0, failed = 0;
        var outcomes = new List<FileOutcome>();

        void UndoLinked(PlanStep failedStep)
        {
            stopped.Add(failedStep);
            foreach (var done in written.Where(item => Linked(failedStep, item.Step)).ToList())
            {
                written.Remove(done);
                var path = done.Step.Dll.Path;
                if (IsRunningNow(game, root, answer.Names))
                {
                    AppLog.Info("Upscaler write left in place, a linked file failed while the game ran: " + path);
                    continue;
                }
                try
                {
                    SafeWriteBytesAtomic(root, path, done.Bytes, overwrite: true, () => IsRunningNow(game, root, answer.Names));
                    if (done.Marker is null) SafeDeleteInGame(root, path + WrittenSuffix);
                    else SafeWriteTextAtomic(root, path + WrittenSuffix, done.Marker);
                    var outcome = outcomes[done.Outcome];
                    outcomes[done.Outcome] = outcome with { State = "failed", After = outcome.Before, Message = LinkedFailMessage };
                    updated--;
                    failed++;
                    AppLog.Info("Upscaler write undone, a linked file failed: " + path);
                }
                catch (Exception ex) { AppLog.Warn("Upscaler undo failed for " + path + ": " + ex.GetType().Name + ": " + ex.Message); }
            }
        }

        foreach (var step in plan)
        {
            var folder = FolderOf(step.Dll.RelativePath);
            if (!now.TryGetValue(step.Dll.Path, out var dll) || !IsSafeGamePath(root, dll.Path))
            {
                failed++;
                outcomes.Add(new(step.Dll.FileName, folder, "failed", step.Dll.CurrentVersion, null, OutsideGameMessage));
                continue;
            }
            var before = DisplayVersion(dll);
            void Skip(string why)
            {
                skipped++;
                outcomes.Add(new(dll.FileName, folder, "skipped", before, before, why));
                AppLog.Info($"Upscaler skip: gameId={game.Id}; file={dll.RelativePath}; dest={dll.CurrentVersion ?? "-"}; src={step.Pinned.Version}; why={why}");
            }

            if (WhySkip(step, dll) is { } reason) { Skip(reason); continue; }
            if (Path.GetDirectoryName(dll.Path) is { } dllDir && ElevationRefusalFor(root, dllDir) is { } dirElevation)
            {
                failed++;
                outcomes.Add(new(dll.FileName, folder, "failed", before, before, dirElevation));
                UndoLinked(step);
                continue;
            }
            if (IsRunningNow(game, root, answer.Names))
            {
                failed++;
                outcomes.Add(new(dll.FileName, folder, "failed", before, before, GameRunningMessage));
                continue;
            }
            if (stopped.Any(other => Linked(step, other)))
            {
                failed++;
                outcomes.Add(new(dll.FileName, folder, "failed", before, before, LinkedFailMessage));
                continue;
            }

            var source = sources[step.Pinned];
            try
            {
                using var sourceStream = new FileStream(source, FileMode.Open, FileAccess.Read, FileShare.Read);
                if (!IsVerifiedReplacementStream(sourceStream, source, step.Pinned))
                {
                    failed++;
                    outcomes.Add(new(dll.FileName, folder, "failed", before, before, UntrustedReplacementMessage));
                    AppLog.Warn("Upscaler refused untrusted replacement for " + dll.Path);
                    UndoLinked(step);
                    continue;
                }
                if (IsStoreLockedDest(root, dll.Path))
                    throw new UnauthorizedAccessException(StoreLockedMessage);
                if (!ReconcileOriginal(root, dll.Path, liveIsKnownRelease: dll.MatchedRelease is not null))
                {
                    Skip(NoBackupMessage);
                    UndoLinked(step);
                    continue;
                }
                var previous = File.ReadAllBytes(dll.Path);
                var previousMarker = TryReadText(dll.Path + WrittenSuffix);
                var expectedSha = KnownSha(step.Pinned) ?? StreamSha256(sourceStream);
                WriteWithBackupHandle(root, dll.Path, sourceStream, step.Pinned.Size, expectedSha, previous, previousMarker, () => IsRunningNow(game, root, answer.Names));
                if (!VerifyFileShaUnderRoot(root, dll.Path, expectedSha!))
                {
                    RollbackToPrevious(root, dll.Path, previous, previousMarker);
                    failed++;
                    outcomes.Add(new(dll.FileName, folder, "failed", before, before, "The written file did not match the vendor's file."));
                    AppLog.Warn("Upscaler write did not match for " + dll.Path);
                    UndoLinked(step);
                    continue;
                }
                AppLog.Info($"Upscaler write: gameId={game.Id}; file={dll.RelativePath}; dest={dll.CurrentVersion ?? "-"}; src={step.Pinned.Version}; release={step.Pinned.Release}; sha={(expectedSha is { Length: >= 16 } sha ? sha[..16] : "?")}{risk}");
                updated++;
                outcomes.Add(new(dll.FileName, folder, "updated", before, step.Pinned.Display, $"Now {step.Pinned.Sdk}."));
                if (toWrite.Any(other => Linked(step, other))) written.Add((step, previous, previousMarker, outcomes.Count - 1));
            }
            catch (Exception ex)
            {
                var running = ex is GameRunningException || (IsSharingViolation(ex) && IsRunningNow(game, root, answer.Names));
                var safeMsg = FailMessage(ex, dll.Path, running);
                failed++;
                outcomes.Add(new(dll.FileName, folder, "failed", before, before, safeMsg));
                AppLog.Warn("Upscaler write failed for " + dll.Path + ": " + ex.GetType().Name + ": " + ex.Message);
                if (!running) UndoLinked(step);
            }
        }

        var message = failed > 0 ? outcomes.FirstOrDefault(item => item.State == "failed")?.Message ?? "Some files could not be changed."
            : updated > 0 ? "Updated."
            : outcomes.All(item => item.Message == AlreadyThisMessage) ? "Already up to date."
            : "Nothing to update.";
        return new UpdateResult(failed == 0, updated, skipped, failed, message, outcomes);
    }

    internal bool ReconcileOriginal(string root, string dest, bool liveIsKnownRelease)
    {
        if (!IsSafeGamePath(root, dest)) return false;
        InvalidateForeignWrite(root, dest);
        if (File.Exists(dest + StaleSuffix))
        {
            var factory = PreferFactory(dest);
            if (factory is not null && !liveIsKnownRelease && !SameFileBytes(dest, factory))
            {
                SafeCopyFileAtomic(root, dest, dest + SwapperBackupSuffix, overwrite: true, out var sha, out var size);
                SafeCopyFileAtomic(root, dest, dest + BackupSuffix, overwrite: true, out _, out _);
                CurrentOriginalStore().Record(dest, sha, size, Path.GetFileName(dest));
                AppLog.Info("Upscaler original replaced after a game update: " + dest);
            }
            SafeDeleteInGame(root, dest + StaleSuffix);
        }
        if (!HasOriginalBackup(dest)) return TryCaptureFirstShipped(root, dest);
        if (HasFirstShippedBackup(dest)) return true;
        string? legacySha;
        long legacySize;
        try { EnsureFactoryBackup(root, dest, out legacySha, out legacySize); }
        catch { return false; }
        if (!HasFirstShippedBackup(dest)) return false;
        if (IsSha256(legacySha) && legacySize > 0)
            CurrentOriginalStore().Record(dest, legacySha!, legacySize, Path.GetFileName(dest));
        return true;
    }

    private const string LinkedFailMessage = "A linked file could not be changed, so Exo left this one as it was.";

    private static bool Linked(PlanStep step, PlanStep other) =>
        !ReferenceEquals(step, other) &&
        string.Equals(FolderOf(step.Dll.RelativePath), FolderOf(other.Dll.RelativePath), StringComparison.OrdinalIgnoreCase) &&
        CoupledWith(step.Dll.FileName).Contains(other.Dll.FileName, StringComparer.OrdinalIgnoreCase);

    private static bool CanWrite(string root, string path)
    {
        ClearReadOnlySafe(root, path);
        return !IsStoreLockedDest(root, path) && ProbeWritableSafe(root, path);
    }

    private static UpdateResult Fail(string message) => new(false, 0, 0, 0, message, []);

    public UpdateResult RestoreGame(GameEntry game, CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var mutation = AcquireMutationGate(game);
        UpdateResult result;
        lock (mutation.Sync)
            result = RestoreGameLocked(game, ct);
        if (ResolveInstallRoot(game.Path) is not null) ScanAndStore(game, ct);
        return result;
    }

    private UpdateResult RestoreGameLocked(GameEntry game, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        var root = ResolveInstallRoot(game.Path);
        if (root is null) return Fail("The install folder is unavailable.");
        if (IsWindowsAppsPath(root)) return new UpdateResult(false, 0, 0, 1, StoreLockedMessage, []);
        if (ElevationRefusalFor(root) is { } rootElevation) return new UpdateResult(false, 0, 0, 1, rootElevation, []);

        int restored = 0, removed = 0, skipped = 0, failed = 0;
        var restoredPaths = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var outcomes = new List<FileOutcome>();
        try
        {
            var scan = ScanGame(game, ct);
            var answer = AntiCheatResolver(game, scan.AntiCheat);
            if (IsRunningNow(game, root, answer.Names)) return new UpdateResult(false, 0, 0, 1, GameRunningMessage, []);

            var files = scan.Files;
            var backups = ChooseOriginalBackups(root).ToList();
            var sidecars = FindSidecars(root).Select(path => (Path: path, Sidecar: ReadSidecar(path))).ToList();
            var legacyInjected = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var (sidecarPath, sidecar) in sidecars)
            {
                if (sidecar is null) continue;
                var folder = Path.GetDirectoryName(sidecarPath) ?? root;
                foreach (var relative in sidecar.Injected)
                {
                    try
                    {
                        var path = Path.GetFullPath(Path.Combine(folder, relative));
                        if (IsSafeGamePath(root, path) && IsSafeDllName(Path.GetFileName(path)))
                            legacyInjected.Add(path);
                    }
                    catch { }
                }
            }
            foreach (var dll in files)
            {
                if (backups.Any(pair => pair.Key.Equals(dll.Path, StringComparison.OrdinalIgnoreCase)) ||
                    legacyInjected.Contains(dll.Path) || !File.Exists(dll.Path + WrittenSuffix)) continue;
                failed++;
                outcomes.Add(new(dll.FileName, FolderOf(dll.RelativePath), "failed", DisplayVersion(dll), DisplayVersion(dll), NoOriginalMessage));
                AppLog.Warn("Upscaler restore refused, no captured original for " + dll.Path);
            }

            var finalRoot = FinalPath.Of(root) ?? throw new IOException(OutsideGameMessage);
            var originalStore = CurrentOriginalStore();

            foreach (var (dest, backup) in backups)
            {
                ct.ThrowIfCancellationRequested();
                var name = Path.GetFileName(dest);
                var folder = FolderOf(Path.GetRelativePath(root, dest));
                try
                {
                    if (!IsSafeGamePath(root, dest) || !IsSafeGamePath(root, backup))
                        throw new IOException(OutsideGameMessage);
                    if (Path.GetDirectoryName(dest) is { } destDir && ElevationRefusalFor(root, destDir) is { } dirElevation)
                    {
                        failed++;
                        outcomes.Add(new(name, folder, "failed", null, null, dirElevation));
                        continue;
                    }
                    var factory = PreferFactory(dest);
                    if (factory is null || !File.Exists(dest)) continue;
                    if (!IsSafeGamePath(root, factory))
                        throw new IOException(OutsideGameMessage);
                    var before = TrimVersion(FileVersion(dest));
                    if (SameFileBytes(dest, factory))
                    {
                        SafeDeleteInGame(root, dest + WrittenSuffix);
                        SafeDeleteInGame(root, dest + StaleSuffix);
                        continue;
                    }
                    InvalidateForeignWrite(root, dest);
                    if (!HasValidRestoreClaim(dest))
                    {
                        failed++;
                        outcomes.Add(new(name, folder, "failed", before, before, GameUpdatedMessage));
                        AppLog.Warn("Upscaler restore refused stale claim for " + dest);
                        continue;
                    }
                    if (IsStoreLockedDest(root, dest))
                    {
                        failed++;
                        outcomes.Add(new(name, folder, "failed", before, before, StoreLockedMessage));
                        continue;
                    }
                    if (IsRunningNow(game, root, answer.Names))
                    {
                        failed++;
                        outcomes.Add(new(name, folder, "failed", before, before, GameRunningMessage));
                        continue;
                    }

                    using var factoryStream = new FileStream(factory, FileMode.Open, FileAccess.Read, FileShare.Read);
                    var finalFactory = FinalPath.Of(factoryStream.SafeFileHandle);
                    if (finalFactory is null || !IsUnderRoot(finalRoot, finalFactory))
                        throw new IOException(OutsideGameMessage);
                    if (factoryStream.Length <= 0 || PeMachine(factoryStream) != PeMachineAmd64)
                    {
                        failed++;
                        outcomes.Add(new(name, folder, "failed", before, before, CorruptedBackupMessage));
                        AppLog.Warn("Upscaler restore refused invalid PE backup for " + dest);
                        continue;
                    }
                    var factorySha = StreamSha256(factoryStream);
                    if (factorySha is null)
                    {
                        failed++;
                        outcomes.Add(new(name, folder, "failed", before, before, CorruptedBackupMessage));
                        continue;
                    }
                    var hostRecord = originalStore.TryGet(dest);
                    var backupValid = hostRecord is not null
                        ? hostRecord.Size == factoryStream.Length && hostRecord.Sha256.Equals(factorySha, StringComparison.OrdinalIgnoreCase)
                        : (ReplacementVerifier is not null
                            ? ReplacementVerifier(factory, name, false)
                            : IsTrustedReplacementHandle(factoryStream, factory, name, revocationChecked: false, allowOfflineFallback: true));
                    if (!backupValid)
                    {
                        failed++;
                        outcomes.Add(new(name, folder, "failed", before, before, CorruptedBackupMessage));
                        AppLog.Warn("Upscaler restore refused unverified or modified backup for " + dest);
                        continue;
                    }

                    WriteStreamToDestAtomic(root, dest, factoryStream, factoryStream.Length, factorySha, () => IsRunningNow(game, root, answer.Names));
                    if (!VerifyFileShaUnderRoot(root, dest, factorySha))
                    {
                        failed++;
                        outcomes.Add(new(name, folder, "failed", before, TrimVersion(FileVersion(dest)), "The restored file did not match the saved original."));
                        AppLog.Warn("Upscaler restore did not match factory for " + dest);
                        continue;
                    }
                    var shipped = TrimVersion(FileVersion(factory));
                    AppLog.Info($"Upscaler restore: gameId={game.Id}; file={Path.GetRelativePath(root, dest)}; dest={before ?? "-"}; shipped={shipped ?? "-"}; sha={factorySha[..16]}.");
                    restoredPaths.Add(dest);
                    SafeDeleteInGame(root, dest + WrittenSuffix);
                    restored++;
                    outcomes.Add(new(name, folder, "restored", before, shipped, "Original put back."));
                }
                catch (OperationCanceledException) { throw; }
                catch (Exception ex)
                {
                    var safeMsg = FailMessage(ex, dest);
                    failed++;
                    outcomes.Add(new(name, folder, "failed", null, null, safeMsg));
                    AppLog.Warn("Upscaler restore failed for " + backup + ": " + ex.GetType().Name + ": " + ex.Message);
                }
            }

            if (restoredPaths.Count > 0)
            {
                foreach (var (sidecarPath, sidecar) in sidecars)
                {
                    ct.ThrowIfCancellationRequested();
                    var folder = Path.GetDirectoryName(sidecarPath) ?? root;
                    var preserveSidecar = false;
                    if (sidecar is not null)
                    {
                        foreach (var relative in sidecar.Injected)
                        {
                            try
                            {
                                var dest = Path.GetFullPath(Path.Combine(folder, relative));
                                if (!IsSafeGamePath(root, dest)) { preserveSidecar = true; continue; }
                                if (restoredPaths.Contains(dest) || HasOriginalBackup(dest)) continue;
                                var name = Path.GetFileName(dest);
                                if (!IsSafeDllName(name) || !File.Exists(dest)) continue;
                                if (!HasMatchingWrittenHash(dest))
                                {
                                    preserveSidecar = true;
                                    skipped++;
                                    outcomes.Add(new(name, FolderOf(Path.GetRelativePath(root, dest)), "skipped", null, null, UnownedCompanionMessage));
                                    continue;
                                }
                                if (IsRunningNow(game, root, answer.Names))
                                {
                                    preserveSidecar = true;
                                    failed++;
                                    outcomes.Add(new(name, FolderOf(Path.GetRelativePath(root, dest)), "failed", null, null, GameRunningMessage));
                                    continue;
                                }
                                SafeDeleteInGame(root, dest);
                                SafeDeleteInGame(root, dest + WrittenSuffix);
                                removed++;
                            }
                            catch (Exception ex)
                            {
                                failed++;
                                preserveSidecar = true;
                                AppLog.Warn("Upscaler inject remove failed for " + relative + ": " + ex.GetType().Name + ": " + ex.Message);
                            }
                        }
                    }
                    if (!preserveSidecar) SafeDeleteInGame(root, sidecarPath);
                }
            }

            foreach (var dest in restoredPaths)
            {
                ClearSavedOriginal(root, dest);
                originalStore.Remove(dest);
            }
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            AppLog.Warn("Upscaler restore failed: " + ex.GetType().Name + ": " + ex.Message);
            return new UpdateResult(false, restored, skipped, failed, "Could not restore upscalers.", outcomes);
        }

        var message = failed > 0
            ? outcomes.FirstOrDefault(item => item.State == "failed")?.Message ?? "Could not restore."
            : restored == 0 && removed == 0
                ? outcomes.Count > 0 ? outcomes[0].Message : "Nothing to restore."
                : "Restored.";
        return new UpdateResult(failed == 0, restored + removed, skipped, failed, message, outcomes);
    }

    internal ScanResult ScanGame(GameEntry game, CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        var root = ResolveInstallRoot(game.Path);
        if (root is null) return new ScanResult([], null);

        var files = new List<string>();
        var antiCheat = WalkInstall(game, root, files, ct);
        var found = new List<DetectedDll>();
        foreach (var file in files.Distinct(StringComparer.OrdinalIgnoreCase))
        {
            ct.ThrowIfCancellationRequested();
            string full;
            try { full = Path.GetFullPath(file); }
            catch { continue; }
            var name = Path.GetFileName(full);
            if (!IsSafeDllName(name) || !IsSafeGamePath(root, full)) continue;
            found.Add(Inspect(root, full, name));
        }
        return new ScanResult(
            found.OrderBy(dll => dll.RelativePath, StringComparer.OrdinalIgnoreCase).ToList(),
            antiCheat);
    }

    private static string? WalkInstall(GameEntry game, string root, List<string> files, CancellationToken ct)
    {
        var program = game.LaunchTarget is { } target && Path.IsPathFullyQualified(target) && File.Exists(target) ? target
            : File.Exists(game.Path) ? game.Path : null;
        var ac = new AntiCheatCheck.Walker(root, program is null ? null : Path.GetDirectoryName(program));
        try
        {
            Walk(root, files, ac, 0, ct);
            AncestorAntiCheat(game.Path, root, ac);
            if (ac.Why is { } why) AppLog.Debug($"Anti-cheat walk unknown: gameId={game.Id}; {why}.");
            return ac.Result;
        }
        catch (OperationCanceledException) { throw; }
        catch { return UnreadableInstall; }
    }

    private DetectedDll Inspect(string root, string full, string name)
    {
        var version = FileVersion(full);
        var signedBy = FileSignaturePublisher(full);
        var vendorSigned = PublisherAccepted(name, signedBy);
        var machine = PeMachine(full);
        string? skip = machine switch
        {
            PeMachineAmd64 => null,
            PeMachineI386 => "32-bit file. Exo has 64-bit files only.",
            _ => "Not a Windows x64 file.",
        };
        if (skip is null && name.Equals("nvngx_dlss.dll", StringComparison.OrdinalIgnoreCase) && IsDlssMajor1(version))
            skip = "DLSS 1 cannot be replaced.";
        if (skip is null && IsWindowsAppsPath(full))
            skip = StoreLockedMessage;

        string? liveHash = null;
        string LiveHash() => liveHash ??= FileSha256(full) ?? string.Empty;
        long length;
        try { length = new FileInfo(full).Length; }
        catch { length = -1; }

        string? matched = null;
        foreach (var pinned in EffectiveReleasesFor(name))
        {
            if (pinned.Size != length) continue;
            if (KnownSha(pinned) is { } known && known.Equals(LiveHash(), StringComparison.OrdinalIgnoreCase)) { matched = pinned.Release; break; }
        }

        var factory = PreferFactory(full);
        string? originalVersion = null;
        string? originalState = null;
        var origin = "shipped";
        if (factory is not null && IsSafeGamePath(root, factory))
        {
            originalVersion = FileVersion(factory);
            var factoryLen = new FileInfo(factory).Length;
            var hostRec = CurrentOriginalStore().TryGet(full);
            var factoryIntact = PeMachine(factory) == machine && factoryLen > 0 &&
                (hostRec is null || (hostRec.Size == factoryLen && hostRec.Sha256.Equals(FileSha256(factory), StringComparison.OrdinalIgnoreCase)));
            originalState = factoryIntact ? "saved" : "damaged";
            var sameAsOriginal = SameLengthAndHash(full, factory, LiveHash);
            var recorded = TryReadText(full + WrittenSuffix)?.Trim();
            var exoMarked = IsSha256(recorded) || File.Exists(full + StaleSuffix);
            if (sameAsOriginal) origin = exoMarked ? "reverted" : "shipped";
            else if (IsSha256(recorded) && recorded!.Equals(LiveHash(), StringComparison.OrdinalIgnoreCase) && !File.Exists(full + StaleSuffix)) origin = "exo";
            else if (exoMarked) origin = "changed";
            else origin = "other";
        }

        return new DetectedDll(
            full,
            Path.GetRelativePath(root, full),
            name,
            ClassifyKind(name),
            version,
            signedBy,
            vendorSigned,
            skip,
            origin,
            originalVersion,
            originalState,
            matched);
    }

    private static bool SameLengthAndHash(string live, string other, Func<string> liveHash)
    {
        try
        {
            if (new FileInfo(live).Length != new FileInfo(other).Length) return false;
            return liveHash().Equals(FileSha256(other), StringComparison.OrdinalIgnoreCase);
        }
        catch { return false; }
    }

    internal static void Walk(string dir, List<string> files, AntiCheatCheck.Walker ac, int depth, CancellationToken ct, bool collect = true)
    {
        ct.ThrowIfCancellationRequested();
        if (depth > AntiCheatCheck.MaxDepth)
        {
            ac.Unknown("deeper than " + AntiCheatCheck.MaxDepth + " folders: " + dir);
            return;
        }
        List<string> entries;
        try { entries = Directory.EnumerateFiles(dir).ToList(); }
        catch (Exception ex) when (depth > 0 && ex is not OperationCanceledException)
        {
            ac.Unknown("unreadable: " + dir);
            return;
        }
        var rootOrExe = ac.AtRootOrExe(dir);
        foreach (var file in entries)
        {
            if (ac.Spent()) return;
            var name = Path.GetFileName(file);
            ac.Add(AntiCheatCheck.ForEntry(dir, name, rootOrExe));
            if (collect && name.EndsWith(".dll", StringComparison.OrdinalIgnoreCase) && IsDestName(name))
                files.Add(file);
        }
        if (rootOrExe) foreach (var hit in AntiCheatCheck.PathMarkersIn(dir)) ac.Add(hit);

        List<string> children;
        try { children = Directory.EnumerateDirectories(dir).ToList(); }
        catch (Exception ex) when (depth > 0 && ex is not OperationCanceledException)
        {
            ac.Unknown("unreadable: " + dir);
            return;
        }
        foreach (var child in children)
        {
            ct.ThrowIfCancellationRequested();
            if (ac.Spent()) return;
            try
            {
                var info = new DirectoryInfo(child);
                if (AntiCheatCheck.ForEntry(dir, info.Name, rootOrExe) is { } found)
                {
                    ac.Add(found);
                    continue;
                }
                if (AntiCheatCheck.NoMarkerFolders.Contains(info.Name)) continue;
                if ((info.Attributes & FileAttributes.ReparsePoint) != 0)
                {
                    if (ac.Link(info) is { } target) Walk(target, files, ac, depth + 1, ct, collect: false);
                    continue;
                }
                Walk(child, files, ac, depth + 1, ct, collect && !SkipScanFolderNames.Contains(info.Name));
            }
            catch (OperationCanceledException) { throw; }
            catch (Exception) { ac.Unknown("unreadable: " + child); }
        }
    }

    private static void AncestorAntiCheat(string? gamePath, string root, AntiCheatCheck.Walker ac)
    {
        if (string.IsNullOrWhiteSpace(gamePath) || !File.Exists(gamePath)) return;
        var dir = Directory.GetParent(root);
        for (var level = 0; level < 3 && dir is not null && dir.Parent is not null; level++, dir = dir.Parent)
        {
            if (dir.Name is "common" or "steamapps" or "Epic Games" or "GOG Games" or "XboxGames" or "Program Files" or "Program Files (x86)")
                break;
            ac.Add(ShallowAntiCheat(dir.FullName));
        }
    }

    private static string? ShallowAntiCheat(string dir)
    {
        var found = new SortedSet<string>(StringComparer.Ordinal);
        try
        {
            foreach (var entry in Directory.EnumerateFileSystemEntries(dir))
                if (AntiCheatCheck.ForEntry(dir, Path.GetFileName(entry), atRootOrExe: true) is { } hit) found.Add(hit);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException) { }
        return found.Count == 0 ? null : AntiCheatCheck.Join(found);
    }

    internal static bool IsDestName(string fileName) =>
        DestSpecs.Any(spec => spec.FileName.Equals(fileName, StringComparison.OrdinalIgnoreCase));

    internal static bool IsSafeDllName(string fileName) => IsDestName(fileName);

    internal static bool IsFsr31File(string fileName) =>
        fileName.Equals("amd_fidelityfx_dx12.dll", StringComparison.OrdinalIgnoreCase) ||
        fileName.Equals("amd_fidelityfx_vk.dll", StringComparison.OrdinalIgnoreCase);

    internal static string ClassifyKind(string fileName) =>
        DestSpecs.FirstOrDefault(spec => spec.FileName.Equals(fileName, StringComparison.OrdinalIgnoreCase))?.Kind ?? "Other";

    internal static string FamilyName(string fileName) =>
        DestSpecs.FirstOrDefault(spec => spec.FileName.Equals(fileName, StringComparison.OrdinalIgnoreCase))?.Family ?? "Upscaler";

    internal static string DisplayName(string fileName) => fileName.ToLowerInvariant() switch
    {
        "nvngx_dlss.dll" => "DLSS Super Resolution",
        "nvngx_dlssg.dll" => "DLSS Frame Generation",
        "nvngx_dlssd.dll" => "DLSS Ray Reconstruction",
        "amd_fidelityfx_dx12.dll" => "FSR 3.1",
        "amd_fidelityfx_vk.dll" => "FSR 3.1",
        "amd_fidelityfx_loader_dx12.dll" => "FSR loader",
        "amd_fidelityfx_upscaler_dx12.dll" => "FSR Upscaler",
        "amd_fidelityfx_framegeneration_dx12.dll" => "FSR Frame Generation",
        "amd_fidelityfx_denoiser_dx12.dll" => "FSR Ray Regeneration",
        "amd_fidelityfx_radiancecache_dx12.dll" => "FSR Radiance Cache",
        "libxess.dll" => "XeSS Super Resolution",
        "libxess_dx11.dll" => "XeSS Super Resolution",
        "libxess_fg.dll" => "XeSS Frame Generation",
        "libxell.dll" => "XeSS Low Latency",
        _ => fileName,
    };

    internal static string? ApiName(string fileName) => fileName.ToLowerInvariant() switch
    {
        "amd_fidelityfx_dx12.dll" or "libxess.dll" => "DirectX 12",
        "amd_fidelityfx_vk.dll" => "Vulkan",
        "libxess_dx11.dll" => "DirectX 11",
        _ => null,
    };

    internal string? DisplayVersion(DetectedDll dll)
    {
        if (dll.MatchedRelease is not null && EffectiveFindPinned(dll.FileName, dll.MatchedRelease) is { } pinned)
            return pinned.Display;
        if (IsFsr31File(dll.FileName) && TryParseVersion(dll.CurrentVersion) is { } version && KnownBuild(EffectiveReleases, dll.FileName, version) is { } known)
            return known.Display;
        return TrimVersion(dll.CurrentVersion);
    }

    internal static string? TrimVersion(string? version)
    {
        if (TryParseVersion(version) is not { } parsed) return string.IsNullOrWhiteSpace(version) ? null : version;
        return parsed.Revision == 0 ? $"{parsed.Major}.{parsed.Minor}.{parsed.Build}" : parsed.ToString();
    }

    internal static string? FolderOf(string relativePath)
    {
        var folder = Path.GetDirectoryName(relativePath);
        return string.IsNullOrEmpty(folder) ? null : folder.Replace('\\', '/');
    }

    internal static bool IsDlssMajor1(string? version) =>
        !string.IsNullOrWhiteSpace(version) && version.Split('.')[0] == "1";

    internal static string? SkipApplyReason(string fileName, string? destVersion, string? sourceVersion) =>
        SkipApplyReason(fileName, destVersion, sourceVersion, AllReleases);

    internal static string? SkipApplyReason(string fileName, string? destVersion, string? sourceVersion, IReadOnlyList<PinnedFile> releases)
    {
        var dest = TryParseVersion(destVersion);
        var source = TryParseVersion(sourceVersion);
        if (dest is null || source is null) return UnreadableVersionMessage;
        if (IsFsr31File(fileName))
        {
            if (dest.Major >= 2 && source.Major == 1) return null;
            if (dest.Major == 1 && source.Major >= 2) return KeptNewerMessage;
            if (Fsr31Release(releases, fileName, dest) is { } destRelease && Fsr31Release(releases, fileName, source) is { } sourceRelease)
                return destRelease > sourceRelease ? KeptNewerMessage : null;
        }
        return dest > source ? KeptNewerMessage : null;
    }

    private static Version? Fsr31Release(IReadOnlyList<PinnedFile> releases, string fileName, Version version) =>
        KnownBuild(releases, fileName, version) is { } known ? TryParseVersion(known.Display) : null;

    private static PinnedFile? KnownBuild(IReadOnlyList<PinnedFile> releases, string fileName, Version version) =>
        releases.FirstOrDefault(file => file.FileName.Equals(fileName, StringComparison.OrdinalIgnoreCase) && TryParseVersion(file.Version) == version);

    internal static int CompareVersions(string? left, string? right)
    {
        if (string.IsNullOrWhiteSpace(left) && string.IsNullOrWhiteSpace(right)) return 0;
        if (string.IsNullOrWhiteSpace(left)) return -1;
        if (string.IsNullOrWhiteSpace(right)) return 1;
        return (TryParseVersion(left) ?? new Version(0, 0, 0, 0)).CompareTo(TryParseVersion(right) ?? new Version(0, 0, 0, 0));
    }

    internal static Version? TryParseVersion(string? value)
    {
        if (string.IsNullOrWhiteSpace(value)) return null;
        var parts = value.Split('.', StringSplitOptions.TrimEntries);
        if (parts.Length is < 1 or > 4 || parts.Any(string.IsNullOrEmpty)) return null;
        var numbers = new int[4];
        for (var i = 0; i < parts.Length; i++)
        {
            if (!int.TryParse(parts[i], NumberStyles.None, CultureInfo.InvariantCulture, out var part))
                return null;
            numbers[i] = part;
        }
        return new Version(numbers[0], numbers[1], numbers[2], numbers[3]);
    }

    private static string? TryFileVersion(string path)
    {
        try
        {
            if (string.IsNullOrWhiteSpace(path) || !File.Exists(path)) return null;
            var info = FileVersionInfo.GetVersionInfo(path);
            if (info.FileMajorPart != 0 || info.FileMinorPart != 0 || info.FileBuildPart != 0 || info.FilePrivatePart != 0)
                return $"{info.FileMajorPart}.{info.FileMinorPart}.{info.FileBuildPart}.{info.FilePrivatePart}";
            var raw = info.FileVersion?.Replace(',', '.').Replace(" ", "");
            return string.IsNullOrWhiteSpace(raw) ? null : raw;
        }
        catch
        {
            return null;
        }
    }

    internal static ushort PeMachine(string path)
    {
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            return PeMachine(fs);
        }
        catch
        {
            return 0;
        }
    }

    internal static ushort PeMachine(Stream fs)
    {
        try
        {
            fs.Position = 0;
            Span<byte> dos = stackalloc byte[64];
            if (fs.Read(dos) < 64 || dos[0] != (byte)'M' || dos[1] != (byte)'Z') return 0;
            var peOff = BitConverter.ToInt32(dos.Slice(0x3C, 4));
            if (peOff < 0 || peOff > fs.Length - 6) return 0;
            fs.Position = peOff;
            Span<byte> pe = stackalloc byte[6];
            if (fs.Read(pe) < 6 || pe[0] != (byte)'P' || pe[1] != (byte)'E' || pe[2] != 0 || pe[3] != 0) return 0;
            return BitConverter.ToUInt16(pe.Slice(4, 2));
        }
        catch
        {
            return 0;
        }
    }

    internal static bool IsTrustedReplacementDll(string path, string fileName, bool revocationChecked = false) =>
        IsTrustedReplacementDll(path, fileName, revocationChecked, allowOfflineFallback: false);

    internal static bool IsTrustedReplacementDll(string path, string fileName, bool revocationChecked, bool allowOfflineFallback)
    {
        if (!IsSafeDllName(fileName) || !File.Exists(path)) return false;
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            return IsTrustedReplacementHandle(stream, path, fileName, revocationChecked, allowOfflineFallback);
        }
        catch
        {
            return false;
        }
    }

    internal static bool IsTrustedReplacementHandle(FileStream stream, string path, string fileName, bool revocationChecked, bool allowOfflineFallback) =>
        IsSafeDllName(fileName) &&
        PeMachine(stream) == PeMachineAmd64 &&
        HasTrustedVendorSignature(stream.SafeFileHandle, path, fileName, revocationChecked, allowOfflineFallback) &&
        HasCompatibleVendorIdentity(path, fileName) &&
        HasCompatibleExports(stream, fileName) &&
        TryParseVersion(TryFileVersion(path)) is not null;

    internal static bool HasTrustedVendorSignature(string path, string fileName, bool revocationChecked = false, bool allowOfflineFallback = false)
    {
        if (!OperatingSystem.IsWindows() || !File.Exists(path)) return false;
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            return HasTrustedVendorSignature(stream.SafeFileHandle, path, fileName, revocationChecked, allowOfflineFallback);
        }
        catch
        {
            return false;
        }
    }

    internal static bool HasTrustedVendorSignature(SafeFileHandle handle, string path, string fileName, bool revocationChecked, bool allowOfflineFallback)
    {
        if (!OperatingSystem.IsWindows() || ExpectedVendor(fileName) is null) return false;
        using var verified = AuthenticodeVerifier.VerifyHandle(handle, path, revocation: true, allowOfflineFallback: !revocationChecked && allowOfflineFallback);
        if (verified is null) return false;
        var publisher = verified.Signer.GetNameInfo(X509NameType.SimpleName, forIssuer: false);
        return PublisherAccepted(fileName, publisher) && OrganizationAccepted(fileName, verified.Signer);
    }

    private static string? ExpectedVendor(string fileName) => fileName.ToLowerInvariant() switch
    {
        var name when name.StartsWith("nvngx_", StringComparison.Ordinal) => "nvidia",
        var name when name.StartsWith("amd_fidelityfx_", StringComparison.Ordinal) => "amd",
        var name when name.StartsWith("libxess", StringComparison.Ordinal) || name == "libxell.dll" => "intel",
        _ => null,
    };

    private static IReadOnlyList<string> ExpectedPublisherNames(string vendor) => vendor switch
    {
        "nvidia" => ["NVIDIA Corporation"],
        "amd" => ["Advanced Micro Devices"],
        "intel" => ["Intel Corporation"],
        _ => [],
    };

    internal static bool OrganizationAccepted(string fileName, X509Certificate2 certificate)
    {
        if (ExpectedVendor(fileName) is not { } vendor) return false;
        return AuthenticodeVerifier.HasOrganization(certificate, ExpectedPublisherNames(vendor).ToArray());
    }

    internal static bool PublisherAccepted(string fileName, string? publisher) =>
        ExpectedVendor(fileName) is { } vendor && ExpectedPublisherNames(vendor).Contains(publisher ?? string.Empty, StringComparer.Ordinal);

    private static string NormalizePublisher(string? value) =>
        string.Concat((value ?? string.Empty).Where(char.IsLetterOrDigit)).ToLowerInvariant();

    private static bool HasCompatibleVendorIdentity(string path, string fileName)
    {
        try
        {
            var info = FileVersionInfo.GetVersionInfo(path);
            return VendorMetadataMatches(fileName, info.OriginalFilename, info.CompanyName, info.FileDescription, info.InternalName, info.IsDebug, info.IsPreRelease);
        }
        catch
        {
            return false;
        }
    }

    internal static bool VendorMetadataMatches(
        string fileName,
        string? originalFilename,
        string? companyName,
        string? fileDescription = null,
        string? internalName = null,
        bool isDebug = false,
        bool isPreRelease = false)
    {
        var vendor = ExpectedVendor(fileName);
        if (vendor is null || isDebug || isPreRelease) return false;
        if (string.IsNullOrWhiteSpace(companyName) ||
            !ExpectedCompanyNames(vendor).Contains(NormalizePublisher(companyName), StringComparer.Ordinal))
            return false;

        var combinedText = string.Join(' ', originalFilename ?? "", fileDescription ?? "", internalName ?? "");
        if (HasDisallowedBuildMarker(combinedText)) return false;

        var orig = string.IsNullOrWhiteSpace(originalFilename) ? string.Empty : Path.GetFileName(originalFilename.Trim());
        var desc = ((fileDescription ?? "") + " " + (internalName ?? "")).ToLowerInvariant();
        var stem = Path.GetFileNameWithoutExtension(fileName);

        if (vendor == "nvidia")
        {
            var nvidiaBuildNumber = orig.StartsWith("CL ", StringComparison.OrdinalIgnoreCase) ? orig[3..].Trim() : string.Empty;
            var isClBuildLabel = nvidiaBuildNumber.Length > 0 && nvidiaBuildNumber.All(char.IsAsciiDigit);
            var exactOrig = orig.Equals(fileName, StringComparison.OrdinalIgnoreCase);
            if (orig.Length > 0 && !exactOrig && !isClBuildLabel) return false;
            if (!exactOrig && string.IsNullOrWhiteSpace(fileDescription) && string.IsNullOrWhiteSpace(internalName)) return false;

            var hasDlssG = desc.Contains("dlss-g", StringComparison.Ordinal) || desc.Contains("dlssg", StringComparison.Ordinal) || desc.Contains("frame gen", StringComparison.Ordinal);
            var hasDlssD = desc.Contains("dlss-d", StringComparison.Ordinal) || desc.Contains("dlssd", StringComparison.Ordinal) || desc.Contains("ray recon", StringComparison.Ordinal);
            return fileName.ToLowerInvariant() switch
            {
                "nvngx_dlss.dll" => !hasDlssG && !hasDlssD && (exactOrig || desc.Contains("dlss", StringComparison.Ordinal)),
                "nvngx_dlssg.dll" => !hasDlssD && (exactOrig || hasDlssG),
                "nvngx_dlssd.dll" => !hasDlssG && (exactOrig || hasDlssD || desc.Contains("dlss", StringComparison.Ordinal)),
                _ => false,
            };
        }

        if (orig.Length > 0 && !orig.Equals(fileName, StringComparison.OrdinalIgnoreCase))
            return false;
        if (orig.Length == 0 && string.IsNullOrWhiteSpace(internalName) && string.IsNullOrWhiteSpace(fileDescription))
            return false;

        if (vendor == "amd")
        {
            var lowerFile = fileName.ToLowerInvariant();
            var isVk = lowerFile.EndsWith("_vk.dll", StringComparison.Ordinal);
            var hasDx = desc.Contains("dx12", StringComparison.Ordinal) || desc.Contains("directx", StringComparison.Ordinal);
            var hasVk = desc.Contains("vulkan", StringComparison.Ordinal) || desc.Contains("_vk", StringComparison.Ordinal) || HasStandaloneToken(desc, "vk");
            if (isVk && hasDx) return false;
            if (!isVk && hasVk) return false;
            if (orig.Length == 0)
            {
                if (!desc.Contains("fidelityfx", StringComparison.Ordinal)) return false;
                if (isVk ? !hasVk : !hasDx) return false;
                var hasFfx2Component =
                    desc.Contains("loader", StringComparison.Ordinal) ||
                    desc.Contains("upscaler", StringComparison.Ordinal) ||
                    desc.Contains("frame generation", StringComparison.Ordinal) ||
                    desc.Contains("denoiser", StringComparison.Ordinal) ||
                    desc.Contains("radiance", StringComparison.Ordinal);
                return lowerFile switch
                {
                    "amd_fidelityfx_dx12.dll" or "amd_fidelityfx_vk.dll" => !hasFfx2Component,
                    "amd_fidelityfx_loader_dx12.dll" => desc.Contains("loader", StringComparison.Ordinal),
                    "amd_fidelityfx_upscaler_dx12.dll" => desc.Contains("upscaler", StringComparison.Ordinal),
                    "amd_fidelityfx_framegeneration_dx12.dll" => desc.Contains("frame generation", StringComparison.Ordinal),
                    "amd_fidelityfx_denoiser_dx12.dll" => desc.Contains("denoiser", StringComparison.Ordinal),
                    "amd_fidelityfx_radiancecache_dx12.dll" => desc.Contains("radiance", StringComparison.Ordinal),
                    _ => false,
                };
            }
            return true;
        }

        if (orig.Length == 0)
        {
            var intName = Path.GetFileNameWithoutExtension((internalName ?? "").Trim());
            if (!intName.Equals(stem, StringComparison.OrdinalIgnoreCase)) return false;
        }
        return true;
    }

    private static bool HasDisallowedBuildMarker(string text)
    {
        if (string.IsNullOrWhiteSpace(text)) return false;
        var lower = text.ToLowerInvariant();
        return lower.Contains("watermark", StringComparison.Ordinal) ||
               lower.Contains("not for production", StringComparison.Ordinal) ||
               lower.Contains("development", StringComparison.Ordinal) ||
               lower.Contains("sm86", StringComparison.Ordinal);
    }

    private static IReadOnlyList<string> ExpectedCompanyNames(string vendor) => vendor switch
    {
        "nvidia" => ["nvidia", "nvidiacorporation"],
        "amd" => ["advancedmicrodevices", "advancedmicrodevicesinc"],
        "intel" => ["intelcorporation"],
        _ => [],
    };

    private static bool HasStandaloneToken(string text, string token)
    {
        var idx = 0;
        while ((idx = text.IndexOf(token, idx, StringComparison.Ordinal)) >= 0)
        {
            var beforeOk = idx == 0 || !char.IsLetterOrDigit(text[idx - 1]);
            var afterPos = idx + token.Length;
            var afterOk = afterPos >= text.Length || !char.IsLetterOrDigit(text[afterPos]);
            if (beforeOk && afterOk) return true;
            idx = afterPos;
        }
        return false;
    }

    internal static bool ExportsMatchFileName(string fileName, IEnumerable<string> exportNames)
    {
        var exports = new HashSet<string>(exportNames, StringComparer.OrdinalIgnoreCase);
        var lower = fileName.ToLowerInvariant();
        var hasNonNvidiaExports = exports.Any(name =>
            name.StartsWith("ffx", StringComparison.OrdinalIgnoreCase) ||
            name.StartsWith("xess", StringComparison.OrdinalIgnoreCase) ||
            name.StartsWith("xefg", StringComparison.OrdinalIgnoreCase) ||
            name.StartsWith("xell", StringComparison.OrdinalIgnoreCase));
        if (lower == "nvngx_dlss.dll")
            return exports.Contains("NVSDK_NGX_D3D12_Init") &&
                   exports.Contains("NVSDK_NGX_D3D12_CreateFeature") &&
                   !exports.Contains("NVSDK_NGX_D3D12_PopulateDeviceParameters_Impl") &&
                   !exports.Any(name => name.Contains("DLSSG", StringComparison.OrdinalIgnoreCase)) &&
                   !hasNonNvidiaExports;
        if (lower == "nvngx_dlssd.dll")
            return exports.Contains("NVSDK_NGX_D3D12_Init") &&
                   exports.Contains("NVSDK_NGX_D3D12_CreateFeature") &&
                   !exports.Contains("NVSDK_NGX_D3D12_PopulateDeviceParameters_Impl") &&
                   !exports.Contains("NVSDK_NGX_DirectSR_Init") &&
                   !exports.Any(name => name.Contains("DLSSG", StringComparison.OrdinalIgnoreCase)) &&
                   !hasNonNvidiaExports;
        if (lower == "nvngx_dlssg.dll")
            return exports.Contains("NVSDK_NGX_D3D12_Init") &&
                   exports.Contains("NVSDK_NGX_D3D12_CreateFeature") &&
                   exports.Contains("NVSDK_NGX_D3D12_PopulateDeviceParameters_Impl") &&
                   !exports.Contains("NVSDK_NGX_DirectSR_Init") &&
                   !hasNonNvidiaExports;
        if (lower == "amd_fidelityfx_vk.dll")
            return new[] { "ffxCreateContext", "ffxDestroyContext", "ffxConfigure", "ffxQuery", "ffxDispatch" }.All(exports.Contains) &&
                   !exports.Any(name => name.EndsWith("DX12", StringComparison.OrdinalIgnoreCase));
        if (lower.StartsWith("amd_fidelityfx_", StringComparison.Ordinal))
            return new[] { "ffxCreateContext", "ffxDestroyContext", "ffxConfigure", "ffxQuery", "ffxDispatch" }.All(exports.Contains) &&
                   !exports.Any(name => name.EndsWith("VK", StringComparison.OrdinalIgnoreCase) || name.Contains("Vulkan", StringComparison.OrdinalIgnoreCase));
        if (lower == "libxess_fg.dll")
            return exports.Contains("xefgSwapChainGetVersion") &&
                   exports.Contains("xefgSwapChainD3D12CreateContext") &&
                   !exports.Contains("xellGetVersion") &&
                   !exports.Contains("xessD3D12CreateContext") &&
                   !exports.Contains("xessD3D11CreateContext");
        if (lower == "libxell.dll")
            return exports.Contains("xellGetVersion") &&
                   exports.Contains("xellD3D12CreateContext") &&
                   !exports.Contains("xefgSwapChainGetVersion") &&
                   !exports.Contains("xessD3D12CreateContext") &&
                   !exports.Contains("xessD3D11CreateContext");
        if (lower == "libxess_dx11.dll")
            return exports.Any(name => name.EndsWith("XessGetVersion", StringComparison.OrdinalIgnoreCase)) &&
                   exports.Contains("xessD3D11CreateContext") &&
                   !exports.Contains("xessD3D12CreateContext") &&
                   !exports.Contains("xefgSwapChainGetVersion") &&
                   !exports.Contains("xellGetVersion");
        if (lower == "libxess.dll")
            return exports.Any(name => name.EndsWith("XessGetVersion", StringComparison.OrdinalIgnoreCase)) &&
                   (exports.Contains("xessD3D12CreateContext") || exports.Contains("xessVKCreateContext")) &&
                   !exports.Contains("xessD3D11CreateContext") &&
                   !exports.Contains("xefgSwapChainGetVersion") &&
                   !exports.Contains("xellGetVersion");
        return false;
    }

    private static bool HasCompatibleExports(Stream stream, string fileName)
    {
        var exports = ReadPeExportNames(stream);
        return exports is not null && ExportsMatchFileName(fileName, exports);
    }

    internal static IReadOnlyCollection<string>? ReadPeExportNames(string path)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            return ReadPeExportNames(stream);
        }
        catch
        {
            return null;
        }
    }

    internal static IReadOnlyCollection<string>? ReadPeExportNames(Stream stream) =>
        ReadPe<IReadOnlyCollection<string>>(stream, 0, (reader, s, at, offsetOf) =>
        {
            s.Position = at + 24;
            var nameCount = reader.ReadUInt32();
            s.Position = at + 32;
            var nameTableRva = reader.ReadUInt32();
            if (nameCount is 0 or > 4096) return null;
            var nameTableOffset = offsetOf(nameTableRva);
            if (nameTableOffset is null || nameTableOffset.Value + nameCount * 4L > s.Length) return null;

            var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            for (var i = 0u; i < nameCount; i++)
            {
                s.Position = nameTableOffset.Value + i * 4L;
                if (PeText(reader, s, offsetOf(reader.ReadUInt32())) is not { } name) return null;
                names.Add(name);
            }
            return (IReadOnlyCollection<string>)names;
        });

    private static string? PeText(BinaryReader reader, Stream stream, long? offset)
    {
        if (offset is null) return null;
        stream.Position = offset.Value;
        var bytes = new List<byte>(64);
        while (bytes.Count < 512 && stream.Position < stream.Length)
        {
            var value = reader.ReadByte();
            if (value == 0) break;
            if (value is < 0x20 or > 0x7e) return null;
            bytes.Add(value);
        }
        return bytes.Count is 0 or 512 ? null : System.Text.Encoding.ASCII.GetString(bytes.ToArray());
    }

    private static T? ReadPe<T>(Stream stream, int directory, Func<BinaryReader, Stream, long, Func<uint, long?>, T?> read)
    {
        try
        {
            stream.Position = 0;
            using var reader = new BinaryReader(stream, System.Text.Encoding.ASCII, leaveOpen: true);
            if (stream.Length < 256) return default;

            stream.Position = 0x3c;
            var peOffset = reader.ReadInt32();
            if (peOffset < 0 || peOffset > stream.Length - 24) return default;
            stream.Position = peOffset;
            if (reader.ReadUInt32() != 0x00004550) return default;
            stream.Position = peOffset + 6;
            var sectionCount = reader.ReadUInt16();
            if (sectionCount is 0 or > 96) return default;
            stream.Position = peOffset + 20;
            var optionalSize = reader.ReadUInt16();
            var optionalStart = peOffset + 24L;
            if (optionalSize < 104 || optionalStart + optionalSize > stream.Length) return default;
            stream.Position = optionalStart;
            var magic = reader.ReadUInt16();
            var dataDirectoryOffset = optionalStart + (magic == 0x20b ? 112 : magic == 0x10b ? 96 : -1);
            if (dataDirectoryOffset < optionalStart || dataDirectoryOffset + (directory + 1) * 8L > optionalStart + optionalSize)
                return default;
            stream.Position = dataDirectoryOffset + directory * 8L;
            var directoryRva = reader.ReadUInt32();
            if (directoryRva == 0) return default;

            var sections = new List<(uint VirtualAddress, uint Span, uint RawPointer)>();
            var sectionStart = optionalStart + optionalSize;
            for (var i = 0; i < sectionCount; i++)
            {
                var header = sectionStart + i * 40L;
                if (header + 40 > stream.Length) return default;
                stream.Position = header + 8;
                var virtualSize = reader.ReadUInt32();
                var virtualAddress = reader.ReadUInt32();
                var rawSize = reader.ReadUInt32();
                var rawPointer = reader.ReadUInt32();
                sections.Add((virtualAddress, Math.Max(virtualSize, rawSize), rawPointer));
            }

            long? OffsetOf(uint rva)
            {
                foreach (var section in sections)
                {
                    var end = (ulong)section.VirtualAddress + section.Span;
                    if (rva < section.VirtualAddress || (ulong)rva >= end) continue;
                    var offset = (ulong)section.RawPointer + (rva - section.VirtualAddress);
                    return offset < (ulong)stream.Length ? (long)offset : null;
                }
                return null;
            }

            var at = OffsetOf(directoryRva);
            if (at is null || at.Value + 40 > stream.Length) return default;
            return read(reader, stream, at.Value, OffsetOf);
        }
        catch
        {
            return default;
        }
    }

    private static string CacheRoot => Path.Combine(PathHelper.AppDataDir, "dlss");

    internal static string? ResolveInstallRoot(string? path) => AntiCheatTree.ResolveInstallRoot(path);

    private static bool IsUnderRoot(string root, string candidate)
    {
        try
        {
            var left = Path.TrimEndingDirectorySeparator(Path.GetFullPath(root)) + Path.DirectorySeparatorChar;
            return Path.GetFullPath(candidate).StartsWith(left, StringComparison.OrdinalIgnoreCase);
        }
        catch
        {
            return false;
        }
    }

    internal static bool IsWindowsAppsPath(string path)
    {
        var hay = path.Replace('/', '\\');
        return hay.Contains("\\WindowsApps\\", StringComparison.OrdinalIgnoreCase)
               || hay.Contains("\\ModifiableWindowsApps\\", StringComparison.OrdinalIgnoreCase);
    }

    private static bool IsStoreLockedDest(string root, string dest)
    {
        if (IsWindowsAppsPath(dest)) return true;
        var xbox = dest.Replace('/', '\\').Contains("\\XboxGames\\", StringComparison.OrdinalIgnoreCase);
        return xbox && !ProbeWritableSafe(root, dest);
    }

    internal static bool IsGameRunning(
        GameEntry game,
        string? root = null,
        IReadOnlyList<string>? antiCheatNames = null,
        Func<(bool Ok, List<ProcessRow> Rows)>? readProcesses = null,
        Func<int, string?>? queryImage = null)
    {
        root ??= ResolveInstallRoot(game.Path);
        if (string.IsNullOrWhiteSpace(root)) return false;
        try
        {
            var rawPrefix = Path.TrimEndingDirectorySeparator(Path.GetFullPath(root)) + Path.DirectorySeparatorChar;
            var finalRoot = FinalPath.Of(root);
            var finalPrefix = finalRoot is null ? null : Path.TrimEndingDirectorySeparator(finalRoot) + Path.DirectorySeparatorChar;

            bool ok;
            List<ProcessRow> rows;
            if (readProcesses is not null)
                (ok, rows) = readProcesses();
            else
                ok = ProcessSnapshot.TryRead(out rows);
            if (!ok) return true;

            var expectedExes = ExpectedExecutableNames(game, root, finalRoot);
            var query = queryImage ?? ProcessHelper.QueryFullProcessImageName;
            var snapshotEntries = new List<(string Name, string? Path)>(rows.Count);
            foreach (var row in rows)
            {
                if (row.Pid <= 4) continue;
                var exe = query(row.Pid);
                if (!string.IsNullOrWhiteSpace(exe))
                {
                    var fullExe = Path.GetFullPath(exe);
                    if (fullExe.StartsWith(rawPrefix, StringComparison.OrdinalIgnoreCase))
                        return true;
                    if (finalPrefix is not null)
                    {
                        var finalExe = FinalPath.Of(fullExe) ?? fullExe;
                        if (finalExe.StartsWith(finalPrefix, StringComparison.OrdinalIgnoreCase))
                            return true;
                    }
                }
                else if (expectedExes.Count > 0 && !string.IsNullOrWhiteSpace(row.Name) &&
                         expectedExes.Any(expected => ProcessSnapshot.NameEquals(row.Name, expected)))
                {
                    return true;
                }
                if (!string.IsNullOrWhiteSpace(row.Name))
                    snapshotEntries.Add((ProcessSnapshot.StripExe(row.Name), exe));
            }

            if ((antiCheatNames is { Count: > 0 } || AntiCheatCheck.IsRiot(game)) &&
                AntiCheatCheck.GameOrAntiCheatRunning(game, antiCheatNames ?? [], () => snapshotEntries))
                return true;

            return false;
        }
        catch
        {
            return true;
        }
    }

    private static readonly HashSet<string> ExcludedLauncherExecutables = new(StringComparer.OrdinalIgnoreCase)
    {
        "steam.exe",
        "steamwebhelper.exe",
        "EpicGamesLauncher.exe",
        "EpicWebHelper.exe",
        "GalaxyClient.exe",
        "EADesktop.exe",
        "EALauncher.exe",
        "Origin.exe",
        "upc.exe",
        "UbisoftConnect.exe",
        "Battle.net.exe",
        "RiotClientServices.exe",
        "RiotClientUx.exe",
        "RiotClientUxRender.exe",
        "HYP.exe",
        "HYPHelper.exe",
        "HYPWorker.exe",
        "XboxApp.exe",
        "GamingServices.exe",
        "Playnite.DesktopApp.exe",
        "cmd.exe",
        "explorer.exe",
        "powershell.exe",
        "pwsh.exe",
    };

    private static List<string> ExpectedExecutableNames(GameEntry game, string root, string? finalRoot)
    {
        var names = new List<string>(2);
        void AddIfExe(string? raw)
        {
            if (string.IsNullOrWhiteSpace(raw)) return;
            var trimmed = raw.Trim().Trim('"');
            if (!trimmed.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) return;
            string full;
            try
            {
                full = Path.IsPathFullyQualified(trimmed)
                    ? Path.GetFullPath(trimmed)
                    : Path.GetFullPath(Path.Combine(root, trimmed));
            }
            catch
            {
                return;
            }
            var underRoot = IsUnderRoot(root, full) ||
                (finalRoot is not null && FinalPath.Of(full) is { } resolved && IsUnderRoot(finalRoot, resolved));
            if (!underRoot) return;
            var name = Path.GetFileName(full);
            if (string.IsNullOrWhiteSpace(name) || ExcludedLauncherExecutables.Contains(name)) return;
            if (!names.Contains(name, StringComparer.OrdinalIgnoreCase))
                names.Add(name);
        }
        AddIfExe(game.LaunchTarget);
        AddIfExe(game.Path);
        return names;
    }

    private static string MutationKeyFor(GameEntry game)
    {
        var root = ResolveInstallRoot(game.Path);
        return root is null
            ? "id:" + (game.Id ?? string.Empty).Trim()
            : "path:" + Path.TrimEndingDirectorySeparator(FinalPath.Of(root) ?? root);
    }

    private static MutationLease AcquireMutationGate(GameEntry game)
    {
        var key = MutationKeyFor(game);
        while (true)
        {
            var gate = MutationGates.GetOrAdd(key, static _ => new MutationGate());
            lock (gate.Lifecycle)
            {
                if (gate.Retired) continue;
                gate.Users++;
                return new MutationLease(key, gate);
            }
        }
    }

    private static IReadOnlyDictionary<string, string> ChooseOriginalBackups(string root)
    {
        var chosen = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var options = new EnumerationOptions
        {
            RecurseSubdirectories = true,
            IgnoreInaccessible = true,
            AttributesToSkip = FileAttributes.ReparsePoint,
        };
        foreach (var suffix in OriginalBackupSuffixes)
        {
            IEnumerable<string> found;
            try { found = Directory.EnumerateFiles(root, "*" + suffix, options).ToList(); }
            catch { continue; }
            foreach (var backup in found)
            {
                var dest = backup[..^suffix.Length];
                if (!IsSafeDllName(Path.GetFileName(dest))) continue;
                if (!IsSafeGamePath(root, dest) || !IsSafeGamePath(root, backup)) continue;
                if (!chosen.ContainsKey(dest) || suffix == SwapperBackupSuffix)
                    chosen[dest] = backup;
            }
        }
        return chosen;
    }

    private static bool HasOriginalBackup(string dest) =>
        File.Exists(dest + SwapperBackupSuffix) || File.Exists(dest + BackupSuffix);

    internal static bool HasFirstShippedBackup(string dest) =>
        !string.IsNullOrWhiteSpace(dest) && File.Exists(dest + SwapperBackupSuffix);

    internal bool TryCaptureFirstShipped(string root, string dest)
    {
        try
        {
            if (string.IsNullOrWhiteSpace(dest) || !File.Exists(dest) || !IsSafeGamePath(root, dest)) return false;
            EnsureFactoryBackup(root, dest, out var sha, out var size);
            if (!HasFirstShippedBackup(dest) || !SameFileBytes(dest, dest + SwapperBackupSuffix)) return false;
            if (IsSha256(sha) && size > 0)
                CurrentOriginalStore().Record(dest, sha!, size, Path.GetFileName(dest));
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static void EnsureFactoryBackup(string root, string dest, out string? sha256, out long size)
    {
        sha256 = null;
        size = 0;
        var factory = dest + SwapperBackupSuffix;
        var backup = dest + BackupSuffix;
        if (!File.Exists(factory))
        {
            if (File.Exists(backup)) SafeCopyFileAtomic(root, backup, factory, overwrite: false, out sha256, out size);
            else if (File.Exists(dest)) SafeCopyFileAtomic(root, dest, factory, overwrite: false, out sha256, out size);
        }
        if (!File.Exists(backup) && File.Exists(factory))
            SafeCopyFileAtomic(root, factory, backup, overwrite: false, out _, out _);
    }

    private static string? PreferFactory(string dest)
    {
        var factory = dest + SwapperBackupSuffix;
        if (File.Exists(factory)) return factory;
        var backup = dest + BackupSuffix;
        return File.Exists(backup) ? backup : null;
    }

    internal static void ClearSavedOriginal(string root, string dest)
    {
        SafeDeleteInGame(root, dest + BackupSuffix);
        SafeDeleteInGame(root, dest + SwapperBackupSuffix);
        SafeDeleteInGame(root, dest + WrittenSuffix);
        SafeDeleteInGame(root, dest + StaleSuffix);
    }

    internal static bool HasValidRestoreClaim(string dest)
    {
        if (!File.Exists(dest) || !HasOriginalBackup(dest) || File.Exists(dest + StaleSuffix))
            return false;
        return !File.Exists(dest + WrittenSuffix) || HasMatchingWrittenHash(dest);
    }

    private static bool HasMatchingWrittenHash(string dest)
    {
        var live = FileSha256(dest);
        var recorded = TryReadText(dest + WrittenSuffix)?.Trim();
        return !File.Exists(dest + StaleSuffix) && IsSha256(recorded) &&
               live is not null && live.Equals(recorded, StringComparison.OrdinalIgnoreCase);
    }

    internal static void InvalidateForeignWrite(string root, string dest)
    {
        var writtenPath = dest + WrittenSuffix;
        if (!File.Exists(dest) || !File.Exists(writtenPath)) return;
        if (!IsSafeGamePath(root, dest) || !IsSafeGamePath(root, writtenPath)) return;
        var live = FileSha256(dest);
        var recorded = TryReadText(writtenPath);
        if (string.IsNullOrWhiteSpace(live) || string.IsNullOrWhiteSpace(recorded)) return;
        if (live.Equals(recorded.Trim(), StringComparison.OrdinalIgnoreCase)) return;
        try
        {
            SafeWriteTextAtomic(root, dest + StaleSuffix, live);
            SafeDeleteInGame(root, writtenPath);
        }
        catch (Exception ex) { AppLog.Debug("Upscaler stale marker failed for " + dest + ": " + ex.Message); }
    }

    private static void WriteWithBackupHandle(
        string root,
        string destination,
        FileStream verifiedSource,
        long expectedSize,
        string? sha,
        byte[] previousBytes,
        string? previousMarker,
        Func<bool> runningBeforeRename)
    {
        if (!IsSha256(sha))
            throw new IOException("Exo could not verify the vendor's file.");
        var dest = Path.GetFullPath(destination);
        if (!File.Exists(dest) || !IsSafeGamePath(root, dest))
            throw new IOException(OutsideGameMessage);
        if (IsStoreLockedDest(root, dest))
            throw new UnauthorizedAccessException(StoreLockedMessage);
        ClearReadOnlySafe(root, dest);
        if (!ProbeWritableSafe(root, dest))
            throw new UnauthorizedAccessException(AccessDeniedMessageFor(dest));
        if (!HasFirstShippedBackup(dest))
            throw new InvalidOperationException(NoBackupMessage);
        if (!File.Exists(dest + BackupSuffix))
            SafeCopyFileAtomic(root, dest + SwapperBackupSuffix, dest + BackupSuffix, overwrite: false, out _, out _);
        var replaced = false;
        try
        {
            WriteStreamToDestAtomic(root, dest, verifiedSource, expectedSize, sha!, runningBeforeRename);
            replaced = true;
            SafeWriteTextAtomic(root, dest + WrittenSuffix, sha!);
            SafeDeleteInGame(root, dest + StaleSuffix);
        }
        catch
        {
            if (replaced) RollbackToPrevious(root, dest, previousBytes, previousMarker);
            throw;
        }
    }

    private static void RollbackToPrevious(string root, string dest, byte[] previousBytes, string? previousMarker)
    {
        try
        {
            SafeWriteBytesAtomic(root, dest, previousBytes, overwrite: true);
            if (previousMarker is null) SafeDeleteInGame(root, dest + WrittenSuffix);
            else SafeWriteTextAtomic(root, dest + WrittenSuffix, previousMarker);
        }
        catch (Exception ex)
        {
            AppLog.Warn("Upscaler rollback failed for " + dest + ": " + ex.GetType().Name + ": " + ex.Message);
        }
    }

    private static bool SameFileBytes(string left, string right)
    {
        try
        {
            if (new FileInfo(left).Length != new FileInfo(right).Length) return false;
            var a = FileSha256(left);
            return a is not null && a.Equals(FileSha256(right), StringComparison.Ordinal);
        }
        catch
        {
            return false;
        }
    }

    private static IEnumerable<string> FindSidecars(string root)
    {
        try
        {
            return Directory.EnumerateFiles(root, SidecarName, new EnumerationOptions
                {
                    RecurseSubdirectories = true,
                    IgnoreInaccessible = true,
                    AttributesToSkip = FileAttributes.ReparsePoint,
                })
                .Where(path => IsSafeGamePath(root, path))
                .ToList();
        }
        catch
        {
            return [];
        }
    }

    private static UpscaleSidecar? ReadSidecar(string path)
    {
        try
        {
            if (!File.Exists(path)) return null;
            return JsonSerializer.Deserialize<UpscaleSidecar>(
                File.ReadAllText(path),
                new JsonSerializerOptions { PropertyNameCaseInsensitive = true });
        }
        catch
        {
            return null;
        }
    }

    private static bool IsSha256(string? value) =>
        value is { Length: 64 } && value.All(Uri.IsHexDigit);

    private static string? TryReadText(string path)
    {
        try { return File.Exists(path) ? File.ReadAllText(path) : null; }
        catch { return null; }
    }

    internal static string FailMessage(Exception ex, string? path = null, bool? gameRunning = null)
    {
        if (ex is GameRunningException)
            return GameRunningMessage;
        if (IsSharingViolation(ex))
            return gameRunning is true ? GameRunningMessage : "Could not change this file.";
        if (ex is UnauthorizedAccessException || IsAccessDenied(ex))
            return ex.Message == StoreLockedMessage ? StoreLockedMessage : AccessDeniedMessageFor(path);
        if (ex.Message is StoreLockedMessage or PermissionDeniedMessage or GameRunningMessage or NoBackupMessage or
            NoOriginalMessage or GameUpdatedMessage or OutsideGameMessage or UnownedCompanionMessage or
            UntrustedReplacementMessage or ElevatedWritableMessage or CorruptedBackupMessage or LinkedFailMessage)
            return ex.Message;
        return "Could not change this file.";
    }

    private static bool IsSharingViolation(Exception ex)
    {
        for (var cur = ex; cur is not null; cur = cur.InnerException)
        {
            if (cur is IOException io && (io.HResult & 0xFFFF) is 32) return true;
            if (cur.Message.Contains("being used by another process", StringComparison.OrdinalIgnoreCase)) return true;
        }
        return false;
    }

    private static bool IsAccessDenied(Exception ex)
    {
        for (var cur = ex; cur is not null; cur = cur.InnerException)
        {
            if (cur is UnauthorizedAccessException) return true;
            if (cur is IOException io && (io.HResult & 0xFFFF) == 5) return true;
        }
        return false;
    }

    private static void TryDelete(string path)
    {
        try { if (File.Exists(path)) DeletionGate.DeleteFile(path); }
        catch { }
    }
}