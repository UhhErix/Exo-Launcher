import { resolve } from 'node:path'
import { pathToFileURL, fileURLToPath } from 'node:url'

const API_ROOT = 'https://api.cloudflare.com/client/v4'
const PLACEHOLDER = /replace[-_ ]with[-_ ]|^replace[-_ ]with|^placeholder$|^<[^>]+>$/i

const LIVE_CONFIG = {
  MIRROR: (liveTarget) => `MIRROR: bindings.r2({ name: ${JSON.stringify(liveTarget)} })`,
  SIGNAL: (liveTarget) => `SIGNAL: bindings.analyticsEngineDataset({ name: ${JSON.stringify(liveTarget)} })`,
}

function placeholderIssues(value, path = [], issues = []) {
  if (typeof value === 'string' && PLACEHOLDER.test(value)) {
    const binding = path[0] === 'worker' && path[1] === 'env' ? path[2] : null
    const liveTarget = binding === 'MIRROR' ? 'exo-releases' : binding === 'SIGNAL' ? 'exo_signal' : null
    const fill = binding && liveTarget && LIVE_CONFIG[binding]
      ? ` Fill in ${LIVE_CONFIG[binding](liveTarget)}.`
      : ''
    issues.push(`resolved config placeholder at ${path.join('.')}: ${JSON.stringify(value)}.${fill}`)
  } else if (Array.isArray(value)) {
    value.forEach((item, index) => placeholderIssues(item, [...path, String(index)], issues))
  } else if (value && typeof value === 'object') {
    for (const [key, item] of Object.entries(value)) placeholderIssues(item, [...path, key], issues)
  }
  return issues
}

export async function loadResolvedConfig(configPath) {
  const absolute = resolve(configPath)
  const loaded = await import(`${pathToFileURL(absolute).href}?predeploy=${Date.now()}`)
  const config = loaded.default
  if (!config || typeof config !== 'object' || !config.worker || typeof config.worker !== 'object') {
    throw new Error(`${absolute} must default-export defineConfig({ worker: ... })`)
  }
  if (typeof config.worker.name !== 'string' || !/^[a-z0-9_-]+$/i.test(config.worker.name)) {
    throw new Error('resolved config worker.name is missing or invalid')
  }
  return config
}

function localBinding(binding) {
  if (!binding || typeof binding !== 'object') return null
  if (binding.type === 'r2' && typeof binding.name === 'string') return { type: 'r2_bucket', target: binding.name }
  if (binding.type === 'analytics-engine-dataset' && typeof binding.name === 'string') {
    return { type: 'analytics_engine', target: binding.name }
  }
  return { type: binding.type ?? 'unknown', target: binding.id ?? binding.name ?? null }
}

function remoteBinding(binding) {
  if (!binding || typeof binding !== 'object') return null
  if (binding.type === 'r2_bucket') return { type: 'r2_bucket', target: binding.bucket_name ?? null }
  if (binding.type === 'analytics_engine') return { type: 'analytics_engine', target: binding.dataset ?? null }
  return {
    type: binding.type ?? 'unknown',
    target: binding.bucket_name ?? binding.dataset ?? binding.id ?? binding.namespace_id ?? binding.database_id ?? null,
  }
}

function bindingExpression(name, type, target) {
  if (name === 'MIRROR' && type === 'r2_bucket' && target) return LIVE_CONFIG.MIRROR(target)
  if (name === 'SIGNAL' && type === 'analytics_engine' && target) return LIVE_CONFIG.SIGNAL(target)
  return `${name} in worker.env with the existing live ${type} target ${JSON.stringify(target)}`
}

async function readLiveSettings({ accountId, token, workerName, fetchImpl }) {
  const url = `${API_ROOT}/accounts/${encodeURIComponent(accountId)}/workers/scripts/${encodeURIComponent(workerName)}/settings`
  let response
  try {
    response = await fetchImpl(url, {
      method: 'GET',
      headers: { accept: 'application/json', authorization: `Bearer ${token}` },
    })
  } catch (error) {
    throw new Error(`read-only live Worker settings request failed: ${error.message}`)
  }
  let body = null
  try { body = await response.json() } catch { body = null }
  if (!response.ok || body?.success === false || !body?.result || !Array.isArray(body.result.bindings)) {
    const detail = Array.isArray(body?.errors)
      ? body.errors.map((item) => item?.message).filter(Boolean).join('; ')
      : `HTTP ${response.status}`
    throw new Error(`could not read live Worker ${workerName} settings (${detail}); refusing to deploy without comparing bindings`)
  }
  return body.result
}

export async function checkDeploy({ configPath, env = process.env, fetchImpl = fetch }) {
  const config = await loadResolvedConfig(configPath)
  const issues = placeholderIssues(config)
  if (issues.length > 0) return { ok: false, issues, config, live: null }

  const accountId = String(env.CLOUDFLARE_ACCOUNT_ID ?? '').trim()
  const token = String(env.CLOUDFLARE_API_TOKEN ?? '').trim()
  if (!/^[0-9a-f]{32}$/i.test(accountId)) {
    return { ok: false, issues: ['set CLOUDFLARE_ACCOUNT_ID to the 32-hex account id so the live bindings can be checked'], config, live: null }
  }
  if (!token) {
    return { ok: false, issues: ['set CLOUDFLARE_API_TOKEN to a token with Workers Scripts Read so the live bindings can be checked'], config, live: null }
  }

  const live = await readLiveSettings({ accountId, token, workerName: config.worker.name, fetchImpl })
  const remoteByName = new Map(live.bindings.map((binding) => [binding.name, remoteBinding(binding)]))
  for (const [name, rawLocal] of Object.entries(config.worker.env ?? {})) {
    const local = localBinding(rawLocal)
    const remote = remoteByName.get(name)
    if (!local || !local.target) {
      issues.push(`${name} has no concrete target in the resolved config; fill in its live resource before deploying`)
      continue
    }
    if (!remote) {
      issues.push(`${name} is not bound on the live Worker; refusing to add or replace bindings without an approved manual check`)
      continue
    }
    if (local.type !== remote.type || local.target !== remote.target) {
      const fill = bindingExpression(name, remote.type, remote.target)
      issues.push(`${name} differs: config targets ${local.type} ${JSON.stringify(local.target)}, but the live Worker targets ${remote.type} ${JSON.stringify(remote.target)}. To preserve the live binding, fill in ${fill}`)
    }
  }
  return { ok: issues.length === 0, issues, config, live }
}

async function main() {
  const configPath = process.argv[2] ?? resolve(process.cwd(), 'cloudflare.config.ts')
  try {
    const result = await checkDeploy({ configPath })
    if (!result.ok) {
      console.error('Pre-deploy check FAILED; nothing was deployed:')
      for (const issue of result.issues) console.error(`- ${issue}`)
      console.error('Never run cf deploy against placeholder or unverified bindings. npm run deploy also passes --no-provision.')
      process.exitCode = 1
      return
    }
    const bindings = Object.keys(result.config.worker.env ?? {}).join(', ')
    console.log(`Pre-deploy check passed for ${result.config.worker.name}: ${bindings} match the live Worker; cf deploy --no-provision may proceed.`)
  } catch (error) {
    console.error(`Pre-deploy check FAILED; nothing was deployed: ${error.message}`)
    process.exitCode = 1
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) await main()
