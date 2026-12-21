using System.Runtime.InteropServices;

namespace ExoLauncher.Helpers;

/// <summary>
/// Sends items to the Recycle Bin after the caller checks <see cref="DeletionGate"/>.
/// </summary>
internal static class DeletionNative
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct ShFileOp
    {
        public IntPtr Hwnd;
        public uint Func;
        public string From;
        public string? To;
        public ushort Flags;
        public int AnyAborted;
        public IntPtr NameMappings;
        public string? ProgressTitle;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern int SHFileOperationW(ref ShFileOp operation);

    /// <summary>
    /// Sends a file or folder to the Recycle Bin, quietly, on an STA thread. False when the gate refuses it or Windows keeps it.
    /// For cleanup, keep the Windows warning if the file would bypass the Recycle Bin.
    /// </summary>
    internal static bool SendToRecycleBin(string path, bool clean = false, bool allowAppBrowserFiles = false)
    {
        if (DeletionGate.Refusal(path, clean, owners: null, DeletionGate.Live, allowAppBrowserFiles) is not null) return false;
        var done = false;
        var thread = new Thread(() => BackgroundGuard.Run(() =>
        {
            const uint FoDelete = 3;
            const ushort FofAllowUndo = 0x40, FofNoConfirmation = 0x10, FofNoErrorUi = 0x400, FofSilent = 0x4;
            const ushort FofWantNukeWarning = 0x4000;
            var op = new ShFileOp { Func = FoDelete, From = path + "\0\0", Flags = FofAllowUndo | FofNoConfirmation | FofNoErrorUi | FofSilent };
            if (clean) op.Flags |= FofWantNukeWarning;
            done = SHFileOperationW(ref op) == 0 && op.AnyAborted == 0;
        }));
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        thread.Join();
        return done && !File.Exists(path) && !Directory.Exists(path);
    }
}
