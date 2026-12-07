using System.Net;
using System.Net.Sockets;
using ExoLauncher.Services.DiscordClient.Voice;
using Xunit;

namespace ExoLauncher.Tests;

public sealed class VoiceTransportLifetimeTests
{
    private static byte[] Key() => [.. Enumerable.Range(0, 32).Select(i => (byte)(i * 11))];

    [Fact]
    public async Task APacketStillArrivingWhenTheStreamClosesIsDroppedNotThrown()
    {
        using var server = new UdpClient(new IPEndPoint(IPAddress.Loopback, 0));
        var port = ((IPEndPoint)server.Client.LocalEndPoint!).Port;
        var transport = new VoiceTransport("127.0.0.1", port, 1234);
        transport.Start(VoiceTransport.Aes, Key());
        transport.Send([.. Enumerable.Range(0, 120).Select(i => (byte)i)]);
        var wire = (await server.ReceiveAsync(TestContext.Current.CancellationToken).AsTask().WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken)).Buffer;

        await transport.DisposeAsync();

        var heard = 0;
        transport.Received += _ => heard++;
        transport.Handle(wire, new byte[4096]);
        Assert.Equal(0, heard);
        Assert.False(transport.Started);
    }

    [Fact]
    public void ClosingWhilePacketsArriveLeavesNoUnobservedFailure()
    {
        var unobserved = 0;
        void Observed(object? sender, UnobservedTaskExceptionEventArgs e) { Interlocked.Increment(ref unobserved); e.SetObserved(); }
        TaskScheduler.UnobservedTaskException += Observed;
        try
        {
            using var server = new UdpClient(new IPEndPoint(IPAddress.Loopback, 0));
            var port = ((IPEndPoint)server.Client.LocalEndPoint!).Port;
            var packet = new byte[] { 0x80, 0x78, 0, 1, 0, 0, 0, 0, 0, 0, 4, 210, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 0, 0, 0, 1 };
            for (var round = 0; round < 40; round++)
            {
                var transport = new VoiceTransport("127.0.0.1", port, (uint)(1000 + round));
                transport.Start(VoiceTransport.Aes, Key());
                for (var packetRound = 0; packetRound < 8; packetRound++) transport.Send(packet);
                transport.Dispose();
                for (var late = 0; late < 8; late++) transport.Handle(packet, new byte[4096]);
            }
        }
        finally { TaskScheduler.UnobservedTaskException -= Observed; }

        for (var pass = 0; pass < 4 && Volatile.Read(ref unobserved) == 0; pass++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
        }
        Assert.Equal(0, unobserved);
    }
}
