using System.Diagnostics;
using System.Globalization;
using System.Text;
using System.Text.Json.Nodes;
using ExoLauncher.Services;

namespace ExoLauncher.Helpers;

/// <summary>
/// Crashes Exo reports itself. A crash that reaches one of the unhandled paths is written, synchronously, as a pending
/// file under <c>pending-reports</c>: the <see cref="CrashReport.Payload"/> fields only (stripped by
/// <see cref="CrashReport.Build"/> at write time, so raw text never lands on disk), plus a send counter. The next start
/// sends the oldest one, through <see cref="CrashReport.SendOnceAsync"/> so the daily limits apply. A file is deleted
/// once it is accepted, refused by the limits, or has failed <see cref="MaxSends"/> times (a blocked send keeps it); at most <see cref="MaxPending"/>
/// files are kept (the oldest are dropped first). Corrupt files are deleted. Nothing here throws.
/// </summary>
internal sealed class PendingReports
{
    public const int MaxPending = 5;
    public const int MaxSends = 3;
    private const string SendsKey = "sends";
    private const string FolderName = "pending-reports";

    private static readonly Lazy<PendingReports> Shared = new(() => new PendingReports(Path.Combine(PathHelper.AppDataDir, FolderName)));
    internal static DateTime ProcessStartUtc { get; set; } = CurrentProcessStartUtc();

    private static DateTime CurrentProcessStartUtc()
    {
        try { return Process.GetCurrentProcess().StartTime.ToUniversalTime(); }
        catch { return DateTime.UtcNow; }
    }

    private readonly string _directory;
    private readonly Func<DateTime> _clock;
    private readonly Func<Identity> _identity;
    private readonly Func<IEnumerable<string>> _recentLines;
    private readonly Func<string, DateTime> _lastWriteUtc;
    private int _sequence;

    /// <summary>What a report says about this PC and build (the parts <see cref="CrashReport.Build"/> needs).</summary>
    internal sealed record Identity(string Version, string Windows, string UserName, string Profile, string MachineName);

    internal PendingReports(string directory, Func<DateTime>? clock = null, Func<Identity>? identity = null, Func<IEnumerable<string>>? recentLines = null,
        Func<string, DateTime>? lastWriteUtc = null)
    {
        _directory = directory;
        _lastWriteUtc = lastWriteUtc ?? File.GetLastWriteTimeUtc;
        _clock = clock ?? (() => DateTime.UtcNow);
        _identity = identity ?? CurrentIdentity;
        _recentLines = recentLines ?? AppLog.RecentLines;
    }

    /// <summary>The handler's one call: records <paramref name="ex"/> as a pending report. Never throws.</summary>
    internal static void Record(Exception? ex, string source) => Shared.Value.Write(ex, source);

    /// <summary>Starts the next start's send on a background thread, after <paramref name="delay"/>. Never throws.</summary>
    internal static void SendOnLaunch(TimeSpan delay)
    {
        try
        {
            BackgroundGuard.QueueAsync(async () =>
            {
                try
                {
                    await Task.Delay(delay).ConfigureAwait(false);
                    await Shared.Value.SendPendingAsync(payload => CrashReport.SendOnceAsync(payload, pending: true)).ConfigureAwait(false);
                }
                catch (Exception ex)
                {
                    AppLog.Warn($"Pending crash reports not sent ({ex.GetType().Name}).");
                }
            });
        }
        catch (Exception ex)
        {
            AppLog.Warn($"Pending crash reports not scheduled ({ex.GetType().Name}).");
        }
    }

    /// <summary>Writes one pending file for <paramref name="ex"/> and trims the folder to <see cref="MaxPending"/>. Never throws.</summary>
    internal void Write(Exception? ex, string source = "?")
    {
        try
        {
            AppLog.Info("Recording a pending crash report.");
            if (ex is null) return;
            Add(BuildPayload(ex, source));
        }
        catch (Exception e)
        {
            try { AppLog.Warn($"Pending crash report not saved ({e.GetType().Name})."); } catch { /* best-effort */ }
        }
    }

    /// <summary>
    /// Keeps a built report (already stripped) as a pending file, for the next start to send, and trims the folder to
    /// <see cref="MaxPending"/>, oldest first. Throws on a write failure; <see cref="Write"/> and <see cref="Keep"/> catch it.
    /// </summary>
    internal void Add(CrashReport.Payload payload)
    {
        Directory.CreateDirectory(_directory);
        WriteAtomic(Path.Combine(_directory, FileName(_clock())), ToJson(payload, sends: 0));
        var files = Files();
        for (var i = 0; i < files.Length - MaxPending; i++) TryDelete(files[i]);
    }

    /// <summary>
    /// A live report the service did not take (429, a 5xx, or no answer: CrashReport.KeepsForLater): kept as a pending file
    /// and sent at the next start, as an unhandled crash is, so a limit or an outage never erases it. Never throws.
    /// </summary>
    internal static void Keep(CrashReport.Payload payload)
    {
        try
        {
            Shared.Value.Add(payload);
            AppLog.Info("Crash report kept for the next start.");
        }
        catch (Exception e)
        {
            try { AppLog.Warn($"Crash report not kept ({e.GetType().Name})."); } catch { /* best-effort */ }
        }
    }

    /// <summary>
    /// Sends the oldest pending file through <paramref name="send"/>, one per run, and returns 1 when it was accepted, else 0.
    /// A corrupt file is deleted and skipped; a refused one is deleted; a blocked one stays uncounted; a failed one stays with
    /// its counter raised, and is deleted at <see cref="MaxSends"/>. Never throws.
    /// </summary>
    internal async Task<int> SendPendingAsync(Func<CrashReport.Payload, Task<SendOutcome>> send)
    {
        var accepted = 0;
        try
        {
            foreach (var file in Files())
            {
                CrashReport.Payload payload;
                JsonObject root;
                try
                {
                    root = JsonNode.Parse(File.ReadAllText(file, Encoding.UTF8)) as JsonObject ?? throw new FormatException("Not an object.");
                    var attempts = root[SendsKey]!.GetValue<int>();
                    var recorded = RecordedAt(file);
                    payload = CrashRecord.Read(root, recorded ?? _clock(), _identity(), recorded is null);
                    WriteAtomic(file, ToJson(payload, attempts));
                }
                catch (Exception ex)
                {
                    AppLog.Warn($"Pending crash report unreadable ({ex.GetType().Name}); dropped.");
                    TryDelete(file);
                    continue;
                }

                payload = payload with { Excerpt = MarkEarlierRun(payload.Excerpt, payload.Record!) };
                // One send per run, the oldest file. Whatever the answer, the run ends here: the rest wait for the next start.
                var outcome = await SafeSend(send, payload).ConfigureAwait(false);
                if (outcome == SendOutcome.Accepted)
                {
                    accepted++;
                    TryDelete(file);
                    break;
                }
                if (outcome == SendOutcome.Refused)
                {
                    TryDelete(file);
                    break;
                }
                // Blocked (a disposable host without the smoke allowance) keeps the file and counts nothing.
                if (outcome is SendOutcome.Blocked) break;
                var sends = root[SendsKey]!.GetValue<int>() + 1;
                if (sends >= MaxSends)
                {
                    TryDelete(file);
                    break;
                }
                try
                {
                    WriteAtomic(file, ToJson(payload, sends));
                }
                catch (Exception ex)
                {
                    AppLog.Warn($"Pending crash report not updated ({ex.GetType().Name}).");
                }
                break;
            }
        }
        catch (Exception ex)
        {
            AppLog.Warn($"Pending crash reports not sent ({ex.GetType().Name}).");
        }
        return accepted;
    }

    /// <summary>The report this exception makes: the exception's own type name, the stripped log lines, the build.</summary>
    internal CrashReport.Payload BuildPayload(Exception ex, string source = "?")
    {
        var id = _identity();
        var now = _clock();
        var payload = CrashRecord.ManagedCrash(ex, now, source).Render(id.Version, id.Windows);
        if (!CrashReport.DiagnosticLogsConsent()) return payload;
        return CrashReport.Attach(payload, AppLog.SelectedEntries(payload.ErrorType, "crash", _recentLines(), now), id.UserName, id.Profile, id.MachineName);
    }

    internal static string MarkEarlierRun(string excerpt, CrashRecord record)
    {
        var when = record.RecordedUtc;
        var newline = excerpt.IndexOf('\n');
        var first = newline < 0 ? excerpt : excerpt[..newline];
        var rest = newline < 0 ? "" : excerpt[newline..];
        if (rest.StartsWith("\nFrom an earlier run:", StringComparison.Ordinal)) return excerpt;
        if (record.Kind != "legacy" && when >= ProcessStartUtc) return excerpt;
        var label = record.UnknownLegacyTime ? "From an earlier run" :
            "From an earlier run: " + when.ToString("yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture) + " UTC";
        var result = first + "\n" + label + rest;
        if (result.Length > CrashReport.MaxExcerpt) result = CrashReport.FitExcerpt(result, CrashReport.MaxExcerpt);
        return result;
    }

    private DateTime? RecordedAt(string file)
    {
        var name = Path.GetFileNameWithoutExtension(file);
        if (name.Length >= 19 && long.TryParse(name.AsSpan(0, 19), NumberStyles.None, CultureInfo.InvariantCulture, out var ticks)
            && ticks >= DateTime.MinValue.Ticks && ticks <= DateTime.MaxValue.Ticks)
            return new DateTime(ticks, DateTimeKind.Utc);
        try
        {
            var lastWrite = _lastWriteUtc(file);
            return lastWrite == DateTime.FromFileTimeUtc(0) ? null : lastWrite;
        }
        catch { return null; }
    }

    private static Identity CurrentIdentity() => new(
        AppServices.RunningVersion,
        Environment.OSVersion.Version.ToString(),
        Environment.UserName,
        Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),
        Environment.MachineName);

    /// <summary>Ticks first, then a counter: files sort oldest first even when the clock stands still.</summary>
    private string FileName(DateTime now) => $"{now.Ticks:D19}-{Interlocked.Increment(ref _sequence):D6}.json";

    private string[] Files() =>
        Directory.Exists(_directory)
            ? Directory.GetFiles(_directory, "*.json").OrderBy(path => path, StringComparer.Ordinal).ToArray()
            : [];

    private static string ToJson(CrashReport.Payload payload, int sends) =>
        (CrashReport.WithCurrentConsent(payload).Record ?? throw new FormatException("Missing crash fields.")).Serialize(sends);

    private static async Task<SendOutcome> SafeSend(Func<CrashReport.Payload, Task<SendOutcome>> send, CrashReport.Payload payload)
    {
        try
        {
            return await send(CrashReport.WithCurrentConsent(payload, pending: true)).ConfigureAwait(false);
        }
        catch (Exception ex)
        {
            AppLog.Warn($"Pending crash report: send threw ({ex.GetType().Name}).");
            return SendOutcome.Failed;
        }
    }

    private static void WriteAtomic(string path, string json) =>
        AtomicFile.WriteAllText(path, json, Encoding.UTF8);

    private static void TryDelete(string path)
    {
        try { DeletionGate.DeleteFile(path); } catch { /* best-effort */ }
    }
}
