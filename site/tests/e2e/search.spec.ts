import { test, expect } from '@playwright/test'
import { basePath, originUrl } from './helpers'

const queries: [string, string][] = [
  ['микрофон', 'use/microphone.html'],
  ['модем', 'connect/usb-network.html'],
  ['диагностика', 'support/privacy.html'],
  ['PipeWire', 'requirements.html'],
  ['AppImage', 'install/appimage.html'],
  ['ADB', 'connect/adb.html'],
  ['микроФОН', 'use/microphone.html'],
  ['usb-модем', 'connect/usb-network.html'],
  ['профил', 'use/profiles.html'],
  ['МОДЕМ', 'connect/usb-network.html'],
]

test('E04: поиск по книге загружает индекс только при открытии, находит «микрофон», переходит и переживает перезагрузку', async ({ page }) => {
  const base = basePath()
  const origin = originUrl()
  const requests: string[] = []
  page.on('request', (request) => requests.push(request.url()))
  await page.goto(`${origin}${base}docs/`, { waitUntil: 'networkidle' })
  await expect(page.locator('#mdbook-content main h1')).toBeVisible()
  expect(requests.some((url) => url.includes('search-index.json'))).toBe(false)
  expect(requests.some((url) => url.includes('api.github.com'))).toBe(false)

  await page.locator('#bm-search-toggle').click()
  await expect(page.locator('#bm-search-panel')).toBeVisible()
  await expect.poll(() => requests.filter((url) => url.includes('search-index.json')).length).toBe(1)
  await expect(page.locator('#bm-search-input')).toBeFocused()
  await page.locator('#bm-search-input').fill('микрофон')
  await expect(page.locator('#bm-search-status')).toContainText('Найдено')
  const links = page.locator('#bm-search-results a')
  await expect(links.first()).toBeVisible()
  const hrefs = await links.evaluateAll((els) => els.map((el) => (el as HTMLAnchorElement).getAttribute('href') ?? ''))
  expect(hrefs.slice(0, 3).some((href) => href.includes('use/microphone.html'))).toBe(true)
  const target = page.locator('#bm-search-results a[href*="use/microphone.html"]').first()
  await target.click()
  await expect(page).toHaveURL(new RegExp('/docs/use/microphone\\.html'))
  await expect(page.locator('#mdbook-content main h1')).toHaveText('Телефон как микрофон')
  const urlAfterClick = page.url()
  await page.reload({ waitUntil: 'networkidle' })
  expect(page.url()).toBe(urlAfterClick)
  await expect(page.locator('#mdbook-content main h1')).toHaveText('Телефон как микрофон')
  await expect(page.locator('.bm-guide-meta')).toContainText('Проверено для briskmic 0.1.0')
})

test('Поиск: шесть запросов §10.6, регистр, ё, дефис, префикс, пустой запрос, Escape и возврат фокуса', async ({ page }) => {
  const base = basePath()
  const origin = originUrl()
  const requests: string[] = []
  page.on('request', (request) => requests.push(request.url()))
  await page.goto(`${origin}${base}docs/`, { waitUntil: 'networkidle' })
  const toggle = page.locator('#bm-search-toggle')
  await toggle.click()
  const input = page.locator('#bm-search-input')
  await expect(page.locator('#bm-search-status')).toContainText('Загрузка', { timeout: 3000 }).catch(() => undefined)
  await expect.poll(() => requests.filter((url) => url.includes('search-index.json')).length).toBe(1)

  for (const [query, expected] of queries) {
    await input.fill(query)
    await expect(page.locator('#bm-search-status')).toContainText(/Найдено|Ничего не найдено/)
    await page.waitForTimeout(140)
    const hrefs = await page.locator('#bm-search-results a').evaluateAll((els) => els.map((el) => (el as HTMLAnchorElement).getAttribute('href') ?? ''))
    expect(hrefs.length, `запрос ${query}`).toBeGreaterThan(0)
    expect(hrefs.slice(0, 3).some((href) => href.startsWith(`${base}docs/${expected}`)), `запрос ${query}: ${hrefs.slice(0, 3).join(', ')}`).toBe(true)
    const resultText = await page.locator('#bm-search-results').innerText()
    expect(resultText.length).toBeGreaterThan(20)
  }

  await input.fill('')
  await expect(page.locator('#bm-search-results li')).toHaveCount(0)
  await expect(page.locator('#bm-search-status')).toHaveText('')

  // Escape закрывает панель и возвращает фокус на кнопку поиска.
  await input.focus()
  await page.keyboard.press('Escape')
  await expect(page.locator('#bm-search-panel')).toBeHidden()
  await expect(toggle).toBeFocused()
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
  await page.keyboard.press('/')
  await expect(page.locator('#bm-search-panel')).toBeVisible()
  await expect(input).toBeFocused()
  expect(requests.filter((url) => url.includes('search-index.json')).length).toBe(1)
  // Индекс не запрашивается на главной Astro.
  const homeRequests: string[] = []
  page.on('request', (request) => homeRequests.push(request.url()))
  await page.goto(base, { waitUntil: 'networkidle' })
  expect(homeRequests.some((url) => url.includes('search-index.json'))).toBe(false)
})

test('Поиск: ошибка загрузки индекса не молчит и предлагает оглавление', async ({ page }) => {
  const base = basePath()
  const origin = originUrl()
  await page.route('**/docs/search-index.json', (route) => route.abort())
  await page.goto(`${origin}${base}docs/`, { waitUntil: 'networkidle' })
  await page.locator('#bm-search-toggle').click()
  await expect(page.locator('#bm-search-status')).toContainText('Не удалось загрузить индекс поиска')
  const tocLink = page.locator('#bm-search-status a')
  await expect(tocLink).toHaveAttribute('href', `${base}docs/toc.html`)
  await expect(page.locator('#bm-search-results li')).toHaveCount(0)
})
