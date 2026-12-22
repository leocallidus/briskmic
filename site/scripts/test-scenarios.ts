import { spawnSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import * as cheerio from 'cheerio'
import { DIST_DIR, GENERATED_DIR, SITE_ROOT } from './lib/build-env'
import { runVerify } from './lib/verify'

const tsx = resolve(SITE_ROOT, 'node_modules/.bin/tsx')
const scenariosRoot = '/tmp/opencode/briskmic-scenarios'

function fail(message: string): never {
  console.error(`[scenarios] ОШИБКА: ${message}`)
  process.exit(1)
}

function ok(condition: unknown, message: string): void {
  if (!condition) fail(message)
}

function runBuild(mode: 'fixture' | 'production', env: NodeJS.ProcessEnv): string {
  const result = spawnSync(tsx, ['scripts/build.ts', '--mode', mode], {
    cwd: SITE_ROOT,
    env: { ...process.env, ...env },
    encoding: 'utf8',
  })
  if (result.status !== 0) {
    console.error(result.stdout)
    console.error(result.stderr)
    fail(`сборка ${mode} завершилась с кодом ${result.status}`)
  }
  return result.stdout
}

function runProductionVerify(expectOk: boolean, label: string): string {
  const result = spawnSync(tsx, ['scripts/verify-production.ts'], {
    cwd: SITE_ROOT,
    env: { ...process.env, SITE_ORIGIN: 'https://example.github.io', SITE_BASE: '/briskmic/' },
    encoding: 'utf8',
  })
  const output = `${result.stdout}\n${result.stderr}`
  if (expectOk) ok(result.status === 0, `${label}: verify:production должен пройти:\n${output}`)
  else ok(result.status !== 0, `${label}: verify:production должен отклонить сборку`)
  return output
}

function readDist(rel: string): string {
  return readFileSync(resolve(DIST_DIR, rel), 'utf8')
}

function prepareScenario(name: string): string {
  const dir = resolve(scenariosRoot, name)
  rmSync(dir, { recursive: true, force: true })
  mkdirSync(dir, { recursive: true })
  cpSync(resolve(SITE_ROOT, 'tests/fixtures'), dir, { recursive: true })
  return dir
}

function main(): void {
  mkdirSync(scenariosRoot, { recursive: true })
  const normalEnv = { BRISKMIC_FIXTURE_DIR: '', SITE_ORIGIN: 'http://127.0.0.1:4173', SITE_BASE: '/briskmic/', SITE_DOWNLOADS_PAUSED: '', RELEASE_REPO: '' }

  // F13 + E09 (неполный релиз и снятая версия): старая страница и закрытый файл исчезают после пересборки.
  const removedDir = prepareScenario('removed')
  const releasesPath = resolve(removedDir, 'releases.json')
  const releases = JSON.parse(readFileSync(releasesPath, 'utf8')) as Array<Record<string, unknown>>
  const filtered = releases.filter((release) => release.id !== 1390)
  const current = filtered.find((release) => release.id === 1400) as Record<string, unknown>
  current.body = 'Обновлённое описание версии 1.4.0 без смены тега.'
  writeFileSync(releasesPath, JSON.stringify(filtered, null, 2) + '\n')
  const assetsPath = resolve(removedDir, 'assets/1400.json')
  const assets = JSON.parse(readFileSync(assetsPath, 'utf8')) as Array<Record<string, unknown>>
  const removedRpm = assets.find((asset) => String(asset.name).endsWith('.rpm')) as Record<string, unknown>
  const keptAssets = assets.filter((asset) => asset !== removedRpm)
  writeFileSync(assetsPath, JSON.stringify(keptAssets, null, 2) + '\n')
  runBuild('fixture', { ...normalEnv, BRISKMIC_FIXTURE_DIR: removedDir })
  const removedVerify = runVerify({ production: false })
  ok(removedVerify.ok, `F13: verify после удаления версии/файла: ${removedVerify.errors.join('; ')}`)
  ok(!existsSync(resolve(DIST_DIR, 'changelog/v1.3.9/index.html')), 'F13: устаревшая страница v1.3.9 осталась в dist')
  const changelogHtml = readDist('changelog/index.html')
  ok(!changelogHtml.includes('1.3.9'), 'F13: в журнале осталась удалённая версия 1.3.9')
  const versionHtml = readDist('changelog/v1.4.0/index.html')
  ok(versionHtml.includes('Обновлённое описание версии 1.4.0 без смены тега.'), 'F13: изменённое описание без смены тега не обновилось')
  ok(!versionHtml.includes('Версия 1.4.0 упрощает выбор файла'), 'F13: старое описание осталось на странице версии')
  const homeHtml = readDist('index.html')
  const home$ = cheerio.load(homeHtml)
  const rpmRow = home$('[data-package="rpm"]')
  ok(rpmRow.attr('data-state') === 'unavailable', 'E09: отсутствующий RPM должен быть unavailable')
  ok(!homeHtml.includes(String(removedRpm.name)), 'E09: имя закрытого RPM осталось в главной')
  ok(!homeHtml.includes(String(removedRpm.browser_download_url)), 'E09: URL закрытого RPM остался в главной')
  ok(!homeHtml.includes(String(removedRpm.digest).replace('sha256:', '')), 'E09: сумма закрытого RPM осталась в главной')
  ok(rpmRow.find('.btn-download, .package-details').length === 0, 'E09: у закрытого RPM есть кнопка или подробности файла')
  ok(!readDist('docs/install/rpm.html').includes(String(removedRpm.name)), 'E09: команда/имя закрытого RPM попали в главу книги')
  ok(!readDist('docs/install/rpm.html').includes('dnf install ./'), 'E09: команда установки RPM осталась в книге')
  ok(readDist('docs/install/rpm.html').includes('не опубликован'), 'E09: глава RPM не объясняет отсутствие пакета')
  ok(!readDist('sitemap.xml').includes('v1.3.9'), 'F13: удалённая версия осталась в sitemap')
  console.log('[scenarios] F13/E09 (удаление версии, файла и обновление заметки): OK')

  // F14: production-проверка отклоняет fixture-сборку.
  const fixtureRejected = runProductionVerify(false, 'F14')
  ok(/фикстуры|fixture|production/i.test(fixtureRejected), 'F14: сообщение об отклонении фикстуры не содержит причины')
  console.log('[scenarios] F14 (verify:production отклоняет fixture): OK')

  // F15 + E09: явная приостановка выдачи -> offline-сборка без API, ссылок и команд.
  const pausedEnv = { ...normalEnv, SITE_ORIGIN: 'https://example.github.io', SITE_BASE: '/briskmic/', SITE_DOWNLOADS_PAUSED: '1', RELEASE_REPO: 'example/briskmic' }
  runBuild('production', pausedEnv)
  runProductionVerify(true, 'F15')
  const pausedMeta = JSON.parse(readFileSync(resolve(GENERATED_DIR, 'build-meta.json'), 'utf8')) as { mode: string; downloadsPaused: boolean; fixture: boolean; origin: string }
  const pausedCatalog = JSON.parse(readFileSync(resolve(GENERATED_DIR, 'catalog.json'), 'utf8')) as { origin: string; paused: boolean; packages: Record<string, { state: string }>; entries: unknown[] }
  ok(pausedMeta.mode === 'production' && pausedMeta.fixture === false && pausedMeta.origin === 'https://example.github.io', 'F15: неверные метаданные offline-сборки')
  ok(pausedCatalog.origin === 'offline' && pausedCatalog.paused === true && pausedCatalog.entries.length === 0, 'F15: каталог не offline')
  ok(Object.values(pausedCatalog.packages).every((slot) => slot.state === 'unavailable'), 'F15: в offline-сборке остались ready-пакеты')
  const pausedHome = readDist('index.html')
  ok(pausedHome.includes('Загрузки приостановлены'), 'F15: нет сообщения «Загрузки приостановлены»')
  ok(readDist('changelog/index.html').includes('История выпусков временно недоступна'), 'F15: нет сообщения о недоступной истории')
  ok(!/releases\/download\//.test(pausedHome), 'F15: в offline-главной есть ссылка скачивания')
  ok(!/briskmic-\d+\.\d+\.\d+|briskmic_\d+\.\d+\.\d+/.test(pausedHome), 'F15: в offline-главной есть имя файла пакета')
  const allPausedText = ['index.html', 'docs/install/arch.html', 'docs/install/deb.html', 'docs/install/rpm.html', 'docs/install/appimage.html', 'docs/install/choose.html', 'docs/quick-start.html']
    .map((rel) => readDist(rel))
    .join('\n')
  for (const forbidden of ['pacman -U ./briskmic', 'apt install ./briskmic', 'dnf install ./briskmic', 'chmod u+x ./briskmic', 'releases/download', 'api.github.com']) {
    ok(!allPausedText.includes(forbidden), `F15/E09: в offline-текстах найдено «${forbidden}»`)
  }
  ok(!readDist('sitemap.xml').includes('127.0.0.1') && readDist('sitemap.xml').includes('https://example.github.io/briskmic/'), 'F15: sitemap не на production-адресе')
  ok(!pausedHome.includes('Демонстрационные данные') && !pausedHome.includes('briskmic-fixture'), 'F15: в production-сборке обнаружены тестовые данные')
  console.log('[scenarios] F15/E09 (приостановка выдачи и offline-сборка): OK')

  // Возвращаем обычную fixture-сборку для локального preview и e2e.
  runBuild('fixture', normalEnv)
  const restored = runVerify({ production: false })
  ok(restored.ok, `Не удалось восстановить fixture-сборку: ${restored.errors.join('; ')}`)
  console.log('[scenarios] Обычная fixture-сборка восстановлена')
}

try {
  main()
} catch (error) {
  console.error(`[scenarios] ОШИБКА: ${(error as Error).message}`)
  process.exit(1)
}
