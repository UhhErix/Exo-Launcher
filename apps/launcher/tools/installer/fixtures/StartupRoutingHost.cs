using System.Text.Json;
using ExoLauncher.Helpers;

namespace ExoLauncher.Helpers
{
    static class Fixture
    {
        internal static string Directory => Environment.GetEnvironmentVariable("EXO_ROUTING_FIXTURE")!;
        internal static string PathFor(string name) => Path.Combine(Directory, name);
        internal static void Barrier(string name)
        {
            File.WriteAllText(PathFor(name + ".pid"), Environment.ProcessId.ToString());
            if (!SpinWait.SpinUntil(() => File.Exists(PathFor(name + ".go")), TimeSpan.FromSeconds(20)))
                throw new TimeoutException(name);
        }
    }

    static class AppLog
    {
        public static void Info(string message) => Console.WriteLine(message);
        public static void Warn(string message) => Console.Error.WriteLine(message);
        public static void Crash(string message, Exception error) => Console.Error.WriteLine(error);
    }

    static class CrashBreadcrumb
    {
        public static void InstallNativeFilter() { }
        public static void Record(string name, Exception? error) { }
        public static void RememberFatal(Exception? error) { }
        public static void RememberFirstChance(Exception? error) { }
    }
    static class BackgroundGuard
    {
        public static void Run(Action action, CancellationToken ct = default) => action();
        public static Task RunAsync(Func<Task> action, CancellationToken ct = default) => action();
    }
    static class WindowsRequirement
    {
        public static bool Supports(int build) => true;
        public static void Refuse() { }
    }
    static class NativeProcessSecurity { public static void HardenDllSearch() { } }
    static class RecoveryMode
    {
        public const string SafeModeVariable = "EXO_SAFE_MODE";
        public static bool SafeModeRequested(string[] args) => false;
        public static bool IsRequested(string[] args) => false;
        public static int Run(string[] args) => 0;
    }
    static class ExoUninstall { public static void Run() => throw new NotSupportedException(); }
    static class ExoComponents { public static int RunFromSetup(string[] args) => throw new NotSupportedException(); }
    static class PathHelper { public static string AppDataDir => Fixture.Directory; }
    static class PackagedSmoke
    {
        public static string InstanceKey => Path.GetFileName(Fixture.Directory);
        public static void Configure(string[] args) { }
    }
    static class HostMode { public static bool IsDisposable => false; }
    static class StartupGate { public static void SignalUiReady() { } }
    static class UpdateHealthLedger { public static void RecordHealthyLaunch(string root, string version) { } }
    static class AtomicFile
    {
        public static void WriteJson<T>(string path, T value)
        {
            var temp = path + ".tmp";
            File.WriteAllText(temp, JsonSerializer.Serialize(value));
            File.Move(temp, path, overwrite: true);
        }
    }
    static class DeletionGate { public static void DeleteFile(string path) => File.Delete(path); }
    static class UiGuard { public static void Run(Action action) => action(); }
    static class ProcessSnapshot
    {
        public static (int Pid, string Name)[] Read() => [];
        public static string StripExe(string name) => Path.GetFileNameWithoutExtension(name);
    }
}

namespace ExoLauncher.Adapters
{
    static class ProcessHelper { public static string? QueryFullProcessImageName(int pid) => null; }
}

namespace ExoLauncher.Services
{
    static class AppServices
    {
        public static string RunningVersion => File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "VERSION")).Trim();
    }
    static class AppUpdateService
    {
        public static string DefaultUpdatesDirectory
        {
            get
            {
                if (Environment.GetEnvironmentVariable("EXO_ROUTING_BARRIER") == "1")
                    Fixture.Barrier("primary");
                return Fixture.PathFor("updates");
            }
        }
        public static string Normalize(string version) => version;
    }

    static class HostIdleDiagnostics
    {
        public static bool IsDiagCommand(string[] args)
        {
            if (Environment.GetEnvironmentVariable(UpdateStartupHealth.NonceVariable) is not null)
                Fixture.Barrier("worker-child");
            return false;
        }
        public static bool TryHandleActivationArgs(string[] args)
        {
            File.AppendAllLines(Fixture.PathFor("forwarded"), args);
            return false;
        }
    }
    sealed class NamedPipeHostTransport { public bool HasActiveWireSession => true; }

    public sealed partial class WebHostBridge
    {
        private object? PrimaryTransport => null;

        private void PostEvent(string name, object? data) => throw new NotSupportedException(name);

        internal static void DispatchPendingOpens()
        {
            var bridge = new WebHostBridge();
            while (true)
            {
                var pending = JsonSerializer.SerializeToElement(bridge.AppPendingOpen());
                if (pending.GetProperty("room").GetString() is { } room)
                    File.AppendAllLines(Fixture.PathFor("places"), [room]);
                if (!pending.GetProperty("more").GetBoolean()) return;
            }
        }
    }
    static class RuneHostSession
    {
        public sealed record Options(string PipeName, bool SpawnUi, string? UiExecutableOverride);
        public static Options? TryParse(string[] args, Action<string> onWarning) => null;
        public static void RequestActivate() { }
        public static void Activate(string[] forwarded)
        {
            if (HostIdleDiagnostics.TryHandleActivationArgs(forwarded)) return;
            if (ExoLinks.Find(forwarded) is { } place) WebHostBridge.QueueOpen(place);
            RequestActivate();
        }
        public static int Run(Options options)
        {
            File.WriteAllLines(Fixture.PathFor("primary-args"), ExoLauncher.Program.LaunchArgs);
            WebHostBridge.DispatchPendingOpens();
            File.WriteAllText(Fixture.PathFor("running"), Environment.ProcessId.ToString());
            if (Environment.GetEnvironmentVariable("EXO_ROUTING_RECEIPT_BARRIER") == "1")
                Fixture.Barrier("before-receipt");
            UpdateStartupHealth.BootstrapServed();
            UpdateStartupHealth.FramePresented(1);
            UpdateStartupHealth.UpdateControlsProbed();
            if (!UpdateStartupHealth.UiCertifiedHealthy(AppServices.RunningVersion, UpdateStartupHealth.LaunchToken, 1, 0))
                throw new InvalidOperationException("The fixture did not certify the promoted launch.");
            SpinWait.SpinUntil(() => File.Exists(Fixture.PathFor("stop")), TimeSpan.FromSeconds(45));
            return 0;
        }
    }
}

namespace ExoLauncher.Services.DiscordHost
{
    static class DiscordCustodianMode
    {
        public static bool Wants(string[] args) => args.Contains("--discord-custodian", StringComparer.OrdinalIgnoreCase);
        public static int Run(string[] args) => throw new NotSupportedException();
    }
}