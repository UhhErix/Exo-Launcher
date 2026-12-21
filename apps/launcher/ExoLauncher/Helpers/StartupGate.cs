namespace ExoLauncher.Helpers;

internal static class StartupGate
{
    private static readonly Lock Gate = new();
    private static TaskCompletionSource _uiReady = new(TaskCreationOptions.RunContinuationsAsynchronously);

    internal static bool IsUiReady => _uiReady.Task.IsCompletedSuccessfully;

    internal static void SignalUiReady() => _uiReady.TrySetResult();

    internal static async Task WaitAfterUiReadyAsync(
        TimeSpan settleDelay,
        CancellationToken cancellationToken,
        TimeSpan? fallbackCeiling = null)
    {
        var ready = _uiReady.Task;
        if (!ready.IsCompleted)
        {
            var ceiling = fallbackCeiling ?? TimeSpan.FromSeconds(15);
            using var ceilingCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
            var fallback = Task.Delay(ceiling, ceilingCts.Token);
            var completed = await Task.WhenAny(ready, fallback).ConfigureAwait(false);
            if (completed == ready) ceilingCts.Cancel();
            else cancellationToken.ThrowIfCancellationRequested();
        }

        if (settleDelay > TimeSpan.Zero)
            await Task.Delay(settleDelay, cancellationToken).ConfigureAwait(false);
    }

    internal static void ResetForTests()
    {
        lock (Gate)
            _uiReady = new(TaskCreationOptions.RunContinuationsAsynchronously);
    }
}
