using System.Runtime.InteropServices;
using System.Text.Json;

namespace ExoLauncher.Services.DiscordHost;

internal static class DiscordCustodianMode
{
    internal const string Flag = "--discord-custodian";

    internal static bool Wants(string[] args) =>
        args.Contains(Flag, StringComparer.OrdinalIgnoreCase);

    internal static int Run(string[] args)
    {
        string? statePath = null;
        string? logPath = null;
        var hostPid = 0;
        for (var i = 0; i < args.Length; i++)
        {
            switch (args[i])
            {
                case "--state" when i + 1 < args.Length:
                    statePath = args[++i];
                    break;
                case "--host-pid" when i + 1 < args.Length:
                    _ = int.TryParse(args[++i], out hostPid);
                    break;
                case "--log" when i + 1 < args.Length:
                    logPath = args[++i];
                    break;
            }
        }
        if (statePath is null || hostPid == 0)
            return 2;

        void Log(string line)
        {
            try
            {
                File.AppendAllText(logPath ?? statePath + ".log",
                    $"{DateTime.UtcNow:O} {line}{Environment.NewLine}");
            }
            catch (IOException)
            {
            }
        }

        Log($"custodian: watching host {hostPid}");
        var host = OpenProcess(Synchronize, false, hostPid);
        if (host == 0)
        {
            Log("custodian: no host process to watch");
            return 0;
        }
        var hostEnded = false;
        nint container = 0;
        try
        {
            if (ReadState(statePath) is null)
                return 2;
            container = GuestWindow.CreateContainer();
            if (container != 0)
                WriteAtomically(statePath + ".container", container.ToString());
            else
                Log("custodian: could not make the container");
            WriteAtomically(statePath + ".armed", "ready");
            while (true)
            {
                if (File.Exists(statePath + ".done"))
                {
                    Log("custodian: the host said it is done");
                    break;
                }
                if (PumpAndWait(host, 50))
                {
                    hostEnded = !File.Exists(statePath + ".done");
                    break;
                }
            }
            if (hostEnded)
                Log($"custodian: host ended{Environment.NewLine}custodian: {Recover(statePath, Log)}");
        }
        finally
        {
            if (container != 0)
                GuestWindow.DestroyWindow(container);
            CloseHandle(host);
            foreach (var path in new[] { statePath, statePath + ".container", statePath + ".armed", statePath + ".done" })
            {
                try { Helpers.DeletionGate.DeleteFile(path); }
                catch (IOException) { }
            }
        }
        return 0;
    }

    internal static bool Recover(string statePath, Action<string> log)
    {
        var state = ReadState(statePath);
        if (state is null)
        {
            log("no saved guest state; nothing to restore");
            return false;
        }
        var unthrottled = 0;
        foreach (var process in state.Processes)
            if (GuestWindow.SetProcessThrottled(process, false))
                unthrottled++;
        var guest = (nint)state.Hwnd;
        var restored = false;
        for (var attempt = 0; attempt < 3 && !restored; attempt++)
        {
            if (GuestWindow.GetWindowThreadProcessId(guest, out var pid) == 0 ||
                pid != state.Guest.Pid || !GuestWindow.TryProcessIdentity((int)pid, out var current) || current != state.Guest)
                break;
            restored = GuestWindow.Restore(guest, state.Saved);
        }
        log(restored
            ? $"guest {state.Hwnd} restored to a normal window and left running; {unthrottled} process(es) back to normal speed"
            : $"guest {state.Hwnd} refused the restore; {unthrottled} process(es) back to normal speed");
        return restored;
    }

    private static bool PumpAndWait(nint host, int milliseconds)
    {
        while (PeekMessageW(out var message, 0, 0, 0, 1))
        {
            _ = TranslateMessage(message);
            _ = DispatchMessageW(message);
        }
        if (WaitForSingleObject(host, 0) == 0)
            return true;
        var wait = MsgWaitForMultipleObjects(1, ref host, false, (uint)milliseconds, 0x1FFF);
        return wait == 0;
    }

    private static void WriteAtomically(string path, string text)
    {
        var temp = path + ".tmp";
        File.WriteAllText(temp, text);
        File.Move(temp, path, overwrite: true);
    }

    private static DiscordHostEngine.CustodianState? ReadState(string path)
    {
        for (var attempt = 0; attempt < 10; attempt++)
        {
            try
            {
                var json = File.ReadAllText(path);
                return JsonSerializer.Deserialize<DiscordHostEngine.CustodianState>(json);
            }
            catch (IOException)
            {
                Thread.Sleep(100);
            }
            catch (JsonException)
            {
                Thread.Sleep(100);
            }
        }
        return null;
    }

    private const uint Synchronize = 0x0010_0000;

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern nint OpenProcess(uint access, [MarshalAs(UnmanagedType.Bool)] bool inherit, int pid);

    [DllImport("kernel32.dll")]
    private static extern uint WaitForSingleObject(nint handle, uint milliseconds);

    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool CloseHandle(nint handle);

    [DllImport("user32.dll", EntryPoint = "PeekMessageW")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool PeekMessageW(out GuestWindow.Msg message, nint hwnd, uint min, uint max, uint remove);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool TranslateMessage(in GuestWindow.Msg message);

    [DllImport("user32.dll", EntryPoint = "DispatchMessageW")]
    private static extern nint DispatchMessageW(in GuestWindow.Msg message);

    [DllImport("user32.dll")]
    private static extern uint MsgWaitForMultipleObjects(uint count, ref nint handles, [MarshalAs(UnmanagedType.Bool)] bool waitAll, uint milliseconds, uint mask);
}