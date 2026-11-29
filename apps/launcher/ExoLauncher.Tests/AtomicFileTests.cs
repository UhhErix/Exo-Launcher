using System.Text;
using System.Text.Json;
using ExoLauncher.Helpers;

namespace ExoLauncher.Tests;

public sealed class AtomicFileTests : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-atomic-file-" + Guid.NewGuid().ToString("N"));

    public AtomicFileTests() => Directory.CreateDirectory(_dir);

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_dir, recursive: true); } catch { }
    }

    [Fact]
    public void WriteAllText_creates_parent_directory_and_leaves_no_temp_files()
    {
        var path = Path.Combine(_dir, "nested", "state.json");

        AtomicFile.WriteAllText(path, "{\"ok\":true}", flushToDisk: true);

        Assert.Equal("{\"ok\":true}", File.ReadAllText(path));
        Assert.Empty(Directory.GetFiles(Path.GetDirectoryName(path)!, "*.tmp"));
    }

    [Fact]
    public void WriteAllText_replaces_existing_file_and_writes_backup()
    {
        var path = Path.Combine(_dir, "keep.json");
        var backup = path + ".bak";
        AtomicFile.WriteAllText(path, "first");

        AtomicFile.WriteAllText(path, "second", flushToDisk: true, backupPath: backup);

        Assert.Equal("second", File.ReadAllText(path));
        Assert.Equal("first", File.ReadAllText(backup));
        Assert.Empty(Directory.GetFiles(_dir, "*.tmp"));
    }

    [Fact]
    public void Write_cleans_up_temp_file_and_preserves_target_when_writer_throws()
    {
        var path = Path.Combine(_dir, "data.json");
        AtomicFile.WriteAllText(path, "original");

        Assert.Throws<InvalidOperationException>(() =>
            AtomicFile.Write(path, stream =>
            {
                stream.Write("partial"u8);
                throw new InvalidOperationException("boom");
            }));

        Assert.Equal("original", File.ReadAllText(path));
        Assert.Empty(Directory.GetFiles(_dir, "*.tmp"));
    }

    [Fact]
    public void WriteAllText_preserves_requested_encoding()
    {
        var path = Path.Combine(_dir, "config.txt");

        AtomicFile.WriteAllText(path, "café", Encoding.Latin1);

        Assert.Equal("café", File.ReadAllText(path, Encoding.Latin1));
    }

    [Fact]
    public async Task WriteAllBytes_supports_concurrent_writers_without_temp_collisions()
    {
        var path = Path.Combine(_dir, "concurrent.bin");
        var tasks = Enumerable.Range(0, 16)
            .Select(i => Task.Run(() =>
            {
                for (var j = 0; j < 5; j++)
                {
                    try { AtomicFile.WriteAllBytes(path, Encoding.UTF8.GetBytes($"worker-{i}-{j}")); }
                    catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
                }
            }, TestContext.Current.CancellationToken))
            .ToArray();

        await Task.WhenAll(tasks);

        Assert.True(File.Exists(path));
        Assert.StartsWith("worker-", File.ReadAllText(path));
        Assert.Empty(Directory.GetFiles(_dir, "*.tmp"));
    }

    [Fact]
    public void WriteJson_round_trips_structured_payload()
    {
        var path = Path.Combine(_dir, "payload.json");
        var payload = new Dictionary<string, int> { ["a"] = 1, ["b"] = 2 };

        AtomicFile.WriteJson(path, payload, flushToDisk: true);

        var parsed = JsonSerializer.Deserialize<Dictionary<string, int>>(File.ReadAllText(path));
        Assert.NotNull(parsed);
        Assert.Equal(2, parsed!["b"]);
    }

    [Fact]
    public async Task WriteAllTextAsync_matches_WriteAllText_encoding_and_bom()
    {
        var ct = TestContext.Current.CancellationToken;
        var cases = new (string Name, Encoding? Encoding)[]
        {
            ("default", null),
            ("utf8-bom", Encoding.UTF8),
            ("utf16-le", Encoding.Unicode),
        };

        foreach (var (name, encoding) in cases)
        {
            var syncPath = Path.Combine(_dir, $"{name}-sync.txt");
            var asyncPath = Path.Combine(_dir, $"{name}-async.txt");
            const string sample = "Exo café — 日本語";

            AtomicFile.WriteAllText(syncPath, sample, encoding: encoding);
            await AtomicFile.WriteAllTextAsync(asyncPath, sample, cancellationToken: ct, encoding: encoding);

            Assert.Equal(File.ReadAllBytes(syncPath), File.ReadAllBytes(asyncPath));
        }

        Assert.Equal(new byte[] { 0xEF, 0xBB, 0xBF }, File.ReadAllBytes(Path.Combine(_dir, "utf8-bom-async.txt"))[..3]);
        Assert.NotEqual(0xEF, File.ReadAllBytes(Path.Combine(_dir, "default-async.txt"))[0]);
    }

    [Fact]
    public void WriteAllBytes_with_preserveMetadata_keeps_creation_time()
    {
        var path = Path.Combine(_dir, "note.md");
        AtomicFile.WriteAllText(path, "initial");
        var expectedCreatedUtc = new DateTime(2024, 5, 6, 7, 8, 9, DateTimeKind.Utc);
        File.SetCreationTimeUtc(path, expectedCreatedUtc);

        AtomicFile.WriteAllBytes(path, Encoding.UTF8.GetBytes("updated"), preserveMetadata: true);

        Assert.Equal("updated", File.ReadAllText(path));
        Assert.Equal(expectedCreatedUtc, File.GetCreationTimeUtc(path));
        Assert.Empty(Directory.GetFiles(_dir, "*.tmp"));
    }
}
