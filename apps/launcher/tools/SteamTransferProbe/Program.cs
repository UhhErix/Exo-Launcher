using System.Text;
using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Services;

const string AppId = "3768760";
var root = Path.Combine(Path.GetTempPath(), "exo-steam-transfer-probe-" + Environment.ProcessId);
var apps = Path.Combine(root, "steamapps");
var logs = Path.Combine(root, "logs");
Directory.CreateDirectory(apps);
Directory.CreateDirectory(logs);
WriteLibraryFolders(root);

var sequenceCount = 0;
string? line;
while ((line = Console.ReadLine()) is not null)
{
    if (line.Length == 0) continue;
    try
    {
        using var document = JsonDocument.Parse(line);
        var fields = document.RootElement;
        int? I(string name) => fields.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number ? v.GetInt32() : null;
        long? L(string name) => fields.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number ? v.GetInt64() : null;
        string? S(string name) => fields.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;
        bool B(string name) => fields.TryGetProperty(name, out var v) && v.ValueKind is JsonValueKind.True;

        if (fields.TryGetProperty("sequence", out var sequence) && sequence.ValueKind == JsonValueKind.Array)
        {
            var run = new SequenceRun(Path.Combine(root, "seq-" + ++sequenceCount));
            Console.WriteLine(JsonSerializer.Serialize(new { steps = run.Run(sequence) }));
            Console.Out.Flush();
            continue;
        }

        var input = new ProbeInput(
            B("manifestExists"), I("stateFlags"), L("bytesDownloaded"), L("bytesToDownload"),
            L("bytesStaged"), L("bytesToStage"), S("buildId"), S("targetBuildId"),
            I("updateResult"), I("logPhase") ?? 0, B("logSuspended"));

        var cold = Read(input, runningBefore: false);
        var warm = Read(input, runningBefore: true);
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            state = cold.State,
            done = cold.Done,
            total = cold.Total,
            percent = cold.Percent,
            complete = cold.Complete,
            warmState = warm.State,
            warmDone = warm.Done,
            warmTotal = warm.Total,
        }));
    }
    catch (Exception ex)
    {
        Console.WriteLine(JsonSerializer.Serialize(new { state = "Error", error = ex.GetType().Name + ": " + ex.Message }));
    }
    Console.Out.Flush();
}

Row Read(ProbeInput input, bool runningBefore)
{
    var ledger = new ExternalTransferLedger();
    if (runningBefore)
    {
        Write(input with { StateFlags = 1026, BytesDownloaded = 0, BytesStaged = 0, UpdateResult = 0, LogPhase = 5 },
            "state changed : Update Required,Update Queued, (Suspended)");
        Scan(ledger);
    }
    Write(input, LogFor(input));
    Scan(ledger);
    var row = ledger.Lines().FirstOrDefault();
    var exited = input.ManifestExists && SteamStateFlags.IsTransferComplete(input.StateFlags?.ToString(),
        input.BytesDownloaded, input.BytesToDownload, input.BytesStaged, input.BytesToStage,
        input.BuildId, input.TargetBuildId);
    return new Row(Text(row.State), row.BytesDownloaded, row.BytesToDownload, exited);
}

bool Scan(ExternalTransferLedger ledger)
{
    var changed = false;
    var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
    foreach (var candidate in SteamTransferScan.Scan(root).Candidates)
    {
        var id = "steam:" + candidate.AppId;
        if (candidate.Reading.IsListed || candidate.Unreadable) seen.Add(id);
        if (candidate.Unreadable) continue;
        changed |= ledger.Observe(id, candidate.Name ?? candidate.AppId, "steam", candidate.Reading);
    }
    return ledger.Prune(id => seen.Contains(id)) || changed;
}

void Write(ProbeInput input, string log)
{
    var acf = Path.Combine(apps, "appmanifest_" + AppId + ".acf");
    if (input.ManifestExists)
        File.WriteAllText(acf, Manifest(input));
    else if (File.Exists(acf))
        File.Move(acf, Path.Combine(root, "missing.acf"), overwrite: true);
    File.WriteAllText(Path.Combine(logs, "content_log.txt"), log);
}

void WriteLibraryFolders(string folder)
{
    Directory.CreateDirectory(Path.Combine(folder, "steamapps"));
    File.WriteAllText(Path.Combine(folder, "steamapps", "libraryfolders.vdf"),
        "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"" +
        folder.Replace("\\", "\\\\") + "\"\n\t}\n}\n");
}

string Manifest(ProbeInput input)
{
    var builder = new StringBuilder();
    builder.Append("\"AppState\"\n{\n");
    builder.Append("\t\"appid\"\t\t\"").Append(AppId).Append("\"\n");
    builder.Append("\t\"name\"\t\t\"Probe Game\"\n");
    if (input.StateFlags is { } flags) builder.Append("\t\"StateFlags\"\t\t\"").Append(flags).Append("\"\n");
    if (input.BuildId is { } build) builder.Append("\t\"buildid\"\t\t\"").Append(build).Append("\"\n");
    if (input.TargetBuildId is { } target) builder.Append("\t\"TargetBuildID\"\t\t\"").Append(target).Append("\"\n");
    if (input.UpdateResult is { } result) builder.Append("\t\"UpdateResult\"\t\t\"").Append(result).Append("\"\n");
    if (input.BytesToDownload is { } toDownload) builder.Append("\t\"BytesToDownload\"\t\t\"").Append(toDownload).Append("\"\n");
    if (input.BytesDownloaded is { } downloaded) builder.Append("\t\"BytesDownloaded\"\t\t\"").Append(downloaded).Append("\"\n");
    if (input.BytesToStage is { } toStage) builder.Append("\t\"BytesToStage\"\t\t\"").Append(toStage).Append("\"\n");
    if (input.BytesStaged is { } staged) builder.Append("\t\"BytesStaged\"\t\t\"").Append(staged).Append("\"\n");
    builder.Append("}\n");
    return builder.ToString();
}

static string LogFor(ProbeInput input)
{
    var builder = new StringBuilder();
    builder.Append("[2026-12-10 13:00:18] AppID ").Append(AppId).Append(' ').Append(input.LogPhase switch
    {
        1 => "App update changed : Running Update,Downloading,",
        2 => "App update changed : Running Update,Staging,",
        3 => "App update changed : Running Update,Committing,",
        5 => "state changed : Update Required,Update Queued,",
        _ => "App update changed : None",
    }).Append('\n');
    if (input.LogSuspended)
        builder.Append("[2026-12-10 13:00:19] AppID ").Append(AppId).Append(" state changed : Update Required, (Suspended)\n");
    return builder.ToString();
}

static string Text(string? state) => state switch
{
    "installing" => "Staging",
    "downloading" => "Downloading",
    "verifying" => "Verifying",
    "allocating" => "Allocating",
    "paused" => "Paused",
    "queued" => "Queued",
    null => "None",
    _ => throw new InvalidOperationException($"Unknown ledger state: {state}"),
};

internal sealed record ProbeInput(
    bool ManifestExists,
    int? StateFlags,
    long? BytesDownloaded,
    long? BytesToDownload,
    long? BytesStaged,
    long? BytesToStage,
    string? BuildId,
    string? TargetBuildId,
    int? UpdateResult,
    int LogPhase,
    bool LogSuspended);

internal sealed record Row(string State, long? Done, long? Total, bool Complete)
{
    internal double? Percent => Total is > 0 && Done is >= 0 && Done <= Total ? 100d * Done.Value / Total.Value : null;
}

internal sealed class SequenceRun
{
    private const string Watched = "3768760";
    private const string DefaultStamp = "2026-12-10 13:00:00";

    private readonly string _root;
    private readonly string _apps;
    private readonly string _logs;
    private readonly ExternalTransferLedger _ledger = new();
    private readonly SteamWatchLoop _watch = new(install: false);
    private long? _ipcDownloaded, _ipcToDownload, _ipcProcessed, _ipcToProcess;

    internal SequenceRun(string root)
    {
        _root = root;
        _apps = Path.Combine(root, "steamapps");
        _logs = Path.Combine(root, "logs");
        Directory.CreateDirectory(_apps);
        Directory.CreateDirectory(_logs);
        WriteLibraryFolders(root);
    }

    private static void WriteLibraryFolders(string root)
    {
        File.WriteAllText(Path.Combine(root, "steamapps", "libraryfolders.vdf"),
            "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"" +
            root.Replace("\\", "\\\\") + "\"\n\t}\n}\n");
    }

    internal List<object> Run(JsonElement steps)
    {
        var results = new List<object>();
        foreach (var step in steps.EnumerateArray())
        {
            var kind = Str(step, "kind") ?? "ipc";
            var app = Str(step, "app") ?? Watched;
            FileStream? held = null;
            switch (kind)
            {
                case "acf":
                    WriteManifest(app, ManifestFrom(step));
                    File.SetLastWriteTimeUtc(AcfPath(app),
                        ParseStamp(Str(step, "writtenAt") ?? "2026-12-10 14:00:00").ToUniversalTime());
                    break;
                case "missing":
                    if (File.Exists(AcfPath(app)))
                        File.Move(AcfPath(app), AcfPath(app) + ".gone", overwrite: true);
                    break;
                case "dark":
                    if (File.Exists(AcfPath(app)))
                        File.Move(AcfPath(app), AcfPath(app) + ".gone", overwrite: true);
                    _ipcDownloaded = null;
                    _ipcToDownload = null;
                    _ipcProcessed = null;
                    _ipcToProcess = null;
                    break;
                case "garble":
                    WriteManifest(app, "\"AppState\"\n{\n\t\"appid\"");
                    break;
                case "log":
                    File.AppendAllText(Path.Combine(_logs, "content_log.txt"),
                        "[" + (Str(step, "at") ?? DefaultStamp) + "] AppID " + app + " " +
                        LogLineFrom(step.GetProperty("phase").GetInt32()) + "\n");
                    break;
                case "ipc":
                    _ipcDownloaded = Number(step, "downloaded");
                    _ipcToDownload = Number(step, "toDownload");
                    _ipcProcessed = Number(step, "processed");
                    _ipcToProcess = Number(step, "toProcess");
                    break;
                case "lock":
                    held = new FileStream(AcfPath(app), FileMode.Open, FileAccess.Write, FileShare.None);
                    break;
            }

            var queueChanged = Scan();
            held?.Dispose();
            var file = SteamManifestFile.Read(AcfPath(Watched));
            var watched = _watch.Next(SteamWatchReader.Read(file,
                _ipcDownloaded, _ipcToDownload, _ipcProcessed, _ipcToProcess), liveFolder: false);

            results.Add(new
            {
                kind,
                rows = _ledger.Lines().Select(l => new
                {
                    id = l.GameId,
                    state = l.State,
                    done = l.BytesDownloaded,
                    total = l.BytesToDownload,
                }).ToArray(),
                tick = new
                {
                    phase = watched.Phase,
                    percent = watched.Percent,
                    done = watched.BytesDownloaded,
                    total = watched.BytesToDownload,
                    completed = watched.Completed,
                    status = watched.Status,
                },
                queueChanged,
                apps = AppsState(),
            });
        }
        return results;
    }

    private bool Scan()
    {
        var changed = false;
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var candidate in SteamTransferScan.Scan(_root).Candidates)
        {
            var id = "steam:" + candidate.AppId;
            if (candidate.Reading.IsListed || candidate.Unreadable) seen.Add(id);
            if (candidate.Unreadable) continue;
            changed |= _ledger.Observe(id, candidate.Name ?? candidate.AppId, "steam", candidate.Reading);
        }
        return _ledger.Prune(id => seen.Contains(id)) || changed;
    }

    private string AcfPath(string app) => Path.Combine(_apps, "appmanifest_" + app + ".acf");

    private void WriteManifest(string app, string text) => File.WriteAllText(AcfPath(app), text);

    private object[] AppsState()
    {
        var logPath = Path.Combine(_logs, "content_log.txt");
        var logText = File.Exists(logPath) ? File.ReadAllText(logPath) : null;
        return Directory.GetFiles(_apps, "appmanifest_*.acf")
            .Select(path => Path.GetFileNameWithoutExtension(path)["appmanifest_".Length..])
            .OrderBy(id => id, StringComparer.Ordinal)
            .Select(app =>
            {
                var text = File.Exists(AcfPath(app)) ? File.ReadAllText(AcfPath(app)) : null;
                var flags = SteamWatchReader.ReadNumber(text, "StateFlags");
                var log = logText is null ? SteamTransferLog.Empty : SteamContentLogProgress.TryParsePhase(logText, app);
                return (object)new
                {
                    app,
                    readable = flags is not null,
                    flags,
                    updateResult = SteamWatchReader.ReadNumber(text, "UpdateResult"),
                    buildId = SteamWatchReader.ReadNumber(text, "buildid")?.ToString(),
                    targetBuildId = SteamWatchReader.ReadNumber(text, "TargetBuildID")?.ToString(),
                    downloaded = SteamWatchReader.ReadNumber(text, "BytesDownloaded"),
                    toDownload = SteamWatchReader.ReadNumber(text, "BytesToDownload"),
                    staged = SteamWatchReader.ReadNumber(text, "BytesStaged"),
                    toStage = SteamWatchReader.ReadNumber(text, "BytesToStage"),
                    logPhase = (int)log.Phase,
                    suspended = log.Suspended,
                };
            })
            .ToArray();
    }

    private static string ManifestFrom(JsonElement step)
    {
        var builder = new StringBuilder();
        var app = step.GetProperty("app").GetString();
        builder.Append("\"AppState\"\n{\n");
        builder.Append("\t\"appid\"\t\t\"").Append(app).Append("\"\n");
        builder.Append("\t\"name\"\t\t\"Probe Game ").Append(app).Append("\"\n");
        AppendNumber(step, "flags", "StateFlags");
        AppendNumber(step, "downloaded", "BytesDownloaded");
        AppendNumber(step, "toDownload", "BytesToDownload");
        AppendNumber(step, "staged", "BytesStaged");
        AppendNumber(step, "toStage", "BytesToStage");
        AppendText(step, "build", "buildid");
        AppendText(step, "target", "TargetBuildID");
        AppendNumber(step, "result", "UpdateResult");
        builder.Append("}\n");
        return builder.ToString();

        void AppendNumber(JsonElement source, string name, string key)
        {
            if (Number(source, name) is { } value)
                builder.Append("\t\"").Append(key).Append("\"\t\t\"").Append(value).Append("\"\n");
        }

        void AppendText(JsonElement source, string name, string key)
        {
            if (source.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String)
                builder.Append("\t\"").Append(key).Append("\"\t\t\"").Append(value.GetString()).Append("\"\n");
        }
    }

    private static string? Str(JsonElement step, string name) =>
        step.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;

    private static long? Number(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.Number ? value.GetInt64() : null;

    private static DateTime ParseStamp(string text) =>
        DateTime.TryParseExact(text, "yyyy-MM-dd HH:mm:ss", System.Globalization.CultureInfo.InvariantCulture,
            System.Globalization.DateTimeStyles.AssumeLocal, out var parsed)
            ? parsed
            : throw new ArgumentException("bad stamp: " + text);

    internal static string LogLineFrom(int phase) => phase switch
    {
        0 => "App update changed : Running Update,Downloading,",
        1 => "App update changed : Running Update,Staging,",
        2 => "App update changed : Running Update,Committing,",
        3 => "update canceled : Disk space",
        4 => "state changed : Update Required,Update Queued,",
        5 => "state changed : Update Required,Update Queued, (Suspended)",
        6 => "App update changed : None",
        7 => "state changed : Update Required,Fully Installed,",
        8 => "scheduler finished : staying in schedule (result Suspended, state 0xa) ",
        9 => "update started : download 1/2, store 0/0, reuse 0/0, delta 1/2, stage 1/2",
        11 => "scheduler finished : removed from schedule (result Canceled, state 0x6)",
        _ => "App update changed : Running Update,",
    };
}
