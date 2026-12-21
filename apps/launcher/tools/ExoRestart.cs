using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;

public static class ExoRestart
{
    public static void RequestExit(string directory)
    {
        var exe = Path.GetFullPath(Path.Combine(directory, "exo-ui.exe"));
        using var current = Process.GetCurrentProcess();
        foreach (var ui in Process.GetProcessesByName("exo-ui"))
        {
            using (ui)
            {
                try
                {
                    if (ui.SessionId != current.SessionId ||
                        ui.MainModule?.FileName is not string path ||
                        !string.Equals(Path.GetFullPath(path), exe, StringComparison.OrdinalIgnoreCase))
                        continue;
                    RequestExit(ui);
                }
                catch (Exception e) when ((e is InvalidOperationException || e is Win32Exception) && ui.HasExited)
                {
                    continue;
                }
            }
        }
    }

    private const uint MainWindow = 1, OtherWindow = 2;

    private static void RequestExit(Process ui)
    {
        long created = ui.StartTime.ToFileTimeUtc();
        var target = new Identity
        {
            Id = ui.Id,
            Start = new FILETIME { dwLowDateTime = (int)created, dwHighDateTime = (int)(created >> 32) }
        };

        Check(RmStartSession(out var session, 0, new StringBuilder(33)));
        try
        {
            Check(RmRegisterResources(session, 0, IntPtr.Zero, 1, new[] { target }, 0, IntPtr.Zero));
            var list = new Application[1];
            uint count = 1, reboot = 0;
            Check(RmGetList(session, out _, ref count, list, ref reboot));
            if (ui.HasExited) return;
            var app = list[0];
            if (count != 1 || reboot != 0 || app.Session != ui.SessionId || (app.Type != MainWindow && app.Type != OtherWindow) ||
                app.Process.Id != target.Id || !app.Process.Start.Equals(target.Start))
                throw new InvalidOperationException("Restart Manager did not identify only the expected Exo window.");

            Check(RmShutdown(session, 0, IntPtr.Zero));
        }
        finally { RmEndSession(session); }
    }

    private static void Check(int result)
    {
        if (result != 0) throw new Win32Exception(result);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Identity
    {
        public int Id;
        public FILETIME Start;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct Application
    {
        public Identity Process;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Name;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string Service;
        public uint Type, State, Session;
        [MarshalAs(UnmanagedType.Bool)] public bool Restartable;
    }

    [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)]
    private static extern int RmStartSession(out uint session, uint flags, StringBuilder key);
    [DllImport("rstrtmgr.dll")]
    private static extern int RmRegisterResources(uint session, uint files, IntPtr paths, uint count,
        Identity[] apps, uint services, IntPtr names);
    [DllImport("rstrtmgr.dll")]
    private static extern int RmGetList(uint session, out uint needed, ref uint count, [In, Out] Application[] apps, ref uint reboot);
    [DllImport("rstrtmgr.dll")]
    private static extern int RmShutdown(uint session, uint flags, IntPtr callback);
    [DllImport("rstrtmgr.dll")]
    private static extern int RmEndSession(uint session);
}
