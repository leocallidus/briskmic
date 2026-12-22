import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { dirname, extname, relative, resolve, sep } from 'node:path'
import * as cheerio from 'cheerio'
import { assertCatalogInvariants, validateAssetUrl, validateReleaseHtmlUrl } from '../../src/lib/catalog'
import {
  normalizeBase,
  readJson,
  validateCompatibilityConfig,
  validateDistributionConfig,
  validateOrigin,
} from '../../src/lib/config'
import { canonicalUrl } from '../../src/lib/routes'
import {
  formatBytesMiB,
  packageDefinition,
  PACKAGE_DEFINITIONS,
  unavailableTitle,
} from '../../src/lib/presentation'
import {
  DIST_DIR,
  GENERATED_DIR,
  PROJECT_ROOT,
  SITE_ROOT,
  type BuildMeta,
} from './build-env'
import type { Catalog, PackageKind, PackageSlot } from '../../src/lib/types'
import { paginateReleases } from '../../src/lib/changelog'

export type VerifyResult = {
  ok: boolean
  errors: string[]
  warnings: string[]
  stats: Record<string, number | string | boolean>
}

const FORBIDDEN_SEGMENTS = new Set([
  '.git',
  '.config',
  '.tools',
  '.generated',
  'node_modules',
  'target',
  'work-docs',
  '.astro',
  'tests',
])
const FORBIDDEN_EXTENSIONS = new Set([
  '.deb',
  '.rpm',
  '.apk',
  '.exe',
  '.msi',
  '.map',
  '.ts',
  '.tsx',
  '.lock',
  '.zip',
  '.gz',
])

function walkFiles(dir: string, base = dir): string[] {
  const out: string[] = []
  for (const entry of readdirSync(dir)) {
    const full = resolve(dir, entry)
    const info = statSync(full)
    if (info.isDirectory()) out.push(...walkFiles(full, base))
    else out.push(relative(base, full).replaceAll('\\', '/'))
  }
  return out.sort()
}

function decodeFragment(value: string): string {
  try {
    return decodeURIComponent(value)
  } catch {
    return value
  }
}

function pageCanonicalPath(relFile: string, base: string): string | null {
  if (relFile === 'index.html') return base
  if (relFile === 'docs/index.html' || relFile === 'docs/overview.html') return `${base}docs/`
  if (relFile === '404.html' || relFile === 'docs/404.html' || relFile === 'docs/print.html' || relFile === 'docs/toc.html') return null
  if (relFile.endsWith('/index.html')) return `${base}${relFile.slice(0, -'index.html'.length)}`
  if (relFile.startsWith('docs/')) return `${base}${relFile}`
  return `${base}${relFile}`
}

function stripBaseFromUrlPath(urlPath: string, base: string): string | null {
  if (!urlPath.startsWith(base)) return null
  return urlPath.slice(base.length) || 'index.html'
}

function resolveTarget(relFile: string, pathPart: string, base: string): string | null {
  const root = resolve(DIST_DIR)
  if (pathPart.startsWith('/')) {
    if (!pathPart.startsWith(base)) return null
    let rel = pathPart.slice(base.length)
    if (rel === '') rel = 'index.html'
    return resolve(root, rel)
  }
  const target = resolve(root, dirname(relFile), pathPart)
  if (!target.startsWith(root + sep) && target !== root) return null
  return target
}

function targetToDistRelative(target: string): string | null {
  const root = resolve(DIST_DIR)
  const rel = relative(root, target).replaceAll('\\', '/')
  if (rel.startsWith('..')) return null
  return rel
}

function hasId(html: string, fragment: string): boolean {
  const $ = cheerio.load(html)
  const candidates = [fragment, decodeFragment(fragment)]
  for (const candidate of candidates) {
    if ($(`[id="${candidate.replaceAll('"', '\\"')}"]`).length > 0) return true
    if ($(`a[name="${candidate.replaceAll('"', '\\"')}"]`).length > 0) return true
  }
  return false
}

function checkHtmlLinks(
  relFile: string,
  html: string,
  base: string,
  origin: string,
  errors: string[],
  htmlCache: Map<string, string>,
  internalLinks: { from: string; href: string }[],
): void {
  const $ = cheerio.load(html)
  const attrSelectors: [string, string][] = [
    ['a', 'href'],
    ['link', 'href'],
    ['script', 'src'],
    ['img', 'src'],
    ['source', 'src'],
    ['iframe', 'src'],
    ['video', 'src'],
    ['audio', 'src'],
  ]
  for (const [tag, attr] of attrSelectors) {
    $(`${tag}[${attr}]`).each((_i, el) => {
      const raw = ($(el).attr(attr) ?? '').trim()
      if (!raw || raw.startsWith('#')) {
        if (raw.startsWith('#') && raw.length > 1) {
          if (!hasId(html, raw.slice(1))) errors.push(`${relFile}: не найден якорь ${raw}`)
        }
        return
      }
      if (raw.startsWith('mailto:')) {
        if (tag !== 'a') errors.push(`${relFile}: mailto в ${tag}`)
        return
      }
      if (raw.startsWith('javascript:') || raw.startsWith('data:') || raw.startsWith('file:')) {
        errors.push(`${relFile}: запрещённая схема ссылки ${raw.slice(0, 40)}`)
        return
      }
      let url: URL
      try {
        url = new URL(raw, `${origin}${base}${relFile}`)
      } catch {
        errors.push(`${relFile}: некорректный URL ${raw}`)
        return
      }
      if (url.protocol === 'http:' && url.origin !== origin) {
        errors.push(`${relFile}: внешняя ссылка http:// не допускается (${raw})`)
        return
      }
      if (url.origin !== origin) {
        if (tag === 'a' && url.protocol === 'https:') return
        errors.push(`${relFile}: внешний ресурс ${tag}[${attr}]=${raw}`)
        return
      }
      if (tag === 'a') internalLinks.push({ from: relFile, href: raw })
      const pathPart = url.pathname
      if (!pathPart.startsWith(base)) {
        errors.push(`${relFile}: внутренняя ссылка вне базы ${base}: ${raw}`)
        return
      }
      if (base !== '/' && (pathPart.includes(`${base}${base.slice(1)}`) || pathPart.slice(base.length).startsWith(base.slice(1)))) {
        errors.push(`${relFile}: двойной префикс базы в ${raw}`)
        return
      }
      const rel = pathPart.slice(base.length)
      let targetRel = rel === '' ? 'index.html' : rel
      if (pathPart.endsWith('/') && !targetRel.endsWith('index.html')) targetRel = `${targetRel}index.html`
      let targetFile = resolve(DIST_DIR, targetRel)
      if (existsSync(targetFile) && statSync(targetFile).isDirectory()) targetFile = resolve(targetFile, 'index.html')
      if (!existsSync(targetFile) && !extname(targetRel)) {
        const asHtml = resolve(DIST_DIR, `${targetRel}.html`)
        if (existsSync(asHtml)) targetFile = asHtml
        else {
          const asDir = resolve(DIST_DIR, targetRel, 'index.html')
          if (existsSync(asDir)) targetFile = asDir
        }
      }
      if (!existsSync(targetFile) || !statSync(targetFile).isFile()) {
        errors.push(`${relFile}: битая внутренняя ссылка ${raw}`)
        return
      }
      const targetDistRel = targetToDistRelative(targetFile)
      if (targetDistRel && url.hash && targetDistRel.endsWith('.html')) {
        let targetHtml = htmlCache.get(targetDistRel)
        if (targetHtml === undefined) {
          targetHtml = readFileSync(targetFile, 'utf8')
          htmlCache.set(targetDistRel, targetHtml)
        }
        const fragment = url.hash.slice(1)
        if (fragment && !hasId(targetHtml, fragment)) {
          errors.push(`${relFile}: якорь #${fragment} отсутствует в ${targetDistRel} (ссылка ${raw})`)
        }
      }
    })
  }
  $('*').each((_i, el) => {
    const attribs = (el as unknown as { attribs?: Record<string, string> }).attribs ?? {}
    for (const name of Object.keys(attribs)) {
      if (/^on/i.test(name)) errors.push(`${relFile}: inline-обработчик ${name}`)
      if (name === 'style' && /url\(\s*['"]?https?:/i.test(attribs[name] ?? '')) errors.push(`${relFile}: внешний URL в style`)
    }
  })
  const scriptsInline = $('script').filter((_i, el) => !$(el).attr('src')).text()
  if (/fetch\s*\(\s*['"]https?:/.test(scriptsInline)) errors.push(`${relFile}: inline-скрипт обращается к внешнему URL`)
}

function checkSvg(path: string, rel: string, errors: string[]): void {
  const src = readFileSync(path, 'utf8')
  if (/<script\b/i.test(src)) errors.push(`${rel}: SVG содержит script`)
  if (/\son[a-z]+\s*=/i.test(src)) errors.push(`${rel}: SVG содержит inline-обработчик`)
  if (/href\s*=\s*["']https?:/i.test(src)) errors.push(`${rel}: SVG содержит внешнюю ссылку href`)
  if (/@import|url\(\s*["']?https?:/i.test(src)) errors.push(`${rel}: SVG содержит внешний импорт`)
}

export function runVerify(options: { production?: boolean } = {}): VerifyResult {
  const errors: string[] = []
  const warnings: string[] = []
  const stats: Record<string, number | string | boolean> = {}
  const production = options.production === true

  const meta = readJson<BuildMeta>(SITE_ROOT, '.generated/build-meta.json')
  const catalog = readJson<Catalog>(SITE_ROOT, '.generated/catalog.json')
  const distribution = validateDistributionConfig(readJson(SITE_ROOT, 'config/distribution.json'))
  const compatibility = validateCompatibilityConfig(readJson(SITE_ROOT, 'config/compatibility.json'))
  try {
    assertCatalogInvariants(catalog)
  } catch (error) {
    errors.push(`Инварианты каталога: ${(error as Error).message}`)
  }
  const origin = validateOrigin(meta.origin, { allowLocalHttp: !production })
  const base = normalizeBase(meta.base)
  if (origin !== meta.origin || base !== meta.base) errors.push('build-meta: origin/base не нормализованы')
  if (production) {
    if (meta.mode !== 'production') errors.push('verify:production требует mode=production')
    if (meta.fixture || catalog.origin === 'fixture') errors.push('verify:production запрещает фикстуры')
    if (new URL(origin).protocol !== 'https:') errors.push('verify:production требует HTTPS SITE_ORIGIN')
    if (/127\.0\.0\.1|localhost|\[::1\]/.test(origin)) errors.push('verify:production запрещает локальный SITE_ORIGIN')
    if (catalog.origin === 'offline') {
      if (!catalog.paused) errors.push('offline-каталог допустим только при явной приостановке')
      if (Object.values(catalog.packages).some((slot) => slot.state === 'ready')) errors.push('offline-каталог не должен содержать ready-пакеты')
    } else if (catalog.origin !== 'github') {
      errors.push('Обычная production-сборка должна иметь origin=github или offline при приостановке')
    }
    if (!catalog.paused && !/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(catalog.repository)) {
      errors.push('production: не указан подтверждённый репозиторий выпусков')
    }
  }

  if (!existsSync(DIST_DIR)) {
    return { ok: false, errors: ['Каталог site/dist отсутствует'], warnings, stats }
  }
  const files = walkFiles(DIST_DIR)
  stats.files = files.length
  stats.origin = meta.origin
  stats.base = base
  stats.mode = meta.mode
  stats.catalogOrigin = catalog.origin

  for (const file of files) {
    const segments = file.split('/')
    if (segments.some((segment) => FORBIDDEN_SEGMENTS.has(segment))) errors.push(`Запрещённый сегмент пути в dist: ${file}`)
    const ext = extname(file).toLowerCase()
    if (FORBIDDEN_EXTENSIONS.has(ext) || file.endsWith('.pkg.tar.zst')) errors.push(`Запрещённый файл в dist: ${file}`)
    if (ext === '.json' && file !== 'docs/search-index.json') errors.push(`Неожиданный JSON в dist: ${file}`)
    if (file.endsWith('.svg') || file.endsWith('.png')) {
      if (file.endsWith('.svg')) checkSvg(resolve(DIST_DIR, file), file, errors)
    }
  }

  const required = [
    'index.html',
    '404.html',
    'changelog/index.html',
    'credits/index.html',
    'changelog/index.html',
    'docs/index.html',
    'docs/quick-start.html',
    'docs/requirements.html',
    'docs/install/choose.html',
    'docs/install/arch.html',
    'docs/install/deb.html',
    'docs/install/rpm.html',
    'docs/install/appimage.html',
    'docs/install/android.html',
    'docs/connect/pair.html',
    'docs/connect/wifi.html',
    'docs/connect/usb-network.html',
    'docs/connect/adb.html',
    'docs/connect/reconnect.html',
    'docs/use/microphone.html',
    'docs/use/calls.html',
    'docs/use/speakers.html',
    'docs/use/checks.html',
    'docs/use/profiles.html',
    'docs/use/settings.html',
    'docs/use/history.html',
    'docs/support/privacy.html',
    'docs/support/troubleshooting.html',
    'docs/support/update.html',
    'docs/support/faq.html',
    'docs/search-index.json',
    'docs/toc.html',
    'sitemap.xml',
    'brand/briskmic.svg',
    'logos/arch.svg',
    'logos/debian.svg',
    'logos/ubuntu.svg',
    'logos/fedora.png',
    'logos/appimage.svg',
  ]
  for (const file of required) {
    if (!existsSync(resolve(DIST_DIR, file))) errors.push(`Нет обязательного файла: ${file}`)
  }
  for (const entry of catalog.entries) {
    if (!existsSync(resolve(DIST_DIR, `changelog/v${entry.version}/index.html`)))
      errors.push(`Нет страницы версии v${entry.version}`)
  }
  const totalPages = Math.max(1, Math.ceil(catalog.entries.length / 20))
  for (let page = 2; page <= totalPages; page += 1) {
    if (!existsSync(resolve(DIST_DIR, `changelog/page/${page}/index.html`)))
      errors.push(`Нет страницы архива changelog/page/${page}/`)
  }

  const htmlFiles = files.filter((file) => file.endsWith('.html'))
  stats.htmlFiles = htmlFiles.length
  const htmlCache = new Map<string, string>()
  const internalLinks: { from: string; href: string }[] = []
  const externalDownloadLinks = new Set<string>()
  let indexHtml = ''

  for (const relFile of htmlFiles) {
    const full = resolve(DIST_DIR, relFile)
    const html = readFileSync(full, 'utf8')
    htmlCache.set(relFile, html)
    if (relFile === 'index.html') indexHtml = html
    if (/\{\{[a-zA-Z0-9_.-]+\}\}/.test(html)) errors.push(`${relFile}: остался необработанный токен {{...}}`)
    if (/__BRISKMIC_|__GUIDE_META__|__SEARCH_BASE__/.test(html)) errors.push(`${relFile}: остался служебный заполнитель`)
    if (production) {
      if (/example\/briskmic-fixture|Демонстрационные данные|BRISKMIC-FIXTURE/i.test(html))
        errors.push(`${relFile}: тестовые данные в production-сборке`)
    }
    const $ = cheerio.load(html)
    if (($('html').attr('lang') ?? '') !== 'ru') errors.push(`${relFile}: html lang не ru`)
    const isAux = relFile === 'docs/toc.html' || relFile === 'docs/print.html' || relFile.endsWith('404.html')
    if (!isAux && !($('title').text() ?? '').trim()) errors.push(`${relFile}: пустой title`)
    if (!isAux) {
      if (!($('meta[name="description"]').attr('content') ?? '').trim()) errors.push(`${relFile}: нет meta description`)
      const canonical = ($('link[rel="canonical"]').attr('href') ?? '').trim()
      const expectedPath = pageCanonicalPath(relFile, base)
      if (!canonical) errors.push(`${relFile}: нет canonical`)
      else {
        const expected = expectedPath ? canonicalUrl(origin, base, expectedPath.slice(base.length)) : ''
        if (expectedPath && canonical !== expected) errors.push(`${relFile}: canonical ${canonical} не совпадает с ${expected}`)
        if (production && /127\.0\.0\.1|localhost/.test(canonical)) errors.push(`${relFile}: локальный адрес в canonical`)
      }
    }
    checkHtmlLinks(relFile, html, base, origin, errors, htmlCache, internalLinks)
    $('a[href]').each((_i, el) => {
      const href = ($(el).attr('href') ?? '').trim()
      if (/^https:\/\/github\.com\/.+\/releases\/download\//.test(href)) externalDownloadLinks.add(href)
      if (/^https?:\/\//.test(href)) {
        const hrefUrl = new URL(href)
        if (hrefUrl.protocol !== 'https:') errors.push(`${relFile}: внешняя ссылка не HTTPS: ${href}`)
      }
    })
  }

  // Баннер фикстуры и признаки приостановки.
  if (/Демонстрационные данные/.test(indexHtml)) errors.push('На главной остался баннер демонстрационных данных')
  if (catalog.paused) {
    if (!/Загрузки приостановлены/.test(indexHtml)) errors.push('При downloadsPaused нет сообщения «Загрузки приостановлены»')
    if (!/История выпусков временно недоступна/.test(readFileSync(resolve(DIST_DIR, 'changelog/index.html'), 'utf8')))
      errors.push('При downloadsPaused нет сообщения «История выпусков временно недоступна»')
  }

  // Проверка строк загрузок и прямых ссылок.
  const index$ = cheerio.load(indexHtml)
  for (const def of PACKAGE_DEFINITIONS) {
    const row = index$(`[data-package="${def.kind}"]`)
    if (row.length !== 1) {
      errors.push(`На главной нет ровно одной строки формата ${def.kind}`)
      continue
    }
    const slot = catalog.packages[def.kind]
    if (row.attr('data-state') === 'ready') {
      if (slot.state !== 'ready') {
        errors.push(`Строка ${def.kind} помечена ready, но каталог недоступен`)
        continue
      }
      const hrefs = row.find('a[href]').map((_i, el) => index$(el).attr('href')).get()
      if (!hrefs.includes(slot.url)) errors.push(`Строка ${def.kind}: нет прямой ссылки на файл выпуска`)
      const text = row.text()
      if (!text.includes(slot.name)) errors.push(`Строка ${def.kind}: нет полного имени файла`)
      if (!text.includes(slot.sha256)) errors.push(`Строка ${def.kind}: нет полной SHA-256`)
      if (!text.includes(formatBytesMiB(slot.bytes))) errors.push(`Строка ${def.kind}: нет размера в МиБ`)
      if (!hrefs.includes(`${base}${def.guidePath}`)) errors.push(`Строка ${def.kind}: нет ссылки на свою инструкцию`)
      if (validateAssetUrl(slot.url, catalog.repository, catalog.entries.find((e) => e.id === catalog.currentId)?.tag ?? '', slot.name) !== null)
        errors.push(`Строка ${def.kind}: URL не принадлежит текущему выпуску`)
    } else {
      if (slot.state !== 'unavailable') errors.push(`Строка ${def.kind}: каталог ready, а DOM unavailable`)
      const hrefs = row.find('a[href]').map((_i, el) => index$(el).attr('href')).get()
      if (hrefs.some((href) => /\/releases\/download\//.test(href ?? ''))) errors.push(`Недоступная строка ${def.kind} содержит ссылку скачивания`)
      if (row.find('.btn-download').length > 0) errors.push(`Недоступная строка ${def.kind} содержит кнопку скачивания`)
      if (row.find('.package-details').length > 0) errors.push(`Недоступная строка ${def.kind} раскрывает данные файла`)
      if (!hrefs.includes(`${base}${def.guidePath}`)) errors.push(`Недоступная строка ${def.kind} потеряла ссылку на инструкцию`)
      if (slot.state === 'unavailable' && catalog.currentId !== null) {
        const expected = unavailableTitle(def.kind, slot, true)
        if (!row.text().includes(expected)) errors.push(`Недоступная строка ${def.kind}: нет сообщения «${expected}»`)
      }
    }
  }
  const allowedDownloadUrls = new Set(
    PACKAGE_DEFINITIONS.map((def) => catalog.packages[def.kind])
      .filter((slot): slot is Extract<PackageSlot, { state: 'ready' }> => slot.state === 'ready')
      .map((slot) => slot.url),
  )
  if (distribution.android.status === 'available' && distribution.android.verified && distribution.android.url) {
    allowedDownloadUrls.add(distribution.android.url)
  }
  for (const url of externalDownloadLinks) {
    if (!allowedDownloadUrls.has(url)) errors.push(`В HTML есть ссылка скачивания, которой нет среди проверенных файлов: ${url}`)
  }
  if (catalog.paused && externalDownloadLinks.size > 0) {
    errors.push('В offline-сборке с приостановленной выдачей есть прямые ссылки на файлы')
  }
  stats.readyPackages = PACKAGE_DEFINITIONS.filter((def) => catalog.packages[def.kind].state === 'ready').length

  // Проверка книги.
  const summary = readFileSync(resolve(PROJECT_ROOT, 'docs/book/src/SUMMARY.md'), 'utf8')
  const summaryEntries = [...summary.matchAll(/^\s*[-*]?\s*\[[^\]]+\]\(([^)]+\.md)\)/gm)].map((m) => m[1] as string)
  stats.chapters = summaryEntries.length
  const chapterAnchors: Record<string, string> = {
    'install/arch.md': 'arch',
    'install/deb.md': 'deb',
    'install/rpm.md': 'rpm',
    'install/appimage.md': 'appimage',
    'install/android.md': 'android',
  }
  const indexCheerio = cheerio.load(indexHtml)
  for (const entry of summaryEntries) {
    const htmlRel = `docs/${entry.replace(/\.md$/, '.html')}`
    const full = resolve(DIST_DIR, htmlRel)
    if (!existsSync(full)) {
      errors.push(`Нет главы книги: ${htmlRel}`)
      continue
    }
    const html = readFileSync(full, 'utf8')
    if (html === htmlCache.get(htmlRel)) {
      /* уже проверена выше */
    }
    const $ = cheerio.load(html)
    const main = $('#mdbook-content main')
    const text = (main.text() ?? '').replace(/\s+/g, ' ').trim()
    const contentText = ($('#mdbook-content').text() ?? '').replace(/\s+/g, ' ').trim()
    if (text.length < 120) errors.push(`${htmlRel}: слишком короткое содержимое главы (${text.length} символов)`)
    const anchor = chapterAnchors[entry] ?? 'download'
    const links = main.find('a[href]').map((_i, el) => $(el).attr('href')).get()
    if (!links.includes(`${base}#${anchor}`)) errors.push(`${htmlRel}: нет ссылки «К загрузкам» на ${base}#${anchor}`)
    if (!links.includes(base)) errors.push(`${htmlRel}: нет ссылки «На сайт briskmic» на ${base}`)
    if (!links.some((href) => (href ?? '').endsWith('toc.html'))) errors.push(`${htmlRel}: нет ссылки на оглавление toc.html`)
    if (!/Редакция руководства/.test(contentText) || !/Проверено для briskmic/.test(contentText))
      errors.push(`${htmlRel}: не видна строка редакции и проверенной версии`)
    if (anchor !== 'download' && !indexCheerio(`#${anchor}`).length) errors.push(`Якорь #${anchor} отсутствует на главной`)
    if (/P2-ACCEPTANCE|P2-DECISIONS|work-docs|\.tools\/logs|TEST-UNSIGNED|CN=Android Debug/.test(text))
      errors.push(`${htmlRel}: внутренние сведения попали в книгу`)
  }

  const usbText = (() => {
    const p = resolve(DIST_DIR, 'docs/connect/usb-network.html')
    if (!existsSync(p)) return ''
    return (cheerio.load(readFileSync(p, 'utf8'))('#mdbook-content main').text() ?? '').replace(/\s+/g, ' ')
  })()
  if (!/мобильн[а-яё]* трафик/i.test(usbText) || !/расход[а-яё]* мобильн/i.test(usbText)) errors.push('USB-глава: нет предупреждения о мобильном трафике')
  const usbWarningPos = usbText.search(/мобильн[а-яё]* трафик/i)
  const usbStepsPos = usbText.indexOf('Подключение')
  if (usbWarningPos < 0 || (usbStepsPos >= 0 && usbWarningPos > usbStepsPos)) errors.push('USB-глава: предупреждение о трафике должно идти до шагов подключения')

  for (const def of PACKAGE_DEFINITIONS) {
    const htmlPath = resolve(DIST_DIR, `docs/install/${def.kind}.html`)
    if (!existsSync(htmlPath)) continue
    const text = (cheerio.load(readFileSync(htmlPath, 'utf8'))('#mdbook-content main').text() ?? '').replace(/\s+/g, ' ')
    const slot = catalog.packages[def.kind]
    if (slot.state === 'ready') {
      if (!text.includes(slot.name)) errors.push(`Глава ${def.kind} не содержит имя файла из снимка`)
      if (!text.includes(slot.sha256)) errors.push(`Глава ${def.kind} не содержит SHA-256 из снимка`)
      if (!text.includes('sha256sum')) errors.push(`Глава ${def.kind} не содержит команду проверки`)
      const cmd = def.kind === 'arch' ? 'pacman -U' : def.kind === 'deb' ? 'apt install' : def.kind === 'rpm' ? 'dnf install' : 'chmod u+x'
      if (!text.includes(cmd)) errors.push(`Глава ${def.kind} не содержит команду установки/запуска ${cmd}`)
    } else {
      if (text.includes(`${slot.state === 'unavailable' ? 'briskmic-' : ''}`) && /pacman -U|apt install|dnf install|chmod u\+x/.test(text))
        errors.push(`Глава ${def.kind}: команда установки показана при недоступном файле`)
    }
  }
  const androidHtml = readFileSync(resolve(DIST_DIR, 'docs/install/android.html'), 'utf8')
  if (distribution.android.status === 'unavailable' && !/Публичная сборка для Android пока недоступна/.test(androidHtml))
    errors.push('Глава Android не сообщает об отсутствии публичной сборки')
  if (catalog.paused && distribution.android.url && androidHtml.includes(distribution.android.url)) {
    errors.push('В offline-книге осталась ссылка на APK при приостановленной выдаче')
  }
  if (!catalog.paused && distribution.android.status === 'available') {
    const androidUrl = distribution.android.url ?? ''
    const apkName = androidUrl.split('/').pop() ?? ''
    if (!androidUrl || !androidHtml.includes(androidUrl) || !androidHtml.includes(apkName))
      errors.push('Глава Android не содержит ссылку на подтверждённый APK из конфигурации')
  }

  // Индекс поиска.
  const searchIndexPath = resolve(DIST_DIR, 'docs/search-index.json')
  if (existsSync(searchIndexPath)) {
    const parsed = JSON.parse(readFileSync(searchIndexPath, 'utf8')) as { schema?: number; sections?: { url: string; heading: string; text: string }[] }
    if (parsed.schema !== 1 || !Array.isArray(parsed.sections) || parsed.sections.length === 0) errors.push('search-index.json: неверная структура')
    else {
      stats.searchSections = parsed.sections.length
      let badUrls = 0
      for (const section of parsed.sections) {
        const [pathPart, hashPart] = section.url.split('#')
        const docRel = pathPart === '' ? 'docs/index.html' : `docs/${pathPart}`
        const full = resolve(DIST_DIR, docRel)
        if (!existsSync(full)) {
          errors.push(`search-index: нет файла ${docRel} для ${section.url}`)
          badUrls += 1
          continue
        }
        if (hashPart && !hasId(readFileSync(full, 'utf8'), hashPart)) {
          errors.push(`search-index: нет якоря #${hashPart} в ${docRel}`)
          badUrls += 1
        }
      }
      if (badUrls === 0) stats.searchUrlsOk = true
      const allText = parsed.sections.map((s) => `${s.heading} ${s.text}`).join(' ').toLowerCase()
      for (const term of ['микрофон', 'модем', 'диагностика', 'pipewire', 'appimage', 'adb']) {
        if (!allText.includes(term)) errors.push(`search-index: не найден термин «${term}»`)
      }
      if (parsed.sections.some((s) => s.url.startsWith('print.html') || s.url.startsWith('404.html') || s.url.startsWith('toc.html')))
        errors.push('search-index: служебные страницы попали в индекс')
      if (parsed.sections.some((s) => s.url.startsWith('index.html'))) errors.push('search-index: дубликат index.html попал в индекс')
    }
  }

  // Sitemap.
  const sitemapPath = resolve(DIST_DIR, 'sitemap.xml')
  if (existsSync(sitemapPath)) {
    const xml = readFileSync(sitemapPath, 'utf8')
    const locs = [...xml.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1] as string)
    stats.sitemapUrls = locs.length
    if (locs.length === 0) errors.push('sitemap.xml пуст')
    if (new Set(locs).size !== locs.length) errors.push('sitemap.xml содержит дубликаты')
    for (const loc of locs) {
      if (!loc.startsWith(`${origin}${base}`)) errors.push(`sitemap: адрес вне базы ${loc}`)
      if (loc.includes('/print.html') || loc.includes('/404.html') || loc.includes('/toc.html'))
        errors.push(`sitemap: служебный адрес ${loc}`)
      if (locs.some((other) => other !== loc && other === `${loc.replace(/\/$/, '')}/index.html`)) errors.push(`sitemap: дубликат index.html ${loc}`)
    }
    if (!locs.includes(canonicalUrl(origin, base, 'docs/'))) errors.push('sitemap: нет канонического адреса docs/')
  }
  const tocHtml = resolve(DIST_DIR, 'docs/toc.html')
  if (existsSync(tocHtml)) {
    const toc = readFileSync(tocHtml, 'utf8')
    if (/https?:\/\/(?!github\.com)/.test(toc.replace(/https:\/\/github\.com[^"']*/g, ''))) {
      /* допустимые внешние ссылки в toc не ожидаются, но проверяем ресурсы отдельно */
    }
  }

  // Проверка отсутствия обращений к GitHub API из клиентских файлов.
  for (const file of files) {
    if (!/\.(?:js|mjs|html)$/.test(file)) continue
    const text = readFileSync(resolve(DIST_DIR, file), 'utf8')
    if (/api\.github\.com/.test(text)) errors.push(`${file}: клиент обращается к api.github.com`)
    if (/Authorization\s*:|Bearer\s+gh[pous]/.test(text)) errors.push(`${file}: похоже на токен/авторизацию в статике`)
  }
  if (errors.some((error) => /api\.github\.com/.test(error))) {
    /* уже учтено */
  }

  const result: VerifyResult = { ok: errors.length === 0, errors, warnings, stats }
  writeFileSync(resolve(GENERATED_DIR, 'verify-report.json'), JSON.stringify(result, null, 2) + '\n', 'utf8')
  return result
}

export function printVerifyResult(result: VerifyResult): void {
  if (result.ok) {
    console.log(`[verify] OK: файлов=${result.stats.files}, HTML=${result.stats.htmlFiles}, глав=${result.stats.chapters}, разделов поиска=${result.stats.searchSections}, sitemap=${result.stats.sitemapUrls}`)
    for (const warning of result.warnings) console.warn(`[verify] предупреждение: ${warning}`)
  } else {
    console.error(`[verify] ОШИБОК: ${result.errors.length}`)
    for (const error of result.errors.slice(0, 80)) console.error(`  - ${error}`)
    if (result.errors.length > 80) console.error(`  … и ещё ${result.errors.length - 80}`)
    for (const warning of result.warnings) console.warn(`[verify] предупреждение: ${warning}`)
  }
}
