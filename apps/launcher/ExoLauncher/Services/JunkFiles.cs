using System.Runtime.InteropServices;

namespace ExoLauncher.Services;

/// <summary>
/// Files nothing needs, as PC › Needs you's Junk files counts them: temporary files a day old or more (this user's and
/// Windows'), crash dumps and error reports, Explorer's thumbnail cache (rebuilt as you browse), old shader caches (of a
/// program that's gone, or an older copy of one unused for a month: <see cref="DriveSpace"/>), Exo's own old app backups,
/// and the Recycle Bin. A file in use stays, a folder link is never followed, and a shader cache still in use is left
/// alone: games load faster with it (Exo Shaders keeps them). Windows' own folders need Exo to run as administrator;
/// without it, what can't be deleted stays. All of it also goes by itself while the PC is idle (<see cref="JunkAutoClean"/>):
/// temporary files, crash reports, the thumbnail cache and Exo's old backups each day, old shader caches and what has sat
/// in the Recycle Bin a month each week; the whole Recycle Bin only on a press.
/// </summary>
internal static partial class JunkFiles
{
    internal sealed record Found(string Id, string Name, string Detail, long Bytes, int Files);

    internal static IReadOnlyList<string> BrowserCacheFolders(string local, string roaming) =>
        JunkCleanCatalog.ResolveBrowserTargets(local, roaming).Select(target => target.TargetPath).ToList();

    internal static IReadOnlyList<string> LauncherCacheFolders(string local, string roaming, string programFilesX86, string common) =>
        JunkCleanCatalog.ResolveLauncherTargets(local, roaming, programFilesX86, common).Select(target => target.TargetPath).ToList();

    internal static IReadOnlyList<string> DeveloperCacheFolders(string local, string roaming, string userProfile, string temp) =>
        JunkCleanCatalog.ResolveDeveloperTargets(local, roaming, userProfile, temp).Select(target => target.TargetPath).ToList();

    /// <summary>How much of each kind there is now, the Recycle Bin last; kinds with nothing are left out. The kinds walk different folders, so they are counted side by side.</summary>
    internal static List<Found> Scan()
    {
        var env = JunkEnvironment.Current();
        var now = DateTime.UtcNow;
        var categories = Task.Run(() => ScanDetailed(env, now, autoMode: false));
        var backups = Task.Run(DriveSpace.ExoOld);
        var found = new List<Found>();
        JunkCategoryPreview? exoCategory = null;
        foreach (var category in categories.GetAwaiter().GetResult())
        {
            if (category.Id.Equals("exo", StringComparison.OrdinalIgnoreCase))
            {
                exoCategory = category;
                continue;
            }
            if (category.Files > 0)
                found.Add(new Found(category.Id, category.Name, category.Detail, category.Bytes, category.Files));
        }
        var kept = backups.GetAwaiter().GetResult();
        var exoBytes = kept.Bytes + (exoCategory?.Bytes ?? 0);
        var exoItems = kept.Folders + (exoCategory?.Files ?? 0);
        if (exoItems > 0)
            found.Add(new Found("exo", "Exo's old backups and stale caches", "Copies of Exo set aside by an update, stale rotated logs, and old WebView caches", exoBytes, exoItems));
        var bin = new RecycleInfo { Size = Marshal.SizeOf<RecycleInfo>() };
        if (SHQueryRecycleBinW(null, ref bin) == 0 && bin.Items > 0)
            found.Add(new Found("bin", "Recycle Bin", "What you deleted, gone for good", bin.Bytes, (int)Math.Min(bin.Items, int.MaxValue)));
        return found;
    }

    internal static List<JunkCategoryPreview> ScanDetailed(
        JunkEnvironment? env = null,
        DateTime? nowUtc = null,
        bool autoMode = false,
        DeletionGate.Policy? policy = null,
        Func<string, bool>? deletableProbe = null)
    {
        var effectiveEnv = env ?? JunkEnvironment.Current();
        var effectiveNow = nowUtc ?? DateTime.UtcNow;
        var tasks = JunkCleanCatalog.Categories.Select(category => Task.Run(() =>
        {
            var rules = JunkCleanCatalog.RulesForCategory(category.Id)
                .Where(rule => !autoMode || rule.AutoSafe)
                .Select(rule => JunkCleanCatalog.PreviewRule(rule, effectiveEnv, effectiveNow, autoMode, policy, deletableProbe))
                .ToList();
            return new JunkCategoryPreview(
                category.Id,
                category.Name,
                category.Detail,
                rules.Sum(rule => rule.Bytes),
                rules.Sum(rule => rule.Files),
                category.AutoSafe,
                rules);
        })).ToArray();
        return tasks.Select(task => task.GetAwaiter().GetResult()).ToList();
    }

    internal static JunkCleanOutcome CleanDetailed(
        string id,
        JunkEnvironment? env = null,
        DateTime? nowUtc = null,
        bool autoMode = false,
        IReadOnlyCollection<string>? runningProcesses = null,
        List<string>? failed = null,
        DeletionGate.Policy? policy = null,
        Func<string, bool>? deletableProbe = null)
    {
        lock (Cleaning)
            return CleanCategoryInternal(id, env ?? JunkEnvironment.Current(), nowUtc ?? DateTime.UtcNow, autoMode, runningProcesses, failed, policy, deletableProbe);
    }

    // A press and the automatic clean (JunkAutoClean) never delete at once.
    private static readonly Lock Cleaning = new();

    /// <summary>How many files one clean remembers as stayed, for the message that names who holds them.</summary>
    private const int MaxFailed = 100;

    /// <summary>
    /// One kind deleted: what went (bytes, files). Files in use or out of reach stay; their paths go to
    /// <paramref name="failed"/> when given (the clean's message names who holds them, the log their names).
    /// </summary>
    internal static (long Bytes, int Files) Clean(string id, List<string>? failed = null)
    {
        lock (Cleaning) return CleanNow(id, failed);
    }

    /// <summary>
    /// What has sat in this user's Recycle Bin, on every fixed drive, longer than <paramref name="age"/> deleted for good,
    /// as Windows' Storage Sense does: each item's $I record says when it went in, and the item ($R) goes with its record.
    /// </summary>
    internal static (long Bytes, int Files) CleanOldBin(TimeSpan age)
    {
        lock (Cleaning) return OldBin(age, DateTime.UtcNow);
    }

    private static (long Bytes, int Files) OldBin(TimeSpan age, DateTime now)
    {
        using var identity = System.Security.Principal.WindowsIdentity.GetCurrent();
        if (identity.User?.Value is not { } sid) return (0, 0);
        long bytes = 0;
        var files = 0;
        foreach (var drive in DriveInfo.GetDrives().Where(drive => drive.DriveType == DriveType.Fixed && drive.IsReady))
        {
            var bin = Path.Combine(drive.RootDirectory.FullName, "$Recycle.Bin", sid);
            List<string> records;
            try { records = Directory.Exists(bin) ? [.. Directory.EnumerateFiles(bin, "$I*")] : []; }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { continue; }
            foreach (var record in records)
            {
                try
                {
                    if (DeletedAt(File.ReadAllBytes(record)) is not { } at || now - at < age) continue;
                    var item = Path.Combine(bin, "$R" + Path.GetFileName(record)[2..]);
                    long size = 0;
                    if (Directory.Exists(item))
                    {
                        size = new DirectoryInfo(item).EnumerateFiles("*", new EnumerationOptions { RecurseSubdirectories = true, IgnoreInaccessible = true, AttributesToSkip = FileAttributes.ReparsePoint })
                            .Sum(file => file.Length);
                        if (!DeletionGate.Clean(item, null, out _)) continue;
                    }
                    else if (File.Exists(item))
                    {
                        size = new FileInfo(item).Length;
                        if (!DeletionGate.Clean(item, null, out _)) continue;
                    }
                    if (!DeletionGate.Clean(record, null, out _)) continue;
                    bytes += size;
                    files++;
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
            }
        }
        return (bytes, files);
    }

    /// <summary>When an item went into the Recycle Bin: its $I record holds its version (1 or 2), its size, then that time (a FILETIME, UTC).</summary>
    internal static DateTime? DeletedAt(byte[] record)
    {
        if (record.Length < 24 || BitConverter.ToInt64(record, 0) is not (1 or 2)) return null;
        var time = BitConverter.ToInt64(record, 16);
        return time > 0 && time < DateTime.MaxValue.ToFileTimeUtc() ? DateTime.FromFileTimeUtc(time) : null;
    }

    internal static (long Bytes, int Folders) CleanExoOldFolders(Func<string, bool> which)
    {
        lock (Cleaning) return DriveSpace.CleanExoOld(which);
    }

    /// <summary>Exo's old backups that <paramref name="which"/> picks deleted (the automatic clean's: <see cref="JunkAutoClean.BackupOld"/>).</summary>
    internal static (long Bytes, int Files) CleanExoBackups(Func<string, bool> which)
    {
        lock (Cleaning)
        {
            var (bytes, folders) = DriveSpace.CleanExoOld(which);
            var stale = CleanCategoryInternal("exo", JunkEnvironment.Current(), DateTime.UtcNow, autoMode: true, runningProcesses: null, failed: null, policy: null, deletableProbe: null);
            return (bytes + stale.BytesReclaimed, folders + stale.FilesDeleted);
        }
    }

    private static (long Bytes, int Files) CleanNow(string id, List<string>? failed)
    {
        if (id == "bin")
        {
            var bin = new RecycleInfo { Size = Marshal.SizeOf<RecycleInfo>() };
            SHQueryRecycleBinW(null, ref bin);
            // No confirmation, progress or sound of Windows' own: Exo asked first.
            return DeletionNative.EmptyRecycleBin() ? (bin.Bytes, (int)Math.Min(bin.Items, int.MaxValue)) : (0, 0);
        }
        if (id == "exo")
        {
            var (backupBytes, backupFolders) = DriveSpace.CleanExoOld(failed: failed);
            var stale = CleanCategoryInternal("exo", JunkEnvironment.Current(), DateTime.UtcNow, autoMode: false, runningProcesses: null, failed: failed, policy: null, deletableProbe: null);
            return (backupBytes + stale.BytesReclaimed, backupFolders + stale.FilesDeleted);
        }
        var outcome = CleanCategoryInternal(id, JunkEnvironment.Current(), DateTime.UtcNow, autoMode: false, runningProcesses: null, failed: failed, policy: null, deletableProbe: null);
        return (outcome.BytesReclaimed, outcome.FilesDeleted);
    }

    private static JunkCleanOutcome CleanCategoryInternal(
        string id,
        JunkEnvironment env,
        DateTime nowUtc,
        bool autoMode,
        IReadOnlyCollection<string>? runningProcesses,
        List<string>? failed,
        DeletionGate.Policy? policy,
        Func<string, bool>? deletableProbe)
    {
        var rules = JunkCleanCatalog.RulesForCategory(id).Where(rule => !autoMode || rule.AutoSafe).ToList();
        if (rules.Count == 0)
            return new(id, 0, 0, 0, 0, 0, 0, []);

        var results = new List<JunkRuleCleanResult>(rules.Count);
        foreach (var rule in rules)
            results.Add(JunkCleanCatalog.CleanRule(rule, env, nowUtc, autoMode, runningProcesses, failed, MaxFailed, policy, deletableProbe));

        return new(
            id,
            results.Sum(item => item.BytesReclaimed),
            results.Sum(item => item.FilesDeleted),
            results.Sum(item => item.FilesSkippedLocked),
            results.Sum(item => item.FilesSkippedProtected),
            results.Sum(item => item.FilesSkippedReparse),
            results.Sum(item => item.FilesSkippedRecent),
            results);
    }

    internal static IEnumerable<string> UpdateCacheFolders(string windir, string common) =>
    [
        Path.Combine(windir, @"SoftwareDistribution\Download"),
        Path.Combine(windir, @"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"),
        Path.Combine(common, @"Microsoft\Windows\DeliveryOptimization\Cache"),
    ];

    internal static IEnumerable<FileInfo> ExtraCrashFiles(string windir)
    {
        var minidumpDir = Path.Combine(windir, "Minidump");
        if (Directory.Exists(minidumpDir) && JunkCleanCatalog.IsContainedWithinRoot(windir, minidumpDir))
        {
            List<FileInfo> dumps = [];
            try
            {
                dumps = [.. new DirectoryInfo(minidumpDir).EnumerateFiles("*.dmp", new EnumerationOptions { IgnoreInaccessible = true, AttributesToSkip = FileAttributes.ReparsePoint | FileAttributes.System })];
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
            foreach (var dump in dumps) yield return dump;
        }
        var memoryDmp = Path.Combine(windir, "MEMORY.DMP");
        FileInfo? kernelDump = null;
        try
        {
            if (File.Exists(memoryDmp) && JunkCleanCatalog.IsContainedWithinRoot(windir, memoryDmp))
                kernelDump = new FileInfo(memoryDmp);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        if (kernelDump is not null) yield return kernelDump;
    }

    [StructLayout(LayoutKind.Sequential, Pack = 8)]
    private struct RecycleInfo
    {
        public int Size;
        public long Bytes;
        public long Items;
    }

    [LibraryImport("shell32.dll", StringMarshalling = StringMarshalling.Utf16)]
    private static partial int SHQueryRecycleBinW(string? root, ref RecycleInfo info);
}
