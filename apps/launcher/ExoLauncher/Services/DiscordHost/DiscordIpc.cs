using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace ExoLauncher.Services.DiscordHost;

internal sealed class DiscordIpcException(string message, int code = 0) : Exception(message)
{
    internal int Code { get; } = code;
}

internal sealed class DiscordIpc : IAsyncDisposable
{
    internal const string PipePrefix = "discord-ipc-";
    private const int OpHandshake = 0;
    private const int OpFrame = 1;
    private const int OpClose = 2;
    private const int OpPing = 3;
    private const int OpPong = 4;
    private const int MaxFrameBytes = 1 << 20;
    private static readonly TimeSpan HandshakeTimeout = TimeSpan.FromSeconds(5);

    private readonly Stream _pipe;
    private readonly SemaphoreSlim _write = new(1, 1);
    private readonly ConcurrentDictionary<string, TaskCompletionSource<JsonElement>> _pending = new(StringComparer.Ordinal);
    private readonly CancellationTokenSource _stop = new();
    private Task _reader = Task.CompletedTask;
    private int _closed;

    internal event Action<string, JsonElement>? Dispatched;
    internal event Action<string>? Closed;

    internal DiscordIpc(Stream pipe) => _pipe = pipe;

    internal bool IsOpen => Volatile.Read(ref _closed) == 0;

    internal static IReadOnlyList<string> OpenPipes(string prefix)
    {
        try
        {
            return Directory.GetFiles(@"\\.\pipe\")
                .Select(Path.GetFileName)
                .OfType<string>()
                .Where(name => name.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)
                    && int.TryParse(name.AsSpan(prefix.Length), out var slot) && slot is >= 0 and <= 9)
                .Order(StringComparer.OrdinalIgnoreCase)
                .ToList();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
        {
            return [.. Enumerable.Range(0, 10).Select(slot => prefix + slot)];
        }
    }

    internal static async Task<DiscordIpc?> ConnectAsync(string clientId, string prefix, CancellationToken ct)
    {
        foreach (var name in OpenPipes(prefix))
        {
            var pipe = new NamedPipeClientStream(".", name, PipeDirection.InOut, PipeOptions.Asynchronous);
            try
            {
                await pipe.ConnectAsync(500, ct).ConfigureAwait(false);
            }
            catch (Exception ex) when (ex is TimeoutException or IOException or UnauthorizedAccessException or OperationCanceledException)
            {
                await pipe.DisposeAsync().ConfigureAwait(false);
                if (ex is OperationCanceledException) throw;
                continue;
            }
            var ipc = new DiscordIpc(pipe);
            try
            {
                await ipc.HandshakeAsync(clientId, ct).ConfigureAwait(false);
                return ipc;
            }
            catch (Exception ex) when (ex is IOException or JsonException or TimeoutException)
            {
                await ipc.DisposeAsync().ConfigureAwait(false);
            }
            catch
            {
                await ipc.DisposeAsync().ConfigureAwait(false);
                throw;
            }
        }
        return null;
    }

    private async Task HandshakeAsync(string clientId, CancellationToken ct)
    {
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(HandshakeTimeout);
        int op;
        byte[] body;
        try
        {
            await WriteAsync(OpHandshake, new JsonObject { ["v"] = 1, ["client_id"] = clientId }.ToJsonString(), limit.Token).ConfigureAwait(false);
            (op, body) = await ReadFrameAsync(limit.Token).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            throw new TimeoutException("Discord did not answer the handshake");
        }
        using var doc = JsonDocument.Parse(body);
        var root = doc.RootElement;
        if (op == OpClose)
            throw new DiscordIpcException("Discord closed the connection", Code(root));
        if (op != OpFrame || Text(root, "evt") != "READY")
            throw new IOException("Discord did not say it was ready");
        _reader = Task.Run(() => BackgroundGuard.RunAsync(ReadLoopAsync), CancellationToken.None);
    }

    internal async Task<JsonElement> SendAsync(string cmd, JsonObject? args, TimeSpan timeout, CancellationToken ct, string? evt = null)
    {
        if (!IsOpen) throw new IOException("Discord is not connected");
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(timeout);
        var nonce = Guid.NewGuid().ToString("N");
        var answer = new TaskCompletionSource<JsonElement>(TaskCreationOptions.RunContinuationsAsynchronously);
        _pending[nonce] = answer;
        try
        {
            var message = new JsonObject { ["cmd"] = cmd, ["args"] = args ?? new JsonObject(), ["nonce"] = nonce };
            if (evt is not null) message["evt"] = evt;
            await WriteAsync(OpFrame, message.ToJsonString(), limit.Token).ConfigureAwait(false);
            return await answer.Task.WaitAsync(limit.Token).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            throw new TimeoutException("Discord did not answer the command");
        }
        finally
        {
            _pending.TryRemove(nonce, out _);
            if (answer.Task.IsFaulted) _ = answer.Task.Exception;
        }
    }

    private async Task ReadLoopAsync()
    {
        var reason = "Discord closed the connection";
        try
        {
            while (!_stop.IsCancellationRequested)
            {
                var (op, body) = await ReadFrameAsync(_stop.Token).ConfigureAwait(false);
                if (op == OpPing)
                {
                    await WriteAsync(OpPong, Encoding.UTF8.GetString(body), _stop.Token).ConfigureAwait(false);
                    continue;
                }
                using var doc = JsonDocument.Parse(body);
                var root = doc.RootElement;
                if (op == OpClose) break;
                if (op != OpFrame) continue;
                var data = Field(root, "data");
                if (Text(root, "nonce") is { } nonce && _pending.TryRemove(nonce, out var answer))
                {
                    if (Text(root, "evt") == "ERROR")
                        answer.TrySetException(new DiscordIpcException("Discord refused", Code(data)));
                    else
                        answer.TrySetResult(data.ValueKind == JsonValueKind.Undefined ? default : data.Clone());
                    continue;
                }
                if (Text(root, "cmd") == "DISPATCH" && Text(root, "evt") is { } evt)
                    Dispatched?.Invoke(evt, data.ValueKind == JsonValueKind.Undefined ? default : data.Clone());
            }
        }
        catch (OperationCanceledException) when (_stop.IsCancellationRequested)
        {
            reason = "Exo closed the connection";
        }
        catch (Exception ex) when (ex is IOException or JsonException or ObjectDisposedException)
        {
            reason = ex.GetType().Name;
        }
        finally
        {
            Close(reason);
        }
    }

    private async Task<(int Op, byte[] Body)> ReadFrameAsync(CancellationToken ct)
    {
        var header = new byte[8];
        await _pipe.ReadExactlyAsync(header, ct).ConfigureAwait(false);
        var op = BinaryPrimitives.ReadInt32LittleEndian(header);
        var length = BinaryPrimitives.ReadInt32LittleEndian(header.AsSpan(4));
        if (length is < 0 or > MaxFrameBytes) throw new IOException($"Discord sent a frame of {length} bytes");
        var body = new byte[length];
        await _pipe.ReadExactlyAsync(body, ct).ConfigureAwait(false);
        return (op, body);
    }

    private async Task WriteAsync(int op, string json, CancellationToken ct)
    {
        var body = Encoding.UTF8.GetBytes(json);
        var frame = new byte[8 + body.Length];
        BinaryPrimitives.WriteInt32LittleEndian(frame, op);
        BinaryPrimitives.WriteInt32LittleEndian(frame.AsSpan(4), body.Length);
        body.CopyTo(frame, 8);
        await _write.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (!IsOpen) throw new IOException("Discord is not connected");
            await _pipe.WriteAsync(frame, ct).ConfigureAwait(false);
            await _pipe.FlushAsync(ct).ConfigureAwait(false);
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException)
        {
            Close("Discord pipe write interrupted");
            throw;
        }
        finally
        {
            _write.Release();
        }
    }

    private void Close(string reason)
    {
        if (Interlocked.Exchange(ref _closed, 1) != 0) return;
        foreach (var nonce in _pending.Keys)
            if (_pending.TryRemove(nonce, out var answer))
                answer.TrySetException(new IOException(reason));
        Closed?.Invoke(reason);
    }

    public async ValueTask DisposeAsync()
    {
        await _stop.CancelAsync().ConfigureAwait(false);
        Close("Exo closed the connection");
        try { await _pipe.DisposeAsync().ConfigureAwait(false); }
        catch (IOException) { }
        try { await _reader.ConfigureAwait(false); }
        catch (Exception ex) when (ex is IOException or OperationCanceledException or ObjectDisposedException) { }
        _stop.Dispose();
        _write.Dispose();
    }

    internal static JsonElement Field(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object && element.TryGetProperty(name, out var value) ? value : default;

    internal static bool Flag(JsonElement element, string name, bool fallback) =>
        Field(element, name) is { ValueKind: JsonValueKind.True or JsonValueKind.False } value ? value.GetBoolean() : fallback;

    internal static string? Text(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object && element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    internal static int Code(JsonElement element) =>
        Field(element, "code") is { ValueKind: JsonValueKind.Number } value && value.TryGetInt32(out var code) ? code : 0;
}