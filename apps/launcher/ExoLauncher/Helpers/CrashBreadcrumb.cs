using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace ExoLauncher.Helpers;

internal static unsafe partial class CrashBreadcrumb
{
    private const int MaxBreadcrumbChars = 512;
    private const uint GetModuleHandleExFlagFromAddress = 0x00000004;
    private const uint GetModuleHandleExFlagUnchangedRefCount = 0x00000002;
    private const int ExceptionContinueSearch = 0;

    [ThreadStatic]
    private static bool t_recording;

    [ThreadStatic]
    private static Type? t_lastManagedType;

    [ThreadStatic]
    private static bool t_remembering;

    private static Type? s_fatalManagedType;

    internal static void RememberFirstChance(Exception? ex)
    {
        if (t_remembering || ex is null) return;
        t_remembering = true;
        try { t_lastManagedType = ex.GetType(); }
        catch { }
        finally { t_remembering = false; }
    }

    internal static void RememberFatal(Exception? ex)
    {
        if (ex is null) return;
        try { Volatile.Write(ref s_fatalManagedType, ex.GetType()); }
        catch { }
    }

    internal static Type? LastFirstChanceTypeForTests => t_lastManagedType;

    internal static void ResetManagedTypesForTests()
    {
        t_lastManagedType = null;
        Volatile.Write(ref s_fatalManagedType, null);
    }

    private static string? ResolveNativeManagedType(Type? threadType)
    {
        var type = Volatile.Read(ref s_fatalManagedType) ?? threadType;
        return type is null ? null : SanitizeTypeName(type.Name);
    }

    private static int s_nativeFilterInstalled;
    private static int s_nativeBreadcrumbWritten;

    internal static Action<string> LogWriter { get; set; } = AppLog.WriteCrashBreadcrumb;
    internal static Action<Exception, string> ReportRecorder { get; set; } = PendingReports.Record;
    internal static Action<string, string>? NativeReportRecorder { get; set; } = RecordNativePending;

    internal static void InstallNativeFilter()
    {
        if (Interlocked.Exchange(ref s_nativeFilterInstalled, 1) != 0) return;
        try
        {
            delegate* unmanaged[Stdcall]<ExceptionPointers*, int> filter = &OnNativeUnhandledException;
            _ = SetUnhandledExceptionFilter((nint)filter);
        }
        catch { }
    }

    internal static void Record(string source, Exception? ex, bool recordPending = true)
    {
        if (t_recording) return;
        t_recording = true;
        try
        {
            var line = FormatLine(source, ex, Environment.CurrentManagedThreadId);
            try { LogWriter(line); } catch { }
            if (recordPending && ex is not null)
            {
                try { ReportRecorder(ex, source); } catch { }
            }
        }
        catch { }
        finally
        {
            t_recording = false;
        }
    }

    internal static string Source(string? source) => source is "host-domain-unhandled" or "host-unobserved-task" or "host-main-fatal" or "dispatcher" or "ui-callback" ? source : "?";

    internal static string FormatLine(string source, Exception? ex, int threadId)
    {
        var token = Source(source);
        var type = CrashFields.TypeName(ex?.GetType().Name);
        var parts = FrameParts(ex);
        var prefix = $"breadcrumb source={token} type={type} hr=0x{ex?.HResult ?? 0:X8} tid={threadId}";
        var first = parts.First;
        var exo = parts.Exo.Length == 0 ? "none" : string.Join('|', parts.Exo);
        var core = $"{prefix} frame={first} exo={exo}";
        var truncated = token == "?" || core.Contains('…') || parts.InnerFrame.Contains('…') || parts.InnerExo.Any(f => f.Contains('…'));
        if (core.Length > MaxBreadcrumbChars - 6)
        {
            truncated = true;
            var room = MaxBreadcrumbChars - prefix.Length - " frame= exo= trunc".Length;
            first = CrashFields.Frame(first, room / 2);
            exo = CrashFields.Frame(parts.Exo.FirstOrDefault() ?? "none", room - first.Length);
            core = $"{prefix} frame={first} exo={exo}";
        }
        var optional = new List<string>();
        var facts = ex is null ? "" : CrashFields.Facts(ex);
        if (facts.Length > 0) optional.Add(facts);
        if (parts.InnerType is not null)
        {
            optional.Add($"inner={parts.InnerType} innerhr=0x{parts.InnerHr:X8}");
            optional.Add("innerframe=" + parts.InnerFrame);
            optional.Add("innerexo=" + (parts.InnerExo.Length == 0 ? "none" : string.Join('|', parts.InnerExo)));
        }
        while (optional.Count > 0)
        {
            var line = core + " " + string.Join(' ', optional.Skip(1).Append(optional[0])) + (truncated ? " trunc" : "");
            if (line.Length <= MaxBreadcrumbChars) return line;
            optional.RemoveAt(optional.Count - 1);
            truncated = true;
        }
        return core + (truncated ? " trunc" : "");
    }

    internal static string FormatNativeLine(uint exceptionCode, string? moduleFileName, nuint offset, uint threadId, Type? threadManagedType) =>
        FormatNativeLine(exceptionCode, moduleFileName, offset, threadId, ResolveNativeManagedType(threadManagedType));

    internal static string FormatNativeLine(uint exceptionCode, string? moduleFileName, nuint offset, uint threadId, string? managedType = null)
    {
        var module = SafeModuleBaseName(moduleFileName);
        var raw = $"breadcrumb source=native-unhandled code=0x{exceptionCode:X8} mod={module} off=0x{offset:X} tid={threadId}";
        if (exceptionCode == 0xE0434352 && !string.IsNullOrWhiteSpace(managedType))
            raw += $" managed={CrashFields.TypeName(managedType)}";
        return raw;
    }

    internal static string SafeModuleBaseName(string? path) => CrashFields.Module(path);

    private readonly record struct BreadcrumbFrameParts(string First, string[] Exo, string? InnerType, int InnerHr, string InnerFrame, string[] InnerExo);

    private static BreadcrumbFrameParts FrameParts(Exception? ex)
    {
        if (ex is null) return new("none", [], null, 0, "none", []);
        var frames = ExtractFrames(ex);
        var first = frames.Count > 0 ? frames[0] : "none";
        var exo = frames.Where(IsExoFrame).Take(3).ToArray();
        var inner = Innermost(ex);
        if (ReferenceEquals(inner, ex)) return new(first, exo, null, 0, "none", []);
        var innerFrames = ExtractFrames(inner);
        var innerFirst = innerFrames.Count > 0 ? innerFrames[0] : "none";
        var innerExo = innerFrames.Where(IsExoFrame).Take(3).ToArray();
        return new(first, exo, SanitizeTypeName(inner.GetType().Name), inner.HResult, innerFirst, innerExo);
    }

    internal static string FormatBreadcrumbFrames(Exception? ex)
    {
        var parts = FrameParts(ex);
        var sb = new StringBuilder();
        sb.Append("frame=").Append(parts.First).Append(" exo=").Append(parts.Exo.Length == 0 ? "none" : string.Join('|', parts.Exo));
        if (parts.InnerType is not null)
            sb.Append(" inner=").Append(parts.InnerType)
                .Append(" innerhr=0x").Append(parts.InnerHr.ToString("X8", System.Globalization.CultureInfo.InvariantCulture))
                .Append(" innerframe=").Append(parts.InnerFrame)
                .Append(" innerexo=").Append(parts.InnerExo.Length == 0 ? "none" : string.Join('|', parts.InnerExo));
        return sb.ToString();
    }

    internal static string FormatStack(Exception? ex)
    {
        if (ex is null) return "";
        var sb = new StringBuilder();
        var frames = ExtractFrames(ex);
        sb.Append("First frame: ").Append(frames.Count > 0 ? frames[0] : "none").Append('\n');
        sb.Append("Exo frames: ").Append(FormatFrames(frames.Where(IsExoFrame).Take(3))).Append('\n');
        var inner = Innermost(ex);
        if (!ReferenceEquals(inner, ex))
        {
            sb.Append("Inner exception: ").Append(SanitizeTypeName(inner.GetType().Name))
                .Append(" hr=0x").Append(inner.HResult.ToString("X8", System.Globalization.CultureInfo.InvariantCulture))
                .Append('\n');
            sb.Append("Facts: ").Append(CrashFields.Facts(inner)).Append('\n');
            var innerFrames = ExtractFrames(inner);
            sb.Append("Inner first frame: ").Append(innerFrames.Count > 0 ? innerFrames[0] : "none").Append('\n');
            sb.Append("Inner Exo frames: ").Append(FormatFrames(innerFrames.Where(IsExoFrame).Take(3)));
        }
        return sb.ToString().TrimEnd('\n');
    }

    internal static string FirstExoFrame(Exception? ex)
    {
        if (ex is null) return "none";
        var frame = ExtractFrames(ex).FirstOrDefault(IsExoFrame);
        if (frame is not null) return frame;
        var inner = Innermost(ex);
        if (ReferenceEquals(inner, ex)) return "none";
        return ExtractFrames(inner).FirstOrDefault(IsExoFrame) ?? "none";
    }

    internal static IEnumerable<System.Reflection.MethodBase?> Methods(Exception ex)
    {
        foreach (var frame in new StackTrace(ex, false).GetFrames())
        {
            var method = frame.GetMethod();
            yield return method is not System.Reflection.Emit.DynamicMethod && method?.DeclaringType is { Assembly.IsDynamic: false }
                ? method : null;
        }
    }

    internal static List<string> ExtractFrames(Exception ex) =>
        Methods(ex).Select(method => method?.DeclaringType?.FullName is { } type
            ? CrashFields.Frame(type + "." + method.Name) : "?").ToList();

    internal static bool IsExoFrame(string frame) =>
        frame.StartsWith("ExoLauncher.", StringComparison.Ordinal) || frame.StartsWith("ExoCapture.", StringComparison.Ordinal);

    internal static Exception Innermost(Exception ex)
    {
        var inner = ex;
        while (true)
        {
            var next = inner is AggregateException aggregate && aggregate.InnerExceptions.Count > 0
                ? aggregate.InnerExceptions[0]
                : inner.InnerException;
            if (next is null) return inner;
            inner = next;
        }
    }

    internal static string SanitizeTypeName(string? name) => CrashFields.TypeName(name);

    private static string FormatFrames(IEnumerable<string> frames)
    {
        var list = frames.ToArray();
        return list.Length == 0 ? "none" : string.Join(" | ", list);
    }

    private static void RecordNativePending(string errorType, string breadcrumbLine)
    {
        try
        {
            var payload = CrashReport.NativePayload(errorType, breadcrumbLine, Services.AppServices.RunningVersion,
                Environment.OSVersion.Version.ToString(), DateTime.UtcNow);
            PendingReports.Keep(payload);
        }
        catch { }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static int OnNativeUnhandledException(ExceptionPointers* pointers)
    {
        try
        {
            if (Interlocked.Exchange(ref s_nativeBreadcrumbWritten, 1) != 0)
                return ExceptionContinueSearch;

            uint code = 0;
            nuint address = 0;
            if (pointers != null && pointers->ExceptionRecord != null)
            {
                code = pointers->ExceptionRecord->ExceptionCode;
                address = pointers->ExceptionRecord->ExceptionAddress;
            }

            string? moduleName = null;
            nuint offset = 0;
            if (address != 0 && GetModuleHandleExW(GetModuleHandleExFlagFromAddress | GetModuleHandleExFlagUnchangedRefCount, address, out var module) && module != 0)
            {
                offset = address >= (nuint)module ? address - (nuint)module : 0;
                var buffer = stackalloc char[260];
                var len = GetModuleFileNameW(module, buffer, 260);
                if (len > 0 && len < 260) moduleName = Path.GetFileName(new string(buffer, 0, (int)len));
            }

            var line = FormatNativeLine(
                code,
                moduleName,
                offset,
                Win32Native.GetCurrentThreadId(),
                code == 0xE0434352 ? t_lastManagedType : (Type?)null);
            try { LogWriter(line); } catch { }
            try { NativeReportRecorder?.Invoke($"NativeException_0x{code:X8}", line); } catch { }
        }
        catch { }
        return ExceptionContinueSearch;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ExceptionRecord
    {
        public uint ExceptionCode;
        public uint ExceptionFlags;
        public ExceptionRecord* NextRecord;
        public nuint ExceptionAddress;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ExceptionPointers
    {
        public ExceptionRecord* ExceptionRecord;
        public nint ContextRecord;
    }

    [DllImport("kernel32.dll")]
    private static extern nint SetUnhandledExceptionFilter(nint lpTopLevelExceptionFilter);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetModuleHandleExW(uint dwFlags, nuint lpModuleName, out nint phModule);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern uint GetModuleFileNameW(nint hModule, char* lpFilename, uint nSize);
}
