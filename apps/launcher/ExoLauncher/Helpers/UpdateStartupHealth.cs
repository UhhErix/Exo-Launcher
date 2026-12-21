using System.Security.Cryptography;
using System.Text.Json;

namespace ExoLauncher.Helpers;

/// <summary>
/// One startup receipt for the installer that is currently retaining our previous payload (Complete-ExoUpdate.ps1 / exo-installer).
/// Written only when the UI sends a launch-bound <c>shell.startupHealthy</c> acknowledgement after receiving <c>shell.bootstrap</c>,
/// receiving a valid local <c>app.updateControlsProbe</c> reply, and presenting a post-bootstrap interactive shell frame.
/// Host-side flags and heartbeats alone never certify startup health.
/// </summary>
internal static class UpdateStartupHealth
{
    internal const string NonceVariable = "EXO_UPDATE_HEALTH_NONCE";
    private static string? _promotion;
    internal static bool Requested => _promotion is not null || IsNonce(Environment.GetEnvironmentVariable(NonceVariable));

    internal static string? ReadPrimaryPromotion()
    {
        _promotion = null;
        if (Environment.GetEnvironmentVariable(NonceVariable) is not null) return null;
        try
        {
            var app = Path.TrimEndingDirectorySeparator(Path.GetFullPath(AppContext.BaseDirectory));
            var root = Path.GetDirectoryName(app);
            if (root is null || !Path.GetFileName(app).Equals("app", StringComparison.OrdinalIgnoreCase)) return null;
            if (Environment.ProcessPath is not { } processPath) return null;
            var executable = Path.GetFullPath(processPath);
            if (!executable.Equals(Path.Combine(app, "ExoLauncher.exe"), StringComparison.OrdinalIgnoreCase)) return null;
            var path = new FileInfo(Path.Combine(root, "update-pending.json"));
            if (!path.Exists || path.Length > 4096 ||
                new[] { path.FullName, root, app, executable }.Any(p => (File.GetAttributes(p) & FileAttributes.ReparsePoint) != 0)) return null;
            using var pending = JsonDocument.Parse(File.ReadAllText(path.FullName));
            var record = pending.RootElement;
            var nonce = record.GetProperty("nonce").GetString();
            if (!IsNonce(nonce) || nonce!.Any(char.IsAsciiLetterUpper) || record.GetProperty("schema").GetInt32() != 1 ||
                !Path.GetFullPath(record.GetProperty("executable").GetString()!).Equals(executable, StringComparison.OrdinalIgnoreCase) ||
                Services.AppUpdateService.Normalize(record.GetProperty("version").GetString()!) !=
                    Services.AppUpdateService.Normalize(Services.AppServices.RunningVersion) ||
                !record.GetProperty("createdUtc").TryGetDateTimeOffset(out var created)) return null;
            var age = DateTimeOffset.UtcNow - created;
            if (age >= TimeSpan.Zero && age <= TimeSpan.FromMinutes(5)) _promotion = nonce;
        }
        catch (Exception ex)
        {
            AppLog.Warn("Pending startup promotion could not be read: " + ex.GetType().Name);
        }
        return _promotion;
    }
    private static int _reported;
    private static int _retryGeneration;

    private static int _bootstrapServed;
    private static int _shellBootstrapped;
    private static int _interactiveFrame;
    private static int _updateControlsProbed;
    private static long _lastFrameTicks;
    private static long _bootstrappedAtFrame = -1;
    private static string _launchToken = NewLaunchToken();

    internal static string LaunchToken => Volatile.Read(ref _launchToken);

    internal static string? LedgerRootOverride;
    internal static (string Root, string Executable)? ReceiptTargetOverride;

    private static string NewLaunchToken() => Convert.ToHexString(RandomNumberGenerator.GetBytes(16)).ToLowerInvariant();

    /// <summary>Records that <c>shell.bootstrap</c> was served by this host session without yet claiming the UI applied it.</summary>
    internal static void BootstrapServed() => Interlocked.Exchange(ref _bootstrapServed, 1);

    internal static void ShellBootstrapped()
    {
        Interlocked.Exchange(ref _bootstrapServed, 1);
        Interlocked.CompareExchange(ref _bootstrappedAtFrame, Interlocked.Read(ref _lastFrameTicks), -1);
        Interlocked.Exchange(ref _shellBootstrapped, 1);
    }

    internal static void FramePresented(long frames)
    {
        if (frames <= 0) return;
        Interlocked.Exchange(ref _lastFrameTicks, frames);
        var at = Interlocked.Read(ref _bootstrappedAtFrame);
        if (at >= 0 && frames > at) Interlocked.Exchange(ref _interactiveFrame, 1);
    }

    internal static void UpdateControlsProbed() => Interlocked.Exchange(ref _updateControlsProbed, 1);

    internal static (bool Bootstrapped, bool FramePresented, bool UpdateControls) Facts =>
        (Volatile.Read(ref _shellBootstrapped) == 1, Volatile.Read(ref _interactiveFrame) == 1, Volatile.Read(ref _updateControlsProbed) == 1);

    internal static bool ReadyToCertify { get { var (b, f, u) = Facts; return b && f && u; } }

    internal static bool ReceiptAttempted => Volatile.Read(ref _reported) == 1;

    private static int _ledgerRecorded;

    private static bool Certify(string version)
    {
        if (!ReadyToCertify) return false;
        RecordHealthyLaunch(version);
        TryWriteReceipt(version);
        return true;
    }

    private static void RecordHealthyLaunch(string version)
    {
        if (HostMode.IsDisposable && LedgerRootOverride is null) return;
        if (Interlocked.Exchange(ref _ledgerRecorded, 1) == 1) return;
        var root = LedgerRootOverride ?? Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(AppContext.BaseDirectory));
        if (root is null) return;
        _ = Task.Run(() => UpdateHealthLedger.RecordHealthyLaunch(root, version));
    }

    internal static void ResetSession()
    {
        Interlocked.Exchange(ref _bootstrapServed, 0);
        Interlocked.Exchange(ref _shellBootstrapped, 0);
        Interlocked.Exchange(ref _updateControlsProbed, 0);
        Interlocked.Exchange(ref _bootstrappedAtFrame, -1);
        Interlocked.Exchange(ref _interactiveFrame, 0);
        Volatile.Write(ref _launchToken, NewLaunchToken());
    }

    internal static void ResetForTests()
    {
        Interlocked.Increment(ref _retryGeneration);
        _promotion = null;
        Interlocked.Exchange(ref _bootstrapServed, 0);
        Interlocked.Exchange(ref _shellBootstrapped, 0);
        Interlocked.Exchange(ref _updateControlsProbed, 0);
        Interlocked.Exchange(ref _lastFrameTicks, 0);
        Interlocked.Exchange(ref _bootstrappedAtFrame, -1);
        Interlocked.Exchange(ref _interactiveFrame, 0);
        Interlocked.Exchange(ref _reported, 0);
        Interlocked.Exchange(ref _ledgerRecorded, 0);
        Volatile.Write(ref _launchToken, NewLaunchToken());
        LedgerRootOverride = null;
        ReceiptTargetOverride = null;
    }

    internal static void UiReady(string version)
    {
        _ = version;
        StartupGate.SignalUiReady();
        if (Volatile.Read(ref _bootstrapServed) == 1)
            ShellBootstrapped();
    }

    internal static bool UiCertifiedHealthy(string version, string? launchToken, long frames, long? bootstrappedFrames)
    {
        StartupGate.SignalUiReady();
        if (Volatile.Read(ref _bootstrapServed) != 1 || Volatile.Read(ref _updateControlsProbed) != 1)
            return false;
        if (string.IsNullOrEmpty(launchToken) || !string.Equals(launchToken, LaunchToken, StringComparison.Ordinal))
            return false;
        if (frames <= 0)
            return false;
        if (bootstrappedFrames is not { } baseline || baseline < 0 || frames <= baseline)
            return false;

        ShellBootstrapped();
        Interlocked.Exchange(ref _lastFrameTicks, frames);
        Interlocked.Exchange(ref _interactiveFrame, 1);
        return Certify(version);
    }

    private static void TryWriteReceipt(string version)
    {
        if (!Requested || !ReadyToCertify) return;
        if (Interlocked.Exchange(ref _reported, 1) == 1) return;
        var generation = Volatile.Read(ref _retryGeneration);
        _ = Task.Run(async () =>
        {
            for (var attempt = 0; attempt < 10; attempt++)
            {
                if (Volatile.Read(ref _retryGeneration) != generation) return;
                if (MarkHealthy(version)) return;
                await Task.Delay(1000).ConfigureAwait(false);
            }
        });
    }

    internal static bool MarkHealthy(string version)
    {
        var target = ReceiptTargetOverride;
        var root = target?.Root ??
            Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(AppContext.BaseDirectory));
        var executable = target?.Executable ?? Environment.ProcessPath;
        var nonce = _promotion ?? Environment.GetEnvironmentVariable(NonceVariable);
        if (root is null || executable is not { } exePath || !IsNonce(nonce)) return false;
        var written = TryWrite(root, exePath, nonce!, version, Environment.ProcessId);
        if (written)
        {
            _promotion = null;
            Environment.SetEnvironmentVariable(NonceVariable, null);
        }
        return written;
    }

    internal static bool TryWrite(string root, string executable, string nonce, string version, int processId)
    {
        try
        {
            if (!IsNonce(nonce)) return false;
            root = Path.TrimEndingDirectorySeparator(Path.GetFullPath(root));
            var app = Path.Combine(root, "app");
            var fullExecutable = Path.GetFullPath(executable);
            if (!fullExecutable.Equals(Path.Combine(app, "ExoLauncher.exe"), StringComparison.OrdinalIgnoreCase)) return false;
            foreach (var path in new[] { root, app, executable })
                if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0) return false;
            var pendingPath = Path.Combine(root, "update-pending.json");
            if (!File.Exists(pendingPath) || new FileInfo(pendingPath).Length > 4096 ||
                (File.GetAttributes(pendingPath) & FileAttributes.ReparsePoint) != 0) return false;
            using var pending = JsonDocument.Parse(File.ReadAllText(pendingPath));
            var record = pending.RootElement;
            if (record.GetProperty("nonce").GetString() != nonce || record.GetProperty("schema").GetInt32() != 1 ||
                record.GetProperty("version").GetString() is not { } asked ||
                Services.AppUpdateService.Normalize(asked) != Services.AppUpdateService.Normalize(version) ||
                !Path.GetFullPath(record.GetProperty("executable").GetString()!).Equals(fullExecutable, StringComparison.OrdinalIgnoreCase) ||
                !record.GetProperty("createdUtc").TryGetDateTimeOffset(out var created)) return false;
            var age = DateTimeOffset.UtcNow - created;
            if (age < TimeSpan.Zero || age > TimeSpan.FromMinutes(5)) return false;
            var receipt = Path.Combine(root, "update-health-" + nonce + ".json");
            AtomicFile.WriteJson(receipt, new { schema = 1, nonce, version = asked, processId, executable, healthy = true });
            return true;
        }
        catch (Exception ex)
        {
            AppLog.Warn("Update startup receipt was not written: " + ex.GetType().Name);
            return false;
        }
    }

    private static bool IsNonce(string? value) => value is { Length: 32 } && value.All(Uri.IsHexDigit);
}
