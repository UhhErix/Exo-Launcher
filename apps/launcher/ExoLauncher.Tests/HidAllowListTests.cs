using System.Text.RegularExpressions;
using ExoLauncher.Services.Hid;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways the HID listing can reach devices Exo Mouse has no driver for: a vendor outside the drivers' list (a keyboard,
/// a printer, a security key) listed or opened because the page asked for every vendor; a FIDO collection (usage page
/// 0xF1D0) listed under a driver's vendor.
/// </summary>
public sealed class HidAllowListTests
{
    [Theory]
    [InlineData(0x373B, 0x0001)] // ATK receiver, a driver's vendor
    [InlineData(0x1532, 0x0001)] // Razer
    [InlineData(0x046D, 0x000C)] // Logitech, a generic page
    public void ADriverVendorsCollectionIsAllowed(int vendor, int page) =>
        Assert.True(HidService.Allowed(vendor, page));

    [Theory]
    [InlineData(0x0000)]
    [InlineData(0x1234)]  // not a driver's vendor
    [InlineData(0x1050)]  // a security-key maker, not a mouse driver's vendor
    public void AVendorOutsideTheDriversIsNotAllowed(int vendor) =>
        Assert.False(HidService.Allowed(vendor, 0x0001));

    [Fact]
    public void AFidoCollectionIsNeverAllowedEvenUnderADriverVendor() =>
        Assert.False(HidService.Allowed(0x1532, HidService.FidoUsagePage));

    [Fact]
    public void TheListIsNotEmpty() =>
        Assert.Contains(0x373B, HidService.DriverVendors);

    [Fact]
    public void EveryVendorABundledDriverLoadsIsInBothLists()
    {
        var drivers = File.ReadAllText(Repo.PathOf("mouse", "vendor", "openmouse-protocol", "src", "drivers", "registry-lazy.ts"));
        var required = Regex.Matches(drivers, @"slot\(\d+,\s*\[([^\]]*)\]")
            .SelectMany(match => Regex.Matches(match.Groups[1].Value, @"0x([0-9a-fA-F]+)"))
            .Select(match => Convert.ToInt32(match.Groups[1].Value, 16))
            .ToHashSet();

        var pageSource = File.ReadAllText(Repo.PathOf("mouse", "src", "exo-hid.ts"));
        var declaration = pageSource.IndexOf("DRIVER_VENDOR_IDS: number[] =", StringComparison.Ordinal);
        var open = pageSource.IndexOf('[', pageSource.IndexOf('=', declaration));
        var page = Regex.Matches(pageSource[(open + 1)..pageSource.IndexOf(']', open + 1)], @"0x([0-9a-fA-F]+)")
            .Select(match => Convert.ToInt32(match.Groups[1].Value, 16))
            .ToHashSet();

        Assert.NotEmpty(required);
        Assert.All(required, vendor => Assert.True(HidService.DriverVendors.Contains(vendor), $"HidService.DriverVendors is missing 0x{vendor:X4}"));
        Assert.All(required, vendor => Assert.True(page.Contains(vendor), $"mouse/src/exo-hid.ts is missing 0x{vendor:X4}"));
        Assert.Equal(HidService.DriverVendors.Order().ToArray(), page.Order().ToArray());
        Assert.All(new[] { 0x22D4, 0x248A, 0x2717, 0x30FA, 0x320F }, vendor =>
        {
            Assert.Contains(vendor, HidService.DriverVendors);
            Assert.Contains(vendor, page);
        });
    }
}
