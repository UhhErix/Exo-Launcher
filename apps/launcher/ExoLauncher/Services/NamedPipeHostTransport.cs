using System.Buffers;
using System.IO.Pipes;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Threading.Channels;

namespace ExoLauncher.Services;

/// <summary>
/// Out-of-process <see cref="IHostTransport"/> over an ACL-hardened Windows named pipe
/// using newline-delimited UTF-8 JSON. A UTF-16 code unit can occupy three UTF-8 bytes, plus an optional line-ending CR.
/// </summary>
public sealed class NamedPipeHostTransport : IHostTransport
{
    internal const int MaxMessageBytes = ExoBridgeProtocol.MaxRequestCharacters * 3 + 1;
    internal const int ReliableQueueCapacity = 2048;
    internal const int ControlQueueCapacity = 256;
    private const int WriteBatchBytes = 64 * 1024;
    private const int WireModePending = 0;
    private const int WireModeNdjsonV1 = 1;
    private const int WireModeExoWireV1 = 2;

    private readonly int _maxMessageBytes;

    private readonly CancellationTokenSource _cts = new();
    private readonly Channel<ExoWireOutboundFrame> _reliable = Channel.CreateBounded<ExoWireOutboundFrame>(new BoundedChannelOptions(ReliableQueueCapacity)
    {
        SingleReader = true,
        SingleWriter = false,
        FullMode = BoundedChannelFullMode.Wait,
    });
    private readonly Channel<ExoWireOutboundFrame> _control = Channel.CreateBounded<ExoWireOutboundFrame>(new BoundedChannelOptions(ControlQueueCapacity)
    {
        SingleReader = true,
        SingleWriter = false,
        FullMode = BoundedChannelFullMode.DropOldest,
    }, static dropped => dropped.Release());
    private readonly SemaphoreSlim _outboundSignal = new(0);
    private readonly Lock _pipeGate = new();
    private readonly Lock _flushGate = new();
    private readonly List<(long Target, TaskCompletionSource Waiter)> _flushWaiters = [];
    private NamedPipeServerStream? _activePipe;
    private int _clientProcessId;
    private Task? _acceptTask;
    [System.Runtime.InteropServices.DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetNamedPipeClientProcessId(nint pipe, out uint clientPid);
    private TaskCompletionSource<int>? _wireModeReady;
    private int _outboundSignaled;
    private int _wireMode;
    private int _useSchemaIds;
    private int _useBinaryHotCodecs;
    private long _sessionGeneration;
    private long _requestOrder;
    private bool _writerFailed;
    private long _reliableEnqueued;
    private long _reliableFlushed;
    private bool _detached;

    public string PipeName { get; }
    public string FullPipePath => $@"\\.\pipe\{PipeName}";
    internal static bool IsControlReply(string? method) => method is "shell.heartbeat" or "rpc.cancel";
    internal System.Threading.Channels.ChannelReader<ExoWireOutboundFrame> ControlLane => _control.Reader;
    internal System.Threading.Channels.ChannelReader<ExoWireOutboundFrame> ReliableLane => _reliable.Reader;
    internal bool IsBinaryWireActive => Volatile.Read(ref _wireMode) == WireModeExoWireV1;
    internal bool HasActiveWireSession => Volatile.Read(ref _wireMode) != WireModePending;
    internal bool UseSchemaIds => Volatile.Read(ref _useSchemaIds) == 1;
    internal bool UseBinaryHotCodecs => Volatile.Read(ref _useBinaryHotCodecs) == 1;
    internal int ConnectedClientProcessId => Volatile.Read(ref _clientProcessId);
    internal bool IsDetached => Volatile.Read(ref _detached);

    public event Action<string>? MessageReceived;
    internal event Action<string, long>? OrderedMessageReceived;
    internal event Action? ClientConnected;
    internal event Action<ExoWireInboundRequest>? WireRequestReceived;
    public event Action? SessionReset;

    public NamedPipeHostTransport(string? pipeName = null) : this(pipeName, MaxMessageBytes) { }

    internal NamedPipeHostTransport(string? pipeName, int maxMessageBytes)
    {
        PipeName = string.IsNullOrWhiteSpace(pipeName) ? $"exo-launcher-rpc-{Environment.ProcessId}" : pipeName;
        _maxMessageBytes = maxMessageBytes > 0 ? maxMessageBytes : MaxMessageBytes;
    }

    public void Start()
    {
        lock (_pipeGate)
        {
            if (Volatile.Read(ref _detached) || _acceptTask is not null) return;
            _acceptTask = Task.Run(AcceptLoopAsync);
        }
    }

    internal static PipeSecurity CreateCurrentUserPipeSecurity()
    {
        var sid = WindowsIdentity.GetCurrent().User
            ?? throw new InvalidOperationException("Current Windows user SID could not be resolved.");
        var security = new PipeSecurity();
        security.AddAccessRule(new PipeAccessRule(sid, PipeAccessRights.FullControl, AccessControlType.Allow));
        return security;
    }

    public void PostJson(string json)
    {
        if (Volatile.Read(ref _detached) || string.IsNullOrEmpty(json)) return;
        PostJsonUtf8(Encoding.UTF8.GetBytes(json));
    }

    internal long SessionGeneration => Volatile.Read(ref _sessionGeneration);

    internal bool IsConnected(long generation)
    {
        lock (_pipeGate) return IsConnectedLocked(generation);
    }

    private bool IsConnectedLocked(long generation) =>
        !_detached && !_writerFailed && _sessionGeneration == generation && _activePipe is { IsConnected: true } &&
        _wireModeReady?.Task.IsCompletedSuccessfully == true;

    public void PostJsonUtf8(byte[] utf8Json) => TryPostJsonUtf8(utf8Json);

    internal void PostJsonUtf8Control(byte[] utf8Json) => TryPostJsonUtf8(utf8Json, control: true);

    internal bool TryPostJsonUtf8(byte[] utf8Json, bool control = false, long? generation = null)
    {
        if (Volatile.Read(ref _detached) || utf8Json.Length == 0) return false;
        var sanitized = SanitizeNdjsonLine(utf8Json);
        return QueueFrame(new ExoWireOutboundFrame(sanitized, sanitized.Length, pooled: false, isBinaryWire: false),
            control, generation);
    }

    internal static byte[] SanitizeNdjsonLine(byte[] utf8Json)
    {
        if (utf8Json.AsSpan().IndexOfAny((byte)'\n', (byte)'\r') < 0) return utf8Json;
        var copy = new byte[utf8Json.Length];
        for (var i = 0; i < utf8Json.Length; i++)
        {
            var b = utf8Json[i];
            copy[i] = b is (byte)'\n' or (byte)'\r' ? (byte)' ' : b;
        }
        return copy;
    }

    internal bool TryPostPrepared(ExoWireOutboundFrame frame, long generation) =>
        QueueFrame(frame, control: false, generation);

    private bool QueueFrame(ExoWireOutboundFrame frame, bool control, long? generation)
    {
        NamedPipeServerStream? stalled;
        lock (_pipeGate)
        {
            if (_detached || _writerFailed || frame.Length == 0 ||
                generation is { } expected && (!IsConnectedLocked(expected) || frame.IsBinaryWire != IsBinaryWireActive))
            {
                frame.Release();
                return false;
            }
            if ((control ? _control : _reliable).Writer.TryWrite(frame))
            {
                if (!control) Interlocked.Increment(ref _reliableEnqueued);
                SignalOutbound();
                return true;
            }
            _writerFailed = true;
            stalled = _activePipe;
        }
        frame.Release();
        AppLog.Warn("NamedPipeHostTransport: reliable outbound queue full; disconnecting stalled client.");
        try { stalled?.Dispose(); } catch { }
        return false;
    }

    public async Task FlushOutboundAsync(TimeSpan timeout, CancellationToken ct = default)
    {
        var target = Volatile.Read(ref _reliableEnqueued);
        if (target <= Volatile.Read(ref _reliableFlushed) || Volatile.Read(ref _detached))
            return;

        bool hasClient;
        lock (_pipeGate) hasClient = _activePipe is { IsConnected: true };
        if (!hasClient) return;

        TaskCompletionSource waiter;
        lock (_flushGate)
        {
            if (target <= Volatile.Read(ref _reliableFlushed) || Volatile.Read(ref _detached))
                return;
            waiter = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            _flushWaiters.Add((target, waiter));
        }

        SignalOutbound();
        try
        {
            await waiter.Task.WaitAsync(timeout, ct).ConfigureAwait(false);
        }
        catch (TimeoutException) { }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested) { }
        finally
        {
            lock (_flushGate)
            {
                for (var i = _flushWaiters.Count - 1; i >= 0; i--)
                {
                    if (ReferenceEquals(_flushWaiters[i].Waiter, waiter))
                    {
                        _flushWaiters.RemoveAt(i);
                        break;
                    }
                }
            }
        }
    }

    private void AdvanceReliableFlushed(long count)
    {
        if (count <= 0) return;
        List<TaskCompletionSource>? ready = null;
        lock (_flushGate)
        {
            var flushed = Interlocked.Add(ref _reliableFlushed, count);
            for (var i = _flushWaiters.Count - 1; i >= 0; i--)
            {
                if (_flushWaiters[i].Target <= flushed)
                {
                    ready ??= [];
                    ready.Add(_flushWaiters[i].Waiter);
                    _flushWaiters.RemoveAt(i);
                }
            }
        }
        if (ready is not null)
        {
            foreach (var waiter in ready) waiter.TrySetResult();
        }
    }

    private void ReleaseAllFlushWaiters()
    {
        List<TaskCompletionSource>? waiters = null;
        lock (_flushGate)
        {
            if (_flushWaiters.Count > 0)
            {
                waiters = new List<TaskCompletionSource>(_flushWaiters.Count);
                foreach (var entry in _flushWaiters) waiters.Add(entry.Waiter);
                _flushWaiters.Clear();
            }
        }
        if (waiters is not null)
        {
            foreach (var waiter in waiters) waiter.TrySetResult();
        }
    }

    internal bool PostWireResponse(ulong reqId, ushort methodId, bool ok, object? result, string? error,
        bool control = false, long? generation = null)
    {
        if (Volatile.Read(ref _detached)) return false;
        var frame = ExoWireCodec.EncodeResponseFrame(reqId, methodId, ok, result, error, UseBinaryHotCodecs);
        return QueueFrame(frame, control, generation);
    }

    internal bool PostWireEvent(string name, object? data, long? generation = null)
    {
        if (Volatile.Read(ref _detached)) return false;
        var frame = ExoWireCodec.EncodeEventFrame(name, data, UseSchemaIds, UseBinaryHotCodecs);
        return QueueFrame(frame, control: false, generation);
    }

    private void SignalOutbound()
    {
        if (Interlocked.Exchange(ref _outboundSignaled, 1) != 0) return;
        try { _outboundSignal.Release(); } catch (ObjectDisposedException) { }
    }

    private async Task AcceptLoopAsync()
    {
        var security = CreateCurrentUserPipeSecurity();
        while (!_cts.IsCancellationRequested)
        {
            NamedPipeServerStream? pipe = null;
            using var clientCts = CancellationTokenSource.CreateLinkedTokenSource(_cts.Token);
            Task? writerTask = null;
            try
            {
                pipe = NamedPipeServerStreamAcl.Create(
                    PipeName,
                    PipeDirection.InOut,
                    maxNumberOfServerInstances: 1,
                    PipeTransmissionMode.Byte,
                    PipeOptions.Asynchronous,
                    inBufferSize: 64 * 1024,
                    outBufferSize: 64 * 1024,
                    security);

                lock (_pipeGate)
                {
                    if (Volatile.Read(ref _detached))
                    {
                        pipe.Dispose();
                        break;
                    }
                    _writerFailed = false;
                    _activePipe = pipe;
                }

                await pipe.WaitForConnectionAsync(_cts.Token).ConfigureAwait(false);
                try
                {
                    var rawPipe = pipe.SafePipeHandle.DangerousGetHandle();
                    Volatile.Write(ref _clientProcessId, GetNamedPipeClientProcessId(rawPipe, out var clientPid) ? (int)clientPid : 0);
                }
                catch { Volatile.Write(ref _clientProcessId, 0); }
                try { ClientConnected?.Invoke(); } catch { }
                var sessionGen = SessionGeneration;
                Volatile.Write(ref _wireMode, WireModePending);
                Volatile.Write(ref _useSchemaIds, 0);
                Volatile.Write(ref _useBinaryHotCodecs, 0);
                var modeReady = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);
                Volatile.Write(ref _wireModeReady, modeReady);
                writerTask = WriterLoopAsync(pipe, modeReady, clientCts.Token);
                await ReadSessionAsync(pipe, modeReady, sessionGen, clientCts.Token).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (_cts.IsCancellationRequested)
            {
                break;
            }
            catch (Exception ex) when (ex is not OutOfMemoryException)
            {
                AppLog.Debug("NamedPipeHostTransport: client session ended: " + ex.GetType().Name);
            }
            finally
            {
                lock (_pipeGate)
                {
                    Interlocked.Increment(ref _sessionGeneration);
                    Volatile.Write(ref _clientProcessId, 0);
                    Volatile.Write(ref _wireMode, WireModePending);
                    Volatile.Write(ref _useSchemaIds, 0);
                    Volatile.Write(ref _useBinaryHotCodecs, 0);
                    Interlocked.Exchange(ref _wireModeReady, null)?.TrySetCanceled();
                }
                try { clientCts.Cancel(); } catch { }
                if (writerTask is not null)
                {
                    try { await writerTask.ConfigureAwait(false); } catch { }
                }
                lock (_pipeGate)
                {
                    if (ReferenceEquals(_activePipe, pipe)) _activePipe = null;
                }
                if (pipe is not null)
                {
                    try { await pipe.DisposeAsync().ConfigureAwait(false); } catch { }
                }
                while (_control.Reader.TryRead(out var droppedControl)) droppedControl.Release();
                var droppedReliable = 0L;
                while (_reliable.Reader.TryRead(out var dropped))
                {
                    dropped.Release();
                    droppedReliable++;
                }
                if (droppedReliable > 0) AdvanceReliableFlushed(droppedReliable);
                ReleaseAllFlushWaiters();
                Volatile.Write(ref _outboundSignaled, 0);
                while (_outboundSignal.Wait(0)) { }
                if (!Volatile.Read(ref _detached))
                {
                    try { SessionReset?.Invoke(); } catch { }
                }
            }
        }
    }

    private async Task ReadSessionAsync(
        NamedPipeServerStream pipe,
        TaskCompletionSource<int> modeReady,
        long sessionGen,
        CancellationToken ct)
    {
        var chunk = new byte[16 * 1024];
        var firstRead = await pipe.ReadAsync(chunk, ct).ConfigureAwait(false);
        if (firstRead == 0) return;

        var initialCount = firstRead;
        if (chunk[0] == (byte)'E')
        {
            while (initialCount < 4)
            {
                var more = await pipe.ReadAsync(chunk.AsMemory(initialCount, 4 - initialCount), ct).ConfigureAwait(false);
                if (more == 0) return;
                initialCount += more;
            }

            if (chunk[0] == (byte)'E' && chunk[1] == (byte)'X' && chunk[2] == (byte)'W' && chunk[3] == (byte)'1' &&
                Interlocked.CompareExchange(ref _wireMode, WireModeExoWireV1, WireModePending) == WireModePending)
            {
                var helloTotal = ExoWireCodec.HeaderLen + ExoWireCodec.HelloPayloadLen;
                while (initialCount < helloTotal)
                {
                    var more = await pipe.ReadAsync(chunk.AsMemory(initialCount, chunk.Length - initialCount), ct).ConfigureAwait(false);
                    if (more == 0) return;
                    initialCount += more;
                }

                if (!ExoWireFrameHeader.TryRead(chunk.AsSpan(0, ExoWireCodec.HeaderLen), out var helloHeader) ||
                    helloHeader.Kind != ExoWireFrameKind.Hello ||
                    helloHeader.PayloadLen != ExoWireCodec.HelloPayloadLen ||
                    !ExoWireHello.TryRead(chunk.AsSpan(ExoWireCodec.HeaderLen, ExoWireCodec.HelloPayloadLen), out var hello) ||
                    hello.MinVersion > ExoWireCodec.WireVersion ||
                    hello.MaxVersion < ExoWireCodec.WireVersion)
                {
                    throw new InvalidDataException("Invalid exo-wire Hello frame.");
                }

                var schemaMatch = hello.SchemaHash == ExoWireSchema.SchemaHash;
                if (!schemaMatch)
                {
                    AppLog.Warn($"exo-wire: the UI speaks schema 0x{hello.SchemaHash:x16}, this host v{ExoWireCodec.SchemaVersion} is 0x{ExoWireSchema.SchemaHash:x16}; refusing the connection before bootstrap.");
                    modeReady.TrySetCanceled();
                    var refusal = new ExoWireHelloAck(
                        ExoWireCodec.HelloRefusedVersion,
                        ExoWireCodec.HelloStatusSchemaMismatch,
                        0,
                        ExoWireCodec.MaxFrameBytes,
                        ExoWireSchema.SchemaHash);
                    var refusalBuf = new byte[ExoWireCodec.HeaderLen + ExoWireCodec.HelloPayloadLen];
                    ExoWireCodec.WriteHelloAckFrame(refusalBuf, refusal);
                    Volatile.Write(ref _wireMode, WireModePending);
                    await pipe.WriteAsync(refusalBuf, ct).ConfigureAwait(false);
                    return;
                }

                var useIds = (hello.Flags & ExoWireCodec.FlagUseSchemaIds) != 0;
                var useHot = (hello.Flags & ExoWireCodec.FlagBinaryHotCodecs) != 0;
                Volatile.Write(ref _useSchemaIds, useIds ? 1 : 0);
                Volatile.Write(ref _useBinaryHotCodecs, useHot ? 1 : 0);

                var ackFlags = (ushort)((useIds ? ExoWireCodec.FlagUseSchemaIds : 0) | (useHot ? ExoWireCodec.FlagBinaryHotCodecs : 0));
                var ack = new ExoWireHelloAck(
                    ExoWireCodec.WireVersion,
                    ExoWireCodec.HelloStatusOk,
                    ackFlags,
                    ExoWireCodec.MaxFrameBytes,
                    ExoWireSchema.SchemaHash);
                var ackBuf = new byte[ExoWireCodec.HeaderLen + ExoWireCodec.HelloPayloadLen];
                ExoWireCodec.WriteHelloAckFrame(ackBuf, ack);
                await pipe.WriteAsync(ackBuf, ct).ConfigureAwait(false);
                modeReady.TrySetResult(WireModeExoWireV1);

                var leftoverOffset = helloTotal;
                var leftoverLen = initialCount - helloTotal;
                await ReadWireLoopAsync(pipe, chunk, leftoverOffset, leftoverLen, sessionGen, ct).ConfigureAwait(false);
                return;
            }
        }

        Interlocked.CompareExchange(ref _wireMode, WireModeNdjsonV1, WireModePending);
        modeReady.TrySetResult(WireModeNdjsonV1);
        await ReadNdjsonLoopAsync(pipe, chunk, initialCount, sessionGen, ct).ConfigureAwait(false);
    }

    private sealed class BufferedPipeReader(NamedPipeServerStream pipe, byte[] chunk, int offset, int len)
    {
        private int _offset = offset;
        private int _len = len;

        internal async ValueTask<bool> ReadExactAsync(byte[] dest, int count, CancellationToken ct)
        {
            var filled = 0;
            if (_len > 0)
            {
                var take = Math.Min(_len, count);
                Buffer.BlockCopy(chunk, _offset, dest, 0, take);
                _offset += take;
                _len -= take;
                filled = take;
            }
            while (filled < count)
            {
                var remaining = count - filled;
                if (remaining < chunk.Length && _len == 0)
                {
                    var read = await pipe.ReadAsync(chunk, ct).ConfigureAwait(false);
                    if (read == 0) return false;
                    var take = Math.Min(read, remaining);
                    Buffer.BlockCopy(chunk, 0, dest, filled, take);
                    filled += take;
                    if (read > take)
                    {
                        _offset = take;
                        _len = read - take;
                    }
                }
                else
                {
                    var read = await pipe.ReadAsync(dest.AsMemory(filled, remaining), ct).ConfigureAwait(false);
                    if (read == 0) return false;
                    filled += read;
                }
            }
            return true;
        }
    }

    private async Task ReadWireLoopAsync(
        NamedPipeServerStream pipe,
        byte[] chunk,
        int bufferedOffset,
        int bufferedLen,
        long sessionGen,
        CancellationToken ct)
    {
        var reader = new BufferedPipeReader(pipe, chunk, bufferedOffset, bufferedLen);
        var headerBuf = new byte[ExoWireCodec.HeaderLen];
        while (!ct.IsCancellationRequested && pipe.IsConnected)
        {
            if (!await reader.ReadExactAsync(headerBuf, ExoWireCodec.HeaderLen, ct).ConfigureAwait(false))
                break;

            if (!ExoWireFrameHeader.TryRead(headerBuf, out var header))
                throw new InvalidDataException("Malformed exo-wire frame header.");

            var payloadLen = (int)header.PayloadLen;
            byte[]? payloadBuf = null;
            if (payloadLen > 0)
            {
                payloadBuf = ArrayPool<byte>.Shared.Rent(payloadLen);
                if (!await reader.ReadExactAsync(payloadBuf, payloadLen, ct).ConfigureAwait(false))
                {
                    ArrayPool<byte>.Shared.Return(payloadBuf);
                    break;
                }
            }

            if (ExoWireCodec.TryDecodeRequest(header, payloadBuf, payloadLen, out var request) && request is not null)
            {
                EmitWireRequest(request, sessionGen);
            }
            else if (payloadBuf is not null)
            {
                ArrayPool<byte>.Shared.Return(payloadBuf);
            }
        }
    }

    private void EmitWireRequest(ExoWireInboundRequest request, long sessionGen)
    {
        var handler = WireRequestReceived;
        if (handler is null)
        {
            request.Dispose();
            return;
        }
        request.ArrivalOrder = Interlocked.Increment(ref _requestOrder);
        ThreadPool.UnsafeQueueUserWorkItem(
            static state =>
            {
                var (self, callback, req, gen) = state;
                if (Volatile.Read(ref self._sessionGeneration) != gen || Volatile.Read(ref self._detached))
                {
                    req.Dispose();
                    return;
                }
                BackgroundGuard.Run(() => { try { callback(req); } catch { req.Dispose(); throw; } });
            },
            (this, handler, request, sessionGen),
            preferLocal: false);
    }

    private async Task ReadNdjsonLoopAsync(
        NamedPipeServerStream pipe,
        byte[] chunk,
        int initialCount,
        long sessionGen,
        CancellationToken ct)
    {
        using var line = new MemoryStream();
        var read = initialCount;
        while (true)
        {
            var start = 0;
            for (var i = 0; i < read; i++)
            {
                if (chunk[i] != (byte)'\n') continue;

                var segLen = i - start;
                if (line.Length + segLen > _maxMessageBytes)
                    throw new InvalidDataException("Named pipe inbound message exceeded MaxMessageBytes.");

                if (segLen > 0) line.Write(chunk, start, segLen);
                EmitLine(line, sessionGen);
                line.SetLength(0);
                start = i + 1;
            }

            var tail = read - start;
            if (tail > 0)
            {
                if (line.Length + tail > _maxMessageBytes)
                    throw new InvalidDataException("Named pipe inbound message exceeded MaxMessageBytes.");
                line.Write(chunk, start, tail);
            }

            if (ct.IsCancellationRequested || !pipe.IsConnected) break;
            read = await pipe.ReadAsync(chunk, ct).ConfigureAwait(false);
            if (read == 0) break;
        }
    }

    private void EmitLine(MemoryStream line, long sessionGen)
    {
        if (line.Length == 0) return;
        var len = (int)line.Length;
        var buf = line.GetBuffer();
        if (buf[len - 1] == (byte)'\r') len--;
        if (len <= 0) return;
        var text = Encoding.UTF8.GetString(buf, 0, len);
        if (string.IsNullOrWhiteSpace(text)) return;
        var handler = MessageReceived;
        var ordered = OrderedMessageReceived;
        if (handler is null && ordered is null) return;
        var order = Interlocked.Increment(ref _requestOrder);
        ThreadPool.UnsafeQueueUserWorkItem(
            static state =>
            {
                var (self, callback, orderedCallback, payload, gen, arrival) = state;
                if (Volatile.Read(ref self._sessionGeneration) != gen || Volatile.Read(ref self._detached)) return;
                BackgroundGuard.Run(() =>
                {
                    callback?.Invoke(payload);
                    orderedCallback?.Invoke(payload, arrival);
                });
            },
            (this, handler, ordered, text, sessionGen, order),
            preferLocal: false);
    }

    private async Task WriterLoopAsync(NamedPipeServerStream pipe, TaskCompletionSource<int> modeReady, CancellationToken ct)
    {
        var batch = ArrayPool<byte>.Shared.Rent(WriteBatchBytes);
        var pending = 0L;
        try
        {
            while (!ct.IsCancellationRequested && pipe.IsConnected)
            {
                Interlocked.Exchange(ref _outboundSignaled, 0);
                if (Volatile.Read(ref _wireMode) == WireModePending &&
                    (_control.Reader.TryPeek(out _) || _reliable.Reader.TryPeek(out _)))
                {
                    try
                    {
                        await modeReady.Task.WaitAsync(TimeSpan.FromMilliseconds(250), ct).ConfigureAwait(false);
                    }
                    catch (TimeoutException)
                    {
                        if (Interlocked.CompareExchange(ref _wireMode, WireModeNdjsonV1, WireModePending) == WireModePending)
                            modeReady.TrySetResult(WireModeNdjsonV1);
                    }
                }

                var binaryMode = Volatile.Read(ref _wireMode) == WireModeExoWireV1;
                var sent = false;
                var offset = 0;
                var batchCount = 0L;

                while (_control.Reader.TryRead(out var controlMessage))
                {
                    try
                    {
                        if (!pipe.IsConnected || ct.IsCancellationRequested) return;
                        if (controlMessage.IsBinaryWire == binaryMode)
                        {
                            if (controlMessage.IsBinaryWire)
                                await pipe.WriteAsync(controlMessage.Buffer.AsMemory(0, controlMessage.Length), ct).ConfigureAwait(false);
                            else
                                await WriteLargeLineAsync(pipe, controlMessage.Buffer, controlMessage.Length, ct).ConfigureAwait(false);
                            sent = true;
                            continue;
                        }
                    }
                    finally
                    {
                        controlMessage.Release();
                    }
                }

                while (_reliable.Reader.TryRead(out var message))
                {
                    pending++;
                    try
                    {
                        if (!pipe.IsConnected || ct.IsCancellationRequested) return;
                        if (message.IsBinaryWire != binaryMode)
                        {
                            AdvanceReliableFlushed(1);
                            pending--;
                            continue;
                        }
                        var trailing = message.IsBinaryWire ? 0 : 1;
                        var byteCount = message.Length + trailing;
                        if (byteCount > batch.Length)
                        {
                            if (offset > 0)
                            {
                                await pipe.WriteAsync(batch.AsMemory(0, offset), ct).ConfigureAwait(false);
                                offset = 0;
                                if (batchCount > 0)
                                {
                                    AdvanceReliableFlushed(batchCount);
                                    pending -= batchCount;
                                    batchCount = 0;
                                }
                            }
                            if (message.IsBinaryWire)
                                await pipe.WriteAsync(message.Buffer.AsMemory(0, message.Length), ct).ConfigureAwait(false);
                            else
                                await WriteLargeLineAsync(pipe, message.Buffer, message.Length, ct).ConfigureAwait(false);
                            AdvanceReliableFlushed(1);
                            pending--;
                        }
                        else
                        {
                            if (offset + byteCount > batch.Length)
                            {
                                await pipe.WriteAsync(batch.AsMemory(0, offset), ct).ConfigureAwait(false);
                                offset = 0;
                                if (batchCount > 0)
                                {
                                    AdvanceReliableFlushed(batchCount);
                                    pending -= batchCount;
                                    batchCount = 0;
                                }
                            }
                            message.Buffer.AsSpan(0, message.Length).CopyTo(batch.AsSpan(offset));
                            offset += message.Length;
                            if (!message.IsBinaryWire)
                                batch[offset++] = (byte)'\n';
                            batchCount++;
                        }
                        sent = true;
                    }
                    finally
                    {
                        message.Release();
                    }
                }

                if (offset > 0)
                {
                    await pipe.WriteAsync(batch.AsMemory(0, offset), ct).ConfigureAwait(false);
                    if (batchCount > 0)
                    {
                        AdvanceReliableFlushed(batchCount);
                        pending -= batchCount;
                        batchCount = 0;
                    }
                }


                if (!sent)
                    await _outboundSignal.WaitAsync(ct).ConfigureAwait(false);
            }
        }
        catch (Exception) when (!ct.IsCancellationRequested)
        {
            lock (_pipeGate)
                if (ReferenceEquals(_activePipe, pipe)) _writerFailed = true;
            try { pipe.Dispose(); } catch { }
            throw;
        }
        finally
        {
            if (pending > 0) AdvanceReliableFlushed(pending);
            ReleaseAllFlushWaiters();
            ArrayPool<byte>.Shared.Return(batch);
        }
    }

    private static async Task WriteLargeLineAsync(NamedPipeServerStream pipe, byte[] message, int length, CancellationToken ct)
    {
        var total = length + 1;
        var rented = ArrayPool<byte>.Shared.Rent(total);
        try
        {
            message.AsSpan(0, length).CopyTo(rented.AsSpan(0));
            rented[length] = (byte)'\n';
            await pipe.WriteAsync(rented.AsMemory(0, total), ct).ConfigureAwait(false);
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(rented);
        }
    }

    public void Detach()
    {
        NamedPipeServerStream? pipe;
        Task? acceptTask;
        lock (_pipeGate)
        {
            if (_detached) return;
            Volatile.Write(ref _detached, true);
            pipe = _activePipe;
            _activePipe = null;
            acceptTask = _acceptTask;
        }
        ReleaseAllFlushWaiters();
        _reliable.Writer.TryComplete();
        _control.Writer.TryComplete();
        try { _cts.Cancel(); } catch { }
        if (pipe is not null)
        {
            try { pipe.Dispose(); } catch { }
        }
        if (acceptTask is not null)
        {
            try { acceptTask.Wait(TimeSpan.FromSeconds(2)); } catch { }
        }
        _outboundSignal.Dispose();
        _cts.Dispose();
    }

    public void Dispose() => Detach();
}
