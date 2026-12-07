using System.Runtime.InteropServices;

namespace ExoLauncher.Helpers;

internal static unsafe class Nvapi
{
    private const int Ok = 0;

    [DllImport("nvapi64.dll", EntryPoint = "nvapi_QueryInterface", CallingConvention = CallingConvention.Cdecl)]
    private static extern nint QueryInterface(uint id);

    internal static readonly Lock Gate = new();

    private static bool? _available;

    internal static bool Available
    {
        get
        {
            lock (Gate)
            {
                if (_available is { } known) return known;
                try
                {
                    var init = (delegate* unmanaged[Cdecl]<int>)QueryInterface(0x0150E828);
                    _available = init is not null && init() == Ok;
                }
                catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException)
                {
                    _available = false;
                }
                return _available.Value;
            }
        }
    }

    internal static bool Reinitialize()
    {
        bool available;
        lock (Gate)
        {
            try
            {
                var unload = (delegate* unmanaged[Cdecl]<int>)QueryInterface(0xD22BDD7E);
                if (unload is not null) unload();
                var init = (delegate* unmanaged[Cdecl]<int>)QueryInterface(0x0150E828);
                _available = init is not null && init() == Ok;
            }
            catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException)
            {
                _available = false;
            }
            available = _available.Value;
        }
        AppLog.Info($"NVIDIA: NvAPI loaded again for the new driver; available={available}.");
        return available;
    }

    internal static uint? DriverVersion()
    {
        if (!Available) return null;
        lock (Gate)
        {
            try
            {
                var call = (delegate* unmanaged[Cdecl]<nint, nint, int>)QueryInterface(0x2926AAAD);
                if (call is null) return null;
                uint version = 0;
                var branch = stackalloc byte[64];
                return call((nint)(&version), (nint)branch) == Ok ? version : null;
            }
            catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException)
            {
                return null;
            }
        }
    }
}
