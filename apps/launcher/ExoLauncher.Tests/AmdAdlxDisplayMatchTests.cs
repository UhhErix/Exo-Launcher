using ExoLauncher.Helpers;

namespace ExoLauncher.Tests;

public sealed class AmdAdlxDisplayMatchTests
{
    private static byte[] MakeEdid(uint serial, int blocks = 1)
    {
        var bytes = new byte[blocks * 128];
        bytes[0] = 0x00;
        for (var i = 1; i <= 6; i++) bytes[i] = 0xFF;
        bytes[7] = 0x00;
        BitConverter.GetBytes(serial).CopyTo(bytes, 12);
        return bytes;
    }

    [Fact]
    public void MatchesEdid_matches_exact_hex_and_distinguishes_identical_monitors_by_serial()
    {
        var monitorA = MakeEdid(0x11223344);
        var monitorB = MakeEdid(0x55667788);
        var hexA = Convert.ToHexString(monitorA);

        Assert.True(AmdAdlx.MatchesEdid(hexA, monitorA));
        Assert.True(AmdAdlx.MatchesEdid(hexA.ToLowerInvariant(), monitorA));
        Assert.False(AmdAdlx.MatchesEdid(hexA, monitorB));
    }

    [Fact]
    public void MatchesEdid_matches_when_extension_block_lengths_differ_but_prefix_agrees()
    {
        var baseBlock = MakeEdid(0xAABBCCDD, blocks: 1);
        var extended = MakeEdid(0xAABBCCDD, blocks: 2);
        extended[128] = 0x02;

        Assert.True(AmdAdlx.MatchesEdid(Convert.ToHexString(extended), baseBlock));
        Assert.True(AmdAdlx.MatchesEdid(Convert.ToHexString(baseBlock), extended));
    }

    [Fact]
    public void MatchesEdid_rejects_short_malformed_or_missing_edid()
    {
        var valid = MakeEdid(0x01020304);

        Assert.False(AmdAdlx.MatchesEdid(null, valid));
        Assert.False(AmdAdlx.MatchesEdid("", valid));
        Assert.False(AmdAdlx.MatchesEdid("ZZZZ", valid));
        Assert.False(AmdAdlx.MatchesEdid("00FF", valid));
        Assert.False(AmdAdlx.MatchesEdid(Convert.ToHexString(valid), null));
        Assert.False(AmdAdlx.MatchesEdid(Convert.ToHexString(valid), new byte[64]));
    }
}
