import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Page } from '@playwright/test'
import { fixturePayload } from '../../src/lib/releases'
import type { Catalog, PackageKind } from '../../src/lib/types'
import type { BuildMeta } from '../../src/lib/site-data'

export const siteRoot = process.cwd()

export function readMeta(): BuildMeta {
  return JSON.parse(readFileSync(resolve(siteRoot, '.generated/build-meta.json'), 'utf8')) as BuildMeta
}

export function readCatalog(): Catalog {
  return JSON.parse(readFileSync(resolve(siteRoot, '.generated/catalog.json'), 'utf8')) as Catalog
}

export function basePath(): string {
  return readMeta().base
}

export function originUrl(): string {
  return process.env.SITE_ORIGIN ?? readMeta().origin
}

export function readySlot(kind: PackageKind) {
  const slot = readCatalog().packages[kind]
  if (slot.state !== 'ready') throw new Error(`Формат ${kind} недоступен в фикстуре`)
  return slot
}

export function fixtureBytes(name: string, size: number): Buffer {
  return fixturePayload(name, size)
}

export function sha256(data: Buffer): string {
  return createHash('sha256').update(data).digest('hex')
}

export async function installFixtureDownloads(page: Page, onRoute?: (url: string, name: string) => void): Promise<void> {
  const catalog = readCatalog()
  await page.route('https://github.com/example/briskmic-fixture/**', async (route) => {
    const url = route.request().url()
    const slots = Object.values(catalog.packages).filter((slot) => slot.state === 'ready')
    const slot = slots.find((item) => url.endsWith(`/${item.name}`))
    if (!slot) {
      await route.fulfill({ status: 404, body: 'not found' })
      return
    }
    onRoute?.(url, slot.name)
    await route.fulfill({
      status: 200,
      headers: {
        'content-type': 'application/octet-stream',
        'content-disposition': `attachment; filename="${slot.name}"`,
      },
      body: fixtureBytes(slot.name, slot.bytes),
    })
  })
}

export function heroPrimary(page: Page) {
  return page.locator('.hero-actions .btn-primary')
}

export function rowFor(page: Page, kind: PackageKind) {
  return page.locator(`[data-package="${kind}"]`)
}

export function isFixtureCatalog(): boolean {
  return readCatalog().origin === 'fixture'
}

export function currentVersion(): string | null {
  const catalog = readCatalog()
  const current = catalog.entries.find((entry) => entry.id === catalog.currentId)
  return current?.version ?? null
}
