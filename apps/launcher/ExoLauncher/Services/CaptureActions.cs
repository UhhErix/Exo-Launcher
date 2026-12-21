using System.Text.Json.Nodes;

namespace ExoLauncher.Services;

internal sealed record CaptureActResult(bool Ok, string? Message);

internal static class CaptureActions
{
    internal static readonly TimeSpan SnipSettle = TimeSpan.FromMilliseconds(180);

    internal static async Task<CaptureActResult> RunAsync(CaptureAddon addon, string method, CancellationToken ct, TimeSpan? snipSettle = null,
        long? generation = null)
    {
        try
        {
            if (method == "snip")
            {
                await Task.Delay(snipSettle ?? SnipSettle, ct).ConfigureAwait(false);
                addon.AllowForeground();
            }
            await addon.CallAsync(method, new JsonObject(), ct, generation, applyState: true).ConfigureAwait(false);
            return new CaptureActResult(true, null);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { throw; }
        catch (Exception ex) when (ex is InvalidOperationException or IOException or System.ComponentModel.Win32Exception) { return new CaptureActResult(false, CaptureMessages.Sentence(ex.Message)); }
    }
}
