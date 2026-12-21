namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private enum DeliveryResult { Retry, Delivered, Retired }

    private readonly record struct LibraryRequest(string Id, ulong WireId, ushort MethodId, bool IsWire, double ElapsedMs);

    private sealed class LibraryFrame : IDisposable
    {
        private readonly ClientSession _session;
        private readonly LibraryProjection _projection;
        private readonly LibraryRequest? _request;
        private readonly string? _json;
        private readonly LibraryResponseDto? _duplicate;
        private ExoWireOutboundFrame _frame;
        private RpcTrace? _trace;

        internal LibraryFrame(ClientSession session, LibraryProjection projection, LibraryRequest? request = null,
            ShellBootstrapDto? bootstrap = null, bool suppressRepeat = false)
        {
            _session = session;
            _projection = projection;
            _request = request;
            var library = projection.Payload;
            if (suppressRepeat && Volatile.Read(ref session.LastLibrary) is { } prior && library.SameUpdateAs(prior))
            {
                _duplicate = prior;
                return;
            }
            object value = bootstrap is null ? library : BuildShellBootstrapResponse(
                bootstrap.ArtBase, bootstrap.Settings, library, bootstrap.MusicPlayback);
            if (session.Transport is not NamedPipeHostTransport pipe)
            {
                _json = request is { } rpc ? ExoBridgeProtocol.SerializeResponse(rpc.Id, true, value, null)
                    : ExoBridgeProtocol.SerializeEvent("library.updated", value);
                return;
            }
            if (request?.IsWire ?? pipe.IsBinaryWireActive)
            {
                _frame = request is { } rpc
                    ? ExoWireCodec.EncodeResponseFrame(rpc.WireId, rpc.MethodId, true, value, null, pipe.UseBinaryHotCodecs)
                    : ExoWireCodec.EncodeEventFrame("library.updated", value, pipe.UseSchemaIds, pipe.UseBinaryHotCodecs);
                return;
            }
            var bytes = NamedPipeHostTransport.SanitizeNdjsonLine(request is { } json
                ? ExoBridgeProtocol.SerializeResponseUtf8(json.Id, true, value, null)
                : ExoBridgeProtocol.SerializeEventUtf8("library.updated", value));
            _frame = new ExoWireOutboundFrame(bytes, bytes.Length, pooled: false, isBinaryWire: false);
        }

        internal DeliveryResult Deliver(WebHostBridge bridge, bool allowNewCovers, bool initial = false)
        {
            var session = _session;
            var transport = session.Transport;
            if (!ReferenceEquals(bridge._delivery.Find(transport), session)) return DeliveryResult.Retired;
            if (!bridge._services.Library.IsCurrentLibrary(_projection.Source, allowNewCovers)) return DeliveryResult.Retry;
            if (_projection.Order < session.LibraryOrder)
                return initial || _request is not null ? DeliveryResult.Retry : DeliveryResult.Delivered;
            if (_request is null && !initial && session.PreparingReplies > 0)
            {
                session.NeedsLibraryPush = true;
                return DeliveryResult.Delivered;
            }
            if (_duplicate is not null)
            {
                if (!ReferenceEquals(_duplicate, session.LastLibrary)) return DeliveryResult.Retry;
                session.LibraryOrder = _projection.Order;
                return DeliveryResult.Delivered;
            }
            try
            {
                if (transport is NamedPipeHostTransport pipe)
                {
                    if (session.Generation is not { } generation) return DeliveryResult.Retired;
                    var frame = _frame;
                    _frame = default;
                    if (!pipe.TryPostPrepared(frame, generation)) return DeliveryResult.Retired;
                }
                else transport.PostJson(_json!);
            }
            catch (Exception ex)
            {
                AppLog.Debug($"Could not post library: {ex.GetType().Name}");
                return DeliveryResult.Retired;
            }
            session.LastLibrary = _projection.Payload;
            session.LibraryOrder = _projection.Order;
            if (bridge._trace.IsEnabled) _trace = bridge._trace;
            return DeliveryResult.Delivered;
        }

        public void Dispose()
        {
            _frame.Release();
            _frame = default;
            if (_trace is not { } trace) return;
            _trace = null;
            try
            {
                var client = RpcTrace.ClientKind(_session.Transport);
                if (_request is { } request) trace.RecordReply(client, request.Id, true, request.ElapsedMs);
                else trace.RecordEvent(client, "library.updated", _projection.Payload);
            }
            catch (Exception ex) { AppLog.Debug($"Could not trace library delivery: {ex.GetType().Name}"); }
        }
    }

    private DeliveryResult WithCurrentLibrary(LibraryProjection projection, bool allowNewCovers,
        Func<DeliveryResult> deliver, CancellationToken ct = default) =>
        WithCurrentVersion(projection.Source, allowNewCovers,
            () => _services.Library.RevalidateBroadcast(projection.Source, allowNewCovers), deliver, ct);

    private DeliveryResult WithCurrentVersion(LibraryService.LibraryVersion version, bool allowNewCovers,
        Func<bool> revalidate, Func<DeliveryResult> deliver, CancellationToken ct = default)
    {
        var library = _services.Library;
        while (!_detached)
        {
            ct.ThrowIfCancellationRequested();
            if (!revalidate()) return DeliveryResult.Retry;
            if (!Monitor.TryEnter(_broadcastGate))
            {
                while (!Monitor.TryEnter(_broadcastGate, 100)) ct.ThrowIfCancellationRequested();
                Monitor.Exit(_broadcastGate);
                continue;
            }
            try
            {
                if (_detached) return DeliveryResult.Retired;
                ct.ThrowIfCancellationRequested();
                if (!library.IsCurrentLibrary(version, allowNewCovers)) return DeliveryResult.Retry;
                return deliver();
            }
            finally { Monitor.Exit(_broadcastGate); }
        }
        return DeliveryResult.Retired;
    }

    private Task PostSuccessAsync(ClientSession session, LibraryRequest request, object? result, bool control,
        CancellationToken ct)
    {
        var bootstrap = result as ShellBootstrapDto;
        if ((bootstrap?.Library ?? result) is not LibraryProjection projection)
        {
            PostResponseCore(request.Id, request.WireId, request.MethodId, request.IsWire, ok: true, result: result,
                elapsedMs: request.ElapsedMs, control: control);
            return Task.CompletedTask;
        }
        return _rpcWork.DeliverLibraryAsync(() =>
        {
            lock (_broadcastGate)
            {
                if (_detached || !ReferenceEquals(_delivery.Find(session.Transport), session)) return false;
                session.PreparingReplies++;
            }
            try
            {
                for (var attempt = 0; attempt < 4; attempt++)
                {
                    ct.ThrowIfCancellationRequested();
                    if (attempt > 0) projection = CurrentLibraryProjection(reply: true, projection.SkipExternal);
                    using var frame = new LibraryFrame(session, projection, request, bootstrap);
                    var allowNewCovers = attempt > 0;
                    var sent = WithCurrentLibrary(projection, allowNewCovers, () => frame.Deliver(this, allowNewCovers), ct);
                    if (sent == DeliveryResult.Retry) continue;
                    if (sent == DeliveryResult.Delivered && !_services.Library.IsCurrentLibrary(projection.Source))
                        OnLibraryUpdated();
                    return sent == DeliveryResult.Delivered;
                }
                throw new UserFacingException("The library changed while loading. Try again.");
            }
            finally
            {
                var push = false;
                lock (_broadcastGate)
                {
                    if (--session.PreparingReplies == 0 && session.NeedsLibraryPush)
                    {
                        session.NeedsLibraryPush = false;
                        push = true;
                    }
                }
                if (push && !_detached) OnLibraryUpdated();
            }
        }, ct);
    }

    private DeliveryResult PublishLibraryUpdate(LibraryProjection projection, bool allowNewCovers)
    {
        var targets = Volatile.Read(ref _delivery);
        using var first = targets.Current is { } original
            ? new LibraryFrame(original, projection, suppressRepeat: true) : null;
        using var next = targets.CandidateActive && targets.Next is { } candidate
            ? new LibraryFrame(candidate, projection, suppressRepeat: true) : null;
        return WithCurrentLibrary(projection, allowNewCovers, () =>
        {
            if (!ReferenceEquals(targets, _delivery)) return DeliveryResult.Retry;
            if (first?.Deliver(this, allowNewCovers) == DeliveryResult.Retry ||
                next?.Deliver(this, allowNewCovers) == DeliveryResult.Retry) return DeliveryResult.Retry;
            CollectHandoverEvent("library.updated", projection);
            return DeliveryResult.Delivered;
        });
    }

    private LibraryProjection ReplayLibrary(LibraryProjection fallback)
    {
        if (_handoverEvents.LastOrDefault(item => item.Name == "library.updated").Data is LibraryProjection queued &&
            (fallback.Source.Publication is null || queued.Order > fallback.Order) &&
            _services.Library.IsCurrentLibrary(queued.Source)) return queued;
        return fallback;
    }

    private DeliveryResult ReplayHandover(ClientSession candidate, LibraryProjection fallback,
        List<(string Name, object? Data)> complete, bool allowNewCovers)
    {
        for (var pass = 0; pass < 3; pass++)
        {
            LibraryProjection projection;
            lock (_broadcastGate) projection = ReplayLibrary(fallback);
            using var frame = new LibraryFrame(candidate, projection);
            var replaced = false;
            var sent = WithCurrentLibrary(projection, allowNewCovers, () =>
            {
                if (!ReferenceEquals(_delivery.Next, candidate)) return DeliveryResult.Retired;
                if (_delivery.CandidateActive) return candidate.Connected ? DeliveryResult.Delivered : DeliveryResult.Retired;
                if (!ReferenceEquals(ReplayLibrary(fallback), projection))
                {
                    replaced = true;
                    return DeliveryResult.Retry;
                }
                var delivered = frame.Deliver(this, allowNewCovers, initial: true);
                if (delivered != DeliveryResult.Delivered) return delivered;
                _handoverEvents.RemoveAll(item => item.Name == "library.updated" &&
                    (item.Data is LibraryProjection || projection.Source.Publication is not null));
                foreach (var (name, data) in BuildReadyStateEvents(complete, _handoverEvents))
                    if (!PostSessionEvent(candidate, name, data, initial: true)) return DeliveryResult.Retired;
                if (_detached || !ReferenceEquals(_delivery.Next, candidate) || !candidate.Connected)
                    return DeliveryResult.Retired;
                _handoverCollecting = false;
                _handoverEvents.Clear();
                Volatile.Write(ref _delivery, _delivery with { CandidateActive = true });
                return DeliveryResult.Delivered;
            });
            if (replaced) continue;
            if (sent == DeliveryResult.Delivered && !_services.Library.IsCurrentLibrary(projection.Source))
                OnLibraryUpdated();
            return sent;
        }
        return DeliveryResult.Retry;
    }
}
