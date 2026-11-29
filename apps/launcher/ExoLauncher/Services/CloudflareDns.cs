using System.Net;
using System.Net.Sockets;
using System.Text.RegularExpressions;

namespace ExoLauncher.Services;

/// <summary>
/// Best settings › Network › Cloudflare DNS, encrypted: on each network adapter in use (up, a physical Ethernet or Wi-Fi
/// device with a gateway; never a virtual switch, VPN, Hyper-V or loopback adapter), the DNS servers Windows Settings
/// calls "Manual": 1.1.1.1 and 1.0.0.1, and 2606:4700:4700::1111 and 2606:4700:4700::1001 where the adapter runs IPv6,
/// each with DNS over HTTPS on with the automatic template (Windows 11 knows Cloudflare's,
/// https://cloudflare-dns.com/dns-query, and the address is registered with it first where it isn't). The per-adapter
/// switch is the one Settings writes: InterfaceSpecificParameters\{guid}\DohInterfaceSettings\Doh\&lt;ip&gt; (Doh6 for IPv6),
/// DohFlags a QWORD whose bits are DNS_DOH_SERVER_SETTINGS' (0x1 automatic template, 0x2 own template, 0x4 fallback to
/// plain text, 0x10 discovery of designated resolvers); Exo writes 1 (automatic, no fallback) and counts either template
/// bit without the fallback bit as encrypted. Everything here is pure: the adapter filter, the detection and the PowerShell lines that set and put
/// back each adapter, built only from addresses, GUIDs and interface numbers checked here. <see cref="NetworkBest"/> runs
/// them in its one elevated step.
/// </summary>
internal static partial class CloudflareDns
{
    internal static readonly string[] V4 = ["1.1.1.1", "1.0.0.1"];
    internal static readonly string[] V6 = ["2606:4700:4700::1111", "2606:4700:4700::1001"];
    internal const string Template = "https://cloudflare-dns.com/dns-query";
    internal const string Quad9Template = "https://dns.quad9.net/dns-query";
    internal const string GoogleTemplate = "https://dns.google/dns-query";
    internal const string InterfaceKey = @"SYSTEM\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters";

    internal sealed record Provider(string Id, string Name, IReadOnlyList<string> V4, IReadOnlyList<string> V6, string Template);

    internal sealed record ProbeStats(int Successes, int Attempts, double MedianMs, double P95Ms, double JitterMs);

    internal static readonly Provider Cloudflare = new("cloudflare", "Cloudflare", V4, V6, Template);
    internal static readonly Provider Quad9 = new("quad9", "Quad9", ["9.9.9.9", "149.112.112.112"], ["2620:fe::fe", "2620:fe::9"], Quad9Template);
    internal static readonly Provider Google = new("google", "Google", ["8.8.8.8", "8.8.4.4"], ["2001:4860:4860::8888", "2001:4860:4860::8844"], GoogleTemplate);
    internal static readonly IReadOnlyList<Provider> Providers = [Cloudflare, Quad9, Google];

    internal sealed record Selection(Provider V4, Provider V6)
    {
        internal string Label(bool ipv6) => !ipv6 || V4.Id == V6.Id ? V4.Name : $"{V4.Name} / {V6.Name}";
        internal IReadOnlyList<string> Servers(bool ipv6) => ipv6 ? [.. V4.V4, .. V6.V6] : [.. V4.V4];
    }

    internal static readonly Selection DefaultSelection = new(Cloudflare, Cloudflare);

    /// <summary>DNS_DOH_SERVER_SETTINGS_ENABLE_AUTO and _ENABLE: either one means the server is asked over HTTPS.</summary>
    internal const long AutoTemplate = 0x1, OwnTemplate = 0x2;

    /// <summary>DNS_DOH_SERVER_SETTINGS_FALLBACK_TO_UDP: a key with it isn't counted as encrypted, and Exo's write leaves it out.</summary>
    internal const long Fallback = 0x4;

    internal enum Kind { Ethernet, WiFi, Other }

    /// <summary>
    /// A network adapter as Windows lists it: its interface GUID ("{…}") and number, connection name, description, kind,
    /// whether it's up, its device instance id from the network class key (null when it has none: a software adapter),
    /// whether it has a gateway and whether IPv6 is bound to it.
    /// </summary>
    internal sealed record Nic(string Guid, int Index, string Name, string Description, Kind Kind, bool Up, string? DeviceId, bool Gateway, bool Ipv6);

    /// <summary>One per-adapter DoH key for a server address as it is: DohFlags (null: the key without the value).</summary>
    internal sealed record Doh(string Server, long? Flags);

    /// <summary>
    /// An adapter's DNS: the servers set by hand per family (null: from DHCP, the "Automatic" of Settings), the servers it
    /// uses now per family, and its per-adapter DoH keys for each address.
    /// </summary>
    internal sealed record Servers(IReadOnlyList<string>? Static4, IReadOnlyList<string>? Static6, IReadOnlyList<string> Now4, IReadOnlyList<string> Now6, IReadOnlyList<Doh> Doh4, IReadOnlyList<Doh> Doh6);

    internal sealed record Adapter(Nic Nic, Servers Dns);

    /// <summary>
    /// What one adapter had before Exo set it, for Off to put back exactly: the servers by hand per family (null: DHCP,
    /// which stays DHCP), whether Exo set IPv6 on it, and Cloudflare's DoH keys as they were (a key not listed didn't exist
    /// and is removed).
    /// </summary>
    internal sealed record Entry(string Guid, int Index, string Name, List<string>? Static4, List<string>? Static6, bool Ipv6, List<Doh> Doh4, List<Doh> Doh6, List<string>? Applied4 = null, List<string>? Applied6 = null);

    // Software adapters that can still look like Ethernet: Hyper-V's switch, VPNs and tunnels, other hypervisors, capture drivers.
    [GeneratedRegex(@"Hyper-V|Virtual|VPN|TAP-|WireGuard|Wintun|Tailscale|ZeroTier|VMware|VirtualBox|Npcap|Loopback|Pseudo|Wi-Fi Direct|Bluetooth", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex Software();

    [GeneratedRegex(@"^\{[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}\}$")]
    internal static partial Regex GuidName();

    /// <summary>An adapter in use: up, Ethernet or Wi-Fi, a PCI or USB device, with a gateway, and not a software adapter by its name.</summary>
    internal static bool InUse(Nic nic) =>
        nic.Up && nic.Gateway && nic.Kind is Kind.Ethernet or Kind.WiFi && nic.Index > 0 && GuidName().IsMatch(nic.Guid)
        && nic.DeviceId is { } device && NetworkTune.DeviceId().IsMatch(device) && !Software().IsMatch(nic.Description);

    /// <summary>An address as Windows writes it ("2606:4700:4700::1111"), or null: not an address, or one with a zone (%12).</summary>
    internal static string? Address(string? text) =>
        text?.Trim() is { Length: > 0 } t && t.All(c => char.IsAsciiHexDigit(c) || c is '.' or ':')
        && IPAddress.TryParse(t, out var ip)
        && (ip.AddressFamily == AddressFamily.InterNetworkV6 ? ip.ScopeId == 0 : t.Count(c => c == '.') == 3) ? ip.ToString() : null;

    /// <summary>The same servers, order aside.</summary>
    internal static bool Same(IReadOnlyList<string> servers, IReadOnlyList<string> wanted) =>
        servers.Select(Address).ToHashSet() is var have && have.SetEquals(wanted);

    /// <summary>DoH on with a template and no fallback to plain text (0x4): with fallback, a blocked HTTPS query goes out readable.</summary>
    internal static bool Encrypted(IReadOnlyList<Doh> keys, string server) =>
        keys.FirstOrDefault(k => Address(k.Server) == server) is { Flags: { } flags } && (flags & (AutoTemplate | OwnTemplate)) != 0 && (flags & Fallback) == 0;

    /// <summary>The same record for the same adapter: its servers by hand per family, in order, and Cloudflare's DoH keys (number and name aside).</summary>
    internal static bool Same(Entry a, Entry b) =>
        a.Guid.Equals(b.Guid, StringComparison.OrdinalIgnoreCase)
        && (a.Static4 ?? []).SequenceEqual(b.Static4 ?? []) && (a.Static6 ?? []).SequenceEqual(b.Static6 ?? [])
        && SameKeys(a.Doh4, b.Doh4) && SameKeys(a.Doh6, b.Doh6);

    private static bool SameKeys(IReadOnlyList<Doh> a, IReadOnlyList<Doh> b) =>
        a.Select(k => (Address(k.Server), k.Flags)).ToHashSet().SetEquals(b.Select(k => (Address(k.Server), k.Flags)));

    internal static string? TemplateFor(string? server)
    {
        if (Address(server) is not { } normalized) return null;
        foreach (var provider in Providers)
        {
            if (provider.V4.Contains(normalized) || provider.V6.Contains(normalized)) return provider.Template;
        }
        return null;
    }

    internal static Provider? ProviderFor(IReadOnlyList<string> servers, bool ipv6) =>
        Providers.FirstOrDefault(p => Same(servers, ipv6 ? p.V6 : p.V4));

    internal static IReadOnlyList<string> CandidateProbeTargets(bool ipv6)
    {
        var targets = new List<string>(ipv6 ? Providers.Count * 2 : Providers.Count);
        foreach (var p in Providers) targets.Add(p.V4[0]);
        if (ipv6)
        {
            foreach (var p in Providers) targets.Add(p.V6[0]);
        }
        return targets;
    }

    internal static ProbeStats? SummarizeSamples(IReadOnlyList<double> samples, int attempts)
    {
        var valid = samples.Where(s => s >= 0 && double.IsFinite(s)).ToList();
        if (valid.Count == 0) return null;
        var sorted = valid.Order().ToList();
        var count = sorted.Count;
        var median = count % 2 == 1 ? sorted[count / 2] : (sorted[count / 2 - 1] + sorted[count / 2]) / 2.0;
        var p95Index = Math.Clamp((int)Math.Ceiling(count * 0.95) - 1, 0, count - 1);
        var p95 = sorted[p95Index];
        double jitter = 0;
        if (valid.Count > 1)
        {
            double diffSum = 0;
            for (var i = 1; i < valid.Count; i++) diffSum += Math.Abs(valid[i] - valid[i - 1]);
            jitter = diffSum / (valid.Count - 1);
        }
        return new ProbeStats(valid.Count, Math.Max(attempts, valid.Count), median, p95, jitter);
    }

    internal static double? ScoreProbe(ProbeStats? stats)
    {
        if (stats is null || stats.Successes <= 0 || stats.Attempts <= 0) return null;
        if (stats.Attempts >= 3 && stats.Successes * 2 < stats.Attempts) return null;
        if (!double.IsFinite(stats.MedianMs) || stats.MedianMs < 0) return null;
        var jitter = double.IsFinite(stats.JitterMs) && stats.JitterMs > 0 ? stats.JitterMs : 0;
        var tail = double.IsFinite(stats.P95Ms) && stats.P95Ms > stats.MedianMs ? stats.P95Ms - stats.MedianMs : 0;
        var lossRate = Math.Clamp((stats.Attempts - stats.Successes) / (double)stats.Attempts, 0, 1);
        return stats.MedianMs + 0.35 * jitter + 0.15 * tail + lossRate * 100.0;
    }

    internal static Provider PickFastest(IReadOnlyDictionary<string, ProbeStats?> stats, bool ipv6)
    {
        Provider? best = null;
        var bestScore = double.PositiveInfinity;
        foreach (var provider in Providers)
        {
            var probeServer = ipv6 ? provider.V6[0] : provider.V4[0];
            if (stats.TryGetValue(probeServer, out var raw) && ScoreProbe(raw) is { } score && score < bestScore)
            {
                best = provider;
                bestScore = score;
            }
        }
        return best ?? Cloudflare;
    }

    internal static Selection PickFastestPair(IReadOnlyDictionary<string, ProbeStats?> stats, bool ipv6) =>
        new(PickFastest(stats, ipv6: false), ipv6 ? PickFastest(stats, ipv6: true) : Cloudflare);

    internal static Provider PickFastest(IReadOnlyDictionary<string, double?> latencies, bool ipv6)
    {
        var map = new Dictionary<string, ProbeStats?>(StringComparer.OrdinalIgnoreCase);
        foreach (var (server, ms) in latencies)
            map[server] = ms is { } v && v >= 0 && double.IsFinite(v) ? new ProbeStats(1, 1, v, v, 0) : null;
        return PickFastest(map, ipv6);
    }

    internal static Selection PickFastestPair(IReadOnlyDictionary<string, double?> latencies, bool ipv6) =>
        new(PickFastest(latencies, ipv6: false), ipv6 ? PickFastest(latencies, ipv6: true) : Cloudflare);

    internal static bool FamilyEncrypted(IReadOnlyList<string> servers, IReadOnlyList<Doh> keys)
    {
        if (servers.Count == 0) return false;
        foreach (var server in servers)
        {
            if (Address(server) is not { } normalized || !Encrypted(keys, normalized)) return false;
        }
        return true;
    }

    /// <summary>Encrypted DNS with DoH on every configured IPv4 server, and on every IPv6 server where the adapter runs IPv6.</summary>
    internal static bool IsOn(Adapter a) =>
        FamilyEncrypted(a.Dns.Now4, a.Dns.Doh4)
        && (!a.Nic.Ipv6 || FamilyEncrypted(a.Dns.Now6, a.Dns.Doh6));

    internal static bool IsOn(Adapter a, Selection selection) =>
        Same(a.Dns.Now4, selection.V4.V4) && selection.V4.V4.All(s => Encrypted(a.Dns.Doh4, s))
        && (!a.Nic.Ipv6 || Same(a.Dns.Now6, selection.V6.V6) && selection.V6.V6.All(s => Encrypted(a.Dns.Doh6, s)));

    /// <summary>Servers on, encryption missing: what a refused DoH step leaves.</summary>
    internal static bool ServersOnly(Adapter a) => ServersOnly(a, null);

    internal static bool ServersOnly(Adapter a, Selection? selection)
    {
        if (selection is not null)
            return Same(a.Dns.Now4, selection.V4.V4) && (!a.Nic.Ipv6 || Same(a.Dns.Now6, selection.V6.V6)) && !IsOn(a, selection);
        return Providers.Any(p => Same(a.Dns.Now4, p.V4))
            && (!a.Nic.Ipv6 || Providers.Any(p => Same(a.Dns.Now6, p.V6)))
            && !IsOn(a);
    }

    internal static string ActiveSummary(IReadOnlyList<Adapter> adapters)
    {
        var names = new List<string>();
        foreach (var a in adapters)
        {
            var v4 = ProviderFor(a.Dns.Now4, ipv6: false)?.Name ?? "Custom DoH";
            if (!a.Nic.Ipv6)
            {
                if (!names.Contains(v4)) names.Add(v4);
                continue;
            }
            var v6 = ProviderFor(a.Dns.Now6, ipv6: true)?.Name ?? "Custom DoH";
            var pair = v4 == v6 ? v4 : $"{v4} (IPv4) + {v6} (IPv6)";
            if (!names.Contains(pair)) names.Add(pair);
        }
        return names.Count == 0 ? "Encrypted DNS" : string.Join(", ", names);
    }

    /// <summary>What Off puts back for this adapter, read before Exo changes it.</summary>
    internal static Entry Snapshot(Adapter a) => Snapshot(a, null, null);

    internal static Entry Snapshot(Adapter a, Selection selection) =>
        Snapshot(a, selection.V4.V4, a.Nic.Ipv6 ? selection.V6.V6 : null);

    internal static Entry Snapshot(Adapter a, IReadOnlyList<string>? applied4, IReadOnlyList<string>? applied6)
    {
        var v4 = applied4 is { Count: > 0 } ? applied4 : V4;
        var v6 = applied6 is { Count: > 0 } ? applied6 : V6;
        return new(
            a.Nic.Guid, a.Nic.Index, a.Nic.Name,
            a.Dns.Static4 is { Count: > 0 } s4 ? [.. s4] : null,
            a.Dns.Static6 is { Count: > 0 } s6 ? [.. s6] : null,
            a.Nic.Ipv6,
            [.. a.Dns.Doh4.Where(k => Address(k.Server) is { } addr && v4.Contains(addr))],
            [.. a.Dns.Doh6.Where(k => Address(k.Server) is { } addr && v6.Contains(addr))],
            applied4 is { Count: > 0 } ? [.. applied4] : null,
            applied6 is { Count: > 0 } ? [.. applied6] : null);
    }

    internal static Entry MergeEntry(Entry existing, Entry current)
    {
        IReadOnlyList<string> prev4List = existing.Applied4 is { Count: > 0 } a4 ? a4 : V4;
        IReadOnlyList<string> next4List = current.Applied4 is { Count: > 0 } c4 ? c4 : V4;
        var prev4 = prev4List.ToHashSet(StringComparer.OrdinalIgnoreCase);
        var mergedApplied4 = prev4.Union(next4List, StringComparer.OrdinalIgnoreCase).ToList();
        var mergedDoh4 = existing.Doh4.Concat(current.Doh4.Where(k => Address(k.Server) is { } addr && !prev4.Contains(addr))).ToList();

        var ipv6 = existing.Ipv6 || current.Ipv6;
        List<string>? mergedApplied6 = null;
        var mergedDoh6 = existing.Doh6;
        if (ipv6)
        {
            IReadOnlyList<string> prev6List = existing.Applied6 is { Count: > 0 } a6 ? a6 : (existing.Ipv6 ? V6 : Array.Empty<string>());
            IReadOnlyList<string> next6List = current.Applied6 is { Count: > 0 } c6 ? c6 : (current.Ipv6 ? V6 : Array.Empty<string>());
            var prev6 = prev6List.ToHashSet(StringComparer.OrdinalIgnoreCase);
            mergedApplied6 = prev6.Union(next6List, StringComparer.OrdinalIgnoreCase).ToList();
            mergedDoh6 = existing.Doh6.Concat(current.Doh6.Where(k => Address(k.Server) is { } addr && !prev6.Contains(addr))).ToList();
        }
        return existing with
        {
            Index = current.Index,
            Name = current.Name,
            Ipv6 = ipv6,
            Doh4 = mergedDoh4,
            Doh6 = mergedDoh6,
            Applied4 = mergedApplied4,
            Applied6 = mergedApplied6,
        };
    }

    /// <summary>
    /// The PowerShell lines that register well-known DoH addresses Windows doesn't know yet with their templates (automatic
    /// upgrade on, no fallback to plain text). Null when an address isn't a supported well-known resolver.
    /// </summary>
    internal static IReadOnlyList<string>? Register(IReadOnlyList<string> missing)
    {
        var lines = new List<string>(missing.Count);
        foreach (var m in missing)
        {
            if (Address(m) is not { } addr || TemplateFor(addr) is not { } template) return null;
            lines.Add($"Add-DnsClientDohServerAddress -ServerAddress '{addr}' -DohTemplate '{template}' -AutoUpgrade $true -AllowFallbackToUdp $false");
        }
        return lines;
    }

    /// <summary>
    /// The lines that set one adapter: DoH on with the automatic template for each chosen address not already
    /// encrypted (before the servers, so the first lookup already goes over HTTPS), then the servers themselves. IPv6 only
    /// where the adapter runs it. Null when anything isn't what Windows itself names.
    /// </summary>
    internal static IReadOnlyList<string>? Apply(Adapter a, Selection? selection = null)
    {
        if (!GuidName().IsMatch(a.Nic.Guid) || a.Nic.Index <= 0) return null;
        var chosen = selection ?? DefaultSelection;
        var lines = new List<string>();
        foreach (var server in chosen.V4.V4.Where(s => !Encrypted(a.Dns.Doh4, s))) lines.Add(Flags(a.Nic.Guid, "Doh", server, AutoTemplate));
        if (a.Nic.Ipv6)
        {
            foreach (var server in chosen.V6.V6.Where(s => !Encrypted(a.Dns.Doh6, s))) lines.Add(Flags(a.Nic.Guid, "Doh6", server, AutoTemplate));
        }
        var servers = chosen.Servers(a.Nic.Ipv6);
        lines.Add($"Set-DnsClientServerAddress -InterfaceIndex {a.Nic.Index} -ServerAddresses {string.Join(',', servers.Select(s => $"'{s}'"))}");
        return lines;
    }

    /// <summary>
    /// The lines that put one adapter back as <paramref name="e"/> recorded it: each family to DHCP or to its servers by
    /// hand (netsh, which sets one family at a time), and Exo's DoH keys to their old DohFlags or gone. Null when
    /// anything recorded isn't an address, a GUID or an interface number.
    /// </summary>
    internal static IReadOnlyList<string>? Revert(Entry e)
    {
        if (!GuidName().IsMatch(e.Guid) || e.Index <= 0) return null;
        var lines = new List<string>();
        if (Family("ipv4", e.Index, e.Static4) is not { } v4) return null;
        lines.AddRange(v4);
        if (e.Ipv6)
        {
            if (Family("ipv6", e.Index, e.Static6) is not { } v6) return null;
            lines.AddRange(v6);
        }
        if (CheckedServers(e.Applied4, AddressFamily.InterNetwork, V4) is not { } applied4) return null;
        if (Keys(e.Guid, "Doh", applied4, e.Doh4) is not { } d4) return null;
        lines.AddRange(d4);
        if (e.Ipv6)
        {
            if (CheckedServers(e.Applied6, AddressFamily.InterNetworkV6, V6) is not { } applied6) return null;
            if (Keys(e.Guid, "Doh6", applied6, e.Doh6) is not { } d6) return null;
            lines.AddRange(d6);
        }
        return lines;
    }

    /// <summary>The lines that take back the registrations Exo added (only supported well-known DoH addresses).</summary>
    internal static IReadOnlyList<string> Unregister(IEnumerable<string> added) =>
        added.Select(Address).OfType<string>().Where(a => TemplateFor(a) is not null)
            .Select(a => $"Remove-DnsClientDohServerAddress -ServerAddress '{a}' -Confirm:$false").ToList();

    private static IReadOnlyList<string>? CheckedServers(IReadOnlyList<string>? recorded, AddressFamily family, IReadOnlyList<string> fallback)
    {
        if (recorded is not { Count: > 0 }) return fallback;
        var checkedList = new List<string>(recorded.Count);
        foreach (var raw in recorded)
        {
            if (Address(raw) is not { } addr || IPAddress.Parse(addr).AddressFamily != family) return null;
            checkedList.Add(addr);
        }
        return checkedList;
    }

    private static IReadOnlyList<string>? Family(string family, int index, IReadOnlyList<string>? servers)
    {
        if (servers is not { Count: > 0 }) return [$"netsh interface {family} set dnsservers name={index} source=dhcp"];
        var checkedServers = servers.Select(Address).ToList();
        var wanted = family == "ipv4" ? AddressFamily.InterNetwork : AddressFamily.InterNetworkV6;
        if (checkedServers.Any(s => s is null || IPAddress.Parse(s).AddressFamily != wanted)) return null;
        var lines = new List<string> { $"netsh interface {family} set dnsservers name={index} source=static address={checkedServers[0]} validate=no" };
        for (var i = 1; i < checkedServers.Count; i++) lines.Add($"netsh interface {family} add dnsservers name={index} address={checkedServers[i]} index={i + 1} validate=no");
        return lines;
    }

    private static IReadOnlyList<string>? Keys(string guid, string sub, IReadOnlyList<string> servers, IReadOnlyList<Doh> before)
    {
        var lines = new List<string>();
        foreach (var server in servers)
        {
            var was = before.FirstOrDefault(k => Address(k.Server) == server);
            if (was is null) lines.Add($"Remove-Item -LiteralPath '{Path(guid, sub, server)}' -Recurse -Force");
            else if (was.Flags is { } flags) lines.Add(Flags(guid, sub, server, flags));
            else lines.Add($"Remove-ItemProperty -LiteralPath '{Path(guid, sub, server)}' -Name DohFlags -Force");
        }
        return lines;
    }

    /// <summary>The per-adapter DoH key: InterfaceSpecificParameters\{guid}\DohInterfaceSettings\Doh\1.1.1.1 (Doh6 for IPv6).</summary>
    internal static string Path(string guid, string sub, string server) =>
        $@"HKLM:\{InterfaceKey}\{guid}\DohInterfaceSettings\{sub}\{server}";

    private static string Flags(string guid, string sub, string server, long flags) =>
        $"New-Item -Path '{Path(guid, sub, server)}' -Force | Out-Null; New-ItemProperty -LiteralPath '{Path(guid, sub, server)}' -Name DohFlags -PropertyType QWord -Value {flags} -Force | Out-Null";
}
