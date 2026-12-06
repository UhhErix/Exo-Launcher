# Telemetry and crash reports are always on

**Superseded 2026-12-06:** data collection is fully opt-in now (usage data, crash reports and diagnostic logs are off by default and sent only after the player turns them on). Kept for history; do not follow it.

- Decided by: owner, 2026-11-09
- Status: superseded 2026-12-06 by [2026-12-06](2026-12-06-local-only-opt-in-data.md); replaced the opt-in of 3.25 until then
- Rule: AGENTS.md › Hard stops (consent)

Exo's own app telemetry and crash reports are essential data, so every install sends them, with no switch. They stay anonymous: a random install ID, schema-checked and scrubbed on the PC, never an account, a name or hardware. PRIVACY.md lists exactly what is sent, and Settings › Privacy keeps What's sent and Delete my data. Third-party analytics stay banned.
