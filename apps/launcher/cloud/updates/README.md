# Exo update address

Where every Exo app (Launcher, Cinema, Browser) asks for its newest version and downloads it:
`https://updates.getexo.app` (`https://exo-updates.exo-erix.workers.dev` is its older name). The apps name this address and
nothing else, so moving downloads never strands an installed copy.

It is a Cloudflare Worker (`src/worker.js`, plain JavaScript, no build step) with one R2 bucket, `exo-releases` (binding
`MIRROR`). The Worker reads the newest stable GitHub releases of `UhhErix/Exo-Launcher` and `UhhErix/Exo-Cinema`
and fills R2 lazily (`src/github.js`). Both apps also support manual publishing through `publish-release.ps1`.

## What an app asks

| Request | Answer |
| --- | --- |
| `GET /v1/<app>/latest` (`launcher`, `cinema`, `browser`) | `{ app, tag, version, epoch: 2, source: "mirror", files: { setup, sha256, whatsNew }, checks: { setup, sha256, whatsNew } }`, kept at the edge for one minute; an ETag, so a poll that holds it gets a 304. For a launcher release with the file-level update, `files` and `checks` also have `filesJson` and `filesPack` (older apps ignore them) |
| `GET /v1/<app>/download/<tag>/<file>` | The bucket's copy, with one byte range per request (206 with `Content-Range`; a list of ranges gets the whole file, a range past the end 416) and a 304 for a matching `If-None-Match`; kept at the edge an hour. Files: `Exo<App>-Setup.exe`, its `.sha256`, `whats-new.json`, and for the launcher `files.json` and `files.pack`. The current release can fill a missing file from GitHub (below). Missing historical files return 404 with `Cache-Control: no-store` |
| `GET /v1/<app>/changelog` | The app's `CHANGELOG.md` as `text/markdown; charset=utf-8` (R2 object `<app>/CHANGELOG.md`), the source of getexo.app's Changelog pages; kept at the edge a minute; 404 until uploaded |
| `GET /v1/<app>/payload/<tag>` | The release's file list (R2 object `<app>/<tag>/payload-manifest.json`): every file of the installed app with its path, size and SHA-256. Kept at the edge an hour; a 404 nothing keeps for a release that has none, and the app then updates through Setup |
| `GET /v1/<app>/file/<sha256>` | One app file, gzipped, by the SHA-256 of its bytes (R2 object `<app>/files/<sha256>.gz`), with byte ranges; `immutable` for a year, since the name says what the bytes are; a 404 nothing keeps until uploaded |
| `GET /health` | `{ ok }`: 200 when the R2 binding is there, else 503; no storage is read, never kept (`no-store`). Exo's reports Worker asks it once a day ("Error counters") |
| `GET /v1/cache/<github path>` | Exo's copy of a GitHub path the Launcher pins, read-only, by exact key (R2 object `cache/<same path>`), never a redirect; pinned content is `immutable` for a year. A folder listing is `GET /v1/cache/<owner>/<repo>/contents/<folder>?ref=<40-hex commit>` (R2 `cache/<owner>/<repo>/contents/<folder>@<commit>`); a folder has no listing of its own. 404 for anything not stored |

### Exo's cache (`/v1/cache/`)

The Launcher stopped asking GitHub: every pinned download (the tools Nile, Legendary and gogdl, and the DLSS, FidelityFX and
XeSS files at their pinned commits) is read from `updates.getexo.app/v1/cache/<the same path>`. `cache-mirror.mjs` fills it:

```powershell
node cloud\updates\cache-mirror.mjs --launcher C:\Users\Erix\Code\Exo\ExoLauncher-fix-offgithub --rev fix/3.25-off-github
```

It reads the pins from the Launcher's committed source (URLs, sizes, SHA-256s, and each tag from its comment), downloads each
upstream file once, checks its size and SHA-256 before anything is uploaded, and never overwrites an object with a different
hash (`_mirror/manifest.json` in the bucket, outside the served prefix, records what is there). Re-running skips what is
present. Folder listings and tag commits come from the GitHub API and must agree with the pinned bytes before upload.
`cache-licences.json` records each licence file's first hash; a later change is refused. Tests: `node --test test`.

**Withheld (2026-11-26):** Exo does not re-host third-party frame generation mods. `cache-mirror.mjs` skips OptiScaler, MFG Unlocker and DLSSG SM86 (`EXCLUDED_REPOS`), and the Worker answers 404 for any `cache/optiscaler/OptiScaler/`, `cache/dashdogy/MFG-Unlocker/` or `cache/sdli1995/dlssg_for_sm86/` key (`WITHHELD_REPOS` in `src/worker.js`), so copies already in R2 are not served; nothing was deleted from R2. The Launcher asks GitHub first and takes the mods from there; when GitHub fails it asks the cache, gets 404, and the frame generation fetch logs "didn't arrive" and tries again later.

**Vendor cache watch:** the Worker's 15-minute cron checks vendor releases and the DLSS Swapper manifest
(`src/watch.js`) alongside Exo's own releases. It mirrors newer vendor files and DLSS Swapper archives in R2.
The vendor `releases/latest` pointers and `/v1/cache/exo/dlss-swapper/catalog.json` are cached for five minutes;
mirrored archives under `/v1/cache/dlss-swapper-downloads.beeradmoore.com/` are immutable for a year.

**Licensing (decided):** the vendor DLLs (NVIDIA DLSS, AMD FidelityFX, Intel XeSS) are mirrored with each upstream licence
file (or the third-party notice where a commit has no licence file) stored next to them in the same folder, served only by
exact key, with no directory listing. The mirror's `cache-licences.json` is the only record of those licence hashes.

**The voice model:** the TitaNet model (`SpeakerModel.cs`, sherpa-onnx's `nemo_en_titanet_small.onnx`, 40,257,283 bytes) is a pin
like the tools: `cache-mirror.mjs` reads it from `SpeakerModel.cs` (the same file list as the tools) and stores it at
`cache/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/nemo_en_titanet_small.onnx`, where the Launcher asks.
Without it Only My Voice would get a 404, so the mirror must have run for 3.25.0 before the release is published.

**GPL tools (Legendary, gogdl, Nile; OptiScaler until 2026-11-26):** the binaries of the first three are mirrored as pinned. Their corresponding source for each
pinned tag (`codeload.github.com/<owner>/<repo>/tar.gz/refs/tags/<tag>`) goes to R2 bucket `exo-source` for getexo.app/source,
with `node source-mirror.mjs --launcher <checkout> --rev <rev>`. The bundled OBS hook source goes there with
`node addon-source.mjs` (below). Whether the bucket exists now is for `cf r2 buckets list` to say: this page
used to say it did not (only `exo-source-backup`), and exo-site binds `exo-source`.

**Bundled source (`addon-source.mjs`):** `fetch-obs --tag 32.2.2` adds OBS Studio's tag archive (the one step that reads the
network) into `<name>-<launcher version>.tar.gz` (deterministic: a fixed gzip header), with its licence files. `build` and `fetch-obs` write `artifacts/source/` only; `upload --dir artifacts/source` prints its plan, and with `--yes`
puts the archives and then the merged `source/index.json` (the tools' entries stay; a release already listed with other bytes is
refused). Exo Shield is not here: since 3.26.0 it is Exo's own (`shield/`), and earlier releases' GPL archives of it stay in the
index. Exo Capture is not here: since 3.18.0 it is under its own unpublished terms.

`HEAD` answers the same status and headers as `GET`, with no body. Only an app's own files ever pass: `Exo<App>-Setup.exe`,
its `.sha256` and `whats-new.json`. A tag must look like `v1.2.3`.

`checks` gives each file's `size` and `sha256` from the manifest, so an app verifies its download against what the release
says. An app still checks the installer's SHA-256 itself.

## The manifest (`<app>/latest.json`, schema 2)

```json
{ "schema": 2, "epoch": 2, "app": "launcher", "tag": "v0.1.0", "version": "0.1.0",
  "files": {
    "setup":    { "name": "ExoLauncher-Setup.exe", "size": 123, "sha256": "..." },
    "sha256":   { "name": "ExoLauncher-Setup.exe.sha256", "size": 80, "sha256": "..." },
    "whatsNew": { "name": "whats-new.json", "size": 456, "sha256": "..." } } }
```

The Worker refuses a bad tag, wrong file name, malformed hash or missing or retired epoch (503 `cache-control: no-store`).
Cinema requires a schema-2 manifest and current R2 epoch metadata; a pre-schema-2 tag-only pointer is never served.

An edge answer is checked against the current R2 pointer, including same-tag file changes. A digest-valid answer for a newer release may still serve from that edge until it expires. During an R2 outage only an unexpired, digest-valid edge entry may answer; otherwise `/latest` returns 503 `no-store`. Missing or malformed pointers do not qualify as outages.

Releases are not signed: Exo holds no keys (owner's rule), so the apps check the SHA-256, the size and the host. The
signing code that once waited for keys is gone; a stray `files.sig` in a manifest is ignored and a `.sig` is never served.
`CACHE_SCHEMA` in `src/worker.js` is 5 for Launcher, 6 for Cinema and 1 for Browser; the edge key includes it.

For the launcher, `files.filesJson` and `files.filesPack` are present together or not at all; each has `name`, `size` and
`sha256` like the others.

## What it sees

The IP address of each request, while it's answered. When it asks GitHub (below) it sends nothing about who asked: no
address, no header of the player's, no token. It writes no logs (`observability.enabled = false`, no `console`
calls) and stores nothing about who asked.

## Release in one command

For either app, GitHub promotion needs no manual upload. The manual fallback uses R2's S3-compatible API because
the R2 CLI cannot set `customMetadata.epoch`. Set `CLOUDFLARE_ACCOUNT_ID`, `R2_ACCESS_KEY_ID` and
`R2_SECRET_ACCESS_KEY` before running `release.ps1` or `publish-release.ps1 -Publish`. Both stop before uploading
anything if a required value is missing.

`release.ps1` runs a whole release for one app, and stops at the first failure:

```powershell
# app: launcher | cinema; repo: the app's checkout; version: X.Y.Z, newer than its VERSION
pwsh -File cloud\updates\release.ps1 -App cinema -Repo C:\Users\Erix\Code\Exo\ExoCinema -Version 0.1.1 -WhatIf
pwsh -File cloud\updates\release.ps1 -App cinema -Repo C:\Users\Erix\Code\Exo\ExoCinema -Version 0.1.1
```

1. Preflight, read only: the repo has no uncommitted changes to tracked files and is on `release/<version>`; no `v<version>`
   or `built/v<version>` tag exists; `CHANGELOG.md` has the `## <version>` entry; the app's What's New file has an entry for
   it; `exo-site` sits beside the repo and its `npm test` passes.
2. Writes `VERSION` (launcher: `tools\Publish-Docs.ps1` writes the release page, without `-PublicCommit`).
3. The repo's `tools\Build-Release.ps1` writes `artifacts\` (installer, `.sha256`, `whats-new.json`); `CHANGELOG.md` is copied
   in and must hold the entry.
4. `publish-release.ps1 -WhatIf` must pass; then `publish-release.ps1` uploads and verifies `/v1/<app>/latest`.
5. `exo-site`: `npm run build` (it reads the version the mirror now serves) and `npx cf@1.0.0 deploy --no-provision`.
6. Live check: `updates.getexo.app/v1/<app>/latest` names the tag, `getexo.app/download/` shows the version, and
   `getexo.app/<app>/changelog` has the entry.

The version bump is left uncommitted; commit and tag it yourself. Nothing is pushed, tagged or made into a GitHub release.
`-WhatIf` runs the preflight and the site's tests and prints every step, with the checks that would fail (the plan still
prints); it changes, builds, uploads, deploys and posts nothing. `cloud\updates\test\release.test.mjs` tests the checks on
throwaway repos (`npm test` here runs it).

## At each release

The release steps are one script: `release.ps1` runs them all, and `publish-release.ps1` is its upload step, which uploads and verifies. Run it with `-WhatIf` first: it
checks the files and prints the plan, and uploads, deletes and verifies nothing.

```powershell
# app: launcher | cinema; tag: vX.Y.Z; dir: the folder holding the three release files
pwsh -File cloud\updates\publish-release.ps1 -App cinema -Tag v0.1.1 -Dir artifacts            # the dry run (the default)
pwsh -File cloud\updates\publish-release.ps1 -App cinema -Tag v0.1.1 -Dir artifacts -Publish
# Manual fallback for Exo Launcher (same R2 S3 credentials):
pwsh -File cloud\updates\publish-release.ps1 -App launcher -Tag v0.1.0 -Dir artifacts -Publish
```

It checks that the three files are in the folder, that the `.sha256` is the installer's SHA-256, that `whats-new.json` is
for the tag, that the tag isn't older than the one served now, and that `<app>/<tag>/` does not already hold any of the three
with other bytes. Identical files are reused, or uploaded again with the same bytes if they lack epoch metadata.
Then, in this order, so no app is ever offered a release that is not fully there:

1. it uploads the three files to `<app>/<tag>/`;
2. it checks them through `updates.getexo.app` by tag: each answers 200 with no redirect, the served installer's SHA-256 and
   size are the local ones, the `.sha256` names the same hash, `whats-new.json` is for the tag. A failure stops here, with
   `<app>/latest.json` never touched;
3. only then it writes `<app>/latest.json` (schema 2, with each file's size and SHA-256) and checks that `/v1/<app>/latest`
   names the tag with `epoch >= 2` and matching `checks`. If it doesn't, the `latest.json` from before the run is put back. Just before the
   write it reads `<app>/latest.json` from the bucket; when that already names a newer tag (another run published it
   meanwhile) it stops and leaves it alone;
4. when `-Dir` holds the app's `CHANGELOG.md`, it uploads it to `<app>/CHANGELOG.md` and checks `/v1/<app>/changelog`.

With `-Payload <app folder>` the release can also be installed file by file (file-level updates; the design, the cases it
covers and the measured results are in `misc\updates\file-level-updates.md` in the Exo folder). `-Dir` must then hold the
`payload-manifest.json` the build wrote, and the folder must be exactly what that list says. Between steps 2 and 3:

- each distinct file is asked for with a HEAD at `/v1/<app>/file/<sha256>`; those not served yet are gzipped and uploaded
  to `<app>/files/<sha256>.gz`, several at once (`-UploadsAtOnce`), so a release uploads only what changed;
- each upload is read back through the address and must unpack to its SHA-256;
- the file list goes to `<app>/<tag>/payload-manifest.json` last and is checked at `/v1/<app>/payload/<tag>`. An app only
  starts a file-level update once the list is there, so files without a list are harmless and a list never comes first.

A failure in this part is a warning, never a failed release: the list is not left published and the apps use Setup for
that version. `release.ps1` passes `-Payload` by itself when the build wrote the list (`-SetupOnly` leaves it out).
`test/publish-payload.test.mjs` runs it against the real Worker over a folder (`test/fixtures/local-service.mjs`, which
also serves a walk-through on this PC: `node test/fixtures/local-service.mjs <bucket folder> [port]`).

Without `-Publish` it is the dry run: the checks and the plan, nothing uploaded. It prints PASS or FAIL and exits 1 on FAIL;
putting the old `latest.json` back is tried three times. `EXO_TEST_CF`, `EXO_TEST_WRANGLER`, `EXO_TEST_UPDATES_BASE` and `EXO_TEST_R2_S3_ENDPOINT` (the test's stand-ins) are refused
unless `-TestRun` is passed, so one left in a shell fails the run. `test/publish.test.mjs` runs the script against a folder standing in for R2 and a
local server standing in for the Worker: the order, a bad served file, a latest that never moves, and a tag that already
holds another build.
Copy the app's `CHANGELOG.md` into `-Dir` at every release. The Changelog page shows whatever was uploaded last: a release
without the file leaves the previous list on getexo.app.

Older tags are kept unless asked for: after the new release verifies, `-PruneOlder -OlderTag v3.24.0` revokes downloads
for the named tag, waits 120 seconds for fills that started while it was current, and deletes the tag's objects, fill
locks and old records. It then lists the tag again and reports and deletes any objects that reappeared. Content-addressed
files shared by releases are kept.

## Where a launcher release comes from (`src/github.js`)

The Worker reads both apps directly from GitHub. These examples use Launcher. Players' PCs still ask only this
address: every URL the Worker hands out is on it, and GitHub is asked by the Worker, never by an app. Downloads for
historical tags are served only from R2; an absent object returns 404 `no-store`. If a fill for a current-release download is already in progress, the Worker
returns `503` with `Retry-After: 5` and `Cache-Control: no-store`.

**The newest release.** `GET https://api.github.com/repos/UhhErix/Exo-Launcher/releases/latest` (public, no token), at most
once every five minutes across all of Cloudflare: R2 `_github/launcher.json` holds when GitHub was last asked, its ETag (the
next ask is conditional, and GitHub doesn't count a 304 against its limit of 60 an hour per address) and the release it named;
each edge keeps that answer five minutes, and past them answers with it once more while it asks again in the background. Only
the request holding the lease `_github/launcher.lease` (an R2 conditional write, taken over after 30 seconds) asks; the others
answer with the last release, so many edges at once still make one request. Cron waits briefly for the lease holder's
recorded answer so it can promote on the same tick. A failed ask counts as a check too. Drafts, pre-releases and tags
that aren't `vX.Y.Z` are never a release.

**Offering it.** When GitHub names a newer tag than `launcher/latest.json`, the Worker checks it and writes it (`promote`):

- `ExoLauncher-<version>-Setup.exe` (or `ExoLauncher-Setup.exe`) and its `.sha256` are attached; the `.sha256` names the
  installer and its hash, and GitHub's own size and SHA-256 for the installer (the asset's `digest`) agree with it (a release
  whose installer has no digest is refused: that is the one check that doesn't come from the release's own files);
- the tag's `apps/launcher/VERSION` (read through raw.githubusercontent.com at the tag) is the version, and its `CHANGELOG.md`
  has the `## <version>` entry;
- What's New is the release's `whats-new.json` asset (held to GitHub's digest), else the version's entry in the tag's
  `apps/launcher/contracts/whats-new.json` (written as `JSON.stringify(entry, null, 2)`);
- with `files.json` and `files.pack` attached: `files.json` held to GitHub's digest, and the pack's SHA-256 from a
  `files.pack.sha256` asset (`"<hash>  files.pack"`), else from files.json's own `"pack": { "size", "sha256" }`, agreeing with
  GitHub's digest of `files.pack`. A `"version"` in files.json must be the tag's.

Then it writes `launcher/<tag>/ExoLauncher-Setup.exe.sha256` (`"<hash>  ExoLauncher-Setup.exe"`, the name the app asks for),
`whats-new.json` and `files.json`, each only if R2 doesn't hold it already (a tag's files are never replaced; a `.sha256` there
that names another hash refuses the release), then `launcher/latest.json`, written only if it is still the copy just read (an
R2 conditional write on its ETag; otherwise it reads again and compares), so two promotions at once never move it to the older
tag; then `launcher/CHANGELOG.md`, unless the one there is for a newer tag (its `customMetadata.tag`). Any failed check leaves the mirror's release offered, with a warning.
The offered version never moves backwards: to pull a bad release, publish a fixed newer one.

### Exo Browser (`/v1/browser`)

Exo Browser has no GitHub source. Its releases go up only with `publish-release.ps1 -App browser` (`ExoBrowser-Setup.exe`,
its `.sha256` and `whats-new.json`), and the Worker serves `browser/latest.json` and the tag's three files from R2 and asks
nobody else. It is checked like Cinema: a schema-2 pointer with epoch 2, and epoch-2 metadata on the pointer and on every file.
Until the first upload, `/latest` answers 503 and downloads 404, both `no-store`. Cron leaves it alone.
`test/browser-feed.test.mjs` covers it.

### First release (`0.1.0`) and epoch-2 retirement of the pre-reset line

Exo Launcher (`/v1/launcher`) and Exo Cinema (`/v1/cinema`) each restart at Beta `v0.1.0` on **epoch 2**.
The cutover for both is `2026-12-01T00:00:00Z`. This retires the November 29 releases through Launcher `v4.1.0`
and Cinema `v1.6.0` by release identity, not by major version.

- `compactRelease()` rejects missing, invalid or pre-cutover GitHub `published_at` values. Publish a fresh stable
  release; editing a pre-reset release does not reset its publication date. Unstamped GitHub records in R2 and at the edge are ignored.
- The Worker stamps numeric `"epoch": 2` on `<app>/latest.json` and `/v1/<app>/latest`, and string
  `customMetadata.epoch = "2"` on every `<app>/*` object it writes to R2. `CHANGELOG.md` also carries `customMetadata.tag`.
- A retired `/latest` is unavailable (503 `no-store`); retired `/download/<tag>/<file>`, `/payload/<tag>`,
  `/changelog` and `/file/<sha256>` objects return 404 `no-store`. Cinema refuses these objects without contacting
  GitHub. An empty mirror can promote on demand. With a retired Cinema pointer still in R2, the scheduled refresh
  replaces it by conditional write; polling alone will not refresh that pointer.
- `supersedes()` lets epoch 2 replace a leftover record or an empty bucket. Within epoch 2 it compares numeric
  versions (`0.1.0 → 0.1.1 → 1.0.0 → 1.10.0 → 4.2.0`). No major version is reserved.
- `CACHE_SCHEMA` separates old edge entries from the current feeds. Validators include the app, epoch, tag and
  a digest of the response bytes (`"launcher-e2-…"`, `"cinema-e2-…"`).
- Launcher's `AppUpdateService` and `Install-ExoLauncher.ps1`, and Cinema's `AppUpdater.ReadLatest`, require `epoch >= 2`.

**Cinema rollout:** Deploy the Worker first. Publish a new stable `v0.1.0` on `UhhErix/Exo-Cinema` with
`ExoCinema-Setup.exe` and its `.sha256`. The Worker reads `VERSION` and `CHANGELOG.md` at the repository root,
and `whats-new.json` from the release or `src/ExoCinema/wwwroot/whats-new.json` at the tag. After cron runs, verify
`/v1/cinema/latest` names `cinema`, `v0.1.0` and numeric epoch 2. The manual S3 fallback above also works; use
`-AllowReset` if the old address still names a higher pre-reset version. This cannot roll back an epoch-2 release.

**Launcher rollout:** Safe order of operations to launch `0.1.0` (safe at every intermediate step, even if paused between steps):
1. **Deploy the epoch-2 `exo-updates` Worker first.** In a local checkout/copy of this folder, replace every placeholder in `cloudflare.config.ts` with the live settings shown in [Deploying](#deploying): `MIRROR: bindings.r2({ name: "exo-releases" })`, `domains: ["updates.getexo.app"]`, and `triggers: [triggers.scheduled({ schedule: "*/15 * * * *" })]` (import `triggers` from `"cf/config"`). Set `CLOUDFLARE_ACCOUNT_ID` and a read-only `CLOUDFLARE_API_TOKEN`, then run `npm run build && npm run deploy`. The deploy script runs `check-deploy.mjs`, which refuses placeholders or any binding target different from the live Worker, and then runs `cf deploy --no-provision`. **Never run `cf deploy` against the committed placeholder config.** Immediately upon deploy, `CACHE_SCHEMA = 5` drops any cached legacy `/v1/launcher/latest`, every leftover pre-epoch-2 R2 object answers 503/404 `no-store`, and pre-cutover GitHub releases can no longer be ingested or promoted by requests or cron.
2. **Delete all legacy GitHub releases and tags** on `UhhErix/Exo-Launcher` (`v3.26.0`–`v3.31.4`, `v4.0.0`, `v4.1.0`, and any older `v1.*`/`v2.*`/`v3.*` releases or tags).
3. **Clear every legacy Launcher key/prefix in R2 bucket `exo-releases`.** Run these commands from this folder with `CLOUDFLARE_ACCOUNT_ID`, `R2_ACCESS_KEY_ID`, and `R2_SECRET_ACCESS_KEY` set. They use the branch's SigV4 S3 helper, which preserves literal `/` in keys; do **not** substitute `cf r2 objects delete` or `bulk-delete` (cf 1.0.0 silently misses slash keys). Each single-object delete verifies absence by listing, and each prefix delete re-lists the prefix and exits nonzero unless it is empty. Leave `cinema/*`, `cache/*`, `_watch/*`, `_mirror/manifest.json`, `_github/cinema.*`, and `_fill/cinema/*` untouched:
   ```powershell
   node r2-s3.mjs delete --bucket exo-releases --key launcher/latest.json
   node r2-s3.mjs delete --bucket exo-releases --key launcher/CHANGELOG.md
   node r2-s3.mjs delete --bucket exo-releases --key _github/launcher.json
   node r2-s3.mjs delete --bucket exo-releases --key _github/launcher.lease
   node r2-s3.mjs delete-prefix --bucket exo-releases --prefix launcher/v1.
   node r2-s3.mjs delete-prefix --bucket exo-releases --prefix launcher/v2.
   node r2-s3.mjs delete-prefix --bucket exo-releases --prefix launcher/v3.
   node r2-s3.mjs delete-prefix --bucket exo-releases --prefix launcher/v4.
   node r2-s3.mjs delete-prefix --bucket exo-releases --prefix launcher/files/
   node r2-s3.mjs delete-prefix --bucket exo-releases --prefix _fill/launcher/
   ```
   This removes every legacy tag directory's installers, `.sha256`, `whats-new.json`, `files.json`, `files.pack`, `delta.exopack*`, `full.exopack*`, and `payload-manifest.json`, plus legacy content-addressed files and copy locks. Then perform the mandatory independent zero-object check; all three commands must print `"count": 0`. Any remaining object makes a command exit 1: **stop here and do not proceed to Step 4 or Step 5**.
   ```powershell
   node r2-s3.mjs assert-empty --bucket exo-releases --prefix launcher/
   node r2-s3.mjs assert-empty --bucket exo-releases --prefix _github/launcher
   node r2-s3.mjs assert-empty --bucket exo-releases --prefix _fill/launcher/
   ```
4. **Build release artifacts** from `apps/launcher`: `pwsh -File tools\Build-Release.ps1` (writes `artifacts\ExoLauncher-Setup.exe`, `.sha256`, `whats-new.json`, `files.json`, `files.pack`, `ExoLauncher-win-x64.zip`).
5. **Publish `v0.1.0` on GitHub** as a **fresh**, regular (non-draft, non-prerelease) release on `UhhErix/Exo-Launcher` with `ExoLauncher-Setup.exe`, `ExoLauncher-Setup.exe.sha256`, `whats-new.json`, `files.json`, and `files.pack` attached (or run `pwsh -File tools\Build-Release.ps1 -Release v0.1.0` after creating the release with the installer + `.sha256`). **Never repurpose, edit, re-tag, or un-mark a release or pre-release that was already published before `2026-12-01T00:00:00Z`**: GitHub preserves its original `published_at`, so `compactRelease()` will reject it with 503 (a draft created before Dec 1 and published on/after Dec 1 gets the publish timestamp and passes). The Worker promotes `v0.1.0` automatically on `GET /v1/launcher/latest` or the next cron tick, stamping `epoch: 2` on `launcher/latest.json` and `customMetadata.epoch = "2"` on every mirrored object. Note: if a request hit `/v1/launcher/latest` between Steps 3 and 5 (writing `{ release: null }` into `_github/launcher.json`), automatic promotion waits up to `CHECK_SECONDS` (5 minutes) unless `_github/launcher.json` is deleted or 5 minutes elapse. *(GitHub promotion is the primary path for Launcher; for manual fallback when GitHub is unavailable, `publish-release.ps1 -App launcher -Publish` uploads via R2's S3-compatible API using `CLOUDFLARE_ACCOUNT_ID`, `R2_ACCESS_KEY_ID`, and `R2_SECRET_ACCESS_KEY`, stamps `customMetadata.epoch = "2"` on every object plus `customMetadata.tag = "<tag>"` on `launcher/CHANGELOG.md`, verifies `epoch >= 2` on `/v1/launcher/latest`, and accepts `-AllowReset` over a leftover legacy manifest.)*

**The installer and the pack.** They are copied from the release into R2 (`fill`): when a release is first offered (in the
background), on every cron tick until they are there, and on any download R2 can't answer yet. R2 checks the SHA-256 as it
stores the bytes (`put`'s `sha256` option, with the length fixed to GitHub's size), the stored object is checked again, and a
copy that doesn't match is deleted, so it is never served. An object already there is never overwritten, and one copy at a time
runs per file (`_fill/<key>`, taken over after ten minutes). A download R2 can't answer yet is passed through from the GitHub
asset, the one byte range asked for included, with `Cache-Control: no-store` and no ETag (so no client resumes against it);
every later request is R2's, with byte ranges. The two copies are separate streams rather than one tee, so a slow player's
download never makes the Worker hold the rest of a 200 MB file in memory.

**GitHub down.** `/v1/launcher/latest` answers from `launcher/latest.json` and every download from R2, as before. A file R2
doesn't hold for a tag GitHub can't be asked about answers 404 (`no-store`).

**File-level update (`files.json`, `files.pack`).** The app reads `files.filesJson` from `/v1/launcher/latest`, then asks
`/v1/launcher/download/<tag>/files.pack` for one byte range per changed file. `files.json` is served whole; its format is the
release side's (`feat/delta-updates`), and the Worker only reads its optional `version` and `pack` header.

**Not lazy:** `/v1/cache/` is filled by `cache-mirror.mjs` for pinned downloads and the scheduled cache watch for vendor
releases and DLSS Swapper archives. Cache requests read R2 directly. Exo Cinema is unchanged too: its
releases still go up with `publish-release.ps1`.

`test/github.test.mjs` covers the manifest, the checks above, the five-minute check, the copy and its SHA-256, never-replace,
GitHub down, byte ranges and the file-level update, with GitHub, R2 and the edge stood in for.

## Deploying

The committed `cloudflare.config.ts` deliberately contains `replace-with-bucket-name`. **Never run `cf deploy`, `npx cf deploy`, or `npm run deploy` against that placeholder config:** cf 1.0.0 otherwise defaults to provisioning resources and can create an empty bucket and rebind the live Worker. In a local checkout/copy, fill in the live settings with the exact `cf/config` field names:

```ts
import { bindings, defineConfig, triggers } from "cf/config";

export default defineConfig({
	domains: ["updates.getexo.app"],
	triggers: [triggers.scheduled({ schedule: "*/15 * * * *" })],
	worker: {
		// Keep the committed name, compatibilityDate, entrypoint, workersDev,
		// previewUrls and observability settings unchanged.
		env: {
			SIGNAL: bindings.analyticsEngineDataset({ name: "exo_signal" }),
			MIRROR: bindings.r2({ name: "exo-releases" }),
		},
	},
});
```

Set `CLOUDFLARE_ACCOUNT_ID` and `CLOUDFLARE_API_TOKEN` (the check needs only Workers Scripts Read), then run `npm run build && npm run deploy` from this folder with the owner's OK. `npm run deploy` first runs `node check-deploy.mjs`: it resolves this same TypeScript config, refuses any remaining placeholder, and makes a read-only `GET /accounts/<account>/workers/scripts/exo-updates/settings` request to refuse any binding whose type or target differs from the live Worker. Its error prints the exact `MIRROR: bindings.r2({ name: "..." })` or `SIGNAL: bindings.analyticsEngineDataset({ name: "..." })` value that preserves the live target. Only after those checks pass does it run `cf deploy --no-provision`, so cf cannot create a missing resource. `wrangler.config.ts` keeps `sendMetrics: false` for the Wrangler bundler.

Deploy the epoch-aware Worker before publishing the new releases. Omitting `domains` and `triggers` would leave the current live routes and cron alone, but the explicit live additions above are preferred so the local resolved config documents what production uses.

Last deployed: version `652941e4-e735-402c-9870-fa5fb1b84cf8` (2026-11-19, the GitHub reader, `src/github.js`, with the
review's fixes: the check lease, the conditional pointer write, the owed card, the required installer digest). It replaced
`b6b10016-b31e-4ebe-a506-4fd02af10a65` of the same day (the reader without those fixes), which replaced
`365af797-4e64-4299-9b3b-42edfa87cbb2` of 2026-11-14 (the code of `021b878`, byte for byte). Checked live after each:
`/v1/launcher/latest` byte-identical to before (v3.26.0, the same ETag, a 304 for it, also on the workers.dev name); the installer
by HEAD and GET (200, 212,673,653 bytes, SHA-256 `4dab24d7…a0b8`, the same R2 ETag), a byte range with `If-Range` (206, the same
bytes), the `.sha256`, `whats-new.json` (18 items) and `/v1/launcher/changelog` byte-identical; `/v1/cinema/latest` and
`/v1/advisories.json` 200; `files.pack` for 3.26.0 and a `.sig` 404; `POST /v1/launcher/announce` with no body 400;
`_github/launcher.json` in R2 records the check (GitHub answered, v3.26.0). The bindings (R2 and six Discord secrets) and the
cron are unchanged. `CACHE_SCHEMA` 4.

Before that: version `5fc7bfe7-666a-4c91-bbc0-ccd24a2f8e1f` (2026-11-09, release/3.25.0 base plus the `/v1/cache/` route; the
version before it, `45905582-35b0-4e7e-85c9-5ee635e144b3` of 2026-11-07, is the live release/3.25.0 code with the Discord card).
Checked live after it: all 30 pinned binaries (HEAD and GET 200, size and SHA-256 match, immutable cache header, no redirect),
7 folder listings and 7 tag commits (match), 12 licence files (size and SHA-256 match), and `/v1/launcher/latest`,
`/v1/advisories.json`, `/v1/launcher/changelog`, `POST /v1/launcher/announce` (400 with no body) unchanged. An app-file path and a
folder path through `/v1/cache/` answer 404. `CACHE_SCHEMA` 3. The deployed versions still have the `.sig` route this
code removed (no release ever had a `.sig`, so nothing served changes).

## Error counters

Three Workers (updates, reports, covers; `src/signal.js` is the same file in each, and `test/signal.test.mjs` fails when the copies differ) count what they answer, so a Worker that starts failing shows up without any log. Logs stay off.

- **What is counted:** one Analytics Engine data point (binding `SIGNAL`, dataset `exo_signal`) per counted request: `blob1` the Worker, `blob2` the route from the Worker's fixed list (updates: `latest`, `download`, `changelog`, `payload`, `file`, `cache`, `health`, else `other`), `blob3` the status class (`2xx`, `3xx`, `4xx`, `5xx`; a Worker that threw is `5xx`), `double1` the weight, and the Worker's name as the index. Nothing else: no address, user agent, path, query, tag or install ID.
- **Sampling:** the free plan takes 100,000 data points a day for the whole account. A 2xx or 3xx is written one time in 100 (weight 100), a 4xx one in 5 (weight 5), every 5xx (weight 1). Read counts as `SUM(_sample_interval * double1)` (Analytics Engine samples too, by its own `_sample_interval`), never `COUNT()`.
- **Daily self-test:** the reports Worker's 04:20 UTC cron asks `/health` on updates, reports and covers (`src/selftest.js`) and writes one data point per target under Worker `selftest` (route = target, class = the answer's status class, or `err` when it did not answer in 10 s). The reports Worker probes its own address in-process, and the other two over their custom domains. A Worker killed before it can answer (a CPU-limit or startup failure) is not counted by its own counters; only this self-test sees it.
- **Reading it:** the SQL API (`POST /accounts/<id>/analytics_engine/sql`, token with Account Analytics Read), for example `SELECT blob1 AS worker, blob2 AS route, blob3 AS class, SUM(_sample_interval * double1) AS n FROM exo_signal WHERE timestamp > NOW() - INTERVAL '1' DAY GROUP BY worker, route, class ORDER BY n DESC`. Counts are kept three months.
- **Deploy:** the dataset is created by the first write. Deploy from a local copy of `cloudflare.config.ts` that carries the live settings (bucket, KV and D1 ids, crons), as above; the repository's file has placeholders.
