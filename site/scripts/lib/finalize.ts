import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import * as cheerio from 'cheerio'
import { canonicalUrl } from '../../src/lib/routes'
import { escapeHtml } from '../../src/lib/markdown'
import { readSummaryOrder } from './book'
import { DIST_DIR, GENERATED_DIR, PROJECT_ROOT } from './build-env'
import type { Catalog } from '../../src/lib/types'

export type SearchSection = {
  url: string
  title: string
  heading: string
  text: string
}

export type SearchIndex = {
  schema: 1
  sections: SearchSection[]
}

function clean(text: string): string {
  return text.replace(/\s+/g, ' ').trim()
}

function chapterHtmlFile(summaryEntry: string): string {
  return summaryEntry.replace(/\.html$/, '.html')
}

function injectBookMeta(
  html: string,
  options: { origin: string; base: string; canonicalPath: string; description: string; title: string },
): string {
  const $ = cheerio.load(html)
  const head = $('head')
  const canonical = canonicalUrl(options.origin, options.base, options.canonicalPath)
  if ($('link[rel="canonical"]').length === 0) {
    head.append(`<link rel="canonical" href="${escapeHtml(canonical)}">`)
  }
  if ($('meta[name="description"]').length === 0) {
    head.append(`<meta name="description" content="${escapeHtml(options.description)}">`)
  }
  if ($('meta[property="og:title"]').length === 0) {
    const ogImage = `${options.origin}${options.base}brand/briskmic-256.png`
    head.append(
      `<meta property="og:type" content="article">` +
        `<meta property="og:locale" content="ru_RU">` +
        `<meta property="og:site_name" content="briskmic">` +
        `<meta property="og:title" content="${escapeHtml(options.title)}">` +
        `<meta property="og:description" content="${escapeHtml(options.description)}">` +
        `<meta property="og:url" content="${escapeHtml(canonical)}">` +
        `<meta property="og:image" content="${escapeHtml(ogImage)}">` +
        `<meta name="twitter:card" content="summary_large_image">`,
    )
  }
  return $.html()
}

function extractSections($: cheerio.CheerioAPI, main: any, pageUrl: string): SearchSection[] {
  const firstH1 = clean(main.find('h1').first().text())
  const chapterTitle = firstH1 || clean($('title').first().text()).replace(/\s*·.*$/, '') || 'Глава'
  const sections: { heading: string; anchor: string; parts: string[] }[] = []
  let current = { heading: chapterTitle, anchor: '', parts: [] as string[] }
  sections.push(current)
  let firstHeadingSeen = false

  const flushNode = (el: any): void => {
    const tag = (el.tagName ?? el.name ?? '').toString().toLowerCase()
    if (/^h[1-4]$/.test(tag)) {
      const text = clean($(el).text())
      if (!text) return
      if (tag === 'h1' && !firstHeadingSeen) {
        firstHeadingSeen = true
        current.heading = text
        current.anchor = ''
        return
      }
      if (tag === 'h1') firstHeadingSeen = true
      const id = $(el).attr('id')
      current = { heading: text, anchor: id ? `#${id}` : '', parts: [] }
      sections.push(current)
      return
    }
    if (tag === 'script' || tag === 'style' || tag === 'nav') return
    const hasHeadingDescendant = $(el).find('h1,h2,h3,h4').length > 0
    if (hasHeadingDescendant) {
      $(el)
        .children()
        .toArray()
        .forEach((child: any) => flushNode(child))
      return
    }
    const text = clean($(el).text())
    if (text) current.parts.push(text)
  }

  for (const child of main.children().toArray()) flushNode(child)

  const result: SearchSection[] = []
  for (const section of sections) {
    const text = clean(section.parts.join(' '))
    if (!text && section.heading === chapterTitle) continue
    result.push({
      url: pageUrl + section.anchor,
      title: chapterTitle,
      heading: section.heading || chapterTitle,
      text,
    })
  }
  return result
}

export function finalizeBookArtifacts(options: {
  origin: string
  base: string
  catalog: Catalog
  guideEdition: string
  guideVerified: string
}): { sections: number; chapters: number } {
  const docsDir = resolve(DIST_DIR, 'docs')
  const summary = readSummaryOrder(PROJECT_ROOT)
  if (summary.length === 0) throw new Error('SUMMARY.md не содержит глав')
  const allSections: SearchSection[] = []
  let processed = 0
  for (let index = 0; index < summary.length; index += 1) {
    const entry = chapterHtmlFile(summary[index] as string)
    let htmlPath = resolve(docsDir, entry)
    if (!existsSync(htmlPath) && index === 0) {
      const fallback = resolve(docsDir, 'index.html')
      if (existsSync(fallback)) htmlPath = fallback
    }
    if (!existsSync(htmlPath)) throw new Error(`Не найден собранный файл главы: docs/${entry}`)
    const html = readFileSync(htmlPath, 'utf8')
    const $ = cheerio.load(html)
    const mainWrapper = $('#mdbook-content main').first()
    const main: any = mainWrapper.length > 0 ? mainWrapper : $('main').first()
    if (main.length === 0) throw new Error(`В главе docs/${entry} нет <main>`)
    const pageUrl = index === 0 ? '' : entry
    allSections.push(...extractSections($, main, pageUrl))
    const chapterTitle = clean($('h1').first().text()) || entry
    const description = `${chapterTitle} — руководство пользователя briskmic: установка, подключение, звук, проверка и устранение неполадок.`
    const canonicalPath = index === 0 ? 'docs/' : `docs/${entry}`
    const patched = injectBookMeta(html, {
      origin: options.origin,
      base: options.base,
      canonicalPath,
      description,
      title: `${chapterTitle} · briskmic`,
    })
    writeFileSync(htmlPath, patched, 'utf8')
    if (index === 0) {
      const indexHtml = resolve(docsDir, 'index.html')
      if (existsSync(indexHtml) && indexHtml !== htmlPath) {
        const indexSource = readFileSync(indexHtml, 'utf8')
        writeFileSync(
          indexHtml,
          injectBookMeta(indexSource, {
            origin: options.origin,
            base: options.base,
            canonicalPath: 'docs/',
            description,
            title: `${chapterTitle} · briskmic`,
          }),
          'utf8',
        )
      }
    }
    processed += 1
  }

  // 404 и печатная версия не индексируются как самостоятельные главы, но получают корректные метаданные.
  for (const extra of ['print.html', '404.html']) {
    const extraPath = resolve(docsDir, extra)
    if (!existsSync(extraPath)) continue
    const src = readFileSync(extraPath, 'utf8')
    const $ = cheerio.load(src)
    if (extra === 'print.html') {
      // mdBook в печатной версии укорачивает ссылки вида /base/ до /base; возвращаем базу с конечным слешем.
      const baseNoSlash = options.base === '/' ? '' : options.base.slice(0, -1)
      $('a[href]').each((_i, el) => {
        const href = $(el).attr('href')
        if (!href) return
        if (href === baseNoSlash) $(el).attr('href', options.base)
        else if (baseNoSlash && href.startsWith(`${baseNoSlash}#`)) $(el).attr('href', options.base + href.slice(baseNoSlash.length))
      })
      if ($('meta[name="robots"]').length === 0) {
        $('head').append('<meta name="robots" content="noindex, nofollow">')
      }
    }
    if (extra === '404.html') {
      $('head').append(`<meta name="robots" content="noindex, nofollow">`)
    }
    writeFileSync(extraPath, $.html(), 'utf8')
  }

  if (allSections.length === 0) throw new Error('Индекс поиска пуст')
  const index: SearchIndex = { schema: 1, sections: allSections }
  writeFileSync(resolve(docsDir, 'search-index.json'), JSON.stringify(index), 'utf8')
  return { sections: allSections.length, chapters: processed }
}

export function buildSitemap(options: { origin: string; base: string; catalog: Catalog }): number {
  const { origin, base, catalog } = options
  const summary = readSummaryOrder(PROJECT_ROOT)
  const routes: string[] = []
  routes.push('')
  routes.push('changelog/')
  for (const entry of catalog.entries) routes.push(`changelog/v${entry.version}/`)
  const totalPages = Math.max(1, Math.ceil(catalog.entries.length / 20))
  for (let page = 2; page <= totalPages; page += 1) routes.push(`changelog/page/${page}/`)
  routes.push('credits/')
  routes.push('docs/')
  for (let index = 1; index < summary.length; index += 1) {
    routes.push(`docs/${chapterHtmlFile(summary[index] as string)}`)
  }
  const uniq = Array.from(new Set(routes))
  const urls = uniq
    .map((route) => `  <url><loc>${escapeHtml(canonicalUrl(origin, base, route))}</loc></url>`)
    .join('\n')
  const xml = `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`
  writeFileSync(resolve(DIST_DIR, 'sitemap.xml'), xml, 'utf8')
  return uniq.length
}

export function writeMetaFiles(options: {
  origin: string
  base: string
  catalog: Catalog
}): void {
  // Файл для проверок и для внешних статических серверов не требуется; пишем только в .generated.
  writeFileSync(
    resolve(GENERATED_DIR, 'finalize-meta.json'),
    JSON.stringify({ origin: options.origin, base: options.base, generatedAt: new Date().toISOString() }, null, 2) + '\n',
    'utf8',
  )
}
