# PC

The PC room keeps this PC's graphics and chipset drivers current. It is host-only so far (ADR-0014): the methods and safety rules exist and are tested, the native room is the next step.

## What it does now

- **Graphics driver.** Finds the newest driver for the card in this PC: NVIDIA's version lookup (Game Ready by default, Studio on request, hotfix notes read), or AMD's and Intel's own pages. The package is downloaded to a per-version cache and verified before anything runs: the vendor's host, the size, its Authenticode publisher, and AMD's page hash where its page publishes one.
- **Debloated install.** NVIDIA unpacks only the components kept (display driver, installer core, licence pages, plus HDMI/DisplayPort audio when an NVIDIA audio endpoint is in use and platform controllers on a laptop) and hands the installer its own folder; nothing in the package is edited or re-signed. AMD installs driver-only; Intel installs with no extras. Success means the installer's exit code and the version Windows records both match what was asked, then NVIDIA's NVAPI is reinitialised.
- **Component list.** Every component names its keep/drop default and what is lost by dropping it (`DriverComponents`), so the room can show it before Install.
- **Restore point and rollback.** A restore point is made before an install; if System Restore is off or permission is declined, Exo says so and never pretends. Exo keeps this and one previous verified installer on disk, and `pc.driver.rollback` reinstalls the previous one with the same verification and consent.
- **Chipset.** AMD and Intel chipset packages, installed silently, never Intel ME, never restarting the PC; "Restart to finish" when Windows marks one. Its phases arrive as `pc.driverStep` with `kind: "chipset"`, so the room does not poll.
- **Advisories.** A signed list from Exo (updates.getexo.app) names driver versions with a known problem, so an install that would hit one is refused before it runs.

## Gates

An install waits while a game runs, while a Discord call is in progress, while another driver install is in flight, and, for the chipset, while the PC is on battery. Nothing is checked or downloaded until the room opens or Check is pressed.

## Privacy

The vendor hosts `NetworkDestinations` lists (gfwsl.geforce.com, www.nvidia.com, api-forums.nvidia.com, us/international.download.nvidia.com, www.amd.com, drivers.amd.com, www.intel.com, downloadmirror.intel.com) receive the card's and processor's names on a Check, and a package only when Install is pressed. Exo's advisories feed receives nothing about the PC. PRIVACY.md has both rows.
