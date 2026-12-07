using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class ChipsetUpdateTests : IDisposable
{
    private const string Old = "8.08.12.551";
    private const string New = "8.09.28.1124";
    private const string IntelOld = "10.1.19867.8574";
    private const string IntelNew = "10.1.20658.8883";
    private const string IntelUrl = "https://downloadmirror.intel.com/925343/SetupChipset.exe";
    private static readonly ChipsetUpdate.Package IntelPackage = new(IntelNew, IntelUrl, "f20b9f97e9a81e613d4d529aad5d3948f5e449998cd118c6def4037ca6536446");
    private static readonly DateTime Booted = DateTime.UtcNow.AddDays(-1);
    private readonly string _folder = Directory.CreateTempSubdirectory("exo-chipset-").FullName;

    public void Dispose() => DeletionGate.DeleteDirectory(_folder, recursive: true);

    private sealed class FakeHost : ChipsetUpdate.IHost
    {
        public string? Version = Old;
        public bool Game, Call, Battery, Asks, GameDuringDownload;
        public bool Signed = true;
        public string? InstallsTo = New;
        public string Marks = "";
        public string MarksAfterInstall = "";
        public readonly List<string> Calls = [];

        public string? Installed() => Version;
        public Task<ChipsetUpdate.Package?> ReadLatestAsync(CancellationToken ct) => Task.FromResult<ChipsetUpdate.Package?>(null);
        public bool GameRunning() => Game;
        public bool InCall() => Call;
        public bool OnBattery() => Battery;
        public bool WindowsAsks() => Asks;
        public string RestartMarks() => Marks;
        public string? Advice, AdviseAfterDownload;
        public string? Advised(string version) => Advice;

        public Task DownloadAsync(ChipsetUpdate.Package package, string path, CancellationToken ct)
        {
            Calls.Add("download " + package.Url);
            File.WriteAllText(path, "installer");
            if (GameDuringDownload) Game = true;
            Advice ??= AdviseAfterDownload;
            return Task.CompletedTask;
        }

        public bool Verified(string path, ChipsetUpdate.Package package)
        {
            Calls.Add($"verify {Path.GetFileName(path)} {package.Version}");
            return Signed;
        }

        public Task<int> InstallAsync(string path, CancellationToken ct)
        {
            Calls.Add("install");
            if (InstallsTo is not null) Version = InstallsTo;
            Marks = MarksAfterInstall;
            return Task.FromResult(0);
        }
    }

    private ChipsetUpdate Updater(FakeHost host, string vendor = "amd") => new(vendor, host, _folder, settleSeconds: 0);

    private static async Task<bool> TickAsync(ChipsetUpdate update, bool enabled = true, bool idle = true, string latest = New)
    {
        var started = update.Tick(enabled, idle, ChipsetUpdate.AmdPackage(latest), Booted);
        await update.Running;
        return started;
    }

    [Fact]
    public async Task AllGatesOpenInstallsAmdsSignedPackageSilently()
    {
        var host = new FakeHost();
        var update = Updater(host);
        Assert.True(await TickAsync(update));
        Assert.Equal([$"download https://drivers.amd.com/drivers/amd_chipset_software_{New}.exe", $"verify amd_chipset_software_{New}.exe {New}", "install"], host.Calls);
        Assert.Null(update.Current(New, Booted));
        Assert.Empty(Directory.GetFiles(_folder, "*.exe"));
    }

    [Fact]
    public async Task TheInstallSaysItsPhasesSoTheRoomDoesNotHaveToPoll()
    {
        var steps = new List<ChipsetStep>();
        void Watch(ChipsetStep step) { lock (steps) steps.Add(step); }
        ChipsetInstallSignal.Changed += Watch;
        try
        {
            await TickAsync(Updater(new FakeHost()));
        }
        finally
        {
            ChipsetInstallSignal.Changed -= Watch;
        }

        Assert.Equal(["downloading", "installing", "done"], steps.Select(step => step.Phase));
        Assert.All(steps, step => Assert.Equal(New, step.Version));
        Assert.All(steps, step => Assert.False(string.IsNullOrWhiteSpace(step.Message)));
    }

    public static TheoryData<string> ClosedGates => ["game", "call", "battery", "asks", "busy", "off", "uptodate"];

    [Theory]
    [MemberData(nameof(ClosedGates))]
    public async Task AnyClosedGateWaits(string gate)
    {
        var host = new FakeHost
        {
            Game = gate == "game", Call = gate == "call", Battery = gate == "battery", Asks = gate == "asks",
            Version = gate == "uptodate" ? New : Old,
        };
        var update = Updater(host);
        Assert.False(await TickAsync(update, enabled: gate != "off", idle: gate != "busy"));
        Assert.Empty(host.Calls);
    }

    [Fact]
    public void PressingUpdateSaysWhyItWaits()
    {
        var update = Updater(new FakeHost { Call = true });
        Assert.Equal("You're in a Discord call, so the update waits.", update.Start(Old, ChipsetUpdate.AmdPackage(New)));
        Assert.Equal("A game is running, so the update waits.", Updater(new FakeHost { Game = true }).Start(Old, ChipsetUpdate.AmdPackage(New)));
        Assert.Equal("The AMD chipset driver is up to date.", update.Start(New, ChipsetUpdate.AmdPackage(New)));
    }

    [Fact]
    public async Task AVersionWithAKnownProblemNeverInstallsNotEvenOnTheIdleTick()
    {
        const string held = "8.01.20.513 skipped: a test problem.";
        var host = new FakeHost { Advice = held };
        var update = Updater(host);
        Assert.Equal(held, update.Start(Old, ChipsetUpdate.AmdPackage(New)));
        Assert.False(await TickAsync(update, enabled: true, idle: true));
        Assert.Empty(host.Calls);
    }

    [Fact]
    public async Task TheAdvisoriesAreAskedAgainRightBeforeTheInstallerRuns()
    {
        const string held = "8.01.20.513 skipped: a test problem.";
        var host = new FakeHost { AdviseAfterDownload = held };
        var update = Updater(host);
        Assert.Null(update.Start(Old, ChipsetUpdate.AmdPackage(New)));
        await update.Running;
        Assert.DoesNotContain("install", host.Calls);
        var status = update.Current(New, DateTime.MinValue);
        Assert.Equal((ChipsetUpdate.Phase.Failed, held), (status?.Phase, status?.Reason));
    }

    [Fact]
    public async Task PressingUpdateRunsEvenWhereWindowsAsks()
    {
        var host = new FakeHost { Asks = true };
        var update = Updater(host);
        Assert.Null(update.Start(Old, ChipsetUpdate.AmdPackage(New)));
        await update.Running;
        Assert.Contains("install", host.Calls);
    }

    [Fact]
    public async Task AnUnsignedDownloadNeverRuns()
    {
        var host = new FakeHost { Signed = false };
        var update = Updater(host);
        await TickAsync(update);
        Assert.DoesNotContain("install", host.Calls);
        var status = update.Current(New, Booted)!;
        Assert.Equal(ChipsetUpdate.Phase.Failed, status.Phase);
        Assert.Equal("The download isn't AMD's signed installer.", status.Reason);
    }

    [Fact]
    public async Task AGameStartedDuringTheDownloadStopsTheInstallWithoutFailing()
    {
        var host = new FakeHost { GameDuringDownload = true };
        var update = Updater(host);
        await TickAsync(update);
        Assert.DoesNotContain("install", host.Calls);
        Assert.Null(update.Current(New, Booted));
        host.Game = host.GameDuringDownload = false;
        host.Calls.Clear();
        Assert.True(await TickAsync(update));
        Assert.Contains("install", host.Calls);
    }

    [Theory]
    [InlineData(0, New, "", "", null)]
    [InlineData(0, "8.10.01.100", "", "", null)]
    [InlineData(1602, New, "", "", null)]
    [InlineData(0, New, "", "x", "Restart")]
    [InlineData(0, Old, "", "x", "Restart")]
    [InlineData(1603, Old, "", "x", "Failed")]
    [InlineData(2, Old, "", "", "Failed")]
    [InlineData(0, null, "", "", "Failed")]
    public void OutcomeFollowsTheVersionAndWindowsRestartMarks(int exit, string? after, string before, string marks, string? phase) =>
        Assert.Equal(phase, ChipsetUpdate.Outcome("AMD", exit, after, New, before, marks, DateTime.UtcNow)?.Phase.ToString());

    [Fact]
    public void AFailureSaysTheInstallersCode() =>
        Assert.Equal("AMD's installer stopped (code 2).", ChipsetUpdate.Outcome("AMD", 2, Old, New, "", "", DateTime.UtcNow)!.Reason);


    [Fact]
    public void ReadsIntelsChipsetPage()
    {
        var package = GpuDriverUpdate.IntelChipset(GpuDriverUpdateTests.Page("intel-chipset-19347"));
        Assert.Equal(IntelPackage, package);
    }

    [Fact]
    public void TakesSetupChipsetAndItsOwnChecksum()
    {
        const string zipSha = "1111111111111111111111111111111111111111111111111111111111111111";
        const string exeSha = "2222222222222222222222222222222222222222222222222222222222222222";
        var page = $"""
            <meta name="DownloadVersion" content="{IntelNew}"/>
            <a href="https://downloadmirror.intel.com/925343/Release_notes_{IntelNew}-Public-Client.pdf">Release Notes</a>
            <button data-href="https://downloadmirror.intel.com/925343/Chipset_{IntelNew}_Public_MUP.zip"></button><li>SHA256: {zipSha}</li>
            <button data-href="https://downloadmirror.intel.com/925343/SetupChipset.exe"></button><li>Size: 98.1 MB</li><li>SHA256: {exeSha.ToUpperInvariant()}</li>
            """;
        Assert.Equal(new ChipsetUpdate.Package(IntelNew, IntelUrl, exeSha), GpuDriverUpdate.IntelChipset(page));
        var bare = page.Replace($"<li>SHA256: {exeSha.ToUpperInvariant()}</li>", "");
        Assert.Null(GpuDriverUpdate.IntelChipset(bare)!.Sha256);
    }

    [Theory]
    [InlineData("<html>Access denied</html>")]
    [InlineData("""<meta name="DownloadVersion" content="10.1.20658.8883"/><a href="https://downloadmirror.intel.com/925343/Release_notes.pdf">""")]
    [InlineData("""<button data-href="https://downloadmirror.intel.com/925343/SetupChipset.exe">""")]
    [InlineData("""<meta name="DownloadVersion" content="10.1.20658.8883"/><a href="https://example.com/925343/SetupChipset.exe">""")]
    public void APageWithoutIntelsInstallerNamesNothing(string page) => Assert.Null(GpuDriverUpdate.IntelChipset(page));

    [Theory]
    [InlineData(IntelOld, IntelNew, true)]
    [InlineData(IntelNew, IntelNew, false)]
    [InlineData("10.1.9999.1", IntelNew, true)]
    [InlineData("10.1.20658.8883", "10.1.20440.8804", false)]
    [InlineData(null, IntelNew, false)]
    [InlineData(IntelOld, null, false)]
    public void ComparesIntelVersionsAsNumbers(string? installed, string? latest, bool behind) =>
        Assert.Equal(behind, PcHealth.ChipsetBehind(installed, latest));

    [Theory]
    [InlineData("SetupChipset", "Intel Corporation", true)]
    [InlineData("Intel(R) Chipset Device Software", "Intel Corporation", true)]
    [InlineData("Intel® Chipset Device Software", "Intel(R) Corporation", true)]
    [InlineData("Intel(R) Management Engine Components", "Intel Corporation", false)]
    [InlineData("SetupChipset", "Someone else", false)]
    [InlineData("AMD Chipset Software", "Advanced Micro Devices, Inc.", false)]
    [InlineData(null, "Intel Corporation", false)]
    public void FindsIntelsUninstallEntry(string? name, string? publisher, bool intel) =>
        Assert.Equal(intel, ChipsetUpdate.IntelChipsetEntry(name, publisher));

    [Fact]
    public void IntelsInstallIsSilentAndNeverRestarts()
    {
        var arguments = ChipsetUpdate.Arguments("intel").Split(' ');
        Assert.Equal(["/exenoui", "/exenoupdates", "/qn", "/norestart"], arguments);
        Assert.DoesNotContain(arguments, a => a.Contains("restart", StringComparison.OrdinalIgnoreCase) && a != "/norestart");
        Assert.Equal("/S", ChipsetUpdate.Arguments("amd"));
    }

    [Fact]
    public async Task IntelsPackageComesFromItsPageAndSaysIntel()
    {
        var host = new FakeHost { Version = IntelOld, InstallsTo = IntelNew };
        var update = Updater(host, "intel");
        Assert.True(update.Tick(true, idle: true, IntelPackage, Booted));
        await update.Running;
        Assert.Equal([$"download {IntelUrl}", $"verify SetupChipset.exe {IntelNew}", "install"], host.Calls);
        Assert.Null(update.Current(IntelNew, Booted));
        Assert.Equal("The Intel chipset driver is up to date.", update.Start(IntelNew, IntelPackage));

        var unsigned = Updater(new FakeHost { Version = IntelOld, Signed = false }, "intel");
        Assert.Null(unsigned.Start(IntelOld, IntelPackage));
        await unsigned.Running;
        Assert.Equal("The download isn't Intel's signed installer.", unsigned.Current(IntelNew, Booted)!.Reason);
    }

    [Theory]
    [InlineData(0, IntelNew, null, null)]
    [InlineData(3010, IntelNew, "Restart", null)]
    [InlineData(3010, IntelOld, "Restart", null)]
    [InlineData(1641, IntelNew, "Restart", null)]
    [InlineData(1618, IntelOld, "Failed", "Another install was running, so nothing changed.")]
    [InlineData(1602, IntelOld, "Failed", "The install was canceled, so nothing changed.")]
    [InlineData(1603, IntelOld, "Failed", "Intel's installer stopped (code 1603).")]
    [InlineData(0, IntelOld, "Failed", $"Intel's installer finished, but the driver is still {IntelOld}.")]
    public void IntelsExitCodeMeansWhatWindowsInstallerSays(int exit, string after, string? phase, string? reason)
    {
        var status = ChipsetUpdate.Outcome("Intel", exit, after, IntelNew, "", "", DateTime.UtcNow);
        Assert.Equal(phase, status?.Phase.ToString());
        Assert.Equal(reason, status?.Reason);
    }
}
