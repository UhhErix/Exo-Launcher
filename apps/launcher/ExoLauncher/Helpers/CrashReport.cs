using System.Net;
using System.Text;
using System.Text.RegularExpressions;
using System.Text.Json.Nodes;
using ExoLauncher.Services;

namespace ExoLauncher.Helpers;

/// <summary>What one send of a report came to (<see cref="CrashReport.SendOnceAsync"/>).</summary>
internal enum SendOutcome
{
    /// <summary>The service answered 202: stored.</summary>
    Accepted,
    /// <summary>Nothing posted: the daily limits, or this error's repeat today, refused it.</summary>
    Refused,
    /// <summary>The POST failed (an exception or a non-202 answer); the reservation was given back.</summary>
    Failed,
    /// <summary>Nothing posted and nothing reserved: a disposable (test) host, without the DEBUG smoke allowance.</summary>
    Blocked,
}

/// <summary>
/// Crash reports, sent only when the player turned them on (Settings › About and privacy › Privacy; PRIVACY.md; cloud/reports): a
/// <see cref="Payload"/> and nothing else, scrubbed on this PC before it leaves (paths, URLs, host and machine names, IP
/// addresses, emails, ids and tokens; a line still personal is replaced whole), and with the diagnostic switch a log
/// excerpt. The service refuses what this lets through (cloud/reports/src/validate.js), so the two lists match.
/// </summary>
public static partial class CrashReport
{
    internal const string Endpoint = "https://reports.getexo.app/v1/report";
    internal const int MaxExcerpt = 8192;
    private static readonly TimeSpan MatchTimeout = TimeSpan.FromSeconds(2);

    /// <summary>Sent only when the player turned them on (Settings › About and privacy › Privacy, AppSettings.SendCrashReports); off until wired.</summary>
    internal static Func<bool> Consent = static () => false;
    /// <summary>Whether a report may carry the scrubbed log lines around the error (AppSettings.SendDiagnosticLogs); off until wired.</summary>
    internal static Func<bool> DiagnosticLogsConsent = static () => false;
    internal static Func<IEnumerable<string>> RecentLines = AppLog.RecentLines;

    /// <summary>What a report holds. Nothing else is ever put in one. <see cref="InstallId"/> rides along, so Delete my data removes it.</summary>
    public sealed record Payload(string App, string Version, string OsBuild, string ErrorType, string Excerpt, string? InstallId = null)
    {
        internal CrashRecord? Record { get; init; }
        internal int Hr { get; init; }
        internal string Site { get; init; } = "none";
    }

    private static class Patterns
    {
        internal static readonly Regex UrlPattern = new(@"\b[a-z][a-z0-9+.-]{1,15}://[^\s""'<>]*", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        // Windows drive, %USERPROFILE% or <user> followed by a path; a UNC share; a Unix home folder; a drive written with a slash.
        // A path runs to the end of its quote, bracket or line, spaces included ("Elden Ring"): stopping at a space would leave
        // the rest of the folder name in the text. <user> and <host> (already replaced) are part of it, so < and > are not stops.
        internal static readonly Regex JsonPathPattern = new(@"\bPath:\s*\$[^|\r\n]*", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        internal static readonly Regex IpAddressPattern = new(@"\b\d{1,3}(?:\.\d{1,3}){3}(?::\d{1,5})?\b", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        internal static readonly Regex EmailPattern = new(@"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        internal static readonly Regex GuidIdPattern = new(@"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        internal static readonly Regex ControlCharPattern = new(@"[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F]", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        internal static readonly Regex LongNumberPattern = new(@"\d{8,}", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        internal static readonly Regex ErrorNamePattern = new(@"\b[A-Za-z][A-Za-z0-9_]{0,70}(?:Exception|Error)\b", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        internal static readonly Regex VersionHeadPattern = new(@"^\d{1,4}(?:\.\d{1,4}){2}", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        internal static readonly Regex EmailSweepPattern = new(@"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+\.[A-Za-z]{2,}", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        internal static readonly Regex WindowsPathSweepPattern = new(@"[A-Za-z]:\\|\b[A-Za-z]:/", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);
        internal static readonly Regex SharePathSweepPattern = new(@"\\\\[^\s\\]+\\", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);
        internal static readonly Regex UnixHomeSweepPattern = new(@"(^|[^A-Za-z0-9])/(home|Users)/", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);
        internal static readonly Regex UrlSweepPattern = new(@"[a-z][a-z0-9+.-]{1,15}://", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout);

        /// <summary>What the service also refuses (cloud/reports/src/validate.js › PERSONAL). A line matching any is removed whole.</summary>
        internal static readonly Regex[] Personal =
        [
            WindowsPathSweepPattern, SharePathSweepPattern, UnixHomeSweepPattern, UrlSweepPattern, EmailSweepPattern,
            new(@"\d{15,}", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout),
            new(@"[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{16,}", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, MatchTimeout),
        ];
    }

    /// <summary>
    /// The report for an error, as the service takes it. <paramref name="report"/> is <see cref="AppLog.ReportFor"/>'s
    /// text (already free of the Windows user name and profile folder); <paramref name="error"/> names the error's type.
    /// </summary>
    internal static string FitExcerpt(string text, int maxLength)
    {
        if (text.Length <= maxLength) return text;
        if (maxLength <= 0) return "";
        const string marker = "\n…\n";
        var lines = text.Split('\n');
        var headLines = new List<string>();
        var idx = 0;
        var headCap = Math.Max(64, maxLength / 2);
        var headLen = 0;
        while (idx < lines.Length)
        {
            var line = lines[idx];
            if (line.Length > 1 && line[0] == '[' && char.IsAsciiDigit(line[1])) break;
            var addLen = (headLines.Count == 0 ? 0 : 1) + line.Length;
            if (headLen + addLen > maxLength) break;
            if (headLen + addLen > headCap && headLines.Count > 0) break;
            headLines.Add(line);
            headLen += addLen;
            idx++;
            if (line.StartsWith("Error (", StringComparison.Ordinal))
            {
                while (idx < lines.Length && !string.IsNullOrWhiteSpace(lines[idx]) && !(lines[idx].Length > 1 && lines[idx][0] == '[' && char.IsAsciiDigit(lines[idx][1])))
                {
                    var next = lines[idx];
                    var nextLen = (headLines.Count == 0 ? 0 : 1) + next.Length;
                    if (headLen + nextLen > headCap || headLen + nextLen > maxLength) break;
                    headLines.Add(next);
                    headLen += nextLen;
                    idx++;
                }
                break;
            }
        }
        var head = string.Join('\n', headLines);
        if (idx >= lines.Length) return head.Length <= maxLength ? head : "";
        var tailBudget = maxLength - headLen - marker.Length;
        if (tailBudget <= 0) return head;
        var tailLines = new List<string>();
        var tailLen = 0;
        for (var j = lines.Length - 1; j >= idx; j--)
        {
            var line = lines[j];
            var addLen = (tailLines.Count == 0 ? 0 : 1) + line.Length;
            if (tailLen + addLen > tailBudget) break;
            tailLines.Add(line);
            tailLen += addLen;
        }
        tailLines.Reverse();
        if (tailLines.Count == 0) return head;
        var tail = string.Join('\n', tailLines);
        return head.Length == 0 ? tail : head + marker + tail;
    }

    internal static string ClipLines(string text, int maxLength)
    {
        if (text.Length <= maxLength) return text;
        var lines = text.Split('\n');
        var sb = new StringBuilder();
        var length = 0;
        foreach (var line in lines)
        {
            var add = (sb.Length == 0 ? 0 : 1) + line.Length;
            if (length + add > maxLength) break;
            if (sb.Length > 0) sb.Append('\n');
            sb.Append(line);
            length += add;
        }
        return sb.ToString();
    }

    internal static Payload Build(string error, string report, string version, string windows, string userName, string profile, string machineName, string? kind = null) =>
        Build(error, report, version, windows, userName, profile, machineName, kind, ScrubCore);

    internal static Payload Build(string error, string report, string version, string windows, string userName, string profile, string machineName, string? kind, Func<string, string, string, string, string> scrubber)
    {
        var raw = report;
        var type = ClassifyErrorType(error, raw, kind);
        var boundedVersion = version.Length > 64 ? version[..64] : version;
        var head = Patterns.VersionHeadPattern.Match(boundedVersion);
        var ver = head.Success ? head.Value : "0.0.0";
        var osBuild = OsBuild(windows);
        string excerpt;
        try
        {
            excerpt = scrubber(raw, userName, profile, machineName);
            if (excerpt.Length > MaxExcerpt) excerpt = FitExcerpt(excerpt, MaxExcerpt);
            excerpt = string.Join('\n', excerpt.Split('\n').Select(line => Patterns.Personal.Any(p => p.IsMatch(line)) ? "<removed>" : line));
        }
        catch (Exception ex) when (ex is RegexMatchTimeoutException or ArgumentException)
        {
            AppLog.Warn($"Crash report ({type}): scrub fallback ({ex.GetType().Name}).");
            excerpt = $"Exo Launcher {ver} · Windows {osBuild}\nError: {type}\n<excerpt omitted: scrub fallback>";
        }
        return new Payload("launcher", ver, osBuild, type, excerpt);
    }

    internal static string ClassifyErrorType(string error, string raw, string? kind)
    {
        if (kind is { Length: > 0 }) return kind;
        try
        {
            if (Patterns.ErrorNamePattern.Match(error) is { Success: true } fromError) return fromError.Value;
            foreach (var line in raw.Split('\n'))
            {
                if (line.Contains("] WARN ", StringComparison.Ordinal) || line.Contains("] INFO ", StringComparison.Ordinal) || line.Contains("] DEBUG ", StringComparison.Ordinal))
                    continue;
                if (Patterns.ErrorNamePattern.Match(line) is { Success: true } fromLine) return fromLine.Value;
            }
        }
        catch (RegexMatchTimeoutException)
        {
            return "AppError";
        }
        return "AppError";
    }

    public const string NativeUiExit = "native_ui.exit";
    public const string NativeUiHang = "native_ui.hang";
    public const string UpdateFailureKind = "UpdateFailure";
    public const string CaptureCrashKind = "CaptureCrash";
    public const string DiscordGatewayKind = "DiscordGateway";
    public const string DiscordVoiceKind = "DiscordVoice";
    public const string StoreFailureKind = "StoreFailure";
    public const string HostCallFailedKind = "HostCallFailed";
    public const string UiErrorKind = "UiError";
    public const string AppErrorKind = "AppError";

    public static readonly string[] NativeUiKinds = [NativeUiExit, NativeUiHang];

    public static readonly string[] SubmittedKinds =
    [
        NativeUiExit,
        NativeUiHang,
        UpdateFailureKind,
        CaptureCrashKind,
        DiscordGatewayKind,
        DiscordVoiceKind,
        StoreFailureKind,
        HostCallFailedKind,
        UiErrorKind,
        AppErrorKind,
    ];

    private sealed record QueuedReport(string Kind, string What, string Area)
    {
        public Payload Build(bool includeLogs) => BuildPayload(Kind, What, Area, includeLogs);
    }

    private const int MaxQueuedReports = 16;
    private static readonly object SubmitLock = new();
    private static readonly Queue<QueuedReport> SubmitQueue = new();
    private static bool s_submitWorkerRunning;
    private static int s_reportsInFlight;
    private static (QueuedReport Report, InFlightDrain Drain)? s_activeDrain;

    private sealed class InFlightDrain
    {
        private readonly object _gate = new();
        private bool _settled;
        public CancellationTokenSource Cts { get; } = new();
        public volatile Payload? Payload;
        public bool Settled { get { lock (_gate) return _settled; } }

        public void KeepOnce(Func<Payload> fallback)
        {
            lock (_gate)
            {
                if (_settled) return;
                try { KeepForLater(WithCurrentConsent(Payload ?? fallback())); } catch { }
                _settled = true;
            }
        }

        public void MarkSettled()
        {
            lock (_gate) _settled = true;
        }
    }

    /// <summary>Queue a report while running; <see cref="Flush"/> drains it before the host exits.</summary>
    public static void Submit(string kind, string what, string area = "") =>
        Enqueue(new QueuedReport(kind, what, area), final: false);

    private static void Enqueue(QueuedReport report, bool final)
    {
        if (!Consent()) return;
        lock (SubmitLock)
        {
            // A final exit report still needs a durable handoff when the background queue is full.
            if (!final && SubmitQueue.Count >= MaxQueuedReports)
            {
                AppLog.Warn($"Crash report ({report.Kind}): queue full.");
                return;
            }
            SubmitQueue.Enqueue(report);
            if (s_submitWorkerRunning) return;
            s_submitWorkerRunning = true;
            BackgroundGuard.QueueAsync(DrainSubmitQueueAsync);
        }
    }

    private static async Task DrainSubmitQueueAsync()
    {
        while (true)
        {
            QueuedReport report;
            InFlightDrain drain;
            lock (SubmitLock)
            {
                if (SubmitQueue.Count == 0)
                {
                    s_submitWorkerRunning = false;
                    return;
                }
                ++s_reportsInFlight;
                report = SubmitQueue.Dequeue();
                drain = new InFlightDrain();
                s_activeDrain = (report, drain);
            }

            try
            {
                if (!Consent()) continue;
                var payload = report.Build(includeLogs: true);
                drain.Payload = payload;
                if (drain.Settled) continue;
                await SendOnceCoreAsync(payload, drain.Cts.Token, pending: false,
                    () => drain.KeepOnce(() => payload), drain.MarkSettled).ConfigureAwait(false);
            }
            catch (Exception ex)
            {
                AppLog.Warn($"Crash report ({report.Kind}): not built ({ex.GetType().Name}).");
                if (Consent()) drain.KeepOnce(() => report.Build(includeLogs: false));
            }
            finally
            {
                lock (SubmitLock)
                {
                    drain.Cts.Dispose();
                    s_activeDrain = null;
                    --s_reportsInFlight;
                    Monitor.PulseAll(SubmitLock);
                }
            }
        }
    }

    internal static async Task SubmitCoreAsync(string kind, string what, string area = "")
    {
        try
        {
            await SendAsync(BuildPayload(kind, what, area)).ConfigureAwait(false);
        }
        catch (Exception ex)
        {
            AppLog.Warn($"Crash report ({kind}): not built ({ex.GetType().Name}).");
        }
    }

    internal static Payload Structured(string type, string body, string version, string windows, DateTime now,
        int hr = 0, string site = "none")
    {
        var ver = Regex.IsMatch(version, @"\A[0-9]{1,4}(?:\.[0-9]{1,4}){2}\z") ? version : "0.0.0";
        var os = Regex.IsMatch(windows, @"\A[0-9]{1,5}(?:\.[0-9]{1,6}){1,3}\z") ? windows : "0.0";
        var header = FormattableString.Invariant($"Exo Launcher {ver} · Windows {os} · {now:yyyy-MM-dd HH:mm} UTC");
        var errorType = Regex.IsMatch(type, @"\A[A-Za-z][A-Za-z0-9_.]{0,79}\z") ? type : AppErrorKind;
        return new Payload("launcher", ver, os, errorType, header + "\n" + body) { Hr = hr, Site = site };
    }

    internal static Payload NativePayload(string _, string line, string version, string windows, DateTime now) =>
        (CrashRecord.Native(line, now) ?? new CrashRecord { RecordedUtc = now }).Render(version, windows);

    internal static Payload Attach(Payload payload, IEnumerable<string> entries, string user, string profile, string machine)
    {
        const int labelReserve = 48;
        var budget = MaxExcerpt - payload.Excerpt.Length - labelReserve - 36;
        var kept = new Queue<string>();
        var length = 0;
        foreach (var entry in entries)
        {
            var clean = Scrub(entry, user, profile, machine);
            if (clean.Length <= budget && Patterns.Personal.Any(pattern => pattern.IsMatch(clean))) clean = "<removed>";
            if (clean.Length + 1 > budget || entry.Contains(" [truncated]", StringComparison.Ordinal))
                clean = $"[entry omitted: {entry.Length} chars]";
            while (kept.Count > 0 && length + clean.Length + 1 > budget)
                length -= kept.Dequeue().Length + 1;
            if (clean.Length + 1 > budget) continue;
            kept.Enqueue(clean);
            length += clean.Length + 1;
        }
        return kept.Count == 0 ? payload : payload with
        {
            Record = payload.Record is { } record ? record with { Log = kept.ToArray() } : null,
            Excerpt = payload.Excerpt + $"\n\nExo's log ({kept.Count} entries):\n" + string.Join('\n', kept)
        };
    }

    internal static Payload BuildPayload(string kind, string _, string area = "", bool includeLogs = true)
    {
        var now = DateTime.UtcNow;
        var type = SubmittedKinds.Contains(kind) ? kind : AppErrorKind;
        var payload = new CrashRecord { Kind = "app", ErrorType = type, RecordedUtc = now }
            .Render(AppServices.RunningVersion, Environment.OSVersion.Version.ToString());
        if (!includeLogs || !DiagnosticLogsConsent()) return payload;
        return Attach(payload, AppLog.SelectedEntries(type, area, RecentLines(), now), Environment.UserName,
            Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), Environment.MachineName);
    }

    public static void SubmitFinal(string kind, string what, string area, TimeSpan budget)
    {
        Enqueue(new QueuedReport(kind, what, area), final: true);
        Flush(budget);
    }

    public static void Flush(TimeSpan budget)
    {
        var sw = System.Diagnostics.Stopwatch.StartNew();
        (QueuedReport Report, InFlightDrain Drain)? active;
        QueuedReport[] unsent;
        lock (SubmitLock)
        {
            if (!Consent())
            {
                SubmitQueue.Clear();
                return;
            }
            while (SubmitQueue.Count != 0 || s_reportsInFlight != 0)
            {
                var remaining = budget - sw.Elapsed;
                if (remaining <= TimeSpan.Zero) break;
                Monitor.Wait(SubmitLock, remaining);
            }
            // The worker may be blocked reading diagnostics or waiting for the POST. Claim the remaining
            // queue and hand off its current report without another attempt to read diagnostic logs.
            active = s_activeDrain;
            unsent = SubmitQueue.ToArray();
            SubmitQueue.Clear();
        }

        if (active is { } current && Consent())
        {
            current.Drain.KeepOnce(() => current.Report.Build(includeLogs: false));
            try { _ = current.Drain.Cts.CancelAsync(); } catch (ObjectDisposedException) { }
        }
        foreach (var report in unsent)
        {
            if (!Consent()) return;
            try { KeepForLater(report.Build(includeLogs: false)); }
            catch (Exception ex) { AppLog.Warn($"Crash report ({report.Kind}): not kept ({ex.GetType().Name})."); }
        }
    }

    /// <summary>The text of one report as JSON, exactly the body <see cref="SendAsync"/> posts.</summary>
    public static string ToJson(Payload payload)
    {
        var json = new JsonObject
        {
            ["app"] = payload.App,
            ["version"] = payload.Version,
            ["osBuild"] = payload.OsBuild,
            ["errorType"] = payload.ErrorType,
            ["excerpt"] = payload.Excerpt,
        };
        if (payload.InstallId is { } install) json["installId"] = install;
        return json.ToJsonString();
    }

    /// <summary>
    /// Posts one report. True when the service stored it. Never throws: a report the service refused for load or could not
    /// take is kept for the next start (<see cref="KeepsForLater"/>); one it will never take is written to the log and dropped.
    /// </summary>
    public static async Task<bool> SendAsync(Payload payload, CancellationToken ct = default) =>
        await SendOnceAsync(payload, ct).ConfigureAwait(false) == SendOutcome.Accepted;

    /// <summary>The DEBUG smoke allowance (EXO_REPORT_SMOKE set). Always false in Release, so no smoke code is referenced there.</summary>
    internal static bool SmokeAllowsSends =>
#if DEBUG
        !string.IsNullOrEmpty(Environment.GetEnvironmentVariable("EXO_REPORT_SMOKE"));
#else
        false;
#endif

    /// <summary>
    /// A disposable host (test instance) sends only SmokeTest-named reports, and only with the smoke allowance; every other
    /// report, from any path, stays on the PC. A normal host sends everything.
    /// </summary>
    internal static bool MayLeave(bool disposable, bool smokeAllowsSends, string errorType) =>
        !disposable || (smokeAllowsSends && errorType.Contains("SmokeTest", StringComparison.Ordinal));

    internal static bool MayLeave(bool disposable, bool testRun, bool customPoster, bool smokeAllowsSends, string errorType) =>
        (!testRun || customPoster) && MayLeave(disposable, smokeAllowsSends, errorType);

    /// <summary>
    /// One send, told apart: <see cref="SendOutcome.Refused"/> when the daily limits (or this error's repeat today) stop it
    /// before anything is posted, <see cref="SendOutcome.Blocked"/> when this is a disposable host without the smoke
    /// allowance (checked before the limiter, so nothing is reserved), <see cref="SendOutcome.Failed"/> when the POST did not
    /// end in a 202. Never throws. <paramref name="pending"/> words the 202 log line for a report sent at start.
    /// </summary>
    internal static Task<SendOutcome> SendOnceAsync(Payload payload, CancellationToken ct = default, bool pending = false) =>
        SendOnceCoreAsync(payload, ct, pending, () => KeepForLater(WithCurrentConsent(payload)), null);

    internal static Payload WithCurrentConsent(Payload payload, bool pending = false)
    {
        if (payload.Record is not { Log: not null } record || DiagnosticLogsConsent()) return payload;
        var clean = record.Render(payload.Version, payload.OsBuild);
        return pending ? clean with { Excerpt = PendingReports.MarkEarlierRun(clean.Excerpt, record) } : clean;
    }

    private static async Task<SendOutcome> SendOnceCoreAsync(
        Payload payload,
        CancellationToken ct,
        bool pending,
        Action keepForLater,
        Action? markSettled)
    {
        var key = "";
        var reserved = false;
        try
        {
            if (!Consent())
            {
                markSettled?.Invoke();
                AppLog.Info("Crash report: not sent; reports are off in Settings.");
                return SendOutcome.Blocked;
            }
            if (!MayLeave(HostMode.IsDisposable, HostMode.TestRun, Poster != PostBodyAsync, SmokeAllowsSends, payload.ErrorType))
            {
                markSettled?.Invoke();
                AppLog.Info("Crash report: not sent by a test instance.");
                return SendOutcome.Blocked;
            }
            // The install ID rides along, so Delete my data removes this report too (SPEC 5.3). With no ID to send, nothing is sent.
            if (Telemetry.InstallId() is not { } install)
            {
                markSettled?.Invoke();
                AppLog.Warn("Crash report: not sent; no install ID could be made.");
                return SendOutcome.Failed;
            }
            if (!CrashReportLimiter.TryReserve(payload.ErrorType, CrashReportLimit.SignatureOf(payload), DateTime.UtcNow, out key, payload.Version))
            {
                markSettled?.Invoke();
                AppLog.Info("Crash report: held by the daily limit.");
                return SendOutcome.Refused;
            }
            reserved = true;
            payload = WithCurrentConsent(payload, pending);
            var body = ToJson(payload with { InstallId = install });
            var status = await Poster(body, ct).ConfigureAwait(false);
            if (status == (int)HttpStatusCode.Accepted)
            {
                markSettled?.Invoke();
                Telemetry.RecordSent(body);
                AppLog.Info(pending ? "Pending crash report sent (202)." : "Crash report: stored (202).");
                return SendOutcome.Accepted;
            }
            AppLog.Warn($"Crash report: the service answered {status}.");
            if (!pending && KeepsForLater(status)) keepForLater();
            else markSettled?.Invoke();
        }
        catch (Exception ex)
        {
            AppLog.Warn($"Crash report: not sent ({ex.GetType().Name}).");
            // No answer (offline, a timeout) once the POST was on its way: kept, like a refusal for load.
            if (!pending && reserved) keepForLater();
            else markSettled?.Invoke();
        }
        // A report that did not arrive does not count against the day.
        if (reserved) CrashReportLimiter.Release(key, DateTime.UtcNow);
        return SendOutcome.Failed;
    }

    /// <summary>
    /// Whether a live report the service did not store is kept for the next start: a limit (429), the service's own failure
    /// (5xx) or no answer (0). Anything else (400, 413, 415, 422) is a report the service will never take, so it is dropped.
    /// A pending report sent at start is not kept again here: its file stays until it is sent or has failed three times.
    /// </summary>
    internal static bool KeepsForLater(int status) => status is 429 or 0 || status >= 500;

    /// <summary>Where a report kept for later goes. The app keeps <see cref="PendingReports.Keep"/>; a test replaces it.</summary>
    internal static Action<Payload> KeepForLater = PendingReports.Keep;

    /// <summary>Posts one report body and returns its status code. The default posts to <see cref="Endpoint"/>; a test replaces it.</summary>
    internal static Func<string, CancellationToken, Task<int>> Poster = PostBodyAsync;

    private static readonly Lazy<HttpClient> SharedHttp = new(() => ExoHttp.Create(TimeSpan.FromSeconds(15), new SocketsHttpHandler
    {
        AutomaticDecompression = DecompressionMethods.All,
        PooledConnectionLifetime = TimeSpan.FromMinutes(15),
    }));

    private static async Task<int> PostBodyAsync(string body, CancellationToken ct)
    {
        using var content = new StringContent(body, Encoding.UTF8, "application/json");
        using var response = await SharedHttp.Value.PostAsync(Endpoint, content, ct).ConfigureAwait(false);
        return (int)response.StatusCode;
    }

    /// <summary>The personal parts out of a report's text: paths, URLs, hosts and machine names, addresses, emails, ids.</summary>
    internal static string Scrub(string text, string userName, string profile, string machineName)
    {
        try
        {
            return ScrubCore(text, userName, profile, machineName);
        }
        catch (Exception ex) when (ex is RegexMatchTimeoutException or ArgumentException)
        {
            return "<redacted: scrub fallback>";
        }
    }

    private static string ScrubCore(string text, string userName, string profile, string machineName)
    {
        if (text.StartsWith('[') && text.Contains("\n[", StringComparison.Ordinal))
        {
            var cache = new Dictionary<string, string>(StringComparer.Ordinal);
            var clean = new StringBuilder();
            foreach (var entry in AppLog.Entries(text.ReplaceLineEndings("\n").Split('\n')))
            {
                if (!cache.TryGetValue(entry, out var scrubbed))
                {
                    scrubbed = ScrubEntry(entry, userName, profile, machineName);
                    if (cache.Count < 300) cache.Add(entry, scrubbed);
                }
                if (clean.Length > 0) clean.Append('\n');
                clean.Append(scrubbed);
            }
            return clean.ToString();
        }
        return ScrubEntry(text, userName, profile, machineName);
    }

    private static string ScrubEntry(string text, string userName, string profile, string machineName)
    {
        text = Patterns.ControlCharPattern.Replace(text.Replace("\r", ""), "");
        text = DiagnosticEntry.StripDump(text);
        text = AppLog.Personal(AppLog.RedactComplete(text), userName, profile);
        text = Patterns.JsonPathPattern.Replace(text, "Path: <path>");
        text = Patterns.UrlPattern.Replace(text, "<url>");
        text = Patterns.GuidIdPattern.Replace(text, "<id>");
        text = Patterns.IpAddressPattern.Replace(text, "<address>");
        text = DiagnosticEntry.WithoutSecrets(text);
        text = ReportNames.Redact(text);
        text = Patterns.EmailPattern.Replace(text, "<email>");
        if (machineName.Length >= 3)
            text = AppLog.ReplaceWholeToken(text, machineName, "<host>", dashIsWordChar: true);
        text = Patterns.LongNumberPattern.Replace(text, match =>
            match.Length == 8 && match.Index >= 2 && text.AsSpan(match.Index - 2, 2).Equals("0x", StringComparison.OrdinalIgnoreCase)
                ? match.Value : "<id>");
        return text;
    }

    /// <summary>"10.0.26300.0" as the service takes it: the first four parts, digits only.</summary>
    private static string OsBuild(string windows)
    {
        var parts = windows.Split('.').Where(part => part.Length > 0 && part.All(char.IsAsciiDigit)).Take(4).ToArray();
        return parts.Length >= 2 ? string.Join('.', parts) : "0.0";
    }
}
