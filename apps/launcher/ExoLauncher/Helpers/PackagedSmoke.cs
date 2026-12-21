namespace ExoLauncher.Helpers;

internal static class PackagedSmoke
{
    internal static bool Enabled { get; private set; }
    internal static string InstanceKey { get; private set; } = "ExoLauncher.Main";

    internal static string ResolveInstanceKey(string[] args, bool isDisposable, string appDataDir)
    {
        if (args.Contains("--smoke-test", StringComparer.Ordinal))
        {
            var root = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
            if (string.IsNullOrWhiteSpace(root) || !PathHelper.IsUnderRoot(root, Path.GetTempPath()) ||
                !Path.GetFileName(Path.TrimEndingDirectorySeparator(root)).StartsWith("exo-packaged-smoke-", StringComparison.Ordinal) ||
                !File.Exists(Path.Combine(root, ".exo-smoke-owner")))
                throw new InvalidOperationException("Packaged smoke requires an owned disposable test directory.");
            return "ExoLauncher.Smoke." + Path.GetFileName(Path.TrimEndingDirectorySeparator(root));
        }
        if (isDisposable)
        {
            var dir = Path.TrimEndingDirectorySeparator(appDataDir);
            return "ExoLauncher.Dev." + Path.GetFileName(dir);
        }
        return "ExoLauncher.Main";
    }

    internal static void Configure(string[] args)
    {
        Enabled = args.Contains("--smoke-test", StringComparer.Ordinal);
        InstanceKey = ResolveInstanceKey(args, HostMode.IsDisposable, PathHelper.AppDataDir);
    }
}
