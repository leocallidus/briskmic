import { test, expect } from '@playwright/test'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { basePath, fixtureBytes, heroPrimary, installFixtureDownloads, isFixtureCatalog, originUrl, readCatalog, readySlot, rowFor, sha256, siteRoot } from './helpers'
import type { PackageKind } from '../../src/lib/types'

const kinds: PackageKind[] = ['arch', 'deb', 'rpm', 'appimage']
const commands: Record<PackageKind, string[]> = {
  arch: ['sudo pacman -U ./', 'sudo pacman -R briskmic'],
  deb: ['sudo apt install ./', 'sudo apt remove briskmic'],
  rpm: ['sudo dnf install ./', 'sudo dnf remove briskmic'],
  appimage: ['chmod u+x ./', 'rm ./'],
}

test('E01: главная → загрузки → .deb → сумма → скачивание и отказ буфера обмена', async ({ page, browserName }) => {
  test.skip(!isFixtureCatalog(), 'Требуются синтетические данные фикстуры')
  const base = basePath()
  const slot = readySlot('deb')
  const catalog = readCatalog()
  const routedDownloads: string[] = []
  await installFixtureDownloads(page, (url) => routedDownloads.push(url))
  await page.goto(base)
  await heroPrimary(page).click()
  await expect(page.locator('#download-title')).toBeInViewport()
  const header = await page.locator('.site-header').boundingBox()
  const heading = await page.locator('#download-title').boundingBox()
  expect(heading!.y).toBeGreaterThanOrEqual((header?.height ?? 0) - 2)
  await expect(page.locator('#download .version-chip')).toContainText('Версия 1.4.0')

  const row = rowFor(page, 'deb')
  await row.getByText('Имя файла и SHA-256').click()
  await expect(row.locator('#sha-deb')).toHaveText(slot.sha256)
  await expect(row.locator('#sha-deb')).toContainText(/\b[0-9a-f]{64}\b/)
  await expect(row.locator('#filename-deb')).toHaveText(slot.name)
  await expect(row).toContainText('3\u00a0145\u00a0728')
  const downloadLink = row.getByRole('link', { name: /Скачать \.deb для Debian/ })
  await expect(downloadLink).toHaveAttribute('href', slot.url)
  await expect(row.getByRole('link', { name: /Как установить \.deb/ })).toHaveAttribute('href', `${base}docs/install/deb.html`)
  await expect(row.getByRole('link', { name: 'Как проверить целостность' })).toHaveAttribute('href', `${base}docs/install/choose.html#checksum`)

  // Копирование при отказе буфера обмена: сумма выделяется, статус объясняет следующий шаг.
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: () => Promise.reject(new Error('clipboard denied')) },
    })
  })
  await row.getByRole('button', { name: /Скопировать SHA-256/ }).click()
  await expect(row.locator('#copy-status-deb')).toHaveText('Выделите сумму и скопируйте её вручную')
  const selection = await page.evaluate(() => window.getSelection()?.toString() ?? '')
  expect(selection.trim()).toBe(slot.sha256)

  // Скачивание идёт напрямую по ссылке файла выпуска (в фикстуре — синтетические байты).
  if (browserName === 'webkit') {
    // Headless WPE WebKit в Playwright не доставляет событие download; проверяем сам запрос и ответ с вложением.
    const requestPromise = page.waitForRequest((request) => request.url() === slot.url)
    const responsePromise = page.waitForResponse((response) => response.url() === slot.url)
    await downloadLink.click()
    const request = await requestPromise
    expect(request.url()).toBe(slot.url)
    const response = await responsePromise
    expect(response.status()).toBe(200)
    expect(response.headers()['content-disposition'] ?? '').toContain(slot.name)
    expect(routedDownloads).toContain(slot.url)
    // Байты фикстуры и сумма проверяются на том же детерминированном payload в Chromium/Firefox и юнит-тестах.
    expect(sha256(fixtureBytes(slot.name, slot.bytes))).toBe(slot.sha256)
  } else {
    const [download] = await Promise.all([page.waitForEvent('download'), downloadLink.click()])
    expect(download.suggestedFilename()).toBe(slot.name)
    const path = await download.path()
    expect(path).toBeTruthy()
    const bytes = readFileSync(path!)
    expect(bytes.byteLength).toBe(slot.bytes)
    expect(sha256(bytes)).toBe(slot.sha256)
    expect(fixtureBytes(slot.name, slot.bytes).equals(bytes)).toBe(true)
  }

  // Успешное копирование (подменяем буфер обмена, чтобы проверить сообщение и переданное значение).
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async (value: string) => { (window as unknown as { __copied?: string }).__copied = value } },
    })
  })
  await row.getByRole('button', { name: /Скопировать SHA-256/ }).click()
  await expect(row.locator('#copy-status-deb')).toHaveText('Сумма скопирована')
  expect(await page.evaluate(() => (window as unknown as { __copied?: string }).__copied)).toBe(slot.sha256)
  expect(catalog.repository).toBe('example/briskmic-fixture')
})

test('E02: каждый формат → своя глава → нужная команда → возврат к своему якорю загрузок', async ({ page }) => {
  test.skip(!isFixtureCatalog(), 'Требуются синтетические данные фикстуры')
  const base = basePath()
  const origin = originUrl()
  await page.goto(base)
  for (const kind of kinds) {
    const slot = readySlot(kind)
    const row = rowFor(page, kind)
    const guideLabel = kind === 'arch' ? 'Как установить .pkg.tar.zst' : kind === 'deb' ? 'Как установить .deb' : kind === 'rpm' ? 'Как установить .rpm' : 'Как запустить .AppImage'
    await row.getByRole('link', { name: new RegExp(guideLabel) }).click()
    await expect(page).toHaveURL(new RegExp(`${base.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}docs/install/${kind === 'arch' ? 'arch' : kind}\\.html$`))
    const main = page.locator('#mdbook-content main')
    await expect(main.locator('h1')).toBeVisible()
    const text = await main.innerText()
    expect(text).toContain(slot.name)
    expect(text).toContain(slot.sha256)
    expect(text).toContain(`sha256sum ./${slot.name}`)
    for (const command of commands[kind]) expect(text).toContain(command)
    await expect(page.locator('#mdbook-content')).toContainText('Редакция руководства')
    expect(await page.locator('.bm-guide-meta').innerText()).toContain('Проверено для briskmic 0.1.0')
    await main.getByRole('link', { name: 'К загрузкам' }).click()
    await expect(page).toHaveURL(`${origin}${base}#${kind}`)
    await expect(page.locator(`#${kind}`)).toBeInViewport()
    await expect(page.locator(`#${kind} h3`)).toBeVisible()
    // Возврат на сайт из глубокой главы.
    await page.goto(`${origin}${base}docs/install/${kind}.html`)
    await page.locator('#mdbook-content main').getByRole('link', { name: 'На сайт briskmic' }).click()
    await expect(page).toHaveURL(`${origin}${base}`)
  }
})

test('E03: «Колонки» → USB без отладки → предупреждение о трафике → плеер', async ({ page }) => {
  const base = basePath()
  await page.goto(base)
  await page.getByText('Колонки', { exact: true }).click()
  await expect(page.locator('#mode-spk')).toBeChecked()
  await expect(page.locator('.scene--spk')).toBeVisible()
  await expect(page.locator('.scene--mic')).toBeHidden()
  await expect(page.locator('.scene-caption--spk')).toBeVisible()
  await expect(page.locator('.scene-caption--spk')).toContainText('В плеере выберите выход briskmic Speakers')
  await page.locator('.connect-links a').filter({ hasText: 'USB без отладки' }).click()
  await expect(page).toHaveURL(new RegExp('/docs/connect/usb-network\\.html$'))
  const main = page.locator('#mdbook-content main')
  const text = await main.innerText()
  const warn = text.search(/мобильн[а-яё]* трафик/i)

  expect(warn).toBeGreaterThan(-1)
  expect(text.indexOf('Подключение')).toBeGreaterThan(-1)
  expect(warn).toBeLessThan(text.indexOf('Подключение'))
  await expect(main.getByText(/Важно: возможный расход мобильного трафика/)).toBeVisible()
  await main.getByRole('link', { name: 'Телефон как колонки' }).click()
  await expect(page).toHaveURL(new RegExp('/docs/use/speakers\\.html$'))
  await expect(page.locator('#mdbook-content main h1')).toHaveText('Телефон как колонки')
  await expect(page.locator('#mdbook-content main')).toContainText('briskmic Speakers')
})

test('E05: журнал → старая версия → соседняя версия → явная текущая загрузка', async ({ page }) => {
  test.skip(!isFixtureCatalog(), 'Требуются синтетические данные фикстуры')
  const base = basePath()
  const origin = originUrl()
  await page.goto(base)
  await page.locator('.primary-nav a', { hasText: 'Изменения' }).click()
  await expect(page).toHaveURL(`${origin}${base}changelog/`)
  await expect(page.locator('.release-entry')).toHaveCount(2)
  await expect(page.locator('.release-entry').first()).toContainText('1.4.0')
  await expect(page.locator('.release-entry').first()).toContainText('Текущая версия')
  await page.locator('.release-entry a.version-link', { hasText: '1.4.0' }).click()
  await expect(page.locator('h1')).toHaveText('1.4.0')
  await expect(page.locator('time').first()).toHaveAttribute('datetime', '2026-12-18T10:00:00.000Z')
  await expect(page.locator('.release-body')).toContainText('Перед обновлением')
  await page.getByRole('link', { name: /Предыдущая 1\.3\.9/ }).click()
  await expect(page.locator('h1')).toHaveText('1.3.9')
  await expect(page.locator('time').first()).toHaveAttribute('datetime', '2026-11-02T09:30:00.000Z')
  await expect(page.locator('.callout')).toContainText('Эта страница описывает версию 1.3.9')
  await expect(page.locator('.callout')).toContainText('текущую версию 1.4.0')
  const currentDownload = page.getByRole('link', { name: 'Скачать текущую версию 1.4.0' })
  await expect(currentDownload).toHaveAttribute('href', `${base}#download`)
  await expect(page.getByRole('link', { name: /Следующая 1\.4\.0/ })).toBeVisible()
  await currentDownload.click()
  await expect(page).toHaveURL(`${origin}${base}#download`)
  await expect(page.locator('#download .version-chip')).toHaveText('Версия 1.4.0')
  // Прямой адрес версии работает после перезагрузки.
  await page.goto(`${origin}${base}changelog/v1.4.0/`)
  await page.reload()
  await expect(page.locator('h1')).toHaveText('1.4.0')
})

test('E08: неизвестный глубокий адрес даёт 404 со стилями и рабочей навигацией', async ({ page }) => {
  const base = basePath()
  const origin = originUrl()
  const response = await page.goto(`${origin}${base}docs/unknown/deep/chapter.html`)
  expect(response?.status()).toBe(404)
  await expect(page.locator('h1')).toHaveText('Страница не найдена')
  await expect(page.getByRole('link', { name: /К загрузкам/ }).first()).toHaveAttribute('href', `${base}#download`)
  await page.locator('main').getByRole('link', { name: /Руководство/ }).click()
  await expect(page).toHaveURL(`${origin}${base}docs/`)
  await expect(page.locator('#mdbook-content main h1')).toBeVisible()
  await page.goto(`${origin}${base}docs/unknown/deep/chapter.html`)
  await page.locator('main').getByRole('link', { name: /На главную/ }).click()
  await expect(page).toHaveURL(`${origin}${base}`)
  const outer = await page.goto(`${origin}/definitely-missing-page`)
  expect(outer?.status()).toBe(404)
  await expect(page.locator('h1')).toHaveText('Страница не найдена')
  // Кнопка «Назад» возвращает к предыдущей странице.
  await page.goBack()
  await expect(page).toHaveURL(`${origin}${base}`)
})

test('Страница версии и архив содержат безопасно отрисованную разметку, даты UTC и соседние ссылки', async ({ page }) => {
  test.skip(!isFixtureCatalog(), 'Требуются синтетические данные фикстуры')
  const base = basePath()
  const origin = originUrl()
  await page.goto(`${origin}${base}changelog/v1.3.9/`)
  const body = page.locator('.release-body')
  await expect(body.locator('table')).toBeVisible()
  await expect(body.locator('code').first()).toHaveText('x86_64')
  expect(await page.locator('script').count()).toBeGreaterThan(0)
  const inlineHandlers = await page.evaluate(() => document.querySelectorAll('[onerror],[onclick],[onload]').length)
  expect(inlineHandlers).toBe(0)
  await expect(page.getByRole('link', { name: /Оригинал выпуска на GitHub/ })).toHaveAttribute('href', 'https://github.com/example/briskmic-fixture/releases/tag/v1.3.9')
  await page.goto(`${origin}${base}credits/`)
  await expect(page.locator('h1')).toHaveText('Источники и материалы')
  await expect(page.locator('.asset-item')).toHaveCount(7)
  const file = readFileSync(resolve(siteRoot, '.generated/catalog.json'), 'utf8')
  expect(file).toContain('"origin": "fixture"')
})
