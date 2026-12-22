import { chromium } from '@playwright/test'
import { mkdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { startPreviewServer } from './preview'
import { readGeneratedCatalog, SITE_ROOT } from './lib/build-env'

async function main(): Promise<void> {
  const outDir = resolve(SITE_ROOT, 'evidence/screenshots')
  mkdirSync(outDir, { recursive: true })
  const { server, url } = await startPreviewServer({ quiet: true })
  const browser = await chromium.launch()
  const context = await browser.newContext({ viewport: { width: 1366, height: 768 }, deviceScaleFactor: 1, reducedMotion: 'reduce' })
  const page = await context.newPage()
  const shot = async (name: string): Promise<void> => {
    await page.screenshot({ path: resolve(outDir, name), animations: 'disabled' })
    console.log('[evidence]', name)
  }

  await page.goto(url, { waitUntil: 'networkidle' })
  await page.waitForTimeout(200)
  await shot('home-hero-1366-light.png')
  await page.screenshot({ path: resolve(outDir, 'home-full-1366-light.png'), fullPage: true, animations: 'disabled' })
  await page.locator('#theme-toggle').click()
  await page.waitForTimeout(250)
  await shot('home-hero-1366-dark.png')
  await page.locator('#download').scrollIntoViewIfNeeded()
  await page.waitForTimeout(100)
  await shot('downloads-1366-dark.png')
  await page.locator('#theme-toggle').click()
  await page.waitForTimeout(250)
  await page.locator('#download').scrollIntoViewIfNeeded()
  await page.waitForTimeout(100)
  await shot('downloads-1366-light.png')
  await page.locator('[data-package="deb"] summary').click()
  await page.locator('[data-package="deb"]').scrollIntoViewIfNeeded()
  await shot('downloads-deb-open-1366-light.png')

  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto(url, { waitUntil: 'networkidle' })
  await page.waitForTimeout(200)
  await shot('home-hero-390-light.png')
  await page.locator('#theme-toggle').click()
  await page.waitForTimeout(250)
  await shot('home-hero-390-dark.png')
  await page.locator('#theme-toggle').click()
  await page.waitForTimeout(250)
  await page.locator('label[for="mode-spk"]').click()
  await page.waitForTimeout(100)
  await shot('home-hero-390-speakers.png')
  await page.locator('#download').scrollIntoViewIfNeeded()
  await shot('downloads-390-light.png')

  await page.setViewportSize({ width: 1366, height: 768 })
  const catalog = readGeneratedCatalog()
  const current = catalog.entries.find((entry) => entry.id === catalog.currentId)
  if (current) {
    await page.goto(`${url}changelog/v${current.version}/`, { waitUntil: 'networkidle' })
    await shot(`version-${current.version}-1366-light.png`)
    await page.setViewportSize({ width: 390, height: 844 })
    await shot(`version-${current.version}-390-light.png`)
    await page.setViewportSize({ width: 1366, height: 768 })
  }
  await page.goto(`${url}docs/install/deb.html`, { waitUntil: 'networkidle' })
  await shot('chapter-deb-1366-light.png')
  await page.setViewportSize({ width: 390, height: 844 })
  await shot('chapter-deb-390-light.png')
  await page.goto(`${url}docs/`, { waitUntil: 'networkidle' })
  await page.locator('#bm-search-toggle').click()
  await page.locator('#bm-search-input').fill('микрофон')
  await page.waitForTimeout(250)
  await page.setViewportSize({ width: 1366, height: 768 })
  await shot('book-search-1366-light.png')

  // Режим без JavaScript и сокращённое движение.
  const noJs = await browser.newContext({ viewport: { width: 390, height: 844 }, javaScriptEnabled: false, reducedMotion: 'reduce' })
  const noJsPage = await noJs.newPage()
  await noJsPage.goto(url, { waitUntil: 'networkidle' })
  await noJsPage.screenshot({ path: resolve(outDir, 'home-no-js-390.png'), animations: 'disabled' })
  console.log('[evidence] home-no-js-390.png')
  await noJs.close()

  await browser.close()
  server.close()
}

main().catch((error) => {
  console.error(error)
  process.exit(1)
})

