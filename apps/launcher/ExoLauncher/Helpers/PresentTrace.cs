using ExoLauncher.Services;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Text.RegularExpressions;

namespace ExoLauncher.Helpers;

internal sealed unsafe partial class PresentTrace : IFpsTrace
{
    internal const string SessionName = "ExoFpsCounter";
    internal const int Ok = 0, AccessDenied = 5, AlreadyExists = 183, WmiInstanceNotFound = 4201;
    internal const string PerformanceLogUsers = "S-1-5-32-559";

    internal static readonly Guid SessionGuid = new("7E4C6A5E-93B1-4E3C-8F3A-2B1D6C0F5A91");

    private const uint DxgiFirst = 0xCA11C036, D3D9First = 0x783ACA0A, DxgKrnlFirst = 0x802EC45A;
    private static readonly Guid Dxgi = new("CA11C036-0102-4A2D-A6AD-F03CFED5D3C9");
    private static readonly Guid D3D9 = new("783ACA0A-790E-4D7F-8451-AA850511C6B9");
    private static readonly Guid DxgKrnl = new("802EC45A-1E99-4B83-9920-87C98277BA9D");
    private const ushort DxgiPresent = 42, DxgiPresentMpo = 55, D3D9Present = 1, KernelBlit = 166, KernelFlip = 168, KernelFlipMpo = 252;
    private static readonly ushort[] DxgiEvents = [DxgiPresent, DxgiPresentMpo], D3D9Events = [D3D9Present], KernelEvents = [KernelFlip, KernelBlit, KernelFlipMpo];

    private const ulong DxgiKeywords = 0x8000000000000002, D3D9Keywords = 0x8000000000000002, KernelKeywords = 0x8000001;
    private const byte LevelInformation = 4;

    private const uint ControlStop = 1, ControlFlush = 3, EnableProvider = 1, DisableProvider = 0, ClockQpc = 1, FlagTracedGuid = 0x00020000;
    private const uint RealTime = 0x00000100, CommonBuffer = 0x10000000;
    private const uint ModeRealTime = 0x00000100, ModeRawTimestamp = 0x00001000, ModeEventRecord = 0x10000000;
    private const uint FilterEventIds = 0x80000200, FilterProcessIds = 0x80000004, IgnoreKeyword0 = 0x00000800;
    private const int MaxFilteredProcesses = 8;
    private const ushort Header32Bit = 0x0020;
    private const ulong InvalidHandle = ulong.MaxValue;
    private const uint DxgiPresentTest = 0x1;
    private const double KernelFallbackSeconds = 1.5;

    private static PresentTrace? _active;

    private readonly PresentSlots _slots = new(Stopwatch.Frequency);
    private readonly Lock _gate = new();
    private ulong _session, _consumer;
    private Thread? _thread;
    private bool _kernel;
    private bool _running;
    private int[] _pids = [];
    private long _resumedAt, _lastFlushAt;

    private readonly Action _enableApi, _flush, _stopSession;
    private readonly Action<bool> _switchKernel;
    private readonly Func<long> _clock;

    private PresentTrace()
    {
        _enableApi = EnableApi;
        _switchKernel = SwitchKernel;
        _flush = FlushSession;
        _stopSession = () => StopSession();
        _clock = Stopwatch.GetTimestamp;
    }

    private PresentTrace(Action enableApi, Action<bool> switchKernel, Func<long> clock, Action? flush = null, Action? stop = null)
    {
        (_enableApi, _switchKernel, _clock, _flush, _stopSession) = (enableApi, switchKernel, clock, flush ?? (() => { }), stop ?? (() => { }));
        _session = 1;
    }

    internal static PresentTrace ForTest(Action enableApi, Action<bool> switchKernel, Func<long> clock, Action? flush = null, Action? stop = null) =>
        new(enableApi, switchKernel, clock, flush, stop);

    internal static PresentKind Classify(uint providerFirst, ushort id) => providerFirst switch
    {
        DxgiFirst when id is DxgiPresent or DxgiPresentMpo => PresentKind.Api,
        D3D9First when id == D3D9Present => PresentKind.Api,
        DxgKrnlFirst when id is KernelFlip or KernelBlit or KernelFlipMpo => PresentKind.Kernel,
        _ => PresentKind.None,
    };

    internal static bool OnlyTests(uint presentFlags) => (presentFlags & DxgiPresentTest) != 0;

    internal static bool WantsKernel(bool apiLately, double secondsInFront) => !apiLately && secondsInFront >= KernelFallbackSeconds;

    internal static PresentTrace? Start(out int error, out string operation) => Access.Start(OpenSession, out error, out operation);

    private static (PresentTrace? Trace, int Error, string Operation) OpenSession()
    {
        var error = StartSession(out var session);
        if (error == AlreadyExists && Volatile.Read(ref _active) is null)
        {
            var stop = StopSession();
            if (stop is not (Ok or WmiInstanceNotFound)) return (null, stop, "stale stop");
            error = StartSession(out session);
        }
        if (error != Ok) return (null, error, "real start");
        var trace = new PresentTrace { _session = session };
        error = trace.Open();
        if (error == Ok) return (trace, Ok, "real start");
        StopSession();
        return (null, error, "consumer open");
    }

    public void Watch(IReadOnlyCollection<int> pids)
    {
        lock (_gate)
        {
            if (pids.Count == _pids.Length && pids.All(pid => _pids.Contains(pid))) return;
            _pids = [.. pids];
            _slots.Watch(pids);
            if (!_running) _resumedAt = _clock();
            _running = true;
            _enableApi();
        }
    }

    private void UpdateKernel(long now, bool flushIfWaiting = false)
    {
        var want = WantsKernel(_slots.ApiLately(now), (now - _resumedAt) / (double)Stopwatch.Frequency);
        if (want != _kernel)
        {
            _kernel = want;
            _switchKernel(want);
            if (want)
            {
                _lastFlushAt = now;
                _flush();
            }
            return;
        }
        if (flushIfWaiting && _kernel && now - _lastFlushAt >= Stopwatch.Frequency / 3)
        {
            _lastFlushAt = now;
            _flush();
        }
    }

    internal void SwitchKernel(bool on)
    {
        if (on) EnableOne(DxgKrnl, KernelKeywords, KernelEvents, []);
        else if (Disable(DxgKrnl) is AccessDenied) throw new TraceError("provider disable DxgKrnl", AccessDenied);
    }

    public FpsReading Read(int front, bool withLow = false)
    {
        var now = _clock();
        var reading = _slots.Read(now, front, withLow);
        lock (_gate)
        {
            if (!_running || _session == 0) return reading;
            UpdateKernel(now, flushIfWaiting: !reading.Seen);
        }
        return reading;
    }

    public string Pace() => _slots.Pace();

    public void Dispose()
    {
        lock (_gate) if (Interlocked.Exchange(ref _session, 0) == 0) return;
        _stopSession();
        if (_thread is null) return;
        if (_thread.Join(TimeSpan.FromSeconds(3)) == false) AppLog.Warn("FPS counter: the trace's thread didn't end.");
        if (_consumer != 0) CloseTrace(_consumer);
        Volatile.Write(ref _active, null);
    }

    internal static int StopStale() => Access.StopStale(StopSession);

    private void EnableApi()
    {
        var pids = _pids.Length <= MaxFilteredProcesses ? _pids : [];
        EnableOne(Dxgi, DxgiKeywords, DxgiEvents, pids);
        EnableOne(D3D9, D3D9Keywords, D3D9Events, pids);
    }

    private void EnableOne(Guid provider, ulong keywords, ushort[] ids, int[] pids)
    {
        var error = Enable(_session, provider, keywords, ids, pids);
        if (error != Ok) throw new TraceError("provider enable " + Providers.First(item => item.Id == provider).Name, error);
    }

    private static int Enable(ulong session, Guid provider, ulong keywords, ushort[] ids, int[] pids)
    {
        var events = stackalloc ushort[2 + ids.Length];
        events[0] = 1;
        events[1] = (ushort)ids.Length;
        for (var i = 0; i < ids.Length; i++) events[2 + i] = ids[i];
        var descriptors = stackalloc EventFilterDescriptor[2];
        descriptors[0] = new EventFilterDescriptor { Ptr = (ulong)events, Size = (uint)(2 + ids.Length) * 2, Type = FilterEventIds };
        fixed (int* processes = pids)
        {
            descriptors[1] = new EventFilterDescriptor { Ptr = (ulong)processes, Size = (uint)pids.Length * 4, Type = FilterProcessIds };
            var parameters = new EnableTraceParameters { Version = 2, EnableProperty = IgnoreKeyword0, FilterDesc = descriptors, FilterDescCount = pids.Length > 0 ? 2u : 1u };
            return (int)EnableTraceEx2(session, &provider, EnableProvider, LevelInformation, keywords, keywords, 0, &parameters);
        }
    }

    private int Disable(Guid provider) => (int)EnableTraceEx2(_session, &provider, DisableProvider, 0, 0, 0, 0, null);

    private int Open()
    {
        fixed (char* name = SessionName)
        {
            var logfile = new EventTraceLogfile
            {
                LoggerName = name,
                ProcessTraceMode = ModeRealTime | ModeEventRecord | ModeRawTimestamp,
                EventRecordCallback = &OnEvent,
            };
            _consumer = OpenTraceW(&logfile);
        }
        if (_consumer == InvalidHandle)
        {
            _consumer = 0;
            return Marshal.GetLastPInvokeError();
        }
        Volatile.Write(ref _active, this);
        _thread = new Thread(Consume, 256 * 1024) { IsBackground = true, Name = "Exo FPS trace" };
        _thread.Start();
        return Ok;
    }

    private void Consume()
    {
        var handle = _consumer;
        var error = ProcessTrace(&handle, 1, null, null);
        if (error != Ok && Volatile.Read(ref _session) != 0) AppLog.Warn($"FPS counter: the trace ended ({error}).");
    }

    [UnmanagedCallersOnly]
    private static void OnEvent(EventRecord* record)
    {
        try
        {
            var kind = Classify(record->ProviderFirst, record->Id);
            if (kind == PresentKind.None || Volatile.Read(ref _active) is not { } trace) return;
            if (record->ProviderFirst == DxgiFirst && record->Id == DxgiPresent)
            {
                var at = (record->HeaderFlags & Header32Bit) != 0 ? 4 : 8;
                if (record->UserDataLength >= at + 4 && OnlyTests(*(uint*)(record->UserData + at))) return;
            }
            trace._slots.Record((int)record->ProcessId, kind, record->TimeStamp);
        }
        catch { }
    }

    private static int StartSession(out ulong session)
    {
        var properties = NewProperties();
        fixed (char* name = SessionName)
        {
            ulong handle;
            var error = StartTraceW(&handle, name, &properties);
            session = error == Ok ? handle : 0;
            return (int)error;
        }
    }

    internal static int QuerySession()
    {
        var properties = NewProperties();
        fixed (char* name = SessionName) return (int)ControlTraceW(0, name, &properties, 0);
    }

    private static int StopSession()
    {
        var properties = NewProperties();
        fixed (char* name = SessionName) return (int)ControlTraceW(0, name, &properties, ControlStop);
    }

    private static void FlushSession()
    {
        var properties = NewProperties();
        fixed (char* name = SessionName) ControlTraceW(0, name, &properties, ControlFlush);
    }

    private static TraceProperties NewProperties() => new()
    {
        WnodeBufferSize = (uint)sizeof(TraceProperties),
        WnodeGuid = SessionGuid,
        WnodeClientContext = ClockQpc,
        WnodeFlags = FlagTracedGuid,
        BufferKb = 64,
        MinimumBuffers = 2,
        MaximumBuffers = 16,
        LogFileMode = RealTime | CommonBuffer,
        FlushTimerSeconds = 1,
        LoggerNameOffset = TraceProperties.NameOffset,
    };

    private const uint TraceLogCreateRealtime = 0x20, TraceLogGuidEnable = 0x80, TraceLogAccessRealtime = 0x400;
    private const uint WmiGuidQuery = 0x1, WmiGuidSet = 0x2;
    private const uint SessionRights = TraceLogCreateRealtime | TraceLogGuidEnable | TraceLogAccessRealtime | WmiGuidQuery | WmiGuidSet;
    private const uint AddDacl = 2;

    private static string AddRights(Guid guid, uint rights, int step) =>
        $"$id = [guid]'{guid}'\nif ($etw::EventAccessControl([ref]$id, {AddDacl}, $bytes, {rights}, $true) -ne 0) {{ exit {step} }}";

    internal static string AddRightsScript(string userSid) => string.Join('\n',
        "$ErrorActionPreference = 'Stop'",
        "try { $etw = Add-Type -PassThru -Name Etw -Namespace Exo -MemberDefinition '[DllImport(\"advapi32.dll\")] public static extern uint EventAccessControl(ref Guid guid, uint operation, byte[] sid, uint rights, [MarshalAs(UnmanagedType.U1)] bool allow);' } catch { exit 9 }",
        "if (!$etw) { exit 9 }",
        $"$sid = New-Object Security.Principal.SecurityIdentifier('{userSid}')",
        "$bytes = New-Object byte[] $sid.BinaryLength",
        "$sid.GetBinaryForm($bytes, 0)",
        "# StartTrace returned access denied without TRACELOG_GUID_ENABLE (0x80) on the session GUID itself.",
        AddRights(SessionGuid, SessionRights, 1),
        AddRights(Dxgi, TraceLogGuidEnable, 2),
        AddRights(D3D9, TraceLogGuidEnable, 3),
        AddRights(DxgKrnl, TraceLogGuidEnable, 4),
        "exit 0");


    internal static string? AddRightsCommand(string? userSid) => userSid is null || !SidPattern().IsMatch(userSid) ? null :
        $"\"{PowerShell}\" -NoProfile -NonInteractive -EncodedCommand {Convert.ToBase64String(Encoding.Unicode.GetBytes(AddRightsScript(userSid)))}";

    private static string PowerShell => Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe");

    [GeneratedRegex(@"\AS-1-\d+(-\d+)+\z")]
    private static partial Regex SidPattern();

    internal static bool InPerformanceLogUsers(string? userSid)
    {
        if (string.IsNullOrWhiteSpace(userSid)) return false;
        try
        {
            var group = new SecurityIdentifier(PerformanceLogUsers).Translate(typeof(NTAccount)).Value;
            group = group[(group.LastIndexOf('\\') + 1)..];
            if (NetLocalGroupGetMembers(null, group, 0, out var buffer, -1, out var read, out _, IntPtr.Zero) != 0) return false;
            try
            {
                var sid = new SecurityIdentifier(userSid);
                for (var i = 0; i < read; i++)
                    if (new SecurityIdentifier(Marshal.ReadIntPtr(buffer, i * IntPtr.Size)) == sid) return true;
                return false;
            }
            finally { NetApiBufferFree(buffer); }
        }
        catch (SystemException ex)
        {
            AppLog.Debug("FPS counter: the group's members weren't read: " + ex.Message);
            return false;
        }
    }

    internal const int Busy = 170;
    private const string TryAgain = "Windows couldn’t start counting frames. Try again.";
    private static readonly (Guid Id, string Name)[] Providers = [(Dxgi, "DXGI"), (D3D9, "D3D9"), (DxgKrnl, "DxgKrnl")];
    internal static readonly Permission Access = new(new Probe(
        () => (StartSession(out var handle), handle), ToggleProvider, StopProbe,
        () => Volatile.Read(ref _active) != null, PrivilegedToken), Grant);

    internal static bool MayTrace() => Access.MayTrace();

    internal sealed class TraceError(string operation, int code) : System.ComponentModel.Win32Exception(code)
    {
        internal string Operation { get; } = operation;
    }

    internal sealed record Probe(Func<(int Code, ulong Handle)> Start, Func<ulong, Guid, bool, int> Toggle,
        Func<ulong, int> Stop, Func<bool> Active, Func<bool>? Privileged = null);

    #region Permission cache: success lasts until a real denial; failure lasts until a current grant completes
    internal sealed class Permission(Probe probe, Func<(string? Error, int ExitCode)> grant,
        Action<string>? warning = null, TimeSpan? timeout = null, TimeSpan? staleWait = null)
    {
        private const string NotGranted = "Windows couldn’t grant permission to count frames.";
        private readonly Lock _gate = new();
        private readonly Action<string> _warn = warning ?? AppLog.Warn;
        private (string Operation, int Code)? _result;
        private bool _cleaning, _started;
        private ulong _unfinished;
        private long _revision;
        private Attempt? _attempt;

        private sealed class Attempt(Task<(string? Error, int ExitCode)> task, long revision)
        {
            internal readonly Task<(string? Error, int ExitCode)> Task = task;
            internal readonly long Revision = revision;
            internal int Waiters;
            internal bool Applied, TimeoutLogged, FaultLogged;
            internal string? Message;
        }

        private Attempt Begin()
        {
            var attempt = new Attempt(Task.Run(grant), _revision);
            _ = attempt.Task.ContinueWith(_ => LogFault(attempt), CancellationToken.None,
                TaskContinuationOptions.OnlyOnFaulted, TaskScheduler.Default);
            return attempt;
        }

        private void LogFault(Attempt attempt)
        {
            lock (_gate)
            {
                if (attempt.FaultLogged) return;
                attempt.FaultLogged = true;
            }
            var error = attempt.Task.Exception?.GetBaseException();
            _warn($"Overlay monitor: grant {error?.GetType().Name} returned {error?.HResult}.");
        }

        private int StopPending()
        {
            lock (_gate)
            {
                if (_cleaning) return Busy;
                if (_unfinished == 0) return Ok;
            }
            var stop = Task.Run(() => StopStale(StopSession, pendingOnly: true));
            return stop.Wait(staleWait ?? TimeSpan.FromSeconds(2)) ? stop.Result : Busy;
        }

        private (string, int) Failure(string operation, int code)
        {
            _warn($"Overlay monitor: {operation} returned {code}.");
            return (operation, code);
        }

        internal bool MayTrace()
        {
            lock (_gate)
            {
                if (_result is { } known) return known.Code == Ok;
                if (_cleaning) return false;
                _result = Check();
                return _result.Value.Code == Ok;
            }
        }

        private (string Operation, int Code) Check()
        {
            if (probe.Active() || probe.Privileged?.Invoke() == true) return ("token or active session", Ok);
            var (code, handle) = probe.Start();
            if (code != Ok) return Failure("probe: start", code);
            (string Operation, int Code) result = ("probe", Ok);
            try
            {
                foreach (var (id, name) in Providers)
                {
                    code = probe.Toggle(handle, id, true);
                    if (code != Ok) { result = Failure($"probe: enable {name}", code); break; }
                    code = probe.Toggle(handle, id, false);
                    if (code != Ok) { result = Failure($"probe: disable {name}", code); break; }
                }
            }
            finally
            {
                var stop = probe.Stop(handle);
                if (stop != Ok)
                {
                    _unfinished = handle;
                    var failure = Failure("probe: stop", stop);
                    if (result.Code == Ok) result = failure;
                }
            }
            return result;
        }

        internal int StopStale(Func<int> stop, bool pendingOnly = false)
        {
            ulong handle;
            lock (_gate)
            {
                if (_cleaning) return Busy;
                handle = _unfinished;
                if (handle == 0 && (pendingOnly || _started || probe.Active())) return Ok;
                _cleaning = true;
            }
            try
            {
                var code = handle == 0 ? stop() : probe.Stop(handle);
                if (code is Ok or WmiInstanceNotFound)
                {
                    lock (_gate) _unfinished = 0;
                    return pendingOnly ? Ok : code;
                }
                if (!pendingOnly) Failure("stale stop", code);
                return code;
            }
            catch (Exception ex)
            {
                Failure($"stale stop {ex.GetType().Name}", ex.HResult);
                return -1;
            }
            finally { lock (_gate) _cleaning = false; }
        }

        internal PresentTrace? Start(Func<(PresentTrace? Trace, int Error, string Operation)> start, out int error, out string operation)
        {
            operation = "real start";
            error = StopPending();
            if (error != Ok) { operation = "stale stop"; return null; }
            lock (_gate)
            {
                if (_cleaning || _unfinished != 0) { error = Busy; return null; }
                _started = true;
                var result = start();
                error = result.Error;
                operation = result.Operation;
                return result.Trace;
            }
        }

        internal void Denied(string operation)
        {
            lock (_gate)
            {
                _revision++;
                _result = (operation, AccessDenied);
            }
        }

        internal string? Ask(Func<bool> current)
        {
            Attempt attempt;
            lock (_gate)
            {
                if (!current()) return null;
                if (_cleaning)
                {
                    Failure("stale stop", Busy);
                    return TryAgain;
                }
                if (_attempt is { Applied: true } or { Waiters: 0, Task.IsCompleted: true }) _attempt = null;
                attempt = _attempt ??= Begin();
                attempt.Waiters++;
            }
            try
            {
                (string? Error, int ExitCode) step;
                try { step = attempt.Task.WaitAsync(timeout ?? TimeSpan.FromSeconds(60)).GetAwaiter().GetResult(); }
                catch (TimeoutException) when (!attempt.Task.IsFaulted)
                {
                    bool first;
                    lock (_gate)
                    {
                        first = !attempt.TimeoutLogged;
                        attempt.TimeoutLogged = true;
                    }
                    if (first) Failure("grant timeout", 1460);
                    return "Windows didn't finish the change in time. Try again.";
                }
                catch when (attempt.Task.IsFaulted)
                {
                    LogFault(attempt);
                    return NotGranted;
                }
                if (!current()) return null;
                lock (attempt) return Complete(attempt, step, current);
            }
            finally
            {
                lock (_gate)
                    if (--attempt.Waiters == 0 && attempt.Task.IsCompleted && _attempt == attempt) _attempt = null;
            }
        }

        private string? Complete(Attempt attempt, (string? Error, int ExitCode) step, Func<bool> current)
        {
            lock (_gate)
            {
                if (!current()) return null;
                if (attempt.Applied) return attempt.Message;
                if (attempt.Revision != _revision) return TryAgain;
                if (step.Error != null || step.ExitCode != Ok)
                {
                    attempt.Applied = true;
                    _result = Failure(step.Error == null ? $"grant step {step.ExitCode}" : "grant", step.ExitCode);
                    return attempt.Message = step.Error ?? NotGranted;
                }
            }
            var cleanup = StopStale(StopSession, pendingOnly: true);
            if (cleanup != Ok) Failure("stale stop", cleanup);
            lock (_gate)
            {
                if (!current() || attempt.Revision != _revision) return TryAgain;
                attempt.Applied = true;
                if (cleanup != Ok || _cleaning) return attempt.Message = TryAgain;
                var verified = Check();
                if (!current()) return TryAgain;
                _result = verified;
                return attempt.Message = verified.Code switch
                {
                    Ok => null,
                    AccessDenied => "Windows granted permission, but still refused to start counting. Signing out and back in may fix it.",
                    _ => TryAgain,
                };
            }
        }
    }
    #endregion

    private static bool PrivilegedToken()
    {
        using var identity = WindowsIdentity.GetCurrent();
        var principal = new WindowsPrincipal(identity);
        return principal.IsInRole(WindowsBuiltInRole.Administrator) || principal.IsInRole(new SecurityIdentifier(PerformanceLogUsers));
    }

    private static int ToggleProvider(ulong handle, Guid provider, bool enable)
    {
        if (!enable) return (int)EnableTraceEx2(handle, &provider, DisableProvider, 0, 0, 0, 0, null);
        if (provider == Dxgi) return Enable(handle, provider, DxgiKeywords, DxgiEvents, []);
        if (provider == D3D9) return Enable(handle, provider, D3D9Keywords, D3D9Events, []);
        return Enable(handle, provider, KernelKeywords, KernelEvents, []);
    }

    private static int StopProbe(ulong handle)
    {
        var properties = NewProperties();
        return (int)ControlTraceW(handle, null, &properties, ControlStop);
    }

    private static (string? Error, int ExitCode) Grant()
    {
        using var identity = WindowsIdentity.GetCurrent();
        if (AddRightsCommand(identity.User?.Value) is not { } command) return ("Windows couldn’t identify your account.", 1332);
        var error = ElevatedCommands.Run([command], out var exitCode);
        return (error, exitCode);
    }


    [StructLayout(LayoutKind.Explicit, Size = NameOffset + 2 * 64)]
    internal struct TraceProperties
    {
        internal const int NameOffset = 120;
        [FieldOffset(0)] public uint WnodeBufferSize;
        [FieldOffset(24)] public Guid WnodeGuid;
        [FieldOffset(40)] public uint WnodeClientContext;
        [FieldOffset(44)] public uint WnodeFlags;
        [FieldOffset(48)] public uint BufferKb;
        [FieldOffset(52)] public uint MinimumBuffers;
        [FieldOffset(56)] public uint MaximumBuffers;
        [FieldOffset(64)] public uint LogFileMode;
        [FieldOffset(68)] public uint FlushTimerSeconds;
        [FieldOffset(72)] public uint EnableFlags;
        [FieldOffset(88)] public uint EventsLost;
        [FieldOffset(100)] public uint RealTimeBuffersLost;
        [FieldOffset(116)] public uint LoggerNameOffset;
    }

    [StructLayout(LayoutKind.Explicit, Size = 448)]
    internal struct EventTraceLogfile
    {
        [FieldOffset(8)] public char* LoggerName;
        [FieldOffset(28)] public uint ProcessTraceMode;
        [FieldOffset(424)] public delegate* unmanaged<EventRecord*, void> EventRecordCallback;
    }

    [StructLayout(LayoutKind.Explicit, Size = 112)]
    internal struct EventRecord
    {
        [FieldOffset(4)] public ushort HeaderFlags;
        [FieldOffset(12)] public uint ProcessId;
        [FieldOffset(16)] public long TimeStamp;
        [FieldOffset(24)] public uint ProviderFirst;
        [FieldOffset(40)] public ushort Id;
        [FieldOffset(45)] public byte Opcode;
        [FieldOffset(86)] public ushort UserDataLength;
        [FieldOffset(96)] public byte* UserData;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct EventFilterDescriptor { public ulong Ptr; public uint Size; public uint Type; }

    [StructLayout(LayoutKind.Sequential)]
    private struct EnableTraceParameters
    {
        public uint Version, EnableProperty, ControlFlags;
        public Guid SourceId;
        public EventFilterDescriptor* FilterDesc;
        public uint FilterDescCount;
    }

    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)] private static extern uint StartTraceW(ulong* session, char* name, TraceProperties* properties);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)] private static extern uint ControlTraceW(ulong session, char* name, TraceProperties* properties, uint code);
    [DllImport("advapi32.dll")] private static extern uint EnableTraceEx2(ulong session, Guid* provider, uint control, byte level, ulong any, ulong all, uint timeout, EnableTraceParameters* parameters);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern ulong OpenTraceW(EventTraceLogfile* logfile);
    [DllImport("advapi32.dll")] private static extern uint ProcessTrace(ulong* handles, uint count, void* start, void* end);
    [DllImport("advapi32.dll")] private static extern uint CloseTrace(ulong handle);
    [DllImport("netapi32.dll", CharSet = CharSet.Unicode)] private static extern int NetLocalGroupGetMembers(string? server, string group, int level, out IntPtr buffer, int max, out int read, out int total, IntPtr resume);
    [DllImport("netapi32.dll")] private static extern int NetApiBufferFree(IntPtr buffer);
}
