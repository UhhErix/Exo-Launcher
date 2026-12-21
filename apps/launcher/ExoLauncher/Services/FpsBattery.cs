using System.Runtime.InteropServices;
using System.Text;

namespace ExoLauncher.Services;

internal static class FpsBattery
{
    internal static (string Kind, int Percent)? Lowest()
    {
        const uint present = 0x100;
        if (CM_Get_Device_ID_List_Size(out var length, null, present) != 0 || length == 0) return null;
        var buffer = new char[length];
        if (CM_Get_Device_ID_List(null, buffer, length, present) != 0) return null;
        var ids = new string(buffer).Split('\0', StringSplitOptions.RemoveEmptyEntries);
        var batteries = new List<(Guid Container, int Percent)>();
        var disconnected = new HashSet<Guid>();
        foreach (var id in ids)
        {
            if (!id.StartsWith("BTH", StringComparison.OrdinalIgnoreCase) || CM_Locate_DevNode(out var node, id, 0) != 0
                || Raw(node, ContainerKey, 0x0D) is not { Length: 16 } bytes) continue;
            var container = new Guid(bytes);
            if (Raw(node, ConnectedKey, 0x11) is [0, ..]) disconnected.Add(container);
            if (Raw(node, BatteryKey, 0x03) is [var charge, ..] && charge <= 100) batteries.Add((container, charge));
        }
        batteries.RemoveAll(b => disconnected.Contains(b.Container));
        if (batteries.Count == 0) return null;
        var low = batteries.MinBy(b => b.Percent);
        foreach (var id in ids)
        {
            if (CM_Locate_DevNode(out var node, id, 0) != 0 || Raw(node, ContainerKey, 0x0D) is not { Length: 16 } bytes
                || new Guid(bytes) != low.Container) continue;
            var kind = Kind(String(node, ClassKey), String(node, ServiceKey), String(node, FriendlyKey) ?? String(node, DescKey));
            if (kind != "DEVICE") return (kind, low.Percent);
        }
        return ("DEVICE", low.Percent);
    }

    internal static string Kind(string? deviceClass, string? service, string? name)
    {
        var hints = $"{deviceClass} {service} {name}".ToLowerInvariant();
        if (hints.Contains("mouse") || hints.Contains("mouhid")) return "MOUSE";
        if (hints.Contains("keyboard") || hints.Contains("kbdhid")) return "KEYBOARD";
        if (hints.Contains("headset") || hints.Contains("headphone") || hints.Contains("audio") || hints.Contains("a2dp")) return "HEADSET";
        if (hints.Contains("controller") || hints.Contains("gamepad") || hints.Contains("xinput")) return "CONTROLLER";
        return "DEVICE";
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct DevPropKey(Guid format, uint id)
    {
        public Guid Format = format;
        public uint Id = id;
    }
    private static readonly Guid DeviceProps = new("a45c254e-df1c-4efd-8020-67d146a850e0");
    private static readonly DevPropKey DescKey = new(DeviceProps, 2), ServiceKey = new(DeviceProps, 6),
        ClassKey = new(DeviceProps, 9), FriendlyKey = new(DeviceProps, 14);
    private static readonly DevPropKey ContainerKey = new(new Guid("8c7ed206-3f8a-4827-b3ab-ae9e1faefc6c"), 2);
    private static readonly DevPropKey ConnectedKey = new(new Guid("83da6326-97a6-4088-9453-a1923f573b29"), 15);
    private static readonly DevPropKey BatteryKey = new(new Guid("104ea319-6ee2-4701-bd47-8ddbf425bbe5"), 2);

    private static byte[]? Raw(uint node, DevPropKey key, uint expected)
    {
        Span<byte> data = stackalloc byte[1024];
        var size = (uint)data.Length;
        return CM_Get_DevNode_Property(node, ref key, out var type, ref MemoryMarshal.GetReference(data), ref size, 0) == 0 && type == expected
            ? data[..(int)size].ToArray() : null;
    }

    private static string? String(uint node, DevPropKey key) =>
        Raw(node, key, 0x12) is { } data && Encoding.Unicode.GetString(data).TrimEnd('\0').Trim() is { Length: > 0 } text ? text : null;

    [DllImport("cfgmgr32.dll", CharSet = CharSet.Unicode, EntryPoint = "CM_Get_Device_ID_List_SizeW")]
    private static extern uint CM_Get_Device_ID_List_Size(out uint length, string? filter, uint flags);
    [DllImport("cfgmgr32.dll", CharSet = CharSet.Unicode, EntryPoint = "CM_Get_Device_ID_ListW")]
    private static extern uint CM_Get_Device_ID_List(string? filter, [Out] char[] buffer, uint length, uint flags);
    [DllImport("cfgmgr32.dll", CharSet = CharSet.Unicode, EntryPoint = "CM_Locate_DevNodeW")]
    private static extern uint CM_Locate_DevNode(out uint node, string id, uint flags);
    [DllImport("cfgmgr32.dll", EntryPoint = "CM_Get_DevNode_PropertyW")]
    private static extern uint CM_Get_DevNode_Property(uint node, ref DevPropKey key, out uint type, ref byte buffer, ref uint size, uint flags);
}
