using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using ExoLauncher.Helpers;
using ExoLauncher.Models;
using Microsoft.Win32;

namespace ExoLauncher.Services;

internal sealed partial class GameQosPolicy(GameQosPolicy.ISystem system, string statePath)
{
    internal const string FileName = "exo-qos-policies.json";
    internal static string DefaultPath => Path.Combine(PathHelper.AppDataDir, FileName);
    internal const string PolicyRegRoot = @"SOFTWARE\Policies\Microsoft\Windows\QoS";
    internal const string TcpipQosKey = @"SYSTEM\CurrentControlSet\Services\Tcpip\QoS";
    internal const string DoNotUseNlaValue = "Do not use NLA";
    internal const int DscpExpeditedForwarding = 46;
    internal const string VoicePolicyName = "Exo_DSCP_ExoVoice";
    internal const string VoiceExeName = "ExoLauncher.exe";
    internal const string RouterNote = "Tags outgoing game traffic with DSCP 46 (EF). Only routers with SQM/DSCP QoS (OpenWrt CAKE, ASUS/Ubiquiti) or Wi-Fi WMM honor it; ISPs strip DSCP on the internet.";

    internal static GameQosPolicy Shared { get; } = new(new NativeSystem(), DefaultPath);

    internal interface ISystem
    {
        IReadOnlyDictionary<string, (string AppName, int Dscp)> ReadPolicies();
        string? ReadDoNotUseNla();
        Task<bool> RunElevatedAsync(IReadOnlyList<string> lines, CancellationToken ct);
        bool TryAttachLivePolicy(string policyName, string exeName) => false;
    }

    internal sealed record Entry(string GameId, string Title, string ExeName, string PolicyName, bool Enabled);

    internal sealed record State(IReadOnlyList<Entry> Games, bool NlaBypassed, string Note);

    internal sealed record Saved(string? PriorDoNotUseNla, Dictionary<string, string> Policies, Dictionary<string, string>? ObservedExes = null);

    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);
    private readonly SemaphoreSlim _gate = new(1, 1);

    private static readonly string[] StubSubstrings =
    [
        "bootstrapper", "bootstrap", "launcher",
        "crashreporter", "crashreport", "crashhandler", "crashpad", "bugsplat", "sentry", "werfault", "dumpsender", "bssndrpt", "minidump",
        "unins", "uninst", "setup", "install", "prereq",
        "redist", "vcredist", "vc_redist", "dxsetup", "directx", "dotnet", "oalinst",
        "updater", "patcher", "diagnos",
        "webhelper", "cefprocess",
        "easyanticheat", "battleye", "beservice", "belauncher", "beclient", "bedaisy", "anticheat", "vanguard", "gameguard", "punkbuster", "pbsvc",
        "socialclub", "activationui", "link2ea", "eadesktop", "ubisoftconnect",
    ];

    internal static string PolicyNameFor(string gameId)
    {
        var clean = NonAlnum().Replace(gameId ?? "", "_").Trim('_');
        if (clean.Length == 0) clean = "game";
        if (clean.Length > 48) clean = clean[..48];
        return "Exo_DSCP_" + clean;
    }

    internal static bool IsStubOrHelperExe(string? fileName)
    {
        if (!IsSafeExeName(fileName)) return true;
        if (AntiCheatCheck.ForFile(fileName!) is not null) return true;
        var stem = Path.GetFileNameWithoutExtension(fileName!);
        if (string.IsNullOrWhiteSpace(stem)) return true;
        foreach (var word in StubSubstrings)
        {
            if (stem.Contains(word, StringComparison.OrdinalIgnoreCase)) return true;
        }
        if (stem.StartsWith("eac", StringComparison.OrdinalIgnoreCase)
            || stem.StartsWith("ndp", StringComparison.OrdinalIgnoreCase)
            || stem.EndsWith("_eac", StringComparison.OrdinalIgnoreCase)
            || stem.EndsWith("-eac", StringComparison.OrdinalIgnoreCase)
            || stem.EndsWith("_be", StringComparison.OrdinalIgnoreCase)
            || stem.EndsWith("-be", StringComparison.OrdinalIgnoreCase))
            return true;
        return false;
    }

    internal static bool IsShippingExe(string? fileName) =>
        !string.IsNullOrWhiteSpace(fileName)
        && (fileName.EndsWith("-Win64-Shipping.exe", StringComparison.OrdinalIgnoreCase)
            || fileName.EndsWith("-WinGDK-Shipping.exe", StringComparison.OrdinalIgnoreCase)
            || fileName.EndsWith("-Shipping.exe", StringComparison.OrdinalIgnoreCase));

    internal static string? SelectBestExe(IEnumerable<string> candidatePaths)
    {
        var candidates = new List<(string Name, bool Shipping, long Size, bool InBinaries, int Order)>();
        var order = 0;
        foreach (var raw in candidatePaths)
        {
            order++;
            if (string.IsNullOrWhiteSpace(raw)) continue;
            var name = Path.GetFileName(raw.Trim());
            if (!IsSafeExeName(name) || IsStubOrHelperExe(name)) continue;
            long size = 0;
            try
            {
                var info = new FileInfo(raw);
                if (info.Exists) size = info.Length;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException or PathTooLongException) { }
            var norm = raw.Replace('/', '\\');
            var inBinaries = norm.Contains(@"\Binaries\Win64\", StringComparison.OrdinalIgnoreCase)
                || norm.Contains(@"\Binaries\WinGDK\", StringComparison.OrdinalIgnoreCase)
                || norm.Contains(@"\bin\win64\", StringComparison.OrdinalIgnoreCase)
                || norm.Contains(@"\x64\", StringComparison.OrdinalIgnoreCase);
            candidates.Add((name, IsShippingExe(name), size, inBinaries, order));
        }
        if (candidates.Count == 0) return null;
        return candidates
            .OrderByDescending(c => c.Shipping)
            .ThenByDescending(c => c.Size)
            .ThenByDescending(c => c.InBinaries)
            .ThenBy(c => c.Order)
            .First().Name;
    }

    internal static string? ExeNameFor(GameEntry game) => ExeNameFor(game, null);

    internal static string? ExeNameFor(GameEntry game, IReadOnlyDictionary<string, string>? observed)
    {
        if (observed is not null && observed.TryGetValue(game.Id, out var seen) && IsSafeExeName(seen) && !IsStubOrHelperExe(seen))
            return seen;

        if (!string.IsNullOrWhiteSpace(game.Path))
        {
            var trimmed = game.Path.Trim();
            if (trimmed.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
            {
                var name = Path.GetFileName(trimmed);
                if (IsSafeExeName(name) && !IsStubOrHelperExe(name)) return name;
                var parent = Path.GetDirectoryName(trimmed);
                if (!string.IsNullOrWhiteSpace(parent) && Directory.Exists(parent))
                    return SelectBestExe(EnumerateCandidatePaths(parent, game.LaunchTarget));
                return null;
            }
        }

        var found = new List<string>(GpuPreference.ProgramsOf(game));
        if (!string.IsNullOrWhiteSpace(game.Path) && Directory.Exists(game.Path))
        {
            foreach (var extra in EnumerateCandidatePaths(game.Path, game.LaunchTarget))
            {
                if (!found.Contains(extra, StringComparer.OrdinalIgnoreCase)) found.Add(extra);
            }
        }
        return SelectBestExe(found);
    }

    private static IReadOnlyList<string> EnumerateCandidatePaths(string root, string? launchTarget)
    {
        var found = new List<string>();
        void AddFile(string file)
        {
            try
            {
                var full = Path.GetFullPath(file);
                if (found.Count < 48 && File.Exists(full) && PathHelper.IsUnderRoot(full, root)
                    && !found.Contains(full, StringComparer.OrdinalIgnoreCase))
                    found.Add(full);
            }
            catch (Exception ex) when (ex is ArgumentException or NotSupportedException or PathTooLongException) { }
        }
        if (!string.IsNullOrWhiteSpace(launchTarget) && launchTarget.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
            AddFile(launchTarget);
        string[] usual = ["", "bin", "Bin", "x64", "Win64", @"Binaries\Win64", @"Binaries\WinGDK", @"Binaries\Win32", @"bin\x64", @"game\bin\win64"];
        var extraDirs = new List<string>(usual);
        try
        {
            foreach (var sub in Directory.EnumerateDirectories(root).Take(16))
            {
                var rel = Path.GetRelativePath(root, sub);
                if (rel.Equals("Engine", StringComparison.OrdinalIgnoreCase)) continue;
                extraDirs.Add(Path.Combine(rel, "Binaries", "Win64"));
                extraDirs.Add(Path.Combine(rel, "Binaries", "WinGDK"));
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        foreach (var rel in extraDirs)
        {
            try
            {
                var dir = Path.Combine(root, rel);
                if (!Directory.Exists(dir)) continue;
                foreach (var file in Directory.EnumerateFiles(dir, "*.exe", SearchOption.TopDirectoryOnly).Take(40))
                    AddFile(file);
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }
        return found;
    }

    internal static string? ResolveLiveExeName(int foregroundPid, IReadOnlyCollection<int> gameTreePids, IReadOnlyList<ProcessRow> processes)
    {
        if (gameTreePids.Count == 0 || processes.Count == 0) return null;
        var tree = gameTreePids as IReadOnlySet<int> ?? gameTreePids.ToHashSet();
        var candidates = new List<(string Name, bool Foreground, bool Shipping, long WorkingSet, long CpuTime)>();
        foreach (var row in processes)
        {
            if (row.Pid <= 4 || !tree.Contains(row.Pid) || string.IsNullOrWhiteSpace(row.Name)) continue;
            var name = row.Name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? row.Name : row.Name + ".exe";
            if (!IsSafeExeName(name) || IsStubOrHelperExe(name)) continue;
            candidates.Add((name, row.Pid == foregroundPid, IsShippingExe(name), row.PrivateWorkingSet, row.CpuTime));
        }
        if (candidates.Count == 0) return null;
        return candidates
            .OrderByDescending(c => c.Shipping)
            .ThenByDescending(c => c.Foreground)
            .ThenByDescending(c => c.WorkingSet)
            .ThenByDescending(c => c.CpuTime)
            .First().Name;
    }

    internal string? ObserveRunningGame(GameEntry game, int foregroundPid, IReadOnlyCollection<int> gameTreePids, IReadOnlyList<ProcessRow> processes)
    {
        var liveExe = ResolveLiveExeName(foregroundPid, gameTreePids, processes);
        if (liveExe is null) return null;
        var policy = PolicyNameFor(game.Id);
        if (!IsSafePolicyName(policy)) return liveExe;
        if (!_gate.Wait(0)) return liveExe;
        try
        {
            var saved = Load();
            var observed = new Dictionary<string, string>(saved.ObservedExes ?? new(StringComparer.OrdinalIgnoreCase), StringComparer.OrdinalIgnoreCase);
            var changed = !observed.TryGetValue(game.Id, out var prevSeen) || !string.Equals(prevSeen, liveExe, StringComparison.OrdinalIgnoreCase);
            observed[game.Id] = liveExe;

            var active = system.ReadPolicies();
            var hasSavedPolicy = saved.Policies.ContainsKey(policy);
            var hasActivePolicy = active.TryGetValue(policy, out var activeInfo);
            var needsRebind = (hasSavedPolicy || hasActivePolicy)
                && (!hasActivePolicy || activeInfo.Dscp != DscpExpeditedForwarding || !string.Equals(activeInfo.AppName, liveExe, StringComparison.OrdinalIgnoreCase));

            var nextPolicies = new Dictionary<string, string>(saved.Policies, StringComparer.OrdinalIgnoreCase);
            if (needsRebind && system.TryAttachLivePolicy(policy, liveExe))
            {
                nextPolicies[policy] = liveExe;
                changed = true;
                AppLog.Info($"QoS DSCP 46 live-rebound for {game.Title} to {liveExe}.");
            }
            if ((nextPolicies.Count > 0 || active.Count > 0)
                && (!active.TryGetValue(VoicePolicyName, out var voiceInfo) || voiceInfo.Dscp != DscpExpeditedForwarding))
            {
                system.TryAttachLivePolicy(VoicePolicyName, VoiceExeName);
            }

            if (changed) Save(new Saved(saved.PriorDoNotUseNla, nextPolicies, observed));
            return liveExe;
        }
        finally
        {
            _gate.Release();
        }
    }

    internal static bool IsSafeExeName(string? name) =>
        !string.IsNullOrWhiteSpace(name)
        && name.Length <= 128
        && name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)
        && SafeExePattern().IsMatch(name);

    internal static bool IsSafePolicyName(string? name) =>
        !string.IsNullOrWhiteSpace(name) && SafePolicyPattern().IsMatch(name);

    internal State Read(IEnumerable<GameEntry> library)
    {
        var saved = Load();
        var active = system.ReadPolicies();
        var nla = string.Equals(system.ReadDoNotUseNla(), "1", StringComparison.Ordinal);
        var list = new List<Entry>();
        foreach (var game in library.Where(g => g.Installed).OrderBy(g => g.Title, StringComparer.OrdinalIgnoreCase))
        {
            if (ExeNameFor(game, saved.ObservedExes) is not { } exe) continue;
            var policy = PolicyNameFor(game.Id);
            var enabled = active.TryGetValue(policy, out var info)
                && info.Dscp == DscpExpeditedForwarding
                && string.Equals(info.AppName, exe, StringComparison.OrdinalIgnoreCase);
            list.Add(new(game.Id, game.Title, exe, policy, enabled));
        }
        return new(list, nla, RouterNote);
    }

    internal async Task<string?> SetAsync(GameEntry game, bool enable, CancellationToken ct)
    {
        if (!await _gate.WaitAsync(0, ct).ConfigureAwait(false))
            return "Exo is still updating QoS policies. Try again when it's done.";
        try
        {
            var saved = Load();
            var policy = PolicyNameFor(game.Id);
            var exe = ExeNameFor(game, saved.ObservedExes);
            if (!IsSafePolicyName(policy) || (enable && exe is null))
                return "Exo couldn't identify a valid game executable for QoS tagging.";

            var lines = new List<string>();
            if (enable)
            {
                var priorNla = saved.Policies.Count == 0 ? system.ReadDoNotUseNla() : saved.PriorDoNotUseNla;
                var nextPolicies = new Dictionary<string, string>(saved.Policies, StringComparer.OrdinalIgnoreCase)
                {
                    [policy] = exe!,
                };
                if (!Save(new Saved(priorNla, nextPolicies, saved.ObservedExes)))
                    return "Exo couldn't save the QoS record, so nothing changed.";

                lines.AddRange(BuildEnableLines(policy, exe!));
                if (!await system.RunElevatedAsync(lines, ct).ConfigureAwait(false))
                {
                    Save(saved);
                    return "Windows' permission was declined, so nothing changed.";
                }
                var verified = system.ReadPolicies();
                if (!verified.TryGetValue(policy, out var after) || after.Dscp != DscpExpeditedForwarding)
                {
                    Save(saved);
                    return "Windows didn't create the QoS DSCP policy.";
                }
                AppLog.Info($"QoS DSCP 46 enabled for {game.Title} ({exe}).");
                return null;
            }
            else
            {
                var nextPolicies = new Dictionary<string, string>(saved.Policies, StringComparer.OrdinalIgnoreCase);
                nextPolicies.Remove(policy);
                var restoreNla = nextPolicies.Count == 0;
                lines.AddRange(BuildDisableLines(policy, restoreNla, saved.PriorDoNotUseNla));
                if (restoreNla && system.ReadPolicies().ContainsKey(VoicePolicyName))
                    lines.AddRange(BuildDisableLines(VoicePolicyName, restoreNla: false, priorNla: null));
                if (!await system.RunElevatedAsync(lines, ct).ConfigureAwait(false))
                    return "Windows' permission was declined, so nothing changed.";

                if (!Save(new Saved(restoreNla ? null : saved.PriorDoNotUseNla, nextPolicies, saved.ObservedExes)))
                    return "QoS policy removed, but Exo couldn't update its record.";
                AppLog.Info($"QoS DSCP 46 removed for {game.Title}.");
                return null;
            }
        }
        finally
        {
            _gate.Release();
        }
    }

    internal async Task<string?> EnableAllAsync(IEnumerable<GameEntry> library, CancellationToken ct)
    {
        if (!await _gate.WaitAsync(0, ct).ConfigureAwait(false))
            return "Exo is still updating QoS policies. Try again when it's done.";
        try
        {
            var missing = Read(library).Games.Where(g => !g.Enabled && IsSafePolicyName(g.PolicyName) && IsSafeExeName(g.ExeName)).ToList();
            if (missing.Count == 0) return null;

            var saved = Load();
            var priorNla = saved.Policies.Count == 0 ? system.ReadDoNotUseNla() : saved.PriorDoNotUseNla;
            var nextPolicies = new Dictionary<string, string>(saved.Policies, StringComparer.OrdinalIgnoreCase);
            foreach (var g in missing) nextPolicies[g.PolicyName] = g.ExeName;
            if (!Save(new Saved(priorNla, nextPolicies, saved.ObservedExes)))
                return "Exo couldn't save the QoS record, so nothing changed.";

            var lines = missing.SelectMany(g => BuildEnableLines(g.PolicyName, g.ExeName)).ToList();
            lines.AddRange(BuildEnableLines(VoicePolicyName, VoiceExeName));
            if (!await system.RunElevatedAsync(lines, ct).ConfigureAwait(false))
            {
                Save(saved);
                return "Windows' permission was declined, so nothing changed.";
            }
            var verified = system.ReadPolicies();
            var failed = missing.Where(g => !verified.TryGetValue(g.PolicyName, out var after) || after.Dscp != DscpExpeditedForwarding).ToList();
            if (failed.Count > 0)
            {
                foreach (var g in failed) nextPolicies.Remove(g.PolicyName);
                Save(new Saved(nextPolicies.Count == 0 ? null : priorNla, nextPolicies, saved.ObservedExes));
            }
            AppLog.Info($"QoS DSCP 46 enabled for {missing.Count - failed.Count} of {missing.Count} games.");
            return failed.Count == 0 ? null : $"Windows didn't create the QoS policy for {failed.Count} game{(failed.Count == 1 ? "" : "s")}.";
        }
        finally
        {
            _gate.Release();
        }
    }

    internal static IReadOnlyList<string> BuildEnableLines(string policyName, string exeName)
    {
        if (!IsSafePolicyName(policyName) || !IsSafeExeName(exeName)) return [];
        var reg = Path.Combine(Environment.SystemDirectory, "reg.exe");
        var key = $@"HKLM\{PolicyRegRoot}\{policyName}";
        var ps = $"Remove-NetQosPolicy -Name '{policyName}' -Confirm:$false -ErrorAction SilentlyContinue; New-NetQosPolicy -Name '{policyName}' -AppPathNameMatchCondition '{exeName}' -DSCPAction {DscpExpeditedForwarding} -PolicyStore PersistentStore -ErrorAction SilentlyContinue | Out-Null";
        return
        [
            $"{reg} add \"HKLM\\{TcpipQosKey}\" /v \"{DoNotUseNlaValue}\" /t REG_SZ /d \"1\" /f",
            $"{reg} add \"{key}\" /v Version /t REG_SZ /d \"1.0\" /f",
            $"{reg} add \"{key}\" /v \"Application Name\" /t REG_SZ /d \"{exeName}\" /f",
            $"{reg} add \"{key}\" /v Protocol /t REG_SZ /d \"*\" /f",
            $"{reg} add \"{key}\" /v \"Local Port\" /t REG_SZ /d \"*\" /f",
            $"{reg} add \"{key}\" /v \"Local IP\" /t REG_SZ /d \"*\" /f",
            $"{reg} add \"{key}\" /v \"Local IP Prefix Length\" /t REG_SZ /d \"*\" /f",
            $"{reg} add \"{key}\" /v \"Remote Port\" /t REG_SZ /d \"*\" /f",
            $"{reg} add \"{key}\" /v \"Remote IP\" /t REG_SZ /d \"*\" /f",
            $"{reg} add \"{key}\" /v \"Remote IP Prefix Length\" /t REG_SZ /d \"*\" /f",
            $"{reg} add \"{key}\" /v \"DSCP Value\" /t REG_SZ /d \"{DscpExpeditedForwarding}\" /f",
            $"{reg} add \"{key}\" /v \"Throttle Rate\" /t REG_SZ /d \"-1\" /f",
            $"{LeftoverScan.PowerShell} -NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand {Convert.ToBase64String(Encoding.Unicode.GetBytes(ps))}",
        ];
    }

    internal static IReadOnlyList<string> BuildDisableLines(string policyName, bool restoreNla, string? priorNla)
    {
        if (!IsSafePolicyName(policyName)) return [];
        var reg = Path.Combine(Environment.SystemDirectory, "reg.exe");
        var key = $@"HKLM\{PolicyRegRoot}\{policyName}";
        var ps = $"Remove-NetQosPolicy -Name '{policyName}' -Confirm:$false -ErrorAction SilentlyContinue | Out-Null";
        var lines = new List<string>
        {
            $"{LeftoverScan.PowerShell} -NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand {Convert.ToBase64String(Encoding.Unicode.GetBytes(ps))}",
            $"{reg} delete \"{key}\" /f >nul 2>&1",
        };
        if (restoreNla)
        {
            if (priorNla is not null && SafeNlaPattern().IsMatch(priorNla))
                lines.Add($"{reg} add \"HKLM\\{TcpipQosKey}\" /v \"{DoNotUseNlaValue}\" /t REG_SZ /d \"{priorNla}\" /f");
            else
                lines.Add($"{reg} delete \"HKLM\\{TcpipQosKey}\" /v \"{DoNotUseNlaValue}\" /f >nul 2>&1");
        }
        return lines;
    }

    private Saved Load()
    {
        try
        {
            if (File.Exists(statePath) && JsonSerializer.Deserialize<Saved>(File.ReadAllText(statePath), Json) is { } s)
                return new(
                    s.PriorDoNotUseNla,
                    s.Policies ?? new(StringComparer.OrdinalIgnoreCase),
                    s.ObservedExes is not null ? new(s.ObservedExes, StringComparer.OrdinalIgnoreCase) : null);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException) { }
        return new(null, new(StringComparer.OrdinalIgnoreCase), null);
    }

    private bool Save(Saved saved)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(statePath)!);
            AtomicFile.WriteAllText(statePath, JsonSerializer.Serialize(saved, Json));
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    [GeneratedRegex(@"[^A-Za-z0-9_-]+", RegexOptions.CultureInvariant)]
    private static partial Regex NonAlnum();

    [GeneratedRegex(@"^Exo_DSCP_[A-Za-z0-9_-]{1,64}$", RegexOptions.CultureInvariant)]
    private static partial Regex SafePolicyPattern();

    [GeneratedRegex(@"^[A-Za-z0-9 _.-]+\.exe$", RegexOptions.CultureInvariant | RegexOptions.IgnoreCase)]
    private static partial Regex SafeExePattern();

    [GeneratedRegex(@"^[01]$", RegexOptions.CultureInvariant)]
    private static partial Regex SafeNlaPattern();

    internal sealed class NativeSystem : ISystem
    {
        public IReadOnlyDictionary<string, (string AppName, int Dscp)> ReadPolicies()
        {
            var found = new Dictionary<string, (string, int)>(StringComparer.OrdinalIgnoreCase);
            try
            {
                using var root = Registry.LocalMachine.OpenSubKey(PolicyRegRoot);
                if (root is null) return found;
                foreach (var sub in root.GetSubKeyNames())
                {
                    if (!IsSafePolicyName(sub)) continue;
                    using var key = root.OpenSubKey(sub);
                    var app = key?.GetValue("Application Name") as string;
                    var rawDscp = key?.GetValue("DSCP Value")?.ToString();
                    if (!string.IsNullOrWhiteSpace(app) && int.TryParse(rawDscp, out var dscp))
                        found[sub] = (app, dscp);
                }
            }
            catch (Exception ex) when (ex is System.Security.SecurityException or UnauthorizedAccessException or IOException) { }
            return found;
        }

        public string? ReadDoNotUseNla()
        {
            try
            {
                using var key = Registry.LocalMachine.OpenSubKey(TcpipQosKey);
                return key?.GetValue(DoNotUseNlaValue)?.ToString();
            }
            catch (Exception ex) when (ex is System.Security.SecurityException or UnauthorizedAccessException or IOException) { return null; }
        }

        public Task<bool> RunElevatedAsync(IReadOnlyList<string> lines, CancellationToken ct) =>
            ReplacedApps.RemoveAsAdminAsync(lines, ct);

        public bool TryAttachLivePolicy(string policyName, string exeName)
        {
            if (HostMode.IsDisposable || !IsSafePolicyName(policyName) || !IsSafeExeName(exeName)) return false;
            try
            {
                using var nla = Registry.LocalMachine.CreateSubKey(TcpipQosKey, writable: true);
                nla?.SetValue(DoNotUseNlaValue, "1", RegistryValueKind.String);
                using var key = Registry.LocalMachine.CreateSubKey($@"{PolicyRegRoot}\{policyName}", writable: true);
                if (key is null) return false;
                key.SetValue("Version", "1.0", RegistryValueKind.String);
                key.SetValue("Application Name", exeName, RegistryValueKind.String);
                key.SetValue("Protocol", "*", RegistryValueKind.String);
                key.SetValue("Local Port", "*", RegistryValueKind.String);
                key.SetValue("Local IP", "*", RegistryValueKind.String);
                key.SetValue("Local IP Prefix Length", "*", RegistryValueKind.String);
                key.SetValue("Remote Port", "*", RegistryValueKind.String);
                key.SetValue("Remote IP", "*", RegistryValueKind.String);
                key.SetValue("Remote IP Prefix Length", "*", RegistryValueKind.String);
                key.SetValue("DSCP Value", DscpExpeditedForwarding.ToString(), RegistryValueKind.String);
                key.SetValue("Throttle Rate", "-1", RegistryValueKind.String);
                return true;
            }
            catch (Exception ex) when (ex is System.Security.SecurityException or UnauthorizedAccessException or IOException)
            {
                return false;
            }
        }
    }
}
