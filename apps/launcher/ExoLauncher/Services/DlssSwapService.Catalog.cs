namespace ExoLauncher.Services;

public sealed partial class DlssSwapService
{
    private static readonly Lock CatalogGate = new();
    private static IReadOnlyList<PinnedFile>? _allReleases;

    internal static IReadOnlyList<PinnedFile> AllReleases
    {
        get
        {
            lock (CatalogGate)
            {
                return _allReleases ??= PinnedFiles
                    .GroupBy(file => file.FileName, StringComparer.OrdinalIgnoreCase)
                    .SelectMany(group => group.OrderByDescending(ReleaseOrder))
                    .ToList();
            }
        }
    }

    private IReadOnlyList<PinnedFile> EffectiveReleases => ReleaseCatalogOverride ?? AllReleases;

    private static Version ReleaseOrder(PinnedFile file) =>
        (file.Vendor == "AMD" ? TryParseVersion(file.Display) : null) ?? TryParseVersion(file.Version) ?? new Version(0, 0);

    internal static string? KnownSha(PinnedFile file) => file.Sha256.Length > 0 ? file.Sha256 : null;
}