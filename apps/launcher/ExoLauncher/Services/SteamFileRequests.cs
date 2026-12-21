using System.Collections.Concurrent;

namespace ExoLauncher.Services;

internal sealed class SteamFileRequests
{
    private readonly ConcurrentDictionary<string, Request> _active = new(StringComparer.OrdinalIgnoreCase);

    internal Request? TryBegin(string id, bool moving) => TryBegin(id, moving, out _);

    internal Request? TryBegin(string id, bool moving, out bool otherMove)
    {
        var request = new Request(this, id, moving);
        var active = _active.GetOrAdd(id, request);
        var acquired = ReferenceEquals(active, request);
        otherMove = !acquired && active.Submitted is not null;
        return acquired ? request : null;
    }

    internal async Task WaitForMoveAsync(string id, CancellationToken ct)
    {
        while (_active.TryGetValue(id, out var request) && request.Submitted is { } submitted)
            await submitted.Task.WaitAsync(ct).ConfigureAwait(false);
        ct.ThrowIfCancellationRequested();
    }

    internal sealed class Request(SteamFileRequests owner, string id, bool moving) : IDisposable
    {
        internal TaskCompletionSource? Submitted { get; } = moving
            ? new(TaskCreationOptions.RunContinuationsAsynchronously)
            : null;

        public void Dispose()
        {
            if (owner._active.TryRemove(new KeyValuePair<string, Request>(id, this)))
                Submitted?.TrySetResult();
        }
    }
}
