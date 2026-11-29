# OpenMouse protocol upstream

Exo Mouse is built on OpenMouse's protocol library, `@openmouse/protocol`
(AGPL-3.0-or-later, [OpenMouse-Project/mouse-protocol](https://github.com/OpenMouse-Project/mouse-protocol)).
It lives here as a source copy, not an npm download: the npm package ships only
`dist/`, and Exo patches the source.

## Where it stands

| | |
| --- | --- |
| Upstream base | **v0.62.0**, commit `088b7dd644663602c53ca92027bb995fb3e65d79` (2026-11-26) |
| Vendored version | `0.62.0-exo.1` (`openmouse-protocol/package.json`, set by patch 0001) |
| Left out of the copy | upstream's `.github/`, `.coderabbit.yaml` and `package-lock.json` |

Every file is byte for byte as upstream has it (LF; `.gitattributes` keeps Git
from converting it) except what `exo-patches/` changes.

## Exo's patches

Applied in order with plain `git apply` from `openmouse-protocol/`:

| Patch | What it does | Why it is kept |
| --- | --- | --- |
| `0001-package-exo-build` | Sets the version to `<upstream>-exo.<n>` and drops upstream's `release`, `scripts` and `devDependencies` | Exo builds the library with Exo Mouse's own TypeScript (`../scripts/build-protocol.mjs`); upstream's `prepare` would need its dev tools |
| `0002-finalmouse-actuation-without-rapid-trigger` | Command 53 replies of 4 bytes (actuation, no rapid trigger) decode instead of being dropped | Upstream still needs all 8 bytes |
| `0003-finalmouse-linear-ascii-trim` | Trims trailing NUL/space in a loop instead of a regex | CodeQL flags upstream's regex as polynomial backtracking |
| `0004-finalmouse-ultraclick-intent-trigger` | Command 31 with 6 bytes: Intent Trigger and Ultraclick per switch, read and written | Upstream has no Intent Trigger or Ultraclick |
| `0005-finalmouse-rapid-trigger-keeps-actuation` | Command 53 accepts actuation 0 when rapid trigger is set, so a rapid-trigger change leaves actuation as it is | Upstream requires actuation 1-40 on every write |
| `0006-lazy-driver-registry` | Adds `src/drivers/registry-lazy.ts` and `src/drivers/steelseries-drivers.ts`: the same drivers in the same order as `registry.ts`, each loaded only when a device with its USB vendor id is connected | Upstream's registry imports every driver at once (about 1.3 MB); Exo Mouse's first load stays small |

`0006` must follow `registry.ts` exactly. `../test/lazy-registry.test.ts` checks
both registries agree on every filter in `SUPPORTED_HID_FILTERS`.

## Checking the copy

```
cd apps/launcher/mouse
npm run vendor:check
```

It clones the upstream tag named by the vendored version, leaves out the same
files, applies every patch in order and compares the result with
`openmouse-protocol/` (except `dist/` and `node_modules/`). `--source <dir>`
uses an extract you already have instead of cloning.

## Taking a new upstream release

1. Read the release notes and `git diff v<old> v<new>` upstream. Note every file
   a patch touches and every change to `src/drivers/registry.ts`.
2. Replace `openmouse-protocol/` with the new tag's tree (`git -c core.autocrlf=false archive v<new>`),
   leave out the same files, and commit it alone, unchanged.
3. Apply each patch. Where one no longer applies, rewrite it against the new
   source with the same behaviour; where upstream now does the same thing, drop
   it. Bring `registry-lazy.ts` in line with the new `registry.ts`. Regenerate
   each patch from a scratch Git repository of the pristine tree, one commit per
   patch, so each applies with `git apply` to what the patches before it leave.
4. Set the version in 0001 to `<new>-exo.1`, and update `../package-lock.json`,
   the table above, `THIRD_PARTY_NOTICES.md`, `AGENTS.md`, `ARCHITECTURE.md` and
   `../README.md`.
5. Run `npm run vendor:check`, `npm ci`, `npm run check` and `npm run build` in
   `mouse/`, and upstream's own tests in `openmouse-protocol/`:
   `../../node_modules/.bin/tsx --import ./scripts/fast-test-timers.mjs --test "src/**/*.test.ts"`.
