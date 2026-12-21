using System.ComponentModel;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text.Json;

namespace ExoLauncher.Tests;

[Collection("Telemetry")]
public sealed class CrashTriageRound3Tests : IDisposable
{
    private readonly string _dir = Directory.CreateTempSubdirectory("triage-r3-").FullName;
    private static readonly DateTime Now = new(2026, 11, 5, 19, 50, 0, DateTimeKind.Utc);
    private static readonly PendingReports.Identity Id = new("4.2.0", "10.0.26300.0", "Erix", @"C:\Users\Erix", "DESKTOP-K3J9");
    private readonly Func<bool> _consent = CrashReport.DiagnosticLogsConsent;
    private readonly DateTime _start = PendingReports.ProcessStartUtc;
    private const string Head = "[2026-11-05T19:49:00Z] WARN ";

    public CrashTriageRound3Tests()
    {
        PendingReports.ProcessStartUtc = Now;
        CrashReport.DiagnosticLogsConsent = () => true;
    }

    public void Dispose()
    {
        PendingReports.ProcessStartUtc = _start;
        CrashReport.DiagnosticLogsConsent = _consent;
        DeletionGate.DeleteDirectory(_dir, recursive: true);
    }

    private PendingReports Store(params string[] log) => new(_dir, () => Now, () => Id, () => log);

    private static string Line(Exception ex, string source = "dispatcher") =>
        CrashBreadcrumb.FormatLine(source, ex, 7);

    private static async Task<CrashReport.Payload> Send(PendingReports store, SendOutcome result = SendOutcome.Accepted)
    {
        CrashReport.Payload? sent = null;
        await store.SendPendingAsync(p => { sent = p; return Task.FromResult(result); });
        return Assert.IsType<CrashReport.Payload>(sent);
    }

    private sealed class Trace(string trace, Exception? inner = null) : Exception("secret", inner)
    {
        public override string StackTrace => trace;
    }

    [Fact]
    public async Task MessagesNeverLeaveAndConsentedLogsKeepUnregisteredProse()
    {
        (string Input, string Expected)[] cases =
        [
            ("INNER-SECRET", "INNER-SECRET"),
            (@"Open C:\Program Files (x86)\Steam\steamapps\common\Elden Ring\game.exe failed today", "Open <path>"),
            ("Open \"C:\\Games\\Elden Ring\\game.exe\" failed", "Open <value> failed"),
            (@"C:\Users\Dave O'Brien\Saved Games", "<path>"), (@"\\NAS-HOME\games\x", "<path>"),
            ("C:/Users/x/y", "<path>"), (@"Saved Games\profile_dave.json", "<path>"),
            ("profile_dave.json was not found", "<path> was not found"),
            (@"%LOCALAPPDATA%\ExoLauncher\accounts\dave.json", "<path>"),
            (@"HKEY_CURRENT_USER\Software\Valve\Steam\Users\12345678", "<path>"),
            (@"HKLM\Software\Dave hr=5", "<path> hr=5"), (@"HKCU\Software\Dave|ok", "<path>|ok"),
            ("dave@example.com", "[redacted-email]"), ("76561198012345678", "<id>"), ("12345678", "<id>"),
            ("accountId=12345678", "accountId=[redacted]"), (@"DESKTOP-AB12\dave", "<path>"),
            ("DESKTOP-AB12", "<host>"), ("DESKTOP-K3J9", "<host>"),
            ("Could not start Elden Ring", "Could not start Elden Ring"),
            ("Steam: settings before Elden Ring not written: busy", "Steam: settings before Elden Ring not written: busy"),
            ("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.abcdefghijklmnopqrstuv", "[redacted]"),
            ("abcdef0123456789abcdef0123456789", "<id>"), ("Authorization: Bearer abc123", "Authorization=[redacted] [redacted]"),
            ("2001:db8:85a3::8a2e:370:7334", "<address>"), ("https://example.org/a?user=dave&x=1", "<url>"),
            ("Bad input '王小明'", "Bad input <value>"), ("Bad input 'Dave Smith", "Bad input <value>"),
            ("No such host is known. (NAS-HOME:445)", "No such host is known. (<host>)"),
            ("Connection refused ([2001:db8::1]:443)", "Connection refused (<address>)"),
            ("The input string 'O'王' was not in a correct format.", "The input string <value> was not in a correct format."),
            ("HOST:445", "<host>"), ("System.private.example:443", "<host>"),
            ("Object name: 'Microsoft.Win32.SafeHandles.SafeWaitHandle'", "Object name: 'Microsoft.Win32.SafeHandles.SafeWaitHandle'"),
            ("'SafeKeyHandle'", "'SafeKeyHandle'"), ("(Parameter 'path')", "(Parameter 'path')"),
            ("Method not found: 'Void ExoLauncher.A.Run()'", "Method not found: <value>"),
            ("Could not load type 'X.Y.Z'", "Could not load type 'X.Y.Z'"),
            ("HRESULT: 0x80070490", "HRESULT: 0x80070490"), ("HRESULT: '0x80070490'", "HRESULT: <value>"),
            ("Error 2147942405", "Error <id>"), ("CLSID {12345678-1234-1234-1234-123456789abc}", "CLSID {<id>}"),
            ("'profile_dave.json'", "<value>"), ("'account12345'", "<value>"),
            ("private.cloud", "<host>"), ("Vendor.Library.Work", "Vendor.Library.Work"),
            ("ExoCapture.Engine.Start", "ExoCapture.Engine.Start"),
            ("System.Runtime.InteropServices.SafeHandle", "System.Runtime.InteropServices.SafeHandle"),
            ("ExoLauncher.Services.LibraryService.ReadAdapterAsync", "ExoLauncher.Services.LibraryService.ReadAdapterAsync"),
            ("Could not find file 'profile_dave.json'.", "Could not find file <value>."),
            ("fatal: System.Exception: outer\n ---> System.Exception: INNER-SECRET\n   at Vendor.Library.Work(String name) in C:\\Dave:line 2",
                "fatal: System.Exception"),
        ];
        foreach (var (input, expected) in cases)
        {
            foreach (var ex in new Exception[] { new Exception(input), new Exception("outer", new Exception(input)),
                new AggregateException("outer", new Exception(input), new Exception("second secret")) })
            {
                var store = Store();
                store.Write(ex);
                var json = File.ReadAllText(Assert.Single(Directory.GetFiles(_dir)));
                var sent = await Send(store);
                Assert.DoesNotContain("From an earlier run", sent.Excerpt);
                Assert.DoesNotContain("msg=", Line(ex));
                Assert.Contains("msglen=", sent.Excerpt);
                var control = ex is AggregateException
                    ? new AggregateException("outer", new Exception(new string('z', input.Length)), new Exception("second secret"))
                    : ex.InnerException is null ? new Exception(new string('z', input.Length)) : new Exception("outer", new Exception(new string('z', input.Length)));
                Assert.Equal(store.BuildPayload(control).Excerpt, sent.Excerpt);
                Assert.Equal(Line(control), Line(ex));
                store.Write(control);
                Assert.Equal(json, File.ReadAllText(Assert.Single(Directory.GetFiles(_dir))));
                await Send(store);
            }
            var logged = Store(Head + input);
            logged.Write(new Exception("hidden"));
            var disk = File.ReadAllText(Assert.Single(Directory.GetFiles(_dir)));
            var outgoing = (await Send(logged)).Excerpt;
            Assert.Equal(Head + expected, JsonDocument.Parse(disk).RootElement.GetProperty("log")[0].GetString());
            Assert.Contains(Head, outgoing);
            Assert.Equal(Head + expected, outgoing[outgoing.IndexOf(Head, StringComparison.Ordinal)..].TrimEnd());
        }
    }

    [Fact]
    public void FactsComeFromTypedProperties()
    {
        foreach (var (ex, fact) in new (Exception, string)[]
        {
            (new ObjectDisposedException("Microsoft.Win32.SafeHandles.SafeWaitHandle"), "object=Microsoft.Win32.SafeHandles.SafeWaitHandle"),
            (new ObjectDisposedException("profile_dave.json"), "object=?"), (new ObjectDisposedException("Dave"), "object=?"),
            (Assert.Throws<ArgumentNullException>(() => FailArgument("path")), "param=path"), (new ArgumentNullException(@"C:\x"), "param=?"),
            (new Win32Exception(5), "win32=5"), (new SocketException((int)SocketError.ConnectionRefused), "socket=ConnectionRefused"),
            (new COMException("hidden", unchecked((int)0x80070490)), "hr=0x80070490"),
            (new IOException("hidden", unchecked((int)0x80070005)), "io=5"),
            (new HttpRequestException(HttpRequestError.NameResolutionError, "hidden", null, System.Net.HttpStatusCode.BadGateway), "http=502 httperr=NameResolutionError"),
            (new AggregateException(new Exception("hidden1"), new Exception("hidden2"), new Exception("hidden3")), "inners=3")
        })
        {
            Assert.Contains(fact, Store().BuildPayload(ex).Excerpt);
            Assert.Contains(fact, Line(ex));
            Assert.DoesNotContain("hidden", Store().BuildPayload(ex).Excerpt + Line(ex));
        }
    }

    [Fact]
    public void ModulesAndFramesBypassTextScrubbing()
    {
        foreach (var module in new[] { "KERNELBASE.dll", "ntdll.dll", @"C:\x.dll", "a b.dll" })
            Assert.Contains("mod=" + (module.Contains(' ') || module.Contains('\\') ? "?" : module),
                CrashBreadcrumb.FormatNativeLine(5, module, 1, 2));
        Assert.Equal("Vendor.Library.Work", CrashFields.Frame("Vendor.Library.Work"));
        Assert.Equal("ExoCapture.Engine.Start", CrashFields.Frame("ExoCapture.Engine.Start"));
        var ex = new IOException();
        Assert.Contains("source=?", Line(ex, new string('a', 57)));
    }

    [Fact]
    public async Task LegacyRetryRewritesMessagesAndLabelsOnce()
    {
        var file = Path.Combine(_dir, $"{Now.AddMinutes(-1).Ticks:D19}-1.json");
        var excerpt = "Exo Launcher 4.2.0 · Windows 10.0.26300.0 · 2026-11-05 19:49 UTC · from an earlier run (2026-11-05 19:49 UTC)\nError (crash): IOException: Could not find file 'profile_dave.json'\nStack summary:\nFirst frame: Vendor.Library.Work\nExo frames: ExoCapture.Engine.Start\nInner exception: FormatException hr=0x80131537: INNER-SECRET\nmsg=secret\n\nExo's log (1 entries):\n" + Head + "HOST:445";
        File.WriteAllText(file, JsonSerializer.Serialize(new { app = "launcher", version = Id.Version, osBuild = Id.Windows, errorType = "IOException", excerpt, sends = 0 }));
        var first = await Send(Store(), SendOutcome.Failed);
        var disk = File.ReadAllText(file);
        var text = (await Send(Store())).Excerpt;
        Assert.Equal(first.Excerpt, text);
        Assert.DoesNotMatch("profile_dave|INNER-SECRET|msg=|HOST:445|from an earlier run \\(", text + disk);
        Assert.Equal("From an earlier run: 2026-11-05 19:49 UTC", text.Split('\n')[1]);
        Assert.Contains("IOException", text);
        Assert.DoesNotContain("ExoCapture.Engine.Start", text + disk);
        Assert.DoesNotContain(Head, text + disk);
        Assert.EndsWith("Details withheld: report recorded by an earlier version.", text);
        Assert.Empty(Directory.GetFiles(_dir));
    }

    [Fact]
    public async Task ClipsWholeEntriesAndFrameSegmentsOnly()
    {
        var longEntry = Head;
        foreach (var cut in new[] { 2000, 32768, 65536 })
            longEntry = longEntry.PadRight(cut - 5, ' ') + "'Dave Smith'";
        var store = Store(longEntry.PadRight(200000, ' '), Head + "newest");
        store.Write(new IOException());
        var text = (await Send(store)).Excerpt;
        Assert.Equal("…Type.Work", CrashFields.Frame("Vendor." + new string('x', 400) + ".Type.Work"));
        Assert.DoesNotContain("Dave", text);
        Assert.Contains("[entry omitted: 200000 chars]", text);
        Assert.Contains(Head + "newest", text);
    }

    [Fact]
    public async Task StructuredSignatureSurvivesRetryAndIgnoresForgedLogs()
    {
        var store = Store(Head + "boom\nStack summary:\nExo frames: ExoLauncher.Fake.Run");
        static void Local() => throw new IOException();
        static void Other() => throw new IOException();
        var a = store.BuildPayload(Assert.Throws<IOException>(Local));
        string Key(CrashReport.Payload p) => CrashReportLimit.SignatureOf(p);
        Assert.Contains(".Local", Key(a));
        Assert.NotEqual(Key(a), Key(store.BuildPayload(Assert.Throws<IOException>(Other))));
        Assert.DoesNotContain("Fake", Key(store.BuildPayload(new Exception())));
        store.Add(a);
        Assert.Equal(Key(a), Key(await Send(store)));
        var native = CrashReport.NativePayload("NativeException_0xC0000005",
            CrashBreadcrumb.FormatNativeLine(0xC0000005, "ntdll.dll", 0x123, 55), Id.Version, Id.Windows, Now);
        store.Add(native);
        Assert.Equal(Key(native), Key(await Send(store)));
    }

    [Fact]
    public void ProgramSubscribesBothManagedHandlers()
    {
        UnhandledExceptionEventHandler? fatal = null;
        EventHandler<System.Runtime.ExceptionServices.FirstChanceExceptionEventArgs>? first = null;
        Action<UnhandledExceptionEventHandler> addFatal = h => fatal += h;
        Action<EventHandler<System.Runtime.ExceptionServices.FirstChanceExceptionEventArgs>> addFirst = h => first += h;
        Program.SubscribeManagedHandlers(addFatal, addFirst);
        var install = typeof(Program).GetMethod(nameof(Program.InstallCrashHandlers), System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.NonPublic)!;
        static bool Calls(System.Reflection.MethodInfo method, string target)
        {
            var bytes = method.GetMethodBody()?.GetILAsByteArray() ?? [];
            for (var i = 0; i + 4 < bytes.Length; i++)
            {
                if (bytes[i] is not (0x28 or 0x6f)) continue;
                try { if (method.Module.ResolveMethod(BitConverter.ToInt32(bytes, i + 1))?.Name == target) return true; }
                catch (ArgumentException) { }
            }
            return false;
        }
        foreach (var name in new[] { "add_UnhandledException", "add_FirstChanceException" })
        {
            Assert.Contains(typeof(Program).GetMethods(System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.NonPublic)
                .Concat(typeof(Program).GetNestedTypes(System.Reflection.BindingFlags.NonPublic).SelectMany(t =>
                    t.GetMethods(System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic))),
                m => m.Name.Contains("InstallCrashHandlers", StringComparison.Ordinal) && Calls(m, name));
        }
        Assert.True(Calls(install, nameof(Program.SubscribeManagedHandlers)));
        Assert.NotNull(first);
        Assert.NotNull(fatal);
        var log = CrashBreadcrumb.LogWriter;
        var record = CrashBreadcrumb.ReportRecorder;
        try
        {
            CrashBreadcrumb.LogWriter = _ => { };
            CrashBreadcrumb.ReportRecorder = (_, _) => { };
            CrashBreadcrumb.ResetManagedTypesForTests();
            AppDomain.CurrentDomain.FirstChanceException += first;
            try { throw new ArgumentException(); } catch (ArgumentException) { }
            Assert.Equal(typeof(ArgumentException), CrashBreadcrumb.LastFirstChanceTypeForTests);
            fatal(AppDomain.CurrentDomain, new UnhandledExceptionEventArgs(new FormatException(), true));
            try { throw new IOException(); } catch (IOException) { }
            Assert.Contains("managed=FormatException", CrashBreadcrumb.FormatNativeLine(0xE0434352, "ntdll.dll", 0, 1, CrashBreadcrumb.LastFirstChanceTypeForTests));
        }
        finally
        {
            AppDomain.CurrentDomain.FirstChanceException -= first;
            CrashBreadcrumb.ResetManagedTypesForTests();
            CrashBreadcrumb.LogWriter = log;
            CrashBreadcrumb.ReportRecorder = record;
        }
    }

    [Fact]
    public async Task UnparseableLegacyDetailsAreWithheld()
    {
        var file = Path.Combine(_dir, $"{Now.Ticks:D19}-1.json");
        File.WriteAllText(file, JsonSerializer.Serialize(new { app = "launcher", version = Id.Version, osBuild = Id.Windows,
            errorType = "OldError", excerpt = "not a header\nsecret", sends = 0 }));
        Assert.Equal("Exo Launcher 4.2.0 · Windows 10.0.26300.0 · 2026-11-05 19:50 UTC\nFrom an earlier run: 2026-11-05 19:50 UTC\nError (unknown)\nDetails withheld: report recorded by an earlier version.",
            (await Send(Store())).Excerpt);
        Assert.Empty(Directory.GetFiles(_dir));
    }

    [Theory]
    [InlineData("")]
    [InlineData("Exo Launcher 4.2.0 · Windows 10.0.26300.0 · 2026-11-05 19:49 UTC\n")]
    [InlineData("Exo Launcher 4.2.0 · Windows 10.0.26300.0 · 2026-11-05 19:49 UTC\nFrom an earlier run: 2026-11-05 19:49 UTC\n")]
    public async Task LegacyNativeRetryKeepsOnlyTypedFields(string header)
    {
        var file = Path.Combine(_dir, $"{Now.AddMinutes(-1).Ticks:D19}-1.json");
        var excerpt = header + "breadcrumb source=native-unhandled code=0xC0000005 mod=ntdll.dll off=0x123 tid=55";
        File.WriteAllText(file, JsonSerializer.Serialize(new { app = "launcher", version = Id.Version, osBuild = Id.Windows,
            errorType = "NativeException_0xC0000005", excerpt, sends = 1 }));
        var text = (await Send(Store())).Excerpt;
        Assert.Equal("From an earlier run: 2026-11-05 19:49 UTC", text.Split('\n')[1]);
        Assert.Contains("code=0xC0000005 mod=ntdll.dll off=0x123 tid=55\nDetails withheld:", text);
        Assert.DoesNotContain("hidden", text);
    }

    [Fact]
    public async Task ForgedStackTextCannotInfluenceReportBreadcrumbSiteOrSignature()
    {
        var store = Store();
        var ex = new Trace(@"   at ExoLauncher.DaveSmith.PrivateAccount() in C:\Users\Dave\secret.cs:line 7");
        var control = new Trace("");
        Assert.Equal(store.BuildPayload(control).Excerpt, store.BuildPayload(ex).Excerpt);
        Assert.Equal(Line(control), Line(ex));
        store.Write(ex);
        Assert.DoesNotContain("Dave", File.ReadAllText(Assert.Single(Directory.GetFiles(_dir))));
        var sent = await Send(store);
        Assert.Equal("none", sent.Site);
        Assert.Equal(CrashReportLimit.SignatureOf(store.BuildPayload(control)), CrashReportLimit.SignatureOf(sent));
        Assert.DoesNotContain("Dave", sent.Excerpt);
    }

    private static async Task AsyncFailure()
    {
        await Task.Yield();
        throw new IOException();
    }

    [Fact]
    public async Task CompilerGeneratedMetadataNormalizesRealLocalAsyncAndClosureSites()
    {
        static void Local() => throw new IOException();
        var local = Assert.Throws<IOException>(Local);
        var site = CrashBreadcrumb.FirstExoFrame(local);
        Assert.Contains("g__Local|", site);
        Assert.Contains("exo=" + site, Line(local));
        Assert.EndsWith(nameof(CompilerGeneratedMetadataNormalizesRealLocalAsyncAndClosureSites) + ".Local", CrashReportLimit.NormalizeFrame(site));
        var asyncError = await Assert.ThrowsAsync<IOException>(AsyncFailure);
        Assert.EndsWith(".AsyncFailure", CrashReportLimit.NormalizeFrame(CrashBreadcrumb.FirstExoFrame(asyncError)));
        var error = new IOException();
        Action closure = () => throw error;
        Assert.Throws<IOException>(closure);
        Assert.EndsWith("." + nameof(CompilerGeneratedMetadataNormalizesRealLocalAsyncAndClosureSites),
            CrashReportLimit.NormalizeFrame(CrashBreadcrumb.FirstExoFrame(error)));
    }

    [Fact]
    public void DynamicMethodDoesNotPublishItsName()
    {
        var method = new System.Reflection.Emit.DynamicMethod("DaveSmith", typeof(void), Type.EmptyTypes);
        method.GetILGenerator().ThrowException(typeof(IOException));
        var ex = Assert.Throws<IOException>(method.CreateDelegate<Action>());
        Assert.StartsWith("First frame: ?", CrashBreadcrumb.FormatStack(ex));
        Assert.DoesNotContain("DaveSmith", Line(ex));
    }

    [Theory]
    [InlineData(3)]
    [InlineData(4)]
    public async Task PendingFieldsCannotBypassValidation(int format)
    {
        var file = Path.Combine(_dir, $"{Now.Ticks:D19}-1.json");
        File.WriteAllText(file, JsonSerializer.Serialize(new { format, app = "Dave", version = "Dave", osBuild = "Dave",
            errorType = "Dave Smith", excerpt = "Error (crash): IOException: PRIVATE-DAVE", site = "Dave Smith", sends = 0 }));
        var sent = await Send(Store(), SendOutcome.Failed);
        Assert.Equal("launcher", sent.App);
        Assert.Equal("0.0.0", sent.Version);
        Assert.Equal("0.0", sent.OsBuild);
        Assert.Equal("AppError", sent.ErrorType);
        Assert.DoesNotContain("Dave", CrashReport.ToJson(sent) + CrashReportLimit.SignatureOf(sent) + File.ReadAllText(file), StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public async Task CurrentRecordRevalidatesFactsFramesAndSiteBeforeRetry()
    {
        var store = Store();
        store.Write(new IOException("private"));
        var file = Assert.Single(Directory.GetFiles(_dir));
        var root = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(file))!;
        root["site"] = "Dave Smith";
        root["excerpt"] = "PRIVATE-DAVE";
        root["outer"]!["type"] = "Dave Smith";
        root["outer"]!["facts"]!["param"] = "Dave Smith";
        root["outer"]!["first"] = "Dave Smith";
        root["outer"]!["exo"] = new System.Text.Json.Nodes.JsonArray("ExoLauncher.Dave Smith");
        File.WriteAllText(file, root.ToJsonString());
        var sent = await Send(store, SendOutcome.Failed);
        Assert.DoesNotContain("Dave", CrashReport.ToJson(sent) + CrashReportLimit.SignatureOf(sent) + File.ReadAllText(file), StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public async Task RevokedLogConsentRemovesPendingAttachmentBeforeRetry()
    {
        var store = Store(Head + "PRIVATE-DAVE");
        store.Write(new IOException());
        var file = Assert.Single(Directory.GetFiles(_dir));
        Assert.Contains("PRIVATE-DAVE", File.ReadAllText(file));
        CrashReport.DiagnosticLogsConsent = () => false;
        var sent = await Send(store, SendOutcome.Failed);
        Assert.DoesNotContain("PRIVATE-DAVE", sent.Excerpt + File.ReadAllText(file));
        CrashReport.DiagnosticLogsConsent = () => true;
        Assert.DoesNotContain("PRIVATE-DAVE", (await Send(store)).Excerpt);
    }

    [Theory]
    [InlineData("UiError", "Error (ui): DaveSmith failed to sign in", "Error (unknown)")]
    [InlineData("IOException", "Error (crash): IOException: oops\nFirst frame: DaveSmith.PrivateAccount", "Error (crash): IOException")]
    [InlineData("AppError", "breadcrumb source=native-unhandled code=0xC0000005 mod=ntdll.dll off=0x123 tid=55 msg=DaveSmith", "Error (unknown)")]
    public async Task ReleasedProseAndForgedLabelsAreWithheld(string errorType, string excerpt, string expected)
    {
        var file = Path.Combine(_dir, $"{Now.AddMinutes(-1).Ticks:D19}-1.json");
        File.WriteAllText(file, JsonSerializer.Serialize(new { app = "launcher", version = Id.Version, osBuild = Id.Windows,
            errorType, excerpt, sends = 0 }));
        var sent = await Send(Store(), SendOutcome.Failed);
        Assert.Contains(expected, sent.Excerpt);
        Assert.EndsWith("Details withheld: report recorded by an earlier version.", sent.Excerpt);
        Assert.DoesNotContain("DaveSmith", CrashReport.ToJson(sent) + File.ReadAllText(file));
        Assert.Equal(sent.Excerpt, (await Send(Store())).Excerpt);
    }

    private static void FailArgument(string path) => throw new ArgumentNullException(path);

    [Fact]
    public void FactsRequireTrustedTypesAndActualParameters()
    {
        var emitted = System.Reflection.Emit.AssemblyBuilder.DefineDynamicAssembly(
            new System.Reflection.AssemblyName("System.Fake"), System.Reflection.Emit.AssemblyBuilderAccess.Run);
        var type = emitted.DefineDynamicModule("Test").DefineType("DaveSmith").CreateType();
        Assert.False(CrashFields.Trusted(emitted));
        Assert.False(CrashFields.Trusted(typeof(Assert).Assembly));
        Assert.Contains("object=?", Line(new ObjectDisposedException(type.FullName)));
        Assert.Contains("object=?", Line(new ObjectDisposedException(typeof(Assert).FullName)));
        Assert.Contains("object=SafeWaitHandle", Line(new ObjectDisposedException("SafeWaitHandle")));
        var valid = Assert.Throws<ArgumentNullException>(() => FailArgument("path"));
        var invalid = Assert.Throws<ArgumentNullException>(() => FailArgument("DaveSmith"));
        Assert.Contains("param=path", Line(valid));
        Assert.Contains("param=?", Line(invalid));
        Assert.DoesNotContain("DaveSmith", Store().BuildPayload(invalid).Excerpt);
        Assert.Contains("param=?", Line(new ArgumentNullException("path")));
    }

    [Fact]
    public async Task WriterIndentsForgedHeadersAndAttachmentsDropEntireDump()
    {
        var forged = "fatal: System.AggregateException: outer\n   at DaveSmith.PrivateAccount()\r\n" +
            Head + "PRIVATE-DAVE\r ---> (Inner Exception #1) System.Exception: second<---";
        var local = AppLog.FormatLine("CRASH", forged).ReplaceLineEndings("\n").TrimEnd('\n');
        Assert.Contains("\n\t" + Head, local);
        Assert.Contains("\n\t   at DaveSmith.PrivateAccount()", local);
        Assert.Single(AppLog.Entries(local.Split('\n')));
        var store = Store((Head + local[(local.IndexOf("fatal:", StringComparison.Ordinal))..]).Split('\n'));
        store.Write(new IOException());
        var json = File.ReadAllText(Assert.Single(Directory.GetFiles(_dir)));
        var sent = await Send(store);
        Assert.EndsWith("fatal: System.AggregateException", sent.Excerpt);
        Assert.DoesNotMatch("DaveSmith|PRIVATE-DAVE|second|PrivateAccount", json + sent.Excerpt);
    }

    [Fact]
    public async Task UiLogScrubsBeforeWholeTokenCutAndAttachmentOmitsTruncation()
    {
        var sink = AppLog.TestSink;
        string? written = null;
        try
        {
            AppLog.TestSink = (_, line) => written = line;
            Services.WebHostBridge.LogFromUi(JsonSerializer.SerializeToElement(new
            {
                level = "warn", message = new string('x', 3992) + " DaveSmith"
            }), true);
            Assert.NotNull(written);
            Assert.True(written.Length <= 4000);
            Assert.EndsWith(" [truncated]", written);
            Assert.DoesNotContain("Dave", written);
            var store = Store(Head + written);
            store.Write(new IOException());
            Assert.Contains("[entry omitted:", (await Send(store)).Excerpt);
            Services.WebHostBridge.LogFromUi(JsonSerializer.SerializeToElement(new
            {
                level = "warn", context = "library", message = "open '" + new string('x', 3992) + " DaveSmith'"
            }), true);
            Assert.Equal("UI [library] open <value>", written);
        }
        finally { AppLog.TestSink = sink; }
    }

    [Fact]
    public void SignInLogRecordsOnlyTitleLength()
    {
        var text = Services.StoreAuthWindow.LoadedLine("Epic sign-in", "", "https://example.com/login", "DaveSmith");
        Assert.Contains("titleLen=9", text);
        Assert.DoesNotContain("DaveSmith", text);
    }

    [Fact]
    public async Task ConsentedLauncherWarningsKeepGameIdsProcessNamesAndProse()
    {
        var store = Store(Head + "Launch bind: gameId=steam:1245620; pid=1234; name=\"eldenring\"; path=\"C:\\Games\\Elden Ring\\eldenring.exe\"",
            Head + "Discord host: DaveSmith signed out");
        store.Write(new IOException());
        var text = (await Send(store)).Excerpt;
        Assert.Contains("gameId=steam:1245620", text);
        Assert.Contains("name=\"eldenring\"", text);
        Assert.Contains("Discord host: DaveSmith signed out", text);
        Assert.DoesNotContain("C:\\Games", text);
    }

    [Theory]
    [InlineData(-1, "19:49")]
    [InlineData(0, "19:50")]
    [InlineData(1, "19:51")]
    [InlineData(null, "19:53")]
    public async Task LegacyAlwaysLabelsFilenameOrLastWriteUtcAcrossRetries(int? minutes, string minute)
    {
        var name = minutes.HasValue ? $"{Now.AddMinutes(minutes.Value).Ticks:D19}-1" : "unknown";
        var file = Path.Combine(_dir, name + ".json");
        File.WriteAllText(file, """{"format":3,"errorType":"IOException","sends":0}""");
        File.SetLastWriteTimeUtc(file, Now.AddMinutes(3));
        var first = (await Send(Store(), SendOutcome.Failed)).Excerpt;
        Assert.Equal($"From an earlier run: 2026-11-05 {minute} UTC", first.Split('\n')[1]);
        Assert.Equal(first, (await Send(Store())).Excerpt);
    }

    [Fact]
    public async Task LegacyWithoutReadableTimeKeepsUndatedLabelOnRetry()
    {
        var store = new PendingReports(_dir, () => Now, () => Id, () => [], _ => throw new IOException());
        File.WriteAllText(Path.Combine(_dir, "unknown.json"), """{"errorType":"IOException","sends":0}""");
        var first = (await Send(store, SendOutcome.Failed)).Excerpt;
        Assert.Equal("From an earlier run", first.Split('\n')[1]);
        Assert.Equal(first, (await Send(store)).Excerpt);
    }

    [Theory]
    [InlineData(-1, true)]
    [InlineData(0, false)]
    [InlineData(1, false)]
    public async Task CurrentRecordLabelsOnlyStrictlyBeforeStart(int ticks, bool expected)
    {
        var store = new PendingReports(_dir, () => Now.AddTicks(ticks), () => Id, () => []);
        store.Write(new IOException());
        var text = (await Send(store)).Excerpt;
        Assert.Equal(expected, text.Split('\n')[1].StartsWith("From an earlier run:", StringComparison.Ordinal));
    }

    [Theory]
    [InlineData("fatal: System.Runtime.InteropServices.COMException (0x80004005): SECRET", "fatal: System.Runtime.InteropServices.COMException (0x80004005)")]
    [InlineData("System.ComponentModel.Win32Exception (0x8007000e): SECRET", "System.ComponentModel.Win32Exception (0x8007000e)")]
    [InlineData("System.AggregateException: SECRET\n\t ---> (Inner Exception #0) System.Exception: SECRET\n\t ---> (Inner Exception #1) System.Exception: SECRET", "System.AggregateException")]
    [InlineData(" ---> System.IO.IOException: SECRET", " ---> System.IO.IOException")]
    [InlineData(" ---> (Inner Exception #2) System.ComponentModel.Win32Exception (0x80004005): SECRET", " ---> (Inner Exception #2) System.ComponentModel.Win32Exception (0x80004005)")]
    [InlineData("(Inner Exception #1) Vendor.LibraryError: SECRET", "(Inner Exception #1) Vendor.LibraryError")]
    public async Task DumpHeadsKeepTypeAndHResultButNoMessageOrContinuation(string input, string expected)
    {
        var store = Store(Head + input, "\tSECRET first", "\tSECRET second");
        store.Write(new IOException());
        var disk = File.ReadAllText(Assert.Single(Directory.GetFiles(_dir)));
        var sent = await Send(store);
        Assert.DoesNotContain("SECRET", disk + sent.Excerpt);
        Assert.EndsWith(Head + expected, sent.Excerpt);
    }

    [Fact]
    public async Task ExceptionMentionInWarningProseIsNotADump()
    {
        const string prose = "The word Exception: appears in the help text";
        var store = Store(Head + prose, "\tstill relevant");
        store.Write(new IOException());
        Assert.EndsWith(Head + prose + "\n\tstill relevant", (await Send(store)).Excerpt);
    }
}
