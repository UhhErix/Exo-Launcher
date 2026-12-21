using System.ComponentModel;
using System.Net.Sockets;
using System.Reflection;
using System.Text.RegularExpressions;

namespace ExoLauncher.Helpers;

internal static class CrashFields
{
    private static readonly Lazy<HashSet<string>> Types = new(LoadedTypes);
    private static readonly Regex TypePattern = new(@"\A[A-Za-z_][A-Za-z_0-9]*(?:`[0-9]+)?(?:[.+][A-Za-z_][A-Za-z_0-9]*(?:`[0-9]+)?)*\z", RegexOptions.NonBacktracking);
    private static readonly Regex FramePattern = new(@"\A[A-Za-z_<>][A-Za-z0-9_<>`+]*(?:\.[A-Za-z_<>][A-Za-z0-9_<>`+]*)*(?:\|[0-9]+_[0-9]+)?\z", RegexOptions.NonBacktracking);
    private static readonly Regex LocalPattern = new(@"<[^>]+>g__[A-Za-z_][A-Za-z0-9_]*\|[0-9]+_[0-9]+\z", RegexOptions.NonBacktracking);
    private static readonly Regex ModulePattern = new(@"\A[A-Za-z0-9_.+-]{1,64}\.(dll|exe|sys|drv)\z", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

    internal static string TypeName(string? name) => name is { Length: <= 120 } && TypePattern.IsMatch(name) ? name : "?";

    internal static string Module(string? name) => name is { Length: <= 68 } && ModulePattern.IsMatch(name) ? name : "?";

    internal static string Frame(string frame, int limit = 200)
    {
        var raw = frame.StartsWith('…') ? frame[1..] : frame;
        if (!FramePattern.IsMatch(raw) || raw.Contains('|') && !LocalPattern.IsMatch(raw)) return "?";
        if (frame.Length <= limit) return frame;
        var dot = frame.IndexOf('.', frame.Length - limit);
        return dot < 0 ? "?" : "…" + frame[(dot + 1)..];
    }

    private static readonly string[] TrustedPrefixes = ["System", "Microsoft", "mscorlib", "netstandard", "WinRT", "Windows", "ExoLauncher", "ExoCapture"];

    internal static bool Trusted(Assembly assembly) => !assembly.IsDynamic && assembly.GetName().Name is { } name &&
        TrustedPrefixes.Any(prefix => name.StartsWith(prefix, StringComparison.Ordinal));

    private static HashSet<string> LoadedTypes()
    {
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            if (!Trusted(assembly)) continue;
            Type?[] types;
            try { types = assembly.GetTypes(); }
            catch (ReflectionTypeLoadException ex) { types = ex.Types; }
            catch { continue; }
            foreach (var type in types)
            {
                if (type is null) continue;
                names.Add(type.Name);
                if (type.FullName is { } full) names.Add(full);
            }
        }
        return names;
    }

    internal static string ObjectName(string? name) => name is not null && Types.Value.Contains(TypeName(name)) ? name : "?";

    internal static string ParameterName(string name) => Regex.IsMatch(name, @"\A[A-Za-z_][A-Za-z0-9_]{0,40}\z") ? name : "?";

    internal static string Parameter(Exception ex, string name)
    {
        if (ParameterName(name) == "?") return "?";
        try
        {
            if (CrashBreadcrumb.Methods(ex).Take(3).Any(method =>
                method?.GetParameters().Any(parameter => parameter.Name == name) == true)) return name;
        }
        catch { }
        return "?";
    }

    internal static string Facts(Exception ex) => CrashFacts.Capture(ex).ToString();
}

internal sealed record CrashFacts
{
    public string? Object { get; init; }
    public string? Param { get; init; }
    public int? Win32 { get; init; }
    public string? Socket { get; init; }
    public int? Http { get; init; }
    public string? HttpErr { get; init; }
    public ushort? Io { get; init; }
    public int? Inners { get; init; }
    public int? MsgLen { get; init; }

    internal static CrashFacts Capture(Exception ex)
    {
        int? length;
        try { length = ex.Message.Length; } catch { length = null; }
        return new CrashFacts
        {
            Object = ex is ObjectDisposedException disposed ? CrashFields.ObjectName(disposed.ObjectName) : null,
            Param = ex is ArgumentException { ParamName: { } param } ? CrashFields.Parameter(ex, param) : null,
            Win32 = (ex as Win32Exception)?.NativeErrorCode,
            Socket = ex is SocketException socket ? Enum.GetName(socket.SocketErrorCode) ?? "?" : null,
            Http = (int?)(ex as HttpRequestException)?.StatusCode,
            HttpErr = ex is HttpRequestException http ? Enum.GetName(http.HttpRequestError) ?? "?" : null,
            Io = ex is IOException && ((ex.HResult >> 16) & 0x1fff) == 7 ? (ushort)(ex.HResult & 0xffff) : null,
            Inners = ex is AggregateException aggregate ? Math.Min(99, aggregate.InnerExceptions.Count) : null,
            MsgLen = length
        };
    }

    internal CrashFacts Validated() => this with
    {
        Object = Object is null ? null : CrashFields.ObjectName(Object),
        Param = Param is null ? null : CrashFields.ParameterName(Param),
        Socket = Socket is null || Enum.IsDefined(typeof(SocketError), Socket) ? Socket : "?",
        HttpErr = HttpErr is null || Enum.IsDefined(typeof(HttpRequestError), HttpErr) ? HttpErr : "?",
        Inners = Inners is >= 0 and <= 99 ? Inners : null,
        MsgLen = MsgLen is >= 0 ? MsgLen : null,
    };

    public override string ToString()
    {
        var facts = new List<string>();
        if (Object is not null) facts.Add($"object={Object}");
        if (Param is not null) facts.Add($"param={Param}");
        if (Win32 is not null) facts.Add($"win32={Win32}");
        if (Socket is not null) facts.Add($"socket={Socket}");
        if (Http is not null) facts.Add($"http={Http}");
        if (HttpErr is not null) facts.Add($"httperr={HttpErr}");
        if (Io is not null) facts.Add($"io={Io}");
        if (Inners is not null) facts.Add($"inners={Inners}");
        facts.Add("msglen=" + (MsgLen?.ToString(System.Globalization.CultureInfo.InvariantCulture) ?? "?"));
        return string.Join(' ', facts);
    }
}
