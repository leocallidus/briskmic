import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { normalizeCatalog, type RawAsset, type RawRelease } from './catalog'
import { fixturePayload, verifyCatalogDownloads } from './releases'
import type { Catalog } from './types'

export const FIXTURE_REPOSITORY = 'example/briskmic-fixture'

export function loadFixtureCatalog(siteRoot: string): Catalog {
  const fixtures = process.env.BRISKMIC_FIXTURE_DIR
    ? resolve(process.env.BRISKMIC_FIXTURE_DIR)
    : resolve(siteRoot, 'tests/fixtures')
  const releases = JSON.parse(readFileSync(resolve(fixtures, 'releases.json'), 'utf8')) as RawRelease[]
  const assetsByRelease = new Map<number, RawAsset[]>()
  for (const id of [1400, 1390]) {
    const file = resolve(fixtures, 'assets', `${id}.json`)
    try {
      const assets = JSON.parse(readFileSync(file, 'utf8')) as RawAsset[]
      assetsByRelease.set(id, assets)
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error
    }
  }
  return normalizeCatalog({
    origin: 'fixture',
    repository: FIXTURE_REPOSITORY,
    releases,
    assetsByRelease,
    checksumFiles: new Map(),
  })
}

export async function loadVerifiedFixtureCatalog(siteRoot: string): Promise<Catalog> {
  const catalog = loadFixtureCatalog(siteRoot)
  return verifyCatalogDownloads(catalog, {
    label: 'fixture',
    provider: async (slot) => fixturePayload(slot.name, slot.bytes),
  })
}
