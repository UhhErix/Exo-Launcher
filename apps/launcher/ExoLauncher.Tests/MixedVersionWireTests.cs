using System.Buffers.Binary;
using System.IO.Pipes;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class MixedVersionWireTests
{
    private const ulong Release041Hash = 0xbfe6f3788064c569UL;

    private const ushort OldUiFlags = ExoWireCodec.FlagUseSchemaIds | ExoWireCodec.FlagBinaryHotCodecs;

    [Theory]
    [InlineData(Release041Hash)]
    [InlineData(0x22d7795d8942d96bUL)]
    public async Task AnOldUiIsRefusedAtHelloAndNeverReachesBootstrapOrAnEvent(ulong priorHash)
    {
        var ct = TestContext.Current.CancellationToken;
        Assert.NotEqual(ExoWireSchema.SchemaHash, priorHash);

        var pipeName = $"exo-wire-mixed-{Guid.NewGuid():N}";
        using var transport = new NamedPipeHostTransport(pipeName);
        var handedToAHandler = 0;
        transport.WireRequestReceived += req =>
        {
            Interlocked.Increment(ref handedToAHandler);
            try
            {
                transport.PostWireResponse(req.ReqId, req.MethodId, ok: true,
                    req.MethodName == "shell.bootstrap"
                        ? WireLayoutGoldenTests.BootstrapWith(WireLayoutGoldenTests.LibraryWithIdleProgress())
                        : WireLayoutGoldenTests.LibraryWithIdleProgress(),
                    error: null);
            }
            finally
            {
                req.Dispose();
            }
        };
        transport.Start();

        using var client = new NamedPipeClientStream(".", pipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
        await client.ConnectAsync(5000, ct);
        await client.WriteAsync(BuildHelloFrame(priorHash, OldUiFlags), ct);

        var ack = new byte[ExoWireCodec.HeaderLen + ExoWireCodec.HelloPayloadLen];
        await client.ReadExactlyAsync(ack, ct);
        Assert.True(ExoWireFrameHeader.TryRead(ack, out var ackHdr));
        Assert.Equal(ExoWireFrameKind.HelloAck, ackHdr.Kind);
        Assert.Equal(ExoWireCodec.HelloStatusSchemaMismatch, ack[ExoWireCodec.HeaderLen + 1]);
        Assert.Equal(ExoWireCodec.HelloRefusedVersion, ack[ExoWireCodec.HeaderLen]);
        Assert.Equal(ExoWireSchema.SchemaHash, BinaryPrimitives.ReadUInt64LittleEndian(ack.AsSpan(ExoWireCodec.HeaderLen + 8)));
        Assert.False(transport.UseSchemaIds);
        Assert.False(transport.UseBinaryHotCodecs);
        Assert.False(transport.IsBinaryWireActive);

        Assert.Equal("UnsupportedVersion(0)", OldUiHelloVerdict(ack));

        await TryWriteClientFrameAsync(client, ExoWireSchema.MethodShellBootstrap, 4, [(byte)ExoWireEncoding.Empty], ct);
        Assert.True(await EndsWithoutAFrameAsync(client, ct), "the host must close a refused connection, not answer a request");
        transport.PostWireEvent("install.progress", WireLayoutGoldenTests.ActiveTransfer());
        Assert.True(await EndsWithoutAFrameAsync(client, ct), "no event may reach a refused connection");
        Assert.Equal(0, Volatile.Read(ref handedToAHandler));
    }

    [Fact]
    public async Task AMatchedUiStillGetsTheIdleLibraryBootstrapAndActiveTransfer()
    {
        var ct = TestContext.Current.CancellationToken;

        var pipeName = $"exo-wire-matched-{Guid.NewGuid():N}";
        using var transport = new NamedPipeHostTransport(pipeName);
        transport.WireRequestReceived += req =>
        {
            try
            {
                if (req.MethodName == "shell.bootstrap")
                {
                    transport.PostWireResponse(req.ReqId, req.MethodId, ok: true,
                        WireLayoutGoldenTests.BootstrapWith(WireLayoutGoldenTests.LibraryWithIdleProgress()), error: null);
                }
                else
                {
                    transport.PostWireResponse(req.ReqId, req.MethodId, ok: true,
                        WireLayoutGoldenTests.LibraryWithIdleProgress(), error: null);
                }
            }
            finally
            {
                req.Dispose();
            }
        };
        transport.Start();

        using var client = new NamedPipeClientStream(".", pipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
        await client.ConnectAsync(5000, ct);
        await client.WriteAsync(BuildHelloFrame(ExoWireSchema.SchemaHash, OldUiFlags), ct);

        var ack = new byte[ExoWireCodec.HeaderLen + ExoWireCodec.HelloPayloadLen];
        await client.ReadExactlyAsync(ack, ct);
        Assert.True(ExoWireFrameHeader.TryRead(ack, out var ackHdr));
        Assert.Equal(ExoWireFrameKind.HelloAck, ackHdr.Kind);
        Assert.Equal(ExoWireCodec.HelloStatusOk, ack[ExoWireCodec.HeaderLen + 1]);
        Assert.Equal(ExoWireCodec.WireVersion, ack[ExoWireCodec.HeaderLen]);
        Assert.Null(OldUiHelloVerdict(ack));
        Assert.True(transport.UseSchemaIds);
        Assert.True(transport.UseBinaryHotCodecs);

        await WriteClientFrameAsync(client, ExoWireSchema.MethodLibraryGet, 3, [(byte)ExoWireEncoding.BinaryTyped, 0x01], ct);
        Assert.Equal(
            FrameBytes(ExoWireCodec.EncodeResponseFrame(3, ExoWireSchema.MethodLibraryGet, ok: true,
                WireLayoutGoldenTests.LibraryWithIdleProgress(), error: null, useBinaryHotCodecs: true)),
            await ReadClientFrameBytesAsync(client, ct));

        await WriteClientFrameAsync(client, ExoWireSchema.MethodShellBootstrap, 4, [(byte)ExoWireEncoding.Empty], ct);
        Assert.Equal(
            FrameBytes(ExoWireCodec.EncodeResponseFrame(4, ExoWireSchema.MethodShellBootstrap, ok: true,
                WireLayoutGoldenTests.BootstrapWith(WireLayoutGoldenTests.LibraryWithIdleProgress()), error: null, useBinaryHotCodecs: true)),
            await ReadClientFrameBytesAsync(client, ct));

        transport.PostWireEvent("install.progress", WireLayoutGoldenTests.ActiveTransfer());
        Assert.Equal(
            FrameBytes(ExoWireCodec.EncodeEventFrame("install.progress", WireLayoutGoldenTests.ActiveTransfer(),
                useSchemaIds: true, useBinaryHotCodecs: true)),
            await ReadClientFrameBytesAsync(client, ct));
    }

    private static string? OldUiHelloVerdict(byte[] ack)
    {
        Assert.True(ExoWireFrameHeader.TryRead(ack, out var hdr));
        Assert.Equal(ExoWireFrameKind.HelloAck, hdr.Kind);
        Assert.Equal((uint)ExoWireCodec.HelloPayloadLen, hdr.PayloadLen);
        var negotiatedVersion = ack[ExoWireCodec.HeaderLen];
        return negotiatedVersion == ExoWireCodec.WireVersion ? null : $"UnsupportedVersion({negotiatedVersion})";
    }

    private static byte[] BuildHelloFrame(ulong schemaHash, ushort flags)
    {
        var buf = new byte[ExoWireCodec.HeaderLen + ExoWireCodec.HelloPayloadLen];
        new ExoWireFrameHeader(ExoWireCodec.WireVersion, ExoWireFrameKind.Hello, 0, 0, ExoWireCodec.HelloPayloadLen).WriteTo(buf);
        buf[ExoWireCodec.HeaderLen] = ExoWireCodec.WireVersion;
        buf[ExoWireCodec.HeaderLen + 1] = ExoWireCodec.WireVersion;
        BinaryPrimitives.WriteUInt16LittleEndian(buf.AsSpan(ExoWireCodec.HeaderLen + 2), flags);
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(ExoWireCodec.HeaderLen + 4), ExoWireCodec.MaxFrameBytes);
        BinaryPrimitives.WriteUInt64LittleEndian(buf.AsSpan(ExoWireCodec.HeaderLen + 8), schemaHash);
        return buf;
    }

    private static async Task WriteClientFrameAsync(Stream stream, ushort methodId, ulong reqId, byte[] payload, CancellationToken ct)
    {
        var hdrBuf = new byte[ExoWireCodec.HeaderLen];
        new ExoWireFrameHeader(ExoWireCodec.WireVersion, ExoWireFrameKind.Request, methodId, reqId, (uint)payload.Length).WriteTo(hdrBuf);
        await stream.WriteAsync(hdrBuf, ct);
        await stream.WriteAsync(payload, ct);
        await stream.FlushAsync(ct);
    }

    private static async Task TryWriteClientFrameAsync(Stream stream, ushort methodId, ulong reqId, byte[] payload, CancellationToken ct)
    {
        try
        {
            await WriteClientFrameAsync(stream, methodId, reqId, payload, ct);
        }
        catch (IOException) { }
    }

    private static async Task<bool> EndsWithoutAFrameAsync(Stream stream, CancellationToken ct)
    {
        using var watchdog = CancellationTokenSource.CreateLinkedTokenSource(ct);
        watchdog.CancelAfter(TimeSpan.FromSeconds(5));
        var probe = new byte[1];
        try
        {
            var read = await stream.ReadAsync(probe, watchdog.Token);
            return read == 0;
        }
        catch (IOException) { return true; }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested) { return false; }
    }

    private static byte[] FrameBytes(ExoWireOutboundFrame frame)
    {
        var bytes = frame.Buffer.AsSpan(0, frame.Length).ToArray();
        frame.Release();
        return bytes;
    }

    private static async Task<byte[]> ReadClientFrameBytesAsync(Stream stream, CancellationToken ct)
    {
        using var watchdog = CancellationTokenSource.CreateLinkedTokenSource(ct);
        watchdog.CancelAfter(TimeSpan.FromSeconds(10));
        var hdrBuf = new byte[ExoWireCodec.HeaderLen];
        await stream.ReadExactlyAsync(hdrBuf, watchdog.Token);
        Assert.True(ExoWireFrameHeader.TryRead(hdrBuf, out var hdr));
        Assert.NotEqual(0u, hdr.PayloadLen);
        var frame = new byte[ExoWireCodec.HeaderLen + hdr.PayloadLen];
        hdrBuf.CopyTo(frame, 0);
        if (hdr.PayloadLen > 0) await stream.ReadExactlyAsync(frame.AsMemory(ExoWireCodec.HeaderLen), watchdog.Token);
        return frame;
    }
}
