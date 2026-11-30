# System tuning (Best settings › System)

`Services/SystemTuning.cs` decides, `SystemTuning.Native.cs` reads Windows and runs the one elevated step,
`WebHostBridge.SystemTuning.cs` is `system.tuning`, and `ui/src/components/gpu/SystemGroup.tsx` draws the group under
Network in the Best settings menu. It is built like the Network group (`NetworkBest`): one switch per item, an exact record of
what was there (`exo-system-tuning.json`), detection read from Windows without administrator rights, and Off that puts back
exactly the recorded value and keeps the item out of Use best settings until its switch is on again.

The bar for an item: a documented Windows behaviour or a measured result, a value Exo can read back, and a way back. What is
already done elsewhere in Exo is not done twice (see the last table).

## How a press runs

1. The items still to set are read (`Read`). Use best settings (`ApplyAsync`) takes only the Best settings items the player
   keeps on; an opt-in item is set only by its own switch. Auto tune's System stage (`system.tuning` action `playbook`,
   `ApplyAutoAsync`) differs in two ways. It takes every shown, unblocked item that is not on, except `integrity`, `vrr` and
   `mouseAccel`, and it takes the opt-in items `services` and `memCompression` without their own switch: `services` on any
   RAM size whenever a service in `Trimmed` is Automatic, `memCompression` only on 32 GB or more (below that its row is not
   shown). `mpoOff`, `gpuPstate` and `cpuMitigations` are never taken. Like Use best settings, it never applies an item
   the player turned off (the item is in Off, `memCompression` included once the player has turned it off) and never takes
   a key out of Off: only a switch turned on does that. Each key also goes through `TuningPolicy`: a refused item or a
   V-gated one (an installed anti-cheat that needs it) is dropped from the list before anything runs. And the step adds
   `ipconfig /flushdns` and a standby-list purge. The native Exo AI stage reports one line for the whole step ("Windows,
   interrupts, network, game priority and overlays tuned"); it does not name the items, so `services` and `memCompression`
   are shown only on their own rows in Best settings afterwards.
2. Each item's current value is recorded, and the record saved, before anything changes.
3. One elevated step (`ReplacedApps.RemoveAsAdminAsync`: one Windows prompt however many lines): a System Restore point
   first (`RestorePoint.Step`, "Exo Launcher: before system settings", `MODIFY_SETTINGS`; a point Exo made in the last day
   stands for it, as Windows keeps one a day), then fixed `reg.exe`, `sc.exe` and `bcdedit.exe` lines. A PC with System
   Restore off still gets the change and is told there is no point: each item's own record is the way back.
4. Everything is read back. A value Windows didn't take keeps no record, so Off never "puts back" a change that never
   happened. A declined prompt puts the record back as it was.
5. Items that need a restart say "Restart to finish" (or "Goes back to how it was after a restart") until Windows next
   starts; the group says "Restart Windows to finish". Exo never restarts the PC.

Every key and value written is a constant in `SystemTuning.cs` (the allowlist). Services are the 17 names in `Trimmed`,
listed below; a record naming anything else is refused (`Revert` returns null). Page file lines written back must match `SafeText`.

The services `Trimmed` covers: MapsBroker (Downloaded Maps Manager), PcaSvc (Program Compatibility Assistant Service),
DiagTrack (Connected User Experiences and Telemetry), dmwappushservice (WAP Push Message Routing), WerSvc (Windows Error
Reporting), RemoteRegistry (Remote Registry), RetailDemo (Retail Demo), Fax (Fax), Wisvc (Windows Insider Service),
WMPNetworkSvc (Windows Media Player Network Sharing), diagnosticshub.standardcollector.service (Diagnostics Hub Standard
Collector), WdiServiceHost (Diagnostic Service Host), WdiSystemHost (Diagnostic System Host), SysMain (SysMain (Superfetch)),
WSearch (Windows Search Indexer), DPS (Diagnostic Policy Service), DusmSvc (Data Usage). Every one currently Automatic is
set to Manual; ones already Manual or Disabled are left alone. Off puts back the recorded Automatic or delayed Automatic
start type. No game or anti-cheat service is in the list.

## Latency check

The group's last row, read-only: `ExoLauncher.exe --latency-check <answer file>` runs elevated by the press (Windows asks
once) and records ten seconds of the kernel's DPC and interrupt events in a system logger session of its own name ("Exo
Latency Check", `EVENT_TRACE_SYSTEM_LOGGER_MODE`, so it never takes the NT Kernel Logger from LatencyMon or xperf).
`Helpers/LatencyTrace.cs` reads PerfInfo's DPC (66, 68, 69) and ISR (67, 50) events: a routine's run is the event's raw QPC
time minus its `InitialTime`, as LatencyMon and xperf compute it, and its routine address names the driver
(`EnumDeviceDrivers`, real bases only for an administrator). The answer is the longest DPC and ISR with their drivers'
file names and the five drivers with the longest runs, kept beside the check before (`exo-system-tuning.json`'s `Latency`),
and said against LatencyMon's bands (under 500 µs fine, over 1000 µs audio drops) and the check before, only where the
change is past the noise (a fifth and 50 µs). Microsoft's own guidance for a driver is far below either (an ISR under 25 µs,
a DPC under 100 µs).

## MSI mode that didn't start

Device interrupts (`InterruptMode`) never picks a device with a problem, so a device Exo switched that Windows reports with
a problem after the restart (anything but CM_PROB_DISABLED, the user's own) didn't start in MSI mode: some drivers break in
it. PC says so (`Verify`), and at Exo's next start or a driver install it is put back by itself when Windows won't ask
(`PutBackFailed`), else Undo or the device's Revert does it with one prompt.

## TrustedInstaller

Not needed, so not built. Every key written is writable by Administrators (checked on a Windows 11 26300 PC with
`Get-Acl`): `Control\PriorityControl`, `Session Manager\Memory Management`, `DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity`.
Some service keys grant Administrators only read (`TrkWks`'s does), which is why services change through the service
manager (`sc.exe config`), as Windows' own Services console does, never by writing `Start`.

## Shipped

| Item | Default | Change | Detected by | Evidence |
| --- | --- | --- | --- | --- |
| `timer` Windows' own timer | Best settings | `bcdedit /deletevalue {current} useplatformclock`, only when `bcdedit /enum {current}` lists it (the step writes what it found and what's left). Off: `useplatformclock true`. Restart. | `QueryPerformanceFrequency` is 14,318,180 Hz (the HPET); Windows 10 1809+ reports 10 MHz on the TSC | Microsoft's [Acquiring high-resolution time stamps](https://learn.microsoft.com/windows/win32/sysinfo/acquiring-high-resolution-time-stamps): the TSC is the preferred source and platform timers are much slower to read. `useplatformclock` is on BitLocker's [ignored BCD list](https://learn.microsoft.com/windows/security/operating-system-security/data-protection/bitlocker/bcd-settings-and-bitlocker), so no recovery prompt. A PC where Windows itself picks the HPET (no invariant TSC) is found by the step and left alone (`Native`). |
| `scheduling` Windows' scheduling for programs | Best settings | `Win32PrioritySeparation` = 2 (Programs). Restart. | Fixed quanta (bits 2-3 = 10) or no foreground boost (bits 0-1 = 00). 0x26, 0x16 and the like are already Programs' variable, boosted quanta and are left alone. | Windows' own two choices (System Properties › Performance Options › Advanced: Programs is 2, Background services 0x18) and the value's bit layout (Windows Internals, 7th ed., ch. 4, Quantum: length, fixed or variable, foreground boost). 0x26 is the community's "gaming" value and decodes to the same as the default 2 on a client, so there is nothing to gain by writing it. |
| `pagefile` A page file, managed by Windows | Best settings | `PagingFiles` = `?:\pagefile.sys` (what "Automatically manage" writes) where the value lists no file. A size the user set stays. Restart. | `PagingFiles` missing or empty | Microsoft's [How to determine the appropriate page file size](https://learn.microsoft.com/troubleshoot/windows-client/performance/how-to-determine-the-appropriate-page-file-size-for-64-bit-versions-of-windows): without one the commit limit is the RAM, and apps that commit past it fail; crash dumps need it. |
| `cache` Memory for programs first | Best settings | `LargeSystemCache` = 0 where it's 1. Restart. | `LargeSystemCache` = 1 | 1 is the file-server setting: "the memory manager favors the system working set over that of processes" (Windows Internals, ch. 11, Cache size; Microsoft's [Ask the Performance Team on large system cache issues](https://techcommunity.microsoft.com/t5/ask-the-performance-team/prf-memory-management-large-system-cache-issues/ba-p/373756)). Only putting back Windows' default; no gaming benchmark exists either way. |
| `services` Services set to Manual | Opt-in; Auto tune's System stage also sets it | `sc config <name> start= demand` for every Automatic service in `Trimmed` (the 17 above, including SysMain and WSearch). Off: `auto` or `delayed-auto` as recorded. Restart. | Each service's `Start` and `DelayedAutostart` | MapsBroker and PcaSvc are "OK to disable" in Microsoft's [security guidelines for system services](https://learn.microsoft.com/windows-server/security/windows-services/security-guidelines-for-disabling-system-services-in-windows-server); the other 15 are opt-in with their own costs (search indexing, Superfetch, diagnostics, error reporting, telemetry). Manual (not Disabled) still lets a service start when Windows needs it. No gain is measured in games: it is fewer services at boot, which is why it's opt-in. Distributed Link Tracking Client was left out: the same guidance has no recommendation for it. |
| `memCompression` Windows Memory Compression off | Opt-in; Auto tune's System stage also sets it, on 32 GB or more | `Disable-MMAgent -MemoryCompression` (no restart). The switch shows only at 32 GB or more RAM (`MinMemCompressionOffKb`) or while an undo record exists. Off: `Enable-MMAgent -MemoryCompression`. | Exo's own record: reading the state needs administrator rights, so the row is on while the record exists, not from a live read | Microsoft: compression avoids hard faults to disk under pressure, which is when games stutter; off only adds paging. Below 32 GB RAM it stays on, and the row is not offered. |
| `cpuMitigations` CPU Spectre/Meltdown mitigations off | Opt-in, own switch only; Auto tune never sets it | `FeatureSettingsOverride=3` and `FeatureSettingsOverrideMask=3` under `SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management` (`CpuMitigationsSpecs`). Restart. Off restores the recorded values, or deletes them when they were absent. | Both values match | Disables the OS side-channel protections, so the row says it is less secure and only for an isolated gaming PC. Gated exactly like Memory Integrity: the same `AntiCheatCheck` and installed Vanguard/FACEIT detection (including an install Exo cannot read) keeps the switch from being offered and refuses a direct apply while any of them is present. |
| `integrity` Memory Integrity off | Opt-in, asks twice, never in Best settings or first run | `HypervisorEnforcedCodeIntegrity\Enabled` = 0 (what Windows Security writes). Off: the recorded value. Restart. | `Enabled` and Windows' code integrity options (`NtQuerySystemInformation` class 103, `CODEINTEGRITY_OPTION_HVCI_KMCI_ENABLED`) | Microsoft's own [Options to optimize gaming performance in Windows 11](https://prod.support.services.microsoft.com/windows/options-to-optimize-gaming-performance-in-windows-11-a255f612-2949-4373-a566-ff6f3f474613) (October 2022): turn off Memory Integrity and the Virtual Machine Platform for the most frames, back on after. May help some games. Not measured on this PC. Refused while Riot Vanguard (`vgk`/`vgc`: [VAN: RESTRICTION 5](https://support.riotgames.com/riot/penalties/error-van-restriction-5) asks some players to turn it on) or FACEIT (`FACEIT`, `FACEITService`: [VBS for players over 3000 Elo](https://support.faceit.com/hc/en-us/articles/27611617036188-CS2-Anti-Cheat-Measures-ENC)) is installed, under the Device Guard policy, or with the UEFI lock (`Locked` = 1). Secure Boot, TPM and VBS itself are never touched, so games that need those (EA Javelin, Call of Duty) are unaffected. There is no VBS/VMP-off switch: `Services/TuningCatalog.cs` declares that path refused and V-gated, so the same detection blocks it if one is ever added. |

## Left out, with why

| Candidate | Why not |
| --- | --- |
| MMCSS `Games` task: GPU Priority, SFIO Priority | Microsoft's [MMCSS page](https://learn.microsoft.com/windows/win32/procthread/multimedia-class-scheduler-service) says GPU Priority "is not yet used" and SFIO Priority "is not used". |
| MMCSS `Games`: Priority, Scheduling Category High | Applies only to threads that join the Games task (`AvSetMmThreadCharacteristics`), which few games do; High puts them at 23-26, above most of the system, which Microsoft reserves for pro audio. No measurement shows a gain. |
| NetworkThrottlingIndex, SystemResponsiveness | Rejected in the Network group (#37): see `NetworkBest`'s summary. |
| A High/Ultimate Performance copy as Exo's plan | Exo's plan already exists (`PowerPlan`, `PowerProfiles`): a copy of Balanced on purpose, so Game Mode's and AMD's CCD parking and Intel's Thread Director policies keep working; minimum state 100, EPP 0, core parking off per CPU type, idle states left on (idle off placed last in AlchemyTweaks' 39-plan test), PCIe link and USB selective suspend off; laptops on battery keep Balanced's; Undo puts back the plan it replaced. |
| HAGS | Already a This PC row: offered on only for cards whose frame generation needs it (RTX 40/50, RX 7000+, Arc); otherwise it measures as a wash, so Exo says nothing. |
| Fullscreen optimizations off | Microsoft's [Demystifying Full Screen Optimizations](https://devblogs.microsoft.com/directx/demystifying-full-screen-optimizations/): flip-model FSO matches exclusive fullscreen latency. Windows 11's Optimizations for windowed games are on already (`GpuPreference`, `SwapEffectUpgradeEnable=1`, in Keep). |
| MPO off (`OverlayTestMode=5`) | Shipped as opt-in `mpoOff` (`OverlayTestMode=5` and `OverlayMinFPS=0` under `SOFTWARE\Microsoft\Windows\Dwm`, restart), worded as troubleshooting only: it is a workaround for one flicker bug (NVIDIA's own article, since fixed in the driver), not detectable from the PC, and it costs windowed games their overlay flip. Auto tune never sets it. |
| NVIDIA low latency, Quality texture filtering, Adaptive power mode, shader cache unlimited | Already in Exo's NVIDIA profile (`Helpers/GpuProfile.cs`: `0x0005F543`=1, `0x00CE2691`=0, `0x1057EB71`=0, `0x00AC8497` Unlimited with 50 GB free). Prefer maximum performance (`0x1057EB71`=1) is written per game only, by two paths: a hidden-settings profile (`GameGraphicsFeatures.Driver.cs`, Generic and Unreal 3 engines) and a game's Optimize NVIDIA group (`GameSettings.Nvidia.cs`, `PerGamePowerPerformance`, written when Optimize is turned on for that game, all or its NVIDIA group). |
| MSI mode for GPU, NIC, audio, xHCI | Already Device interrupts (`InterruptMode`), opt-in in the same menu, per device from its PCI capabilities, never storage or the boot path, a backup and Revert per device. |
| IRQ affinity policy | No reproducible measurement on Windows 11, and `InterruptMode` never writes affinity. Two other places do: Best settings › Network moves an Ethernet adapter's RSS queues off core 0 onto two fast cores (`NetworkTune.PickRssPlan`, only with 6 to 64 logical processors, at least 4 cores and a PCI adapter), and Devices › Mouse offers one xHCI controller's interrupts to a quiet CPU (`MouseCore`). |
| DisablePagingExecutive | Only matters under memory pressure, where keeping kernel code resident starves programs instead; no measured gain. |
| GlobalTimerResolutionRequests | Shipped in the Best settings item `kernelLatency` (`GlobalTimerResolutionRequests=1` under `Session Manager\kernel`, on desktops and Windows 11 24H2 or later, with Fault Tolerant Heap off), so Autopilot's in-game timer applies. Windows 11 stopped granting a background process's timer resolution to others; the game in front still gets the resolution it asks for. |
| Background apps policy | Shipped as the Best settings item `backgroundApps`, a per-user value (`GlobalUserDisabled=1`, `BackgroundAppGlobalToggle=0`; no prompt, no restart). Windows 11 dropped the global switch, so these values only touch Store apps that Windows already suspends when not in front, and turning them off breaks the Xbox app's notifications and downloads. |
| Do not disturb while gaming | On by default in Windows 11 and kept in a cloud-synced binary blob with no supported write. |
| Xbox Game Bar background recording | Already kept off (`WindowsGameBar`, in Keep), with Game Mode left on. |
| Telemetry (DiagTrack, AllowTelemetry) | Shipped both ways: DiagTrack is in `Trimmed` (opt-in `services`), and the Best settings item `aiTelemetry` writes the Group Policy values, `AllowTelemetry=0` among them (`AiTelemetrySpecs`, restart). The policy route greys out Settings' own switch, which value that switch writes isn't documented, and DiagTrack's cost isn't measurable in a game. |
| TDR off, Defender | TDR off is not applied. Defender is the player's own choice and Exo has no switch for it. Spectre/Meltdown mitigations are the opt-in `cpuMitigations` item above. |
| Network QoS (DSCP for games) | Shipped per game (`GameQosPolicy`, DSCP 46 on the game's exe, never an anti-cheat or helper exe; the player's own switch or Enable all). Home routers ignore or strip DSCP upstream, so it helps only on a router with SQM/DSCP QoS or Wi-Fi WMM; nothing the PC sets reaches the game server. |
| Services beyond `Trimmed` | Everything games, anti-cheat, audio, networking, Windows Update, Defender, capture (`CaptureService`, Windows.Graphics.Capture: a debloat that stopped it broke Discord's screen share), sign-in, printing and input need stays as Windows has it. Spooler and Shell Hardware Detection (AutoPlay) have no measured gaming gain and visible costs; Microsoft's server list also rates Windows Audio, Bluetooth, push notifications and Xbox Live as OK to disable, which a gaming PC needs. |
