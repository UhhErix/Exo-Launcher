import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { checkDeploy } from '../check-deploy.mjs'

const base = fileURLToPath(new URL('..', import.meta.url))
const script = join(base, 'check-deploy.mjs')
const ACCOUNT_ID = '0123456789abcdef0123456789abcdef'

function configFixture(t, { bucket = 'exo-releases', dataset = 'exo_signal', extra = '' } = {}) {
  const root = mkdtempSync(join(base, '.deploy-check-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const configPath = join(root, 'cloudflare.config.ts')
  writeFileSync(configPath, `import { bindings, defineConfig, triggers } from "cf/config";
export default defineConfig({
  domains: ["updates.getexo.app"],
  triggers: [triggers.scheduled({ schedule: "*/15 * * * *" })],
  worker: {
    name: "exo-updates",
    compatibilityDate: "2026-11-18",
    entrypoint: "src/worker.js",
    env: {
      MIRROR: bindings.r2({ name: ${JSON.stringify(bucket)} }),
      SIGNAL: bindings.analyticsEngineDataset({ name: ${JSON.stringify(dataset)} }),${extra}
    },
  },
});
`)
  return configPath
}

const credentials = { CLOUDFLARE_ACCOUNT_ID: ACCOUNT_ID, CLOUDFLARE_API_TOKEN: 'test-token-not-a-secret' }
const liveSettings = (bucket = 'exo-releases', dataset = 'exo_signal') => ({
  success: true,
  result: {
    bindings: [
      { name: 'MIRROR', type: 'r2_bucket', bucket_name: bucket },
      { name: 'SIGNAL', type: 'analytics_engine', dataset },
    ],
  },
})

function jsonResponse(body, status = 200) {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })
}

test('the real pre-deploy CLI refuses the committed placeholder before any API credentials or network are needed', async () => {
  const configPath = join(base, 'cloudflare.config.ts')
  const result = await new Promise((resolve) => {
    const child = spawn(process.execPath, [script, configPath], { env: { ...process.env, CLOUDFLARE_ACCOUNT_ID: '', CLOUDFLARE_API_TOKEN: '' } })
    let out = ''
    child.stdout.on('data', (chunk) => { out += chunk })
    child.stderr.on('data', (chunk) => { out += chunk })
    child.on('close', (code) => resolve({ code, out }))
  })
  assert.equal(result.code, 1, result.out)
  assert.match(result.out, /resolved config placeholder at worker\.env\.MIRROR\.name/)
  assert.match(result.out, /MIRROR: bindings\.r2\(\{ name: "exo-releases" \}\)/)
  assert.match(result.out, /--no-provision/)
  assert.doesNotMatch(result.out, /test-token-not-a-secret/)
})

test('pre-deploy resolves the real cf/config domain and cron syntax and accepts bindings identical to the live Worker', async (t) => {
  const configPath = configFixture(t)
  const calls = []
  const result = await checkDeploy({
    configPath,
    env: credentials,
    fetchImpl: async (url, init) => {
      calls.push({ url, init })
      return jsonResponse(liveSettings())
    },
  })
  assert.equal(result.ok, true, result.issues.join('\n'))
  assert.deepEqual(result.config.domains, ['updates.getexo.app'])
  assert.deepEqual(result.config.triggers, [{ type: 'scheduled', schedule: '*/15 * * * *' }])
  assert.equal(calls.length, 1)
  assert.equal(calls[0].init.method, 'GET')
  assert.match(calls[0].url, /\/workers\/scripts\/exo-updates\/settings$/)
  assert.equal(calls[0].init.headers.authorization, 'Bearer test-token-not-a-secret')
})

test('pre-deploy refuses a different live R2 target and prints exactly what preserves the live binding', async (t) => {
  const configPath = configFixture(t)
  const result = await checkDeploy({ configPath, env: credentials, fetchImpl: async () => jsonResponse(liveSettings('some-other-bucket')) })
  assert.equal(result.ok, false)
  assert.equal(result.issues.length, 1)
  assert.match(result.issues[0], /MIRROR differs: config targets r2_bucket "exo-releases"/)
  assert.match(result.issues[0], /live Worker targets r2_bucket "some-other-bucket"/)
  assert.match(result.issues[0], /MIRROR: bindings\.r2\(\{ name: "some-other-bucket" \}\)/)
})

test('pre-deploy fails closed on read-only API errors without printing the token', async (t) => {
  const configPath = configFixture(t)
  await assert.rejects(
    () => checkDeploy({ configPath, env: credentials, fetchImpl: async () => jsonResponse({ success: false, errors: [{ message: 'forbidden' }] }, 403) }),
    (error) => {
      assert.match(error.message, /could not read live Worker exo-updates settings \(forbidden\)/)
      assert.doesNotMatch(error.message, /test-token-not-a-secret/)
      return true
    },
  )
})


test('the documented launch cleanup uses only verified S3 deletes and stops unless every legacy prefix is empty', () => {
  const readme = readFileSync(join(base, 'README.md'), 'utf8')
  const start = readme.indexOf('3. **Clear every legacy Launcher key/prefix')
  const end = readme.indexOf('4. **Build release artifacts**', start)
  assert.ok(start >= 0 && end > start)
  const step = readme.slice(start, end)
  const commands = [...step.matchAll(/^   (node .+)$/gm)].map((match) => match[1])
  assert.ok(commands.length >= 13)
  for (const command of commands) assert.match(command, /^node r2-s3\.mjs (delete|delete-prefix|assert-empty) /)
  for (const prefix of ['launcher/', '_github/launcher', '_fill/launcher/']) {
    assert.match(step, new RegExp(`node r2-s3\\.mjs assert-empty --bucket exo-releases --prefix ${prefix.replaceAll('/', '\\/')}`))
  }
  assert.match(step, /exit 1: \*\*stop here and do not proceed to Step 4 or Step 5\*\*/)
  assert.match(readme, /domains: \["updates\.getexo\.app"\]/)
  assert.match(readme, /triggers: \[triggers\.scheduled\(\{ schedule: "\*\/15 \* \* \* \*" \}\)\]/)
  assert.match(readme, /MIRROR: bindings\.r2\(\{ name: "exo-releases" \}\)/)
})

test('npm deploy always runs the guard and disables cf resource provisioning; Node satisfies cf 1.0.0', () => {
  const pkg = JSON.parse(readFileSync(join(base, 'package.json'), 'utf8'))
  assert.equal(pkg.scripts.deploy, 'node check-deploy.mjs && cf deploy --no-provision')
  assert.equal(pkg.engines.node, '>=22.23.0')
})
