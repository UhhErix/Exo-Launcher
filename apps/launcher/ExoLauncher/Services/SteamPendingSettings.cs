namespace ExoLauncher.Services;

/// <summary>
/// The one place Exo's waiting Steam settings go in before Exo starts Steam. Steam writes its settings as it exits, so a
/// value Exo wants while Steam runs waits in the record instead of closing it; the moment Exo is about to start Steam
/// itself, that value can go into the files (Steam is closed, nothing holds them) before Steam reads them. Runs once at
/// a time: two starts at once wait for the first write, not each other's.
/// </summary>
internal static class SteamPendingSettings
{
    /// <summary>The bridge that owns the record for this run, set as it is built: the adapter starts Steam without one.</summary>
    private static WebHostBridge? _bridge;

    /// <summary>Called once, when the bridge starts: the one that answers for the waiting values.</summary>
    internal static void Attach(WebHostBridge bridge) => Volatile.Write(ref _bridge, bridge);

    /// <summary>Detaches <paramref name="bridge"/> when it shuts down or is replaced.</summary>
    internal static void Detach(WebHostBridge bridge) => Interlocked.CompareExchange(ref _bridge, null, bridge);

    /// <summary>
    /// Keep the write gate through process dispatch. Waiting for the client to appear comes after the gate
    /// is released. A deferred setting never keeps the client from starting.
    /// </summary>
    internal static Task BeforeStartAsync(CancellationToken ct, Action start)
    {
        ct.ThrowIfCancellationRequested();
        if (HostMode.IsDisposable) throw new UserFacingException(HostMode.Refusal);
        if (Volatile.Read(ref _bridge) is { } bridge)
            return bridge.ApplyPendingSteamSettingsAsync(ct, start: start);
        start();
        return Task.CompletedTask;
    }
}
