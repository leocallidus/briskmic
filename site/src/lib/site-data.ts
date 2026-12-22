import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { assertCatalogInvariants, currentRelease, PACKAGE_KINDS } from './catalog'
import {
  normalizeBase,
  readJson,
  validateCompatibilityConfig,
  validateDistributionConfig,
  validateOrigin,
} from './config'
import type { Catalog, CompatibilityConfig, DistributionConfig, PackageKind, ReleaseNote } from './types'

export type BuildMeta = {
  schema: 1
  mode: 'fixture' | 'production'
  origin: string
  base: string
  builtAt: string
  fixture: boolean
  downloadsPaused: boolean
  guideEdition: string
  guideVerified: string
}

export type SiteData = {
  catalog: Catalog
  distribution: DistributionConfig
  compatibility: CompatibilityConfig
  meta: BuildMeta
  current: ReleaseNote | null
}

let cached: SiteData | null = null

export function siteRoot(): string {
  if (process.env.BRISKMIC_SITE_ROOT) return process.env.BRISKMIC_SITE_ROOT
  return process.cwd()
}

export function loadBuildMeta(): BuildMeta {
  const raw = readJson<Record<string, unknown>>(siteRoot(), '.generated/build-meta.json')
  if (raw.schema !== 1) throw new Error('build-meta.json: schema')
  if (raw.mode !== 'fixture' && raw.mode !== 'production') throw new Error('build-meta.json: mode')
  if (typeof raw.origin !== 'string' || typeof raw.base !== 'string') throw new Error('build-meta.json: origin/base')
  return {
    schema: 1,
    mode: raw.mode,
    origin: validateOrigin(raw.origin, { allowLocalHttp: raw.mode === 'fixture' }),
    base: normalizeBase(raw.base),
    builtAt: typeof raw.builtAt === 'string' ? raw.builtAt : new Date().toISOString(),
    fixture: raw.fixture === true,
    downloadsPaused: raw.downloadsPaused === true,
    guideEdition: typeof raw.guideEdition === 'string' ? raw.guideEdition : '1.0',
    guideVerified: typeof raw.guideVerified === 'string' ? raw.guideVerified : '0.1.0',
  }
}

export function getSiteData(): SiteData {
  if (cached) return cached
  const root = siteRoot()
  const meta = loadBuildMeta()
  const catalog = readJson<Catalog>(root, '.generated/catalog.json')
  assertCatalogInvariants(catalog)
  if (meta.fixture && catalog.origin !== 'fixture') throw new Error('Фикстуры должны использовать origin=fixture')
  if (!meta.fixture && catalog.origin === 'fixture') throw new Error('Тестовые данные запрещены в обычной сборке')
  const distribution = validateDistributionConfig(readJson(root, 'config/distribution.json'))
  const compatibility = validateCompatibilityConfig(readJson(root, 'config/compatibility.json'))
  cached = {
    catalog,
    distribution,
    compatibility,
    meta,
    current: currentRelease(catalog),
  }
  return cached
}

export function resetSiteDataCache(): void {
  cached = null
}

export function hasAnyReadyPackage(catalog: Catalog): boolean {
  return PACKAGE_KINDS.some((kind: PackageKind) => catalog.packages[kind].state === 'ready')
}

export function availableKinds(catalog: Catalog): PackageKind[] {
  return PACKAGE_KINDS.filter((kind) => catalog.packages[kind].state === 'ready')
}

export function parseCompatFile(): CompatibilityConfig {
  return validateCompatibilityConfig(readJson(siteRoot(), 'config/compatibility.json'))
}

export function readFileText(path: string): string {
  return readFileSync(path, 'utf8')
}
