import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { DIST_DIR, GENERATED_DIR, SITE_ROOT } from './lib/build-env'
import { normalizeBase, validateOrigin } from '../src/lib/config'

const metaPath = resolve(GENERATED_DIR, 'build-meta.json')
if (!existsSync(metaPath) || !existsSync(resolve(DIST_DIR, 'index.html'))) {
  console.error('[e2e] Нет собранного сайта. Сначала выполните build:fixture (или build) и verify.')
  process.exit(1)
}
const meta = JSON.parse(readFileSync(metaPath, 'utf8')) as { origin: string; base: string; mode: string }
const base = normalizeBase(process.env.SITE_BASE ?? meta.base)
if (base !== meta.base) {
  console.error(`[e2e] SITE_BASE (${base}) не совпадает с собранным сайтом (${meta.base}). Пересоберите сайт.`)
  process.exit(1)
}
// Production-статика проверяется локальным сервером на 127.0.0.1, не пересобираясь на фикстурах.
const defaultOrigin = meta.mode === 'production' ? 'http://127.0.0.1:4173' : meta.origin
const origin = validateOrigin(process.env.PREVIEW_ORIGIN ?? defaultOrigin, { allowLocalHttp: true })
const env = { ...process.env, SITE_ORIGIN: origin, SITE_BASE: base, E2E_RUNTIME_ORIGIN: origin }
const args = ['test', ...process.argv.slice(2)]
const result = spawnSync(resolve(SITE_ROOT, 'node_modules/.bin/playwright'), args, {
  cwd: SITE_ROOT,
  env,
  stdio: 'inherit',
  shell: false,
})
if (result.error) {
  console.error(result.error.message)
  process.exit(1)
}
process.exit(result.status ?? 1)
