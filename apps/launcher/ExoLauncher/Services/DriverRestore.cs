namespace ExoLauncher.Services;

internal static class DriverRestore
{
    internal sealed record Kept(string Version, string Package);

    internal static IReadOnlyList<string> Prune(IReadOnlyList<string> folders, string keep, bool keepOne)
    {
        var others = folders
            .Where(name => !string.Equals(name, keep, StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(name => name, Comparer<string>.Create(VersionNumber.Compare))
            .ToList();
        return [.. keepOne ? others.Skip(1) : others];
    }

    internal static IReadOnlyList<string> Others(string root, string keepFolder, bool keepOne)
    {
        try
        {
            if (!Directory.Exists(root)) return [];
            var names = Directory.EnumerateDirectories(root).Select(Path.GetFileName).OfType<string>().ToList();
            return [.. Prune(names, Path.GetFileName(keepFolder) ?? "", keepOne).Select(name => Path.Combine(root, name))];
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return [];
        }
    }

    internal static string? PreviousVersion(IReadOnlyList<string> folders, string? installed) =>
        folders
            .Where(name => VersionNumber.Parse(name) is not null && (installed is null || VersionNumber.Compare(name, installed) < 0))
            .OrderByDescending(name => name, Comparer<string>.Create(VersionNumber.Compare))
            .FirstOrDefault();

    internal static Kept? Previous(string root, string? installed) => Previous(root, installed, ".exe");

    internal static Kept? Previous(string root, string? installed, string extension)
    {
        try
        {
            if (!Directory.Exists(root)) return null;
            var names = Directory.EnumerateDirectories(root).Select(Path.GetFileName).OfType<string>().ToList();
            if (PreviousVersion(names, installed) is not { } version) return null;
            var package = Directory.EnumerateFiles(Path.Combine(root, version))
                .Where(file => file.EndsWith(extension, StringComparison.OrdinalIgnoreCase))
                .OrderBy(file => file, StringComparer.OrdinalIgnoreCase)
                .FirstOrDefault();
            return package is null ? null : new Kept(version, package);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }
}
