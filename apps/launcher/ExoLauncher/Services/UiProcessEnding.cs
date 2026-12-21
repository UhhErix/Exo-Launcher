using System.Diagnostics;

namespace ExoLauncher.Services;

internal interface IUiProcessTarget
{
    int Id { get; }
    bool HasExited { get; }
    int? ExitCode { get; }
    void DisposeProcess();
}

internal sealed class ProcessTarget(Process process) : IUiProcessTarget
{
    internal Process Process { get; } = process;
    public int Id { get { try { return Process.Id; } catch { return 0; } } }
    public bool HasExited { get { try { return Process.HasExited; } catch { return true; } } }
    public int? ExitCode { get { try { return Process.HasExited ? Process.ExitCode : null; } catch { return null; } } }
    public void DisposeProcess() { try { Process.Dispose(); } catch { } }
}

internal interface IUiProcessSeam
{
    bool KillTree(IUiProcessTarget process);
    bool WaitForExit(IUiProcessTarget process, TimeSpan timeout);
    void DeleteFile(string path);
}

internal sealed class RealUiProcessSeam : IUiProcessSeam
{
    internal static readonly RealUiProcessSeam Instance = new();
    public bool KillTree(IUiProcessTarget process) =>
        process is ProcessTarget target && ProcessTermination.Kill(target.Process, entireProcessTree: true);
    public bool WaitForExit(IUiProcessTarget process, TimeSpan timeout)
    {
        if (process is not ProcessTarget target) return false;
        var ms = (int)Math.Clamp(timeout.TotalMilliseconds, 0, int.MaxValue);
        return target.Process.WaitForExit(ms);
    }
    public void DeleteFile(string path)
    {
        if (string.IsNullOrEmpty(path)) return;
        try { DeletionGate.DeleteFile(path); } catch { }
    }
}

internal sealed class UiStderrBuffer
{
    private readonly object _gate = new();
    private readonly Queue<string> _lines = new();
    internal void Add(string line)
    {
        lock (_gate)
        {
            if (_lines.Count >= 40) _lines.Dequeue();
            _lines.Enqueue(line);
        }
    }
    internal string[] Snapshot()
    {
        lock (_gate) return [.. _lines];
    }
    internal string[] SnapshotAndClear()
    {
        lock (_gate)
        {
            var lines = _lines.ToArray();
            _lines.Clear();
            return lines;
        }
    }
}

internal sealed class UiProcessEnder
{
    private readonly IUiProcessSeam _seam;
    private readonly Action<string> _warn;
    private readonly object _fileGate = new();
    internal TimeSpan KillWait { get; set; } = TimeSpan.FromSeconds(2);

    internal UiProcessEnder(IUiProcessSeam? seam = null, Action<string>? warn = null)
    {
        _seam = seam ?? RealUiProcessSeam.Instance;
        _warn = warn ?? (message => AppLog.Warn(message));
    }

    private void Warn(string message)
    {
        try { _warn(message); } catch { }
    }

    internal bool End(IUiProcessTarget process, string pipeName, string? snapshotPath, string context)
    {
        var pid = process.Id;
        var exited = false;
        try { exited = process.HasExited; } catch { }
        for (var attempt = 0; !exited && attempt < 2; attempt++)
        {
            try
            {
                if (!_seam.KillTree(process))
                    Warn($"UiProcessEnder: kill refused or failed for pid={pid} pipe={pipeName} ({context}) attempt={attempt + 1}.");
            }
            catch (Exception ex)
            {
                Warn($"UiProcessEnder: kill threw {ex.GetType().Name} for pid={pid} pipe={pipeName} ({context}) attempt={attempt + 1}.");
            }
            try
            {
                exited = _seam.WaitForExit(process, KillWait);
            }
            catch (Exception ex)
            {
                Warn($"UiProcessEnder: wait threw {ex.GetType().Name} for pid={pid} pipe={pipeName} ({context}) attempt={attempt + 1}.");
                exited = false;
            }
        }
        if (!exited)
            Warn($"UiProcessEnder: interface still alive after retry pid={pid} pipe={pipeName} ({context}).");
        if (exited && !string.IsNullOrEmpty(snapshotPath))
        {
            lock (_fileGate)
            {
                try { _seam.DeleteFile(snapshotPath!); } catch (Exception ex)
                {
                    Warn($"UiProcessEnder: could not delete handover snapshot ({ex.GetType().Name}).");
                }
            }
        }
        try { process.DisposeProcess(); } catch { }
        return exited;
    }
}
