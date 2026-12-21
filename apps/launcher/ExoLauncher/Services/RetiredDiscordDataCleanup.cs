namespace ExoLauncher.Services;

internal static class RetiredDiscordDataCleanup
{
    private const string Marker = ".retired-discord-data-cleaned.dat";
    private static readonly Lock Gate = new();

    internal static void Run(string dataRoot)
    {
        lock (Gate)
        {
            try
            {
                var root = Path.TrimEndingDirectorySeparator(Path.GetFullPath(dataRoot));
                for (DirectoryInfo? parent = new(root); parent is not null; parent = parent.Parent)
                    if ((parent.Attributes & FileAttributes.ReparsePoint) != 0)
                    {
                        AppLog.Warn("Retired Discord data: skipped an unsafe data root.");
                        return;
                    }

                var marker = Path.Combine(root, Marker);
                if (File.Exists(marker)) return;

                var clean = true;
                foreach (var entry in new DirectoryInfo(root).EnumerateFileSystemInfos())
                {
                    var name = entry.Name;
                    var folder = name.Equals("discord", StringComparison.OrdinalIgnoreCase)
                        || name.Equals("voice", StringComparison.OrdinalIgnoreCase);
                    var file = name.Equals("discord-accounts.bin", StringComparison.OrdinalIgnoreCase)
                        || name.Equals("discord-client.bin", StringComparison.OrdinalIgnoreCase)
                        || (name.StartsWith("friend-link-", StringComparison.OrdinalIgnoreCase)
                            && name.EndsWith(".bin", StringComparison.OrdinalIgnoreCase));
                    if (file || folder)
                        clean &= Remove(entry, folder);
                }

                if (clean)
                {
                    using var created = new FileStream(marker, FileMode.CreateNew, FileAccess.Write, FileShare.Read);
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
            {
                AppLog.Warn($"Retired Discord data: cleanup could not finish ({ex.GetType().Name}).");
            }
        }
    }

    private static bool Remove(FileSystemInfo entry, bool folder)
    {
        try
        {
            if (ContainsReparsePoint(entry) || ((entry.Attributes & FileAttributes.Directory) != 0) != folder)
            {
                AppLog.Warn($"Retired Discord data: skipped {entry.Name} because its path or type was unsafe.");
                return false;
            }

            if (folder)
                DeletionGate.DeleteDirectory(entry.FullName, recursive: true);
            else
                DeletionGate.DeleteFile(entry.FullName);
            AppLog.Info($"Retired Discord data: removed {entry.Name}.");
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"Retired Discord data: could not remove {entry.Name} ({ex.GetType().Name}).");
            return false;
        }
    }

    private static bool ContainsReparsePoint(FileSystemInfo entry)
    {
        if ((entry.Attributes & FileAttributes.ReparsePoint) != 0) return true;
        return entry is DirectoryInfo directory
            && directory.EnumerateFileSystemInfos().Any(ContainsReparsePoint);
    }
}
