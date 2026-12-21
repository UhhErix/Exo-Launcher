using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Ui;
using Microsoft.UI.Dispatching;

namespace ExoLauncher.Services;

/// <summary>
/// Interactive GOG OAuth handoff. gogdl does not open a login page itself: the
/// host must capture GOG's authorization-code redirect and pass that code back
/// to gogdl with a persistent auth-config path.
/// </summary>
public sealed class GogAuthService : IDisposable
{
    private const string LogName = "GOG sign-in";
    private static readonly TimeSpan LoginTimeout = TimeSpan.FromMinutes(9);
    private static readonly TimeSpan ExchangeTimeout = TimeSpan.FromSeconds(45);

    private readonly SemaphoreSlim _sessionLock = new(1, 1);
    private readonly StoreAuthWindowSession _window = new(LogName);

    public static string AuthConfigPath =>
        Path.Combine(PathHelper.AppDataDir, "gogdl", "credentials.json");

    public static string EffectiveAuthConfigPath => FindExistingAuthConfigPath() ?? AuthConfigPath;

    private static string WebViewUserData =>
        Path.Combine(PathHelper.AppDataDir, "gog-webview");

    /// <summary>Written when Exo signs out of GOG, so Heroic's sign-in is not picked up until Exo signs in again.</summary>
    private static string SignedOutMarkerPath =>
        Path.Combine(PathHelper.AppDataDir, "gogdl", "signed-out");

    internal static void MarkSignedOut()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(SignedOutMarkerPath)!);
        File.WriteAllText(SignedOutMarkerPath, "");
    }

    public static string? FindExistingAuthConfigPath()
    {
        var signedOut = File.Exists(SignedOutMarkerPath);
        var user = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var roaming = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
        var candidates = new[]
        {
            AuthConfigPath,
            Path.Combine(roaming, "heroic", "gog_store", "auth.json"),
            Path.Combine(user, ".config", "heroic", "gog_store", "auth.json"),
            Path.Combine(user, ".config", "heroic", "gog_store", "credentials.json"),
            Path.Combine(user, ".config", "gogdl", "credentials.json"),
        };
        foreach (var candidate in candidates.Distinct(StringComparer.OrdinalIgnoreCase))
        {
            if (signedOut && !string.Equals(candidate, AuthConfigPath, StringComparison.OrdinalIgnoreCase)) continue;
            try
            {
                if (File.Exists(candidate) &&
                    GogdlCli.HasAuthenticatedCredentials(File.ReadAllText(candidate)))
                    return candidate;
            }
            catch { /* try the next known location */ }
        }
        return null;
    }

    public void AttachDispatcher(DispatcherQueue queue) => _window.AttachDispatcher(queue);

    public async Task<AuthResult> SignInAsync(string gogdlPath, CancellationToken ct = default)
    {
        await _sessionLock.WaitAsync(ct).ConfigureAwait(true);
        try
        {
            if (_window.IsDisposed) throw new ObjectDisposedException(nameof(GogAuthService));
            if (string.IsNullOrWhiteSpace(gogdlPath) || !File.Exists(gogdlPath))
                return Failure("GOG sign-in is not available right now. Try again.");

            var queue = _window.Queue;
            if (queue is null)
                return Failure("GOG sign-in is not ready. Reopen Settings and try again.");

            Directory.CreateDirectory(Path.GetDirectoryName(AuthConfigPath)!);
            Directory.CreateDirectory(WebViewUserData);

            string authorizationCode;
            try
            {
                authorizationCode = await CaptureAuthorizationCodeAsync(queue, ct).ConfigureAwait(true);
            }
            catch (TimeoutException)
            {
                return Failure("GOG sign-in timed out. Try again.");
            }
            catch (OperationCanceledException)
            {
                return Failure(ct.IsCancellationRequested
                    ? "GOG sign-in was canceled."
                    : "The GOG sign-in window was closed before sign-in finished.");
            }

            var pendingPath = AuthConfigPath + ".pending-" + Guid.NewGuid().ToString("N");
            try
            {
                using var exchangeCts = CancellationTokenSource.CreateLinkedTokenSource(ct);
                exchangeCts.CancelAfter(ExchangeTimeout);
                var (exitCode, stdout, _) = await CliRunner.RunAsync(
                        gogdlPath,
                        GogdlCli.AuthCodeArgs(pendingPath, authorizationCode),
                        null,
                        null,
                        exchangeCts.Token)
                    .ConfigureAwait(true);

                AppLog.Info($"{LogName}: gogdl auth --code exited {exitCode}.");
                var pendingJson = ReadCredentialFile(pendingPath);
                var verified = exitCode == 0 &&
                               GogdlCli.HasAuthenticatedCredentials(stdout) &&
                               GogdlCli.HasAuthenticatedCredentials(pendingJson);
                AppLog.Info($"{LogName}: credential verification {(verified ? "passed" : "failed")}.");
                if (!verified)
                {
                    AppLog.Warn($"GOG authorization exchange failed (exit {exitCode}).");
                    return Failure("GOG rejected the sign-in. Try again.");
                }

                File.Move(pendingPath, AuthConfigPath, overwrite: true);
                // Exo's own credentials are read first, so a stuck marker only hides Heroic's.
                try { DeletionGate.DeleteFile(SignedOutMarkerPath); }
                catch { /* best effort */ }
            }
            finally
            {
                try { if (File.Exists(pendingPath)) DeletionGate.DeleteFile(pendingPath); }
                catch { /* best effort */ }
            }

            return new AuthResult
            {
                Ok = true,
                RequiresUserAction = false,
                Message = "GOG connected.",
            };
        }
        catch (OperationCanceledException)
        {
            return Failure("GOG sign-in was canceled.");
        }
        catch (Exception ex)
        {
            AppLog.Warn($"GOG sign-in failed: {ex.GetType().Name}: {ex.Message}");
            return Failure("GOG sign-in failed. Try again.");
        }
        finally
        {
            _window.CloseWindow();
            _sessionLock.Release();
        }
    }

    private Task<string> CaptureAuthorizationCodeAsync(DispatcherQueue queue, CancellationToken ct) =>
        _window.CaptureAuthorizationCodeAsync(queue, LoginTimeout, codeTcs => new StoreAuthWindow.Options(
            LogName,
            "gog",
            "Sign in to GOG",
            WebViewUserData,
            GogdlCli.LoginUrl,
            IsAllowedNavigation,
            InterceptNavigation: url =>
            {
                if (!GogdlCli.TryExtractAuthorizationCode(url, out var code)) return false;
                AppLog.Info($"{LogName}: authorization code captured.");
                codeTcs.TrySetResult(code);
                return true;
            }), ct);

    /// <summary>GOG's own sign-in origins plus the identity providers GOG federates to.</summary>
    internal static bool IsAllowedNavigation(Uri uri) =>
        IsGogLoginUri(uri) || StoreAuthWindow.IsIdentityProvider(uri);
    internal static bool IsGogLoginUri(Uri uri) => ExoUrlLaunch.IsGogLogin(uri);

    private static AuthResult Failure(string message) => StoreAuthWindowSession.Failure(message);

    private static string? ReadCredentialFile(string path)
    {
        try { return File.Exists(path) ? File.ReadAllText(path) : null; }
        catch { return null; }
    }

    /* best effort */
    public void Dispose() => _window.Dispose();
}
