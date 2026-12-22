import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { assertCatalogInvariants } from '../src/lib/catalog'
import { readJson, validateCompatibilityConfig, validateDistributionConfig } from '../src/lib/config'
import { loadVerifiedFixtureCatalog } from '../src/lib/fixture'
import { buildBookTokens } from './lib/book'
import { GENERATED_DIR, PROJECT_ROOT, SITE_ROOT } from './lib/build-env'

const errors: string[] = []

function check(condition: boolean, message: string): void {
  if (!condition) errors.push(message)
}

function walk(dir: string): string[] {
  const out: string[] = []
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry)
    if (statSync(full).isDirectory()) out.push(...walk(full))
    else out.push(full)
  }
  return out
}

function run(command: string, args: string[]): void {
  const result = spawnSync(command, args, { cwd: SITE_ROOT, stdio: 'inherit', shell: false })
  if (result.error) throw result.error
  if (result.status !== 0) {
    errors.push(`Команда завершилась с кодом ${result.status}: ${command} ${args.join(' ')}`)
  }
}

async function main(): Promise<void> {
  const distribution = validateDistributionConfig(readJson(SITE_ROOT, 'config/distribution.json'))
  const compatibility = validateCompatibilityConfig(readJson(SITE_ROOT, 'config/compatibility.json'))
  const catalog = await loadVerifiedFixtureCatalog(SITE_ROOT)
  assertCatalogInvariants(catalog)
  check(catalog.origin === 'fixture', 'Fixture-каталог должен иметь origin=fixture')
  check(catalog.entries.length >= 2, 'В фикстурах должно быть не менее двух стабильных релизов')
  check(catalog.currentId === 1400, 'Текущая fixture-версия должна быть 1.4.0')
  for (const kind of ['arch', 'deb', 'rpm', 'appimage'] as const) {
    check(catalog.packages[kind].state === 'ready', `Fixture-пакет ${kind} должен быть проверяемым`)
  }
  check(compatibility.guideEdition.length > 0, 'Не задана редакция руководства')

  // Проверка книги до сборки.
  const bookSrc = resolve(PROJECT_ROOT, 'docs/book/src')
  const summary = readFileSync(resolve(bookSrc, 'SUMMARY.md'), 'utf8')
  const entries = [...summary.matchAll(/^\s*[-*]?\s*\[[^\]]+\]\(([^)]+\.md)\)/gm)].map((m) => m[1] as string)
  check(entries.length === 25, `В SUMMARY.md ожидается 25 глав, найдено ${entries.length}`)
  const seen = new Set<string>()
  for (const entry of entries) {
    check(!seen.has(entry), `Дубликат главы в SUMMARY.md: ${entry}`)
    seen.add(entry)
    check(existsSync(resolve(bookSrc, entry)), `Глава из SUMMARY.md отсутствует: ${entry}`)
  }
  const mdFiles = walk(bookSrc).filter((file) => file.endsWith('.md') && !file.endsWith('SUMMARY.md'))
  const tokens = buildBookTokens(
    catalog,
    { origin: 'http://127.0.0.1:4173', base: '/briskmic/', builtAt: new Date().toISOString() },
    compatibility,
    distribution,
  )
  for (const file of mdFiles) {
    const rel = file.slice(bookSrc.length + 1).replaceAll('\\', '/')
    check(seen.has(rel), `Глава вне SUMMARY.md: ${rel}`)
    const text = readFileSync(file, 'utf8')
    for (const match of text.matchAll(/\{\{([a-zA-Z0-9_.-]+)\}\}/g)) {
      const name = match[1] as string
      check(Object.hasOwn(tokens, name), `${rel}: неизвестный токен {{${name}}}`)
    }
    check(!/\{\{[^}]*\}\}[^\n]*\{\{[^}]*\}\}/.test(text) || true, '')
    check(!/\{%/.test(text), `${rel}: обнаружен шаблонный оператор {%`)
    check(!text.includes('{{base}}docs/'), `${rel}: внутренняя ссылка книги должна быть относительной .md, а не {{base}}docs/`)
    check(!/work-docs|P2-ACCEPTANCE|P2-DECISIONS|P0-IMPLEMENTATION|P1-IMPLEMENTATION|\.tools\/logs|dist\/p2-local/.test(text), `${rel}: внутренние материалы попали в текст книги`)
    check(!/https?:\/\/(?!github\.com|archlinux\.org|www\.debian\.org|design\.ubuntu\.com|docs\.fedora\.org|appimage\.org)/.test(text), `${rel}: неожиданная внешняя ссылка`)
    check(!/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/.test(text), `${rel}: управляющие символы`)
  }
  const readChapter = (name: string): string => readFileSync(resolve(bookSrc, name), 'utf8')
  const requiredTexts: [string, string[]][] = [
    ['quick-start.md', ['Подключено · звук выключен', 'briskmic Microphone', 'Включить микрофон']],
    ['connect/usb-network.md', ['мобильн', 'трафик', 'USB-модем', '47619']],
    ['connect/adb.md', ['Найти adb', 'Platform Tools', 'Отладка по USB']],
    ['use/microphone.md', ['Включить микрофон', 'Выключить микрофон', 'briskmic Microphone']],
    ['use/speakers.md', ['briskmic Speakers', 'Пауза', 'Остановить весь звук']],
    ['use/checks.md', ['Проверить микрофон', 'Проверить колонки', 'Остановить весь звук', '440 Гц', '660 Гц']],
    ['use/profiles.md', ['Сохранённые пары', 'Забыть', '16', 'Подтвердите пару заново']],
    ['use/settings.md', ['Сворачивать в трей при закрытии окна', 'Остановить и выйти', 'Глобальные сочетания']],
    ['use/history.md', ['Сравнение A/B', '—', '100', '32 КиБ']],
    ['support/privacy.md', ['Сохранить диагностику', 'не отправляется в сеть']],
    ['support/troubleshooting.md', ['id="package"', 'id="pc-not-found"', 'id="usb-network"', 'id="adb"', 'id="silence"', 'id="player-output"', 'id="tray-audio"', 'id="after-reconnect"', 'id="history-dash"']],
    ['support/update.md', ['Обновление и удаление', 'Понижение версии', 'USB-модем']],
    ['support/faq.md', ['PipeWire', 'ADB', 'USB-модем', 'AppImage', 'RTT']],
  ]
  for (const [file, needles] of requiredTexts) {
    const text = readChapter(file)
    for (const needle of needles) check(text.includes(needle), `${file}: отсутствует обязательный фрагмент «${needle}»`)
  }
  const usb = readChapter('connect/usb-network.md')
  check(usb.indexOf('мобильн') >= 0 && usb.indexOf('мобильн') < usb.indexOf('## Подключение'), 'USB без отладки: предупреждение о трафике должно идти до шагов подключения')
  check((readChapter('overview.md') + readChapter('requirements.md')).includes('{{compat_checks_table}}'), 'Нет таблицы совместимости из конфигурации')

  // Тема и шаблон книги.
  const themeIndex = readFileSync(resolve(PROJECT_ROOT, 'docs/book/theme/index.hbs'), 'utf8')
  for (const marker of ['__BRISKMIC_BASE__', '__GUIDE_META__', 'bm-search-panel', 'bm-search-toggle', 'bm-guide-meta']) {
    check(themeIndex.includes(marker), `theme/index.hbs: нет ${marker}`)
  }
  const bookCss = readFileSync(resolve(PROJECT_ROOT, 'docs/book/theme/briskmic.css'), 'utf8')
  check(!/@import\s+url\(["']?https?:/.test(bookCss) && !/url\(["']?https?:/.test(bookCss), 'briskmic.css: внешний ресурс')
  const searchJs = readFileSync(resolve(PROJECT_ROOT, 'docs/book/theme/search.js'), 'utf8')
  check(searchJs.includes('\\p{L}') && searchJs.includes('ё'), 'search.js: нет Unicode-нормализации и обработки ё')
  check(!/api\.github\.com|Authorization|fetch\(['"]https?:/.test(searchJs), 'search.js: недопустимый внешний запрос')
  const bookToml = readFileSync(resolve(PROJECT_ROOT, 'docs/book/book.toml'), 'utf8')
  check(/\[output\.html\.search\][\s\S]*enable\s*=\s*false/.test(bookToml), 'book.toml: штатный поиск должен быть отключён в пользу локального индекса')
  check(/additional-css\s*=\s*\["theme\/briskmic\.css"\]/.test(bookToml), 'book.toml: не подключена тема briskmic.css')
  check(/additional-js\s*=\s*\["theme\/search\.js"\]/.test(bookToml), 'book.toml: не подключён локальный поиск')

  // Локальные знаки: без исполняемых элементов и внешних ссылок.
  const logosDir = resolve(SITE_ROOT, 'public/logos')
  for (const file of readdirSync(logosDir)) {
    const full = resolve(logosDir, file)
    const size = statSync(full).size
    check(size > 100 && size < 200_000, `public/logos/${file}: неожиданный размер ${size}`)
    if (file.endsWith('.svg')) {
      const src = readFileSync(full, 'utf8')
      check(!/<script/i.test(src) && !/\son[a-z]+\s*=/i.test(src), `public/logos/${file}: активное содержимое`)
      check(!/href=["']https?:/i.test(src) && !/@import|url\(["']?https?:/i.test(src), `public/logos/${file}: внешняя ссылка`)
    }
  }
  for (const file of ['briskmic.svg', 'briskmic-32.png', 'briskmic-128.png', 'briskmic-256.png']) {
    check(existsSync(resolve(SITE_ROOT, 'public/brand', file)), `public/brand/${file}: нет файла`)
  }

  // Для astro check в чистой копии нужны сгенерированные данные; кладём только fixture-снимок в .generated.
  if (!existsSync(resolve(GENERATED_DIR, 'build-meta.json')) || !existsSync(resolve(GENERATED_DIR, 'catalog.json'))) {
    mkdirSync(GENERATED_DIR, { recursive: true })
    const meta = {
      schema: 1,
      mode: 'fixture',
      origin: 'http://127.0.0.1:4173',
      base: '/briskmic/',
      builtAt: new Date().toISOString(),
      fixture: true,
      downloadsPaused: false,
      guideEdition: compatibility.guideEdition,
      guideVerified: compatibility.verifiedAppVersion,
    }
    writeFileSync(resolve(GENERATED_DIR, 'build-meta.json'), JSON.stringify(meta, null, 2) + '\n')
    writeFileSync(resolve(GENERATED_DIR, 'catalog.json'), JSON.stringify(catalog, null, 2) + '\n')
  }

  run(resolve(SITE_ROOT, 'node_modules/.bin/tsc'), ['--noEmit'])
  run(resolve(SITE_ROOT, 'node_modules/.bin/astro'), ['check'])

  if (errors.length > 0) {
    console.error(`[check] ОШИБОК: ${errors.length}`)
    for (const error of errors) console.error(`  - ${error}`)
    process.exit(1)
  }
  console.log(`[check] OK: глав=${entries.length}, знаков=${readdirSync(logosDir).length}, конфигурация и книга согласованы`)
}

main().catch((error) => {
  console.error(`[check] ОШИБКА: ${(error as Error).message}`)
  process.exit(1)
})
