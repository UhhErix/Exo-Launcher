using System.ComponentModel;
using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;
using ExoLauncher.Helpers;
using Microsoft.Win32;

namespace ExoLauncher.Services;

internal sealed class ChipsetUpdate(string vendor, ChipsetUpdate.IHost host, string folder, int settleSeconds = 15)
{
    internal const long MaxBytes = 250L << 20;
    internal const long MinBytes = 20L << 20;

    internal const string AmdPage = "https://www.amd.com/en/support/downloads/drivers.html/chipsets/am5/x870e.html";

    internal const string IntelPage = "https://www.intel.com/content/www/us/en/download/19347/chipset-inf-utility.html";

    private const int RestartNeeded = 3010, RestartStarted = 1641;

    internal interface IHost
    {
        string? Installed();
        Task<Package?> ReadLatestAsync(CancellationToken ct);
        bool GameRunning();
        bool InCall();
        bool OnBattery();
        bool WindowsAsks();
        string RestartMarks();
        Task DownloadAsync(Package package, string path, CancellationToken ct);
        bool Verified(string path, Package package);
        Task<int> InstallAsync(string path, CancellationToken ct);
        string? Advised(string version);
    }

    internal sealed record Package(string Version, string Url, string? Sha256 = null);

    internal enum Phase { Installing, Restart, Failed }

    internal sealed record Status(Phase Phase, string Version, string? Reason, DateTime At);

    internal static ChipsetUpdate Amd { get; } = new("amd", new NativeHost("amd"), Path.Combine(PathHelper.AppDataDir, "amd-chipset"));
    internal static ChipsetUpdate Intel { get; } = new("intel", new NativeHost("intel"), Path.Combine(PathHelper.AppDataDir, "intel-chipset"));

    internal static ChipsetUpdate? For(string? cpu) => PcHealth.ChipsetVendor(cpu) switch { "amd" => Amd, "intel" => Intel, _ => null };

    internal static ChipsetUpdate? ThisPc => For(PcHealth.CpuName());

    internal static Package AmdPackage(string version) => new(version, $"https://drivers.amd.com/drivers/amd_chipset_software_{version}.exe");

    internal static string Arguments(string vendor) => vendor == "amd" ? "/S" : "/exenoui /exenoupdates /qn /norestart";

    internal string Vendor => vendor;
    internal string Maker => GpuDriverUpdate.Maker(vendor);

    private readonly Lock _gate = new();
    private Status? _status;
    private bool _loaded;
    private Task? _running;
    private DateTime? _lastFinishedUtc;
    internal bool IsInstalling { get { lock (_gate) return _running is { IsCompleted: false }; } }
    internal DateTime? LastFinishedUtc { get { lock (_gate) return _lastFinishedUtc; } }
    private readonly LatestCache<Package> _newest = new($"{GpuDriverUpdate.Maker(vendor)}'s chipset page", TimeSpan.FromHours(12), Path.Combine(folder, "chipset-newest.json"));


    private string StatePath => Path.Combine(folder, "chipset-update.json");

    private (string? Version, long At)? _installed;

    internal string? Installed()
    {
        lock (_gate)
            if (_installed is { } kept && Environment.TickCount64 - kept.At < 60_000) return kept.Version;
        var version = host.Installed();
        lock (_gate) _installed = (version, Environment.TickCount64);
        return version;
    }

    internal bool WindowsAsks() => host.WindowsAsks();

    internal string? Busy() => Blocked(host);

    internal static string? Blocked(IHost host) =>
        DriverInstallSignal.Installing || GpuDriverUpdate.Updating is not null ? "A graphics driver update is running"
        : host.GameRunning() ? "A game is running" : host.InCall() ? "You're in a Discord call" : host.OnBattery() ? "Your PC is on battery" : null;

    internal static Status? Outcome(string maker, int exitCode, string? after, string latest, string marksBefore, string marksAfter, DateTime at)
    {
        var restart = exitCode is RestartNeeded or RestartStarted || (marksAfter.Length > 0 && marksAfter != marksBefore);
        var updated = VersionNumber.AtLeast(after, latest);
        if (updated || ((exitCode is 0 or RestartNeeded or RestartStarted) && restart)) return restart ? new Status(Phase.Restart, latest, null, at) : null;
        return new Status(Phase.Failed, latest, exitCode == 0 ? $"{maker}'s installer finished, but the driver is still {after ?? "not installed"}." : Stopped(maker, exitCode), at);
    }

    internal static string Stopped(string maker, int exitCode) => exitCode switch
    {
        1602 => "The install was canceled, so nothing changed.",
        1618 => "Another install was running, so nothing changed.",
        _ => $"{maker}'s installer stopped (code {exitCode}).",
    };

    internal Status? Current(string? latest, DateTime bootedAt)
    {
        lock (_gate)
        {
            Load();
            if (_running is { IsCompleted: false } && _status is { Phase: Phase.Installing }) return _status;
            if (_status is { Phase: Phase.Restart } restart && restart.At < bootedAt) Save(null);
            if (_status is { Phase: Phase.Failed } failed && failed.Version != latest) return null;
            return _status is { Phase: Phase.Installing } ? null : _status;
        }
    }

    internal bool Tick(bool enabled, bool idle, Package? latest, DateTime bootedAt)
    {
        if (!enabled || !idle || latest is null) return false;
        var installed = host.Installed();
        if (!PcHealth.ChipsetBehind(installed, latest.Version) || Current(latest.Version, bootedAt) is not null) return false;
        if (host.WindowsAsks() || Blocked(host) is not null) return false;
        return Start(installed, latest) is null;
    }

    internal string? Start(string? installed, Package latest)
    {
        if (!PcHealth.ChipsetBehind(installed, latest.Version)) return $"The {Maker} chipset driver is up to date.";
        if (host.Advised(latest.Version) is { } advised) return advised;
        if (Blocked(host) is { } blocked) return blocked + ", so the update waits.";
        lock (_gate)
        {
            if (_running is { IsCompleted: false }) return null;
            Load();
            Save(new Status(Phase.Installing, latest.Version, null, DateTime.UtcNow));
            _running = Task.Run(() => RunAsync(installed, latest, CancellationToken.None));
        }
        return null;
    }

    internal Task Running
    {
        get { lock (_gate) return _running ?? Task.CompletedTask; }
    }

    private static void Step(string phase, string? version, string? message) => ChipsetInstallSignal.Report(new(phase, version, message));

    internal async Task RunAsync(string? installed, Package latest, CancellationToken ct)
    {
        var log = Maker + " chipset: ";
        var package = Path.Combine(folder, Path.GetFileName(new Uri(latest.Url).LocalPath));
        Status? end;
        try
        {
            Directory.CreateDirectory(folder);
            AppLog.Info($"{log}{installed} installed, downloading {latest.Version} from {latest.Url}.");
            Step("downloading", latest.Version, "Downloading the chipset driver");
            await host.DownloadAsync(latest, package, ct).ConfigureAwait(false);
            if (!host.Verified(package, latest)) throw new InvalidDataException($"The download isn't {Maker}'s signed installer.");
            AppLog.Info($"{log}{Path.GetFileName(package)} ({new FileInfo(package).Length / 1048576} MB) is signed by {Maker}.");
            if (Blocked(host) is { } blocked) throw new InvalidOperationException(blocked + ", so the update waits.");
            if (host.Advised(latest.Version) is { } advised) throw new InvalidDataException(advised);
            var before = host.RestartMarks();
            AppLog.Info($"{log}installing silently ({Arguments(vendor)}).");
            Step("installing", latest.Version, $"Installing {Maker} chipset {latest.Version}. Windows will ask for permission");
            var exit = await host.InstallAsync(package, ct).ConfigureAwait(false);
            var after = host.Installed();
            for (var waited = 0; waited < settleSeconds && !Updated(after, latest.Version); waited++)
            {
                await Task.Delay(1000, ct).ConfigureAwait(false);
                after = host.Installed();
            }
            end = Outcome(Maker, exit, after, latest.Version, before, host.RestartMarks(), DateTime.UtcNow);
            AppLog.Info($"{log}installer exited {exit}; driver now {after ?? "unknown"}; {end?.Phase.ToString().ToLowerInvariant() ?? "done"}{(end?.Reason is { } why ? ": " + why : "")}");
            Step(end?.Phase.ToString().ToLowerInvariant() ?? "done", latest.Version, end?.Reason ?? $"{Maker} chipset {latest.Version} installed");
        }
        catch (InvalidOperationException ex)
        {
            AppLog.Info(log + ex.Message);
            lock (_gate) { Save(null); _installed = null; }
            return;
        }
        catch (Win32Exception ex) when (ex.NativeErrorCode == 1223)
        {
            end = new Status(Phase.Failed, latest.Version, "Windows didn't get permission, so nothing changed.", DateTime.UtcNow);
            AppLog.Info(log + "permission refused.");
            Step("failed", latest.Version, end.Reason);
        }
        catch (Exception ex) when (ex is HttpRequestException or TaskCanceledException or TimeoutException or IOException or UnauthorizedAccessException or InvalidDataException or Win32Exception)
        {
            end = new Status(Phase.Failed, latest.Version, ex is InvalidDataException ? ex.Message : "The update stopped. Your driver is unchanged.", DateTime.UtcNow);
            AppLog.Warn(log + "update failed: " + ex.Message);
            Step("failed", latest.Version, end.Reason);
        }
        finally
        {
            lock (_gate) _lastFinishedUtc = DateTime.UtcNow;
            try { DeletionGate.DeleteFile(package); DeletionGate.DeleteFile(package + ".part"); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { AppLog.Debug(log + "the installer wasn't removed: " + ex.Message); }
        }
        lock (_gate) { Save(end); _installed = null; }
    }

    private static bool Updated(string? installed, string latest) => !PcHealth.ChipsetBehind(installed, latest) && installed is not null;

    private void Load()
    {
        if (_loaded) return;
        _loaded = true;
        try { _status = File.Exists(StatePath) ? JsonSerializer.Deserialize<Status>(File.ReadAllText(StatePath)) : null; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or NotSupportedException) { _status = null; }
    }

    private void Save(Status? status)
    {
        _status = status;
        try
        {
            if (status is null) { DeletionGate.DeleteFile(StatePath); return; }
            Directory.CreateDirectory(folder);
            AtomicFile.WriteAllText(StatePath, JsonSerializer.Serialize(status));
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { AppLog.Warn($"{Maker} chipset: the update state wasn't saved: " + ex.Message); }
    }

    internal Task<Package?> LatestAsync() => _newest.GetAsync("package", async ct =>
    {
        var found = await host.ReadLatestAsync(ct).ConfigureAwait(false);
        if (found is not null) return found;
        AppLog.Info($"{Maker} chipset: {Maker}'s page names no driver version.");
        return _newest.Kept("package");
    }, CancellationToken.None);

    internal static DateTime BootedAt() => DateTime.UtcNow - TimeSpan.FromMilliseconds(Environment.TickCount64);

    internal static bool IntelChipsetEntry(string? name, string? publisher) =>
        publisher?.Contains("Intel", StringComparison.OrdinalIgnoreCase) == true && name is { } n
        && (n.Contains("Chipset Device Software", StringComparison.OrdinalIgnoreCase) || n.Trim().Equals("SetupChipset", StringComparison.OrdinalIgnoreCase));

    private sealed class NativeHost(string vendor) : IHost
    {
        private static readonly HttpClient Http = ExoHttp.Create(TimeSpan.FromMinutes(10));

        public string? Installed() => vendor == "amd" ? AmdInstalled() : IntelInstalled();

        public async Task<Package?> ReadLatestAsync(CancellationToken ct)
        {
            if (vendor != "amd") return GpuDriverUpdate.IntelChipset(await GpuDriverUpdate.GetTextAsync(vendor, IntelPage, ct).ConfigureAwait(false));
            return PcHealth.LatestChipset(await GpuDriverUpdate.GetTextAsync(vendor, AmdPage, ct).ConfigureAwait(false)) is { } version ? AmdPackage(version) : null;
        }

        public bool GameRunning() => App.Services.Launcher.AnyGameRunning || LeanSignal.Active || MainWindow.RunningLibraryGames().Count > 0;
        public bool InCall() => DiscordClient.DiscordSession.Current?.InCall == true;
        public bool OnBattery() => new PcHealth.NativePower().Battery();

        public bool WindowsAsks() => ElevatedCommands.WindowsAsks();

        public string? Advised(string version) => DriverAdvisories.Shared.Refuse(DriverAdvisories.Chipset(vendor, PcHealth.CpuName()), version);

        public string RestartMarks()
        {
            try
            {
                using var session = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Control\Session Manager");
                var renames = session?.GetValue("PendingFileRenameOperations") is string[] files ? string.Join("|", files) : "";
                using var servicing = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending");
                using var update = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired");
                return renames.Length == 0 && servicing is null && update is null ? "" : $"{renames}#{servicing is not null}#{update is not null}";
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException) { return ""; }
        }

        public async Task DownloadAsync(Package package, string path, CancellationToken ct)
        {
            var maker = GpuDriverUpdate.Maker(vendor);
            var partial = path + ".part";
            using var request = GpuDriverUpdate.Request(vendor, package.Url);
            using var response = await Http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, ct).ConfigureAwait(false);
            response.EnsureSuccessStatusCode();
            if (response.RequestMessage?.RequestUri?.Host != GpuDriverUpdate.DownloadHost(vendor)) throw new InvalidDataException($"The download didn't come from {maker}.");
            if (response.Content.Headers.ContentLength is { } length && length is > MaxBytes or < MinBytes)
                throw new InvalidDataException($"{maker}'s download is {length / 1048576} MB, not the size of its chipset package.");
            await using (var source = await response.Content.ReadAsStreamAsync(ct).ConfigureAwait(false))
            await using (var target = new FileStream(partial, FileMode.Create, FileAccess.Write, FileShare.None, 1 << 20, useAsync: true))
            {
                var buffer = new byte[1 << 20];
                long done = 0;
                int read;
                while ((read = await StallGuard.ReadAsync(source, buffer, ct).ConfigureAwait(false)) > 0)
                {
                    done += read;
                    if (done > MaxBytes) throw new InvalidDataException($"{maker}'s download is larger than its chipset package.");
                    await target.WriteAsync(buffer.AsMemory(0, read), ct).ConfigureAwait(false);
                }
                if (response.Content.Headers.ContentLength is { } expected && done != expected) throw new InvalidDataException("The download was cut short.");
                if (done < MinBytes) throw new InvalidDataException($"{maker}'s download is too small to be its chipset package.");
            }
            File.Move(partial, path, true);
        }

        public bool Verified(string path, Package package)
        {
            if (!AuthenticodeVerifier.HasPublisher(path, vendor == "amd" ? GpuDriverUpdate.AmdPublisher : GpuDriverUpdate.IntelPublisher)) return false;
            if (!VersionNumber.Same(FileVersionInfo.GetVersionInfo(path).FileVersion, package.Version)) return false;
            if (package.Sha256 is null) return true;
            using var stream = File.OpenRead(path);
            return Convert.ToHexString(SHA256.HashData(stream)).Equals(package.Sha256, StringComparison.OrdinalIgnoreCase);
        }

        public async Task<int> InstallAsync(string path, CancellationToken ct)
        {
            using var install = Process.Start(new ProcessStartInfo(path, Arguments(vendor)) { UseShellExecute = true, Verb = "runas", WorkingDirectory = Path.GetDirectoryName(path)! })
                ?? throw new Win32Exception($"{GpuDriverUpdate.Maker(vendor)}'s installer did not start.");
            await install.WaitForExitAsync(ct).WaitAsync(TimeSpan.FromMinutes(30), ct).ConfigureAwait(false);
            return install.ExitCode;
        }

        private static string? AmdInstalled()
        {
            foreach (var view in (RegistryView[])[RegistryView.Registry32, RegistryView.Registry64])
            {
                try
                {
                    using var root = RegistryKey.OpenBaseKey(RegistryHive.LocalMachine, view);
                    using var key = root.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\AMD_Chipset_IODrivers");
                    if (key?.GetValue("DisplayVersion") is string version && !string.IsNullOrWhiteSpace(version)) return version.Trim();
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException) {  }
            }
            return null;
        }

        private static string? IntelInstalled()
        {
            string? found = null;
            void Keep(object? value)
            {
                if (value is string text && VersionNumber.Parse(text) is not null && (found is null || VersionNumber.Compare(text, found) > 0)) found = text.Trim();
            }
            foreach (var view in (RegistryView[])[RegistryView.Registry64, RegistryView.Registry32])
            {
                try
                {
                    using var root = RegistryKey.OpenBaseKey(RegistryHive.LocalMachine, view);
                    using var inf = root.OpenSubKey(@"SOFTWARE\Intel\InfInst");
                    Keep(inf?.GetValue("Version"));
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException) {  }
            }
            if (found is not null) return found;
            foreach (var view in (RegistryView[])[RegistryView.Registry64, RegistryView.Registry32])
            {
                try
                {
                    using var root = RegistryKey.OpenBaseKey(RegistryHive.LocalMachine, view);
                    using var uninstall = root.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall");
                    if (uninstall is null) continue;
                    foreach (var name in uninstall.GetSubKeyNames())
                    {
                        using var entry = uninstall.OpenSubKey(name);
                        if (IntelChipsetEntry(entry?.GetValue("DisplayName") as string, entry?.GetValue("Publisher") as string)) Keep(entry?.GetValue("DisplayVersion"));
                    }
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException) {  }
            }
            return found;
        }
    }
}
