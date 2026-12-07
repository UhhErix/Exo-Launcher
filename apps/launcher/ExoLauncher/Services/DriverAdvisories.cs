using System.Buffers.Text;
using System.Globalization;
using System.Text.Json;
using System.Text.RegularExpressions;
using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

internal sealed class DriverAdvisories
{
    internal enum Advice { Skip, Back, Update }

    internal sealed record Advisory(string Id, string Device, string? From, string? Before, string Why, Advice Do, string? To,
        string Url, string Date, string? Game = null, int MinBuild = 0, int MaxBuild = int.MaxValue);

    internal sealed record Table(long Serial, IReadOnlyList<Advisory> Advisories);

    internal sealed record Conditions(IReadOnlyCollection<string> Games, int Build);

    internal const string FeedUrl = "https://updates.getexo.app/v1/advisories.json";

    internal const string PublicKey = "BKEDEIG8uzDtfLbZtLHJK1jINiWwANgrPMdehA96W77tNbQyzxHtv-lXFAHMMIBnOI9c76ix8wMt-TXCRCl2I3c";

    private const string Key = "feed";
    private const int MaxFeedBytes = 256 * 1024;
    private static readonly TimeSpan FirstWait = TimeSpan.FromSeconds(5);
    private static readonly TimeSpan MatchLimit = TimeSpan.FromMilliseconds(50);
    private static readonly HttpClient Http = ExoHttp.Create(TimeSpan.FromSeconds(30));

    internal static Table BuiltIn { get; } = Parse(ReadBuiltIn()) ?? throw new InvalidDataException("Exo's built-in driver advisories don't read.");

    internal static DriverAdvisories Shared { get; } = new(BuiltIn, Base64Url.DecodeFromChars(PublicKey), ThisPc,
        new LatestCache<string>("Exo's driver advisories", TimeSpan.FromDays(1), "driver-advisories.json"), FetchAsync);

    private readonly Table _builtIn;
    private readonly byte[] _key;
    private readonly Func<Conditions> _now;
    private readonly LatestCache<string>? _feed;
    private readonly Func<CancellationToken, Task<string?>>? _fetch;
    private Opened? _opened;

    private sealed record Opened(string Text, Table? Table);

    internal DriverAdvisories(Table builtIn, byte[] key, Func<Conditions> now, LatestCache<string>? feed = null, Func<CancellationToken, Task<string?>>? fetch = null)
    {
        _builtIn = builtIn;
        _key = key;
        _now = now;
        _feed = feed;
        _fetch = fetch;
    }

    internal Table Current
    {
        get
        {
            if (_feed?.Kept(Key) is not { } text) return _builtIn;
            var opened = _opened;
            if (opened is null || !ReferenceEquals(opened.Text, text)) _opened = opened = new Opened(text, Open(text, _key));
            return opened.Table is { } feed && feed.Serial > _builtIn.Serial ? feed : _builtIn;
        }
    }

    internal async Task RefreshAsync(CancellationToken ct)
    {
        if (_feed is null || _fetch is null) return;
        try { await _feed.GetAsync(Key, LookupAsync, ct).WaitAsync(FirstWait, ct).ConfigureAwait(false); }
        catch (TimeoutException) {  }
    }

    private async Task<string?> LookupAsync(CancellationToken ct)
    {
        var text = await _fetch!(ct).ConfigureAwait(false) ?? throw new FormatException("Exo's driver advisories were empty.");
        var table = Accept(text, _feed!.Kept(Key), _key);
        if (table.Serial > _builtIn.Serial) AppLog.Info($"Drivers: Exo's advisories feed {table.Serial} ({table.Advisories.Count} entries) is in force.");
        return text;
    }

    internal static Table Accept(string text, string? kept, ReadOnlySpan<byte> key)
    {
        var table = Open(text, key) ?? throw new FormatException("Exo's driver advisories didn't verify.");
        if (kept is not null && Open(kept, key) is { } before && table.Serial < before.Serial)
            throw new FormatException($"Exo's driver advisories went back from {before.Serial} to {table.Serial}.");
        return table;
    }

    internal Advisory? Against(string subject, string? version, Conditions? now = null) =>
        version is null ? null : Find(Current.Advisories, subject, version, now ?? _now());

    internal string? Refuse(string subject, string? version) =>
        Against(subject, version) is { } advisory ? Skipped(version!, advisory) + "." : null;

    internal static string Skipped(string version, Advisory advisory) => $"{version} skipped: {advisory.Why}";

    internal static string Gpu(string vendor, string? card) => $"gpu:{vendor} {card}".TrimEnd();

    internal static string Chipset(string vendor, string? cpu) => $"chipset:{vendor} {cpu?.Trim()}".TrimEnd();

    internal static Advisory? Find(IReadOnlyList<Advisory> table, string subject, string version, Conditions now)
    {
        var colon = subject.IndexOf(':', StringComparison.Ordinal);
        var kind = colon > 0 ? subject[..colon] : subject;
        return table.FirstOrDefault(a => now.Build >= a.MinBuild && now.Build <= a.MaxBuild
            && (a.Game is null || now.Games.Any(g => g.Contains(a.Game, StringComparison.OrdinalIgnoreCase)))
            && Matches(a.Device, subject)
            && (a.From is null || Compare(kind, version, a.From) >= 0)
            && (a.Before is null || Compare(kind, version, a.Before) < 0)
            && (a.From is not null || a.Before is not null || Compare(kind, version, version) is not null));
    }

    private static bool Matches(string pattern, string subject)
    {
        try { return Regex.IsMatch(subject, pattern, RegexOptions.IgnoreCase | RegexOptions.CultureInvariant, MatchLimit); }
        catch (Exception ex) when (ex is ArgumentException or RegexMatchTimeoutException) { return false; }
    }

    internal static int? Compare(string kind, string a, string b) =>
        kind == "ssd" ? Firmware(a, b)
        : VersionNumber.Parse(a) is null || VersionNumber.Parse(b) is null ? null
        : VersionNumber.Compare(a, b);

    internal static int? Firmware(string a, string b)
    {
        a = a.Trim().ToUpperInvariant();
        b = b.Trim().ToUpperInvariant();
        if (a.Length < 2 || b.Length < 2) return null;
        if (b.Length == 8 && b.EndsWith("WD", StringComparison.Ordinal))
            return a.Length == 8 && a.EndsWith("WD", StringComparison.Ordinal) && a[..3] == b[..3]
                && int.TryParse(a[..6], NumberStyles.None, CultureInfo.InvariantCulture, out var x)
                && int.TryParse(b[..6], NumberStyles.None, CultureInfo.InvariantCulture, out var y) ? x.CompareTo(y) : null;
        if (b.Length == 4 && char.IsAsciiLetter(b[3]) && int.TryParse(b[..3], NumberStyles.None, CultureInfo.InvariantCulture, out var sy))
            return a.Length == 4 && a[3] == b[3] && int.TryParse(a[..3], NumberStyles.None, CultureInfo.InvariantCulture, out var sx)
                ? sx.CompareTo(sy) : null;
        if (b.Length == 8 && char.IsAsciiLetter(b[5]) && char.IsAsciiDigit(b[6]) && char.IsAsciiDigit(b[7])
            && int.TryParse(b[..5], NumberStyles.None, CultureInfo.InvariantCulture, out var hy))
            return a.Length == 8 && a[5..] == b[5..] && int.TryParse(a[..5], NumberStyles.None, CultureInfo.InvariantCulture, out var hx)
                ? hx.CompareTo(hy) : null;
        if (b.Length == 7 && char.IsAsciiLetter(b[0]) && char.IsAsciiDigit(b[1]) && char.IsAsciiLetter(b[2]) && char.IsAsciiLetter(b[3])
            && int.TryParse(b[4..], NumberStyles.None, CultureInfo.InvariantCulture, out var cy))
            return a.Length == 7 && a[..4] == b[..4] && int.TryParse(a[4..], NumberStyles.None, CultureInfo.InvariantCulture, out var cx)
                ? cx.CompareTo(cy) : null;
        var dotB = b.IndexOf('.');
        if (dotB >= 5 && dotB < b.Length - 1 && int.TryParse(b[(dotB + 1)..], NumberStyles.None, CultureInfo.InvariantCulture, out var ky))
        {
            var dotA = a.IndexOf('.');
            return dotA == dotB && a[..dotA] == b[..dotB]
                && int.TryParse(a[(dotA + 1)..], NumberStyles.None, CultureInfo.InvariantCulture, out var kx)
                ? kx.CompareTo(ky) : null;
        }
        return a.Length == b.Length && a[1..] == b[1..] && char.IsAsciiDigit(a[0]) && char.IsAsciiDigit(b[0]) ? a[0].CompareTo(b[0]) : null;
    }

    internal static Table? Open(string envelope, ReadOnlySpan<byte> key)
    {
        byte[] payload, signature;
        try
        {
            using var doc = JsonDocument.Parse(envelope);
            if (doc.RootElement.ValueKind != JsonValueKind.Object || Text(doc.RootElement, "payload") is not { } p || Text(doc.RootElement, "signature") is not { } s) return null;
            payload = Convert.FromBase64String(p);
            signature = Convert.FromBase64String(s);
        }
        catch (Exception ex) when (ex is JsonException or FormatException) { return null; }
        return P256.Verify(key, payload, signature) ? Parse(payload) : null;
    }

    internal static Table? Parse(byte[] json)
    {
        try
        {
            ReadOnlyMemory<byte> text = json.AsSpan().StartsWith((ReadOnlySpan<byte>)[0xEF, 0xBB, 0xBF]) ? json.AsMemory(3) : json;
            using var doc = JsonDocument.Parse(text);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object || !root.TryGetProperty("serial", out var serial) || !serial.TryGetInt64(out var number)
                || !root.TryGetProperty("advisories", out var list) || list.ValueKind != JsonValueKind.Array) return null;
            var advisories = new List<Advisory>();
            foreach (var e in list.EnumerateArray())
            {
                if (e.ValueKind == JsonValueKind.Object && Entry(e) is { } advisory) advisories.Add(advisory);
                else AppLog.Warn("Drivers: an advisory was left out: " + (e.ValueKind == JsonValueKind.Object ? Text(e, "id") : e.ValueKind.ToString()));
            }
            return new Table(number, advisories);
        }
        catch (JsonException) { return null; }
    }

    private static Advisory? Entry(JsonElement e)
    {
        if (Text(e, "id") is not { } id || Text(e, "device") is not { } device || Text(e, "why") is not { } why
            || Text(e, "url") is not { } url || !url.StartsWith("https://", StringComparison.Ordinal) || Text(e, "date") is not { } date
            || !DateOnly.TryParseExact(date.Length == 7 ? date + "-01" : date, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out _)) return null;
        Advice? advice = Text(e, "do") switch { "skip" => Advice.Skip, "back" => Advice.Back, "update" => Advice.Update, _ => null };
        var to = Text(e, "to");
        if (advice is not { } doing || (doing != Advice.Skip && to is null)) return null;
        try { _ = new Regex(device, RegexOptions.IgnoreCase | RegexOptions.CultureInvariant, MatchLimit); }
        catch (ArgumentException) { return null; }
        return new Advisory(id, device, Text(e, "from"), Text(e, "before"), why, doing, to, url, date, Text(e, "game"),
            Int(e, "minBuild") ?? 0, Int(e, "maxBuild") ?? int.MaxValue);
    }

    private static string? Text(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String && v.GetString() is { Length: > 0 } s ? s : null;

    private static int? Int(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out var n) ? n : null;

    private static byte[] ReadBuiltIn()
    {
        using var stream = typeof(DriverAdvisories).Assembly.GetManifestResourceStream("DriverAdvisories.json")
            ?? throw new InvalidDataException("Exo's built-in driver advisories are missing.");
        using var memory = new MemoryStream();
        stream.CopyTo(memory);
        return memory.ToArray();
    }

    private static Conditions ThisPc() =>
        new([.. App.Services.Library.PeekCachedLibrary().Where(g => g.Installed).Select(g => g.Title)], Environment.OSVersion.Version.Build);

    private static async Task<string?> FetchAsync(CancellationToken ct)
    {
        using var response = await Http.GetAsync(FeedUrl, HttpCompletionOption.ResponseHeadersRead, ct).ConfigureAwait(false);
        response.EnsureSuccessStatusCode();
        if (response.Content.Headers.ContentLength > MaxFeedBytes) throw new FormatException("Exo's driver advisories are too large.");
        await using var stream = await response.Content.ReadAsStreamAsync(ct).ConfigureAwait(false);
        var buffer = new byte[MaxFeedBytes + 1];
        var read = 0;
        for (int n; read < buffer.Length && (n = await stream.ReadAsync(buffer.AsMemory(read), ct).ConfigureAwait(false)) > 0;) read += n;
        if (read > MaxFeedBytes) throw new FormatException("Exo's driver advisories are too large.");
        return System.Text.Encoding.UTF8.GetString(buffer, 0, read);
    }
}
