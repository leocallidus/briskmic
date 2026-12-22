import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { prepareBook } from './lib/book'
import {
  DIST_DIR,
  GENERATED_DIR,
  PROJECT_ROOT,
  SITE_ROOT,
  resolveBuild,
  type BuildMode,
} from './lib/build-env'
import { buildSitemap, finalizeBookArtifacts, writeMetaFiles } from './lib/finalize'

function run(command: string, args: string[], options: { cwd?: string; env?: NodeJS.ProcessEnv } = {}): void {
  const result = spawnSync(command, args, {
    cwd: options.cwd ?? SITE_ROOT,
    env: options.env ?? process.env,
    stdio: 'inherit',
    shell: false,
  })
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(`Команда завершилась с кодом ${result.status}: ${command} ${args.join(' ')}`)
}

function ensureMdbook(): string {
  const local = resolve(SITE_ROOT, '.tools/bin/mdbook')
  const versionCheck = (): boolean => {
    if (!existsSync(local)) return false
    const result = spawnSync(local, ['--version'], { encoding: 'utf8' })
    return result.status === 0 && /mdbook\s+v0\.5\.4\b/.test(result.stdout.trim())
  }
  if (!versionCheck()) {
    run('bash', [resolve(SITE_ROOT, 'scripts/install-mdbook.sh')], { cwd: SITE_ROOT })
  }
  if (!versionCheck()) throw new Error('Не удалось установить mdBook v0.5.4')
  return local
}

function parseMode(): BuildMode {
  const args = process.argv.slice(2)
  const index = args.indexOf('--mode')
  const value = index >= 0 ? args[index + 1] : args.find((arg) => arg.startsWith('--mode='))?.split('=')[1]
  if (value === 'fixture' || value === 'production') return value
  throw new Error('Укажите --mode fixture или --mode production')
}

async function main(): Promise<void> {
  const started = Date.now()
  const mode = parseMode()
  const resolved = await resolveBuild(mode)
  console.log(`[build] режим=${mode}, origin=${resolved.origin}, base=${resolved.base}, origin данных=${resolved.catalog.origin}`)

  // Очищаем только собственные проверенные каталоги сборки.
  if (!GENERATED_DIR.startsWith(SITE_ROOT + '/') || !DIST_DIR.startsWith(SITE_ROOT + '/')) {
    throw new Error('Небезопасные пути очистки')
  }
  rmSync(GENERATED_DIR, { recursive: true, force: true })
  rmSync(DIST_DIR, { recursive: true, force: true })
  mkdirSync(GENERATED_DIR, { recursive: true })

  const buildMeta = {
    schema: 1,
    mode,
    origin: resolved.origin,
    base: resolved.base,
    builtAt: resolved.builtAt,
    fixture: resolved.catalog.origin === 'fixture',
    downloadsPaused: resolved.catalog.paused,
    guideEdition: resolved.compatibility.guideEdition,
    guideVerified: resolved.compatibility.verifiedAppVersion,
  }
  writeFileSync(resolve(GENERATED_DIR, 'catalog.json'), JSON.stringify(resolved.catalog, null, 2) + '\n', 'utf8')
  writeFileSync(resolve(GENERATED_DIR, 'build-meta.json'), JSON.stringify(buildMeta, null, 2) + '\n', 'utf8')

  const bookDir = prepareBook({
    projectRoot: PROJECT_ROOT,
    generatedDir: GENERATED_DIR,
    catalog: resolved.catalog,
    meta: { origin: resolved.origin, base: resolved.base, builtAt: resolved.builtAt },
    compat: resolved.compatibility,
    distribution: resolved.distribution,
  })
  console.log(`[build] книга подготовлена: ${bookDir}`)

  const env = { ...process.env, SITE_ORIGIN: resolved.origin, SITE_BASE: resolved.base }
  run(resolve(SITE_ROOT, 'node_modules/.bin/astro'), ['build'], { cwd: SITE_ROOT, env })
  console.log('[build] Astro собран')

  const mdbook = ensureMdbook()
  const mdbookResult = spawnSync(mdbook, ['build', bookDir, '--dest-dir', DIST_DIR + '/docs'], {
    cwd: SITE_ROOT,
    env: { ...env, MDBOOK_OUTPUT__HTML__SITE_URL: `${resolved.base}docs/` },
    encoding: 'utf8',
    shell: false,
  })
  if (mdbookResult.stdout) process.stdout.write(mdbookResult.stdout)
  if (mdbookResult.stderr) process.stderr.write(mdbookResult.stderr)
  if (mdbookResult.error) throw mdbookResult.error
  if (mdbookResult.status !== 0 || /\bERROR\b/.test(`${mdbookResult.stdout}\n${mdbookResult.stderr}`)) {
    throw new Error('mdBook завершился с ошибкой')
  }
  console.log('[build] mdBook собран в dist/docs')

  const search = finalizeBookArtifacts({
    origin: resolved.origin,
    base: resolved.base,
    catalog: resolved.catalog,
    guideEdition: resolved.compatibility.guideEdition,
    guideVerified: resolved.compatibility.verifiedAppVersion,
  })
  const sitemapUrls = buildSitemap({ origin: resolved.origin, base: resolved.base, catalog: resolved.catalog })
  writeMetaFiles({ origin: resolved.origin, base: resolved.base, catalog: resolved.catalog })

  const report = {
    schema: 1,
    mode,
    origin: resolved.origin,
    base: resolved.base,
    catalogOrigin: resolved.catalog.origin,
    repository: resolved.repository,
    currentVersion: resolved.catalog.entries.find((entry) => entry.id === resolved.catalog.currentId)?.version ?? null,
    packages: Object.fromEntries(
      Object.entries(resolved.catalog.packages).map(([kind, slot]) => [kind, slot.state === 'ready' ? 'ready' : `unavailable:${slot.reason}`]),
    ),
    entries: resolved.catalog.entries.length,
    diagnostics: resolved.catalog.diagnostics,
    searchSections: search.sections,
    chapters: search.chapters,
    sitemapUrls,
    builtAt: resolved.builtAt,
    durationMs: Date.now() - started,
  }
  writeFileSync(resolve(GENERATED_DIR, 'build-report.json'), JSON.stringify(report, null, 2) + '\n', 'utf8')
  console.log(`[build] готово за ${report.durationMs} мс; глав=${search.chapters}, разделов поиска=${search.sections}, URL в sitemap=${sitemapUrls}`)
  if (resolved.catalog.diagnostics.length > 0) {
    console.log('[build] журнал исключений:')
    for (const line of resolved.catalog.diagnostics) console.log(`  - ${line}`)
  }
  console.log(`[build] выход: ${DIST_DIR}`)
}

main().catch((error) => {
  console.error(`[build] ОШИБКА: ${(error as Error).message}`)
  process.exit(1)
})
