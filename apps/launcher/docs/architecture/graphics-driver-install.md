# Graphics and chipset driver installs

The PC room's host side (`docs/rooms/pc.md`, ADR-0014). Six services, one signal, no UI yet.

## Find

`NvidiaDriverService` reads NVIDIA's version lookup (`gfwsl.geforce.com`) and its hotfix notes (`api-forums.nvidia.com`); `GpuDriverUpdate.Pages` parses AMD's and Intel's download pages; `ChipsetUpdate` reads AMD's and Intel's chipset pages. Results sit in `LatestCache` for an hour, the chipset package for 12 hours. Nothing is fetched until `pc.drivers`/`pc.driver.check` is called, which the room does only when opened or when Check is pressed.

## Verify

A download must come from the vendor's own host (`GpuDriverUpdate.DownloadHost`, `NetworkDestinations`) with a length inside the package's bounds, a sandboxed body (the page's own hash where AMD publishes one), and the vendor's Authenticode publisher (`AuthenticodeVerifier`). AMD's package must also carry the asked version in its `Config/InstallManifest.json`, and its `Bin64/ATISetup.exe` must be signed by AMD. Every part of the package is read, never edited or re-signed.

## Unpack and install

- **NVIDIA.** `DriverComponents.ForThisPc(laptop, displayAudio)` gives each component its keep/drop default and the line saying what dropping it loses. Before unpacking, `NvidiaDriverService.ArchiveEntriesAsync` lists the package's entries with `tar.exe -tf`, and `DriverComponents.Choose` keeps only the optional paths the package really has: a missing `HDAudio`, `NVPCF`, `Display.PhysX`, `NvApp/PrivacyPolicy` or `NvApp/FunctionalConsent_*` is skipped, while a missing required path (`setup.exe`, `setup.cfg`, `EULA.txt`, `ListDevices.txt`, `Display.Driver`, `NVI2`, `NvApp/Unified_EULA`) fails with a message naming it. `tar.exe -xf` then extracts exactly the chosen paths, and the installer runs from the unpacked folder as `setup.exe -s -clean -noreboot -noeula -nofinish -nosplash`.
- **AMD.** The package is unpacked and `Bin64/ATISetup.exe` runs `-INSTALL -DRIVERONLY -LOG "<log>"`: the driver alone, no `-BOOT`. Its log says what happened; `AmdResult`/the install watch reads it.
- **Intel.** `Setup.exe` runs the no-extras switch. _Checked in code only._
- **Chipset.** AMD's and Intel's packages install silently (`/exenoui /qn /norestart` for Intel), never Intel ME, never a restart; "Restart to finish" when Windows marks one.

## Safety

- A restore point is asked for first (`RestorePoint.BeforeInstallAsync`). Made, already standing within Windows' 24 hours, off, declined or failed are told apart, and off/declined/failed are said plainly in the `pc.driverStep` event: "No restore point was made; the previous driver installer is kept so you can go back", or Windows' Device Manager when nothing is kept. A failed point never stops the install. Where Windows will prompt for elevation, the step says up front that it will ask twice: once for the restore point, once for the driver; the two are not folded into one prompt.
- An install waits while a game runs, a Discord call is in progress, another driver install is running, or (chipset) the PC is on battery.
- `DriverAdvisories.Shared.Refuse(kind, version)` refuses a version on Exo's signed advisories feed (updates.getexo.app) before anything runs, and it is asked again immediately before the installer starts.
- Success is the installer's exit code `0` **and** Windows' recorded version equal to the asked one (NVIDIA's `DriverVersion` from the display class key, AMD's `RadeonSoftwareVersion`, Intel's `igfx_win`/file version, the chipset's uninstall entry), within a short settle window. Then NVIDIA's NVAPI is reinitialised (`Helpers/Nvapi.cs`).
- `DriverRestore.Prune` keeps the version just installed and one previous; `DriverRestore.Previous(root, installed)` returns the newest kept folder below what runs, with its `.exe`. `pc.driver.rollback` reinstalls it through the same verification and consent, and refuses when nothing is kept.
- A failed or refused elevation changes nothing and says so. Nothing is killed.

## Progress

`pc.driverStep` carries `kind: "gpu"` for `DriverInstallSignal` and `kind: "chipset"` for `ChipsetInstallSignal`: `downloading`, `unpacking`, `restore`, `waiting`, `installing`, `reloading`, `restart`, `done`, `failed`. The room draws progress from the event and never has to poll.

## Files Exo writes

`%LocalAppData%\ExoLauncher\drivers-<vendor>\<version>\` (AMD and Intel) or `drivers\<version>\` (NVIDIA): the downloaded package, the unpacked folder AMD and NVIDIA install from, `install.log` for AMD. The unpacked folder is removed after the run and the chipset's installer is removed once it finishes; the kept packages stay for rollback. Chipset state lives in `amd-chipset\`/`intel-chipset\` as `chipset-newest.json` and `chipset-update.json`. `PlayerData.NotPlayerData` claims each name.
