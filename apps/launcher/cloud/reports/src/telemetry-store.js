import { limits, telemetryLimits as L } from './limits.js'

const HOUR_MS = 60 * 60 * 1000
const DAY_MS = 24 * HOUR_MS
const TOMBSTONE_MS = limits.keepDays * DAY_MS
const DELETE_SWEEP_MS = 7 * DAY_MS

export const utcDay = (ms) => new Date(ms).toISOString().slice(0, 10)

const INSERT_EVENTS = `INSERT INTO events (received_day, received_at, app, version, channel, install_id, session_id, ts, event, props_json)
  SELECT ?, ?, json_extract(e.value, '$.app'), json_extract(e.value, '$.version'), json_extract(e.value, '$.channel'),
    json_extract(e.value, '$.install_id'), json_extract(e.value, '$.session_id'), json_extract(e.value, '$.ts'),
    json_extract(e.value, '$.event'), json_extract(e.value, '$.props_json')
  FROM json_each(?) AS e
  WHERE NOT EXISTS (SELECT 1 FROM telemetry_deletes d
    WHERE d.install_id = json_extract(e.value, '$.install_id') AND (d.deleting = 1 OR d.deleted_at >= ?))`

export async function insertEvents(db, rows, now) {
  if (!rows.length) return []
  const args = [utcDay(now), now, JSON.stringify(rows), now - TOMBSTONE_MS]
  const first = rows[0].install_id
  if (rows.every((row) => row.install_id === first)) {
    const result = await db.prepare(INSERT_EVENTS).bind(...args).run()
    return Number(result?.meta?.changes) ? [] : [first]
  }
  const { results } = await db.prepare(`${INSERT_EVENTS} RETURNING install_id`).bind(...args).all()
  const refused = new Set(rows.map((row) => row.install_id))
  for (const row of results) refused.delete(row.install_id)
  return [...refused]
}

export async function recordInstallDelete(db, installId, now) {
  await db.prepare(
    'INSERT INTO telemetry_deletes (install_id, deleted_at, deleting) VALUES (?, ?, 0) '
    + 'ON CONFLICT (install_id) DO UPDATE SET deleted_at = MAX(telemetry_deletes.deleted_at, excluded.deleted_at), deleting = 0',
  ).bind(installId, now).run()
}

export async function isInstallDeleted(db, installId, now) {
  const row = await db.prepare(
    'SELECT 1 AS deleted FROM telemetry_deletes WHERE install_id = ? AND (deleting = 1 OR deleted_at >= ?)',
  ).bind(installId, now - TOMBSTONE_MS).first()
  return row !== null && row !== undefined
}

export async function deletedInstalls(db, ids, now) {
  if (ids.length === 1) return await isInstallDeleted(db, ids[0], now) ? ids : []
  const { results } = await db.prepare(
    'SELECT install_id FROM telemetry_deletes WHERE install_id IN (SELECT value FROM json_each(?)) AND (deleting = 1 OR deleted_at >= ?)',
  ).bind(JSON.stringify(ids), now - TOMBSTONE_MS).all()
  return results.map((row) => row.install_id)
}

export async function recentTombstones(db, now) {
  const { results } = await db.prepare(
    'SELECT install_id, deleting FROM telemetry_deletes WHERE deleted_at >= ? OR deleting = 1 ORDER BY deleted_at, install_id',
  ).bind(now - DELETE_SWEEP_MS).all()
  return results
}

export async function convertLegacyDelete(db, installId, now) {
  await db.prepare(
    'UPDATE telemetry_deletes SET deleted_at = MAX(deleted_at, ?), deleting = 0 WHERE install_id = ? AND deleting = 1',
  ).bind(now, installId).run()
}

const CLAIM_EVENTS = `INSERT INTO install_hours (install_id, hour, n)
  SELECT ?, ?, ? WHERE NOT EXISTS (SELECT 1 FROM telemetry_deletes d WHERE d.install_id = ? AND (d.deleting = 1 OR d.deleted_at >= ?))
  ON CONFLICT (install_id, hour) DO UPDATE SET n = n + excluded.n
  WHERE install_hours.n + excluded.n <= ? RETURNING n`

const hourBucket = (ms) => Math.floor(ms / HOUR_MS) * HOUR_MS

export async function claimInstallEvents(db, installId, now, incoming) {
  if (incoming > L.eventsPerInstallHour) return false
  const row = await db.prepare(CLAIM_EVENTS).bind(installId, hourBucket(now), incoming, installId, now - TOMBSTONE_MS, L.eventsPerInstallHour).first()
  return row !== null && row !== undefined
}

export async function claimBatch(db, counts, now) {
  if (counts.size === 1) {
    const [id, n] = counts.entries().next().value
    return await claimInstallEvents(db, id, now, n) ? counts : new Map()
  }
  const { results } = await db.prepare(`INSERT INTO install_hours (install_id, hour, n)
    SELECT e.key, ?, e.value FROM json_each(?) AS e
    WHERE e.value <= ? AND NOT EXISTS (SELECT 1 FROM telemetry_deletes d
      WHERE d.install_id = e.key AND (d.deleting = 1 OR d.deleted_at >= ?))
    ON CONFLICT (install_id, hour) DO UPDATE SET n = n + excluded.n
    WHERE install_hours.n + excluded.n <= ? RETURNING install_id`)
    .bind(hourBucket(now), JSON.stringify(Object.fromEntries(counts)), L.eventsPerInstallHour, now - TOMBSTONE_MS, L.eventsPerInstallHour).all()
  return new Map(results.map(({ install_id }) => [install_id, counts.get(install_id)]))
}

export async function releaseBatch(db, counts, now) {
  if (!counts.size) return
  const hour = hourBucket(now)
  const amounts = JSON.stringify(Object.fromEntries(counts))
  await db.batch([
    db.prepare(`UPDATE install_hours SET n = n - e.value FROM json_each(?) AS e
      WHERE install_id = e.key AND hour = ?`).bind(amounts, hour),
    db.prepare(`DELETE FROM install_hours WHERE hour = ? AND n <= 0
      AND install_id IN (SELECT key FROM json_each(?))`).bind(hour, amounts),
  ])
}

export async function pruneInstallHours(db, now) {
  await db.prepare('DELETE FROM install_hours WHERE hour < ?').bind(hourBucket(now - 2 * DAY_MS)).run()
  await db.prepare('DELETE FROM telemetry_deletes WHERE deleted_at < ? AND deleting = 0').bind(now - TOMBSTONE_MS).run()
}

export async function deleteInstall(db, installId) {
  await db.prepare('DELETE FROM events WHERE install_id = ?').bind(installId).run()
  await db.prepare('DELETE FROM install_hours WHERE install_id = ?').bind(installId).run()
}

export async function runRetention(db, now) {
  const cutoff = utcDay(now - L.keepDays * DAY_MS)
  const { results } = await db
    .prepare('SELECT DISTINCT received_day AS day FROM events WHERE received_day < ? ORDER BY received_day LIMIT ?')
    .bind(cutoff, L.retentionDaysPerRun)
    .all()
  for (const { day } of results) {
    await db.batch([
      db
        .prepare(
          `INSERT INTO aggregates (day, app, version, event, count, installs)
           SELECT received_day, app, version, event, COUNT(*), COUNT(DISTINCT install_id)
           FROM events WHERE received_day = ? GROUP BY received_day, app, version, event`,
        )
        .bind(day),
      db.prepare('DELETE FROM events WHERE received_day = ?').bind(day),
    ])
  }
  return results.length
}
