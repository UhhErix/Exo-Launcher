using System.Text.Json;
using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private int _pcArmed;
    private Action<DriverInstallSignal.Step>? _driverStep;
    private Action<ChipsetStep>? _chipsetStep;

    internal static string GpuVendor()
    {
        var vendors = GraphicsService.Vendors(GpuCapability.Adapters());
        return vendors.FirstOrDefault(vendor => vendor is "nvidia") ?? vendors.FirstOrDefault() ?? "";
    }

    private static string? GpuCard(string vendor) =>
        vendor == "nvidia" ? NvidiaDriverService.Card() : GpuDriverUpdate.Card(vendor);

    internal static string? GpuInstalled(string vendor, string? card) =>
        vendor == "nvidia" ? NvidiaDriverService.Installed() : card is null ? null : GpuDriverUpdate.Installed(vendor, card);

    private void ArmPc()
    {
        if (Interlocked.Exchange(ref _pcArmed, 1) != 0) return;
        _driverStep = step => PostEvent("pc.driverStep", new { kind = "gpu", phase = step.Phase, version = step.Version, message = step.Message });
        DriverInstallSignal.Changed += _driverStep;
        _chipsetStep = step => PostEvent("pc.driverStep", new { kind = "chipset", phase = step.Phase, version = step.Version, message = step.Message });
        ChipsetInstallSignal.Changed += _chipsetStep;
    }

    private static object ComponentRow(DriverComponent component) => new
    {
        key = component.Key,
        name = component.Name,
        keep = component.Keep,
        lose = component.Lose,
        change = component.Changeable,
    };

    private object GpuState(string vendor, string? card, NvidiaDriverService.Latest? latest)
    {
        var components = DriverComponents.ForThisPc(card?.Contains("Laptop", StringComparison.OrdinalIgnoreCase) == true,
            NvidiaDriverService.DisplayAudio());
        return new
        {
            vendor,
            card,
            installed = GpuInstalled(vendor, card),
            latest = latest is null ? null : new { version = latest.Version, kind = latest.Kind, url = latest.Url, size = latest.Size, released = latest.Released },
            busy = vendor == "nvidia" ? NvidiaDriverService.Blocked() : GpuDriverUpdate.Busy(),
            updating = vendor != "nvidia" ? GpuDriverUpdate.Updating : DriverInstallSignal.Installing ? "yes" : null,
            canRollBack = vendor == "nvidia"
                ? DriverRestore.Previous(NvidiaDriverService.Root, NvidiaDriverService.Installed()) is not null
                : card is not null && GpuDriverUpdate.CanRollBack(vendor, card),
            components = vendor == "nvidia" ? components.Select(ComponentRow).ToList() : null,
        };
    }

    private object ChipsetState(string vendor, string? installed, ChipsetUpdate.Package? latest)
    {
        var update = ChipsetUpdate.For(PcHealth.CpuName());
        var status = update?.Current(latest?.Version, ChipsetUpdate.BootedAt());
        return new
        {
            vendor,
            installed,
            latest = latest?.Version,
            phase = status?.Phase.ToString().ToLowerInvariant(),
            reason = status?.Reason,
            busy = update?.Busy(),
        };
    }

    private async Task<object> PcDriversAsync(JsonElement p, bool hasParams, CancellationToken ct, bool forceCheck = false)
    {
        ArmPc();
        var check = forceCheck || ReadBool(p, hasParams, "check") == true;
        var branch = ReadString(p, hasParams, "branch") ?? "game";
        var vendor = GpuVendor();
        var card = GpuCard(vendor);
        NvidiaDriverService.Latest? latest = null;
        string? message = null;
        if (check && card is not null)
        {
            latest = vendor == "nvidia"
                ? await NvidiaDriverService.LatestAsync(branch, ct).ConfigureAwait(true)
                : ToNvidia(await GpuDriverUpdate.LatestAsync(vendor, ct).ConfigureAwait(true));
        }
        var chipset = ChipsetUpdate.ThisPc;
        var chipsetLatest = check && chipset is not null ? await chipset.LatestAsync().ConfigureAwait(true) : null;
        return new
        {
            ok = message is null,
            message,
            gpu = card is null ? null : GpuState(vendor, card, latest),
            chipset = chipset is null ? null : ChipsetState(chipset.Vendor, chipset.Installed(), chipsetLatest),
            checkedNow = check,
        };
    }

    private static NvidiaDriverService.Latest? ToNvidia(GpuDriverUpdate.Latest? latest) =>
        latest is null ? null : new NvidiaDriverService.Latest(latest.Version, latest.Url, latest.Size, latest.Released, latest.Kind);

    private async Task<object> PcDriverInstallAsync(JsonElement p, bool hasParams, CancellationToken ct)
    {
        if (HostMode.IsDisposable) return new { ok = false, message = HostMode.Refusal };
        ArmPc();
        var branch = ReadString(p, hasParams, "branch") ?? "game";
        var vendor = GpuVendor();
        var card = GpuCard(vendor);
        if (card is null) return new { ok = false, message = "Exo can't find the graphics card." };
        if (vendor == "nvidia")
        {
            if (await NvidiaDriverService.LatestAsync(branch, ct).ConfigureAwait(true) is not { } latest) return new { ok = false, message = "NVIDIA's page names no driver for this card." };
            var started = NvidiaDriverService.Start(latest);
            return new { ok = started is null, message = started, version = latest.Version };
        }
        if (await GpuDriverUpdate.LatestAsync(vendor, ct).ConfigureAwait(true) is not { } found) return new { ok = false, message = $"{GpuDriverUpdate.Maker(vendor)}'s pages name no driver for this card." };
        var refused = GpuDriverUpdate.Start(found);
        return new { ok = refused is null, message = refused, version = found.Version };
    }

    private object PcDriverRollback()
    {
        if (HostMode.IsDisposable) return new { ok = false, message = HostMode.Refusal };
        ArmPc();
        var vendor = GpuVendor();
        if (vendor == "nvidia")
        {
            var nvidia = NvidiaDriverService.Rollback();
            return new { ok = nvidia is null, message = nvidia };
        }
        var card = GpuCard(vendor);
        if (card is null) return new { ok = false, message = "Exo can't find the graphics card." };
        var message = GpuDriverUpdate.Rollback(vendor);
        return new { ok = message is null, message };
    }

    private async Task<object> PcChipsetCheckAsync(CancellationToken ct)
    {
        var chipset = ChipsetUpdate.ThisPc;
        if (chipset is null) return new { ok = false, message = "Exo has no chipset package for this processor." };
        var latest = await chipset.LatestAsync().ConfigureAwait(true);
        return new { ok = true, chipset = ChipsetState(chipset.Vendor, chipset.Installed(), latest) };
    }

    private async Task<object> PcChipsetInstallAsync(CancellationToken ct)
    {
        if (HostMode.IsDisposable) return new { ok = false, message = HostMode.Refusal };
        var chipset = ChipsetUpdate.ThisPc;
        if (chipset is null) return new { ok = false, message = "Exo has no chipset package for this processor." };
        var latest = await chipset.LatestAsync().ConfigureAwait(true);
        if (latest is null) return new { ok = false, message = $"{chipset.Maker}'s page names no chipset package." };
        var refused = chipset.Start(chipset.Installed(), latest);
        return new { ok = refused is null, message = refused, version = latest.Version };
    }

    private static object AboutRow(PcAbout.Hardware about) => new
    {
        gpu = about.Gpu,
        vendor = about.Vendor,
        driver = about.Driver,
        driverDate = about.DriverDate,
        cpu = about.Cpu,
        board = about.Board,
        windows = about.Windows,
        windowsBuild = about.WindowsBuild,
    };

    private object PcAboutState()
    {
        var about = PcAbout.Read();
        return new { ok = true, about = AboutRow(about) };
    }
}
