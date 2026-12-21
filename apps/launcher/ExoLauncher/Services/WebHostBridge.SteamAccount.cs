using System.Text.Json;
using ExoLauncher.Services.SteamSignIn;

namespace ExoLauncher.Services;

/// <summary>
/// Settings › Library › Steam's sign-in with the account's own token (no Web API key): a QR code scanned in the Steam
/// mobile app, or the account name and password with Steam Guard. The UI gets each step as a plain state
/// (<see cref="SteamSignInService.SignInStep"/>); the tokens and the password never reach it or the log. The pending
/// sign-in is held in memory by <see cref="SteamSignInRuntime"/>.
/// </summary>
public sealed partial class WebHostBridge
{
    private object SteamAccountState()
    {
        var state = _steamSignIn.Value.State();
        return new { signedIn = state.SignedIn, accountName = state.AccountName };
    }

    private Task<object> SteamSignInQrAsync(SteamSignInService.Request request, CancellationToken ct) =>
        SteamSignInCallAsync(service => service.BeginQrAsync(ct, request), ct);

    private object SteamSignInCancel(SteamSignInService.Request request) =>
        new { ok = _steamSignIn.Value.Cancel(request) };

    private Task<object> SteamSignInPollAsync(SteamSignInService.Request request, CancellationToken ct) =>
        SteamSignInCallAsync(service => service.PollAsync(ct, request), ct);

    private Task<object> SteamSignInPasswordAsync(JsonElement p, bool hasParams, SteamSignInService.Request request, CancellationToken ct)
    {
        var account = ReadString(p, hasParams, "account") ?? "";
        var password = ReadString(p, hasParams, "password") ?? "";
        return SteamSignInCallAsync(service => service.BeginPasswordAsync(account, password, ct, request), ct);
    }

    private Task<object> SteamSignInGuardAsync(JsonElement p, bool hasParams, SteamSignInService.Request request, CancellationToken ct)
    {
        var code = ReadString(p, hasParams, "code") ?? "";
        return SteamSignInCallAsync(service => service.SubmitGuardAsync(code, ct, request), ct);
    }

    private async Task<object> SteamSignOutAsync(SteamSignInService.Request request, CancellationToken ct)
    {
        var cleared = await _steamSignIn.Value.SignOutAsync(ct, request).ConfigureAwait(false);
        return new { ok = cleared };
    }

    /// <summary>Runs one sign-in step and turns a refusal or a network failure into a plain line; never a stack or a token.</summary>
    private async Task<object> SteamSignInCallAsync(
        Func<SteamSignInService, Task<SteamSignInService.SignInStep>> step, CancellationToken ct)
    {
        try
        {
            var result = await step(_steamSignIn.Value).ConfigureAwait(false);
            return result;
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            throw;
        }
        catch (SteamAuthException ex)
        {
            return new SteamSignInService.SignInStep("failed", Message: ex.Message);
        }
        catch (Exception ex) when (ex is HttpRequestException or TaskCanceledException or IOException or FormatException or JsonException or InvalidOperationException)
        {
            AppLog.Debug("Steam sign-in step failed: " + ex.GetType().Name);
            return new SteamSignInService.SignInStep("failed", Message: "Could not reach Steam. Try again.");
        }
    }
}
