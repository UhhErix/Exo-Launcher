import { readFileSync, readdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { Miniflare } from 'miniflare'

const src = new URL('../src/', import.meta.url)
const modules = Object.fromEntries(readdirSync(src)
  .filter(name => /\.m?js$/.test(name))
  .map(name => [name, { type: 'esm', contents: readFileSync(new URL(name, src), 'utf8') }]))

export function localWorker(handler = () => new Response(null, { status: 404 })) {
  return new Miniflare({
    workers: [{
      config: {
        name: 'updates',
        compatibilityDate: '2026-11-18',
        manifest: { mainModule: 'worker.js', modulesRoot: fileURLToPath(src), modules },
        env: { MIRROR: { type: 'r2', name: 'MIRROR' } },
      },
      dev: { outboundService: { type: 'fetcher', handler } },
    }],
  })
}
