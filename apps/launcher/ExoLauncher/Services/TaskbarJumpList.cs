using System.Runtime.InteropServices;

namespace ExoLauncher.Services;

internal static class TaskbarJumpList
{
    internal static void StartRegistration()
    {
        if (HostMode.IsDisposable || PackagedSmoke.Enabled || Environment.ProcessPath is not { } exe)
            return;
        var thread = new Thread(() => UiGuard.Run(() => Register(exe))) { IsBackground = true, Name = "exo-jump-list" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }

    private static void Register(string exe)
    {
        ICustomDestinationList? list = null;
        IObjectArray? tasks = null;
        var building = false;
        try
        {
            list = (ICustomDestinationList)new DestinationList();
            list.SetAppID(Program.AppUserModelId);
            list.BeginList(out _, typeof(IObjectArray).GUID, out var removed);
            building = true;
            if (removed != 0) Marshal.Release(removed);
            tasks = BuildTasks(exe);
            list.AddUserTasks(tasks);
            list.CommitList();
            building = false;
        }
        catch (Exception ex) when (ex is COMException or InvalidCastException or UnauthorizedAccessException)
        {
            AppLog.Debug($"Taskbar: could not register the jump list (0x{ex.HResult:X8}).");
        }
        finally
        {
            if (building) _ = list?.AbortList();
            if (tasks is not null) Marshal.ReleaseComObject(tasks);
            if (list is not null) Marshal.ReleaseComObject(list);
        }
    }

    internal static IObjectArray BuildTasks(string exe)
    {
        var directory = Path.GetDirectoryName(exe) ?? AppContext.BaseDirectory;
        var icon = Path.Combine(directory, "Assets", "ExoLauncher.ico");
        var link = ShellLinkFile.Create(new(exe, ExoLinks.DiscordArgument, directory,
            File.Exists(icon) ? icon : exe, 0, "Open Discord in Exo"));
        try
        {
            var properties = (IPropertyStore)link;
            var title = new PropVariant { Type = 31, Pointer = Marshal.StringToCoTaskMemUni("Discord") };
            try { properties.SetValue(TitleKey, title); }
            finally { Marshal.FreeCoTaskMem(title.Pointer); }
            properties.Commit();
            var collection = (IObjectCollection)new EnumerableObjectCollection();
            try
            {
                collection.AddObject(link);
                return (IObjectArray)collection;
            }
            catch
            {
                Marshal.ReleaseComObject(collection);
                throw;
            }
        }
        finally { Marshal.ReleaseComObject(link); }
    }

    internal static readonly PropertyKey TitleKey = new() { Format = new("f29f85e0-4ff9-1068-ab91-08002b27b3d9"), Id = 2 };

    [StructLayout(LayoutKind.Sequential)]
    internal struct PropertyKey
    {
        public Guid Format;
        public uint Id;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct PropVariant
    {
        public ushort Type;
        public ushort Reserved1, Reserved2, Reserved3;
        public nint Pointer;
        public nint Extra;
    }

    [ComImport, Guid("77f10cf0-3db5-4966-b520-b7c54fd35ed6")]
    private class DestinationList { }

    [ComImport, Guid("2d3468c1-36a7-43b6-ac24-d3f02fd9607a")]
    private class EnumerableObjectCollection { }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("6332debf-87b5-4670-90c0-5e57b408a49e")]
    private interface ICustomDestinationList
    {
        void SetAppID([MarshalAs(UnmanagedType.LPWStr)] string id);
        void BeginList(out uint minSlots, in Guid iid, out nint removed);
        void AppendCategory([MarshalAs(UnmanagedType.LPWStr)] string category, IObjectArray items);
        void AppendKnownCategory(int category);
        void AddUserTasks(IObjectArray tasks);
        void CommitList();
        void GetRemovedDestinations(in Guid iid, out nint removed);
        void DeleteList([MarshalAs(UnmanagedType.LPWStr)] string id);
        [PreserveSig] int AbortList();
    }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("92ca9dcd-5622-4bba-a805-5e9f541bd8c9")]
    internal interface IObjectArray
    {
        void GetCount(out uint count);
        void GetAt(uint index, in Guid iid, [MarshalAs(UnmanagedType.Interface)] out object item);
    }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("5632b1a4-e38a-400a-928a-d4cd63230295")]
    private interface IObjectCollection
    {
        void GetCount(out uint count);
        void GetAt(uint index, in Guid iid, [MarshalAs(UnmanagedType.Interface)] out object item);
        void AddObject([MarshalAs(UnmanagedType.IUnknown)] object item);
    }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99")]
    internal interface IPropertyStore
    {
        void GetCount(out uint count);
        void GetAt(uint index, out PropertyKey key);
        void GetValue(in PropertyKey key, out PropVariant value);
        void SetValue(in PropertyKey key, in PropVariant value);
        void Commit();
    }
}
