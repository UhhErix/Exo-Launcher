using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Microsoft.Win32;

namespace ExoLauncher.Services;

internal static partial class PcHealth
{
    private static readonly Lazy<string?> Processor = new(ReadCpuName, LazyThreadSafetyMode.ExecutionAndPublication);

    internal static string? CpuName() => Processor.Value;

    private static string? ReadCpuName()
    {
        try
        {
            using var key = Registry.LocalMachine.OpenSubKey(@"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
            return (key?.GetValue("ProcessorNameString") as string)?.Trim();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException) { return null; }
    }

    internal static string? ChipsetVendor(string? cpu) =>
        cpu is null ? null
        : cpu.Contains("Ryzen", StringComparison.OrdinalIgnoreCase) ? "amd"
        : cpu.Contains("Intel", StringComparison.OrdinalIgnoreCase) ? "intel"
        : null;

    internal static bool ChipsetBehind(string? installed, string? latest) => VersionNumber.Behind(installed, latest);

    internal static string? LatestChipset(string html) =>
        ChipsetLink().Matches(html).Select(match => match.Groups[1].Value).Where(version => VersionNumber.Parse(version) is not null).Max(VersionNumber.Order);

    internal sealed class NativePower
    {
        public bool Battery() => GetSystemPowerStatus(out var status) && (status.AcLineStatus == 0 || status.SystemStatusFlag == 1);

        internal static bool HasBattery() => GetSystemPowerStatus(out var status) && status.BatteryFlag is not (128 or 255);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct SystemPowerStatus
    {
        public byte AcLineStatus, BatteryFlag, BatteryLifePercent, SystemStatusFlag;
        public uint BatteryLifeTime, BatteryFullLifeTime;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetSystemPowerStatus(out SystemPowerStatus status);

    [GeneratedRegex(@"amd_chipset_software_(\d+\.\d+\.\d+\.\d+)\.exe", RegexOptions.IgnoreCase)]
    private static partial Regex ChipsetLink();
}
