using ExoLauncher.Services.DiscordClient.Voice;
using Xunit;

namespace ExoLauncher.Tests;

public sealed class WatchedStreamCodecTests
{
    private static byte[] Frame(params byte[][] nals) => [.. nals.SelectMany(n => new byte[] { 0, 0, 0, 1 }.Concat(n))];

    private static byte[] Big(int type, int size)
    {
        var b = new byte[size];
        b[0] = (byte)(type << 1);
        b[1] = 1;
        for (var i = 2; i < size; i++) b[i] = (byte)(i % 200 + 2);
        return b;
    }

    [Fact]
    public void ThePayloadTypesDiscordNamesForEachCodecAreTheOnesThisClientReads()
    {
        Assert.Equal(101, H264Rtp.PayloadType);
        Assert.Equal(102, H264Rtp.RtxPayloadType);
        Assert.Equal(103, H265Rtp.PayloadType);
        Assert.Equal(104, H265Rtp.RtxPayloadType);
        Assert.NotEqual(H264Rtp.RtxPayloadType, H265Rtp.RtxPayloadType);
        Assert.NotEqual(H264Rtp.PayloadType, H265Rtp.PayloadType);
    }

    [Fact]
    public void AnH265KeyFrameSurvivesPacketizingAndReassemblyWhole()
    {
        var key = Frame(Big(32, 24), Big(33, 44), Big(34, 7), Big(19, 12000));
        var packets = H265Rtp.Packetize(key);
        Assert.True(packets.Count > 4);
        Assert.All(packets, p => Assert.True(p.Length <= 1100));

        var receiver = new H264Rtp.H264Receiver(hevc: true);
        Assert.True(receiver.Hevc);
        var frames = new List<byte[]>();
        receiver.Frame += (_, frame) => frames.Add(frame);
        receiver.Add(65_500, 1000, marker: true, H265Rtp.Packetize(Frame(Big(1, 12)))[0], 0);
        ushort sequence = 65_501;
        foreach (var packet in packets)
        {
            var last = packet == packets[^1];
            receiver.Add(sequence++, 3000, last, packet, 10);
        }
        Assert.Single(frames);
        Assert.Equal(key, frames[0]);
        Assert.True(H265Rtp.IsKeyframe(frames[0]));
        Assert.Equal("32:24 33:44 34:7 19:12000", H265Rtp.Describe(frames[0]));
    }

    [Fact]
    public void AnH264KeyFrameSurvivesTheSameWay()
    {
        var slice = new byte[5000];
        slice[0] = 0x65;
        for (var i = 1; i < slice.Length; i++) slice[i] = (byte)(i % 200 + 2);
        var key = Frame([0x67, 0x64, 0x00, 0x1f], [0x68, 0xee, 0x3c, 0x80], slice);
        var packets = H264Rtp.Packetize(key);
        var receiver = new H264Rtp.H264Receiver();
        var frames = new List<byte[]>();
        receiver.Frame += (_, frame) => frames.Add(frame);
        receiver.Add(0, 1000, marker: true, H264Rtp.Packetize(Frame([0x41, 7]))[0], 0);
        ushort sequence = 1;
        foreach (var packet in packets) receiver.Add(sequence++, 3000, packet == packets[^1], packet, 10);
        Assert.Single(frames);
        Assert.Equal(key, frames[0]);
        Assert.True(H264Rtp.IsKeyframe(frames[0]));
    }

    [Fact]
    public void AResentPacketCarriesTheOriginalSequenceAndTheCodecOfItsOwnPayloadType()
    {
        var original = Frame(Big(19, 40));
        var packets = H265Rtp.Packetize(original);
        var resent = new byte[1 + 1 + packets[0].Length];
        resent[0] = 0x12;
        resent[1] = 0x34;
        packets[0].CopyTo(resent, 2);
        Assert.Equal(((ushort)0x1234, 2), VoiceConnection.Resent(resent));
        Assert.Null(VoiceConnection.Resent([1, 2]));
    }
}
