import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { createOfflineCatalog, assertCatalogInvariants } from '../../src/lib/catalog'
import {
  normalizeBase,
  readJson,
  validateCompatibilityConfig,
  validateDistributionConfig,
  validateOrigin,
} from '../../src/lib/config'
import { loadVerifiedFixtureCatalog } from '../../src/lib/fixture'
import { loadGithubCatalog, verifyGithubDownloads } from '../../src/lib/releases'
import type { Catalog, CompatibilityConfig, DistributionConfig } from '../../src/lib/types'

import type { BuildMeta } from '../../src/lib/site-data'
export type { BuildMeta }

export const SITE_ROOT = resolve(import.meta.dirname, '../..')
export const PROJECT_ROOT = resolve(SITE_ROOT, '..')
export const GENERATED_DIR = resolve(SITE_ROOT, '.generated')
export const DIST_DIR = resolve(SITE_ROOT, 'dist')

export type BuildMode = 'fixture' | 'production'

export type ResolvedBuild = {
  mode: BuildMode
  origin: string
  base: string
  catalog: Catalog
  distribution: DistributionConfig
  compatibility: CompatibilityConfig
  repository: string
  pinnedVersion: string | null
  builtAt: string
}

export function fileExists(path: string): boolean {
  try {
    readFileSync(path)
    return true
  } catch {
    return false
  }
}

export function loadSourceConfigs(): { distribution: DistributionConfig; compatibility: CompatibilityConfig } {
  const distribution = validateDistributionConfig(readJson(SITE_ROOT, 'config/distribution.json'))
  const compatibility = validateCompatibilityConfig(readJson(SITE_ROOT, 'config/compatibility.json'))
  return { distribution, compatibility }
}

export function repositoryPatternError(value: string): string | null {
  if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(value) || value.startsWith('/') || value.endsWith('/'))
    return 'Репозиторий должен иметь вид OWNER/REPO (латинские буквы, цифры, точка, дефис, подчёркивание).'
  return null
}

export async function resolveBuild(mode: BuildMode, env: NodeJS.ProcessEnv = process.env): Promise<ResolvedBuild> {
  const { distribution, compatibility } = loadSourceConfigs()
  const builtAt = new Date().toISOString()
  let origin: string
  let base: string
  let catalog: Catalog
  let repository: string
  let pinnedVersion: string | null = null

  if (mode === 'fixture') {
    origin = validateOrigin(env.SITE_ORIGIN ?? 'http://127.0.0.1:4173', { allowLocalHttp: true })
    base = normalizeBase(env.SITE_BASE ?? '/briskmic/')
    catalog = await loadVerifiedFixtureCatalog(SITE_ROOT)
    repository = catalog.repository
    assertCatalogInvariants(catalog)
  } else {
    if (!env.SITE_ORIGIN) throw new Error('Для production-сборки задайте SITE_ORIGIN (HTTPS-адрес сайта)')
    if (!env.SITE_BASE) throw new Error('Для production-сборки задайте SITE_BASE (например, /briskmic/ или /)')
    origin = validateOrigin(env.SITE_ORIGIN, { allowLocalHttp: false })
    base = normalizeBase(env.SITE_BASE)
    const envRepo = (env.RELEASE_REPO ?? '').trim()
    const cfgRepo = distribution.repository.trim()
    if (envRepo && cfgRepo && envRepo !== cfgRepo)
      throw new Error(`RELEASE_REPO (${envRepo}) не совпадает с repository в distribution.json (${cfgRepo})`)
    repository = envRepo || cfgRepo
    if (repository) {
      const repoError = repositoryPatternError(repository)
      if (repoError) throw new Error(repoError)
    }
    const paused = distribution.downloadsPaused || env.SITE_DOWNLOADS_PAUSED === '1'
    pinnedVersion = distribution.pinnedVersion
    if (paused) {
      catalog = createOfflineCatalog(repository)
    } else {
      if (!repository)
        throw new Error(
          'Не задан публичный репозиторий выпусков: укажите RELEASE_REPO=OWNER/REPO или repository в site/config/distribution.json. Без подтверждённого репозитория используйте build:fixture для локальной проверки.',
        )
      catalog = await loadGithubCatalog({ repository, pinnedVersion })
      catalog = await verifyGithubDownloads(catalog)
    }
    assertCatalogInvariants(catalog)
  }

  return {
    mode,
    origin,
    base,
    catalog,
    distribution,
    compatibility,
    repository,
    pinnedVersion,
    builtAt,
  }
}

export function readBuildMeta(): BuildMeta {
  return JSON.parse(readFileSync(resolve(GENERATED_DIR, 'build-meta.json'), 'utf8')) as BuildMeta
}

export function readGeneratedCatalog(): Catalog {
  return JSON.parse(readFileSync(resolve(GENERATED_DIR, 'catalog.json'), 'utf8')) as Catalog
}
