using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

internal sealed record SnapshotRunEntry(string KeyPath, string ValueName, string Command, bool Machine);

internal sealed record PreUninstallSnapshot(
    string ProgramId,
    string DisplayName,
    string BareName,
    string? Publisher,
    string? InstallLocation,
    string? ProductCode,
    string? RegistryKey,
    bool Store,
    string? StoreFamilyPrefix,
    string? HomeHeld,
    IReadOnlyList<string> Executables,
    IReadOnlyList<string> CandidateNames,
    IReadOnlyList<string> SnapshotShortcuts,
    IReadOnlyList<SnapshotRunEntry> SnapshotRunEntries,
    IReadOnlyList<string> SnapshotDataDirs,
    IReadOnlyList<string> KeepPaths,
    IReadOnlyList<string> SiblingNames,
    DateTime CapturedAtUtc)
{
    private static readonly HashSet<string> GenericFolderWords = new(StringComparer.OrdinalIgnoreCase)
    {
        "Application", "App", "Apps", "bin", "Program", "Current", "Client", "Launcher", "x64", "x86",
    };

    internal static PreUninstallSnapshot Capture(
        InstalledProgram program,
        IReadOnlyList<InstalledProgram> allPrograms,
        IReadOnlyList<string> gameFolders,
        LeftoverScan scan,
        IReadOnlyList<string>? extraKeep = null,
        DateTime? nowUtc = null,
        Func<string, bool>? isOwnLocation = null)
    {
        var ownCheck = isOwnLocation ?? (scan.IsTest ? (path => scan.Homes([path]).Count > 0) : InstalledPrograms.Own);
        var home = program.Store || program.Location is null || !ownCheck(program.Location)
            ? null
            : Path.TrimEndingDirectorySeparator(Path.GetFullPath(program.Location));

        var exes = CaptureExecutables(home);
        var bareName = WebHostBridge.BareName(program.Name);
        var candidateNames = AppsOrphans.CandidateNamesFor(home, program.Name);

        var otherPrograms = allPrograms
            .Where(other => !string.Equals(other.Id, program.Id, StringComparison.OrdinalIgnoreCase))
            .ToList();

        var keep = new List<string>();
        foreach (var other in otherPrograms)
            if (!other.Store && !string.IsNullOrWhiteSpace(other.Location))
                keep.Add(other.Location!);
        keep.AddRange(gameFolders);
        if (extraKeep is not null) keep.AddRange(extraKeep);

        var siblingNames = CollectSiblingNames(otherPrograms);

        var homes = home is null ? [] : scan.Homes([home]);
        var theirs = scan.Homes(keep);
        var shortcuts = homes.Count > 0 ? scan.CaptureShortcutsPointingInto(homes, theirs) : [];
        var runEntries = homes.Count > 0 ? scan.CaptureRunEntriesPointingInto(homes, theirs) : [];
        var dataDirs = scan.CaptureCandidateDataDirs(candidateNames, program.Publisher, keep, siblingNames);

        return new PreUninstallSnapshot(
            ProgramId: program.Id,
            DisplayName: program.Name,
            BareName: bareName,
            Publisher: program.Publisher,
            InstallLocation: home,
            ProductCode: program.ProductCode,
            RegistryKey: program.Key,
            Store: program.Store,
            StoreFamilyPrefix: program.Store && program.Id.StartsWith("store:", StringComparison.Ordinal) ? program.Id[6..] + '_' : null,
            HomeHeld: program.Care == InstalledPrograms.Cares.Store ? AppsOrphans.StoreHome : null,
            Executables: exes,
            CandidateNames: candidateNames,
            SnapshotShortcuts: shortcuts,
            SnapshotRunEntries: runEntries,
            SnapshotDataDirs: dataDirs,
            KeepPaths: keep.Distinct(StringComparer.OrdinalIgnoreCase).ToList(),
            SiblingNames: siblingNames.Order(StringComparer.OrdinalIgnoreCase).ToList(),
            CapturedAtUtc: nowUtc ?? DateTime.UtcNow);
    }

    internal Trail ToTrail() => new(DisplayName)
    {
        Homes = InstallLocation is null ? [] : [InstallLocation],
        Names = CandidateNames,
        Exes = Executables,
        Ids = StoreFamilyPrefix is null ? [] : [StoreFamilyPrefix],
        Entries = !Store && RegistryKey is not null ? [RegistryKey] : [],
        DisplayNames = Store ? [] : [DisplayName],
        Publisher = Publisher,
        ProductCode = ProductCode,
        HomeHeld = HomeHeld,
        Keep = KeepPaths,
        SiblingNames = SiblingNames,
        PreShortcuts = SnapshotShortcuts,
        PreRunEntries = SnapshotRunEntries,
        PreDataDirs = SnapshotDataDirs,
    };

    internal static HashSet<string> CollectSiblingNames(IEnumerable<InstalledProgram> otherPrograms)
    {
        var siblings = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var other in otherPrograms)
        {
            var otherName = other.Name.Trim();
            if (otherName.Length > 0)
                siblings.Add(otherName);
            var otherBare = WebHostBridge.BareName(otherName);
            if (otherBare.Length > 0)
                siblings.Add(otherBare);
            if (!other.Store && !string.IsNullOrWhiteSpace(other.Location))
            {
                var folder = Path.GetFileName(other.Location.TrimEnd('\\', '/'));
                if (!string.IsNullOrWhiteSpace(folder) && !GenericFolderWords.Contains(folder))
                    siblings.Add(folder);
            }
        }
        return siblings;
    }

    private static List<string> CaptureExecutables(string? home)
    {
        if (home is null || !Directory.Exists(home)) return [];
        try
        {
            if ((File.GetAttributes(home) & FileAttributes.ReparsePoint) != 0) return [];
            return Directory.EnumerateFiles(home, "*.exe", new EnumerationOptions
                {
                    RecurseSubdirectories = true,
                    MaxRecursionDepth = 2,
                    IgnoreInaccessible = true,
                    AttributesToSkip = FileAttributes.ReparsePoint,
                })
                .Select(Path.GetFileName)
                .OfType<string>()
                .Where(exe => !exe.StartsWith("unins", StringComparison.OrdinalIgnoreCase)
                    && !exe.Equals("Uninstall.exe", StringComparison.OrdinalIgnoreCase))
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .Take(60)
                .ToList();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return [];
        }
    }
}
