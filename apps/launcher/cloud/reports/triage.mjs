#!/usr/bin/env node
/**
 * Read crash groups and their samples, or retrieve a Report a problem submission from R2. Uses wrangler's own login.
 * Older Discord alerts give only the date and filename; those references are resolved through crash_index.
 *
 *   node triage.mjs                          the last 2 days, every app, most reports first
 *   node triage.mjs --days 7 --app launcher  a week of Exo Launcher
 *   node triage.mjs --version 3.26.0         one version
 *   node triage.mjs --show 3                 also print the newest sample of the top 3 groups
 *   node triage.mjs --report <key>           print the user report identified by the key in Discord
 */
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const WRANGLER = 'wrangler@4.169.0'
const arg = (name, fallback) => { const at = process.argv.indexOf('--' + name); return at > -1 ? process.argv[at + 1] : fallback }
const run = (args) => execFileSync('npx', ['-y', WRANGLER, ...args], { encoding: 'utf8', shell: process.platform === 'win32', stdio: ['ignore', 'pipe', 'pipe'] })
const query = (statement) => {
  const out = run(['d1', 'execute', 'exo-telemetry', '--remote', '--json', '--command', JSON.stringify(statement)])
  return JSON.parse(out.slice(out.indexOf('[')))[0]?.results ?? []
}

function resolveReportKey(locator) {
  const scoped = /^(\d{4}-\d{2}-\d{2})\/(?:user-)?[0-9a-f-]{36}\.json$/.exec(locator)
  if (!scoped) return locator
  const suffix = '/' + locator
  const [match] = query(`SELECT r2_key FROM crash_index WHERE received_day = '${scoped[1]}' AND substr(r2_key, -${suffix.length}) = '${suffix}' LIMIT 1`)
  return match?.r2_key
}

function readReport(locator) {
  const key = resolveReportKey(locator)
  if (!key) throw new Error('Report has expired or was deleted')
  const dir = mkdtempSync(join(tmpdir(), 'exo-triage-'))
  try {
    const file = join(dir, 'report.json')
    run(['r2', 'object', 'get', `exo-crash-reports/${key}`, '--remote', '--file', file])
    return JSON.parse(readFileSync(file, 'utf8'))
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}

function showCrashGroups() {
  const days = Math.max(1, Math.min(90, Number(arg('days', 2)) || 2))
  const app = arg('app', null)
  const version = arg('version', null)
  const show = Math.max(0, Math.min(10, Number(arg('show', 0)) || 0))
  if (app && !/^(launcher|cinema|browser)$/.test(app)) throw new Error('--app is launcher, cinema or browser')
  if (version && !/^\d{1,4}\.\d{1,4}\.\d{1,4}$/.test(version)) throw new Error('--version is like 3.26.0')

  const since = new Date(Date.now() - (days - 1) * 86_400_000).toISOString().slice(0, 10)
  // The filters are checked above against fixed shapes, so they are safe to put in the statement (wrangler takes no parameters).
  const where = [`day >= '${since}'`, app ? `app = '${app}'` : null, version ? `version = '${version}'` : null].filter(Boolean).join(' AND ')
  const sql = `SELECT app, version, error_type, SUM(count) AS reports, MIN(day) AS first, MAX(day) AS last, MAX(sample_key) AS sample FROM crash_days WHERE ${where} GROUP BY app, version, error_type ORDER BY reports DESC LIMIT 50`
  const rows = query(sql)
  if (!rows.length) { console.log(`No crash reports since ${since}.`); return }

  console.log(`Crash reports since ${since}${app ? `, ${app}` : ''}${version ? ` ${version}` : ''}:\n`)
  for (const row of rows) console.log(`${String(row.reports).padStart(6)}  ${row.app} ${row.version}  ${row.error_type}  (${row.first === row.last ? row.first : `${row.first} to ${row.last}`})`)

  for (const row of rows.slice(0, show)) {
    try {
      const report = readReport(row.sample)
      console.log(`\n--- ${row.app} ${row.version} ${row.error_type} (Windows ${report.osBuild})\n${report.excerpt}`)
    } catch {
      console.log(`\n--- ${row.app} ${row.version} ${row.error_type}: its sample has expired (reports are kept 30 days)`)
    }
  }
}

if (process.argv.includes('--report')) {
  const locator = arg('report')
  if (!/^(?:reports\/)?(?:[0-9a-f-]{36}\/)?\d{4}-\d{2}-\d{2}\/user-[0-9a-f-]{36}\.json$/.test(locator)) {
    throw new Error('--report needs the R2 key or date/user-<id>.json reference from the support alert')
  }
  console.log(JSON.stringify(readReport(locator), null, 2))
} else {
  showCrashGroups()
}
