import { limits } from './limits.js'
import { utcDay } from './telemetry-store.js'

const DAY_MS = 24 * 60 * 60 * 1000
const TOMBSTONE_MS = limits.keepDays * DAY_MS
const R2_DELETE_MAX = 1000
const SQL_DELETE_MAX = 50
const PREVIOUS_SCOPED_KEY = "r2_key LIKE install_id || '/%'"

export const installReportPrefix = (installId) => `${limits.prefix}${installId}/`

export async function addCrashIndex(db, installId, r2Key, day, now) {
  const result = await db.prepare(
    'INSERT INTO crash_index (install_id, r2_key, received_day) '
    + 'SELECT ?, ?, ? WHERE NOT EXISTS (SELECT 1 FROM telemetry_deletes d WHERE d.install_id = ? AND (d.deleting = 1 OR d.deleted_at >= ?))',
  ).bind(installId, r2Key, day, installId, now - TOMBSTONE_MS).run()
  return Number(result?.meta?.changes) > 0
}

export async function crashIndexDeleted(db, installId, r2Key, now) {
  const row = await db.prepare(
    'SELECT 1 AS deleted WHERE EXISTS (SELECT 1 FROM telemetry_deletes WHERE install_id = ? AND (deleting = 1 OR deleted_at >= ?)) '
    + 'OR NOT EXISTS (SELECT 1 FROM crash_index WHERE install_id = ? AND r2_key = ?)',
  ).bind(installId, now - TOMBSTONE_MS, installId, r2Key).first()
  return row !== null && row !== undefined
}

export async function removeCrashIndex(db, installId, r2Key) {
  await db.prepare('DELETE FROM crash_index WHERE install_id = ? AND r2_key = ?').bind(installId, r2Key).run()
}

export async function deleteCrashReports(db, bucket, installId) {
  const { results } = await db.prepare('SELECT r2_key FROM crash_index WHERE install_id = ?').bind(installId).all()
  const keys = results.map((row) => row.r2_key)
  for (let at = 0; at < keys.length; at += R2_DELETE_MAX) {
    const batch = keys.slice(at, at + R2_DELETE_MAX)
    await bucket.delete(batch)
    for (let i = 0; i < batch.length; i += SQL_DELETE_MAX) {
      const slice = batch.slice(i, i + SQL_DELETE_MAX)
      const marks = slice.map(() => '?').join(', ')
      await db.prepare(`DELETE FROM crash_index WHERE install_id = ? AND r2_key IN (${marks})`).bind(installId, ...slice).run()
    }
  }
  let deleted = keys.length
  const previousScopedPrefix = `${installId}/`
  for (const prefix of [installReportPrefix(installId), previousScopedPrefix]) {
    let cursor
    do {
      const page = await bucket.list({ prefix, cursor, limit: R2_DELETE_MAX })
      if (page.objects.length > 0) {
        await bucket.delete(page.objects.map(({ key }) => key))
        deleted += page.objects.length
      }
      cursor = page.truncated ? page.cursor : undefined
    } while (cursor !== undefined)
  }
  return deleted
}

export async function pruneCrashIndex(db, bucket, now) {
  const cutoff = utcDay(now - limits.keepDays * DAY_MS)
  await db.prepare(`DELETE FROM crash_index WHERE received_day < ? AND NOT (${PREVIOUS_SCOPED_KEY})`).bind(cutoff).run()
  for (;;) {
    const { results } = await db.prepare(
      `SELECT install_id, r2_key FROM crash_index WHERE received_day < ? AND ${PREVIOUS_SCOPED_KEY} ORDER BY received_day LIMIT ?`,
    ).bind(cutoff, R2_DELETE_MAX).all()
    if (results.length === 0) return
    await bucket.delete(results.map(({ r2_key }) => r2_key))
    await db.prepare(
      'DELETE FROM crash_index WHERE (install_id, r2_key) IN '
      + "(SELECT value ->> 'install_id', value ->> 'r2_key' FROM json_each(?))",
    ).bind(JSON.stringify(results)).run()
  }
}
