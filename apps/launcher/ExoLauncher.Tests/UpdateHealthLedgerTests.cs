namespace ExoLauncher.Tests;

public sealed class UpdateHealthLedgerTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-ledger-" + Guid.NewGuid().ToString("N"));

    public UpdateHealthLedgerTests() => Directory.CreateDirectory(_root);
    public void Dispose() { try { DeletionGate.DeleteDirectory(_root, true); } catch (IOException) { } }

    private string PreviousDir(string name)
    {
        var dir = Path.Combine(_root, name);
        Directory.CreateDirectory(dir);
        File.WriteAllText(Path.Combine(dir, "ExoLauncher.exe"), "old");
        return dir;
    }

    private void LiveApp(string version)
    {
        var app = Path.Combine(_root, "app");
        Directory.CreateDirectory(app);
        File.WriteAllText(Path.Combine(app, "ExoLauncher.exe"), "current");
        File.WriteAllText(Path.Combine(app, "VERSION"), version + "\r\n");
    }

    private void RecordSwap(string previousName, string version)
    {
        File.WriteAllText(Path.Combine(_root, UpdateHealthLedger.HealthFileName),
            $$"""{"version":"{{version}}","previous_dir":"{{previousName}}","attempts":0,"healthy":false,"rolled_back":false,"swapped_at_ms":0}""");
    }

    [Fact]
    public void TheLastGoodPayloadSurvivesTheFirstHealthyLaunch()
    {
        var previous = PreviousDir("app.previous-0123456789abcdef0123456789abcdef");
        RecordSwap("app.previous-0123456789abcdef0123456789abcdef", "0.1.0");
        Assert.Equal(1, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
        Assert.True(Directory.Exists(previous), "one healthy launch is not a stable build");
    }

    [Fact]
    public void TheLastGoodPayloadIsRetiredAfterSeveralHealthyLaunches()
    {
        var previous = PreviousDir("app.previous-0123456789abcdef0123456789abcdef");
        LiveApp("0.1.0");
        RecordSwap("app.previous-0123456789abcdef0123456789abcdef", "0.1.0");
        Assert.Equal(1, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
        Assert.Equal(2, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
        Assert.True(Directory.Exists(previous));
        Assert.Equal(3, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
        Assert.False(Directory.Exists(previous), "three healthy launches retire it");
    }

    [Fact]
    public void ANewBuildStartsItsOwnCountAndKeepsThePayloadItReplaced()
    {
        Assert.Equal(1, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
        Assert.Equal(2, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
        Assert.Equal(3, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));

        const string name = "app.previous-0123456789abcdef0123456789abcdef";
        var previous = PreviousDir(name);
        LiveApp("0.1.1");
        RecordSwap(name, "0.1.1");

        Assert.Equal(1, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.1"));
        Assert.True(Directory.Exists(previous), "0.1.0 stays the rollback copy until 0.1.1 has proven itself");

        Assert.Equal(2, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.1"));
        Assert.True(Directory.Exists(previous));
        Assert.Equal(3, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.1"));
        Assert.False(Directory.Exists(previous), "0.1.0 is retired only after three healthy 0.1.1 launches");
    }

    [Fact]
    public void ADisposableHostDoesNotCountAgainstThisInstall()
    {
        RecordSwap("app.previous-0123456789abcdef0123456789abcdef", "0.1.0");
        using (HostMode.ForceForTest(true))
        {
            Assert.Equal(0, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
        }
        Assert.False(File.Exists(Path.Combine(_root, UpdateHealthLedger.FileName)),
            "a test instance's starts are not this install's healthy launches");
        Assert.Equal(1, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
    }

    [Fact]
    public void ACountWrittenByAnotherBuildIsNotUsed()
    {
        File.WriteAllText(Path.Combine(_root, UpdateHealthLedger.FileName),
            """{"schema":1,"healthyLaunches":3,"version":"0.1.0"}""");
        Assert.Equal(1, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.1"));
    }

    [Fact]
    public void TheFileTheSwapWritesIsReadAsTheSameCountAndField()
    {
        File.WriteAllText(Path.Combine(_root, UpdateHealthLedger.FileName),
            """{"schema":1,"healthyLaunches":2,"version":"0.1.0"}""");
        Assert.Equal(3, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
    }

    [Fact]
    public void ACounterThatCannotBeReadStartsAgainRatherThanThrowing()
    {
        File.WriteAllText(Path.Combine(_root, UpdateHealthLedger.FileName), "not json");
        Assert.Equal(1, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
        File.WriteAllText(Path.Combine(_root, UpdateHealthLedger.FileName), new string('9', 5000));
        Assert.Equal(1, UpdateHealthLedger.RecordHealthyLaunch(_root, "0.1.0"));
    }

    [Fact]
    public void OnlyTheRecordedBackupIsRetiredAndNotEveryPrefixMatch()
    {
        var recorded = PreviousDir("app.previous-0123456789abcdef0123456789abcdef");
        var unrelated = PreviousDir("app.previous-ffffffffffffffffffffffffffffffff");
        LiveApp("0.1.0");
        var app = Path.Combine(_root, "app");
        RecordSwap("app.previous-0123456789abcdef0123456789abcdef", "0.1.0");

        Assert.Equal(1, UpdateHealthLedger.RetirePrevious(_root, "0.1.0"));
        Assert.False(Directory.Exists(recorded));
        Assert.True(Directory.Exists(unrelated), "a backup another transaction made is not deleted by name alone");
        Assert.True(Directory.Exists(app), "the running app folder is never touched");
    }

    [Fact]
    public void WithNoRecordedBackupNothingIsDeleted()
    {
        var previous = PreviousDir("app.previous-0123456789abcdef0123456789abcdef");
        Assert.Equal(0, UpdateHealthLedger.RetirePrevious(_root, "0.1.0"));
        Assert.True(Directory.Exists(previous));
    }

    [Fact]
    public void NothingIsRetiredWithoutALiveTreeOfTheCountedVersion()
    {
        const string name = "app.previous-0123456789abcdef0123456789abcdef";
        var previous = PreviousDir(name);
        RecordSwap(name, "0.1.0");
        Assert.Equal(0, UpdateHealthLedger.RetirePrevious(_root, "0.1.0"));
        Assert.True(Directory.Exists(previous), "no live app means no retirement");

        LiveApp("9.9.9");
        Assert.Equal(0, UpdateHealthLedger.RetirePrevious(_root, "0.1.0"));
        Assert.True(Directory.Exists(previous), "another live version means no retirement");

        var odd = PreviousDir("app.previous-not-hex");
        RecordSwap("app.previous-not-hex", "0.1.0");
        LiveApp("0.1.0");
        Assert.Equal(0, UpdateHealthLedger.RetirePrevious(_root, "0.1.0"));
        Assert.True(Directory.Exists(odd), "a name outside the transaction's shape is never deleted");
    }
}
