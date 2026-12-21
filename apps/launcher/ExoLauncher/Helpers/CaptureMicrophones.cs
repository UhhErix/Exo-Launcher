using System.Runtime.InteropServices;
using static ExoLauncher.Helpers.CoreAudioInterop;

namespace ExoLauncher.Helpers;

internal static class CaptureMicrophones
{
    internal sealed record Device(string Id, string Name);

    internal static List<Device> List()
    {
        var result = new List<Device>();
        IMMDeviceEnumerator? enumerator = null;
        IMMDeviceCollection? collection = null;
        try
        {
            enumerator = (IMMDeviceEnumerator)new MMDeviceEnumeratorComObject();
            if (enumerator.EnumAudioEndpoints(EDataFlow.ECapture, DeviceStateActive, out collection) != 0 ||
                collection.GetCount(out var count) != 0)
                return result;
            for (var index = 0; index < count; index++)
            {
                if (collection.Item(index, out var device) != 0) continue;
                try
                {
                    if (device.GetId(out var id) == 0) result.Add(new Device(id, FriendlyName(device) ?? id));
                }
                finally { Marshal.ReleaseComObject(device); }
            }
        }
        catch (Exception ex) when (ex is COMException or InvalidCastException)
        {
            AppLog.Debug($"Capture: listing microphones failed (0x{ex.HResult:X8}).");
        }
        finally
        {
            if (collection is not null) Marshal.ReleaseComObject(collection);
            if (enumerator is not null) Marshal.ReleaseComObject(enumerator);
        }
        return result;
    }

    private static string? FriendlyName(IMMDevice device)
    {
        if (device.OpenPropertyStore(0, out var pointer) != 0 || pointer == 0) return null;
        IPropertyStore? store = null;
        try
        {
            store = (IPropertyStore)Marshal.GetObjectForIUnknown(pointer);
            var key = new PropertyKey { Format = new("a45c254e-df1c-4efd-8020-67d146a850e0"), Id = 14 };
            var value = new PropVariant();
            if (store.GetValue(ref key, ref value) != 0) return null;
            try { return value.Type == 31 ? Marshal.PtrToStringUni(value.Pointer) : null; }
            finally { PropVariantClear(ref value); }
        }
        finally
        {
            if (store is not null) Marshal.ReleaseComObject(store);
            Marshal.Release(pointer);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PropertyKey
    {
        public Guid Format;
        public int Id;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PropVariant
    {
        public ushort Type;
        public ushort Reserved1, Reserved2, Reserved3;
        public nint Pointer;
        public nint Extra;
    }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99")]
    private interface IPropertyStore
    {
        [PreserveSig] int GetCount(out int count);
        [PreserveSig] int GetAt(int index, out PropertyKey key);
        [PreserveSig] int GetValue(ref PropertyKey key, ref PropVariant value);
    }

    [DllImport("ole32.dll")]
    private static extern int PropVariantClear(ref PropVariant value);
}
