using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Ui;
using Microsoft.UI.Dispatching;
using Microsoft.Web.WebView2.Core;

namespace ExoLauncher.Services;

/// <summary>
/// Interactive Epic authorization-code handoff. Frozen Legendary builds wait
/// on stdin after opening a browser, which a hidden host process cannot
/// complete. Exo opens Epic's documented redirect in its sign-in browser
/// (<see cref="StoreAuthWindow"/>), then passes the code to
/// <c>legendary auth --code</c>.
/// </summary>
public sealed class EpicAuthService : IDisposable
{
    private const string LogName = "Epic sign-in";
    private static readonly TimeSpan LoginTimeout = TimeSpan.FromMinutes(9);
    private static readonly TimeSpan ExchangeTimeout = TimeSpan.FromSeconds(45);

    private readonly SemaphoreSlim _sessionLock = new(1, 1);
    private readonly StoreAuthWindowSession _window = new(LogName);

    private static string SharedWebViewUserData =>
        Path.Combine(PathHelper.AppDataDir, "epic-webview");

    /// <summary>
    /// A browser profile that remembers no Epic sign-in, for picking another
    /// account. Emptied before each use; Legendary keeps the session, not the browser.
    /// </summary>
    private static string FreshWebViewUserData =>
        Path.Combine(PathHelper.AppDataDir, "epic-webview-other");

    private string _webViewUserData = SharedWebViewUserData;
    private string WebViewUserData => _webViewUserData;

    public void AttachDispatcher(DispatcherQueue queue) => _window.AttachDispatcher(queue);

    /// <param name="configFolder">A Legendary config folder for an added account (LEGENDARY_CONFIG_PATH); null for Exo's own.</param>
    /// <param name="otherAccount">Open Epic's page without the remembered browser sign-in, so another account can sign in.</param>
    public async Task<AuthResult> SignInAsync(
        string legendaryPath, CancellationToken ct = default, string? configFolder = null, bool otherAccount = false)
    {
        await _sessionLock.WaitAsync(ct).ConfigureAwait(true);
        try
        {
            if (_window.IsDisposed) throw new ObjectDisposedException(nameof(EpicAuthService));
            if (string.IsNullOrWhiteSpace(legendaryPath) || !File.Exists(legendaryPath))
                return Failure("Epic sign-in is not available right now. Try again.");

            var queue = _window.Queue;
            if (queue is null)
                return Failure("Epic sign-in is not ready. Reopen Settings and try again.");

            _webViewUserData = otherAccount ? FreshWebViewUserData : SharedWebViewUserData;
            // A profile that could not be emptied may still be signed in as the last account. Emptied off the UI
            // thread: a browser profile is thousands of files.
            if (otherAccount && !await Task.Run(() => TryDeleteProfile(FreshWebViewUserData), ct).ConfigureAwait(true))
                return Failure("Epic sign-in is still closing. Try again in a moment.");
            Directory.CreateDirectory(WebViewUserData);
            var environment = configFolder is null
                ? null
                : new Dictionary<string, string> { ["LEGENDARY_CONFIG_PATH"] = configFolder };

            string authorizationCode;
            try
            {
                authorizationCode = await CaptureAuthorizationCodeAsync(queue, ct).ConfigureAwait(true);
            }
            catch (TimeoutException)
            {
                return Failure("Epic sign-in timed out. Try again.");
            }
            catch (OperationCanceledException)
            {
                return Failure(ct.IsCancellationRequested
                    ? "Epic sign-in was canceled."
                    : "The Epic sign-in window was closed before sign-in finished.");
            }
            AppLog.Info($"{LogName}: authorization code captured; exchanging it through Legendary.");

            try
            {
                using var exchangeCts = CancellationTokenSource.CreateLinkedTokenSource(ct);
                exchangeCts.CancelAfter(ExchangeTimeout);
                var (exitCode, _, stdErr) = await CliRunner.RunAsync(
                        legendaryPath,
                        LegendaryCli.AuthCodeArgs(authorizationCode),
                        null,
                        null,
                        exchangeCts.Token,
                        environment)
                    .ConfigureAwait(true);
                AppLog.Info($"{LogName}: legendary auth --code exited {exitCode}.");

                if (exitCode != 0)
                {
                    AppLog.Warn($"Epic authorization exchange failed (exit {exitCode}): {LastLine(stdErr)}");
                    return Failure("Epic rejected the sign-in. Try again.");
                }

                // An added account's folder holds only its session; the library probe is Exo's own account's.
                var verified = configFolder is null
                    ? await HasValidSessionAsync(legendaryPath, ct).ConfigureAwait(true)
                    : EpicAccounts.ReadSession(configFolder) is not null;
                AppLog.Info($"{LogName}: Legendary session verification {(verified ? "passed" : "failed")}.");
                if (!verified)
                    return Failure("Epic sign-in finished, but Exo could not confirm the account. Try again.");

                return new AuthResult
                {
                    Ok = true,
                    RequiresUserAction = false,
                    Message = "Epic account connected.",
                };
            }
            catch (OperationCanceledException) when (!ct.IsCancellationRequested)
            {
                AppLog.Warn($"{LogName}: Legendary did not finish the exchange within {ExchangeTimeout.TotalSeconds:0}s.");
                return Failure("Epic sign-in timed out. Try again.");
            }
        }
        catch (OperationCanceledException)
        {
            return Failure("Epic sign-in was canceled.");
        }
        catch (Exception ex)
        {
            AppLog.Warn($"Epic sign-in failed: {ex.GetType().Name}: {ex.Message}");
            return Failure("Epic sign-in failed. Try again.");
        }
        finally
        {
            _window.CloseWindow();
            _sessionLock.Release();
        }
    }

    /// <summary>
    /// Forgets the sign-in browser's remembered Epic account, so the next Sign in
    /// cannot bring back the previous one. False when the profile is in use.
    /// </summary>
    internal static bool ForgetBrowserSignIn() => TryDeleteProfile(SharedWebViewUserData);

    private static bool TryDeleteProfile(string folder)
    {
        try
        {
            if (Directory.Exists(folder)) DeletionGate.DeleteDirectory(folder, recursive: true);
            return true;
        }
        catch (Exception ex)
        {
            AppLog.Warn($"{LogName}: a browser profile was busy: {ex.GetType().Name}");
            return false;
        }
    }

    private static string LastLine(string? text)
    {
        var line = (text ?? "").Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            .LastOrDefault() ?? "";
        return line.Length > 200 ? line[..200] : line;
    }

    private static async Task<bool> HasValidSessionAsync(string legendary, CancellationToken ct)
    {
        try
        {
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
            timeout.CancelAfter(TimeSpan.FromSeconds(45));
            var probe = await CliRunner.RunJsonAsync(
                    legendary,
                    LegendaryCli.ListOwnedArgs(includeNonInstallable: false),
                    null,
                    timeout.Token)
                .ConfigureAwait(true);
            return LegendaryCli.IsAuthenticatedLibraryResponse(probe.ExitCode, probe.StdOut);
        }
        catch (OperationCanceledException)
        {
            return false;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Legendary session verification failed: " + ex.Message);
            return false;
        }
    }

    private Task<string> CaptureAuthorizationCodeAsync(DispatcherQueue queue, CancellationToken ct) =>
        _window.CaptureAuthorizationCodeAsync(queue, LoginTimeout, codeTcs => new StoreAuthWindow.Options(
            LogName,
            "epic",
            "Sign in to Epic Games",
            WebViewUserData,
            LegendaryCli.LoginUrl,
            IsAllowedNavigation,
            PageLoaded: web => TryReadAuthorizationCodeAsync(web, codeTcs)), ct);

    private static async Task TryReadAuthorizationCodeAsync(
        CoreWebView2 web,
        TaskCompletionSource<string> codeTcs)
    {
        if (codeTcs.Task.IsCompleted) return;
        try
        {
            var uri = web.Source;
            if (!LegendaryCli.IsAuthorizationResultUri(uri)) return;

            var raw = await web.ExecuteScriptAsync("document.body ? document.body.innerText : ''");
            string? text = null;
            try { text = JsonSerializer.Deserialize<string>(raw); }
            catch (JsonException) { text = raw?.Trim('"'); }

            if (LegendaryCli.TryParseAuthorizationCode(text, out var code))
                codeTcs.TrySetResult(code);
            else
                AppLog.Info($"{LogName}: redirect page loaded without an authorization code (not signed in yet).");
        }
        catch (Exception ex)
        {
            // Another navigation may still yield a parseable page.
            AppLog.Debug($"{LogName}: reading the redirect page failed: {ex.GetType().Name}");
        }
    }

    /// <summary>Epic's own sign-in origins plus the identity providers Epic federates to.</summary>
    internal static bool IsAllowedNavigation(Uri uri) =>
        IsEpicLoginUri(uri) ||
        StoreAuthWindow.HostIs(uri, "epicgames.dev") ||
        StoreAuthWindow.HostIs(uri, "fortnite.com") ||
        StoreAuthWindow.IsIdentityProvider(uri);

    internal static bool IsEpicLoginUri(Uri uri) => ExoUrlLaunch.IsEpicLogin(uri);

    private static AuthResult Failure(string message) => StoreAuthWindowSession.Failure(message);

    /* best effort */
    public void Dispose() => _window.Dispose();
}
