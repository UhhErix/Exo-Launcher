# OpenMouse protocol 0.62.0 in Exo Mouse

Exo Mouse moved from `@openmouse/protocol` 0.60.0-exo.1 to 0.62.0-exo.1 (upstream tag `v0.62.0`, commit
`088b7dd6`, 2026-11-26; 0.61.0 is folded in). How the source is vendored and patched: `mouse/vendor/UPSTREAM.md`.
Upstream's own suite (3434 tests, fake devices only) passes on the patched tree.

## (a) What upstream changed that helps Exo Mouse

New drivers. Each reports through the shared `MouseStatus` fields (DPI, stages, polling, debounce, sleep, buttons,
lighting), so Exo Mouse's existing panels draw them with no Exo code:

| Mouse | Upstream | Notes |
| --- | --- | --- |
| LEOBOG GM3 (wired 258a:0136, receiver 258a:0138) | `f4b7ff9` (#272), `src/drivers/leobog/hid.ts`, `src/drivers/sinowealth-520/hid.ts` | Shares ids and its report-9 collection with the AULA SC380 Pro; `Sinowealth520HidClient` reads the model signature and hands off to the right driver. Stage-only DPI (`ui.hideSingleDpi`), button defaults, onboard macros |
| Xiaomi Mi Gaming Mouse (2717:5009 wired, 2717:500b wireless) | `fe76d64` (#308), `src/drivers/xiaomi/hid.ts`, `src/xiaomi/index.ts` | No HID descriptor captured; the driver picks its collection by shape |
| UtechSmart Venus MMO (04d9:fc55) | `b2533ff` (#305), `src/drivers/utechsmart/hid.ts` | Buttons, DPI stages, polling |
| Kmart 43499755 (248a:5b2e/5b2f) | `d25415c` (#292), `src/drivers/kmart/hid.ts` | DPI, polling; polls every 30 s (`pollIntervalMs`, which Exo Mouse already honours) |
| Instant A825 / Sades (30fa) | `727b1fb` (#310), `src/drivers/instant/a825-hid.ts` | Read-only: Exo Mouse shows it with "changing its settings needs support OpenMouse doesn't have yet" |
| Redragon M901 Perdition (04d9:fc5e) | `069f9dc`, `src/drivers/redragon/hid.ts`, `src/redragon/m901.ts` | Served by the existing Redragon client; no button or lighting layout yet |
| Cosmic Byte Kilonova 3335IC (receiver) | `088b7dd` (#249), `src/drivers/redragon/m690-pro-hid.ts`, `src/sinowealth/index.ts` | Through the M690 PRO client: DPI stages, active stage, polling only |
| Attack Shark X3 (1d57:fa60 receiver) | `e099229`, `4efdf74`, `src/compx/x3-config.ts`, `src/drivers/attackshark/hid.ts` | Was named but read-only; now native settings on usage page 0x000B, every lift-off level accepted |
| Pulsar on the CrazyLight 8K dongle, ZywOo The Chosen X | `3de6bb9` (#299), `src/drivers/pulsar/model-names.ts`, `pulsar-pro-hid.ts` | The dongle names the paired mouse by CID/MID; safe DPI stage editing on Pulsar Pro |
| VXE R1 Pro over the 1K dongle (3554:f58a) | `144abec` (#306), `src/drivers/atk/hid.ts`, `src/drivers/atk/products.ts` | Was misread as the VXE R1 NK and failed on a 400-DPI stage. Breathing has no brightness (`ui.dpiLighting.brightnessModes: [1]`) |
| Scyrox V8 wired (3554:f5f6), V6 named by MID | `8071b6c` (#301), `src/drivers/scyrox/hid.ts` | Lift-off, wired rate cap, angle mode, 30 ms debounce |

Fixes to mice Exo Mouse already drove:

- Attack Shark X11: config read through the 0xa0 handshake, unedited bytes kept on write (`0972008`, #251,
  `src/compx/x11-config.ts`). Before, a write could reset settings the player had not touched.
- G-Wolves Fenrir Pro identified behind the shared 0x3854 receiver (`42ff862`, #186, `src/drivers/gwolves/products.ts`).
  Before, it was named "HTX Ultra".
- SteelSeries Rival 650: button readback and verified edits, ambiguous baselines refused (`76b116b`, `97cd97c`,
  `src/drivers/steelseries/rival650-hid.ts`). Exposed as `rival650ButtonMappings` / `setVerifiedButtonsMapping`, not the
  shared button fields, so Exo Mouse does not draw it yet (d).
- Glorious Series One Pro: firmware read and bootloader entry builders (`254a583`, #303, `src/glorious-classic/index.ts`).
  Protocol builders only; no driver calls them and Exo Mouse must not (a bootloader entry can leave a mouse unusable).

New shared fields in `src/drivers/mouse-types.ts`: `ui.dpiLighting.brightnessModes`, `ui.hideSingleDpi`,
`defaultButtonMappings` with `resetButtonMappings()`, `rival650ButtonMappings`, `leobogMacros`; the brand union gains
UtechSmart, Sades, Xiaomi, LEOBOG, Kmart and Cosmic Byte.

Nothing changed in the Finalmouse protocol or driver (`src/finalmouse/`, `src/drivers/finalmouse/` are identical in
0.60.0 and 0.62.0), in the Razer driver, or in how drivers talk to WebHID.

## (b) Exo patches and workarounds

Retired: none. Upstream 0.61/0.62 does not do what any Exo patch or workaround does.

Kept, in `mouse/vendor/exo-patches` (reasons in `mouse/vendor/UPSTREAM.md`):

| Patch | Fate | Why kept |
| --- | --- | --- |
| 0001 package-exo-build | Rebased (upstream added exports above the old hunk) | Exo builds the library with its own TypeScript; upstream's scripts need its dev tools |
| 0002 finalmouse-actuation-without-rapid-trigger | Unchanged | Upstream still drops a 4-byte command 53 reply |
| 0003 finalmouse-linear-ascii-trim | Unchanged | Upstream still trims with a backtracking regex (CodeQL) |
| 0004 finalmouse-ultraclick-intent-trigger | Unchanged in behaviour; the file had CRLF line ends and did not apply to the LF tree | Upstream has no Intent Trigger or Ultraclick |
| 0005 finalmouse-rapid-trigger-keeps-actuation | New file for a change already in the tree since 4.0.0 (`dc328fb0`) | Upstream requires actuation 1-40 on every command 53 write |
| 0006 lazy-driver-registry | New file for `registry-lazy.ts` / `steelseries-drivers.ts`, in the tree since #76; brought in line with 0.62.0's registry | Upstream imports every driver at once |

0005 and 0006 were in the vendored tree without a patch, so the old patch set did not rebuild the tree.
`npm run vendor:check` (`mouse/scripts/check-vendor.mjs`) now proves it does.

Kept in Exo Mouse's own code:

- `mouse/src/razer-angle.ts` (Razer sensor angle on the Viper V3 Pro): upstream's Razer driver still has no angle.
- `mouse/src/finalmouse-state.ts` (firmware gating for Intent Trigger and Ultraclick): builds on patch 0004.
- `mouse/src/device-images.ts` (OpenMouse render by product name): upstream has no picture API.
- `ui/src/lib/mouseRelay.ts`, `ExoLauncher/Services/MousePanelRelay.cs`, `MousePanelService.cs`: a transport and a
  method allow-list, with no protocol workaround in them; nothing upstream changed touches them.

## (c) Optimizations

Done in this PR:

- The six new drivers are lazy slots in `registry-lazy.ts`, so none of them is in the first load. Production build of
  `mouse/` (vite): entry chunk 445.15 kB before and after (136.65 kB gzip); `registry-lazy` 30.98 kB to 32.54 kB; all
  assets 1,881,543 to 1,987,438 bytes, the growth all in per-vendor chunks fetched only when that maker's mouse is
  connected.
- `mouse/test/lazy-registry.test.ts` checks the lazy registry against upstream's on every filter, the new ones included.

Follow-ups:

- The entry chunk still carries upstream brand modules Exo Mouse imports eagerly for constants:
  `@openmouse/protocol/razer` (`brands/core-extras.tsx`), `/logitech` (`brands/logitech.tsx`), `/endgame-gear-op1`
  (`brands/endgame-pulsar.tsx`) and `/drivers/logitech/onboard-profiles` (`mouse.ts`, 52 kB unminified). Loading
  them with the brand's driver would shrink the first load. Small to medium.
- `registry-lazy.ts` is a hand copy of `registry.ts`'s order. Generating it from `registry.ts` at build time would end
  the drift risk on each update. Medium.

No HID round trip or polling change was needed: the new drivers bring their own `pollIntervalMs` where they need a
slower refresh, and `mouse.ts` already uses it.

## (d) New features and quality of life

Done in this PR, with existing controls only:

- DPI indicator: Brightness shows only in effects that take it (`brightnessModes`). VXE R1 Pro, R1 Pro Max. A player
  no longer gets a breathing brightness slider the mouse ignores.
- Sensitivity: no single-DPI control for a stage-only mouse (`hideSingleDpi`). LEOBOG GM3.
- The device line names the maker the mouse reports (`status.brand`) instead of the registry's fallback label. On
  0.62.0 without it, an AULA SC380 Pro or LEOBOG GM3 would read "AULA / LEOBOG" and a Cosmic Byte Kilonova "Redragon".

Follow-ups (each needs new UI or a product decision):

- Restore default buttons: `defaultButtonMappings` + `resetButtonMappings()`. LEOBOG GM3 (Attack Shark and WALLHACK
  have the method without the defaults). A "Restore defaults" action on the Buttons panel puts every button back as
  it came. Small; needs a decision on where the action sits.
- Onboard macros: LEOBOG GM3 (`setMacro`, `leobogMacros`), Xiaomi (`setMacro`/`readMacro`), Attack Shark X3
  (`uploadMacro`), VXE R1 (`src/atk/index.ts`). Exo Mouse has a macro editor only for K-snake (`brands/atk-misc.tsx`,
  `setMacros`). A player could record a key sequence onto a mouse button. Large: four shapes of macro API.
- Rival 650 buttons: `rival650ButtonMappings` / `setVerifiedButtonsMapping`. A player could remap a Rival 650's
  buttons. Medium: a brand panel like Razer's in `brands/core-extras.tsx`.
- Device pictures for the new mice (`device-images.ts`, `ExoLauncher/Assets/device-images.json`): Pulsar's CrazyLight
  models all fall back to the X2 V2 picture today. Small per model; needs pictures chosen.

## (e) Check on real hardware

Nothing here was run against a mouse: the tests use fake devices, and no HID write went to the mouse on the
development PC.

- Finalmouse Starlight X (the patched driver; its code is unchanged, but the library around it moved): click mode
  mechanical / analog / Ultraclick both sides; Intent Trigger on and off; release point; actuation alone; rapid
  trigger alone (patch 0005, actuation must stay); actuation and rapid trigger together; the Ultraclick 0.10 mm lock;
  firmware gating messages on 1.2.0 and 1.2.8+ mouse and dongle; receiver light modes and custom color; a saved profile
  re-applied.
- Any connected mouse: it is found, opens, and the room shows its settings (the lazy registry picks the same driver as
  before). Most at risk: AULA SC380 Pro (now through `Sinowealth520HidClient`) and anything on 258a, 04d9, 3554, 3710.
- Device line: the maker shown for an AULA SC380 Pro, a Lamzu, an ATK/VXE and a GearHub mouse.
- New mice where available: LEOBOG GM3, Xiaomi, UtechSmart Venus, Kmart, Sades A825, Redragon M901, Kilonova, Attack
  Shark X3 (its 0x000B collection must reach Exo's native HID), Pulsar on the CrazyLight dongle, VXE R1 Pro on the 1K
  dongle (DPI indicator brightness only in steady), Scyrox V8 on its cable.
- Attack Shark X11: change one setting and confirm the others survive.
