namespace ExoLauncher.Helpers;

public static class PathHelper
{
    public static string AppDirectory =>
        AppContext.BaseDirectory.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);

    /// <summary>
    /// Redirects all app state (settings, covers, logs, library cache).
    /// Tests must set this: they share this process-wide path otherwise, and a
    /// test run would overwrite the real user's settings.json — which silently
    /// erased pins, favorites, and the onboarding flag.
    /// </summary>
    public const string DataDirOverrideVariable = "EXO_LAUNCHER_DATA_DIR";

    private static readonly string DefaultAppDataDir = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "ExoLauncher");
    private static int _defaultAppDataEnsured;
    private static readonly string DefaultGamesRoot = Path.Combine(DefaultAppDataDir, "Games");
    private static int _defaultGamesRootEnsured;
    private static readonly string DefaultLogsDir = Path.Combine(DefaultAppDataDir, "logs");
    private static int _defaultLogsDirEnsured;

    public static string AppDataDir
    {
        get
        {
            var overridden = Environment.GetEnvironmentVariable(DataDirOverrideVariable);
            if (string.IsNullOrWhiteSpace(overridden))
            {
                if (Volatile.Read(ref _defaultAppDataEnsured) == 0)
                {
                    Directory.CreateDirectory(DefaultAppDataDir);
                    Volatile.Write(ref _defaultAppDataEnsured, 1);
                }
                return DefaultAppDataDir;
            }
            Directory.CreateDirectory(overridden);
            return overridden;
        }
    }

    public static string SettingsPath => Path.Combine(AppDataDir, "settings.json");

    /// <summary>Written once when onboarding finishes. Survives a lost settings.json
    /// so first-run setup can never be shown a second time.</summary>
    public static string OnboardedMarkerPath => Path.Combine(AppDataDir, ".onboarded");

    /// <summary>Auto install root when Settings has no override.</summary>
    public static string GamesRoot
    {
        get
        {
            var appData = AppDataDir;
            if (ReferenceEquals(appData, DefaultAppDataDir))
            {
                if (Volatile.Read(ref _defaultGamesRootEnsured) == 0)
                {
                    Directory.CreateDirectory(DefaultGamesRoot);
                    Volatile.Write(ref _defaultGamesRootEnsured, 1);
                }
                return DefaultGamesRoot;
            }
            var dir = Path.Combine(appData, "Games");
            Directory.CreateDirectory(dir);
            return dir;
        }
    }

    public static string LogsDir
    {
        get
        {
            var appData = AppDataDir;
            if (ReferenceEquals(appData, DefaultAppDataDir))
            {
                if (Volatile.Read(ref _defaultLogsDirEnsured) == 0)
                {
                    Directory.CreateDirectory(DefaultLogsDir);
                    Volatile.Write(ref _defaultLogsDirEnsured, 1);
                }
                return DefaultLogsDir;
            }
            var dir = Path.Combine(appData, "logs");
            Directory.CreateDirectory(dir);
            return dir;
        }
    }

    public static string LibraryCachePath => Path.Combine(AppDataDir, "library-cache.json");

    /// <summary>The quoted (or bare) executable at the start of a command or icon value ("C:\x\a.exe" /startup, C:\x\a.exe,0).</summary>
    internal static string? CommandExe(string? command)
    {
        if (string.IsNullOrWhiteSpace(command)) return null;
        var text = command.Trim();
        if (text.StartsWith('"'))
        {
            var end = text.IndexOf('"', 1);
            return end > 1 ? text[1..end] : null;
        }
        var exe = text.IndexOf(".exe", StringComparison.OrdinalIgnoreCase);
        return exe > 0 ? text[..(exe + 4)] : null;
    }

    /// <summary>
    /// True when candidatePath resolves to a location strictly inside root
    /// (root itself is false). Rejects traversal like "..\" and unrelated absolute
    /// targets. Used wherever registry or manifest data becomes a path.
    /// </summary>
    public static bool IsUnderRoot(string? candidatePath, string? root)
    {
        if (string.IsNullOrWhiteSpace(candidatePath) || string.IsNullOrWhiteSpace(root))
            return false;
        try
        {
            var fullCandidate = Path.GetFullPath(candidatePath);
            var fullRoot = Path.GetFullPath(root);
            var rootWithSeparator = fullRoot.EndsWith(Path.DirectorySeparatorChar)
                ? fullRoot
                : fullRoot + Path.DirectorySeparatorChar;
            return fullCandidate.StartsWith(rootWithSeparator, StringComparison.OrdinalIgnoreCase);
        }
        catch
        {
            return false;
        }
    }

    /// <summary>
    /// Renames an unreadable state file to <c>&lt;name&gt;.unreadable-&lt;utc&gt;</c>
    /// so its contents are kept for recovery and the next save can start fresh.
    /// False when the file could not be moved.
    /// </summary>
    internal static bool MoveAsideUnreadable(string path)
    {
        try
        {
            if (!File.Exists(path)) return true;
            File.Move(path, $"{path}.unreadable-{DateTime.UtcNow:yyyyMMddHHmmss}", overwrite: true);
            AppLog.Warn($"Moved an unreadable {Path.GetFileName(path)} aside; starting fresh.");
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"Could not move an unreadable {Path.GetFileName(path)} aside: {ex.GetType().Name}");
            return false;
        }
    }
}
