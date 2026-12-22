import { test, expect } from '@playwright/test'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { basePath, originUrl, readCatalog, readMeta, siteRoot } from './helpers'
import { formatBytesMiB, PACKAGE_DEFINITIONS, unavailableTitle } from '../../src/lib/presentation'
import type { PackageKind } from '../../src/lib/types'

test('Главная соответствует единому снимку каталога (fixture, github или offline)', async ({ page }) => {
  const base = basePath()
  const catalog = readCatalog()
  await page.goto(base, { waitUntil: 'networkidle' })
  await expect(page.locator('.fixture-banner')).toHaveCount(0)
  expect(await page.locator('body').innerText()).not.toContain('Демонстрационные данные')
  if (catalog.origin === 'fixture') {
    await expect(page.locator('meta[name="robots"]')).toHaveAttribute('content', /noindex/)
  } else {
    await expect(page.locator('meta[name="robots"]')).toHaveCount(0)
  }

  const current = catalog.entries.find((entry) => entry.id === catalog.currentId) ?? null
  if (current) await expect(page.locator('#download .version-chip')).toContainText(`Версия ${current.version}`)
  else await expect(page.locator('#download .version-chip')).toBeVisible()
  if (catalog.paused) {
    await expect(page.locator('#download')).toContainText('Загрузки приостановлены')
  } else if (!current) {
    await expect(page.locator('#download')).toContainText('Публичных выпусков пока нет')
  }

  const allDownloadLinks = new Set<string>()
  for (const def of PACKAGE_DEFINITIONS) {
    const slot = catalog.packages[def.kind]
    const row = page.locator(`[data-package="${def.kind}"]`)
    await expect(row).toHaveCount(1)
    await expect(row).toHaveAttribute('data-state', slot.state)
    const rowLinks = await row.locator('a[href]').evaluateAll((els) => els.map((el) => el.getAttribute('href') ?? ''))
    await expect(row.getByRole('link', { name: new RegExp(def.guideLabel) })).toHaveAttribute('href', `${base}${def.guidePath}`)
    if (slot.state === 'ready') {
      await expect(row.locator('a.btn-download')).toHaveAttribute('href', slot.url)
      allDownloadLinks.add(slot.url)
      await row.locator('summary').click()
      const text = await row.innerText()
      expect(text).toContain(slot.name)
      expect(text).toContain(slot.sha256)
      expect(text).toContain(formatBytesMiB(slot.bytes))
      await expect(row.locator(`#filename-${def.kind}`)).toHaveText(slot.name)
      await expect(row.locator(`#sha-${def.kind}`)).toHaveText(slot.sha256)
      await expect(row.locator(`#sha-${def.kind}`)).toContainText(/^[0-9a-f]{64}$/)
      expect(decodeURIComponent(await row.locator('a.btn-download').getAttribute('href') ?? '')).toBe(slot.url)
    } else {
      await expect(row.locator('a.btn-download')).toHaveCount(0)
      await expect(row.locator('.package-details')).toHaveCount(0)
      if (!catalog.paused && current) {
        await expect(row).toContainText(unavailableTitle(def.kind, slot, true))
      }
      if (!catalog.paused && !current) {
        await expect(row).toContainText('Публичных выпусков пока нет')
      }
      if (catalog.paused) await expect(row).toContainText('Загрузки приостановлены')
      if (slot.state === 'unavailable' && slot.reason === 'unverified') {
        const rowText = await row.innerText()
        expect(rowText).not.toContain('Скачать .')
      }
    }
  }
  // Шаг Android соответствует конфигурации: подтверждённый APK или честное ограничение.
  const distribution = JSON.parse(readFileSync(resolve(siteRoot, 'config/distribution.json'), 'utf8')) as {
    android: { status: string; url: string | null }
  }
  if (!catalog.paused && distribution.android.status === 'available' && distribution.android.url) {
    allDownloadLinks.add(distribution.android.url)
  }
  // В DOM нет ссылок скачивания, которых нет среди проверенных ready-файлов (или подтверждённого APK).
  const anchors = await page.locator('a[href*="/releases/download/"]').evaluateAll((els) => els.map((el) => el.getAttribute('href') ?? ''))
  for (const href of anchors) expect(allDownloadLinks.has(href), `лишняя ссылка скачивания ${href}`).toBe(true)
  if (catalog.paused) {
    expect(anchors.length).toBe(0)
  }
  const android = page.locator('#android')
  await expect(android).toContainText(/Android 10\+/)
  const androidHrefs = await android.locator('a[href]').evaluateAll((els) => els.map((el) => el.getAttribute('href') ?? ''))
  expect(androidHrefs).toContain(`${base}docs/install/android.html`)
  if (!catalog.paused && distribution.android.status === 'available') {
    expect(distribution.android.url).toMatch(/^https:\/\/github\.com\/leocallidus\/briskmic\/releases\/download\/v\d+\.\d+\.\d+\/briskmic-\d+\.\d+\.\d+\.apk$/)
    expect(androidHrefs).toContain(distribution.android.url)
  } else {
    for (const href of androidHrefs) expect(href).not.toMatch(/\.apk($|\?)/i)
  }
})

test('Архив и главы установки книги согласованы с каталогом и не выдают закрытые файлы', async ({ page }) => {
  const base = basePath()
  const origin = originUrl()
  const catalog = readCatalog()
  const meta = readMeta()
  await page.goto(`${origin}${base}changelog/`, { waitUntil: 'networkidle' })
  if (catalog.paused) {
    await expect(page.locator('.empty-state')).toContainText('История выпусков временно недоступна')
    expect(await page.locator('.release-entry').count()).toBe(0)
  } else if (catalog.entries.length === 0) {
    await expect(page.locator('.empty-state')).toContainText('Публичных выпусков пока нет')
    expect(await page.locator('.release-entry').count()).toBe(0)
  } else {
    const visible = catalog.entries.slice(0, 20)
    await expect(page.locator('.release-entry')).toHaveCount(visible.length)
    for (const entry of visible) {
      await expect(page.locator(`a.version-link[href="${base}changelog/v${entry.version}/"]`)).toHaveCount(1)
    }
    const latest = visible[0]!
    await page.goto(`${origin}${base}changelog/v${latest.version}/`, { waitUntil: 'networkidle' })
    await expect(page.locator('h1')).toHaveText(latest.version)
    await expect(page.locator('time').first()).toHaveAttribute('datetime', latest.publishedAt)
    const versionDownloadLinks = await page.locator('a[href*="/releases/download/"]').evaluateAll((els) => els.map((el) => el.getAttribute('href') ?? ''))
    expect(versionDownloadLinks).toEqual([])
  }

  for (const def of PACKAGE_DEFINITIONS) {
    const kind: PackageKind = def.kind
    const slot = catalog.packages[kind]
    await page.goto(`${origin}${base}docs/install/${kind}.html`, { waitUntil: 'networkidle' })
    const main = page.locator('#mdbook-content main')
    await expect(main.locator('h1')).toBeVisible()
    const text = await main.innerText()
    if (slot.state === 'ready') {
      expect(text).toContain(slot.name)
      expect(text).toContain(slot.sha256)
      expect(text).toContain(`sha256sum ./${slot.name}`)
      const cmd = kind === 'arch' ? `pacman -U ./${slot.name}` : kind === 'deb' ? `apt install ./${slot.name}` : kind === 'rpm' ? `dnf install ./${slot.name}` : `chmod u+x ./${slot.name}`
      expect(text).toContain(cmd)
    } else {
      expect(text).not.toMatch(/\.\/briskmic[-_][0-9]+\.[0-9]+\.[0-9]+[^\s`]*/)
      if (catalog.paused) expect(text).toMatch(/приостановлен/i)
      else if (catalog.currentId === null) expect(text).toMatch(/Публичных выпусков нет|Публичных выпусков пока нет/i)
      else if (slot.reason === 'unverified') expect(text).toMatch(/не прошёл проверку|не прошла проверку|недоступн/i)
      else expect(text).toMatch(/не опубликован|отсутствует|не подтверждён/i)
    }
    await page.goto(`${origin}${base}docs/install/android.html`, { waitUntil: 'networkidle' })
    const distribution = JSON.parse(readFileSync(resolve(siteRoot, 'config/distribution.json'), 'utf8')) as {
      android: { status: string; url: string | null }
    }
    const androidChapter = page.locator('#mdbook-content main')
    if (catalog.paused) {
      await expect(androidChapter).toContainText('загрузки приостановлены')
      expect(await androidChapter.locator('a[href*=".apk"]').count()).toBe(0)
    } else if (distribution.android.status === 'unavailable') {
      await expect(androidChapter).toContainText('Публичная сборка для Android пока недоступна')
    } else {
      await expect(androidChapter).toContainText('подтверждённого источника')
      await expect(androidChapter.locator(`a[href="${distribution.android.url}"]`)).toHaveCount(1)
    }
  }
  // В книге нет тестового баннера в production-сборке.
  const bookHtml = await page.goto(`${origin}${base}docs/`, { waitUntil: 'networkidle' })
  expect(bookHtml?.status()).toBe(200)
  await expect(page.locator('.bm-fixture-banner')).toHaveCount(0)
  expect(await page.locator('body').innerText()).not.toContain('Демонстрационные данные')
})
