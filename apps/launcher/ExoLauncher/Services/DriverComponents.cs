namespace ExoLauncher.Services;

internal sealed record DriverComponent(string Key, string Name, string? Path, bool Keep, string Lose, bool Changeable);

internal static class DriverComponents
{
    internal const string Telemetry = "telemetry";
    internal const string App = "app";

    internal static IReadOnlyList<DriverComponent> ForThisPc(bool laptop, bool displayAudio) =>
    [
        new("display", "Display driver", "Display.Driver", true, "There is no graphics driver to install.", false),
        new("installer", "Installer core", "NVI2", true, "NVIDIA's setup cannot install or uninstall anything.", false),
        new("licence", "Licence and privacy pages", "NvApp/Unified_EULA", true, "NVIDIA's setup refuses to run without them.", false),
        new("hdAudio", "HDMI and DisplayPort audio", displayAudio ? "HDAudio" : null, displayAudio,
            displayAudio ? "No sound over HDMI or DisplayPort." : "Nothing: this PC has no NVIDIA audio endpoint in use.", false),
        new("platform", "Platform controllers (Dynamic Boost)", laptop ? "NVPCF" : null, laptop,
            laptop ? "Dynamic Boost and battery boost stop, so games run slower on battery." : "Nothing: this is not a laptop.", false),
        new("physx", "PhysX", null, false, "Older PhysX titles fall back to software, and some will not start.", true),
        new(App, "NVIDIA App and its container", null, false, "No NVIDIA App, overlay, recording, RTX HDR screen or per-game optimiser.", true),
        new(Telemetry, "Telemetry", null, false, "Nothing you can see; the driver sends no usage data.", true),
        new("shadowPlay", "ShadowPlay, Ansel and Broadcast audio", null, false, "No video capture, photo mode or stream audio filters.", true),
        new("usbC", "USB-C and VirtualLink", null, false, "A Turing-era card's USB-C port stays dead.", true),
        new("legacy", "Stereo 3D, NView and RTX Desktop Manager", null, false, "Legacy display features only.", true),
    ];

    internal static IReadOnlyList<string> UnpackPaths(IReadOnlyList<DriverComponent> components)
    {
        var paths = new List<string> { "setup.exe", "setup.cfg", "EULA.txt", "ListDevices.txt" };
        foreach (var component in components)
        {
            if (!component.Keep || component.Path is not { Length: > 0 } path) continue;
            if (!paths.Contains(path, StringComparer.OrdinalIgnoreCase)) paths.Add(path);
        }
        paths.Add("NvApp/PrivacyPolicy");
        paths.Add("NvApp/FunctionalConsent_*");
        return paths;
    }

    internal static IReadOnlyList<string> Kept(IReadOnlyList<DriverComponent> components) =>
        [.. components.Where(component => component.Keep && component.Path is { Length: > 0 }).Select(component => component.Path!)];
}
