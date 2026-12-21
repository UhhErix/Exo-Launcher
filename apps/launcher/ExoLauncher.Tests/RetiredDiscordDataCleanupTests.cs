using System.Diagnostics;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class RetiredDiscordDataCleanupTests : IDisposable
{
    private readonly string _fixture = Path.Combine(Path.GetTempPath(), "exo-discord-retirement-" + Guid.NewGuid().ToString("N"));
    private string Data => Path.Combine(_fixture, "data");

    [Fact]
    public void RemovesOnlyTheRetiredDataAndOnlyOnce()
    {
        string[] retired = ["discord-accounts.bin", "Discord-Client.bin", "friend-link-user.bin", "friend-link-other.bin"];
        string[] kept = ["settings.json", "discord-host.json", "discord-client.bin.tmp", "friend-link-user.json", "elsewhere/friend-link-user.bin", "voice.txt", "DiscordHost/keep"];
        foreach (var name in retired.Concat(kept).Concat(["discord/cache", "voice/models/model"]))
            Write(Data, name);

        RetiredDiscordDataCleanup.Run(Data);

        Assert.All(retired, name => Assert.False(File.Exists(Path.Combine(Data, name)), name));
        Assert.False(Directory.Exists(Path.Combine(Data, "discord")));
        Assert.False(Directory.Exists(Path.Combine(Data, "voice")));
        Assert.All(kept, name => Assert.Equal("fixture", File.ReadAllText(Path.Combine(Data, name))));

        Write(Data, "discord-client.bin");
        RetiredDiscordDataCleanup.Run(Data);
        Assert.True(File.Exists(Path.Combine(Data, "discord-client.bin")));
    }

    [Theory]
    [InlineData("discord")]
    [InlineData("voice/nested")]
    public void LeavesReparsePointsAndTheirTargetsAlone(string linkName)
    {
        var outside = Path.Combine(_fixture, "official-app");
        Write(outside, "settings.json");
        var link = Path.Combine(Data, linkName);
        Directory.CreateDirectory(Path.GetDirectoryName(link)!);
        Junction(link, outside);
        Write(Data, "discord-accounts.bin");

        RetiredDiscordDataCleanup.Run(Data);

        Assert.False(File.Exists(Path.Combine(Data, "discord-accounts.bin")));
        Assert.True((File.GetAttributes(link) & FileAttributes.ReparsePoint) != 0);
        Assert.Equal("fixture", File.ReadAllText(Path.Combine(outside, "settings.json")));

        DeletionGate.DeleteDirectory(link);
        Write(Data, "discord-client.bin");
        RetiredDiscordDataCleanup.Run(Data);
        Assert.False(File.Exists(Path.Combine(Data, "discord-client.bin")));
    }

    [Fact]
    public void DoesNotCleanThroughAReparsePointAboveTheRoot()
    {
        var outside = Path.Combine(_fixture, "outside");
        Write(outside, "data/discord-client.bin");
        var link = Path.Combine(_fixture, "link");
        Junction(link, outside);

        RetiredDiscordDataCleanup.Run(Path.Combine(link, "data"));

        Assert.True(File.Exists(Path.Combine(outside, "data", "discord-client.bin")));
    }

    private static void Write(string root, string name)
    {
        var path = Path.Combine(root, name);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllText(path, "fixture");
    }

    private static void Junction(string path, string target)
    {
        using var command = Process.Start(new ProcessStartInfo("cmd.exe", $"/d /c mklink /J \"{path}\" \"{target}\"")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
        })!;
        command.WaitForExit();
        Assert.Equal(0, command.ExitCode);
    }

    public void Dispose()
    {
        if (Directory.Exists(_fixture)) DeletionGate.DeleteDirectory(_fixture, recursive: true);
    }
}
