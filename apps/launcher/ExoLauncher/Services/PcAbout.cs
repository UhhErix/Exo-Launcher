using System.Globalization;
using Microsoft.Win32;

namespace ExoLauncher.Services;

internal static class PcAbout
{
    internal sealed record Hardware(string? Gpu, string? Vendor, string? Driver, string? DriverDate, string? Cpu, string? Board, string? Windows, string? WindowsBuild);

    internal const string DisplayClassKey = @"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

    internal static Hardware Read() => Read(DisplayClassKey, ReadText);

    internal static Hardware Read(string displayClassKey, Func<string, string, string?> read)
    {
        string? gpu = null, vendor = null, driver = null, driverDate = null;
        foreach (var row in Adapters(displayClassKey, read))
        {
            gpu ??= row.Desc;
            vendor ??= GraphicsService.Maker(row.Desc ?? "");
            driver ??= row.Desc is null ? null : Version(row.Desc, row.Version);
            driverDate ??= Date(row.Date);
        }
        var (name, build) = WindowsVersion(read);
        return new(gpu, vendor, driver, driverDate, PcHealth.CpuName(), Board(read), name, build);
    }

    internal sealed record Adapter(string? Desc, string? Version, string? Date);

    internal static IReadOnlyList<Adapter> Adapters(string displayClassKey, Func<string, string, string?> read)
    {
        var adapters = new List<Adapter>();
        foreach (var index in new[] { "0000", "0001", "0002", "0003", "0004", "0005", "0006", "0007" })
        {
            var desc = read(displayClassKey + "\\" + index, "DriverDesc");
            if (desc is null) continue;
            adapters.Add(new(desc, read(displayClassKey + "\\" + index, "DriverVersion"), read(displayClassKey + "\\" + index, "DriverDate")));
        }
        return adapters;
    }

    internal static string? Version(string desc, string? windows)
    {
        if (windows is null) return null;
        return desc.Contains("NVIDIA", StringComparison.OrdinalIgnoreCase)
            ? NvidiaDriverService.FromWindowsVersion(windows) ?? windows
            : windows;
    }

    internal static string? Date(string? windows)
    {
        if (windows is null || !DateTime.TryParseExact(windows, "M-d-yyyy", CultureInfo.InvariantCulture, DateTimeStyles.None, out var day)) return null;
        return day.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
    }

    internal static (string? Name, string? Build) WindowsVersion(Func<string, string, string?> read)
    {
        const string key = @"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        var name = read(key, "ProductName");
        var display = read(key, "DisplayVersion");
        var build = read(key, "CurrentBuild");
        var ubr = read(key, "UBR");
        if (name is null) return (null, null);
        var version = string.IsNullOrEmpty(display) ? name : name + " " + display;
        var number = build is null ? null : ubr is null ? build : build + "." + ubr;
        return (version, number);
    }

    internal static string? Board(Func<string, string, string?> read)
    {
        const string key = @"HARDWARE\DESCRIPTION\System\BIOS";
        var maker = read(key, "BaseBoardManufacturer");
        var product = read(key, "BaseBoardProduct");
        return (maker, product) switch
        {
            (null, null) => null,
            (null, var only) => only,
            (var only, null) => only,
            var (a, b) => a + " " + b,
        };
    }

    private static string? ReadText(string key, string name)
    {
        try
        {
            using var opened = Registry.LocalMachine.OpenSubKey(key);
            return opened?.GetValue(name) as string;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException)
        {
            return null;
        }
    }
}
