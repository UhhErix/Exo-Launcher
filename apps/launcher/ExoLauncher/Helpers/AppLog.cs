using System.Buffers;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading.Channels;

namespace ExoLauncher.Helpers;

/// <summary>Local rolling diagnostics — no network, no analytics.</summary>
public static partial class AppLog
{
    private static readonly Lock Gate = new();
    private const long MaxBytes = 2 * 1024 * 1024;
    // PublicationOnly: a failed first lookup is retried instead of cached.
    private static readonly Lazy<string> LogPath = new(
        () => Path.Combine(PathHelper.LogsDir, "app.log"), LazyThreadSafetyMode.PublicationOnly);
    // Guarded by Gate. One append handle for the run instead of an open per line.
    private static FileStream? s_stream;
    private static string? s_streamPath;
    private static readonly Channel<(string Path, string Line)> Pending = Channel.CreateBounded<(string, string)>(
        new BoundedChannelOptions(512) { SingleReader = true, FullMode = BoundedChannelFullMode.DropOldest });

    static AppLog()
    {
        BackgroundGuard.QueueAsync(async () =>
        {
            await foreach (var entry in Pending.Reader.ReadAllAsync()) WriteLine(entry.Path, entry.Line);
        });
    }

    internal const int MaxRedactInput = 256 * 1024;
    private static Lazy<Regex> Pattern(string expression, RegexOptions options = RegexOptions.None) =>
        new(() => new Regex(expression, options | RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, TimeSpan.FromSeconds(2)));

    // A prefix of every secret field, at an ASCII word boundary or after a quote.
    private static readonly SearchValues<string> SecretStarts = SearchValues.Create(
        ["token", "access", "refresh", "passw", "secret", "authorization", "api", "session", "key",
         "clientsecret", "client_secret", "client-secret", "steamlogin", "steam_login", "steam-login", "recovery"], StringComparison.OrdinalIgnoreCase);

    private static readonly Lazy<Regex> HeaderTokenPattern = Pattern(
        @"\b((?:authorization:\s*)?bearer\s+|authorization[""']?\s*[:=]\s*(?:basic|token)\s+)\S+", RegexOptions.IgnoreCase);
    private const string SecretLabels =
        @"token|access[_-]?token|refresh[_-]?token|refresh|password|passwd|secret|client[_-]?secret|authorization|api[_-]?key|session|key|steam[_-]?login[_-]?secure|recovery[_ -]?code";
    private const string IdentityLabels =
        @"user[_-]?id|account[_-]?id|steam[_-]?id|friend[_-]?ids?|claimed[_-]?id|external[_-]?id|store[_-]?id|store[_-]?native[_-]?id";
    private const string QuotedValue =
        @"""(?:\\[\s\S]|[^""\\])*(?:""|\\?\z)|'(?:\\[\s\S]|[^'\\])*(?:'|\\?\z)";
    private static Lazy<Regex> Assignment(string fields, string value) =>
        Pattern(@"(?:[""']|\b)(" + fields + @")[""']?\s*[:=]\s*(?:" + value + ")", RegexOptions.IgnoreCase);
    private static readonly Lazy<Regex> QuotedAssignmentPattern =
        Assignment(SecretLabels + "|" + IdentityLabels, QuotedValue);
    private static readonly Lazy<Regex> SecretAssignmentPattern = Assignment(SecretLabels, @"\S+");
    private static readonly Lazy<Regex> IdentityAssignmentPattern = Assignment(IdentityLabels, @"\S+");
    private static readonly Lazy<Regex> EmailPattern = Pattern(@"[A-Z0-9._%+\-]+@[A-Z0-9.\-]+\.[A-Z]{2,}", RegexOptions.IgnoreCase);

    // Both unlabeled forms require 40 contiguous token characters. Lowercase hashes stay readable.
    private static readonly Lazy<Regex> DottedTokenPattern = Pattern(@"[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{16,}");
    private static readonly Lazy<Regex> OpaqueRunPattern = Pattern(@"[A-Za-z0-9_+-]{40,}={0,2}");

    public static void Info(string message) => Write("INFO", message);
    public static void Warn(string message) => Write("WARN", message);
    public static void Error(string message, Exception? ex = null) =>
        Write("ERROR", ex is null ? message : $"{message} | {ex.GetType().Name}: {ex.Message}");

    internal static string FailureTag(Exception ex) => ex switch
    {
        HttpRequestException { StatusCode: { } status } => $"HttpRequestException ({(int)status})",
        System.ComponentModel.Win32Exception win32 => $"Win32Exception (0x{win32.NativeErrorCode:X})",
        IOException io when io.HResult != 0 => $"{ex.GetType().Name} (0x{io.HResult:X8})",
        _ => ex.GetType().Name,
    };

    /// <summary>Crash path is synchronous so process termination cannot discard the final diagnostic.</summary>
    public static void Crash(string message, Exception? exception)
    {
        try
        {
            var detail = $"{message}: {exception}";
            if (detail.Length > 32768) detail = detail[..32768] + " [truncated]";
            detail = Redact(detail);
            WriteLine(LogPath.Value, $"[{DateTime.UtcNow:O}] CRASH {IndentContinuations(detail)}{Environment.NewLine}");
        }
        catch { /* Last-chance diagnostics must not throw. */ }
    }

    internal static void WriteCrashBreadcrumb(string line)
    {
        try
        {
            if (string.IsNullOrWhiteSpace(line)) return;
            var clean = Redact(line.Replace('\r', ' ').Replace('\n', ' '));
            if (clean.Length > 1024) clean = clean[..1024];
            WriteLine(LogPath.Value, $"[{DateTime.UtcNow:O}] CRASH {clean}{Environment.NewLine}");
        }
        catch { }
    }

    public static void Debug(string message)
    {
#if DEBUG
        Write("DEBUG", message);
#endif
    }

    internal static void WriteImmediate(string level, string message)
    {
        try
        {
            WriteLine(LogPath.Value, FormatLine(level, message));
        }
        catch { }
    }

    private static string IndentContinuations(string text) => text.ReplaceLineEndings(Environment.NewLine + "\t");

    internal static string FormatLine(string level, string message)
    {
        var bounded = message.Length > 32768 ? message[..32768] + " [truncated]" : message;
        var redacted = Redact(bounded);
        if (redacted.Length > 32768) redacted = redacted[..32768] + " [truncated]";
        return $"[{DateTime.UtcNow:O}] {level} {IndentContinuations(redacted)}{Environment.NewLine}";
    }

    internal static Action<string, string>? TestSink { get; set; }

    private static void Write(string level, string message)
    {
        try
        {
            if (TestSink is { } sink)
            {
                sink(level, message);
                return;
            }
            Pending.Writer.TryWrite((LogPath.Value, FormatLine(level, message)));
        }
        catch { /* best-effort */ }
    }

    private static void WriteLine(string path, string line)
    {
        try
        {
            lock (Gate)
            {
                try
                {
                    var stream = OpenLocked(path);
                    // Seeking to the end keeps appends correct if another
                    // process wrote meanwhile, and gives the length without a stat.
                    if (stream.Seek(0, SeekOrigin.End) > MaxBytes)
                    {
                        CloseLocked();
                        var bak = path + ".1";
                        try { DeletionGate.DeleteFile(bak); } catch { /* */ }
                        try { File.Move(path, bak); } catch { /* */ }
                        stream = OpenLocked(path);
                        // A locked backup must not turn failed rotation into unlimited appends.
                        if (stream.Seek(0, SeekOrigin.End) > MaxBytes) return;
                    }

                    var maxBytes = Encoding.UTF8.GetMaxByteCount(line.Length);
                    var rented = ArrayPool<byte>.Shared.Rent(maxBytes);
                    try
                    {
                        var written = Encoding.UTF8.GetBytes(line, rented);
                        stream.Write(rented, 0, written);
                    }
                    finally
                    {
                        ArrayPool<byte>.Shared.Return(rented);
                    }
                    stream.Flush();
                }
                catch
                {
                    // Reopen on the next line rather than keep a broken handle.
                    CloseLocked();
                }
            }
        }
        catch
        {
            /* best-effort */
        }
    }

    private static FileStream OpenLocked(string path)
    {
        if (s_stream is not null && string.Equals(s_streamPath, path, StringComparison.OrdinalIgnoreCase))
            return s_stream;
        CloseLocked();
        s_stream = new FileStream(path, FileMode.Append, FileAccess.Write,
            FileShare.ReadWrite | FileShare.Delete);
        s_streamPath = path;
        return s_stream;
    }

    private static void CloseLocked()
    {
        try { s_stream?.Dispose(); } catch { /* */ }
        s_stream = null;
        s_streamPath = null;
    }

    internal static string Redact(string message) =>
        RedactComplete(message.Length > MaxRedactInput ? message[..MaxRedactInput] + " [truncated]" : message);

    internal static string RedactComplete(string message)
    {
        if (string.IsNullOrEmpty(message)) return message;
        var text = message;
        try
        {
            // Invariant regex folding also matches non-ASCII aliases such as the Kelvin sign in KEY.
            var probe = Ascii.IsValid(message) ? message : message.ToLowerInvariant();
            var fields = probe.AsSpan(0, probe.AsSpan().LastIndexOfAny('=', ':') + 1);
            var secrets = HasSecretStart(fields);
            var identities = HasIdentityField(fields);
            if ((secrets || identities) && text.AsSpan().ContainsAny('"', '\''))
                text = QuotedAssignmentPattern.Value.Replace(text, "$1=[redacted]");
            if (probe.Contains("bearer", StringComparison.OrdinalIgnoreCase) ||
                secrets && fields.Contains("authorization", StringComparison.OrdinalIgnoreCase))
                text = HeaderTokenPattern.Value.Replace(text, "$1[redacted]");
            if (secrets)
                text = SecretAssignmentPattern.Value.Replace(text, "$1=[redacted]");
            if (identities)
                text = IdentityAssignmentPattern.Value.Replace(text, "$1=[redacted]");
            if (MayHaveToken(text)) text = RedactTokens(text);
            return text.Contains('@') ? EmailPattern.Value.Replace(text, "[redacted-email]") : text;
        }
        catch (RegexMatchTimeoutException)
        {
            return "[redacted: log scrub timed out]";
        }
    }

    private static bool HasSecretStart(ReadOnlySpan<char> text)
    {
        while (text.IndexOfAny(SecretStarts) is var index && index >= 0)
        {
            if (index == 0 || !(char.IsAsciiLetterOrDigit(text[index - 1]) || text[index - 1] == '_')) return true;
            text = text[(index + 1)..];
        }
        return false;
    }

    private static bool HasIdentityField(ReadOnlySpan<char> text)
    {
        while (text.IndexOfAny('=', ':') is var end && end >= 0)
        {
            var label = text[..end].TrimEnd();
            if (!label.IsEmpty && label[^1] is '"' or '\'') label = label[..^1];
            if (label.EndsWith("id", StringComparison.OrdinalIgnoreCase) ||
                label.EndsWith("ids", StringComparison.OrdinalIgnoreCase)) return true;
            text = text[(end + 1)..];
        }
        return false;
    }

    private static bool MayHaveToken(string text)
    {
        if (text.Length < 40) return false;
        var run = 0;
        foreach (var c in text)
        {
            if (!IsDottedTokenChar(c) && c is not ('.' or '+')) run = 0;
            else if (++run == 40) return true;
        }
        return false;
    }

    private static string RedactTokens(string text)
    {
        text = DottedTokenPattern.Value.Replace(text, match =>
        {
            var start = match.Index;
            var end = start + match.Length;
            if ((start > 0 && IsDottedTokenChar(text[start - 1])) || (end < text.Length && IsDottedTokenChar(text[end])))
                return match.Value;
            return "[redacted]";
        });
        return OpaqueRunPattern.Value.Replace(text, match =>
        {
            var start = match.Index;
            var end = start + match.Length;
            if ((start > 0 && IsOpaqueRunChar(text[start - 1])) || (end < text.Length && IsOpaqueRunChar(text[end])))
                return match.Value;
            return LooksLikeToken(match.ValueSpan) ? "[redacted]" : match.Value;
        });
    }

    private static bool IsDottedTokenChar(char c) => char.IsAsciiLetterOrDigit(c) || c is '_' or '-';

    private static bool IsOpaqueRunChar(char c) => char.IsAsciiLetterOrDigit(c) || c is '_' or '+' or '=' or '-';

    private static bool LooksLikeToken(ReadOnlySpan<char> run)
    {
        bool upper = false, lower = false, digit = false;
        foreach (var c in run)
        {
            upper |= char.IsAsciiLetterUpper(c);
            lower |= char.IsAsciiLetterLower(c);
            digit |= char.IsAsciiDigit(c);
        }
        return upper && lower && digit;
    }
}
