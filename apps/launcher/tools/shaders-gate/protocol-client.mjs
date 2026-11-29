import { execFile, spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { performance } from 'node:perf_hooks'
import { promisify } from 'node:util'

const execFileAsync = promisify(execFile)

export function normalizeEngineFamily(raw) {
  const s = String(raw ?? '').trim().toLowerCase()
  if (!s || s === 'unknown' || s === 'unknown engine') return 'unknown'
  if (s.includes('unreal') || /^ue\s*[45]/.test(s) || s === 'unreal4' || s === 'unreal5') return 'unreal'
  if (s.includes('unity')) return 'unity'
  if (s.includes('source 2') || s === 'source2') return 'source2'
  if (s.includes('vulkan') || s.includes('fossilize')) return 'vulkan'
  if (s.includes('godot')) return 'godot'
  if (s.includes('frostbite')) return 'frostbite'
  if (s.includes('idtech') || s.includes('id tech')) return 'idtech'
  if (s.includes('generic')) return 'generic'
  return s
}

export async function measureProcessMemory(pid) {
  if (!pid || pid <= 0) {
    return { workingSetBytes: null, privateBytes: null }
  }
  const script = `$p = Get-Process -Id ${Number(pid)} -ErrorAction SilentlyContinue; if ($p) { @{ ws = [int64]$p.WorkingSet64; priv = [int64]$p.PrivateMemorySize64 } | ConvertTo-Json -Compress }`
  for (const shell of ['pwsh', 'powershell']) {
    try {
      const { stdout } = await execFileAsync(shell, ['-NoProfile', '-NonInteractive', '-Command', script], {
        timeout: 8000,
        windowsHide: true,
      })
      const trimmed = stdout.trim()
      if (!trimmed) return { workingSetBytes: null, privateBytes: null }
      const parsed = JSON.parse(trimmed)
      return {
        workingSetBytes: typeof parsed.ws === 'number' ? parsed.ws : null,
        privateBytes: typeof parsed.priv === 'number' ? parsed.priv : null,
      }
    } catch {}
  }
  return { workingSetBytes: null, privateBytes: null }
}

export function measureInstallSize(exePath, installDirOverride = null) {
  const resolvedExe = path.resolve(exePath)
  if (!fs.existsSync(resolvedExe)) {
    return { bytes: 0, files: 0, root: resolvedExe }
  }
  if (installDirOverride) {
    return walkDirSize(path.resolve(installDirOverride))
  }
  const parent = path.dirname(resolvedExe)
  const parentName = path.basename(parent).toLowerCase()
  const grandParentName = path.basename(path.dirname(parent)).toLowerCase()
  if ((parentName === 'release' || parentName === 'debug') && grandParentName === 'target') {
    const stat = fs.statSync(resolvedExe)
    return { bytes: stat.size, files: 1, root: resolvedExe }
  }
  return walkDirSize(parent)
}

function walkDirSize(dirPath) {
  let bytes = 0
  let files = 0
  const stack = [dirPath]
  while (stack.length > 0) {
    const cur = stack.pop()
    let entries
    try {
      entries = fs.readdirSync(cur, { withFileTypes: true })
    } catch {
      continue
    }
    for (const entry of entries) {
      const full = path.join(cur, entry.name)
      if (entry.isSymbolicLink()) continue
      if (entry.isDirectory()) {
        stack.push(full)
      } else if (entry.isFile()) {
        if (entry.name.toLowerCase().endsWith('.pdb')) continue
        try {
          bytes += fs.statSync(full).size
          files += 1
        } catch {}
      }
    }
  }
  return { bytes, files, root: dirPath }
}

export class ShaderServiceClient {
  constructor(spec) {
    this.spec = spec
    this.proc = null
    this.nextId = 1
    this.pending = new Map()
    this.events = []
    this.stderrLines = []
    this.protocolErrors = []
    this.eventWaiters = []
    this.spawnAt = 0
    this.readyAt = null
    this.firstStateAt = null
    this.readyEvent = null
    this.exited = false
    this.exitCode = null
    this.stdoutBuf = ''
    this.stderrBuf = ''
  }

  async start({ dataDir, safe = false, readyTimeoutMs = 20000 } = {}) {
    const extraArgs = [...(this.spec.prefixArgs ?? []), '--data-dir', dataDir]
    if (safe) extraArgs.push('--safe')
    if (this.spec.extraArgs) extraArgs.push(...this.spec.extraArgs)
    const cwd = this.spec.cwd ?? path.dirname(this.spec.command)
    this.spawnAt = performance.now()
    this.proc = spawn(this.spec.command, extraArgs, {
      cwd,
      stdio: ['pipe', 'pipe', 'pipe'],
      windowsHide: true,
    })

    this.proc.stdout.setEncoding('utf8')
    this.proc.stdout.on('data', (chunk) => this._onStdout(chunk))
    this.proc.stderr.setEncoding('utf8')
    this.proc.stderr.on('data', (chunk) => this._onStderr(chunk))
    this.proc.on('exit', (code) => {
      this.exited = true
      this.exitCode = code
      for (const [, pending] of this.pending) {
        clearTimeout(pending.timer)
        pending.resolve({ ok: false, error: `process exited with code ${code}`, durationMs: performance.now() - pending.startedAt })
      }
      this.pending.clear()
      this._flushWaiters()
    })

    const ready = await this.waitForEvent((ev) => ev.event === 'ready', readyTimeoutMs)
    if (!ready) {
      throw new Error(`service did not emit ready within ${readyTimeoutMs} ms (exit=${this.exitCode}, stderr=${this.stderrLines.slice(-5).join(' | ')})`)
    }
    return {
      readyMs: this.readyAt !== null ? this.readyAt - this.spawnAt : null,
      readyEvent: this.readyEvent,
      pid: this.proc.pid,
    }
  }

  _onStdout(chunk) {
    this.stdoutBuf += chunk
    let idx
    while ((idx = this.stdoutBuf.indexOf('\n')) >= 0) {
      const line = this.stdoutBuf.slice(0, idx).replace(/\r$/, '')
      this.stdoutBuf = this.stdoutBuf.slice(idx + 1)
      if (!line.trim()) continue
      const now = performance.now()
      let msg
      try {
        msg = JSON.parse(line)
      } catch {
        this.protocolErrors.push(`non-JSON stdout line: ${line.slice(0, 120)}`)
        continue
      }
      if (msg && typeof msg === 'object' && 'id' in msg && msg.id !== null) {
        const key = String(msg.id)
        const pending = this.pending.get(key)
        if (pending) {
          this.pending.delete(key)
          clearTimeout(pending.timer)
          if ('error' in msg && msg.error !== null && msg.error !== undefined) {
            pending.resolve({ ok: false, error: String(msg.error), durationMs: now - pending.startedAt })
          } else {
            pending.resolve({ ok: true, result: msg.result, durationMs: now - pending.startedAt })
          }
        }
      } else if (msg && typeof msg === 'object' && typeof msg.event === 'string') {
        const record = { atMs: now - this.spawnAt, event: msg.event, data: msg.data }
        if (msg.event === 'ready' && this.readyAt === null) {
          this.readyAt = now
          this.readyEvent = msg.data
        }
        if (msg.event === 'state' && this.firstStateAt === null) {
          this.firstStateAt = now
        }
        this.events.push(record)
        this._flushWaiters()
      } else {
        this.protocolErrors.push(`unexpected stdout message: ${line.slice(0, 120)}`)
      }
    }
  }

  _onStderr(chunk) {
    this.stderrBuf += chunk
    let idx
    while ((idx = this.stderrBuf.indexOf('\n')) >= 0) {
      const line = this.stderrBuf.slice(0, idx).replace(/\r$/, '')
      this.stderrBuf = this.stderrBuf.slice(idx + 1)
      if (line.trim() && this.stderrLines.length < 200) {
        this.stderrLines.push(line)
      }
    }
  }

  _flushWaiters() {
    for (let i = this.eventWaiters.length - 1; i >= 0; i--) {
      const w = this.eventWaiters[i]
      const found = this.events.slice(w.fromIndex).find(w.predicate)
      if (found) {
        clearTimeout(w.timer)
        this.eventWaiters.splice(i, 1)
        w.resolve(found)
      } else if (this.exited) {
        clearTimeout(w.timer)
        this.eventWaiters.splice(i, 1)
        w.resolve(null)
      }
    }
  }

  waitForEvent(predicate, timeoutMs = 10000, fromIndex = 0) {
    const existing = this.events.slice(fromIndex).find(predicate)
    if (existing) return Promise.resolve(existing)
    if (this.exited) return Promise.resolve(null)
    return new Promise((resolve) => {
      const waiter = {
        predicate,
        fromIndex,
        resolve,
        timer: setTimeout(() => {
          const idx = this.eventWaiters.indexOf(waiter)
          if (idx >= 0) this.eventWaiters.splice(idx, 1)
          resolve(null)
        }, timeoutMs),
      }
      this.eventWaiters.push(waiter)
    })
  }

  call(method, params = {}, timeoutMs = 30000) {
    if (!this.proc || this.exited) {
      return Promise.resolve({ ok: false, error: 'service is not running', durationMs: 0 })
    }
    const id = this.nextId++
    const startedAt = performance.now()
    const payload = JSON.stringify({ id, method, params }) + '\n'
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        this.pending.delete(String(id))
        resolve({ ok: false, error: `timeout after ${timeoutMs} ms`, durationMs: performance.now() - startedAt })
      }, timeoutMs)
      this.pending.set(String(id), { resolve, timer, startedAt })
      try {
        this.proc.stdin.write(payload)
      } catch (err) {
        clearTimeout(timer)
        this.pending.delete(String(id))
        resolve({ ok: false, error: err instanceof Error ? err.message : String(err), durationMs: performance.now() - startedAt })
      }
    })
  }

  async shutdown(timeoutMs = 8000) {
    if (!this.proc) return { exitCode: this.exitCode, exitingEvent: null }
    if (!this.exited) {
      await this.call('shutdown', {}, Math.min(3000, timeoutMs))
      try {
        this.proc.stdin.end()
      } catch {}
      await new Promise((resolve) => {
        if (this.exited) return resolve()
        const timer = setTimeout(() => {
          try {
            this.proc.kill()
          } catch {}
          resolve()
        }, timeoutMs)
        this.proc.once('exit', () => {
          clearTimeout(timer)
          resolve()
        })
      })
    }
    const exitingEvent = this.events.find((e) => e.event === 'exiting')?.data ?? null
    return { exitCode: this.exitCode, exitingEvent }
  }
}
