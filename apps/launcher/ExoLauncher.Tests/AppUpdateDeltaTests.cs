using System.Net;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways the file-level update could fail (AppUpdateService.Delta):
/// - files.json or files.pack is taken from a host other than Exo's update address, from another tag, or with a query;
/// - it runs when it must not: Exo not in its installed folder, no installer record or revision, the release's installer
///   changed, a game runs, the last try at this version failed, or the changed files are no smaller than the installer;
/// - a server that ignores the range (a whole 200), sends another range, or corrupt bytes still gets a new folder built;
///   any failure leaves a staging folder behind, touches the installed folder, or skips the full installer fallback;
/// - the new folder misses a new file, keeps a deleted one, copies an unchanged file instead of linking it, or lacks Setup's files;
/// - skipping versions compares with the release before instead of what is installed;
/// - the swap renames the old folder when the staged one fails its payload check, or loses the old folder when the second
///   rename fails.
/// The end-to-end case builds two releases' files from fake app folders, serves them from a local HTTP server with byte
/// ranges (Exo's own URLs, rewritten to the server below the HTTP client), and updates one to the other through InstallAsync.
/// </summary>
public sealed class AppUpdateDeltaTests : IDisposable
{
    private const string Revision = "2222222222222222222222222222222222222222222222222222222222222222";
    private const string Address = "https://updates.getexo.app/v1/launcher/";
    private readonly string _root = Path.Combine(Path.GetTempPath(), "ExoLauncher-delta-" + Guid.NewGuid().ToString("N"));

    public AppUpdateDeltaTests() => Directory.CreateDirectory(_root);

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_root, recursive: true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
    }

    private static JsonElement Json(string text) => JsonDocument.Parse(text).RootElement;

    /// <summary>JSON written with single quotes, so it reads inside a C# string.</summary>
    private static string Q(string json) => json.Replace('\'', '"');

    [Fact]
    public void TakesTheFileListOnlyAsExoBuildsItOnItsAddress()
    {
        var offer = AppUpdateService.ReadDeltaOffer(Json(Q($"{{'files':{{'setup':'x','manifest':'{Address}v3.27.0/files.json','pack':'{Address}v3.27.0/files.pack'}}}}")), "v3.27.0");
        Assert.Null(offer);

        // The download/ form too, and the address's checks for files.json.
        var sha = new string('c', 64);
        offer = AppUpdateService.ReadDeltaOffer(Json(Q($"{{'files':['{Address}download/v3.27.0/files.json','{Address}download/v3.27.0/files.pack'],'checks':{{'filesJson':{{'size':12,'sha256':'{sha}'}}}}}}")), "v3.27.0");
        Assert.Equal(Address + "download/v3.27.0/files.pack", offer!.PackUrl);
        Assert.Equal((12L, sha), (offer.ManifestSize!.Value, offer.ManifestSha256!));

        // As the exo-updates Worker answers: files.filesJson and files.filesPack, each with its check.
        offer = AppUpdateService.ReadDeltaOffer(Json(Q($"{{'files':{{'setup':'{Address}download/v3.27.0/ExoLauncher-Setup.exe','filesJson':'{Address}download/v3.27.0/files.json','filesPack':'{Address}download/v3.27.0/files.pack'}},'checks':{{'filesJson':{{'name':'files.json','size':12,'sha256':'{sha}'}},'filesPack':{{'name':'files.pack','size':99,'sha256':'{sha}'}}}}}}")), "v3.27.0");
        Assert.Equal((12L, 99L), (offer!.ManifestSize!.Value, offer.PackSize!.Value));
        Assert.Equal(sha, offer.PackSha256);

        foreach (var bad in new[]
                 {
                     "https://evil.example/v1/launcher/v3.27.0/files.json",
                     "http://updates.getexo.app/v1/launcher/v3.27.0/files.json",
                     Address + "v3.26.0/files.json",
                     Address + "v3.27.0/files.json?x=1",
                     "https://updates.getexo.app:8443/v1/launcher/v3.27.0/files.json",
                     "https://user@updates.getexo.app/v1/launcher/v3.27.0/files.json",
                     Address + "v3.27.0/../v3.27.0/files.jsonx",
                 })
            Assert.Null(AppUpdateService.ReadDeltaOffer(Json(Q($"{{'files':{{'manifest':'{bad}','pack':'{Address}v3.27.0/files.pack'}}}}")), "v3.27.0"));
        Assert.Null(AppUpdateService.ReadDeltaOffer(Json(Q($"{{'files':{{'manifest':'{Address}v3.27.0/files.json'}}}}")), "v3.27.0"));
        Assert.Null(AppUpdateService.ReadDeltaOffer(Json("""{"tag":"v3.27.0"}"""), "v3.27.0"));

        var betaOffer = AppUpdateService.ReadDeltaOffer(Json(Q($"{{'files':{{'filesJson':'{Address}download/v0.1.1/files.json','filesPack':'{Address}download/v0.1.1/files.pack'}},'checks':{{'filesJson':{{'name':'files.json','size':12,'sha256':'{sha}'}},'filesPack':{{'name':'files.pack','size':99,'sha256':'{sha}'}}}}}}")), "v0.1.1");
        Assert.NotNull(betaOffer);
        Assert.Equal(Address + "download/v0.1.1/files.json", betaOffer.ManifestUrl);
        Assert.Equal(Address + "download/v0.1.1/files.pack", betaOffer.PackUrl);
    }

    [Fact]
    public void FallsBackToTheInstallerWhenTheInstallCantTakeFiles()
    {
        var install = @"C:\Users\x\AppData\Local\ExoLauncher";
        var app = install + @"\app";
        Assert.Null(AppUpdateService.DeltaRefusal(app + @"\", install, (app, Revision), null, "3.27.0"));
        Assert.NotNull(AppUpdateService.DeltaRefusal(@"C:\src\bin\Debug", install, (app, Revision), null, "3.27.0"));
        Assert.NotNull(AppUpdateService.DeltaRefusal(app, install, (null, Revision), null, "3.27.0"));
        Assert.NotNull(AppUpdateService.DeltaRefusal(app, install, (@"D:\Other\app", Revision), null, "3.27.0"));
        Assert.NotNull(AppUpdateService.DeltaRefusal(app, install, (app, null), null, "3.27.0"));
        Assert.NotNull(AppUpdateService.DeltaRefusal(app, install, (app, "not a hash"), null, "3.27.0"));
        Assert.NotNull(AppUpdateService.DeltaRefusal(app, install, (app, Revision), "3.27.0", "v3.27.0"));
        Assert.Null(AppUpdateService.DeltaRefusal(app, install, (app, Revision), "3.26.0", "3.27.0"));

        var manifest = new AppFiles.Manifest("3.27.0", Revision, 100, Revision, []);
        var plan = new AppUpdateService.DeltaPlan(manifest, [], [new AppFiles.Entry("a", 10, Revision, 0, 40)]);
        Assert.Null(AppUpdateService.PlanRefusal(plan, "3.27.0", Revision, 1000));
        Assert.NotNull(AppUpdateService.PlanRefusal(plan, "3.28.0", Revision, 1000));
        Assert.NotNull(AppUpdateService.PlanRefusal(plan, "3.27.0", new string('3', 64), 1000));
        Assert.NotNull(AppUpdateService.PlanRefusal(plan, "3.27.0", Revision, 40));
    }

    // ---- The end-to-end run ------------------------------------------------------------------------------------------

    private static void Write(string folder, string path, byte[] bytes)
    {
        var full = Path.Combine(folder, path.Replace('/', '\\'));
        Directory.CreateDirectory(Path.GetDirectoryName(full)!);
        File.WriteAllBytes(full, bytes);
    }

    private static void Write(string folder, string path, string text) => Write(folder, path, Encoding.UTF8.GetBytes(text));

    /// <summary>The installer's payload list for a folder, as New-PayloadManifest.ps1 writes it.</summary>
    private static void PayloadList(string folder, string version)
    {
        var files = AppFiles.Folder(folder).Where(f => f.Path != AppFiles.PayloadManifestName).Select(f => new
        {
            path = f.Path,
            size = new FileInfo(f.FullPath).Length,
            sha256 = Convert.ToHexStringLower(SHA256.HashData(File.ReadAllBytes(f.FullPath))),
        });
        File.WriteAllText(Path.Combine(folder, AppFiles.PayloadManifestName), JsonSerializer.Serialize(new { schema = 1, version, files }));
    }

    private static readonly byte[] Big = RandomNumberGenerator.GetBytes(300_000);

    /// <summary>A release's app folder: <paramref name="version"/> changes ExoLauncher.exe and the page; Same.dll never changes.</summary>
    private string Release(string version, bool withOld = false, bool withNew = false)
    {
        var folder = Path.Combine(_root, "release-" + version);
        Write(folder, "ExoLauncher.exe", "exe " + version);
        Write(folder, "Same.dll", Big);
        Write(folder, "wwwroot/index.html", "<p>" + version + "</p>");
        if (withOld) Write(folder, "Old.dll", "only in the old release");
        if (withNew) Write(folder, "wwwroot/added/app.js", "new in " + version);
        PayloadList(folder, version);
        return folder;
    }

    /// <summary>The files a release publishes: files.json and files.pack, with the Setup window as its one Setup file.</summary>
    private string Publish(string releaseFolder, string version, string revision = Revision)
    {
        var shell = Path.Combine(_root, "shell-" + version);
        Write(shell, "ExoSetup.exe", "setup window " + version);
        var sources = AppFiles.Folder(releaseFolder);
        sources.Add(new AppFiles.Source("ExoSetup.exe", Path.Combine(shell, "ExoSetup.exe"), Setup: true));
        var served = Path.Combine(_root, "served-" + version);
        AppFiles.Build(sources, version, revision, served, level: 3);
        return served;
    }

    /// <summary>An installed app folder as the installer leaves it: the payload, plus Setup's window and NSIS's uninstaller.</summary>
    private string Install(string releaseFolder, string version)
    {
        var app = Path.Combine(_root, "install", "app");
        foreach (var file in AppFiles.Folder(releaseFolder)) Write(app, file.Path, File.ReadAllBytes(file.FullPath));
        Write(app, "ExoSetup.exe", "setup window " + version);
        Write(app, "Uninstall.exe", "nsis uninstaller");
        return app;
    }

    /// <summary>A small HTTP server on loopback that serves files.json, files.pack (with byte ranges) and the latest answer.</summary>
    private sealed class Server : IDisposable
    {
        private readonly HttpListener _listener;
        private readonly Task _loop;
        internal int Port { get; }
        internal string Served { get; set; } = "";
        internal string Tag { get; set; } = "";
        internal int? Epoch { get; set; } = AppUpdateService.CurrentReleaseEpoch;
        internal bool IgnoreRanges { get; set; }
        internal int CorruptAt { get; set; } = -1;
        /// <summary>A range starting here is answered 500 (the connection drops on that part of the pack).</summary>
        internal long? FailFrom { get; set; }
        /// <summary>Another SHA-256 for files.pack in the latest answer than files.json names.</summary>
        internal string? PackSha { get; set; }
        internal string? ManifestSha { get; set; }
        internal byte[]? SetupBody { get; init; }
        internal List<string> Ranges { get; } = [];
        internal List<string> Paths { get; } = [];

        internal Server()
        {
            for (var attempt = 0; ; attempt++)
            {
                Port = Random.Shared.Next(20000, 60000);
                var listener = new HttpListener();
                listener.Prefixes.Add($"http://127.0.0.1:{Port}/");
                try { listener.Start(); _listener = listener; break; }
                catch (HttpListenerException) when (attempt < 10) { listener.Close(); }
            }
            _loop = Task.Run(async () =>
            {
                while (_listener.IsListening)
                {
                    HttpListenerContext context;
                    try { context = await _listener.GetContextAsync(); }
                    catch (Exception ex) when (ex is HttpListenerException or ObjectDisposedException or InvalidOperationException) { return; }
                    try { Answer(context); } catch (Exception ex) when (ex is HttpListenerException or IOException) { }
                }
            });
        }

        private void Answer(HttpListenerContext context)
        {
            var path = context.Request.Url!.AbsolutePath;
            lock (Paths) Paths.Add(path);
            var response = context.Response;
            byte[]? body = null;
            if (path == "/v1/launcher/latest")
            {
                // As the exo-updates Worker answers (cloud/updates README): files.filesJson and files.filesPack with their checks.
                var list = File.ReadAllBytes(Path.Combine(Served, AppFiles.ManifestName));
                var pack = new FileInfo(Path.Combine(Served, AppFiles.PackName)).Length;
                var packSha = PackSha ?? Convert.ToHexStringLower(SHA256.HashData(File.ReadAllBytes(Path.Combine(Served, AppFiles.PackName))));
                var at = $"{Address}download/{Tag}/";
                var epochJson = Epoch is { } ep ? $",'epoch':{ep}" : "";
                var listSha = ManifestSha ?? Convert.ToHexStringLower(SHA256.HashData(list));
                var listCheck = listSha == "" ? "" : $"'filesJson':{{'size':{list.Length},'sha256':'{listSha}'}},";
                var setupSha = SetupBody is null ? Revision : Convert.ToHexStringLower(SHA256.HashData(SetupBody));
                body = Encoding.UTF8.GetBytes(Q($"{{'app':'launcher','tag':'{Tag}','version':'{Tag[1..]}'{epochJson},'source':'mirror'," +
                    $"'files':{{'setup':'{at}ExoLauncher-Setup.exe','filesJson':'{at}files.json','filesPack':'{at}files.pack'}}," +
                    $"'checks':{{'setup':{{'size':{SetupBody?.Length ?? 5000000},'sha256':'{setupSha}'}},{listCheck}" +
                    $"'filesPack':{{'name':'files.pack','size':{pack},'sha256':'{packSha}'}}}}}}"));
            }
            else if (path == $"/v1/launcher/download/{Tag}/ExoLauncher-Setup.exe") body = SetupBody;
            else if (path == $"/v1/launcher/download/{Tag}/files.json") body = File.ReadAllBytes(Path.Combine(Served, AppFiles.ManifestName));
            else if (path == $"/v1/launcher/download/{Tag}/files.pack")
            {
                var pack = File.ReadAllBytes(Path.Combine(Served, AppFiles.PackName));
                if (CorruptAt >= 0) pack[CorruptAt] ^= 0x5a;
                var range = context.Request.Headers["Range"];
                lock (Ranges) Ranges.Add(range ?? "");
                if (range is not null && !IgnoreRanges && range.StartsWith("bytes=", StringComparison.Ordinal))
                {
                    var parts = range["bytes=".Length..].Split('-');
                    var from = long.Parse(parts[0], System.Globalization.CultureInfo.InvariantCulture);
                    var to = long.Parse(parts[1], System.Globalization.CultureInfo.InvariantCulture);
                    if (from == FailFrom)
                    {
                        response.StatusCode = 500;
                        response.Close();
                        return;
                    }
                    response.StatusCode = 206;
                    response.AddHeader("Content-Range", $"bytes {from}-{to}/{pack.Length}");
                    body = pack[(int)from..(int)(to + 1)];
                }
                else body = pack;
            }
            if (body is null) response.StatusCode = 404;
            else
            {
                response.ContentLength64 = body.Length;
                response.OutputStream.Write(body);
            }
            response.Close();
        }

        public void Dispose()
        {
            _listener.Stop();
            _listener.Close();
            _loop.Wait(TimeSpan.FromSeconds(5));
        }
    }

    /// <summary>Exo's own https URLs, sent to the local server instead; any other host fails the test.</summary>
    private sealed class ToLocal(int port) : DelegatingHandler(new HttpClientHandler { AllowAutoRedirect = false, AutomaticDecompression = DecompressionMethods.None })
    {
        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct)
        {
            var original = request.RequestUri!;
            Assert.Equal("https://updates.getexo.app", original.GetLeftPart(UriPartial.Authority));
            request.RequestUri = new Uri($"http://127.0.0.1:{port}{original.PathAndQuery}");
            var response = await base.SendAsync(request, ct);
            request.RequestUri = original;
            response.RequestMessage = request;
            return response;
        }
    }

    private sealed class Run
    {
        internal AppUpdateService.DeltaApply? Applied;
        internal bool InstallerStarted;
        internal readonly List<string> Progress = [];
    }

    private AppUpdateService Service(Server server, string app, Run run, string? revision = Revision, bool game = false)
    {
        var http = ExoHttp.Create(TimeSpan.FromMinutes(1), new ToLocal(server.Port));
        return new AppUpdateService(http, Path.Combine(_root, "install", "updates"), TimeProvider.System, http)
        {
            AppFolder = app,
            InstallFolder = Path.GetDirectoryName(app)!,
            InstalledSetup = () => (app, revision),
            StartDeltaApply = apply => { run.Applied = apply; return true; },
            StartInstaller = _ => { run.InstallerStarted = true; return true; },
            IsInstaller = _ => true,
            GameRunning = () => game,
            FreeBytes = _ => long.MaxValue,
            AppFolderBytes = () => 1_000_000,
        };
    }

    private sealed class Progress(List<string> into) : IProgress<(string status, double? percent)>
    {
        public void Report((string status, double? percent) value) { lock (into) into.Add(value.status); }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct FileInformation
    {
        public uint Attributes;
        public long Created, Accessed, Written;
        public uint Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetFileInformationByHandle(Microsoft.Win32.SafeHandles.SafeFileHandle file, out FileInformation information);

    private static uint Links(string path)
    {
        using var handle = File.OpenHandle(path);
        Assert.True(GetFileInformationByHandle(handle, out var info));
        return info.Links;
    }

    private static Dictionary<string, string> Tree(string folder) =>
        AppFiles.Folder(folder).ToDictionary(f => f.Path, f => Convert.ToHexStringLower(SHA256.HashData(File.ReadAllBytes(f.FullPath))));

    [Fact]
    public async Task UpdatesFromOneReleaseToTheNextDownloadingOnlyWhatChanged()
    {
        var ct = TestContext.Current.CancellationToken;
        var v1 = Release("3.26.0", withOld: true);
        var app = Install(v1, "3.26.0");
        var before = Tree(app);
        // Skipping a version: 3.27.0 is never installed; 3.28.0 is compared with what is.
        Release("3.27.0");
        var v3 = Release("3.28.0", withNew: true);
        using var server = new Server { Served = Publish(v3, "3.28.0"), Tag = "v3.28.0" };
        var run = new Run();
        var service = Service(server, app, run);

        var result = await service.InstallAsync("3.26.0", new Progress(run.Progress), ct);

        Assert.True(result.Installed, result.Message);
        Assert.True(result.ShouldExit);
        Assert.False(run.InstallerStarted);
        Assert.DoesNotContain("/v1/launcher/download/v3.28.0/ExoLauncher-Setup.exe", server.Paths);
        var applied = Assert.IsType<AppUpdateService.DeltaApply>(run.Applied);
        Assert.Equal("3.28.0", applied.Version);
        Assert.Equal(Path.GetDirectoryName(app), applied.InstallRoot);
        Assert.Matches(@"\\app\.incoming-[0-9a-f]{32}$", applied.Incoming);

        // The new folder is exactly the release's payload; Setup's files wait beside it.
        Assert.Equal(Tree(v3), Tree(applied.Incoming));
        Assert.False(File.Exists(Path.Combine(applied.Incoming, "Old.dll")));
        Assert.Equal("setup window 3.28.0", File.ReadAllText(Path.Combine(applied.Setup, "ExoSetup.exe")));
        Assert.Equal("nsis uninstaller", File.ReadAllText(Path.Combine(applied.Setup, "Uninstall.exe")));
        // The unchanged file is a hard link to the installed one, not a download or a copy.
        Assert.True(Links(Path.Combine(applied.Incoming, "Same.dll")) >= 2);
        // Only the changed files' bytes were asked for (the 300 KB Same.dll is not among them), merged into one range.
        var pack = AppFiles.Parse(File.ReadAllBytes(Path.Combine(server.Served, AppFiles.ManifestName)))!;
        Assert.Equal(pack.Files.Single(f => f.Path == AppFiles.PayloadManifestName).Sha256, applied.ManifestSha256);
        var same = pack.Files.Single(f => f.Path == "Same.dll");
        Assert.All(server.Ranges, r => Assert.StartsWith("bytes=", r));
        Assert.DoesNotContain(server.Ranges, r => RangeCovers(r, same));
        Assert.True(server.Ranges.Count <= 2, string.Join(" ", server.Ranges));
        Assert.Contains(run.Progress, p => p.StartsWith("Downloading ", StringComparison.Ordinal) && p.Contains(" of ", StringComparison.Ordinal));
        // The installed folder was not touched.
        Assert.Equal(before, Tree(app));

    }

    [Theory]
    [InlineData("")]
    [InlineData("malformed")]
    [InlineData("mismatch")]
    public async Task UnauthenticatedFileListUsesTheVerifiedFullInstallerEvenWithAWarmPlan(string check)
    {
        var ct = TestContext.Current.CancellationToken;
        var app = Install(Release("3.26.0", withOld: true), "3.26.0");
        var before = Tree(app);
        var next = Release("3.27.0", withNew: true);
        using var server = new Server
        {
            Served = Publish(next, "3.27.0"), Tag = "v3.27.0", SetupBody = new byte[5_000_000],
        };
        var run = new Run();
        var service = Service(server, app, run);
        Assert.True((await service.CheckAsync("3.26.0", ct)).UpdateAvailable);
        server.ManifestSha = check == "mismatch" ? new string('a', 64) : check;
        Assert.True((await service.CheckAsync("3.26.0", ct, fresh: true)).UpdateAvailable);

        var result = await service.InstallAsync("3.26.0", null, ct);

        Assert.True(result.Installed, result.Message);
        Assert.True(run.InstallerStarted);
        Assert.Null(run.Applied);
        Assert.Empty(server.Ranges);
        Assert.Equal(before, Tree(app));
    }

    private static bool RangeCovers(string range, AppFiles.Entry entry)
    {
        var parts = range["bytes=".Length..].Split('-');
        return long.Parse(parts[0], System.Globalization.CultureInfo.InvariantCulture) <= entry.Offset &&
               long.Parse(parts[1], System.Globalization.CultureInfo.InvariantCulture) >= entry.End - 1;
    }

    [Theory]
    [InlineData("ignores ranges")]
    [InlineData("corrupt pack")]
    [InlineData("installer changed")]
    [InlineData("no installer record")]
    [InlineData("another pack")]
    public async Task AnyDoubtUsesTheFullInstallerAndLeavesNothingBehind(string why)
    {
        var ct = TestContext.Current.CancellationToken;
        var v1 = Release("3.26.0", withOld: true);
        var app = Install(v1, "3.26.0");
        var before = Tree(app);
        var v2 = Release("3.27.0", withNew: true);
        using var server = new Server { Served = Publish(v2, "3.27.0", why == "installer changed" ? new string('9', 64) : Revision), Tag = "v3.27.0" };
        server.IgnoreRanges = why == "ignores ranges";
        if (why == "another pack") server.PackSha = new string('e', 64);
        if (why == "corrupt pack")
        {
            var manifest = AppFiles.Parse(File.ReadAllBytes(Path.Combine(server.Served, AppFiles.ManifestName)))!;
            server.CorruptAt = (int)manifest.Files.Single(f => f.Path == "ExoLauncher.exe").Offset + 4;
        }
        var run = new Run();
        var service = Service(server, app, run, revision: why == "no installer record" ? null : Revision, game: why == "game running");

        var result = await service.InstallAsync("3.26.0", null, ct);

        Assert.Null(run.Applied);
        // The installer was asked for instead (this server has none, so the update fails cleanly).
        Assert.Contains("/v1/launcher/download/v3.27.0/ExoLauncher-Setup.exe", server.Paths);
        Assert.False(result.Installed);
        Assert.Equal(before, Tree(app));
        Assert.Empty(Directory.GetDirectories(Path.GetDirectoryName(app)!, "app.incoming-*"));
    }

    [Fact]
    public async Task DeltaUpdateInstallsImmediatelyWhenAGameIsRunning()
    {
        var ct = TestContext.Current.CancellationToken;
        var v1 = Release("3.26.0", withOld: true);
        var app = Install(v1, "3.26.0");
        var v2 = Release("3.27.0", withNew: true);
        using var server = new Server { Served = Publish(v2, "3.27.0"), Tag = "v3.27.0" };
        var run = new Run();
        var service = Service(server, app, run, game: true);

        var result = await service.InstallAsync("3.26.0", null, ct);

        Assert.True(result.Installed, result.Message);
        Assert.True(result.ShouldExit);
        Assert.NotNull(run.Applied);
    }

    [Fact]
    public async Task AnInterruptedTryKeepsWhatItCheckedAndTheNextOneDownloadsOnlyTheRest()
    {
        var ct = TestContext.Current.CancellationToken;
        var app = Install(Release("3.26.0"), "3.26.0");
        var v2 = Release("3.27.0", withNew: true);
        using var server = new Server { Served = Publish(v2, "3.27.0"), Tag = "v3.27.0" };
        var manifest = AppFiles.Parse(File.ReadAllBytes(Path.Combine(server.Served, AppFiles.ManifestName)))!;
        var payload = manifest.Files.Single(f => f.Path == AppFiles.PayloadManifestName);
        // The unchanged 300 KB Same.dll splits the changed files into two ranges; the first one fails every time.
        server.FailFrom = 0;
        var run = new Run();
        var first = await Service(server, app, run).InstallAsync("3.26.0", null, ct);
        Assert.False(first.Installed);
        Assert.Null(run.Applied);
        Assert.Contains(server.Ranges, r => RangeCovers(r, payload));
        var parts = Path.Combine(_root, "install", "updates", AppUpdateService.DeltaPartsFolder);
        Assert.True(File.Exists(Path.Combine(parts, payload.Sha256)));
        Assert.Empty(Directory.GetDirectories(Path.GetDirectoryName(app)!, "app.incoming-*"));

        // The next try: the kept file is checked and used; only the first range is asked for again.
        server.FailFrom = null;
        server.Ranges.Clear();
        run = new Run();
        var second = await Service(server, app, run).InstallAsync("3.26.0", null, ct);
        Assert.True(second.Installed, second.Message);
        var applied = Assert.IsType<AppUpdateService.DeltaApply>(run.Applied);
        Assert.Equal(Tree(v2), Tree(applied.Incoming));
        Assert.DoesNotContain(server.Ranges, r => RangeCovers(r, payload));
        Assert.False(Directory.Exists(parts));
    }

    [Fact]
    public void AKeptFileThatNoLongerChecksOutIsDownloadedAgain()
    {
        var parts = Path.Combine(_root, "parts");
        var staged = Path.Combine(_root, "staged");
        Directory.CreateDirectory(parts);
        var good = Encoding.UTF8.GetBytes("good bytes");
        var goodSha = Convert.ToHexStringLower(SHA256.HashData(good));
        var badSha = Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes("what it should be")));
        File.WriteAllBytes(Path.Combine(parts, goodSha), good);
        File.WriteAllText(Path.Combine(parts, badSha), "what it is now!!!");
        File.WriteAllText(Path.Combine(parts, new string('a', 64)), "another version's file");
        var fetch = new List<AppFiles.Entry>
        {
            new("a/good.dll", good.Length, goodSha, 0, 10),
            new("bad.dll", 17, badSha, 10, 10),
        };
        var fetched = new System.Collections.Concurrent.ConcurrentDictionary<string, AppFiles.Entry>();
        var remaining = AppUpdateService.ResumeFromParts(parts, fetch, e => Path.Combine(staged, e.Path.Replace('/', '\\')), fetched);
        Assert.Equal(["bad.dll"], remaining.Select(e => e.Path));
        Assert.Equal("good bytes", File.ReadAllText(Path.Combine(staged, "a", "good.dll")));
        Assert.Equal(["a/good.dll"], fetched.Keys);
        // Only the file this plan uses stays.
        Assert.Equal([goodSha], Directory.GetFiles(parts).Select(Path.GetFileName));
    }

    [Fact]
    public async Task ALastFailedTryAtThisVersionUsesTheInstaller()
    {
        var ct = TestContext.Current.CancellationToken;
        var app = Install(Release("3.26.0"), "3.26.0");
        using var server = new Server { Served = Publish(Release("3.27.0"), "3.27.0"), Tag = "v3.27.0" };
        var updates = Path.Combine(_root, "install", "updates");
        Directory.CreateDirectory(updates);
        File.WriteAllText(Path.Combine(updates, AppUpdateService.DeltaFailedName), """{"schema":1,"version":"3.27.0"}""");
        var run = new Run();
        await Service(server, app, run).InstallAsync("3.26.0", null, ct);
        Assert.Null(run.Applied);
        Assert.DoesNotContain("/v1/launcher/download/v3.27.0/files.pack", server.Paths);
    }

    [Fact]
    public async Task CleansUpStaleDeltaStagingFailedApplyAndOldHealthFiles()
    {
        var installRoot = Path.Combine(_root, "delta-clean");
        var appFolder = Path.Combine(installRoot, "app");
        var updates = Path.Combine(installRoot, "updates");
        Directory.CreateDirectory(appFolder);
        Directory.CreateDirectory(updates);

        var oldIncoming = Path.Combine(installRoot, "app.incoming-" + new string('a', 32));
        var freshIncoming = Path.Combine(installRoot, "app.incoming-" + new string('b', 32));
        var oldFailed = Path.Combine(installRoot, "app.failed-" + new string('c', 32));
        var freshFailed = Path.Combine(installRoot, "app.failed-" + new string('d', 32));
        var oldApply = Path.Combine(updates, "apply-" + new string('e', 32));
        var freshApply = Path.Combine(updates, "apply-" + new string('f', 32));
        var oldHealth = Path.Combine(installRoot, "update-health-1.json");
        var freshHealth = Path.Combine(installRoot, "update-health-2.json");

        foreach (var dir in new[] { oldIncoming, freshIncoming, oldFailed, freshFailed, oldApply, freshApply })
            Directory.CreateDirectory(dir);
        File.WriteAllText(oldHealth, "{}");
        File.WriteAllText(freshHealth, "{}");

        var now = DateTime.UtcNow;
        Directory.SetCreationTimeUtc(oldIncoming, now - TimeSpan.FromMinutes(10));
        Directory.SetCreationTimeUtc(freshIncoming, now - TimeSpan.FromMinutes(1));
        Directory.SetCreationTimeUtc(oldFailed, now - TimeSpan.FromHours(2));
        Directory.SetCreationTimeUtc(freshFailed, now - TimeSpan.FromMinutes(10));
        Directory.SetCreationTimeUtc(oldApply, now - TimeSpan.FromMinutes(5));
        Directory.SetCreationTimeUtc(freshApply, now - TimeSpan.FromSeconds(30));
        File.SetLastWriteTimeUtc(oldHealth, now - TimeSpan.FromDays(2));
        File.SetLastWriteTimeUtc(freshHealth, now - TimeSpan.FromHours(2));

        var service = new AppUpdateService(ExoHttp.Create(TimeSpan.FromMinutes(1)), updates, TimeProvider.System)
        {
            AppFolder = appFolder,
            InstallFolder = installRoot,
        };
        await service.WaitForCleanupForTestAsync();
        service.CleanupUpdateArtifactsNow();

        Assert.False(Directory.Exists(oldIncoming));
        Assert.True(Directory.Exists(freshIncoming));
        Assert.False(Directory.Exists(oldFailed));
        Assert.True(Directory.Exists(freshFailed));
        Assert.False(Directory.Exists(oldApply));
        Assert.True(Directory.Exists(freshApply));
        Assert.False(File.Exists(oldHealth));
        Assert.True(File.Exists(freshHealth));
    }

    [Theory]
    [InlineData("0.1.0", "0.1.1", 2, "delta")]
    [InlineData("0.1.0", "1.0.0", 2, "delta")]
    [InlineData("0.1.0", "3.0.0", 2, "delta")]
    [InlineData("0.1.0", "4.2.0", 2, "delta")]
    [InlineData("0.1.0", "4.1.0", null, "refuse")]
    [InlineData("0.9.9", "0.1.1", 2, "latest")]
    [InlineData("0.9.9", "1.0.0", 2, "delta")]
    [InlineData("0.9.9", "3.0.0", 2, "delta")]
    [InlineData("0.9.9", "4.2.0", 2, "delta")]
    [InlineData("0.9.9", "4.1.0", null, "refuse")]
    [InlineData("1.0.0", "0.1.1", 2, "latest")]
    [InlineData("1.0.0", "1.0.0", 2, "latest")]
    [InlineData("1.0.0", "3.0.0", 2, "delta")]
    [InlineData("1.0.0", "4.2.0", 2, "delta")]
    [InlineData("1.0.0", "4.1.0", null, "refuse")]
    [InlineData("2.9.9", "0.1.1", 2, "latest")]
    [InlineData("2.9.9", "1.0.0", 2, "latest")]
    [InlineData("2.9.9", "3.0.0", 2, "delta")]
    [InlineData("2.9.9", "4.2.0", 2, "delta")]
    [InlineData("2.9.9", "4.1.0", null, "refuse")]
    [InlineData("3.0.0", "0.1.1", 2, "latest")]
    [InlineData("3.0.0", "1.0.0", 2, "latest")]
    [InlineData("3.0.0", "3.0.0", 2, "latest")]
    [InlineData("3.0.0", "4.2.0", 2, "delta")]
    [InlineData("3.0.0", "4.1.0", null, "refuse")]
    public async Task DeltaPathDecisionMatrixCoversDormantUpgradesDowngradesAndLegacyFeed(
        string localVersion, string feedVersion, int? feedEpoch, string expectedOutcome)
    {
        var ct = TestContext.Current.CancellationToken;
        var currentRelease = Release(localVersion, withOld: true);
        var app = Install(currentRelease, localVersion);
        var nextRelease = Release(feedVersion, withNew: true);
        var tag = "v" + feedVersion;
        using var server = new Server { Served = Publish(nextRelease, feedVersion), Tag = tag, Epoch = feedEpoch };
        var run = new Run();
        var service = Service(server, app, run);

        var result = await service.InstallAsync(localVersion, new Progress(run.Progress), ct);

        switch (expectedOutcome)
        {
            case "delta":
                Assert.True(result.Installed, result.Message);
                Assert.False(run.InstallerStarted);
                Assert.Equal(feedVersion, Assert.IsType<AppUpdateService.DeltaApply>(run.Applied).Version);
                Assert.DoesNotContain($"/v1/launcher/download/{tag}/ExoLauncher-Setup.exe", server.Paths);
                break;
            case "latest":
                Assert.True(result.AlreadyLatest, result.Message);
                Assert.False(result.Installed);
                Assert.Null(run.Applied);
                Assert.Equal("/v1/launcher/latest", Assert.Single(server.Paths));
                break;
            case "refuse":
                Assert.False(result.Installed);
                Assert.False(result.AlreadyLatest);
                Assert.Null(run.Applied);
                Assert.Equal("/v1/launcher/latest", Assert.Single(server.Paths));
                break;
            default:
                throw new InvalidOperationException(expectedOutcome);
        }
    }

    [Fact]
    public void TheInstallerHelperIsStagedOutsideTheAppFolderAndVerified()
    {
        var root = Path.Combine(Path.GetTempPath(), "exo-stage-" + Guid.NewGuid().ToString("N"));
        var app = Directory.CreateDirectory(Path.Combine(root, "app")).FullName;
        var source = Path.Combine(app, "exo-installer.exe");
        File.WriteAllBytes(source, [1, 2, 3, 4, 5]);
        var updates = Path.Combine(root, "updates");
        try
        {
            var staged = AppUpdateService.StageNativeInstaller(source, updates);
            Assert.NotNull(staged);
            Assert.StartsWith(updates, staged, StringComparison.OrdinalIgnoreCase);
            Assert.DoesNotContain(app, staged, StringComparison.OrdinalIgnoreCase);
            Assert.Equal<byte[]>([1, 2, 3, 4, 5], File.ReadAllBytes(staged));

            File.WriteAllBytes(staged, [9, 9]);
            var again = AppUpdateService.StageNativeInstaller(source, updates);
            Assert.Equal(staged, again);
            Assert.Equal<byte[]>([1, 2, 3, 4, 5], File.ReadAllBytes(again!));
        }
        finally { try { DeletionGate.DeleteDirectory(root, true); } catch { } }
    }
}
