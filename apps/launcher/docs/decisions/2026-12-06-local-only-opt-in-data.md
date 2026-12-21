# Exo keeps your data on your PC and sends it only if you say so

- Decided by: owner, 2026-12-06
- Status: in force; supersedes [2026-11-09](2026-11-09-telemetry-always-on.md)
- Rule: AGENTS.md › Hard stops (consent); PRIVACY.md › Usage data, crash reports and diagnostic logs

Exo has no account. Signing in to a store, Discord or music signs in to that service only: there is no Exo profile, no sync between PCs, no devices list, no export and no passkeys. Everything Exo knows about your games stays in this PC's app folder.

Usage data, crash reports and diagnostic logs are off on a new install. The first-run setup asks once, on one card, and every answer can be changed later in Settings › About › Privacy. With the switches off nothing is queued, posted or kept: the usage queue is dropped, a crash report is not built, and nothing is written for the next start. Usage data is a batch of app events under a random install ID, never an account, a name or hardware. A crash report is the error, its scrubbed text and this PC's Windows build.

Diagnostic logs have no separate upload, so the third switch decides only whether a crash report may carry the scrubbed log excerpt that explains it. The log itself stays on this PC, where Open logs shows it. Delete my data still removes the install ID, the queued batch and the reports kept for another start.

Third-party analytics stay banned.
