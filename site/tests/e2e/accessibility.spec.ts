import { test, expect } from '@playwright/test'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { gzipSync } from 'node:zlib'
import { basePath, currentVersion, isFixtureCatalog, originUrl, readCatalog, readySlot, siteRoot } from './helpers'

function parseColor(value: string): [number, number, number] {
  const match = /rgba?\(([^)]+)\)/.exec(value)
  if (!match) throw new Error(`Не разобрать цвет: ${value}`)
  const parts = (match[1] ?? '').split(',').map((part) => Number(part.trim()))
  return [parts[0] ?? 0, parts[1] ?? 0, parts[2] ?? 0]
}

function luminance([r, g, b]: [number, number, number]): number {
  const channel = (v: number): number => {
    const s = v / 255
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
  }
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

function contrast(a: string, b: string): number {
  const l1 = luminance(parseColor(a))
  const l2 = luminance(parseColor(b))
  const [hi, lo] = l1 > l2 ? [l1, l2] : [l2, l1]
  return (hi + 0.05) / (lo + 0.05)
}

test('Клавиатура: пропуск к содержимому, радиогруппа, FAQ, мобильное меню и фокус', async ({ page }) => {
  const base = basePath()
  await page.goto(base, { waitUntil: 'networkidle' })
  await page.keyboard.press('Tab')
  const skip = page.locator('.skip-link')
  await expect(skip).toBeFocused()
  const box = await skip.boundingBox()
  expect(box!.y).toBeGreaterThanOrEqual(0)
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(/#main-content$/)

  await page.locator('#mode-mic').focus()
  await page.keyboard.press('ArrowRight')
  await expect(page.locator('#mode-spk')).toBeChecked()
  await page.keyboard.press('ArrowLeft')
  await expect(page.locator('#mode-mic')).toBeChecked()

  const faqSummary = page.locator('.faq-item summary').first()
  await faqSummary.focus()
  await page.keyboard.press('Enter')
  await expect(page.locator('.faq-item').first()).toHaveAttribute('open', '')
  await expect(page.locator('.faq-item .faq-answer').first()).toBeVisible()
  await page.keyboard.press('Space')
  await expect(page.locator('.faq-item').first()).not.toHaveAttribute('open', '')

  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto(base, { waitUntil: 'networkidle' })
  const summary = page.locator('.mobile-menu summary')
  await summary.focus()
  await page.keyboard.press('Enter')
  await expect(page.locator('.mobile-menu')).toHaveAttribute('open', '')
  await expect(page.locator('.menu-panel a').first()).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(page.locator('.mobile-menu')).not.toHaveAttribute('open', '')
  await expect(summary).toBeFocused()
  await expect(page.locator('.header-download')).toBeVisible()
})

test('Темы: переключение, сохранение, контраст и локальные знаки в обеих темах', async ({ page }) => {
  const base = basePath()
  const origin = originUrl()
  await page.goto(base, { waitUntil: 'networkidle' })
  const root = page.locator('html')
  await page.locator('#theme-toggle').click()
  await expect(root).toHaveAttribute('data-theme', 'dark')
  await page.waitForTimeout(250)
  await page.reload({ waitUntil: 'networkidle' })
  await expect(root).toHaveAttribute('data-theme', 'dark')
  const dark = await page.evaluate(() => {
    const read = (sel: string) => {
      const el = document.querySelector(sel) as HTMLElement
      const cs = getComputedStyle(el)
      return { color: cs.color, background: cs.backgroundColor }
    }
    return {
      body: { color: getComputedStyle(document.body).color, background: getComputedStyle(document.body).backgroundColor },
      lead: read('.hero-lead'),
      button: read('.hero-actions .btn-primary'),
      link: read('.hero-actions .text-link'),
    }
  })
  const darkBg = dark.body.background
  expect(contrast(dark.body.color, darkBg)).toBeGreaterThanOrEqual(4.5)
  expect(contrast(dark.lead.color, darkBg)).toBeGreaterThanOrEqual(4.5)
  expect(contrast(dark.button.color, dark.button.background)).toBeGreaterThanOrEqual(4.5)
  expect(contrast(dark.link.color, darkBg)).toBeGreaterThanOrEqual(4.5)

  await page.locator('#theme-toggle').click()
  await expect(root).toHaveAttribute('data-theme', 'light')
  await page.waitForTimeout(250)
  const light = await page.evaluate(() => {
    const read = (sel: string) => {
      const el = document.querySelector(sel) as HTMLElement
      const cs = getComputedStyle(el)
      return { color: cs.color, background: cs.backgroundColor }
    }
    return {
      body: { color: getComputedStyle(document.body).color, background: getComputedStyle(document.body).backgroundColor },
      lead: read('.hero-lead'),
      button: read('.hero-actions .btn-primary'),
    }
  })
  expect(contrast(light.body.color, light.body.background)).toBeGreaterThanOrEqual(4.5)
  expect(contrast(light.lead.color, light.body.background)).toBeGreaterThanOrEqual(4.5)
  expect(contrast(light.button.color, light.button.background)).toBeGreaterThanOrEqual(4.5)

  const images = await page.locator('.logo-plate img, .brand img').evaluateAll((els) =>
    els.map((el) => ({ src: (el as HTMLImageElement).currentSrc, ok: (el as HTMLImageElement).complete && (el as HTMLImageElement).naturalWidth > 0, alt: el.getAttribute('alt') })),
  )
  expect(images.length).toBeGreaterThanOrEqual(7)
  for (const image of images) {
    expect(image.ok, image.src).toBe(true)
    expect(image.src.startsWith(origin)).toBe(true)
  }
  // В книге тема briskmic и русские подписи кнопок.
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.goto(`${origin}${base}docs/`, { waitUntil: 'networkidle' })
  const bookColors = await page.evaluate(() => ({
    bg: getComputedStyle(document.body).backgroundColor,
    fg: getComputedStyle(document.body).color,
    searchLabel: document.querySelector('#bm-search-toggle')?.getAttribute('aria-label'),
    themeLabel: document.querySelector('#mdbook-theme-toggle')?.getAttribute('aria-label'),
    themeOptions: [...document.querySelectorAll('#mdbook-theme-list .theme')].map((el) => el.textContent),
  }))
  expect(contrast(bookColors.fg, bookColors.bg)).toBeGreaterThanOrEqual(4.5)
  expect(bookColors.searchLabel).toContain('поиск')
  expect(bookColors.themeLabel).toContain('тему')
  expect(bookColors.themeOptions).toContain('Светлая')
  expect(bookColors.themeOptions).toContain('Тёмная')
})

test('Адаптивность: 320–1920 px, первый экран 390×844 и 1366×768, длинное имя файла и сумма', async ({ page }) => {
  const base = basePath()
  for (const width of [320, 390, 768, 1024, 1366, 1920]) {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 768 })
    await page.goto(base, { waitUntil: 'networkidle' })
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
    expect(overflow, `ширина ${width}`).toBeLessThanOrEqual(1)
    await expect(page.locator('#hero-title')).toBeVisible()
    if (width === 390) {
      const primary = await page.locator('.hero-actions .btn-primary').boundingBox()
      expect(primary!.y + primary!.height).toBeLessThanOrEqual(844)
      await expect(page.getByText('Направление звука')).toBeVisible()
      await expect(page.locator('.mobile-menu summary')).toBeVisible()
    }
    if (width === 1366) {
      const title = await page.locator('#hero-title').boundingBox()
      const primary = await page.locator('.hero-actions .btn-primary').boundingBox()
      const secondary = await page.locator('.hero-actions .text-link').boundingBox()
      const downloadTitle = await page.locator('#download-title').boundingBox()
      expect(title!.y + title!.height).toBeLessThan(768)
      expect(primary!.y + primary!.height).toBeLessThan(768)
      expect(secondary!.y + secondary!.height).toBeLessThan(768)
      expect(downloadTitle!.y).toBeLessThan(768)
      await expect(page.locator('.primary-nav')).toBeVisible()
      const fontSize = await page.locator('#hero-title').evaluate((el) => parseFloat(getComputedStyle(el).fontSize))
      expect(fontSize).toBeGreaterThanOrEqual(36)
      expect(fontSize).toBeLessThanOrEqual(72)
    }
  }

  await page.setViewportSize({ width: 320, height: 720 })
  await page.goto(base, { waitUntil: 'networkidle' })
  const row = page.locator('[data-package="deb"]')
  if ((await row.locator('.package-details').count()) > 0) {
    await row.locator('summary').click()
    await row.locator('#filename-deb').evaluate((el) => {
      el.textContent = 'briskmic_1.4.0-1_amd64_very-long-distribution-package-name-for-testing-wrapping-behavior-without-overflow.deb'
    })
    const overflowAfter = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
    expect(overflowAfter).toBeLessThanOrEqual(1)
    const filenameBox = await row.locator('#filename-deb').boundingBox()
    expect(filenameBox!.width).toBeLessThanOrEqual(320)
  }

  const paths = ['changelog/', 'docs/', 'docs/install/choose.html', 'docs/support/troubleshooting.html']
  const version = readCatalog().entries[0]?.version
  if (version) paths.push(`changelog/v${version}/`)
  for (const path of paths) {
    for (const width of [320, 390, 1366]) {
      await page.setViewportSize({ width, height: 800 })
      await page.goto(`${base}${path}`, { waitUntil: 'networkidle' })
      const diff = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
      expect(diff, `${path} @ ${width}`).toBeLessThanOrEqual(1)
    }
  }
})

test('E06: без JavaScript работают главная, переключение направления, загрузки, история, книга и глубокая глава', async ({ browser }) => {
  const base = basePath()
  const origin = originUrl()
  const catalog = readCatalog()
  const debSlot = catalog.packages.deb
  const context = await browser.newContext({ javaScriptEnabled: false, viewport: { width: 1280, height: 900 } })
  const page = await context.newPage()
  await page.goto(base)
  await expect(page.locator('#hero-title')).toBeVisible()
  await expect(page.locator('html')).toHaveClass(/no-js/)
  await expect(page.locator('.scene--mic')).toBeVisible()
  await expect(page.locator('.scene-caption--mic')).toContainText('briskmic Microphone')
  await page.locator('label[for="mode-spk"]').click()
  await expect(page.locator('.scene--spk')).toBeVisible()
  await expect(page.locator('.scene--mic')).toBeHidden()
  await expect(page.locator('.scene-caption--spk')).toContainText('briskmic Speakers')
  if (debSlot.state === 'ready') {
    const link = page.locator('[data-package="deb"] a.btn-download')
    await expect(link).toHaveAttribute('href', debSlot.url)
    await expect(page.locator('[data-package="deb"] .package-details')).toContainText(debSlot.name)
  } else {
    await expect(page.locator('[data-package="deb"] .status-box')).toBeVisible()
    await expect(page.locator('[data-package="deb"] .btn-download')).toHaveCount(0)
  }
  await page.locator('.primary-nav a', { hasText: 'Изменения' }).click()
  const expectedEntries = readCatalog().entries.length
  if (expectedEntries > 0) await expect(page.locator('.release-entry')).toHaveCount(Math.min(20, expectedEntries))
  else await expect(page.locator('.empty-state')).toBeVisible()
  await page.locator('.primary-nav a', { hasText: 'Руководство' }).click()
  await expect(page.locator('#mdbook-content main h1')).toBeVisible()
  await expect(page.locator('#bm-search-toggle')).toBeHidden()
  await expect(page.locator('.bm-menu-link[href$="toc.html"]')).toBeVisible()
  await page.goto(`${origin}${base}docs/install/arch.html`)
  await expect(page.locator('#mdbook-content main h1')).toHaveText('Arch Linux')
  await expect(page.locator('#mdbook-content main').getByRole('link', { name: 'К загрузкам' })).toBeVisible()
  await expect(page.locator('#mdbook-content main').getByRole('link', { name: 'На сайт briskmic' })).toBeVisible()
  await context.close()
})

test('E10 и бюджет: нет внешних запросов и API, сайт работает при заблокированной внешней сети', async ({ page }, testInfo) => {
  const base = basePath()
  const origin = originUrl()
  const external: string[] = []
  page.on('request', (request) => {
    const url = request.url()
    if (!url.startsWith(origin) && !url.startsWith('data:') && !url.startsWith('blob:')) external.push(url)
  })
  await page.goto(base, { waitUntil: 'networkidle' })
  expect(external).toEqual([])
  await expect(page.locator('#hero-title')).toBeVisible()
  await page.route('**/*', (route) => {
    const url = route.request().url()
    if (url.startsWith(origin)) return route.continue()
    return route.abort()
  })
  await page.reload({ waitUntil: 'networkidle' })
  await expect(page.locator('#hero-title')).toBeVisible()
  const version = currentVersion()
  if (version) await expect(page.locator('#download .version-chip')).toContainText(version)
  else await expect(page.locator('#download .version-chip')).toBeVisible()
  await page.locator('.primary-nav a', { hasText: 'Руководство' }).click()
  await expect(page.locator('#mdbook-content main h1')).toBeVisible()

  // Бюджет статики главной (без пакетов): JS и CSS после gzip, суммарно все ресурсы первого экрана.
  const html = readFileSync(resolve(siteRoot, 'dist/index.html'))
  const htmlText = html.toString('utf8')
  const assets = new Set<string>()
  for (const match of htmlText.matchAll(/(?:src|href)="(\/[^"]+\.(?:css|js|png|svg))"/g)) {
    const raw = match[1] as string
    if (!raw.startsWith(base)) continue
    const rel = raw.slice(base.length)
    if (rel.startsWith('brand/') || rel.startsWith('logos/') || rel.startsWith('_astro/')) assets.add(rel)
  }
  let jsGzip = 0
  let cssGzip = 0
  let total = gzipSync(html).byteLength
  for (const match of htmlText.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/g)) {
    const attrs = match[1] ?? ''
    const body = match[2] ?? ''
    if (!/\bsrc=/.test(attrs) && body.trim()) jsGzip += gzipSync(Buffer.from(body)).byteLength
  }
  for (const rel of assets) {
    const file = resolve(siteRoot, 'dist', rel)
    const data = readFileSync(file)
    if (rel.endsWith('.js')) {
      const gz = gzipSync(data).byteLength
      jsGzip += gz
      total += gz
    } else if (rel.endsWith('.css')) {
      const gz = gzipSync(data).byteLength
      cssGzip += gz
      total += gz
    } else {
      total += data.byteLength
    }
  }
  const metrics = { jsGzip, cssGzip, total, assets: [...assets] }
  testInfo.annotations.push({ type: 'budget', description: JSON.stringify(metrics) })
  console.log('[budget]', metrics)
  expect(jsGzip).toBeLessThanOrEqual(35 * 1024)
  expect(cssGzip).toBeLessThanOrEqual(45 * 1024)
  expect(total).toBeLessThanOrEqual(500 * 1024)
})

test('Структура: один h1, осмысленные заголовки, lang=ru, без сторонних ресурсов', async ({ page }) => {
  const base = basePath()
  const pages: [string, string][] = [
    ['', 'Телефон как микрофон'],
    ['changelog/', 'Журнал изменений'],
    ['docs/', 'Что делает briskmic'],
    ['docs/install/arch.html', 'Arch Linux'],
    ['credits/', 'Источники'],
    ['404.html', 'Страница не найдена'],
  ]
  const latest = readCatalog().entries[0]
  if (latest) pages.splice(2, 0, [`changelog/v${latest.version}/`, latest.version])
  for (const [path, expected] of pages) {
    await page.goto(`${base}${path}`, { waitUntil: 'networkidle' })
    await expect(page.locator('html')).toHaveAttribute('lang', 'ru')
    await expect(page.locator('h1')).toHaveCount(1)
    await expect(page.locator('h1')).toContainText(expected)
    const title = await page.title()
    expect(title.length).toBeGreaterThan(3)
    expect(title.toLowerCase()).toContain('briskmic')
    const externalResources = await page.evaluate(() => {
      const urls: string[] = []
      for (const el of document.querySelectorAll('script[src], link[rel="stylesheet"][href], img[src]')) {
        const raw = el.getAttribute('src') ?? el.getAttribute('href') ?? ''
        if (/^https?:\/\//.test(raw)) urls.push(raw)
      }
      return urls
    })
    expect(externalResources).toEqual([])
    const names = await page.locator('a, button, summary').evaluateAll((els) =>
      els.filter((el) => {
        const style = getComputedStyle(el)
        return style.display !== 'none' && style.visibility !== 'hidden'
      }).map((el) => ((el.getAttribute('aria-label') ?? el.textContent ?? '').trim())),
    )
    for (const name of names) expect(name.length, `${path}: пустое доступное имя`).toBeGreaterThan(0)
  }
})
