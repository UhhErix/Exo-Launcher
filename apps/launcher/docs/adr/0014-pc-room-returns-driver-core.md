# ADR-0014: The PC room returns, driver-first

## Status

Accepted - 2026-12-07. Reverses the "retired, not to be revived" decision that removed the PC room, the Apps cleaner, the shader board and every tuning path (CONTEXT.md, 4.2.0 changelog).

## Context

4.2.0 removed the PC room whole: Auto Tune, Autopilot, Exo AI, Windows and network tweaks, GPU and BIOS tuning, frame generation mods, HDR switching, shader compiling, the FPS counter, the start-up guard and the app cleaner. The owner reversed that decision on 2026-12-07: the useful half of the room goes back, the risky half stays gone.

## Decision

1. **Scope of the room.** Graphics drivers for NVIDIA, AMD and Intel, and the CPU chipset driver, installed debloated (only the components the user keeps), behind a System Restore point, with a rollback to the previous installer Exo kept; an optimised GPU profile; a control-panel replacement; a simple upscaler-DLL swapper; an app and junk cleaner. The shader board, Windows/network tweaks and Auto Tune's tuning engine do not return.
2. **Not returning, ever.** Auto Tune, Autopilot, Exo AI, undervolting, fan control, BIOS update, the mouse, controller, EQ and HDR rooms. CONTEXT.md's Avoid list keeps them out.
3. **Step 1 is host-only.** This ADR covers the first step: `NvidiaDriverService`, `GpuDriverUpdate` (+ its page readers), `ChipsetUpdate`, `DriverComponents`, `DriverRestore`, `RestorePoint`, `DriverAdvisories`, `DriverInstallSignal`, `DriverIdentity`, `GraphicsService`, `PcAbout` and `PcHealth`, behind `pc.*` host methods and `pc.driverStep` events. No native room yet; the UI lands in a later step.
4. **What stays cut.** The Windows-Update and SSD driver catalogue with its BIOS update awareness (out of scope: Exo never updates a BIOS or a disk firmware), Driver Keep and its DRS profile watch (the profile is a later step), the NVIDIA App/Control Panel removal, interrupt-mode chaining, endpoint audio reads, HDR and NVML, and the shader and display restore passes. Each came back only if the driver core needed it, and none of them did.
5. **Safety bar.** Nothing is downloaded or checked until the room is opened or Check is pressed; signatures are verified before anything runs; a restore point that could not be made is said plainly and never pretended; the previous verified installer is kept for one version so `pc.driver.rollback` is real, and DDU-style driver-store wipe stays out.

## Consequences

- The agent docs, CONTEXT.md and ARCHITECTURE.md list the PC room again, scoped to drivers.
- `NetworkDestinations` and PRIVACY.md gain the vendor driver hosts and Exo's advisories feed.
- The 4.2.0 changelog line that said the PC tuning is gone stays true for tuning; this ADR amends the room's existence, not that line.
