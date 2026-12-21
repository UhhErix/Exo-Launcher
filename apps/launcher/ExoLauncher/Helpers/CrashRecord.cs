using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace ExoLauncher.Helpers;

internal sealed record CrashDetail(string Type, int Hr, CrashFacts Facts, string First, string[] Exo)
{
    internal static CrashDetail Capture(Exception ex)
    {
        var frames = CrashBreadcrumb.ExtractFrames(ex);
        return new(CrashFields.TypeName(ex.GetType().Name), ex.HResult, CrashFacts.Capture(ex),
            frames.FirstOrDefault() ?? "none", frames.Where(CrashBreadcrumb.IsExoFrame).Take(3).ToArray());
    }

    private static string Frame(string? value) =>
        value == "none" ? value : value is { Length: <= 200 } && value.Contains('.') ? CrashFields.Frame(value) : "?";

    internal CrashDetail Validated() => new(CrashFields.TypeName(Type), Hr, (Facts ?? new()).Validated(), Frame(First),
        (Exo ?? []).Take(3).Select(Frame).Where(CrashBreadcrumb.IsExoFrame).ToArray());

    internal string Frames(bool inner) =>
        $"{(inner ? "Inner first" : "First")} frame: {First}\n{(inner ? "Inner " : "")}Exo frames: {(Exo.Length == 0 ? "none" : string.Join(" | ", Exo))}";
}

internal sealed record CrashRecord
{
    private static readonly JsonSerializerOptions Options = new(JsonSerializerDefaults.Web)
    {
        NumberHandling = JsonNumberHandling.Strict,
        PropertyNameCaseInsensitive = false,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull
    };

    public int Format => 4;
    public string App => "launcher";
    public string Version { get; init; } = "0.0.0";
    public string OsBuild { get; init; } = "0.0";
    public DateTime RecordedUtc { get; init; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingDefault)]
    public bool UnknownLegacyTime { get; init; }
    public string Kind { get; init; } = "unknown";
    public string ErrorType { get; init; } = CrashReport.AppErrorKind;
    public string? Source { get; init; }
    public uint? Tid { get; init; }
    public CrashDetail? Outer { get; init; }
    public CrashDetail? Inner { get; init; }
    public uint? Code { get; init; }
    public string? Mod { get; init; }
    public ulong? Off { get; init; }
    public string? Managed { get; init; }
    public string[]? Log { get; init; }
    public int Sends { get; init; }

    internal static CrashRecord ManagedCrash(Exception ex, DateTime now, string source)
    {
        var inner = CrashBreadcrumb.Innermost(ex);
        var outer = CrashDetail.Capture(ex);
        return new()
        {
            Kind = "crash", RecordedUtc = now, ErrorType = outer.Type, Source = CrashBreadcrumb.Source(source),
            Tid = (uint)Environment.CurrentManagedThreadId, Outer = outer,
            Inner = ReferenceEquals(inner, ex) ? null : CrashDetail.Capture(inner)
        };
    }

    internal static CrashRecord? Native(string line, DateTime now, bool legacy = false)
    {
        var match = Regex.Match(line, @"\Abreadcrumb source=native-unhandled code=0x([0-9A-F]{8}) mod=([^ ]{1,68}) off=0x([0-9A-F]{1,16}) tid=([0-9]{1,10})(?: managed=([^ ]{1,120}))?\z");
        if (!match.Success || !uint.TryParse(match.Groups[4].Value, out var tid)) return null;
        var mod = CrashFields.Module(match.Groups[2].Value);
        if (legacy && (mod == "?" || match.Groups[5].Success)) return null;
        var code = Convert.ToUInt32(match.Groups[1].Value, 16);
        return new()
        {
            Kind = legacy ? "legacy" : "native", RecordedUtc = now, Source = "native-unhandled",
            ErrorType = $"NativeException_0x{code:X8}", Code = code, Mod = mod,
            Off = Convert.ToUInt64(match.Groups[3].Value, 16), Tid = tid,
            Managed = code == 0xE0434352 && match.Groups[5].Success ? CrashFields.TypeName(match.Groups[5].Value) : null
        };
    }

    private static string LegacyType(string? type) =>
        CrashFields.TypeName(type) != "?" && (type!.EndsWith("Exception", StringComparison.Ordinal) ||
            Regex.IsMatch(type, @"\ANativeException_0x[0-9A-F]{8}\z")) ? type : CrashReport.AppErrorKind;

    private static string? Text(JsonObject root, string key) =>
        root[key] is JsonValue value && value.TryGetValue<string>(out var text) ? text : null;

    private static CrashRecord Legacy(JsonObject root, DateTime recorded)
    {
        var type = LegacyType(Text(root, "errorType"));
        var lines = (Text(root, "excerpt") ?? "").ReplaceLineEndings("\n").Split('\n', 4);
        var index = 0;
        if (type.StartsWith("NativeException_0x", StringComparison.Ordinal) &&
            Regex.IsMatch(lines[0], @"\AExo Launcher [0-9.]+ · Windows [0-9.]+ · [0-9-]+ [0-9:]+ UTC\z"))
        {
            index = 1;
            if (lines.Length > 1 && Regex.IsMatch(lines[1], @"\AFrom an earlier run: [0-9-]+ [0-9:]+ UTC\z")) index++;
        }
        var native = Native(lines.ElementAtOrDefault(index) ?? "", recorded, legacy: true);
        if (native is not null && (index == 0 || native.ErrorType == type)) return native;
        return new CrashRecord { Kind = "legacy", RecordedUtc = recorded, ErrorType = type };
    }

    internal static CrashReport.Payload Read(JsonObject root, DateTime recorded, PendingReports.Identity id, bool unknownTime)
    {
        CrashRecord? data = null;
        if (root["format"] is JsonValue format && format.TryGetValue<int>(out var version) && version == 4)
        {
            try { data = root.Deserialize<CrashRecord>(Options); }
            catch (JsonException) { }
            data = data?.Validated(recorded) ?? new CrashRecord { RecordedUtc = recorded };
        }
        else data = Legacy(root, recorded) with { UnknownLegacyTime = unknownTime };
        var payload = data.Render(Text(root, "version") ?? "", Text(root, "osBuild") ?? "");
        if (data.Kind == "legacy" || data.Log is null) return payload;
        return CrashReport.Attach(payload, data.Log.Where(IsLogEntry), id.UserName, id.Profile, id.MachineName);
    }

    private static bool IsLogEntry(string? entry) => entry is { Length: <= CrashReport.MaxExcerpt } &&
        Regex.IsMatch(entry, @"\A(?:\[[0-9T:.\-]+Z\] (?:INFO|WARN|ERROR|CRASH|DEBUG) |\[entry omitted: [0-9]+ chars\]\z)");

    private CrashRecord Validated(DateTime fallback)
    {
        var clean = new CrashRecord { RecordedUtc = RecordedUtc.Kind == DateTimeKind.Utc ? RecordedUtc : fallback };
        if (Kind == "legacy") clean = clean with { UnknownLegacyTime = UnknownLegacyTime };
        var log = Log?.TakeLast(300).ToArray();
        if (Kind == "crash" && Outer is not null && Tid is > 0 and <= int.MaxValue)
        {
            var outer = Outer.Validated();
            return clean with { Kind = Kind, Outer = outer, Inner = Inner?.Validated(), Tid = Tid,
                Source = CrashBreadcrumb.Source(Source), ErrorType = outer.Type, Log = log };
        }
        if (Kind is "native" or "legacy" && Source == "native-unhandled" && Code is uint code && Off.HasValue && Tid.HasValue)
            return clean with { Kind = Kind, Source = Source, Code = code, Mod = CrashFields.Module(Mod), Off = Off, Tid = Tid,
                ErrorType = $"NativeException_0x{code:X8}",
                Managed = Kind == "native" && code == 0xE0434352 && Managed is not null ? CrashFields.TypeName(Managed) : null };
        if (Kind == "legacy") return clean with { Kind = Kind, ErrorType = LegacyType(ErrorType) };
        if (Kind == "app" && CrashReport.SubmittedKinds.Contains(ErrorType))
            return clean with { Kind = Kind, ErrorType = ErrorType, Log = log };
        return clean;
    }

    internal CrashReport.Payload Render(string version, string windows)
    {
        var body = "Error (unknown)";
        var hr = 0;
        var site = "none";
        if (Outer is { } outer)
        {
            hr = outer.Hr;
            site = outer.Exo.FirstOrDefault() ?? Inner?.Exo.FirstOrDefault() ?? "none";
            body = $"Error (crash): {outer.Type}\nhr=0x{hr:X8} tid={Tid}\nFacts: {outer.Facts}\nStack summary:\n" +
                outer.Frames(false);
            if (Inner is { } inner)
                body += $"\nInner exception: {inner.Type} hr=0x{inner.Hr:X8}\nFacts: {inner.Facts}\n" + inner.Frames(true);
        }
        else if (Code is uint code && Off is ulong off && Tid is uint tid)
        {
            hr = unchecked((int)code);
            site = $"{Mod}+{off:X}";
            body = CrashBreadcrumb.FormatNativeLine(code, Mod, (nuint)off, tid, Managed);
        }
        else if (Kind == "app") body = $"Error (app): {ErrorType}";
        else if (Kind == "legacy" && ErrorType != CrashReport.AppErrorKind) body = $"Error (crash): {ErrorType}";
        if (Kind == "legacy") body += "\nDetails withheld: report recorded by an earlier version.";
        var payload = CrashReport.Structured(ErrorType, body, version, windows, RecordedUtc, hr, site);
        return payload with { Record = this with { Version = payload.Version, OsBuild = payload.OsBuild, ErrorType = payload.ErrorType, Log = null } };
    }

    internal string Serialize(int sends) => JsonSerializer.Serialize(this with { Sends = sends }, Options);
}
